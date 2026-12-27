use crate::{app_state::AppState, theme::*};
use editor_core::{
    commands::Command,
    document::{background_image_extension, ProjectDocument, BACKGROUND_IMAGE_EXTENSIONS},
};
use egui::{ColorImage, TextureHandle, TextureOptions, Ui};
use editor_platform::{
    fs::{self, File},
    time::SystemTime,
};
use image::{AnimationDecoder, ImageDecoder, RgbaImage};
use std::{
    io::BufReader,
    path::{Path, PathBuf},
    sync::Arc,
};

const MAX_GIF_CANVAS_PIXELS: u64 = 4096 * 4096;
const GIF_CACHE_PIXELS: u64 = 16 * 1024 * 1024;

#[derive(Clone, Default)]
struct Thumbnail {
    signature: Option<(PathBuf, u64, Option<SystemTime>)>,
    texture: Option<TextureHandle>,
    error: Option<String>,
}

fn read_background_source(path: &Path) -> Result<image::DynamicImage, String> {
    let extension = background_image_extension(path)
        .ok_or_else(|| "Selecciona una imagen PNG, JPG, JPEG o GIF.".to_owned())?;
    if extension == "gif" {
        // Check the logical screen before image allocates the GIF canvas.
        let decoder = open_gif(path)?;
        let (width, height) = decoder.dimensions();
        let mut rgba = RgbaImage::new(width, height);
        decoder
            .read_image(rgba.as_mut())
            .map_err(|error| format!("No se pudo leer la imagen {}: {error}", path.display()))?;
        return Ok(image::DynamicImage::ImageRgba8(rgba));
    }
    image::ImageReader::open(path)
        .map_err(|error| format!("No se pudo abrir {}: {error}", path.display()))?
        .decode()
        .map_err(|error| format!("No se pudo leer la imagen {}: {error}", path.display()))
}

fn read_image(path: &Path) -> Result<ColorImage, String> {
    let image = read_background_source(path)?;
    // Only the thumbnail is uploaded to egui; Unity receives the source file.
    let rgba = image.thumbnail(480, 270).to_rgba8();
    Ok(egui_image(&rgba))
}

