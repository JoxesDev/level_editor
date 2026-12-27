use egui::{Color32, Stroke, Style, Visuals};

pub const COLOR_BG: Color32 = Color32::from_rgb(0x10, 0x12, 0x16);
pub const COLOR_PANEL: Color32 = Color32::from_rgb(0x18, 0x1B, 0x21);
pub const COLOR_PANEL_ALT: Color32 = Color32::from_rgb(0x20, 0x24, 0x2C);
pub const COLOR_BORDER: Color32 = Color32::from_rgb(0x2B, 0x30, 0x39);
pub const COLOR_TEXT_PRIMARY: Color32 = Color32::from_rgb(0xEE, 0xF1, 0xF5);
pub const COLOR_TEXT_MUTED: Color32 = Color32::from_rgb(0xA6, 0xAF, 0xBD);
pub const COLOR_ACCENT_TEAL: Color32 = Color32::from_rgb(0x55, 0xD6, 0xBE);
pub const COLOR_ACCENT_HOVER: Color32 = Color32::from_rgb(0x73, 0xE4, 0xCF);
pub const COLOR_WARNING: Color32 = Color32::from_rgb(0xF5, 0xA6, 0x23);
pub const COLOR_ERROR: Color32 = Color32::from_rgb(0xE0, 0x56, 0x56);
pub const COLOR_SUCCESS: Color32 = Color32::from_rgb(0x50, 0xC8, 0x78);

// Colors for the 5 lanes
pub const LANE_COLORS: [Color32; 5] = [
    Color32::from_rgb(0x00, 0xD2, 0xFF), // Lane 0: Cyan / Neon Blue
    Color32::from_rgb(0x50, 0xE3, 0xC2), // Lane 1: Mint Green
    Color32::from_rgb(0xF8, 0xE7, 0x1C), // Lane 2: Bright Yellow
    Color32::from_rgb(0xF5, 0xA6, 0x23), // Lane 3: Warm Orange
    Color32::from_rgb(0xBD, 0x10, 0xE0), // Lane 4: Vibrant Purple
];

pub fn apply_capcut_theme(ctx: &egui::Context) {
    // Styles belong to one theme: a system in light mode would show egui's own.
    ctx.set_theme(egui::Theme::Dark);
    let mut visuals = Visuals::dark();

    visuals.override_text_color = Some(COLOR_TEXT_PRIMARY);
    visuals.panel_fill = COLOR_PANEL;
    visuals.window_fill = COLOR_PANEL;
    visuals.faint_bg_color = COLOR_BG;
    visuals.extreme_bg_color = COLOR_BG;

    visuals.widgets.noninteractive.bg_fill = COLOR_PANEL;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, COLOR_BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, COLOR_TEXT_MUTED);
    visuals.widgets.noninteractive.rounding = egui::Rounding::same(6.0);

    visuals.widgets.inactive.bg_fill = COLOR_PANEL_ALT;
    // Buttons paint `weak_bg_fill`; keep them flat so only hover/focus draws an outline.
    visuals.widgets.inactive.weak_bg_fill = COLOR_PANEL_ALT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, COLOR_BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, COLOR_TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = egui::Rounding::same(6.0);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x28, 0x2D, 0x37);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x28, 0x2D, 0x37);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.2_f32, COLOR_ACCENT_TEAL);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, COLOR_TEXT_PRIMARY);
    visuals.widgets.hovered.rounding = egui::Rounding::same(6.0);

    visuals.widgets.active.bg_fill = Color32::from_rgb(0x20, 0x45, 0x43);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(0x20, 0x45, 0x43);
    visuals.widgets.open.weak_bg_fill = Color32::from_rgb(0x28, 0x2D, 0x37);
    visuals.widgets.open.bg_fill = Color32::from_rgb(0x28, 0x2D, 0x37);
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, COLOR_BORDER);
    visuals.widgets.open.rounding = egui::Rounding::same(6.0);
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, COLOR_ACCENT_HOVER);
    // egui also uses the active foreground for RichText::strong headings.
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, COLOR_TEXT_PRIMARY);
    visuals.widgets.active.rounding = egui::Rounding::same(6.0);

    visuals.hyperlink_color = COLOR_ACCENT_TEAL;
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(0x55, 0xD6, 0xBE, 60);
    visuals.selection.stroke = Stroke::new(1.5_f32, COLOR_ACCENT_TEAL);

    let mut style = Style {
        visuals,
        ..Default::default()
    };
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    // egui's default small text (~9 px) is hard to read in Ubuntu Light.
    style.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::proportional(11.5),
    );
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.menu_margin = egui::Margin::same(6.0);
    style.visuals.window_rounding = egui::Rounding::same(8.0);
    style.visuals.menu_rounding = egui::Rounding::same(6.0);
    style.visuals.window_stroke = Stroke::new(1.0_f32, COLOR_BORDER);

    ctx.set_style(style);
}

/// Fingers need larger targets than a mouse pointer.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn apply_touch_sizes(ctx: &egui::Context) {
    // Holding a finger still opens the menu of a right click.
    ctx.options_mut(|options| {
        options.input_options.max_click_duration = crate::compact::MAX_TAP_SECONDS;
    });
    ctx.style_mut(|style| {
        style.spacing.interact_size = egui::vec2(40.0, 34.0);
        style.spacing.button_padding = egui::vec2(9.0, 7.0);
        style.spacing.item_spacing = egui::vec2(8.0, 7.0);
        style.spacing.icon_width = 22.0;
        style.spacing.icon_width_inner = 13.0;
        style.spacing.slider_width = 130.0;
        style.interaction.resize_grab_radius_side = 10.0;
        style.interaction.resize_grab_radius_corner = 18.0;
        // Labels are for scrolling with a finger, not for selecting text.
        style.interaction.selectable_labels = false;
    });
}
