//! Home screen with every local project, shown at startup and from the header.
use crate::{
    app_state::AppState,
    project_library::ProjectEntry,
    studio::{self, ProjectAction},
    theme::*,
};
use egui::{
    pos2, text::LayoutJob, vec2, Align2, Color32, Context, FontId, Key, Rect, RichText, Rounding,
    Sense, Stroke, TextFormat, TextureHandle, TextureOptions, Ui,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::SystemTime,
};

const CARD_MIN_WIDTH: f32 = 220.0;
const CARD_GAP: f32 = 14.0;
const CARD_TEXT_HEIGHT: f32 = 66.0;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum SortOrder {
    #[default]
    Recent,
    Name,
}

impl SortOrder {
    fn label(self) -> &'static str {
        match self {
            Self::Recent => "Más recientes",
            Self::Name => "Nombre",
        }
    }
}

struct Thumbnail {
    modified: Option<SystemTime>,
    /// `None` when the image could not be read.
    texture: Option<TextureHandle>,
}

#[derive(Default)]
pub struct BrowserUi {
    pub open: bool,
    /// False until something has been opened, so startup has nothing to go back to.
    has_session: bool,
    entries: Vec<ProjectEntry>,
    search: String,
    sort: SortOrder,
    renaming: Option<(PathBuf, String)>,
    deleting: Option<ProjectEntry>,
    thumbnails: HashMap<PathBuf, Thumbnail>,
}

impl BrowserUi {
    pub fn enter_editor(&mut self) {
        self.open = false;
        self.has_session = true;
    }
}

enum CardAction {
    Open,
    Rename,
    Duplicate,
    Reveal,
    Delete,
    Unlink,
}

pub fn open(state: &mut AppState) {
    state.audio.pause();
    if let Err(error) = studio::preserve_current(state) {
        // Stay in the editor: leaving would hide that the work is not saved.
        state.set_status(format!("No se pudo guardar el proyecto: {error}"), COLOR_ERROR);
        return;
    }
    refresh(state);
    state.studio.browser.renaming = None;
    state.studio.browser.deleting = None;
    state.studio.browser.open = true;
}

fn refresh(state: &mut AppState) {
    state.studio.browser.entries = state.studio.library.list();
}

pub fn render(ctx: &Context, state: &mut AppState) {
    egui::TopBottomPanel::bottom("project_browser_status")
        .frame(egui::Frame::none().fill(COLOR_PANEL).inner_margin(8.0))
        .show(ctx, |ui| {
            if let Some((message, _, color)) = &state.status_message {
                ui.label(RichText::new(message).color(*color));
            }
        });
    egui::CentralPanel::default()
        .frame(egui::Frame::none().fill(COLOR_BG).inner_margin(20.0))
        .show(ctx, |ui| {
            render_toolbar(ui, state);
            ui.add_space(12.0);
            render_grid(ui, state);
        });
    render_rename(ctx, state);
    render_delete(ctx, state);

    let browser = &mut state.studio.browser;
    if browser.has_session
        && browser.renaming.is_none()
        && browser.deleting.is_none()
        && !ctx.wants_keyboard_input()
        && !ctx.memory(|memory| memory.any_popup_open())
        && ctx.input(|input| input.key_pressed(Key::Escape))
    {
        browser.open = false;
    }
}

fn render_toolbar(ui: &mut Ui, state: &mut AppState) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Mis proyectos").size(24.0).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if state.studio.browser.has_session && ui.button("Volver al editor").clicked() {
                state.studio.browser.open = false;
            }
        });
    });
    ui.label(
        RichText::new("Tus niveles se guardan solos en este equipo mientras editas.")
            .color(COLOR_TEXT_MUTED),
    );
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let new = egui::Button::new(RichText::new("+ Nuevo nivel").strong().color(COLOR_BG))
            .fill(COLOR_ACCENT_TEAL);
        if ui.add(new).clicked() {
            studio::request_action(state, ProjectAction::New);
        }
        if ui.button("Abrir archivo…").clicked() {
            studio::pick_level_file(state);
        }
        if ui.button("Abrir carpeta de canción…").clicked() {
            studio::pick_song_folder(state);
        }
        let browser = &mut state.studio.browser;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::ComboBox::from_id_salt("project_sort")
                .selected_text(browser.sort.label())
                .show_ui(ui, |ui| {
                    for sort in [SortOrder::Recent, SortOrder::Name] {
                        ui.selectable_value(&mut browser.sort, sort, sort.label());
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut browser.search)
                    .hint_text(RichText::new("Buscar proyecto o artista").color(COLOR_TEXT_MUTED))
                    .desired_width(220.0),
            );
        });
    });
}

