use editor_core::document::{AudioStemSettings, ProjectDocument};
use editor_formats::{
    chart_format::{load_chart_file, parse_chart, serialize_chart},
    convert_beat_file_to_document, convert_document_to_beat_file, export_beat_file,
    export_song_folder, load_project_file, load_song_folder,
    package::{export_package_zip, PackageMedia},
    save_project_file, BeatConfigData, BeatFile, SongConfig,
};
use std::{fs, io::Read, path::PathBuf};

const FONT: &[u8] = include_bytes!("../../editor_core/tests/fixtures/demo.ttf");

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("beat-font-{}", uuid::Uuid::new_v4()));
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
fn legacy_formats_default_to_no_font_and_absent_beat_field_inherits_config() {
    let beat: BeatConfigData = serde_json::from_value(serde_json::json!({
        "title":"Legacy", "artist":"Artist", "audioFile":"song.ogg"
    }))
    .unwrap();
    assert!(beat.font_file.is_none());
    assert!(serde_json::to_value(beat)
        .unwrap()
        .get("fontFile")
        .is_none());
    let mut config: SongConfig = serde_json::from_value(serde_json::json!({
        "title":"Legacy", "artist":"Artist", "offset":0,
        "chartFile":"chart.beat", "audioFile":"song.ogg"
    }))
    .unwrap();
    assert!(config.font_file.is_empty());
    assert!(serde_json::to_value(&config)
        .unwrap()
        .get("fontFile")
        .is_none());
    config.font_file = "from-config.ttf".into();
    let mut beat = BeatFile::default();
    assert_eq!(
        convert_beat_file_to_document(beat.clone(), Some(config.clone())).font_file,
        "from-config.ttf"
    );
    beat.config.font_file = Some(String::new());
    assert_eq!(
        convert_beat_file_to_document(beat.clone(), Some(config.clone())).font_file,
        ""
    );
    beat.config.font_file = Some("from-beat.otf".into());
    assert_eq!(
        convert_beat_file_to_document(beat, Some(config)).font_file,
        "from-beat.otf"
    );

    let dir = Fixture::new();
    let project = dir.0.join("legacy.beatproj");
    let mut value = serde_json::to_value(ProjectDocument::default()).unwrap();
    value.as_object_mut().unwrap().remove("font_file");
    fs::write(&project, serde_json::to_vec(&value).unwrap()).unwrap();
    assert!(load_project_file(&project).unwrap().font_file.is_empty());
}

#[test]
fn explicit_font_removal_survives_export_beside_stale_config() {
    let dir = Fixture::new();
    let config = SongConfig {
        chart_file: "chart.beat".into(),
        font_file: "removed-font.ttf".into(),
        ..Default::default()
    };
    fs::write(
        dir.0.join("config.json"),
        serde_json::to_vec(&config).unwrap(),
    )
    .unwrap();
    let beat_path = dir.0.join("chart.beat");
    fs::write(
        &beat_path,
        serde_json::to_vec(&BeatFile::default()).unwrap(),
    )
    .unwrap();
    assert_eq!(
        load_chart_file(&beat_path).unwrap().font_file,
        "removed-font.ttf"
    );
    assert_eq!(
        load_song_folder(&dir.0).unwrap().font_file,
        "removed-font.ttf"
    );
    export_beat_file(&ProjectDocument::default(), &beat_path).unwrap();
    let beat: serde_json::Value = serde_json::from_slice(&fs::read(&beat_path).unwrap()).unwrap();
    assert_eq!(beat["config"]["fontFile"], "");
    assert_eq!(load_chart_file(&beat_path).unwrap().font_file, "");
    assert_eq!(load_song_folder(&dir.0).unwrap().font_file, "");
}

