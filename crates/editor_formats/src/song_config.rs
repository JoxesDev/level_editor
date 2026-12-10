use editor_core::ui_layout::UiLayout;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SongConfig {
    pub title: String,
    pub artist: String,
    pub offset: f32,
    pub chart_file: String,
    pub audio_file: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub background_file: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub font_file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ui_layout: Option<UiLayout>,
    pub lyrics_file: String,
    pub theme_color: String,
    pub elements_color: String,
    #[serde(flatten, default)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}
