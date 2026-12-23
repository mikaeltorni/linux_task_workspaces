# Linux Task Workspaces: tmux session restore after reboot

[Back to the README](../README.md)

`tws` checkpoints the tmux sessions that belong to your tasks, so their layout,
directories and pane output can come back after a reboot.

## What is checkpointed

The watcher checkpoints managed tmux sessions every 20 seconds. `save` and
`tws ID checkpoint` also checkpoint them; the latter leaves the saved GUI layout
alone. Current tmux window indices, names, layouts, active panes and directories
are saved independently of the older manual window snapshot. Window names and
pane directories can include spaces and pipe characters. Hidden/on-demand
tasks keep recording their existing sessions without reopening their windows.
Missing sessions do not overwrite their last usable checkpoint with empty state.

Once checkpointing starts, pane output streams to private files and synchronizes
each received chunk. The first checkpoint captures complete pane history.
Later checkpoints reuse that durable base and its original stream offset while
saving the current layout, directories and supported jobs. They do not copy
the full scrollback every 20 seconds, which would block typing on the shared
tmux server for large histories. Each generation links its base capture so
pruning older generations preserves recovery. Legacy checkpoints upgrade on
their next capture; an interrupted recorder, changed stream identity or
detected truncation establishes a fresh base.

## What recovery shows

Recovery displays the captured tmux history followed by
output recorded after that capture. Displayed text is never submitted as shell
input. There can be slight overlap at the capture boundary. Live sessions keep
their existing processes; a single fresh idle shell created before restoration
can be recovered when its server generation differs from the saved checkpoint.
Active jobs and user-owned `pipe-pane` collectors are preserved; a foreign collector
causes an explicit checkpoint error rather than being replaced.

The same behavior applies to `tws ID checkpoint`, `tws ID save`, the `_watch`
service and its `_checkpoint-all` stop action. After installing an updated
`tws` binary, activate it silently with
`systemctl --user restart task-workspaces.service` and verify it with
`systemctl --user is-active task-workspaces.service`. Existing tmux jobs remain
running during this service restart.

## Where checkpoints are stored

Private state lives under `TW_CONFIG_HOME/.continuity/ID/` (or the default task
config directory). `checkpoint.json` is atomic and synchronized; a validated
`checkpoint.previous.json` supplies fallback if the current manifest is damaged.
If both are unusable, restoration reports the error and preserves the evidence.
Four recent snapshot generations and any generations referenced by the two
manifests are retained. Output streams remain saved, so disk use grows with
terminal output. Keep this directory with the profiles when backing them up.

## Service and manual commands

The service runs `_checkpoint-all` on stop without needing the GNOME bridge.
`KillMode=process` keeps a service restart from terminating tmux and terminal
children. The native internal forms `_record-pane FILE` and
`_restore-pane DESCRIPTOR` implement output recording and cold pane restoration;
they are created by `tws`, not required for normal setup. `TW_RECORDER_BINARY`
can override the executable used for those detached helpers; normally they use
the current `tws` executable. After an offline installation, activate the unit:

```sh
systemctl --user daemon-reload
systemctl --user enable task-workspaces.service
systemctl --user restart task-workspaces.service
```

For the `ppt` task on workspace 2, the normal commands are:

```sh
tws cli_task checkpoint
tws cli_task load
```

## Harbor jobs

Harbor descendants launched as `harbor run --job-name NAME --jobs-dir DIRECTORY`
(`-o` also works; the default is `jobs`) or `harbor jobs resume --job-path DIRECTORY`
(`-p` also works) are recognized when their durable `config.json` exists. After
server loss, `tws` invokes `harbor jobs resume` with the saved plugin names and
`PYTHONPATH`, retaining completed trials and retrying cancelled/unfinished work
according to Harbor's own resume rules. Reopening a live session does not resume
the same job again. If Harbor has redacted a trial's mount source, its original
job configuration restores that reference only when the match is unambiguous;
the trial's original config is saved as `config.tws-before-resume.json` first.
The Codex credential-file path is recovered from that job's existing mount
configuration. Other credential environment variables, valid credentials,
Harbor, its plugins and writable job artifacts must remain available. A resume
failure is shown in the restored pane and leaves its job artifacts intact.

## Limits of tmux recovery

Reboot ends processes and their in-memory state. Continuity restores durable
terminal/application state; it does not preserve arbitrary running processes.
Only output received by the recorder and synchronized files can survive power
loss. Layout changes since the last checkpoint, unavailable credentials, disk
failures, and output from before recording was enabled cannot be guaranteed.
Restoration is tested through isolated tmux server loss; tests never reboot the
desktop or run paid Harbor jobs.
