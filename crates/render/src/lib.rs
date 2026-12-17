//! GPU renderer: turns a `Plan` (a sequence evaluated at a time) plus decoded frames into a composited image.
//! One render pass with programmable blending for all pixel-wise layers; only neighbourhood effects, transitions and nested
//! sequences use intermediate textures. Grades with neighbourhood nodes (noise reduction, blur, effects) run their node graph as
//! fused compute passes into node-space images; only the last fused segment runs inside the compositing pass.
pub mod alpha;
mod alone;
pub mod comp;
pub mod automatic;
mod compose;
mod eyes;
pub mod ends;
pub mod fx;
pub mod grade;
pub mod grade_cache;
mod node_cache;
pub mod held;
pub mod ocio;
mod graph;
mod groups;
pub mod identity;
pub mod keyed;
mod jit;
mod layer;
pub mod lies;
pub mod luts;
pub mod networks;
pub mod mattes;
pub mod optimised;
pub mod output;
pub mod pictures;
pub mod parts;
pub mod plan;
pub mod recorded;
mod resample;
pub mod scopes;
mod seen;
mod shape;
pub mod sizing;
pub mod slice;
mod stages;
pub mod steady;
pub mod three;
pub mod text_ffi;
pub mod titles;
mod tones;
mod trims;
mod titles_area;
pub mod uniforms;
pub mod video_out;
pub mod warp;
pub mod viewer;
pub mod zones;

pub use compose::Renderer;
/// Lets go of every picture that was drawn and kept to be used again: the system has no memory left, or the GPU was made anew.
pub fn forget_pictures() {
    titles::purge();
    grade_cache::GradeCache::global().purge();
    Renderer::forget_nodes();
    comp::purge();
    fx::ml::forget();
    three::forget();
    luts::LutStore::global().renew()
}
/// Files with the masks of an outline over source frames `first..=last` of a media item.
pub fn mask_files(media: u64, stream: u32, o: &Outline, first: i64, last: i64) -> Vec<std::path::PathBuf> {
    pn_vision::mask::pieces(o, first, last).iter().map(|o| pn_vision::mask::file(media, stream, o)).collect()
}
pub use output::*;
pub use plan::*;

use crate::uniforms::*;
use parking_lot::Mutex;
use pn_base::*;
use pn_color::*;
use pn_gpu::*;
use pn_media::{FrameRef, Layout};
use pn_model::schemas::{self, cv};
use pn_model::*;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering::{AcqRel, Acquire, Release};
use std::sync::{Arc, OnceLock};

/// Supplies decoded frames. None = not available (layer is skipped and the result is flagged incomplete).
pub trait Frames {
    fn frame(&self, need: &Need) -> Option<FrameRef>;
}
impl<F: Fn(&Need) -> Option<FrameRef>> Frames for F {
    fn frame(&self, n: &Need) -> Option<FrameRef> {
        self(n)
    }
}

#[derive(Clone, Debug, Default)]
pub struct RenderInfo {
    pub complete: bool,
    pub layers: u32,
    pub passes: u32,
    /// Pictures of nodes that were kept from before (`node_cache`).
    pub kept: u32,
    /// Pictures of nodes of compositions that came from disk, and those that were made for it.
    pub from_disk: u32,
    pub nodes_made: u32,
    /// All node programs were drawn by specialised shaders (there was at least one).
    pub jit: bool,
    /// Node programs drawn by the interpreter while their shaders are being made.
    pub interpreted: u32,
    /// Things that could not be done as asked (missing LUT, failed effect, ...): the picture shows a fallback there.
    pub warnings: Vec<String>,
    /// Effects of plug-ins that the picture was to have and does not, and why (also among the warnings): it is shown, and not delivered.
    pub undrawn: Vec<String>,
    /// Source frames that were not there, or not what their file holds.
    pub lacks: Vec<Lack>,
}
/// A source frame a picture was made without, or with something in its place.
#[derive(Clone, Debug, PartialEq)]
pub struct Lack {
    pub clip: Id,
    pub media: Id,
    /// Media time.
    pub t: Time,
    /// The frame whose place another picture takes; None: nothing was shown.
    pub concealed: Option<i64>,
}
impl RenderInfo {
    pub(crate) fn warn(&mut self, tag: &str, msg: String) {
        logw!(tag, "{msg}");
        self.warnings.push(msg);
    }
}

