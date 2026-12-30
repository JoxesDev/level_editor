//! Exercise the real workspace through egui input and its clipped paint output.
//! No native window or Unity process is needed, and a single document/context is
//! retained across maximize/restore-sized frames to catch stale layout state.

use crate::app_state::{AppState, EditorTab};
use crate::render_helpers::UNITY_RECEPTOR_SCREEN_Y;
use crate::theme::{apply_capcut_theme, COLOR_BG};
use editor_timing::snap::SnapDivision;
use egui::{
    pos2, vec2, Color32, Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect,
    Shape, Vec2,
};

#[derive(Clone, Debug)]
struct PaintedText {
    text: String,
    rect: Rect,
    clip: Rect,
}

#[derive(Default)]
struct Scene {
    texts: Vec<PaintedText>,
    copied_text: String,
    fills: Vec<(Rect, Color32, Rect)>,
    images: Vec<(Rect, egui::TextureId, Rect)>,
    lines: Vec<([Pos2; 2], Color32)>,
}

impl Scene {
    fn collect(&mut self, shape: &Shape, clip: Rect) {
        match shape {
            Shape::Vec(shapes) => {
                for shape in shapes {
                    self.collect(shape, clip);
                }
            }
            Shape::Text(text) => self.texts.push(PaintedText {
                text: text.galley.text().to_owned(),
                rect: Rect::from_min_size(text.pos, text.galley.size()),
                clip,
            }),
            Shape::Rect(rect) => {
                self.fills.push((rect.rect, rect.fill, clip));
                // egui::Image paints an unrotated image as a textured Rect.
                if rect.fill_texture_id != egui::TextureId::default() {
                    self.images.push((rect.rect, rect.fill_texture_id, clip));
                }
            }
            Shape::Mesh(mesh) => self
                .images
                .push((mesh.calc_bounds(), mesh.texture_id, clip)),
            Shape::LineSegment { points, stroke } => {
                if let egui::epaint::ColorMode::Solid(color) = stroke.color {
                    self.lines.push((*points, color));
                }
            }
            _ => {}
        }
    }

    fn text(&self, label: &str) -> &PaintedText {
        self.texts
            .iter()
            .find(|text| text.text == label)
            .unwrap_or_else(|| panic!("Missing {label:?}; painted labels: {:?}", self.texts))
    }

    fn visible_text(&self, label: &str) -> Rect {
        let text = self.text(label);
        assert!(
            text.clip.expand(1.0).contains_rect(text.rect),
            "{label:?} is clipped: text={:?}, clip={:?}",
            text.rect,
            text.clip,
        );
        text.rect
    }

    /// Like `visible_text`, but skips the header so tab names do not shadow panel labels.
    fn content_text(&self, label: &str) -> Rect {
        self.texts
            .iter()
            .rev()
            .find(|text| text.text == label)
            .unwrap_or_else(|| panic!("Missing {label:?}"))
            .rect
    }

    fn largest_fill(&self, color: Color32) -> Rect {
        self.fills
            .iter()
            .filter(|(_, fill, _)| *fill == color)
            .max_by(|(a, _, _), (b, _, _)| a.area().total_cmp(&b.area()))
            .map(|(rect, _, _)| *rect)
            .unwrap_or_else(|| panic!("Missing background {color:?}"))
    }
}

struct Workspace {
    ctx: Context,
    state: AppState,
    size: Vec2,
    dpi: f32,
    time: f64,
}

#[test]
fn gemini_review_menu_copies_the_request_and_applies_only_marked_changes() {
    let mut app = Workspace::new();
    let original = editor_core::document::Note::new_tap(192, 3);
    app.state.document.tracks[0].notes.push(original.clone());

    let scene = app.settle();
    app.click(scene.visible_text("Análisis").center());
    let scene = app.settle();
    app.click(scene.visible_text("Revisar chart con Gemini…").center());
    let scene = app.settle();
    let copy = scene.visible_text("Copiar instrucción para Gemini").center();
    app.frame(vec![Event::PointerMoved(copy), pointer_button(copy, PointerButton::Primary, true)]);
    let copied = app.frame(vec![pointer_button(copy, PointerButton::Primary, false)]);
    let context: serde_json::Value =
        serde_json::from_str(copied.copied_text.lines().last().unwrap()).unwrap();
    assert_eq!(context["notas"], serde_json::json!([[192, 3, 0]]));

    let response = serde_json::json!({
        "solicitud": context["solicitud"],
        "cambios": [{"accion":"cambiar_carril","tick":192,"carril":3,"destino":1,"motivo":"Caja"}]
    });
    let scene = app.settle();
    app.click(scene.visible_text("Pega aquí el JSON que respondió Gemini").center());
    app.frame(vec![Event::Paste(response.to_string())]);
    let scene = app.settle();
    app.click(scene.visible_text("Revisar respuesta").center());
    let scene = app.settle();
    assert_eq!(app.state.document.tracks[0].notes, std::slice::from_ref(&original));
    app.click(scene.visible_text("Carril 3 → 1").center());
    let scene = app.settle();
    app.click(scene.visible_text("Aplicar cambios marcados (1)").center());
    assert_eq!(app.state.document.tracks[0].notes[0].lane, 1);
    assert!(app.state.undo());
    assert_eq!(app.state.document.tracks[0].notes, [original]);
}

#[test]
fn noise_customization_is_in_properties_and_applies_as_one_undoable_change() {
    use editor_core::{ChartEvent,keyframes::{KeyframeClip,Property}};
    let mut app=Workspace::new();app.size=vec2(1920.0,1200.0);
    app.state.active_tab=EditorTab::Efectos;
    let mut clip=KeyframeClip::new(Property::Noise);clip.keys.truncate(1);clip.keys[0].value=0.3;
    let original=ChartEvent::new(0,clip.event_name());app.state.document.events=vec![original.clone()];app.state.selected_events.insert(original.id);
    let scene=app.settle();
    scene.visible_text("Modo de ruido");scene.visible_text("Densidad");scene.visible_text("Escala del grano");
    app.click(scene.visible_text("Estática TV").center());
    let scene=app.settle();app.click(scene.visible_text("Grano").center());
    assert_eq!(app.state.document.events,vec![original.clone()]);
    let scene=app.settle();app.click(scene.visible_text("Aplicar cambios").center());
    let saved=KeyframeClip::parse(&app.state.document.events[0].event_name).unwrap();
    assert_eq!(saved.settings.unwrap().noise_mode,"grain");
    app.state.history.undo(&mut app.state.document);assert_eq!(app.state.document.events,vec![original]);
    app.state.history.redo(&mut app.state.document);
    assert_eq!(KeyframeClip::parse(&app.state.document.events[0].event_name).unwrap().settings.unwrap().noise_mode,"grain");
}

#[test]
fn noise_film_mode_is_selectable_and_relabels_its_controls() {
    use editor_core::{ChartEvent,keyframes::{KeyframeClip,Property}};
    let mut app=Workspace::new();app.size=vec2(1920.0,1200.0);
    app.state.active_tab=EditorTab::Efectos;
    let mut clip=KeyframeClip::new(Property::Noise);clip.keys.truncate(1);clip.keys[0].value=0.3;
    let original=ChartEvent::new(0,clip.event_name());app.state.document.events=vec![original.clone()];app.state.selected_events.insert(original.id);
    let scene=app.settle();
    app.click(scene.visible_text("Estática TV").center());
    let scene=app.settle();app.click(scene.visible_text("Grano de película").center());
    let scene=app.settle();scene.visible_text("Aspereza");scene.visible_text("Ruido de color");
    app.click(scene.visible_text("Aplicar cambios").center());
    let saved=KeyframeClip::parse(&app.state.document.events[0].event_name).unwrap();
    assert_eq!(saved.settings.unwrap().noise_mode,"film");
}

#[test]
fn legacy_flash_exposes_its_colors_without_mutating_the_document_until_apply() {
    use editor_core::{ChartEvent,effects::{parse_event_string,EffectCategory,BgEffect}};
    let mut app=Workspace::new();app.size=vec2(1920.0,1200.0);app.state.active_tab=EditorTab::Efectos;
    let original=ChartEvent::new(0,"bg.flash");app.state.document.events=vec![original.clone()];app.state.selected_events.insert(original.id);
    let scene=app.settle();scene.visible_text("Opacidad máxima");scene.visible_text("Patrón del flash");
    app.click(scene.visible_text("Segundo color").center());
    assert_eq!(app.state.document.events,vec![original.clone()]);
    let scene=app.settle();scene.visible_text("Color secundario");app.click(scene.visible_text("Aplicar cambios").center());
    let EffectCategory::Background(BgEffect::Flash(config))=parse_event_string(&app.state.document.events[0].event_name) else {panic!("flash config")};
    assert_eq!(config.color2.as_deref(),Some("#00D2FF"));
    app.state.history.undo(&mut app.state.document);assert_eq!(app.state.document.events,vec![original]);
}

#[test]
fn flash_inspector_applies_the_draft_to_all_flashes_in_one_undo() {
    use editor_core::{
        effects::{parse_event_string, BgEffect, EffectCategory, FlashConfig},
        ChartEvent,
    };
    let mut app = Workspace::new();
    app.size = vec2(1920.0, 1080.0);
    app.state.active_tab = EditorTab::Efectos;
    let template = FlashConfig {
        duration: Some(0.72),
        alpha: Some(0.65),
        speed: Some(12.5),
        mode: Some("wave".into()),
        decay: Some("linear".into()),
        color: Some("#AB1234".into()),
        color3: Some("#EF5678".into()),
        ..Default::default()
    };
    let original = vec![
        ChartEvent::new(48, template.format_event()),
        ChartEvent::new(96, "bg.flash=#0033FF"),
        ChartEvent::new(192, "cam.flash(dur=0.5,color=#ABCDEF)"),
        ChartEvent::new(240, "el.flash"),
        ChartEvent::new(288, "bg.shake"),
    ];
    app.state.document.events = original.clone();
    app.state.selected_events.insert(original[0].id);

    let scene = app.settle();
    app.click(scene.visible_text("Segundo color").center());
    assert_eq!(app.state.document.events, original);
    let scene = app.settle();
    app.click(scene.visible_text("Aplicar a todos los flashes").center());

    let expected = EffectCategory::Background(BgEffect::Flash(FlashConfig {
        color2: Some("#00D2FF".into()),
        ..template
    }));
    for (saved, previous) in app.state.document.events[..3].iter().zip(&original) {
        assert_eq!(saved.id, previous.id);
        assert_eq!(saved.tick, previous.tick);
        assert_eq!(parse_event_string(&saved.event_name), expected);
    }
    assert_eq!(app.state.document.events[3..], original[3..]);
    let applied = app.state.document.events.clone();
    let scene = app.settle();
    app.click(scene.visible_text("Aplicar a todos los flashes").center());
    app.state.undo();
    assert_eq!(app.state.document.events, original);
    app.state.history.redo(&mut app.state.document);
    assert_eq!(app.state.document.events, applied);
}

