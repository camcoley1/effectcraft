//! Kinetic captions from a layer's speech (feature `sidecar`): `ai.captions`, Effect ▸ Kinetic
//! Captions from Audio.
//!
//! The layer's audio is read on the job's thread (the part of its source the layer shows, at
//! 16 kHz mono, at most [`MAX_AUDIO_SECONDS`]) into `audio.wav` in the job folder, and the AI
//! helper's `transcribe` job (craft-suite `sidecar/craft_ai/transcribe.py`) turns it into words
//! with times. The words become caption text layers, a few words each, that animate word by word
//! with EffectCraft's own text animators:
//!
//! | style | how the spoken word shows |
//! |---|---|
//! | `karaoke` | a Fill Color animator colours every word up to the one being spoken |
//! | `pop` | a Scale animator (Anchor Point Grouping: Word) enlarges the word being spoken |
//! | `boxed` | a filled rectangle (a shape layer parented to the caption) sits behind it |
//!
//! Each animator's Range Selector counts words (Units: Index, Based On: Words) and its Start and
//! End are hold keys at the words' times, so the captions follow the speech frame by frame and
//! stay editable like any other text animation. A text animator cannot draw a box behind a word,
//! so `boxed` keys the box's size and position from the caption's own text layout (the bundled
//! Inter faces lay out the same on every machine).
//!
//! Captions are placed inside a safe area: on a portrait (9:16) comp, the margins short-video apps
//! keep clear of their buttons and text (12 % of the height at the top, 22 % at the bottom, 10 %
//! of the width at each side); otherwise the title-safe area (10 % on every side). A caption too
//! wide for it is set smaller.
//!
//! ## Layer timing
//!
//! Word times are seconds of the source the layer shows; the layer's own timing maps them to the
//! comp ([`AudioSpan::comp_time`]):
//! - **trimmed** (in and out points inside the source): only the part shown is transcribed; a word
//!   that runs past the in or out point is cut at it;
//! - **offset** (start time moved, also before 0): followed exactly;
//! - **stretched** (any positive Time Stretch): the words stretch with the layer;
//! - **reversed** (a negative stretch, or the Backwards audio effect on the layer or on a layer of
//!   its precomp): refused, since reversed speech cannot be read;
//! - **time-remapped**: refused. EffectCraft plays a remapped layer's audio at its layer time, not
//!   at the remapped time, so captions could follow either the picture or the sound but not both.
//!   Turn Time Remapping off, or precompose the layer and caption the precomp.
//!
//! The job is one undo step ("Kinetic Captions"), cancellable at any point (also while the audio
//! is read), and refused when the audio layer or the comp changed while it ran (see the job
//! pattern in [`super`]). Results are bounded: the transcript file ([`MAX_TRANSCRIPT_BYTES`]),
//! the words ([`MAX_WORDS`]) and the caption layers ([`MAX_CAPTIONS`]); the reply says when
//! something was left out (`truncated`).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use effectcraft_keyframe::{Justify, Keyframe, TextDoc, Value as KV};
use effectcraft_project::build::{self, Ids};
use effectcraft_project::{Comp, ItemId, ItemKind, Layer, LayerId, LayerSource, Project};
use effectcraft_render::{ExprHost, FootageSource};
use effectcraft_time::{FrameRate, Tick};
use serde_json::{Value, json};

use super::{Fingerprint, JobSpec, Step, helper_ready, start_job};
use crate::commands::{CommandSpec, b_p, bad, has_layers, layer_p, str_p};
use crate::jobs::TaskCtl;
use crate::{EditorState, EngineError, Result, Session};

const CMD: &str = "ai.captions";

/// The sample rate of the audio sent to the helper (its own rate: it resamples anything else).
pub const RATE: u32 = 16_000;

/// The longest audio transcribed in one job.
pub const MAX_AUDIO_SECONDS: i64 = 3600;

/// The largest `transcript.json` read back.
pub const MAX_TRANSCRIPT_BYTES: u64 = 16 << 20;

/// The most words read from a transcript (and asked of the helper).
pub const MAX_WORDS: usize = 20_000;

/// The most caption layers one job makes.
pub const MAX_CAPTIONS: usize = 2_000;

/// The longest word kept (characters); longer ones are cut.
const MAX_WORD_CHARS: usize = 64;

/// Deepest precomp nesting searched for reversed audio.
const MAX_DEPTH: usize = 16;

/// How long a caption stays after its last word when nothing follows at once (seconds).
const LINGER_SECONDS: f64 = 0.5;

/// How the spoken word is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    Karaoke,
    Pop,
    Boxed,
}

impl Style {
    fn from_name(s: &str) -> Option<Style> {
        match s.trim().to_ascii_lowercase().as_str() {
            "karaoke" => Some(Style::Karaoke),
            "pop" => Some(Style::Pop),
            "boxed" => Some(Style::Boxed),
            _ => None,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Style::Karaoke => "karaoke",
            Style::Pop => "pop",
            Style::Boxed => "boxed",
        }
    }
}

/// Where in the safe area the captions sit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    Top,
    Middle,
    Bottom,
}

