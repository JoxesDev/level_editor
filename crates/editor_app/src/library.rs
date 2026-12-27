//! Projects kept inside the browser. There is no folder to browse there, so
//! songs arrive as a ZIP or as loose files and projects live in a small list.
use crate::compact::FitScreen;
use crate::{app_state::AppState, theme::*};
use editor_core::document::ProjectDocument;
use editor_platform::fs;
use egui::Context;
use std::path::{Path, PathBuf};

pub const PROJECTS: &str = "/projects";
const SONGS: &str = "/songs";

#[derive(Default)]
pub struct LibraryUi {
    pub open: bool,
    /// Asks for a name before saving under it.
    pub save_as: Option<String>,
    delete: Option<PathBuf>,
    /// Chosen project whose media is still being read.
    #[cfg(target_arch = "wasm32")]
    opening: Option<PathBuf>,
}

fn name_of(path: &Path) -> String {
    // Projects made on Windows keep their separators.
    let path = path.to_string_lossy();
    path.rsplit(['/', '\\']).next().unwrap_or_default().into()
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .is_some_and(|found| extensions.iter().any(|wanted| found.eq_ignore_ascii_case(wanted)))
}

/// Turns the chosen files into something `studio::open_path` understands.
pub fn import(paths: &[PathBuf], songs: &Path) -> Result<PathBuf, String> {
    let mut paths = paths.to_vec();
    if let Some(zip) = paths.iter().find(|path| has_extension(path, &["zip"])).cloned() {
        let folder = songs.join(uuid::Uuid::new_v4().to_string());
        paths = editor_formats::package::extract_zip(&zip, &folder)
            .map_err(|error| format!("No se pudo leer el ZIP: {error}"))?;
        let _ = fs::remove_file(&zip);
    }
    let find = |extension: &str| paths.iter().find(|path| has_extension(path, &[extension]));
    if let Some(project) = find("beatproj") {
        return Ok(project.clone());
    }
    let level = find("beat")
        .or_else(|| find("chart"))
        .ok_or("Falta el nivel: elige un ZIP de canción o un archivo .beat, .chart o .beatproj.")?;
    let folder = level.parent().unwrap_or(songs);
    // The folder also brings its configuration, cover and audio names.
    if editor_formats::importer::load_song_folder(folder).is_ok() {
        return Ok(folder.to_path_buf());
    }
    Ok(level.clone())
}

/// Points media saved on another device to the copies next to the project.
pub fn relink(document: &mut ProjectDocument, folder: &Path) {
    let local = |path: &Path| {
        let found = folder.join(name_of(path));
        (!fs::exists(path) && fs::is_file(&found)).then_some(found)
    };
    for stem in &mut document.audio_stems {
        if let Some(path) = local(&stem.path) {
            stem.path = path;
        }
    }
    let dialogue = document.lyrics.sans_dialogue.as_mut();
    for file in [&mut document.background_file, &mut document.font_file]
        .into_iter()
        .chain(dialogue.map(|dialogue| &mut dialogue.voice_file))
    {
        if let Some(path) = local(Path::new(&*file)).filter(|_| !file.is_empty()) {
            *file = path.to_string_lossy().into_owned();
        }
    }
    if document
        .source_folder
        .as_ref()
        .is_none_or(|source| !fs::is_dir(source))
    {
        document.source_folder = Some(folder.to_path_buf());
    }
}

fn clean_name(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c })
        .take(80)
        .collect();
    let name = name.trim().trim_matches('.').trim();
    if name.is_empty() { "Nivel".into() } else { name.into() }
}

/// A free path for a project that has not been saved yet.
pub fn new_path(root: &Path, name: &str) -> PathBuf {
    let name = clean_name(name);
    (1..)
        .map(|copy| match copy {
            1 => root.join(format!("{name}.beatproj")),
            _ => root.join(format!("{name} ({copy}).beatproj")),
        })
        .find(|path| !fs::exists(path))
        .unwrap_or_else(|| root.join("Nivel.beatproj"))
}

fn projects(root: &Path) -> Vec<PathBuf> {
    let mut found: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flat_map(|entries| entries.flatten())
        .map(|entry| entry.path())
        .filter(|path| has_extension(path, &["beatproj"]))
        .collect();
    found.sort_by_key(|path| name_of(path).to_lowercase());
    found
}

/// Frees the songs of other projects: a phone cannot hold many at once.
#[cfg(target_arch = "wasm32")]
pub fn release_other_songs(document: &ProjectDocument) {
    let Ok(text) = serde_json::to_string(document) else {
        return;
    };
    let folders = fs::read_dir(SONGS).into_iter().flatten().flatten();
    for folder in folders.map(|entry| entry.path()) {
        if !text.contains(&*folder.to_string_lossy()) {
            fs::unmount(folder);
        }
    }
}

/// Opens a saved project once the browser has read its media.
#[cfg(target_arch = "wasm32")]
fn open_when_ready(ctx: &Context, state: &mut AppState) {
    if let Some(path) = state.studio.library.opening.clone() {
        if editor_platform::web::songs_ready() {
            state.studio.library.opening = None;
            crate::studio::open_path(state, &path);
        } else {
            egui::Window::new("Abriendo")
                .collapsible(false)
                .resizable(false)
                .title_bar(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Abriendo el proyecto…");
                    });
                });
        }
    }
}

pub fn open_picked(state: &mut AppState, paths: &[PathBuf]) {
    match import(paths, Path::new(SONGS)) {
        Ok(path) => {
            crate::studio::open_path(state, &path);
            if !path.starts_with(PROJECTS) {
                // An imported song is saved as a new project.
                state.studio.project_path = None;
            }
        }
        Err(error) => state.set_status(error, COLOR_ERROR),
    }
}

