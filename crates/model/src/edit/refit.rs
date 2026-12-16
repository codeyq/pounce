//! Clips in a frame of another size: the size of their timeline changes, or they come from a timeline of another size. The film looks the same.
//!
//! - **The same shape of frame**: what counts pixels of the timeline (position, anchor, crop and its softness, blur, sharpening and key blur of
//!   nodes), with its keys, by the one factor of the frame. Everything else follows the frame by its unit: shares of it, pixels of 1080 lines, points
//!   of its shorter side.
//! - A picture that is shown pixel by pixel has the factor of a fitted one, by its zoom.
//! - **Another shape**: the picture is fitted as its clip says. The place of a picture in the frame stays the same share of it, what is measured in
//!   pixels or in shares of the frame has the factor of the picture that it belongs to: windows and the regions of effects lie on the same part of
//!   the picture, a border is as wide to it as it was. Titles and subtitles have their places as shares and their sizes in points of the shorter
//!   side: they stay what they are.
//!
//! What cannot stay is named with its clip.
use super::transaction::all_or_nothing;
use crate::model::*;
use crate::params::{Keyframe, ParamDef, ParamSchema, ParamSet, ParamType};
use crate::schemas::{self, np};
use crate::vector::VShape;
use pn_base::*;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Arc;

/// What cannot stay as it was.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Left {
    /// A part of the picture that was in the frame is not.
    OutOfFrame,
    /// A value was beyond its limits.
    Limit,
    /// A picture that is turned in space, in a frame of another shape.
    Perspective,
    /// A picture that moves below its windows or the regions of its effects, in a frame of another shape.
    Moving,
    /// A corner pin, in a frame of another shape.
    Pin,
    /// The grade of its group is used in other timelines too.
    Group,
    /// A composition, in a frame of another shape.
    Composition,
}
impl Left {
    pub fn id(self) -> &'static str {
        match self {
            Left::OutOfFrame => "out_of_frame",
            Left::Limit => "limit",
            Left::Perspective => "perspective",
            Left::Moving => "moving",
            Left::Pin => "pin",
            Left::Group => "group",
            Left::Composition => "composition",
        }
    }
}
/// Clips that met another frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Followed {
    pub timeline: Id,
    pub from: (u32, u32),
    pub to: (u32, u32),
    /// Those that were changed so that they look the same.
    pub clips: Vec<Id>,
    pub left: Vec<(Id, Left)>,
}
thread_local! { static SCOPE: RefCell<Option<Vec<Followed>>> = const { RefCell::new(None) }; }
/// Runs edits and reports what followed the size of a frame.
pub fn following<R>(f: impl FnOnce() -> R) -> (R, Vec<Followed>) {
    struct Restore(Option<Vec<Followed>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SCOPE.set(self.0.take())
        }
    }
    let _before = Restore(SCOPE.replace(Some(vec![])));
    let r = f();
    (r, SCOPE.take().unwrap_or_default())
}
fn tell(f: Followed) {
    SCOPE.with_borrow_mut(|s| {
        if let Some(s) = s.as_mut() {
            s.push(f)
        }
    })
}

type V2 = [f64; 2];
fn each(f: impl Fn(usize) -> f64) -> V2 {
    [f(0), f(1)]
}
/// From one frame to another.
#[derive(Copy, Clone, Debug)]
struct Frames {
    from: V2,
    to: V2,
    /// Of what lies over the whole frame: windows of an adjustment clip and of the timeline's grade, lengths of a generator.
    whole: f64,
    /// How pictures are scaled whose clips do not say it (`Sequence::scaling`).
    usual: i32,
    /// Of an album: how large an effect is goes by its photo, whatever the frame.
    photos: bool,
}
/// What fills a frame: how large it is says how large everything is that lies over it.
#[derive(Copy, Clone)]
enum Main {
    /// Pictures of this size: a frame that is changed in two steps is the same as in one.
    Picture(V2),
    /// Nothing but titles and generators: the shorter side, as their points.
    Titles,
    /// Not known: a picture of the shape of the old frame.
    Frame,
}
impl Frames {
    fn new(from: (u32, u32), to: (u32, u32), main: Main, usual: u8, photos: bool) -> Option<Frames> {
        let (a, b) = ([from.0 as f64, from.1 as f64], [to.0 as f64, to.1 as f64]);
        let whole = match main {
            Main::Picture(src) => {
                let fit = (usual == 1) as i32;
                layer(fit, src, b)[0] / layer(fit, src, a)[0]
            }
            Main::Titles => b[0].min(b[1]) / a[0].min(a[1]),
            Main::Frame => (b[0] / a[0]).min(b[1] / a[1]),
        };
        (from != to && a.iter().chain(&b).all(|x| *x > 0.0)).then_some(Frames { from: a, to: b, whole, usual: usual as i32, photos })
    }
    /// Of the frame, per axis.
    fn by(&self) -> V2 {
        each(|i| self.to[i] / self.from[i])
    }
    /// The same shape, but for the pixel that a size was rounded by.
    fn alike(&self) -> bool {
        let k = self.by();
        (k[0] / k[1] - 1.0).abs() < 0.005
    }
}
/// How large a picture is in a frame, before its zoom, as the renderer has it.
fn layer(fit: i32, src: V2, frame: V2) -> V2 {
    let k = each(|i| frame[i] / src[i].max(1.0));
    let k = match fit {
        1 => [k[0].max(k[1]); 2],
        2 => k,
        3 => [1.0; 2],
        _ => [k[0].min(k[1]); 2],
    };
    each(|i| src[i].max(1.0) * k[i])
}
/// How the picture of a clip is scaled: what the clip says, else what is usual in its timeline.
fn fit_of(c: &Clip, t: Time, usual: i32) -> i32 {
    if c.video.find("fit").is_none() || c.video.is_off("fit") { usual } else { c.video.value(schemas::clip_video(), "fit", t)[0] as i32 }
}
/// The picture of a clip: its own size, or that of the frame.
fn picture(p: &Project, c: &Clip) -> Option<V2> {
    match c.kind {
        ClipKind::Media => {
            let m = p.media.get(&c.media)?;
            let v = m.info.video.get(c.stream as usize).or(m.info.video.first()).filter(|v| v.width > 0 && v.height > 0)?;
            Some([v.width as f64, v.height as f64])
        }
        _ if c.is_nested() => p.seq(c.sequence).map(|s| [s.width as f64, s.height as f64]),
        _ => None,
    }
}
/// The pictures that these clips show longest.
fn main_of<'a>(p: &Project, clips: impl Iterator<Item = &'a Clip>) -> Main {
    let mut by: std::collections::BTreeMap<(u64, u64), i64> = Default::default();
    for c in clips.filter(|c| c.enabled) {
        if let Some(s) = picture(p, c) {
            *by.entry((s[0] as u64, s[1] as u64)).or_default() += c.dur.0
        }
    }
    by.into_iter().max_by_key(|x| x.1).map_or(Main::Titles, |((w, h), _)| Main::Picture([w as f64, h as f64]))
}
/// The clip as a picture in a frame.
#[derive(Copy, Clone)]
struct Pose {
    /// Its size in the frame before the zoom.
    layer: V2,
    /// Where the anchor is from the middle of the frame, and where the picture's middle is from the anchor.
    at: V2,
    off: V2,
    /// Turned and scaled, flat.
    turn: [V2; 2],
}
fn pose(c: &Clip, t: Time, src: V2, frame: V2, usual: i32) -> Pose {
    let s = schemas::clip_video();
    let v = |id: &str| c.video.value(s, id, t);
    let rad = |id: &str| (v(id)[0] as f64).to_radians();
    let flip = |id: &str| if v(id)[0] != 0.0 { -1.0 } else { 1.0 };
    let (z, x, y) = (rad("rotation"), rad("pitch"), rad("yaw"));
    let (zoom, anchor) = (v("zoom"), v("anchor"));
    let zoom = [zoom[0] as f64 * flip("flip_h"), zoom[1] as f64 * flip("flip_v")];
    let r = [[y.cos() * z.cos() + y.sin() * x.sin() * z.sin(), -y.cos() * z.sin() + y.sin() * x.sin() * z.cos()], [x.cos() * z.sin(), x.cos() * z.cos()]];
    let turn = r.map(|r| [r[0] * zoom[0], r[1] * zoom[1]]);
    let off = each(|i| -(turn[i][0] * anchor[0] as f64 + turn[i][1] * anchor[1] as f64));
    let at = v("position");
    Pose { layer: layer(fit_of(c, t, usual), src, frame), at: [at[0] as f64, at[1] as f64], off, turn }
}
/// How much of the picture is in the frame, 0..1 (flat: what is turned in space is asked about where it stands).
fn seen(c: &Clip, t: Time, src: V2, frame: V2, usual: i32) -> f64 {
    let p = pose(c, t, src, frame, usual);
    let crop = c.video.value(schemas::clip_video(), "crop", t).map(|v| v as f64);
    let (x, y) = ([crop[0] - p.layer[0] * 0.5, p.layer[0] * 0.5 - crop[1]], [crop[2] - p.layer[1] * 0.5, p.layer[1] * 0.5 - crop[3]]);
    if x[0] >= x[1] || y[0] >= y[1] {
        return 1.0;
    }
    const N: usize = 24;
    let mut n = 0;
    for i in 0..N * N {
        let q = [x[0] + (x[1] - x[0]) * ((i % N) as f64 + 0.5) / N as f64, y[0] + (y[1] - y[0]) * ((i / N) as f64 + 0.5) / N as f64];
        let d = each(|a| p.at[a] + p.off[a] + p.turn[a][0] * q[0] + p.turn[a][1] * q[1]);
        n += (d[0].abs() <= frame[0] * 0.5 && d[1].abs() <= frame[1] * 0.5) as usize
    }
    n as f64 / (N * N) as f64
}

