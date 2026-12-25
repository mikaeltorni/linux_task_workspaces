//! Public `install.sh` contract with fake downloads, builds and desktop commands.
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use tempfile::TempDir;

const TWS: &str = env!("CARGO_BIN_EXE_tws");
// A plain rerun skips installed components, so repeats select theirs explicitly.
const SELECT: [&str; 2] = ["--select", "task_workspaces"];
const PIN: &str = "b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55";
const ARCHIVE: &str =
    "https://static.rust-lang.org/rustup/archive/1.29.3/x86_64-unknown-linux-gnu/rustup-init";
const MEDIA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const LAUNCHER: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/tws-configuration-launcher/";
const WINDOW_KEYS: &str = "org.gnome.desktop.wm.keybindings";

/// Shell overrides that keep the fake PATH and session bus instead of the real account's.
const HELPERS: &str = r#"
# Run a fixture command with isolated user context.
# Parameters: $@ - command and arguments. Returns: command exit status.
run_as_target() {
    printf 'arguments=%s\n' "$*" >&2
    local status=0
    env HOME="$TARGET_HOME" "$@" || status=$?
    printf '%s\n' "$status" >&2
    return "$status"
}
# Emulate a non-root installation.
# Parameters: none. Returns: one.
is_root() { printf 'parameters=none\n1\n' >&2; return 1; }
"#;

/// Download fake: records its arguments and serves a checksum or a fake rustup-init.
const CURL: &str = r#"#!/bin/bash
printf 'curl %s\n' "$*" >> "$TW_TEST_CALLS"
[[ "${TW_TEST_CURL_FAIL:-0}" != 1 ]] || exit 22
destination='' url=''
while (($#)); do
    case "$1" in
        -o) destination=$2; shift 2 ;;
        http*) url=$1; shift ;;
        *) shift ;;
    esac
done
if [[ "$url" == *.sha256 ]]; then
    printf '%s *./rustup-init\n' "${TW_TEST_SIG_HASH:-$TW_TEST_PIN}" > "$destination"
    exit
fi
cat > "$destination" <<'RUSTUP_INIT'
#!/bin/bash
printf 'rustup-init %s\n' "$*" >> "$TW_TEST_CALLS"
mkdir -p "$HOME/.cargo/bin"
cat > "$HOME/.cargo/bin/cargo" <<'CARGO'
#!/bin/bash
printf 'cargo\n' >> "$TW_TEST_CALLS"
while (($#)); do
    if [[ "$1" == --manifest-path ]]; then manifest=$2; shift 2; else shift; fi
done
mkdir -p "$(dirname "$manifest")/target/release"
cp "$TW_TEST_BINARY" "$(dirname "$manifest")/target/release/tws"
CARGO
chmod +x "$HOME/.cargo/bin/cargo"
RUSTUP_INIT
"#;

const SHA256SUM: &str = r#"#!/bin/bash
printf 'sha256sum %s\n' "$*" >> "$TW_TEST_CALLS"
[[ "${TW_TEST_SHA256_FAIL:-0}" != 1 && -f "${2:-}" ]]
"#;

const DESKTOP: &str = r#"#!/bin/bash
printf '%s\n' "${0##*/}" >> "$TW_TEST_CALLS"
case "${0##*/}" in
    dpkg-query) printf 'install ok installed\n' ;;
    gsettings) printf "['task-workspaces@local']\n" ;;
esac
"#;

/// Temporary checkout, home, framework copy and fake command directory.
#[derive(Debug)]
struct Fixture {
    root: TempDir,
}

