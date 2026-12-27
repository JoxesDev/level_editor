use crate::compact::{is_compact, is_low, pane};
use crate::{app_state::AppState, theme::*};
use ab_glyph::{Font, ScaleFont};
use editor_core::{
    commands::Command,
    ui_layout::{TextAlignment, UiLayout, UiWidgetLayout},
};
use egui::{
    pos2, vec2, Align2, Color32, ColorImage, FontId, Pos2, Rect, Response, Stroke, TextureHandle,
    TextureOptions, Ui,
};
use std::collections::HashMap;

#[derive(Clone)]
struct EditTransaction {
    before: Option<UiLayout>,
}
#[derive(Clone)]
struct CanvasDrag {
    id: String,
    pointer: Pos2,
    x: f32,
    y: f32,
}
#[derive(Clone)]
struct TextTexture {
    signature: String,
    texture: TextureHandle,
}

/// Editor aids stay local; all game properties live in ProjectDocument.
#[derive(Clone)]
pub struct UiLayoutState {
    pub selected_id: Option<String>,
    pub show_guides: bool,
    pub show_sample_data: bool,
    pub show_hidden: bool,
    document_id: Option<uuid::Uuid>,
    pending: Option<EditTransaction>,
    drag: Option<CanvasDrag>,
    text_cache: HashMap<String, TextTexture>,
}

impl Default for UiLayoutState {
    fn default() -> Self {
        Self {
            selected_id: Some("score".into()),
            show_guides: true,
            show_sample_data: true,
            show_hidden: true,
            document_id: None,
            pending: None,
            drag: None,
            text_cache: HashMap::new(),
        }
    }
}

fn label(id: &str) -> &str {
    match id {
        "score" => "Puntuación",
        "combo" => "Combo y multiplicador",
        "highway" => "Carriles y receptores",
        "lane_keys" => "Teclas de carriles",
        "judgement" => "Juicio",
        "lyrics" => "Letras",
        _ => id,
    }
}

