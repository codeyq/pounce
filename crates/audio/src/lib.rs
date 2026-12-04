//! Pounce audio engine: channel-strip grade DSP, loudness metering, the sequence mixer, the realtime player, offline rendering and
//! audio analysis. Internal processing is 32-bit float (64-bit inside filters). Safe Rust except `device` (CoreAudio).
#![deny(unsafe_code)]

pub mod analysis;
pub mod au;
pub mod bed;
pub mod device;
pub mod dsp;
mod engine;
pub mod formats;
pub mod fx;
mod graph;
pub mod heard;
pub mod ir;
pub mod listen;
pub mod live;
pub mod loudness;
pub mod meter;
pub mod mixer;
pub mod offline;
mod plan;
pub mod recorded;
pub mod player;
pub mod record;
mod ring;
pub mod source;
mod stretch;
pub mod strip;
mod voice;

pub use meter::{BusMeter, MeterFrame, TrackMeter};
pub use mixer::{Mixer, RenderOpts};
pub use offline::OfflineMix;
pub use plan::{FadeCurve, Plays, crossfades, transition_curve};
pub use player::{DeviceChoice, OFFSET_MAX, Player, PlayerConfig, PlayerStats};
pub use source::{Assets, MediaAssets, MemAsset};
