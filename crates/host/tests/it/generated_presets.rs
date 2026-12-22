//! The generated animation presets (`tools/presets`) through the wired session: every one applies
//! to a sample layer of the kind it targets without skipping a path, changes the picture at its
//! sample time, renders finite pixels, and undoes back to the untouched picture. Shapes and
//! Synthetics, which paint a whole frame, also have to show real structure.

use effectcraft_project::ItemId;
use effectcraft_time::Tick;
use serde_json::{Value, json};

const SIDE: u32 = 96;

struct Frame {
    px: Vec<u8>,
}

fn frame(s: &effectcraft_engine::Session, comp: ItemId, secs: f64) -> Frame {
    let (_, _, px) = s.render_rgba8(comp, Tick::from_seconds_f64(secs), SIDE).unwrap_or_else(|e| panic!("render failed: {e}"));
    Frame { px }
}

/// Sum of absolute channel differences, per pixel on average.
fn diff(a: &Frame, b: &Frame) -> f64 {
    a.px.iter().zip(&b.px).map(|(x, y)| (f64::from(*x) - f64::from(*y)).abs()).sum::<f64>() / (a.px.len().max(1) as f64 / 4.0)
}

/// Standard deviation of luma (0..1).
fn spread(f: &Frame) -> f64 {
    let l: Vec<f64> = f.px.chunks_exact(4).map(|p| (0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2])) / 255.0).collect();
    let n = l.len().max(1) as f64;
    let mean = l.iter().sum::<f64>() / n;
    (l.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n).sqrt()
}

fn comp(s: &mut effectcraft_engine::Session, w: u32, h: u32) -> ItemId {
    s.execute("comp.new", json!({"name": "Sample", "width": w, "height": h, "frameRate": 30, "duration": 8, "background": "#0e1018"})).unwrap();
    s.active_comp_id().unwrap()
}

/// A sample layer like the one the preset's thumbnail uses.
fn sample_layer(s: &mut effectcraft_engine::Session, p: &Value, w: f64, h: f64, text_preset: bool) -> u64 {
    let target = if text_preset { "text" } else { p["target"].as_str().unwrap_or("solid") };
    let pos = |k: &str, d: [f64; 2]| -> [f64; 2] { [p["thumb"][k][0].as_f64().unwrap_or(d[0]), p["thumb"][k][1].as_f64().unwrap_or(d[1])] };
    let at = pos("pos", [0.5, 0.5]);
    let r = match target {
        "text" => {
            s.execute("layer.newText", json!({"text": "Watch this", "size": 140, "fill": "#ffffff", "position": [at[0] * w, at[1] * h], "justify": "center"}))
        }
        "shape" => {
            let sz = pos("size", [0.7, 0.12]);
            s.execute("layer.newShape", json!({"kind": p["thumb"]["kind"].as_str().unwrap_or("rounded"), "size": [sz[0] * w, sz[1] * h], "fill": "#ff5a5f", "position": [at[0] * w, at[1] * h]}))
        }
        _ => s.execute("layer.newSolid", json!({"name": "S", "color": "#ffffff", "width": w, "height": h})),
    };
    r.unwrap()["layer"].as_u64().unwrap()
}

fn check(s: &mut effectcraft_engine::Session, p: &Value, text_preset: bool, comps: &[(ItemId, f64, f64); 2], failures: &mut Vec<String>) {
    let id = p["id"].as_str().unwrap_or_default().to_string();
    let portrait = p["aspect"].as_str() == Some("9:16");
    let (cid, w, h) = comps[usize::from(portrait)];
    s.execute("comp.open", json!({"comp": cid.0})).ok();
    let layer = sample_layer(s, p, w, h, text_preset);
    let t = p["thumb"]["at"].as_f64().unwrap_or(1.0);
    let before = frame(s, cid, t);
    s.execute("time.set", json!({"time": 0.0})).unwrap();
    let r = if text_preset {
        s.execute("layer.applyTextPreset", json!({"layer": layer, "preset": id}))
    } else {
        s.execute("anim.applyBuiltinPreset", json!({"layers": [layer], "preset": id}))
    };
    match r {
        Err(e) => failures.push(format!("{id}: does not apply: {e}")),
        Ok(r) => {
            if r.get("skipped").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) {
                failures.push(format!("{id}: skipped {}", r["skipped"]));
            }
            let after = frame(s, cid, t);
            let d = diff(&before, &after);
            if d < 0.05 {
                failures.push(format!("{id}: the frame at {t} s does not change (difference {d:.4})"));
            }
            if p["category"] == "Shapes" || p["category"] == "Synthetics" {
                let sd = spread(&after);
                if sd < 0.02 {
                    failures.push(format!("{id}: flat frame (spread {sd:.4})"));
                }
            }
            s.execute("edit.undo", json!({})).unwrap();
            let back = frame(s, cid, t);
            if diff(&before, &back) > 0.001 {
                failures.push(format!("{id}: undo does not restore the picture"));
            }
        }
    }
    s.execute("edit.clear", json!({"layers": [layer]})).unwrap();
}

#[test]
fn every_generated_preset_applies_changes_the_picture_and_undoes() {
    let mut s = effectcraft_host::session();
    let wide = comp(&mut s, 1920, 1080);
    let tall = comp(&mut s, 1080, 1920);
    let comps = [(wide, 1920.0, 1080.0), (tall, 1080.0, 1920.0)];
    let mut failures = Vec::new();
    let mut n = 0;
    let list = s.execute("anim.builtinPresets", json!({})).unwrap();
    for p in list.as_array().unwrap().iter().filter(|p| p["generated"] == json!(true)) {
        n += 1;
        check(&mut s, p, false, &comps, &mut failures);
    }
    let list = s.execute("text.presets", json!({})).unwrap();
    for p in list.as_array().unwrap().iter().filter(|p| p["generated"] == json!(true)) {
        n += 1;
        let mut p = p.clone();
        p["category"] = json!("Text");
        check(&mut s, &p, true, &comps, &mut failures);
    }
    assert!(n >= 150, "only {n} generated presets found");
    assert!(failures.is_empty(), "{} of {n} generated presets failed:\n{}", failures.len(), failures.join("\n"));
}