pub fn render(ctx: &Context, state: &mut AppState) {
    #[cfg(target_arch = "wasm32")]
    open_when_ready(ctx, state);
    let mut library = std::mem::take(&mut state.studio.library);
    if let Some(name) = &mut library.save_as {
        let mut save = false;
        let mut cancel = false;
        egui::Window::new("Guardar como")
            .collapsible(false)
            .resizable(false)
            .fit(ctx).show(ctx, |ui| {
                ui.label("Nombre del proyecto");
                let field = ui.add(egui::TextEdit::singleline(name).desired_width(240.0));
                save = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    save |= ui.button("Guardar").clicked();
                    cancel = ui.button("Cancelar").clicked();
                });
            });
        if save {
            let path = new_path(Path::new(PROJECTS), name);
            crate::studio::write_project(state, path);
        }
        if save || cancel {
            library.save_as = None;
        }
    }
    let mut open = library.open;
    let mut chosen = None;
    egui::Window::new("Mis proyectos")
        .open(&mut open)
        .collapsible(false)
        .default_width(320.0)
        .fit(ctx).show(ctx, |ui| {
            let found = projects(Path::new(PROJECTS));
            if found.is_empty() {
                ui.label("Todavía no hay proyectos guardados en este dispositivo.");
            }
            egui::ScrollArea::vertical()
                .max_height((ctx.screen_rect().height() * 0.5).max(160.0))
                .show(ui, |ui| {
                    for path in found {
                        let name = name_of(&path);
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(name.trim_end_matches(".beatproj"));
                            if library.delete.as_ref() == Some(&path) {
                                let sure = egui::RichText::new("Borrar para siempre");
                                if ui.button(sure.color(COLOR_ERROR)).clicked() {
                                    let _ = fs::remove_file(&path);
                                    if state.studio.project_path.as_ref() == Some(&path) {
                                        state.studio.project_path = None;
                                    }
                                    library.delete = None;
                                }
                                if ui.button("Cancelar").clicked() {
                                    library.delete = None;
                                }
                            } else {
                                if ui.button("Abrir").clicked() {
                                    chosen = Some(path.clone());
                                }
                                if ui.button("Borrar").clicked() {
                                    library.delete = Some(path.clone());
                                }
                            }
                        });
                    }
                });
            ui.separator();
            ui.small(
                "Se guardan en este navegador. Exporta un ZIP para tener una copia o pasarlo al PC.",
            );
        });
    library.open = open && chosen.is_none();
    state.studio.library = library;
    if let Some(path) = chosen {
        open_saved(state, path);
    }
}

#[cfg(target_arch = "wasm32")]
fn open_saved(state: &mut AppState, path: PathBuf) {
    match fs::read_to_string(&path) {
        Ok(project) => {
            editor_platform::web::request_songs(&project);
            state.studio.library.opening = Some(path);
        }
        Err(error) => state.set_status(format!("No se pudo abrir: {error}"), COLOR_ERROR),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn open_saved(state: &mut AppState, path: PathBuf) {
    crate::studio::open_path(state, &path);
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_formats::package::{export_package_zip, PackageMedia};

    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("library-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn exported_zip_opens_again_with_its_media() {
        let folder = Folder::new();
        let audio = folder.0.join("song.ogg");
        std::fs::write(&audio, b"audio").unwrap();
        let document = ProjectDocument {
            title: "Prueba".into(),
            audio_file: "song.ogg".into(),
            ..Default::default()
        };
        let zip = folder.0.join("song.zip");
        let media = PackageMedia {
            source_path: audio,
            archive_name: "song.ogg".into(),
        };
        export_package_zip(&document, &[media], &zip).unwrap();

        let opened = import(&[zip], &folder.0.join("songs")).unwrap();
        let read = editor_formats::importer::load_song_folder(&opened).unwrap();
        assert_eq!(read.title, "Prueba");
        assert_eq!(std::fs::read(opened.join("song.ogg")).unwrap(), b"audio");
        assert!(import(&[opened.join("song.ogg")], &folder.0).is_err());
    }

    #[test]
    fn project_from_another_device_finds_its_media() {
        let folder = Folder::new();
        std::fs::write(folder.0.join("bass.ogg"), b"x").unwrap();
        let mut document = ProjectDocument {
            background_file: r"C:\otro\no-esta.png".into(),
            source_folder: Some(r"Q:\otro".into()),
            ..Default::default()
        };
        document.audio_stems.push(
            serde_json::from_value(serde_json::json!({
                "id": "bass", "path": r"Q:\otro\bass.ogg", "volume": 1.0,
                "muted": false, "solo": false
            }))
            .unwrap(),
        );
        relink(&mut document, &folder.0);
        assert_eq!(document.audio_stems[0].path, folder.0.join("bass.ogg"));
        assert_eq!(document.background_file, r"C:\otro\no-esta.png");
        assert_eq!(document.source_folder, Some(folder.0.clone()));
    }

    #[test]
    fn new_projects_never_replace_another() {
        let folder = Folder::new();
        let first = new_path(&folder.0, "Mi: canción/1");
        assert_eq!(name_of(&first), "Mi  canción 1.beatproj");
        std::fs::write(&first, "").unwrap();
        assert_eq!(
            name_of(&new_path(&folder.0, "Mi: canción/1")),
            "Mi  canción 1 (2).beatproj"
        );
        assert_eq!(name_of(&new_path(&folder.0, " .. ")), "Nivel.beatproj");
    }
}
