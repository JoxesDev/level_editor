//! The subset of `std::fs` the editor uses, over files kept in memory.
//!
//! Files under [`PERSISTENT_ROOTS`] are also reported to the browser, which
//! stores them so that closing the tab does not lose the song.
use crate::time::SystemTime;
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

pub const PERSISTENT_ROOTS: [&str; 3] = ["/data", "/songs", "/projects"];

#[derive(Clone)]
struct Entry {
    bytes: Arc<[u8]>,
    modified: SystemTime,
}

#[derive(Default)]
struct Disk {
    files: BTreeMap<PathBuf, Entry>,
    folders: BTreeSet<PathBuf>,
}

static DISK: Mutex<Option<Disk>> = Mutex::new(None);

struct Locked(MutexGuard<'static, Option<Disk>>);

impl std::ops::Deref for Locked {
    type Target = Disk;
    fn deref(&self) -> &Disk {
        self.0.as_ref().unwrap()
    }
}
impl std::ops::DerefMut for Locked {
    fn deref_mut(&mut self) -> &mut Disk {
        self.0.as_mut().unwrap()
    }
}

fn disk() -> Locked {
    let mut guard = DISK.lock().unwrap_or_else(|error| error.into_inner());
    guard.get_or_insert_with(Disk::default);
    Locked(guard)
}

fn missing(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!("no existe {}", path.display()),
    )
}

/// Resolves `.` and `..` so that one file never has two names.
fn normal(path: &Path) -> PathBuf {
    let mut clean = PathBuf::from("/");
    for part in path.components() {
        match part {
            Component::Normal(name) => clean.push(name),
            Component::ParentDir => {
                clean.pop();
            }
            _ => {}
        }
    }
    clean
}

fn persistent(path: &Path) -> bool {
    PERSISTENT_ROOTS.iter().any(|root| path.starts_with(root))
}

fn stored(path: &Path, bytes: &[u8]) {
    if persistent(path) {
        #[cfg(target_arch = "wasm32")]
        crate::web::store_file(path, bytes);
    }
    let _ = bytes;
}

fn forgotten(path: &Path) {
    if persistent(path) {
        #[cfg(target_arch = "wasm32")]
        crate::web::forget_file(path);
    }
}

fn put(path: &Path, bytes: Arc<[u8]>) -> io::Result<()> {
    let path = normal(path);
    let mut disk = disk();
    if disk.folders.contains(&path) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "es una carpeta",
        ));
    }
    if let Some(parent) = path.parent() {
        add_folders(&mut disk, parent);
    }
    stored(&path, &bytes);
    disk.files.insert(
        path,
        Entry {
            bytes,
            modified: SystemTime::now(),
        },
    );
    Ok(())
}

fn add_folders(disk: &mut Disk, folder: &Path) {
    for folder in folder.ancestors() {
        disk.folders.insert(folder.to_path_buf());
    }
}

/// Restores a stored file without storing it again.
pub fn mount(path: impl AsRef<Path>, bytes: Vec<u8>, modified: SystemTime) {
    let path = normal(path.as_ref());
    let mut disk = disk();
    if let Some(parent) = path.parent() {
        add_folders(&mut disk, parent);
    }
    disk.files.insert(
        path,
        Entry {
            bytes: bytes.into(),
            modified,
        },
    );
}

/// Frees a folder's memory; the browser keeps its stored copy.
pub fn unmount(folder: impl AsRef<Path>) {
    let folder = normal(folder.as_ref());
    let mut disk = disk();
    disk.files.retain(|path, _| !path.starts_with(&folder));
    disk.folders.retain(|path| !path.starts_with(&folder));
}

/// The file itself rather than a copy: songs are large.
pub fn read_shared(path: impl AsRef<Path>) -> io::Result<Arc<[u8]>> {
    let path = normal(path.as_ref());
    let disk = disk();
    disk.files
        .get(&path)
        .map(|entry| Arc::clone(&entry.bytes))
        .ok_or_else(|| missing(&path))
}

pub fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    Ok(read_shared(path)?.to_vec())
}

pub fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    String::from_utf8(read(path)?).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

