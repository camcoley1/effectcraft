//! Regenerate EffectCraft's generated animation presets and their thumbnails.
//!
//! ```text
//! cargo run -p effectcraft-script --example regen_presets -- gen
//! cargo run -p effectcraft-script --example regen_presets -- thumbs [--big-dir DIR]
//! ```
//!
//! `gen` runs the generator scripts in `tools/presets/*.jsx` (in file-name order, as one script)
//! through EffectCraft's own scripting API, then writes the preset libraries to
//! `crates/engine/presets/` (`gen` must be followed by a rebuild before `thumbs`, because the
//! engine embeds the libraries). `thumbs` applies every built-in animation preset and text
//! preset to a sample layer, renders it, and writes `crates/engine/presets/thumbnails.png` (one
//! atlas) and `thumbnails.json` (its index). With `--big-dir`, it also writes one larger PNG per
//! preset there plus `index.json`, the input of `tools/presets/contact_sheet.py`.
//!
//! Set `CRAFT_FONTS_DIR` to the craft-fonts checkout so the text samples use the shipped fonts.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use effectcraft_engine::Session;
use effectcraft_time::Tick;
use serde_json::{Value, json};

const CELL: u32 = 128;
const COLS: u32 = 16;
const BIG: u32 = 320;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn session() -> Session {
    let mut s = Session { expr: Some(Arc::new(effectcraft_expr::Expressions)), expr_check: Some(effectcraft_expr::check_syntax), ..Default::default() };
    effectcraft_script::install(&mut s);
    s
}

fn gen_presets() -> Result<(), String> {
    let dir = root().join("tools/presets");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "jsx"))
        .collect();
    files.sort();
    let mut code = String::new();
    for f in &files {
        code.push_str(&std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?);
        code.push('\n');
    }
    let mut s = session();
    let out = effectcraft_script::run(&mut s, &effectcraft_engine::ScriptRequest { code: &code, name: "tools/presets", console: false });
    if let Some(e) = &out.error {
        return Err(format!("generator failed at line {:?}: {}", e.line, e.message));
    }
    let text = out.result.as_str().ok_or("the generator must return a JSON string")?;
    let all: Value = serde_json::from_str(text).map_err(|e| format!("generator output: {e}"))?;
    let libs = all.as_object().ok_or("generator output must be an object of files")?;
    for (name, lib) in libs {
        let path = root().join("crates/engine/presets").join(format!("{name}.json"));
        let mut body = serde_json::to_string_pretty(lib).map_err(|e| e.to_string())?;
        body.push('\n');
        std::fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("wrote {} ({} presets)", path.display(), lib["presets"].as_array().map_or(0, Vec::len));
    }
    for line in &out.output {
        println!("{line}");
    }
    Ok(())
}

fn hex_to_arr(h: &str) -> Value {
    json!(h)
}

/// Time of the sample frame: half of the last key time the preset sets (so a transition shows
/// mid-way), clamped, unless the preset names `thumb.at`.
fn sample_time(p: &Value) -> f64 {
    if let Some(t) = p["thumb"]["at"].as_f64() {
        return t;
    }
    let mut last = 0.0f64;
    fn walk(v: &Value, last: &mut f64) {
        match v {
            Value::Object(m) => {
                for (k, x) in m {
                    if k == "keys" {
                        if let Value::Object(ks) = x {
                            for list in ks.values() {
                                for key in list.as_array().into_iter().flatten() {
                                    if let Some(t) = key.get(0).and_then(Value::as_f64) {
                                        *last = last.max(t);
                                    }
                                }
                            }
                        }
                    } else {
                        walk(x, last);
                    }
                }
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, last)),
            _ => {}
        }
    }
    walk(p, &mut last);
    if last > 0.0 { (last * 0.5).clamp(0.3, 3.0) } else { 1.0 }
}

struct Sample {
    id: String,
    name: String,
    category: String,
    rgba: Vec<u8>,
    w: u32,
    h: u32,
}