/// The caption options of one job (`ai.captions` parameters).
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub style: Style,
    pub anchor: Anchor,
    /// `true`: the 9:16 short-video margins; `false`: title safe.
    pub vertical: Option<bool>,
    /// Characters per line, and lines per caption.
    pub max_chars: usize,
    pub max_lines: usize,
    /// Longest caption, and the pause that starts a new one (seconds).
    pub max_seconds: f64,
    pub gap_seconds: f64,
    /// Font size in pixels (`None`: 4.5 % of the comp height).
    pub size: Option<f64>,
    pub color: [f32; 4],
    pub highlight: [f32; 4],
    pub box_color: [f32; 4],
    /// Scale of the spoken word in `pop` (percent).
    pub pop_scale: f64,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            style: Style::Karaoke,
            anchor: Anchor::Bottom,
            vertical: None,
            max_chars: 18,
            max_lines: 2,
            max_seconds: 3.0,
            gap_seconds: 0.6,
            size: None,
            color: [1.0, 1.0, 1.0, 1.0],
            highlight: [1.0, 214.0 / 255.0, 10.0 / 255.0, 1.0],
            box_color: [229.0 / 255.0, 57.0 / 255.0, 53.0 / 255.0, 1.0],
            pop_scale: 125.0,
        }
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: CMD,
        label: "Kinetic Captions from Audio",
        menu: &["Effect"],
        shortcut: None,
        alt_shortcuts: &[],
        params: "{comp?, layer? (default: the selected layer; footage or a precomp with sound), style?: karaoke|pop|boxed, position?: bottom|middle|top, safeArea?: auto|vertical|standard, maxChars? (8…60 per line), maxLines? (1…3), maxSeconds? (0.5…10), gapSeconds? (0.1…5), size? (px), color?, highlight?, boxColor? (#rrggbb[aa]), popScale? (100…300 %), model?, language?, initialPrompt?, wait?: bool} → {job} or (wait) {captions, words, layers, dropped, truncated, style}",
        enabled: |s| {
            helper_ready(s, "transcribe")?;
            has_layers(s)
        },
        run: captions,
        journal: true,
    }]
}

// ---------- parameters ----------

fn color_p(p: &Value, k: &str, default: [f32; 4]) -> Result<[f32; 4]> {
    let Some(v) = p.get(k).filter(|v| !v.is_null()) else { return Ok(default) };
    let hex = v.as_str().map(|s| s.trim().trim_start_matches('#')).filter(|h| (h.len() == 6 || h.len() == 8) && h.chars().all(|c| c.is_ascii_hexdigit()));
    let hex = hex.ok_or_else(|| bad(CMD, format!("`{k}` must be a colour #rrggbb or #rrggbbaa")))?;
    let byte = |i: usize| hex.get(i..i + 2).and_then(|b| u8::from_str_radix(b, 16).ok()).map(|b| f32::from(b) / 255.0);
    Ok([byte(0).unwrap_or(1.0), byte(2).unwrap_or(1.0), byte(4).unwrap_or(1.0), byte(6).unwrap_or(1.0)])
}

fn range_p(p: &Value, k: &str, lo: f64, hi: f64, default: f64) -> Result<f64> {
    match p.get(k).filter(|v| !v.is_null()) {
        None => Ok(default),
        Some(v) => v.as_f64().filter(|x| x.is_finite() && (lo..=hi).contains(x)).ok_or_else(|| bad(CMD, format!("`{k}` must be a number from {lo} to {hi}"))),
    }
}

/// The caption options in `p` (bad values are refused, not clamped).
pub fn options_p(p: &Value) -> Result<Options> {
    let d = Options::default();
    let style = match str_p(p, "style") {
        None => d.style,
        Some(s) => Style::from_name(s).ok_or_else(|| bad(CMD, "`style` must be karaoke, pop or boxed"))?,
    };
    let anchor = match str_p(p, "position").map(|s| s.trim().to_ascii_lowercase()) {
        None => d.anchor,
        Some(s) if s == "bottom" => Anchor::Bottom,
        Some(s) if s == "middle" => Anchor::Middle,
        Some(s) if s == "top" => Anchor::Top,
        Some(_) => return Err(bad(CMD, "`position` must be bottom, middle or top")),
    };
    let vertical = match str_p(p, "safeArea").map(|s| s.trim().to_ascii_lowercase()) {
        None => None,
        Some(s) if s == "auto" => None,
        Some(s) if s == "vertical" => Some(true),
        Some(s) if s == "standard" => Some(false),
        Some(_) => return Err(bad(CMD, "`safeArea` must be auto, vertical or standard")),
    };
    Ok(Options {
        style,
        anchor,
        vertical,
        max_chars: range_p(p, "maxChars", 8.0, 60.0, d.max_chars as f64)? as usize,
        max_lines: range_p(p, "maxLines", 1.0, 3.0, d.max_lines as f64)? as usize,
        max_seconds: range_p(p, "maxSeconds", 0.5, 10.0, d.max_seconds)?,
        gap_seconds: range_p(p, "gapSeconds", 0.1, 5.0, d.gap_seconds)?,
        size: match p.get("size").filter(|v| !v.is_null()) {
            None => None,
            Some(_) => Some(range_p(p, "size", 4.0, 1000.0, 72.0)?),
        },
        color: color_p(p, "color", d.color)?,
        highlight: color_p(p, "highlight", d.highlight)?,
        box_color: color_p(p, "boxColor", d.box_color)?,
        pop_scale: range_p(p, "popScale", 100.0, 300.0, d.pop_scale)?,
    })
}

/// The helper's own parameters: the model, language and prompt as given (checked lightly here,
/// fully by the helper), and the word cap.
fn helper_params(p: &Value) -> Result<Value> {
    let mut out = json!({"maxWords": MAX_WORDS});
    if let Some(m) = p.get("model").filter(|v| !v.is_null()) {
        let m = m.as_str().filter(|m| !m.is_empty() && m.len() <= 40 && m.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)));
        out["model"] = json!(m.ok_or_else(|| bad(CMD, "`model` must be a model name such as base.en"))?);
    }
    if let Some(l) = p.get("language").filter(|v| !v.is_null()) {
        let l = l.as_str().filter(|l| (2..=8).contains(&l.len()) && l.chars().all(|c| c.is_ascii_alphabetic() || c == '-'));
        out["language"] = json!(l.ok_or_else(|| bad(CMD, "`language` must be a language code such as en"))?);
    }
    if let Some(t) = p.get("initialPrompt").filter(|v| !v.is_null()) {
        let t = t.as_str().filter(|t| t.chars().count() <= 1000);
        out["initialPrompt"] = json!(t.ok_or_else(|| bad(CMD, "`initialPrompt` must be text of at most 1000 characters"))?);
    }
    Ok(out)
}

