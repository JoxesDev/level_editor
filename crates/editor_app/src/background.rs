use crate::{app_state::AppState, theme::*};
use editor_core::{commands::Command, document::ProjectDocument};
use egui::{ColorImage, TextureHandle, TextureOptions, Ui};
use std::{path::PathBuf, time::SystemTime};

#[derive(Clone, Default)]
struct Thumbnail {
    signature: Option<(PathBuf, u64, Option<SystemTime>)>,
    texture: Option<TextureHandle>,
    error: Option<String>,
}

fn read_image(path: &std::path::Path) -> Result<ColorImage, String> {
    let extension = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if !matches!(extension.as_str(), "png" | "jpg" | "jpeg") {
        return Err("Selecciona una imagen PNG, JPG o JPEG.".into());
    }
    let image = image::ImageReader::open(path)
        .map_err(|error| format!("No se pudo abrir {}: {error}", path.display()))?
        .decode()
        .map_err(|error| format!("No se pudo leer la imagen {}: {error}", path.display()))?;
    // Only the thumbnail is uploaded to egui; Unity receives the source file.
    let rgba = image.thumbnail(480, 270).to_rgba8();
    Ok(ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        &rgba,
    ))
}

/// Return a requested path change; callers choose their own apply/cancel behavior.
pub fn render_picker(ui: &mut Ui, document: &ProjectDocument) -> Option<String> {
    // A metadata draft may coexist with the live effects panel. Keep their
    // thumbnails separate while the user reviews a different draft image.
    let cache_id = egui::Id::new(("background_thumbnail", document.id, ui.id()));
    let selection_error_id = cache_id.with("selection_error");
    let mut changed = None;
    ui.horizontal_wrapped(|ui| {
        if ui.button("Elegir imagen...").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Imagen de fondo del nivel")
                .add_filter("Imagen PNG o JPEG", &["png", "jpg", "jpeg"])
                .pick_file()
            {
                match read_image(&path) {
                    Ok(_) => {
                        ui.ctx()
                            .data_mut(|data| data.remove::<String>(selection_error_id));
                        changed = Some(path.to_string_lossy().into_owned());
                    }
                    Err(error) => ui
                        .ctx()
                        .data_mut(|data| data.insert_temp(selection_error_id, error)),
                }
            }
        }
        if ui
            .add_enabled(
                !document.background_file.is_empty(),
                egui::Button::new("Quitar imagen"),
            )
            .clicked()
        {
            changed = Some(String::new());
            ui.ctx()
                .data_mut(|data| data.remove::<String>(selection_error_id));
        }
    });
    if let Some(error) = ui
        .ctx()
        .data(|data| data.get_temp::<String>(selection_error_id))
    {
        ui.colored_label(COLOR_WARNING, error);
    }
    let Some(path) = document.background_path() else {
        ui.label(
            egui::RichText::new("Sin imagen: se usa el color del nivel.").color(COLOR_TEXT_MUTED),
        );
        return changed;
    };
    ui.label(path.file_name().unwrap_or_default().to_string_lossy())
        .on_hover_text(path.display().to_string());
    let metadata = std::fs::metadata(&path).ok();
    let signature = (
        path.clone(),
        metadata.as_ref().map_or(0, |m| m.len()),
        metadata.and_then(|m| m.modified().ok()),
    );
    let mut thumbnail = ui
        .ctx()
        .data(|data| data.get_temp::<Thumbnail>(cache_id))
        .unwrap_or_default();
    if thumbnail.signature.as_ref() != Some(&signature) {
        thumbnail.signature = Some(signature);
        thumbnail.texture = None;
        thumbnail.error = None;
        match read_image(&path) {
            Ok(image) => {
                thumbnail.texture = Some(ui.ctx().load_texture(
                    "level_background_thumbnail",
                    image,
                    TextureOptions::LINEAR,
                ))
            }
            Err(error) => thumbnail.error = Some(error),
        }
        ui.ctx()
            .data_mut(|data| data.insert_temp(cache_id, thumbnail.clone()));
    }
    if let Some(texture) = &thumbnail.texture {
        ui.add(
            egui::Image::new((texture.id(), texture.size_vec2()))
                .max_size(egui::vec2(240.0, 135.0)),
        );
    }
    if let Some(error) = &thumbnail.error {
        ui.colored_label(COLOR_WARNING, error);
        ui.label("Selecciona otra imagen o quítala para usar el color del nivel.");
    }
    changed
}

