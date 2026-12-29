# Task workspaces

This standalone repository owns named task-workspace snapshots, their GNOME
bridge, tmux restoration, and task-specific shortcuts. General desktop settings
and numbered workspace shortcuts remain in their existing repositories.

The CLI and manager are Rust; only the GNOME bridge is JavaScript.
Use `cargo test --locked`, `cargo clippy --locked --all-targets -- -D warnings`,
`cargo fmt --check`, and
`node --test tests/*.test.mjs`; tests must mock the real desktop and isolate tmux.
Install with `bash install.sh` as the desktop user. Follow the selected shared
Linux configuration policy for deployment and activation.

## Installer performance

On targeted updates, reuse prerequisites only after their owner's detection
check confirms they are current. For missing, stale or uncertain results,
run the relevant setup and verify again. Honor explicit updates and reinstalls.
Check Cargo as the desktop user and preserve offline bootstrap restrictions.

Group compatible Rust targets in one `cargo build --locked` per workspace
and profile. Show progress and lock waits on stderr. Measure link-time
optimization costs before changing release settings.

Check clean and repeated installs in isolation. For overlapping builds,
verify shared cache behavior and final artifacts. Simulate detection and
build failures to ensure stale outputs cannot signal success.
