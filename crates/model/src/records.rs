//! What people write beside the cut: comments with drawings, named snapshots, the folders a project works in.
use crate::model::dflt;
use crate::states::{NamedState, StateHash};
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

crate::foreign::lenient!(DrawingKind);

/// A note on a moment of a timeline. The identity is a word of its own, not a number of the project: comments travel between projects and
/// review pages and are recognised when they come back.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Comment {
    pub uid: String,
    /// Timeline time, 0 = the first frame.
    pub t: Time,
    #[serde(skip_serializing_if = "dflt")]
    pub dur: Time,
    #[serde(skip_serializing_if = "dflt")]
    pub author: String,
    /// Seconds since 1970.
    #[serde(skip_serializing_if = "dflt")]
    pub at: u64,
    pub text: String,
    #[serde(skip_serializing_if = "dflt")]
    pub resolved: bool,
    /// Who resolved it.
    #[serde(skip_serializing_if = "dflt")]
    pub resolved_by: String,
    #[serde(skip_serializing_if = "dflt")]
    pub shapes: Vec<Drawing>,
    #[serde(skip_serializing_if = "dflt")]
    pub replies: Vec<Reply>,
}
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Reply {
    pub uid: String,
    #[serde(skip_serializing_if = "dflt")]
    pub author: String,
    #[serde(skip_serializing_if = "dflt")]
    pub at: u64,
    pub text: String,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum DrawingKind {
    /// A line through all points.
    #[default]
    Stroke,
    Line,
    /// Points to the second point.
    Arrow,
    /// Two opposite corners.
    Rectangle,
    /// Two opposite corners of its box.
    Ellipse,
}
/// Something drawn on the picture, independent of its resolution.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Drawing {
    pub kind: DrawingKind,
    /// 0..1 of the picture, (0,0) top left.
    pub points: Vec<[f32; 2]>,
    /// "#rrggbb"
    pub color: String,
    /// Pixels of a 1080-line picture.
    pub width: f32,
}
impl Default for Drawing {
    fn default() -> Self {
        Drawing { kind: DrawingKind::Stroke, points: vec![], color: "#ff453a".into(), width: 6.0 }
    }
}
/// Points of one drawing.
pub const MAX_POINTS: usize = 2048;
impl Drawing {
    /// Why it cannot be drawn.
    pub fn problem(&self) -> Option<String> {
        let need = if self.kind == DrawingKind::Stroke { 1 } else { 2 };
        if self.points.len() < need || self.points.len() > MAX_POINTS {
            return Some(format!("a {} needs {need} to {MAX_POINTS} points, not {}", name(self.kind), self.points.len()));
        }
        if self.kind != DrawingKind::Stroke && self.points.len() != 2 {
            return Some(format!("a {} has 2 points, not {}", name(self.kind), self.points.len()));
        }
        if self.points.iter().flatten().any(|x| !x.is_finite() || !(-1.0..=2.0).contains(x)) {
            return Some("points are parts of the picture, 0 to 1".into());
        }
        let hex = self.color.strip_prefix('#').is_some_and(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()));
        if !hex {
            return Some(format!("'{}' is not a colour like #ff453a", self.color));
        }
        (!(0.1..=200.0).contains(&self.width)).then(|| format!("the line width is 0.1 to 200, not {}", self.width))
    }
}
fn name(k: DrawingKind) -> &'static str {
    match k {
        DrawingKind::Stroke => "stroke",
        DrawingKind::Line => "line",
        DrawingKind::Arrow => "arrow",
        DrawingKind::Rectangle => "rectangle",
        DrawingKind::Ellipse => "ellipse",
    }
}
/// A state of the project that was given a name. Kept in the file as the difference to the one before it in the list; the first one is whole.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    pub uid: String,
    pub name: String,
    #[serde(skip_serializing_if = "dflt")]
    pub note: String,
    #[serde(skip_serializing_if = "dflt")]
    pub author: String,
    /// Seconds since 1970.
    pub at: u64,
    /// Of the state, as `pn_base::hash64` of its canonical text.
    pub hash: StateHash,
    /// What it holds; of one that was just named the film itself, until it is made values (`states`).
    pub state: NamedState,
}
/// That this project is a hand-off: where it left there is a snapshot of the same `uid`, by which the work finds its way home.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Handoff {
    pub uid: String,
    pub name: String,
    /// Seconds since 1970.
    pub at: u64,
}
/// Folders a project works in; relative ones count from the folder of the project file, "" = the default place.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Folders {
    /// Where consolidated media goes and relinking looks first.
    #[serde(skip_serializing_if = "dflt")]
    pub media: String,
    #[serde(skip_serializing_if = "dflt")]
    pub proxies: String,
    #[serde(skip_serializing_if = "dflt")]
    pub stills: String,
    #[serde(skip_serializing_if = "dflt")]
    pub renders: String,
    /// Where the pictures that are kept of its timelines go; "" = where this Mac keeps its own.
    #[serde(skip_serializing_if = "dflt")]
    pub cache: String,
    /// Shot folders made for compositors elsewhere (comp-io): the renders of their shots are watched while the project is open.
    #[serde(skip_serializing_if = "dflt")]
    pub shots: Vec<String>,
}