// ---------- the layer's audio ----------

/// What the layer plays its sound from.
#[derive(Clone, Debug)]
enum Source {
    Footage { item: ItemId, footage: Box<effectcraft_project::Footage> },
    Comp { item: ItemId },
}

/// The part of a layer's source that is transcribed, and how its times map to the comp.
#[derive(Clone, Debug)]
pub struct AudioSpan {
    source: Source,
    /// The layer as it was (its timing maps source time to comp time).
    layer: Layer,
    /// The first sample (at [`RATE`]) of the source that goes into the audio file.
    pub first_sample: i64,
    /// How many samples go into it.
    pub samples: u64,
    /// The comp time span the captions may use: the layer's visible span within the comp.
    pub visible: (Tick, Tick),
}

/// The tick at which source sample `i` (at [`RATE`]) begins: the earliest tick that selects it.
fn sample_tick(i: i64) -> Tick {
    let t = Tick::from_units(i, i64::from(RATE));
    if t.to_units_floor(i64::from(RATE)) < i { Tick(t.0.saturating_add(1)) } else { t }
}

/// Whether an audible layer of `comp` (or of a precomp inside it) plays its sound reversed.
fn reversed_inside(p: &Project, comp: ItemId, depth: usize) -> bool {
    let Some(c) = p.comp(comp) else { return false };
    if depth >= MAX_DEPTH {
        return false;
    }
    c.layers.iter().filter(|l| effectcraft_render::audio::audible(p, l)).any(|l| {
        l.effective_stretch() < 0.0
            || effectcraft_render::audio::plays_backwards(l)
            || matches!(l.source, LayerSource::Comp { item } if reversed_inside(p, item, depth + 1))
    })
}

impl AudioSpan {
    /// The span of layer `l` of `comp` to transcribe, or why its audio cannot be captioned.
    pub fn of(p: &Project, comp: &Comp, l: &Layer) -> std::result::Result<AudioSpan, String> {
        let name = &l.name;
        let (source, length) = match &l.source {
            LayerSource::Footage { item } => match p.item(*item).map(|i| &i.kind) {
                Some(ItemKind::Footage(f)) if f.has_audio => {
                    (Source::Footage { item: *item, footage: Box::new(f.clone()) }, f.duration.saturating_mul(i64::from(f.loop_count.max(1))))
                }
                _ => return Err(format!("layer `{name}` has no audio")),
            },
            LayerSource::Comp { item } => match p.comp(*item) {
                Some(c) if effectcraft_render::audio::comp_has_audio(p, *item) => (Source::Comp { item: *item }, c.duration),
                _ => return Err(format!("layer `{name}` has no audio")),
            },
            _ => return Err(format!("layer `{name}` has no audio: pick a footage or precomp layer with sound")),
        };
        if l.props.get("timeRemap").is_some() {
            return Err(format!(
                "layer `{name}` is time-remapped: EffectCraft plays its sound at layer time, so captions cannot follow both its picture and its sound. Turn Time Remapping off, or precompose the layer and caption the precomp"
            ));
        }
        if l.effective_stretch() < 0.0 {
            return Err(format!("layer `{name}` is time-reversed: reversed speech cannot be transcribed"));
        }
        if effectcraft_render::audio::plays_backwards(l) || matches!(&source, Source::Comp { item } if reversed_inside(p, *item, 0)) {
            return Err(format!("layer `{name}` plays its audio backwards (the Backwards effect or a reversed layer): reversed speech cannot be transcribed"));
        }
        let (a, b) = (l.in_point.max(Tick::ZERO), l.out_point.min(comp.duration));
        if b <= a {
            return Err(format!("layer `{name}` is not visible in the composition"));
        }
        let (s0, s1) = (l.layer_time(a).max(Tick::ZERO), l.layer_time(b).min(length));
        if s1 <= s0 {
            return Err(format!("layer `{name}` shows no part of its audio"));
        }
        if s1.saturating_sub(s0) > Tick::from_units(MAX_AUDIO_SECONDS, 1) {
            return Err(format!("layer `{name}` shows more than {} minutes of audio: trim it, or caption it in parts", MAX_AUDIO_SECONDS / 60));
        }
        let first_sample = s0.to_units_floor(i64::from(RATE));
        let last = s1.to_units_floor(i64::from(RATE)).max(first_sample + 1);
        let samples = u64::try_from(last - first_sample).unwrap_or(1);
        Ok(AudioSpan { source, layer: l.clone(), first_sample, samples, visible: (a, b) })
    }

    /// The comp time of `seconds` into the audio file.
    pub fn comp_time(&self, seconds: f64) -> Tick {
        let lt = sample_tick(self.first_sample).saturating_add(Tick::from_seconds_f64(seconds.max(0.0)));
        self.layer.comp_time(lt)
    }
}

/// What reads the audio on the job's thread.
struct AudioReader {
    project: Arc<Project>,
    footage: Arc<dyn FootageSource>,
    expr: Option<Arc<dyn ExprHost>>,
    span: AudioSpan,
}

