//! Rendering the corpus: every composition of every project, sample frames on the CPU.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use effectcraft_engine::Session;
use effectcraft_engine::render::RenderOpts;
use effectcraft_project::props::Node;
use effectcraft_project::{Comp, ItemId, Project};
use effectcraft_time::Tick;
use serde_json::{Value, json};

use crate::manifest::{self, FileRecord, FrameRecord, Manifest};
use crate::{pins, png};

/// What to render of each composition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    /// Frames per composition, spread evenly from its first to its last frame.
    pub samples: usize,
    /// Render scale (1 is full resolution).
    pub scale: f64,
}

impl Default for Plan {
    fn default() -> Self {
        Plan { samples: 3, scale: 1.0 }
    }
}

/// `samples` frame numbers spread evenly over `0..count`, the first and the last included, without
/// repeats; frame 0 alone for an empty or one-frame composition.
pub fn sample_frames(count: i64, samples: usize) -> Vec<i64> {
    let last = (count - 1).max(0);
    let n = samples.max(1) as i64;
    let mut v: Vec<i64> = if n == 1 { vec![0] } else { (0..n).map(|i| (i * last + (n - 1) / 2) / (n - 1)).collect() };
    v.dedup();
    v
}

/// A file or folder name made of the safe characters of `s` (others become `_`).
pub fn safe_name(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ') { c } else { '_' }).collect();
    let t = t.trim().trim_matches('.').to_string();
    if t.is_empty() { "_".to_string() } else { t }
}

/// Match names of the enabled effects on `comp`'s layers, sorted and without repeats.
pub fn comp_effects(comp: &Comp) -> Vec<String> {
    let mut v: Vec<String> = comp
        .layers
        .iter()
        .filter_map(|l| l.effects())
        .flat_map(|g| g.children.iter())
        .filter_map(|n| match n {
            Node::Group(g) if g.enabled => Some(g.match_id.clone()),
            _ => None,
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

/// The number of whole frames of `comp`, at least 1.
fn frame_count(comp: &Comp) -> i64 {
    comp.frame_rate.frame_at(comp.duration).max(1)
}

/// The compositions an import created, in file order (the command's reply, else every comp).
fn imported_comps(reply: &Value, project: &Project) -> Vec<ItemId> {
    let listed: Vec<ItemId> = reply["comps"].as_array().map(|a| a.iter().filter_map(Value::as_u64).map(ItemId).collect()).unwrap_or_default();
    if !listed.is_empty() {
        return listed;
    }
    let mut all: Vec<ItemId> = project.comps().map(|(id, _)| *id).collect();
    all.sort();
    all
}

/// One folder name per composition: its safe name, with `~2`, `~3`… for repeats in file order.
fn comp_folders(project: &Project, comps: &[ItemId]) -> Vec<(ItemId, String, String)> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    comps
        .iter()
        .filter_map(|id| project.items.get(id).map(|i| (*id, i.name.clone())))
        .map(|(id, name)| {
            let base = safe_name(&name);
            let n = seen.entry(base.clone()).or_insert(0);
            *n += 1;
            let folder = if *n == 1 { base } else { format!("{base}~{n}") };
            (id, name, folder)
        })
        .collect()
}

/// Where the frames of one file go and how they are rendered.
struct Target<'a> {
    out: &'a Path,
    file: &'a str,
    plan: &'a Plan,
}

impl Target<'_> {
    fn stem(&self) -> String {
        safe_name(&self.file.replace('.', "_"))
    }

    /// Renders the sample frames of one composition into the folder.
    fn render_comp(&self, s: &Session, id: ItemId, name: &str, folder: &str, sums: &mut BTreeMap<String, String>) -> Result<Vec<FrameRecord>, String> {
        let comp = s.project.items.get(&id).and_then(|i| i.as_comp()).ok_or_else(|| format!("composition {name} is gone"))?;
        let effects = comp_effects(comp);
        let mut out = Vec::new();
        for frame in sample_frames(frame_count(comp), self.plan.samples) {
            let t: Tick = comp.frame_rate.tick_of(frame);
            let img = s.render(id, t, RenderOpts { scale: self.plan.scale, ..RenderOpts::default() });
            let bytes = png::encode16(&png::straight(&img))?;
            let rel = format!("frames/{}/{folder}/f{frame:05}.png", self.stem());
            write(self.out, &rel, &bytes)?;
            let sha256 = pins::sha256_hex(&bytes);
            sums.insert(rel.clone(), sha256.clone());
            let seconds = t.seconds();
            out.push(FrameRecord {
                path: rel,
                file: self.file.to_string(),
                comp: name.to_string(),
                frame,
                seconds,
                width: img.width,
                height: img.height,
                effects: effects.clone(),
                sha256,
            });
        }
        Ok(out)
    }
}

