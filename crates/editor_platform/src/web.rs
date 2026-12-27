//! Bridge to `web/host.js`, which owns everything only the page can do.
use crate::{
    fs,
    time::{Duration, UNIX_EPOCH},
};
use js_sys::{Array, Reflect, Uint8Array};
use std::path::{Path, PathBuf};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = EditorHost, js_name = storeFile)]
    fn host_store(path: &str, bytes: Uint8Array);
    #[wasm_bindgen(js_namespace = EditorHost, js_name = forgetFile)]
    fn host_forget(path: &str);
    #[wasm_bindgen(js_namespace = EditorHost, js_name = startJob)]
    fn host_start_job(name: &str, input: &str, files: Array) -> u32;
    #[wasm_bindgen(js_namespace = EditorHost, js_name = startUpload)]
    fn host_start_upload(url: &str, headers: &str, body: Uint8Array) -> u32;
    #[wasm_bindgen(js_namespace = EditorHost, js_name = takeResult)]
    fn host_take(id: u32) -> JsValue;
    #[wasm_bindgen(js_namespace = EditorHost, js_name = cancel)]
    fn host_cancel(id: u32);
    #[wasm_bindgen(js_namespace = EditorHost, js_name = pickFiles)]
    fn host_pick(id: &str, title: &str, extensions: &str, multiple: bool);
    #[wasm_bindgen(js_namespace = EditorHost, js_name = takePicked)]
    fn host_take_picked(id: &str) -> JsValue;
    #[wasm_bindgen(js_namespace = EditorHost, js_name = deliverFile)]
    fn host_deliver(name: &str, bytes: Uint8Array);
    #[wasm_bindgen(js_namespace = EditorHost, js_name = requestSongs)]
    fn host_request_songs(project: &str);
    #[wasm_bindgen(js_namespace = EditorHost, js_name = takeSongs)]
    fn host_take_songs() -> JsValue;
    #[wasm_bindgen(js_namespace = EditorHost, js_name = isTouch)]
    fn host_is_touch() -> bool;
    #[wasm_bindgen(js_namespace = EditorHost, js_name = checkUpdates)]
    fn host_check_updates();
    #[wasm_bindgen(js_namespace = EditorHost, js_name = storageError)]
    fn host_storage_error() -> Option<String>;
}

pub(crate) fn store_file(path: &Path, bytes: &[u8]) {
    host_store(&path.to_string_lossy(), Uint8Array::from(bytes));
}

pub(crate) fn forget_file(path: &Path) {
    host_forget(&path.to_string_lossy());
}

/// Set when the browser refused to keep a file, for example with no space left.
pub fn take_storage_error() -> Option<String> {
    host_storage_error()
}

/// Asks the page to look for a new version; the page shows the answer.
pub fn check_updates() {
    host_check_updates();
}

pub fn is_touch() -> bool {
    host_is_touch()
}

/// Called by the page with the files it stored in earlier visits, and by the
/// worker with the files its job needs.
#[wasm_bindgen]
pub fn mount_file(path: &str, bytes: Vec<u8>, modified_ms: f64) {
    let modified = UNIX_EPOCH + Duration::from_millis(modified_ms.max(0.0) as u64);
    fs::mount(path, bytes, modified);
}

/// Work running outside the UI thread. Dropping it cancels the work.
pub struct Job(u32);

pub struct JobResult {
    pub text: String,
    pub buffers: Vec<JsValue>,
}

impl Job {
    pub fn start(name: &str, input: &str, files: &[&Path]) -> Result<Self, String> {
        let list = Array::new();
        for path in files {
            let bytes = fs::read_shared(path).map_err(|error| error.to_string())?;
            let path = JsValue::from_str(&path.to_string_lossy());
            list.push(&Array::of2(&path, &Uint8Array::from(&bytes[..])));
        }
        Ok(Self(host_start_job(name, input, list)))
    }

    /// Sends a file through the page's own origin.
    pub fn upload(url: &str, headers_json: &str, body: &Path) -> Result<Self, String> {
        let bytes = fs::read_shared(body).map_err(|error| error.to_string())?;
        Ok(Self(host_start_upload(
            url,
            headers_json,
            Uint8Array::from(&bytes[..]),
        )))
    }

    pub fn poll(&self) -> Option<Result<JobResult, String>> {
        let result = host_take(self.0);
        if result.is_null() || result.is_undefined() {
            return None;
        }
        let text = |key: &str| {
            Reflect::get(&result, &key.into())
                .ok()
                .and_then(|value| value.as_string())
        };
        if let Some(error) = text("error") {
            return Some(Err(error));
        }
        let buffers = Reflect::get(&result, &"buffers".into())
            .map(|list| Array::from(&list).iter().collect())
            .unwrap_or_default();
        Some(Ok(JobResult {
            text: text("text").unwrap_or_default(),
            buffers,
        }))
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        host_cancel(self.0);
    }
}

pub fn pick_files(id: &str, title: &str, extensions: &[&str], multiple: bool) {
    host_pick(id, title, &extensions.join(","), multiple);
}

/// Files chosen for `id`, already copied into a new song folder.
pub fn take_picked(id: &str) -> Option<Vec<PathBuf>> {
    let picked = host_take_picked(id);
    if picked.is_null() || picked.is_undefined() {
        return None;
    }
    let mut paths = Vec::new();
    for item in Array::from(&picked).iter() {
        let item = Array::from(&item);
        let Some(path) = item.get(0).as_string() else {
            continue;
        };
        let bytes = Uint8Array::new(&item.get(1)).to_vec();
        if fs::write(&path, bytes).is_ok() {
            paths.push(PathBuf::from(path));
        }
    }
    Some(paths)
}

/// Starts loading the stored media named in a project's text.
pub fn request_songs(project: &str) {
    host_request_songs(project);
}

/// True once that media can be opened.
pub fn songs_ready() -> bool {
    let songs = host_take_songs();
    if songs.is_null() || songs.is_undefined() {
        return false;
    }
    for file in Array::from(&songs).iter() {
        let file = Array::from(&file);
        if let Some(path) = file.get(0).as_string() {
            let bytes = Uint8Array::new(&file.get(1)).to_vec();
            mount_file(&path, bytes, file.get(2).as_f64().unwrap_or(0.0));
        }
    }
    true
}

/// Hands a finished file to the user: share sheet on iOS, download elsewhere.
pub fn deliver_file(path: &Path) -> Result<(), String> {
    let bytes = fs::read_shared(path).map_err(|error| error.to_string())?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    host_deliver(&name, Uint8Array::from(&bytes[..]));
    Ok(())
}
