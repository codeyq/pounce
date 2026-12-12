//! A thing that was pressed on in a frame of film and that the system does not tell from the background in the whole frame (a bird far off, a bottle at the
//! edge): it is looked for around the place as on a photo (`touched`), and found again in every frame after and before from the one beside it (`again`).
use super::kept::Kept;
use super::{Mask, MaskTrack, Subject, again, touched};
use crate::frames::*;
use pn_base::*;
use pn_media::VideoSource;
use std::sync::Arc;

/// How wide a press is, of the height.
pub const PRESS: f32 = 0.03;

/// What a stroke stands for, as a mask of a picture of `w` by `h`.
pub(super) fn as_mask(t: &super::Touched, w: u32, h: u32) -> Mask {
    let Some(k) = Kept::read(&t.kept) else { return Mask::empty(w, h) };
    let a = k.area();
    let v = (0..w * h)
        .map(|i| {
            let q = [((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32];
            if q[0] < a.x || q[1] < a.y || q[0] > a.x + a.w || q[1] > a.y + a.h { 0 } else { (k.at(q) * 255.0).round() as u8 }
        })
        .collect();
    Mask { w, h, v }
}
/// Whether something stands out at `p` of a picture when it is looked at as on a photo.
pub fn stands_out(p: &Picture, at: [f32; 2]) -> Result<bool> {
    Ok(touched(p, &[at], PRESS)?.is_some())
}
/// The thing at `o.at` of frame `o.frame`, through frames `o.first` to `o.last`. None: nothing stands out there.
pub fn track(src: &Arc<dyn VideoSource>, media: u64, stream: u32, view: View, o: &pn_model::Outline, ctl: &Ctl) -> Result<Option<MaskTrack>> {
    let Some(at) = o.at else { return Ok(None) };
    let last = (src.frame_count() - 1).min(o.last);
    let (first, frame) = (o.first.max(0), o.frame.clamp(o.first.max(0), last));
    let want = Want::picture(o.size.clamp(128, 3840), view);
    let pic = |f: i64| -> Result<Picture> { grab(src, f, &want)?.picture.context("no picture") };
    let here = pic(frame)?;
    let Some(t) = touched(&here, &[at], PRESS)? else { return Ok(None) };
    let (w, h) = (here.w, here.h);
    let n = (last - first + 1) as usize;
    let mut all: Vec<Mask> = vec![Mask::empty(w, h); n];
    all[(frame - first) as usize] = as_mask(&t, w, h);
    let mut done = 1usize;
    for step in [1i64, -1] {
        // (from the last frame where it was found)
        let (mut was, mut seen) = (here.clone(), t.clone());
        let mut f = frame + step;
        while f >= first && f <= last {
            ctl.check()?;
            let p = pic(f)?;
            if let Some(x) = again(&was, &seen, &seen.points, seen.radius, &p)? {
                all[(f - first) as usize] = as_mask(&x, w, h);
                (was, seen) = (p, x)
            }
            done += 1;
            (ctl.progress)(done as f64 / n as f64);
            f += step
        }
    }
    let mut out = MaskTrack::new(media, stream, Subject::Objects, 1, first, w, h);
    all.iter().for_each(|m| out.push(m));
    Ok(Some(out))
}
