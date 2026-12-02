//! What people draw and lay out: shapes on the picture of a marker, lines to lay things on, and fields of their own for media. All places are parts of the
//! frame, so that they are the same at every size.
use crate::model::*;
use crate::records::{Drawing, DrawingKind};
use pn_base::*;
use serde::{Deserialize, Serialize};

/// Shapes of one marker.
pub const MAX_SHAPES: usize = 64;
impl DrawingKind {
    pub const ALL: [DrawingKind; 5] = [DrawingKind::Arrow, DrawingKind::Line, DrawingKind::Ellipse, DrawingKind::Rectangle, DrawingKind::Stroke];
    pub const IDS: [&'static str; 5] = ["arrow", "line", "ellipse", "rectangle", "stroke"];
    pub fn id(self) -> &'static str {
        DrawingKind::ALL.iter().position(|k| *k == self).map_or("", |i| DrawingKind::IDS[i])
    }
}
impl Drawing {
    /// Its colour, as the display has it.
    pub fn rgb(&self) -> [f32; 3] {
        let h = self.color.trim_start_matches('#');
        let x = |i: usize| h.get(i..i + 2).and_then(|t| u8::from_str_radix(t, 16).ok()).unwrap_or(0) as f32 / 255.0;
        [x(0), x(2), x(4)]
    }
    /// The width of its line in pixels of a frame that is so high.
    pub fn stroke(&self, h: f32) -> f32 {
        self.width * h / 1080.0
    }
    /// The lines that it is, in pixels of a frame of this size, with points as fine as the size needs.
    pub fn lines(&self, w: f32, h: f32) -> Vec<Vec<[f32; 2]>> {
        let p = |q: [f32; 2]| [q[0] * w, q[1] * h];
        match (self.kind, &self.points[..]) {
            (DrawingKind::Arrow, [a, b]) => {
                let (a, b) = (p(*a), p(*b));
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len = dx.hypot(dy);
                if len < 1e-3 {
                    return vec![vec![a, b]];
                }
                // a head of five widths, no longer than half of it
                let head = (self.stroke(h) * 5.0).max(h * 0.02).min(len * 0.5);
                let (ux, uy) = (dx / len, dy / len);
                let wing = |s: f32| [b[0] - head * (ux * 0.866 - s * uy * 0.5), b[1] - head * (uy * 0.866 + s * ux * 0.5)];
                vec![vec![a, b], vec![wing(1.0), b, wing(-1.0)]]
            }
            (DrawingKind::Line, [a, b]) => vec![vec![p(*a), p(*b)]],
            (DrawingKind::Rectangle, [a, b]) => {
                let (a, b) = (p(*a), p(*b));
                vec![vec![a, [b[0], a[1]], b, [a[0], b[1]], a]]
            }
            (DrawingKind::Ellipse, [a, b]) => {
                let (a, b) = (p(*a), p(*b));
                let (cx, cy, rx, ry) = ((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (b[0] - a[0]).abs() / 2.0, (b[1] - a[1]).abs() / 2.0);
                let n = ((rx.max(ry) * 0.9) as usize).clamp(48, 720);
                let at = |i: usize| {
                    let t = i as f32 / n as f32 * std::f32::consts::TAU;
                    [cx + rx * t.cos(), cy + ry * t.sin()]
                };
                vec![(0..=n).map(at).collect()]
            }
            (DrawingKind::Stroke, [a]) => vec![vec![p(*a), p(*a)]],
            (DrawingKind::Stroke, v) => vec![v.iter().map(|q| p(*q)).collect()],
            _ => vec![],
        }
    }
    /// How far a place (pixels) is from the middle of its line.
    pub fn distance(&self, at: [f32; 2], w: f32, h: f32) -> f32 {
        self.lines(w, h).iter().map(|l| beside(l, at)).fold(f32::MAX, f32::min)
    }
}
/// How far a place is from a line through points.
pub fn beside(line: &[[f32; 2]], at: [f32; 2]) -> f32 {
    let seg = |a: [f32; 2], b: [f32; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let k = if dx == 0.0 && dy == 0.0 { 0.0 } else { (((at[0] - a[0]) * dx + (at[1] - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0) };
        (at[0] - a[0] - k * dx).hypot(at[1] - a[1] - k * dy)
    };
    line.windows(2).map(|s| seg(s[0], s[1])).fold(f32::MAX, f32::min)
}
/// The shapes that are seen at a time: those of the markers of the timeline and of its clips that are there, for as long as each is.
pub fn at(s: &Sequence, t: Time) -> Vec<&Drawing> {
    let fd = s.rate.frame_dur();
    let seen = |from: Time, dur: Time| t >= s.rate.snap_down(from) && t < (from + dur).max(s.rate.snap_down(from) + fd);
    let mut out: Vec<&Drawing> = s.markers.iter().filter(|m| !m.off && !m.shapes.is_empty() && seen(m.t, m.dur)).flat_map(|m| &m.shapes).collect();
    for c in s.tracks().filter_map(|k| k.at(t)).map(|x| x.1) {
        out.extend(c.markers.iter().filter(|m| !m.off && !m.shapes.is_empty() && seen(crate::edit::at(c, m), m.dur)).flat_map(|m| &m.shapes))
    }
    out
}

/// A line to lay things on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Guide {
    /// Upright at a part of the width, else level at a part of the height.
    pub upright: bool,
    pub at: f32,
    #[serde(skip_serializing_if = "dflt")]
    pub color: LabelColor,
    #[serde(skip_serializing_if = "dflt")]
    pub locked: bool,
}
impl Default for Guide {
    fn default() -> Self {
        Guide { upright: false, at: 0.5, color: LabelColor::None, locked: false }
    }
}
pub const MAX_GUIDES: usize = 64;
impl Guide {
    pub fn sound(&self) -> bool {
        self.at.is_finite() && (-1.0..=2.0).contains(&self.at)
    }
}
/// The shapes of a marker, and the guides of a timeline, are as they can be.
pub fn shapes_sound(m: &Marker) -> bool {
    m.shapes.len() <= MAX_SHAPES && m.shapes.iter().all(|x| x.problem().is_none())
}
pub fn guides_sound(s: &Sequence) -> bool {
    s.guides.len() <= MAX_GUIDES && s.guides.iter().all(Guide::sound)
}
pub fn fields_sound(p: &Project) -> bool {
    let name = |f: &FieldDef| !f.name.trim().is_empty() && f.name.chars().count() <= 60;
    p.media_fields.len() <= 100 && p.media_fields.iter().enumerate().all(|(i, f)| name(f) && f.choices.len() <= 200 && !p.media_fields[..i].iter().any(|g| sys::same_name(&g.name, &f.name)))
}
pub fn mend_guides(s: &mut Sequence) {
    s.guides.retain(Guide::sound);
    s.guides.truncate(MAX_GUIDES);
}
pub fn mend_fields(p: &mut Project) {
    let mut seen: Vec<FieldDef> = vec![];
    for mut f in std::mem::take(&mut p.media_fields) {
        f.choices.truncate(200);
        if !f.name.trim().is_empty() && f.name.chars().count() <= 60 && seen.len() < 100 && !seen.iter().any(|g| sys::same_name(&g.name, &f.name)) {
            seen.push(f)
        }
    }
    p.media_fields = seen;
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    #[default]
    Text,
    Number,
    /// Year-month-day.
    Date,
    Choice,
    Checkbox,
}
impl FieldKind {
    pub const ALL: [FieldKind; 5] = [FieldKind::Text, FieldKind::Number, FieldKind::Date, FieldKind::Choice, FieldKind::Checkbox];
    pub const IDS: [&'static str; 5] = ["text", "number", "date", "choice", "checkbox"];
    pub fn id(self) -> &'static str {
        FieldKind::IDS[self as usize]
    }
}
/// A field of media that a project has of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FieldDef {
    /// As it is written in `MediaItem::fields`, in searches and in names: {shoot day}.
    pub name: String,
    pub kind: FieldKind,
    #[serde(skip_serializing_if = "dflt")]
    pub choices: Vec<String>,
}
impl FieldDef {
    /// The value as it is kept: "" takes it away.
    pub fn read(&self, text: &str) -> Result<String> {
        let t = text.trim();
        if t.is_empty() {
            return Ok(String::new());
        }
        match self.kind {
            FieldKind::Text => Ok(t.into()),
            FieldKind::Number => {
                let x: f64 = t.replace('\u{2212}', "-").parse().ok().filter(|x: &f64| x.is_finite()).with_context(|| format!("'{}' is a number, and '{t}' is none", self.name))?;
                Ok(format!("{x}"))
            }
            FieldKind::Date => {
                let v: Vec<&str> = t.split(['-', '/', '.']).collect();
                let n = |i: usize| v.get(i).and_then(|x| x.parse::<u32>().ok());
                let days = |y: u32, m: u32| match m { 2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29, 2 => 28, 4 | 6 | 9 | 11 => 30, _ => 31 };
                match (n(0), n(1), n(2)) {
                    (Some(y), Some(m), Some(d)) if v.len() == 3 && (1..=9999).contains(&y) && v[0].len() == 4 && (1..=12).contains(&m) && (1..=days(y, m)).contains(&d) => Ok(format!("{y:04}-{m:02}-{d:02}")),
                    _ => bail!("'{}' is a date, year-month-day, and '{t}' is none", self.name),
                }
            }
            FieldKind::Choice => {
                let hit = self.choices.iter().find(|c| c.to_lowercase() == t.to_lowercase());
                Ok(hit.with_context(|| format!("'{}' is one of {}, and not '{t}'", self.name, self.choices.join(", ")))?.clone())
            }
            FieldKind::Checkbox => match t.to_lowercase().as_str() {
                "true" | "yes" | "1" | "on" | "是" => Ok("yes".into()),
                "false" | "no" | "0" | "off" | "否" => Ok(String::new()),
                _ => bail!("'{}' is yes or no, and '{t}' is neither", self.name),
            },
        }
    }
}
/// The definition of a field by its name.
pub fn field<'a>(p: &'a Project, name: &str) -> Option<&'a FieldDef> {
    p.media_fields.iter().find(|f| sys::same_name(&f.name, name))
}
fn dflt<T: Default + PartialEq>(x: &T) -> bool {
    *x == T::default()
}
