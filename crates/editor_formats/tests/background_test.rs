use editor_core::document::ProjectDocument;
use editor_formats::{
    chart_format::load_chart_file,
    convert_beat_file_to_document, export_beat_file, export_song_folder, load_project_file,
    load_song_folder,
    package::{export_package_zip, PackageMedia},
    save_project_file, BeatConfigData, BeatFile, SongConfig,
};
use std::{fs, io::Read, path::PathBuf};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("beat-background-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn legacy_json_defaults_to_no_background_and_omits_absent_field() {
    let beat: BeatConfigData = serde_json::from_value(serde_json::json!({
        "title":"Legacy", "artist":"Artist", "audioFile":"song.ogg"
    }))
    .unwrap();
    let config: SongConfig = serde_json::from_value(serde_json::json!({
        "title":"Legacy", "artist":"Artist", "offset":0,
        "chartFile":"chart.beat", "audioFile":"song.ogg"
    }))
    .unwrap();
    assert!(beat.background_file.is_none());
    assert!(config.background_file.is_empty());
    assert!(serde_json::to_value(beat)
        .unwrap()
        .get("backgroundFile")
        .is_none());
    assert!(serde_json::to_value(config)
        .unwrap()
        .get("backgroundFile")
        .is_none());

    let dir = Fixture::new();
    let path = dir.0.join("legacy.beatproj");
    let mut legacy = serde_json::to_value(ProjectDocument::default()).unwrap();
    legacy.as_object_mut().unwrap().remove("background_file");
    fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    assert!(load_project_file(&path).unwrap().background_file.is_empty());
}

#[test]
fn absent_beat_background_inherits_config_but_explicit_empty_removes_it() {
    let mut beat = BeatFile::default();
    let config = SongConfig {
        background_file: "from-config.jpg".into(),
        ..Default::default()
    };
    assert_eq!(
        convert_beat_file_to_document(beat.clone(), Some(config.clone())).background_file,
        "from-config.jpg"
    );
    beat.config = serde_json::from_value(serde_json::json!({
        "title":"", "artist":"", "audioFile":"", "backgroundFile":""
    }))
    .unwrap();
    assert_eq!(beat.config.background_file.as_deref(), Some(""));
    assert_eq!(
        convert_beat_file_to_document(beat.clone(), Some(config.clone())).background_file,
        ""
    );
    beat.config.background_file = Some("from-beat.png".into());
    assert_eq!(
        convert_beat_file_to_document(beat, Some(config)).background_file,
        "from-beat.png"
    );
}

#[test]
fn folder_export_preserves_a_cover_that_uses_the_default_background_name() {
    let dir = Fixture::new();
    let source = dir.0.join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("background.png"), b"cover").unwrap();
    fs::write(source.join("scene.png"), b"background").unwrap();
    let doc = ProjectDocument {
        source_folder: Some(source.clone()),
        cover_file: Some("background.png".into()),
        background_file: "scene.png".into(),
        ..Default::default()
    };
    let output = dir.0.join("export");
    export_song_folder(&doc, &output, true).unwrap();
    assert_eq!(fs::read(output.join("background.png")).unwrap(), b"cover");
    assert_eq!(
        fs::read(output.join("background-1.png")).unwrap(),
        b"background"
    );
    assert_eq!(
        load_song_folder(&output).unwrap().background_file,
        "background-1.png"
    );
    assert_eq!(fs::read(source.join("background.png")).unwrap(), b"cover");
    assert_eq!(fs::read(source.join("scene.png")).unwrap(), b"background");
}

#[test]
fn direct_beat_and_folder_import_both_load_background_from_sibling_config() {
    let dir = Fixture::new();
    let beat = BeatFile::default();
    fs::write(dir.0.join("chart.beat"), serde_json::to_vec(&beat).unwrap()).unwrap();
    fs::write(
        dir.0.join("config.json"),
        serde_json::to_vec(&SongConfig {
            chart_file: "chart.beat".into(),
            background_file: "scenery.png".into(),
            ..Default::default()
        })
        .unwrap(),
    )
    .unwrap();
    for doc in [
        load_chart_file(&dir.0.join("chart.beat")).unwrap(),
        load_song_folder(&dir.0).unwrap(),
    ] {
        assert_eq!(doc.background_file, "scenery.png");
        assert_eq!(doc.background_path(), Some(dir.0.join("scenery.png")));
    }
    let chart = dir.0.join("notes.chart");
    fs::write(&chart, "[Song]\n{\nResolution = 192\n}\n").unwrap();
    assert_eq!(
        load_chart_file(&chart).unwrap().background_file,
        "scenery.png"
    );
}

