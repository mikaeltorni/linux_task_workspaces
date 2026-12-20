use crate::{home, text, Result};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::Path;
use std::process::Command;

/// Execute a tmux control command on an explicit socket.
/// Parameters: socket - server path; args - literal control operands.
/// Returns: command stdout or the tmux error.
pub(crate) fn run(socket: &str, args: &[&str]) -> Result<String> {
    eprintln!("socket={socket}, args={args:?}");
    let mut attempts = 0;
    let p = loop {
        let output = Command::new("tmux")
            .args(["-S", socket])
            .args(args)
            .output()?;
        if args.first() == Some(&"new-session")
            && String::from_utf8_lossy(&output.stderr).contains("server exited unexpectedly")
            && attempts < 3
        {
            attempts += 1;
            std::thread::sleep(std::time::Duration::from_millis(50));
        } else {
            break output;
        }
    };
    if !p.status.success() {
        return Err(String::from_utf8_lossy(&p.stderr).into_owned().into());
    }
    let result = Ok(String::from_utf8(p.stdout)?);
    eprintln!("{result:?}");
    result
}

/// Test process ancestry using the kernel process tree.
/// Parameters: pid - candidate process; parent - required ancestor.
/// Returns: whether the candidate descends from the ancestor.
pub(crate) fn ancestor(mut pid: u32, parent: u32) -> bool {
    eprintln!("pid={pid}, parent={parent}");
    for _ in 0..64 {
        if pid == parent {
            eprintln!("true");
            return true;
        }
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
            eprintln!("false");
            return false;
        };
        let Some(rest) = stat.rsplit_once(')') else {
            eprintln!("false");
            return false;
        };
        let Some(next) = rest
            .1
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok())
        else {
            eprintln!("false");
            return false;
        };
        pid = next;
        if pid <= 1 {
            break;
        }
    }
    eprintln!("false");
    false
}

/// Discover socket options in a tmux client's raw argument vector.
/// Parameters: argv - process arguments; root - client TMUX_TMPDIR; cwd - client working directory; uid - client owner.
/// Returns: the explicitly selected socket path, if one was supplied.
fn argument_socket(argv: &[String], root: &Path, cwd: &Path, uid: u32) -> Option<String> {
    eprintln!("argv={argv:?}, root={root:?}, cwd={cwd:?}, uid={uid}");
    let mut selected = None;
    let mut args = argv.iter().skip(1);
    while let Some(arg) = args.next() {
        if ["-f", "-T", "-c"].contains(&arg.as_str()) {
            args.next();
            continue;
        }
        let option = if arg == "-S" || arg == "-L" {
            args.next().map(|value| (&arg[..], &value[..]))
        } else if let Some(value) = arg.strip_prefix("-S") {
            Some(("-S", value))
        } else {
            arg.strip_prefix("-L").map(|value| ("-L", value))
        };
        if let Some((flag, value)) = option {
            let socket = if flag == "-L" {
                root.join(format!("tmux-{uid}")).join(value)
            } else if Path::new(value).is_absolute() {
                Path::new(value).to_path_buf()
            } else {
                cwd.join(value)
            };
            selected = Some(socket.to_string_lossy().into_owned());
        }
        if !arg.starts_with('-') {
            break;
        }
    }
    eprintln!("{selected:?}");
    selected
}

