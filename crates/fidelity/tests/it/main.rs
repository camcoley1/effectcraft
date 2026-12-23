//! The fidelity harness: rendering a project into a frame folder, and comparing frame folders.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use effectcraft_fidelity::compare::{Tolerance, compare_dirs};
use effectcraft_fidelity::frames::{Plan, render_corpus};
use effectcraft_fidelity::manifest::{self, NO_EFFECT};
use effectcraft_fidelity::pins;
use effectcraft_fidelity::png::{Frame, encode16};

/// The committed After Effects project with Levels and Glow (crates/aep/tests/fixtures).
fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../aep/tests/fixtures")
}

/// A `w`x`h` opaque frame of one grey level (0 to 255).
fn grey(w: u32, h: u32, level: f32) -> Frame {
    Frame { width: w, height: h, data: vec![[level / 255.0, level / 255.0, level / 255.0, 1.0]; (w * h) as usize] }
}

/// Writes `frames` (path under `frames/`, frame) into `dir` with their pin file.
fn write_set(dir: &Path, frames: &[(&str, &Frame)]) {
    let mut sums = BTreeMap::new();
    for (rel, f) in frames {
        let rel = format!("frames/{rel}");
        let bytes = encode16(f).expect("encode");
        std::fs::create_dir_all(dir.join(&rel).parent().expect("parent")).expect("mkdir");
        std::fs::write(dir.join(&rel), &bytes).expect("write");
        sums.insert(rel, pins::sha256_hex(&bytes));
    }
    std::fs::write(dir.join(pins::SUMS), pins::format_sums(&sums)).expect("sums");
}

#[test]
fn rendering_a_project_twice_gives_the_same_frames_indexed_by_effect() {
    let (a, b) = (tempfile::tempdir().expect("tmp"), tempfile::tempdir().expect("tmp"));
    let plan = Plan { samples: 2, scale: 0.5 };
    let files = vec!["synthetic.aep".to_string()];
    let m = render_corpus(&fixtures(), &files, a.path(), &plan, None).expect("render");
    render_corpus(&fixtures(), &files, b.path(), &plan, None).expect("render again");
    assert!(m.files.iter().all(|f| f.error.is_none()), "{:?}", m.files);
    assert!(!m.frames.is_empty());
    // Every frame is indexed, and the project's effects have frames of their own.
    let index = manifest::by_effect(&m.frames);
    assert!(index.keys().any(|k| k != NO_EFFECT), "{index:?}");
    let r = compare_dirs(a.path(), b.path(), Tolerance { levels: 0.0 }).expect("compare");
    assert_eq!(r.frames.len(), m.frames.len());
    assert!(r.missing_in_reference.is_empty() && r.missing_in_candidate.is_empty() && r.unreadable.is_empty(), "{r:?}");
    assert!(r.frames.iter().all(|f| f.diff.over_fraction == 0.0), "{:?}", r.frames);
}

#[test]
fn differences_within_the_tolerance_count_as_equal_and_bigger_ones_rank_first() {
    let (a, b) = (tempfile::tempdir().expect("tmp"), tempfile::tempdir().expect("tmp"));
    let base = grey(16, 16, 128.0);
    let noisy = grey(16, 16, 129.0);
    let mut small = base.clone();
    small.data[0] = [1.0, 1.0, 1.0, 1.0];
    let mut big = base.clone();
    for p in big.data.iter_mut().take(64) {
        *p = [1.0, 1.0, 1.0, 1.0];
    }
    // Colour under a fully transparent pixel is no difference.
    let (mut clear_a, mut clear_b) = (base.clone(), base.clone());
    clear_a.data[5] = [0.0, 0.0, 0.0, 0.0];
    clear_b.data[5] = [1.0, 0.0, 1.0, 0.0];
    write_set(a.path(), &[("x/noise/f00000.png", &base), ("x/small/f00000.png", &base), ("x/big/f00000.png", &base), ("x/clear/f00000.png", &clear_a)]);
    write_set(b.path(), &[("x/noise/f00000.png", &noisy), ("x/small/f00000.png", &small), ("x/big/f00000.png", &big), ("x/clear/f00000.png", &clear_b)]);
    let r = compare_dirs(a.path(), b.path(), Tolerance::default()).expect("compare");
    let get = |c: &str| r.frames.iter().find(|f| f.comp == c).expect(c).diff.clone();
    assert_eq!(get("noise").over_fraction, 0.0);
    assert_eq!(get("clear").over_fraction, 0.0);
    assert!(get("small").over_fraction > 0.0);
    assert!(get("big").score > get("small").score);
    assert_eq!(r.frames[0].comp, "big");
}

#[test]
fn a_frame_that_does_not_match_its_pin_is_not_compared() {
    let (a, b) = (tempfile::tempdir().expect("tmp"), tempfile::tempdir().expect("tmp"));
    let f = grey(4, 4, 10.0);
    write_set(a.path(), &[("x/c/f00000.png", &f), ("x/d/f00000.png", &f)]);
    write_set(b.path(), &[("x/c/f00000.png", &f), ("x/d/f00000.png", &f)]);
    std::fs::write(a.path().join("frames/x/d/f00000.png"), encode16(&grey(4, 4, 200.0)).expect("encode")).expect("tamper");
    let r = compare_dirs(a.path(), b.path(), Tolerance::default()).expect("compare");
    assert!(r.frames.iter().all(|x| x.comp != "d"));
    assert!(r.unreadable.iter().any(|e| e.contains("x/d/")), "{:?}", r.unreadable);
    // A folder without a pin file is refused as a whole.
    std::fs::remove_file(b.path().join(pins::SUMS)).expect("rm");
    assert!(compare_dirs(a.path(), b.path(), Tolerance::default()).is_err());
}

#[test]
fn frames_of_different_sizes_are_reported_and_ranked_first() {
    let (a, b) = (tempfile::tempdir().expect("tmp"), tempfile::tempdir().expect("tmp"));
    write_set(a.path(), &[("x/sized/f00000.png", &grey(8, 8, 0.0)), ("x/other/f00000.png", &grey(8, 8, 0.0))]);
    write_set(b.path(), &[("x/sized/f00000.png", &grey(8, 4, 0.0)), ("x/other/f00000.png", &grey(8, 8, 255.0))]);
    let r = compare_dirs(a.path(), b.path(), Tolerance::default()).expect("compare");
    assert!(r.frames[0].diff.size_mismatch.is_some());
    assert_eq!(r.frames[0].comp, "sized");
}
