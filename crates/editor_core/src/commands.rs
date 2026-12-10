use crate::document::*;
use uuid::Uuid;
use crate::ui_layout::UiLayout;

#[derive(Debug, Clone)]
pub enum Command {
    ReplaceNotes {
        track_index: usize,
        old_notes: Vec<Note>,
        new_notes: Vec<Note>,
    },
    SetTracks {
        old_tracks: Vec<Track>,
        new_tracks: Vec<Track>,
        old_active: usize,
        new_active: usize,
    },
    SetTimeSignatures {
        old: Vec<TimeSignatureChange>,
        new: Vec<TimeSignatureChange>,
    },
    ReplaceDocument {
        old: Box<ProjectDocument>,
        new: Box<ProjectDocument>,
    },
    AddNotes {
        track_index: usize,
        notes: Vec<Note>,
    },
    DeleteNotes {
        track_index: usize,
        notes: Vec<Note>,
    },
    MoveNotes {
        track_index: usize,
        movements: Vec<(Uuid, i64, u32, i64, u32)>, // (id, old_tick, old_lane, new_tick, new_lane)
    },
    ResizeHold {
        track_index: usize,
        note_id: Uuid,
        old_length: i64,
        new_length: i64,
    },
    AddEvents {
        events: Vec<ChartEvent>,
    },
    DeleteEvents {
        events: Vec<ChartEvent>,
    },
    ModifyEvent {
        id: Uuid,
        old_tick: i64,
        old_name: String,
        new_tick: i64,
        new_name: String,
    },
    SetBpmChanges {
        old_bpms: Vec<BpmChange>,
        new_bpms: Vec<BpmChange>,
    },
    SetLyrics {
        old_lyrics: Box<LyricsDocument>,
        new_lyrics: Box<LyricsDocument>,
    },
    SetBackgroundFile {
        old: String,
        new: String,
    },
    SetFontFile {
        old: String,
        new: String,
    },
    SetUiLayout {
        old: Option<UiLayout>,
        new: Option<UiLayout>,
    },
    Batch(Vec<Command>),
}

impl Command {
    pub fn apply(&self, doc: &mut ProjectDocument) {
        match self {
            Command::ReplaceNotes {
                track_index,
                new_notes,
                ..
            } => {
                if let Some(track) = doc.tracks.get_mut(*track_index) {
                    track.notes = new_notes.clone();
                    track.notes.sort_by_key(|note| (note.tick, note.lane));
                }
            }
            Command::SetTracks {
                new_tracks,
                new_active,
                ..
            } => {
                doc.tracks = new_tracks.clone();
                doc.active_track_index = (*new_active).min(doc.tracks.len().saturating_sub(1));
            }
            Command::SetTimeSignatures { new, .. } => {
                doc.time_signatures = new.clone();
                doc.time_signatures.sort_by_key(|change| change.tick);
            }
            Command::ReplaceDocument { new, .. } => {
                let revision = doc.revision;
                *doc = (**new).clone();
                doc.revision = revision;
            }
            Command::AddNotes { track_index, notes } => {
                if let Some(track) = doc.tracks.get_mut(*track_index) {
                    track.notes.extend(notes.iter().cloned());
                    track.notes.sort_by_key(|n| (n.tick, n.lane));
                }
            }
            Command::DeleteNotes { track_index, notes } => {
                if let Some(track) = doc.tracks.get_mut(*track_index) {
                    let ids_to_remove: std::collections::HashSet<Uuid> =
                        notes.iter().map(|n| n.id).collect();
                    track.notes.retain(|n| !ids_to_remove.contains(&n.id));
                }
            }
            Command::MoveNotes {
                track_index,
                movements,
            } => {
                if let Some(track) = doc.tracks.get_mut(*track_index) {
                    for (id, _, _, new_tick, new_lane) in movements {
                        if let Some(note) = track.notes.iter_mut().find(|n| n.id == *id) {
                            note.tick = *new_tick;
                            note.lane = *new_lane;
                        }
                    }
                    track.notes.sort_by_key(|n| (n.tick, n.lane));
                }
            }
            Command::ResizeHold {
                track_index,
                note_id,
                new_length,
                ..
            } => {
                if let Some(track) = doc.tracks.get_mut(*track_index) {
                    if let Some(note) = track.notes.iter_mut().find(|n| n.id == *note_id) {
                        note.length = *new_length;
                    }
                }
            }
            Command::AddEvents { events } => {
                doc.events.extend(events.iter().cloned());
                doc.events.sort_by_key(|e| e.tick);
            }
            Command::DeleteEvents { events } => {
                let ids_to_remove: std::collections::HashSet<Uuid> =
                    events.iter().map(|e| e.id).collect();
                doc.events.retain(|e| !ids_to_remove.contains(&e.id));
            }
            Command::ModifyEvent {
                id,
                new_tick,
                new_name,
                ..
            } => {
                if let Some(ev) = doc.events.iter_mut().find(|e| e.id == *id) {
                    ev.tick = *new_tick;
                    ev.event_name = new_name.clone();
                }
                doc.events.sort_by_key(|e| e.tick);
            }
            Command::SetBpmChanges { new_bpms, .. } => {
                doc.bpm_changes = new_bpms.clone();
                doc.bpm_changes.sort_by_key(|b| b.tick);
            }
            Command::SetLyrics { new_lyrics, .. } => {
                doc.lyrics = (**new_lyrics).clone();
            }
            Command::SetBackgroundFile { new, .. } => doc.background_file = new.clone(),
            Command::SetFontFile { new, .. } => doc.font_file = new.clone(),
            Command::SetUiLayout { new, .. } => doc.ui_layout = new.clone(),
            Command::Batch(cmds) => {
                for c in cmds {
                    c.apply(doc);
                }
            }
        }
        doc.increment_revision();
    }

