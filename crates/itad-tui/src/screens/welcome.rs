use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::app::{AppState, NextAction};
use crate::theme;

use super::{bordered, chrome};

pub fn render(f: &mut Frame, _state: &AppState) {
    let area = chrome(f, "Welcome", "Press [Enter] to begin · [Q] to power off");
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(8), Constraint::Min(1)])
        .split(area);

    let banner = Paragraph::new(vec![
        Line::from(""),
        Line::from(Span::styled(
            "  ITAD Tester",
            theme::title_style(),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "  Inventory + automated tests for refurb intake.",
            theme::heading_style(),
        )),
        Line::from(Span::styled(
            "  Press Enter to begin.",
            theme::muted_style(),
        )),
    ])
    .alignment(Alignment::Left);
    f.render_widget(banner, layout[0]);

    let info_block = bordered(" System ");
    let info = Paragraph::new(vec![
        Line::from(format!(" Agent: itad-tester {}", env!("CARGO_PKG_VERSION"))),
        Line::from(""),
        Line::from("  Press [Enter] to start inventory + auto tests."),
        Line::from("  Press [Q] at any time to power off."),
    ])
    .block(info_block);
    f.render_widget(info, layout[1]);
}

pub fn on_key(_state: &mut AppState, key: KeyEvent) -> NextAction {
    match key.code {
        KeyCode::Enter => NextAction::Advance,
        KeyCode::Char('q') | KeyCode::Char('Q') => {
            NextAction::Quit(crate::app::ExitReason::PowerOff)
        }
        _ => NextAction::Stay,
    }
}