#[test]
fn explicit_empty_beat_export_does_not_restore_a_stale_sibling_config_background() {
    let dir = Fixture::new();
    fs::write(
        dir.0.join("config.json"),
        serde_json::to_vec(&SongConfig {
            chart_file: "chart.beat".into(),
            background_file: "removed-background.png".into(),
            ..Default::default()
        })
        .unwrap(),
    )
    .unwrap();
    let path = dir.0.join("chart.beat");
    export_beat_file(&ProjectDocument::default(), &path).unwrap();
    let beat: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(beat["config"]["backgroundFile"], "");
    assert_eq!(load_chart_file(&path).unwrap().background_file, "");
    assert_eq!(load_song_folder(&dir.0).unwrap().background_file, "");
}

#[test]
fn chart_background_round_trip_preserves_the_value_and_explicit_removal() {
    let dir = Fixture::new();
    fs::write(
        dir.0.join("config.json"),
        serde_json::to_vec(&SongConfig {
            chart_file: "notes.chart".into(),
            background_file: "stale-background.jpg".into(),
            ..Default::default()
        })
        .unwrap(),
    )
    .unwrap();
    for background in ["selected background.png", ""] {
        let mut doc = ProjectDocument {
            background_file: background.into(),
            ..Default::default()
        };
        // A previously unrecognized property must not override the native field.
        doc.song_metadata
            .custom_properties
            .insert("backgroundfile".into(), "old-image.jpg".into());
        let text = editor_formats::chart_format::serialize_chart(&doc);
        assert_eq!(
            editor_formats::chart_format::parse_chart(&text)
                .unwrap()
                .background_file,
            background
        );
        let path = dir.0.join("notes.chart");
        fs::write(&path, text).unwrap();
        assert_eq!(load_chart_file(&path).unwrap().background_file, background);
        assert_eq!(
            load_song_folder(&dir.0).unwrap().background_file,
            background
        );
    }
}

#[test]
fn folder_exports_copy_supported_images_using_portable_names_without_mutating_document() {
    let dir = Fixture::new();
    let source_dir = dir.0.join("source");
    fs::create_dir(&source_dir).unwrap();
    for extension in ["PNG", "jpg", "JPEG", "GIF"] {
        let image = source_dir.join(format!("paisaje con espacios.{extension}"));
        fs::write(&image, b"image fixture").unwrap();
        for relative in [false, true] {
            let doc = ProjectDocument {
                source_folder: Some(source_dir.clone()),
                background_file: if relative {
                    image.file_name().unwrap().to_string_lossy().into_owned()
                } else {
                    image.to_string_lossy().into_owned()
                },
                ..Default::default()
            };
            let original = doc.clone();
            let output = dir.0.join(format!("export-{extension}-{relative}"));
            // The background is needed even when audio/cover copying is disabled.
            export_song_folder(&doc, &output, false).unwrap();
            let expected = format!("background.{}", extension.to_ascii_lowercase());
            assert_eq!(fs::read(output.join(&expected)).unwrap(), b"image fixture");
            let loaded = load_song_folder(&output).unwrap();
            assert_eq!(loaded.background_file, expected);
            let config: SongConfig =
                serde_json::from_slice(&fs::read(output.join("config.json")).unwrap()).unwrap();
            assert_eq!(config.background_file, expected);
            assert_eq!(doc, original);
        }
    }
}

#[test]
fn beat_export_and_project_round_trip_keep_their_respective_background_paths() {
    let dir = Fixture::new();
    let source = dir.0.join("selected image.png");
    fs::write(&source, b"background").unwrap();
    let mut doc = ProjectDocument {
        background_file: source.to_string_lossy().into_owned(),
        ..Default::default()
    };
    let original = doc.clone();
    let error = export_beat_file(&doc, &source).unwrap_err();
    assert!(error.to_string().contains("reemplazar la imagen de fondo"));
    assert_eq!(fs::read(&source).unwrap(), b"background");
    assert!(!dir.0.join("background.png").exists());
    let path = dir.0.join("song.beat");
    export_beat_file(&doc, &path).unwrap();
    assert_eq!(
        fs::read(dir.0.join("background.png")).unwrap(),
        b"background"
    );
    assert_eq!(
        load_chart_file(&path).unwrap().background_file,
        "background.png"
    );
    let project = dir.0.join("song.beatproj");
    save_project_file(&doc, &project).unwrap();
    assert_eq!(
        load_project_file(&project).unwrap().background_file,
        doc.background_file
    );
    assert_eq!(doc, original);

    // Exporting into the imported image's own folder must not truncate it.
    doc.background_file = "background.png".into();
    doc.source_folder = Some(dir.0.clone());
    export_song_folder(&doc, &dir.0, true).unwrap();
    assert_eq!(
        fs::read(dir.0.join("background.png")).unwrap(),
        b"background"
    );
}

