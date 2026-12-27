//! File pickers. The desktop dialog answers at once; in the browser the answer
//! arrives some frames later, so callers ask under a name and collect it with
//! [`take`] on every frame.
use std::path::{Path, PathBuf};

pub const AUDIO: &[&str] = &["mp3", "ogg", "wav", "flac", "m4a", "aac", "opus"];

#[cfg(not(target_arch = "wasm32"))]
mod system {
    use super::*;
    use std::{cell::RefCell, collections::HashMap};

    thread_local!(static PICKED: RefCell<HashMap<String, Vec<PathBuf>>> = RefCell::default());

    fn answer(id: &str, paths: Option<Vec<PathBuf>>) {
        if let Some(paths) = paths {
            PICKED.with_borrow_mut(|picked| picked.insert(id.into(), paths));
        }
    }

    fn dialog(title: &str, filter: &str, extensions: &[&str]) -> rfd::FileDialog {
        rfd::FileDialog::new()
            .set_title(title)
            .add_filter(filter, extensions)
    }

    pub fn open(id: &str, title: &str, extensions: &[&str]) {
        answer(id, dialog(title, title, extensions).pick_file().map(|path| vec![path]));
    }

    pub fn open_many(id: &str, title: &str, extensions: &[&str]) {
        answer(id, dialog(title, title, extensions).pick_files());
    }

    pub fn open_folder(id: &str, title: &str) {
        let folder = rfd::FileDialog::new().set_title(title).pick_folder();
        answer(id, folder.map(|path| vec![path]));
    }

    pub fn take_many(id: &str) -> Option<Vec<PathBuf>> {
        PICKED.with_borrow_mut(|picked| picked.remove(id))
    }

    pub fn save(title: &str, extension: &str, name: &str) -> Option<PathBuf> {
        dialog(title, title, &[extension])
            .set_file_name(name)
            .save_file()
    }

    pub fn deliver(_: &Path) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(target_arch = "wasm32")]
mod system {
    use super::*;
    use editor_platform::{fs, web};

    pub fn open(id: &str, title: &str, extensions: &[&str]) {
        web::pick_files(id, title, extensions, false);
    }

    pub fn open_many(id: &str, title: &str, extensions: &[&str]) {
        web::pick_files(id, title, extensions, true);
    }

    pub fn take_many(id: &str) -> Option<Vec<PathBuf>> {
        web::take_picked(id).filter(|paths| !paths.is_empty())
    }

    /// A new folder, because some exports write their media next to the file.
    pub fn save(_: &str, _: &str, name: &str) -> Option<PathBuf> {
        let folder = Path::new("/export");
        let _ = fs::remove_dir_all(folder);
        fs::create_dir_all(folder).ok()?;
        Some(folder.join(name))
    }

    /// Passes the export to the user, zipped when it needed several files.
    pub fn deliver(path: &Path) -> Result<(), String> {
        let folder = path.parent().unwrap_or(Path::new("/export"));
        let files: Vec<_> = fs::read_dir(folder)
            .map_err(|error| error.to_string())?
            .flatten()
            .map(|entry| entry.path())
            .collect();
        let target = if files.len() > 1 {
            let zip = path.with_extension("zip");
            editor_formats::package::zip_files(&files, &zip).map_err(|error| error.to_string())?;
            zip
        } else {
            path.to_path_buf()
        };
        let sent = web::deliver_file(&target);
        // The page keeps its own copy until the user has saved it.
        let _ = fs::remove_dir_all(folder);
        sent
    }
}

pub use system::*;

pub fn take(id: &str) -> Option<PathBuf> {
    take_many(id)?.into_iter().next()
}