#[test]
fn chart_font_field_round_trips_and_only_its_absence_inherits_config() {
    let dir = Fixture::new();
    fs::write(
        dir.0.join("config.json"),
        serde_json::to_vec(&SongConfig {
            chart_file: "notes.chart".into(),
            font_file: "from-config.ttf".into(),
            ..Default::default()
        })
        .unwrap(),
    )
    .unwrap();
    let path = dir.0.join("notes.chart");
    fs::write(&path, "[Song]\n{\nResolution = 192\n}\n").unwrap();
    assert_eq!(load_chart_file(&path).unwrap().font_file, "from-config.ttf");
    for font in ["fuente elegida.otf", ""] {
        let mut doc = ProjectDocument {
            font_file: font.into(),
            ..Default::default()
        };
        doc.song_metadata
            .custom_properties
            .insert("fontfile".into(), "stale.ttf".into());
        let text = serialize_chart(&doc);
        assert_eq!(parse_chart(&text).unwrap().font_file, font);
        fs::write(&path, text).unwrap();
        assert_eq!(load_chart_file(&path).unwrap().font_file, font);
        assert_eq!(load_song_folder(&dir.0).unwrap().font_file, font);
    }
}

#[test]
fn folder_exports_valid_ttf_and_opentype_fonts_as_portable_media() {
    let dir = Fixture::new();
    let source_dir = dir.0.join("source");
    fs::create_dir(&source_dir).unwrap();
    for extension in ["TTF", "otf"] {
        let source = source_dir.join(format!("mi fuente.{extension}"));
        fs::write(&source, FONT).unwrap();
        for relative in [false, true] {
            let doc = ProjectDocument {
                source_folder: Some(source_dir.clone()),
                font_file: if relative {
                    source.file_name().unwrap().to_string_lossy().into_owned()
                } else {
                    source.to_string_lossy().into_owned()
                },
                ..Default::default()
            };
            let original = doc.clone();
            let output = dir.0.join(format!("export-{extension}-{relative}"));
            export_song_folder(&doc, &output, false).unwrap();
            let expected = format!("custom-font.{}", extension.to_ascii_lowercase());
            assert_eq!(fs::read(output.join(&expected)).unwrap(), FONT);
            assert_eq!(load_song_folder(&output).unwrap().font_file, expected);
            let config: SongConfig =
                serde_json::from_slice(&fs::read(output.join("config.json")).unwrap()).unwrap();
            assert_eq!(config.font_file, expected);
            // Repeat exports reuse their identical font instead of accumulating copies.
            export_song_folder(&doc, &output, false).unwrap();
            assert_eq!(fs::read_dir(&output).unwrap().count(), 3);
            assert_eq!(doc, original);
        }
    }
}

#[test]
fn real_cff_opentype_font_exports_when_available_on_the_host() {
    let source = PathBuf::from(r"C:\Windows\Fonts\ROGFonts-Regular_0.otf");
    if !source.is_file() {
        return;
    }
    let dir = Fixture::new();
    let doc = ProjectDocument {
        font_file: source.to_string_lossy().into_owned(),
        ..Default::default()
    };
    let output = dir.0.join("export");
    export_song_folder(&doc, &output, false).unwrap();
    assert_eq!(
        fs::read(output.join("custom-font.otf")).unwrap(),
        fs::read(source).unwrap()
    );
}

#[test]
fn folder_font_names_avoid_audio_cover_and_existing_lyrics_case_insensitively() {
    let dir = Fixture::new();
    let source = dir.0.join("source");
    let output = dir.0.join("export");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&output).unwrap();
    fs::write(source.join("selected.ttf"), FONT).unwrap();
    fs::write(source.join("CUSTOM-FONT.TTF"), b"audio").unwrap();
    fs::write(source.join("CUSTOM-FONT-1.TTF"), b"cover").unwrap();
    fs::write(source.join("scene.png"), b"background").unwrap();
    fs::write(source.join("CUSTOM-FONT-3.TTF"), b"stem").unwrap();
    fs::write(output.join("CUSTOM-FONT-2.TTF"), b"lyrics").unwrap();
    let mut doc = ProjectDocument {
        source_folder: Some(source.clone()),
        font_file: "selected.ttf".into(),
        audio_file: "CUSTOM-FONT.TTF".into(),
        cover_file: Some("CUSTOM-FONT-1.TTF".into()),
        background_file: "scene.png".into(),
        ..Default::default()
    };
    doc.audio_stems.push(AudioStemSettings {
        id: "guitar".into(),
        path: source.join("CUSTOM-FONT-3.TTF"),
        volume: 1.0,
        muted: false,
        solo: false,
    });
    export_song_folder(&doc, &output, true).unwrap();
    assert_eq!(
        load_song_folder(&output).unwrap().font_file,
        "custom-font-4.ttf"
    );
    assert_eq!(fs::read(output.join("custom-font-4.ttf")).unwrap(), FONT);
    assert_eq!(fs::read(output.join("CUSTOM-FONT.TTF")).unwrap(), b"audio");
    assert_eq!(
        fs::read(output.join("CUSTOM-FONT-1.TTF")).unwrap(),
        b"cover"
    );
    assert_eq!(
        fs::read(output.join("CUSTOM-FONT-2.TTF")).unwrap(),
        b"lyrics"
    );
    assert_eq!(
        fs::read(output.join("background.png")).unwrap(),
        b"background"
    );
    assert_eq!(fs::read(source.join("selected.ttf")).unwrap(), FONT);
    assert_eq!(fs::read(source.join("CUSTOM-FONT-3.TTF")).unwrap(), b"stem");
}

