//! Stabilised clips: their layers are sampled through the camera motion measured for each source frame. The stabilised picture takes the place of the
//! source picture, so transform, crop and distortion work on it as on any other (contract: `pn_vision::stabilize`).
use crate::layer::{Prepared, Src};
use crate::*;
/// Something a picture was drawn without is there now (`RenderOpts::live`): draw it again.
pub use pn_vision::stabilize::when_ready;
use pn_vision::stabilize::{Look, Stabilization, find, look};

/// Rows of the source with a homography of their own when the rolling shutter is straightened.
const ROWS: usize = 17;

/// Where the measurement of a stabilised clip is.
pub fn place(s: &Stabilize, m: &MediaItem, stream: u32) -> std::path::PathBuf {
    pn_vision::stabilize::file(m.pictured(), stream, s)
}
/// The analysis a clip is stabilised with, solved for its settings; waits for it. None: the clip is not stabilised.
pub fn analysis(c: &Clip, m: Option<&MediaItem>) -> Option<Result<Arc<Stabilization>>> {
    let (set, media) = named(c, m)?;
    Some(find(media, c.stream, set))
}
fn named<'a>(c: &'a Clip, m: Option<&MediaItem>) -> Option<(&'a Stabilize, u64)> {
    Some((c.stabilization.as_ref()?, m.filter(|m| !m.info.is_still())?.pictured()))
}
/// What a layer is stabilised with, chosen once per picture. None: not at all.
pub(crate) fn choose(l: &Layer, live: bool) -> Option<Look> {
    let (set, media) = named(&l.clip, l.media.as_deref())?;
    Some(match live {
        true => look(media, l.clip.stream, set),
        false => find(media, l.clip.stream, set).map_or_else(|e| Look::Failed(format!("{e:#}")), Look::Ready),
    })
}
/// Strength 0..1 and zoom (0 = automatic) of a clip.
fn amount(c: &Clip, lt: Time) -> (f64, f64) {
    let s = schemas::clip_video();
    (c.video.f(s, cv::STAB_STRENGTH, lt) as f64 / 100.0, c.video.f(s, cv::STAB_ZOOM, lt) as f64)
}
/// Where a point of the stabilised picture is in source frame `frame` (normalized, middle row). The identity without stabilisation.
pub fn to_source(c: &Clip, m: Option<&MediaItem>, lt: Time, frame: i64) -> Mat3 {
    let (strength, zoom) = amount(c, lt);
    match analysis(c, m) {
        Some(Ok(a)) if strength > 0.0 => a.transform(frame, strength, zoom),
        _ => Mat3::ID,
    }
}
/// How a prepared layer is sampled.
pub(crate) struct Steady {
    /// Homographies by row of its frame, then of the frame it is mixed with. `turned`: the lens in two matrices, then turns.
    pub rows: Vec<M3>,
    pub turned: bool,
    pub per_frame: u32,
    /// Its picture is sized inside of its frame too: pixels of the picture per pixel of the frame, along a line.
    pub sized: Option<f64>,
    /// Source pixels per pixel of the stabilised picture, along a line.
    pub rate: f64,
    pub persp: bool,
    /// False: some frame lies outside of what was measured; the nearest one that was is used.
    pub measured: bool,
    /// False: a better one is being made. Without rows the picture is shown as it was shot until then.
    pub settled: bool,
    /// Why it is not stabilised, although it should be.
    pub why: Option<String>,
}
/// What a homography does about a place: how many pixels of its result lie on one of what it is applied to, and that this is not the same everywhere or
/// along each axis.
fn about(m: &Mat3, x: f64, y: f64) -> (f64, bool) {
    let m = m.0;
    let w = m[6] * x + m[7] * y + m[8];
    let (u, v) = ((m[0] * x + m[1] * y + m[2]) / w, (m[3] * x + m[4] * y + m[5]) / w);
    let det = (m[0] - u * m[6]) * (m[4] - v * m[7]) - (m[1] - u * m[7]) * (m[3] - v * m[6]);
    (det.abs().sqrt() / w.abs(), m[6].abs() + m[7].abs() > 1e-3 * m[8].abs())
}
/// What the input sizing of a layer does, between its frame and its picture: far from the same along each axis it is as something tilted.
fn sized(plan: &Plan, l: &Layer, p: &Prepared) -> Option<(Mat3, f64, bool)> {
    if matches!(p.src, Src::Dst) {
        return None;
    }
    let m = crate::sizing::to_picture(&l.clip, l.local_t, &plan.seq, p.sw, p.sh)?;
    let (w, h) = crate::plan::fitted(&l.clip, l.local_t, p.sw, p.sh, &plan.seq);
    // in pixels, not in shares of a picture that is wider than high
    let px = Mat3::diag(w, h, 1.0).mul(&m).mul(&Mat3::diag(1.0 / w, 1.0 / h, 1.0));
    let (rate, persp) = about(&px, w * 0.5, h * 0.5);
    let [x, y] = [px.0[0].hypot(px.0[3]), px.0[1].hypot(px.0[4])];
    Some((m, rate, persp || (x / y.max(1e-9)).ln().abs() > 0.1))
}
/// The way a camera looks: to the right and up, and how far the picture is rolled clockwise, in degrees; directions of it to those of the world.
pub fn looks(yaw: f64, pitch: f64, roll: f64) -> Mat3 {
    let (a, b, c) = (yaw.to_radians(), pitch.to_radians(), roll.to_radians());
    let y = Mat3([a.cos(), 0.0, a.sin(), 0.0, 1.0, 0.0, -a.sin(), 0.0, a.cos()]);
    let x = Mat3([1.0, 0.0, 0.0, 0.0, b.cos(), -b.sin(), 0.0, b.sin(), b.cos()]);
    // (the picture turns clockwise when the camera turns the other way)
    let z = Mat3([c.cos(), c.sin(), 0.0, -c.sin(), c.cos(), 0.0, 0.0, 0.0, 1.0]);
    y.mul(&x).mul(&z)
}
/// A clip that has to do with everything around. None: it is a picture.
fn around(plan: &Plan, l: &Layer, p: &Prepared) -> Option<Steady> {
    let (s, lt, v) = (schemas::clip_video(), l.local_t, &l.clip.video);
    let kind = v.i(s, cv::SPHERE, lt);
    if kind == 0 || matches!(p.src, Src::Dst) {
        return None;
    }
    // what of it the picture holds, of which eye, and how it is turned against the world, as its file says
    // (of a timeline inside: what it shows, of VR180 the half in front; as its plan says, which is the content of the layer and in its key)
    let inside = || match &l.content {
        Content::Nested(n) if l.clip.kind == ClipKind::Compound && n.seq.vr180 => pn_model::around::Sphere::parse("half_equirect"),
        _ => None,
    };
    let sphere = l.media.as_ref().and_then(|m| m.sphere(l.clip.stream)).or_else(inside).filter(|_| kind != 3).unwrap_or_default();
    let pose = sphere.pose;
    let turn = looks(v.f(s, cv::LOOK_YAW, lt) as f64, v.f(s, cv::LOOK_PITCH, lt) as f64, v.f(s, cv::LOOK_ROLL, lt) as f64);
    // (the file's directions are the world's turned back by its pose: yaw and pitch counter-clockwise, roll clockwise; `looks` turns to the right, up
    // and clockwise)
    let turn = looks(0.0, 0.0, pose[2]).mul(&looks(0.0, -pose[1], 0.0)).mul(&looks(pose[0], 0.0, 0.0)).mul(&turn);
    let wide = 2.0 * ((v.f(s, cv::LOOK_FOV, lt) as f64).to_radians() * 0.5).tan();
    let frame = plan.seq.width.max(1) as f64 / plan.seq.height.max(1) as f64;
    let [top, bottom, left, right] = sphere.cut;
    let span = [(1.0 - left - right).max(1e-3), (1.0 - top - bottom).max(1e-3)];
    // a fisheye: half of the angle that its circle sees, and how far its rim is from its middle across and down, of the picture of its eye
    let fish = (sphere.kind == "fisheye").then(|| {
        let halves = if matches!(sphere.eyes, pn_model::around::Eyes::LeftRight | pn_model::around::Eyes::RightLeft) { [2.0, 1.0] } else if sphere.eyes == pn_model::around::Eyes::One { [1.0, 1.0] } else { [1.0, 2.0] };
        let (pw, ph) = (p.sw.max(1e-6) / halves[0], p.sh.max(1e-6) / halves[1]);
        let d = pw.min(ph);
        ((sphere.lens * 0.5).to_radians(), [0.5 * d / pw, 0.5 * d / ph])
    });
    let right_eye = (plan.opts.eye == 2) != l.clip.video.b(s, cv::SWAP_EYES, lt);
    use pn_model::around::Eyes;
    let part = match (sphere.eyes, right_eye) {
        (Eyes::One, _) => 0.0,
        (Eyes::LeftRight, false) | (Eyes::RightLeft, true) => 1.0,
        (Eyes::LeftRight, true) | (Eyes::RightLeft, false) => 2.0,
        (Eyes::TopBottom, false) | (Eyes::BottomTop, true) => 3.0,
        (Eyes::TopBottom, true) | (Eyes::BottomTop, false) => 4.0,
    };
    let before = Mat3::diag(wide, wide / frame, 1.0).mul(&Mat3([1.0, 0.0, -0.5, 0.0, 1.0, -0.5, 0.0, 0.0, 1.0]));
    // a plane as wide as it is seen to be, of the shape of the picture
    let own = p.sw.max(1e-6) / p.sh.max(1e-6);
    // (as the shader reads its columns: the share across and where it begins, the share down; where that begins, the plane; the eye, the kind)
    let c = match fish {
        None => Mat3([span[0], top, part, left, 1.0 / wide, 0.0, span[1], own / wide, kind as f64]),
        // (its middle where the part begins, its rim as the share; the angle in the place that is spare)
        Some((a, r)) => Mat3([r[0], 0.5, part, 0.5, 1.0 / wide, a, r[1], own / wide, kind as f64]),
    };
    // of a timeline of VR180 the picture is the half in front: radians across it
    let before = if kind != 1 { Mat3::diag(if plan.seq.vr180 { std::f64::consts::PI } else { std::f64::consts::TAU }, 1.0, 1.0) } else { before };
    let turn = if kind == 3 { looks(v.f(s, cv::LOOK_YAW, lt) as f64, v.f(s, cv::LOOK_PITCH, lt) as f64, -v.f(s, cv::LOOK_ROLL, lt) as f64).inverse() } else { turn };
    // pictures of the source on one of the layer, across and down
    let degrees = v.f(s, cv::LOOK_FOV, lt) as f64;
    let halves = if part > 0.0 { 2.0 } else { 1.0 };
    // (a fisheye as the part of everything around that holds as much of it per picture)
    let span = fish.map_or(span, |(a, r)| [2.0 * a / (std::f64::consts::TAU * 2.0 * r[0]), 2.0 * a / (std::f64::consts::PI * 2.0 * r[1])]);
    let rate = match kind {
        1 => (wide / std::f64::consts::TAU / span[0]) * (wide / frame / std::f64::consts::PI / span[1]) * halves,
        3 => (360.0 / degrees) * (180.0 / (degrees / own)),
        _ => halves / (span[0] * span[1]),
    };
    let rows = [before, c].iter().chain(std::iter::repeat_n(&turn, 1 + p.second.is_some() as usize)).map(|m| m.msl()).collect();
    Some(Steady { rows, turned: true, per_frame: 1, sized: None, rate: rate.sqrt().max(1e-3), persp: true, measured: true, settled: true, why: l.clip.stabilization.as_ref().map(|_| "360: what is stabilised is not turned as well".into()) })
}
/// None: the layer is neither stabilised nor sized inside of its frame.
pub(crate) fn of(plan: &Plan, l: &Layer, p: &Prepared) -> Option<Result<Steady>> {
    if let Some(s) = around(plan, l, p) {
        return Some(Ok(s));
    }
    let steady = stabilised(plan, l, p);
    let Some((m, rate, uneven)) = sized(plan, l, p) else {
        return steady.map(|s| s.map(|s| s.ready()));
    };
    let rows = vec![m.msl(); 1 + p.second.is_some() as usize];
    let alone = Steady { rows, turned: false, per_frame: 1, sized: Some(rate), rate, persp: uneven, measured: true, settled: true, why: None };
    Some(Ok(match steady {
        None => alone,
        Some(Err(e)) => Steady { why: Some(format!("{e:#}")), ..alone },
        Some(Ok(s)) if s.rows.is_empty() => Steady { measured: s.measured, settled: s.settled, ..alone },
        Some(Ok(s)) => {
            let rows = match s.lens {
                // what is sized comes before the turns
                Some(_) => s.rows,
                None => s.rows.iter().map(|r| r.mul(&m)).collect(),
            };
            let lens = s.lens.map(|l| pn_vision::stabilize::Lens { before: l.before.mul(&m), ..l });
            let s = Measured { rows, lens, rate: s.rate * rate, persp: s.persp || uneven, ..s };
            Steady { sized: Some(rate), ..s.ready() }
        }
    }))
}
/// The same before it is handed to the GPU.
struct Measured {
    rows: Vec<Mat3>,
    lens: Option<pn_vision::stabilize::Lens>,
    per_frame: u32,
    rate: f64,
    persp: bool,
    measured: bool,
    settled: bool,
}
impl Measured {
    fn ready(self) -> Steady {
        let lens = self.lens.map(|l| {
            let k = l.bend.unwrap_or_default();
            // columns, as the shader reads them
            let c = Mat3([k[0], k[3], l.bend.is_some() as u8 as f64, k[1], l.scale[0], l.across as u8 as f64, k[2], l.scale[1], 0.0]);
            [l.before, c]
        });
        let rows = lens.iter().flatten().chain(&self.rows).map(|m| m.msl()).collect();
        Steady { rows, turned: lens.is_some(), per_frame: self.per_frame, sized: None, rate: self.rate, persp: self.persp, measured: self.measured, settled: self.settled, why: None }
    }
}
fn stabilised(plan: &Plan, l: &Layer, p: &Prepared) -> Option<Result<Measured>> {
    let (first, second) = match &p.src {
        Src::Yuv(f) => ((f.index, f.index, 0.0), p.second.as_ref().map(|(g, _)| g.index)),
        Src::Rgba { .. } => (p.between?, None),
        Src::Dst => return None,
    };
    let (strength, zoom) = amount(&l.clip, l.local_t);
    if l.clip.stabilization.is_none() || strength <= 0.0 {
        return None;
    }
    let (a, settled) = match p.steady.get_or_init(|| choose(l, plan.opts.live)).as_ref()? {
        Look::Ready(a) => (a, true),
        Look::Soon(Some(a)) => (a, false),
        Look::Soon(None) => {
            return Some(Ok(Measured { rows: vec![], lens: None, per_frame: 0, rate: 1.0, persp: false, measured: true, settled: false }));
        }
        Look::Missing => return Some(Err(anyhow!("stabilisation: the camera motion has to be measured again (stabilize op=analyze)"))),
        Look::Failed(e) => return Some(Err(anyhow!("stabilisation: {e}"))),
    };
    let at = |frame: i64| if a.rolling_shutter() { a.rows(frame, strength, zoom, ROWS) } else { vec![a.transform(frame, strength, zoom)] };
    // a frame made between two others has the camera position between theirs
    let mut rows: Vec<Mat3> = match first {
        (i, j, _) if i == j => at(i),
        (i, j, k) => at(i).iter().zip(at(j)).map(|(x, y)| Mat3(std::array::from_fn(|n| x.0[n] + (y.0[n] - x.0[n]) * k as f64))).collect(),
    };
    let per_frame = rows.len() as u32;
    // how the picture is sized where a lens bends it: as in its middle, and not the same everywhere
    let lens = a.lens(first.0, strength, zoom);
    let (rate, persp) = match lens {
        Some(_) => (about(&a.transform(first.0, strength, zoom), 0.5, 0.5).0, true),
        None => about(&rows[rows.len() / 2], 0.5, 0.5),
    };
    if let Some(j) = second {
        rows.extend(at(j))
    }
    let measured = [Some(first.0), Some(first.1), second].into_iter().flatten().all(|i| a.covers(i));
    Some(Ok(Measured { rows, lens, per_frame, rate, persp, measured, settled }))
}
