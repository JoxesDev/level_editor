use editor_core::document::{LyricsLine, LyricsWord};
use regex::Regex;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum YrcError {
    #[error("Regex error: {0}")]
    Regex(#[from] regex::Error),
}

/// Parses raw YRC text into lines with word timestamps
pub fn parse_yrc(content: &str) -> Result<Vec<LyricsLine>, YrcError> {
    let line_header_re = Regex::new(r"^\[(\d+),(\d+)\]")?;
    let word_re = Regex::new(r"\((\d+),(\d+),(\d+)\)([^\(]*)")?;
    let offset = Regex::new(r"(?i)\[offset:\s*([+-]?\d+)\]")?
        .captures_iter(content)
        .last()
        .and_then(|cap| cap[1].parse::<f32>().ok())
        .unwrap_or_default()
        / 1000.0;

    let mut lines = Vec::new();

    for raw in content.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }

        if let Some(line_cap) = line_header_re.captures(trimmed) {
            let line_start_ms: u64 = line_cap[1].parse().unwrap_or(0);
            let _line_dur_ms: u64 = line_cap[2].parse().unwrap_or(0);
            let line_time_sec = ((line_start_ms as f32) / 1000.0 + offset).max(0.0);

            let body = &trimmed[line_cap.get(0).unwrap().end()..];

            let mut words = Vec::new();
            let mut line_text = String::new();

            for w_cap in word_re.captures_iter(body) {
                let w_start_ms: u64 = w_cap[1].parse().unwrap_or(0);
                let w_dur_ms: u64 = w_cap[2].parse().unwrap_or(0);
                let _flag: u32 = w_cap[3].parse().unwrap_or(0);
                let w_text = &w_cap[4];

                line_text.push_str(w_text);

                words.push(LyricsWord { anim: None,
                    time: ((w_start_ms as f32) / 1000.0 + offset).max(0.0),
                    duration: ((w_dur_ms as f32) / 1000.0).max(0.01),
                    text: w_text.to_string(),
                });
            }

            lines.push(LyricsLine { anim: None,
                time: line_time_sec,
                text: line_text,
                words,
            });
        }
    }

    lines.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap());
    Ok(lines)
}

pub fn export_yrc(lines: &[LyricsLine]) -> String {
    let ms = |time: f32| (time.max(0.0) * 1000.0).round() as u64;
    let mut output = String::new();
    for line in lines {
        output.push_str(&format!(
            "[{},{}]",
            ms(line.time),
            ms(crate::edit::line_end(line) - line.time)
        ));
        if line.words.is_empty() {
            output.push_str(&format!("({},400,0){}", ms(line.time), line.text));
        } else {
            for word in &line.words {
                output.push_str(&format!(
                    "({},{},0){}",
                    ms(word.time),
                    ms(word.duration),
                    word.text
                ));
            }
        }
        output.push('\n');
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn yrc_offsets_and_export_preserve_syllable_durations() {
        let lines =
            parse_yrc("[offset:100]\n[1000,1400](1000,700,0)Hola (1700,700,0)mundo").unwrap();
        assert_eq!(lines[0].time, 1.1);
        assert_eq!(lines[0].words[0].time, 1.1);
        let reloaded = parse_yrc(&export_yrc(&lines)).unwrap();
        assert_eq!(reloaded[0].text, lines[0].text);
        assert!((reloaded[0].words[1].duration - 0.7).abs() < 0.001);
    }
}
