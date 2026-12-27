#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent_bridge;
mod agent_wire;
mod app_state;
mod background;
mod compact;
mod dialogs;
mod font_settings;
mod gemini_review;
mod header;
mod file_dialog;
mod library;
mod live_sync;
pub mod render_helpers;
mod score_alignment;
mod score_chart;
mod score_import;
#[cfg(windows)]
mod shared_preview_frames;
mod studio;
mod sync_tools;
mod tabs;
mod tempo_detect;
mod theme;
mod timeline;
#[cfg(test)]
mod ui_regression;

use app_state::{AppState, EditorTab};
#[cfg(target_arch = "wasm32")]
mod web;
mod work;

use dialogs::render_dialogs;
use eframe::egui;
use header::render_header;
use tabs::{
    render_tab_effects, render_tab_lyrics, render_tab_notes, render_tab_preview, render_tab_ui,
};
#[cfg(not(target_arch = "wasm32"))]
use theme::apply_capcut_theme;
use theme::{COLOR_PANEL, COLOR_TEXT_MUTED};
use timeline::render_timeline;

struct LevelEditorApp {
    long_press: compact::LongPress,
    state: AppState,
    capture_path: Option<std::path::PathBuf>,
    capture_requested: bool,
    capture_started: editor_platform::time::Instant,
    capture_delay: std::time::Duration,
}

impl LevelEditorApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut state = AppState::new();
        studio::load_output_latency(&mut state);
        let args: Vec<String> = std::env::args().collect();
        if let Some(tab) = args
            .windows(2)
            .find(|pair| pair[0] == "--tab")
            .map(|pair| pair[1].as_str())
        {
            state.active_tab = match tab {
                "ui" | "interfaz" => EditorTab::UiEditor,
                "effects" => EditorTab::Efectos,
                "lyrics" => EditorTab::Lyrics,
                "preview" => EditorTab::Previsualizacion,
                _ => EditorTab::Notas,
            };
            if tab == "daw" {
                tabs::tab_notes::set_horizontal_layout(&cc.egui_ctx, true);
            }
        }
        if let Some(demo) = args
            .windows(2)
            .find(|pair| pair[0] == "--demo")
            .map(|pair| pair[1].as_str())
        {
            studio::load_demo(&mut state, demo == "showcase");
        }
        if let Some(file) = args
            .windows(2)
            .find(|pair| pair[0] == "--file")
            .map(|pair| &pair[1])
        {
            studio::open_path(&mut state, std::path::Path::new(file));
        }
        if let Some(panel) = args
            .windows(2)
            .find(|pair| pair[0] == "--panel")
            .map(|pair| pair[1].as_str())
        {
            match panel {
                "mixer" => state.studio.mixer_open = true,
                "metadata" => state.show_metadata_modal = true,
                "sync" => cc
                    .egui_ctx
                    .data_mut(|data| data.insert_temp(egui::Id::new("show_sync_tools"), true)),
                _ => {}
            }
        }
        if let Some(folder) = args
            .windows(2)
            .find(|pair| pair[0] == "--song")
            .map(|pair| &pair[1])
        {
            match editor_formats::importer::load_song_folder(std::path::Path::new(folder)) {
                Ok(doc) => {
                    state.load_document(doc);
                    studio::load_folder_stems(&mut state);
                }
                Err(error) => state.set_status(
                    format!("No se pudo cargar la canción: {error}"),
                    theme::COLOR_ERROR,
                ),
            }
        }
        if args.iter().any(|arg| arg == "--preview") {
            if state.active_tab != EditorTab::UiEditor {
                state.active_tab = EditorTab::Previsualizacion;
            }
            if let Err(error) = state.live_sync.start() {
                state.live_sync.last_error = Some(error);
            }
        }
        if let Some(widget) = args.windows(2).find(|pair| pair[0] == "--ui-widget") {
            if editor_core::ui_layout::UI_WIDGET_IDS.contains(&widget[1].as_str()) {
                state.ui_layout.selected_id = Some(widget[1].clone());
            }
        }
        if !args
            .iter()
            .any(|arg| matches!(arg.as_str(), "--song" | "--file" | "--demo"))
        {
            studio::discover_recovery(&mut state);
        }
        Self {
            long_press: compact::LongPress::default(),
            state,
            capture_path: std::env::var_os("MUSICGAME_EDITOR_SCREENSHOT")
                .map(std::path::PathBuf::from),
            capture_requested: false,
            capture_started: editor_platform::time::Instant::now(),
            capture_delay: std::time::Duration::from_millis(
                std::env::var("MUSICGAME_EDITOR_SCREENSHOT_DELAY_MS")
                    .ok()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(350),
            ),
        }
    }
}

