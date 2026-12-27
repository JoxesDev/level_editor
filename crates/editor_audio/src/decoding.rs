//! Decodes a stem away from the UI: on a thread, or on a worker in the browser.
use crate::decoder::{StemPcm, WaveformData};
use std::path::Path;

/// The browser also returns the waveform, to avoid decoding the file twice.
pub(crate) type Decoded = Result<(StemPcm, Option<WaveformData>), String>;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct Decoding(std::sync::mpsc::Receiver<Decoded>);

#[cfg(not(target_arch = "wasm32"))]
impl Decoding {
    pub fn start(path: &Path) -> Result<Self, String> {
        let (sender, receiver) = std::sync::mpsc::channel();
        let path = path.to_path_buf();
        std::thread::spawn(move || {
            let pcm = crate::decoder::decode_stem_pcm(&path).map_err(|e| e.to_string());
            // The stem may have been replaced meanwhile; nobody is listening then.
            let _ = sender.send(pcm.map(|pcm| (pcm, None)));
        });
        Ok(Self(receiver))
    }

    pub fn poll(&self) -> Option<Decoded> {
        use std::sync::mpsc::TryRecvError;
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err("la decodificación se interrumpió".into()))
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) struct Decoding(editor_platform::web::Job);

#[cfg(target_arch = "wasm32")]
impl Decoding {
    pub fn start(path: &Path) -> Result<Self, String> {
        let name = path.to_string_lossy();
        editor_platform::web::Job::start("stem", &name, &[path]).map(Self)
    }

    pub fn poll(&self) -> Option<Decoded> {
        Some(
            self.0
                .poll()?
                .and_then(crate::web_stem::receive)
                .map(|(pcm, waveform)| (pcm, Some(waveform))),
        )
    }
}
