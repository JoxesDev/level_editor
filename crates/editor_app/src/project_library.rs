//! Local project library: one folder per project plus links to external files.
//! Media stays where the user has it; projects only store references to it.
use editor_core::document::{background_image_extension, BpmChange, ProjectDocument};
use editor_formats::project_format::{load_project_file, save_project_file};
use serde::{de::IgnoredAny, Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::SystemTime,
};
use uuid::Uuid;

const PROJECT_FILE: &str = "project.beatproj";
const INDEX_FILE: &str = "library.json";

/// What cannot be derived from the project files themselves.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Index {
    /// Project folder → name chosen by the user. It is separate from the song
    /// title, which is exported to the game and can enable song-specific content.
    names: BTreeMap<String, String>,
    /// `.beatproj` files the user keeps outside the library.
    external: Vec<PathBuf>,
    dismissed_recovery: Option<(Uuid, u64)>,
}

/// The few fields a card needs; notes, lyrics and effects are skipped.
#[derive(Deserialize)]
struct Header {
    id: Uuid,
    revision: u64,
    title: String,
    artist: String,
    theme_color: String,
    #[serde(default)]
    background_file: String,
    cover_file: Option<String>,
    bpm_changes: Vec<BpmChange>,
    tracks: Vec<TrackHeader>,
    source_folder: Option<PathBuf>,
}

#[derive(Deserialize)]
struct TrackHeader {
    notes: Vec<IgnoredAny>,
}

#[derive(Clone, Debug, Default)]
pub struct ProjectEntry {
    pub path: PathBuf,
    /// Linked file outside the library: never renamed or deleted from here.
    pub external: bool,
    pub name: String,
    pub artist: String,
    pub theme_color: String,
    pub notes: usize,
    pub bpm: f32,
    pub image: Option<PathBuf>,
    pub modified: Option<SystemTime>,
    pub error: Option<String>,
}

pub struct ProjectLibrary {
    root: PathBuf,
}

