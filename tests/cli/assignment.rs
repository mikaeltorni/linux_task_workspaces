use super::support::{call, Desktop};
use linux_task_workspaces::Store;
use serde_json::{json, Value};

#[test]
fn workspace_assignment_contract() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let desktop = Desktop::new();
    call(&["create", "backup"], &store, &desktop).unwrap();
    call(&["create", "other"], &store, &desktop).unwrap();
    let other = call(&["other", "show"], &store, &desktop).unwrap();
    let before: Value =
        serde_json::from_str(&call(&["backup", "show"], &store, &desktop).unwrap()).unwrap();
    call(
        &["configure", "backup", "--workspace", "3"],
        &store,
        &desktop,
    )
    .unwrap();
    let p: Value =
        serde_json::from_str(&call(&["backup", "show"], &store, &desktop).unwrap()).unwrap();
    assert_eq!(p["workspace"], 2);
    assert_eq!(p["windows"], before["windows"]);
    assert_eq!(call(&["other", "show"], &store, &desktop).unwrap(), other);
    call(&["backup", "load"], &store, &desktop).unwrap();
    call(
        &["configure", "backup", "--mode", "always"],
        &store,
        &desktop,
    )
    .unwrap();
    desktop.actions.borrow_mut().clear();
    call(&["_startup"], &store, &desktop).unwrap();
    let actions = desktop.actions.borrow();
    let placements: Vec<_> = actions.iter().filter(|a| a["op"] == "place").collect();
    assert_eq!(placements.len(), 2);
    assert!(placements.iter().all(|a| a["workspace"] == 2));
    assert!(!actions.iter().any(|a| a["op"] == "focus"));
    drop(actions);
    for number in ["1", "36"] {
        call(
            &["configure", "backup", "--workspace", number],
            &store,
            &desktop,
        )
        .unwrap();
        let p: Value =
            serde_json::from_str(&call(&["backup", "show"], &store, &desktop).unwrap()).unwrap();
        assert_eq!(p["workspace"], number.parse::<u64>().unwrap() - 1);
    }
    let expected = call(&["backup", "show"], &store, &desktop).unwrap();
    let list = call(&["list"], &store, &desktop).unwrap();
    for args in [
        vec!["configure", "backup", "--workspace"],
        vec!["configure", "backup", "--workspace", "3", "extra"],
        vec!["configure", "backup", "--workspace", "bad"],
        vec!["configure", "backup", "--workspace", "0"],
        vec!["configure", "backup", "--workspace", "37"],
        vec!["configure", "backup", "--workspace", "99"],
    ] {
        let actions = desktop.actions.borrow().len();
        assert!(call(&args, &store, &desktop).is_err());
        assert_eq!(
            call(&["backup", "show"], &store, &desktop).unwrap(),
            expected
        );
        assert_eq!(call(&["other", "show"], &store, &desktop).unwrap(), other);
        assert_eq!(call(&["list"], &store, &desktop).unwrap(), list);
        assert_eq!(desktop.actions.borrow().len(), actions);
    }
}
/// Seed the automatic task through the wizard and capture the stable outputs.
/// Parameters: store - temporary profile storage; desktop - injected bridge.
/// Returns: the expected automatic/ppt show outputs and the task list.
fn seed_automatic_task(store: &Store, desktop: &Desktop) -> (String, String, String) {
    call(&["configure", "ppt", "--workspace", "2"], store, desktop).unwrap();
    *desktop.prompts.borrow_mut() = vec!["-", "Super+B", "on-demand", "Ctrl+Super+B", "hide"]
        .into_iter()
        .map(String::from)
        .collect();
    call(&["configure", "automatic"], store, desktop).unwrap();
    let p: Value =
        serde_json::from_str(&call(&["automatic", "show"], store, desktop).unwrap()).unwrap();
    assert_eq!(p["workspace"], 8);
    assert_eq!(p["workspace_assigned"], false);
    assert_eq!(p["mode"], "on-demand");
    assert_eq!(p["open_hotkey"], "<Super>b");
    assert_eq!(p["close_hotkey"], "<Control><Super>b");
    assert!(desktop.prompts.borrow().is_empty());
    assert!(desktop
        .actions
        .borrow()
        .iter()
        .any(|a| a["op"] == "ensure" && a["workspace"] == 8));
    desktop.actions.borrow_mut().clear();
    *desktop.prompts.borrow_mut() = vec!["", "", "", "", ""]
        .into_iter()
        .map(String::from)
        .collect();
    call(&["automatic", "edit"], store, desktop).unwrap();
    assert_eq!(desktop.actions.borrow()[0]["default"], "-");
    let expected = call(&["automatic", "show"], store, desktop).unwrap();
    let assigned = call(&["ppt", "show"], store, desktop).unwrap();
    let list = call(&["list"], store, desktop).unwrap();
    (expected, assigned, list)
}

