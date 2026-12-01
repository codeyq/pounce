//! Procedural camera footage, test patterns, music and sound for exercising Pounce without real clips.
//!
//! * Scenes (`scenes::SCENES`) render scene-linear Rec.2020 radiance on the GPU; `encode` turns them into the exact code values of a camera
//!   profile (`profile::profiles`), `sink` writes the movie and `vendor` adds the camera's metadata, tracks and sidecars.
//! * `generate` makes one clip, `demo_kit` the whole travel-film kit with music, narration, effects, patterns and `manifest.json`.
//! * Everything is deterministic for a seed (up to the video encoder).
#![forbid(unsafe_code)]
pub mod atmos;
pub mod audio;
pub mod clip;
pub mod encode;
pub mod engine;
pub mod kit;
pub mod math;
pub mod mp4;
pub mod ocean;
pub mod patterns;
pub mod png;
pub mod profile;
pub mod scenes;
pub mod sink;
pub mod terrain;
pub mod vendor;

use pn_base::*;
use std::path::Path;

/// Render `scene` as shot by `camera`. `wb_shift`: (mired, tint) deviation from D65. Returns the manifest entry.
pub fn generate(scene: &str, camera: &str, seconds: f32, fps: FrameRate, size: (u32, u32), out_path: &Path, exposure_offset: f32, wb_shift: (f32, f32)) -> Result<serde_json::Value> {
    let g = engine::Gfx::new(1.0)?;
    let mut j = clip::Job::new(scene, camera, out_path);
    (j.seconds, j.rate, j.size, j.exposure, j.wb_mired, j.tint) = (seconds, fps, size, exposure_offset, wb_shift.0, wb_shift.1);
    clip::generate(&g, &j, &mut |_, _, _| {})
}
/// The complete kit under `out`: clips, patterns, sound, manifest.json. Resumable; finished items are skipped.
pub fn demo_kit(out: &Path) -> Result<()> {
    kit::sound(out)?;
    kit::patterns(out, &[])?;
    kit::clips(&engine::Gfx::new(1.0)?, out, &[], false)
}
