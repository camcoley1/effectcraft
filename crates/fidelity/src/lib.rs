//! Render fidelity harness for the After Effects test corpus.
//!
//! [`frames::render_corpus`] imports every project of the pinned corpus (`cargo xtask aep-corpus`)
//! into a fresh headless session, renders sample frames of every composition on the CPU and stores
//! them as 16-bit straight-alpha PNGs with a [`manifest::Manifest`] (which composition, frame and
//! effects each frame shows), a per-effect index and a `SHA256SUMS` file.
//! [`compare::compare_dirs`] compares two such frame sets (for example EffectCraft against frames
//! rendered from After Effects, or two EffectCraft revisions) with a per-channel tolerance, and
//! ranks the differences by effect, composition and frame.
//!
//! Every frame set is pinned: a frame is read only when it is listed in its folder's `SHA256SUMS`
//! with the hash it has, so a reference folder cannot change without the change showing.
//! See `docs/fidelity/render-harness.md`.

pub mod compare;
pub mod frames;
pub mod manifest;
pub mod pins;
pub mod png;
