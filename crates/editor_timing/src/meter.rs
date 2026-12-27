//! Musical positions across changing time signatures, independent of tempo.
use editor_core::document::TimeSignatureChange;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeterPosition {
    /// Human-facing measure and beat numbers are one-based.
    pub measure: i64,
    pub beat: i64,
    pub tick_in_beat: i64,
    pub ticks_per_beat: i64,
    pub ticks_per_measure: i64,
    pub measure_start: i64,
}

fn normalized(signatures: &[TimeSignatureChange]) -> Vec<TimeSignatureChange> {
    let mut changes = BTreeMap::new();
    changes.insert(
        0,
        TimeSignatureChange {
            tick: 0,
            numerator: 4,
            denominator_power: 2,
        },
    );
    for change in signatures.iter().filter(|change| change.tick >= 0) {
        changes.insert(
            change.tick,
            TimeSignatureChange {
                tick: change.tick,
                numerator: change.numerator.clamp(1, 64),
                denominator_power: change.denominator_power.min(6),
            },
        );
    }
    changes.into_values().collect()
}

fn beat_length(resolution: u32, signature: &TimeSignatureChange) -> i64 {
    let resolution = if resolution == 0 { 192 } else { resolution };
    (i64::from(resolution) * 4 / (1_i64 << signature.denominator_power.min(6))).max(1)
}

pub fn active_signature(
    tick: i64,
    _resolution: u32,
    signatures: &[TimeSignatureChange],
) -> TimeSignatureChange {
    normalized(signatures)
        .into_iter()
        .take_while(|signature| signature.tick <= tick.max(0))
        .last()
        .unwrap()
}

/// Each signature starts a new measure, even when it interrupts a partial one.
pub fn position(tick: i64, resolution: u32, signatures: &[TimeSignatureChange]) -> MeterPosition {
    let tick = tick.max(0);
    let changes = normalized(signatures);
    let mut active = &changes[0];
    let mut first_measure = 1_i64;
    for next in changes
        .iter()
        .skip(1)
        .take_while(|signature| signature.tick <= tick)
    {
        let measure_ticks = beat_length(resolution, active) * i64::from(active.numerator);
        let elapsed = next.tick - active.tick;
        first_measure = first_measure
            .saturating_add(elapsed / measure_ticks + i64::from(elapsed % measure_ticks != 0));
        active = next;
    }
    let ticks_per_beat = beat_length(resolution, active);
    let ticks_per_measure = ticks_per_beat * i64::from(active.numerator);
    let delta = tick - active.tick;
    let completed = delta / ticks_per_measure;
    let within_measure = delta % ticks_per_measure;
    MeterPosition {
        measure: first_measure.saturating_add(completed),
        beat: within_measure / ticks_per_beat + 1,
        tick_in_beat: within_measure % ticks_per_beat,
        ticks_per_beat,
        ticks_per_measure,
        measure_start: active.tick.saturating_add(completed * ticks_per_measure),
    }
}

/// Every beat from the start up to `end_tick`, and whether it opens a measure.
pub fn beats(
    end_tick: i64,
    resolution: u32,
    signatures: &[TimeSignatureChange],
) -> impl Iterator<Item = (i64, bool)> {
    let changes = normalized(signatures);
    let ends: Vec<_> = changes
        .iter()
        .skip(1)
        .map(|next| next.tick)
        .chain([i64::MAX])
        .collect();
    changes
        .into_iter()
        .zip(ends)
        .flat_map(move |(active, next)| {
            let length = beat_length(resolution, &active);
            let beats = i64::from(active.numerator);
            (0..)
                .map(move |index| (active.tick.saturating_add(index * length), index % beats == 0))
                .take_while(move |(tick, _)| *tick < next && *tick <= end_tick)
        })
}

pub fn format_position(tick: i64, resolution: u32, signatures: &[TimeSignatureChange]) -> String {
    let at = position(tick, resolution, signatures);
    format!("{:03}.{}.{:03}", at.measure, at.beat, at.tick_in_beat)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ts(tick: i64, numerator: u32, denominator_power: u32) -> TimeSignatureChange {
        TimeSignatureChange {
            tick,
            numerator,
            denominator_power,
        }
    }
    #[test]
    fn beats_match_positions_and_restart_on_every_signature() {
        let signatures = [
            TimeSignatureChange {
                tick: 0,
                numerator: 3,
                denominator_power: 2,
            },
            TimeSignatureChange {
                tick: 1000,
                numerator: 6,
                denominator_power: 3,
            },
        ];
        let expected: Vec<_> = (0..=2500)
            .filter_map(|tick| {
                let at = position(tick, 192, &signatures);
                (at.tick_in_beat == 0).then_some((tick, at.beat == 1))
            })
            .collect();
        assert_eq!(beats(2500, 192, &signatures).collect::<Vec<_>>(), expected);
    }

    #[test]
    fn changing_meter_counts_beats_and_starts_fresh_measures() {
        let signatures = [ts(0, 4, 2), ts(768, 3, 2), ts(1344, 6, 3)];
        assert_eq!(format_position(0, 192, &signatures), "001.1.000");
        assert_eq!(format_position(767, 192, &signatures), "001.4.191");
        assert_eq!(format_position(768, 192, &signatures), "002.1.000");
        assert_eq!(format_position(1152, 192, &signatures), "002.3.000");
        let at = position(1344 + 480, 192, &signatures);
        assert_eq!(
            (at.measure, at.beat, at.ticks_per_beat, at.ticks_per_measure),
            (3, 6, 96, 576)
        );
        assert_eq!(position(1920, 192, &signatures).measure, 4);
    }
    #[test]
    fn mid_measure_change_closes_partial_measure_and_is_order_independent() {
        let signatures = [ts(1200, 2, 1), ts(288, 3, 2), ts(0, 4, 2)];
        assert_eq!(position(287, 192, &signatures).measure, 1);
        let at = position(288, 192, &signatures);
        assert_eq!((at.measure, at.beat, at.measure_start), (2, 1, 288));
        assert_eq!(position(864, 192, &signatures).measure, 3);
        // 1200 interrupts the second 3/4 measure, closing its partial count.
        let at = position(1200, 192, &signatures);
        assert_eq!(
            (at.measure, at.beat, at.measure_start, at.ticks_per_beat),
            (4, 1, 1200, 384)
        );
    }
    #[test]
    fn missing_initial_signature_duplicates_and_invalid_data_are_safe() {
        let signatures = [ts(768, 3, 2), ts(768, 6, 3), ts(-10, 1, 0)];
        assert_eq!(active_signature(0, 192, &signatures), ts(0, 4, 2));
        assert_eq!(active_signature(768, 192, &signatures), ts(768, 6, 3));
        assert_eq!(position(-300, 192, &signatures).measure_start, 0);
        assert_eq!(position(192, 0, &[]).beat, 2);
        let malformed = [ts(0, 0, 100)];
        assert!(position(i64::MAX, 1, &malformed).ticks_per_measure > 0);
    }
}