impl AudioReader {
    /// `n` interleaved stereo samples of the source from sample `i`.
    fn read(&self, i: i64, n: usize) -> std::result::Result<Vec<f32>, String> {
        let t = sample_tick(i);
        match &self.span.source {
            Source::Footage { item, footage } => match self.footage.try_audio(*item, footage, t, n, RATE) {
                Ok(Some(v)) => Ok(v),
                Ok(None) => Err(format!("the audio of `{}` cannot be read", self.span.layer.name)),
                Err(e) => Err(format!("the audio of `{}` cannot be read: {e}", self.span.layer.name)),
            },
            Source::Comp { item } => Ok(effectcraft_render::audio::mix_comp(&self.project, self.footage.as_ref(), self.expr.as_deref(), *item, t, n, RATE)),
        }
    }

    /// Write the span as a 16-bit mono WAV file `audio.wav` in `dir`, a second at a time; stops
    /// when the task is cancelled.
    fn write_wav(&self, dir: &Path, ctl: &TaskCtl) -> std::result::Result<Vec<String>, String> {
        let path = dir.join("audio.wav");
        let fail = |e: std::io::Error| format!("cannot write the audio for the AI helper ({}): {e}", path.display());
        let file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(fail)?;
        let mut w = std::io::BufWriter::new(file);
        let total = self.span.samples;
        let bytes = u32::try_from(total.saturating_mul(2)).map_err(|_| "the audio is too long".to_string())?;
        w.write_all(&wav_header(bytes)).map_err(fail)?;
        ctl.message("Reading the layer's audio");
        let mut done = 0u64;
        while done < total {
            if !ctl.progress(done, total) {
                return Err(crate::render_queue::CANCELLED.to_string());
            }
            let n = (total - done).min(u64::from(RATE)) as usize;
            let i = self.span.first_sample.saturating_add(i64::try_from(done).unwrap_or(i64::MAX));
            let stereo = self.read(i, n)?;
            let mut out = Vec::with_capacity(n * 2);
            for k in 0..n {
                let l = stereo.get(k * 2).copied().unwrap_or(0.0);
                let r = stereo.get(k * 2 + 1).copied().unwrap_or(0.0);
                let m = ((l + r) * 0.5).clamp(-1.0, 1.0);
                let m = if m.is_finite() { m } else { 0.0 };
                out.extend_from_slice(&((m * 32767.0) as i16).to_le_bytes());
            }
            w.write_all(&out).map_err(fail)?;
            done += n as u64;
        }
        w.flush().map_err(fail)?;
        Ok(vec![path.to_string_lossy().into_owned()])
    }
}

/// A canonical 44-byte WAV header for 16-bit mono PCM at [`RATE`] with `data` bytes of samples.
fn wav_header(data: u32) -> [u8; 44] {
    let mut h = [0u8; 44];
    let mut put = |at: usize, b: &[u8]| {
        if let Some(d) = h.get_mut(at..at + b.len()) {
            d.copy_from_slice(b);
        }
    };
    put(0, b"RIFF");
    put(4, &data.saturating_add(36).to_le_bytes());
    put(8, b"WAVEfmt ");
    put(16, &16u32.to_le_bytes());
    put(20, &1u16.to_le_bytes());
    put(22, &1u16.to_le_bytes());
    put(24, &RATE.to_le_bytes());
    put(28, &(RATE * 2).to_le_bytes());
    put(32, &2u16.to_le_bytes());
    put(34, &16u16.to_le_bytes());
    put(36, b"data");
    put(40, &data.to_le_bytes());
    h
}

// ---------- the transcript ----------

/// One word of the transcript: text and seconds into the audio file.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

/// The words of `transcript.json` (at most [`MAX_TRANSCRIPT_BYTES`]), cleaned: control
/// characters dropped, blank words dropped, a word with spaces inside split into words sharing its
/// time, long words cut, times that are not numbers dropped, in time order, at most
/// [`MAX_WORDS`]. Returns the words and whether some were left out (the helper's own truncation
/// included).
pub fn parse_transcript(text: &str) -> std::result::Result<(Vec<Word>, bool), String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("transcript.json is not JSON: {e}"))?;
    let list = v.get("words").and_then(Value::as_array).ok_or("transcript.json has no `words` list")?;
    let mut truncated = v.get("truncated").and_then(Value::as_bool).unwrap_or(false);
    let mut words = Vec::new();
    for w in list {
        let (Some(t), Some(a), Some(b)) = (w.get("text").and_then(Value::as_str), w.get("start").and_then(Value::as_f64), w.get("end").and_then(Value::as_f64))
        else {
            continue;
        };
        if !a.is_finite() || !b.is_finite() {
            continue;
        }
        let (a, b) = (a.max(0.0), b.max(a.max(0.0)));
        let clean: String = t.chars().filter(|c| !c.is_control() || c.is_whitespace()).collect();
        let parts: Vec<&str> = clean.split_whitespace().collect();
        let n = parts.len() as f64;
        for (k, part) in parts.iter().enumerate() {
            if words.len() >= MAX_WORDS {
                truncated = true;
                break;
            }
            let (k0, k1) = (k as f64 / n, (k + 1) as f64 / n);
            words.push(Word { text: part.chars().take(MAX_WORD_CHARS).collect(), start: a + (b - a) * k0, end: a + (b - a) * k1 });
        }
    }
    words.sort_by(|x, y| x.start.total_cmp(&y.start));
    Ok((words, truncated))
}

