//! Private `_install` entrypoint against an isolated home and fake desktop commands.
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};
use tempfile::TempDir;

const LAUNCHER_READ: &str = "tws-configuration-launcher/ binding";

/// Create fake GNOME and systemd commands that record calls and follow FAKE_* settings.
/// Parameters: none.
/// Returns: temporary directory with `bin` and an empty `home`.
fn fixture() -> TempDir {
    eprintln!("parameters=none");
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("home")).unwrap();
    let bin = root.path().join("bin");
    fs::create_dir(&bin).unwrap();
    for name in ["gnome-extensions", "gsettings", "systemctl"] {
        let script = r#"#!/bin/bash
name=${0##*/}
printf '%s %s\n' "$name" "$*" >> "$FAKE_CALLS"
[[ $name != "${FAKE_FAIL:-}" ]] || exit 5
case "$name $*" in
  *'get org.gnome.shell enabled-extensions') printf '%s\n' "$FAKE_EXTENSIONS" ;;
  *'tws-configuration-launcher/ binding') printf '%s\n' "$FAKE_BINDING" ;;
  *) printf '[]\n' ;;
esac
"#;
        fs::write(bin.join(name), script).unwrap();
        fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    eprintln!("{root:?}");
    root
}

/// Run `_install` with this checkout's extension and the test binary.
/// Parameters: root - fixture directory; operands - command, hotkey and offline flag; fakes - FAKE_* settings.
/// Returns: process output and recorded desktop calls.
fn install(root: &Path, operands: [&str; 3], fakes: &[(&str, &str)]) -> (Output, String) {
    eprintln!("root={root:?}, operands={operands:?}, fakes={fakes:?}");
    let calls = root.join("calls");
    fs::write(&calls, "").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_tws"))
        .args(["_install", env!("CARGO_MANIFEST_DIR")])
        .arg(env!("CARGO_BIN_EXE_tws"))
        .args(operands)
        .env_clear()
        .env("HOME", root.join("home"))
        .env(
            "PATH",
            format!("{}:/usr/bin:/bin", root.join("bin").display()),
        )
        .env("FAKE_CALLS", &calls)
        .envs(fakes.iter().copied())
        .output()
        .unwrap();
    let result = (output, fs::read_to_string(calls).unwrap());
    eprintln!("{result:?}");
    result
}

/// Install files offline with private modes, an alias and no desktop calls.
/// Parameters: none.
/// Returns: None; checks both the first installation and a repeat over it.
#[test]
fn offline_files_and_modes() {
    eprintln!("parameters=none");
    let root = fixture();
    let home = root.path().join("home");
    for _ in 0..2 {
        let (output, calls) = install(root.path(), ["tasks", "", "1"], &[]);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(calls, "");
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("Installed {}/.local/bin/tws\n", home.display())
        );
        for (path, mode) in [
            (".local/bin/tws", 0o755),
            (".local/bin/tasks", 0o755),
            (".config/systemd/user/task-workspaces.service", 0o644),
            (".local/state/task-workspaces/installer-command", 0o600),
        ] {
            let found = fs::metadata(home.join(path)).unwrap().permissions().mode();
            assert_eq!(found & 0o777, mode, "{path}");
        }
        assert_eq!(fs::read_dir(home.join(".local/bin")).unwrap().count(), 2);
        let receipt = home.join(".local/state/task-workspaces/installer-command");
        assert_eq!(fs::read_to_string(receipt).unwrap(), "tasks\n");
    }
    let unit = home.join(".config/systemd/user/task-workspaces.service");
    let unit = fs::read_to_string(unit).unwrap();
    assert!(unit.contains(&format!(
        "ExecStart=\"{}/.local/bin/tws\" _watch\n",
        home.display()
    )));
    eprintln!("None");
}

/// Register the extension by setting only when GNOME cannot enable it yet.
/// Parameters: none.
/// Returns: None; covers empty, typed-empty, populated and already registered lists.
#[test]
fn extension_registration() {
    eprintln!("parameters=none");
    let root = fixture();
    for (current, expected) in [
        ("[]", Some("['task-workspaces@local']")),
        ("@as []", Some("['task-workspaces@local']")),
        ("['a@b']", Some("['a@b', 'task-workspaces@local']")),
        ("['task-workspaces@local']", None),
    ] {
        let fakes = [
            ("FAKE_FAIL", "gnome-extensions"),
            ("FAKE_EXTENSIONS", current),
            ("FAKE_BINDING", "'<Super>F9'"),
        ];
        let (output, calls) = install(root.path(), ["tws", "", "0"], &fakes);
        assert!(output.status.success(), "{current}: {output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains("registered for next login"));
        let set = calls.lines().find_map(|line| {
            line.strip_prefix("gsettings set org.gnome.shell enabled-extensions ")
        });
        assert_eq!(set, expected, "{current}");
        assert!(calls.ends_with(
            "systemctl --user daemon-reload\nsystemctl --user enable task-workspaces.service\nsystemctl --user restart task-workspaces.service\n"
        ));
    }
    eprintln!("None");
}

/// Assign the launcher only when it is requested or still unassigned.
/// Parameters: none.
/// Returns: None; covers default, retained, disabled and explicitly chosen shortcuts.
#[test]
fn launcher_selection() {
    eprintln!("parameters=none");
    let root = fixture();
    for (hotkey, binding, assigned) in [
        ("", "''", true),
        ("", "'<Super>F9'", false),
        ("none", "''", false),
        ("Super+F8", "'<Super>F9'", true),
    ] {
        let fakes = [("FAKE_EXTENSIONS", "[]"), ("FAKE_BINDING", binding)];
        let (output, calls) = install(root.path(), ["tws", hotkey, "0"], &fakes);
        assert!(output.status.success(), "{hotkey} {binding}: {output:?}");
        let (_, after) = calls.split_once(LAUNCHER_READ).unwrap();
        let configured = after.lines().nth(1).unwrap().starts_with("gsettings");
        assert_eq!(configured, assigned, "{hotkey} {binding}: {calls}");
    }
    eprintln!("None");
}

/// Reject malformed operands before any file is written and report service failures.
/// Parameters: none.
/// Returns: None; also checks that a failed activation leaves no receipt.
#[test]
fn rejected_requests_and_failed_service() {
    eprintln!("parameters=none");
    let root = fixture();
    let home = root.path().join("home");
    for operands in [
        ["", "", "1"],
        ["../tws", "", "1"],
        ["-tws", "", "1"],
        ["tws", "", "yes"],
    ] {
        let (output, _) = install(root.path(), operands, &[]);
        assert!(!output.status.success(), "{operands:?}");
        assert_eq!(fs::read_dir(&home).unwrap().count(), 0, "{operands:?}");
    }
    let missing = Command::new(env!("CARGO_BIN_EXE_tws"))
        .args(["_install", "/source"])
        .env("HOME", &home)
        .output()
        .unwrap();
    assert!(!missing.status.success());
    let fakes = [
        ("FAKE_FAIL", "systemctl"),
        ("FAKE_EXTENSIONS", "[]"),
        ("FAKE_BINDING", "'<Super>F9'"),
    ];
    let (output, _) = install(root.path(), ["tws", "", "0"], &fakes);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("systemctl"));
    assert!(!home.join(".local/state/task-workspaces").exists());
    eprintln!("None");
}
