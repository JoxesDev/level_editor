//! Native karaoke editing operations shared by the UI, importers and tests.
use editor_core::document::{LyricsDocument, LyricsLine, LyricsWord};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LyricsTrack {
    #[default]
    Main,
    Translation,
    Romanization,
}

impl LyricsTrack {
    pub fn label(self) -> &'static str {
        match self {
            Self::Main => "Principal",
            Self::Translation => "Traducción",
            Self::Romanization => "Romanización",
        }
    }

    pub fn lines(self, document: &LyricsDocument) -> &[LyricsLine] {
        match self {
            Self::Main => &document.main,
            Self::Translation => document.translation.as_deref().unwrap_or_default(),
            Self::Romanization => document.romanization.as_deref().unwrap_or_default(),
        }
    }

    pub fn lines_mut(self, document: &mut LyricsDocument) -> &mut Vec<LyricsLine> {
        match self {
            Self::Main => &mut document.main,
            Self::Translation => document.translation.get_or_insert_with(Vec::new),
            Self::Romanization => document.romanization.get_or_insert_with(Vec::new),
        }
    }
}

pub fn line_end(line: &LyricsLine) -> f32 {
    line.words
        .iter()
        .map(|word| word.time + word.duration)
        .fold(line.time + 0.05, f32::max)
}

/// Move a complete phrase as a unit, retaining its word offsets at time zero.
pub fn move_line(line: &mut LyricsLine, new_time: f32) {
    if !new_time.is_finite() {
        return;
    }
    let earliest = line.words.iter().map(|w| w.time).fold(line.time, f32::min);
    let delta = (new_time - line.time).max(-earliest);
    line.time += delta;
    for word in &mut line.words {
        word.time += delta;
    }
}

pub fn set_line_end(line: &mut LyricsLine, end: f32) {
    if !end.is_finite() {
        return;
    }
    if line.words.is_empty() {
        line.words.push(LyricsWord { anim: None,
            time: line.time,
            duration: (end - line.time).max(0.05),
            text: line.text.clone(),
        });
    } else if let Some(word) = line.words.last_mut() {
        word.duration = (end - word.time).max(0.05);
    }
}

pub fn rebuild_line_text(line: &mut LyricsLine) {
    // YRC tokens may be individual syllables or CJK characters. Their explicit
    // whitespace is authoritative; synthesizing spaces would change the lyric.
    line.text = line
        .words
        .iter()
        .map(|word| word.text.as_str())
        .collect::<String>()
        .trim()
        .to_owned();
}

pub fn split_line(lines: &mut Vec<LyricsLine>, line_index: usize, word_index: usize) -> bool {
    let Some(line) = lines.get_mut(line_index) else {
        return false;
    };
    if word_index == 0 || word_index >= line.words.len() {
        return false;
    }
    let words = line.words.split_off(word_index);
    let mut next = LyricsLine { anim: None,
        time: words[0].time,
        text: String::new(),
        words,
    };
    rebuild_line_text(line);
    rebuild_line_text(&mut next);
    lines.insert(line_index + 1, next);
    true
}

pub fn merge_next_line(lines: &mut Vec<LyricsLine>, line_index: usize) -> bool {
    if line_index + 1 >= lines.len() {
        return false;
    }
    let next = lines.remove(line_index + 1);
    let line = &mut lines[line_index];
    if line.words.is_empty() {
        line.words.push(LyricsWord { anim: None,
            time: line.time,
            duration: 0.4,
            text: line.text.clone(),
        });
    }
    if let Some(last) = line.words.last_mut() {
        if !last.text.ends_with(char::is_whitespace) {
            last.text.push(' ');
        }
    }
    if next.words.is_empty() {
        line.words.push(LyricsWord { anim: None,
            time: next.time,
            duration: 0.4,
            text: next.text,
        });
    } else {
        line.words.extend(next.words);
    }
    line.words.sort_by(|a, b| a.time.total_cmp(&b.time));
    rebuild_line_text(line);
    true
}

/// Divide a syllable at a Unicode character boundary, preserving its time span.
pub fn split_word(line: &mut LyricsLine, word_index: usize, character: usize) -> bool {
    let Some(word) = line.words.get_mut(word_index) else {
        return false;
    };
    let count = word.text.chars().count();
    if character == 0 || character >= count {
        return false;
    }
    let byte = word.text.char_indices().nth(character).unwrap().0;
    let second_text = word.text[byte..].to_owned();
    word.text.truncate(byte);
    let old_duration = word.duration;
    word.duration = old_duration * character as f32 / count as f32;
    let second = LyricsWord { anim: None,
        time: word.time + word.duration,
        duration: old_duration - word.duration,
        text: second_text,
    };
    line.words.insert(word_index + 1, second);
    // A split syllable must not introduce a space into the phrase text.
    true
}

pub fn merge_next_word(line: &mut LyricsLine, word_index: usize) -> bool {
    if word_index + 1 >= line.words.len() {
        return false;
    }
    let next = line.words.remove(word_index + 1);
    let word = &mut line.words[word_index];
    word.duration = (next.time + next.duration - word.time).max(word.duration);
    word.text.push_str(&next.text);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phrase() -> LyricsLine {
        LyricsLine { anim: None,
            time: 1.0,
            text: "Hola mundo".into(),
            words: vec![
                LyricsWord { anim: None,
                    time: 1.0,
                    duration: 0.5,
                    text: "Hola ".into(),
                },
                LyricsWord { anim: None,
                    time: 1.8,
                    duration: 0.7,
                    text: "mundo".into(),
                },
            ],
        }
    }

    #[test]
    fn phrase_move_split_merge_retains_absolute_word_timing() {
        let mut lines = vec![phrase()];
        move_line(&mut lines[0], 2.0);
        assert!((lines[0].words[1].time - 2.8).abs() < 0.0001);
        assert!(split_line(&mut lines, 0, 1));
        assert_eq!(lines.len(), 2);
        assert!((lines[1].time - 2.8).abs() < 0.0001);
        assert!(merge_next_line(&mut lines, 0));
        assert_eq!(lines[0].text, "Hola mundo");
        assert!((line_end(&lines[0]) - 3.5).abs() < 0.0001);
    }

    #[test]
    fn syllable_split_is_unicode_safe_and_reversible() {
        let mut line = LyricsLine { anim: None,
            time: 0.0,
            text: "canción".into(),
            words: vec![LyricsWord { anim: None,
                time: 0.0,
                duration: 1.4,
                text: "canción".into(),
            }],
        };
        assert!(split_word(&mut line, 0, 4));
        assert_eq!(line.words[1].text, "ión");
        assert!((line_end(&line) - 1.4).abs() < 0.0001);
        assert!(merge_next_word(&mut line, 0));
        assert_eq!(line.words[0].text, "canción");
        assert_eq!(line.text, "canción");
    }
}
