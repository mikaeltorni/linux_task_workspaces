use super::support::{call, Desktop};
use linux_task_workspaces::{run, Bridge, Result, Store};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::process::Command;
struct SavedDesktop {
    state: RefCell<Value>,
}
impl Bridge for SavedDesktop {
    fn snapshot(&self) -> Result<Value> {
        Ok(self.state.borrow().clone())
    }
    fn action(&self, _: Value) -> Result<Value> {
        Ok(json!({"ok":true}))
    }
}

/// Build the saved-state desktop carrying a single Chrome session window.
/// Parameters: desktop - base desktop fixture whose snapshot is amended.
/// Returns: the saved-state bridge used for save commands.
fn chrome_saved_desktop(desktop: &Desktop) -> SavedDesktop {
    let mut state = desktop.snapshot().unwrap();
    state["windows"][0]["workspace"] = json!(8);
    state["windows"][0]["class"] = json!("Google-chrome");
    state["windows"][0]["title"] = json!("Drive - Google Chrome");
    state["windows"][0]["app"] = json!("google-chrome.desktop");
    state["chrome_sessions"] = json!([{"session_id":7,"program":"google-chrome","profile":"Profile 1","user_data_dir":"/home/test/.config/google-chrome",
        "rect":[0,-1080,960,1080],"urls":["https://drive.google.com/drive/u/0/"],"titles":["Drive"],"active_title":"Drive"}]);
    SavedDesktop {
        state: RefCell::new(state),
    }
}

/// Save the browser task once and assert the retained launch argv.
/// Parameters: store - temporary profile storage; saved - saved-state bridge.
/// Returns: the saved profile value after the first save.
fn assert_browser_save(store: &Store, saved: &SavedDesktop) -> Value {
    run(&["backup".into(), "save".into()], store, saved).unwrap();
    let p: Value =
        serde_json::from_str(&run(&["backup".into(), "show".into()], store, saved).unwrap())
            .unwrap();
    assert_eq!(p["windows"].as_array().unwrap().len(), 1);
    assert_eq!(p["open_hotkey"], "<Super>b");
    assert_eq!(
        p["windows"][0]["launch"],
        json!([
            "google-chrome",
            "--new-window",
            "--user-data-dir=/home/test/.config/google-chrome",
            "--profile-directory=Profile 1",
            "https://drive.google.com/drive/u/0/"
        ])
    );
    p
}

/// Assert ambiguous browser captures are rejected without changing the profile.
/// Parameters: store - temporary profile storage; saved - saved-state bridge; p - saved profile.
/// Returns: None.
fn assert_ambiguous_save_rejected(store: &Store, saved: &SavedDesktop, p: &Value) {
    let expected = run(&["backup".into(), "show".into()], store, saved).unwrap();
    saved.state.borrow_mut()["chrome_sessions"] = json!([]);
    assert!(run(&["backup".into(), "save".into()], store, saved).is_err());
    assert_eq!(
        run(&["backup".into(), "show".into()], store, saved).unwrap(),
        expected
    );
    saved.state.borrow_mut()["chrome_sessions"] = json!([
        p["windows"][0]["browser"].clone(),
        p["windows"][0]["browser"].clone()
    ]);
    assert!(run(&["backup".into(), "save".into()], store, saved).is_err());
    assert_eq!(
        run(&["backup".into(), "show".into()], store, saved).unwrap(),
        expected
    );
}

/// Assert a manual per-window launch survives a later save.
/// Parameters: store - temporary profile storage; desktop - injected bridge; saved - saved-state bridge.
/// Returns: None.
fn assert_manual_launch_retained(store: &Store, desktop: &Desktop, saved: &SavedDesktop) {
    call(
        &[
            "configure",
            "backup",
            "--launch",
            "0",
            r#"["google-chrome","--new-window","https://drive.google.com/"]"#,
        ],
        store,
        desktop,
    )
    .unwrap();
    run(&["backup".into(), "save".into()], store, saved).unwrap();
    assert_eq!(
        store.read("backup").unwrap()["windows"][0]["launch"][2],
        "https://drive.google.com/"
    );
}

#[test]
fn save_contract() {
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
    let saved = chrome_saved_desktop(&desktop);
    let p = assert_browser_save(&store, &saved);
    assert_ambiguous_save_rejected(&store, &saved, &p);
    assert_manual_launch_retained(&store, &desktop, &saved);
}

#[test]
fn load_contract() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let desktop = Desktop::new();
    call(&["create", "backup"], &store, &desktop).unwrap();
    call(&["backup", "load"], &store, &desktop).unwrap();
    call(&["backup", "load"], &store, &desktop).unwrap();
    assert_eq!(
        desktop
            .actions
            .borrow()
            .iter()
            .filter(|a| a["op"] == "place")
            .count(),
        4
    );
    let expected = call(&["backup", "show"], &store, &desktop).unwrap();
    for args in [vec!["backup", "load", "extra"], vec!["missing", "load"]] {
        assert!(call(&args, &store, &desktop).is_err());
        assert_eq!(
            call(&["backup", "show"], &store, &desktop).unwrap(),
            expected
        );
    }
    let lock = store.lock().unwrap();
    assert!(call(&["backup", "load"], &store, &desktop).is_err());
    assert_eq!(
        call(&["backup", "show"], &store, &desktop).unwrap(),
        expected
    );
    drop(lock);
    let p = Command::new(env!("CARGO_BIN_EXE_tws"))
        .env("TWS_CONFIG_HOME", &store.root)
        .env("TWS_LOAD_ID", "missing")
        .env_remove("TWS_EDIT_ID")
        .output()
        .unwrap();
    assert!(!p.status.success());
    assert!(String::from_utf8_lossy(&p.stderr).contains("Cannot read workspace missing"));
    assert_eq!(
        call(&["backup", "show"], &store, &desktop).unwrap(),
        expected
    );
}

#[test]
fn launch_contract() {
    struct Launcher {
        state: RefCell<Value>,
        launches: RefCell<Vec<Vec<String>>>,
    }
    impl Bridge for Launcher {
        fn snapshot(&self) -> Result<Value> {
            Ok(self.state.borrow().clone())
        }
        fn action(&self, a: Value) -> Result<Value> {
            if a["op"] == "place" {
                for w in self.state.borrow_mut()["windows"].as_array_mut().unwrap() {
                    if w["id"] == a["id"] {
                        w["workspace"] = a["workspace"].clone();
                    }
                }
            }
            Ok(json!({"ok":true}))
        }
        fn launch(&self, argv: &[String]) -> Result<()> {
            self.launches.borrow_mut().push(argv.to_vec());
            let n = self.launches.borrow().len();
            let mut w = Desktop::new().snapshot()?["windows"][n - 1].clone();
            w["id"] = json!(format!("new{n}"));
            w["pid"] = json!(100 + n);
            self.state.borrow_mut()["windows"]
                .as_array_mut()
                .unwrap()
                .push(w);
            Ok(())
        }
    }
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let desktop = Desktop::new();
    call(&["create", "backup"], &store, &desktop).unwrap();
    let mut state = desktop.snapshot().unwrap();
    state["windows"] = json!([]);
    let launcher = Launcher {
        state: RefCell::new(state),
        launches: RefCell::new(vec![]),
    };
    run(&["backup".into(), "load".into()], &store, &launcher).unwrap();
    assert_eq!(launcher.launches.borrow().len(), 2);
    assert_eq!(store.read("backup").unwrap()["windows"][0]["id"], "new1");
    run(&["backup".into(), "load".into()], &store, &launcher).unwrap();
    assert_eq!(launcher.launches.borrow().len(), 2);
}
