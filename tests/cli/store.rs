use super::support::{call, Desktop};
use linux_task_workspaces::Store;
use serde_json::{json, Value};
use std::process::Command;

// Coverage: GNOME's last supported slot succeeds; exhaustion leaves the earlier
// profile and public list unchanged, without sending a desktop action.
#[test]
fn workspace_limit() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let mut desktop = Desktop::new();
    desktop.count = 35;
    call(&["create", "last"], &store, &desktop).unwrap();
    let expected = call(&["last", "show"], &store, &desktop).unwrap();
    assert!(expected.contains("35"));
    let list = call(&["list"], &store, &desktop).unwrap();
    let actions = desktop.actions.borrow().len();
    assert!(call(&["create", "overflow"], &store, &desktop).is_err());
    assert_eq!(call(&["last", "show"], &store, &desktop).unwrap(), expected);
    assert_eq!(call(&["list"], &store, &desktop).unwrap(), list);
    assert_eq!(desktop.actions.borrow().len(), actions);
}

// Coverage: rapidly forked subprocesses cannot retain a completed operation's
// flock. Repeated successful public mutations must retain the seeded profile.
#[test]
fn lock_release_during_process_launches() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let desktop = Desktop::new();
    call(&["create", "backup"], &store, &desktop).unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for _ in 0..100 {
                assert!(Command::new("true").status().unwrap().success());
            }
        });
        for _ in 0..500 {
            call(
                &["configure", "backup", "--mode", "on-demand"],
                &store,
                &desktop,
            )
            .unwrap();
            let p: Value =
                serde_json::from_str(&call(&["backup", "show"], &store, &desktop).unwrap())
                    .unwrap();
            assert_eq!(p["mode"], "on-demand");
            assert_eq!(p["windows"].as_array().unwrap().len(), 2);
        }
    });
}

#[test]
fn shared_dispatch_rejections() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let desktop = Desktop::new();
    call(&["create", "backup"], &store, &desktop).unwrap();
    let expected = call(&["backup", "show"], &store, &desktop).unwrap();
    let list = call(&["list"], &store, &desktop).unwrap();
    let mut invalid = vec![
        vec!["--help", "extra"],
        vec!["list", "extra"],
        vec!["create"],
        vec!["create", "new", "extra"],
        vec!["backup"],
        vec!["backup", "show", "extra"],
        vec!["configure", "backup", "extra"],
        vec!["configure", "--launcher"],
        vec!["configure", "--launcher", "Super+B", "extra"],
        vec!["edit"],
        vec!["edit", "backup", "--json", "extra"],
        vec!["backup", "edit", "--json", "extra"],
        vec!["edit", "backup", "--file"],
        vec!["edit", "backup", "--file", "missing", "extra"],
        vec!["backup", "edit", "--file"],
        vec!["backup", "edit", "--file", "missing", "extra"],
        vec!["conflicts"],
        vec!["conflicts", "Super+B", "extra"],
        vec!["_startup", "extra"],
        vec!["configure", "backup", "--launch"],
        vec!["configure", "backup", "--launch", "0"],
        vec!["configure", "backup", "--launch", "0", "[]", "extra"],
    ];
    for flag in ["--open", "--close", "--mode", "--close-action"] {
        invalid.push(vec!["configure", "backup", flag]);
        invalid.push(vec!["configure", "backup", flag, "value", "extra"]);
    }
    for operation in ["save", "load", "hide", "close"] {
        invalid.push(vec!["backup", operation, "extra"]);
    }
    for operation in ["_activate", "_dismiss"] {
        invalid.push(vec![operation]);
        invalid.push(vec![operation, "backup", "extra"]);
    }
    for args in invalid {
        assert!(call(&args, &store, &desktop).is_err(), "accepted {args:?}");
        assert_eq!(
            call(&["backup", "show"], &store, &desktop).unwrap(),
            expected
        );
        assert_eq!(call(&["list"], &store, &desktop).unwrap(), list);
    }
}

#[test]
fn snapshot_contract() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let desktop = Desktop::new();
    call(&["create", "backups"], &store, &desktop).unwrap();
    let p: Value =
        serde_json::from_str(&call(&["backups", "show"], &store, &desktop).unwrap()).unwrap();
    assert_eq!(p["workspace"], 8);
    assert_eq!(p["windows"][0]["rect"], json!([0, -1080, 960, 1080]));
    assert_eq!(p["windows"][1]["rect"], json!([960, -1080, 960, 1080]));
    assert!(call(&["list"], &store, &desktop)
        .unwrap()
        .contains("backups"));
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        std::fs::metadata(store.path("backups").unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
}

#[test]
fn rejections() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store {
        root: temp.path().join("profiles"),
    };
    let desktop = Desktop::new();
    call(&["create", "backups"], &store, &desktop).unwrap();
    let expected = call(&["backups", "show"], &store, &desktop).unwrap();
    for args in [
        vec!["create", "backups"],
        vec!["create", "../bad"],
        vec!["missing", "show"],
        vec!["unknown"],
        vec!["list", "extra"],
        vec!["create"],
        vec!["a", "save", "extra"],
        vec!["a", "load", "extra"],
    ] {
        assert!(call(&args, &store, &desktop).is_err());
        assert_eq!(
            call(&["backups", "show"], &store, &desktop).unwrap(),
            expected
        );
    }
    assert!(call(&[], &store, &desktop).unwrap().contains("tws"));
}

/// Verify the bundled installer deploys a usable CLI in a clean home.
/// Parameters: none.
/// Returns: None.
#[test]
fn installed_entrypoint() {
    eprintln!("parameters=none");
    assert!(Command::new("bash")
        .arg("tests/installer_contract.sh")
        .arg(env!("CARGO_BIN_EXE_tws"))
        .status()
        .unwrap()
        .success());
    let temp = tempfile::tempdir().unwrap();
    let p = Command::new("bash")
        .arg("install.sh")
        .env("TWS_INSTALL_HOME", temp.path())
        .env("TWS_INSTALL_OFFLINE", "1")
        .env_remove("ISC_FUNCTIONS_DIR")
        .env_remove("ISC_COMPONENT_LIB_DIR")
        .args(["--select", "task_workspaces"])
        .env("TWS_BINARY", env!("CARGO_BIN_EXE_tws"))
        .output()
        .unwrap();
    assert!(p.status.success(), "{}", String::from_utf8_lossy(&p.stderr));
    let p = Command::new(temp.path().join(".local/bin/tws"))
        .arg("list")
        .env("TWS_CONFIG_HOME", temp.path().join("profiles"))
        .output()
        .unwrap();
    assert!(p.status.success(), "{}", String::from_utf8_lossy(&p.stderr));
    assert!(temp
        .path()
        .join(".local/share/gnome-shell/extensions/task-workspaces@local/extension.js")
        .exists());
    eprintln!("None");
}
