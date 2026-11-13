use serde::{Deserialize, Serialize};

/// High-level categorized representation of chart events
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EffectCategory {
    Background(BgEffect),
    Element(ElEffect),
    Section(String),
    Legacy(LegacyEffect),
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FlashConfig {
    pub color: Option<String>,
    pub color2: Option<String>,
    pub color3: Option<String>,
    pub duration: Option<f32>,
    pub alpha: Option<f32>,
    pub speed: Option<f32>,
    pub mode: Option<String>,  // "fade", "wave", "strobe", "black", "tricolor", "gradient_v", "gradient_h", "radial", "split", "diagonal", "bars", "prism"
    pub decay: Option<String>, // "smooth", "linear", "exponential", "double", "triple", "swell"
}

impl FlashConfig {
    pub fn is_empty(&self) -> bool {
        self.color.is_none()
            && self.color2.is_none()
            && self.color3.is_none()
            && self.duration.is_none()
            && self.alpha.is_none()
            && self.speed.is_none()
            && self.mode.is_none()
            && self.decay.is_none()
    }

    pub fn format_event(&self) -> String {
        if self.is_empty() {
            return "bg.flash".to_string();
        }
        if self.color.is_some()
            && self.color2.is_none()
            && self.color3.is_none()
            && self.duration.is_none()
            && self.alpha.is_none()
            && self.speed.is_none()
            && self.mode.is_none()
            && self.decay.is_none()
        {
            return format!("bg.flash={}", self.color.as_ref().unwrap());
        }
        if self.color.is_some()
            && self.color2.is_some()
            && self.color3.is_none()
            && self.alpha.is_none()
            && self.speed.is_none()
            && self.mode.is_none()
            && self.decay.is_none()
        {
            if let Some(dur) = self.duration {
                return format!(
                    "bg.flash={},{},{:.2}",
                    self.color.as_ref().unwrap(),
                    self.color2.as_ref().unwrap(),
                    dur
                );
            } else {
                return format!(
                    "bg.flash={},{}",
                    self.color.as_ref().unwrap(),
                    self.color2.as_ref().unwrap()
                );
            }
        }
        let mut parts = Vec::new();
        if let Some(ref c) = self.color {
            parts.push(format!("color={c}"));
        }
        if let Some(ref c2) = self.color2 {
            parts.push(format!("color2={c2}"));
        }
        if let Some(ref c3) = self.color3 {
            parts.push(format!("color3={c3}"));
        }
        if let Some(d) = self.duration {
            parts.push(format!("dur={d:.2}"));
        }
        if let Some(a) = self.alpha {
            parts.push(format!("alpha={a:.2}"));
        }
        if let Some(sp) = self.speed {
            parts.push(format!("speed={sp:.1}"));
        }
        if let Some(ref m) = self.mode {
            parts.push(format!("mode={m}"));
        }
        if let Some(ref dec) = self.decay {
            parts.push(format!("decay={dec}"));
        }
        format!("bg.flash({})", parts.join(","))
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ShakeConfig {
    pub intensity: Option<f32>,
    pub duration: Option<f32>,
    pub frequency: Option<f32>,
    pub axis: Option<String>,  // "xy", "x", "y", "rot", "both", "all"
    pub decay: Option<String>, // "linear", "smooth", "exponential", "none"
}

impl ShakeConfig {
    pub fn is_empty(&self) -> bool {
        self.intensity.is_none()
            && self.duration.is_none()
            && self.frequency.is_none()
            && self.axis.is_none()
            && self.decay.is_none()
    }

    pub fn format_event(&self) -> String {
        if self.is_empty() {
            return "bg.shake".to_string();
        }
        if self.intensity.is_some()
            && self.duration.is_none()
            && self.frequency.is_none()
            && self.axis.is_none()
            && self.decay.is_none()
        {
            return format!("bg.shake={:.2}", self.intensity.unwrap());
        }
        let mut parts = Vec::new();
        if let Some(i) = self.intensity {
            parts.push(format!("intensity={i:.2}"));
        }
        if let Some(d) = self.duration {
            parts.push(format!("dur={d:.2}"));
        }
        if let Some(f) = self.frequency {
            parts.push(format!("freq={f:.1}"));
        }
        if let Some(ref ax) = self.axis {
            parts.push(format!("axis={ax}"));
        }
        if let Some(ref dec) = self.decay {
            parts.push(format!("decay={dec}"));
        }
        format!("bg.shake({})", parts.join(","))
    }
}

pub fn parse_flash_config(raw: &str) -> FlashConfig {
    let mut config = FlashConfig::default();
    let trimmed = raw.trim();
    let mut s = trimmed;
    if let Some(stripped) = s.strip_prefix("flash") {
        s = stripped.trim();
    } else if let Some(stripped) = s.strip_prefix("cam.flash") {
        s = stripped.trim();
    } else if let Some(stripped) = s.strip_prefix("bg.flash") {
        s = stripped.trim();
    }

    if s.is_empty() {
        return config;
    }

    if s.starts_with('(') && s.ends_with(')') {
        s = s[1..s.len() - 1].trim();
    } else if s.starts_with(':') || s.starts_with('=') {
        s = s[1..].trim();
    }

    if s.is_empty() {
        return config;
    }

    if s.contains('=') {
        for part in s.split(&[',', ';'][..]) {
            let part = part.trim();
            if let Some((k, v)) = part.split_once('=') {
                let k = k.trim().to_lowercase();
                let v = v.trim();
                match k.as_str() {
                    "color" | "color1" | "c1" | "from" => {
                        config.color = Some(v.to_string());
                    }
                    "color2" | "c2" | "to" | "blend" => {
                        config.color2 = Some(v.to_string());
                    }
                    "color3" | "c3" | "third" => {
                        config.color3 = Some(v.to_string());
                    }
                    "duration" | "dur" | "time" | "d" => {
                        config.duration = v.parse::<f32>().ok();
                    }
                    "alpha" | "opacity" | "a" | "maxalpha" => {
                        config.alpha = v.parse::<f32>().ok();
                    }
                    "speed" | "freq" | "hz" | "rate" => {
                        config.speed = v.parse::<f32>().ok();
                    }
                    "mode" | "type" | "style" => {
                        config.mode = Some(v.to_lowercase());
                    }
                    "decay" | "ease" => {
                        config.decay = Some(v.to_lowercase());
                    }
                    _ => {}
                }
            }
        }
    } else {
        let tokens: Vec<&str> = s
            .split(&[',', ';'][..])
            .map(|t| t.trim())
            .filter(|t| !t.is_empty())
            .collect();
        let mut idx = 0;
        if idx < tokens.len() {
            let t = tokens[idx];
            if t.starts_with('#') || (t.len() == 6 && t.chars().all(|c| c.is_ascii_hexdigit())) {
                config.color = Some(if t.starts_with('#') {
                    t.to_string()
                } else {
                    format!("#{t}")
                });
                idx += 1;
            } else if let Ok(val) = t.parse::<f32>() {
                config.duration = Some(val);
                idx += 1;
            }
        }
        if idx < tokens.len() {
            let t = tokens[idx];
            if t.starts_with('#') || (t.len() == 6 && t.chars().all(|c| c.is_ascii_hexdigit())) {
                config.color2 = Some(if t.starts_with('#') {
                    t.to_string()
                } else {
                    format!("#{t}")
                });
                idx += 1;
            } else if let Ok(val) = t.parse::<f32>() {
                config.duration = Some(val);
                idx += 1;
            } else if t.eq_ignore_ascii_case("strobe")
                || t.eq_ignore_ascii_case("fade")
                || t.eq_ignore_ascii_case("black")
            {
                config.mode = Some(t.to_lowercase());
                idx += 1;
            }
        }
        if idx < tokens.len() {
            let t = tokens[idx];
            if let Ok(val) = t.parse::<f32>() {
                config.duration = Some(val);
                idx += 1;
            } else if t.eq_ignore_ascii_case("strobe")
                || t.eq_ignore_ascii_case("fade")
                || t.eq_ignore_ascii_case("black")
            {
                config.mode = Some(t.to_lowercase());
                idx += 1;
            }
        }
        if idx < tokens.len() {
            let t = tokens[idx];
            if let Ok(val) = t.parse::<f32>() {
                config.alpha = Some(val);
            }
        }
    }

    config
}

pub fn parse_shake_config(raw: &str) -> ShakeConfig {
    let mut config = ShakeConfig::default();
    let trimmed = raw.trim();
    let mut s = trimmed;
    if let Some(stripped) = s.strip_prefix("shake") {
        s = stripped.trim();
    } else if let Some(stripped) = s.strip_prefix("cam.shake") {
        s = stripped.trim();
    } else if let Some(stripped) = s.strip_prefix("bg.shake") {
        s = stripped.trim();
    }

    if s.is_empty() {
        return config;
    }

    if s.starts_with('(') && s.ends_with(')') {
        s = s[1..s.len() - 1].trim();
    } else if s.starts_with(':') || s.starts_with('=') {
        s = s[1..].trim();
    }

    if s.is_empty() {
        return config;
    }

    if s.contains('=') {
        for part in s.split(&[',', ';'][..]) {
            let part = part.trim();
            if let Some((k, v)) = part.split_once('=') {
                let k = k.trim().to_lowercase();
                let v = v.trim();
                match k.as_str() {
                    "intensity" | "int" | "mult" | "power" | "magnitude" | "mag" => {
                        config.intensity = v.parse::<f32>().ok();
                    }
                    "duration" | "dur" | "time" | "d" => {
                        config.duration = v.parse::<f32>().ok();
                    }
                    "frequency" | "freq" | "speed" | "f" => {
                        config.frequency = v.parse::<f32>().ok();
                    }
                    "axis" | "dir" | "direction" => {
                        config.axis = Some(v.to_lowercase());
                    }
                    "decay" | "ease" => {
                        config.decay = Some(v.to_lowercase());
                    }
                    _ => {}
                }
            }
        }
    } else {
        let tokens: Vec<&str> = s
            .split(&[',', ';'][..])
            .map(|t| t.trim())
            .filter(|t| !t.is_empty())
            .collect();
        let mut idx = 0;
        if idx < tokens.len() {
            if let Ok(val) = tokens[idx].parse::<f32>() {
                config.intensity = Some(val);
                idx += 1;
            }
        }
        if idx < tokens.len() {
            if let Ok(val) = tokens[idx].parse::<f32>() {
                config.duration = Some(val);
                idx += 1;
            } else {
                config.axis = Some(tokens[idx].to_lowercase());
                idx += 1;
            }
        }
        if idx < tokens.len() {
            if let Ok(val) = tokens[idx].parse::<f32>() {
                config.frequency = Some(val);
            } else {
                config.axis = Some(tokens[idx].to_lowercase());
            }
        }
    }

    config
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct VignetteConfig {
    pub intensity: Option<f32>,
    pub duration: Option<f32>,
    pub color: Option<String>,
    pub smoothness: Option<f32>,
    pub decay: Option<String>, // "smooth", "linear", "exp", "pulse", "none"
}

impl VignetteConfig {
    pub fn is_empty(&self) -> bool {
        self.intensity.is_none()
            && self.duration.is_none()
            && self.color.is_none()
            && self.smoothness.is_none()
            && self.decay.is_none()
    }

    pub fn format_event_with_prefix(&self, prefix: &str) -> String {
        if self.is_empty() {
            return prefix.to_string();
        }
        if self.intensity.is_some()
            && self.duration.is_none()
            && self.color.is_none()
            && self.smoothness.is_none()
            && self.decay.is_none()
        {
            return format!("{prefix}={:.2}", self.intensity.unwrap());
        }
        let mut parts = Vec::new();
        if let Some(i) = self.intensity {
            parts.push(format!("intensity={i:.2}"));
        }
        if let Some(d) = self.duration {
            parts.push(format!("dur={d:.2}"));
        }
        if let Some(ref c) = self.color {
            parts.push(format!("color={c}"));
        }
        if let Some(s) = self.smoothness {
            parts.push(format!("smoothness={s:.2}"));
        }
        if let Some(ref dec) = self.decay {
            parts.push(format!("decay={dec}"));
        }
        format!("{prefix}({})", parts.join(","))
    }

    pub fn format_event(&self) -> String {
        self.format_event_with_prefix("bg.vignette")
    }

    pub fn format_start_event(&self) -> String {
        self.format_event_with_prefix("bg.vignette.start")
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct NoiseConfig {
    pub intensity: Option<f32>,
    pub duration: Option<f32>,
    pub mode: Option<String>, // "static", "grain", "scanlines", "glitch", "combined"
    pub color: Option<String>,
    pub color2: Option<String>,
    pub blend: Option<String>, // "mix", "bands", "alternate", "pulse"
    pub density: Option<f32>,  // 0.05..=1.0
    pub scale: Option<f32>,    // 0.25..=4.0
    pub speed: Option<f32>,    // 0.0..=60.0
    pub bands: Option<f32>,    // 0.0..=1.0 (TV bands / scanline mix)
    pub decay: Option<String>, // "smooth", "linear", "exp", "none"
}

impl NoiseConfig {
    pub fn is_empty(&self) -> bool {
        self.intensity.is_none()
            && self.duration.is_none()
            && self.mode.is_none()
            && self.color.is_none()
            && self.color2.is_none()
            && self.blend.is_none()
            && self.density.is_none()
            && self.scale.is_none()
            && self.speed.is_none()
            && self.bands.is_none()
            && self.decay.is_none()
    }

    pub fn format_event_with_prefix(&self, prefix: &str) -> String {
        if self.is_empty() {
            return prefix.to_string();
        }
        if self.intensity.is_some()
            && self.duration.is_none()
            && self.mode.is_none()
            && self.color.is_none()
            && self.color2.is_none()
            && self.blend.is_none()
            && self.density.is_none()
            && self.scale.is_none()
            && self.speed.is_none()
            && self.bands.is_none()
            && self.decay.is_none()
        {
            return format!("{prefix}={:.2}", self.intensity.unwrap());
        }
        let mut parts = Vec::new();
        if let Some(i) = self.intensity {
            parts.push(format!("intensity={i:.2}"));
        }
        if let Some(d) = self.duration {
            parts.push(format!("dur={d:.2}"));
        }
        if let Some(ref m) = self.mode {
            parts.push(format!("mode={m}"));
        }
        if let Some(ref c) = self.color {
            parts.push(format!("color={c}"));
        }
        if let Some(ref c2) = self.color2 {
            parts.push(format!("color2={c2}"));
        }
        if let Some(ref bl) = self.blend {
            parts.push(format!("blend={bl}"));
        }
        if let Some(dens) = self.density {
            parts.push(format!("density={dens:.2}"));
        }
        if let Some(sc) = self.scale {
            parts.push(format!("scale={sc:.2}"));
        }
        if let Some(sp) = self.speed {
            parts.push(format!("speed={sp:.1}"));
        }
        if let Some(b) = self.bands {
            parts.push(format!("bands={b:.2}"));
        }
        if let Some(ref dec) = self.decay {
            parts.push(format!("decay={dec}"));
        }
        format!("{prefix}({})", parts.join(","))
    }

    pub fn format_event(&self) -> String {
        self.format_event_with_prefix("bg.noise")
    }

    pub fn format_start_event(&self) -> String {
        self.format_event_with_prefix("bg.noise.start")
    }
}

pub fn parse_vignette_config(raw: &str) -> VignetteConfig {
    let mut config = VignetteConfig::default();
    let trimmed = raw.trim();
    let mut s = trimmed;
    for prefix in [
        "bg.vignette.start",
        "cam.vignette.start",
        "vignette.start",
        "bg.vignette",
        "cam.vignette",
        "vignette",
    ] {
        if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
            s = s[prefix.len()..].trim();
            break;
        }
    }

    if s.is_empty() {
        return config;
    }
    if s.starts_with('(') && s.ends_with(')') {
        s = s[1..s.len() - 1].trim();
    } else if s.starts_with(':') || s.starts_with('=') {
        s = s[1..].trim();
    }
    if s.is_empty() {
        return config;
    }

    if s.contains('=') {
        for part in s.split(&[',', ';'][..]) {
            let part = part.trim();
            if let Some((k, v)) = part.split_once('=') {
                let k = k.trim().to_lowercase();
                let v = v.trim();
                match k.as_str() {
                    "intensity" | "int" | "alpha" | "opacity" | "a" | "power" => {
                        config.intensity = v.parse::<f32>().ok();
                    }
                    "duration" | "dur" | "time" | "d" => {
                        config.duration = v.parse::<f32>().ok();
                    }
                    "color" | "c" => {
                        config.color = Some(v.to_string());
                    }
                    "smoothness" | "smooth" | "feather" | "s" => {
                        config.smoothness = v.parse::<f32>().ok();
                    }
                    "decay" | "ease" | "mode" => {
                        config.decay = Some(v.to_lowercase());
                    }
                    _ => {}
                }
            }
        }
    } else {
        let tokens: Vec<&str> = s
            .split(&[',', ';'][..])
            .map(|t| t.trim())
            .filter(|t| !t.is_empty())
            .collect();
        for t in tokens {
            if t.starts_with('#') || (t.len() == 6 && t.chars().all(|c| c.is_ascii_hexdigit())) {
                config.color = Some(if t.starts_with('#') {
                    t.to_string()
                } else {
                    format!("#{t}")
                });
            } else if let Ok(val) = t.parse::<f32>() {
                if config.intensity.is_none() {
                    config.intensity = Some(val);
                } else if config.duration.is_none() {
                    config.duration = Some(val);
                } else if config.smoothness.is_none() {
                    config.smoothness = Some(val);
                }
            } else {
                config.decay = Some(t.to_lowercase());
            }
        }
    }

    config
}

pub fn parse_noise_config(raw: &str) -> NoiseConfig {
    let mut config = NoiseConfig::default();
    let trimmed = raw.trim();
    let mut s = trimmed;
    for prefix in [
        "bg.noise.start",
        "cam.noise.start",
        "noise.start",
        "bg.grain.start",
        "bg.static.start",
        "bg.noise",
        "cam.noise",
        "noise",
        "bg.grain",
        "grain",
        "bg.static",
        "static",
    ] {
        if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
            if prefix.contains("grain") {
                config.mode = Some("grain".to_string());
            } else if prefix.contains("static") {
                config.mode = Some("static".to_string());
            }
            s = s[prefix.len()..].trim();
            break;
        }
    }

    if s.is_empty() {
        return config;
    }
    if s.starts_with('(') && s.ends_with(')') {
        s = s[1..s.len() - 1].trim();
    } else if s.starts_with(':') || s.starts_with('=') {
        s = s[1..].trim();
    }
    if s.is_empty() {
        return config;
    }

    if s.contains('=') {
        for part in s.split(&[',', ';'][..]) {
            let part = part.trim();
            if let Some((k, v)) = part.split_once('=') {
                let k = k.trim().to_lowercase();
                let v = v.trim();
                match k.as_str() {
                    "intensity" | "int" | "alpha" | "opacity" | "a" | "power" => {
                        config.intensity = v.parse::<f32>().ok();
                    }
                    "duration" | "dur" | "time" | "d" => {
                        config.duration = v.parse::<f32>().ok();
                    }
                    "mode" | "type" | "style" => {
                        config.mode = Some(v.to_lowercase());
                    }
                    "color" | "color1" | "c1" | "c" => {
                        config.color = Some(v.to_string());
                    }
                    "color2" | "c2" | "secondary" => {
                        config.color2 = Some(v.to_string());
                    }
                    "blend" | "combine" | "mix" => {
                        config.blend = Some(v.to_lowercase());
                    }
                    "density" | "dens" | "amount" => {
                        config.density = v.parse::<f32>().ok();
                    }
                    "scale" | "size" | "grain_size" => {
                        config.scale = v.parse::<f32>().ok();
                    }
                    "speed" | "fps" | "rate" | "freq" => {
                        config.speed = v.parse::<f32>().ok();
                    }
                    "bands" | "scanlines" | "lines" => {
                        config.bands = v.parse::<f32>().ok();
                    }
                    "decay" | "ease" => {
                        config.decay = Some(v.to_lowercase());
                    }
                    _ => {}
                }
            }
        }
    } else {
        let tokens: Vec<&str> = s
            .split(&[',', ';'][..])
            .map(|t| t.trim())
            .filter(|t| !t.is_empty())
            .collect();
        for t in tokens {
            if t.starts_with('#') || (t.len() == 6 && t.chars().all(|c| c.is_ascii_hexdigit())) {
                let hex = if t.starts_with('#') {
                    t.to_string()
                } else {
                    format!("#{t}")
                };
                if config.color.is_none() {
                    config.color = Some(hex);
                } else if config.color2.is_none() {
                    config.color2 = Some(hex);
                }
            } else if let Ok(val) = t.parse::<f32>() {
                if config.intensity.is_none() {
                    config.intensity = Some(val);
                } else if config.duration.is_none() {
                    config.duration = Some(val);
                }
            } else if t.eq_ignore_ascii_case("grain")
                || t.eq_ignore_ascii_case("static")
                || t.eq_ignore_ascii_case("scanlines")
                || t.eq_ignore_ascii_case("glitch")
                || t.eq_ignore_ascii_case("combined")
            {
                config.mode = Some(t.to_lowercase());
            } else {
                config.decay = Some(t.to_lowercase());
            }
        }
    }

    config
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum BgEffect {
    Flash(FlashConfig),
    Shake(ShakeConfig),
    Vignette(VignetteConfig),
    VignetteStart(VignetteConfig),
    VignetteStop,
    Noise(NoiseConfig),
    NoiseStart(NoiseConfig),
    NoiseStop,
    Zoom,
    Bop { multiplier: Option<f32> },
    BopStart { multiplier: Option<f32> },
    BopStop,
    BopInterval { interval: i32 },
    Strobe,
    ParticlesBurst,
    ParticlesStart,
    ParticlesStop,
    RainStart,
    RainStop,
    Color { hex: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ElEffect {
    Pulse,
    Spin,
    Flash,
    Shake,
    Color { hex: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LegacyEffect {
    Pulse,
    ThemeColor { hex: String },
    ElementsColor { hex: String },
}

/// Parses a raw event string from a .beat file into an `EffectCategory`
pub fn parse_event_string(raw: &str) -> EffectCategory {
    let trimmed = raw.trim();
    let lower = trimmed.to_lowercase();

    // Sections
    if lower.starts_with("section ") {
        let name = trimmed["section ".len()..].trim().to_string();
        return EffectCategory::Section(name);
    }

    // Background / Camera events (bg. or cam.)
    if lower.starts_with("bg.") || lower.starts_with("cam.") {
        let prefix_len = if lower.starts_with("bg.") { 3 } else { 4 };
        let sub = &trimmed[prefix_len..];
        let sub_lower = sub.to_lowercase();

        if sub_lower == "flash" || sub_lower.starts_with("flash") {
            let cfg = parse_flash_config(sub);
            return EffectCategory::Background(BgEffect::Flash(cfg));
        }
        if sub_lower == "shake" || sub_lower.starts_with("shake") {
            let cfg = parse_shake_config(sub);
            return EffectCategory::Background(BgEffect::Shake(cfg));
        }
        if sub_lower == "vignette.stop" {
            return EffectCategory::Background(BgEffect::VignetteStop);
        }
        if sub_lower == "vignette.start" || sub_lower.starts_with("vignette.start") {
            let cfg = parse_vignette_config(sub);
            return EffectCategory::Background(BgEffect::VignetteStart(cfg));
        }
        if sub_lower == "vignette" || sub_lower.starts_with("vignette") {
            let cfg = parse_vignette_config(sub);
            return EffectCategory::Background(BgEffect::Vignette(cfg));
        }
        if sub_lower == "noise.stop" || sub_lower == "grain.stop" || sub_lower == "static.stop" {
            return EffectCategory::Background(BgEffect::NoiseStop);
        }
        if sub_lower == "noise.start"
            || sub_lower.starts_with("noise.start")
            || sub_lower == "grain.start"
            || sub_lower.starts_with("grain.start")
            || sub_lower == "static.start"
            || sub_lower.starts_with("static.start")
        {
            let cfg = parse_noise_config(sub);
            return EffectCategory::Background(BgEffect::NoiseStart(cfg));
        }
        if sub_lower == "noise"
            || sub_lower.starts_with("noise")
            || sub_lower == "grain"
            || sub_lower.starts_with("grain")
            || sub_lower == "static"
            || sub_lower.starts_with("static")
        {
            let cfg = parse_noise_config(sub);
            return EffectCategory::Background(BgEffect::Noise(cfg));
        }
        if sub_lower == "zoom" {
            return EffectCategory::Background(BgEffect::Zoom);
        }
        if sub_lower == "bop" || sub_lower == "camerabop" || sub_lower == "fnfbop" {
            return EffectCategory::Background(BgEffect::Bop { multiplier: None });
        }
        if sub_lower.starts_with("bop=") {
            let val = sub["bop=".len()..].trim().parse::<f32>().ok();
            return EffectCategory::Background(BgEffect::Bop { multiplier: val });
        }
        if sub_lower.starts_with("camerabop=") {
            let val = sub["camerabop=".len()..].trim().parse::<f32>().ok();
            return EffectCategory::Background(BgEffect::Bop { multiplier: val });
        }
        if sub_lower == "bop.start" || sub_lower == "fnfbop.start" || sub_lower == "fnf.start" {
            return EffectCategory::Background(BgEffect::BopStart { multiplier: None });
        }
        if sub_lower.starts_with("bop.start=") {
            let val = sub["bop.start=".len()..].trim().parse::<f32>().ok();
            return EffectCategory::Background(BgEffect::BopStart { multiplier: val });
        }
        if sub_lower == "bop.stop" || sub_lower == "fnfbop.stop" || sub_lower == "fnf.stop" {
            return EffectCategory::Background(BgEffect::BopStop);
        }
        if sub_lower.starts_with("bop.interval=") {
            let interval = sub["bop.interval=".len()..]
                .trim()
                .parse::<i32>()
                .unwrap_or(4)
                .clamp(1, 16);
            return EffectCategory::Background(BgEffect::BopInterval { interval });
        }
        if sub_lower == "strobe" {
            return EffectCategory::Background(BgEffect::Strobe);
        }
        if sub_lower == "particles.burst" {
            return EffectCategory::Background(BgEffect::ParticlesBurst);
        }
        if sub_lower == "particles.start" {
            return EffectCategory::Background(BgEffect::ParticlesStart);
        }
        if sub_lower == "particles.stop" {
            return EffectCategory::Background(BgEffect::ParticlesStop);
        }
        if sub_lower == "rain.start" {
            return EffectCategory::Background(BgEffect::RainStart);
        }
        if sub_lower == "rain.stop" {
            return EffectCategory::Background(BgEffect::RainStop);
        }
        if sub_lower.starts_with("color=") {
            let hex = sub["color=".len()..].trim().to_string();
            return EffectCategory::Background(BgEffect::Color { hex });
        }

        return EffectCategory::Unknown(trimmed.to_string());
    }

    // Elements events (el.)
    if lower.starts_with("el.") {
        let sub = &trimmed[3..];
        let sub_lower = sub.to_lowercase();

        if sub_lower == "pulse" {
            return EffectCategory::Element(ElEffect::Pulse);
        }
        if sub_lower == "spin" {
            return EffectCategory::Element(ElEffect::Spin);
        }
        if sub_lower == "flash" {
            return EffectCategory::Element(ElEffect::Flash);
        }
        if sub_lower == "shake" {
            return EffectCategory::Element(ElEffect::Shake);
        }
        if sub_lower.starts_with("color=") {
            let hex = sub["color=".len()..].trim().to_string();
            return EffectCategory::Element(ElEffect::Color { hex });
        }

        return EffectCategory::Unknown(trimmed.to_string());
    }

    // Legacy events
    if lower == "pulse" {
        return EffectCategory::Legacy(LegacyEffect::Pulse);
    }
    if lower.starts_with("color=") {
        let hex = trimmed["color=".len()..].trim().to_string();
        return EffectCategory::Legacy(LegacyEffect::ThemeColor { hex });
    }
    if lower.starts_with("elementcolor=") {
        let hex = trimmed["elementcolor=".len()..].trim().to_string();
        return EffectCategory::Legacy(LegacyEffect::ElementsColor { hex });
    }

    EffectCategory::Unknown(trimmed.to_string())
}

/// Converts an `EffectCategory` into its canonical event string for export
pub fn format_event_string(cat: &EffectCategory) -> String {
    match cat {
        EffectCategory::Background(bg) => match bg {
            BgEffect::Flash(cfg) => cfg.format_event(),
            BgEffect::Shake(cfg) => cfg.format_event(),
            BgEffect::Vignette(cfg) => cfg.format_event(),
            BgEffect::VignetteStart(cfg) => cfg.format_start_event(),
            BgEffect::VignetteStop => "bg.vignette.stop".to_string(),
            BgEffect::Noise(cfg) => cfg.format_event(),
            BgEffect::NoiseStart(cfg) => cfg.format_start_event(),
            BgEffect::NoiseStop => "bg.noise.stop".to_string(),
            BgEffect::Zoom => "bg.zoom".to_string(),
            BgEffect::Bop { multiplier: None } => "bg.bop".to_string(),
            BgEffect::Bop {
                multiplier: Some(m),
            } => format!("bg.bop={m:.2}"),
            BgEffect::BopStart { multiplier: None } => "bg.bop.start".to_string(),
            BgEffect::BopStart {
                multiplier: Some(m),
            } => format!("bg.bop.start={m:.2}"),
            BgEffect::BopStop => "bg.bop.stop".to_string(),
            BgEffect::BopInterval { interval } => format!("bg.bop.interval={interval}"),
            BgEffect::Strobe => "bg.strobe".to_string(),
            BgEffect::ParticlesBurst => "bg.particles.burst".to_string(),
            BgEffect::ParticlesStart => "bg.particles.start".to_string(),
            BgEffect::ParticlesStop => "bg.particles.stop".to_string(),
            BgEffect::RainStart => "bg.rain.start".to_string(),
            BgEffect::RainStop => "bg.rain.stop".to_string(),
            BgEffect::Color { hex } => format!("bg.color={hex}"),
        },
        EffectCategory::Element(el) => match el {
            ElEffect::Pulse => "el.pulse".to_string(),
            ElEffect::Spin => "el.spin".to_string(),
            ElEffect::Flash => "el.flash".to_string(),
            ElEffect::Shake => "el.shake".to_string(),
            ElEffect::Color { hex } => format!("el.color={hex}"),
        },
        EffectCategory::Section(name) => format!("section {name}"),
        EffectCategory::Legacy(leg) => match leg {
            LegacyEffect::Pulse => "pulse".to_string(),
            LegacyEffect::ThemeColor { hex } => format!("color={hex}"),
            LegacyEffect::ElementsColor { hex } => format!("elementcolor={hex}"),
        },
        EffectCategory::Unknown(raw) => raw.clone(),
    }
}

/// Represents a paired state span in ticks (e.g. rain start to rain stop)
#[derive(Debug, Clone, PartialEq)]
pub struct PairedSpan {
    pub name: String,
    pub start_tick: i64,
    pub stop_tick: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_flash_variations() {
        assert_eq!(
            parse_event_string("bg.flash"),
            EffectCategory::Background(BgEffect::Flash(FlashConfig::default()))
        );
        assert_eq!(
            parse_event_string("bg.flash=#FF0055"),
            EffectCategory::Background(BgEffect::Flash(FlashConfig {
                color: Some("#FF0055".to_string()),
                ..Default::default()
            }))
        );
        assert_eq!(
            parse_event_string("bg.flash=#FF0055,#00FFFF"),
            EffectCategory::Background(BgEffect::Flash(FlashConfig {
                color: Some("#FF0055".to_string()),
                color2: Some("#00FFFF".to_string()),
                ..Default::default()
            }))
        );
        assert_eq!(
            parse_event_string("bg.flash=#FF0055,#00FFFF,0.5"),
            EffectCategory::Background(BgEffect::Flash(FlashConfig {
                color: Some("#FF0055".to_string()),
                color2: Some("#00FFFF".to_string()),
                duration: Some(0.5),
                ..Default::default()
            }))
        );
        assert_eq!(
            parse_event_string("bg.flash(color=#FF0000,color2=#00FFCC,dur=0.45,alpha=0.9,mode=strobe,decay=exp)"),
            EffectCategory::Background(BgEffect::Flash(FlashConfig {
                color: Some("#FF0000".to_string()),
                color2: Some("#00FFCC".to_string()),
                color3: None,
                duration: Some(0.45),
                alpha: Some(0.9),
                speed: None,
                mode: Some("strobe".to_string()),
                decay: Some("exp".to_string()),
            }))
        );
        assert_eq!(
            parse_event_string("cam.flash:color=#112233,dur=0.25"),
            EffectCategory::Background(BgEffect::Flash(FlashConfig {
                color: Some("#112233".to_string()),
                duration: Some(0.25),
                ..Default::default()
            }))
        );
    }

    #[test]
    fn test_parse_shake_variations() {
        assert_eq!(
            parse_event_string("bg.shake"),
            EffectCategory::Background(BgEffect::Shake(ShakeConfig::default()))
        );
        assert_eq!(
            parse_event_string("bg.shake=0.5"),
            EffectCategory::Background(BgEffect::Shake(ShakeConfig {
                intensity: Some(0.5),
                ..Default::default()
            }))
        );
        assert_eq!(
            parse_event_string("bg.shake=1.5,0.4,x"),
            EffectCategory::Background(BgEffect::Shake(ShakeConfig {
                intensity: Some(1.5),
                duration: Some(0.4),
                axis: Some("x".to_string()),
                ..Default::default()
            }))
        );
        assert_eq!(
            parse_event_string("bg.shake(intensity=2.0,dur=0.6,freq=45.0,axis=rot,decay=smooth)"),
            EffectCategory::Background(BgEffect::Shake(ShakeConfig {
                intensity: Some(2.0),
                duration: Some(0.6),
                frequency: Some(45.0),
                axis: Some("rot".to_string()),
                decay: Some("smooth".to_string()),
            }))
        );
    }

    #[test]
    fn test_format_roundtrip() {
        let f1 = EffectCategory::Background(BgEffect::Flash(FlashConfig::default()));
        assert_eq!(format_event_string(&f1), "bg.flash");

        let f2 = EffectCategory::Background(BgEffect::Flash(FlashConfig {
            color: Some("#00F0FF".to_string()),
            ..Default::default()
        }));
        assert_eq!(format_event_string(&f2), "bg.flash=#00F0FF");

        let f3 = EffectCategory::Background(BgEffect::Flash(FlashConfig {
            color: Some("#FF007F".to_string()),
            color2: Some("#00F0FF".to_string()),
            ..Default::default()
        }));
        assert_eq!(format_event_string(&f3), "bg.flash=#FF007F,#00F0FF");

        let s1 = EffectCategory::Background(BgEffect::Shake(ShakeConfig::default()));
        assert_eq!(format_event_string(&s1), "bg.shake");

        let s2 = EffectCategory::Background(BgEffect::Shake(ShakeConfig {
            intensity: Some(1.5),
            ..Default::default()
        }));
        assert_eq!(format_event_string(&s2), "bg.shake=1.50");

        let v1 = EffectCategory::Background(BgEffect::Vignette(VignetteConfig::default()));
        assert_eq!(format_event_string(&v1), "bg.vignette");
        assert_eq!(parse_event_string("bg.vignette"), v1);

        let v2 = parse_event_string("bg.vignette(intensity=0.85,dur=0.60,color=#FF0000,smoothness=0.70,decay=smooth)");
        assert_eq!(
            v2,
            EffectCategory::Background(BgEffect::Vignette(VignetteConfig {
                intensity: Some(0.85),
                duration: Some(0.60),
                color: Some("#FF0000".to_string()),
                smoothness: Some(0.70),
                decay: Some("smooth".to_string()),
            }))
        );

        let n1 = EffectCategory::Background(BgEffect::Noise(NoiseConfig::default()));
        assert_eq!(format_event_string(&n1), "bg.noise");
        assert_eq!(parse_event_string("bg.noise"), n1);

        let n2 = parse_event_string("bg.noise(intensity=0.45,dur=0.50,mode=static,color=#FFFFFF,color2=#00FFFF,blend=mix,density=0.40,scale=1.25,speed=24.0,bands=0.55,decay=smooth)");
        assert_eq!(
            n2,
            EffectCategory::Background(BgEffect::Noise(NoiseConfig {
                intensity: Some(0.45),
                duration: Some(0.50),
                mode: Some("static".to_string()),
                color: Some("#FFFFFF".to_string()),
                color2: Some("#00FFFF".to_string()),
                blend: Some("mix".to_string()),
                density: Some(0.40),
                scale: Some(1.25),
                speed: Some(24.0),
                bands: Some(0.55),
                decay: Some("smooth".to_string()),
            }))
        );
    }
}
