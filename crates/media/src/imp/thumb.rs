//! Poster and filmstrip pictures.
use pn_base::numbered::Numbered;
use super::{cdng, convert, image, movie::Movie, open_movie, stills};
use crate::*;
use parking_lot::Mutex;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Recently used sources stay open so that a filmstrip does not pay for a decoder session per picture.
static RECENT: Mutex<Vec<(PathBuf, u32, Arc<Movie>, Instant)>> = Mutex::new(Vec::new());
const KEEP: usize = 6;
const TTL: Duration = Duration::from_secs(10);

fn source(path: &Path, stream: u32) -> Result<Arc<Movie>> {
    // always resolve through the registry: it notices changed files
    let m = open_movie(path, stream, OpenOptions::default())?;
    let mut gone = vec![];
    {
        let mut r = RECENT.lock();
        let mut k = 0;
        while k < r.len() {
            if r[k].3.elapsed() > TTL || (r[k].0 == path && r[k].1 == stream) { gone.push(r.swap_remove(k)) } else { k += 1 }
        }
        r.push((path.to_path_buf(), stream, m.clone(), Instant::now()));
        while r.len() > KEEP {
            let k = r.iter().enumerate().min_by_key(|(_, e)| e.3).map_or(0, |x| x.0);
            gone.push(r.swap_remove(k))
        }
    }
    drop(gone);
    Ok(m)
}
/// Let go of what lies under a path.
pub fn forget(under: &Path) {
    let mut gone = vec![];
    {
        let mut r = RECENT.lock();
        let mut k = 0;
        while k < r.len() {
            if r[k].0.starts_with(under) { gone.push(r.swap_remove(k)) } else { k += 1 }
        }
    }
    drop(gone);
}
pub fn thumbnail(path: &Path, stream: u32, t: Time, max_w: u32, max_h: u32, exact: bool, d: &pn_model::Decode) -> Result<(u32, u32, Vec<u8>)> {
    let _p = perf::scope("media.thumbnail");
    // (by a decoder that somebody added: every picture stands alone)
    if crate::adapters::of(path).is_some() {
        let s = super::open_video(path, stream, OpenOptions::default())?;
        return convert::to_bgra(&*s.get(s.frame_at(t))?, 0, false, 1.0, max_w, max_h);
    }
    if stills::is_image(path) {
        let Pictures::Run { first, frames, rate, shape } = stills::meant(path, d)? else {
            if stills::animation(&stills::files_of(path, Pictures::One)?, d)?.is_some() {
                let s = super::open_video(path, 0, OpenOptions { decode: *d, ..Default::default() })?;
                return convert::to_bgra(&*s.get(s.frame_at(t))?, 0, false, 1.0, max_w, max_h);
            }
            return image::thumbnail(path, max_w, max_h, d);
        };
        // (the mosaic of a film of a sensor is read here sooner than the system develops it)
        if cdng::is_film(path) {
            let s = super::open_video(path, 0, OpenOptions { decode: *d, ..Default::default() })?;
            if s.info().codec == cdng::CODEC {
                return convert::to_bgra(&*s.get(s.frame_at(t))?, 0, false, 1.0, max_w, max_h);
            }
        }
        let n = Numbered::any(path).with_context(|| format!("{} has no number", path.display()))?;
        // (not all of them are looked for, for one small picture)
        let (rate, shape) = match (d.rate.or(rate), shape) {
            (Some(r), s) if s.0 > 0 && s.1 > 0 => (r, s),
            _ => stills::common_of(path, Pictures::Run { first, frames, rate, shape }, d)?,
        };
        let i = rate.to_frame(t).clamp(0, frames as i64 - 1);
        // as the viewer shows it: a neighbour stands in for what is no picture
        let near = (1..=16).flat_map(|k| [i - k, i + k]).filter(|k| (0..frames as i64).contains(k));
        let mut r = image::thumbnail(&n.path(first + i), max_w, max_h, d);
        for k in near {
            if r.is_ok() {
                break;
            }
            r = image::thumbnail(&n.path(first + k), max_w, max_h, d).or(r);
        }
        return r.and_then(|x| inside(x, shape, max_w, max_h));
    }
    let (m, f) = picture(path, stream, t, exact)?;
    let v = m.info();
    convert::to_bgra(&f, v.rotation, v.mirrored, v.par, max_w, max_h)
}
/// A small picture of another shape than `shape` in the middle of a black one of it.
fn inside((w, h, px): (u32, u32, Vec<u8>), shape: (u32, u32), max_w: u32, max_h: u32) -> Result<(u32, u32, Vec<u8>)> {
    if pn_model::same_shape((w, h), shape) {
        return Ok((w, h, px));
    }
    let (fw, fh) = convert::fit(shape.0.max(1) as f64, shape.1.max(1) as f64, max_w, max_h);
    let k = (fw as f64 / w as f64).min(fh as f64 / h as f64);
    let (dw, dh) = (((w as f64 * k).round() as u32).clamp(1, fw), ((h as f64 * k).round() as u32).clamp(1, fh));
    let (left, top) = ((fw - dw) / 2, (fh - dh) / 2);
    let mut out = vec![0u8; fw as usize * fh as usize * 4];
    out.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    for y in 0..dh {
        for x in 0..dw {
            let (sx, sy) = ((x as u64 * w as u64 / dw as u64) as usize, (y as u64 * h as u64 / dh as u64) as usize);
            let (i, o) = ((sy * w as usize + sx) * 4, ((y + top) * fw + x + left) as usize * 4);
            out[o..o + 4].copy_from_slice(&px[i..i + 4]);
        }
    }
    Ok((fw, fh, out))
}
pub fn poster(path: &Path, stream: u32, t: Time, exact: bool) -> Result<FrameRef> {
    let _p = perf::scope("media.poster");
    if crate::adapters::of(path).is_some() {
        let s = super::open_video(path, stream, OpenOptions::default())?;
        return s.get(s.frame_at(t));
    }
    Ok(picture(path, stream, t, exact)?.1)
}
fn picture(path: &Path, stream: u32, t: Time, exact: bool) -> Result<(Arc<Movie>, FrameRef)> {
    let m = source(path, stream)?;
    let mut i = m.frame_at(t);
    if !exact {
        i = key_frame(&m, i);
    }
    let f = if super::intra::handles(m.track()) { super::open_intra(path, stream, false)?.get(i)? } else { m.get_at(i, Priority::Background)? };
    Ok((m, f))
}
/// The nearest key frame on either side.
fn key_frame(m: &Movie, i: i64) -> i64 {
    match (m.track().sync_frame(i, false), m.track().sync_frame(i, true)) {
        (Some(a), Some(b)) => {
            if b - i < i - a {
                b
            } else {
                a
            }
        }
        (Some(k), None) | (None, Some(k)) => k,
        _ => i,
    }
}
/// How far the picture that `thumbnail` gives without `exact` is from the one at `t`.
pub fn key_frame_off(path: &Path, stream: u32, t: Time) -> Result<Time> {
    if stills::is_image(path) || crate::adapters::of(path).is_some() {
        return Ok(Time::ZERO);
    }
    let m = source(path, stream)?;
    let i = m.frame_at(t);
    let (a, b) = (m.track().pts(i), m.track().pts(key_frame(&m, i)));
    Ok(if a > b { a - b } else { b - a })
}
#[cfg(test)]
mod tests {
    use super::*;
    /// As the viewer shows it: whole and in the middle, also where it has fewer pixels than the small picture.
    #[test]
    fn a_small_picture_of_another_shape() {
        let white = |w: u32, h: u32| (w, h, vec![255u8; (w * h * 4) as usize]);
        let rows = |(w, h, px): (u32, u32, Vec<u8>)| -> Vec<String> {
            (0..h).map(|y| (0..w).map(|x| if px[((y * w + x) * 4) as usize] > 0 { '#' } else { '.' }).collect()).collect()
        };
        assert_eq!(rows(inside(white(2, 4), (16, 8), 16, 8).unwrap()), vec!["......####......"; 8]);
        let r = rows(inside(white(8, 2), (1600, 800), 8, 4).unwrap());
        assert_eq!(r, ["........", "########", "########", "........"]);
        // of its shape: as it is
        assert_eq!(inside(white(4, 2), (1600, 800), 8, 4).unwrap().0, 4);
        // what is around it can be seen through nowhere
        assert!(inside(white(2, 4), (16, 8), 16, 8).unwrap().2.chunks_exact(4).all(|p| p[3] == 255));
    }
}
