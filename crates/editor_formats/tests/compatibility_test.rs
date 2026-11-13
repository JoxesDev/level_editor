use editor_core::commands::{Command, HistoryManager};
use editor_core::document::{BpmChange, Note, ProjectDocument};
use editor_core::validation::validate_document;
use editor_formats::exporter::convert_document_to_beat_file;
use editor_formats::importer::load_song_folder;
use editor_lyrics::lrc::parse_lrc;
use editor_lyrics::yrc::parse_yrc;
use editor_timing::converter::TimingEngine;
use std::path::Path;

#[test]
fn test_load_real_game_song_1800() {
    let song_folder =
        Path::new(r"C:\Users\josem\MusicGame2Ds\Assets\StreamingAssets\Songs\1800-bbnos-ironmouse");
    if !song_folder.exists() {
        eprintln!(
            "Carpeta de canción de prueba no encontrada en {}",
            song_folder.display()
        );
        return;
    }

    let doc = load_song_folder(song_folder).expect("Debe cargar correctamente la canción 1800");

    assert_eq!(doc.title, "1-800");
    assert_eq!(doc.artist, "bbno$ ft. Iron Mouse");
    assert_eq!(doc.resolution, 192);

    // Verify tracks
    let track_names: Vec<String> = doc.tracks.iter().map(|t| t.name.clone()).collect();
    assert!(track_names.contains(&"ExpertKeyboard".to_string()));
    assert!(track_names.contains(&"ExpertDrums".to_string()));

    // Verify events
    assert!(!doc.events.is_empty());
    assert!(doc.events.iter().any(|e| e.event_name == "bg.rain.start"));
    assert!(doc.events.iter().any(|e| e.event_name == "bg.flash"));

    // Verify lyrics
    assert!(!doc.lyrics.main.is_empty());
    let first_line = &doc.lyrics.main[0];
    assert!(first_line.text.contains("Still on that"));
    assert_eq!(first_line.words.len(), 3);
    assert_eq!(first_line.words[0].text, "Still");
    assert_eq!(first_line.words[1].text, "on");
    assert_eq!(first_line.words[2].text, "that-");

    // Verify round-trip conversion to BeatFile
    let beat_file = convert_document_to_beat_file(&doc);
    assert_eq!(beat_file.config.title, doc.title);
    assert_eq!(beat_file.tracks.len(), doc.tracks.len());
    assert_eq!(beat_file.events.len(), doc.events.len());
    assert_eq!(beat_file.lyrics.len(), doc.lyrics.main.len());
}

#[test]
fn test_timing_engine_matches_unity() {
    let bpms = vec![
        BpmChange {
            tick: 0,
            bpm: 120.0,
        },
        BpmChange {
            tick: 768,
            bpm: 150.0,
        },
    ];
    let timing = TimingEngine::new(192, 0.0, &bpms);

    // At tick 0: 0.0s
    assert_eq!(timing.tick_to_seconds(0), 0.0);

    // At tick 192 (1 beat at 120 bpm = 60/120 = 0.5s):
    let sec_192 = timing.tick_to_seconds(192);
    assert!((sec_192 - 0.5).abs() < 1e-4);

    // At tick 768 (4 beats at 120 bpm = 2.0s):
    let sec_768 = timing.tick_to_seconds(768);
    assert!((sec_768 - 2.0).abs() < 1e-4);

    // At tick 768 + 192 (1 beat at 150 bpm = 60/150 = 0.4s -> 2.4s):
    let sec_960 = timing.tick_to_seconds(960);
    assert!((sec_960 - 2.4).abs() < 1e-4);

    // Inverse check: seconds_to_tick
    assert_eq!(timing.seconds_to_tick(0.0), 0);
    assert_eq!(timing.seconds_to_tick(0.5), 192);
    assert_eq!(timing.seconds_to_tick(2.0), 768);
    assert_eq!(timing.seconds_to_tick(2.4), 960);
}

#[test]
fn test_yrc_parser() {
    let yrc_sample = "[1000,900](1000,400,0)Hola (1400,500,0)mundo";
    let lines = parse_yrc(yrc_sample).expect("Debe parsear YRC");

    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].time, 1.0);
    assert_eq!(lines[0].words.len(), 2);

    assert_eq!(lines[0].words[0].text, "Hola ");
    assert_eq!(lines[0].words[0].time, 1.0);
    assert_eq!(lines[0].words[0].duration, 0.4);

    assert_eq!(lines[0].words[1].text, "mundo");
    assert_eq!(lines[0].words[1].time, 1.4);
    assert_eq!(lines[0].words[1].duration, 0.5);
}

#[test]
fn test_lrc_parser_with_offset() {
    let lrc_sample = "[offset:200]\n[00:01.00]Primera línea\n[00:02.50]Segunda línea";
    let lines = parse_lrc(lrc_sample).expect("Debe parsear LRC");

    assert_eq!(lines.len(), 2);
    // 1.0s + 0.2s offset = 1.2s
    assert!((lines[0].time - 1.2).abs() < 1e-3);
    assert_eq!(lines[0].text, "Primera línea");

    // 2.5s + 0.2s offset = 2.7s
    assert!((lines[1].time - 2.7).abs() < 1e-3);
}

#[test]
fn test_validation_detects_errors() {
    let mut doc = ProjectDocument::default();
    doc.tracks[0].notes.push(Note::new_tap(100, 1));
    doc.tracks[0].notes.push(Note::new_tap(100, 1)); // Duplicate note in same lane/tick!

    let diags = validate_document(&doc);
    assert!(diags
        .iter()
        .any(|d| d.message.contains("Dos notas simultáneas")));
}

#[test]
fn test_history_undo_redo() {
    let mut doc = ProjectDocument::default();
    let mut history = HistoryManager::new();

    assert_eq!(doc.tracks[0].notes.len(), 0);

    let note = Note::new_tap(192, 2);
    let cmd = Command::AddNotes {
        track_index: 0,
        notes: vec![note],
    };

    history.execute(cmd, &mut doc);
    assert_eq!(doc.tracks[0].notes.len(), 1);

    // Undo
    assert!(history.undo(&mut doc));
    assert_eq!(doc.tracks[0].notes.len(), 0);

    // Redo
    assert!(history.redo(&mut doc));
    assert_eq!(doc.tracks[0].notes.len(), 1);
}