fn render_workspace(ctx: &egui::Context, state: &mut AppState) {
    // 3. Top Header Panel
    egui::TopBottomPanel::top("top_header_panel")
        .frame(
            egui::Frame::none()
                .fill(COLOR_PANEL)
                .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                .stroke(egui::Stroke::new(1.0_f32, theme::COLOR_BORDER)),
        )
        .show(ctx, |ui| {
            render_header(ui, state);
        });

    // 4. Bottom Timeline & Status Panel
    egui::TopBottomPanel::bottom("bottom_timeline_panel")
        .frame(egui::Frame::none().fill(COLOR_PANEL).inner_margin(8.0))
        .show(ctx, |ui| {
            if state.active_tab != EditorTab::Efectos
                && state.active_tab != EditorTab::UiEditor
                && !compact::is_low(ctx)
            {
                render_timeline(ui, state);
                ui.add_space(4.0);
            }

            if compact::is_compact(ctx) {
                let message = state.status_message.as_ref();
                let (text, color) = message
                    .map_or(("Listo.", COLOR_TEXT_MUTED), |(text, _, color)| (text, *color));
                ui.add(egui::Label::new(egui::RichText::new(text).color(color)).truncate());
                return;
            }

            ui.horizontal(|ui| {
                if let Some((ref msg, _, col)) = state.status_message {
                    ui.label(egui::RichText::new(msg).color(col));
                } else {
                    ui.label(egui::RichText::new("Listo.").color(COLOR_TEXT_MUTED));
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(
                            state
                                .document
                                .active_track()
                                .map(|t| t.name.as_str())
                                .unwrap_or(""),
                        )
                        .small()
                        .color(COLOR_TEXT_MUTED),
                    )
                    .on_hover_text(format!("Pista activa · revisión {}", state.document.revision));
                });
            });
        });

    // 5. Central Workspace: Active Tab
    egui::CentralPanel::default()
        .frame(egui::Frame::none().fill(theme::COLOR_BG).inner_margin(8.0))
        .show(ctx, |ui| match state.active_tab {
            EditorTab::Notas => render_tab_notes(ui, state),
            EditorTab::UiEditor => render_tab_ui(ui, state),
            EditorTab::Efectos => render_tab_effects(ui, state),
            EditorTab::Lyrics => render_tab_lyrics(ui, state),
            EditorTab::Previsualizacion => render_tab_preview(ui, state),
        });
}

