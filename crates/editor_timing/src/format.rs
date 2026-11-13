/// Formats seconds into MM:SS.mmm
pub fn format_time_minutes_seconds_ms(seconds: f32) -> String {
    let clamped = seconds.max(0.0);
    let total_ms = (clamped * 1000.0).round() as u64;
    let mins = total_ms / 60000;
    let secs = (total_ms % 60000) / 1000;
    let ms = total_ms % 1000;
    format!("{mins:02}:{secs:02}.{ms:03}")
}

/// Formats ticks into Measure.Beat.Tick (e.g. 004.2.096)
pub fn format_measure_beat_tick(tick: i64, resolution: u32) -> String {
    let res = resolution as i64;
    let ticks_per_measure = res * 4;
    let measure = (tick / ticks_per_measure) + 1;
    let rem_measure = tick % ticks_per_measure;
    let beat = (rem_measure / res) + 1;
    let tick_in_beat = rem_measure % res;
    format!("{measure:03}.{beat}.{tick_in_beat:03}")
}