pub fn write(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> io::Result<()> {
    put(path.as_ref(), contents.as_ref().into())
}

pub fn create_dir_all(path: impl AsRef<Path>) -> io::Result<()> {
    add_folders(&mut disk(), &normal(path.as_ref()));
    Ok(())
}

pub fn exists(path: impl AsRef<Path>) -> bool {
    is_file(path.as_ref()) || is_dir(path)
}

pub fn is_file(path: impl AsRef<Path>) -> bool {
    disk().files.contains_key(&normal(path.as_ref()))
}

pub fn is_dir(path: impl AsRef<Path>) -> bool {
    disk().folders.contains(&normal(path.as_ref()))
}

pub fn canonicalize(path: impl AsRef<Path>) -> io::Result<PathBuf> {
    let path = normal(path.as_ref());
    if exists(&path) {
        Ok(path)
    } else {
        Err(missing(&path))
    }
}

pub fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<u64> {
    let bytes = read_shared(from)?;
    let length = bytes.len() as u64;
    put(to.as_ref(), bytes)?;
    Ok(length)
}

pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    copy(from.as_ref(), to)?;
    remove_file(from)
}

pub fn remove_file(path: impl AsRef<Path>) -> io::Result<()> {
    let path = normal(path.as_ref());
    let removed = disk().files.remove(&path);
    forgotten(&path);
    removed.map(drop).ok_or_else(|| missing(&path))
}

pub fn remove_dir_all(path: impl AsRef<Path>) -> io::Result<()> {
    let folder = normal(path.as_ref());
    let mut disk = disk();
    if !disk.folders.contains(&folder) {
        return Err(missing(&folder));
    }
    let files: Vec<_> = disk
        .files
        .keys()
        .filter(|path| path.starts_with(&folder))
        .cloned()
        .collect();
    for path in files {
        disk.files.remove(&path);
        forgotten(&path);
    }
    disk.folders.retain(|path| !path.starts_with(&folder));
    Ok(())
}

pub struct Metadata {
    length: u64,
    modified: Option<SystemTime>,
}

#[allow(clippy::len_without_is_empty)]
impl Metadata {
    pub fn len(&self) -> u64 {
        self.length
    }
    pub fn is_file(&self) -> bool {
        self.modified.is_some()
    }
    pub fn is_dir(&self) -> bool {
        self.modified.is_none()
    }
    pub fn modified(&self) -> io::Result<SystemTime> {
        self.modified
            .ok_or_else(|| io::Error::from(io::ErrorKind::Unsupported))
    }
}

pub fn metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    let path = normal(path.as_ref());
    let disk = disk();
    if let Some(entry) = disk.files.get(&path) {
        return Ok(Metadata {
            length: entry.bytes.len() as u64,
            modified: Some(entry.modified),
        });
    }
    if disk.folders.contains(&path) {
        return Ok(Metadata {
            length: 0,
            modified: None,
        });
    }
    Err(missing(&path))
}

pub struct DirEntry(PathBuf);

impl DirEntry {
    pub fn path(&self) -> PathBuf {
        self.0.clone()
    }
    pub fn file_name(&self) -> OsString {
        self.0.file_name().unwrap_or_default().to_owned()
    }
    pub fn metadata(&self) -> io::Result<Metadata> {
        metadata(&self.0)
    }
}

pub fn read_dir(path: impl AsRef<Path>) -> io::Result<std::vec::IntoIter<io::Result<DirEntry>>> {
    let folder = normal(path.as_ref());
    let disk = disk();
    if !disk.folders.contains(&folder) {
        return Err(missing(&folder));
    }
    let inside = |path: &&PathBuf| path.parent() == Some(folder.as_path());
    let entries: Vec<_> = disk
        .files
        .keys()
        .filter(inside)
        .chain(disk.folders.iter().filter(inside))
        .map(|path| Ok(DirEntry(path.clone())))
        .collect();
    Ok(entries.into_iter())
}

enum Content {
    Reading(Arc<[u8]>),
    /// Kept apart until it is complete, then replaces the file.
    Writing(Vec<u8>),
}

pub struct File {
    path: PathBuf,
    content: Content,
    position: u64,
    unsaved: bool,
}

impl File {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        Ok(Self {
            content: Content::Reading(read_shared(path.as_ref())?),
            path: normal(path.as_ref()),
            position: 0,
            unsaved: false,
        })
    }

    pub fn create(path: impl AsRef<Path>) -> io::Result<Self> {
        OpenOptions::new().write(true).create(true).open(path)
    }

    fn content(&self) -> &[u8] {
        match &self.content {
            Content::Reading(bytes) => bytes,
            Content::Writing(bytes) => bytes,
        }
    }

    pub fn metadata(&self) -> io::Result<Metadata> {
        Ok(Metadata {
            length: self.content().len() as u64,
            modified: Some(SystemTime::now()),
        })
    }

    pub fn sync_all(&self) -> io::Result<()> {
        if self.unsaved {
            put(&self.path, self.content().into())?;
        }
        Ok(())
    }
}

