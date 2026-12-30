//! Share a manual divider position without treating tmux layout corrections as input.

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::tmux;

/// The configured `@sidebar_width` remains the default until the first manual resize.
const SAVED_WIDTH: &str = "@sidebar_saved_width";
/// Stamp actual sizes, not requested sizes: tmux can clamp a split in a narrow window.
const STAMP: &str = "@sidebar_geometry";
/// Keep this format in sync with the layout hook in `agent-sidebar.conf`.
const GEOMETRY: &str = "#{pane_width}:#{window_width}:#{window_panes}";

/// Resolve percentages per window, reserving a divider and at least one work column.
pub(super) fn columns(saved: Option<u32>, setting: &str, window: u32) -> u32 {
    let desired = saved.unwrap_or_else(|| match setting.strip_suffix('%') {
        Some(percent) => window.saturating_mul(percent.parse().unwrap_or(15)) / 100,
        None => setting.parse().unwrap_or(30),
    });
    desired.clamp(1, window.saturating_sub(2).max(1))
}

/// Record the initial geometry before the layout hook can see a tagged pane.
pub(super) fn register(pane: &str) -> i32 {
    let result = tmux::run_tmux(&[
        "set",
        "-pFt",
        pane,
        STAMP,
        GEOMETRY,
        ";",
        "set",
        "-pt",
        pane,
        tmux::PANE_ROLE,
        "sidebar",
    ]);
    i32::from(result.is_none())
}

/// Geometry sampled together in one `list-panes` snapshot.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Geometry {
    /// Divider position measured in columns from the sidebar's outer edge.
    width: u32,
    /// Total columns, including the divider.
    window: u32,
    /// Pane count distinguishes a split or close from a divider drag.
    panes: u32,
}

impl Geometry {
    /// Missing or deferred stamps cannot establish a manual resize.
    fn parse(value: &str) -> Option<Self> {
        let mut fields = value.split(':');
        Some(Self {
            width: fields.next()?.parse().ok()?,
            window: fields.next()?.parse().ok()?,
            panes: fields.next()?.parse().ok()?,
        })
    }
}

/// A tagged pane and the last geometry acknowledged by the plugin.
pub(super) struct Sidebar<'a> {
    /// Unique across the server, including linked windows.
    pub(super) id: &'a str,
    /// Actual geometry before reconciliation.
    current: Geometry,
    /// Actual geometry after the previous reconciliation.
    previous: Option<Geometry>,
    /// Resizing a zoomed window would implicitly unzoom it.
    zoomed: bool,
    /// Local default, possibly a percentage of the window width.
    setting: &'a str,
}

impl<'a> Sidebar<'a> {
    /// Read the sidebar-specific tail of a `list-panes` row.
    pub(super) fn parse(id: &'a str, mut fields: impl Iterator<Item = &'a str>) -> Option<Self> {
        Some(Self {
            id,
            current: Geometry::parse(fields.next()?)?,
            zoomed: fields.next()? == "1",
            previous: Geometry::parse(fields.next()?),
            setting: fields.next()?,
        })
    }

    /// Only a divider move within an otherwise unchanged window is a preference.
    pub(super) fn manual_width(&self) -> Option<u32> {
        let previous = self.previous?;
        let now = self.current;
        (!self.zoomed
            && now.panes > 1
            && now.width != previous.width
            && now.window == previous.window
            && now.panes == previous.panes)
            .then_some(now.width)
    }

    /// Queue a guarded update only for a new preference or a changed layout.
    /// The guard protects a newer drag or zoom between the scan and the write.
    fn queue(&self, saved: Option<u32>, changed: bool, commands: &mut Vec<String>) {
        if !changed && self.previous == Some(self.current) {
            return;
        }
        let id = self.id;
        let Geometry {
            width,
            window,
            panes,
        } = self.current;
        let zoom = u8::from(self.zoomed);
        let guard =
            format!("#{{==:{GEOMETRY}:#{{window_zoomed_flag}},{width}:{window}:{panes}:{zoom}}}");
        let target = columns(saved, self.setting, window);
        let stamp = format!("set -pFt {id} {STAMP} \"{GEOMETRY}\"");
        let command = if self.zoomed {
            // An invalid stamp makes the unzoom event restore rather than publish.
            format!("set -pt {id} {STAMP} deferred")
        } else if width == target {
            // Never resize the source pane, even while the mouse is moving.
            stamp
        } else {
            format!("resize-pane -t {id} -x {target} ; {stamp}")
        };
        if !commands.is_empty() {
            commands.push(";".into());
        }
        commands.extend(["if".into(), "-Ft".into(), id.into(), guard, command]);
    }
}

