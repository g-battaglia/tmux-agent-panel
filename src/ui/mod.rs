//! Layout and rendering for the agent list and the optional Activity/Git panel.

pub mod bottom;
pub mod colors;
pub mod icons;
pub mod panes;
pub mod text;

use crate::{state::AppState, tmux};
use ratatui::{
    Frame,
    layout::{Constraint, Layout},
};
use std::collections::HashMap;

/// Default height in terminal rows, including the border.
pub const BOTTOM_PANEL_HEIGHT: u16 = 14;

/// A height of zero removes the lower panel entirely.
pub fn bottom_panel_height_from_options(opts: &HashMap<String, String>) -> u16 {
    opts.get(tmux::SIDEBAR_BOTTOM_HEIGHT)
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(BOTTOM_PANEL_HEIGHT)
}

/// The running dot stays steady unless animation is explicitly enabled.
pub fn pulse_enabled_from_options(opts: &HashMap<String, String>) -> bool {
    opts.get(tmux::SIDEBAR_PULSE).is_some_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "on" | "true" | "1" | "yes"
        )
    })
}

/// Keep one blank row between panels, with no wasted space when Git is hidden.
pub fn draw(frame: &mut Frame, state: &mut AppState) {
    state.layout.hyperlink_overlays.clear();
    let height = state.bottom_panel_height;
    if height == 0 {
        panes::draw_agents(frame, state, frame.area());
        return;
    }
    let [agents, _, lower] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(height),
    ])
    .areas(frame.area());
    panes::draw_agents(frame, state, agents);
    bottom::draw_bottom(frame, state, lower);
}
