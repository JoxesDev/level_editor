use editor_core::document::ProjectDocument;
use editor_timing::converter::TimingEngine;
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy)]
pub struct PreviewProfile {
    pub note_speed: f32,
    pub autoplay: bool,
    pub pressed_lanes: [bool; 5],
}

#[derive(Serialize)]
struct LiveSyncState<'a> {
    protocol_version: u32,
    session_id: &'a str,
    beat_revision: u64,
    beat_file: String,
    active_track: &'a str,
    title: &'a str,
    artist: &'a str,
    audio_file: &'a str,
    audio_path: String,
    background_path: String,
    background_revision: u64,
    font_path: String,
    font_revision: u64,
    sans_voice_path: String,
    ui_demo: bool,
    lyric_word_geometry: bool,
    theme_color: &'a str,
    elements_color: &'a str,
    resolution: u32,
    offset: f32,
    current_bpm: f32,
    playhead_seconds: f32,
    is_playing: bool,
    finish_sequence: u64,
    finished_song_time: f32,
    playback_speed: f32,
    note_speed: f32,
    autoplay: bool,
    pressed_lanes: [bool; 5],
    render_width: u32,
    render_height: u32,
    render_fps: u32,
    shared_frames: bool,
    timestamp_ms: u64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct NativePreviewStatus {
    pub ui_defaults: Option<editor_core::ui_layout::UiLayout>,
    pub lyric_geometry: Option<PreviewLyricGeometry>,
    pub protocol_version: u32,
    pub session_id: String,
    pub request_timestamp_ms: u64,
    pub beat_revision: u64,
    pub width: u32,
    pub height: u32,
    pub frame_id: u64,
    pub frame_file: String,
    pub frame_format: String,
    pub frame_bottom_up: bool,
    pub error: String,
}

#[derive(Debug, Deserialize)]
pub struct PreviewLyricGeometry {
    pub line_index: usize,
    pub reference_span_x: f32,
    pub reference_span_y: f32,
    pub words: Vec<PreviewLyricWord>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct PreviewLyricWord {
    pub word_index: usize,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub anchor_x: f32,
    pub anchor_y: f32,
}

pub struct LiveSyncManager {
    sync_base: PathBuf,
    sync_dir: PathBuf,
    root: PathBuf,
    session_id: String,
    snapshot_bytes: Vec<u8>,
    snapshot_background: Option<(PathBuf, u64, Option<SystemTime>)>,
    background_revision: u64,
    snapshot_font: Option<(PathBuf, u64, Option<SystemTime>)>,
    font_revision: u64,
    snapshot_files: VecDeque<PathBuf>,
    pub beat_revision: u64,
    last_export: Option<Instant>,
    finish_sequence: u64,
    finished_song_time: f32,
    last_poll: Option<Instant>,
    child: Option<Child>,
    pub is_connected_unity: bool,
    pub status: NativePreviewStatus,
    pub last_error: Option<String>,
    pub texture: Option<TextureHandle>,
    loaded_frame: u64,
    #[cfg(windows)]
    shared_frames: Option<crate::shared_preview_frames::SharedPreviewFrames>,
    pub render_size: (u32, u32),
    pub render_fps: u32,
    pub ui_demo: bool,
    pub lyric_word_geometry: bool,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Publish completed files in one rename so readers never see partial JSON.
fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temporary = path.with_extension(format!("tmp.{}", uuid::Uuid::new_v4()));
    fs::write(&temporary, bytes)?;
    let mut retries = 5;
    loop {
        match fs::rename(&temporary, path) {
            Ok(()) => return Ok(()),
            Err(_e) if retries > 0 => {
                retries -= 1;
                std::thread::sleep(std::time::Duration::from_millis(3));
            }
            Err(e) => {
                let _ = fs::remove_file(&temporary);
                return Err(e);
            }
        }
    }
}

impl LiveSyncManager {
    pub fn new() -> Self {
        let root = std::env::current_exe()
            .ok()
            .and_then(|exe| {
                exe.ancestors()
                    .skip(1)
                    .find(|p| p.join("Cargo.toml").exists() || p.join("run.bat").exists())
                    .map(Path::to_path_buf)
            })
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        let sync_dir = std::env::var_os("MUSICGAME_EDITOR_SYNC_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join(".sync"));
        Self::with_directory(root, sync_dir)
    }

    fn with_directory(root: PathBuf, sync_base: PathBuf) -> Self {
        // Unity runs from the Player folder, so relative overrides must be
        // resolved in the editor before being passed to --sync-dir.
        let sync_base = if sync_base.is_absolute() {
            sync_base
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| root.clone())
                .join(sync_base)
        };
        let session_id = uuid::Uuid::new_v4().to_string();
        let sync_dir = sync_base.join("sessions").join(&session_id);
        Self {
            root,
            sync_base,
            sync_dir,
            session_id,
            snapshot_bytes: Vec::new(),
            snapshot_background: None,
            background_revision: 0,
            snapshot_font: None,
            font_revision: 0,
            snapshot_files: VecDeque::new(),
            beat_revision: 0,
            last_export: None,
            finish_sequence: 0,
            finished_song_time: 0.0,
            last_poll: None,
            child: None,
            is_connected_unity: false,
            status: NativePreviewStatus::default(),
            last_error: None,
            texture: None,
            loaded_frame: 0,
            #[cfg(windows)]
            shared_frames: None,
            render_size: (1920, 1080),
            render_fps: 30,
            ui_demo: false,
            lyric_word_geometry: false,
        }
    }

