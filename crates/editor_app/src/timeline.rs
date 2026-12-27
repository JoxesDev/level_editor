use crate::app_state::AppState;
use crate::theme::*;
use egui::{vec2, Color32, Pos2, Rect, Stroke, Ui};

pub fn render_timeline(ui: &mut Ui, state: &mut AppState) {
    ui.label(egui::RichText::new("Línea de tiempo").strong());

    let avail_width = ui.available_width();
    let timeline_height = 85.0;

    let (response, painter) = ui.allocate_painter(
        vec2(avail_width, timeline_height),
        egui::Sense::click_and_drag(),
    );
    let rect = response.rect;

    // Background
    painter.rect_filled(rect, 4.0, COLOR_PANEL);
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0_f32, COLOR_BORDER));

    let song_dur = if state.audio.duration_seconds > 0.0 {
        state.audio.duration_seconds
    } else {
        // Fallback: estimate from last note or event
        let max_tick = state
            .document
            .active_track()
            .and_then(|t| t.notes.last().map(|n| n.end_tick()))
            .unwrap_or(192 * 64);
        state.timing.tick_to_seconds(max_tick).max(30.0)
    };

    let ruler_height = 20.0;
    let waveform_rect = Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() + ruler_height),
        Pos2::new(rect.right(), rect.bottom() - 15.0),
    );

    // 1. Draw Waveform
    if let Some(ref wf) = state.waveform {
        if !wf.peaks_100hz.is_empty() {
            let num_pixels = waveform_rect.width() as usize;
            let mid_y = waveform_rect.center().y;
            let half_h = waveform_rect.height() * 0.45;

            for px in 0..num_pixels {
                let norm = px as f32 / num_pixels as f32;
                let Some(peak) = wf.peak_at(norm * song_dur, false) else {
                    break;
                };

                let y_top = mid_y - peak.max * half_h;
                let y_bot = mid_y - peak.min * half_h;
                let x = waveform_rect.left() + px as f32;

                painter.line_segment(
                    [Pos2::new(x, y_top), Pos2::new(x, y_bot)],
                    Stroke::new(1.0_f32, Color32::from_rgb(0x35, 0x55, 0x6E)),
                );
            }
        }
    } else {
        // Subtle placeholder waveform line
        let mid_y = waveform_rect.center().y;
        painter.line_segment(
            [
                Pos2::new(waveform_rect.left(), mid_y),
                Pos2::new(waveform_rect.right(), mid_y),
            ],
            Stroke::new(1.0_f32, Color32::from_rgb(0x28, 0x30, 0x3C)),
        );
    }

    // 2. Draw Musical Ruler ticks and labels
    let preferred_step = if song_dur > 180.0 {
        10.0
    } else if song_dur > 60.0 {
        5.0
    } else {
        2.0
    };
    // Labels are about 30 points wide.
    let step_sec = [2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0]
        .into_iter()
        .find(|step| *step >= preferred_step && step / song_dur * rect.width() >= 38.0)
        .unwrap_or(600.0);

    let mut sec = 0.0f32;
    while sec <= song_dur {
        let norm = sec / song_dur;
        let x = rect.left() + norm * rect.width();

        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.top() + 6.0)],
            Stroke::new(1.0_f32, COLOR_TEXT_MUTED),
        );

        let mins = (sec / 60.0).floor() as u32;
        let s = (sec % 60.0).floor() as u32;
        let galley = painter.layout_no_wrap(
            format!("{mins:02}:{s:02}"),
            egui::FontId::monospace(9.0),
            COLOR_TEXT_MUTED,
        );
        let label_left = (x - galley.size().x * 0.5).clamp(
            rect.left() + 2.0,
            (rect.right() - galley.size().x - 2.0).max(rect.left() + 2.0),
        );
        painter.galley(
            Pos2::new(label_left, rect.top() + 10.0),
            galley,
            COLOR_TEXT_MUTED,
        );

        sec += step_sec;
    }

    // 3. Draw Note Density markers at the bottom strip
    if let Some(track) = state.document.active_track() {
        let bottom_y = rect.bottom() - 6.0;
        for note in &track.notes {
            let note_sec = state.timing.tick_to_seconds(note.tick);
            if note_sec <= song_dur {
                let x = rect.left() + (note_sec / song_dur) * rect.width();
                let col = LANE_COLORS[note.lane.min(4) as usize];
                painter.line_segment(
                    [Pos2::new(x, bottom_y - 6.0), Pos2::new(x, bottom_y)],
                    Stroke::new(1.0_f32, col),
                );
            }
        }
    }

    // 4. Draw Playhead
    let cur_sec = state.audio.playhead_seconds;
    let cur_norm = (cur_sec / song_dur).clamp(0.0, 1.0);
    let playhead_x = rect.left() + cur_norm * rect.width();

    painter.line_segment(
        [
            Pos2::new(playhead_x, rect.top()),
            Pos2::new(playhead_x, rect.bottom()),
        ],
        Stroke::new(2.5_f32, COLOR_ACCENT_TEAL),
    );

    // Playhead head handle
    let handle_rect =
        Rect::from_center_size(Pos2::new(playhead_x, rect.top() + 8.0), vec2(10.0, 14.0));
    painter.rect_filled(handle_rect, 2.0, COLOR_ACCENT_TEAL);

    // 5. Handle Click & Drag Scrubbing
    if response.clicked() || response.dragged() {
        if let Some(pos) = response.interact_pointer_pos() {
            let target_norm = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            let target_sec = target_norm * song_dur;
            state.audio.seek(target_sec);
        }
    }
}
