use editor_core::keyframes::{KeyframeClip, Property};
use editor_core::{ChartEvent, ProjectDocument};
use editor_formats::chart_format::{parse_chart, serialize_chart};
use editor_formats::{convert_beat_file_to_document, convert_document_to_beat_file};

#[test]
fn customized_effects_survive_project_beat_and_chart_and_export_the_unity_contract() {
    use editor_core::effect_settings::EffectSettings;
    let settings=EffectSettings { use_color:true, color:"#FF3355".into(), color2_enabled:true,
        noise_mode:"grain".into(), noise_blend:"alternate".into(), noise_density:0.27,
        noise_scale:2.0, noise_speed:13.0, noise_bands:0.2, vignette_softness:0.8,
        blur_radius:25.0, pixel_size:80.0, pixel_aspect:2.0, bar_mode:"both".into(),
        center_x:0.3, center_y:0.6, glitch_rgb:0.05, glow_gain:4.0,
        particle_size:1.7, particle_speed:0.6, particle_shape:"circle".into(),
        r#repeat:true, seed:1234, ..Default::default() };
    let document = ProjectDocument {
        events: Property::ALL
            .into_iter()
            .map(|target| {
                let mut clip = KeyframeClip::new(target);
                clip.settings = Some(settings.clone());
                ChartEvent::new(192, clip.event_name())
            })
            .collect(),
        ..Default::default()
    };
    let project:ProjectDocument=serde_json::from_str(&serde_json::to_string(&document).unwrap()).unwrap();
    let beat=convert_document_to_beat_file(&document);
    let serialized=serde_json::to_string_pretty(&beat).unwrap();
    let imported=convert_beat_file_to_document(serde_json::from_str(&serialized).unwrap(),None);
    let chart=parse_chart(&serialize_chart(&document)).unwrap();
    for decoded in [project,imported,chart] {
        for (original,roundtrip) in document.events.iter().zip(decoded.events.iter()) {
            assert_eq!(KeyframeClip::parse(&original.event_name),KeyframeClip::parse(&roundtrip.event_name));
            assert!(KeyframeClip::parse(&roundtrip.event_name).unwrap().settings.unwrap().valid());
        }
    }
    if let Some(directory)=std::env::var_os("MUSICGAME_EFFECT_CONTRACT_FIXTURES") {
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(std::path::Path::new(&directory).join("customized-effects.beat"),serialized).unwrap();
        std::fs::write(std::path::Path::new(&directory).join("settings-defaults.json"),serde_json::to_string(&EffectSettings::default()).unwrap()).unwrap();
    }
}

#[test]
fn keyframes_survive_project_beat_and_text_chart_round_trips() {
    let mut doc = ProjectDocument::default();
    let clip = KeyframeClip::new(Property::BackgroundColor);
    doc.events = vec![ChartEvent::new(384, clip.event_name())];
    let project: ProjectDocument =
        serde_json::from_str(&serde_json::to_string(&doc).unwrap()).unwrap();
    assert_eq!(project.events, doc.events);
    let beat = convert_document_to_beat_file(&doc);
    let encoded = serde_json::to_string(&beat).unwrap();
    let beat = serde_json::from_str(&encoded).unwrap();
    let imported = convert_beat_file_to_document(beat, None);
    let chart = parse_chart(&serialize_chart(&doc)).unwrap();
    for roundtrip in [imported, chart] {
        assert_eq!(roundtrip.events[0].tick, 384);
        assert_eq!(
            KeyframeClip::parse(&roundtrip.events[0].event_name),
            Some(clip.clone())
        );
    }
}

#[test]
fn new_effect_destinations_and_shake_settings_survive_game_export() {
    use editor_core::keyframes::{ElementTarget, ShakeAxis};
    for target in Property::ALL {
        let mut clip = KeyframeClip::new(target);
        clip.all_elements = false;
        clip.elements = vec![ElementTarget::Notes, ElementTarget::Score];
        clip.frequency = 12.5;
        clip.speed = 3.2;
        clip.axis = ShakeAxis::All;
        let document = ProjectDocument {
            events: vec![ChartEvent::new(192, clip.event_name())],
            ..Default::default()
        };
        let beat = convert_document_to_beat_file(&document);
        let beat = serde_json::from_str(&serde_json::to_string(&beat).unwrap()).unwrap();
        for imported in [
            convert_beat_file_to_document(beat, None),
            parse_chart(&serialize_chart(&document)).unwrap(),
        ] {
            assert_eq!(
                KeyframeClip::parse(&imported.events[0].event_name),
                Some(clip.clone())
            );
        }
    }
}

#[test]
fn lyric_scopes_offsets_and_animation_parameters_survive_all_formats() {
    use editor_core::document::{LyricAnimSet, LyricAnimSpec, LyricOffset, LyricsLine, LyricsWord};
    let mut document = ProjectDocument::default();
    document.lyrics.disable_default_pop = true;
    let mut line = LyricsLine::new(1.25, "Hola mundo");
    line.anim = Some(LyricAnimSet {
        scope: Some("char".into()),
        offset: Some(LyricOffset { x: 120.0, y: -45.0 }),
        r#in: vec![LyricAnimSpec { anim_type: "scatterIn".into(), duration: 0.6, stagger: 0.025, seed: 1024, ..Default::default() }],
        out: vec![LyricAnimSpec { anim_type: "explodeOut".into(), duration: 0.3, ease: "inSine".into(), ..Default::default() }],
        ..Default::default()
    });
    let mut word = LyricsWord::new(1.25, 1.2, "Hola");
    word.anim = Some(LyricAnimSet { scope: Some("word".into()), effects: vec![LyricAnimSpec { anim_type: "float".into(), amp: 8.0, ..Default::default() }], ..Default::default() });
    line.words = vec![word, LyricsWord::new(2.45, 1.0, "mundo")];
    document.lyrics.main.push(line);
    let beat = convert_document_to_beat_file(&document);
    let encoded = serde_json::to_value(&beat).unwrap();
    assert_eq!(encoded["disableLyricPop"], true);
    let beat = serde_json::from_value(encoded).unwrap();
    let project: ProjectDocument = serde_json::from_str(&serde_json::to_string(&document).unwrap()).unwrap();
    for decoded in [project, convert_beat_file_to_document(beat, None), parse_chart(&serialize_chart(&document)).unwrap()] {
        assert_eq!(decoded.lyrics, document.lyrics);
    }
}
