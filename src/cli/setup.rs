//! Generate hook snippets from the adapters without modifying user settings.

use crate::adapter::{claude::ClaudeAdapter, codex::CodexAdapter};
use serde_json::{Value, json};

/// Use the checkout containing the binary, not another installation on `PATH`.
fn hook_path() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let path = exe
        .parent()?
        .ancestors()
        .take(3)
        .map(|dir| dir.join("hook.sh"))
        .find(|candidate| candidate.is_file())?;
    // A Homebrew upgrade removes the old Cellar directory. Use the stable opt
    // symlink only when it points to this exact installation, never another copy.
    if let Some(cellar) = path.ancestors().find(|dir| dir.ends_with("Cellar"))
        && let Some(prefix) = cellar.parent()
    {
        let stable = prefix.join("opt/tmux-agent-panel/libexec/hook.sh");
        if stable.canonicalize().as_ref().ok() == Some(&path) {
            return Some(stable.to_str()?.to_owned());
        }
    }
    Some(path.to_str()?.to_owned())
}

/// Group registrations by event and shell-quote the script path as one argument.
fn snippet(agent: &str, path: &str) -> Option<Value> {
    let table = match agent {
        "claude" => ClaudeAdapter::HOOK_REGISTRATIONS,
        "codex" => CodexAdapter::HOOK_REGISTRATIONS,
        _ => return None,
    };
    let path = path.replace('\'', "'\\''");
    let mut hooks = std::collections::BTreeMap::<_, Vec<Value>>::new();
    for registration in table {
        let event = registration.kind.external_name();
        let command = format!("bash '{path}' {agent} {event}");
        hooks.entry(registration.trigger).or_default().push(json!({
            "matcher": registration.matcher.unwrap_or_default(),
            "hooks": [{"type":"command", "command":command}]
        }));
    }
    Some(json!({"hooks":hooks}))
}

/// Print a single agent's JSON, returning a nonzero status on invalid setup.
pub(super) fn cmd_setup(args: &[String]) -> i32 {
    let Some(path) = hook_path() else {
        eprintln!("Cannot find hook.sh beside this installation");
        return 1;
    };
    if let [agent] = args
        && let Some(config) = snippet(agent, &path)
    {
        println!("{config:#}");
        return 0;
    }
    eprintln!("usage: tmux-agent-sidebar setup <claude|codex>");
    2
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shell must not split paths containing whitespace or apostrophes.
    #[test]
    fn quote_paths_for_both_agents() {
        for agent in ["codex", "claude"] {
            let config = snippet(agent, "/tmp/Joe's project/hook.sh").unwrap();
            let cmd = config["hooks"]["SessionStart"][0]["hooks"][0]["command"]
                .as_str()
                .unwrap();
            assert_eq!(
                cmd,
                format!("bash '/tmp/Joe'\\''s project/hook.sh' {agent} session-start")
            );
        }
        assert!(snippet("unknown", "hook.sh").is_none());
    }
}
