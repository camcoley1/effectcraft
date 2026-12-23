//! Kinetic captions against the scripted helper: a fake "speech" footage source whose bursts of
//! sound stand for words, and a fake `transcribe` that reads the audio file EffectCraft wrote and
//! names one word per burst (`w<k>`, k from the burst's loudness), so every test checks the whole
//! way from the layer's source to the caption keys.

#![cfg(not(target_arch = "wasm32"))]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use effectcraft_project::{Footage, FootageKind, ItemId, Layer, LayerId, LayerSource, Project};
use effectcraft_render::{EvalCtx, FootageSource, Image, RenderOpts};
use effectcraft_sidecar::JobRequest;
use effectcraft_sidecar::fake::{FakeHelper, ResultMode, Script};
use effectcraft_time::{FrameRate, Tick};
use serde_json::{Value, json};

use super::*;
use crate::Session;

/// Words of the fake speech: (start, end) seconds of the source; word k (1-based) is k / 10 loud.
const WORDS: &[(f64, f64)] = &[(1.0, 1.3), (1.5, 1.8), (2.0, 2.3), (4.0, 4.3)];

const SOURCE_SECONDS: f64 = 6.0;

/// Footage whose audio is silence except for [`WORDS`].
struct Speech;

impl FootageSource for Speech {
    fn frame(&self, _: ItemId, _: &Footage, _: Tick) -> Option<Arc<Image>> {
        None
    }
    fn audio(&self, _: ItemId, _: &Footage, t: Tick, frames: usize, rate: u32) -> Option<Vec<f32>> {
        let first = t.to_units_floor(i64::from(rate));
        let mut out = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let s = (first + i as i64) as f64 / f64::from(rate);
            let v = WORDS.iter().position(|(a, b)| (*a..*b).contains(&s)).map_or(0.0, |k| (k + 1) as f32 / 10.0);
            out.extend([v, v]);
        }
        Some(out)
    }
}

struct Probe;
impl crate::Importer for Probe {
    fn probe(&self, path: &str) -> std::result::Result<Footage, String> {
        Ok(Footage {
            path: path.into(),
            kind: FootageKind::Audio,
            has_audio: true,
            frame_rate: FrameRate::from_f64(30.0),
            duration: Tick::from_seconds_f64(SOURCE_SECONDS),
            ..Default::default()
        })
    }
}

/// The fake `transcribe`: one word per run of sound in the 16-bit mono WAV it is given, named by
/// its loudness, times in seconds of the file.
fn transcribe(req: &JobRequest) -> Vec<(String, Vec<u8>)> {
    let bytes = std::fs::read(&req.inputs[0]).unwrap_or_default();
    assert_eq!(&bytes[0..4], b"RIFF");
    let rate = u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as f64;
    let samples: Vec<f64> = bytes[44..].chunks_exact(2).map(|c| f64::from(i16::from_le_bytes([c[0], c[1]])) / 32767.0).collect();
    let mut words = vec![];
    let mut run: Option<(usize, f64)> = None;
    for (i, v) in samples.iter().copied().chain(std::iter::once(0.0)).enumerate() {
        match (v.abs() > 0.01, run) {
            (true, None) => run = Some((i, v)),
            (false, Some((a, amp))) => {
                words.push(
                    json!({"text": format!("w{}", (amp * 10.0).round()), "start": a as f64 / rate, "end": i as f64 / rate, "confidence": 0.9, "speaker": null}),
                );
                run = None;
            }
            _ => {}
        }
    }
    let end = samples.len() as f64 / rate;
    let t = json!({"model": "fake", "language": "en", "range": {"start": 0.0, "end": end}, "words": words, "segments": [], "speakers": [], "truncated": false});
    vec![("transcript.json".into(), t.to_string().into_bytes())]
}

fn limits() -> effectcraft_sidecar::Limits {
    effectcraft_sidecar::Limits { poll_interval: Duration::from_millis(5), max_poll_failures: 3, io_timeout: Duration::from_secs(2), ..Default::default() }
}

fn helper(steps: u32) -> FakeHelper {
    FakeHelper::start(Script { features: vec!["transcribe".into()], steps, result: ResultMode::Custom(transcribe), ..Default::default() }).unwrap()
}