impl Drop for File {
    fn drop(&mut self) {
        // A file that was renamed or removed after `sync_all` stays that way.
        if self.unsaved && !is_file(&self.path) {
            return;
        }
        let _ = self.sync_all();
    }
}

impl Read for File {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let bytes = self.content();
        let start = (self.position as usize).min(bytes.len());
        let count = buffer.len().min(bytes.len() - start);
        buffer[..count].copy_from_slice(&bytes[start..start + count]);
        self.position += count as u64;
        Ok(count)
    }
}

impl Seek for File {
    fn seek(&mut self, target: SeekFrom) -> io::Result<u64> {
        let position = match target {
            SeekFrom::Start(position) => position as i128,
            SeekFrom::Current(offset) => i128::from(self.position) + i128::from(offset),
            SeekFrom::End(offset) => self.content().len() as i128 + i128::from(offset),
        };
        self.position =
            u64::try_from(position).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.position)
    }
}

impl Write for File {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let Content::Writing(bytes) = &mut self.content else {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        };
        let start = self.position as usize;
        let end = start + data.len();
        if bytes.len() < end {
            bytes.resize(end, 0);
        }
        bytes[start..end].copy_from_slice(data);
        self.position = end as u64;
        self.unsaved = true;
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Only what the editor asks for: writing a file from scratch.
#[derive(Default)]
pub struct OpenOptions {
    create_new: bool,
}

impl OpenOptions {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn write(&mut self, _: bool) -> &mut Self {
        self
    }
    pub fn create(&mut self, _: bool) -> &mut Self {
        self
    }
    pub fn create_new(&mut self, create_new: bool) -> &mut Self {
        self.create_new = create_new;
        self
    }
    pub fn open(&self, path: impl AsRef<Path>) -> io::Result<File> {
        let path = normal(path.as_ref());
        if self.create_new && exists(&path) {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists));
        }
        put(&path, Arc::from([]))?;
        Ok(File {
            path,
            content: Content::Writing(Vec::new()),
            position: 0,
            unsaved: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_folders_and_listings_behave_like_a_disk() {
        write("/test-a/song/../song/notes.beat", b"uno").unwrap();
        assert!(is_dir("/test-a/song") && is_file("/test-a/song/notes.beat"));
        assert_eq!(read_to_string("/test-a/./song/notes.beat").unwrap(), "uno");
        create_dir_all("/test-a/song/empty").unwrap();
        let mut names: Vec<_> = read_dir("/test-a/song")
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["empty", "notes.beat"]);
        rename("/test-a/song/notes.beat", "/test-a/moved.beat").unwrap();
        assert!(!exists("/test-a/song/notes.beat"));
        assert_eq!(metadata("/test-a/moved.beat").unwrap().len(), 3);
        remove_dir_all("/test-a").unwrap();
        assert!(!exists("/test-a/moved.beat") && read_dir("/test-a").is_err());
    }

    #[test]
    fn written_files_support_seeking_back_and_survive_a_rename_before_drop() {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open("/test-b/out.tmp")
            .unwrap();
        assert!(OpenOptions::new().create_new(true).open("/test-b/out.tmp").is_err());
        file.write_all(b"....datos").unwrap();
        file.seek(SeekFrom::Start(0)).unwrap();
        file.write_all(b"cab:").unwrap();
        file.sync_all().unwrap();
        rename("/test-b/out.tmp", "/test-b/out.zip").unwrap();
        drop(file);
        assert!(!exists("/test-b/out.tmp"));
        let mut text = String::new();
        let mut file = File::open("/test-b/out.zip").unwrap();
        file.seek(SeekFrom::End(-5)).unwrap();
        file.read_to_string(&mut text).unwrap();
        assert_eq!(text, "datos");
        assert_eq!(read("/test-b/out.zip").unwrap(), b"cab:datos");
    }

    #[test]
    fn dropping_a_file_saves_what_was_written() {
        File::create("/test-c/a.txt").unwrap().write_all(b"hola").unwrap();
        assert_eq!(read("/test-c/a.txt").unwrap(), b"hola");
        assert!(read("/test-c/b.txt").is_err() && remove_file("/test-c/b.txt").is_err());
    }
}
