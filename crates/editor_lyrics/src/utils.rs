use editor_core::document::{LyricsLine, LyricsWord};

/// Distributes words proportionally by character count across a given duration
pub fn distribute_words_across_line(
    line_text: &str,
    line_start: f32,
    line_duration: f32,
) -> Vec<LyricsWord> {
    let parts: Vec<&str> = line_text.split_whitespace().collect();
    if parts.is_empty() {
        return Vec::new();
    }

    let total_chars: usize = parts.iter().map(|p| p.chars().count()).sum();
    let safe_total_chars = total_chars.max(1) as f32;
    let safe_dur = if line_duration.is_finite() {
        line_duration.max(0.01)
    } else {
        1.0
    };

    let mut words = Vec::with_capacity(parts.len());
    let mut current_time = line_start;

    for (i, p) in parts.iter().enumerate() {
        let char_count = p.chars().count() as f32;
        let word_dur = safe_dur * (char_count / safe_total_chars);

        // Append space for non-last words
        let word_str = if i + 1 < parts.len() {
            format!("{p} ")
        } else {
            p.to_string()
        };

        words.push(LyricsWord { anim: None,
            time: current_time,
            duration: word_dur,
            text: word_str,
        });

        current_time += word_dur;
    }

    words
}

/// Shifts all line and word timestamps by `delta_seconds`
pub fn shift_lyrics_time(lines: &mut [LyricsLine], delta_seconds: f32) {
    for line in lines {
        line.time = (line.time + delta_seconds).max(0.0);
        for word in &mut line.words {
            word.time = (word.time + delta_seconds).max(0.0);
        }
    }
}
