//! Optional direct Deepgram client. Credentials stay in process memory and are
//! never included in a project, log or preview snapshot.
use editor_core::document::{LyricsLine, LyricsWord};
use serde::Deserialize;

pub struct TranscriptionOptions {
    pub api_key: String,
    pub model: String,
    pub language: String,
}

impl TranscriptionOptions {
    fn check(&self) -> Result<(), String> {
        if self.api_key.trim().is_empty() {
            return Err("Introduce tu clave API de Deepgram.".into());
        }
        if self.model.trim().is_empty() {
            return Err("Introduce el modelo de transcripción.".into());
        }
        Ok(())
    }

    fn query(&self) -> [(&'static str, String); 4] {
        let language = self.language.trim();
        [
            ("model", self.model.trim().into()),
            ("smart_format", "true".into()),
            ("utterances", "true".into()),
            if language.is_empty() || language == "auto" {
                ("detect_language", "true".into())
            } else {
                ("language", language.into())
            },
        ]
    }

    /// Path, query and headers for a page that sends the request itself.
    pub fn browser_request(&self) -> Result<(String, String), String> {
        self.check()?;
        let escape = |text: &str| -> String {
            text.bytes()
                .map(|byte| match byte {
                    b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                        char::from(byte).to_string()
                    }
                    _ => format!("%{byte:02X}"),
                })
                .collect()
        };
        let query: Vec<_> = self
            .query()
            .iter()
            .map(|(name, value)| format!("{name}={}", escape(value)))
            .collect();
        let headers = serde_json::json!({
            "Authorization": format!("Token {}", self.api_key.trim()),
            "Content-Type": "application/octet-stream",
        });
        Ok((format!("/v1/listen?{}", query.join("&")), headers.to_string()))
    }
}

/// Reads the provider's reply, whichever way the request was sent.
pub fn read_response(status: u16, body: &str) -> Result<Vec<LyricsLine>, String> {
    if !(200..300).contains(&status) {
        // Do not echo a provider body that might contain submitted content.
        return Err(match status {
            401 | 403 => "Deepgram rechazó la clave API o sus permisos.".into(),
            402 => "La cuenta de Deepgram no tiene saldo disponible.".into(),
            413 => "El audio es demasiado grande para enviarlo.".into(),
            429 => "Deepgram alcanzó su límite de solicitudes. Inténtalo más tarde.".into(),
            _ => format!("Deepgram no pudo procesar el audio (HTTP {status})."),
        });
    }
    let json: serde_json::Value = serde_json::from_str(body)
        .map_err(|_| "Deepgram devolvió una respuesta que no es JSON válido.".to_string())?;
    parse_response(&json)
}

/// Only call after the user presses the UI's explicit upload action.
/// https://developers.deepgram.com/reference/speech-to-text/listen-pre-recorded
#[cfg(not(target_arch = "wasm32"))]
pub fn transcribe_file(
    path: &std::path::Path,
    options: TranscriptionOptions,
) -> Result<Vec<LyricsLine>, String> {
    use std::time::Duration;
    options.check()?;
    let audio = std::fs::File::open(path).map_err(|e| format!("No se pudo abrir el audio: {e}"))?;
    let length = audio.metadata().map_err(|e| e.to_string())?.len();
    if length == 0 {
        return Err("El archivo de audio está vacío.".into());
    }
    let mut authorization =
        reqwest::header::HeaderValue::from_str(&format!("Token {}", options.api_key.trim()))
            .map_err(|_| "La clave API contiene caracteres no válidos.".to_string())?;
    authorization.set_sensitive(true);
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(600))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "No se pudo iniciar la conexión HTTPS.".to_string())?;
    let response = client
        .post("https://api.deepgram.com/v1/listen")
        .query(&options.query())
        .header(reqwest::header::AUTHORIZATION, authorization)
        .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
        .header(reqwest::header::CONTENT_LENGTH, length)
        .body(reqwest::blocking::Body::new(audio))
        .send()
        .map_err(|e| {
            if e.is_timeout() {
                "La transcripción superó el tiempo de espera. Puedes volver a intentarlo."
                    .to_string()
            } else {
                "No se pudo conectar con Deepgram. Revisa la conexión y la clave API.".to_string()
            }
        })?;
    let status = response.status().as_u16();
    let body = response
        .text()
        .map_err(|_| "La respuesta de Deepgram llegó incompleta.".to_string())?;
    read_response(status, &body)
}

#[derive(Deserialize)]
struct Word {
    word: String,
    start: f32,
    end: f32,
    #[serde(default)]
    punctuated_word: Option<String>,
}

pub fn parse_response(value: &serde_json::Value) -> Result<Vec<LyricsLine>, String> {
    let root = value.get("result").unwrap_or(value);
    let words = root
        .pointer("/results/channels/0/alternatives/0/words")
        .ok_or_else(|| "La respuesta de Deepgram no contiene palabras con tiempos.".to_string())?;
    let words: Vec<Word> = serde_json::from_value(words.clone())
        .map_err(|_| "Los tiempos de las palabras de Deepgram no son válidos.".to_string())?;
    if words.is_empty() {
        return Err("No se reconocieron palabras en el audio.".into());
    }
    let mut lines = Vec::new();
    let mut line = LyricsLine::new(0.0, "");
    for word in words {
        if !word.start.is_finite() || !word.end.is_finite() || word.end < word.start {
            return Err("Deepgram devolvió una palabra con duración no válida.".into());
        }
        let text = word.punctuated_word.unwrap_or(word.word);
        if text.trim().is_empty() {
            continue;
        }
        let previous_end = line
            .words
            .last()
            .map(|w| w.time + w.duration)
            .unwrap_or(word.start);
        if !line.words.is_empty()
            && (word.start - previous_end > 0.9
                || line.words.len() >= 12
                || word.start - line.time >= 8.0)
        {
            lines.push(line);
            line = LyricsLine::new(word.start.max(0.0), "");
        }
        if line.words.is_empty() {
            line.time = word.start.max(0.0);
        }
        if !line.text.is_empty() {
            line.text.push(' ');
        }
        line.text.push_str(&text);
        let sentence_end = text.ends_with(['.', '!', '?', '。', '！', '？']);
        if let Some(previous) = line.words.last_mut() {
            previous.text.push(' ');
        }
        line.words.push(LyricsWord::new(
            word.start.max(0.0),
            (word.end - word.start).max(0.01),
            text,
        ));
        if sentence_end {
            lines.push(line);
            line = LyricsLine::new(0.0, "");
        }
    }
    if !line.words.is_empty() {
        lines.push(line);
    }
    if lines.is_empty() {
        return Err("No se reconocieron palabras en el audio.".into());
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn response_keeps_exact_word_times_and_groups_sentences() {
        let json = serde_json::json!({ "results": { "channels": [{ "alternatives": [{ "words": [
            {"word":"hola","punctuated_word":"Hola","start":1.25,"end":1.6},
            {"word":"mundo","punctuated_word":"mundo.","start":1.8,"end":2.5},
            {"word":"otra","start":4.0,"end":4.4}
        ] }] }] } });
        let lines = parse_response(&json).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "Hola mundo.");
        assert_eq!(lines[0].words[1].time, 1.8);
        assert!((lines[0].words[1].duration - 0.7).abs() < 0.0001);
        assert_eq!(lines[1].time, 4.0);
        assert!(parse_response(&serde_json::json!({})).is_err());
    }
}
