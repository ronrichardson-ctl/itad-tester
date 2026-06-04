use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::app::{AppState, ExitReason, NextAction};
use crate::theme;

use super::{bordered, chrome};

pub fn render(f: &mut Frame, state: &AppState) {
    let area = chrome(f, "Submit", "[N] next unit · [P] power off · [R] reboot");
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(8), Constraint::Min(1)])
        .split(area);

    let summary = match &state.submit_summary {
        Some(s) => {
            let mut lines = vec![
                Line::from(""),
                Line::from(Span::styled(
                    format!("  Verdict: {:?}", s.verdict),
                    match s.verdict {
                        itad_core::Verdict::Pass => theme::pass_style(),
                        itad_core::Verdict::Fail => theme::fail_style(),
                    },
                )),
                Line::from(""),
                Line::from(format!("  Written to USB: {}", s.local_path)),
                Line::from(""),
            ];
            match &s.remote_status {
                Ok(()) => {
                    lines.push(Line::from(Span::styled(
                        "  Network POST: succeeded",
                        theme::pass_style(),
                    )));
                }
                Err(e) => {
                    lines.push(Line::from(Span::styled(
                        format!("  Network POST: {e}"),
                        theme::warn_style(),
                    )));
                    lines.push(Line::from(Span::styled(
                        "  Result is on the USB; the offline importer will catch it up.",
                        theme::muted_style(),
                    )));
                }
            }
            lines
        }
        None => vec![
            Line::from(""),
            Line::from(Span::styled(
                "  Writing results…",
                theme::heading_style(),
            )),
        ],
    };
    let summary_widget = Paragraph::new(summary)
        .alignment(Alignment::Left)
        .block(bordered(" Result "));
    f.render_widget(summary_widget, layout[0]);

    let next = Paragraph::new(vec![
        Line::from(""),
        Line::from(Span::styled(
            "  What's next?",
            theme::heading_style(),
        )),
        Line::from(""),
        Line::from("    [N]ext unit  — keep the USB plugged in, swap the machine"),
        Line::from("    [P]ower off  — safe to remove the USB after shutdown"),
        Line::from("    [R]eboot     — back to the welcome screen"),
    ])
    .block(bordered(" Continue "));
    f.render_widget(next, layout[1]);
}

pub fn on_key(_state: &mut AppState, key: KeyEvent) -> NextAction {
    match key.code {
        KeyCode::Char('n') | KeyCode::Char('N') => NextAction::Quit(ExitReason::NextUnit),
        KeyCode::Char('p') | KeyCode::Char('P') => NextAction::Quit(ExitReason::PowerOff),
        KeyCode::Char('r') | KeyCode::Char('R') => NextAction::Quit(ExitReason::Reboot),
        KeyCode::Char('q') | KeyCode::Char('Q') => NextAction::Quit(ExitReason::PowerOff),
        _ => NextAction::Stay,
    }
}