#[test]
fn empty_effect_selection_is_visible_and_cannot_be_applied_until_a_target_is_chosen() {
    use editor_core::{ChartEvent, keyframes::{ElementTarget, KeyframeClip, Property}};
    let mut app = Workspace::new();
    app.size = vec2(1920.0, 1200.0);
    app.state.active_tab = EditorTab::Efectos;
    let mut clip = KeyframeClip::new(Property::ElementsOpacity);
    clip.keys.truncate(1);
    clip.keys[0].value = 0.5;
    let event = ChartEvent::new(0, clip.event_name());
    app.state.document.events = vec![event.clone()];
    app.state.selected_events.insert(event.id);
    let scene = app.settle();
    app.click(scene.visible_text("A elección").center());
    for target in ElementTarget::ALL {
        let scene = app.settle();
        app.click(scene.content_text(target.label()).center());
    }
    let scene = app.settle();
    scene.visible_text("No hay elementos seleccionados.");
    app.click(scene.visible_text("Aplicar cambios").center());
    assert_eq!(app.state.document.events, vec![event.clone()]);
    let scene = app.settle();
    app.click(scene.content_text("Notas").center());
    let scene = app.settle();
    assert!(!scene.texts.iter().any(|t| t.text == "No hay elementos seleccionados."));
    app.click(scene.visible_text("Aplicar cambios").center());
    let saved = KeyframeClip::parse(&app.state.document.events[0].event_name).unwrap();
    assert!(!saved.all_elements);
    assert_eq!(saved.elements, vec![ElementTarget::Notes]);
    app.state.history.undo(&mut app.state.document);
    assert_eq!(app.state.document.events, vec![event]);
}

#[test]
fn existing_empty_opacity_can_be_repaired_by_selecting_all_and_undone() {
    use editor_core::{ChartEvent, keyframes::{KeyframeClip, Property}};
    let mut app = Workspace::new();
    app.size = vec2(1920.0, 1200.0);
    app.state.active_tab = EditorTab::Efectos;
    let mut clip = KeyframeClip::new(Property::ElementsOpacity);
    clip.keys.truncate(1);
    clip.all_elements = false;
    let event = ChartEvent::new(0, clip.event_name());
    app.state.document.events = vec![event.clone()];
    app.state.selected_events.insert(event.id);
    let scene = app.settle();
    scene.visible_text("No hay elementos seleccionados.");
    app.click(scene.visible_text("Todos").center());
    let scene = app.settle();
    assert!(!scene.texts.iter().any(|t| t.text == "No hay elementos seleccionados."));
    app.click(scene.visible_text("Aplicar cambios").center());
    assert!(KeyframeClip::parse(&app.state.document.events[0].event_name).unwrap().all_elements);
    app.state.history.undo(&mut app.state.document);
    assert_eq!(app.state.document.events, vec![event]);
    app.settle().visible_text("No hay elementos seleccionados.");
}

#[test]
fn film_grain_is_found_in_the_effects_catalog_and_adds_a_film_clip() {
    use editor_core::keyframes::KeyframeClip;
    let mut app = Workspace::new();
    app.state.active_tab = EditorTab::Efectos;
    let scene = app.settle();
    app.click(scene.visible_text("Buscar efecto...").center());
    app.frame(vec![Event::Text("gra".into())]);
    let scene = app.settle();
    let button = scene.texts.iter().rev()
        .find(|text| text.text == "Grano de película" && text.rect.left() < 230.0)
        .unwrap().rect;
    app.click(button.center());
    let clip = app.state.document.events.iter()
        .find_map(|e| KeyframeClip::parse(&e.event_name)).unwrap();
    assert_eq!(clip.settings.unwrap().noise_mode, "film");
}

#[test]
fn effect_target_selection_is_applied_and_undone_with_the_clip() {
    use editor_core::keyframes::{ElementTarget, KeyframeClip};
    let mut app = Workspace::new();
    app.state.active_tab = EditorTab::Efectos;
    let scene = app.settle();
    app.click(scene.visible_text("Buscar efecto...").center());
    app.frame(vec![Event::Text("Opacidad de elementos".into())]);
    let scene = app.settle();
    let button = scene
        .texts
        .iter()
        .rev()
        .find(|text| text.text == "Opacidad de elementos" && text.rect.left() < 230.0)
        .unwrap()
        .rect;
    app.click(button.center());
    let scene = app.settle();
    let before = app
        .state
        .document
        .events
        .iter()
        .find(|event| app.state.selected_events.contains(&event.id))
        .unwrap()
        .clone();
    scene.visible_text("Opacidad");
    app.click(scene.visible_text("A elección").center());
    let scene = app.settle();
    app.click(scene.visible_text("Receptores").center());
    let scene = app.settle();
    assert!(app.state.document.events.contains(&before));
    app.click(scene.visible_text("Aplicar cambios").center());
    let event = app
        .state
        .document
        .events
        .iter()
        .find(|event| event.id == before.id)
        .unwrap();
    let clip = KeyframeClip::parse(&event.event_name).unwrap();
    assert!(!clip.all_elements);
    assert!(clip.affects(ElementTarget::Notes));
    assert!(!clip.affects(ElementTarget::Receptors));
    app.state.history.undo(&mut app.state.document);
    assert!(app.state.document.events.contains(&before));
}

#[test]
fn effects_catalog_creates_fixed_values_and_animation_is_edited_only_in_properties() {
    use editor_core::keyframes::KeyframeClip;
    let mut app = Workspace::new();
    app.state.active_tab = EditorTab::Efectos;
    let scene = app.settle();
    assert!(!scene
        .texts
        .iter()
        .any(|text| text.text.contains("KEYFRAMES") || text.text == "EFECTOS PUNTUALES"));
    app.click(scene.visible_text("Zoom de cámara").center());
    let fixed = app
        .state
        .document
        .events
        .iter()
        .find(|event| app.state.selected_events.contains(&event.id))
        .unwrap()
        .clone();
    let fixed_clip = KeyframeClip::parse(&fixed.event_name).unwrap();
    assert_eq!(fixed_clip.keys.len(), 1);
    assert_eq!(fixed_clip.sample(3.0).value, 1.25);
    let scene = app.settle();
    scene.visible_text("Valor");
    assert!(!scene
        .texts
        .iter()
        .any(|text| text.text == "Tiempo local" || text.text == "+ En el cursor"));
    app.click(scene.visible_text("Keyframes").center());
    let scene = app.settle();
    scene.visible_text("Tiempo local");
    scene.visible_text("+ En el cursor");
    assert!(
        app.state.document.events.contains(&fixed),
        "enabling animation stays a draft until Apply"
    );
    app.click(scene.visible_text("Aplicar cambios").center());
    let animated = app
        .state
        .document
        .events
        .iter()
        .find(|event| event.id == fixed.id)
        .unwrap()
        .clone();
    let clip = KeyframeClip::parse(&animated.event_name).unwrap();
    assert_eq!(clip.keys.len(), 2);
    assert_eq!(
        clip.sample(3.0).value,
        1.25,
        "enabling keyframes preserves the configured value"
    );
    app.state.history.undo(&mut app.state.document);
    assert!(app.state.document.events.contains(&fixed));
    app.state.history.redo(&mut app.state.document);
    let scene = app.settle();
    app.click(scene.visible_text("Keyframes").center());
    let scene = app.settle();
    app.click(scene.visible_text("Aplicar cambios").center());
    let result = app
        .state
        .document
        .events
        .iter()
        .find(|event| event.id == fixed.id)
        .unwrap();
    assert_eq!(
        KeyframeClip::parse(&result.event_name).unwrap().keys.len(),
        1
    );
    app.state.history.undo(&mut app.state.document);
    assert!(app.state.document.events.contains(&animated));
}

#[test]
fn effects_timeline_drag_resize_and_keyframe_selection_work_without_seeking() {
    use editor_core::keyframes::{KeyframeClip, Property};
    let mut app = Workspace::new();
    app.state.active_tab = EditorTab::Efectos;
    let event =
        editor_core::ChartEvent::new(384, KeyframeClip::new(Property::CameraZoom).event_name());
    let id = event.id;
    app.state.document.events = vec![event.clone()];
    let scene = app.settle();
    let block = scene.largest_fill(Color32::from_rgb(28, 69, 77));
    app.click(block.center());
    let scene = app.settle();
    scene.visible_text("Keyframes");
    scene.visible_text("Inicio");
    scene.visible_text("Duración");
    scene.visible_text("Tiempo local");
    scene.visible_text("Valor");
    scene.visible_text("Transición");
    scene.visible_text("Aplicar cambios");
    let start = block.center();
    app.frame(vec![
        Event::PointerMoved(start),
        Event::PointerButton {
            pos: start,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::default(),
        },
    ]);
    app.frame(vec![Event::PointerMoved(start + vec2(10.0, 0.0))]);
    let end = start + vec2(120.0, 0.0);
    app.frame(vec![Event::PointerMoved(end)]);
    assert_eq!(
        app.state.document.events[0], event,
        "drag remains a draft until release"
    );
    app.frame(vec![Event::PointerButton {
        pos: end,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::default(),
    }]);
    assert_eq!(app.state.document.events[0].id, id);
    assert_eq!(app.state.document.events[0].tick, 768);
    assert_eq!(app.state.audio.playhead_seconds, 0.0);
    app.state.history.undo(&mut app.state.document);
    assert_eq!(app.state.document.events[0], event);
    let scene = app.settle();
    let block = scene.largest_fill(Color32::from_rgb(28, 69, 77));
    let start = block.right_center() - vec2(2.0, 0.0);
    app.frame(vec![
        Event::PointerMoved(start),
        Event::PointerButton {
            pos: start,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::default(),
        },
    ]);
    app.frame(vec![Event::PointerMoved(start + vec2(10.0, 0.0))]);
    let end = start + vec2(120.0, 0.0);
    app.frame(vec![Event::PointerMoved(end)]);
    app.frame(vec![Event::PointerButton {
        pos: end,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::default(),
    }]);
    let clip = KeyframeClip::parse(&app.state.document.events[0].event_name).unwrap();
    assert_eq!(clip.duration, 5.0);
    assert_eq!(clip.keys[1].time, 5.0);
    app.state.history.undo(&mut app.state.document);
    assert_eq!(app.state.document.events[0], event);
}

