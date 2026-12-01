//! A cut as data: what is shown when, and why. People and agents read it, change it, and have it applied.
use crate::facts::{Sample, Shot};
use pn_base::*;

use serde::{Deserialize, Serialize};

/// One reason for a decision, with the number behind it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reason {
    pub what: String,
    pub value: f64,
    /// What it added to the choice; negative speaks against it.
    pub weight: f32,
    pub text: String,
}
impl Reason {
    pub fn new(what: &str, value: f64, weight: f32, text: String) -> Reason {
        Reason { what: what.into(), value: (value * 1000.0).round() / 1000.0, weight: (weight * 1000.0).round() / 1000.0, text }
    }
}
/// Another shot that could stand there.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Other {
    pub media: Id,
    pub name: String,
    pub shot: usize,
    /// Source seconds.
    pub at: f64,
    /// Less than the chosen one by this much.
    pub behind: f32,
    pub text: String,
    /// Source seconds that it lasts, when it is said again: it stands in the timeline as another take. 0: another shot, which has no length of its own.
    #[serde(skip_serializing_if = "none")]
    pub secs: f64,
}
fn none(x: &f64) -> bool {
    *x == 0.0
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cut {
    /// Frames of the timeline.
    pub start: i64,
    pub frames: i64,
    /// Video track, 1 = the lowest.
    pub track: u32,
    pub media: Id,
    pub name: String,
    /// Number of the shot within the media.
    pub shot: usize,
    /// Source seconds of its first frame.
    pub at: f64,
    /// With the sound that was recorded with it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub sound: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub section: String,
    /// What is said, or shown.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    pub score: f32,
    pub why: Vec<Reason>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<Other>,
}
impl Cut {
    pub fn end(&self) -> i64 {
        self.start + self.frames
    }
    pub fn secs(&self, r: FrameRate) -> f64 {
        self.frames as f64 / r.fps()
    }
}
/// Sound that lies under the pictures.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bed {
    pub media: Id,
    /// music | voice
    pub role: String,
    pub start: i64,
    pub frames: i64,
    /// Source seconds.
    pub at: f64,
    /// Frames.
    pub fade_out: i64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<Other>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Words {
    pub start: i64,
    pub frames: i64,
    pub preset: String,
    pub text: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub start: i64,
    pub name: String,
    pub text: String,
}
/// Footage that was not used, and why.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Left {
    pub media: Id,
    pub name: String,
    pub shot: usize,
    pub why: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    /// montage | rough_cut | highlights
    pub kind: String,
    pub seed: u64,
    pub rate: FrameRate,
    pub size: [u32; 2],
    pub frames: i64,
    /// In time order per track.
    pub cuts: Vec<Cut>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub beds: Vec<Bed>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub titles: Vec<Words>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<Note>,
    /// What was not possible as asked, and other things to know.
    pub notes: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<Left>,
}
impl Plan {
    pub fn secs(&self) -> f64 {
        self.frames as f64 / self.rate.fps()
    }
    /// What a person sees from frame to frame: the highest track that has something.
    pub fn visible(&self) -> Vec<(i64, i64, usize)> {
        let mut edges: Vec<i64> = self.cuts.iter().flat_map(|c| [c.start, c.end()]).collect();
        edges.sort_unstable();
        edges.dedup();
        let mut out: Vec<(i64, i64, usize)> = vec![];
        for w in edges.windows(2) {
            let top = (0..self.cuts.len()).filter(|i| self.cuts[*i].start <= w[0] && self.cuts[*i].end() >= w[1]).max_by_key(|i| self.cuts[*i].track);
            let Some(i) = top else { continue };
            match out.last_mut() {
                Some(l) if l.2 == i && l.1 == w[0] => l.1 = w[1],
                _ => out.push((w[0], w[1], i)),
            }
        }
        out
    }
    /// What is wrong with it: plans come back changed.
    pub fn problems(&self) -> Vec<String> {
        let mut v = vec![];
        if self.rate.num <= 0 || self.rate.den <= 0 {
            v.push("rate is missing".to_string());
        }
        for (i, c) in self.cuts.iter().enumerate() {
            if c.frames < 1 || c.start < 0 {
                v.push(format!("cuts[{i}]: start {} and frames {} leave nothing to show", c.start, c.frames));
            }
            if c.media == 0 || !c.at.is_finite() || c.at < 0.0 {
                v.push(format!("cuts[{i}]: media and at (source seconds, not negative) are needed"));
            }
            if !(1..=8).contains(&c.track) {
                v.push(format!("cuts[{i}]: track {} is not 1 to 8", c.track));
            }
            for (j, d) in self.cuts.iter().enumerate().skip(i + 1) {
                if c.track == d.track && c.start < d.end() && d.start < c.end() {
                    v.push(format!("cuts[{i}] and cuts[{j}] overlap on track {}", c.track));
                }
            }
        }
        v
    }
}

// ------------------------------------------------------------------ two pictures next to each other
/// What changes at a cut.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize)]
pub struct Joint {
    /// Step of the lightness, OKLab.
    pub light: f32,
    /// Step of the colour, OKLab a and b.
    pub colour: f32,
    /// Cosine between the movements of both pictures; None when one of them stands still.
    pub turn: Option<f32>,
    /// How far the eye has to go, fraction of the picture.
    pub eye: f32,
    /// 0 unrelated .. 1 the same picture.
    pub alike: f32,
}
/// Slower movement is not seen as a direction (picture heights per second).
const STILL: f32 = 0.04;
pub fn joint(a: &Sample, b: &Sample) -> Joint {
    let (p, q) = (a.flow, b.flow);
    let (lp, lq) = (p[0].hypot(p[1]), q[0].hypot(q[1]));
    Joint {
        light: (a.lab[0] - b.lab[0]).abs(),
        colour: (a.lab[1] - b.lab[1]).hypot(a.lab[2] - b.lab[2]),
        turn: (lp > STILL && lq > STILL).then(|| (p[0] * q[0] + p[1] * q[1]) / (lp * lq)),
        eye: (a.eye[0] - b.eye[0]).hypot(a.eye[1] - b.eye[1]),
        alike: a.print.likeness(&b.print),
    }
}
/// The pictures at both ends of a stretch of a shot.
pub fn ends(s: &Shot, at: f64, secs: f64) -> Option<(&Sample, &Sample)> {
    Some((s.near(at + 0.1)?, s.near(at + secs - 0.1)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_highest_track_is_seen_and_overlaps_are_found() {
        let c = |track, start, frames| Cut { track, start, frames, media: 1, ..Default::default() };
        let p = Plan { rate: FrameRate::new(25, 1), cuts: vec![c(1, 0, 50), c(1, 50, 50), c(2, 40, 20)], ..Default::default() };
        assert_eq!(p.visible(), vec![(0, 40, 0), (40, 60, 2), (60, 100, 1)]);
        assert!(p.problems().is_empty());
        let mut q = p.clone();
        q.cuts[1].start = 49;
        q.cuts[0].frames = 0;
        q.cuts[0].at = f64::NAN;
        let e = q.problems().join("; ");
        assert!(e.contains("leave nothing") && e.contains("at (source"), "{e}");
        let mut q = p;
        q.cuts[1].start = 49;
        assert!(q.problems()[0].contains("overlap"));
    }
}
