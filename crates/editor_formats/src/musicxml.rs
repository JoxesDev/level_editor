use editor_core::document::{default_time_signatures, BpmChange, TimeSignatureChange};
use roxmltree::{Document, Node, ParsingOptions};
use editor_platform::fs::File;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    io::Read,
    path::Path,
};

const MAX_XML_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub enum DrumSound {
    Kick,
    Snare,
    HiHat,
    Tom,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScoreSound {
    Pitch(u8),
    Drum(DrumSound),
}

#[derive(Debug)]
pub struct ScoreNote {
    pub start: i64,
    pub end: i64,
    pub measure: usize,
    pub sound: ScoreSound,
    /// Explicit MusicXML staff; absent in single-staff legacy transcriptions.
    pub staff: Option<u32>,
}

#[derive(Debug)]
pub struct MusicXmlScore {
    pub part_name: String,
    pub notes: Vec<ScoreNote>,
    pub tempos: Vec<BpmChange>,
    pub meters: Vec<TimeSignatureChange>,
    pub end_tick: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct ScoreVoice {
    pub staff: String,
    pub voice: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ScoreContent {
    #[default]
    All,
    Staff(String),
    Voice(ScoreVoice),
}

impl ScoreContent {
    fn matches(&self, staff: &str, voice: &str) -> bool {
        match self {
            Self::All => true,
            Self::Staff(selected) => selected == staff,
            Self::Voice(selected) => selected.staff == staff && selected.voice == voice,
        }
    }
}

pub struct ScorePart {
    pub name: String,
    pub voices: BTreeMap<ScoreVoice, BTreeSet<DrumSound>>,
}

impl ScorePart {
    pub fn drum_sounds(&self, content: &ScoreContent) -> BTreeSet<DrumSound> {
        self.voices
            .iter()
            .filter(|(voice, _)| content.matches(&voice.staff, &voice.voice))
            .flat_map(|(_, sounds)| sounds.iter().copied())
            .collect()
    }
}

pub struct MusicXmlFile {
    source: String,
    pub parts: Vec<ScorePart>,
}

impl MusicXmlFile {
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::from_source(read_musicxml(path)?)
    }

    fn from_source(source: String) -> Result<Self, String> {
        let xml = parse_xml(&source)?;
        let (parts, definitions) = score_parts(&xml)?;
        let parts = parts
            .into_iter()
            .map(|part| {
                let definition = part_definition(&definitions, part);
                let instruments = DrumInstruments::new(definition);
                let mut voices: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
                for note in part
                    .children()
                    .filter(|node| node.has_tag_name("measure"))
                    .flat_map(|measure| measure.children().filter(|node| node.has_tag_name("note")))
                {
                    let unpitched = child(note, "unpitched").is_some();
                    if child(note, "grace").is_some()
                        || child(note, "rest").is_some()
                        || (!unpitched && child(note, "pitch").is_none())
                    {
                        continue;
                    }
                    let (staff, voice) = note_voice(note);
                    let sounds = voices
                        .entry(ScoreVoice {
                            staff: staff.into(),
                            voice: voice.into(),
                        })
                        .or_default();
                    if unpitched {
                        sounds.insert(instruments.sound(instrument_id(note)));
                    }
                }
                ScorePart {
                    name: part_name(part, definition),
                    voices,
                }
            })
            .collect();
        Ok(Self { source, parts })
    }

    pub fn suggested_part(&self, part_names: &[&str]) -> Option<usize> {
        if self.parts.len() == 1 {
            return Some(0);
        }
        let mut matches = self.parts.iter().enumerate().filter_map(|(index, part)| {
            let name = part.name.to_lowercase();
            part_names
                .iter()
                .any(|hint| name.contains(hint))
                .then_some(index)
        });
        let selected = matches.next()?;
        matches.next().is_none().then_some(selected)
    }

    pub fn read_part(
        &self,
        resolution: u32,
        fallback_bpm: f32,
        part_index: usize,
        content: &ScoreContent,
    ) -> Result<MusicXmlScore, String> {
        parse_selected_part(&self.source, resolution, fallback_bpm, part_index, content)
    }
}

pub fn load_musicxml(
    path: &Path,
    resolution: u32,
    fallback_bpm: f32,
    part_names: &[&str],
) -> Result<MusicXmlScore, String> {
    let score = MusicXmlFile::open(path)?;
    let index = score
        .suggested_part(part_names)
        .ok_or("Hay varias partes en el MusicXML. Elige una parte de la partitura.")?;
    score.read_part(resolution, fallback_bpm, index, &ScoreContent::All)
}

fn read_musicxml(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|err| format!("No se pudo abrir la partitura: {err}"))?;
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mxl"))
    {
        let mut archive =
            zip::ZipArchive::new(file).map_err(|err| format!("MXL inválido: {err}"))?;
        let container = read_xml(
            archive
                .by_name("META-INF/container.xml")
                .map_err(|err| err.to_string())?,
        )?;
        let index = parse_xml(&container)?;
        let score_path = index
            .descendants()
            .find(|node| node.has_tag_name("rootfile"))
            .and_then(|node| node.attribute("full-path"))
            .ok_or("El MXL no declara una partitura.")?;
        let score = archive.by_name(score_path).map_err(|err| err.to_string())?;
        read_xml(score)
    } else {
        read_xml(file)
    }
}

fn read_xml(reader: impl Read) -> Result<String, String> {
    let mut text = String::new();
    reader
        .take(MAX_XML_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|err| format!("No se pudo leer el MusicXML en UTF-8: {err}"))?;
    if text.len() as u64 > MAX_XML_BYTES {
        return Err("La partitura supera el límite de 16 MiB.".into());
    }
    Ok(text)
}

fn parse_xml(text: &str) -> Result<Document<'_>, String> {
    // MusicXML exporters commonly include the standard DOCTYPE. External
    // entities are left unresolved, so parsing makes no network or file reads.
    Document::parse_with_options(
        text,
        ParsingOptions {
            allow_dtd: true,
            nodes_limit: 1_000_000,
            entity_resolver: None,
        },
    )
    .map_err(|err| format!("MusicXML inválido: {err}"))
}