fn render_one(p: &Value, text_preset: bool) -> Result<(u32, u32, Vec<u8>), String> {
    let mut s = session();
    let portrait = p["aspect"].as_str() == Some("9:16");
    let (w, h) = if portrait { (1080, 1920) } else { (1920, 1080) };
    s.execute("comp.new", json!({"name": "Sample", "width": w, "height": h, "frameRate": 30, "duration": 8, "background": "#0e1018"}))
        .map_err(|e| e.to_string())?;
    let target = if text_preset { "text" } else { p["target"].as_str().unwrap_or("solid") };
    let base = p["thumb"]["base"].as_str().map(hex_to_arr);
    let frac = |key: &str, d: [f64; 2]| -> [f64; 2] {
        let v = &p["thumb"][key];
        [v.get(0).and_then(Value::as_f64).unwrap_or(d[0]), v.get(1).and_then(Value::as_f64).unwrap_or(d[1])]
    };
    let pos = frac("pos", [0.5, 0.5]);
    let layer = match target {
        "text" => {
            let txt = p["thumb"]["text"].as_str().unwrap_or("Craft");
            let size = if portrait { 240 } else { 260 };
            let y = if p["thumb"]["pos"].is_null() { 0.5 * h as f64 + size as f64 * 0.35 } else { pos[1] * h as f64 };
            s.execute("layer.newText", json!({"text": txt, "font": "Montserrat", "style": "Bold", "size": size, "fill": "#ffffff", "position": [pos[0] * w as f64, y], "justify": "center"}))
        }
        "shape" => {
            let sz = frac("size", [0.7, 0.12]);
            s.execute(
                "layer.newShape",
                json!({"kind": p["thumb"]["kind"].as_str().unwrap_or("rounded"), "size": [sz[0] * w as f64, sz[1] * h as f64], "fill": base.clone().unwrap_or(json!("#ff5a5f")), "position": [pos[0] * w as f64, pos[1] * h as f64]}),
            )
        }
        _ => s.execute("layer.newSolid", json!({"name": "Sample", "color": base.clone().unwrap_or(json!("#ffffff")), "width": w, "height": h})),
    }
    .map_err(|e| e.to_string())?["layer"]
        .as_u64()
        .ok_or("no layer")?;
    let id = p["id"].as_str().unwrap_or_default();
    let r = if text_preset {
        s.execute("layer.applyTextPreset", json!({"layer": layer, "preset": id}))
    } else {
        s.execute("anim.applyBuiltinPreset", json!({"layers": [layer], "preset": id}))
    }
    .map_err(|e| format!("{id}: {e}"))?;
    if let Some(sk) = r.get("skipped").and_then(Value::as_array).filter(|a| !a.is_empty()) {
        return Err(format!("{id}: skipped {sk:?}"));
    }
    let cid = s.active_comp_id().ok_or("no comp")?;
    let (iw, ih, rgba) = s.render_rgba8(cid, Tick::from_seconds_f64(sample_time(p)), BIG).map_err(|e| e.to_string())?;
    Ok((iw, ih, rgba))
}

fn downscale(src: &[u8], w: u32, h: u32, to: u32) -> (u32, u32, Vec<u8>) {
    let img = image::RgbaImage::from_raw(w, h, src.to_vec()).unwrap_or_default();
    let k = f64::from(to) / f64::from(w.max(h));
    let (nw, nh) = (((f64::from(w) * k).round() as u32).max(1), ((f64::from(h) * k).round() as u32).max(1));
    let out = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Lanczos3);
    (nw, nh, out.into_raw())
}