/// Assert every rejected wizard input preserves the saved profiles, list and effects.
/// Parameters: store - temporary profile storage; desktop - injected bridge; expected - automatic show output; assigned - ppt show output; list - task list output.
/// Returns: None.
fn assert_wizard_rejections(
    store: &Store,
    desktop: &Desktop,
    expected: &str,
    assigned: &str,
    list: &str,
) {
    for (id, answers) in [
        ("empty", vec!["-", "-"]),
        ("collision", vec!["-", "Super+W"]),
        ("duplicate", vec!["-", "Super+B"]),
        ("invalid", vec!["-", "b"]),
        ("cancelled", vec!["-"]),
        ("cancelled", vec!["-", "Super+N"]),
        ("invalid", vec!["bad"]),
        ("automatic", vec!["-", "-"]),
        ("automatic", vec!["-", "Super+W"]),
        ("ppt", vec!["-", "-"]),
        ("mode", vec!["-", "Super+N", "bad", "-", "hide"]),
        (
            "close",
            vec!["-", "Super+N", "on-demand", "Super+N", "hide"],
        ),
    ] {
        *desktop.prompts.borrow_mut() = answers.into_iter().map(String::from).collect();
        let effects = desktop
            .actions
            .borrow()
            .iter()
            .filter(|a| a.get("prompt").is_none())
            .count();
        assert!(
            call(&["configure", id], store, desktop).is_err(),
            "accepted {id}"
        );
        assert_eq!(
            call(&["automatic", "show"], store, desktop).unwrap(),
            expected
        );
        assert_eq!(call(&["ppt", "show"], store, desktop).unwrap(), assigned);
        assert_eq!(call(&["list"], store, desktop).unwrap(), list);
        assert_eq!(
            desktop
                .actions
                .borrow()
                .iter()
                .filter(|a| a.get("prompt").is_none())
                .count(),
            effects
        );
    }
}

/// Drive the ppt wizard to its persisted defaults and explicit assignment.
/// Parameters: store - temporary profile storage; desktop - injected bridge.
/// Returns: the expected ppt show output, automatic show output and task list.
fn configure_ppt_wizard(store: &Store, desktop: &Desktop) -> (String, String, String) {
    *desktop.prompts.borrow_mut() = vec!["-", "Super+N", "on-demand", "-", "hide"]
        .into_iter()
        .map(String::from)
        .collect();
    call(&["configure", "ppt"], store, desktop).unwrap();
    let p: Value = serde_json::from_str(&call(&["ppt", "show"], store, desktop).unwrap()).unwrap();
    assert_eq!(p["workspace"], 1);
    assert_eq!(p["workspace_assigned"], false);
    assert_eq!(p["mode"], "on-demand");
    assert_eq!(p["open_hotkey"], "<Super>n");
    *desktop.prompts.borrow_mut() = vec!["2".into()];
    call(&["configure", "ppt"], store, desktop).unwrap();
    let p: Value = serde_json::from_str(&call(&["ppt", "show"], store, desktop).unwrap()).unwrap();
    assert_eq!(p["workspace_assigned"], true);
    assert_eq!(p["mode"], "always");
    assert_eq!(p["open_hotkey"], "");
    assert_eq!(p["close_hotkey"], "");
    let expected = call(&["ppt", "show"], store, desktop).unwrap();
    let automatic = call(&["automatic", "show"], store, desktop).unwrap();
    let list = call(&["list"], store, desktop).unwrap();
    (expected, automatic, list)
}

