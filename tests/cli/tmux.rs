use super::support::{call, Desktop};
use linux_task_workspaces::{Bridge, Result, Store};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::path::Path;
use std::process::{Child, Command};

/// Run one command against the isolated test tmux server and require success.
/// Parameters: s - test socket path; args - tmux operands.
/// Returns: the command stdout, asserting on a failed status.
fn tmux_cmd(s: &str, args: &[&str]) -> String {
    eprintln!("s={s}, args={args:?}");
    let p = Command::new("tmux")
        .args(["-S", s, "-f", "/dev/null"])
        .args(args)
        .output()
        .unwrap();
    assert!(p.status.success(), "{}", String::from_utf8_lossy(&p.stderr));
    String::from_utf8(p.stdout).unwrap()
}

/// Close only the isolated server owned by this test.
/// Parameters: none.
/// Returns: None.
struct TestServer(std::path::PathBuf);
impl Drop for TestServer {
    /// Kill the isolated test server when the guard drops.
    /// Parameters: self - test socket guard.
    /// Returns: None.
    fn drop(&mut self) {
        eprintln!("self={self:p}");
        let _ = Command::new("tmux")
            .arg("-S")
            .arg(&self.0)
            .arg("kill-server")
            .output();
        eprintln!("None");
    }
}

/// Seed the backup session and verify restore of the default window index zero.
/// Parameters: s - test socket path; working_directory - pane working directory; window_name - first window name.
/// Returns: None.
fn restore_default_index(s: &str, working_directory: &Path, window_name: &str) {
    eprintln!("s={s}, working_directory={working_directory:?}, window_name={window_name}");
    tmux_cmd(
        s,
        &[
            "new-session",
            "-d",
            "-s",
            "backup",
            "-n",
            window_name,
            "-c",
            working_directory.to_str().unwrap(),
        ],
    );
    tmux_cmd(
        s,
        &[
            "split-window",
            "-d",
            "-t",
            "backup",
            "-c",
            working_directory.to_str().unwrap(),
        ],
    );
    // The default window index zero must also restore successfully.
    let default_snapshot = linux_task_workspaces::tmux::snapshot(s, "backup").unwrap();
    tmux_cmd(s, &["kill-session", "-t", "backup"]);
    linux_task_workspaces::tmux::restore(&default_snapshot).unwrap();
    let restored = linux_task_workspaces::tmux::snapshot(s, "backup").unwrap();
    assert_eq!(restored["windows"][0]["index"], 0);
    assert_eq!(restored["windows"][0]["name"], window_name);
    assert_eq!(
        restored["windows"][0]["panes"][0]["cwd"],
        working_directory.to_str().unwrap()
    );
}

/// Build a session with window-numbering gaps and return its snapshot plus pane PIDs.
/// Parameters: s - test socket path; temp - test temporary directory; working_directory - pane working directory.
/// Returns: the session snapshot with gaps and the pane PID baseline.
fn snapshot_session_structure(s: &str, temp: &Path, working_directory: &Path) -> (Value, String) {
    eprintln!("s={s}, temp={temp:?}, working_directory={working_directory:?}");
    // Session structure includes gaps in window numbering and the active window.
    tmux_cmd(s, &["move-window", "-s", "backup:0", "-t", "backup:3"]);
    tmux_cmd(
        s,
        &[
            "new-window",
            "-d",
            "-t",
            "backup:7",
            "-n",
            "upload",
            "-c",
            temp.to_str().unwrap(),
        ],
    );
    let snapshot = linux_task_workspaces::tmux::snapshot(s, "backup").unwrap();
    assert_eq!(snapshot["windows"][0]["panes"].as_array().unwrap().len(), 2);
    assert_eq!(
        snapshot["windows"][0]["panes"][0]["cwd"],
        working_directory.to_str().unwrap()
    );
    let before = tmux_cmd(s, &["list-panes", "-t", "backup", "-F", "#{pane_pid}"]);
    (snapshot, before)
}

/// Desktop fixture backed by a real attached tmux client.
/// Parameters: none.
/// Returns: None.
struct SessionDesktop {
    client: Child,
    actions: RefCell<Vec<Value>>,
}
impl Drop for SessionDesktop {
    /// Release the test's headless tmux client.
    /// Parameters: self - client and recorded desktop actions.
    /// Returns: None.
    fn drop(&mut self) {
        eprintln!("self={self:p}");
        let _ = self.client.kill();
        let _ = self.client.wait();
        eprintln!("None");
    }
}
impl Bridge for SessionDesktop {
    /// Associate the first simulated terminal with a real attached client.
    /// Parameters: self - isolated attached client.
    /// Returns: a desktop snapshot containing one tmux terminal and one GUI app.
    fn snapshot(&self) -> Result<Value> {
        eprintln!("self={self:p}");
        let mut state = Desktop::new().snapshot()?;
        state["windows"][0]["pid"] = json!(self.client.id());
        state["windows"][0]["class"] = json!("kitty");
        state["windows"][0]["app"] = json!("kitty.desktop");
        let result = Ok(state);
        eprintln!("{result:?}");
        result
    }
    /// Record simulated placement without manipulating actual windows.
    /// Parameters: self - action fixture; action - requested GNOME mutation.
    /// Returns: a successful bridge acknowledgement.
    fn action(&self, action: Value) -> Result<Value> {
        eprintln!("self={self:p}, action={action}");
        self.actions.borrow_mut().push(action);
        let result = Ok(json!({"ok":true}));
        eprintln!("{result:?}");
        result
    }
    /// Suppress external shortcut changes in the isolated test.
    /// Parameters: self - bridge fixture; id - task; role - shortcut role; chord - key; command - launch argv.
    /// Returns: a successful binding acknowledgement.
    fn bind(&self, id: &str, role: &str, chord: &str, command: &[String]) -> Result<()> {
        eprintln!("self={self:p}, id={id}, role={role}, chord={chord}, command={command:?}");
        let result = Ok(());
        eprintln!("{result:?}");
        result
    }
    /// Fail safely if a regression tries to launch a GUI.
    /// Parameters: self - isolated bridge; argv - attempted launch.
    /// Returns: a rejected launch error.
    fn launch(&self, argv: &[String]) -> Result<()> {
        eprintln!("self={self:p}, argv={argv:?}");
        Err("Unexpected GUI launch in tmux regression".into())
    }
}

