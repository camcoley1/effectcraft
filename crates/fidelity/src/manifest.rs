//! What a frame folder holds: `manifest.json` (the files, compositions and frames rendered and the
//! effects each frame shows) and `by-effect.json` (the frames of each effect).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The name of the manifest inside a frame folder.
pub const MANIFEST: &str = "manifest.json";
/// The name of the per-effect index inside a frame folder.
pub const BY_EFFECT: &str = "by-effect.json";
/// The name of the list of frames a reference renderer has to provide.
pub const NEEDED: &str = "references-needed.csv";
/// The effect key of frames whose composition applies no effect.
pub const NO_EFFECT: &str = "(no effect)";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    /// 1.
    pub format: u32,
    /// The program and version that wrote the folder.
    pub tool: String,
    /// What rendered the frames (`EffectCraft CPU`, or for references the program that made them).
    pub renderer: String,
    /// Render scale (1 is full resolution).
    pub scale: f64,
    /// The corpus commit the projects came from, when known.
    pub corpus_commit: Option<String>,
    pub files: Vec<FileRecord>,
    pub frames: Vec<FrameRecord>,
}

/// One project file of the corpus.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileRecord {
    /// The file name inside the corpus folder.
    pub file: String,
    pub sha256: String,
    /// Compositions rendered.
    pub comps: usize,
    /// What the importer reported as not carried over (its report's `losses`), which explains
    /// some differences before any renderer is involved.
    #[serde(default)]
    pub losses: serde_json::Value,
    /// Why the file could not be imported or rendered.
    #[serde(default)]
    pub error: Option<String>,
}

/// One stored frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameRecord {
    /// The PNG, relative to the folder: `frames/<file stem>/<composition>/f<frame>.png`.
    pub path: String,
    pub file: String,
    /// The composition's name as in the project.
    pub comp: String,
    /// Frame number from the start of the composition (0 is its first frame).
    pub frame: i64,
    /// The frame's time in seconds from the start of the composition.
    pub seconds: f64,
    pub width: u32,
    pub height: u32,
    /// Match names of the enabled effects on the composition's layers (not those inside nested
    /// compositions, which have their own frames), sorted; empty when there are none.
    pub effects: Vec<String>,
    pub sha256: String,
}

impl FrameRecord {
    /// The keys this frame is indexed under in `by-effect.json`.
    pub fn effect_keys(&self) -> Vec<String> {
        if self.effects.is_empty() { vec![NO_EFFECT.to_string()] } else { self.effects.clone() }
    }
}

/// Effect key to the paths of the frames that show it.
pub fn by_effect(frames: &[FrameRecord]) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for f in frames {
        for k in f.effect_keys() {
            out.entry(k).or_default().push(f.path.clone());
        }
    }
    out
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

/// The frames a reference renderer has to provide, as CSV: where each goes and which composition
/// and time it shows.
pub fn needed_csv(frames: &[FrameRecord]) -> String {
    let mut out = String::from("path,file,comp,frame,seconds,width,height,effects\n");
    for f in frames {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{}\n",
            csv_field(&f.path),
            csv_field(&f.file),
            csv_field(&f.comp),
            f.frame,
            f.seconds,
            f.width,
            f.height,
            csv_field(&f.effects.join(" "))
        ));
    }
    out
}
