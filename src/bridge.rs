//! Desktop bridge: GNOME snapshots and actions, prompts, hotkeys and child processes.
use crate::{chrome, folders, hotkeys, session_environment, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub trait Bridge {
    fn snapshot(&self) -> Result<Value>;
    fn action(&self, action: Value) -> Result<Value>;
    fn prompt(&self, label: &str, default: &str) -> Result<String> {
        hotkeys::prompt(label, default)
    }
    fn bind(&self, id: &str, role: &str, chord: &str, command: &[String]) -> Result<()> {
        hotkeys::bind(id, role, chord, command)
    }
    fn conflicts(&self, chord: &str, id: &str, role: &str) -> Result<Vec<String>> {
        hotkeys::conflicts(chord, id, role)
    }
    /// Launch an application with missing display variables refreshed per child.
    /// Parameters: self - desktop bridge; argv - executable and literal arguments.
    /// Returns: successful process creation, or a launch error.
    fn launch(&self, argv: &[String]) -> Result<()> {
        eprintln!("self={self:p}, argv={argv:?}");
        let result = spawn(argv);
        eprintln!("{result:?}");
        result
    }
}

pub struct Desktop;

impl Desktop {
    fn call(&self, method: &str, action: Option<Value>) -> Result<Value> {
        let bus = zbus::blocking::Connection::session()?;
        let result = if let Some(a) = action {
            bus.call_method(Some("org.gnome.Shell"),
                "/org/gnome/Shell/Extensions/TaskWorkspaces",
                Some("org.gnome.Shell.Extensions.TaskWorkspaces"), method, &(a.to_string(),))
        } else {
            bus.call_method(Some("org.gnome.Shell"),
                "/org/gnome/Shell/Extensions/TaskWorkspaces",
                Some("org.gnome.Shell.Extensions.TaskWorkspaces"), method, &())
        }.map_err(|e| format!("GNOME Task Workspaces bridge unavailable: {e}. Install and enable task-workspaces@local; on Wayland a new extension needs manual logout/login."))?;
        let value: String = result.body().deserialize()?;
        let value: Value = serde_json::from_str(&value)?;
        if let Some(error) = value.get("error") {
            return Err(error.to_string().into());
        }
        Ok(value)
    }
}

impl Bridge for Desktop {
    fn snapshot(&self) -> Result<Value> {
        let mut snapshot = self.call("Snapshot", None)?;
        snapshot["folder_locations"] = folders::nautilus_locations().unwrap_or_else(|_| json!({}));
        snapshot["chrome_sessions"] = json!(chrome::discover(&snapshot));
        Ok(snapshot)
    }
    fn action(&self, action: Value) -> Result<Value> {
        self.call("Action", Some(action))
    }
}

/// Launch saved argv with fresh missing desktop variables for early-login services.
/// Parameters: argv - application executable and literal arguments.
/// Returns: successful child spawn, or an empty-command/process error.
pub fn spawn(argv: &[String]) -> Result<()> {
    eprintln!("argv={argv:?}");
    let (program, args) = argv.split_first().ok_or("Empty launch command")?;
    Command::new(program)
        .args(args)
        .envs(session_environment::missing())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()?;
    eprintln!("Ok(())");
    Ok(())
}

pub fn output(program: &str, args: &[&str]) -> Result<String> {
    let result = Command::new(program).args(args).output()?;
    if !result.status.success() {
        return Err(format!("{program}: {}", String::from_utf8_lossy(&result.stderr)).into());
    }
    Ok(String::from_utf8(result.stdout)?)
}

pub fn home() -> PathBuf {
    Path::new(&std::env::var("HOME").unwrap_or_default()).to_path_buf()
}