fn child<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
    node.children().find(|child| child.has_tag_name(name))
}

fn text<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(node, name)
        .and_then(|child| child.text())
        .map(str::trim)
}

pub fn parse_musicxml(
    source: &str,
    resolution: u32,
    fallback_bpm: f32,
    part_names: &[&str],
) -> Result<MusicXmlScore, String> {
    let score = MusicXmlFile::from_source(source.to_owned())?;
    let index = score
        .suggested_part(part_names)
        .ok_or("Hay varias partes en el MusicXML. Elige una parte de la partitura.")?;
    score.read_part(resolution, fallback_bpm, index, &ScoreContent::All)
}

type PartDefinitions<'a, 'input> = HashMap<&'a str, Node<'a, 'input>>;

fn score_parts<'a, 'input>(
    xml: &'a Document<'input>,
) -> Result<(Vec<Node<'a, 'input>>, PartDefinitions<'a, 'input>), String> {
    let root = xml.root_element();
    if !root.has_tag_name("score-partwise") {
        return Err("Se necesita una partitura MusicXML score-partwise.".into());
    }
    let parts: Vec<_> = root
        .children()
        .filter(|node| node.has_tag_name("part"))
        .collect();
    if parts.is_empty() {
        return Err("El MusicXML no tiene partes.".into());
    }
    let definitions = child(root, "part-list")
        .into_iter()
        .flat_map(|node| node.children())
        .filter(|node| node.has_tag_name("score-part"))
        .filter_map(|node| Some((node.attribute("id")?, node)))
        .collect();
    Ok((parts, definitions))
}

fn part_definition<'a, 'input>(
    definitions: &PartDefinitions<'a, 'input>,
    part: Node<'a, 'input>,
) -> Option<Node<'a, 'input>> {
    definitions.get(part.attribute("id")?).copied()
}

fn part_name(part: Node<'_, '_>, definition: Option<Node<'_, '_>>) -> String {
    definition
        .and_then(|node| text(node, "part-name"))
        .filter(|name| !name.is_empty())
        .or_else(|| part.attribute("id"))
        .unwrap_or("Partitura")
        .to_owned()
}

fn note_voice<'a>(note: Node<'a, '_>) -> (&'a str, &'a str) {
    let value = |tag| {
        text(note, tag)
            .filter(|value| !value.is_empty())
            .unwrap_or("1")
    };
    (value("staff"), value("voice"))
}

fn instrument_id<'a>(note: Node<'a, '_>) -> &'a str {
    child(note, "instrument")
        .and_then(|item| item.attribute("id"))
        .unwrap_or("")
}

struct DrumInstruments<'a> {
    names: HashMap<&'a str, &'a str>,
    midi: HashMap<&'a str, u8>,
}

