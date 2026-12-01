//! Film in the fields of 29.97: fields that repeat, every five frames at the same places.
use crate::*;

/// Frames that are looked at in one place.
const RUN: i64 = 60;
/// The fields of a picture, a few numbers of every row: (even rows, odd rows).
fn rows(f: &VideoFrame) -> Option<(Vec<f32>, Vec<f32>)> {
    let wide = match f.layout {
        Layout::BiPlanar { bits, .. } | Layout::BiPlanarAlpha { bits, .. } => bits > 8,
        _ => return None,
    };
    let (w, h) = (f.crop[2] as usize, f.crop[3] as usize);
    f.pb.map_read(0, |d, bpr| {
        let mut o = (vec![], vec![]);
        for y in 0..h {
            let r = d.get(y * bpr..)?;
            let v = (0..w).step_by((w / 160).max(1)).map(|x| if wide { r.get(x * 2..x * 2 + 2).map_or(0.0, |b| u16::from_le_bytes([b[0], b[1]]) as f32 / 65535.0) } else { *r.get(x).unwrap_or(&0) as f32 / 255.0 });
            if y % 2 == 0 { o.0.extend(v) } else { o.1.extend(v) }
        }
        Some(o)
    })
    .ok()?
}
fn far(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len()).max(1);
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / n as f32
}
/// How much the first and the second field of each frame differ from those of the one before: where they repeat.
fn phase(first: &[f32], second: &[f32], from: i64) -> Option<pn_model::decode::Pulldown> {
    let mean = |v: &[f32], at: &dyn Fn(i64) -> bool| {
        let x: Vec<f32> = v.iter().enumerate().skip(1).filter(|(i, _)| at((*i as i64 + from).rem_euclid(5))).map(|x| *x.1).collect();
        x.iter().sum::<f32>() / x.len().max(1) as f32
    };
    let mut all: Vec<(f32, pn_model::decode::Pulldown)> = vec![];
    for advanced in [false, true] {
        for p in 0..5i64 {
            let (a, b) = ((p + 2) % 5, (p + if advanced { 3 } else { 4 }) % 5);
            let still = mean(first, &|k| k == a) + mean(second, &|k| k == b);
            let moving = mean(first, &|k| k != a) + mean(second, &|k| k != b);
            // nothing moves: nothing can be told
            if moving < 0.002 {
                continue;
            }
            all.push((still / moving, pn_model::decode::Pulldown { advanced, phase: p as u8 }));
        }
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let best = all.first().filter(|x| x.0 < 0.2 && all.get(1).is_none_or(|y| y.0 > x.0 * 2.0 + 0.05))?;
    Some(best.1)
}
/// The pulldown of a recording, as `MediaItem::decode` says it. None: it has none, or it changes, or too little moves to tell.
pub fn find(path: &Path, stream: u32, top_first: bool, d: Decode) -> Result<Option<pn_model::decode::Pulldown>> {
    let s = super::open_video(path, stream, OpenOptions { downscale: 0, decode: d, ..Default::default() })?;
    let n = s.frame_count();
    let mut found = None;
    for part in [0.1, 0.5, 0.8] {
        let from = ((n - RUN) as f64 * part) as i64;
        let from = from.max(0);
        let (mut first, mut second, mut last) = (vec![], vec![], None::<(Vec<f32>, Vec<f32>)>);
        for k in from..(from + RUN).min(n) {
            let Some(r) = rows(&*s.get(k)?) else { return Ok(None) };
            let d = last.as_ref().map_or((0.0, 0.0), |l| (far(&l.0, &r.0), far(&l.1, &r.1)));
            let d = if top_first { d } else { (d.1, d.0) };
            first.push(d.0);
            second.push(d.1);
            last = Some(r);
        }
        let Some(p) = phase(&first, &second, from) else { continue };
        if found.is_some_and(|f| f != p) {
            return Ok(None);
        }
        found = Some(p);
    }
    Ok(found)
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_model::decode::Pulldown;
    #[test]
    fn fields_that_repeat_say_the_phase() {
        for advanced in [false, true] {
            for p in 0..5i64 {
                // numbers of film pictures in the fields of frames
                let film = |n: i64| {
                    let (g, k) = ((n - p).div_euclid(5), (n - p).rem_euclid(5));
                    let [a, b] = if advanced { [[0, 0], [1, 1], [1, 2], [2, 2], [3, 3]] } else { [[0, 0], [1, 1], [1, 2], [2, 3], [3, 3]] }[k as usize];
                    (g * 4 + a, g * 4 + b)
                };
                for from in [0i64, 7] {
                    let d = |f: &dyn Fn(i64) -> i64| (0..60).map(|i| if i == 0 { 0.0 } else if f(i + from) == f(i + from - 1) { 0.0004 } else { 0.03 }).collect::<Vec<f32>>();
                    let (a, b) = (d(&|n| film(n).0), d(&|n| film(n).1));
                    assert_eq!(phase(&a, &b, from), Some(Pulldown { advanced, phase: p as u8 }), "{advanced} {p} from {from}");
                    // and the pictures that are put together are whole ones, in their order
                    let x = Pulldown { advanced, phase: p as u8 };
                    let rate = FrameRate::new(30_000, 1001);
                    let film_rate = FrameRate::new(24_000, 1001);
                    for k in 8..40i64 {
                        let (i, j) = x.at(film_rate.from_frame(k), rate);
                        // it is seen when it was seen
                        assert!((i as f64 - k as f64 * 1.25).abs() <= 2.0, "{advanced} {p}: picture {k} is of frame {i}");
                        assert_eq!(film(i).0, film(j).1, "{advanced} {p}: picture {k} is of frames {i} and {j}");
                        let (i2, _) = x.at(film_rate.from_frame(k + 1), rate);
                        assert_eq!(film(i2).0, film(i).0 + 1, "{advanced} {p}: after {k}");
                    }
                }
            }
        }
        // video that moves in every field, and a still picture, have none
        assert_eq!(phase(&[0.03; 60], &[0.03; 60], 0), None);
        assert_eq!(phase(&[0.0001; 60], &[0.0001; 60], 0), None);
    }
}
