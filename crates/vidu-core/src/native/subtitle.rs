//! Pure-Rust subtitle parser and cue timeline supporting SRT, WebVTT, and ASS/SSA.
//!
//! Preserves UTF-8 Persian/Arabic text and mixed BiDi strings so `cosmic-text`
//! shapes and renders them crisply over video frames.

use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleCue {
    pub start_secs: f64,
    pub end_secs: f64,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct SubtitleTrack {
    pub cues: Vec<SubtitleCue>,
}

impl SubtitleTrack {
    pub fn from_file(path: &Path) -> std::io::Result<Self> {
        let bytes = std::fs::read(path)?;
        let text = decode_subtitle_bytes(&bytes);
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        let cues = match ext.as_str() {
            "ass" | "ssa" => parse_ass(&text),
            "vtt" => parse_srt_or_vtt(&text),
            _ => parse_srt_or_vtt(&text),
        };
        Ok(Self::from_cues(cues))
    }

    pub fn from_cues(mut cues: Vec<SubtitleCue>) -> Self {
        cues.sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));
        Self { cues }
    }

    pub fn push_live_cue(&mut self, cue: SubtitleCue) {
        if cue.text.trim().is_empty() {
            return;
        }
        // Cap live embedded cue cache so RAM stays bounded on long movies.
        if self.cues.len() >= 1024 {
            self.cues.remove(0);
        }
        self.cues.push(cue);
    }

    pub fn active_text(&self, media_secs: f64, delay_secs: f64) -> Option<String> {
        let t = media_secs - delay_secs;
        let mut active: Vec<&str> = Vec::new();
        for cue in &self.cues {
            if cue.start_secs <= t && t <= cue.end_secs {
                active.push(&cue.text);
            } else if cue.start_secs > t {
                break;
            }
        }
        (!active.is_empty()).then(|| active.join("\n"))
    }
}

/// Decodes UTF-8 (with or without BOM) or UTF-16LE/BE subtitle files cleanly.
fn decode_subtitle_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let u16s: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u16s)
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        let u16s: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u16s)
    } else {
        let s = String::from_utf8_lossy(bytes).into_owned();
        s.strip_prefix('\u{feff}').unwrap_or(&s).to_string()
    }
}

/// Parses SRT and WebVTT subtitles into timed cues.
pub fn parse_srt_or_vtt(content: &str) -> Vec<SubtitleCue> {
    let mut cues = Vec::new();
    let normalized = content.replace("\r\n", "\n").replace('\r', "\n");

    for block in normalized.split("\n\n") {
        let mut lines = block.lines().map(str::trim).filter(|l| !l.is_empty());
        let Some(first) = lines.next() else {
            continue;
        };
        if first.eq_ignore_ascii_case("WEBVTT") || first.starts_with("NOTE") {
            continue;
        }
        let timing_line = if first.contains("-->") {
            first
        } else if let Some(second) = lines.next() {
            if second.contains("-->") {
                second
            } else {
                continue;
            }
        } else {
            continue;
        };

        let Some((raw_start, raw_end)) = timing_line.split_once("-->") else {
            continue;
        };
        let end_tok = raw_end.split_whitespace().next().unwrap_or(raw_end);
        let (Some(start_secs), Some(end_secs)) =
            (parse_timestamp(raw_start.trim()), parse_timestamp(end_tok.trim()))
        else {
            continue;
        };

        let body: Vec<String> = lines.map(strip_html_tags).filter(|l| !l.is_empty()).collect();
        if !body.is_empty() && end_secs > start_secs {
            cues.push(SubtitleCue {
                start_secs,
                end_secs,
                text: body.join("\n"),
            });
        }
    }
    cues
}