/// Assert the overflow task is rejected without desktop effects or state changes.
/// Parameters: store - temporary profile storage; expected - ppt show output; automatic - automatic show output; list - task list output.
/// Returns: None.
fn assert_overflow_rejected(store: &Store, expected: &str, automatic: &str, list: &str) {
    let mut full = Desktop::new();
    full.count = 36;
    *full.prompts.borrow_mut() = vec!["-", "Super+N", "on-demand", "-", "hide"]
        .into_iter()
        .map(String::from)
        .collect();
    assert!(call(&["configure", "overflow"], store, &full).is_err());
    assert_eq!(call(&["ppt", "show"], store, &full).unwrap(), expected);
    assert_eq!(
        call(&["automatic", "show"], store, &full).unwrap(),
        automatic
    );
    assert_eq!(call(&["list"], store, &full).unwrap(), list);
    assert!(!full
        .actions
        .borrow()
        .iter()
        .any(|a| a.get("binding").is_some() || a["op"] == "ensure"));
}

#[test]
/// Configure automatic task slots with required collision-checked open shortcuts.
/// Parameters: none.
/// Returns: None; verifies automatic allocation, editing, assignment and rejection state.
fn automatic_workspace_hotkeys() {
    eprintln!("parameters=none");
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let desktop = Desktop::new();
    let (expected, assigned, list) = seed_automatic_task(&store, &desktop);
    assert_wizard_rejections(&store, &desktop, &expected, &assigned, &list);
    let (expected, automatic, list) = configure_ppt_wizard(&store, &desktop);
    assert_overflow_rejected(&store, &expected, &automatic, &list);
    eprintln!("None");
}

#[test]
/// Configure assigned destinations without asking for shortcuts.
/// Parameters: none.
/// Returns: None; asserts cleared bindings, remembered windows and rejection state.
fn assigned_workspace_without_hotkeys() {
    eprintln!("parameters=none");
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let desktop = Desktop::new();
    call(&["configure", "ppt", "--workspace", "2"], &store, &desktop).unwrap();
    call(&["configure", "ppt", "--open", "Super+B"], &store, &desktop).unwrap();
    call(
        &["configure", "ppt", "--close", "Ctrl+Super+B"],
        &store,
        &desktop,
    )
    .unwrap();
    desktop.actions.borrow_mut().clear();
    *desktop.prompts.borrow_mut() = vec!["2"].into_iter().map(String::from).collect();
    call(&["configure", "ppt"], &store, &desktop).unwrap();
    let p: Value =
        serde_json::from_str(&call(&["ppt", "show"], &store, &desktop).unwrap()).unwrap();
    assert_eq!(p["workspace"], 1);
    assert_eq!(p["workspace_assigned"], true);
    assert_eq!(p["open_hotkey"], "");
    assert_eq!(p["close_hotkey"], "");
    assert_eq!(p["windows"].as_array().unwrap().len(), 2);
    assert!(desktop.prompts.borrow().is_empty());
    assert!(desktop
        .actions
        .borrow()
        .iter()
        .filter_map(|a| a["prompt"].as_str())
        .all(|label| !label.contains("hotkey")));
    assert!(desktop
        .actions
        .borrow()
        .iter()
        .filter(|a| a.get("binding").is_some())
        .all(|a| a["binding"] == ""));
    let expected = call(&["ppt", "show"], &store, &desktop).unwrap();
    let list = call(&["list"], &store, &desktop).unwrap();
    for args in [
        vec!["configure", "ppt", "extra"],
        vec!["configure", "ppt", "--workspace"],
        vec!["configure", "ppt", "--workspace", "2", "extra"],
        vec!["configure", "ppt", "--workspace", "bad"],
    ] {
        assert!(call(&args, &store, &desktop).is_err());
        assert_eq!(call(&["ppt", "show"], &store, &desktop).unwrap(), expected);
        assert_eq!(call(&["list"], &store, &desktop).unwrap(), list);
    }
    *desktop.prompts.borrow_mut() = vec!["bad".into()];
    assert!(call(&["configure", "ppt"], &store, &desktop).is_err());
    assert_eq!(call(&["ppt", "show"], &store, &desktop).unwrap(), expected);
    assert_eq!(call(&["list"], &store, &desktop).unwrap(), list);
    eprintln!("None");
}

