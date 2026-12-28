---
name: tmux-agent-panel
description: Install, update or troubleshoot tmux Agent Panel without interrupting running agents.
---

## Install or update

1. Locate the active tmux config and check `@agent_sidebar_bin`. Reuse the existing checkout. Never load two sidebar plugins or overwrite local changes.
2. Build from the checkout root with `cargo build --locked --release`. The executable is still named `tmux-agent-sidebar` for hook compatibility.
3. Load `tmux-agent-sidebar.tmux` once through TPM or `run-shell`. Enable `focus-events` for keyboard focus and `mouse` for clicks. Set `@sidebar_visible` only if unset; respect a deliberately hidden panel.
4. Verify the binary path, panel visibility and work-pane focus. Never restart the tmux server or replace a work pane.

## Missing agents

Check the pane’s foreground process and hook metadata first. Pi and interactive Codex support detection without hooks. An empty `@pane_agent` alone is not a failure.

For hook integration, the binary’s `setup claude` and `setup codex` commands print JSON. Review it before merging into `~/.claude/settings.json` or `~/.codex/hooks.json`. Preserve unrelated hooks and avoid duplicates. OpenCode uses `opencode.js`.

## Verify changes

Run `cargo fmt --check`, `cargo test --locked` and `cargo clippy --locked --all-targets -- -D warnings`. Test navigation, synchronization and Codex detection with the `tests/*-smoke.*` scripts on their private sockets. Never send test keystrokes to a live session.