fn cache(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("effectcraft-captions-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

/// A `w` × `h` comp of 10 s at 30 fps with one speech layer (selected), connected to `h`.
fn session(h: &FakeHelper, name: &str, size: (u32, u32)) -> (Session, ItemId, LayerId) {
    let mut s = Session { footage: Arc::new(Speech), importer: Some(Arc::new(Probe)), ..Default::default() };
    s.execute_checked("comp.new", json!({"width": size.0, "height": size.1, "frameRate": 30, "duration": 10})).unwrap();
    let item = s.execute("file.import", json!({"paths": ["/speech.wav"]})).unwrap()["items"][0].clone();
    s.execute("layer.addItem", json!({"item": item})).unwrap();
    let lid = s.state.selected_layers[0];
    s.ai.limits = limits();
    s.ai.cache_root = Some(cache(name));
    s.ai.token = Some("t".into());
    s.execute("ai.connect", json!({"port": h.port()})).unwrap();
    let cid = s.active_comp_id().unwrap();
    (s, cid, lid)
}

fn edit_layer(s: &mut Session, cid: ItemId, lid: LayerId, f: impl FnOnce(&mut Layer)) {
    let p = Arc::make_mut(&mut s.project);
    f(p.comp_mut(cid).unwrap().layers.find_mut(|l| l.id == lid).unwrap());
}

fn captions_of(s: &Session) -> Vec<Layer> {
    s.active_comp().unwrap().layers.iter().filter(|l| l.comment == "Kinetic Captions" && matches!(l.source, LayerSource::Text)).cloned().collect()
}

fn text_of(l: &Layer) -> String {
    match &l.props.prop("text/sourceText").unwrap().value {
        KV::Text(d) => d.text.clone(),
        v => panic!("{v:?}"),
    }
}

/// Every word's (text, comp start) from the captions' selector keys: the time the selector's End
/// first reaches past it.
fn word_starts(s: &Session) -> Vec<(String, Tick)> {
    let mut out = vec![];
    for l in captions_of(s) {
        let words: Vec<String> = text_of(&l).split_whitespace().map(str::to_string).collect();
        let a = l.props.group("text/animators").unwrap().groups().next().unwrap().clone();
        let end = a.prop("selectors/#1/end").unwrap();
        for (k, w) in words.into_iter().enumerate() {
            let key = end.keys.iter().find(|key| key.value.as_f64() >= (k + 1) as f64).unwrap();
            out.push((w, l.start_time + key.time));
        }
    }
    out.sort_by_key(|w| w.1);
    out
}

fn job_dirs(s: &Session) -> usize {
    std::fs::read_dir(super::super::cache_root(s).join("AI")).map(|rd| rd.flatten().filter(|e| e.path().is_dir()).count()).unwrap_or(0)
}

fn near(a: Tick, b: f64) -> bool {
    (a.seconds() - b).abs() <= 1.0 / 30.0 + 1e-6
}

fn names(w: &[(String, Tick)]) -> Vec<&str> {
    w.iter().map(|(n, _)| n.as_str()).collect()
}

// ---------- timing cases ----------

#[test]
fn plain_layer_words_land_at_their_source_times_in_one_undo_step() {
    let h = helper(1);
    let (mut s, _, lid) = session(&h, "plain", (270, 480));
    let undo = s.history.undo.len();
    let r = s.execute("ai.captions", json!({"wait": true})).unwrap();
    let w = word_starts(&s);
    assert_eq!(names(&w), ["w1", "w2", "w3", "w4"], "{r}");
    for ((_, t), (a, _)) in w.iter().zip(WORDS) {
        assert!(near(*t, *a), "{t:?} vs {a}");
    }
    // the pause before w4 starts a new caption
    assert!(r["captions"].as_u64().unwrap() >= 2, "{r}");
    assert_eq!(r["layers"].as_array().unwrap().len(), captions_of(&s).len());
    assert_eq!(s.history.undo.len(), undo + 1);
    assert_eq!(job_dirs(&s), 0);
    // the helper got exactly one WAV, nothing else of the project
    assert_eq!(h.started()[0].inputs.len(), 1);
    assert!(s.undo());
    assert!(captions_of(&s).is_empty(), "one undo removes every caption");
    assert!(s.active_comp().unwrap().layer(lid).is_some());
}

#[test]
fn an_offset_layer_moves_its_words_with_it() {
    let h = helper(1);
    let (mut s, cid, lid) = session(&h, "offset", (270, 480));
    let d = Tick::from_seconds_f64(2.5);
    edit_layer(&mut s, cid, lid, |l| {
        l.start_time += d;
        l.in_point += d;
        l.out_point += d;
    });
    s.execute("ai.captions", json!({"layer": lid.0, "wait": true})).unwrap();
    let w = word_starts(&s);
    assert_eq!(names(&w), ["w1", "w2", "w3", "w4"]);
    for ((_, t), (a, _)) in w.iter().zip(WORDS) {
        assert!(near(*t, a + 2.5), "{t:?}");
    }
}

#[test]
fn a_layer_starting_before_the_comp_captions_only_what_the_comp_shows() {
    let h = helper(1);
    let (mut s, cid, lid) = session(&h, "negative", (270, 480));
    // source second 1.6 sits at comp 0: w1 is before the comp, w2 is cut at 0
    let d = Tick::from_seconds_f64(1.6);
    edit_layer(&mut s, cid, lid, |l| {
        l.start_time = Tick::ZERO.saturating_sub(d);
        l.in_point = Tick::ZERO.saturating_sub(d);
        l.out_point = l.out_point.saturating_sub(d);
    });
    let r = s.execute("ai.captions", json!({"wait": true})).unwrap();
    let w = word_starts(&s);
    assert_eq!(names(&w), ["w2", "w3", "w4"], "{r}");
    assert_eq!(w[0].1, Tick::ZERO);
    assert!(near(w[1].1, 2.0 - 1.6));
    assert_eq!(r["dropped"], 0, "w1 was never sent to the helper");
}

#[test]
fn a_trimmed_layer_sends_only_what_it_shows_and_cuts_words_at_its_edges() {
    let h = helper(1);
    let (mut s, cid, lid) = session(&h, "trim", (270, 480));
    edit_layer(&mut s, cid, lid, |l| {
        l.in_point = Tick::from_seconds_f64(1.6);
        l.out_point = Tick::from_seconds_f64(3.0);
    });
    let r = s.execute("ai.captions", json!({"wait": true})).unwrap();
    let w = word_starts(&s);
    // w1 before the in point and w4 after the out point are not in the audio sent
    assert_eq!(names(&w), ["w2", "w3"], "{r}");
    assert_eq!(r["dropped"], 0);
    assert!(near(w[0].1, 1.6), "w2 starts at the in point: {:?}", w[0].1);
    for c in captions_of(&s) {
        assert!(c.in_point >= Tick::from_seconds_f64(1.6) && c.out_point <= Tick::from_seconds_f64(3.0), "{:?}..{:?}", c.in_point, c.out_point);
    }
}

#[test]
fn a_stretched_layer_stretches_its_words() {
    let h = helper(1);
    let (mut s, cid, lid) = session(&h, "stretch", (270, 480));
    edit_layer(&mut s, cid, lid, |l| {
        l.stretch = 150.0;
        l.out_point = l.comp_time(Tick::from_seconds_f64(SOURCE_SECONDS));
    });
    s.execute("ai.captions", json!({"wait": true})).unwrap();
    let w = word_starts(&s);
    assert_eq!(names(&w), ["w1", "w2", "w3", "w4"]);
    for ((_, t), (a, _)) in w.iter().zip(WORDS) {
        assert!(near(*t, a * 1.5), "{t:?} vs {}", a * 1.5);
    }
}

#[test]
fn reversed_remapped_and_backwards_audio_are_refused_before_the_helper_is_asked() {
    let h = helper(1);
    let (mut s, cid, lid) = session(&h, "refuse", (270, 480));
    let before = s.project.clone();
    edit_layer(&mut s, cid, lid, |l| {
        l.stretch = -100.0;
        l.start_time = l.out_point;
    });
    let e = s.execute("ai.captions", json!({"wait": true})).unwrap_err().to_string();
    assert!(e.contains("time-reversed"), "{e}");
    s.project = before.clone();

    s.execute_checked("layer.enableTimeRemap", json!({"layers": [lid.0]})).unwrap();
    let e = s.execute("ai.captions", json!({"layer": lid.0, "wait": true})).unwrap_err().to_string();
    assert!(e.contains("time-remapped"), "{e}");
    s.project = before.clone();

    s.execute_checked("effect.apply", json!({"effect": "Backwards", "layers": [lid.0]})).unwrap();
    let e = s.execute("ai.captions", json!({"layer": lid.0, "wait": true})).unwrap_err().to_string();
    assert!(e.contains("backwards"), "{e}");
    assert!(h.started().is_empty(), "the helper was never asked");
    assert!(captions_of(&s).is_empty());
}

#[test]
fn a_precomp_is_captioned_from_its_mix_and_refused_when_it_holds_reversed_audio() {
    let h = helper(1);
    let (mut s, cid, lid) = session(&h, "precomp", (270, 480));
    s.execute_checked("layer.precompose", json!({"layers": [lid.0], "name": "Talk", "mode": "move"})).unwrap();
    let pre = s.active_comp().unwrap().layers.first().unwrap().id;
    s.execute("ai.captions", json!({"layer": pre.0, "wait": true})).unwrap();
    assert_eq!(names(&word_starts(&s)), ["w1", "w2", "w3", "w4"]);
    assert!(s.undo());
    // reverse the speech inside the precomp
    let LayerSource::Comp { item: inner } = s.active_comp().unwrap().layer(pre).unwrap().source else { panic!("not a precomp layer") };
    let p = Arc::make_mut(&mut s.project);
    let l = p.comp_mut(inner).unwrap().layers.first_mut().unwrap();
    l.stretch = -100.0;
    l.start_time = l.out_point;
    let e = s.execute("ai.captions", json!({"comp": cid.0, "layer": pre.0, "wait": true})).unwrap_err().to_string();
    assert!(e.contains("backwards"), "{e}");
}

#[test]
fn a_layer_without_sound_is_refused() {
    let h = helper(1);
    let (mut s, _, _) = session(&h, "silent-layer", (270, 480));
    let solid = s.execute_checked("layer.newSolid", json!({"name": "Plate", "color": "#fff"})).unwrap()["layer"].as_u64().unwrap();
    let e = s.execute("ai.captions", json!({"layer": solid, "wait": true})).unwrap_err().to_string();
    assert!(e.contains("no audio"), "{e}");
}

// ---------- job pattern ----------

#[test]
fn a_cancelled_job_changes_nothing_and_leaves_no_folder() {
    let h = helper(100_000);
    let (mut s, _, _) = session(&h, "cancel", (270, 480));
    let (before, undo) = (s.project.clone(), s.history.undo.len());
    let job = s.execute("ai.captions", json!({})).unwrap()["job"].as_str().unwrap().to_string();
    let t0 = Instant::now();
    while h.started().is_empty() {
        assert!(t0.elapsed() < Duration::from_secs(20), "the job never reached the helper");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(s.execute("jobs.cancel", json!({"job": job})).unwrap()["cancelled"], json!(true));
    let t0 = Instant::now();
    while s.jobs().iter().any(|j| j.running) {
        assert!(t0.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }
    s.poll_jobs();
    assert!(Arc::ptr_eq(&s.project, &before));
    assert_eq!(s.history.undo.len(), undo);
    assert_eq!(s.job_log.last().unwrap().status, "cancelled");
    assert!(!h.cancelled().is_empty(), "the helper was told");
    assert_eq!(job_dirs(&s), 0);
}

/// [`Speech`] read slowly (a big file on a slow disk), counting the reads.
struct SlowSpeech(Arc<std::sync::atomic::AtomicUsize>);

impl FootageSource for SlowSpeech {
    fn frame(&self, _: ItemId, _: &Footage, _: Tick) -> Option<Arc<Image>> {
        None
    }
    fn audio(&self, item: ItemId, f: &Footage, t: Tick, frames: usize, rate: u32) -> Option<Vec<f32>> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(300));
        Speech.audio(item, f, t, frames, rate)
    }
}

#[test]
fn a_cancel_while_the_audio_is_read_stops_before_the_helper_is_asked() {
    let h = helper(1);
    let (mut s, _, _) = session(&h, "cancel-read", (270, 480));
    let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    s.footage = Arc::new(SlowSpeech(reads.clone()));
    let before = s.project.clone();
    let job = s.execute("ai.captions", json!({})).unwrap()["job"].as_str().unwrap().to_string();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(s.execute("jobs.cancel", json!({"job": job})).unwrap()["cancelled"], json!(true));
    let t0 = Instant::now();
    while s.jobs().iter().any(|j| j.running) {
        assert!(t0.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }
    s.poll_jobs();
    assert_eq!(s.job_log.last().unwrap().status, "cancelled");
    assert!(h.started().is_empty(), "the helper was never asked");
    let blocks = SOURCE_SECONDS.ceil() as usize;
    assert!(reads.load(std::sync::atomic::Ordering::Relaxed) < blocks, "the read stopped before the end of the audio");
    assert!(Arc::ptr_eq(&s.project, &before));
    assert_eq!(job_dirs(&s), 0, "the half-written audio went with the job folder");
}

#[test]
fn a_layer_changed_while_the_job_ran_gets_no_captions() {
    let h = helper(40);
    let (mut s, cid, lid) = session(&h, "stale", (270, 480));
    s.execute("ai.captions", json!({})).unwrap();
    edit_layer(&mut s, cid, lid, |l| l.start_time += Tick::from_seconds_f64(1.0));
    let t0 = Instant::now();
    while s.jobs().iter().any(|j| j.running) {
        assert!(t0.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }
    s.poll_jobs();
    let rec = s.job_log.last().unwrap();
    assert_eq!(rec.status, "failed");
    assert!(rec.message.contains("changed") && rec.message.contains("nothing was changed"), "{}", rec.message);
    assert!(captions_of(&s).is_empty());
    assert_eq!(job_dirs(&s), 0);
}

#[test]
fn a_replaced_project_gets_no_captions() {
    let h = helper(40);
    let (mut s, _, _) = session(&h, "replaced", (270, 480));
    s.execute("ai.captions", json!({})).unwrap();
    s.replace_project(Project::default(), None);
    s.wait_jobs();
    assert!(s.tasks.is_empty());
    assert!(s.project.comps().next().is_none(), "nothing was applied to the new project");
    assert_eq!(job_dirs(&s), 0);
}

#[test]
fn silence_and_hostile_transcripts_are_refused_and_change_nothing() {
    let cases: Vec<(ResultMode, &str)> = vec![
        (ResultMode::Files { files: vec![("transcript.json".into(), br#"{"words": []}"#.to_vec())], meta: json!({}) }, "no speech"),
        (ResultMode::Files { files: vec![("transcript.json".into(), b"{not json".to_vec())], meta: json!({}) }, "not JSON"),
        (ResultMode::Files { files: vec![("other.json".into(), b"{}".to_vec())], meta: json!({}) }, "no transcript.json"),
        (ResultMode::Files { files: vec![("transcript.json".into(), vec![b' '; MAX_TRANSCRIPT_BYTES as usize + 1])], meta: json!({}) }, ""),
        (ResultMode::Outside, ""),
        (ResultMode::Fail("model download failed".into()), "model download failed"),
    ];
    for (i, (mode, want)) in cases.into_iter().enumerate() {
        let h = FakeHelper::start(Script { features: vec!["transcribe".into()], steps: 0, result: mode, ..Default::default() }).unwrap();
        let (mut s, _, _) = session(&h, &format!("hostile-{i}"), (270, 480));
        let (before, undo) = (s.project.clone(), s.history.undo.len());
        let e = s.execute("ai.captions", json!({"wait": true})).unwrap_err().to_string();
        assert!(e.contains(want), "case {i}: {e}");
        assert!(Arc::ptr_eq(&s.project, &before), "case {i}");
        assert_eq!(s.history.undo.len(), undo);
        assert_eq!(job_dirs(&s), 0, "case {i}");
    }
}

#[test]
fn transcripts_are_cleaned_and_bounded() {
    let mut words: Vec<Value> = (0..MAX_WORDS + 10).map(|i| json!({"text": "a", "start": i as f64 * 0.1, "end": i as f64 * 0.1 + 0.05})).collect();
    words.insert(0, json!({"text": "two  words", "start": 1.0, "end": 2.0}));
    words.insert(0, json!({"text": "\u{7}  ", "start": 0.0, "end": 1.0}));
    words.insert(0, json!({"text": "x".repeat(500), "start": -5.0, "end": -6.0}));
    words.insert(0, json!({"text": 7, "start": 0.0, "end": 1.0}));
    words.insert(0, json!({"text": "late", "start": "soon", "end": 1.0}));
    let (w, truncated) = parse_transcript(&json!({"words": words}).to_string()).unwrap();
    assert!(truncated);
    assert_eq!(w.len(), MAX_WORDS);
    assert!(w.iter().all(|w| !w.text.is_empty() && !w.text.contains(char::is_whitespace) && w.text.chars().count() <= 64));
    assert!(w.iter().all(|w| w.start >= 0.0 && w.end >= w.start));
    assert!(w.windows(2).all(|p| p[0].start <= p[1].start), "in time order");
    let two: Vec<&Word> = w.iter().filter(|w| w.text == "two" || w.text == "words").collect();
    assert_eq!(two.len(), 2);
    assert!(two[0].end <= two[1].start, "a split word shares its time");
}

#[test]
fn bad_parameters_are_refused_before_anything_runs() {
    let h = helper(1);
    let (mut s, _, _) = session(&h, "params", (270, 480));
    for p in [
        json!({"style": "sparkle"}),
        json!({"position": "left"}),
        json!({"safeArea": "tv"}),
        json!({"maxChars": 2}),
        json!({"maxSeconds": 0}),
        json!({"popScale": 1000}),
        json!({"color": "red"}),
        json!({"model": "../../etc"}),
        json!({"initialPrompt": "x".repeat(1001)}),
    ] {
        assert!(s.execute("ai.captions", p.clone()).is_err(), "{p}");
    }
    assert!(h.started().is_empty());
}

#[test]
fn without_a_transcribing_helper_the_command_is_disabled_with_the_reason() {
    let h = FakeHelper::start(Script::default()).unwrap();
    let (mut s, _, _) = session(&h, "no-feature", (270, 480));
    let e = s.execute("ai.captions", json!({"wait": true})).unwrap_err().to_string();
    assert!(e.contains("transcribe"), "{e}");
}

// ---------- styles and placement ----------

/// The words (indices into the caption's text) a caption's animator selects at comp time `t`.
fn selected_words(s: &Session, l: &Layer, t: Tick) -> Vec<usize> {
    let p: &Project = &s.project;
    let cid = s.active_comp_id().unwrap();
    let ctx = EvalCtx::new(p, cid, p.comp(cid).unwrap(), t);
    let doc = effectcraft_render::text::source_text(&ctx, l).unwrap();
    let lay = effectcraft_text::layout_doc(&doc);
    let a = l.props.group("text/animators").unwrap().groups().next().unwrap();
    let sel = effectcraft_render::text::animator_selection(&ctx, l, a, &lay);
    // one glyph per character but the line breaks; word k = the k-th run without spaces
    let mut word_of = vec![];
    let (mut k, mut in_word) = (0usize, false);
    for c in doc.text.chars().filter(|c| *c != '\n') {
        if c.is_whitespace() {
            if in_word {
                k += 1;
            }
            in_word = false;
            word_of.push(None);
        } else {
            in_word = true;
            word_of.push(Some(k));
        }
    }
    let mut out: Vec<usize> = sel.iter().zip(&word_of).filter(|(v, _)| v[0] > 0.5).filter_map(|(_, w)| *w).collect();
    out.dedup();
    out
}

#[test]
fn karaoke_colours_every_word_spoken_so_far() {
    let h = helper(1);
    let (mut s, _, _) = session(&h, "karaoke", (270, 480));
    s.execute("ai.captions", json!({"style": "karaoke", "wait": true})).unwrap();
    let first = captions_of(&s).into_iter().find(|l| text_of(l).starts_with("w1")).unwrap();
    assert_eq!(text_of(&first).split_whitespace().count(), 3);
    let at = |x: f64| Tick::from_seconds_f64(x);
    assert_eq!(selected_words(&s, &first, at(1.1)), [0]);
    assert_eq!(selected_words(&s, &first, at(1.6)), [0, 1]);
    assert_eq!(selected_words(&s, &first, at(2.2)), [0, 1, 2]);
    assert_eq!(selected_words(&s, &first, at(2.6)), [0, 1, 2], "words stay coloured after they are spoken");
}

#[test]
fn pop_enlarges_only_the_word_being_spoken() {
    let h = helper(1);
    let (mut s, _, _) = session(&h, "pop", (270, 480));
    s.execute("ai.captions", json!({"style": "pop", "wait": true})).unwrap();
    let first = captions_of(&s).into_iter().find(|l| text_of(l).starts_with("w1")).unwrap();
    let at = |x: f64| Tick::from_seconds_f64(x);
    assert_eq!(selected_words(&s, &first, at(1.1)), [0]);
    assert!(selected_words(&s, &first, at(1.4)).is_empty(), "nothing pops in a pause");
    assert_eq!(selected_words(&s, &first, at(1.6)), [1]);
    assert_eq!(selected_words(&s, &first, at(2.1)), [2]);
}

/// Pixels of `img` close to `c` (sRGB 0..1).
fn count_colour(img: &Image, c: [f32; 3], region: [i64; 4]) -> usize {
    let mut n = 0;
    for y in region[1].max(0)..region[3].min(i64::from(img.height)) {
        for x in region[0].max(0)..region[2].min(i64::from(img.width)) {
            let p = img.get(x, y);
            if (0..3).all(|i| (p[i] - c[i]).abs() < 0.08) {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn boxed_draws_a_box_behind_the_word_being_spoken_only() {
    let h = helper(1);
    let (mut s, cid, _) = session(&h, "boxed", (270, 480));
    s.execute("ai.captions", json!({"style": "boxed", "boxColor": "#e53935", "wait": true})).unwrap();
    let boxes: Vec<Layer> =
        s.active_comp().unwrap().layers.iter().filter(|l| matches!(l.source, LayerSource::Shape) && l.comment == "Kinetic Captions").cloned().collect();
    assert_eq!(boxes.len(), captions_of(&s).len(), "a box per caption");
    let red = [229.0 / 255.0, 57.0 / 255.0, 53.0 / 255.0];
    let all = [0, 0, 270, 480];
    let frame = |s: &Session, x: f64| s.render(cid, Tick::from_seconds_f64(x), RenderOpts { scale: 1.0, ..Default::default() });
    let (a, b) = (frame(&s, 1.1), frame(&s, 2.1));
    let (na, nb) = (count_colour(&a, red, all), count_colour(&b, red, all));
    assert!(na > 20 && nb > 20, "a box shows while a word is spoken: {na} {nb}");
    assert_eq!(count_colour(&frame(&s, 1.4), red, all), 0, "no box in a pause");
    // the box moves with the word: the red pixels' centre moves right from w1 to w3
    let centre = |img: &Image| {
        let (mut sx, mut n) = (0i64, 0i64);
        for y in 0..i64::from(img.height) {
            for x in 0..i64::from(img.width) {
                let p = img.get(x, y);
                if (0..3).all(|i| (p[i] - red[i]).abs() < 0.08) {
                    sx += x;
                    n += 1;
                }
            }
        }
        sx / n.max(1)
    };
    assert!(centre(&b) > centre(&a), "{} {}", centre(&a), centre(&b));
}

/// The comp-space bounds of a caption's text.
fn caption_bounds(l: &Layer) -> [f64; 4] {
    let KV::Text(doc) = &l.props.prop("text/sourceText").unwrap().value else { panic!() };
    let b = text_bounds(doc).unwrap();
    let KV::Vec3(p) = l.props.prop("transform/position").unwrap().value else { panic!() };
    [b[0] + p[0], b[1] + p[1], b[2] + p[0], b[3] + p[1]]
}

#[test]
fn captions_stay_inside_the_vertical_safe_area_even_when_long() {
    let h = FakeHelper::start(Script {
        features: vec!["transcribe".into()],
        steps: 0,
        result: ResultMode::Files {
            files: vec![(
                "transcript.json".into(),
                json!({"words": [
                    {"text": "Supercalifragilisticexpialidocious", "start": 1.0, "end": 1.6},
                    {"text": "and", "start": 1.7, "end": 1.8},
                    {"text": "more", "start": 1.9, "end": 2.0},
                ]})
                .to_string()
                .into_bytes(),
            )],
            meta: json!({}),
        },
        ..Default::default()
    })
    .unwrap();
    for (pos, style) in [("bottom", "pop"), ("top", "karaoke"), ("middle", "boxed")] {
        let (mut s, _, _) = session(&h, &format!("safe-{pos}"), (1080, 1920));
        s.execute("ai.captions", json!({"position": pos, "style": style, "size": 120, "wait": true})).unwrap();
        let safe = safe_area(1080.0, 1920.0, None);
        assert_eq!(safe, safe_area(1080.0, 1920.0, Some(true)), "a portrait comp uses the vertical safe area");
        let caps = captions_of(&s);
        assert!(!caps.is_empty());
        for c in caps {
            let mut b = caption_bounds(&c);
            if style == "pop" {
                // the popped word may grow past the text's own bounds, by half its growth a side
                let KV::Text(doc) = &c.props.prop("text/sourceText").unwrap().value else { panic!() };
                let room = pop_room(doc, &Options { style: Style::Pop, ..Default::default() });
                assert!(room > 0.0);
                b[0] -= room / 2.0;
                b[2] += room / 2.0;
            }
            assert!(b[0] >= safe[0] - 0.5 && b[2] <= safe[2] + 0.5 && b[1] >= safe[1] - 0.5 && b[3] <= safe[3] + 0.5, "{pos}: {b:?} outside {safe:?}");
            match pos {
                "bottom" => assert!((b[3] - safe[3]).abs() < 1.0, "sits on the bottom margin"),
                "top" => assert!((b[1] - safe[1]).abs() < 1.0, "hangs from the top margin"),
                _ => assert!(((b[1] + b[3]) / 2.0 - (safe[1] + safe[3]) / 2.0).abs() < 1.0),
            }
        }
    }
}

#[test]
fn the_vertical_safe_area_keeps_more_clear_than_title_safe() {
    let (v, t) = (safe_area(1080.0, 1920.0, Some(true)), safe_area(1080.0, 1920.0, Some(false)));
    assert!(v[3] < t[3] && v[1] > t[1], "{v:?} {t:?}");
    assert_eq!(safe_area(1920.0, 1080.0, None), safe_area(1920.0, 1080.0, Some(false)), "a landscape comp uses title safe");
}

#[test]
fn many_words_make_bounded_captions_that_never_overlap() {
    let words: Vec<Value> =
        (0..600).map(|i| json!({"text": format!("word{i}"), "start": 0.5 + i as f64 * 0.012, "end": 0.5 + i as f64 * 0.012 + 0.01})).collect();
    let h = FakeHelper::start(Script {
        features: vec!["transcribe".into()],
        steps: 0,
        result: ResultMode::Files { files: vec![("transcript.json".into(), json!({"words": words}).to_string().into_bytes())], meta: json!({}) },
        ..Default::default()
    })
    .unwrap();
    let (mut s, _, _) = session(&h, "many", (270, 480));
    let r = s.execute("ai.captions", json!({"wait": true})).unwrap();
    let mut caps = captions_of(&s);
    caps.sort_by_key(|c| c.in_point);
    assert!(caps.windows(2).all(|p| p[0].out_point <= p[1].in_point), "one caption at a time");
    // 600 words in about 7 s, faster than the frames: the words past the layer's end are dropped,
    // the others share frames but never drift from the speech
    let kept = r["words"].as_u64().unwrap() as usize;
    assert!(kept < 600 && kept + r["dropped"].as_u64().unwrap() as usize == 600, "{r}");
    let starts = word_starts(&s);
    assert_eq!(starts.len(), kept);
    for (w, t) in &starts {
        let i: f64 = w.trim_start_matches("word").parse().unwrap();
        assert!(near(*t, 0.5 + i * 0.012), "{w} at {t:?}");
    }
}
