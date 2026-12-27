use crate::{app_state::AppState, theme::*};
use ab_glyph::{Font, ScaleFont};
use editor_core::{commands::Command, document::ProjectDocument, fonts::validate_font_file};
use egui::{Color32, ColorImage, TextureHandle, TextureOptions, Ui};
use editor_platform::{fs, time::SystemTime};
use std::path::PathBuf;

#[derive(Clone)]
struct FontInfo {
    signature: (PathBuf, u64, Option<SystemTime>),
    name: Result<String, String>,
    sample: Option<TextureHandle>,
}

fn font_sample(path: &std::path::Path) -> Result<ColorImage, String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    let font = ab_glyph::FontRef::try_from_slice(&bytes).map_err(|error| error.to_string())?;
    let scale = ab_glyph::PxScale::from(28.0);
    let scaled = font.as_scaled(scale);
    let mut position = ab_glyph::point(4.0, scaled.ascent() + 5.0);
    let mut previous = None;
    let mut sample = ColorImage::new([420, 52], Color32::TRANSPARENT);
    for character in "Aa Bb Ññ 0123456789".chars() {
        let id = scaled.glyph_id(character);
        if let Some(previous) = previous {
            position.x += scaled.kern(previous, id);
        }
        if let Some(outline) = font.outline_glyph(id.with_scale_and_position(scale, position)) {
            let bounds = outline.px_bounds();
            outline.draw(|x, y, coverage| {
                let x = bounds.min.x as i32 + x as i32;
                let y = bounds.min.y as i32 + y as i32;
                if x >= 0 && y >= 0 && x < 420 && y < 52 {
                    sample.pixels[y as usize * 420 + x as usize] = Color32::from_rgba_unmultiplied(
                        235,
                        240,
                        245,
                        (coverage * 255.0).round() as u8,
                    );
                }
            });
        }
        position.x += scaled.h_advance(id);
        previous = Some(id);
        if position.x >= 416.0 {
            break;
        }
    }
    Ok(sample)
}

pub fn render_picker(ui: &mut Ui, document: &ProjectDocument) -> Option<String> {
    let cache_id = egui::Id::new(("level_font_info", document.id, ui.id()));
    let picker = format!("font-{}", cache_id.value());
    let error_id = cache_id.with("selection_error");
    let mut changed = None;
    ui.horizontal_wrapped(|ui| {
        if ui.button("Elegir fuente...").clicked() {
            crate::file_dialog::open(
                &picker,
                "Fuente para letras y HUD del nivel",
                &["ttf", "otf"],
            );
        }
        if let Some(path) = crate::file_dialog::take(&picker) {
            match validate_font_file(&path) {
                Ok(_) => {
                    changed = Some(path.to_string_lossy().into_owned());
                    ui.ctx().data_mut(|data| data.remove::<String>(error_id));
                }
                Err(error) => ui.ctx().data_mut(|data| data.insert_temp(error_id, error)),
            }
        }
        if ui
            .add_enabled(
                !document.font_file.is_empty(),
                egui::Button::new("Quitar fuente"),
            )
            .clicked()
        {
            changed = Some(String::new());
            ui.ctx().data_mut(|data| data.remove::<String>(error_id));
        }
    });
    if let Some(error) = ui.ctx().data(|data| data.get_temp::<String>(error_id)) {
        ui.colored_label(COLOR_WARNING, error);
    }
    let Some(path) = document.font_path() else {
        ui.label(
            egui::RichText::new("Sin fuente personalizada: se usa la fuente del juego.")
                .color(COLOR_TEXT_MUTED),
        );
        return changed;
    };
    let metadata = fs::metadata(&path).ok();
    let signature = (
        path.clone(),
        metadata.as_ref().map_or(0, |m| m.len()),
        metadata.and_then(|m| m.modified().ok()),
    );
    let mut info = ui.ctx().data(|data| data.get_temp::<FontInfo>(cache_id));
    if info.as_ref().map(|info| &info.signature) != Some(&signature) {
        let name = validate_font_file(&path);
        let sample = if name.is_ok() {
            font_sample(&path).ok().map(|image| {
                ui.ctx()
                    .load_texture("level_font_sample", image, TextureOptions::LINEAR)
            })
        } else {
            None
        };
        info = Some(FontInfo {
            signature,
            name,
            sample,
        });
        ui.ctx()
            .data_mut(|data| data.insert_temp(cache_id, info.clone().unwrap()));
    }
    ui.label(path.file_name().unwrap_or_default().to_string_lossy())
        .on_hover_text(path.display().to_string());
    let info = info.unwrap();
    match &info.name {
        Ok(name) => {
            ui.label(format!("Fuente: {name}"));
            if let Some(sample) = &info.sample {
                ui.add(
                    egui::Image::new((sample.id(), sample.size_vec2()))
                        .max_size(egui::vec2(ui.available_width().min(420.0), 52.0)),
                );
            }
            ui.label(
                egui::RichText::new("La vista Unity muestra las letras y el HUD con esta fuente.")
                    .color(COLOR_TEXT_MUTED),
            );
        }
        Err(error) => {
            ui.colored_label(COLOR_WARNING, error);
            ui.label("Elige otra fuente o quítala para recuperar la fuente del juego.");
        }
    }
    changed
}

pub fn render_live_picker(ui: &mut Ui, state: &mut AppState) {
    if let Some(new) = render_picker(ui, &state.document) {
        if new != state.document.font_file {
            crate::tabs::tab_ui::finish_pending_edit(state);
            let old = state.document.font_file.clone();
            state
                .history
                .execute(Command::SetFontFile { old, new }, &mut state.document);
            state.set_status("Fuente de letras y HUD actualizada.", COLOR_SUCCESS);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_sample_renders_real_truetype_and_cff_outlines() {
        for path in [
            r"C:\Windows\Fonts\arial.ttf",
            r"C:\Windows\Fonts\ROGFonts-Regular_0.otf",
        ] {
            let path = std::path::Path::new(path);
            if path.is_file() {
                let sample = font_sample(path).unwrap();
                assert!(sample.pixels.iter().any(|pixel| pixel.a() > 0));
            }
        }
    }
}
