use std::path::Path;

/// Validate a scalable OpenType/TrueType face using the actual font tables.
/// Returns its display name, or the filename when no Unicode name is present.
pub fn validate_font_file(path: &Path) -> Result<String, String> {
    let extension = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if !matches!(extension.as_str(), "ttf" | "otf") {
        return Err("La fuente del nivel debe ser un archivo TTF u OTF.".into());
    }
    let bytes = editor_platform::fs::read(path)
        .map_err(|error| format!("No se pudo abrir la fuente {}: {error}", path.display()))?;
    let face = ttf_parser::Face::parse(&bytes, 0)
        .map_err(|error| format!("Fuente inválida o dañada ({}): {error:?}", path.display()))?;
    if face.number_of_glyphs() == 0 || face.tables().cmap.is_none() || face.tables().hmtx.is_none()
    {
        return Err(format!(
            "La fuente no contiene las tablas de texto necesarias: {}",
            path.display()
        ));
    }
    if face.tables().glyf.is_none() && face.tables().cff.is_none() && face.tables().cff2.is_none() {
        return Err(format!(
            "La fuente no contiene contornos escalables compatibles: {}",
            path.display()
        ));
    }
    // Reading an outline catches truncated/corrupt glyph data that can pass the
    // header and table-directory checks. Some valid faces start with spaces.
    let has_outline = (0..face.number_of_glyphs()).any(|glyph| {
        face.outline_glyph(ttf_parser::GlyphId(glyph), &mut OutlineProbe)
            .is_some()
    });
    if !has_outline {
        return Err(format!(
            "La fuente no contiene glifos escalables legibles: {}",
            path.display()
        ));
    }
    for name_id in [
        ttf_parser::name_id::FULL_NAME,
        ttf_parser::name_id::TYPOGRAPHIC_FAMILY,
        ttf_parser::name_id::FAMILY,
    ] {
        if let Some(name) = face
            .names()
            .into_iter()
            .filter(|name| name.name_id == name_id)
            .filter_map(|name| name.to_string())
            .find(|name| !name.trim().is_empty())
        {
            return Ok(name);
        }
    }
    Ok(path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned())
}

struct OutlineProbe;

impl ttf_parser::OutlineBuilder for OutlineProbe {
    fn move_to(&mut self, _: f32, _: f32) {}
    fn line_to(&mut self, _: f32, _: f32) {}
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
    fn close(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_real_scalable_fonts_and_rejects_corrupt_or_missing_files() {
        let folder = std::env::temp_dir().join(format!("level-font-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        for extension in ["ttf", "OTF"] {
            let path = folder.join(format!("fuente pequeña.{extension}"));
            std::fs::write(&path, include_bytes!("../tests/fixtures/demo.ttf")).unwrap();
            assert!(!validate_font_file(&path).unwrap().is_empty());
        }
        let broken = folder.join("broken.ttf");
        std::fs::write(&broken, b"not an OpenType font").unwrap();
        assert!(validate_font_file(&broken).unwrap_err().contains("dañada"));
        assert!(validate_font_file(&folder.join("missing.otf"))
            .unwrap_err()
            .contains("No se pudo abrir"));
        // Also exercise CFF OpenType when available on the Windows host.
        let cff = Path::new(r"C:\Windows\Fonts\ROGFonts-Regular_0.otf");
        if cff.is_file() {
            assert!(!validate_font_file(cff).unwrap().is_empty());
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn legacy_projects_use_the_game_font_and_selection_history_restores_it() {
        use crate::{
            commands::{Command, HistoryManager},
            document::ProjectDocument,
        };
        let mut json = serde_json::to_value(ProjectDocument::default()).unwrap();
        json.as_object_mut().unwrap().remove("font_file");
        let mut doc: ProjectDocument = serde_json::from_value(json).unwrap();
        assert!(doc.font_file.is_empty());
        assert!(doc.font_path().is_none());
        doc.source_folder = Some(std::env::temp_dir());
        let mut history = HistoryManager::new();
        history.execute(
            Command::SetFontFile {
                old: String::new(),
                new: "fonts/custom.ttf".into(),
            },
            &mut doc,
        );
        assert_eq!(
            doc.font_path(),
            Some(std::env::temp_dir().join("fonts/custom.ttf"))
        );
        assert!(history.undo(&mut doc));
        assert!(doc.font_path().is_none());
        assert!(history.redo(&mut doc));
        assert_eq!(doc.font_file, "fonts/custom.ttf");
        let diagnostics = crate::validation::validate_document(&doc);
        assert!(diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("fuente")));
    }
}
