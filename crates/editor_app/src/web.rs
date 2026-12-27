//! Entry points called by `web/main.js` and `web/worker.js`.
use crate::{app_state::MelodyWork, score_import::ScoreWork, tempo_detect::TempoWork, work::run_json};
use crate::{studio, theme::apply_capcut_theme, LevelEditorApp};
use js_sys::Array;
use std::{cell::RefCell, path::Path};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = EditorHost, js_name = crashed)]
    fn host_crashed(message: &str);
}

thread_local!(static RUNNER: RefCell<Option<eframe::WebRunner>> = const { RefCell::new(None) });

#[wasm_bindgen]
pub async fn start_editor(canvas: web_sys::HtmlCanvasElement) -> Result<(), JsValue> {
    eframe::WebLogger::init(log::LevelFilter::Warn).ok();
    let runner = eframe::WebRunner::new();
    // eframe installs its own hook above; ours also tells the user.
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        previous(info);
        host_crashed(&info.to_string());
    }));
    runner
        .start(
            canvas,
            eframe::WebOptions::default(),
            Box::new(|cc| {
                apply_capcut_theme(&cc.egui_ctx);
                if editor_platform::web::is_touch() {
                    crate::theme::apply_touch_sizes(&cc.egui_ctx);
                }
                Ok(Box::new(LevelEditorApp::new(cc)))
            }),
        )
        .await?;
    RUNNER.set(Some(runner));
    Ok(())
}

/// The page is being hidden and may never run again.
#[wasm_bindgen]
pub fn save_session() {
    RUNNER.with_borrow(|runner| {
        let runner = runner.as_ref().filter(|runner| !runner.has_panicked());
        if let Some(mut app) = runner.and_then(|runner| runner.app_mut::<LevelEditorApp>()) {
            studio::save_on_exit(&mut app.state);
        }
    });
}

/// Runs one job in a worker and returns `[text, buffers]`.
#[wasm_bindgen]
pub fn run_job(name: &str, input: &str) -> Result<Array, JsValue> {
    use crate::work::Work;
    let text = match name {
        "stem" => {
            let (text, buffers) = editor_audio::web_stem::decode(Path::new(input))?;
            return Ok(Array::of2(&text.into(), &buffers));
        }
        TempoWork::NAME => run_json::<TempoWork>(input)?,
        ScoreWork::NAME => run_json::<ScoreWork>(input)?,
        MelodyWork::NAME => run_json::<MelodyWork>(input)?,
        _ => return Err(format!("Trabajo desconocido: {name}").into()),
    };
    Ok(Array::of2(&text.into(), &Array::new()))
}
