use super::support::{call, Desktop};
use linux_task_workspaces::{run, Bridge, Result, Store};
use serde_json::{json, Value};
use std::process::Command;

#[test]
fn hotkey_configuration() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let desktop = Desktop::new();
    call(&["create", "backup"], &store, &desktop).unwrap();
    call(
        &["configure", "backup", "--open", "Super+B"],
        &store,
        &desktop,
    )
    .unwrap();
    let expected = call(&["backup", "show"], &store, &desktop).unwrap();
    for args in [
        vec!["configure", "backup", "--open", "b"],
        vec!["configure", "backup", "--open", "Ctrl+Super"],
        vec!["configure", "backup", "--open", "Super+A+B"],
        vec!["configure", "backup", "extra"],
    ] {
        assert!(call(&args, &store, &desktop).is_err());
        assert_eq!(
            call(&["backup", "show"], &store, &desktop).unwrap(),
            expected
        );
    }
    call(
        &["configure", "--launcher", "Alt+Control+Super+W"],
        &store,
        &desktop,
    )
    .unwrap();
    call(&["_activate", "backup"], &store, &desktop).unwrap();
    assert_eq!(
        desktop
            .actions
            .borrow()
            .iter()
            .filter(|a| a["op"] == "place")
            .count(),
        2
    );
    assert_eq!(desktop.actions.borrow().last().unwrap()["op"], "focus");
}

#[test]
fn permanent_modes() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let desktop = Desktop::new();
    call(&["create", "backup"], &store, &desktop).unwrap();
    call(&["create", "second"], &store, &desktop).unwrap();
    assert_eq!(store.read("backup").unwrap()["workspace"], 8);
    assert_eq!(store.read("second").unwrap()["workspace"], 9);
    call(
        &["configure", "backup", "--mode", "always"],
        &store,
        &desktop,
    )
    .unwrap();
    call(
        &["configure", "backup", "--close", "Ctrl+Super+B"],
        &store,
        &desktop,
    )
    .unwrap();
    call(
        &["configure", "backup", "--close-action", "hide"],
        &store,
        &desktop,
    )
    .unwrap();
    let expected = call(&["backup", "show"], &store, &desktop).unwrap();
    for args in [
        vec!["configure", "backup", "--mode", "wrong"],
        vec!["configure", "backup", "--close-action", "wrong"],
        vec!["backup", "hide", "extra"],
        vec!["backup", "close", "extra"],
        vec!["_startup", "extra"],
    ] {
        assert!(call(&args, &store, &desktop).is_err());
        assert_eq!(
            call(&["backup", "show"], &store, &desktop).unwrap(),
            expected
        );
    }
    desktop.actions.borrow_mut().clear();
    call(&["_startup"], &store, &desktop).unwrap();
    assert_eq!(
        desktop
            .actions
            .borrow()
            .iter()
            .filter(|a| a["op"] == "place")
            .count(),
        2
    );
    assert!(!desktop.actions.borrow().iter().any(|a| a["op"] == "focus"));
    call(&["backup", "hide"], &store, &desktop).unwrap();
    assert_eq!(
        desktop.actions.borrow().last().unwrap()["ids"],
        json!(["42", "43"])
    );
    desktop.actions.borrow_mut().clear();
    call(&["_startup"], &store, &desktop).unwrap();
    assert!(!desktop.actions.borrow().iter().any(|a| a["op"] == "place"));
}

#[test]
fn conflict_contract() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let desktop = Desktop::new();
    call(&["create", "backup"], &store, &desktop).unwrap();
    call(
        &["configure", "backup", "--open", "Super+B"],
        &store,
        &desktop,
    )
    .unwrap();
    call(
        &["configure", "backup", "--open", "<Super>b"],
        &store,
        &desktop,
    )
    .unwrap();
    let expected = call(&["backup", "show"], &store, &desktop).unwrap();
    for args in [
        vec!["configure", "backup", "--open", "Super+W"],
        vec!["configure", "backup", "--close", "Super+B"],
    ] {
        assert!(call(&args, &store, &desktop).is_err());
        assert_eq!(
            call(&["backup", "show"], &store, &desktop).unwrap(),
            expected
        );
    }
    call(&["create", "other"], &store, &desktop).unwrap();
    let other = call(&["other", "show"], &store, &desktop).unwrap();
    assert!(call(
        &["configure", "other", "--open", "Super+B"],
        &store,
        &desktop
    )
    .is_err());
    assert_eq!(call(&["other", "show"], &store, &desktop).unwrap(), other);
    assert!(call(&["conflicts", "Super+W"], &store, &desktop)
        .unwrap()
        .contains("switch-to-workspace-6"));
    use linux_task_workspaces::hotkeys::{accelerator, matches_output, schema};
    assert_eq!(
        accelerator("ctrl+super+shift+b").unwrap(),
        accelerator("<Shift><Super><Primary>B").unwrap()
    );
    let own = schema("backup", "open");
    assert!(matches_output("<Super>b", &format!("{own} binding '<Super>B'"), &own).is_empty());
    assert_eq!(
        matches_output("<Super>b", "extension hotkey ['<Super>B']", "").len(),
        1
    );
}