fn timeline_fixture() -> (Workspace, editor_core::ChartEvent, Rect) {
    use editor_core::keyframes::{KeyframeClip, Property};
    let mut app = Workspace::new();
    app.state.active_tab = EditorTab::Efectos;
    app.state.snap = SnapDivision::None;
    let event =
        editor_core::ChartEvent::new(768, KeyframeClip::new(Property::CameraZoom).event_name());
    app.state.document.events = vec![event.clone()];
    let block = app.settle().largest_fill(Color32::from_rgb(28, 69, 77));
    (app, event, block)
}

fn pointer_button(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::default(),
    }
}

#[test]
fn effects_timeline_drag_tracks_total_distance_and_stays_put_while_mouse_is_still() {
    let (mut app, event, block) = timeline_fixture();
    let origin = block.center();
    app.frame(vec![
        Event::PointerMoved(origin),
        pointer_button(origin, PointerButton::Primary, true),
    ]);
    for x in [12.0, 30.0, 60.0, 90.0, 120.0] {
        app.frame(vec![Event::PointerMoved(origin + vec2(x, 0.0))]);
    }
    let preview = app.settle().largest_fill(Color32::from_rgb(28, 69, 77));
    assert!(
        (preview.left() - block.left() - 120.0).abs() < 1.0,
        "draft must follow the whole gesture: {preview:?}"
    );
    assert_eq!(app.state.document.events, vec![event.clone()]);
    app.frame(vec![pointer_button(
        origin + vec2(120.0, 0.0),
        PointerButton::Primary,
        false,
    )]);
    assert_eq!(app.state.document.events[0].tick, 1152);
    assert_eq!(app.state.audio.playhead_seconds, 0.0);
    assert!(app.state.history.undo(&mut app.state.document));
    assert_eq!(app.state.document.events, vec![event]);
    assert!(!app.state.history.can_undo(), "one command per gesture");
}

#[test]
fn effects_timeline_both_edges_use_total_motion_and_the_release_position() {
    use editor_core::keyframes::KeyframeClip;
    for left_edge in [true, false] {
        let (mut app, event, block) = timeline_fixture();
        let origin = if left_edge {
            block.left_center() + vec2(2.0, 0.0)
        } else {
            block.right_center() - vec2(2.0, 0.0)
        };
        app.frame(vec![
            Event::PointerMoved(origin),
            pointer_button(origin, PointerButton::Primary, true),
        ]);
        for x in [12.0, 36.0, 72.0] {
            app.frame(vec![Event::PointerMoved(origin + vec2(x, 0.0))]);
        }
        app.settle();
        let release = origin + vec2(120.0, 0.0);
        app.frame(vec![
            Event::PointerMoved(release),
            pointer_button(release, PointerButton::Primary, false),
        ]);
        let result = &app.state.document.events[0];
        let clip = KeyframeClip::parse(&result.event_name).unwrap();
        assert_eq!(result.tick, if left_edge { 1152 } else { 768 });
        assert!((clip.duration - if left_edge { 3.0 } else { 5.0 }).abs() < 0.001);
        assert_eq!(clip.keys.last().unwrap().time, clip.duration);
        app.state.history.undo(&mut app.state.document);
        assert_eq!(app.state.document.events, vec![event]);
    }
}

#[test]
fn effects_timeline_drag_keeps_tracking_after_the_clip_leaves_the_view() {
    let (mut app, event, block) = timeline_fixture();
    let origin = block.center();
    app.frame(vec![
        Event::PointerMoved(origin),
        pointer_button(origin, PointerButton::Primary, true),
    ]);
    for x in [120.0, 600.0, 1200.0, 1440.0] {
        app.frame(vec![Event::PointerMoved(origin + vec2(x, 0.0))]);
    }
    app.frame(vec![pointer_button(
        origin + vec2(1440.0, 0.0),
        PointerButton::Primary,
        false,
    )]);
    assert_eq!(app.state.document.events[0].tick, event.tick + 12 * 384);
    app.state.history.undo(&mut app.state.document);
    assert_eq!(app.state.document.events, vec![event]);
}

#[test]
fn effects_timeline_escape_cancels_and_other_buttons_do_not_commit_a_primary_drag() {
    let (mut app, event, block) = timeline_fixture();
    let origin = block.center();
    app.frame(vec![
        Event::PointerMoved(origin),
        pointer_button(origin, PointerButton::Primary, true),
    ]);
    app.frame(vec![Event::PointerMoved(origin + vec2(120.0, 0.0))]);
    let at = origin + vec2(120.0, 0.0);
    app.frame(vec![pointer_button(at, PointerButton::Secondary, true)]);
    app.frame(vec![pointer_button(at, PointerButton::Secondary, false)]);
    assert_eq!(app.state.document.events, vec![event.clone()]);
    let draft = app.settle().largest_fill(Color32::from_rgb(28, 69, 77));
    assert!((draft.left() - block.left() - 120.0).abs() < 1.0);
    app.frame(vec![key_event(Key::Escape, true, Modifiers::default())]);
    app.frame(vec![pointer_button(at, PointerButton::Primary, false)]);
    assert_eq!(app.state.document.events, vec![event]);
    assert!(!app.state.history.can_undo());
}

#[test]
fn effects_timeline_waveform_and_empty_tracks_seek_without_editing_clips() {
    let (mut app, event, block) = timeline_fixture();
    let origin = pos2(block.left() + 24.0, block.top() - 26.0);
    app.frame(vec![
        Event::PointerMoved(origin),
        pointer_button(origin, PointerButton::Primary, true),
    ]);
    let end = origin + vec2(120.0, 0.0);
    app.frame(vec![Event::PointerMoved(end)]);
    app.frame(vec![pointer_button(end, PointerButton::Primary, false)]);
    assert!((app.state.audio.playhead_seconds - 3.2).abs() < 0.01);
    app.click(pos2(block.left() + 240.0, block.bottom() + 26.0));
    assert!((app.state.audio.playhead_seconds - 4.0).abs() < 0.01);
    assert_eq!(app.state.document.events, vec![event]);
    assert!(!app.state.history.can_undo());
}

#[test]
fn effects_timeline_fit_uses_the_full_track_width_at_different_window_sizes() {
    for (size, dpi) in [(vec2(1100.0, 740.0), 1.0), (vec2(1920.0, 1080.0), 1.5)] {
        let (mut app, _, _) = timeline_fixture();
        app.size = size;
        app.dpi = dpi;
        app.state.document.events[0].tick = 90 * 384;
        let scene = app.settle();
        app.click(scene.visible_text("Ajustar").center());
        let scene = app.settle();
        let (block, _, clip) = scene
            .fills
            .iter()
            .find(|(_, color, _)| *color == Color32::from_rgb(28, 69, 77))
            .expect("last clip must be visible after fit");
        assert!(
            clip.expand(1.0).contains_rect(*block),
            "fit cuts off the level's end: {block:?}, clip={clip:?}"
        );
        assert!(!app.state.history.can_undo());
    }
}

#[test]
fn effects_timeline_short_clips_keep_a_movable_center_and_scroll_over_clips() {
    let (mut app, event, _) = timeline_fixture();
    app.state.pixels_per_second = 2.0;
    let scene = app.settle();
    let block = scene.largest_fill(Color32::from_rgb(28, 69, 77));
    assert_eq!(block.width(), 12.0);
    let origin = block.center();
    app.frame(vec![
        Event::PointerMoved(origin),
        pointer_button(origin, PointerButton::Primary, true),
    ]);
    app.frame(vec![Event::PointerMoved(origin + vec2(12.0, 0.0))]);
    app.frame(vec![pointer_button(
        origin + vec2(12.0, 0.0),
        PointerButton::Primary,
        false,
    )]);
    assert_eq!(app.state.document.events[0].tick, event.tick + 6 * 384);
    assert_eq!(app.state.document.events[0].event_name, event.event_name);
    app.state.history.undo(&mut app.state.document);
    app.state.pixels_per_second = 120.0;
    let before = app.settle().largest_fill(Color32::from_rgb(28, 69, 77));
    app.frame(vec![
        Event::PointerMoved(before.center()),
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(-120.0, 0.0),
            modifiers: Modifiers::default(),
        },
    ]);
    let after = app.settle().largest_fill(Color32::from_rgb(28, 69, 77));
    assert!(
        after.left() < before.left(),
        "horizontal scrolling must work over a clip"
    );
    assert_eq!(app.state.document.events, vec![event]);
}

#[test]
fn effects_timeline_snap_and_alt_use_the_original_anchor_and_do_not_drift() {
    for free in [false, true] {
        let (mut app, event, block) = timeline_fixture();
        app.state.snap = SnapDivision::Quarter;
        let modifiers = Modifiers {
            alt: free,
            ..Default::default()
        };
        let origin = block.center();
        app.frame(vec![
            Event::PointerMoved(origin),
            Event::PointerButton {
                pos: origin,
                button: PointerButton::Primary,
                pressed: true,
                modifiers,
            },
        ]);
        for x in [12.0, 24.0, 36.0, 48.0] {
            let pos = origin + vec2(x, 0.0);
            // Carry Alt on each input frame as the native backend does.
            app.frame_with_modifiers(vec![Event::PointerMoved(pos)], modifiers);
        }
        let pos = origin + vec2(48.0, 0.0);
        app.frame_with_modifiers(
            vec![pointer_button(pos, PointerButton::Primary, false)],
            modifiers,
        );
        let expected = if free {
            app.state.timing.seconds_to_tick(2.4)
        } else {
            960
        };
        assert_eq!(app.state.document.events[0].tick, expected);
        app.state.history.undo(&mut app.state.document);
        assert_eq!(app.state.document.events, vec![event]);
    }
}

