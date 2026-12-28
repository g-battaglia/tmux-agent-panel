# tmux Agent Panel

Jump between Pi, Codex, Claude Code and OpenCode threads across tmux sessions. Filters and scrolling are shared. Git and Activity stay local.

<img src="assets/agents.png" width="340" alt="Four example threads grouped by repository, with Git changes below">

## Install

```sh
git clone https://github.com/g-battaglia/tmux-agent-panel.git ~/.tmux/plugins/tmux-agent-panel
cd ~/.tmux/plugins/tmux-agent-panel && cargo build --locked --release
```

Add to `tmux.conf` and reload:

```tmux
set -g mouse on
set -g focus-events on
set -go @sidebar_visible on
run-shell '~/.tmux/plugins/tmux-agent-panel/tmux-agent-sidebar.tmux'
```

**Prefix + e** toggles the panel. Focus it with your tmux pane shortcut. **↑ / ↓** cycle threads, **Enter** opens one, **Esc** cancels. **Tab / Shift+Tab** cycle filters, **r** filters repositories. **Space** switches panels; **Tab** below switches Activity/Git.

Pi and interactive Codex are detected automatically. For hooks, run `target/release/tmux-agent-sidebar setup codex` or `setup claude` and merge the JSON into `~/.codex/hooks.json` or `~/.claude/settings.json`. For OpenCode, link [opencode.js](opencode.js) into `~/.config/opencode/plugins/` and put `target/release` on `PATH`.

[MIT](LICENSE) · Based on [hiroppy's tmux-agent-sidebar](https://github.com/hiroppy/tmux-agent-sidebar), with fixes by [KAI KUGLER](https://github.com/hiroppy/tmux-agent-sidebar/pull/141) and [Gabor Barany](https://github.com/hiroppy/tmux-agent-sidebar/pull/159).
