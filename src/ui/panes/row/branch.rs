use ratatui::{
    style::Style,
    text::{Line, Span},
};

use super::ctx::RowCtx;
use crate::ui::text::{display_width, truncate_to_width};

/// Left indent before the branch label inside [`branch_ports_row`].
const BRANCH_ROW_LEFT_PREFIX: &str = "  ";

/// Port-info prefix placed between the branch text and the port list
/// when both are shown on the same row.
const BRANCH_ROW_PORT_PREFIX: &str = "  ";

/// Build the port text for the right side of the branch row, if any.
fn port_display_text(ports: Option<&[u16]>) -> Option<String> {
    ports.and_then(|ports| {
        if ports.is_empty() {
            return None;
        }
        let joined = ports
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        Some(format!(":{}", joined))
    })
}

/// Whether the trailing `×` remove marker should even be considered
/// for this pane. Gated on sidebar-spawn + a visible worktree `+`
/// prefix so plain branches never get a spurious action affordance.
fn should_emit_remove_marker(git_info: &crate::group::PaneGitInfo, sidebar_spawned: bool) -> bool {
    sidebar_spawned && crate::ui::text::branch_label(git_info).starts_with("+ ")
}

/// Compute the column offset (within the full pane row) where the
/// trailing remove-`×` marker lands for a sidebar-spawned worktree.
/// The marker is pinned to the rightmost column of the row so it
/// mirrors the repo header's right-aligned `+` spawn button —
/// "action buttons always live at the right edge". Returns `None`
/// when the pane is not eligible.
pub fn sidebar_remove_marker_col(
    git_info: &crate::group::PaneGitInfo,
    _ports: Option<&[u16]>,
    sidebar_spawned: bool,
    inner_width: usize,
) -> Option<u16> {
    if !should_emit_remove_marker(git_info, sidebar_spawned) {
        return None;
    }
    // Row total width = marker(1) + space(1) + inner_width, so the
    // last column (0-indexed) is `inner_width + 1`.
    Some((inner_width + 1) as u16)
}

pub(super) fn branch_ports_row(
    git_info: &crate::group::PaneGitInfo,
    ports: Option<&[u16]>,
    sidebar_spawned: bool,
    ctx: &RowCtx,
) -> Option<Line<'static>> {
    if git_info.branch.as_deref().is_none_or(str::is_empty) && ports.is_none_or(<[u16]>::is_empty) {
        return None;
    }
    Some(detail_row(
        git_info,
        ports,
        sidebar_spawned,
        ctx,
        None,
        false,
    ))
}

/// Share one metadata row between the branch, activity preview and trailing controls.
/// Padding completes the selected block even if there is no metadata at all.
pub(super) fn detail_row(
    git_info: &crate::group::PaneGitInfo,
    ports: Option<&[u16]>,
    sidebar_spawned: bool,
    ctx: &RowCtx,
    summary: Option<Span<'static>>,
    prioritize_work: bool,
) -> Line<'static> {
    let branch = crate::ui::text::branch_label(git_info);
    let port_text = port_display_text(ports);
    let theme = ctx.theme;
    let left_prefix = BRANCH_ROW_LEFT_PREFIX;
    let right_prefix = BRANCH_ROW_PORT_PREFIX;

    // The sidebar-spawned remove affordance is pinned to the right
    // edge, mirroring the repo header's right-aligned `+` spawn
    // button. When ports are also present they stack to the left of
    // the `×`, separated by a single space.
    let emit_remove_marker = sidebar_spawned && branch.starts_with("+ ");

    let mut right_spans: Vec<Span<'static>> = Vec::new();
    let mut right_width: usize = 0;
    if let Some(text) = port_text.as_ref() {
        let reserved = if emit_remove_marker { 2 } else { 0 };
        let display = truncate_to_width(
            &format!("{right_prefix}{text}"),
            ctx.inner_width.saturating_sub(reserved),
        );
        let width = display_width(&display);
        right_spans.push(Span::styled(
            display,
            ctx.apply_bg(Style::default().fg(if ctx.bg.is_some() {
                theme.text_muted
            } else {
                theme.port
            })),
        ));
        right_width += width;
    }
    if emit_remove_marker {
        if right_width > 0 {
            right_spans.push(Span::styled(
                " ".to_string(),
                ctx.apply_bg(Style::default()),
            ));
            right_width += 1;
        }
        right_spans.push(Span::styled(
            "×".to_string(),
            ctx.apply_bg(Style::default().fg(theme.status_error)),
        ));
        right_width += 1;
    }

    let room = ctx.inner_width.saturating_sub(right_width);
    let mut left = Vec::new();
    let mut used = 0;
    // Do not truncate concurrent job counts to make room for a long branch.
    let show_branch = !prioritize_work
        || summary
            .as_ref()
            .is_none_or(|s| display_width(&s.content) + 12 <= room);
    if show_branch && !branch.is_empty() && room > left_prefix.len() {
        // Leave room for an actionable preview even on a long branch name.
        let available = room - left_prefix.len();
        let budget = if prioritize_work && let Some(s) = &summary {
            available.saturating_sub(display_width(&s.content) + 3)
        } else if summary.is_some() && available >= 12 {
            available / 2
        } else {
            available
        };
        let text = format!("{left_prefix}{}", truncate_to_width(&branch, budget));
        used = display_width(&text);
        left.push(Span::styled(
            text,
            ctx.apply_bg(Style::default().fg(theme.branch)),
        ));
    }
    if let Some(summary) = summary {
        let prefix = if left.is_empty() { left_prefix } else { " · " };
        let budget = room.saturating_sub(used + display_width(prefix));
        let preview = super::body::preview_text(&summary.content, budget);
        if !preview.is_empty() {
            used += display_width(prefix) + display_width(&preview);
            left.push(Span::styled(format!("{prefix}{preview}"), summary.style));
        }
    }
    ctx.row_line_split(left, used, right_spans, right_width)
}