#[test]
fn effects_timeline_document_switch_discards_an_unfinished_drag() {
    let (mut app, event, block) = timeline_fixture();
    let origin = block.center();
    app.frame(vec![
        Event::PointerMoved(origin),
        pointer_button(origin, PointerButton::Primary, true),
    ]);
    app.frame(vec![Event::PointerMoved(origin + vec2(120.0, 0.0))]);
    app.state.document.id = uuid::Uuid::new_v4();
    let pos = origin + vec2(180.0, 0.0);
    app.frame(vec![
        Event::PointerMoved(pos),
        pointer_button(pos, PointerButton::Primary, false),
    ]);
    assert_eq!(app.state.document.events, vec![event]);
    assert!(!app.state.history.can_undo());
}

impl Workspace {
    fn new() -> Self {
        let ctx = Context::default();
        apply_capcut_theme(&ctx);
        ctx.style_mut(|style| style.animation_time = 0.0);
        Self {
            ctx,
            state: AppState::new(),
            size: vec2(1380.0, 880.0),
            dpi: 1.0,
            time: 0.0,
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> Scene {
        self.frame_with_modifiers(events, Modifiers::default())
    }

    fn frame_with_modifiers(&mut self, events: Vec<Event>, modifiers: Modifiers) -> Scene {
        self.time += 1.0 / 60.0;
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            modifiers,
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(self.dpi);
        let output = self.ctx.run(input, |ctx| {
            crate::render_app(ctx, &mut self.state);
        });
        let mut scene = Scene {
            copied_text: output.platform_output.copied_text,
            ..Default::default()
        };
        for clipped in &output.shapes {
            scene.collect(&clipped.shape, clipped.clip_rect);
        }
        scene
    }

    fn settle(&mut self) -> Scene {
        self.frame(vec![]);
        self.frame(vec![])
    }

    fn click(&mut self, position: Pos2) -> Scene {
        self.frame(vec![
            Event::PointerMoved(position),
            Event::PointerButton {
                pos: position,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::default(),
            },
        ]);
        self.frame(vec![Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::default(),
        }]);
        self.settle()
    }

    fn type_tempo(&mut self, scene: &Scene, value: &str, press_enter: bool) -> Scene {
        let label = scene.visible_text("BPM:");
        let number = scene
            .texts
            .iter()
            .find(|text| {
                text.text.parse::<f32>().is_ok()
                    && text.rect.left() > label.right()
                    && (text.rect.center().y - label.center().y).abs() < 8.0
            })
            .unwrap_or_else(|| panic!("Tempo popup's editable number: {:?}", scene.texts))
            .rect;
        self.click(number.center());
        let command = Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        self.frame(vec![
            key_event(Key::A, true, command),
            key_event(Key::A, false, command),
        ]);
        self.frame(vec![Event::Text(value.to_owned())]);
        if press_enter {
            self.frame(vec![key_event(Key::Enter, true, Modifiers::default())]);
            self.frame(vec![key_event(Key::Enter, false, Modifiers::default())]);
        }
        self.settle()
    }
}

fn key_event(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

#[test]
fn effects_monitor_and_preview_share_the_fps_setting() {
    let mut app = Workspace::new();
    app.size = vec2(1024.0, 700.0);
    app.state.active_tab = EditorTab::Efectos;
    let scene = app.settle();
    let scene = app.click(scene.visible_text("30 FPS").center());
    app.click(scene.visible_text("60 FPS").center());
    assert_eq!(app.state.live_sync.render_fps, 60);

    app.state.active_tab = EditorTab::Previsualizacion;
    let scene = app.settle();
    let scene = app.click(scene.visible_text("60 FPS").center());
    app.click(scene.visible_text("15 FPS").center());
    assert_eq!(app.state.live_sync.render_fps, 15);

    app.state.active_tab = EditorTab::Efectos;
    app.settle().visible_text("15 FPS");
    assert!(!app.state.history.can_undo());
}

#[test]
fn camera_particle_and_spectrum_presets_are_placeable_and_exportable() {
    use editor_core::keyframes::{KeyframeClip, Property};

    for (label, target, key_count, shape) in [
        ("Impacto de cámara", Property::CameraZoom, 2, "preset"),
        ("Barrido de cámara", Property::CameraRotation, 3, "preset"),
        ("Ráfaga de chispas", Property::ParticlesBurst, 1, "spark"),
        ("Anillo de impacto", Property::ParticlesBurst, 1, "ring"),
        ("Espectro de audio", Property::AudioSpectrum, 1, "preset"),
    ] {
        let mut app = Workspace::new();
        app.state.active_tab = EditorTab::Efectos;
        app.state.audio.playhead_seconds = 2.0;
        let scene = app.settle();
        app.click(scene.visible_text("Buscar efecto...").center());
        app.frame(vec![Event::Text(label.split_whitespace().next().unwrap().into())]);
        let scene = app.settle();
        app.click(scene.visible_text(label).center());
        let event = app.state.document.events.iter().find(|event| {
            app.state.selected_events.contains(&event.id)
        }).unwrap();
        let clip = KeyframeClip::parse(&event.event_name).unwrap();
        assert_eq!((event.tick, clip.target, clip.keys.len()), (768, target, key_count));
        assert_eq!(clip.settings.unwrap_or_default().particle_shape, shape);
        let exported = editor_formats::exporter::convert_document_to_beat_file(&app.state.document);
        assert!(exported.events.iter().any(|item| item.tick == event.tick && item.event_name == event.event_name));
        assert!(app.state.undo());
        assert_eq!(app.state.document.events.len(), 1);
    }
}

#[test]
fn stem_audio_has_a_waveform_on_load_reopen_and_source_changes() {
    fn write_wav(frames: u32, bits: u16) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("waveform-{}.wav", uuid::Uuid::new_v4()));
        let rate = 8_000_u32;
        let sample_bytes = bits / 8;
        let data_len = frames * u32::from(sample_bytes);
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + data_len).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16_u32.to_le_bytes());
        bytes.extend(1_u16.to_le_bytes()); // PCM
        bytes.extend(1_u16.to_le_bytes()); // mono
        bytes.extend(rate.to_le_bytes());
        bytes.extend((rate * u32::from(sample_bytes)).to_le_bytes());
        bytes.extend(sample_bytes.to_le_bytes());
        bytes.extend(bits.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(data_len.to_le_bytes());
        let amplitude = 1_i32 << (bits - 2);
        for i in 0..frames {
            let sample = if i % 2 == 0 { amplitude } else { -amplitude };
            bytes.extend(&sample.to_le_bytes()[..usize::from(sample_bytes)]);
        }
        std::fs::write(&path, bytes).unwrap();
        path
    }

    let drums = write_wav(8_000, 24);
    let song = write_wav(16_000, 16);
    let mut app = Workspace::new();
    app.state.load_audio_stem("drums", &drums).unwrap();
    let waveform = app.state.waveform.as_ref().unwrap();
    assert_eq!(waveform.duration_seconds, 1.0);
    assert!(waveform.peak_at(0.5, true).unwrap().max > 0.4);
    assert!(app.state.loaded_audio_path.is_none());
    assert_eq!(app.state.preview_audio_path(), Some(drums.as_path()));
    app.state.capture_audio_settings();
    app.state.load_document(app.state.document.clone());

    let vertical = app.settle();
    let vertical_wave = Color32::from_rgba_premultiplied(0, 229, 255, 65);
    assert!(vertical.lines.iter().any(|(line, color)| {
        *color == vertical_wave && (line[1].x - line[0].x) > 20.0
    }));
    crate::tabs::tab_notes::set_horizontal_layout(&app.ctx, true);
    let daw = app.settle();
    let daw_wave = crate::theme::COLOR_ACCENT_TEAL.linear_multiply(0.5);
    assert!(daw.lines.iter().any(|(line, color)| {
        *color == daw_wave && (line[1].y - line[0].y).abs() > 10.0
    }));

    app.state.load_audio_file(&song);
    assert_eq!(app.state.waveform.as_ref().unwrap().duration_seconds, 2.0);
    app.state.select_waveform_stem("drums").unwrap();
    let scene = app.settle();
    let timeline_wave = Color32::from_rgb(0x35, 0x55, 0x6E);
    let last_column = scene.lines.iter().filter_map(|(line, color)| {
        (*color == timeline_wave).then_some(line[0].x)
    }).reduce(f32::max).unwrap();
    let timeline = scene.fills.iter()
        .find(|(rect, color, _)| *color == crate::theme::COLOR_PANEL && rect.height() == 85.0)
        .unwrap().0;
    assert!((last_column - timeline.center().x).abs() < 2.0,
        "waveform ended at {last_column}, expected the middle of {timeline:?}; transport duration {}",
        app.state.audio.duration_seconds);

    app.state.remove_audio_stem("drums");
    assert_eq!(app.state.waveform.as_ref().unwrap().duration_seconds, 2.0);
    app.state.remove_audio_stem("song");
    assert!(app.state.waveform.is_none());
    std::fs::remove_file(drums).unwrap();
    std::fs::remove_file(song).unwrap();
}

#[test]
fn notes_selection_menu_selects_and_clears_in_both_layouts() {
    use editor_core::Note;

    let mut app = Workspace::new();
    let notes = vec![Note::new_tap(192, 2), Note::new_hold(384, 3, 96)];
    app.state.document.active_track_mut().unwrap().notes = notes.clone();
    for horizontal in [false, true] {
        crate::tabs::tab_notes::set_horizontal_layout(&app.ctx, horizontal);
        let scene = app.settle();
        let scene = app.click(scene.visible_text("Seleccionar ▾").center());
        scene.visible_text("Seleccionar con clic o recuadro");
        let scene = app.click(scene.visible_text("Seleccionar todo  Ctrl+A").center());
        assert_eq!(app.state.selected_notes, notes.iter().map(|note| note.id).collect());
        scene.visible_text("2 notas seleccionadas");
        let scene = app.click(scene.visible_text("Seleccionar ▾").center());
        app.click(scene.visible_text("Quitar selección  Esc").center());
        assert!(app.state.selected_notes.is_empty());
    }
    assert_eq!(app.state.document.active_track().unwrap().notes, notes);
    assert!(!app.state.history.can_undo());
}

