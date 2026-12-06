//! The Audio Definition Model (ITU-R BS.2076-2) of BW64 files (ITU-R BS.2088-1), read and written: which channels of a file are the loudspeakers of a bed, which
//! are objects, and where those are when. `write` and `read` know the two chunks (`axml`, `chna`), `file` the file around them. The sound itself is for others.
#![forbid(unsafe_code)]
mod common;
pub mod file;
mod place;
mod read;
mod time;
mod write;
mod xml;

pub use common::Speaker;
pub use read::read;
pub use write::write;

/// A programme. Times are in samples from its start.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub name: String,
    /// Samples in a second.
    pub rate: u32,
    pub frames: u64,
    pub loudness: Option<Loudness>,
    pub items: Vec<Item>,
}
/// Of the whole programme (ITU-R BS.1770): LUFS, LU and dBTP, as far as it was measured.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Loudness {
    pub integrated: Option<f64>,
    pub range: Option<f64>,
    pub max_true_peak: Option<f64>,
    pub max_momentary: Option<f64>,
    pub max_short: Option<f64>,
}
/// A bed or an object, and when it is heard: from `start` up to `end`.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    pub start: u64,
    pub end: u64,
    /// Linear.
    pub gain: f64,
    /// 10 is never left out, 0 is left out first.
    pub importance: u8,
    pub content: Content,
    /// The channels of the file that have its sound, from 0: one for each loudspeaker of a bed, one for an object.
    pub tracks: Vec<usize>,
    pub kind: Kind,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Bed { speakers: Vec<Speaker> },
    Object { blocks: Vec<Block> },
}
/// Where an object is from `at` on, for `dur` samples: both from the start of the item.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    pub at: u64,
    pub dur: u64,
    /// Degrees: 0 is ahead, positive to the LEFT.
    pub azimuth: f64,
    /// Degrees: positive is up.
    pub elevation: f64,
    /// 1 is where the loudspeakers are.
    pub distance: f64,
    /// Linear.
    pub gain: f64,
    /// Degrees.
    pub width: f64,
    /// Degrees.
    pub height: f64,
    /// 0 to 1.
    pub depth: f64,
    /// 0 to 1.
    pub diffuse: f64,
    /// `None`: it moves here from the place of the block before during the whole of this one. Else it takes so many samples for it, and then stays.
    pub jump: Option<u64>,
}
impl Default for Block {
    fn default() -> Block {
        Block {
            at: 0,
            dur: 0,
            azimuth: 0.0,
            elevation: 0.0,
            distance: 1.0,
            gain: 1.0,
            width: 0.0,
            height: 0.0,
            depth: 0.0,
            diffuse: 0.0,
            jump: None,
        }
    }
}
/// What is heard (ITU-R BS.2076-2 5.7.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Content {
    /// Nothing is said of it.
    #[default]
    Unsaid,
    NoDialogue,
    Music,
    Effect,
    /// Speech of a kind that is not said.
    Speech,
    Dialogue,
    VoiceOver,
    SpokenSubtitle,
    AudioDescription,
    Commentary,
    Emergency,
    /// Speech and other sound of a kind that is not said.
    Mixture,
    CompleteMain,
    Mixed,
    HearingImpaired,
}
/// ITU-R BS.2076-2 Tables 33 and 34: `dialogue`, its attribute and the value of that; behind them the name of the content that is written.
const CONTENTS: [(Content, u8, u8, &str); 14] = [
    (Content::NoDialogue, 0, 0, "No dialogue"),
    (Content::Music, 0, 1, "Music"),
    (Content::Effect, 0, 2, "Effects"),
    (Content::Speech, 1, 0, "Speech"),
    (Content::Dialogue, 1, 1, "Dialogue"),
    (Content::VoiceOver, 1, 2, "Voice over"),
    (Content::SpokenSubtitle, 1, 3, "Spoken subtitle"),
    (Content::AudioDescription, 1, 4, "Audio description"),
    (Content::Commentary, 1, 5, "Commentary"),
    (Content::Emergency, 1, 6, "Emergency"),
    (Content::Mixture, 2, 0, "Mixture"),
    (Content::CompleteMain, 2, 1, "Complete main"),
    (Content::Mixed, 2, 2, "Mixed"),
    (Content::HearingImpaired, 2, 3, "Hearing impaired"),
];
const CONTENT_KINDS: [&str; 3] = ["nonDialogueContentKind", "dialogueContentKind", "mixedContentKind"];

/// What numbers may be, read and written alike.
mod limits {
    use std::ops::RangeInclusive;
    pub const AZIMUTH: RangeInclusive<f64> = -180.0..=180.0;
    pub const ELEVATION: RangeInclusive<f64> = -90.0..=90.0;
    pub const DISTANCE: RangeInclusive<f64> = 0.0..=1e6;
    pub const GAIN: RangeInclusive<f64> = -1e6..=1e6;
    pub const ANGLE: RangeInclusive<f64> = 0.0..=360.0;
    pub const PART: RangeInclusive<f64> = 0.0..=1.0;
    pub const LOUDNESS: RangeInclusive<f64> = -1e3..=1e3;
}
