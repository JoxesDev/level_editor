use editor_core::{
    document::ProjectDocument,
    ui_layout::{TextAlignment, UiLayout, UiWidgetLayout},
};
use editor_formats::{
    chart_format::{export_chart_file, load_chart_file, parse_chart, serialize_chart},
    convert_beat_file_to_document, convert_document_to_beat_file, export_beat_file,
    export_song_folder, load_project_file, load_song_folder,
    package::export_package_zip,
    save_project_file, BeatFile, SongConfig,
};
use std::{fs, io::Read, path::PathBuf};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("beat-ui-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn custom_layout() -> UiLayout {
    UiLayout {
        widgets: vec![UiWidgetLayout {
            id: "lyrics".into(),
            x: 125.5,
            y: 800.0,
            width: 1400.0,
            height: 140.0,
            scale: 1.2,
            visible: false,
            background_color: "#113344".into(),
            text_color: "#FFCC00".into(),
            accent_color: "#00FFAA".into(),
            background_opacity: 0.35,
            corner_radius: 12.0,
            border_width: 7.0,
            border_color: "#AABBCC".into(),
            text_bold: true,
            text_italic: true,
            text_underline: true,
            text_alignment: TextAlignment::Right,
            font_size: 74.0,
            use_level_font: false,
            locked: true,
        }],
        ..UiLayout::default()
    }
}

#[test]
fn lane_key_appearance_round_trips_in_project_beat_and_chart() {
    let fixture = Fixture::new();
    let keys = UiWidgetLayout {
        id: "lane_keys".into(),
        x: 100.0,
        y: 120.0,
        width: 800.0,
        height: 100.0,
        scale: 1.5,
        text_color: "#00FF00".into(),
        font_size: 64.0,
        use_level_font: false,
        background_opacity: 0.0,
        ..Default::default()
    };
    let doc = ProjectDocument {
        ui_layout: Some(UiLayout {
            widgets: vec![keys],
            ..Default::default()
        }),
        ..Default::default()
    };
    let project = fixture.0.join("keys.beatproj");
    save_project_file(&doc, &project).unwrap();
    assert_eq!(
        load_project_file(&project).unwrap().ui_layout,
        doc.ui_layout
    );
    let beat = fixture.0.join("keys.beat");
    export_beat_file(&doc, &beat).unwrap();
    assert_eq!(load_chart_file(&beat).unwrap().ui_layout, doc.ui_layout);
    let chart = fixture.0.join("keys.chart");
    export_chart_file(&doc, &chart).unwrap();
    assert_eq!(load_chart_file(&chart).unwrap().ui_layout, doc.ui_layout);
}

#[test]
fn legacy_and_null_beat_fields_inherit_config_but_empty_layout_resets() {
    let layout = custom_layout();
    let config = SongConfig {
        ui_layout: Some(layout.clone()),
        ..Default::default()
    };
    let mut value = serde_json::to_value(BeatFile::default()).unwrap();
    assert!(value["config"].get("uiLayout").is_none());
    assert!(serde_json::to_value(SongConfig::default())
        .unwrap()
        .get("uiLayout")
        .is_none());
    for present_null in [false, true] {
        if present_null {
            value["config"]["uiLayout"] = serde_json::Value::Null;
        }
        let beat: BeatFile = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(
            convert_beat_file_to_document(beat, Some(config.clone())).ui_layout,
            Some(layout.clone())
        );
    }
    value["config"]["uiLayout"] = serde_json::json!({"widgets": []});
    let beat: BeatFile = serde_json::from_value(value).unwrap();
    assert_eq!(
        convert_beat_file_to_document(beat, Some(config)).ui_layout,
        Some(UiLayout::reset())
    );
}

