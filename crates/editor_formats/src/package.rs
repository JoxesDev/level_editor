use crate::{
    chart_format::serialize_chart,
    exporter::{background_media, convert_document_to_beat_file, font_media, sans_voice_media, sans_voice_name, validate_ui_layout},
    importer::FormatError,
    song_config::SongConfig,
};
use editor_core::document::ProjectDocument;
use editor_platform::fs;
use std::{
    collections::HashSet,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

#[derive(Clone)]
pub struct PackageMedia {
    pub source_path: PathBuf,
    pub archive_name: String,
}

pub fn export_package_zip(
    doc: &ProjectDocument,
    media: &[PackageMedia],
    output: &Path,
) -> Result<(), FormatError> {
    validate_ui_layout(doc)?;
    let mut exported = doc.clone();
    let mut media = media.to_vec();
    if let Some((source, mut name)) = background_media(doc)? {
        if let Some(existing) = media.iter().find(|item| {
            fs::canonicalize(&item.source_path)
                .is_ok_and(|path| path == source)
        }) {
            // Callers may already collect the background along with the cover.
            exported.background_file = existing.archive_name.clone();
        } else {
            let occupied: HashSet<_> = media
                .iter()
                .map(|item| item.archive_name.to_lowercase())
                .collect();
            let extension = Path::new(&name)
                .extension()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let mut suffix = 1;
            while occupied.contains(&name.to_lowercase()) {
                name = format!("background-{suffix}.{extension}");
                suffix += 1;
            }
            exported.background_file = name.clone();
            media.push(PackageMedia {
                source_path: source,
                archive_name: name,
            });
        }
    }
    if let Some((source, mut name)) = font_media(doc)? {
        if let Some(existing) = media.iter().find(|item| {
            fs::canonicalize(&item.source_path)
                .is_ok_and(|path| path == source)
        }) {
            let extension = Path::new(&existing.archive_name)
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            if !matches!(extension.as_str(), "ttf" | "otf") {
                return Err(FormatError::Invalid(
                    "La fuente preincluida debe tener un nombre TTF u OTF".into(),
                ));
            }
            exported.font_file = existing.archive_name.clone();
        } else {
            let mut occupied: HashSet<_> = media
                .iter()
                .map(|item| item.archive_name.to_lowercase())
                .collect();
            occupied.extend(
                [
                    doc.audio_file.as_str(),
                    doc.cover_file.as_deref().unwrap_or(""),
                    exported.background_file.as_str(),
                    "notes.beat",
                    "notes.chart",
                    "config.json",
                    "song.ini",
                ]
                .into_iter()
                .map(str::to_lowercase),
            );
            occupied.extend(doc.audio_stems.iter().filter_map(|stem| {
                stem.path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_lowercase())
            }));
            let extension = Path::new(&name)
                .extension()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let mut suffix = 1;
            while occupied.contains(&name.to_lowercase()) {
                name = format!("custom-font-{suffix}.{extension}");
                suffix += 1;
            }
            exported.font_file = name.clone();
            media.push(PackageMedia {
                source_path: source,
                archive_name: name,
            });
        }
    }
    if let Some((source_path, extension)) = sans_voice_media(doc)? {
        let archive_name = sans_voice_name(&extension, |name| {
            doc.audio_file.eq_ignore_ascii_case(name) || media.iter().any(|item| item.archive_name.eq_ignore_ascii_case(name))
        });
        if let Some(dialogue) = &mut exported.lyrics.sans_dialogue { dialogue.voice_file = archive_name.clone(); }
        media.push(PackageMedia { source_path, archive_name });
    }
    let contents = vec![
        (
            "notes.beat".to_owned(),
            serde_json::to_vec_pretty(&convert_document_to_beat_file(&exported))?,
        ),
        (
            "notes.chart".to_owned(),
            serialize_chart(&exported).into_bytes(),
        ),
        (
            "config.json".to_owned(),
            serde_json::to_vec_pretty(&SongConfig {
                title: doc.title.clone(),
                artist: doc.artist.clone(),
                offset: doc.offset,
                chart_file: "notes.beat".into(),
                audio_file: doc.audio_file.clone(),
                background_file: exported.background_file,
                font_file: exported.font_file,
                ui_layout: Some(doc.ui_layout.clone().unwrap_or_default()),
                lyrics_file: String::new(),
                theme_color: doc.theme_color.clone(),
                elements_color: doc.elements_color.clone(),
                ..Default::default()
            })?,
        ),
        ("song.ini".to_owned(), song_ini(doc).into_bytes()),
    ];
    let mut names: HashSet<String> = contents.iter().map(|(n, _)| n.to_lowercase()).collect();
    // Validate before creating the destination so failed exports do not leave
    // an apparently successful package or overwrite a media source.
    let mut sources = Vec::with_capacity(media.len());
    for item in &media {
        if item.archive_name.is_empty()
            || item.archive_name.contains(['/', '\\', ':', '\0'])
            || item.archive_name.chars().any(char::is_control)
            || item.archive_name == "."
            || item.archive_name == ".."
        {
            return Err(FormatError::Invalid(
                "Nombre de archivo de medio inválido".into(),
            ));
        }
        if !names.insert(item.archive_name.to_lowercase()) {
            return Err(FormatError::Invalid(format!(
                "Nombre de archivo duplicado: {}",
                item.archive_name
            )));
        }
        let source = fs::File::open(&item.source_path)?;
        let metadata = source.metadata()?;
        if !metadata.is_file() {
            return Err(FormatError::Invalid(format!(
                "El medio no es un archivo: {}",
                item.source_path.display()
            )));
        }
        if fs::exists(output) && fs::canonicalize(&item.source_path)? == fs::canonicalize(output)? {
            return Err(FormatError::Invalid(
                "El ZIP no puede reemplazar un archivo de medio".into(),
            ));
        }
        sources.push((item.archive_name.as_str(), source, metadata.len()));
    }
    let parent = output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let temporary = parent.join(format!(".beat-package-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| -> Result<(), FormatError> {
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let mut writer = ZipWriter::new(file);
        let text_options =
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, bytes) in contents {
            writer
                .start_file(name, text_options)
                .map_err(|e| FormatError::Invalid(e.to_string()))?;
            writer.write_all(&bytes)?;
        }
        // Audio and images are already compressed. Stream each one directly;
        // package memory use does not grow with the total size of its stems.
        for (name, mut source, length) in sources {
            let options = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Stored)
                .large_file(length >= u32::MAX as u64);
            writer
                .start_file(name, options)
                .map_err(|e| FormatError::Invalid(e.to_string()))?;
            io::copy(&mut source, &mut writer)?;
        }
        let file = writer
            .finish()
            .map_err(|e| FormatError::Invalid(e.to_string()))?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, output)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// Bundles finished files that belong together.