#[test]
fn edit_contract() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let desktop = Desktop::new();
    call(&["create", "backup"], &store, &desktop).unwrap();
    let file = temp.path().join("edit.json");
    let mut p = store.read("backup").unwrap();
    p["mode"] = json!("always");
    p["open_hotkey"] = json!("Super+B");
    std::fs::write(&file, p.to_string()).unwrap();
    call(
        &["edit", "backup", "--file", file.to_str().unwrap()],
        &store,
        &desktop,
    )
    .unwrap();
    assert_eq!(store.read("backup").unwrap()["mode"], "always");
    let expected = call(&["backup", "show"], &store, &desktop).unwrap();
    for patch in [
        json!({"workspace":99}),
        json!({"mode":"bad"}),
        json!({"open_hotkey":"Super+W"}),
        json!({"windows":false}),
    ] {
        let mut candidate = store.read("backup").unwrap();
        for (k, v) in patch.as_object().unwrap() {
            candidate[k] = v.clone();
        }
        std::fs::write(&file, candidate.to_string()).unwrap();
        assert!(call(
            &["backup", "edit", "--file", file.to_str().unwrap()],
            &store,
            &desktop
        )
        .is_err());
        assert_eq!(
            call(&["backup", "show"], &store, &desktop).unwrap(),
            expected
        );
    }
}

#[test]
fn gsettings_contract() {
    let p = Command::new("bash")
        .arg("tests/gsettings_contract.sh")
        .arg(env!("CARGO_BIN_EXE_tws"))
        .output()
        .unwrap();
    assert!(
        p.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&p.stdout),
        String::from_utf8_lossy(&p.stderr)
    );
}

#[test]
fn folder_contract() {
    struct Files;
    impl Bridge for Files {
        fn snapshot(&self) -> Result<Value> {
            let mut s = Desktop::new().snapshot()?;
            s["windows"][0]["class"] = json!("org.gnome.Nautilus");
            s["windows"][0]["gtk_path"] = json!("/org/gnome/Nautilus/window/1");
            s["folder_locations"] =
                json!({"/org/gnome/Nautilus/window/1":["file:///home/test/Drive%20Backups"]});
            Ok(s)
        }
        fn action(&self, _: Value) -> Result<Value> {
            Ok(json!({"ok":true}))
        }
    }
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    run(&["create".into(), "files".into()], &store, &Files).unwrap();
    let p: Value =
        serde_json::from_str(&run(&["files".into(), "show".into()], &store, &Files).unwrap())
            .unwrap();
    assert_eq!(
        p["windows"][0]["folders"],
        json!(["file:///home/test/Drive%20Backups"])
    );
    assert_eq!(
        p["windows"][0]["launch"],
        json!([
            "nautilus",
            "--new-window",
            "file:///home/test/Drive%20Backups"
        ])
    );
    let desktop = Desktop::new();
    call(
        &[
            "configure",
            "files",
            "--launch",
            "0",
            r#"["nautilus","--new-window","/home/test/My Backups"]"#,
        ],
        &store,
        &desktop,
    )
    .unwrap();
    assert_eq!(
        store.read("files").unwrap()["windows"][0]["launch"][2],
        "/home/test/My Backups"
    );
    let expected = call(&["files", "show"], &store, &desktop).unwrap();
    for (index, argv) in [
        ("999", "[]"),
        ("0", "[42]"),
        ("0", "[]"),
        ("0", "{}"),
        ("bad", "[]"),
    ] {
        assert!(call(
            &["configure", "files", "--launch", index, argv],
            &store,
            &desktop
        )
        .is_err());
        assert_eq!(
            call(&["files", "show"], &store, &desktop).unwrap(),
            expected
        );
    }
}