/// Find sockets used by this terminal's own tmux client descendants.
/// Parameters: pid - terminal process ancestor; uid - current user's identity.
/// Returns: discovered client socket paths, independent of ACC and the caller's environment.
fn descendant_sockets(pid: u32, uid: u32) -> Result<BTreeSet<String>> {
    eprintln!("pid={pid}, uid={uid}");
    let mut sockets = BTreeSet::new();
    for entry in fs::read_dir("/proc")?.flatten() {
        let Some(client) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        if !entry.metadata().is_ok_and(|m| m.uid() == uid)
            || !fs::read_link(entry.path().join("exe"))
                .is_ok_and(|p| p.file_name() == Some(std::ffi::OsStr::new("tmux")))
            || !ancestor(client, pid)
        {
            continue;
        }
        let environment = fs::read(entry.path().join("environ")).unwrap_or_default();
        let variable = |name: &str| {
            environment
                .split(|b| *b == 0)
                .filter_map(|v| std::str::from_utf8(v).ok())
                .find_map(|v| v.strip_prefix(name))
        };
        let root = Path::new(variable("TMUX_TMPDIR=").unwrap_or("/tmp"));
        let cwd = fs::read_link(entry.path().join("cwd")).unwrap_or_else(|_| Path::new("/").into());
        let argv: Vec<String> = fs::read(entry.path().join("cmdline"))
            .unwrap_or_default()
            .split(|b| *b == 0)
            .filter(|b| !b.is_empty())
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .collect();
        if let Some(socket) = argument_socket(&argv, root, &cwd, uid) {
            sockets.insert(socket);
        }
        if let Some(tmux) = variable("TMUX=") {
            sockets.insert(tmux.split(',').next().unwrap_or("").into());
        }
    }
    sockets.retain(|socket| {
        fs::metadata(socket).is_ok_and(|m| m.file_type().is_socket() && m.uid() == uid)
    });
    let result = Ok(sockets);
    eprintln!("{result:?}");
    result
}

/// Capture sessions attached beneath a terminal, including explicitly selected sockets.
/// Parameters: pid - terminal process ancestor; zero means no process is available.
/// Returns: full snapshots of its attached tmux sessions, or a discovery error.
pub fn attached_sessions(pid: u32) -> Result<Vec<Value>> {
    eprintln!("pid={pid}");
    if pid == 0 {
        let result = Ok(vec![]);
        eprintln!("{result:?}");
        return result;
    }
    let uid = fs::metadata("/proc/self")?.uid();
    let mut sockets = BTreeSet::new();
    let root = std::env::var("TMUX_TMPDIR").unwrap_or_else(|_| "/tmp".into());
    for base in [root.as_str(), "/tmp"] {
        if let Ok(entries) = fs::read_dir(format!("{base}/tmux-{uid}")) {
            for e in entries.flatten() {
                if e.file_type()?.is_socket() {
                    sockets.insert(e.path().to_string_lossy().into_owned());
                }
            }
        }
    }
    if let Ok(t) = std::env::var("TMUX") {
        sockets.insert(t.split(',').next().unwrap_or("").into());
    }
    sockets.extend(descendant_sockets(pid, uid)?);
    let mut sessions = vec![];
    for socket in sockets {
        if let Ok(clients) = run(
            &socket,
            &["list-clients", "-F", "#{client_pid}|#{session_name}"],
        ) {
            for line in clients.lines() {
                let Some((client, name)) = line.split_once('|') else {
                    continue;
                };
                if client
                    .parse::<u32>()
                    .is_ok_and(|client| ancestor(client, pid))
                    && !sessions
                        .iter()
                        .any(|s: &Value| text(s, "name") == name && text(s, "socket") == socket)
                {
                    sessions.push(snapshot(&socket, name)?);
                }
            }
        }
    }
    let result = Ok(sessions);
    eprintln!("{result:?}");
    result
}

