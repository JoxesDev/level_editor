use editor_core::document::*;
use editor_formats::{
    chart_format::{parse_chart, serialize_chart},
    exporter::convert_document_to_beat_file,
    importer::convert_beat_file_to_document,
    project_format::{load_project_file, save_project_file},
};

#[test]
fn beat_round_trip_retains_editor_data_and_unknown_game_fields() {
    let mut doc = ProjectDocument {
        time_signatures: vec![
            TimeSignatureChange {
                tick: 0,
                numerator: 3,
                denominator_power: 2,
            },
            TimeSignatureChange {
                tick: 576,
                numerator: 6,
                denominator_power: 3,
            },
        ],
        ..Default::default()
    };
    doc.bpm_changes.push(BpmChange {
        tick: 576,
        bpm: 150.125,
    });
    doc.song_metadata.album = "Álbum del editor".into();
    doc.song_metadata
        .custom_properties
        .insert("CustomFlag".into(), "éxito".into());
    doc.tracks[0].star_power_phrases.push(StarPowerPhrase {
        id: uuid::Uuid::new_v4(),
        tick: 192,
        length: 384,
    });
    doc.lyrics.main.push(LyricsLine { anim: None,
        time: 1.0,
        text: "hola mundo".into(),
        words: vec![
            LyricsWord::new(1.0, 0.2, "hola"),
            LyricsWord::new(1.3, 0.5, "mundo"),
        ],
    });
    doc.lyrics.translation = Some(vec![LyricsLine::new(1.0, "hello world")]);
    doc.lyrics.romanization = Some(vec![LyricsLine::new(1.0, "hola mundo")]);
    doc.lyrics.main[0].words[1].position = Some(LyricPosition { x: 1520.0, y: 340.0 });
    doc.lyrics.main[0].words[1].scale = Some(1.75);
    doc.unknown_fields
        .insert("futureGameFeature".into(), serde_json::json!({"value":42}));
    let beat = convert_document_to_beat_file(&doc);
    let beat = serde_json::from_str(&serde_json::to_string(&beat).unwrap()).unwrap();
    let loaded = convert_beat_file_to_document(beat, None);
    assert_eq!(loaded.time_signatures, doc.time_signatures);
    assert_eq!(loaded.bpm_changes, doc.bpm_changes);
    assert_eq!(loaded.song_metadata, doc.song_metadata);
    assert_eq!(
        loaded.tracks[0].star_power_phrases,
        doc.tracks[0].star_power_phrases
    );
    assert_eq!(loaded.lyrics, doc.lyrics);
    let chart = parse_chart(&serialize_chart(&doc)).unwrap();
    assert_eq!(chart.lyrics.main, doc.lyrics.main);

    let path = std::env::temp_dir().join(format!("lyric-position-{}.beatproj", uuid::Uuid::new_v4()));
    save_project_file(&doc, &path).unwrap();
    assert_eq!(load_project_file(&path).unwrap().lyrics, doc.lyrics);
    std::fs::remove_file(path).unwrap();
    assert_eq!(
        loaded.unknown_fields["futureGameFeature"],
        doc.unknown_fields["futureGameFeature"]
    );
}

#[test]
fn native_project_preserves_stems_and_opens_legacy_projects() {
    let mut doc = ProjectDocument::default();
    doc.audio_stems.push(AudioStemSettings {
        id: "vocals".into(),
        path: std::path::PathBuf::from("C:/Songs/vocals.ogg"),
        volume: 0.7,
        muted: false,
        solo: true,
    });
    let path =
        std::env::temp_dir().join(format!("native-project-{}.beatproj", uuid::Uuid::new_v4()));
    save_project_file(&doc, &path).unwrap();
    let loaded = load_project_file(&path).unwrap();
    assert_eq!(loaded.audio_stems, doc.audio_stems);
    std::fs::remove_file(path).unwrap();
    let mut legacy = serde_json::to_value(&doc).unwrap();
    for key in ["audio_stems", "time_signatures", "song_metadata"] {
        legacy.as_object_mut().unwrap().remove(key);
    }
    for track in legacy["tracks"].as_array_mut().unwrap() {
        track.as_object_mut().unwrap().remove("star_power_phrases");
    }
    let old: ProjectDocument = serde_json::from_value(legacy).unwrap();
    assert_eq!(old.time_signatures, default_time_signatures());
    assert!(old.audio_stems.is_empty());
    assert!(old.tracks[0].star_power_phrases.is_empty());
}