pub fn render_live_picker(ui: &mut Ui, state: &mut AppState) {
    if let Some(new) = render_picker(ui, &state.document) {
        if new != state.document.background_file {
            let old = state.document.background_file.clone();
            state
                .history
                .execute(Command::SetBackgroundFile { old, new }, &mut state.document);
            state.set_status("Fondo del nivel actualizado.", COLOR_SUCCESS);
        }
    }
}

#[derive(Clone, Default)]
struct CanvasBgTexture {
    signature: Option<(PathBuf, u64, Option<SystemTime>)>,
    texture: Option<TextureHandle>,
}

fn read_canvas_image(path: &std::path::Path) -> Result<ColorImage, String> {
    let extension = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if !matches!(extension.as_str(), "png" | "jpg" | "jpeg") {
        return Err("Selecciona una imagen PNG, JPG o JPEG.".into());
    }
    let image = image::ImageReader::open(path)
        .map_err(|error| format!("No se pudo abrir {}: {error}", path.display()))?
        .decode()
        .map_err(|error| format!("No se pudo leer la imagen {}: {error}", path.display()))?;
    let rgba = if image.width() > 1920 || image.height() > 1080 {
        image.thumbnail(1920, 1080).to_rgba8()
    } else {
        image.to_rgba8()
    };
    Ok(ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        &rgba,
    ))
}

pub fn get_or_load_background_texture(
    ctx: &egui::Context,
    document: &ProjectDocument,
) -> Option<TextureHandle> {
    let path = document.background_path()?;
    let metadata = std::fs::metadata(&path).ok()?;
    let signature = (
        path.clone(),
        metadata.len(),
        metadata.modified().ok(),
    );
    let cache_id = egui::Id::new(("level_background_canvas_texture", document.id));
    let mut cached = ctx
        .data(|data| data.get_temp::<CanvasBgTexture>(cache_id))
        .unwrap_or_default();

    if cached.signature.as_ref() != Some(&signature) {
        cached.signature = Some(signature);
        match read_canvas_image(&path) {
            Ok(img) => {
                cached.texture = Some(ctx.load_texture(
                    "canvas_level_background",
                    img,
                    TextureOptions::LINEAR,
                ));
            }
            Err(_) => {
                cached.texture = None;
            }
        }
        ctx.data_mut(|data| data.insert_temp(cache_id, cached.clone()));
    }

    cached.texture
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnail_loads_png_and_jpeg_and_reports_invalid_images() {
        let folder =
            std::env::temp_dir().join(format!("level-background-image-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let image = image::RgbImage::from_pixel(800, 400, image::Rgb([30, 120, 220]));
        for (name, format) in [
            ("fondo.PNG", image::ImageFormat::Png),
            ("fondo.jpg", image::ImageFormat::Jpeg),
            ("fondo.JPEG", image::ImageFormat::Jpeg),
        ] {
            let path = folder.join(name);
            image.save_with_format(&path, format).unwrap();
            let thumbnail = read_image(&path).unwrap();
            assert_eq!(thumbnail.size, [480, 240]);
        }
        let broken = folder.join("broken.png");
        std::fs::write(&broken, b"invalid image").unwrap();
        assert!(read_image(&broken)
            .unwrap_err()
            .contains("No se pudo leer la imagen"));
        assert!(read_image(&folder.join("missing.jpg"))
            .unwrap_err()
            .contains("No se pudo abrir"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn canvas_image_loads_and_scales_down_large_images() {
        let folder =
            std::env::temp_dir().join(format!("level-bg-canvas-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let large_image = image::RgbImage::from_pixel(2560, 1440, image::Rgb([10, 20, 30]));
        let path = folder.join("large.png");
        large_image
            .save_with_format(&path, image::ImageFormat::Png)
            .unwrap();
        let loaded = read_canvas_image(&path).unwrap();
        assert!(loaded.size[0] <= 1920);
        assert!(loaded.size[1] <= 1080);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
