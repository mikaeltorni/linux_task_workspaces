# Linux Task Workspaces — GNOME workspace and tmux snapshot CLI

This repository is part of [Mt_stack](https://github.com/mikaeltorni/mt_stack), a collection of independent Linux setup projects.

The Mt_stack workstation profile checks for tmux before installing `task_workspaces`.
It reuses an existing tmux installation. If tmux is missing, it runs the `tmux`
component from [Linux Installations Setup](https://github.com/mikaeltorni/linux_installations_setup)
and verifies it before continuing.

Linux Task Workspaces is a GNOME workspace and tmux snapshot CLI for users who want to save
and restore named window layouts, monitors, and terminal sessions.

Arrange the windows for a task, save them under a name such as `backups`, and the
`tws` command can bring them back on the right workspace and monitor. A small GNOME
extension lets `tws` see and place windows. A background user service restores tasks
after login. Saved terminal sessions use tmux, a tool that keeps terminal programs
running after their window closes.

[![Last commit](https://img.shields.io/github/last-commit/mikaeltorni/linux_task_workspaces)](https://github.com/mikaeltorni/linux_task_workspaces/commits/master)
[![Commit activity](https://img.shields.io/github/commit-activity/m/mikaeltorni/linux_task_workspaces)](https://github.com/mikaeltorni/linux_task_workspaces/graphs/commit-activity)
[![Issues](https://img.shields.io/github/issues/mikaeltorni/linux_task_workspaces)](https://github.com/mikaeltorni/linux_task_workspaces/issues)

[Quick start](#quick-start) · [Commands](#tws-command-reference) · [Environment variables](#environment-variables) · [Tmux restore](#tmux-continuity-after-reboot) · [FAQ](#gnome-workspace-and-tmux-snapshot-cli-faq) · [MIT license](LICENSE)

## What Task Workspaces saves and restores

- Window positions, sizes and monitors for each named task.
- Chrome windows with their profile and tab URLs, and Nautilus folders.
- Tmux sessions: windows, panes, directories, layout and captured output.
- Up to 36 numbered GNOME workspaces, with tasks assigned to the ones you choose.
- Optional open and close shortcuts, checked for conflicts before they are saved.

## Requirements

- **Tested on:** Ubuntu 24.04.5 LTS (x86_64) with GNOME Shell 46 on X11, the workstation VM used for verification.
- **Declared support:** GNOME Shell 45–48 (extension `metadata.json`).
- **Packages:** `tmux`, `libglib2.0-bin`, `libgtk-3-bin`, `kitty`, `build-essential`, `curl` and `ca-certificates`. The installer prints the `sudo` command for any that are missing.
- **Build tools:** Rust 1.85+ and a C linker. If Cargo is missing, the installer downloads a checksum-verified Rust toolchain into your home directory (x86_64 only).
- Bash and Python 3 for the installer. No account or API key is needed.

## Quick start

Run the installer as your desktop user, not as root:

```bash
git clone --depth 1 https://github.com/mikaeltorni/linux_task_workspaces.git
cd linux_task_workspaces
bash install.sh --select task_workspaces
~/.local/bin/tws --help
```

If `tws` is not found by name, add `~/.local/bin` to your `PATH`.

After installing or updating the extension, log out and back in so GNOME loads it.
On X11, if the managed reload helper is installed, you can instead run
`"$HOME/.local/bin/gnome-shell-reload"`. It sounds a warning before restarting
GNOME Shell in place.

### Check, update or uninstall Task Workspaces

```bash
bash install.sh --detect                                      # installed or absent
git pull && bash install.sh --reconfigure task_workspaces     # update
bash install.sh --uninstall task_workspaces                   # remove
```

Uninstalling removes the command, extension, service and wizard shortcut. It keeps your
saved tasks, task shortcuts, running tmux sessions and installed packages. See
[remove everything](docs/installer.md#remove-everything) to clear those too.

### Other ways to install

- Run `bash install.sh` for a menu, or `bash install.sh --default` without prompts.
- Choose this project in the [mt_stack](https://github.com/mikaeltorni/mt_stack) installer, which installs tmux first when needed.
- Install a prebuilt binary without network access; see [offline installation](docs/installer.md#offline-installation).

The [installer reference](docs/installer.md) lists every option.

## Save and restore a workspace

Arrange your windows, attach any tmux sessions in Kitty, then run:

```bash
tws configure backups --workspace 3   # create the task on GNOME workspace 3
tws backups load                      # move its windows there
tws backups save                      # save the current arrangement
```

A task given a workspace number uses `always` mode: missing windows are reopened
automatically. To use an automatic slot and an open shortcut instead, run
`tws configure backups` and keep `-` at the workspace question.

Run `tws backups save` again whenever you change the arrangement. The
[usage guide](docs/usage.md) explains modes, slots and window capture.

## Command, hotkey, and settings reference

### `tws` command reference

| Command | What it does |
| --- | --- |
| `tws create ID` | Save the current workspace's windows as a new task in a new slot |
| `tws list` | List saved tasks |
| `tws ID show` | Print the saved task as JSON |
| `tws ID save` | Replace the saved layout with the current one |
| `tws ID checkpoint` | Save tmux state only |
| `tws ID load` | Open or reuse the windows and restore their placement |
| `tws ID hide` | Minimize the task's windows |
| `tws ID close` | Close the windows; tmux jobs keep running |
| `tws configure [ID]` | Open the setup wizard |
| `tws configure ID --workspace 1-36` | Assign a numbered workspace |
| `tws configure ID --mode always\|on-demand` | Reopen windows automatically, or only when asked |
| `tws configure ID --open CHORD` or `--close CHORD` | Set a shortcut, for example `Super+B` |
| `tws configure ID --close-action hide\|close` | Choose what the close shortcut does (default `hide`) |
| `tws configure ID --launch INDEX JSON_ARGV` | Set the command that opens one saved window |
| `tws configure --launcher CHORD` | Change the wizard's shortcut |
| `tws edit ID` or `tws ID edit` | Edit a task in the wizard; add `--json` for an editor or `--file PATH` to load a file |
| `tws conflicts CHORD` | Show what already uses a shortcut |
| `tws --help` | Show the command summary |

### Keyboard shortcuts and gsettings

**Ctrl+Alt+Super+W** opens the setup wizard. Task shortcuts are off until you set
them. Both kinds are stored as GNOME custom shortcuts, so `tws` can change them and
they also appear in GNOME Settings. The extension has no GSettings schema of its own.

| Setting | Where GNOME stores it |
| --- | --- |
| Wizard shortcut | `/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/tws-configuration-launcher/` (`name`, `command`, `binding`) |
| Task shortcuts | `…/custom-keybindings/tws-<id>-<role>/` with the same keys |
| List of custom shortcuts | `org.gnome.settings-daemon.plugins.media-keys custom-keybindings` |
| Enabled extension | `task-workspaces@local` in `org.gnome.shell enabled-extensions` |

### Environment variables

Set these for one command, for example `TW_WINDOW_TIMEOUT=30 tws backups load`, or export
them in your shell. The installer does not save them for you. The background service and
keyboard shortcuts do not read your shell's settings; see
[keep a setting after login](docs/installer.md#keep-a-setting-after-login).

| Variable | Default | What it does |
| --- | --- | --- |
| `TW_CONFIG_HOME` | `${XDG_CONFIG_HOME:-~/.config}/task-workspaces` | Folder for saved tasks and tmux checkpoints |
| `TW_TERMINAL` | `kitty` | Terminal for the wizard shortcut; read by the installer and `tws configure --launcher` when they set it |
| `TW_EDITOR` | `$EDITOR`, then `nano` | Editor for `tws edit ID --json` |
| `TW_WINDOW_TIMEOUT` | `15` | Seconds `load` waits for a launched window |
| `TW_EDIT_ID` / `TW_LOAD_ID` | unset | `TW_EDIT_ID=ID tws` edits a task; `TW_LOAD_ID=ID tws` loads it |
| `TW_RECORDER_BINARY` | the running `tws` | Program that records tmux pane output |

Installer only:

| Variable | Default | What it does |
| --- | --- | --- |
| `TW_COMMAND` | `tws` | Adds a second command name, for example `tasks`; `tws` stays |
| `TW_CONFIG_HOTKEY` | `Control+Alt+Super+W` | Wizard shortcut; `none` skips it. An existing shortcut is kept when unset |
| `TW_BINARY` | builds `target/release/tws` | Installs this prebuilt binary instead of building |
| `TW_INSTALL_OFFLINE` | `0` | `1` skips downloads and leaves desktop settings and services untouched |
| `TW_INSTALL_HOME` | your home directory | Installs into another home directory |

Log and install-record locations are in the
[installer reference](docs/installer.md#installer-logs-and-records).
Internal and test-only variables are in the [installer reference](docs/installer.md#internal-and-test-only-variables).

## Tmux continuity after reboot

The service saves task tmux sessions every 20 seconds. After a reboot, `tws` restores
their layout, directories and captured output, and can resume supported Harbor jobs.
Other programs do not keep running through a reboot, so start them again yourself.
Checkpoints contain your terminal output; include the folder in backups and keep it
private. See the [tmux restore guide](docs/tmux-continuity.md) for storage and limits.

## GNOME workspace and tmux snapshot CLI FAQ

### How do I create a named task workspace?

From the workspace you want to remember, run `tws create backups`. Use `tws backups show` to inspect its saved state.

### How do I refresh an existing task layout?

Arrange the windows and terminal sessions the way you want them. Run `tws backups save` to update the saved layout for that task.

### Can I assign a task workspace to a numbered GNOME slot?

Yes. Run `tws configure backups --workspace 3` to choose workspace 3. Use `tws backups load` to restore its windows into the assigned workspace.

### How does this preserve tmux across a restart?

The service records tmux layout and pane output while you work. After a restart it starts a new session from that record. The [tmux restore guide](docs/tmux-continuity.md) describes what can be recovered.

### What tools do I need for standalone installation?

Bash, Python 3, Rust and a C linker, plus tmux if you want terminal sessions restored. The installer reports missing packages. No other mt_stack project is required.

### Why were my windows not restored after login?

First check that the extension is loaded: on Wayland, a new or updated extension needs a logout and login. Then read the service status and log:

```bash
systemctl --user status task-workspaces.service --no-pager
journalctl --user -u task-workspaces.service -b --no-pager
```

### What if the installer reports missing packages or a failed build?

Run the `sudo apt-get install` commands it prints, then run `bash install.sh --select task_workspaces` again. If your Rust version is too old, run `rustup update stable` first. Automatic Rust setup works only on x86_64; on other computers, install Rust 1.85+ yourself.

### Why does `tws` say another operation is in progress?

Only one `tws` operation can change tasks at a time, and the service runs every 20 seconds. Wait a moment and run the command again.

## Related Linux workspace projects

- [Linux Workspaces Setup](https://github.com/mikaeltorni/linux_workspaces_setup) manages general GNOME workspace behavior and per-app rules.

## Development and license

[Run the tests](docs/installer.md#run-the-tests) before sending a change, and report problems in [issues](https://github.com/mikaeltorni/linux_task_workspaces/issues).

Linux Task Workspaces uses the [MIT license](LICENSE). It is provided as is, without warranty; read the [disclaimer](docs/disclaimer.md).