// ------------------------------------------------------------------ what belongs to a picture
/// Where a part of the old frame is in the new one, and how large.
#[derive(Copy, Clone)]
struct Onto {
    f: Frames,
    /// Places in the frame go along; else they keep their share of it.
    along: bool,
    from: V2,
    to: V2,
    /// Of the picture.
    k: V2,
}
impl Onto {
    /// What lies over the whole frame.
    fn whole(f: Frames) -> Onto {
        Onto { f, along: true, from: [0.0; 2], to: [0.0; 2], k: [f.whole; 2] }
    }
    fn size(&self) -> f64 {
        (self.k[0] * self.k[1]).sqrt()
    }
    /// A place, 0..1 of the frame.
    fn place(&self, u: V2) -> V2 {
        if !self.along {
            return u;
        }
        each(|i| 0.5 + (self.to[i] + self.k[i] * ((u[i] - 0.5) * self.f.from[i] - self.from[i])) / self.f.to[i])
    }
    fn back(&self, u: V2) -> V2 {
        if !self.along {
            return u;
        }
        each(|i| 0.5 + (self.from[i] + ((u[i] - 0.5) * self.f.to[i] - self.to[i]) / self.k[i]) / self.f.from[i])
    }
    /// Of a length in shares of the frame, per axis.
    fn share(&self) -> V2 {
        let by = self.f.by();
        each(|i| self.k[i] / by[i])
    }
    /// Of a length in shares of the frame's height, and in pixels of 1080 lines.
    fn lines(&self) -> f64 {
        self.size() / self.f.by()[1]
    }
}
fn mul(k: f64) -> impl Fn(Time, [f32; 4]) -> [f32; 4] {
    move |_, v| v.map(|x| (x as f64 * k) as f32)
}
fn mul2(k: V2) -> impl Fn(Time, [f32; 4]) -> [f32; 4] {
    move |_, v| [(v[0] as f64 * k[0]) as f32, (v[1] as f64 * k[1]) as f32, v[2], v[3]]
}
/// A place in the frame, 0..1 of it.
fn is_place(d: &ParamDef) -> bool {
    d.ty == ParamType::Vec2 && d.unit.is_empty() && d.min == -4.0 && d.max == 5.0
}
/// Lengths in shares of the frame: of its width and height, of its height.
const SHARES: &[(&str, &str)] = &[("mosaic", "region_size"), ("shape_mask", "size"), ("tilt_shift", "width"), ("tilt_shift", "feather"), ("lens_blur", "width"), ("lens_blur", "feather"), ("sky_gradient", "softness"), ("warp", "radius")];

