use crate::{distribute_words_across_line, parse_lrc, parse_netease_json, parse_yrc};
use editor_core::document::{LyricsDocument, LyricsLine};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SyncMode {
    #[default]
    Words,
    Phrases,
}

/// Accept a native lyric document, a NetEase response, YRC or LRC without
/// requiring the UI to guess from a file extension.
pub fn import_lyrics(content: &str, mode: SyncMode) -> Result<LyricsDocument, String> {
    let text = content.trim().trim_start_matches('\u{feff}');
    if text.is_empty() {
        return Err("La letra está vacía.".into());
    }
    let mut document = if text.starts_with('{') {
        if let Ok(doc) = serde_json::from_str::<LyricsDocument>(text) {
            doc
        } else {
            parse_netease_json(text).map_err(|e| e.to_string())?
        }
    } else {
        let yrc = parse_yrc(text).map_err(|e| e.to_string())?;
        let lines = if !yrc.is_empty() {
            yrc
        } else {
            parse_lrc(text).map_err(|e| e.to_string())?
        };
        LyricsDocument {
            main: lines,
            ..Default::default()
        }
    };
    if document.main.is_empty() {
        return Err("No se encontraron marcas de tiempo LRC/YRC. Usa [00:01.50]Texto.".into());
    }
    for lines in std::iter::once(&mut document.main)
        .chain(document.translation.iter_mut())
        .chain(document.romanization.iter_mut())
    {
        prepare_lines(lines, mode)?;
    }
    Ok(document)
}

fn prepare_lines(lines: &mut Vec<LyricsLine>, mode: SyncMode) -> Result<(), String> {
    if lines.iter().any(|line| {
        !line.time.is_finite()
            || line
                .words
                .iter()
                .any(|w| !w.time.is_finite() || !w.duration.is_finite())
    }) {
        return Err("La letra contiene tiempos no válidos.".into());
    }
    lines.sort_by(|a, b| a.time.total_cmp(&b.time));
    for i in 0..lines.len() {
        let next_time = lines.get(i + 1).map(|l| l.time);
        let line = &mut lines[i];
        line.time = line.time.max(0.0);
        if mode == SyncMode::Phrases {
            let duration = next_time
                .map(|end| end - line.time)
                .unwrap_or(3.0)
                .max(0.05);
            line.words = vec![editor_core::document::LyricsWord { anim: None,
                time: line.time,
                duration,
                text: line.text.clone(),
            }];
        } else if line.words.is_empty() {
            let duration = next_time
                .map(|end| end - line.time)
                .unwrap_or(3.0)
                .max(0.05);
            line.words = distribute_words_across_line(&line.text, line.time, duration);
        }
        for word in &mut line.words {
            word.time = word.time.max(0.0);
            word.duration = word.duration.max(0.01);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imports_phrase_mode_without_losing_translation_and_romanization() {
        let json = r#"{"lrc":{"lyric":"[00:01.00]Hola mundo\n[00:04.00]Adiós"},"tlyric":{"lyric":"[00:01.00]Hello world"},"romalrc":{"lyric":"[00:01.00]Hola mundo"}}"#;
        let doc = import_lyrics(json, SyncMode::Phrases).unwrap();
        assert_eq!(doc.main[0].words.len(), 1);
        assert_eq!(doc.main[0].words[0].duration, 3.0);
        assert!(doc.translation.is_some());
        assert!(doc.romanization.is_some());
    }

    #[test]
    fn rejects_unrecognized_or_empty_inputs_instead_of_clearing_lyrics() {
        assert!(import_lyrics("plain text", SyncMode::Words).is_err());
        assert!(import_lyrics("{\"lrc\":{\"lyric\":\"invalid\"}}", SyncMode::Words).is_err());
    }
}
