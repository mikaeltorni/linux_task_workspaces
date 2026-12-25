mod bridge;
pub mod chrome;
mod commands;
pub mod config;
pub mod continuity;
pub mod folders;
mod harbor;
pub mod hotkeys;
pub mod installer;
pub mod runtime;
mod session_environment;
mod store;
pub mod terminals;
pub mod tmux;
mod windows;

pub use bridge::{home, output, spawn, Bridge, Desktop};
pub(crate) use commands::prepare_profile;
pub use commands::{ensure, reconcile, run};
pub use store::{OperationLock, Store};
pub use windows::{capture, command_argv, restore_windows};

use serde_json::Value;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}
