//! Small, non-interactive commands for inspecting and controlling the panel.

use crate::{state::StatusFilter, tmux};
use serde_json::json;

/// Keep the public controls separate from internal hook commands.
const HELP: &str = "tmux-agent-sidebar <command>
  list [--json]    All detected agents, including filtered ones
  status           Show shared panel settings
  filter [STATUS]  Get or set all|running|background|waiting|idle|error
  focus %ID        Switch the attached client to an agent
  read %ID         Print an agent's current screen, without history
  toggle-all       Toggle all panels
  sync             Reconcile panel visibility
  spawn NAME       Create a worktree and start an agent
  setup AGENT      Print hook JSON for claude or codex";

/// Reject invalid invocations before they can open a TUI or change a filter.
pub(super) fn run(command: &str, args: &[String]) -> i32 {
    let result = match (command, args) {
        ("help" | "--help" | "-h", []) => {
            println!("{HELP}");
            return 0;
        }
        ("list", []) => list(false),
        ("list", [flag]) if flag == "--json" => list(true),
        ("status", []) => tmux::run_tmux_capture(&[
            "display-message",
            "-p",
            concat!(
                "sync=#{?#{==:#{@sidebar_sync},},unset,#{@sidebar_sync}} ",
                "visible=#{?#{==:#{@sidebar_visible},},unset,#{@sidebar_visible}} ",
                "filter=#{?#{@sidebar_filter},#{@sidebar_filter},all} ",
                "repo=#{?#{@sidebar_repo_filter},#{@sidebar_repo_filter},all}"
            ),
        ]),
        ("filter", []) => tmux::run_tmux_capture(&["show", "-gqv", tmux::SIDEBAR_FILTER])
            .map(|value| StatusFilter::from_label(&value).as_str().to_owned()),
        ("filter", [value]) if StatusFilter::from_label(value).as_str() == value => {
            tmux::run_tmux_capture(&["set", "-g", tmux::SIDEBAR_FILTER, value])
        }
        ("focus" | "read", [id]) => target(command, id),
        _ => {
            eprintln!("Invalid command or arguments.\n{HELP}");
            return 2;
        }
    };
    match result {
        Ok(output) => {
            if !output.is_empty() {
                println!("{output}");
            }
            0
        }
        Err(error) => {
            eprintln!("{command}: {error}");
            1
        }
    }
}

/// A failed discovery must not be reported as a successful empty inventory.
fn sessions() -> Result<Vec<tmux::SessionInfo>, String> {
    tmux::inspect_sessions().ok_or_else(|| "could not inspect tmux panes or processes".into())
}

/// Only export routing metadata. Prompts, titles and transcript IDs stay private.
fn list(as_json: bool) -> Result<String, String> {
    let mut records = Vec::new();
    let mut lines = Vec::new();
    for session in sessions()? {
        for window in session.windows {
            for pane in window.panes {
                let agent = pane.agent.as_str();
                let status = pane.status.as_str();
                if as_json {
                    let mut record = json!({
                        "pane_id": pane.pane_id, "agent": agent, "status": status,
                        "session": session.session_name, "window_id": window.window_id,
                        "path": pane.path,
                    });
                    if let Some(work) = pane.pi_work {
                        record["pi_work"] = json!({"active": work.active, "summary": work.label});
                    }
                    records.push(record);
                } else {
                    lines.push(format!(
                        "{}\t{agent}\t{status}\t{}\t{}\t{}",
                        pane.pane_id, session.session_name, window.window_id, pane.path
                    ));
                }
            }
        }
    }
    Ok(if as_json {
        serde_json::Value::Array(records).to_string()
    } else {
        lines.join("\n")
    })
}

/// Resolve exact agent IDs, never arbitrary tmux target expressions or shell panes.
fn target(command: &str, id: &str) -> Result<String, String> {
    let found = sessions()?
        .iter()
        .flat_map(|s| &s.windows)
        .flat_map(|w| &w.panes)
        .any(|pane| pane.pane_id == id);
    if !found {
        return Err("unknown agent pane; use list to get a current %ID".into());
    }
    if command == "read" {
        // Unlike run_tmux_capture, keep indentation on the first line.
        return tmux::run_tmux(&["capture-pane", "-pt", id])
            .map(|screen| screen.trim_end_matches('\n').to_owned())
            .ok_or_else(|| "could not read agent screen".into());
    }
    // Never guess which user's display to switch, or select a pane while detached.
    let clients = tmux::run_tmux_capture(&["list-clients", "-F", "#{client_name}"])?;
    if clients.lines().count() != 1 {
        return Err("focus requires exactly one attached tmux client".into());
    }
    tmux::run_tmux_capture(&[
        "select-pane",
        "-t",
        id,
        ";",
        "switch-client",
        "-c",
        &clients,
        "-t",
        id,
    ])
}
