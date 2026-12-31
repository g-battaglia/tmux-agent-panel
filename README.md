# tmux Agent Panel

**One tmux sidebar for all your AI coding agents.**

See which Claude Code, Codex, OpenCode or Pi thread needs input. Jump straight to its pane across tmux sessions, then check Git changes and recent activity without leaving the terminal.

**Homebrew** · `brew install g-battaglia/tap/tmux-agent-panel`

<img src="assets/agents.png" width="340" alt="tmux sidebar showing AI coding agents grouped by repository, live status filters and a Git diff summary">

[Setup & CLI](SKILL.md) · [MIT license](LICENSE)

With the [Monitor Pi bridge](https://github.com/g-battaglia/tmux-agents-monitor), the icon shows **chat status**. The second line shows independent jobs, active or queued agents, workflows and the last confirmed task report. An idle chat with running jobs matches both **Idle** and **Background**. **Work unknown** means a source has not reported; **Work stale** means the bridge missed three heartbeats. Neither indicates success or failure.

Based on [hiroppy's tmux-agent-sidebar](https://github.com/hiroppy/tmux-agent-sidebar), with fixes by [KAI KUGLER](https://github.com/hiroppy/tmux-agent-sidebar/pull/141) and [Gabor Barany](https://github.com/hiroppy/tmux-agent-sidebar/pull/159).
