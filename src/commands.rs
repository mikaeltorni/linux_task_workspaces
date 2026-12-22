//! Route `tws` commands to task operations and reconcile saved tasks.
use crate::windows::{bind_existing_tmux_windows, same_window};
use crate::{
    capture, chrome, command_argv, config, continuity, hotkeys, restore_windows, text, Bridge,
    Result, Store,
};
use serde_json::{json, Value};
use std::fs;

pub fn run(args: &[String], store: &Store, bridge: &dyn Bridge) -> Result<String> {
    let readonly = args.is_empty()
        || args == ["--help"]
        || args == ["-h"]
        || args == ["list"]
        || args.get(1).is_some_and(|s| s == "show")
        || args.first().is_some_and(|s| s == "conflicts");
    let _lock = if readonly { None } else { Some(store.lock()?) };
    dispatch(args, store, bridge)
}

/// Run the checkpoint command when the args select one, otherwise report none.
/// Parameters: args - CLI tokens; store - task profiles.
/// Returns: the checkpoint output when the args selected a checkpoint, or None.
fn dispatch_checkpoint(args: &[String], store: &Store) -> Result<Option<String>> {
    let Some(command) = continuity::parse_checkpoint(args)? else {
        return Ok(None);
    };
    let result: Result<String> = match command {
        continuity::CheckpointCommand::All => {
            continuity::all(store)?;
            Ok("Tmux checkpoints saved\n".into())
        }
        continuity::CheckpointCommand::Task(id) => {
            continuity::checkpoint(store, &store.read(&id)?)?;
            Ok(format!("Checkpointed {id}\n"))
        }
    };
    eprintln!("{result:?}");
    Ok(Some(result?))
}

/// Register the global configuration launcher hotkey in GNOME settings.
/// Parameters: store - task profiles; bridge - desktop operations; chord - requested hotkey.
/// Returns: formatted confirmation, or a hotkey conflict error.
fn configure_launcher(store: &Store, bridge: &dyn Bridge, chord: &str) -> Result<String> {
    let normalized = config::check_hotkey(store, bridge, "configuration", "launcher", chord)?;
    let command = hotkeys::terminal(&[
        hotkeys::executable().to_string_lossy().into_owned(),
        "configure".into(),
    ]);
    bridge.bind("configuration", "launcher", &normalized, &command)?;
    Ok(format!("Configuration shortcut: {normalized}\n"))
}

/// Assign the open hotkey of a task and persist the normalized binding.
/// Parameters: store - task profiles; bridge - desktop operations; id - task ID; chord - requested hotkey.
/// Returns: formatted confirmation, or a conflict/storage error.
fn configure_open(store: &Store, bridge: &dyn Bridge, id: &str, chord: &str) -> Result<String> {
    let mut profile = store.read(id)?;
    let normalized = config::check_hotkey(store, bridge, id, "open", chord)?;
    bridge.bind(
        id,
        "open",
        &normalized,
        &[
            hotkeys::executable().to_string_lossy().into_owned(),
            "_activate".into(),
            id.into(),
        ],
    )?;
    profile["open_hotkey"] = json!(normalized);
    store.write(id, &profile)?;
    Ok(format!("Configured {id}: {normalized}\n"))
}

/// Load a task: validate, overlay saved sessions, ensure the workspace, restore windows and checkpoint.
/// Parameters: store - task profiles; bridge - desktop operations; id - task ID.
/// Returns: formatted window count, or a validation/storage/desktop error.
fn load_task(store: &Store, bridge: &dyn Bridge, id: &str) -> Result<String> {
    let mut profile = store.read(id)?;
    config::validate(&profile, id)?;
    continuity::overlay(store, &mut profile, true)?;
    ensure(&profile, bridge)?;
    let result = restore_windows(&mut profile, bridge, true);
    if result.is_err() {
        store.write(id, &profile)?;
    }
    let ids = result?;
    profile["hidden"] = json!(false);
    store.write(id, &profile)?;
    continuity::checkpoint(store, &profile)?;
    Ok(format!("Opened {id}: {} windows\n", ids.len()))
}