#[test]
fn vertical_note_context_preserves_selected_group_until_an_edit_is_chosen() {
    use editor_core::Note;

    let mut app = Workspace::new();
    let notes = vec![Note::new_hold(192, 2, 96), Note::new_tap(384, 3)];
    app.state.document.active_track_mut().unwrap().notes = notes.clone();
    let selection = notes.iter().map(|note| note.id).collect();
    app.state.selected_notes = selection;
    let scene = app.settle();
    let canvas = scene.largest_fill(Color32::from_rgb(0, 210, 255));
    let y = canvas.top() + canvas.height() * UNITY_RECEPTOR_SCREEN_Y
        - app.state.timing.tick_to_seconds(192) * app.state.pixels_per_second;
    let pos = pos2(canvas.center().x, y);
    app.frame(vec![Event::PointerMoved(pos), pointer_button(pos, PointerButton::Secondary, true)]);
    app.frame(vec![pointer_button(pos, PointerButton::Secondary, false)]);
    let scene = app.settle();
    assert_eq!(app.state.selected_notes.len(), 2);
    assert_eq!(app.state.document.active_track().unwrap().notes, notes);
    assert!(!app.state.history.can_undo());
    scene.visible_text("Eliminar  Supr");
    app.click(pos - vec2(65.0, 55.0));
    assert_eq!(app.state.document.active_track().unwrap().notes, notes);
    app.frame(vec![Event::PointerMoved(pos), pointer_button(pos, PointerButton::Secondary, true)]);
    app.frame(vec![pointer_button(pos, PointerButton::Secondary, false)]);
    let scene = app.settle();
    app.click(scene.visible_text("Eliminar  Supr").center());
    assert!(app.state.document.active_track().unwrap().notes.is_empty());
    assert!(app.state.undo());
    assert_eq!(app.state.document.active_track().unwrap().notes, notes);
    assert!(!app.state.history.can_undo());
}

#[test]
fn daw_context_keeps_the_original_tick_and_waits_for_an_explicit_edit() {
    use editor_core::ChartEvent;

    let mut app = Workspace::new();
    crate::tabs::tab_notes::set_horizontal_layout(&app.ctx, true);
    let event = ChartEvent::new(768, "section Verso");
    app.state.document.events = vec![event.clone()];
    let scene = app.settle();
    let label = scene.visible_text("section Verso");
    let pos = pos2(label.left(), label.center().y);
    app.frame(vec![Event::PointerMoved(pos), pointer_button(pos, PointerButton::Secondary, true)]);
    app.frame(vec![pointer_button(pos, PointerButton::Secondary, false)]);
    let scene = app.settle();
    scene.visible_text("Tick 768");
    scene.visible_text("Eliminar evento");
    assert_eq!(app.state.document.events, vec![event.clone()]);
    assert!(!app.state.history.can_undo());
    let add = scene.visible_text("Añadir efecto del pincel").center();
    app.frame(vec![Event::PointerMoved(add)]).visible_text("Tick 768");
    app.click(add);
    assert!(app.state.document.events.contains(&event));
    assert!(app.state.document.events.iter().any(|event| event.tick == 768 && event.event_name == "bg.flash"));
    assert_eq!(app.state.document.events.len(), 2);
    assert!(app.state.undo());
    assert_eq!(app.state.document.events, vec![event]);
}

#[test]
fn daw_horizontal_scroll_stays_put_while_paused() {
    use editor_core::ChartEvent;

    let mut app = Workspace::new();
    crate::tabs::tab_notes::set_horizontal_layout(&app.ctx, true);
    app.state.document.events = vec![ChartEvent::new(768, "section Verso")];
    let scene = app.settle();
    let before = scene.visible_text("section Verso");
    app.frame(vec![Event::PointerMoved(before.center())]);
    app.frame(vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(-120.0, 0.0),
        modifiers: Modifiers::NONE,
    }]);
    let after = app.settle().visible_text("section Verso");
    assert!((before.left() - after.left() - 120.0).abs() < 1.0);
    assert_eq!(app.state.audio.playhead_seconds, 0.0);
}

#[test]
fn vertical_hold_resize_matches_the_drawn_tail_across_tempo_changes() {
    use editor_core::{document::BpmChange, Note};

    let mut app = Workspace::new();
    let hold = Note::new_hold(192, 2, 384);
    app.state.document.active_track_mut().unwrap().notes = vec![hold.clone()];
    app.state.document.bpm_changes.push(BpmChange { tick: 384, bpm: 60.0 });
    app.state.refresh_timing();
    let scene = app.settle();
    let canvas = scene.largest_fill(Color32::from_rgb(0, 210, 255));
    let receptor_y = canvas.top() + canvas.height() * UNITY_RECEPTOR_SCREEN_Y;
    let origin = pos2(canvas.center().x, receptor_y - 1.5 * app.state.pixels_per_second);
    let end = origin - vec2(0.0, 0.5 * app.state.pixels_per_second);
    app.frame(vec![Event::PointerMoved(origin), pointer_button(origin, PointerButton::Primary, true)]);
    app.frame(vec![Event::PointerMoved(end)]);
    app.frame(vec![pointer_button(end, PointerButton::Primary, false)]);
    assert_eq!(app.state.document.active_track().unwrap().notes[0].length, 576);
    assert!(app.state.undo());
    assert_eq!(app.state.document.active_track().unwrap().notes, vec![hold]);
}

#[test]
fn inspector_uses_the_chosen_short_hold_duration() {
    use editor_core::Note;

    let mut app = Workspace::new();
    let note = Note::new_tap(192, 2);
    app.state.selected_notes.insert(note.id);
    app.state.document.active_track_mut().unwrap().notes = vec![note];
    let scene = app.settle();
    let scene = app.click(scene.visible_text("Tap").center());
    let scene = app.click(scene.visible_text("1/8").center());
    app.click(scene.visible_text("Convertir selección a Hold").center());
    assert_eq!(app.state.document.active_track().unwrap().notes[0].length, 96);
    assert!(app.state.undo());
    assert_eq!(app.state.document.active_track().unwrap().notes[0].length, 0);
}

#[test]
fn tempo_and_grid_controls_apply_cancel_and_survive_resize() {
    let mut app = Workspace::new();
    let beat = app.state.document.resolution as i64;
    for (size, bpm, division) in [
        (vec2(1024.0, 700.0), 150.5_f32, SnapDivision::Eighth),
        (vec2(1920.0, 1080.0), 175.25_f32, SnapDivision::Sixteenth),
    ] {
        app.size = size;
        let previous_bpm = app.state.timing.bpm_at_tick(0);
        let scene = app.settle();
        scene.visible_text("Cuadrícula");
        let tempo = scene.visible_text(&format!("BPM: {previous_bpm:.1}"));
        let scene = app.click(tempo.center());
        scene.visible_text("Tempo (BPM)");
        scene.visible_text("Desde el inicio");
        scene.visible_text("Desde el cursor");
        scene.visible_text("Aplicar BPM");
        scene.visible_text("Cancelar");

        // Cover applying directly from the text field as well as pressing Enter.
        let scene = app.type_tempo(&scene, &bpm.to_string(), size.x > 1024.0);
        // Editing is a draft until Apply; playback keeps the original tempo.
        assert_eq!(app.state.timing.bpm_at_tick(0), previous_bpm);
        let scene = app.click(scene.visible_text("Aplicar BPM").center());
        assert_eq!(app.state.document.bpm_changes[0].bpm, bpm);
        assert!((app.state.timing.tick_to_seconds(beat) - 60.0 / bpm).abs() < 0.0001);
        scene.visible_text(&format!("BPM: {bpm:.1}"));

        let scene = app.click(scene.visible_text("Deshacer").center());
        assert_eq!(app.state.timing.bpm_at_tick(0), previous_bpm);
        assert!((app.state.timing.tick_to_seconds(beat) - 60.0 / previous_bpm).abs() < 0.0001);
        let scene = app.click(scene.visible_text("Rehacer").center());
        assert_eq!(app.state.timing.bpm_at_tick(0), bpm);
        assert!((app.state.timing.tick_to_seconds(beat) - 60.0 / bpm).abs() < 0.0001);

        let revision = app.state.document.revision;
        let scene = app.click(scene.visible_text(&format!("BPM: {bpm:.1}")).center());
        let scene = app.type_tempo(&scene, &(bpm + 20.0).to_string(), false);
        let scene = app.click(scene.visible_text("Cancelar").center());
        assert_eq!(app.state.document.revision, revision);
        assert_eq!(app.state.timing.bpm_at_tick(0), bpm);

        let selected = scene.visible_text(app.state.snap.label());
        let scene = app.click(selected.center());
        let scene = app.click(scene.visible_text(division.label()).center());
        assert_eq!(app.state.snap, division);
        scene.visible_text(division.label());

        // Place between grid lines and verify that the selected subdivision,
        // rather than the previous quarter-note setting, controls the note.
        let canvas = scene.largest_fill(Color32::from_rgb(0, 210, 255));
        let receptor_y = canvas.top() + canvas.height() * UNITY_RECEPTOR_SCREEN_Y;
        let step = division.ticks_per_step(app.state.document.resolution);
        let raw_tick = step + step / 4;
        let target_seconds = app.state.timing.tick_to_seconds(raw_tick);
        let before = app.state.document.active_track().unwrap().notes.len();
        let scene = app.click(pos2(
            canvas.center().x,
            receptor_y - target_seconds * app.state.pixels_per_second,
        ));
        let notes = &app.state.document.active_track().unwrap().notes;
        assert_eq!(notes.len(), before + 1);
        assert_eq!(notes.last().unwrap().tick, step);
        app.click(scene.visible_text("Deshacer").center());
        assert_eq!(
            app.state.document.active_track().unwrap().notes.len(),
            before
        );
    }
}

