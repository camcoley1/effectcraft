# Render fidelity harness

`effectcraft-fidelity` (`crates/fidelity`) renders every composition of the After Effects test
corpus on the CPU and compares two sets of frames with a tolerance. It is the frame half of the
[gaps.md](../gaps.md) fidelity item: it can compare EffectCraft with frames rendered by After
Effects, or two EffectCraft revisions with each other. It changes nothing in the renderer.

## Render

```sh
cargo xtask aep-corpus                         # the pinned projects, into corpus/aep
cargo run -p effectcraft-fidelity --release -- render --out fidelity/effectcraft
```

Options: `--samples N` frames per composition (default 3: the first, the middle and the last
frame), `--scale S` (default 1, full resolution), `--only FILE` (repeatable) for some projects,
`--corpus DIR` and `--lock FILE` for other locations. A project is rendered only when its SHA-256
matches `crates/aep/tests/fixtures/corpus.lock`.

Each project is imported into a fresh headless session (`effectcraft_host::session()`, so
expressions run as in the app) with `file.importAep` and `allowLosses`, and every composition it
holds is rendered with `RenderOpts::default()` at the given scale: Best quality, motion blur as
the composition sets it, the CPU backend. Footage the corpus does not ship arrives missing, as in
the app.

The folder holds:

- `frames/<file>/<composition>/f<frame>.png`: 16-bit straight-alpha RGBA. `<file>` is the project
  name with `.` replaced by `_`; `<composition>` is the composition's name with unsafe characters
  replaced by `_` and `~2`, `~3`… added for repeated names, in file order. Values above 1
  (over-range light at 32 bpc) are clipped, as any PNG of the frame would clip them.
- `manifest.json`: per project its hash, how many compositions rendered, the importer's losses
  and any error; per frame its composition, frame number, time, size, the match names of the
  enabled effects on the composition's layers and the PNG's hash.
- `by-effect.json`: every effect match name with the frames that show it (`(no effect)` for
  compositions without effects). A frame with two effects is listed under both.
- `references-needed.csv`: the same frames as a list for another renderer to provide (path,
  project, composition, frame, seconds, size, effects).
- `SHA256SUMS`: the hash of every file above.

## Compare

```sh
cargo run -p effectcraft-fidelity --release -- compare \
    --reference fidelity/after-effects --candidate fidelity/effectcraft --out fidelity/report
```

Both folders need a `SHA256SUMS`; a frame is read only when it is listed there with the hash it
has (others are listed as unreadable), so a reference set cannot change without the change
showing. `manifest.json` is optional on the reference side; frame metadata then comes from the
candidate.

Pixels are compared premultiplied, so colour under a transparent pixel is no difference. A
pixel's difference is its largest channel difference in 8-bit levels; up to `--tolerance` levels
(default 2) counts as equal, which absorbs rounding, dithering and 8 against 16 bits. A frame's
score is the mean, over all its pixels, of how far each pixel is beyond the tolerance: 0 within
tolerance, about 1 for 1% of the frame off by 100 levels. Frames of different sizes rank first.
`compare.md` lists the `--top` worst frames and every effect (worst frame, mean score, frames
beyond the tolerance), plus frames missing on either side; `compare.json` holds everything,
including each frame's mean and largest channel difference (from
`effectcraft_effects::fidelity::compare_frames`) and the box of the pixels beyond the tolerance.

## Reference frames from After Effects

The pinned corpus holds projects, not After Effects frames, and After Effects frames are not
committed to any repository ([gaps.md](../gaps.md): they stay local). To compare with After
Effects, render the frames of `references-needed.csv` in After Effects into a local folder of the
same layout:

1. Open the corpus project the `file` column names (`corpus/aep/<file>`).
2. For each row, render the composition named in `comp` at frame `frame` (time `seconds` from the
   composition's start; the frame number counts from 0 whatever the composition's start frame).
   Render Settings: Best quality, Full resolution, the composition's own motion blur and frame
   blending. Output Module: PNG, RGB + Alpha, Straight (unmatted), Trillions of Colors (16 bpc)
   if offered, else Millions of Colors.
3. Save it as `<folder>/<path>` (the `path` column, for example
   `frames/effects_aep/120-fx-blur/f00012.png`).
4. Pin the folder: `cd <folder> && find frames -name '*.png' | sort | xargs shasum -a 256 > SHA256SUMS`
   (`sha256sum` on Linux).
5. Compare as above, with `--reference <folder>`.

Keep the folder out of git (`fidelity/` is ignored). Record the After Effects version and the
colour settings (working space, bit depth, linearize) with the report, since they change the
frames.

## Not covered

- The GPU compositor (`effectcraft-gpu`): it needs a GPU, and is checked against the CPU renderer
  by its own tests.
- Audio, and values that do not show in pixels (compare evaluated values for those).
- Frames between the sampled ones: raise `--samples` for animation-heavy cases.
