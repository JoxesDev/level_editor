use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SnapDivision {
    Whole,        // 1/1 (4 beats)
    Half,         // 1/2 (2 beats)
    Quarter,      // 1/4 (1 beat)
    Eighth,       // 1/8
    Sixteenth,    // 1/16
    ThirtySecond, // 1/32
    SixtyFourth,
    TripletTwentyFourth,
    TripletFortyEighth,
    TripletThird,   // 1/3 (Triplet 4/3)
    TripletSixth,   // 1/6 (Triplet 2/3)
    TripletTwelfth, // 1/12 (Triplet 1/3)
    None,
}

impl SnapDivision {
    pub fn all() -> &'static [SnapDivision] {
        &[
            SnapDivision::Whole,
            SnapDivision::Half,
            SnapDivision::Quarter,
            SnapDivision::Eighth,
            SnapDivision::Sixteenth,
            SnapDivision::ThirtySecond,
            SnapDivision::SixtyFourth,
            SnapDivision::TripletTwentyFourth,
            SnapDivision::TripletFortyEighth,
            SnapDivision::TripletThird,
            SnapDivision::TripletSixth,
            SnapDivision::TripletTwelfth,
            SnapDivision::None,
        ]
    }

    pub fn label(&self) -> &'static str {
        match self {
            SnapDivision::Whole => "1/1 (Redonda)",
            SnapDivision::Half => "1/2 (Blanca)",
            SnapDivision::Quarter => "1/4 (Negra)",
            SnapDivision::Eighth => "1/8 (Corchea)",
            SnapDivision::Sixteenth => "1/16 (Semicorchea)",
            SnapDivision::ThirtySecond => "1/32 (Fusa)",
            SnapDivision::SixtyFourth => "1/64 (Semifusa)",
            SnapDivision::TripletTwentyFourth => "1/24 (Tresillo)",
            SnapDivision::TripletFortyEighth => "1/48 (Tresillo)",
            SnapDivision::TripletThird => "1/3 (Tresillo 1/3)",
            SnapDivision::TripletSixth => "1/6 (Tresillo 1/6)",
            SnapDivision::TripletTwelfth => "1/12 (Tresillo 1/12)",
            SnapDivision::None => "Libre (sin ajuste)",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            SnapDivision::Whole => "Redonda: un ajuste cada cuatro pulsos (negras).",
            SnapDivision::Half => "Blanca: un ajuste cada dos pulsos (negras).",
            SnapDivision::Quarter => "Negra: un ajuste por pulso.",
            SnapDivision::Eighth => "Corchea: dos ajustes por pulso, separados por medio pulso.",
            SnapDivision::Sixteenth => {
                "Semicorchea: cuatro ajustes por pulso, separados por un cuarto de pulso."
            }
            SnapDivision::ThirtySecond => {
                "Fusa: ocho ajustes por pulso, separados por un octavo de pulso."
            }
            SnapDivision::SixtyFourth => "Semifusa: dieciséis ajustes por pulso.",
            SnapDivision::TripletTwentyFourth => {
                "Tresillo de semicorcheas: seis ajustes por pulso."
            }
            SnapDivision::TripletFortyEighth => "Tresillo de fusas: doce ajustes por pulso.",
            SnapDivision::TripletThird => {
                "Tresillo: tres ajustes en cuatro pulsos; cada paso dura 4/3 de pulso."
            }
            SnapDivision::TripletSixth => {
                "Tresillo: tres ajustes en dos pulsos; cada paso dura 2/3 de pulso."
            }
            SnapDivision::TripletTwelfth => {
                "Tresillo: tres ajustes por pulso; cada paso dura 1/3 de pulso."
            }
            SnapDivision::None => "Sin ajuste a la cuadrícula: coloca las notas libremente.",
        }
    }

    pub fn ticks_per_step(&self, resolution: u32) -> i64 {
        let res = resolution.max(1) as i64;
        match self {
            SnapDivision::Whole => res * 4,
            SnapDivision::Half => res * 2,
            SnapDivision::Quarter => res,
            SnapDivision::Eighth => (res / 2).max(1),
            SnapDivision::Sixteenth => (res / 4).max(1),
            SnapDivision::ThirtySecond => (res / 8).max(1),
            SnapDivision::SixtyFourth => (res / 16).max(1),
            SnapDivision::TripletTwentyFourth => (res / 6).max(1),
            SnapDivision::TripletFortyEighth => (res / 12).max(1),
            SnapDivision::TripletThird => ((res * 4) / 3).max(1),
            SnapDivision::TripletSixth => ((res * 2) / 3).max(1),
            SnapDivision::TripletTwelfth => (res / 3).max(1),
            SnapDivision::None => 1,
        }
    }

    pub fn snap(&self, tick: i64, resolution: u32) -> i64 {
        if *self == SnapDivision::None {
            return tick.max(0);
        }
        let step = self.ticks_per_step(resolution);
        let rem = tick % step;
        if rem * 2 >= step {
            let lower = tick - rem;
            lower.checked_add(step).unwrap_or(lower)
        } else {
            (tick - rem).max(0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SnapDivision;

    #[test]
    fn note_divisions_snap_to_expected_tick_grid() {
        let cases = [
            (SnapDivision::Quarter, 192),
            (SnapDivision::Eighth, 96),
            (SnapDivision::Sixteenth, 48),
            (SnapDivision::TripletThird, 256),
            (SnapDivision::TripletSixth, 128),
            (SnapDivision::TripletTwelfth, 64),
        ];

        for (division, step) in cases {
            assert_eq!(division.ticks_per_step(192), step);
            assert_eq!(division.snap(step, 192), step);
            assert_eq!(division.snap(step + step / 2 - 1, 192), step);
            assert_eq!(division.snap(step + step / 2, 192), step * 2);
        }
    }

    #[test]
    fn free_placement_preserves_tick_without_grid_rounding() {
        assert_eq!(SnapDivision::None.snap(137, 192), 137);
        assert_eq!(SnapDivision::None.snap(0, 192), 0);
        assert_eq!(SnapDivision::None.snap(-1, 192), 0);
    }

    #[test]
    fn rounding_handles_odd_and_single_tick_steps() {
        assert_eq!(SnapDivision::Quarter.snap(7, 5), 5);
        assert_eq!(SnapDivision::Quarter.snap(8, 5), 10);
        assert_eq!(SnapDivision::Quarter.snap(7, 1), 7);
        assert_eq!(SnapDivision::Sixteenth.snap(7, 1), 7);
        assert_eq!(
            SnapDivision::Quarter.snap(i64::MAX, 192),
            i64::MAX / 192 * 192
        );
    }
}
