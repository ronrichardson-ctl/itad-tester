use crossterm::event::{KeyCode, KeyEvent};
use itad_core::{Inventory, ResultDocument, TestResult, TestStatus};
use ratatui::{
    layout::{Constraint, Direction, Layout},
    text::{Line, Span},
    widgets::{Cell, Paragraph, Row, Table, Wrap},
    Frame,
};

use crate::app::{AppState, NextAction};
use crate::theme;

use super::{bordered, chrome};

pub fn render(f: &mut Frame, state: &AppState) {
    let area = chrome(
        f,
        "Review",
        "[Enter] submit · [B] back to interactive · [Q] power off",
    );
    let layout = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(area);

    let summary = inventory_summary(&state.inventory);
    let summary_widget = Paragraph::new(summary)
        .wrap(Wrap { trim: false })
        .block(bordered(" Inventory "));
    f.render_widget(summary_widget, layout[0]);

    let verdict = ResultDocument::compute_verdict(&state.tests);
    let verdict_line = match verdict {
        itad_core::Verdict::Pass => Span::styled("  PASS", theme::pass_style()),
        itad_core::Verdict::Fail => Span::styled("  FAIL", theme::fail_style()),
    };
    let test_rows: Vec<Row> = state
        .tests
        .iter()
        .map(test_row)
        .collect();
    let right_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(1)])
        .split(layout[1]);
    let verdict_widget = Paragraph::new(vec![Line::from(""), Line::from(verdict_line)])
        .block(bordered(" Verdict "));
    f.render_widget(verdict_widget, right_layout[0]);

    let table = Table::new(
        test_rows,
        [
            Constraint::Length(20),
            Constraint::Length(10),
            Constraint::Min(20),
        ],
    )
    .header(Row::new(vec!["Test", "Status", "Issues"]).style(theme::heading_style()))
    .block(bordered(" Tests "));
    f.render_widget(table, right_layout[1]);
}

fn test_row(t: &TestResult) -> Row<'static> {
    let (status_label, style) = match t.status {
        TestStatus::Pass => ("pass", theme::pass_style()),
        TestStatus::Fail => ("fail", theme::fail_style()),
        TestStatus::Skipped => ("skip", theme::muted_style()),
        TestStatus::Errored => ("error", theme::fail_style()),
        TestStatus::TimedOut => ("timeout", theme::warn_style()),
    };
    let issues_text = if t.issues.is_empty() {
        "—".to_string()
    } else {
        t.issues
            .iter()
            .map(|i| i.code.0.clone())
            .collect::<Vec<_>>()
            .join(", ")
    };
    Row::new(vec![
        Cell::from(t.name.clone()),
        Cell::from(Span::styled(status_label, style)),
        Cell::from(issues_text),
    ])
}

fn inventory_summary(inv: &Inventory) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    out.push(Line::from(""));
    if let Some(cpu) = &inv.cpu {
        out.push(Line::from(format!(" CPU: {} ({} cores)", cpu.model, cpu.logical_cores)));
    }
    if let Some(mem) = &inv.memory {
        let gb = mem.total_bytes as f64 / 1024.0 / 1024.0 / 1024.0;
        out.push(Line::from(format!(" RAM: {gb:.1} GB ({} modules)", mem.modules.len())));
    }
    if !inv.storage.is_empty() {
        out.push(Line::from(" Storage:"));
        for d in &inv.storage {
            let size = d
                .size_bytes
                .map(|b| format!(" {:.0} GB", b as f64 / 1_000_000_000.0))
                .unwrap_or_default();
            let model = d.model.as_deref().unwrap_or("(unknown)");
            out.push(Line::from(format!("   {} {}{}", d.device, model, size)));
        }
    }
    if let Some(chassis) = &inv.chassis {
        let vendor = chassis.vendor.as_deref().unwrap_or("");
        let product = chassis.product.as_deref().unwrap_or("");
        out.push(Line::from(format!(" Chassis: {vendor} {product}").trim_end().to_string()));
    }
    if let Some(fw) = &inv.firmware {
        let vendor = fw.vendor.as_deref().unwrap_or("");
        let version = fw.version.as_deref().unwrap_or("");
        out.push(Line::from(format!(
            " BIOS: {vendor} {version} ({})",
            if fw.uefi { "UEFI" } else { "Legacy" }
        )));
    }
    if let Some(power) = &inv.power {
        if let Some(b) = &power.battery {
            let h = b
                .health_pct
                .map(|p| format!("{p}%"))
                .unwrap_or_else(|| "?".into());
            let cc = b
                .cycle_count
                .map(|c| c.to_string())
                .unwrap_or_else(|| "?".into());
            out.push(Line::from(format!(" Battery: {h} health, {cc} cycles")));
        }
    }
    out
}

pub fn on_key(_state: &mut AppState, key: KeyEvent) -> NextAction {
    match key.code {
        KeyCode::Enter => NextAction::Submit,
        KeyCode::Char('b') | KeyCode::Char('B') => NextAction::Back,
        KeyCode::Char('q') | KeyCode::Char('Q') => {
            NextAction::Quit(crate::app::ExitReason::PowerOff)
        }
        _ => NextAction::Stay,
    }
}
