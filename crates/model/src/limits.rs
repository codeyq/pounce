//! What a value may be, in one place (I-5, I-9). Commands and the fields of the interface take what stands here, an edit that goes beyond is
//! refused before it is stored (`load::beyond`), and opening accepts at least as much: where a file may hold more, it is because earlier
//! versions took it and it shows what it says. Parameters have their ranges in their schemas.

/// Bytes of a name, label or path, and of a text (notes, titles).
pub const NAME: usize = 4096;
pub const TEXT: usize = 1 << 20;
/// Sides of a timeline; even, because pictures are coded in pairs of rows and columns.
pub const SIDE: [u32; 2] = [16, 16384];
/// Hz of a timeline.
pub const SAMPLE_RATE: [u32; 2] = [8_000, 768_000];
pub const SPEED: [f64; 2] = [crate::edit::SPEED_MIN, crate::edit::SPEED_MAX];
/// How much of a LUT or a look: 1 is all of it. More would be an extrapolation of a table into values it was not made for, which every
/// other part of the chain clips in its own way.
pub const MIX: [f32; 2] = [0.0, 1.0];
/// Of the LUT and the look of a recording: above 1 what it does is done further.
pub const LOOKS: [f32; 2] = [0.0, 2.0];
/// Where a transition lies on its cut: 0 = before it, 1 = after it.
pub const ALIGN: [f32; 2] = [0.0, 1.0];
/// Stars; -1 is rejected.
pub const RATING: [i8; 2] = [-1, 5];
/// Stops. Colour commands once took any number: a file may hold more.
pub const EXPOSURE: [f32; 2] = [-8.0, 8.0];
pub const EXPOSURE_IN_FILES: [f32; 2] = [-100.0, 100.0];
/// Nits of the display's peak and of reference white.
pub const PEAK: [f32; 2] = [48.0, 10_000.0];
pub const WHITE: [f32; 2] = [48.0, 1_000.0];
/// Contrast of the rendering for a display, against that of the look.
pub const CONTRAST: [f32; 2] = [0.5, 2.0];
pub const NITS_IN_FILES: [f32; 2] = [1.0, 10_000.0];
/// Points of a track in the interface. Commands once took any number.
pub const TRACK_HEIGHT: [f32; 2] = [0.0, 400.0];
pub const TRACK_HEIGHT_IN_FILES: [f32; 2] = [0.0, 10_000.0];
/// Place of a node in its graph, points of a curve or an outline.
pub const GRAPH: [f32; 2] = [-1e6, 1e6];
pub const POINT: [f32; 2] = [-1000.0, 1000.0];
/// Stabilisation: seconds of smoothing, the largest zoom.
pub const STAB_SMOOTH: [f32; 2] = [0.0, 10.0];
pub const STAB_SMOOTH_IN_FILES: [f32; 2] = [0.0, 1000.0];
pub const STAB_ZOOM: [f32; 2] = [1.01, 3.0];
pub const STAB_ZOOM_IN_FILES: [f32; 2] = [1.0, 10.0];
/// The end of a timeline: 1000 hours.
pub const TIMELINE: pn_base::Time = pn_base::Time(3_600_000 * pn_base::FLICKS);
/// A keyframe lies this far from the head of its clip at most, before it or behind it: 1000 hours.
pub const KEY: pn_base::Time = TIMELINE;
/// Tracks of a kind, grade groups.
pub const TRACKS: usize = 1000;
pub const GROUPS: usize = 2000;