#[test]
fn cursor_tempo_change_uses_the_position_captured_when_opening() {
    let mut app = Workspace::new();
    app.size = vec2(1920.0, 1080.0);
    app.state.audio.playhead_seconds = 1.2;
    let captured_tick = app.state.snap.snap(
        app.state.timing.seconds_to_tick(1.2),
        app.state.document.resolution,
    );
    assert_eq!(captured_tick, 384);
    let scene = app.settle();
    let scene = app.click(scene.visible_text("BPM: 120.0").center());
    let scene = app.click(scene.visible_text("Desde el cursor").center());
    assert!(scene
        .texts
        .iter()
        .any(|text| text.text.contains("tick 384")));

    // The real application advances this clock while the popup is open.
    // Its target must remain where the user originally opened the control.
    app.state.audio.is_playing = true;
    app.state.audio.playhead_seconds = 8.4;
    let scene = app.settle();
    let scene = app.type_tempo(&scene, "190.25", false);
    app.click(scene.visible_text("Aplicar BPM").center());
    assert_eq!(app.state.document.bpm_changes.len(), 2);
    assert_eq!(app.state.document.bpm_changes[0].tick, 0);
    assert_eq!(app.state.document.bpm_changes[0].bpm, 120.0);
    assert_eq!(app.state.document.bpm_changes[1].tick, captured_tick);
    assert_eq!(app.state.document.bpm_changes[1].bpm, 190.25);
    assert_eq!(app.state.timing.tick_to_seconds(captured_tick), 1.0);
}

#[test]
fn workspace_remains_usable_after_maximize_and_restore() {
    let mut app = Workspace::new();
    // The same egui memory and document survive each transition, as in a live window.
    for size in [
        vec2(1380.0, 880.0),
        vec2(1920.0, 1080.0),
        vec2(1024.0, 700.0),
        vec2(1380.0, 880.0),
    ] {
        app.size = size;
        app.state.active_tab = EditorTab::Notas;
        let scene = app.settle();
        let workspace = scene.largest_fill(COLOR_BG).shrink(8.0);
        let canvas = scene.largest_fill(Color32::from_rgb(0, 210, 255));
        assert!(
            (canvas.bottom() - workspace.bottom()).abs() <= 2.0,
            "Notes leave an unused gap after resize to {size:?}: canvas={canvas:?}, workspace={workspace:?}",
        );
        assert!(canvas.height() > workspace.height() * 0.65);
        assert!(workspace.expand(1.0).contains_rect(canvas));
        let inspector = scene.visible_text("Inspector de Notas");
        assert!(inspector.left() > canvas.right());
        scene.visible_text("Forma de onda");
        scene.visible_text("Notas");
        scene.visible_text("Interfaz UI");
        scene.visible_text("Previsualización");
        scene.visible_text("Canción");
        scene.visible_text("Zoom");
        scene.visible_text("Exportar al Juego");

        // Edge ruler labels and measure pills must retain all their glyphs.
        // Measure lines can enter vertically while scrolling, so only horizontal
        // containment is required for a pill at the top or bottom edge.
        for text in &scene.texts {
            if text.text.contains(" BPM • M") {
                let pill = scene
                    .fills
                    .iter()
                    .find(|(rect, fill, _)| {
                        *fill == Color32::from_rgba_premultiplied(12, 16, 24, 235)
                            && rect.contains(text.rect.center())
                    })
                    .expect("Measure badge background")
                    .0;
                assert!(
                    pill.contains_rect(text.rect),
                    "Measure label exceeds its pill: {text:?}"
                );
                assert!(text.rect.left() >= canvas.left() && text.rect.right() <= canvas.right());
            }
            if text.text.len() == 5
                && text.text.as_bytes()[2] == b':'
                && text.rect.top() > workspace.bottom()
            {
                assert!(
                    text.clip.expand(1.0).contains_rect(text.rect),
                    "Ruler label is clipped: {text:?}"
                );
            }
        }

        // Placement must use the resized highway's hit region, not its former rectangle.
        let before = app.state.document.active_track().unwrap().notes.len();
        app.click(pos2(
            canvas.center().x,
            canvas.top() + canvas.height() * 0.35,
        ));
        assert_eq!(
            app.state.document.active_track().unwrap().notes.len(),
            before + 1
        );
        app.state.history.undo(&mut app.state.document);
        app.state.selected_notes.clear();

        app.state.active_tab = EditorTab::Efectos;
        let scene = app.settle();
        scene.visible_text("Efectos");
        scene.visible_text("Línea de tiempo");
        app.click(scene.visible_text("Buscar efecto...").center());
        app.frame(vec![Event::Text("Color del fondo".into())]);
        let scene = app.settle();
        let color_button = scene
            .texts
            .iter()
            .rev()
            .find(|text| text.text == "Color del fondo" && text.rect.left() < 230.0)
            .unwrap()
            .rect;
        let before = app.state.document.events.len();
        app.click(color_button.center());
        assert_eq!(app.state.document.events.len(), before + 1);
        assert!(app
            .state
            .document
            .events
            .iter()
            .any(|event| editor_core::keyframes::KeyframeClip::parse(&event.event_name).is_some()));
        app.state.history.undo(&mut app.state.document);
        app.state.selected_events.clear();
        let scene = app.settle();
        app.click(scene.visible_text("Color del fondo").center());
        app.frame(vec![Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers {
                ctrl: true,
                command: true,
                ..Default::default()
            },
        }]);
        app.frame(vec![Event::Key {
            key: egui::Key::Backspace,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::default(),
        }]);

        app.state.active_tab = EditorTab::Lyrics;
        let scene = app.settle();
        scene.visible_text("Letras");
        scene.visible_text("Sílabas");
        let add = scene.visible_text("+ Añadir Línea");
        let before = app.state.document.lyrics.main.len();
        let scene = app.click(add.center());
        assert_eq!(app.state.document.lyrics.main.len(), before + 1);
        scene.visible_text("Nueva línea");
        scene.visible_text("Seguir reproducción");
    }

    // Use a fixture frame to exercise the actual native-preview layout at two
    // display scales without starting Unity or modifying its current session.
    app.state.active_tab = EditorTab::Previsualizacion;
    let texture = app.ctx.load_texture(
        "ui-regression-preview",
        egui::ColorImage::new([1, 1], Color32::WHITE),
        egui::TextureOptions::NEAREST,
    );
    let texture_id = texture.id();
    app.state.live_sync.texture = Some(texture);
    app.state.live_sync.is_connected_unity = true;
    app.state.live_sync.status.width = 1920;
    app.state.live_sync.status.height = 1080;
    for dpi in [1.0, 1.5] {
        app.dpi = dpi;
        for size in [
            vec2(1024.0, 700.0),
            vec2(1920.0, 1080.0),
            vec2(1380.0, 880.0),
        ] {
            app.size = size;
            app.state.preview_1_to_1 = false;
            let scene = app.settle();
            let (rect, _, clip) = scene
                .images
                .iter()
                .find(|(_, id, _)| *id == texture_id)
                .unwrap();
            assert!(
                clip.expand(1.0).contains_rect(*rect),
                "Fit preview is clipped: image={rect:?}, clip={clip:?}"
            );
            assert!((rect.width() / rect.height() - 16.0 / 9.0).abs() < 0.001);

            app.state.preview_1_to_1 = true;
            let scene = app.settle();
            let (rect, _, _) = scene
                .images
                .iter()
                .find(|(_, id, _)| *id == texture_id)
                .unwrap();
            assert!((rect.width() * dpi - 1920.0).abs() < 1.0);
            assert!((rect.height() * dpi - 1080.0).abs() < 1.0);
        }
    }
}

#[test]
fn desktop_metadata_is_a_cancelable_draft_and_sync_window_is_reachable() {
    let mut app = Workspace::new();
    app.size = vec2(1024.0, 700.0);
    let scene = app.settle();
    let scene = app.click(scene.visible_text("Canción").center());
    let scene = app.click(scene.visible_text("Metadatos Canción…").center());
    scene.visible_text("Ajustes y Metadatos de la Canción");
    app.click(scene.visible_text("New Song").center());
    let command = Modifiers {
        ctrl: true,
        command: true,
        ..Default::default()
    };
    app.frame(vec![
        key_event(Key::A, true, command),
        key_event(Key::A, false, command),
    ]);
    app.frame(vec![Event::Text("Título nativo".into())]);
    let scene = app.settle();
    assert_eq!(app.state.document.title, "New Song");
    let scene = app.click(scene.visible_text("Cancelar").center());
    assert_eq!(app.state.document.title, "New Song");
    let scene = app.click(scene.visible_text("Canción").center());
    let scene = app.click(scene.visible_text("Metadatos Canción…").center());
    app.click(scene.visible_text("New Song").center());
    app.frame(vec![
        key_event(Key::A, true, command),
        key_event(Key::A, false, command),
    ]);
    app.frame(vec![Event::Text("Título nativo".into())]);
    let scene = app.settle();
    let scene = app.click(scene.visible_text("Guardar cambios").center());
    assert_eq!(app.state.document.title, "Título nativo");
    let scene = app.click(scene.visible_text("Deshacer").center());
    assert_eq!(app.state.document.title, "New Song");
    let scene = app.click(scene.visible_text("Canción").center());
    app.click(scene.visible_text("Sincronización…").center());
    let scene = app.settle();
    scene.visible_text("Sincronización: tempo, compás y offset");
    scene.visible_text("Tap Tempo");
    scene.visible_text("Aplicar compás en este tick");
}

