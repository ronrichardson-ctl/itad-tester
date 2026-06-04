use ratatui::{
    layout::Alignment,
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::app::{AppState, ExitReason};
use crate::theme;

use super::chrome;

pub fn render(f: &mut Frame, _state: &AppState, reason: ExitReason) {
    let label = match reason {
        ExitReason::NextUnit => "Ready for the next unit",
        ExitReason::PowerOff => "Powering off",
        ExitReason::Reboot => "Rebooting",
    };
    let area = chrome(f, "Done", "[Enter] continue");
    let widget = Paragraph::new(vec![
        Line::from(""),
        Line::from(Span::styled(format!("  {label}"), theme::title_style())),
    ])
    .alignment(Alignment::Left);
    f.render_widget(widget, area);
}
