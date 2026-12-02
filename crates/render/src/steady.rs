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
    /// Homographies by row of its frame, then of the frame it is mixed with.
    pub rows: Vec<M3>,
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
/// None: the layer is neither stabilised nor sized inside of its frame.
pub(crate) fn of(plan: &Plan, l: &Layer, p: &Prepared) -> Option<Result<Steady>> {
    let steady = stabilised(plan, l, p);
    let Some((m, rate, uneven)) = sized(plan, l, p) else {
        return steady.map(|s| s.map(|s| s.ready()));
    };
    let rows = vec![m.msl(); 1 + p.second.is_some() as usize];
    let alone = Steady { rows, per_frame: 1, sized: Some(rate), rate, persp: uneven, measured: true, settled: true, why: None };
    Some(Ok(match steady {
        None => alone,
        Some(Err(e)) => Steady { why: Some(format!("{e:#}")), ..alone },
        Some(Ok(s)) if s.rows.is_empty() => Steady { measured: s.measured, settled: s.settled, ..alone },
        Some(Ok(s)) => {
            let s = Measured { rows: s.rows.iter().map(|r| r.mul(&m)).collect(), rate: s.rate * rate, persp: s.persp || uneven, ..s };
            Steady { sized: Some(rate), ..s.ready() }
        }
    }))
}
/// The same before it is handed to the GPU.
struct Measured {
    rows: Vec<Mat3>,
    per_frame: u32,
    rate: f64,
    persp: bool,
    measured: bool,
    settled: bool,
}
impl Measured {
    fn ready(self) -> Steady {
        Steady { rows: self.rows.iter().map(|m| m.msl()).collect(), per_frame: self.per_frame, sized: None, rate: self.rate, persp: self.persp, measured: self.measured, settled: self.settled, why: None }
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
            return Some(Ok(Measured { rows: vec![], per_frame: 0, rate: 1.0, persp: false, measured: true, settled: false }));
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
    let (rate, persp) = about(&rows[rows.len() / 2], 0.5, 0.5);
    if let Some(j) = second {
        rows.extend(at(j))
    }
    let measured = [Some(first.0), Some(first.1), second].into_iter().flatten().all(|i| a.covers(i));
    Some(Ok(Measured { rows, per_frame, rate, persp, measured, settled }))
}