/// Something of a clip is being changed; whether that was possible.
struct Work<'a> {
    left: &'a mut BTreeSet<Left>,
    /// A place lies on the picture.
    places: bool,
}
impl Work<'_> {
    fn map(&mut self, set: &mut ParamSet, s: &ParamSchema, id: &str, at: Time, f: &dyn Fn(Time, [f32; 4]) -> [f32; 4]) {
        if set.map_values(s, id, at, f) {
            self.left.insert(Left::Limit);
        }
    }
    /// Effects, generators, transitions: only a frame of another shape changes them.
    fn look(&mut self, kind: &str, s: &ParamSchema, set: &mut ParamSet, at: Time, onto: &dyn Fn(Time) -> Onto) {
        let o = onto(at);
        for d in s.defs {
            if d.unit.starts_with("px@1080") {
                if !o.f.photos {
                    self.map(set, s, d.id, at, &mul(o.lines()))
                }
            } else if let Some(x) = SHARES.iter().find(|x| **x == (kind, d.id)) {
                let _ = x;
                if d.ty == ParamType::Vec2 { self.map(set, s, d.id, at, &mul2(o.share())) } else { self.map(set, s, d.id, at, &mul(o.lines())) }
            } else if is_place(d) && kind != "corner_pin" && o.along {
                let was = set.value(s, d.id, at);
                self.places = true;
                // what stands in the middle of the frame because nobody moved it is about the frame
                if kind == "vignette" && !set.animated(d.id) && was[..2] == d.def[..2] {
                    continue;
                }
                self.map(set, s, d.id, at, &|t, v| {
                    let q = onto(t).place([v[0] as f64, v[1] as f64]);
                    [q[0] as f32, q[1] as f32, v[2], v[3]]
                })
            }
        }
        if kind == "corner_pin" && o.along {
            self.pin(s, set, at, onto)
        }
    }
    /// The picture is bent in the same way: the corners of the new frame are where the bending takes them.
    fn pin(&mut self, s: &ParamSchema, set: &mut ParamSet, at: Time, onto: &dyn Fn(Time) -> Onto) {
        const CORNERS: [(&str, V2); 4] = [("top_left", [0.0, 0.0]), ("top_right", [1.0, 0.0]), ("bottom_left", [0.0, 1.0]), ("bottom_right", [1.0, 1.0])];
        let was = set.clone();
        let quad = |t: Time| CORNERS.map(|c| was.value(s, c.0, t)).map(|v| [v[0] as f64, v[1] as f64]);
        self.places = true;
        for (id, corner) in CORNERS {
            let bad = std::cell::Cell::new(false);
            let f = |t: Time, v: [f32; 4]| {
                let o = onto(t);
                match bend(quad(t)).and_then(|m| through(&m, o.back(corner))).map(|q| o.place(q)) {
                    Some(q) => [q[0] as f32, q[1] as f32, v[2], v[3]],
                    None => {
                        bad.set(true);
                        v
                    }
                }
            };
            let beyond = set.map_values(s, id, at, &f);
            if beyond || bad.get() {
                self.left.insert(Left::Pin);
            }
        }
    }
    /// `own`: outlines lie on the picture of the clip and go where it goes; else they lie on the frame.
    fn effects(&mut self, list: &mut [Effect], at: Time, own: bool, onto: &dyn Fn(Time) -> Onto) {
        for e in list {
            match schemas::video_fx(&e.kind) {
                Some(s) => self.look(&e.kind, s, &mut e.params, at, onto),
                // what it draws is drawn for a frame
                None if e.comp != 0 => drop(self.left.insert(Left::Composition)),
                None => {}
            }
            if own {
                continue;
            }
            for m in &mut e.masks {
                self.outline(Arc::make_mut(m), onto)
            }
            if !e.masks.is_empty() {
                self.map(&mut e.mask_params, schemas::window(), "track_pos", at, &|t, v| mul2(onto(t).share())(t, v))
            }
        }
    }
    /// An outline that an effect is limited to.
    fn outline(&mut self, m: &mut VShape, onto: &dyn Fn(Time) -> Onto) {
        for st in &mut m.states {
            let o = onto(st.t);
            self.places |= o.along;
            for q in &mut st.points {
                for x in [&mut q.p, &mut q.h_in, &mut q.h_out] {
                    *x = o.place(x.map(|x| x as f64)).map(|x| x as f32)
                }
                q.feather = q.feather.map(|x| (x as f64 * o.lines()) as f32)
            }
            st.expand = (st.expand as f64 * o.lines()) as f32;
        }
    }
    /// `px`: of a length in pixels of the timeline.
    fn grade(&mut self, g: &mut Grade, px: f64, alike: bool, at: Time, onto: &dyn Fn(Time) -> Onto) {
        for n in &mut g.nodes {
            match n.kind {
                NodeType::Corrector => {
                    let s = schemas::node();
                    self.map(&mut n.params, s, "blur", at, &mul(px));
                    self.map(&mut n.params, s, "key_blur", at, &mul(px));
                    self.map(&mut n.params, s, "position", at, &mul(px));
                    if !n.params.is_default("sharpen") {
                        self.map(&mut n.params, s, "sharpen_radius", at, &mul(px))
                    }
                    self.map(&mut n.params, s, s.defs[np::QUAL_CLEAN].id, at, &|_, v| [v[0], v[1], v[2], (v[3] as f64 * px) as f32]);
                }
                NodeType::Fx if !alike => {
                    if let Some(s) = schemas::video_fx(&n.fx) {
                        self.look(&n.fx.clone(), s, &mut n.params, at, onto)
                    }
                }
                _ => {}
            }
            if alike {
                continue;
            }
            for w in n.windows.iter_mut().filter(|w| w.kind != WindowType::Unknown) {
                self.window(w, at, onto)
            }
        }
    }
    fn window(&mut self, w: &mut Window, at: Time, onto: &dyn Fn(Time) -> Onto) {
        let (s, o) = (schemas::window(), onto(at));
        // (what lies on the picture goes with it)
        if w.on_picture != 0.0 {
            return;
        }
        // an outline is of the source
        if w.kind != WindowType::Matte {
            self.places |= o.along;
            let place = |t: Time, v: [f32; 4]| {
                let q = onto(t).place([v[0] as f64, v[1] as f64]);
                [q[0] as f32, q[1] as f32, v[2], v[3]]
            };
            self.map(&mut w.params, s, "center", at, &place);
            self.map(&mut w.params, s, "size", at, &mul2(o.share()));
            self.map(&mut w.params, s, "track_pos", at, &mul2(o.share()));
            for q in w.points.iter_mut().chain(w.shapes.iter_mut().flatten()) {
                *q = o.place([q[0] as f64, q[1] as f64]).map(|x| x as f32)
            }
        }
        // softness of these is in heights of the frame, of the others in shares of their size
        if matches!(w.kind, WindowType::Polygon | WindowType::Bezier | WindowType::Gradient | WindowType::Matte) {
            self.map(&mut w.params, s, "softness", at, &mul(o.lines()))
        }
    }
}
type M3 = [[f64; 3]; 3];
/// Takes the unit square to a quad (top left, top right, bottom left, bottom right).
fn bend(q: [V2; 4]) -> Option<M3> {
    let [a, b, d, c] = q;
    let (x1, y1, x2, y2) = (b[0] - c[0], b[1] - c[1], d[0] - c[0], d[1] - c[1]);
    let (sx, sy) = (a[0] - b[0] + c[0] - d[0], a[1] - b[1] + c[1] - d[1]);
    let det = x1 * y2 - x2 * y1;
    if det.abs() < 1e-9 {
        return None;
    }
    let (g, h) = ((sx * y2 - x2 * sy) / det, (x1 * sy - sx * y1) / det);
    Some([[b[0] - a[0] + g * b[0], d[0] - a[0] + h * d[0], a[0]], [b[1] - a[1] + g * b[1], d[1] - a[1] + h * d[1], a[1]], [g, h, 1.0]])
}
fn through(m: &M3, p: V2) -> Option<V2> {
    let r = m.map(|r| r[0] * p[0] + r[1] * p[1] + r[2]);
    // behind the horizon of the bending there is nothing
    (r[2] > 1e-3).then(|| [r[0] / r[2], r[1] / r[2]])
}