    fn executable_path(&self, configured: Option<PathBuf>) -> PathBuf {
        configured.unwrap_or_else(|| self.root.join("unity-preview").join("MusicGamePreview.exe"))
    }

    pub fn is_running(&self) -> bool {
        self.child.is_some()
    }

    pub fn notify_song_finished(&mut self, song_time: f32) {
        self.finish_sequence += 1;
        self.finished_song_time = song_time;
        self.last_export = None;
    }

    pub fn frame_interval(&self) -> Duration {
        // Round down so scheduling jitter does not skip an entire display frame.
        Duration::from_millis(1000 / u64::from(self.render_fps.clamp(15, 60)))
    }

    fn reset_session(&mut self) {
        self.session_id = uuid::Uuid::new_v4().to_string();
        self.sync_dir = self.sync_base.join("sessions").join(&self.session_id);
        self.snapshot_bytes.clear();
        self.snapshot_background = None;
        self.background_revision = 0;
        self.snapshot_font = None;
        self.font_revision = 0;
        self.snapshot_files.clear();
        self.beat_revision = 0;
        self.finish_sequence = 0;
        self.finished_song_time = 0.0;
        self.is_connected_unity = false;
        self.status = NativePreviewStatus::default();
        self.texture = None;
        self.loaded_frame = 0;
        #[cfg(windows)]
        { self.shared_frames = None; }
        self.last_export = None;
        self.last_poll = None;
    }

