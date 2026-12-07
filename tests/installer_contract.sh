#!/usr/bin/env bash
# Run: bash tests/installer_contract.sh /absolute/path/to/tws
# Coverage: help without helper/network access; clean user installation bootstraps
# a target-home toolchain from the pinned rustup-init release (published .sha256
# must equal the pinned constant, sha256sum -c must pass before the binary runs);
# reuse is idempotent; offline skips network/desktop; tampered checksum, failed
# sha256sum -c and failed download all abort before rustup-init runs.
# Fake commands intercept every download, build, settings and service operation.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
fixture=$(mktemp -d)
trap 'rm -rf "$fixture"' EXIT
mkdir -p "$fixture/repo" "$fixture/home" "$fixture/bin" "$fixture/framework"
cp "$root/install.sh" "$root/Cargo.toml" "$fixture/repo/"
cp -r "$root/extension" "$root/installer" "$root/.installer-support" "$fixture/repo/"
cp -r "$root/.installer-support/." "$fixture/framework/"
export TWS_INSTALL_HOME="$fixture/home" ISC_FUNCTIONS_DIR="$fixture/framework"
export TWS_TEST_BINARY="$1" TWS_TEST_CALLS="$fixture/calls"
export PATH="$fixture/bin:/usr/bin:/bin"
# The installer must bootstrap from the pinned archive, never from sh.rustup.rs.
! rg -q 'sh\.rustup\.rs' "$root"
pin=$(rg -o '^RUSTUP_INIT_SHA256=[0-9a-f]{64}$' "$root/install.sh" | cut -d= -f2)
[[ "$pin" == b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55 ]]
export TWS_TEST_PIN="$pin"
cat > "$fixture/bin/curl" <<'SCRIPT'
#!/bin/bash
printf 'curl %s\n' "$*" >> "$TWS_TEST_CALLS"
if [[ "${TWS_TEST_CURL_FAIL:-0}" == 1 ]]; then
    exit 22
fi
destination='' url=''
while (($#)); do
    case "$1" in
        -o) destination=$2; shift 2 ;;
        http*) url=$1; shift ;;
        *) shift ;;
    esac
done
if [[ "$url" == *.sha256 ]]; then
    printf '%s *./rustup-init\n' "${TWS_TEST_SIG_HASH:-$TWS_TEST_PIN}" > "$destination"
else
    cat > "$destination" <<'RUSTUP_INIT'
