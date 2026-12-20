use linux_task_workspaces::{run, Bridge, Result, Store};
use serde_json::{json, Value};
use std::cell::RefCell;

pub(super) struct Desktop {
    pub(super) actions: RefCell<Vec<Value>>,
    pub(super) count: i64,
    pub(super) prompts: RefCell<Vec<String>>,
}
impl Desktop {
    pub(super) fn new() -> Self {
        Self {
            actions: RefCell::new(vec![]),
            count: 8,
            prompts: RefCell::new(vec![]),
        }
    }
}
impl Bridge for Desktop {
    fn prompt(&self, label: &str, default: &str) -> Result<String> {
        self.actions
            .borrow_mut()
            .push(json!({"prompt":label,"default":default}));
        if self.prompts.borrow().is_empty() {
            return Err("Test prompt cancelled".into());
        }
        let response = self.prompts.borrow_mut().remove(0);
        Ok(if response.is_empty() {
            default.into()
        } else if response == "-" {
            String::new()
        } else {
            response
        })
    }
    fn conflicts(&self, chord: &str, _id: &str, _role: &str) -> Result<Vec<String>> {
        Ok(if chord == "<Super>w" {
            vec!["org.gnome.desktop.wm.keybindings switch-to-workspace-6".into()]
        } else {
            vec![]
        })
    }
    fn bind(&self, id: &str, role: &str, chord: &str, command: &[String]) -> Result<()> {
        self.actions
            .borrow_mut()
            .push(json!({"binding":chord,"id":id,"role":role,"command":command}));
        Ok(())
    }
    /// Supply non-terminal windows for general layout and CLI regressions.
    /// Parameters: self - fake desktop with its static workspace count.
    /// Returns: two ordinary application windows on the top monitor.
    fn snapshot(&self) -> Result<Value> {
        eprintln!("self={self:p}");
        let result = Ok(json!({"active":2,"count":self.count,
        "monitors":[{"index":0,"connector":"DP-1","x":0,"y":-1080,"width":1920,"height":1080}],
        "windows":[{"id":"42","pid":0,"workspace":2,"app":"layout-test.desktop","class":"layout-test","title":"backups","monitor":"DP-1","rect":[0,-1080,960,1080]},
                   {"id":"43","pid":0,"workspace":2,"app":"layout-test.desktop","class":"layout-test","title":"other","monitor":"DP-1","rect":[960,-1080,960,1080]}]}));
        eprintln!("{result:?}");
        result
    }
    fn action(&self, action: Value) -> Result<Value> {
        self.actions.borrow_mut().push(action);
        Ok(json!({"ok":true}))
    }
}

/// Exercise the public dispatcher with an isolated store and injected desktop.
/// Parameters: args - public CLI tokens; store - temporary profile storage; desktop - injected bridge.
/// Returns: the public command output or rejection.
pub(super) fn call(args: &[&str], store: &Store, desktop: &dyn Bridge) -> Result<String> {
    eprintln!("args={args:?}, store={:?}, desktop={desktop:p}", store.root);
    let result = run(
        &args.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        store,
        desktop,
    );
    eprintln!("{result:?}");
    result
}