/// Update all affected windows in one tmux round trip, including hidden ones.
pub(super) fn apply<'a>(
    sidebars: impl Iterator<Item = &'a Sidebar<'a>>,
    saved: Option<u32>,
    changed: bool,
) -> bool {
    let mut commands = Vec::new();
    for sidebar in sidebars {
        sidebar.queue(saved, changed, &mut commands);
    }
    let args: Vec<_> = commands.iter().map(String::as_str).collect();
    args.is_empty() || tmux::run_tmux(&args).is_some()
}

/// Keep independent named tmux servers separate across restarts.
fn state_path() -> Option<PathBuf> {
    let root = env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".local/state")))?;
    let tmux = env::var("TMUX").ok()?;
    let socket = Path::new(tmux.rsplitn(3, ',').last()?).file_name()?;
    let mut name = socket.to_owned();
    name.push(".width");
    Some(root.join("tmux-agent-panel").join(name))
}

/// Accept only positive column counts from disk or tmux.
fn parse_width(value: &str) -> Option<u32> {
    value.trim().parse().ok().filter(|width| *width > 0)
}

/// Replace the state file atomically so a restart never observes a partial number.
fn persist(path: &Path, width: u32) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temp, format!("{width}\n"))?;
    fs::rename(temp, path)
}

/// Prefer the live server's choice; disk only seeds a newly started server.
/// A read-only home must not prevent live synchronization.
pub(super) fn resolve(manual: Option<u32>) -> Option<u32> {
    let live = tmux::get_option(SAVED_WIDTH)
        .as_deref()
        .and_then(parse_width);
    let width = manual
        .or(live)
        .or_else(|| parse_width(&fs::read_to_string(state_path()?).ok()?))?;
    if live != Some(width) {
        let _ = tmux::run_tmux(&["set", "-g", SAVED_WIDTH, &width.to_string()]);
        if manual.is_some()
            && let Some(path) = state_path()
        {
            let _ = persist(&path, width);
        }
    }
    Some(width)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Local clamping must not convert a percentage or replace the saved preference.
    #[test]
    fn resolves_columns_for_each_window() {
        assert_eq!(columns(None, "25%", 200), 50);
        assert_eq!(columns(Some(43), "25%", 200), 43);
        assert_eq!(columns(Some(43), "37", 40), 38);
        assert_eq!(columns(None, "1%", 30), 1);
        assert_eq!(columns(Some(43), "37", 1), 1);
        assert_eq!(parse_width("0"), None);
        assert_eq!(parse_width("-1"), None);
        assert_eq!(parse_width("43\n"), Some(43));
    }

    /// Zoom, splits, terminal resizes and uninitialized panes are not user input.
    #[test]
    fn only_a_divider_move_publishes_width() {
        for (current, zoom, stamp, expected) in [
            ("44:160:2", "0", "37:160:2", Some(44)),
            ("44:160:2", "0", "44:160:2", None),
            ("44:160:2", "0", "37:146:2", None),
            ("44:160:2", "0", "37:160:3", None),
            ("160:160:2", "1", "37:160:2", None),
            ("44:160:2", "0", "deferred", None),
            ("44:160:2", "0", "", None),
        ] {
            let fields = [current, zoom, stamp, "37"].into_iter();
            let sidebar = Sidebar::parse("%2", fields).unwrap();
            assert_eq!(sidebar.manual_width(), expected, "{current} after {stamp}");
        }
    }

    /// Acknowledging a drag must neither move its source nor keep retrying a clamp.
    #[test]
    fn skips_redundant_resize_commands() {
        let fields = ["44:160:2", "0", "37:160:2", "37"].into_iter();
        let source = Sidebar::parse("%2", fields).unwrap();
        let mut commands = Vec::new();
        source.queue(Some(44), true, &mut commands);
        assert!(commands.last().unwrap().starts_with("set -pFt %2"));
        commands.clear();
        let fields = ["35:40:3", "0", "35:40:3", "37"].into_iter();
        let peer = Sidebar::parse("%3", fields).unwrap();
        peer.queue(Some(44), false, &mut commands);
        assert!(commands.is_empty());
    }
}