fn render_grid(ui: &mut Ui, state: &mut AppState) {
    let browser = &state.studio.browser;
    let query = browser.search.trim().to_lowercase();
    let mut entries: Vec<ProjectEntry> = browser
        .entries
        .iter()
        .filter(|entry| {
            entry.name.to_lowercase().contains(&query)
                || entry.artist.to_lowercase().contains(&query)
        })
        .cloned()
        .collect();
    if browser.sort == SortOrder::Name {
        entries.sort_by_cached_key(|entry| entry.name.to_lowercase());
    }
    if entries.is_empty() {
        let text = if browser.entries.is_empty() {
            "Todavía no hay proyectos. Crea un nivel nuevo o abre uno que ya tengas."
        } else {
            "Ningún proyecto coincide con la búsqueda."
        };
        ui.add_space(ui.available_height() * 0.35);
        ui.vertical_centered(|ui| ui.label(RichText::new(text).size(16.0).color(COLOR_TEXT_MUTED)));
        return;
    }

    // Leave room for the scroll bar so it never covers the last column.
    let width = ui.available_width() - 14.0;
    let columns = ((width + CARD_GAP) / (CARD_MIN_WIDTH + CARD_GAP)).floor().max(1.0);
    let card_width = (width - CARD_GAP * (columns - 1.0)) / columns;
    let card_size = vec2(card_width, card_width * 9.0 / 16.0 + CARD_TEXT_HEIGHT);
    let columns = columns as usize;
    ui.spacing_mut().item_spacing = vec2(CARD_GAP, CARD_GAP);
    let mut action = None;
    // Only visible rows are built, so off-screen images are not decoded.
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show_rows(ui, card_size.y, entries.len().div_ceil(columns), |ui, rows| {
            for row in rows {
                ui.horizontal(|ui| {
                    for entry in entries.iter().skip(row * columns).take(columns) {
                        let current = state.studio.project_path.as_ref() == Some(&entry.path);
                        let thumbnails = &mut state.studio.browser.thumbnails;
                        if let Some(chosen) = render_card(ui, entry, card_size, current, thumbnails)
                        {
                            action = Some((entry.clone(), chosen));
                        }
                    }
                });
            }
        });
    if let Some((entry, action)) = action {
        apply(state, entry, action);
    }
}