#[test]
/// Assign tasks with persistent defaults and no further wizard questions.
/// Parameters: none.
/// Returns: None; asserts startup placement, explicit mode override and rejection state.
fn assigned_workspace_persistence() {
    eprintln!("parameters=none");
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let desktop = Desktop::new();
    call(&["configure", "ppt", "--workspace", "2"], &store, &desktop).unwrap();
    let p: Value =
        serde_json::from_str(&call(&["ppt", "show"], &store, &desktop).unwrap()).unwrap();
    assert_eq!(p["workspace"], 1);
    assert_eq!(p["mode"], "always");
    assert_eq!(p["open_hotkey"], "");
    assert_eq!(p["close_hotkey"], "");
    call(
        &["configure", "ppt", "--mode", "on-demand"],
        &store,
        &desktop,
    )
    .unwrap();
    let overridden: Value =
        serde_json::from_str(&call(&["ppt", "show"], &store, &desktop).unwrap()).unwrap();
    assert_eq!(overridden["mode"], "on-demand");
    desktop.actions.borrow_mut().clear();
    *desktop.prompts.borrow_mut() = vec!["2".into()];
    call(&["edit", "ppt"], &store, &desktop).unwrap();
    let expected = call(&["ppt", "show"], &store, &desktop).unwrap();
    let p: Value = serde_json::from_str(&expected).unwrap();
    assert_eq!(p["mode"], "always");
    assert_eq!(
        desktop
            .actions
            .borrow()
            .iter()
            .filter(|a| a.get("prompt").is_some())
            .count(),
        1
    );
    assert!(desktop.prompts.borrow().is_empty());
    desktop.actions.borrow_mut().clear();
    call(&["_startup"], &store, &desktop).unwrap();
    assert!(desktop
        .actions
        .borrow()
        .iter()
        .any(|a| a["op"] == "place" && a["workspace"] == 1));
    assert!(!desktop.actions.borrow().iter().any(|a| a["op"] == "focus"));
    let list = call(&["list"], &store, &desktop).unwrap();
    for args in [
        vec!["configure", "ppt", "--workspace", "0"],
        vec!["configure", "ppt", "--workspace", "37"],
        vec!["configure", "ppt", "--mode", "bad"],
    ] {
        assert!(call(&args, &store, &desktop).is_err());
        assert_eq!(call(&["ppt", "show"], &store, &desktop).unwrap(), expected);
        assert_eq!(call(&["list"], &store, &desktop).unwrap(), list);
    }
    eprintln!("None");
}
/// Create the backup task at an explicit workspace and capture stable outputs.
/// Parameters: store - temporary profile storage; desktop - injected bridge with a full workspace count.
/// Returns: the expected backup show output and the task list.
fn seed_backup_workspace(store: &Store, desktop: &Desktop) -> (String, String) {
    call(&["configure", "backup", "--workspace", "3"], store, desktop).unwrap();
    let p: Value =
        serde_json::from_str(&call(&["backup", "show"], store, desktop).unwrap()).unwrap();
    assert_eq!(p["workspace"], 2);
    assert_eq!(p["windows"].as_array().unwrap().len(), 2);
    assert!(desktop
        .actions
        .borrow()
        .iter()
        .filter(|a| a["op"] == "ensure")
        .all(|a| a["workspace"] == 2 && a["preserve_name"] == true));
    let expected = call(&["backup", "show"], store, desktop).unwrap();
    let list = call(&["list"], store, desktop).unwrap();
    (expected, list)
}

