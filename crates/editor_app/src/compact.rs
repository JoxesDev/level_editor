//! Layout for phones: one pane at a time and toolbars that slide sideways.
use crate::theme::*;
use egui::{Context, Event, PointerButton, Pos2, RawInput, TouchPhase, Ui};

/// Too narrow for side-by-side panes, or too low for stacked ones.
pub fn is_compact(ctx: &Context) -> bool {
    let size = ctx.screen_rect().size();
    size.x < 760.0 || size.y < 480.0
}

/// A phone on its side has no height to stack panes.
pub fn is_low(ctx: &Context) -> bool {
    ctx.screen_rect().height() < 480.0
}

/// One line of controls: it slides on phones and wraps on larger screens.
pub fn toolbar<R>(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    if !is_compact(ui.ctx()) {
        return ui.horizontal_wrapped(add).inner;
    }
    egui::ScrollArea::horizontal()
        .id_salt(id)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| ui.horizontal(add).inner)
        .inner
}

/// Chooses the pane on screen and returns its index.
pub fn pane(ui: &mut Ui, id: &str, names: &[&str]) -> usize {
    let id = egui::Id::new("compact_pane").with(id);
    let mut current = ui.ctx().data(|data| data.get_temp(id)).unwrap_or(0);
    current = current.min(names.len().saturating_sub(1));
    ui.columns(names.len(), |columns| {
        for (index, name) in names.iter().enumerate() {
            let selected = index == current;
            let text = egui::RichText::new(*name).color(if selected {
                COLOR_ACCENT_TEAL
            } else {
                COLOR_TEXT_MUTED
            });
            let button = egui::Button::new(text).selected(selected);
            let button = columns[index].vertical_centered_justified(|ui| ui.add(button));
            if button.inner.clicked() {
                current = index;
            }
        }
    });
    ui.ctx().data_mut(|data| data.insert_temp(id, current));
    current
}

/// A separate area for one pane, clipped to it.
pub fn compact_pane(ui: &mut Ui, id: &str, rect: egui::Rect) -> Ui {
    let mut pane = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    pane.set_clip_rect(ui.clip_rect().intersect(rect));
    pane
}

/// Menus with many entries scroll instead of leaving the screen.
pub fn menu_body<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    if !is_compact(ui.ctx()) {
        return add(ui);
    }
    let height = ui.ctx().screen_rect().height() * 0.72;
    ui.set_max_height(height);
    // A visible bar tells that there are more entries below.
    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
    egui::ScrollArea::vertical()
        .max_height(height)
        .show(ui, add)
        .inner
}

pub trait FitScreen {
    /// Keeps a window's desktop size unless the screen is smaller.
    fn fit(self, ctx: &Context) -> Self;
}

impl FitScreen for egui::Window<'_> {
    fn fit(self, ctx: &Context) -> Self {
        if !is_compact(ctx) {
            return self;
        }
        let screen = ctx.screen_rect().shrink(6.0);
        // The frame and the title are drawn around this size.
        let size = screen.size() - egui::vec2(16.0, 52.0);
        self.constrain_to(screen)
            .default_width(size.x)
            .max_width(size.x)
            .max_height(size.y)
            .scroll([true, true])
            .resizable(false)
    }
}

/// Taps longer than this are never clicks; see `theme::apply_touch_sizes`.
pub const MAX_TAP_SECONDS: f64 = 0.45;

/// Turns holding a finger still into a right click. egui opens the menu too,
/// but closes it again while the finger is still down.
#[derive(Default)]
pub struct LongPress {
    pressed: Option<(Pos2, f64)>,
    /// The finger already opened a menu, so the rest of its touch is ignored.
    used: bool,
}

impl LongPress {
    const SECONDS: f64 = 0.5;
    const MAX_MOVEMENT: f32 = 10.0;