pub fn zip_files(files: &[PathBuf], output: &Path) -> Result<(), FormatError> {
    let invalid = |error: zip::result::ZipError| FormatError::Invalid(error.to_string());
    let mut writer = ZipWriter::new(fs::File::create(output)?);
    for path in files {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        writer
            .start_file(name, SimpleFileOptions::default())
            .map_err(invalid)?;
        io::copy(&mut fs::File::open(path)?, &mut writer)?;
    }
    writer.finish().map_err(invalid)?;
    Ok(())
}

/// Extracts a song into `folder` without its inner folders, as songs are flat.
pub fn extract_zip(archive: &Path, folder: &Path) -> Result<Vec<PathBuf>, FormatError> {
    const MAX_BYTES: u64 = 1024 * 1024 * 1024;
    let invalid = |error: zip::result::ZipError| FormatError::Invalid(error.to_string());
    let mut archive = zip::ZipArchive::new(fs::File::open(archive)?).map_err(invalid)?;
    fs::create_dir_all(folder)?;
    let mut paths = Vec::new();
    let mut left = MAX_BYTES;
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(invalid)?;
        let full = entry.name().replace('\\', "/");
        let name = full.rsplit('/').next().unwrap_or_default().to_owned();
        if name.is_empty() || name.starts_with('.') || full.starts_with("__MACOSX/") {
            continue;
        }
        let path = folder.join(&name);
        if paths.contains(&path) {
            return Err(FormatError::Invalid(format!(
                "El ZIP contiene varios archivos llamados {name}"
            )));
        }
        let copied = io::copy(&mut entry.take(left + 1), &mut fs::File::create(&path)?)?;
        left = left
            .checked_sub(copied)
            .ok_or_else(|| FormatError::Invalid("El ZIP supera 1 GB descomprimido".into()))?;
        paths.push(path);
    }
    Ok(paths)
}