#[test]
fn project_and_beat_round_trip_preserve_all_values_without_inserting_other_widgets() {
    let fixture = Fixture::new();
    let doc = ProjectDocument {
        ui_layout: Some(custom_layout()),
        ..Default::default()
    };
    let original = doc.clone();
    let project = fixture.0.join("song.beatproj");
    save_project_file(&doc, &project).unwrap();
    assert_eq!(
        load_project_file(&project).unwrap().ui_layout,
        doc.ui_layout
    );
    let beat = convert_document_to_beat_file(&doc);
    let json = serde_json::to_value(&beat).unwrap();
    assert_eq!(
        json["config"]["uiLayout"]["widgets"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        json["config"]["uiLayout"]["widgets"][0]["useLevelFont"],
        false
    );
    assert_eq!(json["config"]["uiLayout"]["widgets"][0]["fontSize"], 74.0);
    assert_eq!(
        convert_beat_file_to_document(beat, None).ui_layout,
        doc.ui_layout
    );
    export_beat_file(&doc, &fixture.0.join("chart.beat")).unwrap();
    assert_eq!(
        load_song_folder(&fixture.0).unwrap().ui_layout,
        doc.ui_layout
    );
    assert_eq!(doc, original);

    let mut legacy = serde_json::to_value(doc).unwrap();
    legacy.as_object_mut().unwrap().remove("ui_layout");
    fs::write(&project, serde_json::to_vec(&legacy).unwrap()).unwrap();
    assert!(load_project_file(&project).unwrap().ui_layout.is_none());
}

#[test]
fn removing_layout_survives_beat_export_beside_stale_config() {
    let fixture = Fixture::new();
    let config = SongConfig {
        chart_file: "chart.beat".into(),
        ui_layout: Some(custom_layout()),
        ..Default::default()
    };
    fs::write(
        fixture.0.join("config.json"),
        serde_json::to_vec(&config).unwrap(),
    )
    .unwrap();
    let path = fixture.0.join("chart.beat");
    fs::write(&path, serde_json::to_vec(&BeatFile::default()).unwrap()).unwrap();
    assert_eq!(load_chart_file(&path).unwrap().ui_layout, config.ui_layout);
    for layout in [None, Some(UiLayout::reset())] {
        let doc = ProjectDocument {
            ui_layout: layout,
            ..Default::default()
        };
        export_beat_file(&doc, &path).unwrap();
        let beat: BeatFile = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(beat.config.ui_layout, Some(UiLayout::reset()));
        assert_eq!(
            load_chart_file(&path).unwrap().ui_layout,
            Some(UiLayout::reset())
        );
        assert_eq!(
            load_song_folder(&fixture.0).unwrap().ui_layout,
            Some(UiLayout::reset())
        );
    }
}

#[test]
fn chart_raw_and_quoted_json_round_trip_and_null_inherits_config() {
    let fixture = Fixture::new();
    let config = SongConfig {
        chart_file: "notes.chart".into(),
        ui_layout: Some(custom_layout()),
        ..Default::default()
    };
    fs::write(
        fixture.0.join("config.json"),
        serde_json::to_vec(&config).unwrap(),
    )
    .unwrap();
    let path = fixture.0.join("notes.chart");
    for field in ["", "UILayout = null"] {
        fs::write(
            &path,
            format!("[Song]\n{{\nResolution = 192\n{field}\n}}\n"),
        )
        .unwrap();
        assert_eq!(load_chart_file(&path).unwrap().ui_layout, config.ui_layout);
        assert_eq!(
            load_song_folder(&fixture.0).unwrap().ui_layout,
            config.ui_layout
        );
    }
    for layout in [Some(custom_layout()), Some(UiLayout::reset()), None] {
        let mut doc = ProjectDocument {
            ui_layout: layout.clone(),
            ..Default::default()
        };
        doc.song_metadata
            .custom_properties
            .insert("uilayout".into(), "stale".into());
        let text = serialize_chart(&doc);
        assert_eq!(
            text.lines()
                .filter(|line| line.trim().to_ascii_lowercase().starts_with("uilayout ="))
                .count(),
            1
        );
        assert!(text.contains("  UILayout = {"));
        let expected = Some(layout.unwrap_or_default());
        assert_eq!(parse_chart(&text).unwrap().ui_layout, expected);
        export_chart_file(&doc, &path).unwrap();
        assert_eq!(load_chart_file(&path).unwrap().ui_layout, expected);
        assert_eq!(load_song_folder(&fixture.0).unwrap().ui_layout, expected);
    }
    let json = serde_json::to_string(&custom_layout()).unwrap();
    let quoted = serde_json::to_string(&json).unwrap();
    let text = format!("[Song]\n{{\nUILayout = {quoted}\n}}\n");
    assert_eq!(parse_chart(&text).unwrap().ui_layout, Some(custom_layout()));
    assert!(parse_chart("[Song]\n{\nUILayout = nope\n}\n")
        .unwrap_err()
        .to_string()
        .contains("Diseño de UI inválido"));
}

#[test]
fn folder_and_zip_export_layout_and_font_consistently() {
    let fixture = Fixture::new();
    let font = fixture.0.join("chosen.ttf");
    let font_bytes = include_bytes!("../../editor_core/tests/fixtures/demo.ttf");
    fs::write(&font, font_bytes).unwrap();
    for layout in [Some(custom_layout()), None] {
        let doc = ProjectDocument {
            ui_layout: layout.clone(),
            font_file: font.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let original = doc.clone();
        let expected = Some(layout.unwrap_or_default());
        let folder = fixture.0.join("export");
        export_song_folder(&doc, &folder, false).unwrap();
        assert_eq!(load_song_folder(&folder).unwrap().ui_layout, expected);
        let config: SongConfig =
            serde_json::from_slice(&fs::read(folder.join("config.json")).unwrap()).unwrap();
        assert_eq!(config.ui_layout, expected);
        assert_eq!(config.font_file, "custom-font.ttf");
        let output = fixture.0.join("package.zip");
        export_package_zip(&doc, &[], &output).unwrap();
        let mut archive = zip::ZipArchive::new(fs::File::open(&output).unwrap()).unwrap();
        let mut read = |name: &str| {
            let mut bytes = Vec::new();
            archive
                .by_name(name)
                .unwrap()
                .read_to_end(&mut bytes)
                .unwrap();
            bytes
        };
        let beat: BeatFile = serde_json::from_slice(&read("notes.beat")).unwrap();
        let config: SongConfig = serde_json::from_slice(&read("config.json")).unwrap();
        let chart = String::from_utf8(read("notes.chart")).unwrap();
        assert_eq!(beat.config.ui_layout, expected);
        assert_eq!(config.ui_layout, expected);
        assert_eq!(parse_chart(&chart).unwrap().ui_layout, expected);
        assert_eq!(read("custom-font.ttf"), font_bytes);
        assert_eq!(doc, original);
    }
}

#[test]
fn invalid_layout_fails_before_creating_or_replacing_export_files_or_media() {
    let fixture = Fixture::new();
    let background = fixture.0.join("scene.png");
    fs::write(&background, b"background").unwrap();
    let mut invalids = Vec::new();
    let mut layout = custom_layout();
    layout.widgets[0].width = 0.0;
    invalids.push(layout);
    let mut layout = custom_layout();
    layout.widgets[0].id = "health".into();
    invalids.push(layout);
    let mut layout = custom_layout();
    layout.widgets[0].font_size = f32::NAN;
    invalids.push(layout);
    let mut layout = custom_layout();
    layout.widgets.push(layout.widgets[0].clone());
    invalids.push(layout);
    for layout in invalids {
        let doc = ProjectDocument {
            ui_layout: Some(layout),
            background_file: background.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let folder = fixture.0.join("export");
        assert!(export_song_folder(&doc, &folder, false).is_err());
        assert!(!folder.exists());
        for extension in ["beat", "chart", "zip"] {
            let output = fixture.0.join(format!("existing.{extension}"));
            fs::write(&output, b"previous content").unwrap();
            let result = match extension {
                "beat" => export_beat_file(&doc, &output),
                "chart" => export_chart_file(&doc, &output),
                _ => export_package_zip(&doc, &[], &output),
            };
            assert!(result.is_err());
            assert_eq!(fs::read(&output).unwrap(), b"previous content");
            assert!(!fixture.0.join("background.png").exists());
        }
    }
}
