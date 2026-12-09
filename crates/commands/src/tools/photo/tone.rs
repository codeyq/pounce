//! Light by itself: exposure, highlights, shadows, whites, blacks and a little colour, so that a photo uses the tones that a screen has. A set is judged once, by the
//! photo that is looked at, and stays even.
use super::white::{Unit, units};
use super::*;
use std::sync::Arc;

/// What is set, in this order.
const SET: [&str; 6] = ["exposure", "highlights", "shadows", "whites", "blacks", "color_boost"];
/// Tones that lie farther apart are those of hard light: they may come closer.
const HARSH: f64 = 0.27;
/// How far black is lifted at most: a photo has some of it.
const BLACK: f64 = 12.0;
/// Longest side of the pictures that are judged.
const SIDE: u32 = 480;
/// Codes of a picture as it is shown (sRGB): its tones from dark to light, and how much colour it has.
struct Tones {
    y: Vec<f32>,
    /// Those that are not white on purpose.
    rest: Vec<f32>,
    colour: f64,
    /// How far its tones lie apart.
    spread: f64,
    /// Share of the skin of faces that is burnt out, and how light it is (0: there is none).
    burnt: f64,
    skin: f64,
}
/// What is looked at by those who know faces and scenes.
fn seen(i: &pn_media::Image) -> pn_vision::frames::Picture {
    let rgb: Vec<u8> = i.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    pn_vision::frames::Picture::from_rgb(i.w, i.h, &rgb)
}
/// Where faces are in it, shares of the picture: their middle, without hair and what is beside them.
fn faces(i: &pn_media::Image) -> Vec<[f32; 4]> {
    let p = seen(i);
    // (a photo without people costs one look at it)
    let f = pn_vision::apple::faces(&p, false, false).unwrap_or_default();
    f.iter().filter(|f| f.bounds.h > 0.04).map(|f| { let b = f.bounds; [b.x + b.w * 0.2, b.y + b.h * 0.25, b.x + b.w * 0.8, b.y + b.h * 0.9] }).collect()
}
impl Tones {
    fn of(i: &pn_media::Image, faces: &[[f32; 4]], white: &[bool]) -> Result<Tones> {
        let (mut skin, mut burnt, mut face) = (0.0f64, 0.0f64, 0.0f64);
        for (k, p) in i.px.iter().enumerate().filter(|_| !faces.is_empty()) {
            let q = [((k as u32 % i.w) as f32 + 0.5) / i.w as f32, ((k as u32 / i.w) as f32 + 0.5) / i.h as f32];
            if p[3] >= 0.5 && faces.iter().any(|f| q[0] > f[0] && q[1] > f[1] && q[0] < f[2] && q[1] < f[3]) {
                skin += 1.0;
                face += luma(p) as f64;
                // (a small picture has less of it than the photo, and highlights leave white what is white: some room)
                burnt += (p[0].max(p[1]).max(p[2]) > 0.955) as u8 as f64
            }
        }
        let (mut y, mut rest, mut colour) = (vec![], vec![], 0.0);
        for (k, p) in i.px.iter().enumerate().filter(|(_, p)| p[3] >= 0.5 && p.iter().all(|v| v.is_finite())) {
            let v = luma(p);
            y.push(v);
            colour += (p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2])) as f64;
            if white.get(k) != Some(&true) {
                rest.push(v)
            }
        }
        ensure!(!y.is_empty(), "there is no picture to judge");
        if rest.is_empty() {
            rest = y.clone()
        }
        [&mut y, &mut rest].into_iter().for_each(|v| v.sort_by(f32::total_cmp));
        let colour = colour / y.len() as f64;
        let mean = y.iter().map(|v| *v as f64).sum::<f64>() / y.len() as f64;
        let spread = (y.iter().map(|v| (*v as f64 - mean).powi(2)).sum::<f64>() / y.len() as f64).sqrt();
        Ok(Tones { y, rest, colour, spread, burnt: burnt / skin.max(1.0), skin: face / skin.max(1.0) })
    }
    fn at(&self, share: f64) -> f64 {
        part(&self.y, share)
    }
    /// The middle of it: half of what it is by its median, half by its mean, so that neither a black jacket nor a white wall decides alone.
    /// What is white on purpose says nothing of how light the photo is.
    fn key(&self) -> f64 {
        0.5 * part(&self.rest, 0.5) + 0.5 * self.rest.iter().map(|v| *v as f64).sum::<f64>() / self.rest.len() as f64
    }
}
fn luma(p: &[f32; 4]) -> f32 {
    (0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).clamp(0.0, 1.0)
}
/// What of a photo is white on purpose, the background of a studio or a white sky: light, without colour, and as light beside it. Nothing where that is next to nothing or
/// next to all of it.
fn whites(i: &pn_media::Image) -> Vec<bool> {
    let w = i.w as usize;
    let of = |(k, p): (usize, &[f32; 4])| {
        let v = luma(p);
        let beside = [k.saturating_sub(3), k + 3, k.saturating_sub(3 * w), k + 3 * w];
        p[3] >= 0.5 && v > 0.86 && p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2]) < 0.06 && beside.iter().all(|n| i.px.get(*n).is_none_or(|q| (luma(q) - v).abs() < 0.02))
    };
    let m: Vec<bool> = i.px.iter().enumerate().map(of).collect();
    let share = m.iter().filter(|w| **w).count() as f64 / m.len().max(1) as f64;
    if (0.02..0.95).contains(&share) { m } else { vec![] }
}
/// The photo without what is beside it in its frame.
fn alone(i: &pn_media::Image) -> pn_media::Image {
    let (w, h) = (i.w as usize, i.h as usize);
    let on = |x: usize, y: usize| i.px[y * w + x][3] >= 0.5;
    let across: Vec<usize> = (0..w).filter(|x| (0..h).any(|y| on(*x, y))).collect();
    let down: Vec<usize> = (0..h).filter(|y| (0..w).any(|x| on(x, *y))).collect();
    let (Some(x0), Some(x1), Some(y0), Some(y1)) = (across.first(), across.last(), down.first(), down.last()) else { return i.clone() };
    let px = (*y0..=*y1).flat_map(|y| i.px[y * w + x0..=y * w + x1].iter().copied()).collect();
    pn_media::Image { w: (x1 - x0 + 1) as u32, h: (y1 - y0 + 1) as u32, px, color_space: i.color_space.clone() }
}
/// How far a photo is dark on purpose, 0 to 1 each: a night, a dusk, a candle, as it is told by what is in it; one colour of light over most of it (a sunset, the blue hour) and nothing
/// that is bright; and much that is dark beside a little that is light.
struct Mood {
    light: f64,
    low_key: f64,
}
impl Mood {
    fn of(i: &pn_media::Image, t: &Tones) -> Mood {
        let share = |of: &dyn Fn(f32) -> bool| t.y.iter().filter(|v| of(**v)).count() as f64 / t.y.len() as f64;
        // (where nothing at all is light it is only too dark)
        let low_key = ramp(0.35, 0.55, share(&|v| v < 0.12)) * ramp(0.18, 0.10, share(&|v| v > 0.5)) * ramp(0.45, 0.62, t.at(0.995));
        let (share, bright) = one_colour(i);
        let colour = (ramp(0.35, 0.60, share) * ramp(0.55, 0.42, t.at(0.9))).max(ramp(0.60, 0.70, share) * ramp(0.55, 0.42, bright));
        Mood { light: colour.max(super::cast::of_night(&seen(i)) * ramp(0.45, 0.30, t.key())), low_key }
    }
    fn most(&self) -> f64 {
        self.light.max(self.low_key)
    }
}
pub(super) fn ramp(a: f64, b: f64, x: f64) -> f64 {
    ((x - a) / (b - a)).clamp(0.0, 1.0)
}
/// How much of a picture has one strong colour that light can have (leaves have theirs), and how bright the strongest channel of that is in the middle.
fn one_colour(i: &pn_media::Image) -> (f64, f64) {
    let mut hues: [Vec<f32>; 36] = std::array::from_fn(|_| vec![]);
    let mut all = 0;
    for p in i.px.iter().filter(|p| p[3] >= 0.5) {
        let (hi, lo) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
        let d = hi - lo;
        all += 1;
        if hi > 0.1 && d > 0.45 * hi {
            let h = if hi == p[0] { ((p[1] - p[2]) / d).rem_euclid(6.0) } else if hi == p[1] { (p[2] - p[0]) / d + 2.0 } else { (p[0] - p[1]) / d + 4.0 };
            hues[((h * 6.0) as usize).min(35)].push(hi)
        }
    }
    let near = |c: usize| (0..7).map(move |k| (c + 33 + k) % 36);
    let many = |c: usize| near(c).map(|h| hues[h].len()).sum::<usize>();
    let Some(most) = (0..36).filter(|c| !(6..17).contains(c)).max_by_key(|c| many(*c)).filter(|c| many(*c) > 0) else { return (0.0, 1.0) };
    let mut v: Vec<f32> = near(most).flat_map(|h| hues[h].iter().copied()).collect();
    v.sort_by(f32::total_cmp);
    (v.len() as f64 / all as f64, part(&v, 0.5))
}
fn part(v: &[f32], share: f64) -> f64 {
    v[((v.len() - 1) as f64 * share).round() as usize] as f64
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p0 = app.begun();
    let list = photos(&p0, a)?;
    ensure!(!list.is_empty(), "there is no photo in it");
    let all = units(&p0, &list, a.bool("alone") == Some(true));
    let found = all_of(c, all.len(), "judging light", &|i| solve(app, &p0, &all[i]))?;
    let names = SET.map(str::to_string);
    let (_, info) = app.mutate(a, "Auto tone", |p| {
        all.iter().zip(&found).try_for_each(|(u, v)| {
            let v: Vec<Value> = v.iter().map(|x| json!(x)).collect();
            u.look(p, &names.iter().zip(&v).collect::<Vec<_>>())
        })
    })?;
    let rows: Vec<Value> = all.iter().zip(&found).map(|(u, v)| json!({"photos": u.photos.iter().map(|x| cid(x.1.id)).collect::<Vec<_>>(), "values": SET.iter().zip(v).map(|(k, x)| (k.to_string(), json!(x))).collect::<serde_json::Map<_, _>>()})).collect();
    Ok(with(info, json!({"toned": rows})).into())
}
fn solve(app: &App, p0: &ProjectRef, u: &Unit) -> Result<[f64; 6]> {
    let (s, c) = &u.photos[0];
    let mut base = Project::clone(p0);
    if let Ok(m) = base.media_mut(c.media) {
        if m.is_raw_photo() {
            m.decode.raw.reduce = 4
        }
    }
    // (one that was rejected is developed as the others are)
    base.clip_mut(s.id, c.id)?.enabled = true;
    let t = s.rate.snap_down(moment(s, c));
    let names = SET.map(str::to_string);
    let picture = |v: &[f64; 6]| -> Result<pn_media::Image> {
        let mut p = base.clone();
        let x: Vec<Value> = v.iter().map(|x| json!(x)).collect();
        u.look(&mut p, &names.iter().zip(&x).collect::<Vec<_>>())?;
        let p = Arc::new(p);
        let s = p.seq(s.id).context("album")?;
        let o = RenderOpts { transparent: true, ..match_look::opts(s, "srgb", c.id, SIDE) };
        view::exact(app.engine.picture(&Plan::build(&p, s, t, &o))?)
    };
    let mut v = [0f64; 6];
    let first = picture(&v)?;
    let (who, white) = (faces(&first), whites(&first));
    let shown = |v: &[f64; 6]| -> Result<Tones> { Tones::of(&picture(v)?, &who, &white) };
    let was = shown(&v)?;
    // how light it should be: most of the way to the middle, less for what is dark or light on purpose (a night has little that is light)
    let night = was.at(0.9) < 0.35;
    let key = was.key();
    let mood = Mood::of(&alone(&first), &was);
    let dark = mood.most();
    // what is light on purpose (snow, a white beach, a bright sky) keeps its light: it gets darker only as far as that gives back what burns out, which a photo
    // can where it has more than white (camera RAW). What burnt out in a JPEG is as white at any exposure, and darker it is grey
    let back = if key > 0.46 && !night { comes_back(&first, &picture(&[-1.0, 0.0, 0.0, 0.0, 0.0, 0.0])?) } else { 0.0 };
    let want = key + (0.46 - key) * if night { 0.3 } else if key > 0.46 { 0.5 * back } else { 0.7 - 0.4 * dark };
    v[0] = reach(&mut |x| { v[0] = x; Ok(shown(&v)?.key()) }, want, 0.5, [-1.5, 2.0], 0.005)?;
    // (what has a bright sky already keeps its contrast: a dark wood below it is dark, and lighter it would lie in a haze)
    v[0] = v[0].min(0.25 + 1.75 * ((0.85 - was.at(0.93)) / 0.25).clamp(0.0, 1.0));
    // what is dark on purpose stays so: a little lighter, and no more where something in it is light
    let little = 0.25 + 0.5 * (1.0 - mood.light) * ramp(0.85, 0.55, was.at(0.995));
    v[0] = v[0].min(2.0 + (little - 2.0) * dark);
    // (a face before a dark wall is lit as it should be: it gets a little lighter, or as light as a face in the shade is)
    let most = (was.skin + 0.05).max(0.42);
    if was.skin > 0.0 && v[0] > 0.0 && shown(&v)?.skin > most {
        let top = v[0];
        v[0] = reach(&mut |x| { v[0] = x; Ok(shown(&v)?.skin) }, most, 0.3, [0.0, top], 0.005)?.clamp(0.0, top)
    }
    v[0] = (v[0] * 20.0).round() / 20.0;
    // what is nearly white or black has drawing again where there is much of it
    let now = shown(&v)?;
    v[1] = -(((part(&now.rest, 0.97) - 0.90) / 0.10).clamp(0.0, 1.0) * 60.0).round();
    v[2] = (((0.14 - now.at(0.10)) / 0.14).clamp(0.0, 1.0) * if night { 20.0 } else { 45.0 } * (1.0 - 0.7 * dark)).round();
    // the ends of it lie at the ends of the screen. What is light already and a large part of the photo (a lawn in the sun, snow, a sky) is not made lighter for
    // a few places that are not yet white
    if !night {
        let most = ((0.80 - shown(&v)?.at(0.80)) / 0.20).clamp(0.0, 1.0) * 40.0 * (1.0 - dark);
        v[3] = reach(&mut |x| { v[3] = x; Ok(shown(&v)?.at(0.995)) }, 0.965, 20.0, [if white.is_empty() { -50.0 * (1.0 - dark) } else { 0.0 }, most.max(1.0)], 0.004)?.round().min(most.round())
    }
    v[4] = reach(&mut |x| { v[4] = x; Ok(shown(&v)?.at(0.005)) }, 0.03, 20.0, [-50.0 + 30.0 * dark, BLACK * (1.0 - dark)], 0.004)?.round();
    let now = shown(&v)?;
    v[5] = ((0.24 - now.colour) * 100.0 * (1.0 - 0.5 * dark)).clamp(0.0, 15.0).round();
    // (pictures without colour have none that could grow)
    if now.colour < 0.02 {
        v[5] = 0.0
    }
    // skin keeps its drawing: where it would burn out, first it gets no more light, then the light parts come back, then the whole of it gets darker
    let most = (was.burnt + 0.01).max(0.015);
    for _ in 0..24 {
        if shown(&v)?.burnt <= most {
            break;
        }
        match v[0] > 0.0 {
            true => v[0] = ((v[0] - 0.1).max(0.0) * 100.0).round() / 100.0,
            _ if v[1] > -50.0 => v[1] = (v[1] - 15.0).max(-50.0),
            _ => v[0] = ((v[0] - 0.15) * 100.0).round() / 100.0,
        }
    }
    // what has its contrast keeps it, and a face its light: what brings it to the middle and back the ends of it is done as far as the photo does not get grey
    // by it (snow that would be darker, a dark room whose window would burn out)
    let grey = |t: &Tones| t.spread < was.spread.min(HARSH) * 0.99 || (t.burnt <= most && was.skin > 0.0 && t.skin < was.skin - 0.01);
    let (ends, mut left) = (v, 1.0);
    while left > 0.0 && grey(&shown(&v)?) {
        left = f64::max(left - 0.25, 0.0);
        let before = v[0];
        (v[0], v[1], v[2], v[4]) = ((ends[0] * left * 100.0).round() / 100.0, (ends[1] * left).round(), (ends[2] * left).round(), if ends[4] > 0.0 { (ends[4] * left).round() } else { ends[4] });
        // (skin that would burn out keeps the exposure that kept it)
        if v[0] > before && shown(&v)?.burnt > most {
            v[0] = before
        }
    }
    // (no -0)
    Ok(v.map(|v| v + 0.0))
}
/// How much of a photo burns out and comes back a stop darker, 0 to 1: a twentieth of it that is white in all three colours and has drawing again at -1 is all.
/// Burnt out in the file (a JPEG) it is as even darker as it was white.
fn comes_back(was: &pn_media::Image, darker: &pn_media::Image) -> f64 {
    let white: Vec<usize> = was.px.iter().enumerate().filter(|(_, p)| p[3] >= 0.5 && p[0].min(p[1]).min(p[2]) >= 0.98).map(|(k, _)| k).collect();
    let share = white.len() as f64 / was.px.len().max(1) as f64;
    if share < 0.005 || darker.px.len() != was.px.len() {
        return 0.0;
    }
    let y: Vec<f64> = white.iter().map(|k| luma(&darker.px[*k]) as f64).collect();
    let mean = y.iter().sum::<f64>() / y.len() as f64;
    let drawing = (y.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / y.len() as f64).sqrt();
    (share / 0.05).clamp(0.0, 1.0) * ((drawing - 0.01) / 0.02).clamp(0.0, 1.0)
}
/// The value at which something that rises with it is what is wanted, in a range.
fn reach(f: &mut dyn FnMut(f64) -> Result<f64>, want: f64, step: f64, [lo, hi]: [f64; 2], near: f64) -> Result<f64> {
    let (mut a, mut fa) = (0.0, f(0.0)?);
    if (fa - want).abs() < near {
        return Ok(a);
    }
    let mut b: f64 = if fa < want { step } else { -step }.clamp(lo, hi);
    if b == a {
        return Ok(a);
    }
    for _ in 0..6 {
        let fb = f(b)?;
        if (fb - want).abs() < near || (fb - fa).abs() < 1e-5 {
            return Ok(if (fb - want).abs() <= (fa - want).abs() { b } else { a });
        }
        let to = (b + (want - fb) * (b - a) / (fb - fa)).clamp(b - 4.0 * step, b + 4.0 * step).clamp(lo, hi);
        (a, fa) = (b, fb);
        if (to - b).abs() < 1e-3 * (hi - lo) {
            return Ok(to);
        }
        b = to
    }
    Ok(b)
}
