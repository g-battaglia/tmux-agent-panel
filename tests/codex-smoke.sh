#!/usr/bin/env bash
# Exercise terminal status hints on a private server, without an account or API call.
# Usage: bash tests/codex-smoke.sh [absolute-binary-path]
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
binary=${1:-"$root/target/release/tmux-agent-sidebar"}
[[ -x "$binary" && "$binary" == /* ]] || exit 1
sandbox=$(mktemp -d /tmp/sidebar-codex.XXXXXXXX)
export HOME="$sandbox" SHELL=/bin/sh LANG=en_US.UTF-8
unset TMUX TMUX_PANE
cd "$sandbox"
t() { tmux -S "$sandbox/test.sock" -f /dev/null "$@"; }
cli() { TMUX="$sandbox/test.sock,0,0" "$binary" "$@"; }
cleanup() {
    t kill-server 2>/dev/null || true
    rm -rf -- "$sandbox"
}
trap cleanup EXIT
# A symlink still reports 'sleep' on macOS. Build a tiny native foreground job
# so both tmux and ps see 'codex', without copying a platform-signed binary.
cc -x c -o codex - <<'C'
#include <unistd.h>
int main(void) { sleep(60); return 0; }
C
ln -s /usr/bin/false curl
export PATH="$sandbox:$PATH"
t new-session -d -x 140 -y 30 -s smoke 'exec sleep 60'
t set -g @sidebar_bottom_height 0
t set -g @sidebar_agents_frame on
t set -g @sidebar_pulse off
sidebar=$(t split-window -hdP -F '#{pane_id}' -l 37 "$binary")
wait_for_row() {
    local n
    for n in {1..50}; do
        if t capture-pane -pt "$sidebar" | grep -Fq "$1"; then return; fi
        sleep 0.1
    done
    t list-panes -F '#{pane_id} #{pane_current_command} #{alternate_on} #{@pane_agent}' >&2
    t capture-pane -pt "$sidebar" >&2
    exit 1
}
# A plain CLI process without an interactive display must not become an agent.
t respawn-pane -kt %0 'exec "$HOME/codex" 60'
wait_for_row '≡ All   0'
sleep 1.2
wait_for_row '≡ All   0'
# TUI in the alternate screen and in inline mode. A stale shell title or a
# background daemon must not be enough to keep the row alive after exit.
t respawn-pane -kt %0 'printf "\033[?1049h\033]2;First | project\007"; exec "$HOME/codex" 60'
wait_for_row '○ codex · First'
t select-pane -t %0 -T 'Renamed | project'
wait_for_row '○ codex · Renamed'
t respawn-pane -kt %0 'printf "\033]2;Inline | project\007Working (esc to interrupt)"; exec "$HOME/codex" 60'
wait_for_row '● codex · Inline'
# Discovery must agree with the panel without exposing terminal text in the inventory.
[[ $(cli list) == $'%0\tcodex\trunning\tsmoke\t@0\t'* ]]
[[ $(cli read %0) == 'Working (esc to interrupt)' ]]
t respawn-pane -kt %0 'printf "\033[?1049h\033]2;Approval | project\007Would you like to run the following command?"; exec "$HOME/codex" 60'
wait_for_row '◐ codex · Approval'
[[ -z $(t show -pqt %0 -v @pane_agent) && -z $(t show -pqt %0 -v @pane_status) ]]
t respawn-pane -kt %0 'printf "\033]2;Approval | project\007"; exec sleep 60'
wait_for_row '≡ All   0'
[[ $(cli list --json) == '[]' ]]
echo 'OK: Codex TUI, inline mode, titles, idle/running/waiting, no persistent metadata, exit'

# A Claude Stop hook may mark a still-active turn idle. Keep a second Claude
# pane idle even though it has a completion glyph and a stale interrupt hint.
cp codex claude
other=$(t new-window -dP -F '#{pane_id}' 'printf "\033[?1049h  esc to interrupt\033[24;1H✻ Worked for 10s · done"; exec "$HOME/claude"')
t respawn-pane -kt %0 'printf "\033[?1049h\033[24;1H✳ Working… (1m 2s)\033[30;1H  ⏵⏵ accept edits · esc to interrupt"; exec "$HOME/claude"'
for pane in %0 "$other"; do
    t set -pt "$pane" @pane_agent claude
    t set -pt "$pane" @pane_status idle
done
wait_for_row '● claude'
wait_for_row '○ claude'
[[ $(cli list) == *$'%0\tclaude\trunning\t'* ]]
[[ $(t show -pqt %0 -v @pane_status) == idle ]]
t set -pt %0 @pane_status waiting
wait_for_row '◐ claude'
t set -pt %0 @pane_status idle
t respawn-pane -kt %0 'printf "\033[?1049h\033[24;1H✻ Worked for 1m 2s · done\033[30;1H  ⏵⏵ accept edits"; exec "$HOME/claude"'
wait_for_row '○ Idle  2'
[[ $(cli list) == *$'%0\tclaude\tidle\t'* ]]
echo 'OK: Claude live interrupt footer overrides stale idle only for its own turn'