/// Assert invalid workspace numbers are rejected without state changes.
/// Parameters: store - temporary profile storage; desktop - injected bridge; expected - backup show output; list - task list output.
/// Returns: None.
fn assert_invalid_numbers_rejected(store: &Store, desktop: &Desktop, expected: &str, list: &str) {
    for number in ["bad", "0", "37"] {
        assert!(call(
            &["configure", "invalid", "--workspace", number],
            store,
            desktop
        )
        .is_err());
        assert_eq!(call(&["backup", "show"], store, desktop).unwrap(), expected);
        assert_eq!(call(&["list"], store, desktop).unwrap(), list);
    }
}

/// Run the wizard creation and both edit aliases for the new task.
/// Parameters: store - temporary profile storage; desktop - injected bridge.
/// Returns: None.
fn run_wizard_and_edits(store: &Store, desktop: &Desktop) {
    *desktop.prompts.borrow_mut() = vec!["wizard", "3"].into_iter().map(String::from).collect();
    call(&["configure"], store, desktop).unwrap();
    let p: Value =
        serde_json::from_str(&call(&["wizard", "show"], store, desktop).unwrap()).unwrap();
    assert_eq!(p["workspace"], 2);
    assert_eq!(p["mode"], "always");
    for args in [vec!["edit", "wizard"], vec!["wizard", "edit"]] {
        *desktop.prompts.borrow_mut() = vec!["4"].into_iter().map(String::from).collect();
        call(&args, store, desktop).unwrap();
        let p: Value =
            serde_json::from_str(&call(&["wizard", "show"], store, desktop).unwrap()).unwrap();
        assert_eq!(p["workspace"], 3);
    }
}

/// Assert an invalid mode is rejected and return the refreshed task list.
/// Parameters: store - temporary profile storage; desktop - injected bridge; expected - backup show output.
/// Returns: the task list after the rejected change.
fn assert_mode_rejection(store: &Store, desktop: &Desktop, expected: &str) -> String {
    let list = call(&["list"], store, desktop).unwrap();
    let effects = desktop
        .actions
        .borrow()
        .iter()
        .filter(|a| a.get("prompt").is_none())
        .count();
    assert!(call(
        &["configure", "backup", "--mode", "invalid"],
        store,
        desktop
    )
    .is_err());
    assert_eq!(call(&["list"], store, desktop).unwrap(), list);
    assert_eq!(call(&["backup", "show"], store, desktop).unwrap(), expected);
    assert_eq!(
        desktop
            .actions
            .borrow()
            .iter()
            .filter(|a| a.get("prompt").is_none())
            .count(),
        effects
    );
    list
}

/// Assert rejected wizard inputs preserve the backup and wizard profiles.
/// Parameters: store - temporary profile storage; desktop - injected bridge; expected - backup show output; wizard - wizard show output; list - task list output.
/// Returns: None.
fn assert_wizard_input_rejections(
    store: &Store,
    desktop: &Desktop,
    expected: &str,
    wizard: &str,
    list: &str,
) {
    for (id, responses) in [
        ("cancelled", vec![]),
        ("wizard", vec![]),
        ("invalid", vec!["bad"]),
        ("invalid", vec!["0"]),
        ("invalid", vec!["37"]),
    ] {
        *desktop.prompts.borrow_mut() = responses.into_iter().map(String::from).collect();
        let effects = desktop
            .actions
            .borrow()
            .iter()
            .filter(|a| a.get("prompt").is_none())
            .count();
        assert!(call(&["configure", id], store, desktop).is_err());
        assert_eq!(call(&["backup", "show"], store, desktop).unwrap(), expected);
        assert_eq!(call(&["wizard", "show"], store, desktop).unwrap(), wizard);
        assert_eq!(call(&["list"], store, desktop).unwrap(), list);
        assert_eq!(
            desktop
                .actions
                .borrow()
                .iter()
                .filter(|a| a.get("prompt").is_none())
                .count(),
            effects
        );
    }
}

