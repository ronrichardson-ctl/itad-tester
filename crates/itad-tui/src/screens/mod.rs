pub mod done;
pub mod interactive;
pub mod progress;
pub mod review;
pub mod submit;
pub mod unit_id;
pub mod welcome;

use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};

use crate::theme;

/// Standard chrome: top title bar and bottom hint bar around a single content area.
pub fn chrome<'a>(
    f: &mut Frame,
    title: &'a str,
    hint: &'a str,
) -> Rect {
    let area = f.area();
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(1), Constraint::Length(1)])
        .split(area);
    let header = Paragraph::new(Line::from(vec![
        Span::styled("ITAD Tester ", theme::title_style()),
        Span::styled(format!("· {title}"), theme::heading_style()),
    ]))
    .alignment(Alignment::Left);
    f.render_widget(header, layout[0]);
    let footer = Paragraph::new(Span::styled(hint, theme::muted_style()))
        .alignment(Alignment::Left);
    f.render_widget(footer, layout[2]);
    layout[1]
}

pub fn bordered<'a>(title: &'a str) -> Block<'a> {
    Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme::ACCENT))
        .title(Span::styled(title, theme::title_style()))
}