/// Set the always/on-demand mode of a task after validating the requested value.
/// Parameters: store - task profiles; id - task ID; mode - requested mode token.
/// Returns: formatted confirmation, or a domain error for an unknown mode.
fn configure_mode(store: &Store, id: &str, mode: &str) -> Result<String> {
    if !["always", "on-demand"].contains(&mode) {
        return Err("Mode must be always or on-demand".into());
    }
    let mut p = store.read(id)?;
    p["mode"] = json!(mode);
    store.write(id, &p)?;
    Ok(format!("{id}: {mode}\n"))
}

/// Set the hide/close action of a task after validating the requested value.
/// Parameters: store - task profiles; id - task ID; action - requested action token.
/// Returns: formatted confirmation, or a domain error for an unknown action.
fn configure_close_action(store: &Store, id: &str, action: &str) -> Result<String> {
    if !["hide", "close"].contains(&action) {
        return Err("Close action must be hide or close".into());
    }
    let mut p = store.read(id)?;
    p["close_action"] = json!(action);
    store.write(id, &p)?;
    Ok(format!("{id}: {action}\n"))
}

/// Assign the hide/close hotkey of a task and persist the normalized binding.
/// Parameters: store - task profiles; bridge - desktop operations; id - task ID; chord - requested hotkey.
/// Returns: formatted confirmation, or a conflict/storage error.
fn configure_close(store: &Store, bridge: &dyn Bridge, id: &str, chord: &str) -> Result<String> {
    let mut p = store.read(id)?;
    let chord = config::check_hotkey(store, bridge, id, "close", chord)?;
    bridge.bind(
        id,
        "close",
        &chord,
        &[
            hotkeys::executable().to_string_lossy().into_owned(),
            "_dismiss".into(),
            id.into(),
        ],
    )?;
    p["close_hotkey"] = json!(chord);
    store.write(id, &p)?;
    Ok(format!("Hide/close shortcut for {id}: {chord}\n"))
}

/// Hide or close the owned windows of a task, preserving tmux sessions.
/// Parameters: store - task profiles; bridge - desktop operations; id - task ID; requested - hide/close token, or None for the _dismiss form which uses the saved close action.
/// Returns: formatted confirmation, or a snapshot/storage/desktop error.
fn dismiss_task(
    store: &Store,
    bridge: &dyn Bridge,
    id: &str,
    requested: Option<&str>,
) -> Result<String> {
    let mut p = store.read(id)?;
    let op = requested
        .unwrap_or_else(|| text(&p, "close_action"))
        .to_string();
    let snapshot = bridge.snapshot()?;
    let ids: Vec<Value> = snapshot["windows"]
        .as_array()
        .ok_or("Invalid snapshot")?
        .iter()
        .filter(|w| {
            p["windows"]
                .as_array()
                .is_some_and(|windows| windows.iter().any(|saved| same_window(saved, w)))
        })
        .map(|w| w["id"].clone())
        .collect();
    bridge.action(json!({"op":op,"workspace":p["workspace"],"ids":ids}))?;
    p["hidden"] = json!(true);
    store.write(id, &p)?;
    Ok(format!("{id}: {op} (tmux sessions preserved)\n"))
}

/// Report GNOME keybinding conflicts for a requested chord.
/// Parameters: bridge - desktop operations; chord - requested hotkey token.
/// Returns: the conflicting bindings, or a free-in-GNOME message.
fn check_conflicts(bridge: &dyn Bridge, chord: &str) -> Result<String> {
    let hits = bridge.conflicts(&hotkeys::accelerator(chord)?, "", "")?;
    Ok(if hits.is_empty() {
        "Free in GNOME settings\n".into()
    } else {
        format!("{}\n", hits.join("\n"))
    })
}

/// Replace the launch argv of one saved window after validating index and JSON.
/// Parameters: store - task profiles; id - task ID; window - zero-based window index token; argv - JSON argv token.
/// Returns: formatted confirmation, or a conversion/domain/storage error.
fn configure_launch(store: &Store, id: &str, window: &str, argv: &str) -> Result<String> {
    let mut p = store.read(id)?;
    let index = window.parse::<usize>()?;
    let windows = p["windows"].as_array_mut().ok_or("Invalid windows")?;
    let w = windows
        .get_mut(index)
        .ok_or("Window index out of range; inspect ID show (zero-based)")?;
    w["launch"] = serde_json::from_str(argv)?;
    w["manual_launch"] = json!(true);
    if command_argv(w)?.is_empty() {
        return Err("Launch command cannot be empty".into());
    }
    config::validate(&p, id)?;
    store.write(id, &p)?;
    Ok(format!("Updated window {index} launch for {id}\n"))
}