    pub fn filter(&mut self, ctx: &Context, raw: &mut RawInput) {
        let now = raw.time.unwrap_or_else(|| ctx.input(|i| i.time));
        let starts = |event: &Event| matches!(event, Event::Touch { phase: TouchPhase::Start, .. });
        let touches = raw.events.iter().filter(|event| starts(event)).count();
        raw.events.retain(|event| match event {
            Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. } => {
                self.used = false;
                self.pressed = (touches == 1).then_some((*pos, now));
                true
            }
            Event::PointerButton { button: PointerButton::Primary, .. } => {
                self.pressed = None;
                !self.used
            }
            Event::PointerMoved(pos) => {
                if self.pressed.is_some_and(|(start, _)| start.distance(*pos) > Self::MAX_MOVEMENT) {
                    self.pressed = None;
                }
                !self.used
            }
            Event::PointerGone => {
                self.used = false;
                true
            }
            _ => true,
        });
        if touches > 0 && !raw.events.iter().any(|event| matches!(event, Event::PointerButton { .. })) {
            // A second finger: the start of a gesture.
            self.pressed = None;
        }
        let held = self.pressed.filter(|(_, since)| now - since >= Self::SECONDS);
        if let Some((pos, _)) = held {
            self.pressed = None;
            self.used = true;
            for (button, pressed) in [
                (PointerButton::Primary, false),
                (PointerButton::Secondary, true),
                (PointerButton::Secondary, false),
            ] {
                raw.events.push(Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: raw.modifiers,
                });
            }
        } else if let Some((_, since)) = self.pressed {
            let left = (Self::SECONDS - (now - since)).max(0.0);
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
        ctx.data_mut(|data| data.insert_temp(Self::id(), held.is_some()));
    }

    fn id() -> egui::Id {
        egui::Id::new("long_press")
    }

    /// True in the frame where the menu opens; the press must not edit too.
    pub fn just_used(ctx: &Context) -> bool {
        ctx.data(|data| data.get_temp(Self::id())).unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Phone {
        ctx: Context,
        press: LongPress,
        time: f64,
        clicks: usize,
        menu: bool,
    }

    impl Phone {
        fn new() -> Self {
            let ctx = Context::default();
            crate::theme::apply_touch_sizes(&ctx);
            Self { ctx, press: LongPress::default(), time: 0.0, clicks: 0, menu: false }
        }

        fn frame(&mut self, seconds: f64, events: Vec<Event>) {
            self.time += seconds;
            let mut raw = RawInput {
                time: Some(self.time),
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(390.0, 780.0))),
                events,
                ..Default::default()
            };
            self.press.filter(&self.ctx, &mut raw);
            let (clicks, menu) = (&mut self.clicks, &mut self.menu);
            *menu = false;
            let _ = self.ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let size = ui.available_size();
                    let (canvas, _) = ui.allocate_painter(size, egui::Sense::click_and_drag());
                    *clicks += usize::from(canvas.clicked());
                    canvas.context_menu(|ui| {
                        *menu = true;
                        ui.label("Menú");
                    });
                });
            });
        }

        fn touch(&mut self, seconds: f64, phase: TouchPhase, pos: Pos2) {
            let touch = Event::Touch {
                device_id: egui::TouchDeviceId(0),
                id: egui::TouchId(1),
                phase,
                pos,
                force: None,
            };
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.frame(seconds, match phase {
                TouchPhase::Start => vec![button(true), touch],
                TouchPhase::Move => vec![Event::PointerMoved(pos), touch],
                _ => vec![button(false), Event::PointerGone, touch],
            });
        }
    }

    const POINT: Pos2 = Pos2::new(200.0, 400.0);

    #[test]
    fn holding_a_finger_opens_a_menu_that_stays_open() {
        let mut phone = Phone::new();
        phone.frame(0.0, vec![]);
        phone.touch(0.1, TouchPhase::Start, POINT);
        phone.touch(0.3, TouchPhase::Move, POINT + egui::vec2(3.0, 2.0));
        assert!(!phone.menu);
        for _ in 0..5 {
            phone.frame(0.1, vec![]);
        }
        assert!(phone.menu);
        phone.touch(0.1, TouchPhase::End, POINT);
        phone.frame(0.1, vec![]);
        assert!(phone.menu, "the menu closed when the finger was lifted");
        assert_eq!(phone.clicks, 0);
    }

    #[test]
    fn taps_and_drags_do_not_open_the_menu() {
        let mut phone = Phone::new();
        phone.frame(0.0, vec![]);
        phone.touch(0.1, TouchPhase::Start, POINT);
        phone.touch(0.1, TouchPhase::End, POINT);
        assert_eq!((phone.clicks, phone.menu), (1, false));
        phone.touch(1.0, TouchPhase::Start, POINT);
        phone.touch(0.1, TouchPhase::Move, POINT + egui::vec2(0.0, 40.0));
        phone.frame(1.0, vec![]);
        assert!(!phone.menu);
        phone.touch(0.1, TouchPhase::End, POINT + egui::vec2(0.0, 40.0));
        assert_eq!((phone.clicks, phone.menu), (1, false));
    }
}
