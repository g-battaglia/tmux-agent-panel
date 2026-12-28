//! Initialize the panel without running setup checks or contacting a release server.

use crate::{session, state::AppState, tmux, ui};

/// Load the local theme, shared view and thread names before the first frame.
pub(super) fn init_state(tmux_pane: String) -> AppState {
    let mut state = AppState::new(tmux_pane);
    state.theme = ui::colors::ColorTheme::from_tmux();
    state.icons = ui::icons::StatusIcons::from_tmux();
    let options = tmux::get_all_global_options();
    state.bottom_panel_height = ui::bottom_panel_height_from_options(&options);
    state.pulse_enabled = ui::pulse_enabled_from_options(&options);
    state.agents_frame = options
        .get(tmux::SIDEBAR_AGENTS_FRAME)
        .is_none_or(|value| value != "off");
    state.global.load_from_tmux();
    state.sessions.names = session::scan_session_names();
    state.sessions.dirty = true;
    state.refresh();
    super::render::refresh_git_for_focused_pane(&mut state);
    state
}