fn zip_json(archive: &mut zip::ZipArchive<fs::File>, name: &str) -> serde_json::Value {
    let mut text = String::new();
    archive
        .by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn zip_includes_background_once_and_reuses_a_precollected_image() {
    let dir = Fixture::new();
    let image = dir.0.join("scene.jpg");
    fs::write(&image, b"background").unwrap();
    let doc = ProjectDocument {
        background_file: image.to_string_lossy().into_owned(),
        ..Default::default()
    };
    let original = doc.clone();
    for precollected in [false, true] {
        let media = if precollected {
            vec![PackageMedia {
                source_path: image.clone(),
                archive_name: "custom-image.jpg".into(),
            }]
        } else {
            vec![]
        };
        let output = dir.0.join(format!("package-{precollected}.zip"));
        export_package_zip(&doc, &media, &output).unwrap();
        let mut archive = zip::ZipArchive::new(fs::File::open(output).unwrap()).unwrap();
        assert_eq!(archive.len(), 5);
        let expected = if precollected {
            "custom-image.jpg"
        } else {
            "background.jpg"
        };
        assert_eq!(
            zip_json(&mut archive, "config.json")["backgroundFile"],
            expected
        );
        assert_eq!(
            zip_json(&mut archive, "notes.beat")["config"]["backgroundFile"],
            expected
        );
        let mut bytes = Vec::new();
        archive
            .by_name(expected)
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, b"background");
        assert_eq!(doc, original);
    }
}

#[test]
fn zip_avoids_conflicting_background_media_names() {
    let dir = Fixture::new();
    let image = dir.0.join("scene.png");
    let other = dir.0.join("other.png");
    fs::write(&image, b"background").unwrap();
    fs::write(&other, b"other image").unwrap();
    let doc = ProjectDocument {
        background_file: image.to_string_lossy().into_owned(),
        ..Default::default()
    };
    let output = dir.0.join("package.zip");
    export_package_zip(
        &doc,
        &[PackageMedia {
            source_path: other,
            archive_name: "BACKGROUND.PNG".into(),
        }],
        &output,
    )
    .unwrap();
    let mut archive = zip::ZipArchive::new(fs::File::open(output).unwrap()).unwrap();
    assert_eq!(archive.len(), 6);
    assert_eq!(
        zip_json(&mut archive, "config.json")["backgroundFile"],
        "background-1.png"
    );
    assert!(archive.by_name("BACKGROUND.PNG").is_ok());
    assert!(archive.by_name("background-1.png").is_ok());
}

#[test]
fn missing_or_unsupported_background_fails_before_replacing_exports() {
    let dir = Fixture::new();
    let mut doc = ProjectDocument {
        source_folder: Some(dir.0.clone()),
        ..Default::default()
    };
    fs::write(dir.0.join("unsupported.bmp"), b"image fixture").unwrap();
    for filename in ["missing.png", "unsupported.bmp"] {
        doc.background_file = filename.into();
        let folder = dir.0.join("folder");
        assert!(export_song_folder(&doc, &folder, true)
            .unwrap_err()
            .to_string()
            .contains("fondo"));
        assert!(!folder.exists());
        let beat = dir.0.join("chart.beat");
        fs::write(&beat, b"previous beat").unwrap();
        assert!(export_beat_file(&doc, &beat).is_err());
        assert_eq!(fs::read(&beat).unwrap(), b"previous beat");
        let output = dir.0.join("package.zip");
        fs::write(&output, b"previous package").unwrap();
        assert!(export_package_zip(&doc, &[], &output)
            .unwrap_err()
            .to_string()
            .contains("fondo"));
        assert_eq!(fs::read(&output).unwrap(), b"previous package");
    }
}