#!/bin/bash
printf 'rustup-init %s\n' "$*" >> "$TWS_TEST_CALLS"
mkdir -p "$HOME/.cargo/bin"
cat > "$HOME/.cargo/bin/cargo" <<'CARGO'
#!/bin/bash
printf 'cargo\n' >> "$TWS_TEST_CALLS"
while (($#)); do
    if [[ "$1" == --manifest-path ]]; then manifest=$2; shift 2; else shift; fi
done
mkdir -p "$(dirname "$manifest")/target/release"
cp "$TWS_TEST_BINARY" "$(dirname "$manifest")/target/release/tws"
CARGO
chmod +x "$HOME/.cargo/bin/cargo"
RUSTUP_INIT
    chmod +x "$destination"
fi
SCRIPT
cat > "$fixture/bin/sha256sum" <<'SCRIPT'
#!/bin/bash
printf 'sha256sum %s\n' "$*" >> "$TWS_TEST_CALLS"
if [[ "${TWS_TEST_SHA256_FAIL:-0}" == 1 ]]; then
    printf 'sha256sum: FAILED\n' >&2
    exit 1
fi
if [[ "${1:-}" == -c && ! -f "${2:-}" ]]; then
    printf 'sha256sum: %s: No such file or directory\n' "${2:-}" >&2
    exit 1
fi
exit 0
SCRIPT
cat > "$fixture/bin/uname" <<'SCRIPT'
#!/bin/bash
printf 'x86_64\n'
SCRIPT
cat > "$fixture/framework/installer_helpers.sh" <<'HELPERS'
# Run a fixture command with isolated user context.
# Parameters: $@ - command and arguments. Returns: command exit status.
run_as_target() {
    printf 'arguments=%s\n' "$*" >&2
    local status=0
    env HOME="$TARGET_HOME" "$@" || status=$?
    printf '%s\n' "$status" >&2
    return "$status"
}
# Emulate a non-root installation.
# Parameters: none. Returns: one.
is_root() { printf 'parameters=none\n1\n' >&2; return 1; }
HELPERS
for name in gsettings gnome-extensions systemctl dpkg-query; do
    cat > "$fixture/bin/$name" <<'COMMAND'
#!/bin/bash
printf '%s\n' "${0##*/}" >> "$TWS_TEST_CALLS"
if [[ "${0##*/}" == dpkg-query ]]; then printf 'install ok installed\n'; fi
if [[ "${0##*/}" == gsettings ]]; then printf "['task-workspaces@local']\n"; fi
COMMAND
done
chmod +x "$fixture/bin/"*
bash "$fixture/repo/install.sh" --help
[[ ! -e "$TWS_TEST_CALLS" ]]
bash "$fixture/repo/install.sh"
[[ $(rg -c '^rustup-init ' "$TWS_TEST_CALLS") == 1 ]]
rg -q -F 'rustup-init -y --default-toolchain stable --profile minimal --no-modify-path' "$TWS_TEST_CALLS"
rg -q -F 'curl --proto =https --tlsv1.2 -fsSL https://static.rust-lang.org/rustup/archive/1.29.3/x86_64-unknown-linux-gnu/rustup-init -o ' "$TWS_TEST_CALLS"
rg -q -F 'curl --proto =https --tlsv1.2 -fsSL https://static.rust-lang.org/rustup/archive/1.29.3/x86_64-unknown-linux-gnu/rustup-init.sha256 -o ' "$TWS_TEST_CALLS"
[[ $(rg -c '^sha256sum -c rustup-init.sha256$' "$TWS_TEST_CALLS") == 1 ]]
sha_line=$(rg -n '^sha256sum ' "$TWS_TEST_CALLS" | head -n 1 | cut -d: -f1)
init_line=$(rg -n '^rustup-init ' "$TWS_TEST_CALLS" | head -n 1 | cut -d: -f1)
[[ -n "$sha_line" && -n "$init_line" && "$sha_line" -lt "$init_line" ]]
boot_dir=$(rg -o -e ' -o \S+/rustup-init$' "$TWS_TEST_CALLS" | head -n 1 | sed -e 's/^ -o //' -e 's|/rustup-init$||')
[[ -n "$boot_dir" && ! -d "$boot_dir" ]]
"$fixture/home/.local/bin/tws" --help | rg -q 'ID load'
[[ -f "$fixture/home/.config/systemd/user/task-workspaces.service" ]]
bash "$fixture/repo/install.sh"
[[ $(rg -c '^rustup-init ' "$TWS_TEST_CALLS") == 1 ]]
before=$(wc -l < "$TWS_TEST_CALLS")
TWS_INSTALL_OFFLINE=1 TWS_BINARY="$1" bash "$fixture/repo/install.sh"
tail -n +$((before + 1)) "$TWS_TEST_CALLS" > "$fixture/offline"
! rg 'curl|rustup|systemctl|gsettings|gnome-extensions|sha256sum' "$fixture/offline"
before=$(wc -l < "$TWS_TEST_CALLS")
if HOME="$fixture/home" ISC_FUNCTIONS_DIR="$fixture/missing" TWS_INSTALL_OFFLINE=1 \
    TWS_BINARY="$1" bash "$fixture/repo/install.sh"; then exit 1; fi
[[ $(wc -l < "$TWS_TEST_CALLS") == "$before" ]]
# A tampered published checksum (pin mismatch) must abort before sha256sum -c and rustup-init.
rm -rf "$fixture/home/.cargo"
before=$(wc -l < "$TWS_TEST_CALLS")
if TWS_TEST_SIG_HASH=0000000000000000000000000000000000000000000000000000000000000000 \
    bash "$fixture/repo/install.sh" --select task_workspaces; then exit 1; fi
tail -n +$((before + 1)) "$TWS_TEST_CALLS" > "$fixture/tampered"
rg -q -F 'rustup/archive/1.29.3/x86_64-unknown-linux-gnu/rustup-init.sha256' "$fixture/tampered"
! rg -q '^sha256sum ' "$fixture/tampered"
! rg -q '^rustup-init ' "$fixture/tampered"
boot_dir=$(rg -o -e ' -o \S+/rustup-init$' "$fixture/tampered" | head -n 1 | sed -e 's/^ -o //' -e 's|/rustup-init$||')
[[ -n "$boot_dir" && ! -d "$boot_dir" ]]
# A failing sha256sum -c must abort before rustup-init runs.
rm -rf "$fixture/home/.cargo"
before=$(wc -l < "$TWS_TEST_CALLS")
if TWS_TEST_SHA256_FAIL=1 bash "$fixture/repo/install.sh" --select task_workspaces; then exit 1; fi
tail -n +$((before + 1)) "$TWS_TEST_CALLS" > "$fixture/checksum-failed"
rg -q '^sha256sum -c rustup-init.sha256$' "$fixture/checksum-failed"
! rg -q '^rustup-init ' "$fixture/checksum-failed"
# A failed download must abort before checksum verification and rustup-init.
rm -rf "$fixture/home/.cargo"
before=$(wc -l < "$TWS_TEST_CALLS")
if TWS_TEST_CURL_FAIL=1 bash "$fixture/repo/install.sh" --select task_workspaces; then exit 1; fi
tail -n +$((before + 1)) "$TWS_TEST_CALLS" > "$fixture/download-failed"
rg -q '^curl ' "$fixture/download-failed"
! rg -q '^sha256sum ' "$fixture/download-failed"
! rg -q '^rustup-init ' "$fixture/download-failed"
# A clean run after the failures still bootstraps and installs successfully.
bash "$fixture/repo/install.sh" --select task_workspaces
[[ $(rg -c '^rustup-init ' "$TWS_TEST_CALLS") == 2 ]]
cmp "$1" "$fixture/home/.local/bin/tws"
