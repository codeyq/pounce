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
    pn_vision::stabilize::file(m.info.fingerprint, stream, s)
}
/// The analysis a clip is stabilised with, solved for its settings; waits for it. None: the clip is not stabilised.
pub fn analysis(c: &Clip, m: Option<&MediaItem>) -> Option<Result<Arc<Stabilization>>> {
    let (set, media) = named(c, m)?;
    Some(find(media, c.stream, set))
}
fn named<'a>(c: &'a Clip, m: Option<&MediaItem>) -> Option<(&'a Stabilize, u64)> {
    Some((c.stabilization.as_ref()?, m.filter(|m| !m.info.is_still())?.info.fingerprint))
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
    /// Source pixels per pixel of the stabilised picture, along a line.
    pub rate: f64,
    pub persp: bool,
    /// False: some frame lies outside of what was measured; the nearest one that was is used.
    pub measured: bool,
    /// False: a better one is being made. Without rows the picture is shown as it was shot until then.
    pub settled: bool,
}
/// None: the layer is not stabilised.
pub(crate) fn of(plan: &Plan, l: &Layer, p: &Prepared) -> Option<Result<Steady>> {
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
            return Some(Ok(Steady { rows: vec![], per_frame: 0, rate: 1.0, persp: false, measured: true, settled: false }));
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
    let m = rows[rows.len() / 2].0;
    let w = (m[6] + m[7]) * 0.5 + m[8];
    let (x, y) = (((m[0] + m[1]) * 0.5 + m[2]) / w, ((m[3] + m[4]) * 0.5 + m[5]) / w);
    let det = (m[0] - x * m[6]) * (m[4] - y * m[7]) - (m[1] - x * m[7]) * (m[3] - y * m[6]);
    let persp = m[6].abs() + m[7].abs() > 1e-3 * m[8].abs();
    if let Some(j) = second {
        rows.extend(at(j))
    }
    let measured = [Some(first.0), Some(first.1), second].into_iter().flatten().all(|i| a.covers(i));
    Some(Ok(Steady { rows: rows.iter().map(|m| m.msl()).collect(), per_frame, rate: det.abs().sqrt() / w.abs(), persp, measured, settled }))
}
