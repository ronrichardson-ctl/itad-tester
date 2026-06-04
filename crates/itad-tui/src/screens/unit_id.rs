use crossterm::event::{KeyCode, KeyEvent};
use itad_core::{IdKind, UnitId};
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout},
    text::{Line, Span},
    widgets::{Cell, Paragraph, Row, Table},
    Frame,
};

use crate::app::{AppState, NextAction};
use crate::theme;

use super::{bordered, chrome};

pub fn render(f: &mut Frame, state: &AppState) {
    let hint = if state.unit_id_edit_buffer.is_some() {
        "Type the asset tag · [Enter] save · [Esc] cancel"
    } else {
        "[Enter] accept · [E] override · [Q] power off"
    };
    let area = chrome(f, "Unit ID", hint);
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(5), Constraint::Min(1)])
        .split(area);

    let canonical_line = match &state.unit_id_edit_buffer {
        Some(buf) => Line::from(vec![
            Span::styled(" New ID: ", theme::muted_style()),
            Span::styled(buf, theme::title_style()),
            Span::styled("_", theme::muted_style()),
        ]),
        None => Line::from(vec![
            Span::styled(" Canonical: ", theme::muted_style()),
            Span::styled(&state.unit_id.canonical, theme::title_style()),
        ]),
    };
    let header = Paragraph::new(vec![
        Line::from(Span::styled(" Detected identifiers", theme::heading_style())),
        Line::from(""),
        canonical_line,
        Line::from(""),
    ])
    .alignment(Alignment::Left);
    f.render_widget(header, layout[0]);

    let rows: Vec<Row> = state
        .unit_id
        .sources
        .iter()
        .map(|src| {
            Row::new(vec![
                Cell::from(kind_label(src.kind)),
                Cell::from(src.value.clone()),
                Cell::from(confidence_label(src.confidence)),
            ])
        })
        .collect();
    let table = Table::new(
        rows,
        [
            Constraint::Length(16),
            Constraint::Min(20),
            Constraint::Length(10),
        ],
    )
    .header(
        Row::new(vec!["Source", "Value", "Confidence"]).style(theme::heading_style()),
    )
    .block(bordered(" Sources "));
    f.render_widget(table, layout[1]);
}

fn kind_label(k: IdKind) -> &'static str {
    match k {
        IdKind::BiosSerial => "BIOS serial",
        IdKind::SystemUuid => "System UUID",
        IdKind::MbSerial => "MB serial",
        IdKind::Mac => "MAC",
        IdKind::DiskSerial => "Disk serial",
        IdKind::Manual => "Manual",
    }
}

fn confidence_label(c: itad_core::IdConfidence) -> &'static str {
    match c {
        itad_core::IdConfidence::High => "high",
        itad_core::IdConfidence::Medium => "medium",
        itad_core::IdConfidence::Low => "low",
    }
}

pub fn on_key(state: &mut AppState, key: KeyEvent) -> NextAction {
    if let Some(buf) = state.unit_id_edit_buffer.as_mut() {
        match key.code {
            KeyCode::Char(c) if c.is_ascii_graphic() => {
                buf.push(c);
            }
            KeyCode::Backspace => {
                buf.pop();
            }
            KeyCode::Enter => {
                let new_id = std::mem::take(buf);
                state.unit_id_edit_buffer = None;
                if !new_id.is_empty() {
                    state.unit_id = UnitId::manual(new_id);
                }
            }
            KeyCode::Esc => {
                state.unit_id_edit_buffer = None;
            }
            _ => {}
        }
        return NextAction::Stay;
    }
    match key.code {
        KeyCode::Enter => NextAction::Advance,
        KeyCode::Char('e') | KeyCode::Char('E') => {
            state.unit_id_edit_buffer = Some(String::new());
            NextAction::Stay
        }
        KeyCode::Char('q') | KeyCode::Char('Q') => {
            NextAction::Quit(crate::app::ExitReason::PowerOff)
        }
        _ => NextAction::Stay,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyEventKind, KeyModifiers};
    use itad_core::{IdConfidence, IdSource, Inventory};

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent {
            code,
            modifiers: KeyModifiers::empty(),
            kind: KeyEventKind::Press,
            state: crossterm::event::KeyEventState::empty(),
        }
    }

    fn fresh() -> AppState {
        let id = UnitId::from_sources(
            "DELL-5DKL3Q2",
            vec![IdSource {
                kind: IdKind::BiosSerial,
                value: "5DKL3Q2".into(),
                confidence: IdConfidence::High,
            }],
        );
        AppState::new(Inventory::default(), id, vec![])
    }

    #[test]
    fn enter_advances() {
        let mut s = fresh();
        let next = on_key(&mut s, key(KeyCode::Enter));
        assert!(matches!(next, NextAction::Advance));
    }

    #[test]
    fn e_starts_edit_then_enter_saves_manual_id() {
        let mut s = fresh();
        on_key(&mut s, key(KeyCode::Char('e')));
        assert!(s.unit_id_edit_buffer.is_some());
        for c in "ASSET123".chars() {
            on_key(&mut s, key(KeyCode::Char(c)));
        }
        on_key(&mut s, key(KeyCode::Enter));
        assert!(s.unit_id_edit_buffer.is_none());
        assert_eq!(s.unit_id.canonical, "ASSET123");
        assert!(s.unit_id.manually_overridden);
    }

    #[test]
    fn esc_cancels_edit() {
        let mut s = fresh();
        on_key(&mut s, key(KeyCode::Char('e')));
        on_key(&mut s, key(KeyCode::Char('X')));
        let before = s.unit_id.canonical.clone();
        on_key(&mut s, key(KeyCode::Esc));
        assert!(s.unit_id_edit_buffer.is_none());
        assert_eq!(s.unit_id.canonical, before);
    }
}