// ------------------------------------------------------------------ a clip
/// A clip of a picture track or of subtitles in another frame. `src`: the size of its picture before and after (none: that of the frame).
fn clip(c: &mut Clip, f: Frames, src: Option<(V2, V2)>, left: &mut BTreeSet<Left>) {
    clip_as(c, f, src, None, left)
}
/// `version`: in a version of the timeline, whose pictures cover the frame where they covered it; true: this one fills it.
fn clip_as(c: &mut Clip, f: Frames, src: Option<(V2, V2)>, version: Option<bool>, left: &mut BTreeSet<Left>) {
    // (a photo whose effects go by the frame of its album has them as large in another one as they were carried over until 0.4)
    let f = Frames { photos: f.photos && !c.by_frame, ..f };
    let was = c.clone();
    let (s, alike, by) = (schemas::clip_video(), f.alike(), f.by());
    let (from, to) = src.unwrap_or((f.from, f.to));
    let at0 = was.key_origin;
    let fit = |t: Time| fit_of(&was, t, f.usual);
    let fills = version == Some(true);
    if fills && let Err(e) = c.video.set_f(s, "fit", 1.0) {
        logd!("refit", "fit: {e:#}")
    }
    // of the picture before its zoom; and one that is shown pixel by pixel has the factor of a fitted one by its zoom
    let k = |t: Time| {
        let (a, b) = (layer(fit(t), from, f.from), layer(if fills { 1 } else { fit(t) }, to, f.to));
        each(|i| b[i] / a[i])
    };
    let z = |t: Time| if fit(t) == 3 && !fills && src.is_some() { layer(0, to, f.to)[0] / layer(0, from, f.from)[0] / k(t)[0] } else { 1.0 };
    let mut w = Work { left, places: false };
    w.map(&mut c.video, s, "zoom", at0, &|t, v| mul(z(t))(t, v));
    w.map(&mut c.video, s, "anchor", at0, &|t, v| mul2(k(t))(t, v));
    w.map(&mut c.video, s, "crop", at0, &|t, v| {
        let k = k(t);
        [(v[0] as f64 * k[0]) as f32, (v[1] as f64 * k[0]) as f32, (v[2] as f64 * k[1]) as f32, (v[3] as f64 * k[1]) as f32]
    });
    w.map(&mut c.video, s, "crop_soft", at0, &|t, v| {
        let (k, z) = (k(t), z(t));
        mul((k[0] * k[1]).sqrt() * z)(t, v)
    });
    w.map(&mut c.video, s, "input_position", at0, &|t, v| mul2(k(t))(t, v));
    let first = was.video.keys("position").and_then(|k| k.first()).map_or(at0, |k| k.t);
    let (p0, p1) = (pose(&was, first, from, f.from, f.usual), pose(c, first, to, f.to, f.usual));
    if alike {
        w.map(&mut c.video, s, "position", at0, &|t, v| mul2(by)(t, v))
    } else {
        // the middle of the picture keeps its share of the frame; of one that covers it, what is seen in the middle stays there, as far as there is more of it
        let (sized, covers) = (c.clone(), version.is_some() && src.is_some() && was.video.is_default("crop"));
        let covering = |t: Time, v: [f32; 4], i: usize| {
            let (a, b) = (pose(&was, t, from, f.from, f.usual), pose(&sized, t, to, f.to, f.usual));
            let large = |p: &Pose| p.turn[i][i].abs() * p.layer[i];
            let (mid, flat) = (v[i] as f64 + a.off[i], a.turn[0][1].abs().max(a.turn[1][0].abs()) < 1e-6);
            if !flat || mid.abs() > (large(&a) - f.from[i]) * 0.5 + 1.0 {
                return None;
            }
            let room = ((large(&b) - f.to[i]) * 0.5).max(0.0);
            Some((mid / large(&a).max(1.0) * large(&b)).clamp(-room, room) - b.off[i])
        };
        w.map(&mut c.video, s, "position", at0, &|t, v| {
            let q = each(|i| covers.then(|| covering(t, v, i)).flatten().unwrap_or(by[i] * (v[i] as f64 + p0.off[i]) - p1.off[i]));
            // (nobody moved it: it is not moved by what a sum leaves)
            let q = q.map(|x| if x.abs() < 1e-3 { 0.0 } else { x });
            [q[0] as f32, q[1] as f32, v[2], v[3]]
        })
    }
    // what lies over the picture goes where the picture is
    let now = c.clone();
    let mid = |c: &Clip, t: Time, src: V2, frame: V2| {
        let p = pose(c, t, src, frame, f.usual);
        each(|i| p.at[i] + p.off[i])
    };
    let onto = |t: Time| {
        match was.kind {
            ClipKind::Adjustment => Onto::whole(f),
            ClipKind::Title => {
                let side = |v: V2| v[0].min(v[1]);
                Onto { along: false, k: [side(f.to) / side(f.from); 2], ..Onto::whole(f) }
            }
            ClipKind::Generator => Onto { along: false, ..Onto::whole(f) },
            _ => Onto { f, along: true, from: mid(&was, t, from, f.from), to: mid(&now, t, to, f.to), k: k(t).map(|k| k * z(t)) },
        }
    };
    if !alike {
        w.effects(&mut c.fx, at0, was.kind != ClipKind::Adjustment, &onto);
        if let Some(s) = schemas::generator(&was.generator).filter(|_| was.kind == ClipKind::Generator) {
            w.look("", s, &mut c.gen_params, at0, &onto)
        }
        for t in [&mut c.head, &mut c.tail].into_iter().flatten() {
            if let Some(s) = schemas::transition(&t.kind) {
                let o = Onto { along: false, ..Onto::whole(f) };
                w.look("", s, &mut t.params, Time::ZERO, &|_| o)
            }
        }
    }
    let px = if alike { by[1] } else { onto(at0).size() };
    for g in c.grade.iter_mut().chain(&mut c.versions) {
        let mut n = Grade::clone(g);
        w.grade(&mut n, px, alike, at0, &onto);
        if n != **g {
            *g = Arc::new(n)
        }
    }
    if alike {
        return;
    }
    let drawn = was.kind == ClipKind::Comp;
    let moves = ["position", "zoom", "rotation", "anchor"].iter().any(|i| was.video.animated(i));
    if w.places && moves {
        left.insert(Left::Moving);
    }
    if drawn {
        left.insert(Left::Composition);
    }
    if ["pitch", "yaw", "input_pitch", "input_yaw"].iter().any(|i| was.video.animated(i) || was.video.value(s, i, at0)[0] != 0.0) {
        left.insert(Left::Perspective);
    }
    // at its ends and at its keys
    if src.is_some() {
        let mut times: Vec<Time> = ["position", "zoom", "rotation", "anchor", "crop"].iter().filter_map(|i| was.video.keys(i)).flat_map(|k| k.iter().map(|k| k.t)).collect();
        times.sort();
        times.dedup();
        times.truncate(16);
        times.extend([at0, at0 + was.dur]);
        if times.iter().any(|t| seen(c, *t, to, f.to, f.usual) < seen(&was, *t, from, f.from, f.usual) - 0.02) {
            left.insert(Left::OutOfFrame);
        }
    }
}
/// Clips that come from a timeline of another size.
pub(super) struct Met {
    from: (u32, u32),
    to: (u32, u32),
    main: Main,
    usual: u8,
    photos: bool,
    clips: Vec<Id>,
    left: Vec<(Id, Left)>,
}
impl Met {
    /// `to`: the timeline that they come into.
    pub fn new<'a>(p: &Project, from: (u32, u32), to: &Sequence, clips: impl Iterator<Item = &'a Clip>) -> Met {
        Met { from, to: (to.width, to.height), main: main_of(p, clips), usual: to.scaling, photos: to.album, clips: vec![], left: vec![] }
    }
    /// The same shape of frame, or the same frame.
    pub fn alike(&self) -> bool {
        Frames::new(self.from, self.to, self.main, self.usual, self.photos).is_none_or(|f| f.alike())
    }
    pub fn clip(&mut self, p: &Project, c: &mut Clip) {
        let Some(f) = Frames::new(self.from, self.to, self.main, self.usual, self.photos) else { return };
        let (was, mut mine) = (c.clone(), BTreeSet::new());
        clip(c, f, picture(p, c).map(|s| (s, s)), &mut mine);
        // the grade of its group is that of the others in it
        let g = p.groups.iter().find(|g| c.group != 0 && g.id == c.group);
        if g.is_some_and(|g| g.graphs().any(|g| grade_by(g, f) != **g)) {
            mine.insert(Left::Group);
        }
        self.left.extend(mine.into_iter().map(|l| (c.id, l)));
        if *c != was {
            self.clips.push(c.id)
        }
    }
    /// What was found of one clip is true of these.
    pub fn of(mut self, ids: &[Id]) -> Met {
        let why: BTreeSet<Left> = self.left.iter().map(|l| l.1).filter(|l| !matches!(l, Left::OutOfFrame | Left::Group)).collect();
        self.left = ids.iter().flat_map(|c| why.iter().map(|l| (*c, *l))).collect();
        if !self.clips.is_empty() {
            self.clips = ids.to_vec()
        }
        self
    }
    pub fn told(self, timeline: Id) {
        told(timeline, self.from, self.to, self.clips, self.left)
    }
}
/// A clip of a timeline of a size as it is in another one.
pub fn clip_into(p: &Project, c: &Clip, from: (u32, u32), to: &Sequence) -> Clip {
    let mut n = c.clone();
    Met::new(p, from, to, std::iter::once(c)).clip(p, &mut n);
    n
}
/// A clip of a timeline in a version of it that has another shape: the picture lies over as much of the frame, and what lies on the picture stays on it. `fill`: whatever shape
/// it has, it fills the frame.
pub fn clip_reshaped(p: &Project, c: &Clip, of: &Sequence, to: (u32, u32), fill: bool) -> Clip {
    let mut n = c.clone();
    let all = of.video.iter().flat_map(|t| &t.clips).map(|c| &**c);
    // (what lies over the whole frame lies over pictures that fill it)
    if let Some(f) = Frames::new((of.width, of.height), to, main_of(p, all), 1, of.album) {
        clip_as(&mut n, Frames { usual: of.scaling as i32, ..f }, picture(p, c).map(|s| (s, s)), Some(fill), &mut BTreeSet::new())
    }
    n
}
/// The picture of a clip was put elsewhere in its frame (`was`: before that, where it lay still): its windows, and the places of its effects, go with it.
pub fn along(p: &Project, was: &Clip, c: &mut Clip, of: &Sequence) {
    let Some(src) = picture(p, was) else { return };
    let (frame, usual) = ([of.width.max(1) as f64, of.height.max(1) as f64], of.scaling as i32);
    let f = Frames { from: frame, to: frame, whole: 1.0, usual, photos: of.album };
    let now = c.clone();
    let onto = |t: Time| {
        let (a, b) = (pose(was, t, src, frame, usual), pose(&now, t, src, frame, usual));
        let k = |i: usize| if a.turn[i][i].abs() > 1e-6 { (b.turn[i][i] / a.turn[i][i]).abs() } else { 1.0 };
        Onto { f, along: true, from: each(|i| a.at[i] + a.off[i]), to: each(|i| b.at[i] + b.off[i]), k: each(k) }
    };
    // when it is where: as its keys say, and where it is sized as well, often enough
    let mut path: Vec<Keyframe> = now.video.keys("position").map(|k| k.iter().filter(|k| !k.off).cloned().collect()).unwrap_or_default();
    if now.video.animated("zoom") || path.iter().any(|k| k.gathered || k.h != [[0.0; 4]; 2]) {
        let step = of.rate.from_frame(2);
        let n = (was.dur.0 / step.0.max(1)).clamp(1, 2000);
        path = (0..=n).map(|i| Keyframe::vec(was.key_origin + step * i, [0.0; 4])).collect()
    }
    let at = path.first().map_or(was.key_origin, |k| k.t);
    let first = onto(at);
    let there = |i: usize, q: V2| onto(path[i].t).place(first.back(q));
    let mut none = BTreeSet::new();
    let mut w = Work { left: &mut none, places: false };
    // how a place that lay still moves from now on
    let moves = |s: &ParamSchema, set: &mut ParamSet, id: &str, q: V2, add: bool| {
        let old = set.value(s, id, at);
        let keys: Vec<Keyframe> = path.iter().enumerate().map(|(i, k)| { let t = there(i, q); Keyframe { v: if add { [old[0] + (t[0] - q[0]) as f32, old[1] + (t[1] - q[1]) as f32, 0.0, 0.0] } else { [t[0] as f32, t[1] as f32, 0.0, 0.0] }, ..k.clone() } }).collect();
        if keys.iter().any(|k| k.v != keys[0].v) && let Err(e) = set.replace_keys(s, id, keys) {
            logd!("refit", "{id}: {e:#}")
        }
    };
    let places = |kind: &str, set: &mut ParamSet, was: &ParamSet| {
        let Some(s) = schemas::video_fx(kind).filter(|_| kind != "corner_pin") else { return };
        for d in s.defs.iter().filter(|d| is_place(d) && !was.animated(d.id)) {
            let v = set.value(s, d.id, at);
            if !(kind == "vignette" && was.is_default(d.id)) {
                moves(s, set, d.id, [v[0] as f64, v[1] as f64], false)
            }
        }
    };
    let old = c.fx.clone();
    w.effects(&mut c.fx, at, true, &onto);
    c.fx.iter_mut().zip(&old).for_each(|(e, o)| places(&e.kind.clone(), &mut e.params, &o.params));
    for g in c.grade.iter_mut().chain(&mut c.versions) {
        let mut n = Grade::clone(g);
        w.grade(&mut n, first.size(), false, at, &onto);
        for (n, o) in n.nodes.iter_mut().zip(&g.nodes) {
            places(&n.fx.clone(), &mut n.params, &o.params);
            for x in n.windows.iter_mut().filter(|x| x.on_picture == 0.0 && !matches!(x.kind, WindowType::Unknown | WindowType::Matte)) {
                window_moves(x, at, &path, &onto, &moves)
            }
        }
        if n != **g {
            *g = Arc::new(n)
        }
    }
}
/// A window that was put where the picture is at first moves with it from there on, beside what tracking says of it.
fn window_moves(x: &mut Window, at: Time, path: &[Keyframe], onto: &dyn Fn(Time) -> Onto, moves: &dyn Fn(&ParamSchema, &mut ParamSet, &str, V2, bool)) {
    let s = schemas::window();
    // (keys of its middle are where the picture is then already)
    if path.len() < 2 || x.params.animated("center") {
        return;
    }
    let n = x.points.len().max(1) as f64;
    let c = x.params.value(s, "center", at);
    let mid = if x.points.is_empty() { [c[0] as f64, c[1] as f64] } else { each(|i| x.points.iter().map(|q| q[i] as f64).sum::<f64>() / n) };
    let first = onto(at);
    let tracked = x.params.keys("track_pos").cloned();
    match tracked.filter(|k| !k.is_empty()) {
        None => moves(s, &mut x.params, "track_pos", mid, true),
        Some(k) => {
            let mut times: Vec<Time> = k.iter().map(|k| k.t).chain(path.iter().map(|k| k.t)).collect();
            times.sort();
            times.dedup();
            let own = x.params.clone();
            let keys = times.into_iter().map(|t| { let (v, q) = (own.value(s, "track_pos", t), onto(t).place(first.back(mid))); Keyframe::vec(t, [v[0] + (q[0] - mid[0]) as f32, v[1] + (q[1] - mid[1]) as f32, 0.0, 0.0]) }).collect();
            if let Err(e) = x.params.replace_keys(s, "track_pos", keys) {
                logd!("refit", "track_pos: {e:#}")
            }
        }
    }
    // how large it is seen
    let size = |t: Time| (onto(t).size() / first.size().max(1e-6)) as f32;
    if path.iter().any(|k| (size(k.t) - 1.0).abs() > 1e-3) && !x.params.animated("track_scale") {
        let own = x.params.value(s, "track_scale", at)[0];
        let keys = path.iter().map(|k| Keyframe { v: [own * size(k.t), 0.0, 0.0, 0.0], ..k.clone() }).collect();
        if let Err(e) = x.params.replace_keys(s, "track_scale", keys) {
            logd!("refit", "track_scale: {e:#}")
        }
    }
}
/// A photo that is cropped, in the frame of a film: what is left of it fills the frame as a photo of that shape would (as the Scaling of the clip says), and
/// what lies over it on the frame goes with it. Its anchor is the middle of what is left, so that this lies where the clip is placed (its position is the
/// film's, and 0 is the middle of the frame). A photo that is not turned has its crop on the picture then, so that it goes where the film puts it; one that is
/// turned keeps it on the frame, as in its album. A crop that moves, or one that is of the picture and turned with it, stays as it is. False: nothing was changed.
pub(super) fn crop_fills(p: &Project, c: &mut Clip, to: &Sequence) -> bool {
    let (s, t) = (schemas::clip_video(), c.key_origin);
    if ["crop", "zoom", "position", "anchor", "rotation", "pitch", "yaw", "fit"].iter().any(|i| c.video.animated(i)) {
        return false;
    }
    let Some(src) = picture(p, c) else { return false };
    let (frame, usual) = ([to.width.max(1) as f64, to.height.max(1) as f64], to.scaling as i32);
    let fit = fit_of(c, t, usual);
    let held = layer(fit, src, frame);
    let crop = c.video.value(s, "crop", t).map(|v| v as f64);
    if crop.iter().all(|v| v.abs() < 1e-3) {
        return false;
    }
    let stays = c.video.value(s, "crop_stays", t)[0] != 0.0;
    let turned = ["rotation", "pitch", "yaw"].iter().any(|i| c.video.value(s, i, t)[0] != 0.0);
    // what is left, from the middle of the frame where the picture is not moved: one that stays lies on the frame, another one on the picture before it is
    // mirrored and zoomed
    let r = [crop[0] - held[0] * 0.5, crop[2] - held[1] * 0.5, held[0] * 0.5 - crop[1], held[1] * 0.5 - crop[3]];
    let q = pose(c, t, src, frame, usual);
    let on_frame = |v: V2| each(|i| q.off[i] + q.turn[i][0] * v[0] + q.turn[i][1] * v[1]);
    let det = q.turn[0][0] * q.turn[1][1] - q.turn[0][1] * q.turn[1][0];
    if det.abs() < 1e-9 {
        return false;
    }
    // the place of the picture that lies at a place of the frame
    let back = |f: V2| {
        let d = [f[0] - q.off[0], f[1] - q.off[1]];
        [(q.turn[1][1] * d[0] - q.turn[0][1] * d[1]) / det, (q.turn[0][0] * d[1] - q.turn[1][0] * d[0]) / det]
    };
    let sorted = |[a, b]: [V2; 2]| [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])];
    let rect = match (stays, turned) {
        (true, _) => r,
        (false, false) => sorted([[r[0], r[1]], [r[2], r[3]]].map(on_frame)),
        (false, true) => return false,
    };
    let size = [rect[2] - rect[0], rect[3] - rect[1]];
    if size.iter().any(|v| *v < 1.0) {
        return false;
    }
    let mid = [(rect[0] + rect[2]) * 0.5, (rect[1] + rect[3]) * 0.5];
    let k: V2 = match fit {
        1 => [(frame[0] / size[0]).max(frame[1] / size[1]); 2],
        2 => each(|i| frame[i] / size[i]),
        3 => [1.0; 2],
        _ => [(frame[0] / size[0]).min(frame[1] / size[1]); 2],
    };
    if k.iter().all(|k| (k - 1.0).abs() < 1e-4) && mid.iter().all(|v| v.abs() < 0.5) {
        return false;
    }
    let anchor = back(mid);
    let mut left = BTreeSet::new();
    let mut w = Work { left: &mut left, places: false };
    let mut by = [1.0; 2];
    if stays && !turned {
        // the same part of the picture, as a crop of it: it goes with the picture wherever the film puts it
        let a = sorted([[rect[0], rect[1]], [rect[2], rect[3]]].map(back));
        let cut = [a[0] + held[0] * 0.5, held[0] * 0.5 - a[2], a[1] + held[1] * 0.5, held[1] * 0.5 - a[3]].map(|x| if x < 1e-3 { 0.0 } else { x as f32 });
        let _ = c.video.set(s, "crop", cut, None);
        c.video.reset("crop_stays");
    } else if stays {
        // one that stays on the frame is counted from the edges of the picture as it is fitted: where that is narrower than what is left will be, or no wider (a
        // crop of nothing is none, and the larger picture would be seen all over), the picture fills the frame, with that much less zoom
        let half = frame.map(|x| x * 0.5);
        let now = [(k[0] * (rect[0] - mid[0])).max(-half[0]), (k[1] * (rect[1] - mid[1])).max(-half[1]), (k[0] * (rect[2] - mid[0])).min(half[0]), (k[1] * (rect[3] - mid[1])).min(half[1])];
        let cut_of = |held: V2| [now[0] + held[0] * 0.5, held[0] * 0.5 - now[2], now[1] + held[1] * 0.5, held[1] * 0.5 - now[3]];
        let fits = |c: [f64; 4]| c.iter().all(|x| *x > -0.5) && c.iter().any(|x| *x > 0.5);
        let held2 = if fits(cut_of(held)) { held } else { layer(1, src, frame) };
        by = each(|i| held2[i] / held[i]);
        if held2 != held {
            c.video.reset("fit");
            let _ = c.video.set_f(s, "fit", 1.0);
        }
        let _ = c.video.set(s, "crop", cut_of(held2).map(|x| if x < 1e-3 { 0.0 } else { x as f32 }), None);
        w.map(&mut c.video, s, "input_position", t, &mul2(by));
    }
    let _ = c.video.set(s, "anchor", [(anchor[0] * by[0]) as f32, (anchor[1] * by[1]) as f32, 0.0, 0.0], None);
    w.map(&mut c.video, s, "zoom", t, &mul2(each(|i| k[i] / by[i])));
    w.map(&mut c.video, s, "crop_soft", t, &mul((k[0] * k[1]).sqrt()));
    // what lies on the frame over it
    let f = Frames { from: frame, to: frame, whole: (k[0] * k[1]).sqrt(), usual, photos: false };
    let o = Onto { f, along: true, from: mid, to: [0.0; 2], k };
    w.effects(&mut c.fx, t, true, &|_| o);
    for g in c.grade.iter_mut().chain(&mut c.versions) {
        let mut n = Grade::clone(g);
        w.grade(&mut n, o.size(), false, t, &|_| o);
        if n != **g {
            *g = Arc::new(n)
        }
    }
    true
}
/// The same as it was until 0.4: how large effects of photos are went by the frame of their album.
pub(super) fn clip_into_by_frame(p: &Project, c: &Clip, from: (u32, u32), to: &Sequence) -> Clip {
    let mut n = c.clone();
    let mut m = Met::new(p, from, to, std::iter::once(c));
    m.photos = false;
    m.clip(p, &mut n);
    n
}
/// How much of a frame the picture of a clip fills, across and down (as `pn_render::fitted` has it).
pub(crate) fn filled(p: &Project, c: &Clip, q: &Sequence) -> Option<[f64; 2]> {
    let frame = [q.width as f64, q.height as f64];
    let l = layer(fit_of(c, Time::ZERO, q.scaling as i32), picture(p, c)?, frame);
    Some(each(|i| l[i] / frame[i])).filter(|k| k.iter().all(|k| k.is_finite() && *k > 0.0))
}
/// A grade that comes from a clip of a timeline of another size.
pub fn grade_into(g: &Grade, from: (u32, u32), to: (u32, u32)) -> Grade {
    Frames::new(from, to, Main::Frame, 0, false).map_or_else(|| g.clone(), |f| grade_by(g, f))
}
/// Effects that lie over the whole frame (of a track, of a timeline), as those of adjustment clips.
fn effects_by(l: &mut [Effect], f: Frames) {
    if !f.alike() {
        Work { left: &mut BTreeSet::new(), places: false }.effects(l, Time::ZERO, false, &|_| Onto::whole(f))
    }
}
fn grade_by(g: &Grade, f: Frames) -> Grade {
    let (mut n, mut left, o) = (g.clone(), BTreeSet::new(), Onto::whole(f));
    let mut w = Work { left: &mut left, places: false };
    w.grade(&mut n, if f.alike() { f.by()[1] } else { o.size() }, f.alike(), Time::ZERO, &|_| o);
    n
}
fn told(timeline: Id, from: (u32, u32), to: (u32, u32), clips: Vec<Id>, left: Vec<(Id, Left)>) {
    if !clips.is_empty() || !left.is_empty() {
        tell(Followed { timeline, from, to, clips, left })
    }
}

