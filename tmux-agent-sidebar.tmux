#!/usr/bin/env bash
# Load only a binary belonging to this checkout. Another version on PATH may
# have different hooks or key bindings. Never download code during tmux startup.
set -euo pipefail
root=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
for binary in "$root/target/release/tmux-agent-sidebar" "$root/bin/tmux-agent-sidebar"; do
    if [[ -x "$binary" ]]; then
        tmux set -g @agent_sidebar_bin "$binary"
        tmux source-file "$root/agent-sidebar.conf"
        exit 0
    fi
done
tmux display-message 'tmux Agent Panel: build the plugin with cargo build --locked --release, then reload tmux.conf'
exit 1