#[test]
/// Exercise explicit destination creation, editing and rejected wizard inputs.
/// Parameters: none.
/// Returns: None; verifies snapshots and desktop effects through public commands.
fn workspace_assignment_new_and_wizard() {
    eprintln!("parameters=none");
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let mut desktop = Desktop::new();
    desktop.count = 36;
    let (expected, list) = seed_backup_workspace(&store, &desktop);
    assert_invalid_numbers_rejected(&store, &desktop, &expected, &list);
    run_wizard_and_edits(&store, &desktop);
    let list = assert_mode_rejection(&store, &desktop, &expected);
    let wizard = call(&["wizard", "show"], &store, &desktop).unwrap();
    assert_wizard_input_rejections(&store, &desktop, &expected, &wizard, &list);
    eprintln!("None");
}

#[test]
fn workspace_assignment_import_and_rejections() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let desktop = Desktop::new();
    call(&["create", "backup"], &store, &desktop).unwrap();
    let mut p: Value =
        serde_json::from_str(&call(&["backup", "show"], &store, &desktop).unwrap()).unwrap();
    p["workspace"] = json!(1);
    p["mode"] = json!("always");
    let file = temp.path().join("edit.json");
    std::fs::write(&file, p.to_string()).unwrap();
    call(
        &["edit", "backup", "--file", file.to_str().unwrap()],
        &store,
        &desktop,
    )
    .unwrap();
    let expected = call(&["backup", "show"], &store, &desktop).unwrap();
    let actual: Value = serde_json::from_str(&expected).unwrap();
    let list = call(&["list"], &store, &desktop).unwrap();
    assert_eq!(actual["workspace"], 1);
    assert_eq!(actual["windows"], p["windows"]);
    assert_eq!(actual["workspace_assigned"], true);
    for patch in [
        json!({"workspace":36}),
        json!({"workspace":-1}),
        json!({"workspace":"bad"}),
        json!({"workspace":3,"open_hotkey":"Super+W"}),
        json!({"workspace":3,"id":"other"}),
        json!({"workspace":3,"version":2}),
        json!({"workspace":3,"mode":"invalid"}),
        json!({"workspace":3,"close_action":"invalid"}),
        json!({"workspace":3,"monitors":[]}),
        json!({"workspace":3,"monitors":[{"connector":"DP-1","width":0,"height":1080}]}),
        json!({"workspace":3,"windows":[{"class":"kitty","rect":[0,0,0,10],"launch":[]}]}),
    ] {
        let mut candidate = actual.clone();
        for (k, v) in patch.as_object().unwrap() {
            candidate[k] = v.clone();
        }
        std::fs::write(&file, candidate.to_string()).unwrap();
        let actions = desktop.actions.borrow().len();
        assert!(call(
            &["edit", "backup", "--file", file.to_str().unwrap()],
            &store,
            &desktop
        )
        .is_err());
        assert_eq!(
            call(&["backup", "show"], &store, &desktop).unwrap(),
            expected
        );
        assert_eq!(desktop.actions.borrow().len(), actions);
        assert_eq!(call(&["list"], &store, &desktop).unwrap(), list);
    }
    for path in [file.clone(), temp.path().join("missing.json")] {
        std::fs::write(&file, "invalid JSON").unwrap();
        let actions = desktop.actions.borrow().len();
        assert!(call(
            &["edit", "backup", "--file", path.to_str().unwrap()],
            &store,
            &desktop
        )
        .is_err());
        assert_eq!(
            call(&["backup", "show"], &store, &desktop).unwrap(),
            expected
        );
        assert_eq!(call(&["list"], &store, &desktop).unwrap(), list);
        assert_eq!(desktop.actions.borrow().len(), actions);
    }
}
