use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use crate::ui_layout::UiLayout;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Note {
    pub id: Uuid,
    pub tick: i64,
    pub lane: u32,
    pub length: i64, // 0 = tap, >0 = hold in ticks
}

impl Note {
    pub fn new_tap(tick: i64, lane: u32) -> Self {
        Self {
            id: Uuid::new_v4(),
            tick,
            lane,
            length: 0,
        }
    }

    pub fn new_hold(tick: i64, lane: u32, length: i64) -> Self {
        Self {
            id: Uuid::new_v4(),
            tick,
            lane,
            length: length.max(1),
        }
    }

    pub fn is_hold(&self) -> bool {
        self.length > 0
    }

    pub fn end_tick(&self) -> i64 {
        self.tick.saturating_add(self.length)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Track {
    pub id: Uuid,
    pub name: String,
    pub notes: Vec<Note>,
    #[serde(default)]
    pub star_power_phrases: Vec<StarPowerPhrase>,
}

impl Track {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            notes: Vec::new(),
            star_power_phrases: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StarPowerPhrase {
    pub id: Uuid,
    pub tick: i64,
    pub length: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TimeSignatureChange {
    pub tick: i64,
    pub numerator: u32,
    pub denominator_power: u32,
}

pub fn default_time_signatures() -> Vec<TimeSignatureChange> {
    vec![TimeSignatureChange {
        tick: 0,
        numerator: 4,
        denominator_power: 2,
    }]
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct SongMetadata {
    pub album: String,
    pub genre: String,
    pub year: String,
    pub charter: String,
    pub difficulty: u32,
    pub preview_start: f32,
    pub preview_end: f32,
    pub player2: String,
    pub media_type: String,
    pub custom_properties: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AudioStemSettings {
    pub id: String,
    pub path: PathBuf,
    pub volume: f32,
    pub muted: bool,
    pub solo: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BpmChange {
    pub tick: i64,
    pub bpm: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChartEvent {
    pub id: Uuid,
    pub tick: i64,
    pub event_name: String,
}

impl ChartEvent {
    pub fn new(tick: i64, event_name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            tick,
            event_name: event_name.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct LyricOffset {
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LyricAnimSpec {
    #[serde(rename = "type")]
    pub anim_type: String,
    #[serde(default = "default_anim_duration")]
    pub duration: f32,
    #[serde(default)]
    pub delay: f32,
    #[serde(default = "default_anim_ease")]
    pub ease: String,
    #[serde(default = "default_anim_amp")]
    pub amp: f32,
    #[serde(default = "default_anim_speed")]
    pub speed: f32,
    #[serde(default = "default_anim_spread")]
    pub spread: f32,
    #[serde(default = "default_anim_seed")]
    pub seed: i32,
    #[serde(default = "default_anim_stagger")]
    pub stagger: f32,
}

fn default_anim_duration() -> f32 { 0.35 }
fn default_anim_ease() -> String { "outBack".into() }
fn default_anim_amp() -> f32 { 6.0 }
fn default_anim_speed() -> f32 { 2.0 }
fn default_anim_spread() -> f32 { 0.8 }
fn default_anim_seed() -> i32 { 42 }
fn default_anim_stagger() -> f32 { 0.05 }

impl Default for LyricAnimSpec {
    fn default() -> Self {
        Self {
            anim_type: String::new(),
            duration: default_anim_duration(),
            delay: 0.0,
            ease: default_anim_ease(),
            amp: default_anim_amp(),
            speed: default_anim_speed(),
            spread: default_anim_spread(),
            seed: default_anim_seed(),
            stagger: default_anim_stagger(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct LyricAnimSet {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub r#in: Vec<LyricAnimSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub out: Vec<LyricAnimSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<LyricAnimSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<LyricOffset>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

/// Center of a lyric word in the level's 1920 × 1080 UI reference, from the top left.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct LyricPosition {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LyricsWord {
    pub time: f32,     // in seconds
    pub duration: f32, // in seconds
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anim: Option<LyricAnimSet>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<LyricPosition>,
    /// Multiplier of the word's base glyph size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f32>,
}

impl LyricsWord {
    pub fn new(time: f32, duration: f32, text: impl Into<String>) -> Self {
        Self {
            time,
            duration,
            text: text.into(),
            anim: None,
            position: None,
            scale: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LyricsLine {
    pub time: f32, // in seconds
    pub text: String,
    pub words: Vec<LyricsWord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anim: Option<LyricAnimSet>,
}

impl LyricsLine {
    pub fn new(time: f32, text: impl Into<String>) -> Self {
        Self {
            time,
            text: text.into(),
            words: Vec::new(),
            anim: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct LyricsDocument {
    pub main: Vec<LyricsLine>,
    pub translation: Option<Vec<LyricsLine>>,
    pub romanization: Option<Vec<LyricsLine>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disable_default_pop: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sans_dialogue: Option<SansDialogue>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct SansDialogue {
    pub enabled: bool,
    pub on_miss: Vec<String>,
    pub on_streak: Vec<String>,
    pub on_streak_lost: Vec<String>,
    pub on_start: Vec<String>,
    pub on_finish: Vec<String>,
    pub on_idle: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animation: Option<LyricAnimSet>,
    pub voice_file: String,
    pub voice_speed_percent: u16,
}

impl Default for SansDialogue {
    fn default() -> Self {
        Self {
            enabled: true,
            on_miss: vec![
                "je. ¿eso era parte del plan?".into(),
                "por poquito. bueno... no tanto.".into(),
                "esas teclas no se van a tocar solas.".into(),
                "tranqui. todavía te quedan dedos.".into(),
            ],
            on_streak: vec![
                "eh, vas agarrando el ritmo.".into(),
                "buena racha. ahora mantenela.".into(),
                "nada mal, humano.".into(),
                "je. esa sí estuvo buena.".into(),
            ],
            on_streak_lost: vec![
                "uy. y eso que venías tan bien.".into(),
                "buena racha. duró lo que tenía que durar.".into(),
                "je. toca empezar de nuevo.".into(),
            ],
            on_start: vec![
                "buenas, humano. ¿listo para tocar?".into(),
                "vamos a ver si me seguís el ritmo.".into(),
                "je. empezá cuando quieras.".into(),
            ],
            on_finish: vec![
                "y eso fue todo. buena partida, humano.".into(),
                "se acabó la música. nos vemos.".into(),
                "je. llegaste al final. nada mal.".into(),
            ],
            on_idle: vec![
                "je. este ritmo me suena de algún lado.".into(),
                "¿sabías que los esqueletos también bailan?".into(),
                "tranqui, humano. hay tiempo para otro chiste.".into(),
                "hoy traje mis mejores huesos para bailar.".into(),
            ],
            animation: None,
            voice_file: String::new(),
            voice_speed_percent: 150,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProjectDocument {
    pub schema_version: u32,
    pub id: Uuid,
    pub revision: u64,
    pub title: String,
    pub artist: String,
    pub audio_file: String,
    /// Relative to the song folder, or an absolute source path while editing.
    #[serde(default)]
    pub background_file: String,
    #[serde(default)]
    pub font_file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_layout: Option<UiLayout>,
    pub cover_file: Option<String>,
    pub theme_color: String,
    pub elements_color: String,
    pub resolution: u32,
    pub offset: f32,
    pub bpm_changes: Vec<BpmChange>,
    #[serde(default = "default_time_signatures")]
    pub time_signatures: Vec<TimeSignatureChange>,
    #[serde(default)]
    pub song_metadata: SongMetadata,
    #[serde(default)]
    pub audio_stems: Vec<AudioStemSettings>,
    pub events: Vec<ChartEvent>,
    pub tracks: Vec<Track>,
    pub active_track_index: usize,
    pub lyrics: LyricsDocument,
    #[serde(default)]
    pub unknown_fields: serde_json::Map<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_folder: Option<PathBuf>,
}

impl Default for ProjectDocument {
    fn default() -> Self {
        Self {
            schema_version: 1,
            id: Uuid::new_v4(),
            revision: 0,
            title: "New Song".to_string(),
            artist: "Unknown Artist".to_string(),
            audio_file: "song.mp3".to_string(),
            background_file: String::new(),
            font_file: String::new(),
            ui_layout: None,
            cover_file: None,
            theme_color: "#00d2ff".to_string(),
            elements_color: "#ffffff".to_string(),
            resolution: 192,
            offset: 0.0,
            bpm_changes: vec![BpmChange {
                tick: 0,
                bpm: 120.0,
            }],
            time_signatures: default_time_signatures(),
            song_metadata: SongMetadata::default(),
            audio_stems: Vec::new(),
            events: vec![ChartEvent::new(0, "section Intro")],
            tracks: vec![Track::new("ExpertKeyboard")],
            active_track_index: 0,
            lyrics: LyricsDocument::default(),
            unknown_fields: serde_json::Map::new(),
            source_folder: None,
        }
    }
}

pub const BACKGROUND_IMAGE_EXTENSIONS: [&str; 4] = ["png", "jpg", "jpeg", "gif"];

pub fn background_image_extension(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?;
    BACKGROUND_IMAGE_EXTENSIONS
        .into_iter()
        .find(|candidate| extension.eq_ignore_ascii_case(candidate))
}

impl ProjectDocument {
    /// Resolve media without requiring the file to exist, so missing files can
    /// still be reported with a useful absolute path.
    pub fn background_path(&self) -> Option<PathBuf> {
        self.resolve_media_path(&self.background_file)
    }

    pub fn font_path(&self) -> Option<PathBuf> {
        self.resolve_media_path(&self.font_file)
    }

    pub fn is_megalovania(&self) -> bool {
        self.title.trim().eq_ignore_ascii_case("Megalovania")
    }

    pub fn sans_dialogue(&self) -> Option<&SansDialogue> {
        self.lyrics.sans_dialogue.as_ref().filter(|dialogue| dialogue.enabled && self.is_megalovania())
    }

    pub fn sans_voice_path(&self) -> Option<PathBuf> {
        self.resolve_media_path(&self.sans_dialogue()?.voice_file)
    }

    fn resolve_media_path(&self, file: &str) -> Option<PathBuf> {
        if file.trim().is_empty() {
            return None;
        }
        let file = PathBuf::from(file);
        let path = if editor_platform::is_absolute(&file) {
            file
        } else {
            self.source_folder
                .as_ref()
                .map_or_else(|| file.clone(), |folder| folder.join(&file))
        };
        Some(if editor_platform::is_absolute(&path) {
            path
        } else {
            editor_platform::current_dir().join(path)
        })
    }

    pub fn active_track(&self) -> Option<&Track> {
        self.tracks.get(self.active_track_index)
    }

    pub fn active_track_mut(&mut self) -> Option<&mut Track> {
        self.tracks.get_mut(self.active_track_index)
    }

    pub fn increment_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
}

#[cfg(test)]
mod background_tests {
    use super::*;
    use crate::commands::{Command, HistoryManager};

    #[test]
    fn old_projects_keep_the_color_and_background_changes_can_be_undone() {
        let mut json = serde_json::to_value(ProjectDocument::default()).unwrap();
        json.as_object_mut().unwrap().remove("background_file");
        let mut document: ProjectDocument = serde_json::from_value(json).unwrap();
        assert!(document.background_path().is_none());
        let mut history = HistoryManager::new();
        history.execute(
            Command::SetBackgroundFile {
                old: String::new(),
                new: "background.png".into(),
            },
            &mut document,
        );
        assert_eq!(document.background_file, "background.png");
        assert!(history.undo(&mut document));
        assert!(document.background_path().is_none());
        assert!(history.redo(&mut document));
        assert_eq!(document.background_file, "background.png");
    }

    #[test]
    fn relative_backgrounds_resolve_from_the_level_folder_and_report_missing_files() {
        let folder = std::env::temp_dir().join(format!("missing-level-{}", Uuid::new_v4()));
        let mut document = ProjectDocument {
            source_folder: Some(folder.clone()),
            background_file: "images/fondo.png".into(),
            ..Default::default()
        };
        assert_eq!(
            document.background_path(),
            Some(folder.join("images/fondo.png"))
        );
        let diagnostics = crate::validation::validate_document(&document);
        assert!(diagnostics.iter().any(|diagnostic| diagnostic
            .message
            .contains("No se encuentra la imagen de fondo")));
        document.background_file.clear();
        assert!(!crate::validation::validate_document(&document)
            .iter()
            .any(|diagnostic| diagnostic.message.contains("imagen de fondo")));
    }
}
