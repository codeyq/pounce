//! Color science: transfer functions, gamuts, color-space registry, LUTs, CDL, curves, display rendering transform, looks.
//! f64 reference implementations here are mirrored by `color.metal`; GPU/CPU agreement is tested in pn-render.
#![forbid(unsafe_code)]
pub mod aces2;
pub mod aces_ids;
pub mod aces_outputs;
pub mod calibrate;
pub mod cdl;
pub mod chart;
pub mod chart_shown;
pub mod clf;
pub mod curve;
pub mod dcp;
pub mod difference;
pub mod dither;
pub mod drt;
pub mod film;
pub mod legal;
pub mod likely;
pub mod looks;
pub mod lut;
pub mod lut_fit;
pub mod lut_text;
pub mod matrix;
pub mod ocio;
pub mod own;
pub mod shown;
pub mod space;
pub mod transfer;
pub mod unpublished;
pub use curve::*;
pub use difference::*;
pub use drt::*;
pub use likely::*;
pub use lut::*;
pub use matrix::*;
pub use space::*;
pub use transfer::*;
pub use unpublished::*;
/// Metal source shared by every grading/compositing shader; behind it the steps of OpenColorIO that `ocio::Chain::code` writes (ocio/steps.metal).
pub const MSL: &str = concat!(include_str!("color.metal"), include_str!("ocio/steps.metal"));