impl<'a> DrumInstruments<'a> {
    fn new(definition: Option<Node<'a, '_>>) -> Self {
        let entries = definition.into_iter().flat_map(|node| node.children());
        let names = entries
            .clone()
            .filter(|node| node.has_tag_name("score-instrument"))
            .filter_map(|node| Some((node.attribute("id")?, text(node, "instrument-name")?)))
            .collect();
        let midi = entries
            .filter(|node| node.has_tag_name("midi-instrument"))
            .filter_map(|node| {
                let midi = text(node, "midi-unpitched")?
                    .parse::<u8>()
                    .ok()?
                    .checked_sub(1)?;
                Some((node.attribute("id")?, midi))
            })
            .collect();
        Self { names, midi }
    }

    fn sound(&self, instrument: &str) -> DrumSound {
        classify_drum(
            self.names.get(instrument).copied(),
            self.midi.get(instrument).copied(),
        )
    }
}

#[derive(Default)]
struct ParsedPart {
    notes: Vec<ScoreNote>,
    tempos: BTreeMap<i64, BpmChange>,
    meters: BTreeMap<i64, TimeSignatureChange>,
    measure_lengths: Vec<f64>,
    end_tick: i64,
}

fn parse_selected_part(
    source: &str,
    resolution: u32,
    fallback_bpm: f32,
    part_index: usize,
    content: &ScoreContent,
) -> Result<MusicXmlScore, String> {
    if resolution == 0 {
        return Err("La resolución musical debe ser mayor que cero.".into());
    }
    let xml = parse_xml(source)?;
    let (parts, definitions) = score_parts(&xml)?;
    let part = *parts
        .get(part_index)
        .ok_or("Elige una parte de la partitura.")?;
    let definition = part_definition(&definitions, part);
    // Shared tempo and meter markings are often written only in the first part.
    let mut shared = if part_index == 0 {
        ParsedPart::default()
    } else {
        parse_part(parts[0], None, resolution, None, &[]).unwrap_or_default()
    };
    let parsed = parse_part(
        part,
        definition,
        resolution,
        Some(content),
        &shared.measure_lengths,
    )?;
    if parsed.notes.is_empty() {
        return Err("La parte seleccionada no contiene notas con duración.".into());
    }
    shared.tempos.extend(parsed.tempos);
    shared.meters.extend(parsed.meters);
    shared.tempos.entry(0).or_insert_with(|| BpmChange {
        tick: 0,
        bpm: if fallback_bpm.is_finite() && fallback_bpm >= 0.1 {
            fallback_bpm
        } else {
            120.0
        },
    });
    shared
        .meters
        .entry(0)
        .or_insert_with(|| default_time_signatures().remove(0));
    Ok(MusicXmlScore {
        part_name: part_name(part, definition),
        notes: parsed.notes,
        tempos: shared.tempos.into_values().collect(),
        meters: shared.meters.into_values().collect(),
        end_tick: parsed.end_tick,
    })
}

