use editor_core::document::{LyricsLine, LyricsWord};
use regex::Regex;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LrcError {
    #[error("Regex error: {0}")]
    Regex(#[from] regex::Error),
}

fn seconds(capture: &regex::Captures<'_>) -> f32 {
    let minutes = capture[1].parse::<f32>().unwrap_or_default();
    let whole = capture[2].parse::<f32>().unwrap_or_default();
    let fraction = capture
        .get(3)
        .map(|f| {
            f.as_str().parse::<f32>().unwrap_or_default() / 10_f32.powi(f.as_str().len() as i32)
        })
        .unwrap_or_default();
    minutes * 60.0 + whole + fraction
}

/// Standard, enhanced and continuous inline LRC; repeated line tags and offset
/// are applied to both the line and its syllables.
pub fn parse_lrc(content: &str) -> Result<Vec<LyricsLine>, LrcError> {
    let timestamp = Regex::new(r"\[(\d{1,3}):(\d{2})(?:\.(\d{1,3}))?\]")?;
    let enhanced = Regex::new(r"[<(](\d{1,3}):(\d{2})(?:\.(\d{1,3}))?[>)]")?;
    let metadata = Regex::new(r"(?i)\[(?:ti|ar|al|by|length|offset):[^\]]*\]")?;
    let offset = Regex::new(r"(?i)\[offset:\s*([+-]?\d+)\]")?
        .captures_iter(content)
        .last()
        .and_then(|cap| cap[1].parse::<f32>().ok())
        .unwrap_or_default()
        / 1000.0;
    let mut lines = Vec::new();
    for raw in content.lines() {
        let raw = raw.trim().trim_start_matches('\u{feff}');
        let tags: Vec<_> = timestamp.captures_iter(raw).collect();
        let mut repeated = Vec::new();
        for (index, tag) in tags.iter().enumerate() {
            repeated.push(seconds(tag));
            let start = tag.get(0).unwrap().end();
            let end = tags
                .get(index + 1)
                .map(|c| c.get(0).unwrap().start())
                .unwrap_or(raw.len());
            let text = metadata.replace_all(&raw[start..end], "");
            if text.trim().is_empty() {
                continue;
            }
            let word_tags: Vec<_> = enhanced.captures_iter(&text).collect();
            let mut words = Vec::new();
            for (word_index, word_tag) in word_tags.iter().enumerate() {
                let time = seconds(word_tag);
                let text_start = word_tag.get(0).unwrap().end();
                let next = word_tags.get(word_index + 1);
                let text_end = next
                    .map(|c| c.get(0).unwrap().start())
                    .unwrap_or(text.len());
                let word_text = &text[text_start..text_end];
                if !word_text.trim().is_empty() {
                    words.push(LyricsWord { anim: None,
                        time: (time + offset).max(0.0),
                        duration: next.map(|c| seconds(c) - time).unwrap_or(0.4).max(0.01),
                        text: word_text.to_owned(),
                    });
                }
            }
            let clean = enhanced.replace_all(&text, "").trim().to_owned();
            if clean.is_empty() {
                repeated.clear();
                continue;
            }
            let reference = repeated[0];
            for time in repeated.drain(..) {
                let mut copied = words.clone();
                for word in &mut copied {
                    word.time = (word.time + time - reference).max(0.0);
                }
                lines.push(LyricsLine { anim: None,
                    time: (time + offset).max(0.0),
                    text: clean.clone(),
                    words: copied,
                });
            }
        }
    }
    lines.sort_by(|a, b| a.time.total_cmp(&b.time));
    for index in 0..lines.len() {
        if lines[index].words.is_empty() {
            let end = lines
                .get(index + 1)
                .map(|line| line.time)
                .unwrap_or(lines[index].time + 3.0);
            lines[index].words = crate::utils::distribute_words_across_line(
                &lines[index].text,
                lines[index].time,
                (end - lines[index].time).max(0.05),
            );
        }
    }
    Ok(lines)
}

fn tag(time: f32, word: bool) -> String {
    let millis = (time.max(0.0) * 1000.0).round() as u64;
    let text = format!(
        "{:02}:{:02}.{:03}",
        millis / 60_000,
        millis / 1000 % 60,
        millis % 1000
    );
    if word {
        format!("<{text}>")
    } else {
        format!("[{text}]")
    }
}

pub fn export_lrc(lines: &[LyricsLine]) -> String {
    lines
        .iter()
        .map(|line| format!("{}{}\n", tag(line.time, false), line.text))
        .collect()
}

/// A terminal timestamp retains the final syllable duration on a round trip.
pub fn export_enhanced_lrc(lines: &[LyricsLine]) -> String {
    let mut result = String::new();
    for line in lines {
        result.push_str(&tag(line.time, false));
        if line.words.is_empty() {
            result.push_str(&line.text);
        } else {
            for word in &line.words {
                result.push_str(&tag(word.time, true));
                result.push_str(&word.text);
            }
            if let Some(last) = line.words.last() {
                result.push_str(&tag(last.time + last.duration, true));
            }
        }
        result.push('\n');
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enhanced_offset_and_single_digit_fraction_are_consistent() {
        let result =
            parse_lrc("[offset:250]\n[00:01.5]<00:01.5>Hola <00:02.0>mundo<00:02.75>").unwrap();
        assert_eq!(result[0].time, 1.75);
        assert_eq!(result[0].words[0].time, 1.75);
        assert_eq!(result[0].words[1].duration, 0.75);
        assert_eq!(parse_lrc(&export_enhanced_lrc(&result)).unwrap(), result);
    }
    #[test]
    fn repeated_timestamps_and_continuous_lines_remain_distinct() {
        let result = parse_lrc("[00:01][00:03]Repite\n[00:05]Uno[00:07]Dos").unwrap();
        assert_eq!(
            result.iter().map(|l| l.time).collect::<Vec<_>>(),
            vec![1.0, 3.0, 5.0, 7.0]
        );
        assert_eq!(result[1].text, "Repite");
        assert_eq!(result[3].text, "Dos");
    }
}
