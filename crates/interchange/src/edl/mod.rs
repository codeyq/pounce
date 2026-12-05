//! CMX 3600 edit decision lists. One list per video track; audio channels A1 to A4 go with the first. What the format has no field for but a
//! reader can use (frame rate, start of the timeline, exact speed, place of the cut under a dissolve) is in comments, which other readers skip.
mod counts;
mod markers;
mod read;
mod speed;
mod write;
pub(crate) use markers::{read_markers, write_markers};
pub use counts::told as edl_counts;
pub(crate) use read::read;
pub(crate) use write::write;

const REEL_LEN: usize = 8;
/// Reels that are not media.
const BLACK: &str = "BL";
const AUX: &str = "AX";

/// Comment keys of our own.
const C_RATE: &str = "FRAME RATE";
const C_START: &str = "TIMELINE START";
const C_SPEED: &str = "SPEED";
const C_CUT: &str = "CUT POINT";
const C_REEL: &str = "REEL NAME";