/// Native 1920×1080 defaults for designing before a Player session is connected.
pub fn fallback_defaults() -> UiLayout {
    let specs = [
        ("score", 57.6, 237.6, 320.0, 128.0, 40.0),
        ("combo", 1542.4, 237.6, 320.0, 160.0, 32.0),
        ("highway", 569.708, 0.0, 778.845, 1080.0, 0.0),
        ("judgement", 760.0, 820.0, 400.0, 70.0, 32.0),
        ("lyrics", 160.0, 290.0, 1600.0, 500.0, 54.0),
        ("lane_keys", 677.7079, 931.2948, 562.8452, 67.5, 0.0),
    ];
    UiLayout {
        widgets: specs
            .into_iter()
            .map(|(id, x, y, width, height, font_size)| UiWidgetLayout {
                id: id.into(),
                x,
                y,
                width,
                height,
                font_size,
                background_color: if id == "highway" {
                    "#05050A"
                } else {
                    "#191E24"
                }
                .into(),
                text_color: if id == "lane_keys" {
                    "#D9E6FA"
                } else if matches!(id, "score" | "combo" | "judgement") {
                    "#F2F5F7"
                } else {
                    "#FFFFFF"
                }
                .into(),
                accent_color: if id == "highway" {
                    "#2E3036"
                } else {
                    "#63D5C7"
                }
                .into(),
                background_opacity: if matches!(id, "score" | "combo") {
                    1.0
                } else if id == "highway" {
                    0.45
                } else {
                    0.0
                },
                corner_radius: if matches!(id, "score" | "combo") {
                    9.0
                } else {
                    0.0
                },
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

fn native_defaults(state: &AppState) -> UiLayout {
    let mut defaults = fallback_defaults();
    if let Some(highway) = defaults
        .widgets
        .iter_mut()
        .find(|widget| widget.id == "highway")
    {
        highway.accent_color = state.document.elements_color.clone();
    }
    if let Some(native) = state
        .live_sync
        .status
        .ui_defaults
        .as_ref()
        .filter(|layout| !layout.widgets.is_empty() && layout.validate().is_ok())
    {
        for widget in &native.widgets {
            if let Some(original) = defaults.widgets.iter_mut().find(|w| w.id == widget.id) {
                *original = widget.clone();
            }
        }
    }
    defaults
}

pub fn effective_layout(state: &AppState) -> UiLayout {
    let mut base = native_defaults(state);
    let native_highway = base.widgets.iter().find(|w| w.id == "highway").cloned();
    if let Some(overrides) = &state.document.ui_layout {
        let sx = overrides.reference_width / base.reference_width;
        let sy = overrides.reference_height / base.reference_height;
        for w in &mut base.widgets {
            w.x *= sx;
            w.y *= sy;
            w.width *= sx;
            w.height *= sy;
        }
        base.reference_width = overrides.reference_width;
        base.reference_height = overrides.reference_height;
        for replacement in &overrides.widgets {
            if let Some(widget) = base.widgets.iter_mut().find(|w| w.id == replacement.id) {
                *widget = replacement.clone();
            }
        }
        // Until the labels have an explicit override, they travel with the lanes.
        // The Player follows the same transform and old five-widget layouts keep
        // their original behavior.
        if !overrides.widgets.iter().any(|w| w.id == "lane_keys") {
            if let (Some(original), Some(highway)) = (
                native_highway,
                overrides.widgets.iter().find(|w| w.id == "highway"),
            ) {
                let sx = highway.width * highway.scale / original.width;
                let sy = highway.height * highway.scale / original.height;
                if let Some(keys) = base.widgets.iter_mut().find(|w| w.id == "lane_keys") {
                    keys.x = highway.x + (keys.x - original.x) * sx;
                    keys.y = highway.y + (keys.y - original.y) * sy;
                    keys.width *= sx;
                    keys.height *= sy;
                    keys.visible = highway.visible;
                    keys.text_color = highway.text_color.clone();
                    keys.font_size = highway.font_size;
                    keys.use_level_font = highway.use_level_font;
                }
            }
        }
    }
    base
}

fn layout_for_preset(state: &AppState) -> UiLayout {
    let mut layout = effective_layout(state);
    let keys_customized = state
        .document
        .ui_layout
        .as_ref()
        .is_some_and(|layout| layout.widgets.iter().any(|w| w.id == "lane_keys"));
    if !keys_customized {
        layout.widgets.retain(|w| w.id != "lane_keys");
    }
    layout
}

fn begin_edit(state: &mut AppState) {
    if state.ui_layout.pending.is_none() {
        state.ui_layout.pending = Some(EditTransaction {
            before: state.document.ui_layout.clone(),
        });
    }
}

fn preview_widget(state: &mut AppState, widget: UiWidgetLayout) {
    begin_edit(state);
    let layout = state
        .document
        .ui_layout
        .get_or_insert_with(UiLayout::default);
    if let Some(current) = layout.widgets.iter_mut().find(|w| w.id == widget.id) {
        *current = widget;
    } else {
        layout.widgets.push(widget);
    }
}

pub fn finish_pending_edit(state: &mut AppState) {
    state.ui_layout.drag = None;
    if let Some(transaction) = state.ui_layout.pending.take() {
        let new = state.document.ui_layout.clone();
        if new != transaction.before {
            state.document.ui_layout = transaction.before.clone();
            state.history.execute(
                Command::SetUiLayout {
                    old: transaction.before,
                    new,
                },
                &mut state.document,
            );
        }
    }
}

fn cancel_edit(state: &mut AppState) {
    state.ui_layout.drag = None;
    if let Some(transaction) = state.ui_layout.pending.take() {
        state.document.ui_layout = transaction.before;
    }
}

fn replace_layout(state: &mut AppState, new: Option<UiLayout>) {
    finish_pending_edit(state);
    let old = state.document.ui_layout.clone();
    if old != new {
        state
            .history
            .execute(Command::SetUiLayout { old, new }, &mut state.document);
    }
}

fn reset_widget(state: &mut AppState, id: &str) {
    let mut new = state.document.ui_layout.clone().unwrap_or_default();
    new.widgets.retain(|widget| widget.id != id);
    replace_layout(state, Some(new));
}

pub fn apply_preset_daw_corners(state: &mut AppState) {
    let mut layout = layout_for_preset(state);
    for w in &mut layout.widgets {
        match w.id.as_str() {
            "score" => {
                w.x = 40.0;
                w.y = 40.0
            }
            "combo" => {
                w.x = layout.reference_width - w.width * w.scale - 40.0;
                w.y = 40.0
            }
            _ => {}
        }
    }
    replace_layout(state, Some(layout));
}

pub fn apply_preset_arcade(state: &mut AppState) {
    let mut layout = layout_for_preset(state);
    for w in &mut layout.widgets {
        match w.id.as_str() {
            "score" => {
                w.x = 120.0;
                w.y = 440.0
            }
            "combo" => {
                w.x = 1480.0;
                w.y = 440.0
            }
            "judgement" => {
                w.x = 760.0;
                w.y = 680.0
            }
            _ => {}
        }
    }
    replace_layout(state, Some(layout));
}

pub fn apply_preset_minimal(state: &mut AppState) {
    let mut layout = layout_for_preset(state);
    for w in &mut layout.widgets {
        if w.id != "lane_keys" {
            w.visible = matches!(w.id.as_str(), "highway" | "judgement" | "lyrics");
        }
    }
    replace_layout(state, Some(layout));
}

pub fn render_tab_ui(ui: &mut Ui, state: &mut AppState) {
    if state.ui_layout.document_id != Some(state.document.id) {
        let initial_selection = if state.ui_layout.document_id.is_none() {
            state.ui_layout.selected_id.clone()
        } else {
            Some("score".into())
        };
        state.ui_layout = UiLayoutState {
            document_id: Some(state.document.id),
            selected_id: initial_selection,
            ..Default::default()
        };
    }
    if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
        cancel_edit(state);
    }
    if is_compact(ui.ctx()) {
        let text_editing = render_compact_ui(ui, state);
        finish_released_edit(ui, state, text_editing);
        return;
    }
    let size = ui.available_size().max(vec2(0.0, 0.0));
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let gap = ui.spacing().item_spacing.x.min(rect.width() / 4.0);
    let width = (rect.width() - gap * 2.0).max(0.0);
    let left_width = 230.0_f32.min(width * 0.25);
    let right_width = 280.0_f32.min(width * 0.29);
    let left = Rect::from_min_size(rect.min, vec2(left_width, rect.height()));
    let right = Rect::from_min_max(pos2(rect.right() - right_width, rect.top()), rect.max);
    let center = Rect::from_min_max(
        pos2(left.right() + gap, rect.top()),
        pos2(right.left() - gap, rect.bottom()),
    );
    for x in [left.right() + gap * 0.5, right.left() - gap * 0.5] {
        ui.painter().line_segment(
            [pos2(x, rect.top()), pos2(x, rect.bottom())],
            Stroke::new(1.0_f32, COLOR_BORDER),
        );
    }
    let mut pane = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("real_ui_catalog")
            .max_rect(left)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    pane.set_clip_rect(ui.clip_rect().intersect(left));
    egui::ScrollArea::vertical()
        .id_salt("real_ui_catalog_scroll")
        .max_height(left.height())
        .auto_shrink([false, false])
        .show(&mut pane, |ui| catalog(ui, state));
    let mut pane = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("real_ui_canvas")
            .max_rect(center)
            .layout(egui::Layout::top_down(egui::Align::Center)),
    );
    pane.set_clip_rect(ui.clip_rect().intersect(center));
    canvas(&mut pane, state);
    let mut pane = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("real_ui_inspector")
            .max_rect(right)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    pane.set_clip_rect(ui.clip_rect().intersect(right));
    let mut text_editing = false;
    egui::ScrollArea::vertical()
        .id_salt("real_ui_inspector_scroll")
        .max_height(right.height())
        .auto_shrink([false, false])
        .show(&mut pane, |ui| inspector(ui, state, &mut text_editing));
    finish_released_edit(ui, state, text_editing);
}

/// The canvas stays above its settings unless the phone is on its side.
fn render_compact_ui(ui: &mut Ui, state: &mut AppState) -> bool {
    let shown = if is_low(ui.ctx()) {
        match pane(ui, "hud_low", &["Diseño", "Elementos", "Ajustes"]) {
            0 => {
                canvas(ui, state);
                return false;
            }
            index => index - 1,
        }
    } else {
        // The canvas takes the height it is offered.
        let height = ui.available_width() * 9.0 / 16.0 + 40.0;
        ui.allocate_ui(vec2(ui.available_width(), height), |ui| canvas(ui, state));
        ui.add_space(4.0);
        pane(ui, "hud", &["Elementos", "Ajustes"])
    };
    let mut text_editing = false;
    egui::ScrollArea::vertical()
        .id_salt(("compact_hud_scroll", shown))
        .auto_shrink([false, false])
        .show(ui, |ui| match shown {
            0 => catalog(ui, state),
            _ => inspector(ui, state, &mut text_editing),
        });
    text_editing
}

fn finish_released_edit(ui: &Ui, state: &mut AppState, text_editing: bool) {
    let release = ui.input(|i| i.pointer.any_released() || i.key_pressed(egui::Key::Enter));
    if !ui.input(|i| i.pointer.primary_down()) && (release || !text_editing) {
        finish_pending_edit(state);
    }
}

fn catalog(ui: &mut Ui, state: &mut AppState) {
    ui.heading("Elementos del juego");
    ui.label(
        egui::RichText::new("Cambios por nivel, aplicados a Unity.")
            .small()
            .color(COLOR_TEXT_MUTED),
    );
    ui.separator();
    ui.label(egui::RichText::new("Presets de diseño:").small().color(COLOR_TEXT_MUTED));
    ui.horizontal_wrapped(|ui| {
        if ui.button("Juego original").clicked() {
            replace_layout(state, Some(UiLayout::reset()));
        }
        if ui.button("Esquinas").clicked() {
            apply_preset_daw_corners(state);
        }
        if ui.button("Arcade").clicked() {
            apply_preset_arcade(state);
        }
        if ui.button("Minimal").clicked() {
            apply_preset_minimal(state);
        }
    });
    ui.checkbox(&mut state.ui_layout.show_guides, "Guías");
    ui.checkbox(&mut state.ui_layout.show_hidden, "Mostrar ocultos");
    ui.checkbox(&mut state.ui_layout.show_sample_data, "Datos demo");
    ui.separator();
    let widgets = effective_layout(state).widgets;
    for mut widget in widgets {
        ui.push_id(widget.id.clone(), |ui| {
            ui.horizontal(|ui| {
                if ui
                    .small_button(if widget.visible { "⏺" } else { "○" })
                    .on_hover_text("Mostrar u ocultar en el juego")
                    .clicked()
                {
                    widget.visible = !widget.visible;
                    preview_widget(state, widget.clone());
                    finish_pending_edit(state);
                }
                if ui
                    .selectable_label(
                        state.ui_layout.selected_id.as_deref() == Some(&widget.id),
                        label(&widget.id),
                    )
                    .clicked()
                {
                    finish_pending_edit(state);
                    state.ui_layout.selected_id = Some(widget.id.clone());
                }
            });
        });
    }
    ui.separator();
    ui.collapsing("Fuente del nivel", |ui| {
        crate::font_settings::render_live_picker(ui, state)
    });
    if let Some(layout) = &state.document.ui_layout {
        if let Err(error) = layout.validate() {
            ui.colored_label(COLOR_WARNING, error);
        }
    }
}

fn widget_rect(widget: &UiWidgetLayout, canvas: Rect, layout: &UiLayout) -> Rect {
    let sx = canvas.width() / layout.reference_width;
    let sy = canvas.height() / layout.reference_height;
    Rect::from_min_size(
        pos2(canvas.left() + widget.x * sx, canvas.top() + widget.y * sy),
        vec2(
            widget.width * widget.scale * sx,
            widget.height * widget.scale * sy,
        ),
    )
}

fn hit_widget(
    layout: &UiLayout,
    canvas: Rect,
    pointer: Pos2,
    selected: Option<&str>,
    show_hidden: bool,
) -> Option<UiWidgetLayout> {
    let eligible = |widget: &&UiWidgetLayout| {
        (widget.visible || show_hidden) && widget_rect(widget, canvas, layout).contains(pointer)
    };
    if let Some(widget) = layout
        .widgets
        .iter()
        .filter(eligible)
        .find(|w| Some(w.id.as_str()) == selected)
    {
        return Some(widget.clone());
    }
    layout
        .widgets
        .iter()
        .filter(eligible)
        .min_by(|a, b| (a.width * a.height).total_cmp(&(b.width * b.height)))
        .cloned()
}

fn canvas(ui: &mut Ui, state: &mut AppState) {
    let native = state.live_sync.texture.is_some() && state.live_sync.is_connected_unity;
    ui.horizontal(|ui| {
        ui.strong("Diseño del juego");
        ui.label(
            egui::RichText::new(if native {
                "Unity · imagen real del juego"
            } else if crate::studio::WEB {
                "Aproximación del juego"
            } else {
                "Diseño sin conexión · aproximación del juego"
            })
            .small()
            .color(if native { COLOR_SUCCESS } else { COLOR_WARNING }),
        );
        ui.label(egui::RichText::new("?").color(COLOR_TEXT_MUTED)).on_hover_text(
            "Arrastra un elemento para moverlo. Mayús: ajustar a 10 px. Esc: cancelar.",
        );
    });
    if let Some(error) = &state.live_sync.last_error {
        ui.colored_label(COLOR_WARNING, error);
    }
    let available = ui.available_size().max(vec2(1.0, 1.0));
    let width = available.x.min(available.y * 16.0 / 9.0).max(1.0);
    let (response, painter) = ui.allocate_painter(
        vec2(width, width * 9.0 / 16.0),
        egui::Sense::click_and_drag(),
    );
    let rect = response.rect;
    let painter = painter.with_clip_rect(rect);
    painter.rect_filled(
        rect,
        0.0,
        color(&state.document.theme_color, Color32::BLACK),
    );
    if native {
        painter.image(
            state.live_sync.texture.as_ref().unwrap().id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        draw_offline(ui, state, &painter, rect);
    }
    let layout = effective_layout(state);
    if response.clicked() {
        if let Some(pointer) = response.interact_pointer_pos() {
            if let Some(widget) = hit_widget(
                &layout,
                rect,
                pointer,
                state.ui_layout.selected_id.as_deref(),
                state.ui_layout.show_hidden,
            ) {
                state.ui_layout.selected_id = Some(widget.id);
            }
        }
    }
    if response.drag_started() {
        let pointer = ui
            .input(|i| i.pointer.press_origin())
            .or_else(|| response.interact_pointer_pos());
        if let Some(pointer) = pointer {
            if let Some(widget) = hit_widget(
                &layout,
                rect,
                pointer,
                state.ui_layout.selected_id.as_deref(),
                state.ui_layout.show_hidden,
            )
            .filter(|w| !w.locked)
            {
                begin_edit(state);
                state.ui_layout.selected_id = Some(widget.id.clone());
                state.ui_layout.drag = Some(CanvasDrag {
                    id: widget.id,
                    pointer,
                    x: widget.x,
                    y: widget.y,
                });
            }
        }
    }
    if response.dragged() {
        if let (Some(drag), Some(pointer)) = (
            state.ui_layout.drag.clone(),
            response.interact_pointer_pos(),
        ) {
            if let Some(mut widget) = layout.widgets.iter().find(|w| w.id == drag.id).cloned() {
                widget.x =
                    drag.x + (pointer.x - drag.pointer.x) * layout.reference_width / rect.width();
                widget.y =
                    drag.y + (pointer.y - drag.pointer.y) * layout.reference_height / rect.height();
                if ui.input(|i| i.modifiers.shift) {
                    widget.x = (widget.x / 10.0).round() * 10.0;
                    widget.y = (widget.y / 10.0).round() * 10.0;
                }
                widget.x = widget.x.clamp(-16384.0, 16384.0);
                widget.y = widget.y.clamp(-16384.0, 16384.0);
                preview_widget(state, widget);
            }
        }
    }
    if response.drag_stopped() {
        finish_pending_edit(state);
    }
    let layout = effective_layout(state);
    if state.ui_layout.show_guides {
        let center = rect.center();
        painter.line_segment(
            [pos2(center.x, rect.top()), pos2(center.x, rect.bottom())],
            Stroke::new(1.0_f32, COLOR_ACCENT_TEAL.linear_multiply(0.25)),
        );
        painter.line_segment(
            [pos2(rect.left(), center.y), pos2(rect.right(), center.y)],
            Stroke::new(1.0_f32, COLOR_ACCENT_TEAL.linear_multiply(0.25)),
        );
    }
    for widget in &layout.widgets {
        let selected = state.ui_layout.selected_id.as_deref() == Some(&widget.id);
        if !widget.visible && !state.ui_layout.show_hidden {
            continue;
        }
        if selected || state.ui_layout.show_guides {
            let bounds = widget_rect(widget, rect, &layout);
            let stroke = if selected {
                COLOR_ACCENT_TEAL
            } else if !widget.visible {
                COLOR_WARNING
            } else {
                COLOR_TEXT_MUTED.linear_multiply(0.35)
            };
            painter.rect_stroke(
                bounds,
                0.0,
                Stroke::new(if selected { 2.0 } else { 1.0_f32 }, stroke),
            );
            if selected {
                painter.text(
                    pos2(
                        bounds.left() + 4.0,
                        (bounds.top() - 14.0).max(rect.top() + 2.0),
                    ),
                    Align2::LEFT_TOP,
                    label(&widget.id),
                    FontId::proportional(11.0),
                    stroke,
                );
            }
        }
    }
}

fn color(value: &str, fallback: Color32) -> Color32 {
    u32::from_str_radix(value.trim_start_matches('#'), 16)
        .ok()
        .filter(|_| value.len() == 7)
        .map(|rgb| Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8))
        .unwrap_or(fallback)
}

fn default_font_size(id: &str) -> f32 {
    match id {
        "score" => 40.0,
        "combo" => 32.0,
        "lyrics" => 54.0,
        "judgement" => 32.0,
        "lane_keys" => 36.45,
        _ => 48.0,
    }
}

fn draw_offline(ui: &Ui, state: &mut AppState, painter: &egui::Painter, rect: Rect) {
    let layout = effective_layout(state);
    // The nominal TMP rectangle is twice as wide as it is tall. Its half
    // width is the inset of the first/last label centers within the group.
    let key_inset = native_defaults(state)
        .widgets
        .into_iter()
        .find(|widget| widget.id == "lane_keys")
        .map(|widget| (widget.height / widget.width).clamp(0.0, 0.5))
        .unwrap_or(0.1);
    for widget in &layout.widgets {
        if !widget.visible {
            continue;
        }
        let bounds = widget_rect(widget, rect, &layout);
        let bg = color(&widget.background_color, Color32::BLACK)
            .linear_multiply(widget.background_opacity);
        if widget.id != "lane_keys" {
            let radius = widget.corner_radius * rect.width() / layout.reference_width;
            painter.rect_filled(
                bounds,
                radius,
                bg,
            );
            if widget.id == "lyrics" && widget.border_width > 0.0 {
                let width = (widget.border_width * bounds.width() / widget.width)
                    .min(bounds.width().min(bounds.height()) * 0.5);
                painter.rect_stroke(
                    bounds.shrink(width * 0.5),
                    (radius - width * 0.5).max(0.0),
                    Stroke::new(width, color(&widget.border_color, Color32::WHITE)),
                );
            }
        }
        if widget.id == "highway" {
            for lane in 0..5 {
                let x = bounds.left() + bounds.width() * (lane as f32 + 0.5) / 5.0;
                painter.line_segment(
                    [pos2(x, bounds.top()), pos2(x, bounds.bottom())],
                    Stroke::new(
                        1.0_f32,
                        color(&widget.accent_color, COLOR_ACCENT_TEAL).linear_multiply(0.5),
                    ),
                );
                let y = bounds.top() + bounds.height() * 0.84;
                let r = (bounds.width() / 12.0).min(12.0);
                painter.add(egui::Shape::closed_line(
                    vec![
                        pos2(x, y - r),
                        pos2(x + r, y),
                        pos2(x, y + r),
                        pos2(x - r, y),
                    ],
                    Stroke::new(1.0_f32, color(&widget.accent_color, COLOR_ACCENT_TEAL)),
                ));
            }
            continue;
        }
        let demo = state.ui_layout.show_sample_data;
        let text = match widget.id.as_str() {
            "score" => {
                if demo {
                    "score\n123456".into()
                } else {
                    "score\n0".into()
                }
            }
            "combo" => {
                if demo {
                    "combo\n128\nmultiplier x4".into()
                } else {
                    "combo\n0\nmultiplier x1".into()
                }
            }
            "judgement" => {
                if demo {
                    "PERFECT".into()
                } else {
                    "Juicio".into()
                }
            }
            "lyrics" => state
                .document
                .lyrics
                .main
                .iter()
                .rev()
                .find(|line| line.time <= state.audio.playhead_seconds)
                .map(|line| line.text.clone())
                .unwrap_or_else(|| "Letras del nivel".into()),
            "lane_keys" => "A S J K L".into(),
            _ => String::new(),
        };
        let size = if widget.font_size > 0.0 {
            widget.font_size
        } else {
            default_font_size(&widget.id)
        };
        let text_color = color(&widget.text_color, Color32::WHITE);
        if widget.id == "lyrics" && (widget.text_bold || widget.text_italic || widget.text_underline
            || matches!(widget.text_alignment, TextAlignment::Left | TextAlignment::Right))
        {
            let font = FontId::proportional((size * bounds.width() / widget.width).max(6.0));
            let text_bounds = if widget.border_width > 0.0 {
                let inset = ((widget.border_width + 8.0) * bounds.width() / widget.width)
                    .min(bounds.width().min(bounds.height()) * 0.25);
                bounds.shrink(inset)
            } else {
                bounds
            };
            let mut format = egui::TextFormat::simple(font, text_color);
            format.italics = widget.text_italic;
            if widget.text_underline {
                format.underline = Stroke::new(1.0_f32, text_color);
            }
            let mut job = egui::text::LayoutJob::single_section(text, format);
            job.wrap.max_width = text_bounds.width();
            let galley = ui.fonts(|fonts| fonts.layout_job(job));
            let width = galley.size().x;
            let x = match widget.text_alignment {
                TextAlignment::Left => text_bounds.left(),
                TextAlignment::Right => text_bounds.right() - width,
                _ => text_bounds.center().x - width * 0.5,
            };
            let origin = pos2(x, text_bounds.center().y - galley.size().y * 0.5);
            let painter = painter.with_clip_rect(text_bounds.intersect(rect));
            if widget.text_bold {
                painter.galley(origin + vec2(0.6, 0.0), galley.clone(), text_color);
            }
            painter.galley(origin, galley, text_color);
            continue;
        }
        let font = if widget.use_level_font {
            state.document.font_path()
        } else {
            None
        };
        let mut drawn = false;
        if let Some(path) = font {
            let metadata = editor_platform::fs::metadata(&path).ok();
            let signature = format!(
                "{}:{:?}:{:?}:{}:{}:{}:{}:{}",
                path.display(),
                metadata.as_ref().map(|m| m.len()),
                metadata.and_then(|m| m.modified().ok()),
                text,
                size,
                widget.width,
                widget.height,
                key_inset
            );
            if state
                .ui_layout
                .text_cache
                .get(&widget.id)
                .map(|cached| &cached.signature)
                != Some(&signature)
            {
                state.ui_layout.text_cache.remove(&widget.id);
                let width = widget.width.min(2048.0) as usize;
                let height = widget.height.min(1024.0) as usize;
                let rasterized = if widget.id == "lane_keys" {
                    raster_lane_keys(&path, size, width, height, key_inset)
                } else {
                    raster_text(&path, &text, size, width, height)
                };
                if let Ok(image) = rasterized {
                    let texture =
                        ui.ctx()
                            .load_texture("layout_font_text", image, TextureOptions::LINEAR);
                    state
                        .ui_layout
                        .text_cache
                        .insert(widget.id.clone(), TextTexture { signature, texture });
                }
            }
            if let Some(cached) = state.ui_layout.text_cache.get(&widget.id) {
                let size = cached.texture.size_vec2()
                    * vec2(
                        rect.width() / layout.reference_width,
                        rect.height() / layout.reference_height,
                    )
                    * widget.scale;
                let target = Rect::from_center_size(bounds.center(), size.min(bounds.size()));
                painter.image(
                    cached.texture.id(),
                    target,
                    Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                    text_color,
                );
                drawn = true;
            }
        }
        if !drawn {
            let font = FontId::proportional(
                (size * rect.width() / layout.reference_width * widget.scale).max(6.0),
            );
            if widget.id == "lane_keys" {
                for (lane, key) in ["A", "S", "J", "K", "L"].into_iter().enumerate() {
                    painter.with_clip_rect(bounds.intersect(rect)).text(
                        pos2(
                            bounds.left() + bounds.width() * key_label_fraction(lane, key_inset),
                            bounds.center().y,
                        ),
                        Align2::CENTER_CENTER,
                        key,
                        font.clone(),
                        text_color,
                    );
                }
            } else {
                painter.text(
                    bounds.center(),
                    Align2::CENTER_CENTER,
                    text,
                    font,
                    text_color,
                );
            }
        }
    }
}

/// Paint a real glyph at each lane center instead of relying on space widths in
/// the chosen font. Position and spacing stay tied to the draggable group box.
fn raster_lane_keys(
    path: &std::path::Path,
    size: f32,
    width: usize,
    height: usize,
    inset: f32,
) -> Result<ColorImage, String> {
    let bytes = editor_platform::fs::read(path).map_err(|e| e.to_string())?;
    let font = ab_glyph::FontRef::try_from_slice(&bytes).map_err(|e| e.to_string())?;
    let scaled = font.as_scaled(size);
    let width = width.max(1);
    let height = height.max(1);
    let mut image = ColorImage::new([width, height], Color32::TRANSPARENT);
    for (lane, key) in ['A', 'S', 'J', 'K', 'L'].into_iter().enumerate() {
        let id = scaled.glyph_id(key);
        let glyph = id.with_scale_and_position(size, ab_glyph::point(0.0, 0.0));
        if let Some(outline) = font.outline_glyph(glyph) {
            let bounds = outline.px_bounds();
            let center_x = width as f32 * key_label_fraction(lane, inset);
            let x_offset = (center_x - bounds.width() * 0.5).round() as i32;
            let y_offset = (height as f32 * 0.5 - bounds.height() * 0.5).round() as i32;
            outline.draw(|x, y, coverage| {
                let x = x_offset + x as i32;
                let y = y_offset + y as i32;
                if x >= 0 && y >= 0 && (x as usize) < width && (y as usize) < height {
                    image.pixels[y as usize * width + x as usize] =
                        Color32::from_rgba_unmultiplied(255, 255, 255, (coverage * 255.0) as u8);
                }
            });
        }
    }
    Ok(image)
}

fn key_label_fraction(lane: usize, inset: f32) -> f32 {
    inset + (1.0 - 2.0 * inset) * lane as f32 / 4.0
}

fn raster_text(
    path: &std::path::Path,
    text: &str,
    size: f32,
    width: usize,
    height: usize,
) -> Result<ColorImage, String> {
    let bytes = editor_platform::fs::read(path).map_err(|e| e.to_string())?;
    let font = ab_glyph::FontRef::try_from_slice(&bytes).map_err(|e| e.to_string())?;
    let scaled = font.as_scaled(size);
    let width = width.max(1);
    let height = height.max(1);
    let mut image = ColorImage::new([width, height], Color32::TRANSPARENT);
    let mut point = ab_glyph::point(4.0, scaled.ascent() + 4.0);
    for character in text.chars() {
        let id = scaled.glyph_id(character);
        if character == '\n' || point.x + scaled.h_advance(id) > width as f32 {
            point.x = 4.0;
            point.y += scaled.height() + scaled.line_gap();
            if character == '\n' {
                continue;
            }
        }
        if let Some(outline) = font.outline_glyph(id.with_scale_and_position(size, point)) {
            let bounds = outline.px_bounds();
            outline.draw(|x, y, coverage| {
                let x = bounds.min.x as i32 + x as i32;
                let y = bounds.min.y as i32 + y as i32;
                if x >= 0 && y >= 0 && (x as usize) < width && (y as usize) < height {
                    image.pixels[y as usize * width + x as usize] =
                        Color32::from_rgba_unmultiplied(255, 255, 255, (coverage * 255.0) as u8);
                }
            });
        }
        point.x += scaled.h_advance(id);
    }
    Ok(image)
}

fn value(
    ui: &mut Ui,
    label: &str,
    number: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    editing: &mut bool,
) -> Response {
    let response = ui
        .horizontal(|ui| {
            ui.label(label);
            ui.add(egui::DragValue::new(number).speed(0.5).range(range))
        })
        .inner;
    *editing |= response.has_focus() && ui.ctx().wants_keyboard_input();
    response
}

fn color_control(ui: &mut Ui, label: &str, value: &mut String) {
    let current = color(value, Color32::WHITE);
    let mut rgb = [current.r(), current.g(), current.b()];
    ui.horizontal(|ui| {
        ui.label(label);
        if ui.color_edit_button_srgb(&mut rgb).changed() {
            *value = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
        }
    });
}

fn inspector(ui: &mut Ui, state: &mut AppState, editing: &mut bool) {
    ui.heading("Propiedades del juego");
    let Some(id) = state.ui_layout.selected_id.clone() else {
        ui.label("Selecciona un elemento.");
        return;
    };
    let Some(mut widget) = effective_layout(state)
        .widgets
        .into_iter()
        .find(|w| w.id == id)
    else {
        return;
    };
    let before = widget.clone();
    ui.strong(label(&id));
    ui.label(
        egui::RichText::new(format!("ID: {id}"))
            .small()
            .color(COLOR_TEXT_MUTED),
    );
    ui.checkbox(&mut widget.visible, "Visible en el juego");
    ui.checkbox(&mut widget.locked, "Bloquear arrastre");
    ui.separator();
    value(ui, "X", &mut widget.x, -16384.0..=16384.0, editing);
    value(ui, "Y", &mut widget.y, -16384.0..=16384.0, editing);
    value(ui, "Ancho", &mut widget.width, 1.0..=16384.0, editing);
    value(ui, "Alto", &mut widget.height, 1.0..=16384.0, editing);
    value(ui, "Escala", &mut widget.scale, 0.1..=10.0, editing);
    ui.separator();
    if id != "lane_keys" {
        ui.add(
            egui::Slider::new(&mut widget.background_opacity, 0.0..=1.0).text("Opacidad de fondo"),
        );
        if id != "highway" {
            value(
                ui,
                "Radio esquinas",
                &mut widget.corner_radius,
                0.0..=512.0,
                editing,
            );
        }
        color_control(ui, "Fondo", &mut widget.background_color);
        color_control(ui, "Acento", &mut widget.accent_color);
    }
    color_control(ui, "Texto", &mut widget.text_color);
    if id == "lyrics" {
        ui.collapsing("Formato de texto", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut widget.text_bold, "Negrita");
                ui.checkbox(&mut widget.text_italic, "Cursiva");
                ui.checkbox(&mut widget.text_underline, "Subrayado");
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Alineación");
                for (alignment, name) in [
                    (TextAlignment::Original, "Original"),
                    (TextAlignment::Left, "Izquierda"),
                    (TextAlignment::Center, "Centro"),
                    (TextAlignment::Right, "Derecha"),
                ] {
                    ui.selectable_value(&mut widget.text_alignment, alignment, name);
                }
            });
        });
        ui.collapsing("Borde del recuadro", |ui| {
            value(ui, "Grosor", &mut widget.border_width, 0.0..=64.0, editing);
            color_control(ui, "Borde", &mut widget.border_color);
        });
    }
    ui.separator();
    value(
        ui,
        "Tamaño de fuente",
        &mut widget.font_size,
        0.0..=512.0,
        editing,
    );
    ui.label(
        egui::RichText::new("0 conserva el tamaño original.")
            .small()
            .color(COLOR_TEXT_MUTED),
    );
    ui.checkbox(&mut widget.use_level_font, "Usar fuente del nivel");
    if widget != before {
        preview_widget(state, widget);
    }
    ui.separator();
    if ui.button("Restablecer este elemento").clicked() {
        reset_widget(state, &id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::ui_layout::UI_WIDGET_IDS;
    #[test]
    fn gestures_presets_reset_and_undo_store_only_intentional_overrides() {
        let mut state = AppState::new();
        let original = effective_layout(&state);
        assert_eq!(original.widgets.len(), UI_WIDGET_IDS.len());
        let mut score = original
            .widgets
            .iter()
            .find(|w| w.id == "score")
            .unwrap()
            .clone();
        score.x += 100.0;
        preview_widget(&mut state, score.clone());
        score.x += 20.0;
        preview_widget(&mut state, score.clone());
        assert_eq!(state.document.revision, 0);
        finish_pending_edit(&mut state);
        assert_eq!(state.document.ui_layout.as_ref().unwrap().widgets.len(), 1);
        assert_eq!(state.document.revision, 1);
        assert!(state.undo());
        assert!(state.document.ui_layout.is_none());
        assert!(!state.history.can_undo());
        assert!(state.redo());
        assert_eq!(
            state.document.ui_layout.as_ref().unwrap().widgets[0].x,
            score.x
        );
        apply_preset_minimal(&mut state);
        assert_eq!(state.document.ui_layout.as_ref().unwrap().widgets.len(), 5);
        assert!(state.undo());
        assert_eq!(state.document.ui_layout.as_ref().unwrap().widgets.len(), 1);
        reset_widget(&mut state, "score");
        assert!(state
            .document
            .ui_layout
            .as_ref()
            .unwrap()
            .widgets
            .is_empty());
        assert!(state.undo());
        assert_eq!(state.document.ui_layout.as_ref().unwrap().widgets.len(), 1);
    }
    #[test]
    fn canceled_drag_and_new_document_do_not_leak_layout_or_history() {
        let mut state = AppState::new();
        let mut score = effective_layout(&state).widgets.remove(0);
        score.y += 90.0;
        preview_widget(&mut state, score);
        cancel_edit(&mut state);
        assert!(state.document.ui_layout.is_none());
        assert!(!state.history.can_undo());
        apply_preset_arcade(&mut state);
        state.load_document(Default::default());
        assert!(state.document.ui_layout.is_none());
        assert!(state.ui_layout.pending.is_none());
    }

    #[test]
    fn lane_keys_follow_legacy_highway_until_explicitly_customized() {
        let mut state = AppState::new();
        let native = fallback_defaults();
        let mut old_player = native.clone();
        old_player.widgets.retain(|w| w.id != "lane_keys");
        state.live_sync.status.ui_defaults = Some(old_player);
        let defaults = effective_layout(&state);
        assert_eq!(defaults.widgets.len(), 6);
        let original_keys = defaults
            .widgets
            .iter()
            .find(|w| w.id == "lane_keys")
            .unwrap();
        let original_highway = defaults.widgets.iter().find(|w| w.id == "highway").unwrap();
        let mut highway = original_highway.clone();
        highway.x += 180.0;
        highway.y += 40.0;
        highway.width *= 0.8;
        highway.height *= 0.9;
        highway.text_color = "#AA5500".into();
        highway.font_size = 42.0;
        highway.use_level_font = false;
        preview_widget(&mut state, highway.clone());
        finish_pending_edit(&mut state);
        let following = effective_layout(&state);
        let keys = following
            .widgets
            .iter()
            .find(|w| w.id == "lane_keys")
            .unwrap();
        assert!((keys.x - (highway.x + (original_keys.x - original_highway.x) * 0.8)).abs() < 0.01);
        assert!((keys.y - (highway.y + (original_keys.y - original_highway.y) * 0.9)).abs() < 0.01);
        assert_eq!(keys.text_color, highway.text_color);
        assert_eq!(keys.font_size, 42.0);
        assert!(!keys.use_level_font);
        assert_eq!(state.document.ui_layout.as_ref().unwrap().widgets.len(), 1);

        let mut custom = keys.clone();
        custom.x = 100.0;
        custom.y = 200.0;
        custom.font_size = 60.0;
        custom.visible = true;
        preview_widget(&mut state, custom.clone());
        finish_pending_edit(&mut state);
        highway.visible = false;
        highway.x = 800.0;
        preview_widget(&mut state, highway);
        finish_pending_edit(&mut state);
        assert_eq!(
            effective_layout(&state)
                .widgets
                .iter()
                .find(|w| w.id == "lane_keys"),
            Some(&custom)
        );
        apply_preset_minimal(&mut state);
        assert_eq!(
            state
                .document
                .ui_layout
                .as_ref()
                .unwrap()
                .widgets
                .iter()
                .find(|w| w.id == "lane_keys"),
            Some(&custom)
        );
        reset_widget(&mut state, "lane_keys");
        assert!(!state
            .document
            .ui_layout
            .as_ref()
            .unwrap()
            .widgets
            .iter()
            .any(|w| w.id == "lane_keys"));
        assert!(state.undo());
        assert_eq!(
            effective_layout(&state)
                .widgets
                .iter()
                .find(|w| w.id == "lane_keys"),
            Some(&custom)
        );
    }
}
