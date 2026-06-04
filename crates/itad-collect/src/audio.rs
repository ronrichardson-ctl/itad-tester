//! Audio probe. Reads `/proc/asound/cards` for ALSA-known cards; classifies
//! HDA / ACP / USB by the driver name. The interactive `speakers` /
//! `microphone` tests don't depend on this — it's pure inventory data so the
//! result record captures *what* codec the unit has, even when those tests
//! pass.

use std::fs;
use std::path::Path;

use anyhow::Result;
use itad_core::{AudioDevice, AudioKind};

const PROC_CARDS: &str = "/proc/asound/cards";

pub fn probe_from_sys() -> Result<Vec<AudioDevice>> {
    if let Ok(text) = fs::read_to_string(PROC_CARDS) {
        Ok(parse_proc_cards(&text))
    } else {
        Ok(Vec::new())
    }
}

/// Parse `/proc/asound/cards`. Format: two lines per card,
///   "  0 [HDMI           ]: HDA-Intel - HDA Intel HDMI"
///   "                       HDA Intel HDMI at 0xf7f10000 irq 137"
/// We pull id, driver, name from the first line. The second line is
/// human-prose so we treat it as the model description.
pub fn parse_proc_cards(text: &str) -> Vec<AudioDevice> {
    let mut out = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();
        // First line of an entry begins with the digit index.
        if !trimmed.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
            continue;
        }
        // "0 [HDMI           ]: HDA-Intel - HDA Intel HDMI"
        let (id, rest) = match parse_index_line(trimmed) {
            Some(x) => x,
            None => continue,
        };
        // Detail line follows.
        let detail = lines.next().map(|l| l.trim().to_string());

        let (driver, model) = split_driver_model(rest);
        let kind = classify_kind(driver.as_deref());
        out.push(AudioDevice {
            id: Some(id),
            vendor: None,
            model: model.or(detail),
            driver,
            kind: Some(kind),
        });
    }
    out
}

/// Strip the leading index + bracketed id. Returns (id, "driver - model" remainder).
fn parse_index_line(s: &str) -> Option<(String, &str)> {
    let mut chars = s.char_indices();
    // Skip digit(s) then whitespace
    let mut cursor = 0;
    for (i, c) in chars.by_ref() {
        if !c.is_ascii_digit() {
            cursor = i;
            break;
        }
    }
    let after_digits = &s[cursor..];
    let after_digits = after_digits.trim_start();
    let after_digits = after_digits.strip_prefix('[')?;
    let close = after_digits.find(']')?;
    let id = after_digits[..close].trim().to_string();
    let tail = after_digits[close + 1..].trim_start();
    let tail = tail.strip_prefix(':')?.trim_start();
    Some((id, tail))
}

fn split_driver_model(s: &str) -> (Option<String>, Option<String>) {
    if let Some((d, m)) = s.split_once(" - ") {
        let d = d.trim();
        let m = m.trim();
        (
            (!d.is_empty()).then(|| d.to_string()),
            (!m.is_empty()).then(|| m.to_string()),
        )
    } else {
        let t = s.trim();
        ((!t.is_empty()).then(|| t.to_string()), None)
    }
}

fn classify_kind(driver: Option<&str>) -> AudioKind {
    let Some(d) = driver else { return AudioKind::Other };
    let d = d.to_ascii_lowercase();
    if d.contains("hda") || d.contains("realtek") {
        AudioKind::Hda
    } else if d.contains("acp") {
        AudioKind::Acp
    } else if d.contains("usb") {
        AudioKind::Usb
    } else {
        AudioKind::Other
    }
}

/// Helper for tests / fakes.
pub fn parse_proc_cards_at(path: &Path) -> Vec<AudioDevice> {
    fs::read_to_string(path)
        .ok()
        .as_deref()
        .map(parse_proc_cards)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_three_cards() {
        let text = "\
 0 [HDMI           ]: HDA-Intel - HDA Intel HDMI
                      HDA Intel HDMI at 0xf7f10000 irq 137
 1 [PCH            ]: HDA-Intel - HDA Intel PCH
                      HDA Intel PCH at 0xf7f14000 irq 138
 2 [Speakerphone   ]: USB-Audio - Jabra SPEAK 510 USB
                      Jabra SPEAK 510 USB at usb-0000:00:14.0-1, full speed
";
        let cards = parse_proc_cards(text);
        assert_eq!(cards.len(), 3);
        assert_eq!(cards[0].id.as_deref(), Some("HDMI"));
        assert_eq!(cards[0].driver.as_deref(), Some("HDA-Intel"));
        assert_eq!(cards[0].kind, Some(AudioKind::Hda));
        assert_eq!(cards[2].id.as_deref(), Some("Speakerphone"));
        assert_eq!(cards[2].driver.as_deref(), Some("USB-Audio"));
        assert_eq!(cards[2].kind, Some(AudioKind::Usb));
    }

    #[test]
    fn classifies_amd_acp_driver() {
        let text = "\
 0 [acp6x          ]: AMD-ACP - AMD ACP6.0
                      AMD ACP6.0
";
        let cards = parse_proc_cards(text);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].kind, Some(AudioKind::Acp));
    }

    #[test]
    fn empty_input_yields_no_cards() {
        assert!(parse_proc_cards("").is_empty());
    }
}
