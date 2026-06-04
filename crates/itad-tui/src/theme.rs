//! Visual theme — single accent colour, dense layout, no decorative noise.

use ratatui::style::{Color, Modifier, Style};

pub const ACCENT: Color = Color::Cyan;
pub const PASS: Color = Color::Green;
pub const FAIL: Color = Color::Red;
pub const WARN: Color = Color::Yellow;
pub const MUTED: Color = Color::DarkGray;
pub const FG: Color = Color::White;

pub fn title_style() -> Style {
    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
}

pub fn heading_style() -> Style {
    Style::default().fg(FG).add_modifier(Modifier::BOLD)
}

pub fn muted_style() -> Style {
    Style::default().fg(MUTED)
}

pub fn pass_style() -> Style {
    Style::default().fg(PASS).add_modifier(Modifier::BOLD)
}

pub fn fail_style() -> Style {
    Style::default().fg(FAIL).add_modifier(Modifier::BOLD)
}

pub fn warn_style() -> Style {
    Style::default().fg(WARN).add_modifier(Modifier::BOLD)
}