#[test]
fn individual_beat_export_preserves_sources_and_project_keeps_configured_path() {
    let dir = Fixture::new();
    let source = dir.0.join("selected.TTF");
    fs::write(&source, FONT).unwrap();
    let mut doc = ProjectDocument {
        font_file: source.to_string_lossy().into_owned(),
        ..Default::default()
    };
    let original = doc.clone();
    assert!(export_beat_file(&doc, &source)
        .unwrap_err()
        .to_string()
        .contains("reemplazar la fuente"));
    assert_eq!(fs::read(&source).unwrap(), FONT);
    assert!(!dir.0.join("custom-font.ttf").exists());
    let background = dir.0.join("scene.png");
    fs::write(&background, b"background").unwrap();
    let mut with_background = doc.clone();
    with_background.background_file = background.to_string_lossy().into_owned();
    assert!(export_beat_file(&with_background, &background)
        .unwrap_err()
        .to_string()
        .contains("reemplazar la imagen de fondo"));
    assert_eq!(fs::read(&background).unwrap(), b"background");
    assert_eq!(fs::read(&source).unwrap(), FONT);
    assert!(!dir.0.join("custom-font.ttf").exists());
    let output = dir.0.join("notes.beat");
    export_beat_file(&doc, &output).unwrap();
    assert_eq!(
        load_chart_file(&output).unwrap().font_file,
        "custom-font.ttf"
    );
    assert_eq!(fs::read(dir.0.join("custom-font.ttf")).unwrap(), FONT);
    assert_eq!(
        convert_document_to_beat_file(&doc).config.font_file,
        Some(doc.font_file.clone())
    );
    let project = dir.0.join("song.beatproj");
    save_project_file(&doc, &project).unwrap();
    assert_eq!(
        load_project_file(&project).unwrap().font_file,
        doc.font_file
    );
    assert_eq!(doc, original);

    doc.source_folder = Some(dir.0.clone());
    doc.font_file = "custom-font.ttf".into();
    export_song_folder(&doc, &dir.0, true).unwrap();
    assert_eq!(fs::read(dir.0.join("custom-font.ttf")).unwrap(), FONT);
}

fn zip_bytes(archive: &mut zip::ZipArchive<fs::File>, name: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    archive
        .by_name(name)
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    bytes
}

