use crate::app_state::AppState;
use crate::theme::COLOR_ACCENT_TEAL;
use editor_core::document::{LyricPosition, LyricsDocument, ProjectDocument};
use egui::{pos2, vec2, Context, Id, Key, PointerButton, Pos2, Rect, Ui, Vec2};

#[derive(Clone, Copy)]
struct WordDrag {
    document: uuid::Uuid,
    revision: u64,
    line: usize,
    word: usize,
    press: Pos2,
    anchor: LyricPosition,
    bounds: Rect,
    units_per_point: Vec2,
    position: Option<LyricPosition>,
}

impl WordDrag {
    fn belongs_to(&self, document: &ProjectDocument) -> bool {
        self.document == document.id && self.revision == document.revision
    }

    fn update_position(&mut self, pointer: Pos2) {
        let delta = (pointer - self.press) * self.units_per_point;
        let position = LyricPosition {
            x: (self.anchor.x + delta.x).clamp(0.0, 1920.0),
            y: (self.anchor.y + delta.y).clamp(0.0, 1080.0),
        };
        self.position = (position != self.anchor).then_some(position);
    }

    fn apply(&self, lyrics: &mut LyricsDocument) {
        if let Some(position) = self.position {
            if let Some(word) = lyrics
                .main
                .get_mut(self.line)
                .and_then(|line| line.words.get_mut(self.word))
            {
                word.position = Some(position);
            }
        }
    }
}

fn drag_id() -> Id {
    Id::new("lyrics_preview_word_drag")
}

pub(crate) fn cancel_preview_word_drag(ctx: &Context) {
    ctx.data_mut(|data| data.remove::<WordDrag>(drag_id()));
}

pub(crate) fn preview_document_with_word_drag(
    ctx: &Context,
    document: &ProjectDocument,
) -> Option<ProjectDocument> {
    let drag = ctx.data(|data| data.get_temp::<WordDrag>(drag_id()))?;
    if !ctx.input(|input| input.pointer.primary_down()) || !drag.belongs_to(document) {
        cancel_preview_word_drag(ctx);
        return None;
    }
    drag.position?;
    let mut preview = document.clone();
    drag.apply(&mut preview.lyrics);
    Some(preview)
}

fn hit_word(state: &AppState, frame: Rect, uv: Rect, pointer: Pos2) -> Option<WordDrag> {
    let sync = &state.live_sync;
    if !sync.frame_is_current() || !frame.contains(pointer) {
        return None;
    }
    let geometry = sync.status.lyric_geometry.as_ref()?;
    let line = state.document.lyrics.main.get(geometry.line_index)?;
    let spans = vec2(geometry.reference_span_x, geometry.reference_span_y);
    if !spans.is_finite() || spans.x <= 0.0 || spans.y <= 0.0 {
        return None;
    }
    let project = egui::emath::RectTransform::from_to(uv, frame);
    geometry.words.iter().rev().find_map(|word| {
        line.words.get(word.word_index)?;
        if !word.anchor_x.is_finite() || !word.anchor_y.is_finite() {
            return None;
        }
        let bounds = project.transform_rect(Rect::from_min_max(
            pos2(word.left, word.top),
            pos2(word.right, word.bottom),
        ));
        if !bounds.is_positive() || !bounds.expand(4.0).intersect(frame).contains(pointer) {
            return None;
        }
        Some(WordDrag {
            document: state.document.id,
            revision: state.document.revision,
            line: geometry.line_index,
            word: word.word_index,
            press: pointer,
            anchor: LyricPosition {
                x: word.anchor_x,
                y: word.anchor_y,
            },
            bounds,
            units_per_point: spans * uv.size() / frame.size(),
            position: None,
        })
    })
}

pub(super) fn interact(
    ui: &Ui,
    frame: Rect,
    uv: Rect,
    state: &mut AppState,
    lyrics: &mut LyricsDocument,
) {
    let ctx = ui.ctx();
    let sense = egui::Sense {
        focusable: false,
        ..egui::Sense::click_and_drag()
    };
    let response = ui.interact(frame, drag_id().with("surface"), sense);
    let (press, release, down, pointer, cancel) = ui.input(|input| {
        let mut press = None;
        let mut release = None;
        for event in &input.events {
            if let egui::Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                ..
            } = event
            {
                if *pressed {
                    press = Some(*pos);
                    release = None;
                } else {
                    release = Some(*pos);
                }
            }
        }
        (
            press,
            release,
            input.pointer.primary_down(),
            input.pointer.interact_pos(),
            input.key_pressed(Key::Escape) || !input.focused,
        )
    });
    if cancel {
        cancel_preview_word_drag(ctx);
        return;
    }

    let mut drag = ctx
        .data(|data| data.get_temp::<WordDrag>(drag_id()))
        .filter(|drag| drag.belongs_to(&state.document));
    let hovered = response
        .hover_pos()
        .and_then(|pointer| hit_word(state, frame, uv, pointer));
    if let Some(press) = press {
        drag = None;
        if response.interact_rect.contains(press) && ctx.layer_id_at(press) == Some(ui.layer_id()) {
            drag = hit_word(state, frame, uv, press);
        }
        if let Some(drag) = drag {
            state.selected_lyrics_line = Some(drag.line);
            state.selected_lyrics_word = Some(drag.word);
        }
    }

    let outline = if let Some(drag) = &mut drag {
        if let Some(pointer) = release.or(pointer) {
            if drag.position.is_some() || drag.press.distance(pointer) >= 3.0 {
                drag.update_position(pointer);
            }
        }
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        let offset = drag.position.map_or(Vec2::ZERO, |position| {
            vec2(position.x - drag.anchor.x, position.y - drag.anchor.y) / drag.units_per_point
        });
        Some(drag.bounds.translate(offset))
    } else {
        hovered.map(|word| {
            ctx.set_cursor_icon(egui::CursorIcon::Grab);
            word.bounds
        })
    };
    if let Some(bounds) = outline {
        ui.painter()
            .with_clip_rect(ui.clip_rect().intersect(frame))
            .rect_stroke(
                bounds.expand(3.0),
                3.0,
                egui::Stroke::new(1.5_f32, COLOR_ACCENT_TEAL),
            );
    }

    if release.is_some() {
        if let Some(drag) = drag {
            drag.apply(lyrics);
        }
    }
    if down {
        if let Some(drag) = drag {
            ctx.data_mut(|data| data.insert_temp(drag_id(), drag));
            return;
        }
    }
    cancel_preview_word_drag(ctx);
}