#[test]
fn level_font_controls_review_cancel_apply_and_undo_without_changing_other_fonts() {
    let folder = std::env::temp_dir().join(format!("level-font-ui-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    let font = folder.join("fixture.ttf");
    std::fs::write(
        &font,
        include_bytes!("../../editor_core/tests/fixtures/demo.ttf"),
    )
    .unwrap();
    let mut app = Workspace::new();
    app.state.document.font_file = font.to_string_lossy().into_owned();
    app.state.active_tab = EditorTab::Previsualizacion;
    let scene = app.settle();
    let scene = app.click(scene.visible_text("Canción").center());
    let scene = app.click(scene.visible_text("Metadatos Canción…").center());
    scene.visible_text("Fuente para letras y HUD");
    scene.visible_text("Fuente: fixture.ttf");
    let scene = app.click(scene.visible_text("Quitar fuente").center());
    assert_eq!(app.state.document.font_path(), Some(font.clone()));
    let scene = app.click(scene.visible_text("Cancelar").center());
    assert_eq!(app.state.document.font_path(), Some(font.clone()));
    let scene = app.click(scene.visible_text("Canción").center());
    let scene = app.click(scene.visible_text("Metadatos Canción…").center());
    let scene = app.click(scene.visible_text("Quitar fuente").center());
    app.click(scene.visible_text("Guardar cambios").center());
    assert!(app.state.document.font_path().is_none());
    assert!(app.state.undo());
    assert_eq!(app.state.document.font_path(), Some(font.clone()));
    app.state.active_tab = EditorTab::Lyrics;
    let scene = app.settle();
    let scene = app.click(scene.visible_text("Fuente de letras y HUD").center());
    app.click(scene.visible_text("Quitar fuente").center());
    assert!(app.state.document.font_path().is_none());
    assert!(app.state.undo());
    assert_eq!(app.state.document.font_path(), Some(font));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn metadata_actions_stay_visible_above_a_real_jersey_font_sample() {
    let font =
        std::path::Path::new(r"C:\Users\josem\MusicGame2Ds\Assets\Fonts\Jersey10-Regular.ttf");
    if !font.is_file() {
        return;
    }
    let mut app = Workspace::new();
    app.state.document.font_file = font.to_string_lossy().into_owned();
    for size in [vec2(1380.0, 1000.0), vec2(1024.0, 700.0)] {
        app.size = size;
        app.state.show_metadata_modal = true;
        let scene = app.settle();
        let save = scene.visible_text("Guardar cambios");
        let cancel = scene.visible_text("Cancelar");
        let heading = scene.visible_text("Fuente para letras y HUD");
        let family = scene.visible_text("Fuente: Jersey 10 Regular");
        let caption =
            scene.visible_text("La vista Unity muestra las letras y el HUD con esta fuente.");
        assert!(save.bottom() < heading.top());
        assert!(cancel.bottom() < heading.top());
        assert!(
            scene.images.iter().any(|(rect, _, clip)| {
                rect.width() > 200.0
                    && rect.height() > 20.0
                    && rect.top() >= family.bottom()
                    && rect.bottom() <= caption.top()
                    && clip.contains_rect(*rect)
            }),
            "The real Jersey font sample must be painted inside the metadata body: size={size:?}, family={family:?}, caption={caption:?}, images={:?}", scene.images
        );
        app.click(save.center());
        assert!(!app.state.show_metadata_modal);
        assert_eq!(app.state.document.font_path().as_deref(), Some(font));
        app.state.show_metadata_modal = true;
        let scene = app.settle();
        app.click(scene.visible_text("Cancelar").center());
        assert!(!app.state.show_metadata_modal);
    }
}

#[test]
fn real_ui_canvas_drag_inspector_and_undo_keep_one_override_per_gesture() {
    let mut app = Workspace::new();
    app.state.active_tab = EditorTab::UiEditor;
    let texture = app.ctx.load_texture(
        "real-ui-game-frame",
        egui::ColorImage::new([2, 2], Color32::WHITE),
        egui::TextureOptions::NEAREST,
    );
    let texture_id = texture.id();
    app.state.live_sync.texture = Some(texture);
    app.state.live_sync.is_connected_unity = true;
    let mut defaults = crate::tabs::tab_ui::fallback_defaults();
    defaults.widgets[0].x = 100.0; // Read the Player's bounds, not the fallback.
    app.state.live_sync.status.ui_defaults = Some(defaults.clone());
    for size in [vec2(1380.0, 1000.0), vec2(1024.0, 700.0)] {
        app.size = size;
        let scene = app.settle();
        scene.visible_text("Elementos del juego");
        scene.visible_text("Propiedades del juego");
        scene.visible_text("Guardar");
        scene.visible_text("Unity · imagen real del juego");
        for id in [
            "Puntuación",
            "Combo y multiplicador",
            "Carriles y receptores",
            "Teclas de carriles",
            "Juicio",
            "Letras",
        ] {
            assert!(scene.texts.iter().any(|text| text.text == id));
        }
        assert!(!scene
            .texts
            .iter()
            .any(|text| matches!(text.text.as_str(), "Salud" | "Progreso")));
        let (canvas, _, clip) = scene
            .images
            .iter()
            .find(|(_, id, _)| *id == texture_id)
            .unwrap();
        assert!(clip.contains_rect(*canvas));
        assert!((canvas.width() / canvas.height() - 16.0 / 9.0).abs() < 0.001);
    }
    app.size = vec2(1380.0, 1000.0);
    let scene = app.settle();
    let canvas = scene
        .images
        .iter()
        .find(|(_, id, _)| *id == texture_id)
        .unwrap()
        .0;
    let score = &defaults.widgets[0];
    let start = canvas.min
        + vec2(
            (score.x + score.width * 0.5) * canvas.width() / 1920.0,
            (score.y + score.height * 0.5) * canvas.height() / 1080.0,
        );
    app.frame(vec![
        Event::PointerMoved(start),
        Event::PointerButton {
            pos: start,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::default(),
        },
    ]);
    let end = start + vec2(60.0, 24.0);
    app.frame(vec![Event::PointerMoved(start + vec2(20.0, 12.0))]);
    app.frame(vec![Event::PointerMoved(end)]);
    assert_eq!(
        app.state.document.revision, 0,
        "A drag is still a draft until release"
    );
    app.frame(vec![Event::PointerButton {
        pos: end,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::default(),
    }]);
    let saved = app.state.document.ui_layout.as_ref().unwrap();
    assert_eq!(saved.widgets.len(), 1);
    assert_eq!(saved.widgets[0].id, "score");
    assert!((saved.widgets[0].x - score.x - 60.0 * 1920.0 / canvas.width()).abs() < 0.01);
    assert_eq!(app.state.document.revision, 1);
    let moved = saved.clone();
    assert!(app.state.undo());
    assert!(app.state.document.ui_layout.is_none());
    assert!(!app.state.history.can_undo());
    assert!(app.state.redo());
    assert_eq!(app.state.document.ui_layout.as_ref(), Some(&moved));
    let scene = app.settle();
    app.click(scene.visible_text("Visible en el juego").center());
    assert!(!app.state.document.ui_layout.as_ref().unwrap().widgets[0].visible);
    assert!(app.state.undo());
    assert_eq!(app.state.document.ui_layout.as_ref(), Some(&moved));

    // Keep the last native frame while the new snapshot is awaiting its frame.
    app.state.live_sync.beat_revision = 50;
    app.state.live_sync.status.beat_revision = 1;
    let scene = app.settle();
    assert!(scene.images.iter().any(|(_, id, _)| *id == texture_id));
    app.click(scene.visible_text("Juego original").center());
    assert!(app
        .state
        .document
        .ui_layout
        .as_ref()
        .unwrap()
        .widgets
        .is_empty());
    assert!(app.state.undo());
    assert_eq!(app.state.document.ui_layout.as_ref(), Some(&moved));

    // An inspector text edit stays one transaction and is flushed by Save.
    let scene = app.settle();
    let x_label = scene.visible_text("X");
    let number = scene
        .texts
        .iter()
        .find(|text| {
            text.text.parse::<f32>().is_ok()
                && text.rect.left() > x_label.right()
                && (text.rect.center().y - x_label.center().y).abs() < 8.0
        })
        .unwrap()
        .rect;
    app.click(number.center());
    let command = Modifiers {
        ctrl: true,
        command: true,
        ..Default::default()
    };
    app.frame(vec![
        key_event(Key::A, true, command),
        key_event(Key::A, false, command),
    ]);
    app.frame(vec![Event::Text("321".into())]);
    assert_eq!(
        app.state.document.ui_layout.as_ref().unwrap().widgets[0].x,
        321.0
    );
    let folder = std::env::temp_dir().join(format!("real-ui-project-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    let project = folder.join("layout.beatproj");
    app.state.studio.project_path = Some(project.clone());
    let scene = app.settle();
    app.click(scene.visible_text("Guardar").center());
    let reopened = editor_formats::project_format::load_project_file(&project).unwrap();
    assert_eq!(reopened.ui_layout, app.state.document.ui_layout);
    assert_eq!(reopened.ui_layout.as_ref().unwrap().widgets.len(), 1);
    assert!(app.state.undo());
    assert_eq!(app.state.document.ui_layout.as_ref(), Some(&moved));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn ui_offline_canvas_uses_level_font_and_global_picker_can_remove_and_undo_it() {
    let font =
        std::path::Path::new(r"C:\Users\josem\MusicGame2Ds\Assets\Fonts\Jersey10-Regular.ttf");
    if !font.is_file() {
        return;
    }
    let mut app = Workspace::new();
    app.state.active_tab = EditorTab::UiEditor;
    app.state.document.font_file = font.to_string_lossy().into_owned();
    let scene = app.settle();
    scene.visible_text("Diseño sin conexión · aproximación del juego");
    assert_eq!(
        scene.images.len(),
        5,
        "Score, combo, judgement, lyrics and lane labels render real glyph textures"
    );
    let scene = app.click(scene.visible_text("Fuente del nivel").center());
    scene.visible_text("Fuente: Jersey 10 Regular");
    app.click(scene.visible_text("Quitar fuente").center());
    assert!(app.state.document.font_path().is_none());
    assert!(app.state.undo());
    assert_eq!(app.state.document.font_path().as_deref(), Some(font));
}

#[test]
fn lane_key_appearance_can_be_selected_dragged_saved_and_undone_independently() {
    let mut app = Workspace::new();
    app.state.active_tab = EditorTab::UiEditor;
    let texture = app.ctx.load_texture(
        "lane-key-game-frame",
        egui::ColorImage::new([2, 2], Color32::WHITE),
        egui::TextureOptions::NEAREST,
    );
    let texture_id = texture.id();
    app.state.live_sync.texture = Some(texture);
    app.state.live_sync.is_connected_unity = true;
    let mut defaults = crate::tabs::tab_ui::fallback_defaults();
    let keys = defaults
        .widgets
        .iter_mut()
        .find(|w| w.id == "lane_keys")
        .unwrap();
    keys.x = 680.0;
    keys.y = 940.0;
    keys.width = 560.0;
    keys.height = 52.0;
    let native_keys = keys.clone();
    app.state.live_sync.status.ui_defaults = Some(defaults);
    let scene = app.settle();
    let scene = app.click(scene.visible_text("Teclas de carriles").center());
    assert_eq!(
        app.state.ui_layout.selected_id.as_deref(),
        Some("lane_keys")
    );
    for label in [
        "X",
        "Y",
        "Ancho",
        "Alto",
        "Escala",
        "Texto",
        "Tamaño de fuente",
        "Usar fuente del nivel",
    ] {
        scene.visible_text(label);
    }
    assert!(!scene.texts.iter().any(|text| matches!(
        text.text.as_str(),
        "Fondo" | "Acento" | "Radio esquinas" | "Opacidad de fondo"
    )));
    let canvas = scene
        .images
        .iter()
        .find(|(_, id, _)| *id == texture_id)
        .unwrap()
        .0;
    let start = canvas.min
        + vec2(
            (native_keys.x + native_keys.width * 0.5) * canvas.width() / 1920.0,
            (native_keys.y + native_keys.height * 0.5) * canvas.height() / 1080.0,
        );
    app.frame(vec![
        Event::PointerMoved(start),
        Event::PointerButton {
            pos: start,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::default(),
        },
    ]);
    let end = start + vec2(-45.0, -24.0);
    app.frame(vec![Event::PointerMoved(end)]);
    app.frame(vec![Event::PointerButton {
        pos: end,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::default(),
    }]);
    let saved = app.state.document.ui_layout.as_ref().unwrap();
    assert_eq!(saved.widgets.len(), 1);
    assert_eq!(saved.widgets[0].id, "lane_keys");
    assert!((saved.widgets[0].x - native_keys.x + 45.0 * 1920.0 / canvas.width()).abs() < 0.01);
    let moved = saved.clone();
    let scene = app.settle();
    app.click(scene.visible_text("Usar fuente del nivel").center());
    assert!(!app.state.document.ui_layout.as_ref().unwrap().widgets[0].use_level_font);
    assert!(app.state.undo());
    assert_eq!(app.state.document.ui_layout.as_ref(), Some(&moved));
    let scene = app.settle();
    let font_label = scene.visible_text("Tamaño de fuente");
    let font_number = scene
        .texts
        .iter()
        .find(|text| {
            text.text.parse::<f32>().is_ok()
                && text.rect.left() > font_label.right()
                && (text.rect.center().y - font_label.center().y).abs() < 8.0
        })
        .unwrap()
        .rect;
    app.click(font_number.center());
    let command = Modifiers {
        ctrl: true,
        command: true,
        ..Default::default()
    };
    app.frame(vec![
        key_event(Key::A, true, command),
        key_event(Key::A, false, command),
    ]);
    app.frame(vec![Event::Text("64".into())]);
    app.frame(vec![key_event(Key::Enter, true, Modifiers::default())]);
    app.frame(vec![key_event(Key::Enter, false, Modifiers::default())]);
    assert_eq!(
        app.state.document.ui_layout.as_ref().unwrap().widgets[0].font_size,
        64.0
    );
    let moved = app.state.document.ui_layout.clone().unwrap();
    let folder = std::env::temp_dir().join(format!("lane-key-layout-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    let project = folder.join("keys.beatproj");
    app.state.studio.project_path = Some(project.clone());
    let scene = app.settle();
    app.click(scene.visible_text("Guardar").center());
    let reopened = editor_formats::project_format::load_project_file(&project).unwrap();
    assert_eq!(reopened.ui_layout, app.state.document.ui_layout);
    let beat = editor_formats::exporter::convert_document_to_beat_file(&reopened);
    assert_eq!(beat.config.ui_layout.as_ref().unwrap(), &moved);
    let scene = app.settle();
    app.click(scene.visible_text("Restablecer este elemento").center());
    assert!(app
        .state
        .document
        .ui_layout
        .as_ref()
        .unwrap()
        .widgets
        .is_empty());
    assert!(app.state.undo());
    assert_eq!(app.state.document.ui_layout.as_ref(), Some(&moved));
    assert!(app.state.undo());
    assert_eq!(
        app.state.document.ui_layout.as_ref().unwrap().widgets[0].font_size,
        native_keys.font_size
    );
    assert!(app.state.undo());
    assert!(app.state.document.ui_layout.is_none());
    std::fs::remove_dir_all(folder).unwrap();
}

fn type_text(app: &mut Workspace, text: &str) -> Scene {
    app.frame(vec![Event::Text(text.to_owned())]);
    app.settle()
}

#[test]
fn projects_are_saved_and_switched_from_the_browser_without_file_dialogs() {
    use editor_core::document::Note;
    let mut app = Workspace::new();
    app.state.document.title = "Primera".into();
    app.state.document.tracks[0].notes.push(Note::new_tap(192, 2));
    app.state.document.increment_revision();
    let first = app.state.document.id;

    let scene = app.settle();
    app.click(scene.visible_text("Proyectos").center());
    let scene = app.settle();
    scene.visible_text("Mis proyectos");
    scene.visible_text("Primera");
    scene.visible_text("Abierto");
    app.click(scene.visible_text("+ Nuevo nivel").center());
    assert_ne!(app.state.document.id, first);
    assert!(app.state.studio.project_path.is_none());

    // Ctrl+S / Guardar needs no dialog for a project without a file.
    app.state.document.title = "Segunda".into();
    app.state.document.increment_revision();
    let scene = app.settle();
    app.click(scene.visible_text("Guardar").center());
    let second = app.state.studio.project_path.clone().unwrap();
    assert!(app.state.studio.library.contains(&second));

    // An edit made after saving is kept when changing to another project.
    app.state.document.artist = "Editado después".into();
    app.state.document.increment_revision();
    let scene = app.settle();
    app.click(scene.visible_text("Proyectos").center());
    let scene = app.settle();
    scene.visible_text("Editado después");
    app.click(scene.visible_text("Primera").center());
    assert!(!app.state.studio.browser.open);
    assert_eq!(app.state.document.id, first);
    assert_eq!(app.state.document.tracks[0].notes.len(), 1);
    let saved = editor_formats::project_format::load_project_file(&second).unwrap();
    assert_eq!(saved.artist, "Editado después");
    std::fs::remove_dir_all(app.state.studio.library.root()).unwrap();
}

#[test]
fn project_cards_can_be_searched_renamed_and_deleted() {
    let mut app = Workspace::new();
    app.size = vec2(1024.0, 700.0);
    for title in ["Alfa", "Beta"] {
        let document = editor_core::ProjectDocument {
            title: title.into(),
            ..Default::default()
        };
        let path = app.state.studio.library.new_project_path();
        crate::project_library::write_atomic(&document, &path).unwrap();
    }
    crate::project_browser::open(&mut app.state);
    let scene = app.settle();
    scene.visible_text("Beta");
    app.click(scene.visible_text("Buscar proyecto o artista").center());
    let scene = type_text(&mut app, "alf");
    assert!(!scene.texts.iter().any(|text| text.text == "Beta"));

    app.click(scene.visible_text("•••").center());
    let scene = app.settle();
    app.click(scene.visible_text("Cambiar nombre…").center());
    app.settle();
    let scene = type_text(&mut app, "Nuevo ");
    app.click(scene.visible_text("Guardar nombre").center());
    let names: Vec<_> = app.state.studio.library.list().into_iter().map(|e| e.name).collect();
    assert!(names.iter().any(|name| name.contains("Nuevo") && name.contains("Alfa")), "{names:?}");

    let scene = app.settle();
    app.click(scene.visible_text("•••").center());
    let scene = app.settle();
    app.click(scene.visible_text("Eliminar…").center());
    let scene = app.settle();
    assert_eq!(app.state.studio.library.list().len(), 2, "must ask first");
    app.click(scene.visible_text("Eliminar").center());
    let entries = app.state.studio.library.list();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "Beta");
    std::fs::remove_dir_all(app.state.studio.library.root()).unwrap();
}

#[test]
fn deleting_the_open_project_does_not_let_it_be_saved_again() {
    let mut app = Workspace::new();
    app.state.document.title = "Descartable".into();
    app.state.document.increment_revision();
    crate::project_browser::open(&mut app.state);
    let scene = app.settle();
    app.click(scene.visible_text("•••").center());
    let scene = app.settle();
    app.click(scene.visible_text("Eliminar…").center());
    let scene = app.settle();
    app.click(scene.visible_text("Eliminar").center());
    assert!(app.state.studio.browser.open);
    crate::studio::preserve_current(&mut app.state).unwrap();
    assert!(app.state.studio.library.list().is_empty());
    std::fs::remove_dir_all(app.state.studio.library.root()).unwrap();
}

#[test]
fn external_files_are_only_overwritten_when_the_user_chooses_to_save() {
    let folder = std::env::temp_dir().join(format!("external-project-{}", uuid::Uuid::new_v4()));
    let file = folder.join("externo.beatproj");
    let original = editor_core::ProjectDocument {
        title: "Original".into(),
        ..Default::default()
    };
    crate::project_library::write_atomic(&original, &file).unwrap();
    let title = || {
        editor_formats::project_format::load_project_file(&file)
            .unwrap()
            .title
    };
    for (button, expected) in [
        ("Cancelar", "Original"),
        ("No guardar", "Original"),
        ("Guardar y continuar", "Cambiado"),
    ] {
        let mut app = Workspace::new();
        crate::studio::open_path(&mut app.state, &file);
        app.state.document.title = "Cambiado".into();
        app.state.document.increment_revision();
        crate::project_browser::open(&mut app.state);
        let scene = app.settle();
        scene.visible_text("Abierto");
        app.click(scene.visible_text("+ Nuevo nivel").center());
        let scene = app.settle();
        app.click(scene.visible_text(button).center());
        assert_eq!(title(), expected, "{button}");
        let kept_open = app.state.studio.project_path.is_some();
        assert_eq!(kept_open, button == "Cancelar", "{button}");
        std::fs::remove_dir_all(app.state.studio.library.root()).unwrap();
    }
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn saving_keeps_the_reference_to_audio_that_is_temporarily_unavailable() {
    let mut app = Workspace::new();
    let missing = std::env::temp_dir().join(format!("sin-conectar-{}.mp3", uuid::Uuid::new_v4()));
    let document = editor_core::ProjectDocument {
        audio_stems: vec![editor_core::document::AudioStemSettings {
            id: "song".into(),
            path: missing.clone(),
            volume: 0.4,
            muted: false,
            solo: false,
        }],
        ..Default::default()
    };
    let path = app.state.studio.library.new_project_path();
    crate::project_library::write_atomic(&document, &path).unwrap();
    crate::studio::open_path(&mut app.state, &path);
    app.state.document.increment_revision();
    crate::studio::preserve_current(&mut app.state).unwrap();
    let saved = editor_formats::project_format::load_project_file(&path).unwrap();
    assert_eq!(saved.audio_stems, document.audio_stems);
    std::fs::remove_dir_all(app.state.studio.library.root()).unwrap();
}
