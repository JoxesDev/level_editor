//! Long analyses, away from the UI: on a thread, or on a worker in the
//! browser, where the request and its result travel as JSON.
use egui::Context;
use serde::{de::DeserializeOwned, Serialize};
use std::path::PathBuf;

pub trait Work: Serialize + DeserializeOwned + Send + 'static {
    const NAME: &'static str;
    type Output: Serialize + DeserializeOwned + Send + 'static;
    /// Files the work reads; a worker sees no others.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    fn files(&self) -> Vec<PathBuf>;
    fn run(self) -> Result<Self::Output, String>;
}

#[cfg(not(target_arch = "wasm32"))]
pub struct Running<W: Work>(std::sync::Mutex<std::sync::mpsc::Receiver<Result<W::Output, String>>>);

#[cfg(not(target_arch = "wasm32"))]
impl<W: Work> Running<W> {
    pub fn start(ctx: &Context, work: W) -> Result<Self, String> {
        let (sender, receiver) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name(W::NAME.into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work.run()))
                    .unwrap_or_else(|_| Err("El análisis falló de forma inesperada.".into()));
                let _ = sender.send(result);
                ctx.request_repaint();
            })
            .map_err(|error| format!("No se pudo iniciar el análisis: {error}"))?;
        Ok(Self(std::sync::Mutex::new(receiver)))
    }

    pub fn poll(&self) -> Option<Result<W::Output, String>> {
        use std::sync::mpsc::TryRecvError;
        let receiver = self.0.lock().unwrap_or_else(|error| error.into_inner());
        match receiver.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(
                "El análisis se interrumpió. Puedes volver a intentarlo.".into(),
            )),
        }
    }

    #[cfg(test)]
    pub fn wait(&self) -> Result<W::Output, String> {
        let receiver = self.0.lock().unwrap();
        receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
    }
}

#[cfg(target_arch = "wasm32")]
pub struct Running<W: Work>(
    editor_platform::web::Job,
    std::marker::PhantomData<fn() -> W>,
);

#[cfg(target_arch = "wasm32")]
impl<W: Work> Running<W> {
    pub fn start(_ctx: &Context, work: W) -> Result<Self, String> {
        let input = serde_json::to_string(&work).map_err(|error| error.to_string())?;
        let files = work.files();
        let files: Vec<_> = files.iter().map(PathBuf::as_path).collect();
        let job = editor_platform::web::Job::start(W::NAME, &input, &files)?;
        Ok(Self(job, std::marker::PhantomData))
    }

    pub fn poll(&self) -> Option<Result<W::Output, String>> {
        Some(self.0.poll()?.and_then(|result| {
            serde_json::from_str(&result.text)
                .map_err(|error| format!("El análisis devolvió datos no válidos: {error}"))
        }))
    }
}

/// Worker side of [`Running`].
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn run_json<W: Work>(input: &str) -> Result<String, String> {
    let work: W = serde_json::from_str(input).map_err(|error| error.to_string())?;
    serde_json::to_string(&work.run()?).map_err(|error| error.to_string())
}