#[test]
fn zip_copies_font_once_and_reuses_precollected_font_media() {
    let dir = Fixture::new();
    let source = dir.0.join("selected.ttf");
    fs::write(&source, FONT).unwrap();
    let doc = ProjectDocument {
        font_file: source.to_string_lossy().into_owned(),
        ..Default::default()
    };
    let original = doc.clone();
    for precollected in [false, true] {
        let media = if precollected {
            vec![PackageMedia {
                source_path: source.clone(),
                archive_name: "chosen-font.TTF".into(),
            }]
        } else {
            vec![]
        };
        let output = dir.0.join(format!("package-{precollected}.zip"));
        export_package_zip(&doc, &media, &output).unwrap();
        let mut archive = zip::ZipArchive::new(fs::File::open(output).unwrap()).unwrap();
        assert_eq!(archive.len(), 5);
        let expected = if precollected {
            "chosen-font.TTF"
        } else {
            "custom-font.ttf"
        };
        let config: SongConfig =
            serde_json::from_slice(&zip_bytes(&mut archive, "config.json")).unwrap();
        assert_eq!(config.font_file, expected);
        let beat: BeatFile =
            serde_json::from_slice(&zip_bytes(&mut archive, "notes.beat")).unwrap();
        assert_eq!(beat.config.font_file.as_deref(), Some(expected));
        let chart = String::from_utf8(zip_bytes(&mut archive, "notes.chart")).unwrap();
        assert_eq!(parse_chart(&chart).unwrap().font_file, expected);
        assert_eq!(zip_bytes(&mut archive, expected), FONT);
        assert_eq!(doc, original);
    }
}

#[test]
fn zip_avoids_font_name_collisions_and_does_not_replace_the_font_source() {
    let dir = Fixture::new();
    let source = dir.0.join("selected.ttf");
    let lyrics = dir.0.join("lyrics.lrc");
    fs::write(&source, FONT).unwrap();
    fs::write(&lyrics, b"lyrics").unwrap();
    let mut doc = ProjectDocument {
        font_file: source.to_string_lossy().into_owned(),
        ..Default::default()
    };
    doc.audio_stems.push(AudioStemSettings {
        id: "guitar".into(),
        path: dir.0.join("CUSTOM-FONT-1.TTF"),
        volume: 1.0,
        muted: false,
        solo: false,
    });
    let output = dir.0.join("package.zip");
    export_package_zip(
        &doc,
        &[PackageMedia {
            source_path: lyrics,
            archive_name: "CUSTOM-FONT.TTF".into(),
        }],
        &output,
    )
    .unwrap();
    let mut archive = zip::ZipArchive::new(fs::File::open(output).unwrap()).unwrap();
    assert_eq!(archive.len(), 6);
    let config: SongConfig =
        serde_json::from_slice(&zip_bytes(&mut archive, "config.json")).unwrap();
    assert_eq!(config.font_file, "custom-font-2.ttf");
    assert_eq!(zip_bytes(&mut archive, "CUSTOM-FONT.TTF"), b"lyrics");
    assert_eq!(zip_bytes(&mut archive, "custom-font-2.ttf"), FONT);
    assert!(export_package_zip(&doc, &[], &source).is_err());
    assert_eq!(fs::read(&source).unwrap(), FONT);
}

#[test]
fn missing_corrupt_and_disguised_fonts_fail_before_writing_any_exports() {
    let dir = Fixture::new();
    fs::write(dir.0.join("corrupt.ttf"), b"not a font").unwrap();
    fs::write(dir.0.join("disguised.mp3"), FONT).unwrap();
    fs::write(dir.0.join("scene.png"), b"background").unwrap();
    let mut doc = ProjectDocument {
        source_folder: Some(dir.0.clone()),
        background_file: "scene.png".into(),
        ..Default::default()
    };
    for invalid in ["missing.ttf", "corrupt.ttf", "disguised.mp3"] {
        doc.font_file = invalid.into();
        let folder = dir.0.join("export");
        assert!(export_song_folder(&doc, &folder, true)
            .unwrap_err()
            .to_string()
            .contains("fuente"));
        assert!(!folder.exists());
        let beat = dir.0.join("notes.beat");
        fs::write(&beat, b"previous beat").unwrap();
        assert!(export_beat_file(&doc, &beat).is_err());
        assert_eq!(fs::read(&beat).unwrap(), b"previous beat");
        assert!(!dir.0.join("background.png").exists());
        let output = dir.0.join("package.zip");
        fs::write(&output, b"previous package").unwrap();
        assert!(export_package_zip(&doc, &[], &output)
            .unwrap_err()
            .to_string()
            .contains("fuente"));
        assert_eq!(fs::read(&output).unwrap(), b"previous package");
        assert_eq!(fs::read(dir.0.join("scene.png")).unwrap(), b"background");
        assert_eq!(fs::read(dir.0.join("corrupt.ttf")).unwrap(), b"not a font");
    }
}
