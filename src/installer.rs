//! Post-build installation: runtime files, systemd unit, GNOME activation and receipt.
use crate::{home, Result};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

const EXTENSION_ID: &str = "task-workspaces@local";
const EXTENSION_FILES: [&str; 3] = ["extension.js", "geometry.js", "metadata.json"];
const SERVICE: &str = "task-workspaces.service";
const LAUNCHER_SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/tws-configuration-launcher/";
const DEFAULT_HOTKEY: &str = "Control+Alt+Super+W";

/// Validated inputs that `install.sh` passes to the private `_install` entrypoint.
#[derive(Debug)]
pub struct Request {
    source: PathBuf,
    binary: PathBuf,
    command: String,
    hotkey: String,
    offline: bool,
}

/// Convert the private installer operands into one typed request.
/// Parameters: args - source directory, binary, command name, launcher hotkey and offline flag.
/// Returns: the request, or an operand-count, command-name or flag error.
pub fn parse(args: &[&str]) -> Result<Request> {
    eprintln!("args={args:?}");
    let [source, binary, command, hotkey, offline] = args else {
        return Err("Usage: tws _install SOURCE BINARY COMMAND HOTKEY OFFLINE".into());
    };
    let valid_name = command.starts_with(|c: char| c.is_ascii_alphabetic())
        && command
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-');
    if !valid_name {
        return Err("Invalid TW_COMMAND".into());
    }
    let offline = match *offline {
        "0" => false,
        "1" => true,
        _ => return Err("OFFLINE must be 0 or 1".into()),
    };
    let result = Request {
        source: source.into(),
        binary: binary.into(),
        command: command.to_string(),
        hotkey: hotkey.to_string(),
        offline,
    };
    eprintln!("{result:?}");
    Ok(result)
}

/// Install the runtime for the current user, activate it unless offline, and record it.
/// Parameters: request - validated installation inputs.
/// Returns: success after the receipt is saved, or the first file or desktop error.
pub fn install(request: &Request) -> Result<()> {
    eprintln!("request={request:?}");
    let home = home();
    if !home.is_absolute() {
        return Err("Installation needs an absolute HOME".into());
    }
    install_runtime(request, &home)?;
    write_file(
        &home.join(".config/systemd/user").join(SERVICE),
        service_unit(&home).as_bytes(),
        0o644,
    )?;
    if !request.offline {
        activate(&home.join(".local/bin").join(&request.command), request)?;
    }
    println!("Installed {}/.local/bin/tws", home.display());
    write_file(
        &home.join(".local/state/task-workspaces/installer-command"),
        format!("{}\n", request.command).as_bytes(),
        0o600,
    )?;
    eprintln!("()");
    Ok(())
}

/// Copy the GNOME bridge and install the binary under its default and chosen names.
/// Parameters: request - source files and command name; home - target home directory.
/// Returns: success after every file is in place, or a filesystem error.
fn install_runtime(request: &Request, home: &Path) -> Result<()> {
    eprintln!("request={request:?}, home={home:?}");
    let extension = home
        .join(".local/share/gnome-shell/extensions")
        .join(EXTENSION_ID);
    fs::create_dir_all(&extension)?;
    for name in EXTENSION_FILES {
        let content = fs::read(request.source.join("extension").join(name))?;
        fs::write(extension.join(name), content)?;
    }
    let binary = fs::read(&request.binary)?;
    let bin = home.join(".local/bin");
    write_file(&bin.join("tws"), &binary, 0o755)?;
    if request.command != "tws" {
        write_file(&bin.join(&request.command), &binary, 0o755)?;
    }
    eprintln!("()");
    Ok(())
}