fn read_transcript(files: &[PathBuf], dir: &Path) -> std::result::Result<Value, String> {
    let f = files.iter().find(|f| f.file_name().is_some_and(|n| n == "transcript.json")).ok_or("the AI helper's result has no transcript.json")?;
    let mut text = String::new();
    effectcraft_sidecar::open_result(f, dir, MAX_TRANSCRIPT_BYTES)
        .map_err(|e| e.to_string())?
        .take(MAX_TRANSCRIPT_BYTES)
        .read_to_string(&mut text)
        .map_err(|e| format!("transcript.json: {e}"))?;
    let (words, truncated) = parse_transcript(&text)?;
    Ok(json!({
        "words": words.iter().map(|w| json!([w.text, w.start, w.end])).collect::<Vec<_>>(),
        "truncated": truncated,
    }))
}

fn words_of(read: &Value) -> Vec<Word> {
    read.get("words")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|w| Some(Word { text: w.get(0)?.as_str()?.to_string(), start: w.get(1)?.as_f64()?, end: w.get(2)?.as_f64()? })).collect())
        .unwrap_or_default()
}

// ---------- timing ----------

/// One word on the comp's timeline: from `start` (a frame) to `end` (a later frame).
#[derive(Clone, Debug, PartialEq)]
pub struct TimedWord {
    pub text: String,
    pub start: Tick,
    pub end: Tick,
}

/// The words in comp time, on the nearest frames of `rate`, inside the span `visible`: a word
/// that ends before it or starts after it is dropped (counted in the second value), one across
/// its edge is cut at the edge. Every word lasts at least a frame. Words never start before the
/// one before them; words spoken faster than the frame rate share a frame (karaoke then colours
/// them together, and pop shows the later one), so captions never drift from the speech.
pub fn comp_words(span: &AudioSpan, words: &[Word], rate: FrameRate) -> (Vec<TimedWord>, usize) {
    let fd = rate.frame_duration().max(Tick(1));
    let (a, b) = span.visible;
    // the first frame inside the span, and the last one that starts inside it
    let first = {
        let f = rate.snap(a);
        if f < a { f.saturating_add(fd) } else { f }
    };
    let last = rate.snap(b.saturating_sub(Tick(1)));
    let mut out: Vec<TimedWord> = Vec::new();
    let mut dropped = 0;
    for w in words {
        let (s, e) = (span.comp_time(w.start), span.comp_time(w.end));
        if e <= a || s >= b || last < first {
            dropped += 1;
            continue;
        }
        let mut s = rate.snap_nearest(s).clamp(first, last);
        if let Some(prev) = out.last() {
            s = s.max(prev.start);
        }
        let e = rate.snap_nearest(e).clamp(s.saturating_add(fd), last.saturating_add(fd));
        out.push(TimedWord { text: w.text.clone(), start: s, end: e });
    }
    (out, dropped)
}

/// One caption: its words (split into lines) and when it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Caption {
    pub words: Vec<TimedWord>,
    /// Word counts per line.
    pub lines: Vec<usize>,
    pub in_point: Tick,
    pub out_point: Tick,
}

impl Caption {
    /// The caption's text: words joined by `space`, lines by line breaks.
    pub fn text(&self, space: char) -> String {
        let mut out = String::new();
        let mut k = 0;
        for (li, n) in self.lines.iter().enumerate() {
            if li > 0 {
                out.push('\n');
            }
            for (j, w) in self.words.iter().skip(k).take(*n).enumerate() {
                if j > 0 {
                    out.push(space);
                }
                out.push_str(&w.text);
            }
            k += n;
        }
        out
    }
}

fn ends_sentence(w: &str) -> bool {
    w.ends_with(['.', '?', '!', ';'])
}

/// Greedy lines of at most `max_chars` (a longer word gets a line of its own).
fn line_counts(words: &[TimedWord], max_chars: usize) -> Vec<usize> {
    let mut lines = Vec::new();
    let (mut n, mut chars) = (0usize, 0usize);
    for w in words {
        let len = w.text.chars().count();
        if n > 0 && chars + 1 + len > max_chars {
            lines.push(n);
            (n, chars) = (0, 0);
        }
        chars += if n > 0 { 1 + len } else { len };
        n += 1;
    }
    if n > 0 {
        lines.push(n);
    }
    lines
}

/// Group the words into captions: a new caption starts after a pause of `gap_seconds`, after the
/// end of a sentence, when the words would need more than `max_lines` lines of `max_chars`, or
/// when the caption would last longer than `max_seconds`. A caption shows from its first word until
/// the next caption starts, at most [`LINGER_SECONDS`] after its last word, and never past `end`.
/// At most [`MAX_CAPTIONS`]; the second value says whether words were left out.
pub fn group(words: Vec<TimedWord>, o: &Options, rate: FrameRate, end: Tick) -> (Vec<Caption>, bool) {
    let gap = Tick::from_seconds_f64(o.gap_seconds);
    let longest = Tick::from_seconds_f64(o.max_seconds);
    let mut groups: Vec<Vec<TimedWord>> = Vec::new();
    let mut cur: Vec<TimedWord> = Vec::new();
    for w in words {
        // words that share a frame stay in one caption, so captions never start together
        let breaks = cur.first().is_some_and(|first| {
            let prev = cur.last().unwrap_or(first);
            if w.start <= first.start {
                return false;
            }
            let mut trial: Vec<TimedWord> = cur.clone();
            trial.push(w.clone());
            w.start.saturating_sub(prev.end) >= gap
                || ends_sentence(&prev.text)
                || line_counts(&trial, o.max_chars).len() > o.max_lines
                || w.end.saturating_sub(first.start) > longest
        });
        if breaks {
            groups.push(std::mem::take(&mut cur));
        }
        cur.push(w);
    }
    if !cur.is_empty() {
        groups.push(cur);
    }
    let truncated = groups.len() > MAX_CAPTIONS;
    groups.truncate(MAX_CAPTIONS);
    let fd = rate.frame_duration().max(Tick(1));
    let linger = Tick::from_seconds_f64(LINGER_SECONDS);
    let starts: Vec<Tick> = groups.iter().filter_map(|g| g.first().map(|w| w.start)).collect();
    let mut out = Vec::with_capacity(groups.len());
    for (i, g) in groups.into_iter().enumerate() {
        let (Some(first), Some(last)) = (g.first(), g.last()) else { continue };
        let in_point = first.start;
        let mut out_point = last.end.saturating_add(linger).min(end).max(last.end.min(end));
        if let Some(next) = starts.get(i + 1) {
            out_point = out_point.min(*next);
        }
        // a later caption starts at least a frame after this one
        let out_point = out_point.max(in_point.saturating_add(fd));
        let lines = line_counts(&g, o.max_chars);
        out.push(Caption { words: g, lines, in_point, out_point });
    }
    (out, truncated)
}