/// Parses ASS / SSA `[Events]` Dialogue lines, stripping inline `{...}` override tags.
pub fn parse_ass(content: &str) -> Vec<SubtitleCue> {
    let mut cues = Vec::new();
    let mut in_events = false;
    let mut start_col = 1usize;
    let mut end_col = 2usize;
    let mut text_col = 9usize;
    let mut num_cols = 10usize;

    for raw in content.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            in_events = line.eq_ignore_ascii_case("[Events]");
            continue;
        }
        if !in_events {
            continue;
        }
        if let Some(fmt) = line.strip_prefix("Format:") {
            let cols: Vec<String> = fmt.split(',').map(|c| c.trim().to_ascii_lowercase()).collect();
            num_cols = cols.len().max(1);
            if let Some(i) = cols.iter().position(|c| c == "start") {
                start_col = i;
            }
            if let Some(i) = cols.iter().position(|c| c == "end") {
                end_col = i;
            }
            if let Some(i) = cols.iter().position(|c| c == "text") {
                text_col = i;
            }
            continue;
        }
        if let Some(dialogue) = line.strip_prefix("Dialogue:") {
            let fields: Vec<&str> = dialogue.splitn(num_cols, ',').collect();
            if fields.len() <= text_col.max(start_col).max(end_col) {
                continue;
            }
            let (Some(start_secs), Some(end_secs)) = (
                parse_timestamp(fields[start_col].trim()),
                parse_timestamp(fields[end_col].trim()),
            ) else {
                continue;
            };
            let cleaned = strip_ass_tags(fields[text_col]);
            if !cleaned.is_empty() && end_secs > start_secs {
                cues.push(SubtitleCue {
                    start_secs,
                    end_secs,
                    text: cleaned,
                });
            }
        }
    }
    cues
}

pub fn strip_ass_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_brace = false;
    for ch in input.chars() {
        match ch {
            '{' => in_brace = true,
            '}' => in_brace = false,
            _ if !in_brace => out.push(ch),
            _ => {}
        }
    }
    out.replace("\\N", "\n")
        .replace("\\n", "\n")
        .replace("\\h", " ")
        .trim()
        .to_string()
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_string()
}

fn parse_timestamp(s: &str) -> Option<f64> {
    let norm = s.replace(',', ".");
    let parts: Vec<&str> = norm.split(':').collect();
    match parts.len() {
        3 => {
            let h: f64 = parts[0].trim().parse().ok()?;
            let m: f64 = parts[1].trim().parse().ok()?;
            let sec: f64 = parts[2].trim().parse().ok()?;
            Some(h * 3600.0 + m * 60.0 + sec)
        }
        2 => {
            let m: f64 = parts[0].trim().parse().ok()?;
            let sec: f64 = parts[1].trim().parse().ok()?;
            Some(m * 60.0 + sec)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_persian_srt_and_mixed_bidi() {
        let srt = "1\n00:00:01,000 --> 00:00:03,500\nسلام <i>Vidu</i>!\nخط دوم فارسی\n\n";
        let track = SubtitleTrack::from_cues(parse_srt_or_vtt(srt));
        assert_eq!(track.cues.len(), 1);
        assert_eq!(
            track.active_text(2.0, 0.0).as_deref(),
            Some("سلام Vidu!\nخط دوم فارسی")
        );
        assert_eq!(track.active_text(2.0, 1.5), None);
    }

    #[test]
    fn parses_ass_dialogue_and_strips_tags() {
        let ass = "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:02.00,0:00:05.50,Default,,0,0,0,,{\\fs28\\c&HFFFFFF&}زیرنویس فارسی\\Nخط دوم\n";
        let track = SubtitleTrack::from_cues(parse_ass(ass));
        assert_eq!(
            track.active_text(3.0, 0.0).as_deref(),
            Some("زیرنویس فارسی\nخط دوم")
        );
    }

    #[test]
    fn parses_vtt_without_cue_index() {
        let vtt = "WEBVTT\n\n00:01.000 --> 00:04.000 align:center\nTest VTT\n";
        let cues = parse_srt_or_vtt(vtt);
        assert_eq!(cues.len(), 1);
        assert!((cues[0].start_secs - 1.0).abs() < 0.01);
        assert_eq!(cues[0].text, "Test VTT");
    }
}