impl Fixture {
    /// Copy the installer into a temporary checkout and add the named fakes.
    /// Parameters: fakes - command names with their scripts.
    /// Returns: the ready fixture.
    fn new(fakes: &[(&str, &str)]) -> Self {
        eprintln!("fakes={}", fakes.len());
        let result = Self {
            root: tempfile::tempdir().unwrap(),
        };
        let source = Path::new(env!("CARGO_MANIFEST_DIR"));
        for name in ["repo", "home", "bin"] {
            fs::create_dir(result.path(name)).unwrap();
        }
        let copied = Command::new("cp")
            .arg("-r")
            .args(
                [
                    "install.sh",
                    "Cargo.toml",
                    "extension",
                    "installer",
                    ".installer-support",
                ]
                .map(|name| source.join(name)),
            )
            .arg(result.path("repo"))
            .status()
            .unwrap();
        assert!(copied.success());
        let copied = Command::new("cp")
            .arg("-r")
            .arg(source.join(".installer-support"))
            .arg(result.path("framework"))
            .status()
            .unwrap();
        assert!(copied.success());
        fs::write(result.path("framework/installer_helpers.sh"), HELPERS).unwrap();
        for (name, script) in fakes {
            let path = result.path("bin").join(name);
            fs::write(&path, script).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        eprintln!("{result:?}");
        result
    }

    /// Locate one fixture entry.
    /// Parameters: name - path relative to the fixture root.
    /// Returns: absolute path.
    fn path(&self, name: &str) -> PathBuf {
        eprintln!("name={name:?}");
        let result = self.root.path().join(name);
        eprintln!("{result:?}");
        result
    }

    /// Prepare a command that sees only fixture homes, tools and settings.
    /// Parameters: program - executable to run.
    /// Returns: command without inherited installer or desktop variables.
    fn command(&self, program: &str) -> Command {
        eprintln!("program={program:?}");
        let home = self.path("home");
        let mut result = Command::new(program);
        result
            .env_clear()
            .env("HOME", &home)
            .env("TERM", "dumb")
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.path("bin").display()),
            )
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("XDG_DATA_HOME", home.join(".local/share"))
            .env("XDG_STATE_HOME", home.join(".local/state"))
            .env("TW_INSTALL_HOME", &home)
            .env("ISC_FUNCTIONS_DIR", self.path("framework"))
            .env("TW_TEST_BINARY", TWS)
            .env("TW_TEST_PIN", PIN)
            .env("TW_TEST_CALLS", self.path("calls"));
        eprintln!("{:?}", result.get_program());
        result
    }

    /// Run the copied installer once.
    /// Parameters: args - installer arguments; settings - extra environment.
    /// Returns: process output and only the fake calls made by this run.
    fn install(&self, args: &[&str], settings: &[(&str, &str)]) -> (Output, Vec<String>) {
        eprintln!("args={args:?}, settings={settings:?}");
        let calls = self.path("calls");
        let _ = fs::remove_file(&calls);
        let output = self
            .command("bash")
            .arg(self.path("repo/install.sh"))
            .args(args)
            .envs(settings.iter().copied())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let calls = fs::read_to_string(calls).unwrap_or_default();
        let result = (output, calls.lines().map(str::to_owned).collect());
        eprintln!("{result:?}");
        result
    }
}

/// Count calls to one fake command.
/// Parameters: calls - recorded lines; name - command name.
/// Returns: number of matching calls.
fn count(calls: &[String], name: &str) -> usize {
    eprintln!("calls={}, name={name:?}", calls.len());
    let result = calls
        .iter()
        .filter(|line| line.split(' ').next() == Some(name))
        .count();
    eprintln!("{result}");
    result
}

/// Check that the installer removed its download directory.
/// Parameters: calls - recorded lines that include the rustup-init download.
/// Returns: None.
fn assert_download_removed(calls: &[String]) {
    eprintln!("calls={}", calls.len());
    let file = calls
        .iter()
        .find_map(|line| line.strip_prefix("curl ")?.split_once(" -o "))
        .unwrap()
        .1;
    let directory = Path::new(file).parent().unwrap();
    assert!(directory.is_absolute() && !directory.exists(), "{file}");
    eprintln!("None");
}

