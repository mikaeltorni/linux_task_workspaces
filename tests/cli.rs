// Run: cargo test --locked
// Coverage: create/list/show, same-app top-monitor geometry -> snapshot_contract;
// duplicate/invalid ID and malformed dispatch preserve saved state -> rejections;
// installed binary executes with isolated home -> installed_entrypoint;
// actual tmux session/window/pane/cwd snapshot, restore and live-job reuse -> tmux_contract.
// Configuration hotkeys and two-window restoration -> hotkey_configuration;
// malformed/ordinary key input leaves profile unchanged -> hotkey_configuration.
// Permanent extra slot, mode/close shortcuts, hide ownership, startup restoration
// without focus and invalid mode/shape preserve profile -> permanent_modes.
// GNOME conflicts, modifier/case aliases, own-binding reconfiguration, other
// task open/close collisions and unchanged profile -> conflict_contract;
// profile import and invalid shape/slot leave saved profile intact -> edit_contract.
// Real GSettings registration/readback, own path exclusion and collision
// unchanged-state -> launcher_settings in tests/installer_contract.rs.
// Per-window file-manager folder capture and explicit argv including spaces ->
// folder_contract; invalid argv/index preserves profile -> folder_contract.
// Save replaces task-only normal windows, retains settings/folders and browser
// profile/URL per window, preserves prior snapshot on capture ambiguity -> save_contract.
// Public load reuses two windows, opens two missing same-app windows separately,
// repeated load launches no duplicates, missing/extra args preserve profile,
// concurrent command is rejected without mutation -> load_contract / launch_contract.

#[path = "cli/assignment.rs"]
mod assignment;
#[path = "cli/configure.rs"]
mod configure;
#[path = "cli/sessions.rs"]
mod sessions;
#[path = "cli/store.rs"]
mod store;
#[path = "cli/support.rs"]
mod support;
#[path = "cli/tmux.rs"]
mod tmux;
