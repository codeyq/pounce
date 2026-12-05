//! Sizing beside the transform of a clip (ui-spec C-31b). In the order in which it applies: input (the picture of a clip inside of its own frame), edit
//! (`plan::geometry`: where that frame lies), node (the picture that goes into a node), output (the finished picture of a timeline, with blanking). Reference
//! sizing is that of a still which something is compared with.
use crate::*;
use pn_model::schemas::{np, sz};

/// About the middle of a frame, in pixels of the timeline; the camera stands two heights in front of it, as for a clip.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Sizing {
    pub position: [f64; 2],
    pub zoom: [f64; 2],
    /// Degrees.
    pub rotation: f64,
    pub pitch: f64,
    pub yaw: f64,
    pub flip: [bool; 2],
}
/// Seven parameters in the order of `sz`, from this one on.
fn read(p: &ParamSet, s: &ParamSchema, first: usize, t: Time) -> Option<Sizing> {
    let f = |i: usize| p.f(s, first + i, t) as f64;
    let v = |i: usize| p.v2(s, first + i, t);
    let on = |i: usize| p.b(s, first + i, t);
    let (a, z) = (v(sz::POSITION), v(sz::ZOOM));
    let x = Sizing {
        position: [a.x as f64, a.y as f64],
        zoom: [z.x as f64, z.y as f64],
        rotation: f(sz::ROTATION),
        pitch: f(sz::PITCH),
        yaw: f(sz::YAW),
        flip: [on(sz::FLIP_H), on(sz::FLIP_V)],
    };
    (x != Sizing::NONE).then_some(x)
}
impl Sizing {
    pub const NONE: Sizing = Sizing { position: [0.0; 2], zoom: [1.0; 2], rotation: 0.0, pitch: 0.0, yaw: 0.0, flip: [false; 2] };
    /// None: as it is, of which one look at the parameters that are set is all that it costs. (An adjustment has no picture of its own.)
    pub fn input(c: &Clip, lt: Time) -> Option<Sizing> {
        if c.kind == ClipKind::Adjustment || !c.video.iter().any(|p| p.id.starts_with("input_")) {
            return None;
        }
        read(&c.video, schemas::clip_video(), cv::IN_POSITION, lt)
    }
    pub fn node(n: &Node, t: Time) -> Option<Sizing> {
        const OWN: [&str; 7] = ["position", "zoom", "rotation", "pitch", "yaw", "flip_h", "flip_v"];
        if n.kind != NodeType::Corrector || !n.params.iter().any(|p| OWN.contains(&&*p.id)) {
            return None;
        }
        read(&n.params, schemas::node(), np::POSITION, t)
    }
    pub fn output(s: &Sequence, t: Time) -> Option<Sizing> {
        if s.sizing.is_empty() { None } else { read(&s.sizing, schemas::output_sizing(), 0, t) }
    }
    /// Of a still (`Still::sizing`).
    pub fn reference(set: &ParamSet) -> Option<Sizing> {
        if set.is_empty() { None } else { read(set, schemas::reference_sizing(), 0, Time::ZERO) }
    }
    /// From the middle of a frame that is `h` high to where it is seen from there.
    pub fn matrix(&self, h: f64) -> Mat3 {
        let flip = self.flip.map(|f| if f { -1.0 } else { 1.0 });
        moved(self.position[0], self.position[1]).mul(&turned(self.rotation, self.pitch, self.yaw, h)).mul(&Mat3::diag(self.zoom[0] * flip[0], self.zoom[1] * flip[1], 1.0))
    }
    /// From where something is seen (0..1 of a frame of `w` by `h` pixels) to where it was. None: nothing of it is seen.
    pub fn back(&self, w: f64, h: f64) -> Option<Mat3> {
        if self.zoom.iter().any(|z| z.abs() < 1e-4) {
            return None;
        }
        let m = moved(0.5, 0.5).mul(&Mat3::diag(1.0 / w, 1.0 / h, 1.0)).mul(&self.matrix(h)).mul(&Mat3::diag(w, h, 1.0)).mul(&moved(-0.5, -0.5));
        let b = m.inverse();
        let k = b.0[8];
        (b.0.iter().all(|x| x.is_finite()) && k.abs() > 1e-12).then(|| Mat3(b.0.map(|x| x / k.abs())))
    }
}
fn moved(x: f64, y: f64) -> Mat3 {
    Mat3([1., 0., x, 0., 1., y, 0., 0., 1.])
}
/// Turned in space (z, then x, then y; degrees), seen by a camera two heights away.
pub fn turned(rotation: f64, pitch: f64, yaw: f64, h: f64) -> Mat3 {
    let (z, x, y) = (rotation.to_radians(), pitch.to_radians(), yaw.to_radians());
    let (cz, sz, cx, sx, cy, sy) = (z.cos(), z.sin(), x.cos(), x.sin(), y.cos(), y.sin());
    let r = [[cy * cz + sy * sx * sz, -cy * sz + sy * sx * cz], [cx * sz, cx * cz], [-sy * cz + cy * sx * sz, sy * sz + cy * sx * cz]];
    let d = 2.0 * h;
    Mat3([r[0][0], r[0][1], 0., r[1][0], r[1][1], 0., -r[2][0] / d, -r[2][1] / d, 1.])
}
/// What the output sizing of a timeline does at a moment.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Output {
    /// The finished picture as a layer: its transform, and what is blank as a crop that stays in the frame.
    pub clip: Clip,
    pub moves: bool,
    /// Left, right, top, bottom, in pixels of the timeline.
    pub blank: [f32; 4],
}
pub(crate) fn output_of(s: &Sequence, t: Time) -> Option<Output> {
    if s.sizing.is_empty() {
        return None;
    }
    let sc = schemas::output_sizing();
    let (x, blank) = (Sizing::output(s, t), s.sizing.get(sc, sz::BLANKING, t).map(|v| v.max(0.0)));
    if x.is_none() && blank == [0.0; 4] {
        return None;
    }
    Some(Output { clip: placed(|id| s.sizing.value(sc, id, t)), moves: x.is_some(), blank })
}
/// From where a point of the finished picture of a timeline lies to where it is seen, in pixels of the frame, row by row. None: there.
pub fn seen(s: &Sequence, t: Time) -> Option<[f64; 9]> {
    let x = Sizing::output(s, t)?;
    let (w, h) = (s.width as f64 * 0.5, s.height as f64 * 0.5);
    Some(moved(w, h).mul(&x.matrix(s.height as f64)).mul(&moved(-w, -h)).0)
}
/// The picture of a still where its reference sizing takes it, for a timeline of this size. None: it is as it is.
pub fn referenced(set: &ParamSet, tex: &Tex, frame: (u32, u32), q: &Queue) -> Result<Option<Tex>> {
    if Sizing::reference(set).is_none() {
        return Ok(None);
    }
    let seq = Arc::new(Sequence { width: frame.0.max(1), height: frame.1.max(1), ..Default::default() });
    let plan = Plan::build(&Arc::new(Project::default()), &seq, Time::ZERO, &RenderOpts::new(tex.width(), tex.height()));
    let sc = schemas::reference_sizing();
    let clip = placed(|id| set.value(sc, id, Time::ZERO));
    let out = q.drawn(tex.width(), tex.height(), fmt::RGBA16F);
    let mut cmd = q.cmd("reference sizing");
    Renderer::global().place(&mut cmd, &plan, &clip, tex, &out, q)?;
    cmd.commit().wait()?;
    Ok(Some(out))
}
/// The same of a picture in memory.
pub fn reference_image(img: pn_media::Image, set: &ParamSet, frame: (u32, u32)) -> Result<pn_media::Image> {
    if Sizing::reference(set).is_none() || img.w == 0 || img.h == 0 {
        return Ok(img);
    }
    let q = &gpu().background;
    let half: Vec<[half::f16; 4]> = img.px.iter().map(|p| p.map(half::f16::from_f32)).collect();
    let tex = q.texture_from(img.w, img.h, fmt::RGBA16F, bytemuck::cast_slice(&half));
    match referenced(set, &tex, frame, q)? {
        Some(t) => read_image(q, &t, &img.color_space),
        None => Ok(img),
    }
}
/// A picture of the size of the frame as a clip with this transform.
fn placed(v: impl Fn(&'static str) -> [f32; 4]) -> Clip {
    let (mut clip, cv) = (Clip::default(), schemas::clip_video());
    for id in ["position", "zoom", "rotation", "pitch", "yaw", "flip_h", "flip_v"] {
        let _ = clip.video.set(cv, id, v(id), None);
    }
    // (whatever the timeline does with pictures of other shapes)
    let _ = clip.video.set_f(cv, "fit", 2.0);
    clip
}
impl Plan {
    /// The same for what a layer shows, where windows of its grade lie on it.
    pub(crate) fn under(&self, l: &Layer) -> Option<[f64; 9]> {
        l.grade.as_ref().filter(|g| crate::grade::on_picture(g))?;
        let v = l.media.as_ref()?.info.video.first().filter(|v| v.width > 0 && v.height > 0)?;
        let m = onto_picture(&l.clip, l.local_t, &self.seq, v.width as f64, v.height as f64);
        m.0.iter().all(|x| x.is_finite()).then_some(m.0)
    }
}
/// From places of the frame (0..1) to places of the picture of a clip that lies there (0..1 of all of it, whatever is cropped). `sw`, `sh`: the size of that picture.
pub fn onto_picture(c: &Clip, lt: Time, seq: &Sequence, sw: f64, sh: f64) -> Mat3 {
    let (w, h) = (seq.width.max(1), seq.height.max(1));
    let g = crate::plan::geometry(c, lt, sw, sh, seq, w, h);
    to_picture(c, lt, seq, sw, sh).map_or(g.inv, |m| m.mul(&g.inv)).mul(&Mat3::diag(w as f64, h as f64, 1.0))
}
/// From a place in the frame of a clip (0..1, before its transform) to the place of its picture that is seen there, by its input sizing.
/// `sw`, `sh`: the size of its picture.
pub fn to_picture(c: &Clip, lt: Time, seq: &Sequence, sw: f64, sh: f64) -> Option<Mat3> {
    let x = Sizing::input(c, lt)?;
    let (w, h) = crate::plan::fitted(c, lt, sw, sh, seq);
    let frame = seq.height as f64;
    // the camera is that of the timeline, the frame that of the picture
    let m = moved(0.5, 0.5).mul(&Mat3::diag(1.0 / w, 1.0 / h, 1.0)).mul(&x.matrix(frame)).mul(&Mat3::diag(w, h, 1.0)).mul(&moved(-0.5, -0.5));
    let b = m.inverse();
    // nothing of it is seen: far away from it
    let far = Mat3([0., 0., -9., 0., 0., -9., 0., 0., 1.]);
    if x.zoom.iter().any(|z| z.abs() < 1e-4) || !b.0.iter().all(|v| v.is_finite()) || b.0[8].abs() < 1e-12 {
        return Some(far);
    }
    Some(Mat3(b.0.map(|v| v / b.0[8].abs())))
}