// ---------- layout ----------

/// The safe area of a `w` × `h` comp: (left, top, right, bottom) in comp pixels.
pub fn safe_area(w: f64, h: f64, vertical: Option<bool>) -> [f64; 4] {
    if vertical.unwrap_or(h > w) { [0.10 * w, 0.12 * h, 0.90 * w, 0.78 * h] } else { [0.10 * w, 0.10 * h, 0.90 * w, 0.90 * h] }
}

/// The bounds (x0, y0, x1, y1) of `doc` in layer space, from its line boxes.
fn text_bounds(doc: &TextDoc) -> Option<[f64; 4]> {
    let lay = effectcraft_text::layout_doc(doc);
    let n = doc.text.chars().count();
    let mut b: Option<[f64; 4]> = None;
    for q in lay.selection_quads(0, n) {
        for p in q {
            let r = b.get_or_insert([p.x, p.y, p.x, p.y]);
            *r = [r[0].min(p.x), r[1].min(p.y), r[2].max(p.x), r[3].max(p.y)];
        }
    }
    b.filter(|r| r.iter().all(|v| v.is_finite()) && r[2] > r[0] && r[3] > r[1])
}

/// The bounds of characters `a..b` of a laid-out text in layer space.
fn char_bounds(lay: &effectcraft_text::TextLayout, a: usize, b: usize) -> Option<[f64; 4]> {
    let mut r: Option<[f64; 4]> = None;
    for q in lay.selection_quads(a, b) {
        for p in q {
            let v = r.get_or_insert([p.x, p.y, p.x, p.y]);
            *v = [v[0].min(p.x), v[1].min(p.y), v[2].max(p.x), v[3].max(p.y)];
        }
    }
    r.filter(|v| v.iter().all(|x| x.is_finite()) && v[2] > v[0])
}

/// The caption's Source Text: centred bold Inter of `size` px with a dark outline.
fn caption_doc(text: String, size: f64, color: [f32; 4]) -> TextDoc {
    TextDoc {
        text,
        font: "Inter".into(),
        style: "Bold".into(),
        size,
        fill: color,
        stroke: [0.0, 0.0, 0.0, 1.0],
        stroke_width: (size * 0.08).max(1.0),
        apply_stroke: true,
        stroke_over_fill: false,
        justify: Justify::Center,
        ..Default::default()
    }
}

/// Characters `a..b` of each word (run without white space) of `text`.
fn word_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start = None;
    for (ci, ch) in text.chars().chain(std::iter::once(' ')).enumerate() {
        match (ch.is_whitespace(), start) {
            (false, None) => start = Some(ci),
            (true, Some(a)) => {
                spans.push((a, ci));
                start = None;
            }
            _ => {}
        }
    }
    spans
}

/// How much wider than its layout the caption can get: in `pop`, the widest word grows by the pop
/// scale (half on each side).
fn pop_room(doc: &TextDoc, o: &Options) -> f64 {
    if o.style != Style::Pop {
        return 0.0;
    }
    let lay = effectcraft_text::layout_doc(doc);
    let widest = word_spans(&doc.text).into_iter().filter_map(|(a, b)| char_bounds(&lay, a, b)).map(|r| r[2] - r[0]).fold(0.0, f64::max);
    widest * (o.pop_scale / 100.0 - 1.0).max(0.0)
}

/// The caption's document, set small enough to fit `safe` (with room for a popped word), and the
/// layer position that puts it at the anchor inside `safe`. `None` when it cannot be laid out.
fn place(text: String, o: &Options, comp_h: f64, safe: [f64; 4]) -> Option<(TextDoc, [f64; 2])> {
    let size = o.size.unwrap_or(0.045 * comp_h).max(4.0);
    let width = safe[2] - safe[0];
    let mut doc = caption_doc(text, size, o.color);
    let mut b = text_bounds(&doc)?;
    let wide = b[2] - b[0] + pop_room(&doc, o);
    if wide > width {
        doc = caption_doc(std::mem::take(&mut doc.text), (size * width / wide * 0.98).max(1.0), o.color);
        b = text_bounds(&doc)?;
    }
    let x = (safe[0] + safe[2]) / 2.0 - (b[0] + b[2]) / 2.0;
    let y = match o.anchor {
        Anchor::Top => safe[1] - b[1],
        Anchor::Middle => (safe[1] + safe[3]) / 2.0 - (b[1] + b[3]) / 2.0,
        Anchor::Bottom => safe[3] - b[3],
    };
    Some((doc, [x, y]))
}

// ---------- layers ----------