/// Replace one file by rename, so a running copy of the binary is never overwritten.
/// Parameters: path - destination; content - complete bytes; mode - exact permission bits.
/// Returns: success after replacement, or a filesystem error with no temporary file left.
fn write_file(path: &Path, content: &[u8], mode: u32) -> Result<()> {
    eprintln!("path={path:?}, bytes={}, mode={mode:o}", content.len());
    let parent = path.parent().ok_or("Installation path has no parent")?;
    let name = path.file_name().ok_or("Installation path has no name")?;
    fs::create_dir_all(parent)?;
    let temporary = parent.join(format!(
        ".{}-{}",
        name.to_string_lossy(),
        std::process::id()
    ));
    let written = (|| -> std::io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&temporary)?;
        file.write_all(content)?;
        file.set_permissions(fs::Permissions::from_mode(mode))?;
        drop(file);
        fs::rename(&temporary, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    eprintln!("{written:?}");
    written.map_err(|error| format!("Cannot install {}: {error}", path.display()).into())
}

/// Render the installer-owned systemd user unit.
/// Parameters: home - target home directory that holds the installed binary.
/// Returns: the complete unit text.
fn service_unit(home: &Path) -> String {
    eprintln!("home={home:?}");
    let tws = home.join(".local/bin/tws");
    let tws = tws.display();
    let result = format!(
        r#"[Unit]
Description=Keep named task workspaces and always-on windows available
After=graphical-session.target
PartOf=graphical-session.target
[Service]
ExecStart="{tws}" _watch
ExecStop="{tws}" _checkpoint-all
KillMode=process
Restart=on-failure
RestartSec=10
[Install]
WantedBy=graphical-session.target
"#
    );
    eprintln!("{result:?}");
    result
}

/// Register the extension, assign the launcher shortcut and restart the user service.
/// Parameters: installed - installed command path; request - chosen launcher hotkey.
/// Returns: success after activation, or the first required command that failed.
fn activate(installed: &Path, request: &Request) -> Result<()> {
    eprintln!("installed={installed:?}, request={request:?}");
    if !succeeds(Command::new("gnome-extensions").args(["enable", EXTENSION_ID])) {
        let current = read_setting("org.gnome.shell", "enabled-extensions")?;
        if let Some(updated) = with_extension(&current) {
            require(Command::new("gsettings").args([
                "set",
                "org.gnome.shell",
                "enabled-extensions",
                &updated,
            ]))?;
        }
        println!("Extension registered for next login; GNOME will discover it after logout/login on Wayland.");
    }
    require(Command::new("gsettings").args(["get", "org.gnome.shell", "enabled-extensions"]))?;
    let current = read_setting(LAUNCHER_SCHEMA, "binding").unwrap_or_default();
    if let Some(hotkey) = launcher_hotkey(&request.hotkey, &current) {
        // The installed command must bind its own path, so it runs as a child process.
        if !succeeds(Command::new(installed).args(["configure", "--launcher", hotkey])) {
            println!("Configuration shortcut unavailable; choose one with: tws configure --launcher HOTKEY");
        }
    }
    for args in [
        &["daemon-reload"][..],
        &["enable", SERVICE],
        &["restart", SERVICE],
    ] {
        require(Command::new("systemctl").arg("--user").args(args))?;
    }
    eprintln!("()");
    Ok(())
}

/// Choose the launcher shortcut without replacing one the user already has.
/// Parameters: requested - TW_CONFIG_HOTKEY or empty; current - GVariant text of the binding.
/// Returns: the shortcut to assign, or None to leave the current setting alone.
fn launcher_hotkey<'a>(requested: &'a str, current: &str) -> Option<&'a str> {
    eprintln!("requested={requested:?}, current={current:?}");
    let result = match requested {
        "none" => None,
        "" => (current == "''").then_some(DEFAULT_HOTKEY),
        chosen => Some(chosen),
    };
    eprintln!("{result:?}");
    result
}

/// Append the extension to GNOME's enabled list.
/// Parameters: current - GVariant string array from gsettings.
/// Returns: the updated array, or None when the extension is already listed.
fn with_extension(current: &str) -> Option<String> {
    eprintln!("current={current:?}");
    let entry = format!("'{EXTENSION_ID}'");
    let result = if current.contains(&entry) {
        None
    } else if matches!(current, "[]" | "@as []") {
        Some(format!("[{entry}]"))
    } else {
        let head = current.strip_suffix(']').unwrap_or(current);
        Some(format!("{head}, {entry}]"))
    };
    eprintln!("{result:?}");
    result
}

/// Read one GNOME setting.
/// Parameters: schema - schema with optional path; key - setting name.
/// Returns: trimmed GVariant text, or a launch or gsettings error.
fn read_setting(schema: &str, key: &str) -> Result<String> {
    eprintln!("schema={schema:?}, key={key:?}");
    let output = Command::new("gsettings")
        .args(["get", schema, key])
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    let result = String::from_utf8(output.stdout)?.trim().to_owned();
    eprintln!("{result:?}");
    Ok(result)
}

/// Run an optional desktop command with the caller's output streams.
/// Parameters: command - executable and literal arguments.
/// Returns: whether it launched and exited successfully.
fn succeeds(command: &mut Command) -> bool {
    eprintln!("command={command:?}");
    let result = command.status().is_ok_and(|status| status.success());
    eprintln!("{result}");
    result
}

/// Run a required desktop command with the caller's output streams.
/// Parameters: command - executable and literal arguments.
/// Returns: success, or an error naming the failed command.
fn require(command: &mut Command) -> Result<()> {
    eprintln!("command={command:?}");
    let status = command
        .status()
        .map_err(|error| format!("{command:?}: {error}"))?;
    if !status.success() {
        return Err(format!("{command:?}: {status}").into());
    }
    eprintln!("()");
    Ok(())
}