impl ProjectLibrary {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn default_root() -> PathBuf {
        if cfg!(test) {
            return std::env::temp_dir().join(format!("beat-library-{}", Uuid::new_v4()));
        }
        if let Some(path) = std::env::var_os("MUSICGAME_EDITOR_PROJECTS_PATH") {
            return path.into();
        }
        std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("XDG_DATA_HOME"))
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })
            .unwrap_or_else(std::env::temp_dir)
            .join("MusicGame2Ds")
            .join("LevelEditor")
            .join("projects")
    }

    #[cfg(test)]
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn contains(&self, path: &Path) -> bool {
        normalized(path).starts_with(normalized(&self.root))
    }

    /// Path for a project that is not in the library yet. Always a new folder,
    /// so it can never replace another project.
    pub fn new_project_path(&self) -> PathBuf {
        self.root
            .join(Uuid::new_v4().to_string())
            .join(PROJECT_FILE)
    }

    pub fn list(&self) -> Vec<ProjectEntry> {
        let index = self.index();
        let mut entries: Vec<_> = self
            .project_paths()
            .into_iter()
            .map(|path| {
                let mut entry = read_entry(&path);
                if let Some(name) = index.names.get(&folder_key(&path)) {
                    entry.name = name.clone();
                }
                entry
            })
            .collect();
        entries.extend(index.external.iter().map(|path| ProjectEntry {
            external: true,
            ..read_entry(path)
        }));
        entries.sort_by(|a, b| b.modified.cmp(&a.modified));
        entries
    }

    pub fn rename(&self, path: &Path, name: &str) -> Result<(), String> {
        self.require_internal(path)?;
        self.update(|index| {
            index.names.insert(folder_key(path), name.trim().to_owned());
        })
    }

    /// Copy any listed project into the library as an independent project.
    pub fn duplicate(&self, path: &Path, name: &str) -> Result<PathBuf, String> {
        let mut document = load_project_file(path).map_err(|error| error.to_string())?;
        document.id = Uuid::new_v4();
        let copy = self.new_project_path();
        write_atomic(&document, &copy)?;
        self.rename(&copy, name)?;
        Ok(copy)
    }

    pub fn delete(&self, path: &Path) -> Result<(), String> {
        self.require_internal(path)?;
        std::fs::remove_file(path).map_err(|error| error.to_string())?;
        // Only an empty folder is removed: anything else in it is the user's.
        if let Some(folder) = path.parent() {
            let _ = std::fs::remove_dir(folder);
        }
        self.update(|index| {
            index.names.remove(&folder_key(path));
        })
    }

    pub fn link_external(&self, path: &Path) -> Result<(), String> {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        if self.contains(&path) || self.is_linked(&path) {
            return Ok(());
        }
        self.update(|index| index.external.push(path))
    }

    pub fn unlink_external(&self, path: &Path) -> Result<(), String> {
        self.update(|index| index.external.retain(|linked| linked != path))
    }

    fn is_linked(&self, path: &Path) -> bool {
        let path = normalized(path);
        self.index()
            .external
            .iter()
            .any(|linked| normalized(linked) == path)
    }

    /// Whether a recovery copy holds nothing beyond what is saved or dismissed.
    pub fn recovery_is_redundant(&self, recovery: &Path) -> bool {
        // An unreadable recovery is still offered so its error can be shown.
        let Ok(copy) = read_header(recovery) else {
            return false;
        };
        let index = self.index();
        index.dismissed_recovery == Some((copy.id, copy.revision))
            || self
                .project_paths()
                .iter()
                .chain(&index.external)
                .filter_map(|path| read_header(path).ok())
                .any(|saved| saved.id == copy.id && saved.revision >= copy.revision)
    }

    pub fn dismiss_recovery(&self, recovery: &Path) -> Result<(), String> {
        let Ok(copy) = read_header(recovery) else {
            return Ok(());
        };
        self.update(|index| index.dismissed_recovery = Some((copy.id, copy.revision)))
    }

    fn project_paths(&self) -> Vec<PathBuf> {
        std::fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|folder| folder.path().join(PROJECT_FILE))
            .filter(|path| path.is_file())
            .collect()
    }

    fn require_internal(&self, path: &Path) -> Result<(), String> {
        if self.contains(path) {
            Ok(())
        } else {
            Err("El archivo está fuera de la biblioteca de proyectos.".into())
        }
    }

    fn index(&self) -> Index {
        std::fs::read(self.root.join(INDEX_FILE))
            .ok()
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default()
    }

    // The index is re-read for every change so two editors do not undo each other.
    fn update(&self, change: impl FnOnce(&mut Index)) -> Result<(), String> {
        let mut index = self.index();
        change(&mut index);
        let json = serde_json::to_vec_pretty(&index).map_err(|error| error.to_string())?;
        std::fs::create_dir_all(&self.root).map_err(|error| error.to_string())?;
        let temporary = self.root.join("library.json.tmp");
        std::fs::write(&temporary, json).map_err(|error| error.to_string())?;
        std::fs::rename(temporary, self.root.join(INDEX_FILE)).map_err(|error| error.to_string())
    }
}

/// Write a complete temporary JSON before replacing the previous version.
pub fn write_atomic(document: &ProjectDocument, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let temporary = path.with_extension("beatproj.tmp");
    save_project_file(document, &temporary).map_err(|error| error.to_string())?;
    std::fs::rename(&temporary, path).map_err(|error| error.to_string())
}

fn normalized(path: &Path) -> PathBuf {
    path.canonicalize()
        .or_else(|_| std::path::absolute(path))
        .unwrap_or_else(|_| path.to_path_buf())
}