/// Hold keys `values` at `times` (layer time) on property `path` of `g`.
fn hold_keys(g: &mut effectcraft_project::PropGroup, path: &str, keys: Vec<(Tick, KV)>) -> Result<()> {
    let pr = g.prop_mut(path).ok_or_else(|| EngineError::Other(format!("the caption has no {path}")))?;
    if let Some((_, v)) = keys.first() {
        pr.value = v.clone();
    }
    pr.keys = keys.into_iter().map(|(t, v)| Keyframe::new(t, v).hold()).collect();
    Ok(())
}

/// A text animator `name` with property `kind` set to `value`, whose selector picks words by
/// index; returns it for its selector keys to be set.
fn word_animator(ids: &mut Ids, name: &str, kind: &str, value: KV) -> effectcraft_project::PropGroup {
    let mut props = build::text_anim_props(ids, kind, false);
    if let Some(p) = props.iter_mut().find(|p| p.match_id == kind) {
        p.value = value;
    }
    let mut g = build::text_animator(ids, name, props);
    if let Some(sel) = g.prop_mut("selectors/#1/advanced/units") {
        sel.value = KV::Enum(1);
    }
    if let Some(sel) = g.prop_mut("selectors/#1/advanced/basedOn") {
        sel.value = KV::Enum(2);
    }
    if let Some(sel) = g.prop_mut("selectors/#1/advanced/smoothness") {
        sel.value = KV::Scalar(0.0);
    }
    g
}

/// The selector's (start, end) word indices over time: karaoke selects every word spoken so far,
/// pop the word being spoken (nothing in the pauses between words).
fn selector_keys(c: &Caption, karaoke: bool) -> (Vec<(Tick, KV)>, Vec<(Tick, KV)>) {
    let (mut s, mut e) = (vec![(c.in_point, KV::Scalar(0.0))], vec![(c.in_point, KV::Scalar(0.0))]);
    let mut put = |t: Tick, a: f64, b: f64| {
        if s.last().is_some_and(|(lt, _)| *lt == t) {
            s.pop();
            e.pop();
        }
        s.push((t, KV::Scalar(a)));
        e.push((t, KV::Scalar(b)));
    };
    for (k, w) in c.words.iter().enumerate() {
        let k = k as f64;
        put(w.start, if karaoke { 0.0 } else { k }, k + 1.0);
        let next = c.words.get(k as usize + 1).map(|n| n.start);
        if !karaoke && next.is_none_or(|n| n > w.end) && w.end < c.out_point {
            put(w.end, 0.0, 0.0);
        }
    }
    (s, e)
}

/// The box keys (size, position in the caption's layer space) per word, empty in the pauses.
fn box_keys(c: &Caption, doc: &TextDoc, pad: f64) -> (Vec<(Tick, KV)>, Vec<(Tick, KV)>) {
    let spans = word_spans(&doc.text);
    let lay = effectcraft_text::layout_doc(doc);
    let none = (KV::Vec2([0.0, 0.0]), KV::Vec2([0.0, 0.0]));
    let (mut size, mut pos) = (vec![(c.in_point, none.0.clone())], vec![(c.in_point, none.1.clone())]);
    let mut put = |t: Tick, sz: KV, p: KV| {
        if size.last().is_some_and(|(lt, _)| *lt == t) {
            size.pop();
            pos.pop();
        }
        size.push((t, sz));
        pos.push((t, p));
    };
    for (k, w) in c.words.iter().enumerate() {
        if let Some(b) = spans.get(k).and_then(|(a, z)| char_bounds(&lay, *a, *z)) {
            put(w.start, KV::Vec2([b[2] - b[0] + 2.0 * pad, b[3] - b[1]]), KV::Vec2([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]));
        }
        let next = c.words.get(k + 1).map(|n| n.start);
        if next.is_none_or(|n| n > w.end) && w.end < c.out_point {
            put(w.end, none.0.clone(), none.1.clone());
        }
    }
    (size, pos)
}

/// The layers of one caption: its text layer and, for `boxed`, the box layer below it.
fn caption_layers(proj: &mut Project, comp: &Comp, c: &Caption, n: usize, o: &Options, safe: [f64; 4]) -> Result<Vec<Layer>> {
    // a popped word grows over the gaps beside it: en spaces keep most words clear of their
    // neighbours (a long word can still touch them)
    let space = if o.style == Style::Pop { '\u{2002}' } else { ' ' };
    let (doc, pos) = place(c.text(space), o, f64::from(comp.height), safe).ok_or_else(|| EngineError::Other("a caption could not be laid out".into()))?;
    let name = format!("Caption {n}");
    let mut l = build::layer(proj, comp, &name, LayerSource::Text, (comp.width, comp.height), None);
    l.name_follows_text = Some(false);
    l.start_time = Tick::ZERO;
    l.in_point = c.in_point;
    l.out_point = c.out_point;
    l.comment = "Kinetic Captions".into();
    if let Some(pr) = l.props.prop_mut("text/sourceText") {
        pr.value = KV::Text(Box::new(doc.clone()));
    }
    if let Some(pr) = l.props.prop_mut("transform/position") {
        pr.value = KV::Vec3([pos[0], pos[1], 0.0]);
    }
    let mut next = proj.next_id;
    let mut ids = Ids(&mut next);
    let mut out = Vec::new();
    match o.style {
        Style::Karaoke | Style::Pop => {
            let karaoke = o.style == Style::Karaoke;
            let mut a = if karaoke {
                let [r, g, b, al] = o.highlight;
                word_animator(&mut ids, "Karaoke", "fillColor", KV::Color([f64::from(r), f64::from(g), f64::from(b), f64::from(al)]))
            } else {
                word_animator(&mut ids, "Word Pop", "scale", KV::Vec3([o.pop_scale, o.pop_scale, 100.0]))
            };
            let (s, e) = selector_keys(c, karaoke);
            hold_keys(&mut a, "selectors/#1/start", s)?;
            hold_keys(&mut a, "selectors/#1/end", e)?;
            if !karaoke && let Some(pr) = l.props.prop_mut("text/moreOptions/anchorGrouping") {
                // scale each word about its own centre
                pr.value = KV::Enum(1);
            }
            l.props.group_mut("text/animators").ok_or_else(|| EngineError::Other("the caption has no Animators group".into()))?.children.push(a.into());
            proj.next_id = next;
            out.push(l);
        }
        Style::Boxed => {
            let pad = doc.size * 0.18;
            let (size, posk) = box_keys(c, &doc, pad);
            let [r, g, b, al] = o.box_color;
            let mut rect = build::shape_rect(&mut ids, [0.0, 0.0], [0.0, 0.0], doc.size * 0.15);
            hold_keys(&mut rect, "size", size)?;
            hold_keys(&mut rect, "position", posk)?;
            let fill = build::shape_fill(&mut ids, [f64::from(r), f64::from(g), f64::from(b), f64::from(al)]);
            let grp = build::shape_group(&mut ids, "Box", vec![rect, fill]);
            proj.next_id = next;
            let mut bx = build::layer(proj, comp, &format!("{name} Box"), LayerSource::Shape, (comp.width, comp.height), None);
            bx.start_time = Tick::ZERO;
            bx.in_point = c.in_point;
            bx.out_point = c.out_point;
            bx.parent = Some(l.id);
            bx.comment = "Kinetic Captions".into();
            if let Some(pr) = bx.props.prop_mut("transform/position") {
                pr.value = KV::Vec3([0.0, 0.0, 0.0]);
            }
            bx.props.group_mut("contents").ok_or_else(|| EngineError::Other("the box has no Contents group".into()))?.children.push(grp.into());
            out.push(l);
            out.push(bx);
        }
    }
    Ok(out)
}

