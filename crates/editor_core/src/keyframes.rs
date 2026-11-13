//! Versioned keyframe clips travel as chart events, including through .beat/.chart.
use serde::{Deserialize, Serialize};

pub const PREFIX: &str = "fx.keyframes=";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Easing {
    Linear,
    Smooth,
    Step,
}
impl Easing {
    pub const ALL: [Self; 3] = [Self::Linear, Self::Smooth, Self::Step];
    pub fn label(self) -> &'static str {
        match self {
            Self::Linear => "Lineal",
            Self::Smooth => "Suave",
            Self::Step => "Por pasos",
        }
    }
    pub fn factor(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::Smooth => t * t * (3.0 - 2.0 * t),
            Self::Step => {
                if t < 1.0 {
                    0.0
                } else {
                    1.0
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Property {
    #[serde(rename = "bg.color")]
    BackgroundColor,
    #[serde(rename = "el.color")]
    ElementsColor,
    #[serde(rename = "camera.zoom")]
    CameraZoom,
    #[serde(rename = "camera.rotation")]
    CameraRotation,
    #[serde(rename = "bg.vignette.opacity")]
    Vignette,
    #[serde(rename = "bg.noise.opacity")]
    Noise,
    #[serde(rename = "el.opacity")]
    ElementsOpacity,
    #[serde(rename = "camera.shake")]
    CameraShake,
    #[serde(rename = "el.distortion")]
    ElementsDistortion,
    #[serde(rename = "bg.distortion")]
    BackgroundDistortion,
    #[serde(rename = "screen.blackout")]
    Blackout,
    #[serde(rename = "screen.blur")]
    Blur,
    #[serde(rename = "screen.pixelate")]
    Pixelate,
    #[serde(rename = "screen.letterbox")]
    Letterbox,
    #[serde(rename = "screen.fisheye")]
    Fisheye,
    #[serde(rename = "screen.glitch")]
    Glitch,
    #[serde(rename = "screen.glow")]
    Glow,
    #[serde(rename = "bg.particles.style")]
    ParticlesStyle,
    #[serde(rename = "bg.particles.opacity")]
    ParticlesOpacity,
    #[serde(rename = "camera.bop")]
    CameraBop,
    #[serde(rename = "el.pulse")]
    ElementsPulse,
    #[serde(rename = "el.spin")]
    ElementsSpin,
    #[serde(rename = "el.flash")]
    ElementsFlash,
    #[serde(rename = "el.shake")]
    ElementsShake,
    #[serde(rename = "bg.rain")]
    Rain,
    #[serde(rename = "bg.particles.burst")]
    ParticlesBurst,
    #[serde(rename = "bg.particles.emission")]
    ParticlesEmission,
    #[serde(rename = "bg.spectrum")]
    AudioSpectrum,
}
impl Property {
    pub const ALL: [Self; 28] = [
        Self::BackgroundColor,
        Self::ElementsColor,
        Self::CameraZoom,
        Self::CameraRotation,
        Self::Vignette,
        Self::Noise,
        Self::ElementsOpacity,
        Self::CameraShake,
        Self::ElementsDistortion,
        Self::BackgroundDistortion,
        Self::Blackout,
        Self::Blur, Self::Pixelate, Self::Letterbox, Self::Fisheye, Self::Glitch, Self::Glow,
        Self::ParticlesStyle, Self::ParticlesOpacity,
        Self::CameraBop, Self::ElementsPulse, Self::ElementsSpin, Self::ElementsFlash,
        Self::ElementsShake, Self::Rain, Self::ParticlesBurst, Self::ParticlesEmission, Self::AudioSpectrum,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::BackgroundColor => "Color del fondo",
            Self::ElementsColor => "Color de elementos",
            Self::CameraZoom => "Zoom de cámara",
            Self::CameraRotation => "Rotación de cámara",
            Self::Vignette => "Opacidad de viñeta",
            Self::Noise => "Opacidad de ruido",
            Self::ElementsOpacity => "Opacidad de elementos",
            Self::CameraShake => "Shake continuo",
            Self::ElementsDistortion => "Distorsión de elementos",
            Self::BackgroundDistortion => "Distorsión del fondo",
            Self::Blackout => "Blackout",
            Self::Blur => "Desenfoque",
            Self::Pixelate => "Desenfoque por píxel",
            Self::Letterbox => "Barras cinematográficas",
            Self::Fisheye => "Ojo de pez",
            Self::Glitch => "Glitch",
            Self::Glow => "Glow",
            Self::ParticlesStyle => "Tipo de partículas",
            Self::ParticlesOpacity => "Opacidad de partículas",
            Self::CameraBop => "Rebote de cámara",
            Self::ElementsPulse => "Pulso de elementos",
            Self::ElementsSpin => "Giro de elementos",
            Self::ElementsFlash => "Flash de elementos",
            Self::ElementsShake => "Temblor de elementos",
            Self::Rain => "Lluvia",
            Self::ParticlesBurst => "Ráfaga de partículas",
            Self::ParticlesEmission => "Emisión de partículas",
            Self::AudioSpectrum => "Espectro de audio",
        }
    }
    pub fn is_color(self) -> bool {
        matches!(self, Self::BackgroundColor | Self::ElementsColor)
    }
    pub fn selects_elements(self) -> bool {
        matches!(self, Self::ElementsOpacity | Self::ElementsDistortion | Self::ElementsPulse | Self::ElementsSpin | Self::ElementsFlash | Self::ElementsShake)
    }
    pub fn has_frequency(self) -> bool {
        matches!(
            self,
            Self::CameraShake | Self::ElementsDistortion | Self::BackgroundDistortion
        )
    }
    pub fn range(self) -> std::ops::RangeInclusive<f32> {
        match self {
            Self::CameraZoom => 0.25..=4.0,
            Self::CameraRotation => -180.0..=180.0,
            Self::ParticlesStyle => 0.0..=4.0,
            Self::CameraBop => 0.0..=4.0,
            Self::ElementsSpin => -360.0..=360.0,
            Self::Rain => 0.0..=200.0,
            Self::ParticlesBurst => 1.0..=500.0,
            Self::ParticlesEmission => 0.0..=5.0,
            _ => 0.0..=1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ElementTarget {
    Notes,
    Receptors,
    Highway,
    LaneKeys,
    Score,
    Combo,
    Judgement,
    Lyrics,
}
impl ElementTarget {
    pub const ALL: [Self; 8] = [
        Self::Notes,
        Self::Receptors,
        Self::Highway,
        Self::LaneKeys,
        Self::Score,
        Self::Combo,
        Self::Judgement,
        Self::Lyrics,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Notes => "Notas",
            Self::Receptors => "Receptores",
            Self::Highway => "Carriles",
            Self::LaneKeys => "Letras de teclas",
            Self::Score => "Puntuación",
            Self::Combo => "Combo",
            Self::Judgement => "Juicio",
            Self::Lyrics => "Letras de la canción",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ShakeAxis {
    #[default]
    Xy,
    X,
    Y,
    Rotation,
    All,
}
impl ShakeAxis {
    pub const ALL: [Self; 5] = [Self::Xy, Self::X, Self::Y, Self::Rotation, Self::All];
    pub fn label(self) -> &'static str {
        match self {
            Self::Xy => "X + Y",
            Self::X => "Horizontal",
            Self::Y => "Vertical",
            Self::Rotation => "Rotación",
            Self::All => "X + Y + rotación",
        }
    }
}
fn default_all_elements() -> bool {
    true
}
fn default_frequency() -> f32 {
    18.0
}
fn default_speed() -> f32 {
    2.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    pub time: f32,
    pub value: f32,
    pub color: String,
    /// Interpolation from this key to the next.
    pub easing: Easing,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyframeClip {
    pub version: u32,
    pub target: Property,
    pub duration: f32,
    pub hold: bool,
    pub keys: Vec<Keyframe>,
    #[serde(default = "default_all_elements")]
    pub all_elements: bool,
    #[serde(default)]
    pub elements: Vec<ElementTarget>,
    #[serde(default = "default_frequency")]
    pub frequency: f32,
    #[serde(default = "default_speed")]
    pub speed: f32,
    #[serde(default)]
    pub axis: ShakeAxis,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<crate::effect_settings::EffectSettings>,
}
impl KeyframeClip {
    pub fn new(target: Property) -> Self {
        let value = if matches!(target, Property::CameraZoom | Property::ElementsOpacity) {
            1.0
        } else {
            0.0
        };
        let mut clip = Self {
            version: 1,
            target,
            duration: 4.0,
            hold: false,
            all_elements: true,
            elements: Vec::new(),
            frequency: default_frequency(),
            speed: default_speed(),
            axis: ShakeAxis::Xy,
            settings: None,
            keys: vec![
                Keyframe {
                    time: 0.0,
                    value,
                    color: "#00D2FF".into(),
                    easing: Easing::Smooth,
                },
                Keyframe {
                    time: 4.0,
                    value: if target == Property::ParticlesStyle { 2.0 } else if target == Property::CameraZoom {
                        1.25
                    } else if target == Property::CameraRotation {
                        15.0
                    } else {
                        0.6
                    },
                    color: "#FF4D9D".into(),
                    easing: Easing::Linear,
                },
            ],
        };
        if target == Property::ParticlesBurst {
            clip.duration = 2.0;
            clip.keys.truncate(1);
            clip.keys[0].value = 65.0;
        }
        clip
    }
    pub fn parse(name: &str) -> Option<Self> {
        let clip: Self = serde_json::from_str(name.strip_prefix(PREFIX)?).ok()?;
        if clip.version != 1
            || clip.settings.as_ref().is_some_and(|s| !s.valid())
            || (clip.target == Property::ParticlesBurst && (clip.keys.len() != 1 || clip.keys[0].time != 0.0 || clip.keys[0].value.fract()!=0.0 || clip.hold))
            || !clip.frequency.is_finite()
            || !(0.1..=60.0).contains(&clip.frequency)
            || !clip.speed.is_finite()
            || !(0.0..=10.0).contains(&clip.speed)
            || !clip.duration.is_finite()
            || !(0.01..=86400.0).contains(&clip.duration)
            || clip.keys.is_empty()
            || clip.keys.len() > 1024
        {
            return None;
        }
        if clip.keys.iter().any(|k| {
            !k.time.is_finite()
                || !k.value.is_finite()
                || k.time < 0.0
                || k.time > clip.duration
                || !clip.target.range().contains(&k.value)
                || (clip.target == Property::ParticlesStyle && k.value.fract() != 0.0)
                || parse_color(&k.color).is_none()
        }) {
            return None;
        }
        if clip.keys.windows(2).any(|w| w[0].time >= w[1].time) {
            return None;
        }
        Some(clip)
    }
    pub fn affects(&self, element: ElementTarget) -> bool {
        self.all_elements || self.elements.contains(&element)
    }
    pub fn has_selected_targets(&self) -> bool {
        !self.target.selects_elements() || self.all_elements || !self.elements.is_empty()
    }
    pub fn event_name(&self) -> String {
        format!(
            "{PREFIX}{}",
            serde_json::to_string(self).expect("finite keyframes")
        )
    }
    pub fn resize(&mut self, duration: f32) {
        let duration = duration.clamp(0.01, 86400.0);
        for key in &mut self.keys {
            key.time = (key.time / self.duration * duration).clamp(0.0, duration);
        }
        self.duration = duration;
    }
    pub fn sample(&self, time: f32) -> Keyframe {
        let next = self.keys.partition_point(|key| key.time <= time);
        if next == 0 {
            return self.keys[0].clone();
        }
        if next == self.keys.len() {
            return self.keys[next - 1].clone();
        }
        let a = &self.keys[next - 1];
        let b = &self.keys[next];
        let t = if self.target == Property::ParticlesStyle { 0.0 } else {
            a.easing.factor((time - a.time) / (b.time - a.time))
        };
        let ca = parse_color(&a.color).unwrap();
        let cb = parse_color(&b.color).unwrap();
        let c: Vec<u8> = ca
            .iter()
            .zip(cb)
            .map(|(a, b)| (*a as f32 + (b as f32 - *a as f32) * t).round() as u8)
            .collect();
        Keyframe {
            time,
            value: a.value + (b.value - a.value) * t,
            color: format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]),
            easing: a.easing,
        }
    }
    pub fn insert(&mut self, time: f32) -> usize {
        let time = time.clamp(0.0, self.duration);
        if let Some(index) = self.keys.iter().position(|k| (k.time - time).abs() < 0.001) {
            return index;
        }
        let key = self.sample(time);
        let index = self.keys.partition_point(|k| k.time < time);
        self.keys.insert(index, key);
        index
    }
}
pub fn parse_color(s: &str) -> Option<[u8; 3]> {
    let s = s.strip_prefix('#')?;
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    Some([
        u8::from_str_radix(&s[0..2], 16).ok()?,
        u8::from_str_radix(&s[2..4], 16).ok()?,
        u8::from_str_radix(&s[4..6], 16).ok()?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn particle_styles_are_discrete_and_opacity_remains_smooth() {
        let mut style = KeyframeClip::new(Property::ParticlesStyle);
        style.keys[0].value = 1.0;
        style.keys[1].value = 4.0;
        assert_eq!(style.sample(3.99).value, 1.0);
        assert_eq!(style.sample(4.0).value, 4.0);
        style.keys[0].value = 1.2;
        assert!(KeyframeClip::parse(&style.event_name()).is_none());
        let mut opacity = KeyframeClip::new(Property::ParticlesOpacity);
        opacity.keys[0].value = 0.0;
        opacity.keys[1].value = 1.0;
        assert_eq!(opacity.sample(2.0).value, 0.5);
    }
    #[test]
    fn extended_effects_preserve_selection_parameters_and_legacy_defaults() {
        for target in Property::ALL {
            let mut clip = KeyframeClip::new(target);
            clip.all_elements = false;
            clip.elements = vec![ElementTarget::Notes, ElementTarget::Lyrics];
            clip.frequency = 12.0;
            clip.speed = 3.0;
            clip.axis = ShakeAxis::All;
            let decoded = KeyframeClip::parse(&clip.event_name()).unwrap();
            assert_eq!(decoded, clip);
            assert!(decoded.affects(ElementTarget::Notes));
            assert!(!decoded.affects(ElementTarget::Receptors));
        }
        let mut json = serde_json::to_value(KeyframeClip::new(Property::CameraZoom)).unwrap();
        for field in ["all_elements", "elements", "frequency", "speed", "axis"] {
            json.as_object_mut().unwrap().remove(field);
        }
        let legacy = KeyframeClip::parse(&format!("{PREFIX}{json}")).unwrap();
        assert!(legacy.all_elements);
        assert_eq!(legacy.frequency, 18.0);
        assert_eq!(legacy.axis, ShakeAxis::Xy);
        let mut invalid = legacy;
        invalid.frequency = f32::INFINITY;
        assert!(KeyframeClip::parse(&format!(
            "{PREFIX}{}",
            serde_json::to_string(&invalid).unwrap()
        ))
        .is_none());
    }
    #[test]
    fn interpolation_endpoints_steps_colors_and_resize() {
        let mut clip = KeyframeClip::new(Property::CameraZoom);
        clip.keys[0].easing = Easing::Linear;
        assert_eq!(clip.sample(2.0).value, 1.125);
        clip.keys[0].easing = Easing::Step;
        assert_eq!(clip.sample(3.999).value, 1.0);
        assert_eq!(clip.sample(4.0).value, 1.25);
        clip.resize(8.0);
        assert_eq!(clip.keys[1].time, 8.0);
        assert_eq!(KeyframeClip::parse(&clip.event_name()), Some(clip));
        let mut color = KeyframeClip::new(Property::BackgroundColor);
        color.keys[0].color = "#000000".into();
        color.keys[1].color = "#FFFFFF".into();
        assert_eq!(color.sample(2.0).color, "#808080");
    }
    #[test]
    fn insertion_preserves_curve_and_rejects_duplicate_times_and_bad_versions() {
        let mut clip = KeyframeClip::new(Property::Vignette);
        let value = clip.sample(2.0).value;
        assert_eq!(clip.insert(2.0), 1);
        assert_eq!(clip.keys[1].value, value);
        assert_eq!(clip.insert(2.0), 1);
        assert_eq!(clip.keys.len(), 3);
        clip.keys[1].time = 0.0;
        assert!(KeyframeClip::parse(&clip.event_name()).is_none());
        clip.keys.remove(1);
        clip.version = 2;
        assert!(KeyframeClip::parse(&clip.event_name()).is_none());
    }
}