fn render_card(
    ui: &mut Ui,
    entry: &ProjectEntry,
    size: egui::Vec2,
    current: bool,
    thumbnails: &mut HashMap<PathBuf, Thumbnail>,
) -> Option<CardAction> {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, entry.name.as_str())
    });
    let mut action = response.clicked().then_some(CardAction::Open);
    let rounding = Rounding::same(8.0);
    let image_rect = Rect::from_min_size(rect.min, vec2(size.x, size.y - CARD_TEXT_HEIGHT));
    let image_rounding = Rounding {
        sw: 0.0,
        se: 0.0,
        ..rounding
    };
    let texture = entry
        .image
        .as_deref()
        .and_then(|path| thumbnail(ui.ctx(), thumbnails, path));
    let painter = ui.painter();
    painter.rect_filled(rect, rounding, COLOR_PANEL);
    if let Some((id, image)) = texture {
        egui::Image::new((id, image))
            .uv(cover_uv(image, image_rect.size()))
            .rounding(image_rounding)
            .paint_at(ui, image_rect);
    } else {
        let theme = Color32::from_hex(entry.theme_color.trim()).unwrap_or(COLOR_ACCENT_TEAL);
        painter.rect_filled(image_rect, image_rounding, theme.gamma_multiply(0.35));
        let initial = entry.name.trim().chars().next().unwrap_or('?');
        painter.text(
            image_rect.center(),
            Align2::CENTER_CENTER,
            initial.to_uppercase(),
            FontId::proportional(44.0),
            COLOR_TEXT_PRIMARY,
        );
    }
    let border = if response.hovered() || response.has_focus() {
        Stroke::new(1.5_f32, COLOR_ACCENT_TEAL)
    } else {
        Stroke::new(1.0_f32, COLOR_BORDER)
    };
    painter.rect_stroke(rect, rounding, border);

    let badge = if current {
        Some("Abierto")
    } else if entry.external {
        Some("Archivo externo")
    } else {
        None
    };
    if let Some(badge) = badge {
        let galley =
            painter.layout_no_wrap(badge.into(), FontId::proportional(11.5), COLOR_TEXT_PRIMARY);
        let area = Rect::from_min_size(
            image_rect.min + vec2(8.0, 8.0),
            galley.size() + vec2(12.0, 6.0),
        );
        painter.rect_filled(area, 4.0, Color32::from_black_alpha(190));
        painter.galley(area.min + vec2(6.0, 3.0), galley, COLOR_TEXT_PRIMARY);
    }

    let modified = entry.modified.map(format_modified).unwrap_or_default();
    let (details, details_color) = match &entry.error {
        Some(error) => (error.clone(), COLOR_ERROR),
        None => (
            format!("{modified} · {} notas · {:.0} BPM", entry.notes, entry.bpm),
            COLOR_TEXT_MUTED,
        ),
    };
    let lines = [
        (entry.name.as_str(), 15.0, COLOR_TEXT_PRIMARY),
        (entry.artist.as_str(), 12.5, COLOR_TEXT_MUTED),
        (details.as_str(), 11.5, details_color),
    ];
    let mut position = pos2(rect.left() + 10.0, image_rect.bottom() + 7.0);
    for (text, font, color) in lines {
        let mut job = LayoutJob::single_section(
            // A title with line breaks still has to fit in one row.
            text.replace(['\n', '\r'], " "),
            TextFormat::simple(FontId::proportional(font), color),
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(size.x - 20.0);
        let galley = ui.fonts(|fonts| fonts.layout_job(job));
        painter.galley(position, galley, color);
        position.y += font + 5.5;
    }

    let menu_rect = Rect::from_min_size(
        pos2(image_rect.right() - 38.0, image_rect.top() + 8.0),
        vec2(30.0, 24.0),
    );
    let mut menu_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(&entry.path)
            .max_rect(menu_rect)
            .layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)),
    );
    menu_ui.spacing_mut().button_padding = vec2(4.0, 2.0);
    menu_ui
        .menu_button("•••", |ui| card_menu(ui, entry, &mut action))
        .response
        .on_hover_text("Opciones del proyecto");
    response.context_menu(|ui| card_menu(ui, entry, &mut action));
    response.on_hover_text(match &entry.error {
        Some(error) => format!("{}\n{error}", entry.path.display()),
        None => entry.path.display().to_string(),
    });
    action
}

fn card_menu(ui: &mut Ui, entry: &ProjectEntry, action: &mut Option<CardAction>) {
    let readable = entry.error.is_none();
    let mut item = |enabled: bool, label: &str, chosen: CardAction| {
        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
            *action = Some(chosen);
            ui.close_menu();
        }
    };
    item(readable, "Abrir", CardAction::Open);
    if !entry.external {
        item(readable, "Cambiar nombre…", CardAction::Rename);
    }
    item(readable, "Duplicar", CardAction::Duplicate);
    item(true, "Mostrar en la carpeta", CardAction::Reveal);
    if entry.external {
        item(true, "Quitar de la lista", CardAction::Unlink);
    } else {
        item(true, "Eliminar…", CardAction::Delete);
    }
}

fn apply(state: &mut AppState, entry: ProjectEntry, action: CardAction) {
    let result = match action {
        CardAction::Open => {
            if state.studio.project_path.as_ref() == Some(&entry.path) {
                // Already loaded: keep its undo history and cursor.
                state.studio.browser.enter_editor();
            } else {
                studio::request_action(state, ProjectAction::Open(entry.path));
            }
            return;
        }
        CardAction::Rename => {
            state.studio.browser.renaming = Some((entry.path, entry.name));
            return;
        }
        CardAction::Delete => {
            state.studio.browser.deleting = Some(entry);
            return;
        }
        CardAction::Duplicate => state
            .studio
            .library
            .duplicate(&entry.path, &format!("{} (copia)", entry.name))
            .map(|_| format!("«{}» duplicado.", entry.name)),
        CardAction::Reveal => reveal(&entry.path).map(|()| "Carpeta abierta.".into()),
        CardAction::Unlink => state
            .studio
            .library
            .unlink_external(&entry.path)
            .map(|()| "Quitado de la lista. El archivo no se ha borrado.".into()),
    };
    report(state, result);
    refresh(state);
}

fn report(state: &mut AppState, result: Result<String, String>) {
    match result {
        Ok(message) => state.set_status(message, COLOR_SUCCESS),
        Err(error) => state.set_status(error, COLOR_ERROR),
    }
}