/// Bootstrap from the pinned release, reuse it, and abort on every failed verification.
/// Parameters: none.
/// Returns: None.
#[test]
fn pinned_bootstrap_and_reuse() {
    eprintln!("parameters=none");
    let fixture = Fixture::new(&[
        ("curl", CURL),
        ("sha256sum", SHA256SUM),
        ("uname", "#!/bin/bash\nprintf 'x86_64\\n'\n"),
        ("gsettings", DESKTOP),
        ("gnome-extensions", DESKTOP),
        ("systemctl", DESKTOP),
        ("dpkg-query", DESKTOP),
    ]);
    let script = fs::read_to_string(fixture.path("repo/install.sh")).unwrap();
    assert!(!script.contains("sh.rustup.rs"));
    assert!(script.contains(&format!("\nRUSTUP_INIT_SHA256={PIN}\n")));

    let (output, calls) = fixture.install(&["--help"], &[]);
    assert!(output.status.success() && calls.is_empty(), "{calls:?}");

    let (output, calls) = fixture.install(&[], &[]);
    assert!(output.status.success(), "{output:?}");
    let init = "rustup-init -y --default-toolchain stable --profile minimal --no-modify-path";
    let position = |wanted: &str| calls.iter().position(|line| line == wanted).unwrap();
    assert!(position("sha256sum -c rustup-init.sha256") < position(init));
    for (name, times) in [("rustup-init", 1), ("sha256sum", 1), ("curl", 2)] {
        assert_eq!(count(&calls, name), times, "{name}");
    }
    for url in [ARCHIVE.to_owned(), format!("{ARCHIVE}.sha256")] {
        let prefix = format!("curl --proto =https --tlsv1.2 -fsSL {url} -o ");
        assert!(calls.iter().any(|line| line.starts_with(&prefix)), "{url}");
    }
    assert_download_removed(&calls);
    let installed = fixture.path("home/.local/bin/tws");
    let help = Command::new(&installed).arg("--help").output().unwrap();
    assert!(String::from_utf8_lossy(&help.stdout).contains("ID load"));
    assert!(fixture
        .path("home/.config/systemd/user/task-workspaces.service")
        .is_file());

    let (output, calls) = fixture.install(&SELECT, &[]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        (count(&calls, "curl"), count(&calls, "rustup-init")),
        (0, 0)
    );

    let offline = [("TW_INSTALL_OFFLINE", "1"), ("TW_BINARY", TWS)];
    let (output, calls) = fixture.install(&SELECT, &offline);
    assert!(output.status.success(), "{output:?}");
    assert!(calls.iter().all(|line| line == "dpkg-query"), "{calls:?}");
    let missing = fixture.path("missing");
    let (output, calls) = fixture.install(
        &[],
        &[
            offline[0],
            offline[1],
            ("ISC_FUNCTIONS_DIR", missing.to_str().unwrap()),
        ],
    );
    assert!(!output.status.success() && calls.is_empty(), "{calls:?}");

    // Each failed step must stop before the later ones run.
    let zeros = "0".repeat(64);
    for (setting, checked) in [
        (("TW_TEST_SIG_HASH", zeros.as_str()), 0),
        (("TW_TEST_SHA256_FAIL", "1"), 1),
        (("TW_TEST_CURL_FAIL", "1"), 0),
    ] {
        fs::remove_dir_all(fixture.path("home/.cargo")).unwrap_or_default();
        let (output, calls) = fixture.install(&SELECT, &[setting]);
        assert!(!output.status.success(), "{setting:?}");
        assert!(count(&calls, "curl") > 0, "{setting:?}");
        assert_eq!(count(&calls, "sha256sum"), checked, "{setting:?}");
        assert_eq!(count(&calls, "rustup-init"), 0, "{setting:?}");
        assert_download_removed(&calls);
    }
    let (output, calls) = fixture.install(&SELECT, &[]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(count(&calls, "rustup-init"), 1);
    assert_eq!(fs::read(TWS).unwrap(), fs::read(installed).unwrap());
    eprintln!("None");
}

/// Private session bus whose settings service writes only to the fixture home.
#[derive(Debug)]
struct PrivateBus {
    child: Child,
    address: String,
}

impl PrivateBus {
    /// Start a session bus with the fixture environment.
    /// Parameters: fixture - owner of the isolated home.
    /// Returns: the running bus and its address.
    fn start(fixture: &Fixture) -> Self {
        eprintln!("fixture={fixture:?}");
        let mut child = fixture
            .command("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        let result = Self {
            child,
            address: address.trim().into(),
        };
        assert!(!result.address.is_empty());
        eprintln!("{result:?}");
        result
    }
}

impl Drop for PrivateBus {
    /// Stop the bus, which also ends its settings service.
    /// Parameters: self - private bus.
    /// Returns: None.
    fn drop(&mut self) {
        eprintln!("self={self:?}");
        let _ = self.child.kill();
        let _ = self.child.wait();
        eprintln!("None");
    }
}

/// Run a command on the private bus.
/// Parameters: fixture - isolated home; bus - private bus; argv - program and arguments.
/// Returns: trimmed stdout, or None when the command failed.
fn on_bus(fixture: &Fixture, bus: &PrivateBus, argv: &[&str]) -> Option<String> {
    eprintln!("argv={argv:?}");
    let output = fixture
        .command(argv[0])
        .args(&argv[1..])
        .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap().trim().to_owned();
    let result = output.status.success().then_some(text);
    eprintln!("{result:?}");
    result
}

/// Assign, retain and clear the launcher in real GNOME settings on a private bus.
/// Parameters: none.
/// Returns: None; also covers conflicts and installer defaults.
#[test]
fn launcher_settings() {
    eprintln!("parameters=none");
    let succeed = "#!/bin/bash\nexit 0\n";
    let fixture = Fixture::new(&[("systemctl", succeed), ("gnome-extensions", succeed)]);
    let bus = PrivateBus::start(&fixture);
    let run = |argv: &[&str]| on_bus(&fixture, &bus, argv);
    let get = |schema: &str, key: &str| run(&["gsettings", "get", schema, key]).unwrap();
    let binding = || get(LAUNCHER, "binding");
    let paths = || get(MEDIA, "custom-keybindings");
    let reserve = |chord: &str| {
        let key = "switch-to-workspace-6";
        run(&["gsettings", "set", WINDOW_KEYS, key, chord]).unwrap()
    };
    let chosen = "'<Alt><Control><Super>F12'";

    for _ in 0..2 {
        run(&[TWS, "configure", "--launcher", "Control+Alt+Super+F12"]).unwrap();
        assert_eq!(binding(), chosen);
    }
    let before = paths();
    reserve("['<Super>w']");
    assert!(run(&[TWS, "configure", "--launcher", "Super+W"]).is_none());
    assert_eq!((binding().as_str(), paths()), (chosen, before));
    run(&[TWS, "configure", "--launcher", ""]).unwrap();
    assert!(matches!(paths().as_str(), "@as []" | "[]"));

    let script = fixture.path("repo/install.sh");
    let install = || {
        let binary = format!("TW_BINARY={TWS}");
        run(&[
            "env",
            &binary,
            "bash",
            script.to_str().unwrap(),
            SELECT[0],
            SELECT[1],
        ])
        .unwrap()
    };
    let installed = fixture.path("home/.local/bin/tws");
    let installed = installed.to_str().unwrap();
    install();
    assert_eq!(binding(), "'<Alt><Control><Super>w'");
    assert!(get(LAUNCHER, "command").contains(installed));
    run(&[
        installed,
        "configure",
        "--launcher",
        "Control+Alt+Super+F12",
    ])
    .unwrap();
    install();
    assert_eq!(binding(), chosen);
    run(&[installed, "configure", "--launcher", ""]).unwrap();
    reserve("['<Alt><Control><Super>w']");
    let before = paths();
    assert!(install().contains("Configuration shortcut unavailable"));
    assert_eq!(paths(), before);
    assert_eq!(
        get(WINDOW_KEYS, "switch-to-workspace-6"),
        "['<Alt><Control><Super>w']"
    );
    eprintln!("None");
}
