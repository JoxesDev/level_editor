use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const UI_WIDGET_IDS: [&str; 6] = [
    "score",
    "combo",
    "highway",
    "judgement",
    "lyrics",
    "lane_keys",
];

/// Positions and dimensions use pixels in the reference canvas, from its top left.
/// An empty widget list explicitly restores the game's native layout.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct UiLayout {
    pub version: u32,
    pub reference_width: f32,
    pub reference_height: f32,
    pub widgets: Vec<UiWidgetLayout>,
}

impl Default for UiLayout {
    fn default() -> Self {
        Self {
            version: 1,
            reference_width: 1920.0,
            reference_height: 1080.0,
            widgets: Vec::new(),
        }
    }
}

impl UiLayout {
    pub fn reset() -> Self {
        Self::default()
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err(format!(
                "Versión del diseño de UI no admitida: {}",
                self.version
            ));
        }
        number("ancho de referencia", self.reference_width, 1.0, 16384.0)?;
        number("alto de referencia", self.reference_height, 1.0, 16384.0)?;
        if self.reference_width != 1920.0 || self.reference_height != 1080.0 {
            return Err("La versión 1 del diseño de UI usa una referencia de 1920 × 1080".into());
        }
        let mut seen = HashSet::new();
        for widget in &self.widgets {
            if !UI_WIDGET_IDS.contains(&widget.id.as_str()) {
                return Err(format!("Elemento de UI no admitido: '{}'", widget.id));
            }
            if !seen.insert(widget.id.as_str()) {
                return Err(format!("Elemento de UI duplicado: '{}'", widget.id));
            }
            widget
                .validate()
                .map_err(|error| format!("UI '{}': {error}", widget.id))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct UiWidgetLayout {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub scale: f32,
    pub visible: bool,
    pub background_color: String,
    pub text_color: String,
    pub accent_color: String,
    pub background_opacity: f32,
    pub corner_radius: f32,
    pub border_width: f32,
    pub border_color: String,
    pub text_bold: bool,
    pub text_italic: bool,
    pub text_underline: bool,
    pub text_alignment: TextAlignment,
    /// Zero retains the native font size.
    pub font_size: f32,
    pub use_level_font: bool,
    /// An editing aid; runtime behavior is unaffected.
    pub locked: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TextAlignment {
    #[default]
    Original,
    Left,
    Center,
    Right,
}

impl Default for UiWidgetLayout {
    fn default() -> Self {
        Self {
            id: String::new(),
            x: 0.0,
            y: 0.0,
            width: 320.0,
            height: 120.0,
            scale: 1.0,
            visible: true,
            background_color: "#161B22".into(),
            text_color: "#FFFFFF".into(),
            accent_color: "#00D2FF".into(),
            background_opacity: 0.8,
            corner_radius: 0.0,
            border_width: 0.0,
            border_color: "#FFFFFF".into(),
            text_bold: false,
            text_italic: false,
            text_underline: false,
            text_alignment: TextAlignment::Original,
            font_size: 0.0,
            use_level_font: true,
            locked: false,
        }
    }
}

impl UiWidgetLayout {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            ..Self::default()
        }
    }

    fn validate(&self) -> Result<(), String> {
        number("posición X", self.x, -16384.0, 16384.0)?;
        number("posición Y", self.y, -16384.0, 16384.0)?;
        number("ancho", self.width, 1.0, 16384.0)?;
        number("alto", self.height, 1.0, 16384.0)?;
        number("escala", self.scale, 0.1, 10.0)?;
        number("opacidad del fondo", self.background_opacity, 0.0, 1.0)?;
        number("radio de esquina", self.corner_radius, 0.0, 512.0)?;
        number("grosor del borde", self.border_width, 0.0, 64.0)?;
        number("tamaño de fuente", self.font_size, 0.0, 512.0)?;
        for (label, value) in [
            ("color de fondo", &self.background_color),
            ("color de texto", &self.text_color),
            ("color de acento", &self.accent_color),
            ("color de borde", &self.border_color),
        ] {
            if value.len() != 7
                || !value.starts_with('#')
                || !value.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
            {
                return Err(format!("{label} debe tener formato #RRGGBB"));
            }
        }
        Ok(())
    }
}

fn number(label: &str, value: f32, min: f32, max: f32) -> Result<(), String> {
    if !value.is_finite() || !(min..=max).contains(&value) {
        return Err(format!("{label} debe estar entre {min} y {max}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serde_defaults_preserve_visibility_level_font_and_native_font_size() {
        let widget: UiWidgetLayout = serde_json::from_str(r#"{"id":"lyrics"}"#).unwrap();
        assert!(widget.visible);
        assert!(widget.use_level_font);
        assert_eq!(widget.scale, 1.0);
        assert_eq!(widget.font_size, 0.0);
        let layout = UiLayout {
            widgets: vec![widget],
            ..UiLayout::default()
        };
        assert!(layout.validate().is_ok());
        assert!(UiLayout::reset().validate().is_ok());
    }

    #[test]
    fn lane_key_appearance_round_trips_as_an_independent_widget() {
        let layout = UiLayout {
            widgets: vec![UiWidgetLayout {
                id: "lane_keys".into(),
                x: 620.0,
                y: 910.0,
                width: 680.0,
                height: 64.0,
                font_size: 42.0,
                text_color: "#12ABEF".into(),
                use_level_font: false,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(layout.validate().is_ok());
        let encoded = serde_json::to_string(&layout).unwrap();
        let decoded: UiLayout = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, layout);
        assert_eq!(decoded.widgets.len(), 1);
        assert_eq!(decoded.widgets[0].id, "lane_keys");
    }

    #[test]
    fn validation_rejects_unknown_or_duplicate_ids_invalid_numbers_and_colors() {
        let valid = UiLayout {
            widgets: vec![UiWidgetLayout::new("score")],
            ..UiLayout::default()
        };
        let reject = |layout: UiLayout| assert!(layout.validate().is_err());
        let mut layout = valid.clone();
        layout.version = 2;
        reject(layout);
        for value in [0.0, 16385.0, f32::NAN, f32::INFINITY] {
            let mut layout = valid.clone();
            layout.reference_width = value;
            reject(layout);
        }
        let mut layout = valid.clone();
        layout.widgets.push(layout.widgets[0].clone());
        reject(layout);
        let mut layout = valid.clone();
        layout.widgets[0].id = "health".into();
        reject(layout);
        for (field, value) in [
            ("x", -16385.0),
            ("y", f32::NAN),
            ("width", 0.0),
            ("height", 16385.0),
            ("scale", 0.0),
            ("opacity", 1.1),
            ("radius", -1.0),
            ("font", -1.0),
        ] {
            let mut layout = valid.clone();
            let widget = &mut layout.widgets[0];
            match field {
                "x" => widget.x = value,
                "y" => widget.y = value,
                "width" => widget.width = value,
                "height" => widget.height = value,
                "scale" => widget.scale = value,
                "opacity" => widget.background_opacity = value,
                "radius" => widget.corner_radius = value,
                _ => widget.font_size = value,
            }
            reject(layout);
        }
        for color in ["", "#fff", "#12345678", "#GG1122", "＃123456"] {
            let mut layout = valid.clone();
            layout.widgets[0].text_color = color.into();
            reject(layout);
        }
    }
}