/// Read the windows and panes for an exact tmux session.
/// Parameters: socket - server path; name - session name.
/// Returns: the session layout and pane metadata.
pub fn snapshot(socket: &str, name: &str) -> Result<Value> {
    eprintln!("socket={socket}, name={name}");
    let mut windows = vec![];
    let exact = format!("={name}");
    for line in run(
        socket,
        &[
            "list-windows",
            "-t",
            &exact,
            "-F",
            "#{window_id}|#{window_index}|#{window_layout}|#{window_active}|#{window_name}",
        ],
    )?
    .lines()
    {
        // tmux can sanitize control characters in formats. Keep the free-text
        // name last so a printable separator can also appear in the name.
        let fields: Vec<_> = line.splitn(5, '|').collect();
        let [window_id, index, layout, active, window_name] = fields.as_slice() else {
            return Err("Unexpected tmux window output".into());
        };
        let mut panes = vec![];
        for pane in run(
            socket,
            &[
                "list-panes",
                "-t",
                window_id,
                "-F",
                "#{pane_id}|#{pane_active}|#{pane_current_path}",
            ],
        )?
        .lines()
        {
            let fields: Vec<_> = pane.splitn(3, '|').collect();
            let [pane_id, active, cwd] = fields.as_slice() else {
                return Err("Unexpected tmux pane output".into());
            };
            let command = run(
                socket,
                &[
                    "display-message",
                    "-p",
                    "-t",
                    pane_id,
                    "#{pane_current_command}",
                ],
            )?;
            panes.push(json!({
                "cwd": cwd,
                "command": command.trim_end_matches('\n'),
                "active": *active == "1",
            }));
        }
        windows.push(json!({
            "index": index.parse::<u32>()?,
            "name": window_name,
            "layout": layout,
            "active": *active == "1",
            "panes": panes,
        }));
    }
    let result = json!({"socket":socket,"name":name,"windows":windows});
    eprintln!("{result}");
    Ok(result)
}

/// Decide whether the saved session must be (re)created, killing a fresh empty one first.
/// Parameters: socket - tmux server; exact - exact session target; session - saved session descriptor.
/// Returns: true when restore should proceed, false when a live session is preserved.
fn session_needs_restore(socket: &str, exact: &str, session: &Value) -> Result<bool> {
    if run(socket, &["has-session", "-t", exact]).is_err() {
        return Ok(true);
    }
    if session["replace_empty"] == true && fresh_empty(session)? {
        run(socket, &["kill-session", "-t", exact])?;
        return Ok(true);
    }
    eprintln!("Ok(())");
    Ok(false)
}

/// Resolve the working directory of a saved pane, falling back to the user home.
/// Parameters: home - user home path; p - saved pane descriptor.
/// Returns: the pane's existing cwd, or the home directory.
fn pane_cwd(home: &Path, p: &Value) -> String {
    let d = text(p, "cwd");
    if Path::new(d).is_dir() {
        d.to_string()
    } else {
        home.to_string_lossy().into_owned()
    }
}

/// Recreate one saved window with its panes and restore its layout, selection and index.
/// Parameters: socket - tmux server; exact - exact session target; name - session name; i - zero-based window position; w - saved window descriptor; panes - saved panes of the window.
/// Returns: the new window ID when the window is the active one, or None.
fn restore_window(
    socket: &str,
    exact: &str,
    name: &str,
    i: usize,
    w: &Value,
    panes: &[Value],
) -> Result<Option<String>> {
    if panes.is_empty() {
        return Ok(None);
    }
    let home = home();
    let cwd = pane_cwd(&home, &panes[0]);
    let wid = if i == 0 {
        create_pane(
            socket,
            &[
                "new-session",
                "-d",
                "-P",
                "-F",
                "#{window_id}",
                "-s",
                name,
                "-n",
                text(w, "name"),
                "-c",
                &cwd,
            ],
            &panes[0],
        )?
    } else {
        create_pane(
            socket,
            &[
                "new-window",
                "-d",
                "-P",
                "-F",
                "#{window_id}",
                "-t",
                &format!("{exact}:"),
                "-n",
                text(w, "name"),
                "-c",
                &cwd,
            ],
            &panes[0],
        )?
    };
    let wid = wid.trim();
    let index = w["index"].as_u64().ok_or("Invalid tmux window index")?;
    let current_index = run(
        socket,
        &["display-message", "-p", "-t", wid, "#{window_index}"],
    )?;
    if current_index.trim().parse::<u64>()? != index {
        run(
            socket,
            &["move-window", "-s", wid, "-t", &format!("{exact}:{index}")],
        )?;
    }
    for p in &panes[1..] {
        create_pane(
            socket,
            &["split-window", "-d", "-t", wid, "-c", &pane_cwd(&home, p)],
            p,
        )?;
        run(socket, &["select-layout", "-t", wid, "tiled"])?;
    }
    let _ = run(socket, &["select-layout", "-t", wid, text(w, "layout")]);
    let ids = run(socket, &["list-panes", "-t", wid, "-F", "#{pane_id}"])?;
    for (p, id) in panes.iter().zip(ids.lines()) {
        if p["active"] == true {
            run(socket, &["select-pane", "-t", id])?;
        }
    }
    Ok(if w["active"] == true {
        Some(wid.into())
    } else {
        None
    })
}