/// Attach a headless client to the backup session and wait until it is listed.
/// Parameters: s - test socket path.
/// Returns: the spawned client process handle.
fn spawn_attached_client(s: &str) -> Child {
    eprintln!("s={s}");
    let client = Command::new("script")
        .args([
            "-q",
            "-c",
            &format!("tmux -S '{s}' attach-session -t '=backup'"),
            "/dev/null",
        ])
        .env_remove("TMUX")
        .env("TERM", "xterm-256color")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    while tmux_cmd(s, &["list-clients", "-F", "#{client_pid}"])
        .trim()
        .is_empty()
    {
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    client
}

/// Assert the startup maintenance placement actions recorded by the bridge.
/// Parameters: actions - recorded desktop actions.
/// Returns: None.
fn assert_startup_actions(actions: &[Value]) {
    eprintln!("actions={actions:?}");
    assert_eq!(
        actions
            .iter()
            .filter(|a| a["op"] == "place" && a["workspace"] == 2)
            .count(),
        1,
        "only the ordinary application still needs placement during maintenance"
    );
    assert!(!actions
        .iter()
        .any(|a| a["op"] == "place" && a["id"] == "42"));
    assert!(actions
        .iter()
        .any(|a| a["op"] == "place" && a["id"] == "43"));
    assert!(!actions.iter().any(|a| a["op"] == "focus"));
}

/// Assert a live restore keeps the attached panes' processes and window layout.
/// Parameters: s - test socket path; before - pane PID baseline; snapshot - live snapshot to restore.
/// Returns: None.
fn assert_live_restore_preserves(s: &str, before: &str, snapshot: &Value) {
    eprintln!("s={s}, before={before}, snapshot={snapshot}");
    let live = linux_task_workspaces::tmux::snapshot(s, "backup").unwrap();
    assert_eq!(live["windows"], snapshot["windows"]);
    linux_task_workspaces::tmux::restore(snapshot).unwrap();
    assert_eq!(
        tmux_cmd(s, &["list-panes", "-t", "backup", "-F", "#{pane_pid}"]),
        before
    );
}

/// Assert a full restore from a killed session recreates the saved structure.
/// Parameters: s - test socket path; snapshot - saved session structure; window_name - first window name.
/// Returns: None.
fn assert_full_restore(s: &str, snapshot: &Value, window_name: &str) {
    eprintln!("s={s}, snapshot={snapshot}, window_name={window_name}");
    tmux_cmd(s, &["kill-session", "-t", "backup"]);
    linux_task_workspaces::tmux::restore(snapshot).unwrap();
    let restored = linux_task_workspaces::tmux::snapshot(s, "backup").unwrap();
    assert_eq!(restored["windows"][0]["panes"].as_array().unwrap().len(), 2);
    assert_eq!(restored["windows"][0]["name"], window_name);
    assert_eq!(restored["windows"][0]["index"], 3);
    assert_eq!(restored["windows"][1]["index"], 7);
    assert_eq!(restored["windows"][1]["name"], "upload");
    assert_eq!(restored["windows"][0]["active"], true);
}

/// Check real tmux structure, printable fields, process reuse and startup placement.
/// Parameters: none.
/// Returns: None.
#[test]
fn tmux_contract() {
    eprintln!("parameters=none");
    let temp = tempfile::tempdir().unwrap();
    let working_directory = temp.path().join("build | work");
    std::fs::create_dir(&working_directory).unwrap();
    let window_name = "build | notes";
    let socket = temp.path().join("tmux");
    let _server = TestServer(socket.clone());
    let s = socket.to_str().unwrap();
    restore_default_index(s, &working_directory, window_name);
    let (_structure, before) = snapshot_session_structure(s, temp.path(), &working_directory);
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let client = spawn_attached_client(s);
    let desktop = SessionDesktop {
        client,
        actions: RefCell::new(vec![]),
    };
    // Attaching a real client resizes panes; compare against that live baseline.
    let snapshot = linux_task_workspaces::tmux::snapshot(s, "backup").unwrap();
    call(&["create", "backup"], &store, &desktop).unwrap();
    let profile: Value =
        serde_json::from_str(&call(&["backup", "show"], &store, &desktop).unwrap()).unwrap();
    assert_eq!(profile["windows"][0]["tmux"][0]["name"], "backup");
    call(
        &["configure", "backup", "--workspace", "3"],
        &store,
        &desktop,
    )
    .unwrap();
    call(
        &["configure", "backup", "--mode", "always"],
        &store,
        &desktop,
    )
    .unwrap();
    desktop.actions.borrow_mut().clear();
    call(&["_startup"], &store, &desktop).unwrap();
    assert_startup_actions(&desktop.actions.borrow());
    assert_eq!(
        tmux_cmd(s, &["list-panes", "-t", "backup", "-F", "#{pane_pid}"]),
        before
    );
    assert_live_restore_preserves(s, &before, &snapshot);
    assert_full_restore(s, &snapshot, window_name);
    tmux_cmd(s, &["kill-server"]); // only this isolated test socket
    eprintln!("None");
}
