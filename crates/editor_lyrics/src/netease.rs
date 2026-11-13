use crate::lrc::parse_lrc;
use crate::yrc::parse_yrc;
use editor_core::document::LyricsDocument;
use serde::Deserialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum NetEaseError {
    #[error("Error al deserializar JSON de NetEase: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Error al procesar LRC: {0}")]
    Lrc(#[from] crate::lrc::LrcError),
    #[error("Error al procesar YRC: {0}")]
    Yrc(#[from] crate::yrc::YrcError),
    #[error("El JSON de NetEase no contiene ninguna letra reconocible.")]
    EmptyLyrics,
}

#[derive(Debug, Deserialize)]
struct LyricField {
    #[serde(default)]
    pub lyric: String,
}

#[derive(Debug, Deserialize)]
struct NetEaseResponse {
    pub lrc: Option<LyricField>,
    pub tlyric: Option<LyricField>,
    pub romalrc: Option<LyricField>,
    pub yrc: Option<LyricField>,
    #[allow(dead_code)]
    pub klyric: Option<LyricField>,
}

/// Parses a NetEase Cloud Music lyrics JSON response into a `LyricsDocument`
pub fn parse_netease_json(json_str: &str) -> Result<LyricsDocument, NetEaseError> {
    let resp: NetEaseResponse = serde_json::from_str(json_str)?;

    let mut doc = LyricsDocument::default();

    // 1. Prefer YRC for main track if present
    let mut main_parsed = false;
    if let Some(ref y) = resp.yrc {
        if !y.lyric.trim().is_empty() {
            if let Ok(y_lines) = parse_yrc(&y.lyric) {
                if !y_lines.is_empty() {
                    doc.main = y_lines;
                    main_parsed = true;
                }
            }
        }
    }

    // Fallback to lrc if no YRC or YRC failed
    if !main_parsed {
        if let Some(ref l) = resp.lrc {
            if !l.lyric.trim().is_empty() {
                doc.main = parse_lrc(&l.lyric)?;
                main_parsed = true;
            }
        }
    }

    if !main_parsed {
        return Err(NetEaseError::EmptyLyrics);
    }

    // 2. Translation track
    if let Some(ref t) = resp.tlyric {
        if !t.lyric.trim().is_empty() {
            if let Ok(t_lines) = parse_lrc(&t.lyric) {
                doc.translation = Some(t_lines);
            }
        }
    }

    // 3. Romanization track
    if let Some(ref r) = resp.romalrc {
        if !r.lyric.trim().is_empty() {
            if let Ok(r_lines) = parse_lrc(&r.lyric) {
                doc.romanization = Some(r_lines);
            }
        }
    }

    Ok(doc)
}
