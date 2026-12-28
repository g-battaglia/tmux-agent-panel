use std::process::Command;

pub fn run_tmux(args: &[&str]) -> Option<String> {
    let output = Command::new("tmux").args(args).output().ok()?;
    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        None
    }
}

/// Run a tmux command, returning trimmed stdout on success and stderr on failure.
/// Used by the spawn/remove flow so the UI can surface a meaningful error message
/// instead of a silent fallthrough.
pub fn run_tmux_capture(args: &[&str]) -> Result<String, String> {
    let output = Command::new("tmux")
        .args(args)
        .output()
        .map_err(|e| format!("failed to spawn tmux: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if stderr.is_empty() {
            format!("tmux exited with status {}", output.status)
        } else {
            stderr
        })
    }
}

pub fn display_message(target: &str, format: &str) -> String {
    run_tmux(&["display-message", "-t", target, "-p", format])
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// Resolve the session name containing `pane_id`. Returns `None` when tmux
/// can't find the pane (e.g. it has just been closed).
pub fn pane_session_name(pane_id: &str) -> Option<String> {
    Some(display_message(pane_id, "#{session_name}")).filter(|s| !s.is_empty())
}

/// Create a new tmux window in `session` whose initial cwd is `cwd` and whose
/// title is `name`. Returns `(pane_id, window_id)` on success — the window id
/// is used by the spawn flow to set markers at window scope so split panes
/// (e.g. Claude Code subagents) inherit them.
pub fn new_window(session: &str, cwd: &str, name: &str) -> Result<(String, String), String> {
    let out = run_tmux_capture(&[
        "new-window",
        "-t",
        session,
        "-c",
        cwd,
        "-n",
        name,
        "-P",
        "-F",
        "#{pane_id} #{window_id}",
    ])?;
    let mut parts = out.split_whitespace();
    let pane = parts
        .next()
        .ok_or_else(|| "new-window returned no pane id".to_string())?
        .to_string();
    let window = parts
        .next()
        .ok_or_else(|| "new-window returned no window id".to_string())?
        .to_string();
    Ok((pane, window))
}

/// Set a user option at window scope. Needed so markers survive through
/// split panes that inherit from the window. Returns an error so the
/// spawn flow can roll back when a marker the remove path relies on
/// cannot be written — silently dropping the failure would leave an
/// un-removable pane.
pub fn set_window_option(window: &str, key: &str, value: &str) -> Result<(), String> {
    run_tmux_capture(&["set", "-w", "-t", window, key, value]).map(|_| ())
}

/// Send a command line to `target` (a pane id) and press Enter so the shell
/// executes it. Used to launch the agent binary right after window creation.
/// The text is sent with `-l` (literal) so nothing in `command` can collide
/// with tmux key names (e.g. `Tab`, `BSpace`); Enter is issued as a
/// separate invocation so it's interpreted as the Return key.
pub fn send_command(target: &str, command: &str) -> Result<(), String> {
    run_tmux_capture(&["send-keys", "-t", target, "-l", command])?;
    run_tmux_capture(&["send-keys", "-t", target, "Enter"]).map(|_| ())
}

/// Kill the tmux window identified by `window_id` (e.g. `@7`).
pub fn kill_window(window_id: &str) -> Result<(), String> {
    run_tmux_capture(&["kill-window", "-t", window_id]).map(|_| ())
}

/// The last shared scroll position actually drawn in a sidebar's cached frame.
const PAINTED_SCROLL: &str = "@sidebar_painted_scroll";

/// Acknowledge a scroll only after the terminal flush, never at the start of a poll.
pub(crate) fn acknowledge_scroll(pane: &str, offset: usize) -> bool {
    run_tmux(&["set", "-pt", pane, PAINTED_SCROLL, &offset.to_string()]).is_some()
}

/// Find a single live sidebar in the destination window. Never trust a saved
/// PID alone: a pane can be respawned with a different process.
fn destination_sidebar(target: &str) -> Option<(String, libc::pid_t, usize)> {
    let output = run_tmux(&[
        "list-panes",
        "-t",
        target,
        "-f",
        concat!(
            "#{&&:#{==:#{pane_dead},0},#{&&:#{==:#{@pane_role},sidebar},",
            "#{&&:#{==:#{pane_pid},#{@sidebar_pid}},#{m:tmux-agent-side*,#{pane_current_command}}}}}"
        ),
        "-F",
        "#{pane_id} #{pane_pid} #{@sidebar_painted_scroll}",
    ])?;
    let mut fields = output.split_whitespace();
    let pane = fields.next()?;
    let pid = fields.next()?.parse().ok()?;
    let painted = fields.next()?.parse().ok()?;
    fields
        .next()
        .is_none()
        .then(|| (pane.to_owned(), pid, painted))
}

/// tmux displays a hidden window's cached cells immediately on switch. Wake only
/// a stale destination and allow up to 240 ms for a scan already in progress.
/// A missing, old or unresponsive sidebar must never prevent navigation.
pub(crate) fn prepare_scroll(target: &str, offset: usize) {
    use std::time::{Duration, Instant};

    let Some((sidebar, pid, painted)) = destination_sidebar(target) else {
        return;
    };
    if painted == offset || pid <= 1 || pid as u32 == std::process::id() {
        return;
    }
    // SAFETY: target only the positive foreground PID tmux reports for the
    // registered sidebar, using the same refresh signal as the focus hook.
    if unsafe { libc::kill(pid, libc::SIGUSR1) } != 0 {
        return;
    }
    let deadline = Instant::now() + Duration::from_millis(240);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(6));
        let value = super::get_pane_option_value(&sidebar, PAINTED_SCROLL);
        if value.is_empty() || value.parse() == Ok(offset) {
            break;
        }
    }
}

/// Jump directly to the requested pane, including across sessions.
///
/// Prepare the target pane first so the existing `after-select-pane` hook
/// wakes its sidebar. A `%pane` target then switches the client in one step,
/// never exposing the destination session's previously active window.
pub fn select_pane(pane_id: &str) -> bool {
    run_tmux(&[
        "select-pane",
        "-t",
        pane_id,
        ";",
        "switch-client",
        "-t",
        pane_id,
    ])
    .is_some()
}
