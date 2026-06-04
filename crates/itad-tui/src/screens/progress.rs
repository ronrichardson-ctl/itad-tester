use crossterm::event::{KeyCode, KeyEvent};
use itad_core::TestStatus;
use ratatui::{
    layout::{Constraint, Direction, Layout},
    text::Span,
    widgets::{Cell, Gauge, Paragraph, Row, Table},
    Frame,
};

use crate::app::{AppState, NextAction};
use crate::theme;

use super::{bordered, chrome};

pub fn render(f: &mut Frame, state: &AppState) {
    let area = chrome(
        f,
        "Running auto tests",
        "Auto tests run in parallel · interactive tests start when these finish",
    );
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(1)])
        .split(area);

    let (done, total) = state.auto_progress;
    let pct = if total == 0 { 0 } else { (done * 100 / total).min(100) };
    let gauge = Gauge::default()
        .block(bordered(" Progress "))
        .gauge_style(theme::title_style())
        .percent(pct as u16)
        .label(Span::styled(
            format!("{done}/{total} tests complete"),
            theme::heading_style(),
        ));
    f.render_widget(gauge, layout[0]);

    let rows: Vec<Row> = state
        .tests
        .iter()
        .map(|t| {
            let (label, style) = status_view(t.status);
            Row::new(vec![
                Cell::from(t.name.clone()),
                Cell::from(format!("{:?}", t.category).to_ascii_lowercase()),
                Cell::from(Span::styled(label, style)),
                Cell::from(format!("{} ms", t.duration_ms)),
            ])
        })
        .collect();
    let table = Table::new(
        rows,
        [
            Constraint::Length(20),
            Constraint::Length(12),
            Constraint::Length(10),
            Constraint::Length(12),
        ],
    )
    .header(Row::new(vec!["Test", "Category", "Status", "Duration"]).style(theme::heading_style()))
    .block(bordered(" Results "));
    let placeholder_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(layout[1]);
    f.render_widget(table, placeholder_layout[0]);

    let hint = Paragraph::new(Span::styled(
        "Press [Space] to skip remaining tests once they have all completed",
        theme::muted_style(),
    ));
    f.render_widget(hint, placeholder_layout[1]);
}

fn status_view(s: TestStatus) -> (&'static str, ratatui::style::Style) {
    use crate::theme::*;
    match s {
        TestStatus::Pass => ("pass", pass_style()),
        TestStatus::Fail => ("fail", fail_style()),
        TestStatus::Skipped => ("skip", muted_style()),
        TestStatus::Errored => ("error", fail_style()),
        TestStatus::TimedOut => ("timeout", warn_style()),
    }
}

pub fn on_key(state: &mut AppState, key: KeyEvent) -> NextAction {
    let (done, total) = state.auto_progress;
    if done < total {
        // Don't advance while auto tests are still running unless the user
        // explicitly requests a power-off.
        if matches!(key.code, KeyCode::Char('q') | KeyCode::Char('Q')) {
            return NextAction::Quit(crate::app::ExitReason::PowerOff);
        }
        return NextAction::Stay;
    }
    match key.code {
        KeyCode::Enter | KeyCode::Char(' ') => NextAction::Advance,
        KeyCode::Char('q') | KeyCode::Char('Q') => {
            NextAction::Quit(crate::app::ExitReason::PowerOff)
        }
        _ => NextAction::Stay,
    }
}
