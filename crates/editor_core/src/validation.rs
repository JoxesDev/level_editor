use crate::document::*;
use crate::effects::{parse_event_string, BgEffect, EffectCategory, ElEffect, LegacyEffect};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticSeverity {
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticTab {
    Notas,
    Efectos,
    Lyrics,
    General,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ValidationDiagnostic {
    pub severity: DiagnosticSeverity,
    pub tab: DiagnosticTab,
    pub message: String,
    pub tick: Option<i64>,
    pub time_seconds: Option<f32>,
}

pub fn validate_document(doc: &ProjectDocument) -> Vec<ValidationDiagnostic> {
    let mut diags = Vec::new();

    if let Some(layout) = &doc.ui_layout {
        if let Err(error) = layout.validate() {
            diags.push(ValidationDiagnostic {
                severity: DiagnosticSeverity::Error,
                tab: DiagnosticTab::General,
                message: format!("Diseño de UI inválido: {error}"),
                tick: None,
                time_seconds: None,
            });
        }
    }

    if let Some(path) = doc.font_path() {
        if let Err(error) = crate::fonts::validate_font_file(&path) {
            diags.push(ValidationDiagnostic {
                severity: DiagnosticSeverity::Warning,
                tab: DiagnosticTab::General,
                message: format!(
                    "{error}. Elige otra fuente o quítala para recuperar la fuente del juego."
                ),
                tick: None,
                time_seconds: None,
            });
        }
    }

    if let Some(path) = doc.background_path() {
        let supported = background_image_extension(&path).is_some();
        let message = if !editor_platform::fs::is_file(&path) {
            Some(format!("No se encuentra la imagen de fondo: {}. Selecciona otra imagen o quítala para usar el color del nivel.", path.display()))
        } else if !supported {
            Some("La imagen de fondo debe ser PNG, JPG, JPEG o GIF.".to_owned())
        } else {
            None
        };
        if let Some(message) = message {
            diags.push(ValidationDiagnostic {
                severity: DiagnosticSeverity::Warning,
                tab: DiagnosticTab::General,
                message,
                tick: None,
                time_seconds: None,
            });
        }
    }

    // 1. General validations
    if doc.resolution == 0 {
        diags.push(ValidationDiagnostic {
            severity: DiagnosticSeverity::Error,
            tab: DiagnosticTab::General,
            message: "La resolución del nivel debe ser mayor que cero (predeterminado 192)."
                .to_string(),
            tick: None,
            time_seconds: None,
        });
    }

    if doc.bpm_changes.is_empty() {
        diags.push(ValidationDiagnostic {
            severity: DiagnosticSeverity::Error,
            tab: DiagnosticTab::Notas,
            message: "El nivel debe contener al menos un cambio de BPM en tick 0.".to_string(),
            tick: Some(0),
            time_seconds: Some(0.0),
        });
    } else {
        if doc.bpm_changes[0].tick != 0 {
            diags.push(ValidationDiagnostic {
                severity: DiagnosticSeverity::Warning,
                tab: DiagnosticTab::Notas,
                message: "Se recomienda que el primer cambio de BPM esté en tick 0.".to_string(),
                tick: Some(doc.bpm_changes[0].tick),
                time_seconds: None,
            });
        }
        for bpm in &doc.bpm_changes {
            if bpm.bpm <= 0.0 {
                diags.push(ValidationDiagnostic {
                    severity: DiagnosticSeverity::Error,
                    tab: DiagnosticTab::Notas,
                    message: format!("BPM inválido ({}) en tick {}.", bpm.bpm, bpm.tick),
                    tick: Some(bpm.tick),
                    time_seconds: None,
                });
            }
        }
    }

    // 2. Notes validations
    if doc.tracks.is_empty() {
        diags.push(ValidationDiagnostic {
            severity: DiagnosticSeverity::Error,
            tab: DiagnosticTab::Notas,
            message: "El proyecto no tiene pistas de notas creadas.".to_string(),
            tick: None,
            time_seconds: None,
        });
    }

    // Track name collision check
    let mut seen_tracks = std::collections::HashSet::new();
    for track in &doc.tracks {
        let lower = track.name.to_lowercase();
        if !seen_tracks.insert(lower) {
            diags.push(ValidationDiagnostic {
                severity: DiagnosticSeverity::Error,
                tab: DiagnosticTab::Notas,
                message: format!(
                    "Colisión de nombres de pista: '{}' existe múltiples veces.",
                    track.name
                ),
                tick: None,
                time_seconds: None,
            });
        }

        // Per track note checks
        let mut lane_notes: [Vec<&Note>; 5] =
            [Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()];

        for note in &track.notes {
            if note.lane > 4 {
                if note.lane == 7 {
                    diags.push(ValidationDiagnostic {
                        severity: DiagnosticSeverity::Warning,
                        tab: DiagnosticTab::Notas,
                        message: format!(
                            "Pista '{}': Nota en carril 7 (Open Note) en tick {}. El juego actual la interpreta como carril 0.",
                            track.name, note.tick
                        ),
                        tick: Some(note.tick),
                        time_seconds: None,
                    });
                } else {
                    diags.push(ValidationDiagnostic {
                        severity: DiagnosticSeverity::Error,
                        tab: DiagnosticTab::Notas,
                        message: format!(
                            "Pista '{}': Nota en carril no admitido {} en tick {}.",
                            track.name, note.lane, note.tick
                        ),
                        tick: Some(note.tick),
                        time_seconds: None,
                    });
                }
            } else {
                lane_notes[note.lane as usize].push(note);
            }
        }

        // Check duplicates and overlaps per lane
        for (lane_idx, notes) in lane_notes.iter().enumerate() {
            for (i, n1) in notes.iter().enumerate() {
                for n2 in notes.iter().skip(i + 1) {
                    if n1.tick == n2.tick {
                        diags.push(ValidationDiagnostic {
                            severity: DiagnosticSeverity::Warning,
                            tab: DiagnosticTab::Notas,
                            message: format!(
                                "Pista '{}': Dos notas simultáneas en el carril {} en tick {}.",
                                track.name, lane_idx, n1.tick
                            ),
                            tick: Some(n1.tick),
                            time_seconds: None,
                        });
                    } else if n1.is_hold() && n2.tick > n1.tick && n2.tick < n1.end_tick() {
                        diags.push(ValidationDiagnostic {
                            severity: DiagnosticSeverity::Error,
                            tab: DiagnosticTab::Notas,
                            message: format!(
                                "Pista '{}': Hold solapa con otra nota en carril {} entre ticks {} y {}.",
                                track.name, lane_idx, n1.tick, n1.end_tick()
                            ),
                            tick: Some(n1.tick),
                            time_seconds: None,
                        });
                    }
                }
            }
        }
    }

    // 3. Effects validations (rain start/stop, particles start/stop, bop start/stop)
    let mut rain_active = false;
    let mut rain_start_tick = 0;
    let mut particles_active = false;
    let mut particles_start_tick = 0;
    let mut bop_active = false;
    let mut bop_start_tick = 0;

    for ev in &doc.events {
        if ev.event_name.starts_with(crate::keyframes::PREFIX) {
            if let Some(clip) = crate::keyframes::KeyframeClip::parse(&ev.event_name) {
                if !clip.has_selected_targets() {
                    diags.push(ValidationDiagnostic {
                        severity: DiagnosticSeverity::Warning,
                        tab: DiagnosticTab::Efectos,
                        message: format!("{} no tiene elementos seleccionados y no se aplicará. Marca al menos uno o elige Todos.", clip.target.label()),
                        tick: Some(ev.tick), time_seconds: None,
                    });
                }
            } else {
                diags.push(ValidationDiagnostic {
                    severity: DiagnosticSeverity::Error,
                    tab: DiagnosticTab::Efectos,
                    message: "Clip de keyframes inválido: revisa versión, duración, valores y tiempos únicos.".into(),
                    tick: Some(ev.tick), time_seconds: None,
                });
            }
            continue;
        }
        let cat = parse_event_string(&ev.event_name);
        match cat {
            EffectCategory::Background(bg) => match bg {
                BgEffect::RainStart => {
                    if rain_active {
                        diags.push(ValidationDiagnostic {
                            severity: DiagnosticSeverity::Warning,
                            tab: DiagnosticTab::Efectos,
                            message: format!(
                                "'bg.rain.start' repetido en tick {} sin cerrar el anterior.",
                                ev.tick
                            ),
                            tick: Some(ev.tick),
                            time_seconds: None,
                        });
                    }
                    rain_active = true;
                    rain_start_tick = ev.tick;
                }
                BgEffect::RainStop => {
                    if !rain_active {
                        diags.push(ValidationDiagnostic {
                            severity: DiagnosticSeverity::Warning,
                            tab: DiagnosticTab::Efectos,
                            message: format!(
                                "'bg.rain.stop' en tick {} sin previo 'bg.rain.start'.",
                                ev.tick
                            ),
                            tick: Some(ev.tick),
                            time_seconds: None,
                        });
                    }
                    rain_active = false;
                }
                BgEffect::ParticlesStart => {
                    if particles_active {
                        diags.push(ValidationDiagnostic {
                            severity: DiagnosticSeverity::Warning,
                            tab: DiagnosticTab::Efectos,
                            message: format!("'bg.particles.start' repetido en tick {}.", ev.tick),
                            tick: Some(ev.tick),
                            time_seconds: None,
                        });
                    }
                    particles_active = true;
                    particles_start_tick = ev.tick;
                }
                BgEffect::ParticlesStop => {
                    if !particles_active {
                        diags.push(ValidationDiagnostic {
                            severity: DiagnosticSeverity::Warning,
                            tab: DiagnosticTab::Efectos,
                            message: format!(
                                "'bg.particles.stop' en tick {} sin previo 'particles.start'.",
                                ev.tick
                            ),
                            tick: Some(ev.tick),
                            time_seconds: None,
                        });
                    }
                    particles_active = false;
                }
                BgEffect::BopStart { .. } => {
                    bop_active = true;
                    bop_start_tick = ev.tick;
                }
                BgEffect::BopStop => {
                    if !bop_active {
                        diags.push(ValidationDiagnostic {
                            severity: DiagnosticSeverity::Warning,
                            tab: DiagnosticTab::Efectos,
                            message: format!(
                                "'bg.bop.stop' en tick {} sin previo 'bop.start'.",
                                ev.tick
                            ),
                            tick: Some(ev.tick),
                            time_seconds: None,
                        });
                    }
                    bop_active = false;
                }
                BgEffect::Color { hex } => {
                    if !is_valid_hex_color(&hex) {
                        diags.push(ValidationDiagnostic {
                            severity: DiagnosticSeverity::Warning,
                            tab: DiagnosticTab::Efectos,
                            message: format!("Color hex inválido '{}' en tick {}.", hex, ev.tick),
                            tick: Some(ev.tick),
                            time_seconds: None,
                        });
                    }
                }
                BgEffect::Flash(cfg) => {
                    for (label, maybe_hex) in [
                        ("primario", cfg.color.as_deref()),
                        ("secundario", cfg.color2.as_deref()),
                        ("terciario", cfg.color3.as_deref()),
                    ] {
                        if let Some(hex) = maybe_hex {
                            if !is_valid_hex_color(hex) {
                                diags.push(ValidationDiagnostic {
                                    severity: DiagnosticSeverity::Warning,
                                    tab: DiagnosticTab::Efectos,
                                    message: format!(
                                        "Color hex {label} de flash inválido '{hex}' en tick {}.",
                                        ev.tick
                                    ),
                                    tick: Some(ev.tick),
                                    time_seconds: None,
                                });
                            }
                        }
                    }
                    if let Some(d) = cfg.duration {
                        if d <= 0.0 || d > 10.0 {
                            diags.push(ValidationDiagnostic {
                                severity: DiagnosticSeverity::Warning,
                                tab: DiagnosticTab::Efectos,
                                message: format!(
                                    "Duración de flash fuera de rango ({d:.2} s) en tick {}.",
                                    ev.tick
                                ),
                                tick: Some(ev.tick),
                                time_seconds: None,
                            });
                        }
                    }
                    if let Some(a) = cfg.alpha {
                        if !(0.0..=1.0).contains(&a) {
                            diags.push(ValidationDiagnostic {
                                severity: DiagnosticSeverity::Warning,
                                tab: DiagnosticTab::Efectos,
                                message: format!(
                                    "Alfa de flash fuera de rango ({a:.2}) en tick {}.",
                                    ev.tick
                                ),
                                tick: Some(ev.tick),
                                time_seconds: None,
                            });
                        }
                    }
                }
                BgEffect::Shake(cfg) => {
                    if let Some(d) = cfg.duration {
                        if d <= 0.0 || d > 10.0 {
                            diags.push(ValidationDiagnostic {
                                severity: DiagnosticSeverity::Warning,
                                tab: DiagnosticTab::Efectos,
                                message: format!(
                                    "Duración de temblor fuera de rango ({d:.2} s) en tick {}.",
                                    ev.tick
                                ),
                                tick: Some(ev.tick),
                                time_seconds: None,
                            });
                        }
                    }
                    if let Some(i) = cfg.intensity {
                        if i <= 0.0 || i > 20.0 {
                            diags.push(ValidationDiagnostic {
                                severity: DiagnosticSeverity::Warning,
                                tab: DiagnosticTab::Efectos,
                                message: format!(
                                    "Intensidad de temblor fuera de rango ({i:.2}) en tick {}.",
                                    ev.tick
                                ),
                                tick: Some(ev.tick),
                                time_seconds: None,
                            });
                        }
                    }
                }
                _ => {}
            },
            EffectCategory::Element(ElEffect::Color { hex })
            | EffectCategory::Legacy(LegacyEffect::ThemeColor { hex })
            | EffectCategory::Legacy(LegacyEffect::ElementsColor { hex }) => {
                if !is_valid_hex_color(&hex) {
                    diags.push(ValidationDiagnostic {
                        severity: DiagnosticSeverity::Warning,
                        tab: DiagnosticTab::Efectos,
                        message: format!("Color hex inválido '{}' en tick {}.", hex, ev.tick),
                        tick: Some(ev.tick),
                        time_seconds: None,
                    });
                }
            }
            EffectCategory::Unknown(raw) => {
                diags.push(ValidationDiagnostic {
                    severity: DiagnosticSeverity::Warning,
                    tab: DiagnosticTab::Efectos,
                    message: format!(
                        "Evento no validado o personalizado '{}' en tick {}.",
                        raw, ev.tick
                    ),
                    tick: Some(ev.tick),
                    time_seconds: None,
                });
            }
            _ => {}
        }
    }

    if rain_active {
        diags.push(ValidationDiagnostic {
            severity: DiagnosticSeverity::Warning,
            tab: DiagnosticTab::Efectos,
            message: format!(
                "'bg.rain.start' abierto en tick {} no tiene 'rain.stop' antes del final.",
                rain_start_tick
            ),
            tick: Some(rain_start_tick),
            time_seconds: None,
        });
    }
    if particles_active {
        diags.push(ValidationDiagnostic {
            severity: DiagnosticSeverity::Warning,
            tab: DiagnosticTab::Efectos,
            message: format!(
                "'bg.particles.start' abierto en tick {} sin stop.",
                particles_start_tick
            ),
            tick: Some(particles_start_tick),
            time_seconds: None,
        });
    }
    if bop_active {
        diags.push(ValidationDiagnostic {
            severity: DiagnosticSeverity::Warning,
            tab: DiagnosticTab::Efectos,
            message: format!(
                "'bg.bop.start' abierto en tick {} sin stop.",
                bop_start_tick
            ),
            tick: Some(bop_start_tick),
            time_seconds: None,
        });
    }

    // 4. Lyrics validations
    for line in &doc.lyrics.main {
        if line.time < 0.0 {
            diags.push(ValidationDiagnostic {
                severity: DiagnosticSeverity::Warning,
                tab: DiagnosticTab::Lyrics,
                message: format!("Línea de letra con tiempo negativo: {:.3}s.", line.time),
                tick: None,
                time_seconds: Some(line.time),
            });
        }
        for word in &line.words {
            if word.duration <= 0.0 {
                diags.push(ValidationDiagnostic {
                    severity: DiagnosticSeverity::Warning,
                    tab: DiagnosticTab::Lyrics,
                    message: format!(
                        "Palabra '{}' con duración nula o negativa ({:.3}s).",
                        word.text, word.duration
                    ),
                    tick: None,
                    time_seconds: Some(word.time),
                });
            }
        }
    }

    diags
}

fn is_valid_hex_color(hex: &str) -> bool {
    let trimmed = hex.trim();
    trimmed
        .strip_prefix('#')
        .is_some_and(|digits| (digits.len() == 6 || digits.len() == 8) && digits.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(test)]
mod effect_selection_tests {
    use super::*;
    use crate::keyframes::{ElementTarget, KeyframeClip, Property};

    #[test]
    fn empty_effect_targets_warn_and_valid_targets_clear_the_warning() {
        for property in [Property::ElementsOpacity, Property::ElementsDistortion] {
            let mut document = ProjectDocument::default();
            let mut clip = KeyframeClip::new(property);
            clip.all_elements = false;
            document.events = vec![ChartEvent::new(192, clip.event_name())];
            assert!(KeyframeClip::parse(&document.events[0].event_name).is_some());
            let diagnostics = validate_document(&document);
            let warning = diagnostics.iter().find(|d| d.message.contains("no tiene elementos seleccionados")).unwrap();
            assert_eq!(warning.severity, DiagnosticSeverity::Warning);
            assert_eq!(warning.tab, DiagnosticTab::Efectos);
            assert_eq!(warning.tick, Some(192));
            for all in [false, true] {
                clip.all_elements = all;
                clip.elements = if all { vec![] } else { vec![ElementTarget::Notes] };
                document.events[0].event_name = clip.event_name();
                assert!(!validate_document(&document).iter().any(|d| d.message.contains("no tiene elementos seleccionados")));
            }
        }
        let mut document = ProjectDocument::default();
        let mut clip = KeyframeClip::new(Property::Blur);
        clip.all_elements = false;
        document.events = vec![ChartEvent::new(0, clip.event_name())];
        assert!(!validate_document(&document).iter().any(|d| d.message.contains("no tiene elementos seleccionados")));
    }
}
