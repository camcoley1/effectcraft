//! Comparing two frame folders with a tolerance, and ranking what differs.
//!
//! Pixels are compared premultiplied (colour under a transparent pixel does not count), channel by
//! channel; a pixel's difference is its largest channel difference. Differences up to the
//! tolerance count as equal (rounding, dithering, 8 against 16 bits). A frame's score is the mean,
//! over all its pixels, of how far each pixel is beyond the tolerance, in 8-bit levels: a frame
//! within tolerance scores 0, a 1% area off by 100 levels scores about 1.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use effectcraft_effects::fidelity::compare_frames;
use serde::{Deserialize, Serialize};

use crate::manifest::{self, FrameRecord, Manifest};
use crate::png::Frame;
use crate::{pins, png};

/// 8-bit levels per unit.
const LEVELS: f64 = 255.0;

/// What counts as a difference.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tolerance {
    /// The largest channel difference, in 8-bit levels, that still counts as equal.
    pub levels: f64,
}

impl Default for Tolerance {
    fn default() -> Self {
        Tolerance { levels: 2.0 }
    }
}

/// How two frames differ.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Diff {
    /// The largest channel difference, in 8-bit levels.
    pub max_levels: f64,
    /// The mean channel difference, in 8-bit levels.
    pub mean_levels: f64,
    /// The share of pixels beyond the tolerance (0 to 1).
    pub over_fraction: f64,
    /// The mean excess beyond the tolerance, in 8-bit levels; the ranking key.
    pub score: f64,
    /// The bounding box `[x0, y0, x1, y1]` of the pixels beyond the tolerance (exclusive end).
    pub over_box: Option<[u32; 4]>,
    /// Set when the frames have different sizes (then nothing else is measured).
    pub size_mismatch: Option<String>,
}

/// The difference of two frames under `tol`. The size check, the mean and the largest channel
/// difference are `effectcraft_effects::fidelity::compare_frames`'s; the tolerance, the share of
/// pixels beyond it and the score are added here.
pub fn diff(reference: &Frame, candidate: &Frame, tol: Tolerance) -> Diff {
    let (a, b) = (reference.premultiplied_image(), candidate.premultiplied_image());
    let base = match compare_frames(&b, &a) {
        Ok(s) => s,
        Err(e) => return Diff { score: f64::INFINITY, size_mismatch: Some(e), ..Diff::default() },
    };
    let (mut excess, mut over) = (0f64, 0usize);
    let mut bx: Option<[u32; 4]> = None;
    let w = a.width.max(1) as usize;
    for (i, (p, q)) in a.data.iter().zip(&b.data).enumerate() {
        let d = p.iter().zip(q).map(|(x, y)| f64::from((x - y).abs())).fold(0.0, f64::max) * LEVELS;
        if d > tol.levels {
            over += 1;
            excess += d - tol.levels;
            let (x, y) = ((i % w) as u32, (i / w) as u32);
            bx = Some(match bx {
                None => [x, y, x + 1, y + 1],
                Some(r) => [r[0].min(x), r[1].min(y), r[2].max(x + 1), r[3].max(y + 1)],
            });
        }
    }
    let px = base.compared_pixels.max(1) as f64;
    Diff {
        max_levels: f64::from(base.max_error) * LEVELS,
        mean_levels: base.mean_absolute_error * LEVELS,
        over_fraction: over as f64 / px,
        score: excess / px,
        over_box: bx,
        size_mismatch: None,
    }
}

/// One compared frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameDiff {
    pub path: String,
    pub file: String,
    pub comp: String,
    pub frame: i64,
    pub effects: Vec<String>,
    pub diff: Diff,
}

/// The frames of one effect key.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EffectSummary {
    pub effect: String,
    pub frames: usize,
    /// Frames with any pixel beyond the tolerance.
    pub over_tolerance: usize,
    pub worst_score: f64,
    pub mean_score: f64,
    pub worst_path: String,
}