fn parse_part(
    part: Node<'_, '_>,
    definition: Option<Node<'_, '_>>,
    resolution: u32,
    content: Option<&ScoreContent>,
    shared_measure_lengths: &[f64],
) -> Result<ParsedPart, String> {
    let instruments = DrumInstruments::new(definition);
    // MusicXML may omit <staff> on upper-staff notes; their default is staff 1.
    // Keep legacy single-staff transcriptions distinct from a piano grand staff.
    let multiple_staves = part.descendants().any(|node| {
        (node.has_tag_name("staves") || node.has_tag_name("staff"))
            && node
                .text()
                .and_then(|value| value.parse::<u32>().ok())
                .is_some_and(|value| value > 1)
    });

    let mut notes: Vec<ScoreNote> = Vec::new();
    let mut ties = HashMap::new();
    let mut tempo_changes = BTreeMap::new();
    let mut meter_changes = BTreeMap::new();
    let mut measure_start = 0.0;
    let mut measure_lengths = Vec::new();
    let mut divisions = 1.0;
    let mut beat_length = None;
    let mut transpose = 0;
    let to_tick = |beats: f64| (beats * f64::from(resolution)).round() as i64;

    for (index, measure) in part
        .children()
        .filter(|node| node.has_tag_name("measure"))
        .enumerate()
    {
        let measure_number = index + 1;
        let invalid = || format!("Duración o posición inválida en el compás {measure_number}.");
        let mut cursor = 0.0;
        let mut furthest = 0.0_f64;
        let mut chord_start = None;
        for node in measure.children().filter(Node::is_element) {
            match node.tag_name().name() {
                "attributes" => {
                    if let Some(value) = text(node, "divisions") {
                        divisions = positive_number(value).ok_or_else(invalid)?;
                    }
                    if let Some(time) = child(node, "time") {
                        let numerator = text(time, "beats")
                            .and_then(|value| {
                                value
                                    .split('+')
                                    .map(|piece| piece.trim().parse::<u32>().ok())
                                    .try_fold(0_u32, |sum, piece| sum.checked_add(piece?))
                            })
                            .filter(|num| (1..=64).contains(num));
                        let denominator = text(time, "beat-type")
                            .and_then(|value| value.parse::<u32>().ok())
                            .filter(|num| num.is_power_of_two() && *num <= 64);
                        let (Some(numerator), Some(denominator)) = (numerator, denominator) else {
                            return Err(format!(
                                "Compás no compatible en el compás {measure_number}."
                            ));
                        };
                        beat_length = Some(f64::from(numerator) * 4.0 / f64::from(denominator));
                        let tick = to_tick(measure_start + cursor);
                        meter_changes.insert(
                            tick,
                            TimeSignatureChange {
                                tick,
                                numerator,
                                denominator_power: denominator.trailing_zeros(),
                            },
                        );
                    }
                    if let Some(change) = child(node, "transpose") {
                        let chromatic = text(change, "chromatic")
                            .and_then(|s| s.parse::<i32>().ok())
                            .unwrap_or(0);
                        let octaves = text(change, "octave-change")
                            .and_then(|s| s.parse::<i32>().ok())
                            .unwrap_or(0);
                        transpose = chromatic.saturating_add(octaves.saturating_mul(12));
                    }
                }
                "direction" | "sound" => {
                    if let Some(bpm) = direction_tempo(node) {
                        let offset = text(node, "offset")
                            .and_then(|s| s.parse::<f64>().ok())
                            .filter(|value| value.is_finite())
                            .unwrap_or(0.0)
                            / divisions;
                        let tick = to_tick(measure_start + cursor + offset).max(0);
                        tempo_changes.insert(tick, BpmChange { tick, bpm });
                    }
                }
                "forward" | "backup" => {
                    let beats = text(node, "duration")
                        .and_then(positive_number)
                        .ok_or_else(invalid)?
                        / divisions;
                    cursor = if node.has_tag_name("forward") {
                        cursor + beats
                    } else {
                        cursor - beats
                    };
                    if cursor < -1e-7 {
                        return Err(invalid());
                    }
                    cursor = cursor.max(0.0);
                    chord_start = None;
                }
                "note" => {
                    if child(node, "grace").is_some() {
                        continue;
                    }
                    let beats = text(node, "duration")
                        .and_then(positive_number)
                        .ok_or_else(invalid)?
                        / divisions;
                    let start = if child(node, "chord").is_some() {
                        chord_start.ok_or_else(invalid)?
                    } else {
                        let start = cursor;
                        chord_start = Some(start);
                        cursor += beats;
                        start
                    };
                    furthest = furthest.max(start + beats);
                    if child(node, "rest").is_some() {
                        continue;
                    }
                    let (staff, voice) = note_voice(node);
                    if !content.is_some_and(|content| content.matches(staff, voice)) {
                        continue;
                    }
                    let instrument = instrument_id(node);
                    let sound = if let Some(pitch) = child(node, "pitch") {
                        ScoreSound::Pitch(midi_pitch(pitch, transpose).ok_or_else(|| {
                            format!("Altura inválida en el compás {measure_number}.")
                        })?)
                    } else if child(node, "unpitched").is_some() {
                        ScoreSound::Drum(instruments.sound(instrument))
                    } else {
                        continue;
                    };
                    let tick = to_tick(measure_start + start);
                    let end = to_tick(measure_start + start + beats).max(tick.saturating_add(1));
                    let key = (voice, staff, instrument, sound);
                    let has_tie = |kind| {
                        node.children().any(|tag| {
                            tag.has_tag_name("tie") && tag.attribute("type") == Some(kind)
                        })
                    };
                    let previous: Option<usize> = if has_tie("stop") {
                        ties.remove(&key)
                    } else {
                        None
                    };
                    let index = match previous {
                        Some(i) if notes[i].end.abs_diff(tick) <= 1 => {
                            notes[i].end = notes[i].end.max(end);
                            i
                        }
                        _ => {
                            notes.push(ScoreNote {
                                start: tick,
                                end,
                                measure: measure_number,
                                sound,
                                staff: text(node, "staff")
                                    .and_then(|value| value.parse().ok())
                                    .or(multiple_staves.then_some(1)),
                            });
                            notes.len() - 1
                        }
                    };
                    if has_tie("start") {
                        ties.insert(key, index);
                    }
                }
                "barline" if child(node, "repeat").is_some() => {
                    return Err(
                        "Expande las repeticiones en el MusicXML antes de importarlo.".into(),
                    );
                }
                _ => {}
            }
            furthest = furthest.max(cursor);
        }
        let implicit = measure.attribute("implicit") == Some("yes");
        let length = if implicit && furthest > 0.0 {
            furthest
        } else {
            furthest.max(
                beat_length
                    .or_else(|| shared_measure_lengths.get(index).copied())
                    .unwrap_or(4.0),
            )
        };
        measure_lengths.push(length);
        measure_start += length;
    }
    notes.sort_by_key(|note| note.start);
    Ok(ParsedPart {
        notes,
        tempos: tempo_changes,
        meters: meter_changes,
        measure_lengths,
        end_tick: to_tick(measure_start),
    })
}

