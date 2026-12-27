use crate::importer::FormatError;
use editor_core::document::ProjectDocument;
use editor_platform::fs;
use std::path::Path;

pub fn save_project_file(doc: &ProjectDocument, path: &Path) -> Result<(), FormatError> {
    let json = serde_json::to_string_pretty(doc)?;
    fs::write(path, json)?;
    Ok(())
}

pub fn load_project_file(path: &Path) -> Result<ProjectDocument, FormatError> {
    let text = fs::read_to_string(path)?;
    let mut doc: ProjectDocument = serde_json::from_str(&text)?;
    if doc.source_folder.is_none() {
        if let Some(parent) = path.parent() {
            doc.source_folder = Some(parent.to_path_buf());
        }
    }
    Ok(doc)
}
