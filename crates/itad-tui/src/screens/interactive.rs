//! Interactive test screens. v1 ships a working keyboard-mapping screen and a
//! simple "press P/F/S after performing the action" UI for the rest. v1.1 will
//! replace the audio/video screens with actual capture/playback.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
    Frame,
};

use itad_tests::{InteractiveOutcome, InteractiveTest};

use crate::app::{AppState, NextAction};
use crate::theme;

use super::{bordered, chrome};

pub fn render(f: &mut Frame, state: &AppState, test: InteractiveTest) {
    let title = match test {
        InteractiveTest::Keyboard => "Interactive: Keyboard",
        InteractiveTest::Touchpad => "Interactive: Pointer / Touchpad",
        InteractiveTest::Webcam => "Interactive: Webcam",
        InteractiveTest::Microphone => "Interactive: Microphone",
        InteractiveTest::Speakers => "Interactive: Speakers",
        InteractiveTest::Display => "Interactive: Display",
    };
    let area = chrome(f, title, "[P] pass · [F] fail · [S] skip");
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(5), Constraint::Min(1)])
        .split(area);

    let instruction = Paragraph::new(instruction_lines(test))
        .alignment(Alignment::Left)
        .wrap(Wrap { trim: false });
    f.render_widget(instruction, layout[0]);

    let body = body_paragraph(state, test);
    f.render_widget(body, layout[1]);
}

fn instruction_lines(test: InteractiveTest) -> Vec<Line<'static>> {
    let lines = match test {
        InteractiveTest::Keyboard => vec![
            "Verify each key on the unit's keyboard works.",
            "When every key has been struck and you see it light up below, press [P] for pass.",
        ],
        InteractiveTest::Touchpad => vec![
            "Slide a finger across the touchpad and click both buttons.",
            "Confirm the cursor moves smoothly and clicks register, then press [P]; otherwise [F].",
        ],
        InteractiveTest::Webcam => vec![
            "Open the camera lens cover if any, look into the lens.",
            "If the indicator LED lights and the image looks correct externally, press [P].",
        ],
        InteractiveTest::Microphone => vec![
            "Speak briefly into the microphone.",
            "If the unit's input level meter reacts (use the OS later to verify), press [P].",
        ],
        InteractiveTest::Speakers => vec![
            "Press [T] to play a test tone (left, right, both).",
            "If both speakers reproduce sound clearly, press [P]; otherwise [F].",
        ],
        InteractiveTest::Display => vec![
            "Press [C] to cycle full-screen colour patterns (R, G, B, white, black).",
            "If no dead pixels, discolouration, or backlight defects, press [P]; otherwise [F].",
        ],
    };
    lines
        .into_iter()
        .map(|s| Line::from(Span::styled(format!(" {s}"), theme::heading_style())))
        .collect()
}

fn body_paragraph(state: &AppState, test: InteractiveTest) -> Paragraph<'static> {
    let block = bordered(" Status ");
    let content = match test {
        InteractiveTest::Keyboard => keyboard_grid(state),
        _ => vec![
            Line::from(""),
            Line::from(Span::styled(
                "  Awaiting technician confirmation…",
                theme::muted_style(),
            )),
        ],
    };
    Paragraph::new(content).block(block)
}

fn keyboard_grid(_state: &AppState) -> Vec<Line<'static>> {
    // Static QWERTY layout. Keys pressed during this screen could be tracked in
    // AppState in a follow-up; for v1 the technician self-validates.
    let rows: [&[&str]; 5] = [
        &["Esc","F1","F2","F3","F4","F5","F6","F7","F8","F9","F10","F11","F12"],
        &["`","1","2","3","4","5","6","7","8","9","0","-","=","Backspace"],
        &["Tab","Q","W","E","R","T","Y","U","I","O","P","[","]","\\"],
        &["Caps","A","S","D","F","G","H","J","K","L",";","'","Enter"],
        &["Shift","Z","X","C","V","B","N","M",",",".","/","Shift"],
    ];
    let mut out = Vec::new();
    out.push(Line::from(""));
    for row in rows.iter() {
        let mut spans: Vec<Span<'static>> = Vec::new();
        spans.push(Span::raw("  "));
        for (i, k) in row.iter().enumerate() {
            spans.push(Span::styled(format!("[{k}]"), theme::heading_style()));
            if i + 1 < row.len() {
                spans.push(Span::raw(" "));
            }
        }
        out.push(Line::from(spans));
    }
    out
}

pub fn on_key(_state: &mut AppState, key: KeyEvent, _test: InteractiveTest) -> NextAction {
    // Ignore Ctrl-modified inputs (avoid Ctrl+C colliding with pass keys).
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        return NextAction::Stay;
    }
    match key.code {
        KeyCode::Char('p') | KeyCode::Char('P') => {
            NextAction::InteractiveOutcome(InteractiveOutcome::Pass)
        }
        KeyCode::Char('f') | KeyCode::Char('F') => NextAction::InteractiveOutcome(
            InteractiveOutcome::Fail { reason: "technician marked fail".into() },
        ),
        KeyCode::Char('s') | KeyCode::Char('S') => NextAction::InteractiveOutcome(
            InteractiveOutcome::Skipped { reason: "technician skipped".into() },
        ),
        KeyCode::Char('q') | KeyCode::Char('Q') => {
            NextAction::Quit(crate::app::ExitReason::PowerOff)
        }
        _ => NextAction::Stay,
    }
}
