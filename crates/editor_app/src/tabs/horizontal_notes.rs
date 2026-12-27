//! Native DAW overview. Ticks are the horizontal coordinate, so imported tempo
//! changes remain musically aligned while the waveform follows the tempo map.
use super::note_editing::*;
use crate::app_state::AppState;
use crate::compact::{is_compact, pane};
use crate::render_helpers::*;
use crate::theme::*;
use editor_core::commands::Command;
use editor_core::document::{ChartEvent, StarPowerPhrase};
use egui::{vec2, Align2, Color32, FontId, Key, PointerButton, Pos2, Rect, Stroke, Ui};
use uuid::Uuid;

#[derive(Clone)]
enum DawItem {
    Event(ChartEvent),
    Lyric { index: usize, time: f32 },
    Star { phrase: StarPowerPhrase, tail: bool },
}
#[derive(Clone)]
struct DawDrag {
    document: Uuid,
    track: Uuid,
    revision: u64,
    item: DawItem,
    anchor_tick: i64,
    tick: i64,
}

#[derive(Clone)]
struct DawMenu {
    document: Uuid,
    track: Uuid,
    revision: u64,
    tick: i64,
    in_notes: bool,
    item: Option<DawItem>,
}

fn event_band(name: &str) -> usize {
    if name.starts_with("section ") {
        0
    } else if name.starts_with("lyric ") || name.starts_with("phrase_") {
        2
    } else {
        1
    }
}

