//! Optional per-effect settings. Defaults match the Unity runtime.
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EffectSettings {
    pub version: i32,
    pub use_color: bool,
    pub color: String,
    pub color2_enabled: bool,
    pub color2: String,
    pub noise_mode: String,
    pub noise_blend: String,
    pub noise_density: f32,
    pub noise_scale: f32,
    pub noise_speed: f32,
    pub noise_bands: f32,
    pub vignette_softness: f32,
    pub blur_radius: f32,
    pub pixel_size: f32,
    pub pixel_aspect: f32,
    pub bar_size: f32,
    pub bar_mode: String,
    pub center_x: f32,
    pub center_y: f32,
    pub fisheye_strength: f32,
    pub fisheye_zoom: f32,
    pub fisheye_edges: String,
    pub glitch_speed: f32,
    pub glitch_bands: f32,
    pub glitch_displacement: f32,
    pub glitch_rgb: f32,
    pub glitch_scanlines: f32,
    pub glow_radius: f32,
    pub glow_threshold: f32,
    pub glow_gain: f32,
    pub particle_rate: f32,
    pub particle_size: f32,
    pub particle_speed: f32,
    pub particle_lifetime: f32,
    pub particle_angle: f32,
    pub particle_spread: f32,
    pub particle_turbulence: f32,
    pub particle_audio: f32,
    pub particle_shape: String,
    pub spectrum_bands: i32,
    pub spectrum_gain: f32,
    pub spectrum_height: f32,
    pub spectrum_mirror: bool,
    pub seed: i32,
    pub r#repeat: bool,
    pub wave: String,
    pub bop_interval: i32,
    pub bop_decay: f32,
    pub bop_hud: f32,
}
impl Default for EffectSettings {
    fn default() -> Self {
        Self {
            version: 1,
            use_color: false,
            color: "#FFFFFF".into(),
            color2_enabled: false,
            color2: "#00D2FF".into(),
            noise_mode: "static".into(),
            noise_blend: "mix".into(),
            noise_density: 0.45,
            noise_scale: 1.0,
            noise_speed: 24.0,
            noise_bands: 0.4,
            vignette_softness: 0.5,
            blur_radius: 14.0,
            pixel_size: 48.0,
            pixel_aspect: 1.0,
            bar_size: 0.22,
            bar_mode: "horizontal".into(),
            center_x: 0.5,
            center_y: 0.5,
            fisheye_strength: 1.5,
            fisheye_zoom: 1.0,
            fisheye_edges: "black".into(),
            glitch_speed: 18.0,
            glitch_bands: 32.0,
            glitch_displacement: 0.14,
            glitch_rgb: 0.01,
            glitch_scanlines: 0.15,
            glow_radius: 7.0,
            glow_threshold: 0.6,
            glow_gain: 2.5,
            particle_rate: 1.0,
            particle_size: 1.0,
            particle_speed: 1.0,
            particle_lifetime: 1.0,
            particle_angle: 0.0,
            particle_spread: 1.0,
            particle_turbulence: 1.0,
            particle_audio: 1.0,
            particle_shape: "preset".into(),
            spectrum_bands: 32,
            spectrum_gain: 3.0,
            spectrum_height: 0.18,
            spectrum_mirror: false,
            seed: 7201,
            r#repeat: false,
            wave: "triangle".into(),
            bop_interval: 2,
            bop_decay: 7.0,
            bop_hud: 0.03,
        }
    }
}
impl EffectSettings {
    pub fn valid(&self) -> bool {
        self.version == 1 && crate::keyframes::parse_color(&self.color).is_some() && crate::keyframes::parse_color(&self.color2).is_some()
            && matches!(self.noise_mode.as_str(), "static" | "grain" | "scanlines" | "glitch" | "combined" | "film")
            && matches!(self.noise_blend.as_str(), "mix" | "bands" | "alternate" | "pulse")
            && self.noise_density.is_finite() && (0.05..=1.0).contains(&self.noise_density)
            && self.noise_scale.is_finite() && (0.25..=4.0).contains(&self.noise_scale)
            && self.noise_speed.is_finite() && (0.0..=60.0).contains(&self.noise_speed)
            && self.noise_bands.is_finite() && (0.0..=1.0).contains(&self.noise_bands)
            && self.vignette_softness.is_finite() && (0.1..=1.0).contains(&self.vignette_softness)
            && self.blur_radius.is_finite() && (1.0..=40.0).contains(&self.blur_radius)
            && self.pixel_size.is_finite() && (2.0..=160.0).contains(&self.pixel_size)
            && self.pixel_aspect.is_finite() && (0.2..=5.0).contains(&self.pixel_aspect)
            && self.bar_size.is_finite() && (0.01..=0.45).contains(&self.bar_size)
            && matches!(self.bar_mode.as_str(), "horizontal" | "vertical" | "both")
            && self.center_x.is_finite() && (0.0..=1.0).contains(&self.center_x)
            && self.center_y.is_finite() && (0.0..=1.0).contains(&self.center_y)
            && self.fisheye_strength.is_finite() && (0.1..=4.0).contains(&self.fisheye_strength)
            && self.fisheye_zoom.is_finite() && (0.25..=3.0).contains(&self.fisheye_zoom)
            && matches!(self.fisheye_edges.as_str(), "black" | "clamp")
            && self.glitch_speed.is_finite() && (0.0..=60.0).contains(&self.glitch_speed)
            && self.glitch_bands.is_finite() && (1.0..=128.0).contains(&self.glitch_bands)
            && self.glitch_displacement.is_finite() && (0.0..=0.5).contains(&self.glitch_displacement)
            && self.glitch_rgb.is_finite() && (0.0..=0.1).contains(&self.glitch_rgb)
            && self.glitch_scanlines.is_finite() && (0.0..=1.0).contains(&self.glitch_scanlines)
            && self.glow_radius.is_finite() && (1.0..=30.0).contains(&self.glow_radius)
            && self.glow_threshold.is_finite() && (0.0..=1.0).contains(&self.glow_threshold)
            && self.glow_gain.is_finite() && (0.0..=8.0).contains(&self.glow_gain)
            && self.particle_rate.is_finite() && (0.0..=5.0).contains(&self.particle_rate)
            && self.particle_size.is_finite() && (0.1..=5.0).contains(&self.particle_size)
            && self.particle_speed.is_finite() && (0.0..=5.0).contains(&self.particle_speed)
            && self.particle_lifetime.is_finite() && (0.1..=5.0).contains(&self.particle_lifetime)
            && self.particle_angle.is_finite() && (-180.0..=180.0).contains(&self.particle_angle)
            && self.particle_spread.is_finite() && (0.1..=3.0).contains(&self.particle_spread)
            && self.particle_turbulence.is_finite() && (0.0..=3.0).contains(&self.particle_turbulence)
            && self.particle_audio.is_finite() && (0.0..=2.0).contains(&self.particle_audio)
            && matches!(self.particle_shape.as_str(), "preset" | "diamond" | "star" | "circle" | "spark" | "ring")
            && (8..=64).contains(&self.spectrum_bands)
            && (0.25..=12.0).contains(&self.spectrum_gain)
            && (0.04..=0.4).contains(&self.spectrum_height)
            && (0..=1000000).contains(&self.seed)
            && matches!(self.wave.as_str(), "triangle" | "sine" | "square")
            && (1..=16).contains(&self.bop_interval)
            && self.bop_decay.is_finite() && (1.0..=30.0).contains(&self.bop_decay)
            && self.bop_hud.is_finite() && (0.0..=0.3).contains(&self.bop_hud)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn options_validate_limits_and_legacy_clips_keep_their_schema() {
        use crate::keyframes::{KeyframeClip,Property};
        let mut clip=KeyframeClip::new(Property::Noise);
        assert!(!clip.event_name().contains("settings"));
        assert!(EffectSettings::default().valid());
        clip.settings=Some(EffectSettings::default());
        assert!(KeyframeClip::parse(&clip.event_name()).is_some());
        for invalid in [EffectSettings{noise_density:0.0,..Default::default()},EffectSettings{pixel_size:f32::NAN,..Default::default()},EffectSettings{seed:-1,..Default::default()},EffectSettings{noise_mode:"invalid".into(),..Default::default()}] {
            assert!(!invalid.valid());
            clip.settings=Some(invalid);
            assert!(KeyframeClip::parse(&clip.event_name()).is_none());
        }
    }
}