fn positive_number(value: &str) -> Option<f64> {
    value
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value > 0.0 && *value <= 1_000_000.0)
}

fn direction_tempo(direction: Node<'_, '_>) -> Option<f32> {
    let sound = if direction.has_tag_name("sound") {
        Some(direction)
    } else {
        child(direction, "sound")
    };
    let tempo = sound
        .and_then(|node| node.attribute("tempo"))
        .and_then(positive_number)
        .or_else(|| {
            let metronome = child(child(direction, "direction-type")?, "metronome")?;
            let value = positive_number(text(metronome, "per-minute")?)?;
            let unit = match text(metronome, "beat-unit")? {
                "whole" => 4.0,
                "half" => 2.0,
                "quarter" => 1.0,
                "eighth" => 0.5,
                "16th" => 0.25,
                _ => return None,
            };
            let dots = metronome
                .children()
                .filter(|node| node.has_tag_name("beat-unit-dot"))
                .count()
                .min(8);
            Some(value * unit * (2.0 - 0.5_f64.powi(dots as i32)))
        })?;
    (0.1..=1000.0).contains(&tempo).then_some(tempo as f32)
}

fn midi_pitch(pitch: Node<'_, '_>, transpose: i32) -> Option<u8> {
    let step = match text(pitch, "step")? {
        "C" => 0,
        "D" => 2,
        "E" => 4,
        "F" => 5,
        "G" => 7,
        "A" => 9,
        "B" => 11,
        _ => return None,
    };
    let octave = text(pitch, "octave")?.parse::<i32>().ok()?;
    let alter = text(pitch, "alter")
        .and_then(|s| s.parse::<f32>().ok())
        .filter(|alter| alter.is_finite())
        .unwrap_or(0.0)
        .round() as i32;
    let midi = octave
        .checked_add(1)?
        .checked_mul(12)?
        .checked_add(step)?
        .checked_add(alter)?
        .checked_add(transpose)?;
    (0..=127).contains(&midi).then_some(midi as u8)
}