// ------------------------------------------------------------------ a timeline
/// The frame of a timeline as it is stored: `w` by `h` pixels that are this much wider than high. What lies in it stays where it is seen.
pub fn set_frame(p: &mut Project, seq: Id, (w, h): (u32, u32), aspect: (u32, u32)) -> Result<()> {
    let (pixels, seen) = crate::pixels::Pixels::new(w, aspect)?;
    all_or_nothing(p, |p| {
        resize(p, seq, seen, h)?;
        p.seq_mut(seq)?.pixels = pixels;
        Ok(())
    })
}
/// Gives a timeline another size, as it is seen, and everything in it that counts pixels follows; so do the clips of other timelines that show it.
pub fn resize(p: &mut Project, seq: Id, w: u32, h: u32) -> Result<()> {
    all_or_nothing(p, |p| {
        let from = p.seq(seq).map(|s| (s.width, s.height)).with_context(|| format!("no timeline with id {seq}"))?;
        let main = main_of(p, p.seq(seq).into_iter().flat_map(|s| &s.video).flat_map(|t| &t.clips).map(|c| &**c));
        let usual = p.seq(seq).map_or(0, |s| s.scaling);
        let photos = p.seq(seq).is_some_and(|s| s.album);
        let Some(f) = Frames::new(from, (w, h), main, usual, photos) else {
            let s = p.seq_mut(seq)?;
            (s.width, s.height, s.pixels) = (w, h, s.pixels.filter(|_| s.width == w));
            return Ok(());
        };
        let (mut clips, mut left): (Vec<Id>, Vec<(Id, Left)>) = (vec![], vec![]);
        let before = p.clone();
        let mut each_clip = |c: &mut ClipRef, f: Frames, src: Option<(V2, V2)>| {
            let (mut n, mut mine) = (Clip::clone(c), BTreeSet::new());
            clip(&mut n, f, src, &mut mine);
            left.extend(mine.into_iter().map(|l| (n.id, l)));
            if n != **c {
                clips.push(n.id);
                *c = Arc::new(n)
            }
        };
        let s = p.seq_mut(seq)?;
        for t in s.video.iter_mut().chain(&mut s.subs) {
            let mut n = Track::clone(t);
            n.clips.iter_mut().for_each(|c| each_clip(c, f, picture(&before, c).map(|s| (s, s))));
            effects_by(&mut n.fx, f);
            if n != **t {
                *t = Arc::new(n)
            }
        }
        if let Some(g) = &s.grade {
            s.grade = Some(Arc::new(grade_by(g, f)))
        }
        effects_by(&mut s.fx, f);
        // where its picture lies in the frame, and what of that is blank, are the same share of it
        let (sc, by) = (schemas::output_sizing(), f.by());
        s.sizing.map_values(sc, "position", Time::ZERO, &|t, v| mul2(by)(t, v));
        s.sizing.map_values(sc, "blanking", Time::ZERO, &|_, v| [(v[0] as f64 * by[0]) as f32, (v[1] as f64 * by[0]) as f32, (v[2] as f64 * by[1]) as f32, (v[3] as f64 * by[1]) as f32]);
        (s.width, s.height, s.pixels) = (w, h, s.pixels.filter(|_| s.width == w));
        // clips that show it, in frames that stay what they are
        // (of timelines that are not read, those that show it at a glance)
        let shows: Vec<Id> = before.sequences.showing(&[seq]).filter(|q| q.id != seq && q.video.iter().flat_map(|t| &t.clips).any(|c| c.is_nested() && c.sequence == seq)).map(|q| q.id).collect();
        for id in shows {
            let q = p.seq_mut(id)?;
            let (own, usual) = ([q.width as f64, q.height as f64], q.scaling as i32);
            for t in &mut q.video {
                let mut n = Track::clone(t);
                n.clips.iter_mut().filter(|c| c.is_nested() && c.sequence == seq).for_each(|c| {
                    let (mut x, was) = (Clip::clone(c), c.clone());
                    shown(&mut x, own, usual, (f.from, f.to), f.alike());
                    if x != *was {
                        clips.push(x.id);
                        *c = Arc::new(x)
                    }
                });
                if n != **t {
                    *t = Arc::new(n)
                }
            }
        }
        // grades of groups, when nobody else uses them
        let mut groups: BTreeSet<Id> = before.seq(seq).into_iter().flat_map(|s| &s.video).flat_map(|t| &t.clips).map(|c| c.group).filter(|g| *g != 0).collect();
        for g in p.groups.iter_mut().filter(|g| groups.remove(&g.id)) {
            let refit = |g: &Option<Arc<Grade>>| g.as_ref().map(|g| Arc::new(grade_by(g, f)));
            let (pre, post) = (refit(&g.pre), refit(&g.post));
            let versions: Vec<GroupVersion> = g.versions.iter().map(|v| GroupVersion { name: v.name.clone(), pre: refit(&v.pre), post: refit(&v.post) }).collect();
            if (&pre, &post, &versions) == (&g.pre, &g.post, &g.versions) {
                continue;
            }
            // (of timelines that are not read, those whose text names the group)
            let elsewhere = before.sequences.naming("group", g.id).any(|q| q.id != seq && q.video.iter().flat_map(|t| &t.clips).any(|c| c.group == g.id));
            let mine = before.seq(seq).into_iter().flat_map(|s| &s.video).flat_map(|t| &t.clips).filter(|c| c.group == g.id).map(|c| c.id);
            if elsewhere {
                left.extend(mine.map(|c| (c, Left::Group)))
            } else {
                (g.pre, g.post, g.versions) = (pre, post, versions);
                clips.extend(mine)
            }
        }
        clips.sort();
        clips.dedup();
        told(seq, from, (w, h), clips, left);
        Ok(())
    })
}
/// A clip that shows a timeline which has another size now: what counts pixels of its picture.
fn shown(c: &mut Clip, frame: V2, usual: i32, (from, to): (V2, V2), alike: bool) {
    let (s, was) = (schemas::clip_video(), c.clone());
    let fit = |t: Time| fit_of(&was, t, usual);
    let k = |t: Time| {
        let (a, b) = (layer(fit(t), from, frame), layer(fit(t), to, frame));
        each(|i| b[i] / a[i])
    };
    let at = was.key_origin;
    if alike {
        c.video.map_values(s, "zoom", at, &|t, v| mul2(k(t).map(|k| if (k - 1.0).abs() > 0.01 { 1.0 / k } else { 1.0 }))(t, v));
    }
    c.video.map_values(s, "anchor", at, &|t, v| mul2(k(t))(t, v));
    c.video.map_values(s, "input_position", at, &|t, v| mul2(k(t))(t, v));
    c.video.map_values(s, "crop", at, &|t, v| {
        let k = k(t);
        [(v[0] as f64 * k[0]) as f32, (v[1] as f64 * k[0]) as f32, (v[2] as f64 * k[1]) as f32, (v[3] as f64 * k[1]) as f32]
    });
}