/// The result of comparing a candidate folder with a reference folder.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub tolerance: Tolerance,
    pub reference_renderer: String,
    pub candidate_renderer: String,
    /// Every frame both folders hold, worst first.
    pub frames: Vec<FrameDiff>,
    /// Effects, worst first.
    pub by_effect: Vec<EffectSummary>,
    /// Frames only the candidate has (references still to be provided).
    pub missing_in_reference: Vec<String>,
    /// Frames only the reference has.
    pub missing_in_candidate: Vec<String>,
    /// Frames that could not be read or decoded, with why.
    pub unreadable: Vec<String>,
}

/// A frame folder: its pins and, when it has one, its manifest.
struct Side {
    dir: std::path::PathBuf,
    sums: BTreeMap<String, String>,
    manifest: Option<Manifest>,
}

impl Side {
    fn open(dir: &Path) -> Result<Side, String> {
        let sums = pins::read_sums(dir)?;
        let manifest = if dir.join(manifest::MANIFEST).exists() {
            let bytes = pins::read_pinned(dir, manifest::MANIFEST, &sums)?;
            Some(serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", dir.join(manifest::MANIFEST).display()))?)
        } else {
            None
        };
        Ok(Side { dir: dir.to_path_buf(), sums, manifest })
    }

    fn frames(&self) -> BTreeSet<String> {
        self.sums.keys().filter(|p| p.starts_with("frames/") && p.ends_with(".png")).cloned().collect()
    }

    fn record(&self, path: &str) -> Option<&FrameRecord> {
        self.manifest.as_ref()?.frames.iter().find(|f| f.path == path)
    }

    fn renderer(&self) -> String {
        self.manifest.as_ref().map(|m| m.renderer.clone()).unwrap_or_else(|| "unknown (no manifest)".to_string())
    }

    fn load(&self, path: &str) -> Result<Frame, String> {
        png::decode(&pins::read_pinned(&self.dir, path, &self.sums)?).map_err(|e| format!("{}: {path}: {e}", self.dir.display()))
    }
}

/// What a frame shows, from either manifest, else from its path.
fn describe(path: &str, a: &Side, b: &Side) -> FrameDiff {
    if let Some(r) = b.record(path).or_else(|| a.record(path)) {
        return FrameDiff {
            path: path.to_string(),
            file: r.file.clone(),
            comp: r.comp.clone(),
            frame: r.frame,
            effects: r.effects.clone(),
            diff: Diff::default(),
        };
    }
    let parts: Vec<&str> = path.split('/').collect();
    let frame = parts.last().and_then(|f| f.trim_start_matches('f').trim_end_matches(".png").parse().ok()).unwrap_or(-1);
    FrameDiff {
        path: path.to_string(),
        file: parts.get(1).unwrap_or(&"").to_string(),
        comp: parts.get(2).unwrap_or(&"").to_string(),
        frame,
        ..FrameDiff::default()
    }
}

fn summarize(frames: &[FrameDiff]) -> Vec<EffectSummary> {
    let mut by: BTreeMap<String, EffectSummary> = BTreeMap::new();
    for f in frames {
        let keys = if f.effects.is_empty() { vec![manifest::NO_EFFECT.to_string()] } else { f.effects.clone() };
        for k in keys {
            let e = by.entry(k.clone()).or_insert_with(|| EffectSummary { effect: k, worst_score: -1.0, ..EffectSummary::default() });
            e.frames += 1;
            e.over_tolerance += usize::from(f.diff.over_fraction > 0.0 || f.diff.size_mismatch.is_some());
            e.mean_score += f.diff.score;
            if f.diff.score > e.worst_score {
                e.worst_score = f.diff.score;
                e.worst_path = f.path.clone();
            }
        }
    }
    let mut v: Vec<EffectSummary> = by
        .into_values()
        .map(|mut e| {
            e.mean_score /= e.frames.max(1) as f64;
            e
        })
        .collect();
    v.sort_by(|a, b| b.worst_score.total_cmp(&a.worst_score).then_with(|| a.effect.cmp(&b.effect)));
    v
}

/// Compares every frame of `candidate` with the frame at the same path in `reference`.
///
/// # Errors
/// Either folder has no valid `SHA256SUMS`, or a manifest that does not match its pin. A single
/// frame that does not match its pin or does not decode is listed in [`Report::unreadable`].
pub fn compare_dirs(reference: &Path, candidate: &Path, tol: Tolerance) -> Result<Report, String> {
    let (a, b) = (Side::open(reference)?, Side::open(candidate)?);
    let (fa, fb) = (a.frames(), b.frames());
    let mut report = Report {
        tolerance: tol,
        reference_renderer: a.renderer(),
        candidate_renderer: b.renderer(),
        missing_in_reference: fb.difference(&fa).cloned().collect(),
        missing_in_candidate: fa.difference(&fb).cloned().collect(),
        ..Report::default()
    };
    for path in fa.intersection(&fb) {
        match (a.load(path), b.load(path)) {
            (Ok(x), Ok(y)) => {
                let mut d = describe(path, &a, &b);
                d.diff = diff(&x, &y, tol);
                report.frames.push(d);
            }
            (Err(e), _) | (_, Err(e)) => report.unreadable.push(e),
        }
    }
    report.frames.sort_by(|x, y| y.diff.score.total_cmp(&x.diff.score).then_with(|| x.path.cmp(&y.path)));
    report.by_effect = summarize(&report.frames);
    Ok(report)
}

fn score(s: f64) -> String {
    if s.is_finite() { format!("{s:.3}") } else { "size differs".to_string() }
}

/// The report as Markdown: totals, the `top` worst frames and every effect.
pub fn to_markdown(r: &Report, top: usize) -> String {
    let over = r.frames.iter().filter(|f| f.diff.over_fraction > 0.0 || f.diff.size_mismatch.is_some()).count();
    let mut s = format!(
        "# Frame comparison\n\nReference: {}. Candidate: {}. Tolerance: {} levels (8-bit) per channel, premultiplied.\n\n\
         Compared {} frames; {} beyond the tolerance. Missing in the reference: {}. Missing in the candidate: {}. Unreadable: {}.\n\n",
        r.reference_renderer,
        r.candidate_renderer,
        r.tolerance.levels,
        r.frames.len(),
        over,
        r.missing_in_reference.len(),
        r.missing_in_candidate.len(),
        r.unreadable.len()
    );
    s.push_str("## Worst frames\n\n| # | score | max | over % | file | comp | frame | effects |\n|---|---|---|---|---|---|---|---|\n");
    for (i, f) in r.frames.iter().take(top).enumerate() {
        s.push_str(&format!(
            "| {} | {} | {:.1} | {:.2} | {} | {} | {} | {} |\n",
            i + 1,
            score(f.diff.score),
            f.diff.max_levels,
            f.diff.over_fraction * 100.0,
            f.file,
            f.comp,
            f.frame,
            f.effects.join(", ")
        ));
    }
    s.push_str("\n## By effect\n\n| effect | frames | over tolerance | worst | mean | worst frame |\n|---|---|---|---|---|---|\n");
    for e in &r.by_effect {
        s.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} |\n",
            e.effect,
            e.frames,
            e.over_tolerance,
            score(e.worst_score),
            score(e.mean_score),
            e.worst_path
        ));
    }
    for (title, list) in
        [("Unreadable", &r.unreadable), ("Missing in the reference", &r.missing_in_reference), ("Missing in the candidate", &r.missing_in_candidate)]
    {
        if !list.is_empty() {
            s.push_str(&format!("\n## {title}\n\n"));
            for l in list {
                s.push_str(&format!("- {l}\n"));
            }
        }
    }
    s
}
