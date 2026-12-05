//! Light by itself: exposure, highlights, shadows, whites, blacks and a little colour, so that a photo uses the tones that a screen has. A set is judged once, by the
//! photo that is looked at, and stays even.
use super::white::{Unit, units};
use super::*;
use std::sync::Arc;

/// What is set, in this order.
const SET: [&str; 6] = ["exposure", "highlights", "shadows", "whites", "blacks", "color_boost"];
/// Longest side of the pictures that are judged.
const SIDE: u32 = 480;
/// Codes of a picture as it is shown (sRGB): its tones from dark to light, and how much colour it has.
struct Tones {
    y: Vec<f32>,
    colour: f64,
}
impl Tones {
    fn of(i: &pn_media::Image) -> Result<Tones> {
        let (mut y, mut colour) = (vec![], 0.0);
        for p in i.px.iter().filter(|p| p[3] >= 0.5 && p.iter().all(|v| v.is_finite())) {
            y.push((0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).clamp(0.0, 1.0));
            colour += (p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2])) as f64
        }
        ensure!(!y.is_empty(), "there is no picture to judge");
        y.sort_by(f32::total_cmp);
        let colour = colour / y.len() as f64;
        Ok(Tones { y, colour })
    }
    fn at(&self, share: f64) -> f64 {
        self.y[((self.y.len() - 1) as f64 * share).round() as usize] as f64
    }
    /// The middle of it: half of what it is by its median, half by its mean, so that neither a black jacket nor a white wall decides alone.
    fn key(&self) -> f64 {
        0.5 * self.at(0.5) + 0.5 * self.y.iter().map(|v| *v as f64).sum::<f64>() / self.y.len() as f64
    }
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
    let t = s.rate.snap_down(moment(s, c));
    let names = SET.map(str::to_string);
    let shown = |v: &[f64; 6]| -> Result<Tones> {
        let mut p = base.clone();
        let x: Vec<Value> = v.iter().map(|x| json!(x)).collect();
        u.look(&mut p, &names.iter().zip(&x).collect::<Vec<_>>())?;
        let p = Arc::new(p);
        let s = p.seq(s.id).context("album")?;
        let o = RenderOpts { transparent: true, ..match_look::opts(s, "srgb", c.id, SIDE) };
        Tones::of(&view::exact(app.engine.picture(&Plan::build(&p, s, t, &o))?)?)
    };
    let mut v = [0f64; 6];
    let was = shown(&v)?;
    // how light it should be: most of the way to the middle, less for what is dark or light on purpose (a night has little that is light)
    let night = was.at(0.9) < 0.35;
    let key = was.key();
    let want = key + (0.46 - key) * if night { 0.3 } else if key > 0.46 { 0.5 } else { 0.7 };
    v[0] = reach(&mut |x| { v[0] = x; Ok(shown(&v)?.key()) }, want, 0.5, [-1.5, 2.0], 0.005)?;
    v[0] = (v[0] * 20.0).round() / 20.0;
    // what is nearly white or black has drawing again where there is much of it
    let now = shown(&v)?;
    v[1] = -(((now.at(0.97) - 0.90) / 0.10).clamp(0.0, 1.0) * 60.0).round();
    v[2] = (((0.14 - now.at(0.10)) / 0.14).clamp(0.0, 1.0) * if night { 20.0 } else { 45.0 }).round();
    // the ends of it lie at the ends of the screen. What is light already and a large part of the photo (a lawn in the sun, snow, a sky) is not made lighter for
    // a few places that are not yet white
    if !night {
        let most = ((0.80 - shown(&v)?.at(0.80)) / 0.20).clamp(0.0, 1.0) * 40.0;
        v[3] = reach(&mut |x| { v[3] = x; Ok(shown(&v)?.at(0.995)) }, 0.965, 20.0, [-50.0, most.max(1.0)], 0.004)?.round().min(most.round())
    }
    v[4] = reach(&mut |x| { v[4] = x; Ok(shown(&v)?.at(0.005)) }, 0.03, 20.0, [-50.0, 30.0], 0.004)?.round();
    let now = shown(&v)?;
    v[5] = ((0.24 - now.colour) * 100.0).clamp(0.0, 15.0).round();
    // (pictures without colour have none that could grow)
    if now.colour < 0.02 {
        v[5] = 0.0
    }
    Ok(v)
}
/// The value at which something that rises with it is what is wanted, in a range.
fn reach(f: &mut dyn FnMut(f64) -> Result<f64>, want: f64, step: f64, [lo, hi]: [f64; 2], near: f64) -> Result<f64> {
    let (mut a, mut fa) = (0.0, f(0.0)?);
    if (fa - want).abs() < near {
        return Ok(a);
    }
    let mut b: f64 = if fa < want { step } else { -step };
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