pub fn render_horizontal_notes(ui: &mut Ui, state: &mut AppState) {
    let compact = is_compact(ui.ctx());
    if compact && pane(ui, "notes", &["Pista", "Herramientas"]) == 1 {
        egui::ScrollArea::vertical()
            .id_salt("daw_notes_inspector_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| render_notes_inspector(ui, state));
        return;
    }
    if !compact {
        ui.label(egui::RichText::new("DAW · arrastra eventos, secciones, letras o Star Power · clic derecho para abrir el menú").color(COLOR_TEXT_MUTED));
        ui.separator();
    }
    ui.horizontal_top(|ui| {
        let height=ui.available_height().max(1.0);
        let inspector_width = if compact { 0.0 } else { 280.0 };
        let canvas_size=vec2((ui.available_width()-inspector_width).max(1.0),height);
        let (response,painter)=ui.allocate_painter(canvas_size,egui::Sense::click_and_drag());
        let rect=response.rect;
        painter.rect_filled(rect,0.0,COLOR_PANEL);
        let label_width=86.0_f32.min(rect.width()*0.18);
        let ruler_h=28.0_f32;
        let wave_h=42.0_f32.min(rect.height()*0.1);
        let band_h=26.0_f32.min((rect.height()-ruler_h-wave_h).max(0.0)/10.0);
        let notes_top=rect.top()+ruler_h+wave_h+4.0*band_h;
        let lane_height=((rect.bottom()-notes_top)/5.0).max(1.0);
        let lanes=Rect::from_min_max(Pos2::new(rect.left()+label_width,notes_top),rect.max);
        let content=Rect::from_min_max(Pos2::new(lanes.left(),rect.top()),rect.max);
        let content_painter=painter.with_clip_rect(content.intersect(ui.clip_rect()));
        let resolution=state.document.resolution.max(1);
        let play_tick=state.timing.seconds_to_tick(state.audio.playhead_seconds);
        let pixels_per_tick=(state.pixels_per_second*60.0/state.timing.bpm_at_tick(play_tick).max(1.0)/resolution as f32).max(0.02);
        let scroll_id = response.id.with("scroll");
        let (mut scroll, last_play_tick) = ui.ctx().data(|data| {
            data.get_temp::<(Uuid, f32, i64)>(scroll_id)
                .filter(|(doc, _, _)| *doc == state.document.id)
                .map_or((0.0, None), |(_, scroll, tick)| (scroll, Some(tick)))
        });
        let visible=content.width()/pixels_per_tick;
        let play_tick_outside = (play_tick as f32) < scroll || (play_tick as f32) > scroll + visible;
        if state.audio.is_playing || (last_play_tick != Some(play_tick) && play_tick_outside) {
            scroll=(play_tick as f32-visible*0.25).max(0.0);
        }
        if response.hovered() {
            ui.input(|i| {
                if !i.modifiers.ctrl && i.raw_scroll_delta.x!=0.0 {scroll=(scroll-i.raw_scroll_delta.x/pixels_per_tick).max(0.0);}
            });
        }
        let navigation = touch_navigation(ui, state, &response, |_| true);
        if let Some(movement) = navigation {
            scroll = (scroll - movement.x / pixels_per_tick).max(0.0);
        }
        ui.ctx().data_mut(|data| data.insert_temp(scroll_id, (state.document.id, scroll, play_tick)));
        let x_at=|tick:i64|content.left()+(tick as f32-scroll)*pixels_per_tick;
        let snap=state.snap;
        let tick_at=|pos:Pos2|snap.snap((scroll+(pos.x-content.left())/pixels_per_tick).round().max(0.0) as i64,resolution);
        let bands:[Rect;4]=std::array::from_fn(|i|Rect::from_min_max(
            Pos2::new(content.left(),rect.top()+ruler_h+wave_h+i as f32*band_h),
            Pos2::new(rect.right(),rect.top()+ruler_h+wave_h+(i+1) as f32*band_h)));
        let wave_rect=Rect::from_min_max(Pos2::new(content.left(),rect.top()+ruler_h),Pos2::new(content.right(),rect.top()+ruler_h+wave_h));
        for (i,label) in ["Secciones","Efectos","Letras","Star Power"].iter().enumerate() {
            painter.rect_filled(bands[i],0.0,if i%2==0 {Color32::from_rgb(18,24,34)} else {Color32::from_rgb(23,29,39)});
            painter.text(Pos2::new(rect.left()+6.0,bands[i].center().y),Align2::LEFT_CENTER,*label,FontId::proportional(11.0),COLOR_TEXT_MUTED);
            painter.line_segment([bands[i].left_bottom(),bands[i].right_bottom()],Stroke::new(1.0_f32,COLOR_BORDER));
        }
        painter.text(Pos2::new(rect.left()+6.0,wave_rect.center().y),Align2::LEFT_CENTER,"Audio",FontId::proportional(11.0),COLOR_TEXT_MUTED);
        for lane in 0..5 {
            let lane_rect=Rect::from_min_max(Pos2::new(content.left(),notes_top+lane as f32*lane_height),Pos2::new(content.right(),notes_top+(lane+1) as f32*lane_height));
            painter.rect_filled(lane_rect,0.0,if lane%2==0 {Color32::from_rgb(16,24,32)} else {Color32::from_rgb(20,28,38)});
            painter.text(Pos2::new(rect.left()+6.0,lane_rect.center().y),Align2::LEFT_CENTER,format!("{} · {}",lane+1,["A","S","J","K","L"][lane]),FontId::proportional(12.0),COLOR_TEXT_MUTED);
            painter.line_segment([lane_rect.left_bottom(),lane_rect.right_bottom()],Stroke::new(1.0_f32,COLOR_BORDER));
        }
        if let Some(wave)=state.waveform.as_ref() {
            for px in 0..content.width().max(0.0) as usize {
                let tick=(scroll+px as f32/pixels_per_tick).max(0.0) as i64;
                let seconds=state.timing.tick_to_seconds(tick);
                if let Some(peak)=wave.peak_at(seconds, false) {
                    let x=content.left()+px as f32;
                    content_painter.line_segment([Pos2::new(x,wave_rect.center().y-peak.max*wave_h*0.45),Pos2::new(x,wave_rect.center().y-peak.min*wave_h*0.45)],Stroke::new(1.0_f32,COLOR_ACCENT_TEAL.linear_multiply(0.5)));
                }
            }
        }
        let step=state.snap.ticks_per_step(resolution).max(1);
        // Grid density is capped in physical space at high zoom-out levels.
        let draw_step=step*((5.0/(step as f32*pixels_per_tick)).ceil() as i64).max(1);
        let end=(scroll+visible) as i64;
        for (tick, position) in grid_marks(state,scroll as i64,end,draw_step) {
            let x=x_at(tick);
            let measure=tick==position.measure_start;
            let beat=position.tick_in_beat==0;
            content_painter.line_segment([Pos2::new(x,rect.top()),Pos2::new(x,rect.bottom())],Stroke::new(if measure {1.4}else{0.7_f32},if measure {COLOR_ACCENT_TEAL.linear_multiply(0.65)} else if beat {COLOR_BORDER} else {Color32::from_rgb(29,38,49)}));
            if measure || (beat && position.ticks_per_beat as f32*pixels_per_tick>72.0) {
                content_painter.text(Pos2::new(x+4.0,rect.top()+6.0),Align2::LEFT_TOP,format!("{}:{}",position.measure,position.beat),FontId::monospace(10.0),COLOR_TEXT_MUTED);
            }
        }
        let drag_id = response.id.with("item_drag");
        let mut drag=ui.ctx().data(|d|d.get_temp::<DawDrag>(drag_id));
        let track_id=state.document.active_track().map(|t|t.id).unwrap_or_default();
        let released = response.drag_stopped_by(PointerButton::Primary);
        let dragging = response.dragged_by(PointerButton::Primary);
        let blocked = canvas_pointer_blocked(&response) || navigation.is_some();
        let escape = ui.input(|input| input.key_pressed(Key::Escape));
        if drag.as_ref().is_some_and(|drag| {
            drag.document != state.document.id || drag.track != track_id
                || drag.revision != state.document.revision || !(released || dragging) || escape || blocked
        }) {
            drag = None;
        }
        let mut item_hits:Vec<(Rect,DawItem)>=Vec::new();
        let mut badge=|tick:i64,band:usize,label:&str,color:Color32,item:DawItem| {
            let active_tick=match (&drag,&item) {
                (Some(d),DawItem::Event(e)) if matches!(&d.item,DawItem::Event(o) if o.id==e.id)=>d.tick,
                (Some(d),DawItem::Lyric{index,..}) if matches!(&d.item,DawItem::Lyric{index:old,..} if old==index)=>d.tick,
                _=>tick,
            };
            let galley=content_painter.layout_no_wrap(label.to_owned(),FontId::proportional(10.0),COLOR_TEXT_PRIMARY);
            let badge=Rect::from_min_size(Pos2::new(x_at(active_tick),bands[band].top()+3.0),vec2((galley.size().x+12.0).min(250.0), (band_h-6.0).max(1.0)));
            if badge.intersects(content) {
                content_painter.rect_filled(badge,3.0,color.linear_multiply(0.6));
                content_painter.rect_stroke(badge,3.0,Stroke::new(1.0_f32,color));
                let clip=content_painter.with_clip_rect(badge.intersect(content));
                clip.galley(badge.left_center()+vec2(5.0,-galley.size().y*0.5),galley,COLOR_TEXT_PRIMARY);
                item_hits.push((badge,item));
            }
        };
        for event in &state.document.events {
            let band=event_band(&event.event_name);
            let color=[Color32::from_rgb(110,135,240),Color32::from_rgb(193,111,226),Color32::from_rgb(80,196,159)][band];
            badge(event.tick,band,&event.event_name,color,DawItem::Event(event.clone()));
        }
        for (index,line) in state.document.lyrics.main.iter().enumerate() {
            badge(state.timing.seconds_to_tick(line.time),2,&line.text,Color32::from_rgb(79,185,155),DawItem::Lyric{index,time:line.time});
        }
        drop(badge);
        if let Some(track)=state.document.active_track() {
            for phrase in &track.star_power_phrases {
                let mut current=phrase.clone();
                if let Some(d)=&drag {
                    if let DawItem::Star{phrase:source,tail}=&d.item {
                        if source.id==phrase.id {if *tail {current.length=(d.tick-source.tick).max(1);} else {current.tick=d.tick;}}
                    }
                }
                let body=Rect::from_min_max(Pos2::new(x_at(current.tick),bands[3].top()+4.0),Pos2::new(x_at(current.tick.saturating_add(current.length)).max(x_at(current.tick)+10.0),bands[3].bottom()-4.0));
                let color=Color32::from_rgb(245,192,65);
                if body.intersects(content) {
                    content_painter.rect_filled(body,3.0,color.linear_multiply(0.35));
                    content_painter.rect_stroke(body,3.0,Stroke::new(1.0_f32,color));
                    item_hits.push((body,DawItem::Star{phrase:phrase.clone(),tail:false}));
                    item_hits.push((Rect::from_min_max(Pos2::new(body.right()-7.0,body.top()),body.max),DawItem::Star{phrase:phrase.clone(),tail:true}));
                }
            }
        }
        let notes=displayed_notes(ui.ctx(),state);
        let mut note_hits=Vec::new();
        let note_width=lane_height.min(42.0)*0.85;
        let note_height=note_width*UNITY_NOTE_ASPECT;
        let color=parse_editor_color(&state.document.elements_color);
        for note in &notes {
            let lane=match note.lane {0..=4=>note.lane,7=>0,_=>continue};
            let center=Pos2::new(x_at(note.tick),notes_top+(lane as f32+0.5)*lane_height);
            let selected=state.selected_notes.contains(&note.id);
            if note.is_hold() {
                let end=Pos2::new(x_at(note.end_tick()),center.y);
                content_painter.line_segment([center,end],Stroke::new(if selected {5.0}else{3.0_f32},color));
                content_painter.line_segment([end-vec2(0.0,7.0),end+vec2(0.0,7.0)],Stroke::new(2.0_f32,color));
                note_hits.push((Rect::from_min_max(center-vec2(0.0,8.0),end+vec2(5.0,8.0)),NoteHit{id:note.id,tail:true}));
            }
            let head=Rect::from_center_size(center,vec2(note_width,note_height.max(12.0)));
            if head.intersects(content) {draw_diamond_note(&content_painter,center,note_width,note_height,selected,response.hover_pos().is_some_and(|p|head.contains(p)),color);}
            note_hits.push((head,NoteHit{id:note.id,tail:false}));
        }
        let play_x=x_at(play_tick);
        content_painter.line_segment([Pos2::new(play_x,rect.top()),Pos2::new(play_x,rect.bottom())],Stroke::new(2.0_f32,COLOR_ACCENT_TEAL));
        // Independent item drag state keeps one command per gesture.
        let item_at = |pos: Pos2| {
            content.contains(pos).then(|| item_hits.iter().rev().find(|(rect, _)| rect.contains(pos)))
                .flatten().map(|(_, item)| item)
        };
        let note_at = |pos: Pos2| {
            note_hits.iter().rev().find(|(rect, _)| rect.contains(pos)).map(|(_, hit)| *hit)
        };
        if response.drag_started_by(PointerButton::Primary) && !blocked && !escape {
            if let Some(pos)=ui.input(|i|i.pointer.press_origin()) {
                if let Some(item) = item_at(pos) {
                    let tick = match item {
                        DawItem::Event(event) => event.tick,
                        DawItem::Lyric { time, .. } => state.timing.seconds_to_tick(*time),
                        DawItem::Star { phrase, tail: true } => phrase.tick.saturating_add(phrase.length),
                        DawItem::Star { phrase, tail: false } => phrase.tick,
                    };
                    drag = Some(DawDrag {
                        document: state.document.id,
                        track: track_id,
                        revision: state.document.revision,
                        item: item.clone(),
                        anchor_tick: tick_at(pos).saturating_sub(tick),
                        tick,
                    });
                }
            }
        }
        if let Some(active)=drag.as_mut() {
            if let Some(pos)=response.interact_pointer_pos() {active.tick=tick_at(pos).saturating_sub(active.anchor_tick).max(0);}
        }
        if released {
            if let Some(active) = drag.take() {
                edit_item(state, active.item, active.track, Some(active.tick));
            }
        } else if response.clicked() && !blocked {
            if let Some(pos)=response.interact_pointer_pos() {
                if pos.y<notes_top && content.contains(pos) {state.audio.seek(state.timing.tick_to_seconds(tick_at(pos)).max(0.0));}
                if let Some(DawItem::Event(event)) = item_at(pos) {
                    state.selected_events.clear();
                    state.selected_events.insert(event.id);
                }
            }
        }
        if let Some(active)=drag {ui.ctx().data_mut(|d|d.insert_temp(drag_id,active));} else {ui.ctx().data_mut(|d|d.remove::<DawDrag>(drag_id));}
        // Ruler scrubbing does not touch note selection.
        if dragging && !blocked && ui.input(|i|i.pointer.press_origin().is_some_and(|p|p.y<rect.top()+ruler_h && p.x>=content.left())) {
            if let Some(pos)=response.interact_pointer_pos() {state.audio.seek(state.timing.tick_to_seconds(tick_at(pos)).max(0.0));}
        }
        if !blocked {
            interact_notes(ui,state,&response,
                note_at,
                |pos, _hold_start|(tick_at(pos),(((pos.y-notes_top)/lane_height).floor() as i32).clamp(0,4) as u32),
                |pos|lanes.contains(pos),
                |note|Pos2::new(x_at(note.tick),notes_top+(editor_core::note_tools::playable_lane(note.lane) as f32+0.5)*lane_height));
        }
        let menu_id = response.id.with("menu_target");
        if response.secondary_clicked() && response.hovered() {
            if let Some(pos) = response.interact_pointer_pos() {
                let in_notes = lanes.contains(pos);
                if in_notes {
                    focus_context_note(state, note_at(pos));
                }
                let menu = DawMenu {
                    document: state.document.id,
                    track: track_id,
                    revision: state.document.revision,
                    tick: tick_at(pos),
                    in_notes,
                    item: item_at(pos).cloned(),
                };
                ui.ctx().data_mut(|data| data.insert_temp(menu_id, menu));
            }
        }
        response.context_menu(|ui| {
            let menu = ui.ctx().data(|data| data.get_temp::<DawMenu>(menu_id));
            let Some(menu) = menu.filter(|menu| menu.document == state.document.id
                && menu.track == track_id && menu.revision == state.document.revision) else {
                ui.close_menu();
                return;
            };
            if menu.in_notes {
                render_canvas_note_actions(ui, state);
                return;
            }
            let tick = menu.tick;
            ui.label(format!("Tick {tick}"));
            if let Some(item) = menu.item {
                let label = match &item {
                    DawItem::Event(_) => "Eliminar evento",
                    DawItem::Lyric { .. } => "Eliminar frase de letra",
                    DawItem::Star { .. } => "Eliminar frase Star Power",
                };
                if ui.button(label).clicked() {
                    edit_item(state, item, menu.track, None);
                    ui.close_menu();
                }
                ui.separator();
            }
            if ui.button("Añadir sección del pincel").clicked() {
                let tools = load_tools(ui.ctx());
                add_stamped_event(state, tick, &format!("section {}", tools.section_name));
                ui.close_menu();
            }
            if ui.button("Añadir efecto del pincel").clicked() {
                let tools = load_tools(ui.ctx());
                add_stamped_event(state, tick, &tools.effect_code);
                ui.close_menu();
            }
            if ui.button("Añadir Star Power (4 pulsos)").clicked() {
                let mut tracks=state.document.tracks.clone();
                if let Some(track)=tracks.get_mut(state.document.active_track_index) {track.star_power_phrases.push(StarPowerPhrase{id:Uuid::new_v4(),tick,length:resolution as i64*4});}
                replace_tracks(state,tracks,"Frase Star Power creada.");ui.close_menu();
            }
            if ui.button("Mover cursor aquí").clicked() {state.audio.seek(state.timing.tick_to_seconds(tick).max(0.0));ui.close_menu();}
        });
        if compact {
            return;
        }
        ui.separator();
        ui.vertical(|ui| {ui.set_width(260.0);egui::ScrollArea::vertical().id_salt("daw_notes_inspector_scroll").max_height(height).auto_shrink([false,false]).show(ui,|ui|render_notes_inspector(ui,state));});
    });
}

fn parse_editor_color(value: &str) -> Color32 {
    let value = value.trim().trim_start_matches('#');
    if value.len() == 6 {
        if let Ok(rgb) = u32::from_str_radix(value, 16) {
            return Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
        }
    }
    Color32::WHITE
}

fn replace_tracks(state: &mut AppState, tracks: Vec<editor_core::document::Track>, message: &str) {
    if state.document.tracks == tracks {
        return;
    }
    state.history.execute(
        Command::SetTracks {
            old_tracks: state.document.tracks.clone(),
            new_tracks: tracks,
            old_active: state.document.active_track_index,
            new_active: state.document.active_track_index,
        },
        &mut state.document,
    );
    state.set_status(message, COLOR_SUCCESS);
}

fn edit_item(state: &mut AppState, item: DawItem, track_id: Uuid, tick: Option<i64>) {
    match item {
        DawItem::Event(event) => {
            if let Some(tick) = tick {
                if tick != event.tick {
                    state.history.execute(
                        Command::ModifyEvent {
                            id: event.id,
                            old_tick: event.tick,
                            old_name: event.event_name.clone(),
                            new_tick: tick,
                            new_name: event.event_name,
                        },
                        &mut state.document,
                    );
                }
            } else {
                state.selected_events.remove(&event.id);
                state.history.execute(
                    Command::DeleteEvents {
                        events: vec![event],
                    },
                    &mut state.document,
                );
            }
        }
        DawItem::Lyric { index, time } => {
            let mut lyrics = state.document.lyrics.clone();
            if index >= lyrics.main.len() {
                return;
            }
            if let Some(tick) = tick {
                let next = state.timing.tick_to_seconds(tick).max(0.0);
                let delta = next - time;
                lyrics.main[index].time = next;
                for word in &mut lyrics.main[index].words {
                    word.time = (word.time + delta).max(0.0);
                }
            } else {
                lyrics.main.remove(index);
            }
            lyrics.main.sort_by(|a, b| a.time.total_cmp(&b.time));
            if lyrics != state.document.lyrics {
                state.history.execute(
                    Command::SetLyrics {
                        old_lyrics: Box::new(state.document.lyrics.clone()),
                        new_lyrics: Box::new(lyrics),
                    },
                    &mut state.document,
                );
            }
        }
        DawItem::Star { phrase, tail } => {
            let mut tracks = state.document.tracks.clone();
            let Some(track) = tracks.iter_mut().find(|t| t.id == track_id) else {
                return;
            };
            if let Some(tick) = tick {
                if let Some(target) = track
                    .star_power_phrases
                    .iter_mut()
                    .find(|p| p.id == phrase.id)
                {
                    if tail {
                        target.length = tick.saturating_sub(target.tick).max(1);
                    } else {
                        target.tick = tick;
                    }
                }
            } else {
                track.star_power_phrases.retain(|p| p.id != phrase.id);
            }
            track.star_power_phrases.sort_by_key(|p| p.tick);
            replace_tracks(state, tracks, "Frase Star Power actualizada.");
        }
    }
}