/// Restore a missing session with saved pane replay helpers, preserving active sessions.
/// Parameters: session - saved structure and optional durable pane descriptors.
/// Returns: successful creation or reuse of the saved session.
pub fn restore(session: &Value) -> Result<()> {
    eprintln!("session={session}");
    let socket = text(session, "socket");
    let name = text(session, "name");
    let exact = format!("={name}");
    if !session_needs_restore(socket, &exact, session)? {
        return Ok(());
    }
    if let Some(parent) = Path::new(socket).parent() {
        fs::create_dir_all(parent)?;
    }
    let mut active = String::new();
    for (i, w) in session["windows"]
        .as_array()
        .ok_or("Invalid tmux windows")?
        .iter()
        .enumerate()
    {
        let panes = w["panes"].as_array().ok_or("Invalid tmux panes")?;
        if let Some(wid) = restore_window(socket, &exact, name, i, w, panes)? {
            active = wid;
        }
    }
    if !active.is_empty() {
        run(socket, &["select-window", "-t", &active])?;
    }
    eprintln!("Ok(())");
    Ok(())
}

/// Append native replay arguments when creating a saved pane.
/// Parameters: socket - server path; args - tmux creation operands; pane - saved pane descriptor.
/// Returns: command stdout or a creation error.
fn create_pane(socket: &str, args: &[&str], pane: &Value) -> Result<String> {
    eprintln!("socket={socket}, args={args:?}, pane={pane}");
    let mut argv: Vec<String> = args.iter().map(|s| (*s).into()).collect();
    if let Some(path) = pane["restore"].as_str() {
        argv.extend([
            crate::continuity::executable()?
                .to_string_lossy()
                .into_owned(),
            "_restore-pane".into(),
            path.into(),
        ]);
    }
    let result = run(socket, &argv.iter().map(String::as_str).collect::<Vec<_>>());
    eprintln!("{result:?}");
    result
}

/// Recognize a single fresh idle shell created before the checkpoint is restored.
/// Parameters: session - checkpoint carrying the previous server identity.
/// Returns: whether replacement is safe without discarding active work.
fn fresh_empty(session: &Value) -> Result<bool> {
    eprintln!("session={session}");
    let socket = text(session, "socket");
    let target = format!("={}", text(session, "name"));
    if crate::continuity::epoch(socket, &target)? == text(session, "epoch") {
        eprintln!("false");
        return Ok(false);
    }
    let panes = run(
        socket,
        &[
            "list-panes",
            "-s",
            "-t",
            &target,
            "-F",
            "#{pane_pid}|#{history_size}|#{pane_current_command}|#{@tws-record-path}",
        ],
    )?;
    let fields: Vec<_> = panes.trim_end_matches('\n').splitn(4, '|').collect();
    let result = if panes.lines().count() != 1
        || fields.len() != 4
        || fields[1] != "0"
        || !fields[3].is_empty()
        || !["bash", "zsh", "fish", "sh"].contains(&fields[2])
    {
        false
    } else {
        let pid = fields[0].parse::<u32>()?;
        let mut content = String::new();
        let mut children = String::new();
        for _ in 0..20 {
            children =
                fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")).unwrap_or_default();
            content = run(socket, &["capture-pane", "-p", "-t", &format!("{target}:")])?;
            if !content.trim().is_empty() && children.trim().is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        children.trim().is_empty()
            && content.lines().filter(|s| !s.trim().is_empty()).count() <= 4
            && content.trim_end().ends_with(['$', '#', '%', '>'])
    };
    eprintln!("{result:?}");
    Ok(result)
}
