//! Capture, match and restore the windows belonging to a saved task.
use crate::{folders, terminals, text, tmux, Bridge, Result};
use serde_json::{json, Value};
use std::fs;
use std::time::{Duration, Instant};

/// Capture task windows while excluding ACC windows and non-tmux terminals.
/// Parameters: snapshot - GNOME windows and monitor metadata; workspace - zero-based source slot.
/// Returns: saved eligible windows and their monitor layout, or a snapshot error.
pub fn capture(snapshot: &Value, workspace: i64) -> Result<Value> {
    eprintln!("snapshot={snapshot}, workspace={workspace}");
    let mut windows = vec![];
    for w in snapshot["windows"]
        .as_array()
        .ok_or("Invalid window snapshot")?
    {
        if w["workspace"].as_i64() != Some(workspace) || w["sticky"] == true {
            continue;
        }
        if terminals::is_acc(w, &[]) {
            continue;
        }
        let mut w = w.clone();
        let sessions = tmux::attached_sessions(w["pid"].as_u64().unwrap_or(0) as u32)?;
        if terminals::is_acc(&w, &sessions) || (sessions.is_empty() && terminals::is_terminal(&w)) {
            continue;
        }
        w["tmux"] = json!(sessions);
        w["launch"] = if let Some(s) = sessions.first() {
            json!([
                "kitty",
                "tmux",
                "-S",
                s["socket"],
                "attach-session",
                "-t",
                format!("={}", text(s, "name"))
            ])
        } else if !text(&w, "app").is_empty() {
            json!(["gtk-launch", w["app"]])
        } else {
            json!([])
        };
        folders::attach(&mut w, &snapshot["folder_locations"]);
        windows.push(w);
    }
    let result = Ok(json!({"windows": windows, "monitors": snapshot["monitors"]}));
    eprintln!("{result:?}");
    result
}

pub fn command_argv(w: &Value) -> Result<Vec<String>> {
    w["launch"]
        .as_array()
        .ok_or("launch must be an argv array")?
        .iter()
        .map(|s| {
            s.as_str()
                .map(str::to_owned)
                .ok_or_else(|| "launch arguments must be strings".into())
        })
        .collect()
}

/// Compare the live identity of two window descriptors.
/// Parameters: left - first window descriptor; right - second window descriptor.
/// Returns: whether both have the same window ID, process and class.
pub(crate) fn same_window(left: &Value, right: &Value) -> bool {
    eprintln!("left={left}, right={right}");
    let result = ["id", "pid", "class"]
        .iter()
        .all(|key| left[*key] == right[*key]);
    eprintln!("{result}");
    result
}

/// Compare stable tmux session identities independently of terminal titles.
/// Parameters: left - first session snapshot; right - second session snapshot.
/// Returns: whether both sessions use the same socket and exact session name.
fn same_session(left: &Value, right: &Value) -> bool {
    eprintln!("left={left}, right={right}");
    let a = text(left, "socket");
    let b = text(right, "socket");
    let result = !a.is_empty()
        && text(left, "name") == text(right, "name")
        && (a == b
            || fs::canonicalize(a)
                .ok()
                .zip(fs::canonicalize(b).ok())
                .is_some_and(|(a, b)| a == b));
    eprintln!("{result}");
    result
}

/// Resolve a saved window using attached session identity for terminals.
/// Parameters: saved - saved window; current - live windows; used - already placed identities; workspace - destination slot.
/// Returns: a reusable eligible window, or None when a launch is needed.
fn matching_window(
    saved: &Value,
    current: &[Value],
    used: &[String],
    workspace: &Value,
) -> Result<Option<Value>> {
    eprintln!("saved={saved}, current={current:?}, used={used:?}, workspace={workspace}");
    let sessions = saved["tmux"].as_array().cloned().unwrap_or_default();
    let candidates: Vec<_> = current
        .iter()
        .filter(|w| {
            !used.iter().any(|id| id == text(w, "id"))
                && w["sticky"] != true
                && !terminals::is_acc(w, &[])
        })
        .collect();
    let found = if sessions.is_empty() {
        candidates
            .iter()
            .find(|w| same_window(w, saved))
            .or_else(|| {
                candidates.iter().find(|w| {
                    w["workspace"] == *workspace
                        && w["class"] == saved["class"]
                        && w["title"] == saved["title"]
                })
            })
            .map(|w| (*w).clone())
    } else {
        let mut eligible = vec![];
        for w in candidates {
            let attached = tmux::attached_sessions(w["pid"].as_u64().unwrap_or(0) as u32)?;
            if !terminals::is_acc(w, &attached)
                && sessions
                    .iter()
                    .any(|saved| attached.iter().any(|actual| same_session(saved, actual)))
            {
                eligible.push(w);
            }
        }
        eligible
            .iter()
            .find(|w| w["id"] == saved["id"] && w["pid"] == saved["pid"])
            .or_else(|| eligible.iter().find(|w| w["workspace"] == *workspace))
            .or_else(|| eligible.first())
            .map(|w| (*w).clone())
    };
    let result = Ok(found);
    eprintln!("{result:?}");
    result
}