fn thumbs(big_dir: Option<PathBuf>) -> Result<(), String> {
    if let Some(root) = std::env::var_os("CRAFT_FONTS_DIR") {
        let dir = PathBuf::from(root).join("fonts");
        if dir.is_dir() {
            effectcraft_text::fonts::add_source(&effectcraft_text::fonts::DirectorySource { dirs: vec![dir] });
        }
    } else {
        eprintln!("warning: CRAFT_FONTS_DIR is not set; text samples use whatever fonts the machine has");
    }
    let presets = root().join("crates/engine/presets");
    let mut entries: Vec<(Value, bool)> = Vec::new();
    for f in ["transitions", "transitions_more", "backgrounds", "behaviors", "shapes", "synthetics", "social"] {
        let path = presets.join(format!("{f}.json"));
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let v: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        for p in v["presets"].as_array().into_iter().flatten() {
            entries.push((p.clone(), false));
        }
    }
    for f in ["text_animators", "text_animators_more"] {
        let text_path = presets.join(format!("{f}.json"));
        let Ok(text) = std::fs::read_to_string(&text_path) else { continue };
        let v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        for p in v["presets"].as_array().into_iter().flatten() {
            let mut p = p.clone();
            p["category"] = json!("Text");
            entries.push((p, true));
        }
    }
    let mut samples: Vec<Sample> = Vec::new();
    let mut failures = Vec::new();
    for (p, is_text) in &entries {
        let id = p["id"].as_str().unwrap_or_default().to_string();
        match render_one(p, *is_text) {
            Ok((w, h, rgba)) => samples.push(Sample {
                id,
                name: p["name"].as_str().unwrap_or_default().to_string(),
                category: p["category"].as_str().unwrap_or("Transitions").to_string(),
                rgba,
                w,
                h,
            }),
            Err(e) => failures.push(e),
        }
    }
    let rows = (samples.len() as u32).div_ceil(COLS);
    let mut atlas = image::RgbaImage::from_pixel(COLS * CELL, rows.max(1) * CELL, image::Rgba([14, 16, 24, 255]));
    let mut index = Vec::new();
    for (i, sm) in samples.iter().enumerate() {
        let (tw, th, px) = downscale(&sm.rgba, sm.w, sm.h, CELL);
        let thumb = image::RgbaImage::from_raw(tw, th, px).unwrap_or_default();
        let (cx, cy) = ((i as u32 % COLS) * CELL, (i as u32 / COLS) * CELL);
        let (ox, oy) = ((CELL - tw) / 2, (CELL - th) / 2);
        image::imageops::replace(&mut atlas, &thumb, i64::from(cx + ox), i64::from(cy + oy));
        index.push(json!({"id": sm.id, "name": sm.name, "category": sm.category, "x": cx + ox, "y": cy + oy, "w": tw, "h": th}));
        if let Some(dir) = &big_dir {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            let big = image::RgbaImage::from_raw(sm.w, sm.h, sm.rgba.clone()).unwrap_or_default();
            big.save(dir.join(format!("{:03}_{}.png", i, sm.id))).map_err(|e| e.to_string())?;
        }
    }
    atlas.save(presets.join("thumbnails.png")).map_err(|e| e.to_string())?;
    let doc = json!({"format": "effectcraft.presetThumbnails/1", "cell": CELL, "columns": COLS, "thumbnails": index});
    let mut body = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?;
    body.push('\n');
    std::fs::write(presets.join("thumbnails.json"), body).map_err(|e| e.to_string())?;
    if let Some(dir) = &big_dir {
        let mut b = serde_json::to_string_pretty(&doc["thumbnails"]).map_err(|e| e.to_string())?;
        b.push('\n');
        std::fs::write(dir.join("index.json"), b).map_err(|e| e.to_string())?;
    }
    println!("rendered {} thumbnails into {}", samples.len(), presets.join("thumbnails.png").display());
    if failures.is_empty() { Ok(()) } else { Err(format!("{} presets failed:\n{}", failures.len(), failures.join("\n"))) }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let res = match args.first().map(String::as_str) {
        Some("gen") => gen_presets(),
        Some("thumbs") => {
            let big = args.iter().position(|a| a == "--big-dir").and_then(|i| args.get(i + 1)).map(PathBuf::from);
            thumbs(big)
        }
        _ => Err("usage: regen_presets <gen | thumbs [--big-dir DIR]>".into()),
    };
    if let Err(e) = res {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