/// Return a requested path change; callers choose their own apply/cancel behavior.
pub fn render_picker(ui: &mut Ui, document: &ProjectDocument) -> Option<String> {
    // A metadata draft may coexist with the live effects panel. Keep their
    // thumbnails separate while the user reviews a different draft image.
    let cache_id = egui::Id::new(("background_thumbnail", document.id, ui.id()));
    let picker = format!("background-{}", cache_id.value());
    let selection_error_id = cache_id.with("selection_error");
    let mut changed = None;
    ui.horizontal_wrapped(|ui| {
        if ui.button("Elegir imagen...").clicked() {
            crate::file_dialog::open(
                &picker,
                "Imagen de fondo del nivel",
                &BACKGROUND_IMAGE_EXTENSIONS,
            );
        }
        if let Some(path) = crate::file_dialog::take(&picker) {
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
    let metadata = fs::metadata(&path).ok();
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
    animation: Option<Arc<Vec<GifFrame>>>,
    current_frame: Option<usize>,
}

fn read_canvas_image(path: &Path) -> Result<ColorImage, String> {
    let image = read_background_source(path)?;
    let rgba = if image.width() > 1920 || image.height() > 1080 {
        image.thumbnail(1920, 1080).to_rgba8()
    } else {
        image.to_rgba8()
    };
    Ok(egui_image(&rgba))
}

fn egui_image(rgba: &RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba)
}

fn open_gif(path: &Path) -> Result<image::codecs::gif::GifDecoder<BufReader<File>>, String> {
    let file = File::open(path)
        .map_err(|error| format!("No se pudo abrir {}: {error}", path.display()))?;
    let mut decoder = image::codecs::gif::GifDecoder::new(BufReader::new(file))
        .map_err(|error| format!("No se pudo leer la imagen {}: {error}", path.display()))?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_GIF_CANVAS_PIXELS {
        return Err("El lienzo del GIF es demasiado grande o no tiene dimensiones válidas.".into());
    }
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_GIF_CANVAS_PIXELS * 4 * 3);
    decoder
        .set_limits(limits)
        .map_err(|error| format!("No se pudo leer la imagen {}: {error}", path.display()))?;
    Ok(decoder)
}

struct GifFrame {
    end_ms: f64,
    image: RgbaImage,
}

fn read_gif_frames(path: &Path) -> Result<Vec<GifFrame>, String> {
    let decoder = open_gif(path)?;
    let (source_width, source_height) = decoder.dimensions();
    let scale = (1280.0 / f64::from(source_width))
        .min(720.0 / f64::from(source_height))
        .min(1.0);
    let mut width = ((f64::from(source_width) * scale) as u32).max(1);
    let mut height = ((f64::from(source_height) * scale) as u32).max(1);
    let mut end_ms = 0.0;
    let mut frames = Vec::<GifFrame>::new();
    for frame in decoder.into_frames() {
        let frame = frame
            .map_err(|error| format!("No se pudo leer la imagen {}: {error}", path.display()))?;
        let frame_count = frames.len() as u64 + 1;
        // Long clips still fit in memory. Only the Notes canvas uses these
        // resized frames; the Unity player uses the original file.
        if frame_count * u64::from(width) * u64::from(height) > GIF_CACHE_PIXELS {
            while frame_count * u64::from(width) * u64::from(height) > GIF_CACHE_PIXELS
                && (width > 1 || height > 1)
            {
                width = (width / 2).max(1);
                height = (height / 2).max(1);
            }
            for previous in &mut frames {
                previous.image = image::imageops::thumbnail(&previous.image, width, height);
            }
        }
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let delay_ms = f64::from(numerator) / f64::from(denominator.max(1));
        end_ms += if delay_ms < 20.0 { 100.0 } else { delay_ms };
        let mut image = frame.into_buffer();
        if image.dimensions() != (width, height) {
            image = image::imageops::thumbnail(&image, width, height);
        }
        frames.push(GifFrame { end_ms, image });
    }
    Ok(frames)
}

fn gif_frame_at(frames: &[GifFrame], seconds: f32) -> Option<usize> {
    let end = frames.last()?.end_ms;
    if !end.is_finite() || end <= 0.0 {
        return (!frames.is_empty()).then_some(0);
    }
    let milliseconds = (f64::from(seconds.max(0.0)) * 1000.0) % end;
    let idx = frames.partition_point(|frame| frame.end_ms <= milliseconds);
    Some(idx.min(frames.len().saturating_sub(1)))
}

pub fn get_or_load_background_texture(
    ctx: &egui::Context,
    document: &ProjectDocument,
    playhead_seconds: f32,
) -> Option<TextureHandle> {
    let path = document.background_path()?;
    let metadata = fs::metadata(&path).ok()?;
    let signature = (path.clone(), metadata.len(), metadata.modified().ok());
    let cache_id = egui::Id::new(("level_background_canvas_texture", document.id));
    let mut cached = ctx
        .data(|data| data.get_temp::<CanvasBgTexture>(cache_id))
        .unwrap_or_default();

    let changed = cached.signature.as_ref() != Some(&signature);
    if changed {
        cached = CanvasBgTexture {
            signature: Some(signature),
            ..Default::default()
        };
        if background_image_extension(&path) == Some("gif") {
            cached.animation = read_gif_frames(&path).ok().map(Arc::new);
        } else if let Ok(img) = read_canvas_image(&path) {
            cached.texture =
                Some(ctx.load_texture("canvas_level_background", img, TextureOptions::LINEAR));
        }
    }
    let index = cached
        .animation
        .as_ref()
        .and_then(|frames| gif_frame_at(frames, playhead_seconds));
    let frame_changed = cached.current_frame != index;
    if frame_changed {
        if let (Some(frames), Some(index)) = (&cached.animation, index) {
            let image = egui_image(&frames[index].image);
            if let Some(texture) = &mut cached.texture {
                texture.set(image, TextureOptions::LINEAR);
            } else {
                cached.texture = Some(ctx.load_texture(
                    "canvas_level_background",
                    image,
                    TextureOptions::LINEAR,
                ));
            }
        }
        cached.current_frame = index;
    }
    if changed || frame_changed {
        ctx.data_mut(|data| data.insert_temp(cache_id, cached.clone()));
    }

    cached.texture
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gif_background_renders_and_loops_when_the_playhead_moves() {
        let path = std::env::temp_dir().join(format!("level-bg-{}.GIF", uuid::Uuid::new_v4()));
        let mut encoder = image::codecs::gif::GifEncoder::new(File::create(&path).unwrap());
        for (rgb, delay) in [([255, 0, 0, 255], 120), ([0, 0, 255, 255], 250)] {
            encoder
                .encode_frame(image::Frame::from_parts(
                    RgbaImage::from_pixel(3, 2, image::Rgba(rgb)),
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(delay, 1),
                ))
                .unwrap();
        }
        drop(encoder);
        let animation = read_gif_frames(&path).unwrap();
        assert_eq!(read_image(&path).unwrap().pixels[0], egui::Color32::RED);
        assert_eq!(animation.len(), 2);
        assert_eq!(animation[0].image.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(animation[1].image.get_pixel(0, 0).0, [0, 0, 255, 255]);
        assert_eq!(gif_frame_at(&animation, -1.0), Some(0));
        assert_eq!(gif_frame_at(&animation, 0.11), Some(0));
        assert_eq!(gif_frame_at(&animation, 0.13), Some(1));
        assert_eq!(gif_frame_at(&animation, 0.38), Some(0));

        let ctx = egui::Context::default();
        let document = ProjectDocument {
            background_file: path.to_string_lossy().into_owned(),
            ..Default::default()
        };
        for (time, expected) in [
            (0.0, egui::Color32::RED),
            (0.2, egui::Color32::BLUE),
            (0.01, egui::Color32::RED),
        ] {
            let mut texture_id = None;
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                texture_id = Some(
                    get_or_load_background_texture(ctx, &document, time)
                        .unwrap()
                        .id(),
                );
            });
            let (_, change) = output
                .textures_delta
                .set
                .iter()
                .find(|(id, _)| Some(*id) == texture_id)
                .unwrap();
            let egui::ImageData::Color(image) = &change.image else {
                panic!("the GIF background should upload color pixels");
            };
            assert_eq!(image.pixels[0], expected);
        }
        std::fs::remove_file(path).unwrap();
    }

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
        let folder = std::env::temp_dir().join(format!("level-bg-canvas-{}", uuid::Uuid::new_v4()));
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