/// The settings the captions are built from, captured when the job starts.
struct Plan {
    span: AudioSpan,
    options: Options,
    comp: ItemId,
}

/// The apply step: every caption layer, inserted above the audio layer, the captions selected.
fn apply(plan: Plan, fp: &Fingerprint, read: Value) -> Result<(Vec<Step>, Value)> {
    let (w, h, _, rate, duration) = fp.settings;
    let words = words_of(&read);
    let (timed, dropped) = comp_words(&plan.span, &words, rate);
    let count = timed.len();
    if timed.is_empty() {
        let why = if words.is_empty() { "no speech was found in the layer's audio" } else { "no words fall inside the layer's visible span" };
        return Err(EngineError::Other(format!("{why}; nothing was changed")));
    }
    let (caps, cut) = group(timed, &plan.options, rate, plan.span.visible.1.min(duration));
    let truncated = cut || read.get("truncated").and_then(Value::as_bool).unwrap_or(false);
    let safe = safe_area(f64::from(w), f64::from(h), plan.options.vertical);
    let (cid, audio) = (plan.comp, plan.span.layer.id);
    let options = plan.options.clone();
    let ncaps = caps.len();
    let step: Step = Box::new(move |p: &mut Project, st: &mut EditorState| {
        let comp = p.comp(cid).ok_or(EngineError::NoComp)?.clone();
        let mut layers = Vec::new();
        for (i, c) in caps.iter().enumerate() {
            layers.extend(caption_layers(p, &comp, c, i + 1, &options, safe)?);
        }
        let ids: Vec<LayerId> = layers.iter().filter(|l| matches!(l.source, LayerSource::Text)).map(|l| l.id).collect();
        let c = p.comp_mut(cid).ok_or(EngineError::NoComp)?;
        let at = c.layers.iter().position(|l| l.id == audio).unwrap_or(0);
        for (k, l) in layers.into_iter().enumerate() {
            c.layers.insert(at + k, l);
        }
        st.selected_layers = ids;
        st.selected_props.clear();
        st.selected_keys.clear();
        Ok(())
    });
    let summary = json!({"captions": ncaps, "words": count, "dropped": dropped, "truncated": truncated, "style": plan.options.style.name()});
    Ok((vec![step], summary))
}

// ---------- the command ----------

fn captions(s: &mut Session, p: &Value) -> Result<Value> {
    let (cid, lid) = layer_p(s, p, CMD)?;
    let options = options_p(p)?;
    let params = helper_params(p)?;
    let comp = s.project.comp(cid).ok_or(EngineError::NoComp)?;
    let layer = comp.layer(lid).ok_or_else(|| bad(CMD, "no such layer"))?;
    let span = AudioSpan::of(&s.project, comp, layer).map_err(|why| EngineError::Other(format!("Kinetic Captions: {why}")))?;
    let reader = AudioReader { project: s.project.clone(), footage: s.footage.clone(), expr: s.expr.clone(), span: span.clone() };
    let plan = Plan { span, options, comp: cid };
    let wait = b_p(p, "wait").unwrap_or(false);
    let spec = JobSpec {
        kind: "transcribe",
        label: "Kinetic Captions",
        comp: cid,
        layers: &[lid],
        params,
        read: Box::new(read_transcript),
        apply: Box::new(move |fp, read| apply(plan, fp, read)),
        prepare: Some(Box::new(move |dir, ctl| reader.write_wav(dir, ctl))),
    };
    let mut r = start_job(s, spec, wait)?;
    if r.get("captions").is_some() {
        // waited for: the new caption layers are the selection
        r["layers"] = json!(s.state.selected_layers.iter().map(|l| l.0).collect::<Vec<_>>());
    }
    Ok(r)
}

#[cfg(test)]
#[path = "captions_tests.rs"]
mod tests;
