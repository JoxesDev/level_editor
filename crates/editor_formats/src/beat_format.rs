use editor_core::ui_layout::UiLayout;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BeatConfigData {
    pub title: String,
    pub artist: String,
    pub audio_file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_layout: Option<UiLayout>,
    #[serde(default)]
    pub theme_color: String,
    #[serde(default)]
    pub elements_color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BeatMetadataData {
    pub resolution: u32,
    pub offset: f32,
}

impl Default for BeatMetadataData {
    fn default() -> Self {
        Self {
            resolution: 192,
            offset: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BeatBpmData {
    pub tick: i64,
    pub bpm: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BeatEventData {
    pub tick: i64,
    pub event_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BeatNoteData {
    pub tick: i64,
    pub lane: u32,
    pub length: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BeatTrackData {
    pub name: String,
    pub notes: Vec<BeatNoteData>,
}

use editor_core::document::{LyricAnimSet, LyricPosition};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BeatLyricWordData {
    pub time: f32,     // in seconds
    pub duration: f32, // in seconds
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anim: Option<LyricAnimSet>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<LyricPosition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BeatLyricLineData {
    pub time: f32, // in seconds
    pub text: String,
    #[serde(default)]
    pub words: Vec<BeatLyricWordData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anim: Option<LyricAnimSet>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BeatFile {
    pub config: BeatConfigData,
    pub metadata: BeatMetadataData,
    pub bpm_changes: Vec<BeatBpmData>,
    pub events: Vec<BeatEventData>,
    pub tracks: Vec<BeatTrackData>,
    #[serde(default)]
    pub lyrics: Vec<BeatLyricLineData>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disable_lyric_pop: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sans_dialogue: Option<editor_core::document::SansDialogue>,
    #[serde(flatten)]
    pub unknown_fields: serde_json::Map<String, serde_json::Value>,
}