/// Everything recording functions need about the frame being rendered.
pub(crate) struct Env<'a> {
    pub plan: &'a Plan,
    pub frames: &'a dyn Frames,
    pub q: &'a Queue,
    /// What the layer being prepared will be composited over (only for layers that asked for it).
    pub below: Option<&'a Tex>,
}

/// Compiles shaders on a background thread, so that the first picture, scope, title or effect does not wait for them. Call once at start. What a window
/// shows as soon as there is a project comes first, as urgent as the window itself; the rest is for what somebody may do later.
pub fn warm() {
    (0..AHEAD.len()).for_each(|k| drop(AHEAD[k].compare_exchange(0, 1, AcqRel, Acquire)));
    sys::spawn("pounce.warm", sys::Qos::UserInteractive, || {
        warm_shown();
        sys::set_thread_qos(sys::Qos::UserInitiated);
        warm_rest()
    });
}
/// The same on this thread (tests).
#[doc(hidden)]
pub fn warm_here() {
    warm_shown();
    warm_rest()
}
/// What a window shows as soon as there is a project: on the thread that calls (`warm` makes it as well, and waits for nobody).
pub fn warm_shown() {
    for (k, (what, step)) in SHOWN.into_iter().enumerate() {
        let _ = AHEAD[k].compare_exchange(0, 1, AcqRel, Acquire);
        std::thread::sleep(std::time::Duration::from_millis(SLOWER.load(Acquire)));
        if let Err(e) = step() {
            loge!("render", "compiling shaders of {what} ahead: {e:#}")
        }
        AHEAD[k].store(2, Release)
    }
}
fn warm_rest() {
    for (what, step) in WARM {
        if let Err(e) = step() {
            loge!("render", "compiling shaders of {what} ahead: {e:#}")
        }
    }
}
/// What is drawn on the thread of the interface.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Made {
    Viewer,
    Scopes,
}
/// Its shaders are being made by `warm`: whoever draws a window leaves it out for that moment and does not make them once more meanwhile. False when nobody
/// makes them: then they are made where they are used.
pub fn preparing(what: Made) -> bool {
    AHEAD[what as usize].load(Acquire) == 1
}
/// Milliseconds that each takes longer (tests: the system has most shaders from another time, and a window is never faster than that).
#[doc(hidden)]
pub static SLOWER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// 0: nobody makes it, 1: it is being made, 2: it is there.
static AHEAD: [std::sync::atomic::AtomicU8; 2] = [const { std::sync::atomic::AtomicU8::new(0) }; 2];
const WINDOWS: [Fmt; 3] = [fmt::BGR10A2, fmt::RGBA16F, fmt::RGBA8];
type Step = fn() -> Result<()>;
/// In the order of `Made`.
const SHOWN: [(&str, Step); 2] = [
    ("viewer", || WINDOWS.into_iter().try_for_each(viewer::warm)),
    ("scopes", || WINDOWS.into_iter().try_for_each(scopes::warm)),
];
/// (scenes in space last: what most films use does not wait behind their kernel, which is the largest)
const WARM: [(&str, Step); 7] = [
    ("layers", || Renderer::global().warm()),
    ("titles", titles::warm),
    ("effects", fx::warm),
    ("first uses", fx::first::warm),
    ("delivery", output::warm),
    ("layers of older films", || Renderer::global().warm_older()),
    ("scenes in space", three::warm),
];

/// `Clip::generator` of a watermark that lies on a timeline.
pub const WATERMARK: &str = "watermark";

#[cfg(test)]
mod tests {
    #[test]
    fn everything_compiles_ahead() {
        for (what, step) in super::SHOWN.into_iter().chain(super::WARM) {
            step().unwrap_or_else(|e| panic!("{what}: {e:#}"))
        }
    }
}
