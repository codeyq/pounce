//! Timeline edit operations: functions from one sound project to another. On `Err` the project is exactly as before, also outside
//! `Document::edit`. An operation does what was asked or fails with the reason and the allowed range; the only clamps are the ones
//! stated here, and they are returned (`trim`, `roll`, `slip`, `slide`, `set_transition`).
//!  * Times are timeline flicks; results land on the timeline's frame grid, for audio too.
//!  * Locked tracks are never modified: error when directly targeted, and when an edit would change a linked partner on one (`locked.rs`);
//!    skipped when only affected through a ripple or sync lock.
//!  * Linked clips (same non-zero `Clip::link`) are edited together when `linked` is true. Cutting a link gives the right-hand parts
//!    a link of their own, unless a partner that was not cut still holds both sides together.
//!  * Ripple edits (`ripple.rs`, G-97) move what begins at or after the edit point, on the edited tracks and those that follow
//!    (`RippleTracks`: by default unlocked tracks with `sync_lock`), and sequence markers. Only the edit's own target tracks are ever
//!    cut. A track that cannot follow stays whole and is named in the `RippleReport`. Linked captions belong to the edit of their
//!    clip: they lose what they say in time that closes. A ripple that changes or moves a clip
//!    whose linked partner lies on a locked track is refused.
//!  * Content stays put: keyframes, clip markers and the source frame at each moment survive every cut, trim and move.
//!  * Head/tail transitions stay attached to their clip, are clamped to the clip lengths, and a head transition is dropped only
//!    when its clip is deleted. Fades are clamped to the clip.
use crate::model::*;
use pn_base::*;
use serde::{Deserialize, Serialize};

mod align;
mod apart;
mod arrange;
mod attributes;
mod auto_select;
mod build;
mod chapters;
mod cleanup;
mod clipboard;
mod comp;
mod compare;
mod durations;
mod follow;
mod gaps;
pub mod gapless;
pub mod layers;
pub mod compound;
mod grade;
mod grade_ripple;
mod handles;
mod kept;
mod keys_go;
mod locked;
mod markers;
mod marks;
mod nearest;
mod multicam;
mod multicam_gaps;
mod nest;
mod outlines;
mod photos;
mod place;
mod points;
mod refit;
mod primitives;
pub mod ramps;
mod range;
mod replace;
mod retime;
mod ripple;
mod sound;
mod set_source;
mod shared;
mod shared_nodes;
mod source;
mod swap;
mod synced;
mod takes;
mod tracks;
mod transaction;
mod trim;
mod trim_set;
pub mod warp;
mod whole;
pub use align::*;
pub use arrange::*;
pub use attributes::*;
pub use auto_select::*;
pub use build::*;
pub use chapters::*;
pub use cleanup::*;
pub use clipboard::*;
pub use comp::*;
pub use compare::{Difference, Compared, compare, pair_clips, same_source, take_over, take_over_from, in_these_numbers, in_here, come_back, InHere, Line, Others, States};
pub use durations::*;
pub use gaps::*;
pub use grade::*;
pub use grade_ripple::*;
pub use handles::*;
pub use kept::*;
pub use locked::{held_why, kept_places, lock_track, open_places, unlink_widows};
pub use marks::*;
pub use nearest::*;
pub use multicam::*;
pub use multicam_gaps::*;
pub use nest::*;
pub(crate) use refit::filled;
pub use refit::{Followed, Left, along, clip_into, clip_reshaped, following, grade_into, resize, set_frame};
pub use photos::{PhotoLook, PhotoLooks, group_as, painted_too, photo_as, photo_edit, photo_edit_plain, photos_developed, raw_came, second, spread_photos};
pub(crate) use photos::{apart as photos_apart, rejected as photos_rejected};
pub use place::*;
pub use points::*;
pub use range::*;
pub use replace::*;
pub use retime::*;
pub use ripple::{RippleMoved, RippleOptions, RippleReport, RippleTracks, following_links, rippling};
pub use sound::*;
pub use set_source::set_source;
pub use shared::*;
pub use shared_nodes::*;
pub use source::{handle_head, handle_tail};
pub use swap::*;
pub use synced::*;
pub use takes::*;
pub use tracks::*;
pub use trim::*;
pub use trim_set::*;
pub(crate) use arrange::content_goes_on;
pub use primitives::{fresh_fx, fresh_ids, fresh_where_taken, lives};
pub(crate) use primitives::{after_cut, before_cut, fresh_grade, trim_head, trim_tail};
pub(crate) use source::{Src, nests};
pub use transaction::settle_sequence;

/// Clip speeds an edit accepts (1 = 100 %).
pub const SPEED_MIN: f64 = 0.01;
pub const SPEED_MAX: f64 = 100.0;

/// What to put on the timeline.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SourceSpec {
    pub kind: ClipKind,
    /// Media: media id. Compound/Multicam: `sequence`.
    pub media: Id,
    pub sequence: Id,
    /// Comp: the composition.
    pub comp: Id,
    /// Generator schema id, or title preset id for Title ("" = basic).
    pub generator: String,
    /// Media time range; None = whole media. Title/Generator/Adjustment/still: out - in = duration (default 5 s).
    pub src_in: Option<Time>,
    pub src_out: Option<Time>,
    pub want_video: bool,
    pub want_audio: bool,
    pub video_stream: u32,
    /// Streams of sound; None = all but ambisonic ones that lie beside others.
    pub sound_streams: Option<Vec<u32>>,
    pub speed: f64,
    pub name: Option<String>,
    /// Marks of the sound in source time, where they are not those of the picture.
    pub sound_in: Option<Time>,
    pub sound_out: Option<Time>,
    /// A timeline: taken apart into its clips where it is placed; None = as it says itself (`Sequence::decompose`).
    pub decompose: Option<bool>,
}
impl Default for SourceSpec { fn default() -> Self { SourceSpec { kind: ClipKind::Media, media: 0, sequence: 0, comp: 0, generator: String::new(), src_in: None, src_out: None, want_video: true, want_audio: true, video_stream: 0, sound_streams: None, speed: 1.0, name: None, sound_in: None, sound_out: None, decompose: None } } }
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceMode {
    /// Split + ripple right.
    Insert,
    #[default] Overwrite,
    /// End of the target track.
    Append,
    /// First free track above the target, created if needed.
    PlaceOnTop,
    /// Replaces the clip under t, keeps its duration, grade and transform.
    Replace,
    /// Overwrite [t, t+fill) changing speed.
    FitToFill,
    /// Replace the clip under t and ripple the difference.
    RippleOverwrite,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct Placed { pub video: Vec<Id>, pub audio: Vec<Id>, pub start: Time, pub end: Time }
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PasteAttrs { pub grade: bool, pub transform: bool, pub fx: bool, pub audio: bool, pub afx: bool, pub speed: bool, pub pipeline: bool, pub title_style: bool }
