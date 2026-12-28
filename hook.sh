#!/usr/bin/env bash
# Hooks must not interrupt an agent while the panel is being rebuilt.
root=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
for binary in "$root/target/release/tmux-agent-sidebar" "$root/bin/tmux-agent-sidebar"; do
    if [[ -x "$binary" ]]; then
        exec "$binary" hook "$@"
    fi
done
exit 0