fn render_rename(ctx: &Context, state: &mut AppState) {
    let Some((path, mut name)) = state.studio.browser.renaming.take() else {
        return;
    };
    let mut save = false;
    let mut cancel = ctx.input(|input| input.key_pressed(Key::Escape));
    dialog("Cambiar nombre").show(ctx, |ui| {
        ui.label("Nombre del proyecto en esta lista. El título de la canción no cambia.");
        let field = ui.add(egui::TextEdit::singleline(&mut name).desired_width(320.0));
        let enter = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        if !field.has_focus() && !enter && ui.memory(|memory| memory.focused().is_none()) {
            field.request_focus();
        }
        ui.horizontal(|ui| {
            let valid = !name.trim().is_empty();
            save = ui
                .add_enabled(valid, egui::Button::new("Guardar nombre"))
                .clicked()
                || enter && valid;
            cancel |= ui.button("Cancelar").clicked();
        });
    });
    if save {
        let result = state.studio.library.rename(&path, &name);
        report(state, result.map(|()| "Nombre actualizado.".into()));
        refresh(state);
    } else if !cancel {
        state.studio.browser.renaming = Some((path, name));
    }
}

fn render_delete(ctx: &Context, state: &mut AppState) {
    let Some(entry) = state.studio.browser.deleting.take() else {
        return;
    };
    let mut delete = false;
    let mut cancel = ctx.input(|input| input.key_pressed(Key::Escape));
    dialog("Eliminar proyecto").show(ctx, |ui| {
        ui.label(format!("¿Eliminar «{}»? No se puede deshacer.", entry.name));
        ui.label(
            RichText::new("El audio y las imágenes originales no se borran.")
                .color(COLOR_TEXT_MUTED),
        );
        ui.horizontal(|ui| {
            delete = ui
                .button(RichText::new("Eliminar").color(COLOR_ERROR))
                .clicked();
            cancel |= ui.button("Cancelar").clicked();
        });
    });
    if delete {
        let result = state.studio.library.delete(&entry.path);
        if result.is_ok() && state.studio.project_path.as_ref() == Some(&entry.path) {
            // Close it too; otherwise the next autosave would bring it back.
            studio::start_untitled(state, Default::default());
            state.studio.browser.open = true;
            state.studio.browser.has_session = false;
        }
        report(state, result.map(|()| format!("«{}» eliminado.", entry.name)));
        refresh(state);
    } else if !cancel {
        state.studio.browser.deleting = Some(entry);
    }
}

fn dialog(title: &str) -> egui::Window<'_> {
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO)
}

/// Cached card image. At most one is decoded per frame to keep scrolling smooth.
fn thumbnail(
    ctx: &Context,
    cache: &mut HashMap<PathBuf, Thumbnail>,
    path: &Path,
) -> Option<(egui::TextureId, egui::Vec2)> {
    let modified = std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok();
    if cache.get(path).map_or(true, |cached| cached.modified != modified) {
        let frame_id = egui::Id::new("project_thumbnail_frame");
        let frame = ctx.cumulative_pass_nr();
        if ctx.data(|data| data.get_temp::<u64>(frame_id)) == Some(frame) {
            ctx.request_repaint();
            return None;
        }
        ctx.data_mut(|data| data.insert_temp(frame_id, frame));
        let texture = crate::background::read_image(path)
            .ok()
            .map(|image| ctx.load_texture("project_thumbnail", image, TextureOptions::LINEAR));
        cache.insert(path.to_path_buf(), Thumbnail { modified, texture });
    }
    let texture = cache.get(path)?.texture.as_ref()?;
    Some((texture.id(), texture.size_vec2()))
}

/// Crop the image to fill the card without stretching it.
fn cover_uv(image: egui::Vec2, area: egui::Vec2) -> Rect {
    let scale = (area.x / image.x).max(area.y / image.y);
    Rect::from_center_size(pos2(0.5, 0.5), area / (image * scale))
}

fn format_modified(time: SystemTime) -> String {
    let time: chrono::DateTime<chrono::Local> = time.into();
    let today = chrono::Local::now().date_naive();
    match (today - time.date_naive()).num_days() {
        0 => time.format("Hoy %H:%M").to_string(),
        1 => time.format("Ayer %H:%M").to_string(),
        _ => time.format("%d/%m/%Y").to_string(),
    }
}

fn reveal(path: &Path) -> Result<(), String> {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program)
        .arg(path.parent().unwrap_or(path))
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("No se pudo abrir la carpeta: {error}"))
}
