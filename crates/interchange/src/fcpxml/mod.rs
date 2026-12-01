//! FCPXML 1.10 to 1.14. The bottom video track is the primary storyline, other tracks are connected lanes (sound below), tracks with transitions
//! become connected storylines, and sound that runs with its picture stays in the same clip. Times are rational seconds throughout.
mod adjust;
#[cfg(test)]
mod grammar;
mod lanes;
mod read;
mod resources;
mod retime;
mod title;
mod write;
pub(crate) use read::read;
pub(crate) use write::write;

use pn_base::*;
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FcpxmlVersion {
    /// Final Cut Pro 10.6 and later.
    #[default]
    #[serde(rename = "1.10")]
    V1_10,
    #[serde(rename = "1.11")]
    V1_11,
    #[serde(rename = "1.12")]
    V1_12,
    #[serde(rename = "1.13")]
    V1_13,
    /// Final Cut Pro 12.2.
    #[serde(rename = "1.14")]
    V1_14,
}
impl FcpxmlVersion {
    pub const ALL: [FcpxmlVersion; 5] = [Self::V1_10, Self::V1_11, Self::V1_12, Self::V1_13, Self::V1_14];
    pub fn text(self) -> &'static str {
        ["1.10", "1.11", "1.12", "1.13", "1.14"][self as usize]
    }
    pub fn named(text: &str) -> Option<FcpxmlVersion> {
        Self::ALL.into_iter().find(|v| v.text() == text)
    }
}
/// Blend modes of Final Cut Pro by number.
const BLENDS: [(&str, i64); 16] = [
    ("normal", 0),
    ("subtract", 2),
    ("darken", 3),
    ("multiply", 4),
    ("color_burn", 5),
    ("linear_burn", 6),
    ("add", 8),
    ("lighten", 9),
    ("screen", 10),
    ("color_dodge", 11),
    ("overlay", 14),
    ("soft_light", 15),
    ("hard_light", 16),
    ("difference", 22),
    ("exclusion", 23),
    ("stencil_alpha", 25),
];
const BLENDS_MORE: [(&str, i64); 4] = [("stencil_luma", 26), ("vivid_light", 17), ("linear_light", 18), ("pin_light", 19)];
fn blend_number(id: &str) -> Option<i64> {
    BLENDS.iter().chain(&BLENDS_MORE).find(|b| b.0 == id).map(|b| b.1)
}
fn blend_id(n: i64) -> Option<&'static str> {
    BLENDS.iter().chain(&BLENDS_MORE).find(|b| b.1 == n).map(|b| b.0)
}

const AUDIO_CROSSFADE: &str = "FFAudioTransition";
const BASIC_TITLE: &str = ".../Titles.localized/Bumper:Opener.localized/Basic Title.localized/Basic Title.moti";
/// Title position of the basic title.
const TITLE_POSITION: &str = "9999/999166631/999166633/1/100/101";
const REEL_KEY: &str = "com.apple.proapps.studio.reel";

/// Rates that `conform-rate` can name.
const CONFORM: [(&str, FrameRate); 10] = [
    ("23.98", FrameRate::new(24000, 1001)),
    ("24", FrameRate::new(24, 1)),
    ("25", FrameRate::new(25, 1)),
    ("29.97", FrameRate::new(30000, 1001)),
    ("30", FrameRate::new(30, 1)),
    ("47.95", FrameRate::new(48000, 1001)),
    ("48", FrameRate::new(48, 1)),
    ("50", FrameRate::new(50, 1)),
    ("59.94", FrameRate::new(60000, 1001)),
    ("60", FrameRate::new(60, 1)),
];