impl eframe::App for LevelEditorApp {
    /// `web::save_session` reaches the app through this; the default one panics.
    #[cfg(target_arch = "wasm32")]
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.long_press.filter(ctx, raw_input);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(target_arch = "wasm32")]
        self.state.poll_background();
        // 1. Advance audio transport clock every frame
        if self.state.audio.update() && self.state.document.sans_dialogue().is_some() {
            self.state
                .live_sync
                .notify_song_finished(self.state.audio.duration_seconds);
        }
        studio::schedule_metronome(&mut self.state);
        studio::shortcuts(ctx, &mut self.state);

        self.state.live_sync.poll_frame(ctx);

        // If playing or animations active, continuously request repaint
        if self.state.audio.is_playing {
            ctx.request_repaint();
        }

        // 2. Global Keyboard Shortcuts (if not typing in text field)
        if !ctx.wants_keyboard_input() {
            // Space: Play / Pause
            if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                self.state.audio.toggle_play_pause();
            }

            let (undo, redo) = ctx.input(|input| {
                let mut undo = false;
                let mut redo = false;
                for event in &input.events {
                    if let egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } = event
                    {
                        if modifiers.ctrl {
                            match (key, modifiers.shift) {
                                (egui::Key::Z, false) => undo = true,
                                (egui::Key::Z, true) | (egui::Key::Y, _) => redo = true,
                                _ => {}
                            }
                        }
                    }
                }
                (undo, redo)
            });
            if undo {
                self.state.undo();
            }
            if redo {
                self.state.redo();
            }

            // Ctrl+1 to Ctrl+5: Switch Tabs
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Num1)) {
                self.state.active_tab = EditorTab::Notas;
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Num2)) {
                self.state.active_tab = EditorTab::UiEditor;
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Num3)) {
                self.state.active_tab = EditorTab::Efectos;
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Num4)) {
                self.state.active_tab = EditorTab::Lyrics;
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Num5)) {
                self.state.active_tab = EditorTab::Previsualizacion;
            }
        }

        render_workspace(ctx, &mut self.state);
        if self.state.active_tab != EditorTab::UiEditor {
            tabs::tab_ui::finish_pending_edit(&mut self.state);
        }

        // 6. Floating Modals and Dialogs
        render_dialogs(ctx, &mut self.state);
        studio::render_windows(ctx, &mut self.state);
        sync_tools::render_sync_tools(ctx, &mut self.state);
        studio::autosave(&mut self.state);

        // Publish after editing/transport so even paused edits arrive in the same frame.
        if self.state.active_tab != EditorTab::Previsualizacion {
            self.state.practice_lane_press = [false; 5];
        }
        self.state.live_sync.ui_demo =
            self.state.active_tab == EditorTab::UiEditor && self.state.ui_layout.show_sample_data;
        self.state.live_sync.lyric_word_geometry = self.state.active_tab == EditorTab::Lyrics;
        let preview_document = if self.state.live_sync.lyric_word_geometry {
            tabs::tab_lyrics::preview_document_with_word_drag(ctx, &self.state.document)
        } else {
            tabs::tab_lyrics::cancel_preview_word_drag(ctx);
            None
        };
        let preview_audio = self
            .state
            .preview_audio_path()
            .map(std::path::Path::to_path_buf);
        self.state.live_sync.sync_state(
            preview_document.as_ref().unwrap_or(&self.state.document),
            &self.state.timing,
            self.state.audio.playhead_seconds,
            self.state.audio.is_playing,
            self.state.audio.playback_speed,
            preview_audio.as_deref(),
            live_sync::PreviewProfile {
                note_speed: self.state.preview_note_speed,
                autoplay: self.state.preview_autoplay,
                pressed_lanes: self.state.practice_lane_press,
            },
        );
        if self.state.live_sync.is_running() {
            ctx.request_repaint_after(self.state.live_sync.frame_interval());
        } else if matches!(
            self.state.active_tab,
            EditorTab::Previsualizacion | EditorTab::Efectos
        ) {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }

        // Optional developer capture of this app's own framebuffer for visual QA.
        if let Some(path) = &self.capture_path {
            if let Some(image) = ctx.input(|i| {
                i.events.iter().find_map(|event| {
                    if let egui::Event::Screenshot { image, .. } = event {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            }) {
                let pixels: Vec<u8> = image
                    .pixels
                    .iter()
                    .flat_map(|color| color.to_srgba_unmultiplied())
                    .collect();
                if let Err(error) = image::save_buffer(
                    path,
                    &pixels,
                    image.size[0] as u32,
                    image.size[1] as u32,
                    image::ColorType::Rgba8,
                ) {
                    log::error!("No se pudo capturar el editor: {error}");
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if !self.capture_requested
                && self.capture_started.elapsed() >= self.capture_delay
                && (!matches!(
                    self.state.active_tab,
                    EditorTab::Previsualizacion | EditorTab::UiEditor
                ) || !self.state.live_sync.is_running()
                    || self.state.live_sync.frame_is_current())
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
                self.capture_requested = true;
                ctx.request_repaint();
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        studio::save_on_exit(&mut self.state);
    }
}

/// The browser starts through [`web`]; its workers load this same program.
#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result<()> {
    env_logger::init();

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("MusicGame2Ds - Level Editor")
            .with_inner_size(
                std::env::var("MUSICGAME_EDITOR_WINDOW_SIZE")
                    .ok()
                    .and_then(|size| {
                        size.split_once('x').and_then(|(w, h)| {
                            Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?])
                        })
                    })
                    .unwrap_or([1380.0, 880.0]),
            )
            .with_min_inner_size([1024.0, 700.0]),
        ..Default::default()
    };

    eframe::run_native(
        "MusicGame2Ds Level Editor",
        native_options,
        Box::new(|cc| {
            apply_capcut_theme(&cc.egui_ctx);
            cc.egui_ctx.set_zoom_factor(1.1);
            Ok(Box::new(LevelEditorApp::new(cc)))
        }),
    )
}