/// Bind existing attached clients to their task slot without opening applications.
/// Parameters: profile - task's session/window templates and workspace; bridge - current desktop.
/// Returns: identities moved to the assigned workspace.
pub(crate) fn bind_existing_tmux_windows(
    profile: &Value,
    bridge: &dyn Bridge,
) -> Result<Vec<String>> {
    eprintln!("profile={profile}, bridge={bridge:p}");
    let snapshot = bridge.snapshot()?;
    let mut moved = vec![];
    let templates = profile["windows"]
        .as_array()
        .ok_or("Invalid saved windows")?;
    for w in snapshot["windows"].as_array().ok_or("Invalid snapshot")? {
        if w["workspace"] == profile["workspace"]
            || w["sticky"] == true
            || terminals::is_acc(w, &[])
        {
            continue;
        }
        let attached = tmux::attached_sessions(w["pid"].as_u64().unwrap_or(0) as u32)?;
        if attached.is_empty() || terminals::is_acc(w, &attached) {
            continue;
        }
        let template = templates.iter().find(|saved| {
            let sessions = saved["tmux"].as_array().cloned().unwrap_or_default();
            !terminals::is_acc(saved, &sessions)
                && sessions
                    .iter()
                    .any(|s| attached.iter().any(|a| same_session(s, a)))
        });
        if let Some(saved) = template {
            bridge.action(json!({"op":"place","id":w["id"],"workspace":profile["workspace"],"window":saved,"monitors":profile["monitors"]}))?;
            moved.push(text(w, "id").to_owned());
        }
    }
    let result = Ok(moved);
    eprintln!("{result:?}");
    result
}

/// Launch a saved window and wait until it appears in the live snapshot.
/// Parameters: saved - saved window descriptor; sessions - bound tmux sessions; bridge - desktop operations; current - live windows, updated to the latest snapshot; used - already restored window IDs; workspace - target workspace.
/// Returns: the appeared matching window, or None when the timeout expired.
fn launch_and_find_window(
    saved: &Value,
    sessions: &[Value],
    bridge: &dyn Bridge,
    current: &mut Vec<Value>,
    used: &[String],
    workspace: &Value,
) -> Result<Option<Value>> {
    let before: Vec<String> = current.iter().map(|w| text(w, "id").to_owned()).collect();
    bridge.launch(&command_argv(saved)?)?;
    let timeout = std::env::var("TW_WINDOW_TIMEOUT")
        .unwrap_or_else(|_| "15".into())
        .parse::<u64>()?;
    let start = Instant::now();
    let mut found = None;
    while start.elapsed() < Duration::from_secs(timeout) {
        *current = bridge.snapshot()?["windows"]
            .as_array()
            .ok_or("Invalid snapshot")?
            .clone();
        let appeared: Vec<_> = current
            .iter()
            .filter(|w| !before.iter().any(|id| id == text(w, "id")))
            .cloned()
            .collect();
        found = if sessions.is_empty() {
            appeared
                .iter()
                .find(|w| {
                    w["class"] == saved["class"] && !used.iter().any(|id| id == text(w, "id"))
                })
                .cloned()
        } else {
            matching_window(saved, &appeared, used, workspace)?
        };
        if found.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    Ok(found)
}

/// Restore task windows while leaving correctly bound tmux clients stationary on watcher ticks.
/// Parameters: profile - saved task updated with live identities; bridge - desktop operations; focus - explicitly restore saved geometry and activate the slot, otherwise maintain existing tmux placement.
/// Returns: restored window identities, or a restoration error.
pub fn restore_windows(
    profile: &mut Value,
    bridge: &dyn Bridge,
    focus: bool,
) -> Result<Vec<String>> {
    eprintln!("profile={profile}, bridge={bridge:p}, focus={focus}");
    let mut current = bridge.snapshot()?["windows"]
        .as_array()
        .ok_or("Invalid snapshot")?
        .clone();
    let mut used: Vec<String> = vec![];
    let workspace = profile["workspace"].clone();
    let monitors = profile["monitors"].clone();
    for saved in profile["windows"]
        .as_array_mut()
        .ok_or("Invalid saved windows")?
    {
        let sessions = saved["tmux"].as_array().cloned().unwrap_or_default();
        if terminals::is_acc(saved, &sessions)
            || (sessions.is_empty() && terminals::is_terminal(saved))
        {
            continue;
        }
        for session in saved["tmux"].as_array().unwrap_or(&vec![]) {
            tmux::restore(session)?;
        }
        let mut found = matching_window(saved, &current, &used, &workspace)?;
        let launched = found.is_none();
        if launched {
            found =
                launch_and_find_window(saved, &sessions, bridge, &mut current, &used, &workspace)?;
        }
        let w = found.ok_or_else(|| {
            format!(
                "No window appeared for {}; check its launch command",
                text(saved, "title")
            )
        })?;
        if focus || sessions.is_empty() || launched || w["workspace"] != workspace {
            bridge.action(json!({"op":"place", "id":w["id"], "workspace":workspace, "window":saved, "monitors":monitors}))?;
        }
        used.push(text(&w, "id").into());
        saved["id"] = w["id"].clone();
        saved["pid"] = w["pid"].clone();
    }
    used.extend(bind_existing_tmux_windows(profile, bridge)?);
    if focus {
        bridge.action(json!({"op":"focus", "workspace":workspace}))?;
    }
    let result = Ok(used);
    eprintln!("{result:?}");
    result
}