    pub fn start(&mut self) -> Result<(), String> {
        if crate::studio::WEB {
            return Err("La vista de Unity solo está disponible en el editor de escritorio.".into());
        }
        if let Some(child) = &mut self.child {
            if child
                .try_wait()
                .map_err(|error| format!("No se pudo comprobar el Player de Unity: {error}"))?
                .is_none()
            {
                return Ok(());
            }
            self.child = None;
        }
        let exe = self.executable_path(std::env::var_os("MUSICGAME_PREVIEW_EXE").map(PathBuf::from));
        if !exe.is_file() {
            return Err(format!(
                "Falta el Player de Unity: {}. Ejecuta build_preview.ps1.",
                exe.display()
            ));
        }
        // Each worker owns its requests, status, frames and temporary files.
        // Other editor windows and previous workers cannot replace them.
        self.reset_session();
        fs::create_dir_all(&self.sync_dir).map_err(|e| e.to_string())?;
        let mut command = Command::new(&exe);
        command
            .args(["--level-editor-preview", "--sync-dir"])
            .arg(&self.sync_dir)
            .args([
                "-screen-fullscreen",
                "0",
                "-screen-width",
                &self.render_size.0.to_string(),
                "-screen-height",
                &self.render_size.1.to_string(),
                "-popupwindow",
                "-logFile",
            ])
            .arg(self.sync_dir.join("unity-player.log"))
            .current_dir(exe.parent().unwrap_or(&self.root))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        self.child = Some(
            command
                .spawn()
                .map_err(|e| format!("No se pudo iniciar Unity: {e}"))?,
        );
        self.last_error = None;
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.is_connected_unity = false;
        self.status = NativePreviewStatus::default();
        self.texture = None;
        self.loaded_frame = 0;
        #[cfg(windows)]
        { self.shared_frames = None; }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_state(
        &mut self,
        doc: &ProjectDocument,
        timing: &TimingEngine,
        playhead_sec: f32,
        is_playing: bool,
        speed: f32,
        audio_path: Option<&Path>,
        profile: PreviewProfile,
    ) {
        // Editing without a preview worker must not publish transport requests.
        if self.child.is_none() {
            return;
        }
        if self
            .last_export
            .is_some_and(|t| t.elapsed() < self.frame_interval())
        {
            return;
        }
        self.last_export = Some(Instant::now());
        if let Err(error) = self.publish(
            doc,
            timing,
            playhead_sec,
            is_playing,
            speed,
            audio_path,
            profile,
        ) {
            self.last_error = Some(format!("No se pudo sincronizar con Unity: {error}"));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn publish(
        &mut self,
        doc: &ProjectDocument,
        timing: &TimingEngine,
        playhead_sec: f32,
        is_playing: bool,
        speed: f32,
        audio_path: Option<&Path>,
        profile: PreviewProfile,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(layout) = &doc.ui_layout {
            layout
                .validate()
                .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        }
        fs::create_dir_all(&self.sync_dir)?;
        let bytes = serde_json::to_vec(&editor_formats::convert_document_to_beat_file(doc))?;
        let background_path = doc.background_path();
        let background_signature = background_path.as_ref().map(|path| {
            let metadata = fs::metadata(path).ok();
            (
                path.clone(),
                metadata.as_ref().map_or(0, |metadata| metadata.len()),
                metadata.and_then(|metadata| metadata.modified().ok()),
            )
        });
        // Content comparison also catches direct inspector edits without a revision increment.
        let font_path = doc.font_path();
        let font_signature = font_path.as_ref().map(|path| {
            let metadata = fs::metadata(path).ok();
            (
                path.clone(),
                metadata.as_ref().map_or(0, |metadata| metadata.len()),
                metadata.and_then(|metadata| metadata.modified().ok()),
            )
        });
        if bytes != self.snapshot_bytes
            || background_signature != self.snapshot_background
            || font_signature != self.snapshot_font
        {
            if background_signature != self.snapshot_background {
                self.background_revision = if background_signature.is_some() {
                    self.background_revision.saturating_add(1)
                } else {
                    0
                };
            }
            if font_signature != self.snapshot_font {
                self.font_revision = if font_signature.is_some() {
                    self.font_revision.saturating_add(1)
                } else {
                    0
                };
            }
            let next = self.beat_revision + 1;
            let file = self
                .sync_dir
                .join(format!("live_preview.{}.{next}.beat", self.session_id));
            atomic_write(&file, &bytes)?;
            atomic_write(&self.sync_dir.join("live_preview.beat"), &bytes)?;
            self.beat_revision = next;
            self.snapshot_bytes = bytes;
            self.snapshot_background = background_signature;
            self.snapshot_font = font_signature;
            self.snapshot_files.push_back(file);
            while self.snapshot_files.len() > 4 {
                if let Some(old) = self.snapshot_files.pop_front() {
                    let _ = fs::remove_file(old);
                }
            }
        }
        let audio_path = audio_path
            .map(Path::to_path_buf)
            .or_else(|| {
                doc.source_folder
                    .as_ref()
                    .map(|folder| folder.join(&doc.audio_file))
            })
            .unwrap_or_default();
        let state = LiveSyncState {
            protocol_version: 1,
            session_id: &self.session_id,
            beat_revision: self.beat_revision,
            beat_file: format!(
                "live_preview.{}.{}.beat",
                self.session_id, self.beat_revision
            ),
            active_track: doc.active_track().map(|t| t.name.as_str()).unwrap_or(""),
            title: &doc.title,
            artist: &doc.artist,
            audio_file: &doc.audio_file,
            audio_path: audio_path.to_string_lossy().into_owned(),
            background_path: background_path
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
            background_revision: self.background_revision,
            font_path: font_path
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
            font_revision: self.font_revision,
            sans_voice_path: doc.sans_voice_path().map_or_else(String::new, |path| path.to_string_lossy().into_owned()),
            ui_demo: self.ui_demo,
            lyric_word_geometry: self.lyric_word_geometry,
            theme_color: &doc.theme_color,
            elements_color: &doc.elements_color,
            resolution: doc.resolution,
            offset: doc.offset,
            current_bpm: timing.bpm_at_tick(timing.seconds_to_tick(playhead_sec)),
            playhead_seconds: playhead_sec,
            is_playing,
            finish_sequence: self.finish_sequence,
            finished_song_time: self.finished_song_time,
            playback_speed: speed,
            note_speed: profile.note_speed,
            autoplay: profile.autoplay,
            pressed_lanes: profile.pressed_lanes,
            render_width: self.render_size.0,
            render_height: self.render_size.1,
            render_fps: self.render_fps,
            shared_frames: cfg!(windows),
            timestamp_ms: now_ms(),
        };
        atomic_write(
            &self.sync_dir.join("live_preview.json"),
            &serde_json::to_vec(&state)?,
        )?;
        Ok(())
    }

    pub fn poll_frame(&mut self, ctx: &Context) {
        if let Some(child) = &mut self.child {
            if let Ok(Some(exit)) = child.try_wait() {
                self.last_error = Some(format!(
                    "Unity terminó ({exit}). Revisa {}.",
                    self.sync_dir.join("unity-player.log").display()
                ));
                self.child = None;
                self.status = NativePreviewStatus::default();
                self.texture = None;
                self.loaded_frame = 0;
            }
        }
        if self.child.is_none() {
            self.is_connected_unity = false;
            return;
        }
        self.is_connected_unity = self.status.protocol_version == 1
            && self.status.session_id == self.session_id
            && now_ms().saturating_sub(self.status.request_timestamp_ms) < 3000;
        if self
            .last_poll
            .is_some_and(|t| t.elapsed() < self.frame_interval())
        {
            return;
        }
        self.last_poll = Some(Instant::now());
        let Some(status) = self.read_native_status() else {
            return;
        };
        if !status.error.is_empty() {
            self.last_error = Some(status.error.clone());
        } else {
            self.last_error = None;
        }
        self.is_connected_unity = now_ms().saturating_sub(status.request_timestamp_ms) < 3000;
        if !self.is_connected_unity
            || status.frame_id == self.loaded_frame
            || status.beat_revision != self.beat_revision
            || !status.error.is_empty()
        {
            return;
        }
        let Some(image) = self.load_frame_image(&status) else {
            return;
        };
        if let Some(texture) = &mut self.texture {
            texture.set(image, TextureOptions::NEAREST);
        } else {
            self.texture =
                Some(ctx.load_texture("unity-native-preview", image, TextureOptions::NEAREST));
        }
        self.loaded_frame = status.frame_id;
        self.status = status;
        self.last_error = None;
    }

    fn load_frame_image(&mut self, status: &NativePreviewStatus) -> Option<ColorImage> {
        if status.width == 0 || status.height == 0 || status.width > 4096 || status.height > 4096 {
            return None;
        }
        let size = [status.width as usize, status.height as usize];
        #[cfg(windows)]
        if status.frame_format == "rgba" {
            if self.shared_frames.is_none() {
                self.shared_frames = crate::shared_preview_frames::SharedPreviewFrames::open(&self.session_id);
            }
            return self.shared_frames.as_ref()?.read(status.frame_id, size, status.frame_bottom_up);
        }

        let name = Path::new(&status.frame_file);
        if name.components().count() != 1 || !status.frame_file.ends_with(".png") {
            return None;
        }
        let bytes = fs::read(self.sync_dir.join(name)).ok()?;
        if bytes.len() > 64 * 1024 * 1024 {
            return None;
        }
        let frame = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).ok()?;
        if frame.width() != status.width || frame.height() != status.height {
            return None;
        }
        let rgba = frame.to_rgba8();
        Some(ColorImage::from_rgba_unmultiplied(size, &rgba))
    }

    fn read_native_status(&self) -> Option<NativePreviewStatus> {
        let bytes = fs::read(self.sync_dir.join("unity_preview_status.json")).ok()?;
        let status: NativePreviewStatus = serde_json::from_slice(&bytes).ok()?;
        (status.session_id == self.session_id && status.protocol_version == 1).then_some(status)
    }

    pub fn frame_is_current(&self) -> bool {
        self.texture.is_some()
            && self.is_connected_unity
            && self.status.beat_revision == self.beat_revision
            && self.status.width == self.render_size.0
            && self.status.height == self.render_size.1
            && self.status.error.is_empty()
            && self.loaded_frame == self.status.frame_id
    }
}

impl Drop for LiveSyncManager {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::document::Note;

    fn profile() -> PreviewProfile {
        PreviewProfile {
            note_speed: 3.0,
            autoplay: true,
            pressed_lanes: [false; 5],
        }
    }

    #[test]
    fn standard_preview_takes_precedence_over_older_builds() {
        let root = std::env::temp_dir().join(format!("musicgame-preview-path-{}", uuid::Uuid::new_v4()));
        let standard = root.join("unity-preview").join("MusicGamePreview.exe");
        let older = root.join("unity-preview-customization").join("MusicGamePreview.exe");
        for player in [&standard, &older] {
            fs::create_dir_all(player.parent().unwrap()).unwrap();
            fs::write(player, b"fixture").unwrap();
        }
        let sync = LiveSyncManager::with_directory(root.clone(), root.clone());
        assert_eq!(sync.executable_path(None), standard);
        assert_eq!(sync.executable_path(Some(older.clone())), older);
        for player in [&standard, &older] {
            fs::remove_file(player).unwrap();
            fs::remove_dir(player.parent().unwrap()).unwrap();
        }
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn inactive_editors_do_not_publish_or_create_sync_directories() {
        let base =
            std::env::temp_dir().join(format!("musicgame-inactive-sync-{}", uuid::Uuid::new_v4()));
        let mut sync = LiveSyncManager::with_directory(base.clone(), base.clone());
        let doc = ProjectDocument::default();
        let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);
        sync.sync_state(&doc, &timing, 0.0, false, 1.0, None, profile());
        assert!(!base.exists());
        assert_eq!(sync.beat_revision, 0);
        assert!(sync.last_export.is_none());
    }

    #[test]
    fn preview_rate_changes_the_transport_without_a_new_chart_revision() {
        let root = std::env::temp_dir().join(format!("musicgame-preview-rate-{}", uuid::Uuid::new_v4()));
        let mut sync = LiveSyncManager::with_directory(root.clone(), root.clone());
        let doc = ProjectDocument::default();
        let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);
        assert_eq!(sync.render_fps, 30);
        for (fps, ms) in [(15, 66), (24, 41), (30, 33), (45, 22), (60, 16)] {
            sync.render_fps = fps;
            assert_eq!(sync.frame_interval(), Duration::from_millis(ms));
            sync.publish(&doc, &timing, 0.0, false, 1.0, None, profile()).unwrap();
            let request: serde_json::Value = serde_json::from_slice(
                &fs::read(sync.sync_dir.join("live_preview.json")).unwrap(),
            ).unwrap();
            assert_eq!(request["render_fps"], fps);
            assert_eq!(sync.beat_revision, 1);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn real_ui_overrides_and_demo_publish_without_changing_original_defaults() {
        use editor_core::ui_layout::{UiLayout, UiWidgetLayout};
        let folder =
            std::env::temp_dir().join(format!("musicgame-ui-sync-{}", uuid::Uuid::new_v4()));
        let mut sync = LiveSyncManager::with_directory(folder.clone(), folder.clone());
        let mut doc = ProjectDocument::default();
        let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);
        sync.publish(&doc, &timing, 0.0, false, 1.0, None, profile())
            .unwrap();
        let revision = sync.beat_revision;
        sync.ui_demo = true;
        sync.publish(&doc, &timing, 0.0, false, 1.0, None, profile())
            .unwrap();
        assert_eq!(
            sync.beat_revision, revision,
            "Demo data is a visual request, not a new level"
        );
        let request: serde_json::Value =
            serde_json::from_slice(&fs::read(sync.sync_dir.join("live_preview.json")).unwrap())
                .unwrap();
        assert_eq!(request["ui_demo"], true);
        doc.ui_layout = Some(UiLayout {
            widgets: vec![UiWidgetLayout {
                x: 123.0,
                ..UiWidgetLayout::new("score")
            }],
            ..Default::default()
        });
        sync.publish(&doc, &timing, 0.0, false, 1.0, None, profile())
            .unwrap();
        let beat: serde_json::Value =
            serde_json::from_slice(&fs::read(sync.sync_dir.join("live_preview.beat")).unwrap())
                .unwrap();
        assert_eq!(
            beat["config"]["uiLayout"]["widgets"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(beat["config"]["uiLayout"]["widgets"][0]["x"], 123.0);
        let status: NativePreviewStatus = serde_json::from_value(
            serde_json::json!({"ui_defaults": {"widgets": [{"id":"score", "x":57.6}]}}),
        )
        .unwrap();
        assert_eq!(status.ui_defaults.unwrap().widgets[0].x, 57.6);
        doc.ui_layout.as_mut().unwrap().widgets[0].id = "health".into();
        assert!(sync
            .publish(&doc, &timing, 0.0, false, 1.0, None, profile())
            .is_err());
        let retained: serde_json::Value =
            serde_json::from_slice(&fs::read(sync.sync_dir.join("live_preview.beat")).unwrap())
                .unwrap();
        assert_eq!(
            retained, beat,
            "An invalid design must retain the last usable snapshot"
        );
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn simultaneous_editors_and_restarted_workers_keep_requests_status_and_frames_separate() {
        let base =
            std::env::temp_dir().join(format!("musicgame-isolated-sync-{}", uuid::Uuid::new_v4()));
        let mut first = LiveSyncManager::with_directory(base.clone(), base.clone());
        let mut second = LiveSyncManager::with_directory(base.clone(), base.clone());
        assert_ne!(first.sync_dir, second.sync_dir);
        assert_eq!(
            first.sync_dir.parent(),
            Some(base.join("sessions").as_path())
        );
        let mut first_doc = ProjectDocument {
            title: "Con imagen".into(),
            background_file: base.join("first.png").to_string_lossy().into_owned(),
            ..Default::default()
        };
        let second_doc = ProjectDocument {
            title: "Sin imagen".into(),
            ..Default::default()
        };
        let timing = TimingEngine::new(
            first_doc.resolution,
            first_doc.offset,
            &first_doc.bpm_changes,
        );
        first
            .publish(&first_doc, &timing, 1.0, false, 1.0, None, profile())
            .unwrap();
        second
            .publish(&second_doc, &timing, 2.0, true, 1.0, None, profile())
            .unwrap();
        let first_request = fs::read(first.sync_dir.join("live_preview.json")).unwrap();
        let second_request = fs::read(second.sync_dir.join("live_preview.json")).unwrap();
        let second_json: serde_json::Value = serde_json::from_slice(&second_request).unwrap();
        let second_snapshot = second
            .sync_dir
            .join(second_json["beat_file"].as_str().unwrap());
        assert!(second_snapshot.is_file());
        assert!(!base.join("live_preview.json").exists());
        let first_json: serde_json::Value = serde_json::from_slice(&first_request).unwrap();
        assert_eq!(first_json["title"], "Con imagen");
        assert!(!first_json["background_path"].as_str().unwrap().is_empty());
        assert_eq!(second_json["title"], "Sin imagen");
        assert_eq!(second_json["background_path"], "");
        for (sync, frame_id, pixels) in [
            (&first, 11, b"first pixels".as_slice()),
            (&second, 22, b"second pixels".as_slice()),
        ] {
            fs::write(sync.sync_dir.join("frame_0.png"), pixels).unwrap();
            fs::write(
                sync.sync_dir.join("unity_preview_status.json"),
                serde_json::to_vec(&serde_json::json!({
                    "protocol_version": 1,
                    "session_id": sync.session_id,
                    "beat_revision": sync.beat_revision,
                    "frame_id": frame_id,
                    "frame_file": "frame_0.png"
                }))
                .unwrap(),
            )
            .unwrap();
        }
        assert_eq!(first.read_native_status().unwrap().frame_id, 11);
        assert_eq!(second.read_native_status().unwrap().frame_id, 22);
        assert_eq!(
            fs::read(
                first
                    .sync_dir
                    .join(first.read_native_status().unwrap().frame_file)
            )
            .unwrap(),
            b"first pixels"
        );
        assert_eq!(
            fs::read(
                second
                    .sync_dir
                    .join(second.read_native_status().unwrap().frame_file)
            )
            .unwrap(),
            b"second pixels"
        );

        // More than the retention limit in one editor must never prune the
        // other editor's snapshot or replace its current transport request.
        for tick in 0..6 {
            first_doc.tracks[0].notes.push(Note::new_tap(tick * 192, 0));
            first
                .publish(&first_doc, &timing, 1.0, false, 1.0, None, profile())
                .unwrap();
        }
        assert!(second_snapshot.is_file());
        assert_eq!(
            fs::read(second.sync_dir.join("live_preview.json")).unwrap(),
            second_request
        );

        let old_directory = first.sync_dir.clone();
        let old_status = fs::read(old_directory.join("unity_preview_status.json")).unwrap();
        first.reset_session();
        assert_ne!(first.sync_dir, old_directory);
        assert!(first.read_native_status().is_none());
        assert!(!first.frame_is_current());
        first
            .publish(&first_doc, &timing, 1.0, false, 1.0, None, profile())
            .unwrap();
        assert_eq!(first.beat_revision, 1);
        assert_eq!(first.background_revision, 1);
        assert_eq!(
            fs::read(second.sync_dir.join("live_preview.json")).unwrap(),
            second_request
        );
        // Even if stale status is copied into the new directory, UUID checking
        // rejects it. Repeated stop calls are limited to this manager.
        fs::write(first.sync_dir.join("unity_preview_status.json"), old_status).unwrap();
        assert!(first.read_native_status().is_none());
        first.stop();
        first.stop();
        assert_eq!(second.read_native_status().unwrap().frame_id, 22);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn relative_sync_overrides_are_resolved_before_launching_the_player() {
        let relative = PathBuf::from(format!("relative-sync-{}", uuid::Uuid::new_v4()));
        let sync =
            LiveSyncManager::with_directory(std::env::current_dir().unwrap(), relative.clone());
        assert_eq!(
            sync.sync_base,
            std::env::current_dir().unwrap().join(relative)
        );
        assert!(sync.sync_dir.is_absolute());
        assert!(!sync.sync_base.exists());
    }

    #[test]
    fn font_revisions_follow_only_the_font_and_explicit_removal_resets_to_default() {
        let base =
            std::env::temp_dir().join(format!("musicgame-font-sync-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&base).unwrap();
        let path = base.join("fuente especial.ttf");
        fs::write(
            &path,
            include_bytes!("../../editor_core/tests/fixtures/demo.ttf"),
        )
        .unwrap();
        let mut sync = LiveSyncManager::with_directory(base.clone(), base.clone());
        let mut doc = ProjectDocument {
            source_folder: Some(base.clone()),
            font_file: "fuente especial.ttf".into(),
            ..Default::default()
        };
        let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);
        let request = |sync: &mut LiveSyncManager, doc: &ProjectDocument| {
            sync.publish(doc, &timing, 1.5, false, 1.0, None, profile())
                .unwrap();
            serde_json::from_slice::<serde_json::Value>(
                &fs::read(sync.sync_dir.join("live_preview.json")).unwrap(),
            )
            .unwrap()
        };
        let first = request(&mut sync, &doc);
        assert_eq!(first["font_path"], path.to_string_lossy().as_ref());
        assert_eq!(first["font_revision"], 1);
        let revision = sync.beat_revision;
        assert_eq!(request(&mut sync, &doc)["font_revision"], 1);
        assert_eq!(sync.beat_revision, revision);
        doc.tracks[0].notes.push(Note::new_tap(192, 0));
        assert_eq!(request(&mut sync, &doc)["font_revision"], 1);
        doc.background_file = "background.png".into();
        assert_eq!(request(&mut sync, &doc)["font_revision"], 1);
        let mut changed_font = include_bytes!("../../editor_core/tests/fixtures/demo.ttf").to_vec();
        changed_font.extend_from_slice(b"updated");
        fs::write(&path, changed_font).unwrap();
        assert_eq!(request(&mut sync, &doc)["font_revision"], 2);
        doc.font_file.clear();
        let removed = request(&mut sync, &doc);
        assert_eq!(removed["font_path"], "");
        assert_eq!(removed["font_revision"], 0);
        let beat: serde_json::Value = serde_json::from_slice(
            &fs::read(sync.sync_dir.join(removed["beat_file"].as_str().unwrap())).unwrap(),
        )
        .unwrap();
        assert_eq!(beat["config"]["fontFile"], "");
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn background_edits_and_replaced_files_refresh_preview_without_transport_churn() {
        let folder = std::env::temp_dir().join(format!(
            "musicgame-background-sync-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&folder).unwrap();
        let image = folder.join("background.png");
        fs::write(&image, b"image-v1").unwrap();
        let mut sync = LiveSyncManager::with_directory(folder.clone(), folder.clone());
        let mut doc = ProjectDocument {
            source_folder: Some(folder.clone()),
            background_file: "background.png".into(),
            ..Default::default()
        };
        let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);
        let profile = PreviewProfile {
            note_speed: 3.0,
            autoplay: true,
            pressed_lanes: [false; 5],
        };
        let request = |sync: &mut LiveSyncManager, doc: &ProjectDocument| {
            sync.publish(doc, &timing, 0.0, false, 1.0, None, profile)
                .unwrap();
            serde_json::from_slice::<serde_json::Value>(
                &fs::read(sync.sync_dir.join("live_preview.json")).unwrap(),
            )
            .unwrap()
        };
        let first = request(&mut sync, &doc);
        assert_eq!(first["background_path"], image.to_string_lossy().as_ref());
        assert_eq!(first["background_revision"], 1);
        assert_eq!(
            request(&mut sync, &doc)["beat_revision"],
            first["beat_revision"]
        );
        doc.tracks[0].notes.push(Note::new_tap(192, 0));
        let notes_edit = request(&mut sync, &doc);
        assert_eq!(notes_edit["background_revision"], 1);
        fs::write(&image, b"image-v2-changed-length").unwrap();
        let replacement = request(&mut sync, &doc);
        assert_eq!(replacement["background_revision"], 2);
        assert!(replacement["beat_revision"].as_u64() > notes_edit["beat_revision"].as_u64());
        doc.background_file.clear();
        let cleared = request(&mut sync, &doc);
        assert_eq!(cleared["background_path"], "");
        assert_eq!(cleared["background_revision"], 0);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn paused_edits_export_content_and_resolved_track_without_revision_change() {
        let folder = std::env::temp_dir().join(format!("musicgame-sync-{}", uuid::Uuid::new_v4()));
        let mut sync = LiveSyncManager::with_directory(folder.clone(), folder.clone());
        let mut doc = ProjectDocument::default();
        let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);
        let profile = PreviewProfile {
            note_speed: 3.0,
            autoplay: true,
            pressed_lanes: [false; 5],
        };
        sync.publish(&doc, &timing, 0.0, false, 1.0, None, profile)
            .unwrap();
        doc.tracks[0].notes.push(Note::new_tap(192, 2));
        sync.publish(&doc, &timing, 0.0, false, 1.0, None, profile)
            .unwrap();
        assert_eq!(sync.beat_revision, 2);
        let request: serde_json::Value =
            serde_json::from_slice(&fs::read(sync.sync_dir.join("live_preview.json")).unwrap())
                .unwrap();
        let beat: serde_json::Value = serde_json::from_slice(
            &fs::read(sync.sync_dir.join(request["beat_file"].as_str().unwrap())).unwrap(),
        )
        .unwrap();
        assert_eq!(beat["tracks"][0]["notes"].as_array().unwrap().len(), 1);
        assert_eq!(request["active_track"], doc.tracks[0].name);
        sync.publish(&doc, &timing, 3.0, true, 1.0, None, profile)
            .unwrap();
        assert_eq!(
            sync.beat_revision, 2,
            "Transport must not rewrite the snapshot"
        );
        fs::remove_dir_all(folder).unwrap();
    }
}