/// Capture the current task layout, keeping manual launches and browser sessions, then checkpoint.
/// Parameters: store - task profiles; bridge - desktop operations; id - task ID.
/// Returns: formatted saved window count, or a snapshot/storage/checkpoint error.
fn save_task(store: &Store, bridge: &dyn Bridge, id: &str) -> Result<String> {
    let mut profile = store.read(id)?;
    let snapshot = bridge.snapshot()?;
    let slot = profile["workspace"]
        .as_i64()
        .ok_or("Invalid workspace slot")?;
    let mut captured = capture(&snapshot, slot)?;
    let sessions = snapshot["chrome_sessions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut used = std::collections::BTreeSet::new();
    for w in captured["windows"].as_array_mut().unwrap() {
        let old = profile["windows"]
            .as_array()
            .and_then(|a| a.iter().find(|old| same_window(old, w)));
        if let Some(old) = old.filter(|p| p["manual_launch"] == true) {
            w["launch"] = old["launch"].clone();
            w["manual_launch"] = json!(true);
        } else {
            chrome::attach(w, &sessions, &mut used)?;
        }
    }
    profile["windows"] = captured["windows"].clone();
    profile["monitors"] = captured["monitors"].clone();
    store.write(id, &profile)?;
    continuity::checkpoint(store, &profile)?;
    Ok(format!(
        "Saved {id}: {} windows\n",
        profile["windows"].as_array().unwrap().len()
    ))
}

/// Create a task from the active workspace after rejecting duplicate IDs.
/// Parameters: store - task profiles; bridge - desktop operations; id - new task ID.
/// Returns: formatted window count, or a duplicate/domain/storage/desktop error.
fn create_task(store: &Store, bridge: &dyn Bridge, id: &str) -> Result<String> {
    if store.path(id)?.exists() {
        return Err(format!("Workspace already exists: {id}").into());
    }
    let profile = prepare_profile(store, bridge, id)?;
    config::validate(&profile, id)?;
    ensure(&profile, bridge)?;
    store.write(id, &profile)?;
    Ok(format!(
        "Remembered {id}: {} windows\n",
        profile["windows"].as_array().unwrap().len()
    ))
}

/// Route supported CLI forms to their configuration or workspace owner.
/// Parameters: args - CLI tokens; store - task profiles; bridge - desktop operations.
/// Returns: formatted command output, or an input/domain error.
fn dispatch(args: &[String], store: &Store, bridge: &dyn Bridge) -> Result<String> {
    eprintln!("args={args:?}, store={:?}, bridge={bridge:p}", store.root);
    if let Some(output) = dispatch_checkpoint(args, store)? {
        return Ok(output);
    }
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match a.as_slice() {
        [] | ["--help"] | ["-h"] => Ok("tws create ID | list | ID show | ID save | ID checkpoint | ID load | ID hide | ID close\ntws configure [ID] [--open Super+B | --close Ctrl+Super+B | --mode always|on-demand | --close-action hide|close | --workspace NUMBER]\ntws configure --launcher Control+Alt+Super+W\ntws edit ID | ID edit [--json | --file PATH]\ntws conflicts HOTKEY\ntws configure ID --launch INDEX JSON_ARGV\nTW_EDIT_ID=ID tws | TW_LOAD_ID=ID tws\nRemember named GNOME task workspaces and tmux sessions.\n".into()),
        ["configure", "--launcher", chord] => configure_launcher(store, bridge, chord),
        ["configure"] => {
            let id = bridge.prompt("Workspace ID", "")?;
            dispatch(&["configure".into(),id], store, bridge)
        },
        ["configure", id] => config::wizard(store,bridge,id),
        ["configure", id, "--workspace", number] => {
            let slot = config::workspace_number(number)?;
            config::assign(store,bridge,id,slot)
        },
        ["configure", id, "--open", chord] => configure_open(store, bridge, id, chord),
        ["_activate", id] | [id,"load"] => load_task(store, bridge, id),
        ["configure", id, "--mode", mode] => configure_mode(store, id, mode),
        ["configure", id, "--close-action", action] => configure_close_action(store, id, action),
        ["configure", id, "--close", chord] => configure_close(store, bridge, id, chord),
        [id, "hide"] | [id, "close"] | ["_dismiss", id] => {
            let requested = if a[0] == "_dismiss" { None } else { Some(a[1]) };
            dismiss_task(store, bridge, id, requested)
        },
        ["_startup"] => {
            reconcile_locked(store,bridge)?; Ok("Task workspaces reconciled\n".into())
        },
        ["edit", id] | [id,"edit"] => dispatch(&["configure".into(),(*id).into()],store,bridge),
        ["edit", id, "--json"] | [id,"edit","--json"] => config::edit_json(store,bridge,id),
        ["edit", id, "--file", file] | [id,"edit","--file",file] => config::apply(store,bridge,id,serde_json::from_str(&fs::read_to_string(file)?)?),
        ["conflicts", chord] => check_conflicts(bridge, chord),
        ["configure",id,"--launch",window,argv] => configure_launch(store, id, window, argv),
        [id,"save"] => save_task(store, bridge, id),
        ["list"] => Ok(store.list()?.iter().map(|p| format!("{}\tworkspace {}\t{} windows\n",
            text(p,"id"), p["workspace"].as_i64().unwrap_or(0)+1, p["windows"].as_array().map_or(0, Vec::len))).collect()),
        ["create", id] => create_task(store, bridge, id),
        [id, "show"] => Ok(format!("{}\n", serde_json::to_string_pretty(&store.read(id)?)?)),
        _ => Err("Unknown command or invalid arguments; run tws --help.".into()),
    };
    eprintln!("{result:?}");
    result
}

pub fn ensure(profile: &Value, bridge: &dyn Bridge) -> Result<()> {
    bridge.action(json!({"op":"ensure","workspace":profile["workspace"],"name":format!("Task: {}",text(profile,"id")),"preserve_name":profile["workspace_assigned"] == true}))?;
    Ok(())
}

pub(crate) fn prepare_profile(store: &Store, bridge: &dyn Bridge, id: &str) -> Result<Value> {
    store.path(id)?;
    let snapshot = bridge.snapshot()?;
    let source = snapshot["active"].as_i64().ok_or("No active workspace")?;
    let mut profile = capture(&snapshot, source)?;
    let highest = store
        .list()?
        .iter()
        .filter_map(|p| p["workspace"].as_i64())
        .max()
        .unwrap_or(-1)
        + 1;
    let slot = snapshot["count"]
        .as_i64()
        .ok_or("Invalid workspace count")?
        .max(highest);
    profile["version"] = json!(1);
    profile["id"] = json!(id);
    // Plain create still rejects exhaustion; the wizard can choose an existing slot.
    profile["workspace"] = json!(slot);
    profile["mode"] = json!("on-demand");
    profile["close_action"] = json!("hide");
    profile["hidden"] = json!(false);
    Ok(profile)
}

pub fn reconcile(store: &Store, bridge: &dyn Bridge) -> Result<()> {
    if store.list()?.is_empty() {
        return Ok(());
    }
    let _lock = store.lock()?;
    reconcile_locked(store, bridge)
}

/// Reconcile permanent slots, tmux bindings and windows, then checkpoint live sessions.
/// Parameters: store - locked task profile store; bridge - current desktop operations.
/// Returns: successful reconciliation and checkpointing, or a profile, storage or desktop error.
fn reconcile_locked(store: &Store, bridge: &dyn Bridge) -> Result<()> {
    eprintln!("store={:?}, bridge={bridge:p}", store.root);
    for mut p in store.list()? {
        continuity::overlay(store, &mut p, true)?;
        ensure(&p, bridge)?;
        if p["mode"] == "always" && p["hidden"] != true {
            let result = restore_windows(&mut p, bridge, false);
            let id = text(&p, "id").to_owned();
            store.write(&id, &p)?;
            result?;
        } else if p["hidden"] != true {
            bind_existing_tmux_windows(&p, bridge)?;
        }
        continuity::checkpoint(store, &p)?;
    }
    let result = Ok(());
    eprintln!("{result:?}");
    result
}