fn folder_key(path: &Path) -> String {
    path.parent()
        .and_then(Path::file_name)
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn read_header(path: &Path) -> Result<Header, String> {
    let json = std::fs::read(path).map_err(|error| error.to_string())?;
    serde_json::from_slice(&json).map_err(|error| error.to_string())
}

fn read_entry(path: &Path) -> ProjectEntry {
    let modified = std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok();
    match read_header(path) {
        Ok(header) => {
            let folder = header
                .source_folder
                .clone()
                .or_else(|| path.parent().map(Path::to_path_buf))
                .unwrap_or_default();
            let image = [Some(&header.background_file), header.cover_file.as_ref()]
                .into_iter()
                .flatten()
                .filter(|file| !file.trim().is_empty())
                .map(|file| folder.join(file))
                .find(|file| background_image_extension(file).is_some() && file.is_file());
            ProjectEntry {
                path: path.to_path_buf(),
                external: false,
                name: header.title,
                artist: header.artist,
                theme_color: header.theme_color,
                notes: header.tracks.iter().map(|track| track.notes.len()).sum(),
                bpm: header.bpm_changes.first().map_or(120.0, |change| change.bpm),
                image,
                modified,
                error: None,
            }
        }
        Err(error) => ProjectEntry {
            path: path.to_path_buf(),
            name: path
                .file_stem()
                .filter(|name| *name != "project")
                .map_or("Proyecto dañado".into(), |name| {
                    name.to_string_lossy().into_owned()
                }),
            modified,
            error: Some(if path.is_file() {
                format!("No se puede leer: {error}")
            } else {
                "Archivo no encontrado".into()
            }),
            ..Default::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::document::Note;

    fn project(title: &str) -> ProjectDocument {
        ProjectDocument {
            title: title.into(),
            ..Default::default()
        }
    }

    #[test]
    fn projects_are_listed_renamed_duplicated_and_deleted_independently() {
        let library = ProjectLibrary::new(ProjectLibrary::default_root());
        assert!(library.list().is_empty());
        let mut document = project("Megalovania");
        document.tracks[0].notes.push(Note::new_tap(0, 1));
        let path = library.new_project_path();
        write_atomic(&document, &path).unwrap();
        library.rename(&path, "  Versión difícil ").unwrap();

        let copy = library.duplicate(&path, "Versión difícil (copia)").unwrap();
        let entries = library.list();
        assert_eq!(entries.len(), 2);
        let original = entries.iter().find(|entry| entry.path == path).unwrap();
        assert_eq!((original.name.as_str(), original.notes), ("Versión difícil", 1));
        // The song title is exported to the game, so names never change it.
        let duplicated = load_project_file(&copy).unwrap();
        assert_eq!(duplicated.title, "Megalovania");
        assert_ne!(duplicated.id, document.id);

        library.delete(&path).unwrap();
        assert!(!path.parent().unwrap().exists());
        let entries = library.list();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "Versión difícil (copia)");
        std::fs::remove_dir_all(library.root()).unwrap();
    }

    #[test]
    fn external_files_are_linked_once_and_never_deleted() {
        let library = ProjectLibrary::new(ProjectLibrary::default_root());
        let folder = std::env::temp_dir().join(format!("beat-external-{}", Uuid::new_v4()));
        let file = folder.join("mi nivel.beatproj");
        write_atomic(&project("Externo"), &file).unwrap();
        library.link_external(&file).unwrap();
        library.link_external(&file).unwrap();
        let entries = library.list();
        assert_eq!(entries.len(), 1);
        assert!(entries[0].external);
        assert!(library.delete(&file).is_err());
        assert!(library.rename(&file, "x").is_err());

        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(
            library.list()[0].error.as_deref(),
            Some("Archivo no encontrado")
        );
        library.unlink_external(&entries[0].path).unwrap();
        assert!(library.list().is_empty());
        std::fs::remove_dir_all(library.root()).unwrap();
    }

    #[test]
    fn a_damaged_project_is_reported_without_hiding_the_others() {
        let library = ProjectLibrary::new(ProjectLibrary::default_root());
        write_atomic(&project("Bueno"), &library.new_project_path()).unwrap();
        let broken = library.new_project_path();
        std::fs::create_dir_all(broken.parent().unwrap()).unwrap();
        std::fs::write(&broken, "{").unwrap();
        let entries = library.list();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries.iter().filter(|e| e.error.is_some()).count(), 1);
        std::fs::remove_dir_all(library.root()).unwrap();
    }

    #[test]
    fn recovery_is_only_offered_when_it_has_unsaved_work() {
        let library = ProjectLibrary::new(ProjectLibrary::default_root());
        let recovery = library.root().join("recovery.beatproj");
        let mut document = project("Nivel");
        write_atomic(&document, &library.new_project_path()).unwrap();
        write_atomic(&document, &recovery).unwrap();
        assert!(library.recovery_is_redundant(&recovery));
        document.increment_revision();
        write_atomic(&document, &recovery).unwrap();
        assert!(!library.recovery_is_redundant(&recovery));
        library.dismiss_recovery(&recovery).unwrap();
        assert!(library.recovery_is_redundant(&recovery));
        document.increment_revision();
        write_atomic(&document, &recovery).unwrap();
        assert!(!library.recovery_is_redundant(&recovery));
        std::fs::remove_dir_all(library.root()).unwrap();
    }
}