fn classify_drum(name: Option<&str>, midi: Option<u8>) -> DrumSound {
    let name = name.unwrap_or("").to_lowercase();
    if name.contains("kick") || name.contains("bass drum") {
        return DrumSound::Kick;
    }
    if name.contains("snare") || name.contains("stick") {
        return DrumSound::Snare;
    }
    if name.contains("hat") {
        return DrumSound::HiHat;
    }
    if name.contains("tom") {
        return DrumSound::Tom;
    }
    match midi {
        Some(35 | 36) => DrumSound::Kick,
        Some(37..=40) => DrumSound::Snare,
        Some(42 | 44 | 46) => DrumSound::HiHat,
        Some(41 | 43 | 45 | 47 | 48 | 50) => DrumSound::Tom,
        _ => DrumSound::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_explicit_piano_staves_and_tied_notes() {
        let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
        <part id="P1"><measure number="1"><attributes><divisions>1</divisions><staves>2</staves></attributes>
        <note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><tie type="start"/></note>
        <backup><duration>4</duration></backup>
        <note><pitch><step>C</step><octave>3</octave></pitch><duration>4</duration><staff>2</staff></note></measure>
        <measure number="2"><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><tie type="stop"/><staff>1</staff></note>
        </measure></part></score-partwise>"#;
        let score = parse_musicxml(xml, 192, 120.0, &["piano"]).unwrap();
        assert_eq!(score.notes.len(), 2);
        assert_eq!((score.notes[0].staff, score.notes[0].end), (Some(1), 1536));
        assert_eq!(score.notes[1].staff, Some(2));
    }

    #[test]
    fn selects_a_part_staff_or_voice_with_the_shared_score_timing() {
        let xml = r#"<score-partwise>
            <part-list>
              <score-part id="P1"><part-name>Piano</part-name></score-part>
              <score-part id="P2"><part-name>Guitarra</part-name></score-part>
            </part-list>
            <part id="P1"><measure number="1">
              <attributes><divisions>1</divisions><time><beats>3</beats><beat-type>4</beat-type></time></attributes>
              <direction><sound tempo="145"/></direction>
              <note><rest/><duration>3</duration></note>
            </measure></part>
            <part id="P2">
              <measure number="1">
                <note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration></note>
                <note><pitch><step>E</step><octave>4</octave></pitch><duration>2</duration><voice>2</voice></note>
              </measure>
              <measure number="2">
                <note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration><staff>2</staff></note>
              </measure>
            </part>
          </score-partwise>"#;
        let file = MusicXmlFile::from_source(xml.into()).unwrap();
        assert_eq!(file.suggested_part(&["guitarra"]), Some(1));
        assert_eq!(file.parts[1].voices.len(), 3);

        let all = file.read_part(192, 120.0, 1, &ScoreContent::All).unwrap();
        assert_eq!(all.part_name, "Guitarra");
        assert_eq!(all.tempos[0].bpm, 145.0);
        assert_eq!(all.meters[0].numerator, 3);
        assert_eq!(all.notes.len(), 3);

        let staff = file
            .read_part(192, 120.0, 1, &ScoreContent::Staff("2".into()))
            .unwrap();
        assert_eq!(staff.notes.len(), 1);
        assert_eq!(
            (staff.notes[0].start, staff.notes[0].sound),
            (576, ScoreSound::Pitch(67))
        );

        let voice = ScoreContent::Voice(ScoreVoice {
            staff: "1".into(),
            voice: "2".into(),
        });
        let voice = file.read_part(192, 120.0, 1, &voice).unwrap();
        assert_eq!(voice.notes.len(), 1);
        assert_eq!(
            (voice.notes[0].start, voice.notes[0].sound),
            (192, ScoreSound::Pitch(64))
        );
    }

    #[test]
    fn reads_chords_voices_tuplets_ties_and_written_transposition() {
        let xml = r#"<!DOCTYPE score-partwise PUBLIC "-//Recordare//DTD MusicXML 4.0 Partwise//EN" "http://www.musicxml.org/dtds/partwise.dtd">
            <score-partwise><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
            <part id="P1">
              <measure number="1">
                <attributes><divisions>24</divisions><time><beats>3</beats><beat-type>4</beat-type></time>
                  <transpose><chromatic>0</chromatic><octave-change>-1</octave-change></transpose></attributes>
                <direction><sound tempo="130"/></direction>
                <note><pitch><step>C</step><octave>5</octave></pitch><duration>8</duration><voice>1</voice></note>
                <note><chord/><pitch><step>E</step><octave>5</octave></pitch><duration>8</duration><voice>1</voice></note>
                <note><pitch><step>F</step><octave>5</octave></pitch><duration>64</duration><tie type="start"/><voice>1</voice></note>
                <backup><duration>72</duration></backup>
                <forward><duration>24</duration></forward>
                <note><pitch><step>G</step><octave>4</octave></pitch><duration>48</duration><voice>2</voice></note>
              </measure>
              <measure number="2">
                <note><pitch><step>F</step><octave>5</octave></pitch><duration>72</duration><tie type="stop"/><voice>1</voice></note>
              </measure>
            </part></score-partwise>"#;
        let score = parse_musicxml(xml, 192, 120.0, &["piano"]).unwrap();
        assert_eq!(score.tempos[0].bpm, 130.0);
        assert_eq!(score.meters[0].numerator, 3);
        assert_eq!(score.end_tick, 1152);
        let notes: Vec<_> = score
            .notes
            .iter()
            .map(|n| (n.start, n.end, n.sound))
            .collect();
        assert_eq!(
            notes,
            vec![
                (0, 64, ScoreSound::Pitch(60)),
                (0, 64, ScoreSound::Pitch(64)),
                (64, 1152, ScoreSound::Pitch(65)),
                (192, 576, ScoreSound::Pitch(55)),
            ]
        );
    }
}