fn song_ini(doc: &ProjectDocument) -> String {
    let clean = |s: &str| s.replace(['\n', '\r'], " ");
    format!("[Song]\nname = {}\nartist = {}\nalbum = {}\ngenre = {}\nyear = {}\ncharter = {}\ndiff_guitar = {}\npreview_start_time = {}\npreview_end_time = {}\n",clean(&doc.title),clean(&doc.artist),clean(&doc.song_metadata.album),clean(&doc.song_metadata.genre),clean(&doc.song_metadata.year),clean(&doc.song_metadata.charter),doc.song_metadata.difficulty,(doc.song_metadata.preview_start*1000.0) as i64,(doc.song_metadata.preview_end*1000.0) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    #[test]
    fn sans_voice_stays_portable_and_dialogue_is_opt_in_for_megalovania() {
        let dir = std::env::temp_dir().join(format!("sans-dialogue-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let voice = dir.join("voice.wav");
        fs::write(&voice, b"voice fixture").unwrap();
        let mut doc = ProjectDocument {
            title: "Megalovania".into(),
            ..Default::default()
        };
        assert!(convert_document_to_beat_file(&doc).sans_dialogue.is_none());
        doc.lyrics.sans_dialogue = Some(editor_core::document::SansDialogue {
            voice_file: voice.to_string_lossy().into_owned(),
            voice_speed_percent: 180,
            on_start: vec!["Bienvenida".into()],
            on_streak_lost: vec!["Racha perdida".into()],
            on_finish: vec!["Despedida".into()],
            on_idle: vec!["Diálogo espontáneo".into()],
            animation: Some(editor_core::document::LyricAnimSet {
                scope: Some("char".into()),
                effects: vec![editor_core::document::LyricAnimSpec {
                    anim_type: "wave".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }),
            ..Default::default()
        });
        let folder = dir.join("song");
        crate::exporter::export_song_folder(&doc, &folder, false).unwrap();
        let imported = crate::importer::load_song_folder(&folder).unwrap();
        assert_eq!(imported.sans_dialogue().unwrap().voice_file, "sans-voice.wav");
        assert_eq!(imported.sans_dialogue().unwrap().voice_speed_percent, 180);
        assert_eq!(fs::read(imported.sans_voice_path().unwrap()).unwrap(), b"voice fixture");

        let package = dir.join("song.zip");
        export_package_zip(&doc, &[], &package).unwrap();
        let mut archive = zip::ZipArchive::new(fs::File::open(&package).unwrap()).unwrap();
        assert!(archive.by_name("sans-voice.wav").is_ok());
        let mut chart = String::new();
        archive.by_name("notes.chart").unwrap().read_to_string(&mut chart).unwrap();
        let imported = crate::chart_format::parse_chart(&chart).unwrap();
        assert_eq!(imported.sans_dialogue().unwrap().voice_file, "sans-voice.wav");
        assert_eq!(imported.sans_dialogue().unwrap().on_miss, doc.sans_dialogue().unwrap().on_miss);
        assert_eq!(imported.sans_dialogue().unwrap().on_start, ["Bienvenida"]);
        assert_eq!(imported.sans_dialogue().unwrap().on_streak_lost, ["Racha perdida"]);
        assert_eq!(imported.sans_dialogue().unwrap().on_finish, ["Despedida"]);
        assert_eq!(imported.sans_dialogue().unwrap().on_idle, ["Diálogo espontáneo"]);
        assert_eq!(imported.sans_dialogue().unwrap().animation, doc.sans_dialogue().unwrap().animation);
        assert_eq!(imported.sans_dialogue().unwrap().voice_speed_percent, 180);
        drop(archive);

        doc.title = "Otro nivel".into();
        assert!(doc.sans_voice_path().is_none());
        assert!(convert_document_to_beat_file(&doc).sans_dialogue.is_none());
        assert!(!serialize_chart(&doc).contains("SansDialogue"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn zip_contains_native_game_files_and_media() {
        let dir = std::env::temp_dir().join(format!("beat-package-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("audio.ogg");
        fs::write(&source, b"fixture").unwrap();
        let zip = dir.join("song.zip");
        let doc = ProjectDocument {
            audio_file: "audio.ogg".into(),
            ..Default::default()
        };
        export_package_zip(
            &doc,
            &[PackageMedia {
                source_path: source,
                archive_name: "audio.ogg".into(),
            }],
            &zip,
        )
        .unwrap();
        let mut archive = zip::ZipArchive::new(fs::File::open(&zip).unwrap()).unwrap();
        assert_eq!(archive.len(), 5);
        let mut json = String::new();
        archive
            .by_name("config.json")
            .unwrap()
            .read_to_string(&mut json)
            .unwrap();
        let config: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(config["chartFile"], "notes.beat");
        assert_eq!(config["audioFile"], "audio.ogg");
        assert_eq!(
            archive.by_name("audio.ogg").unwrap().compression(),
            CompressionMethod::Stored
        );
        assert_eq!(
            archive.by_name("notes.beat").unwrap().compression(),
            CompressionMethod::Deflated
        );
        drop(archive);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn invalid_media_does_not_truncate_an_existing_package_or_leave_temporary_files() {
        let dir = std::env::temp_dir().join(format!("beat-package-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let output = dir.join("song.zip");
        fs::write(&output, b"previous package").unwrap();
        let doc = ProjectDocument::default();
        for media in [
            vec![PackageMedia {
                source_path: dir.join("missing.ogg"),
                archive_name: "missing.ogg".into(),
            }],
            vec![PackageMedia {
                source_path: output.clone(),
                archive_name: "song.zip".into(),
            }],
            vec![PackageMedia {
                source_path: output.clone(),
                archive_name: "../audio.ogg".into(),
            }],
            vec![PackageMedia {
                source_path: output.clone(),
                archive_name: "NOTES.BEAT".into(),
            }],
        ] {
            assert!(export_package_zip(&doc, &media, &output).is_err());
            assert_eq!(fs::read(&output).unwrap(), b"previous package");
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        }
        // A successful replacement becomes visible only once the archive ends.
        export_package_zip(&doc, &[], &output).unwrap();
        let archive = zip::ZipArchive::new(fs::File::open(&output).unwrap()).unwrap();
        assert_eq!(archive.len(), 4);
        drop(archive);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
}
