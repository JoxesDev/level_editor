use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum IpcMessage {
    Hello {
        client_version: String,
    },
    Capabilities {
        runtime_fingerprint: String,
        supported_features: Vec<String>,
    },
    LoadSnapshot {
        revision: u64,
        chart_beat_json: String,
        audio_file_path: String,
    },
    SetProfile {
        resolution_width: u32,
        resolution_height: u32,
        note_speed: f32,
        autoplay: bool,
    },
    Play {
        start_time: f32,
    },
    Pause {
        time: f32,
    },
    Seek {
        time: f32,
    },
    Telemetry {
        time: f32,
        is_playing: bool,
        active_revision: u64,
        fps: f32,
    },
    Ack {
        request_id: u64,
        success: bool,
        message: Option<String>,
    },
    Shutdown,
}
