use editor_core::document::BpmChange;

#[derive(Debug, Clone)]
pub struct ProcessedBpmChange {
    pub tick: i64,
    pub bpm: f32,
    pub time_in_seconds: f64,
    pub seconds_per_tick: f64,
}

pub struct TimingEngine {
    #[allow(dead_code)]
    resolution: u32,
    offset: f32,
    processed_bpms: Vec<ProcessedBpmChange>,
}

impl TimingEngine {
    pub fn resolution(&self) -> u32 {
        self.resolution
    }
    pub fn new(resolution: u32, offset: f32, bpm_changes: &[BpmChange]) -> Self {
        let safe_res = if resolution > 0 { resolution } else { 192 };
        let safe_offset = if offset.is_finite() { offset } else { 0.0 };
        let mut sorted_bpms: Vec<BpmChange> = bpm_changes
            .iter()
            .filter(|b| b.tick >= 0 && b.bpm.is_finite() && b.bpm > 0.0)
            .cloned()
            .collect();
        sorted_bpms.sort_by_key(|b| b.tick);

        if sorted_bpms.is_empty() || sorted_bpms[0].tick > 0 {
            let first_bpm = sorted_bpms.first().map(|b| b.bpm).unwrap_or(120.0);
            sorted_bpms.insert(
                0,
                BpmChange {
                    tick: 0,
                    bpm: if first_bpm.is_finite() && first_bpm > 0.0 {
                        first_bpm
                    } else {
                        120.0
                    },
                },
            );
        }

        let mut current_seconds = 0.0f64;
        let mut previous_tick = 0i64;
        let first_bpm = sorted_bpms[0].bpm;
        let mut current_seconds_per_tick = 60.0f64 / (first_bpm as f64 * safe_res as f64);

        let mut processed = Vec::with_capacity(sorted_bpms.len());

        for b in &sorted_bpms {
            let bpm = b.bpm;
            let delta_ticks = b.tick as f64 - previous_tick as f64;
            current_seconds += delta_ticks * current_seconds_per_tick;

            current_seconds_per_tick = 60.0f64 / (bpm as f64 * safe_res as f64);

            processed.push(ProcessedBpmChange {
                tick: b.tick,
                bpm,
                time_in_seconds: current_seconds,
                seconds_per_tick: current_seconds_per_tick,
            });

            previous_tick = b.tick;
        }

        Self {
            resolution: safe_res,
            offset: safe_offset,
            processed_bpms: processed,
        }
    }

    fn get_active_bpm_at_tick(&self, tick: i64) -> &ProcessedBpmChange {
        let list = &self.processed_bpms;
        if list.is_empty() {
            panic!("TimingEngine has no BPM changes");
        }

        let mut low = 0;
        let mut high = list.len() as isize - 1;
        let mut result = 0;

        while low <= high {
            let mid = low + (high - low) / 2;
            if list[mid as usize].tick <= tick {
                result = mid as usize;
                low = mid + 1;
            } else {
                high = mid - 1;
            }
        }

        &list[result]
    }

    /// Converts tick to seconds, replicating Unity's `BeatParser.TickToSeconds`
    pub fn tick_to_seconds(&self, tick: i64) -> f32 {
        let active = self.get_active_bpm_at_tick(tick);
        let delta_ticks = tick as f64 - active.tick as f64;
        let time = active.time_in_seconds + (delta_ticks * active.seconds_per_tick);
        (time as f32) + self.offset
    }

    /// Converts seconds to tick
    pub fn seconds_to_tick(&self, seconds: f32) -> i64 {
        let effective_sec = (seconds - self.offset) as f64;
        if self.processed_bpms.is_empty() {
            return 0;
        }

        // Find which BPM segment contains effective_sec
        let mut idx = 0;
        for (i, b) in self.processed_bpms.iter().enumerate() {
            if b.time_in_seconds <= effective_sec {
                idx = i;
            } else {
                break;
            }
        }

        let active = &self.processed_bpms[idx];
        let delta_sec = effective_sec - active.time_in_seconds;
        let delta_ticks = (delta_sec / active.seconds_per_tick).round() as i64;
        active.tick.saturating_add(delta_ticks).max(0)
    }

    pub fn seconds_per_tick_at(&self, tick: i64) -> f64 {
        self.get_active_bpm_at_tick(tick).seconds_per_tick
    }

    pub fn bpm_at_tick(&self, tick: i64) -> f32 {
        self.get_active_bpm_at_tick(tick).bpm
    }

    /// Hold duration in seconds following Unity's initial-tick calculation
    pub fn hold_duration_unity_compat(&self, start_tick: i64, length_ticks: i64) -> f32 {
        (length_ticks as f64 * self.seconds_per_tick_at(start_tick)) as f32
    }

    /// True hold duration taking into account any BPM changes spanned by the hold
    pub fn hold_duration_exact(&self, start_tick: i64, length_ticks: i64) -> f32 {
        let end_tick = start_tick.saturating_add(length_ticks);
        self.tick_to_seconds(end_tick) - self.tick_to_seconds(start_tick)
    }

    /// Detects if a hold note crosses one or more BPM changes
    pub fn hold_crosses_bpm_change(&self, start_tick: i64, length_ticks: i64) -> bool {
        let end_tick = start_tick.saturating_add(length_ticks);
        self.processed_bpms
            .iter()
            .any(|b| b.tick > start_tick && b.tick < end_tick)
    }
}
