//! Warps by hand: pins, and curves around the picture.
use super::blur::Edge;
use super::*;

pub(super) static M: Module = Module::new("fx.bend", &[include_str!("bend.metal")]);

pub(crate) fn pin_warp(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (w, h) = (t.width() as f32, t.height() as f32);
    let n = p.i("pins").clamp(1, 6) as usize;
    const IDS: [(&str, &str); 6] = [("from1", "to1"), ("from2", "to2"), ("from3", "to3"), ("from4", "to4"), ("from5", "to5"), ("from6", "to6")];
    let pin = |i: usize| {
        let (a, b) = (p.v(IDS[i].0), p.v(IDS[i].1));
        [b[0] * w, b[1] * h, a[0] * w, a[1] * h]
    };
    let pins: [[f32; 4]; 6] = std::array::from_fn(pin);
    if pins[..n].iter().all(|x| x[0] == x[2] && x[1] == x[3]) {
        return Ok(t.clone());
    }
    let u: Vec<[f32; 4]> = std::iter::once([n as f32, 0.0, 0.0, 0.0]).chain(pins).collect();
    c.pass(&M, "bd_pin").modes(&[0, Edge::Mirror as i32]).ins(&[t]).u(&u).out(t)
}
pub(crate) fn curve_warp(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (w, h) = (t.width() as f32, t.height() as f32);
    let ids = ["top_left", "top_a", "top_b", "top_right", "bottom_left", "bottom_a", "bottom_b", "bottom_right", "left_a", "left_b", "right_a", "right_b"];
    let v = ids.map(|k| p.v(k));
    let s = schemas::video_fx("curve_warp").context("unknown effect")?;
    if ids.iter().zip(&v).all(|(k, v)| s.def(k).is_some_and(|d| d.def[0] == v[0] && d.def[1] == v[1])) {
        return Ok(t.clone());
    }
    let at = |i: usize| [v[i][0] * w, v[i][1] * h];
    let pair = |a: usize, b: usize| [at(a)[0], at(a)[1], at(b)[0], at(b)[1]];
    let u = [pair(0, 1), pair(2, 3), pair(4, 5), pair(6, 7), pair(0, 8), pair(9, 4), pair(3, 10), pair(11, 7), [w, h, 0.0, 0.0]];
    c.pass(&M, "bd_curves").modes(&[0, p.i("edge")]).ins(&[t]).u(&u).out(t)
}
