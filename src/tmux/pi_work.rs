//! Read Pi's private Monitor lease without connecting to the control socket.
use super::PaneStatus;
use crate::process::{ProcessSnapshot, process_matches_agent};
use serde_json::Value;
use std::{
    fs::{self, OpenOptions},
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

/// Separate background telemetry from the parent chat's status icon.
#[derive(Clone, Debug)]
pub struct PiWork {
    /// A compact, bounded projection; never use arbitrary strings from the lease.
    pub label: String,
    /// Only fresh jobs, agents, queue entries and workflows match Background.
    pub active: bool,
}

/// Missing telemetry is not an idle or successfully completed job.
fn unknown() -> PiWork {
    PiWork {
        label: "Work unknown".into(),
        active: false,
    }
}

/// Return a private directory only. Never follow a redirected runtime directory.
fn directory() -> Option<PathBuf> {
    let path = std::env::var_os("TMUX_MONITOR_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".tmux-agents-monitor")))?;
    let metadata = fs::symlink_metadata(&path).ok()?;
    // SAFETY: geteuid has no arguments or preconditions.
    let uid = unsafe { libc::geteuid() };
    (path.is_absolute()
        && metadata.is_dir()
        && metadata.uid() == uid
        && metadata.mode() & 0o077 == 0)
        .then_some(path)
}

/// Require an unambiguous publisher in the current pane's live Pi process tree.
/// A replacement process cannot inherit the previous process's lease.
pub(super) fn observe(
    processes: &ProcessSnapshot,
    root: u32,
    server: Option<&String>,
    pane: &str,
    chat: &mut PaneStatus,
) -> PiWork {
    let Some(server) = server.filter(|s| s.parse::<u32>().is_ok()) else {
        return unknown();
    };
    if pane
        .strip_prefix('%')
        .and_then(|n| n.parse::<u32>().ok())
        .is_none()
    {
        return unknown();
    }
    let Some(dir) = directory() else {
        return unknown();
    };
    let mut found = None;
    for pid in processes.descendants(&[root]) {
        if !processes
            .info_by_pid
            .get(&pid)
            .is_some_and(|info| process_matches_agent(info, "pi"))
        {
            continue;
        }
        let path = dir.join(format!("work-v1-{server}-{pane}-{pid}.json"));
        let Ok(file) = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
        else {
            continue;
        };
        let Ok(meta) = file.metadata() else {
            return unknown();
        };
        // SAFETY: geteuid has no arguments or preconditions.
        if found.is_some()
            || !meta.is_file()
            || meta.uid() != unsafe { libc::geteuid() }
            || meta.mode() & 0o077 != 0
            || meta.len() > 2048
        {
            return unknown();
        }
        let Ok(value) = serde_json::from_reader::<_, Value>(file.take(2049)) else {
            return unknown();
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        found = decode(&value, server, pane, pid, now);
        if found.is_none() {
            return unknown();
        }
    }
    let Some((status, work)) = found else {
        return unknown();
    };
    if let Some(status) = status {
        *chat = status;
    }
    work
}

/// Three missed five-second heartbeats invalidate all counters and outcomes.
fn decode(
    value: &Value,
    server: &str,
    pane: &str,
    pid: u32,
    now: u128,
) -> Option<(Option<PaneStatus>, PiWork)> {
    if value["version"] != 1
        || value["server"] != server
        || value["pane"] != pane
        || value["pid"] != pid
    {
        return None;
    }
    let at = value["at"].as_u64()?;
    if now.checked_sub(u128::from(at))? >= 15_000 {
        return Some((
            None,
            PiWork {
                label: "Work stale".into(),
                active: false,
            },
        ));
    }
    let chat = value["status"].as_str()?;
    if !matches!(chat, "idle" | "running" | "waiting" | "error") {
        return None;
    }
    let work = value["work"].as_object()?;
    let mut labels = Vec::new();
    let mut missing = false;
    for (key, noun) in [
        ("jobs", "job"),
        ("agents", "agent"),
        ("queued", "queued"),
        ("workflows", "workflow"),
    ] {
        let Some(count) = work.get(key) else {
            missing = true;
            continue;
        };
        let count = u16::try_from(count.as_u64()?).ok()?;
        if key == "jobs" && count > 8 {
            return None;
        }
        if count > 0 {
            let suffix = if count == 1 || key == "queued" {
                ""
            } else {
                "s"
            };
            labels.push(format!("{count} {noun}{suffix}"));
        }
    }
    let active = !labels.is_empty();
    if let Some(last) = work.get("last") {
        let kind = last["kind"].as_str()?;
        let status = last["status"].as_str()?;
        if !matches!(kind, "Job" | "Agent" | "Workflow")
            || !matches!(
                status,
                "completed" | "failed" | "cancelled" | "interrupted" | "partial" | "mixed"
            )
            || last["at"].as_u64()? > at
        {
            return None;
        }
        labels.push(format!("Last {}: {status}", kind.to_ascii_lowercase()));
    }
    if missing && !active {
        labels.push("Work unknown".into());
    }
    Some((
        Some(PaneStatus::from_label(chat)),
        PiWork {
            label: labels.join(" · "),
            active,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The bridge keys one lease to a live process, server and pane.
    fn snapshot() -> Value {
        json!({"version":1, "server":"1", "pane":"%2", "pid":3, "at":1000, "status":"idle",
            "work":{"jobs":2, "agents":1, "queued":3, "workflows":1, "command":"secret"}})
    }

    /// Chat remains idle, even when jobs and queued agents overlap.
    #[test]
    fn independent_work_and_chat() {
        let value = snapshot();
        let (chat, work) = decode(&value, "1", "%2", 3, 15999).unwrap();
        assert_eq!(chat, Some(PaneStatus::Idle));
        assert!(work.active);
        assert_eq!(work.label, "2 jobs · 1 agent · 3 queued · 1 workflow");
        let (chat, work) = decode(&value, "1", "%2", 3, 16000).unwrap();
        assert_eq!(chat, None);
        assert!(!work.active);
        assert_eq!(work.label, "Work stale");
    }

    /// Reject replaced processes, clock skew and malformed or foreign leases.
    #[test]
    fn rejects_foreign_or_invalid_data() {
        let mut value = snapshot();
        for (server, pane, pid, now) in [
            ("2", "%2", 3, 1000),
            ("1", "%3", 3, 1000),
            ("1", "%2", 4, 1000),
            ("1", "%2", 3, 999),
        ] {
            assert!(decode(&value, server, pane, pid, now).is_none());
        }
        value["work"]["jobs"] = json!(9);
        assert!(decode(&value, "1", "%2", 3, 1000).is_none());
        value["work"] = json!({});
        assert_eq!(
            decode(&value, "1", "%2", 3, 1000).unwrap().1.label,
            "Work unknown"
        );
    }

    /// Zero counts never imply success, and a terminal report never implies activity.
    #[test]
    fn only_explicit_outcomes() {
        let mut value = snapshot();
        value["work"] = json!({"jobs":0,"agents":0,"queued":0,"workflows":0});
        assert!(
            decode(&value, "1", "%2", 3, 1000)
                .unwrap()
                .1
                .label
                .is_empty()
        );
        for status in ["completed", "failed", "cancelled"] {
            value["work"]["last"] = json!({"kind":"Job", "status":status, "at":999});
            let (_, work) = decode(&value, "1", "%2", 3, 1000).unwrap();
            assert!(!work.active);
            assert_eq!(work.label, format!("Last job: {status}"));
        }
        value["work"]["last"]["status"] = json!("private output");
        assert!(decode(&value, "1", "%2", 3, 1000).is_none());
    }
}