fn write(out: &Path, rel: &str, bytes: &[u8]) -> Result<(), String> {
    let path = out.join(rel);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Imports `path` into a fresh session and renders every composition it holds into `out`.
/// Errors on one composition are kept in the record; the other compositions still render.
pub fn render_file(path: &Path, out: &Path, plan: &Plan, sums: &mut BTreeMap<String, String>) -> (FileRecord, Vec<FrameRecord>) {
    let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut record = FileRecord { file: file.clone(), ..FileRecord::default() };
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            record.error = Some(format!("{}: {e}", path.display()));
            return (record, Vec::new());
        }
    };
    record.sha256 = pins::sha256_hex(&bytes);
    let mut s = effectcraft_host::session();
    let reply = match s.execute("file.importAep", json!({"path": path.to_string_lossy(), "allowLosses": true})) {
        Ok(r) => r,
        Err(e) => {
            record.error = Some(format!("import: {e}"));
            return (record, Vec::new());
        }
    };
    record.losses = reply["report"]["losses"].clone();
    let comps = imported_comps(&reply, &s.project);
    let target = Target { out, file: &file, plan };
    let mut frames = Vec::new();
    let mut errors = Vec::new();
    for (id, name, folder) in comp_folders(&s.project, &comps) {
        match target.render_comp(&s, id, &name, &folder, sums) {
            Ok(mut f) => {
                record.comps += 1;
                frames.append(&mut f);
            }
            Err(e) => errors.push(format!("{name}: {e}")),
        }
    }
    if !errors.is_empty() {
        record.error = Some(errors.join("; "));
    }
    (record, frames)
}

/// Renders every project in `files` (names inside `corpus`) into `out`, then writes the manifest,
/// the per-effect index, the list of frames a reference renderer has to provide and the pin file.
///
/// # Errors
/// A file of the folder cannot be written. Projects that fail to import or render are recorded in
/// the manifest, not returned as errors.
pub fn render_corpus(corpus: &Path, files: &[String], out: &Path, plan: &Plan, corpus_commit: Option<String>) -> Result<Manifest, String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut sums = BTreeMap::new();
    let mut m = Manifest {
        format: 1,
        tool: format!("effectcraft-fidelity {}", env!("CARGO_PKG_VERSION")),
        renderer: "EffectCraft CPU".to_string(),
        scale: plan.scale,
        corpus_commit,
        ..Manifest::default()
    };
    for f in files {
        let (record, mut frames) = render_file(&corpus.join(f), out, plan, &mut sums);
        m.files.push(record);
        m.frames.append(&mut frames);
    }
    write_index(out, &m, &mut sums)?;
    Ok(m)
}

/// Writes `manifest.json`, `by-effect.json`, `references-needed.csv` and `SHA256SUMS` for `m`.
///
/// # Errors
/// A file cannot be written.
pub fn write_index(out: &Path, m: &Manifest, sums: &mut BTreeMap<String, String>) -> Result<(), String> {
    let text = |v: &dyn erased::Json| v.pretty();
    for (name, body) in
        [(manifest::MANIFEST, text(m)), (manifest::BY_EFFECT, text(&manifest::by_effect(&m.frames))), (manifest::NEEDED, manifest::needed_csv(&m.frames))]
    {
        write(out, name, body.as_bytes())?;
        sums.insert(name.to_string(), pins::sha256_hex(body.as_bytes()));
    }
    write(out, pins::SUMS, pins::format_sums(sums).as_bytes())
}

mod erased {
    /// Pretty JSON of any serializable value (a failure, which serde_json does not produce for
    /// these types, gives an empty object).
    pub trait Json {
        fn pretty(&self) -> String;
    }
    impl<T: serde::Serialize> Json for T {
        fn pretty(&self) -> String {
            serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string()) + "\n"
        }
    }
}
