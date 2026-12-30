//! Reconcile sidebar visibility across a single tmux server, including detached sessions.

use std::collections::BTreeMap;

use super::width::{self, Sidebar};
use crate::tmux;

/// Serialize hooks and explicit toggles so two requests never split the same window twice.
const LOCK: &str = "tmux-agent-sidebar-visibility";
/// Server-local preference; unlike pane presence it survives closing the last visible window.
const VISIBLE: &str = "@sidebar_visible";

/// Release the server lock on every return path, including failed tmux commands.
struct VisibilityLock;

impl Drop for VisibilityLock {
    /// Allow the next visibility change to proceed, even after an early return.
    fn drop(&mut self) {
        let _ = tmux::run_tmux(&["wait-for", "-U", LOCK]);
    }
}

/// Opt in explicitly so existing per-window installations keep their original behavior.
pub(super) fn enabled() -> bool {
    tmux::get_option(tmux::SIDEBAR_SYNC).as_deref() == Some("on")
}

/// A window can be linked into multiple sessions. Only record its panes once.
#[derive(Default)]
struct Window<'a> {
    /// An ordinary pane to split from, never a sidebar-only orphan.
    work_pane: Option<String>,
    /// Only panes explicitly tagged by the plugin may be closed.
    sidebars: Vec<Sidebar<'a>>,
}

/// Read roles and geometry together so a delayed hook never publishes a stale event.
fn windows(output: &str) -> BTreeMap<&str, Window<'_>> {
    let mut windows = BTreeMap::new();
    for line in output.lines() {
        let mut fields = line.splitn(7, '|');
        let (Some(id), Some(pane), Some(role)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let window = windows.entry(id).or_insert_with(Window::default);
        if role == "sidebar" {
            if !window.sidebars.iter().any(|existing| existing.id == pane)
                && let Some(sidebar) = Sidebar::parse(pane, fields)
            {
                window.sidebars.push(sidebar);
            }
        } else if window.work_pane.is_none() {
            window.work_pane = Some(pane.to_owned());
        }
    }
    windows
}

/// Apply the stored visibility or invert it once for an explicit toggle.
///
/// Re-read the preference *after* taking the lock so a delayed window hook cannot
/// reopen a sidebar after the user has hidden it. Never close a window's last pane.
pub(super) fn reconcile(toggle: bool) -> i32 {
    if tmux::run_tmux(&["wait-for", "-L", LOCK]).is_none() {
        return 1;
    }
    let _lock = VisibilityLock;
    // Re-arm the hook before sampling. Later drag events can queue another
    // pass; the lock keeps them ordered with splits, reloads and toggles.
    let Some(output) = tmux::run_tmux(&[
        "set",
        "-guq",
        "@sidebar_resize_pending",
        ";",
        "list-panes",
        "-a",
        "-F",
        concat!(
            "#{window_id}|#{pane_id}|#{@pane_role}|#{pane_width}:#{window_width}:#{window_panes}|",
            "#{window_zoomed_flag}|#{@sidebar_geometry}|#{@sidebar_width}"
        ),
    ]) else {
        return 1;
    };
    let windows = windows(&output);
    // Capture a final drag even if the user hides the panel before the hook runs.
    let sidebars = windows
        .values()
        .filter(|window| window.work_pane.is_some())
        .flat_map(|window| &window.sidebars);
    let manual = sidebars.clone().find_map(Sidebar::manual_width);
    let saved = width::resolve(manual);
    let preference = tmux::get_option(VISIBLE);
    let visible = match preference.as_deref() {
        Some("on") => true,
        Some("off") => false,
        _ => windows.values().any(|window| !window.sidebars.is_empty()),
    };
    let show = visible != toggle;
    let value = if show { "on" } else { "off" };
    if preference.as_deref() != Some(value)
        && tmux::run_tmux(&["set", "-g", VISIBLE, value]).is_none()
    {
        return 1;
    }

    let mut result = i32::from(show && !width::apply(sidebars, saved, manual.is_some()));
    for (id, window) in windows {
        let Some(work_pane) = window.work_pane else {
            continue;
        };
        if show && window.sidebars.is_empty() {
            let path = tmux::get_pane_path(&work_pane).unwrap_or_else(|| "~".into());
            result |= super::toggle_window(id, &path, true, saved);
        } else if !show {
            for sidebar in window.sidebars {
                if tmux::run_tmux(&["kill-pane", "-t", sidebar.id]).is_none() {
                    result = 1;
                }
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Linked windows should be visited once, even when repeated in `list-panes -a`.
    #[test]
    fn deduplicates_linked_windows_and_marks_orphans() {
        let parsed = windows(concat!(
            "@1|%2|sidebar|43:120:2|0|37:120:2|37\n@1|%3|\n",
            "@1|%2|sidebar|43:120:2|0|37:120:2|37\n",
            "@2|%4|sidebar|120:120:1|0|37:120:2|37\n@3|%5|agent\ninvalid"
        ));
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed["@1"].sidebars.len(), 1);
        assert_eq!(parsed["@1"].sidebars[0].id, "%2");
        assert_eq!(parsed["@1"].sidebars[0].manual_width(), Some(43));
        assert_eq!(parsed["@1"].work_pane.as_deref(), Some("%3"));
        assert!(parsed["@2"].work_pane.is_none());
        assert!(parsed["@3"].sidebars.is_empty());
    }
}
