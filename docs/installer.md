# Linux Task Workspaces: installer and development reference

[Back to the README](../README.md)

## What the installer does

- Copies the `tws` binary to `~/.local/bin/tws`. Without `TW_BINARY` it builds
  the binary with Cargo. If Cargo is missing, it downloads rustup-init 1.29.3
  (x86_64 only), verifies its SHA-256 checksum and installs a stable toolchain
  in your home directory. An older toolchain needs `rustup update stable`.
- Checks for the packages `tmux`, `libglib2.0-bin`, `libgtk-3-bin`, `kitty`,
  `build-essential`, `curl` and `ca-certificates`. Run as a normal user, it
  prints the `sudo apt-get install` commands for missing ones.
- Deploys the GNOME extension and enables it, sets the configuration shortcut
  and starts the user service.

### Offline installation

`TW_BINARY=/path/to/prebuilt/tws TW_INSTALL_OFFLINE=1 bash install.sh --default`
copies the files without downloading anything or touching desktop settings and
services. Without `TW_BINARY`, an offline install still builds if Cargo is
already present. Activate the service afterwards as shown in the
[tmux restore guide](tmux-continuity.md#service-and-manual-commands).

### Keep a setting after login

The background service and GNOME shortcuts start outside your terminal, so they do
not see variables exported in `~/.bashrc`. If you change `TW_CONFIG_HOME` only in
your shell, the service keeps using the default folder. To set a variable for the
whole login session, put it in a file such as
`~/.config/environment.d/task-workspaces.conf`:

```ini
TW_CONFIG_HOME=${HOME}/my-task-workspaces
TW_WINDOW_TIMEOUT=30
```

Log out and back in to apply it. Changing the folder does not move existing tasks;
copy them yourself first, including the hidden `.continuity` folder.

### Installer logs and records

| Variable | Default | What it does |
| --- | --- | --- |
| `ISC_LOG_DIR` | `.log` in this checkout | Folder for the installer log |
| `ISC_LOG_NAME` | `installer_components.log` | Log file name |
| `ISC_LOG_LEVEL` | `debug` | Least important message to log: `verbose`, `debug`, `info`, `warn` or `error` |
| `XDG_STATE_HOME` | `~/.local/state` | Parent folder for the installer's records in `isc/receipts/linux_task_workspaces/` |

The chosen command name is always recorded in
`~/.local/state/task-workspaces/installer-command`, so uninstalling finds it.

### Remove everything

Clear each task's shortcuts while `tws` is still installed, then uninstall:

```bash
tws list
tws configure backups --open ''
tws configure backups --close ''
bash install.sh --uninstall task_workspaces
```

Repeat the two `configure` commands for every task. Your saved tasks and terminal
history stay in `~/.config/task-workspaces`, or in `TW_CONFIG_HOME` if you set it.
Delete that folder only if you no longer need them; this cannot be undone. Packages
and any Rust toolchain the installer added also stay, because other programs may use
them.

## GNOME extension and service

- Extension `task-workspaces@local` (GNOME Shell 45–48) deploys to
  `~/.local/share/gnome-shell/extensions/task-workspaces@local/` and exposes the
  D-Bus interface `org.gnome.Shell.Extensions.TaskWorkspaces` (window snapshot
  and launch calls used by the CLI).
- systemd user unit `~/.config/systemd/user/task-workspaces.service` runs
  `tws _watch` (20 s reconcile loop, `graphical-session.target`),
  `ExecStop=tws _checkpoint-all`, `KillMode=process`.
- Packages/toolchain: `tmux libglib2.0-bin libgtk-3-bin kitty build-essential curl ca-certificates`,
  plus a pinned rustup-init 1.29.3 (SHA-256 verified) and Rust 1.85+.
- Config/state: `~/.config/task-workspaces/ID.json` (private permissions) and
  `~/.config/task-workspaces/.continuity/ID/checkpoint.json` (plus
  `checkpoint.previous.json`; four generations retained).

## Installer commands

Run these commands from this checkout. The component IDs printed by discovery
are the same IDs used by the terminal menu and programmatic actions.

| Command | Behavior |
| --- | --- |
| `bash install.sh` | Open component selection on a terminal; use the default/config selection otherwise. |
| `bash install.sh --help` | Show accepted options (`-h` is equivalent). |
| `bash install.sh --list-components` | Print component IDs, labels and defaults. |
| `bash install.sh --default` | Apply default-on components. |
| `bash install.sh --all` | Apply every component. |
| `bash install.sh --select ID,...` | Apply exactly the named components. |
| `bash install.sh --reconfigure ID,...` | Reapply those components through the same install operations. |
| `bash install.sh --uninstall ID,...` | Run the selected removal operations. |
| `bash install.sh --detect` | Print `ID<TAB>installed` or `ID<TAB>absent`. |
| `bash install.sh --export-selection` | Print selection JSON without applying it. |

Use `--config default.json` to select Task Workspaces or `--config empty.json`
to start with no component selected. Both files live in `installation_configs/`.
Combine either option with `--export-selection` to preview the selection.
The shared interface accepts `--auth` for authenticated component actions.
`--config=NAME`, `--select=ID,...`, `--reconfigure=ID,...`,
`--uninstall=ID,...` and `--configure-component=ID` are equivalent forms.
Advanced discovery is available through `--list-configurable-components`,
`--list-select-configure-components` and `--list-component-config-values`;
`--configure-component ID` opens an available nested screen. Atomic owners
return empty advanced listings and reject unavailable nested configuration.

Explicit `--select ""` selects no optional components; a defined mandatory core
or installation preflight still runs. `--uninstall ""` is a no-op. Unknown or
duplicate IDs, missing operands and conflicting modes reject before component
installation/removal. Help, discovery, detection and export perform no installation.
Cancelling the component menu performs no install/removal. Configuration screens
may save their own settings when explicitly accepted.

The shared terminal screen uses arrows to move, Space to toggle, Enter to
apply and `q`/Escape to cancel; installed components support `u` for removal.
A right-arrow detail action appears where the owner provides configuration.
Removal-only selections skip core installation.

The licensed `.installer-support/` package is generated by
`linux_installation_scripts_functions`; `manifest.json` records provenance and
SHA-256 hashes, and `LICENSE.md` retains the MIT grant. It is a shared library
subset, not an application checkout. The default bootstrap requires no private
download or sibling repository. Explicit `ISC_COMPONENT_LIB_DIR` /
`ISC_FUNCTIONS_DIR` overrides remain available for development and the old setup
chain. Regenerate support from its owner rather than editing copies. Bash and
Python 3 are needed for this library; project build/runtime requirements above
still apply.

The atomic `task_workspaces` component installs the CLI, GNOME bridge and
user service. `TW_BINARY=/path/to/tws` supplies a prebuilt binary;
`TW_INSTALL_OFFLINE=1` suppresses package/toolchain downloads and live desktop
configuration. `TW_COMMAND` selects the recorded command alias and
`TW_INSTALL_HOME` selects the target home. Removal retains saved profiles and
tmux sessions while removing the owned CLI, extension and service.

For example, inspect IDs first, then use the same ID with either interface:

```bash
bash install.sh --list-components
bash install.sh --select task_workspaces
bash install.sh --detect
bash install.sh --uninstall task_workspaces
```

## Internal and test-only variables

`ACC_TMUX_SESSION` belongs to Linux Agent Command Center. When it is set, `tws`
uses it to recognise that monitor session and leave it out of saved tasks.
`TW_REPO_SOURCE=/path/to/linux_task_workspaces` is a setting of the stack's setup
chain, which can install from another checkout or bare repository. This repository's
`install.sh` does not read it. `TW_INSTALLED_COMMAND` is an internal installer
value, not a setting.

`TW_TEST_PIN`, `TW_TEST_SIG_HASH`, `TW_TEST_SHA256_FAIL`, `TW_TEST_CURL_FAIL`
(`tests/installer_contract.rs`), `TW_TEST_CHROME_FILE` (`tests/chrome.rs`) and
`TW_BOOT_PROBE_ROOT` / `TW_BOOT_PROBE_EXPECTED` (`tests/startup_environment.rs`).

Extension and service entrypoints, not meant to be run by hand: `_activate`,
`_dismiss`, `_startup`, `_watch`, `_checkpoint-all`, `_record-pane FILE` and
`_restore-pane DESCRIPTOR`. `install.sh` calls
`_install SOURCE BINARY COMMAND HOTKEY OFFLINE` once the binary is available. A binary
given through `TW_BINARY` must therefore come from the same version as the checkout.

## Run the tests

Checks: `cargo test --locked`, `cargo clippy --locked --all-targets -- -D warnings`,
`cargo fmt --check`, and `node --test tests/*.test.mjs`. Tests isolate the desktop,
tmux server and installation home. Terminal checks use headless pseudo-terminals
(`script` from util-linux), real isolated tmux clients, and simulated GNOME
windows. Standalone checks use an empty home and system-only PATH with no ACC
installation. See [tests/COVERAGE.md](../tests/COVERAGE.md) for the saved cases.
Startup-environment checks use private D-Bus managers and headless application
probes, including display values imported after an initial attempt in the same
watcher-like process. They never open GUI windows or reboot the machine.
Capture/restoration diagnostics print parameters and results to stderr; CLI
output, including `tws ID show` JSON, stays on stdout.