    pub fn undo(&self, doc: &mut ProjectDocument) {
        match self {
            Command::ReplaceNotes {
                track_index,
                old_notes,
                ..
            } => {
                if let Some(track) = doc.tracks.get_mut(*track_index) {
                    track.notes = old_notes.clone();
                }
            }
            Command::SetTracks {
                old_tracks,
                old_active,
                ..
            } => {
                doc.tracks = old_tracks.clone();
                doc.active_track_index = (*old_active).min(doc.tracks.len().saturating_sub(1));
            }
            Command::SetTimeSignatures { old, .. } => doc.time_signatures = old.clone(),
            Command::ReplaceDocument { old, .. } => {
                let revision = doc.revision;
                *doc = (**old).clone();
                doc.revision = revision;
            }
            Command::AddNotes { track_index, notes } => {
                if let Some(track) = doc.tracks.get_mut(*track_index) {
                    let ids_to_remove: std::collections::HashSet<Uuid> =
                        notes.iter().map(|n| n.id).collect();
                    track.notes.retain(|n| !ids_to_remove.contains(&n.id));
                }
            }
            Command::DeleteNotes { track_index, notes } => {
                if let Some(track) = doc.tracks.get_mut(*track_index) {
                    track.notes.extend(notes.iter().cloned());
                    track.notes.sort_by_key(|n| (n.tick, n.lane));
                }
            }
            Command::MoveNotes {
                track_index,
                movements,
            } => {
                if let Some(track) = doc.tracks.get_mut(*track_index) {
                    for (id, old_tick, old_lane, _, _) in movements {
                        if let Some(note) = track.notes.iter_mut().find(|n| n.id == *id) {
                            note.tick = *old_tick;
                            note.lane = *old_lane;
                        }
                    }
                    track.notes.sort_by_key(|n| (n.tick, n.lane));
                }
            }
            Command::ResizeHold {
                track_index,
                note_id,
                old_length,
                ..
            } => {
                if let Some(track) = doc.tracks.get_mut(*track_index) {
                    if let Some(note) = track.notes.iter_mut().find(|n| n.id == *note_id) {
                        note.length = *old_length;
                    }
                }
            }
            Command::AddEvents { events } => {
                let ids_to_remove: std::collections::HashSet<Uuid> =
                    events.iter().map(|e| e.id).collect();
                doc.events.retain(|e| !ids_to_remove.contains(&e.id));
            }
            Command::DeleteEvents { events } => {
                doc.events.extend(events.iter().cloned());
                doc.events.sort_by_key(|e| e.tick);
            }
            Command::ModifyEvent {
                id,
                old_tick,
                old_name,
                ..
            } => {
                if let Some(ev) = doc.events.iter_mut().find(|e| e.id == *id) {
                    ev.tick = *old_tick;
                    ev.event_name = old_name.clone();
                }
                doc.events.sort_by_key(|e| e.tick);
            }
            Command::SetBpmChanges { old_bpms, .. } => {
                doc.bpm_changes = old_bpms.clone();
                doc.bpm_changes.sort_by_key(|b| b.tick);
            }
            Command::SetLyrics { old_lyrics, .. } => {
                doc.lyrics = (**old_lyrics).clone();
            }
            Command::SetBackgroundFile { old, .. } => doc.background_file = old.clone(),
            Command::SetFontFile { old, .. } => doc.font_file = old.clone(),
            Command::SetUiLayout { old, .. } => doc.ui_layout = old.clone(),
            Command::Batch(cmds) => {
                for c in cmds.iter().rev() {
                    c.undo(doc);
                }
            }
        }
        doc.increment_revision();
    }
}

pub struct HistoryManager {
    undo_stack: Vec<Command>,
    redo_stack: Vec<Command>,
    transaction_batch: Option<Vec<Command>>,
}

impl HistoryManager {
    pub fn new() -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            transaction_batch: None,
        }
    }

    pub fn execute(&mut self, cmd: Command, doc: &mut ProjectDocument) {
        cmd.apply(doc);
        if let Some(ref mut batch) = self.transaction_batch {
            batch.push(cmd);
        } else {
            self.undo_stack.push(cmd);
            self.redo_stack.clear();
        }
    }

    pub fn begin_transaction(&mut self) {
        if self.transaction_batch.is_none() {
            self.transaction_batch = Some(Vec::new());
        }
    }

    pub fn commit_transaction(&mut self) {
        if let Some(batch) = self.transaction_batch.take() {
            if !batch.is_empty() {
                self.undo_stack.push(Command::Batch(batch));
                self.redo_stack.clear();
            }
        }
    }

    pub fn cancel_transaction(&mut self, doc: &mut ProjectDocument) {
        if let Some(batch) = self.transaction_batch.take() {
            for cmd in batch.into_iter().rev() {
                cmd.undo(doc);
            }
        }
    }

    pub fn undo(&mut self, doc: &mut ProjectDocument) -> bool {
        if let Some(cmd) = self.undo_stack.pop() {
            cmd.undo(doc);
            self.redo_stack.push(cmd);
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self, doc: &mut ProjectDocument) -> bool {
        if let Some(cmd) = self.redo_stack.pop() {
            cmd.apply(doc);
            self.undo_stack.push(cmd);
            true
        } else {
            false
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.transaction_batch = None;
    }
}

impl Default for HistoryManager {
    fn default() -> Self {
        Self::new()
    }
}
