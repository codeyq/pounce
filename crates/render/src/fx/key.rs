//! Keys (single-channel pictures, 0..1): shrink and grow, levels.
//!
//! Growing by `r` takes the largest value within a disc of radius `r` around every pixel, shrinking the smallest, of the key as a continuous picture (bilinear
//! between its pixels). So every edge moves by exactly `r` whatever its direction and softness, parts of a pixel included; flat parts keep their value;
//! corners that point outward become round when they grow, as round corners stay. Shrink and grow in turn take out what is thinner than the disc (opening),
//! grow and shrink fill it (closing).
use super::*;

pub(super) static M: Module = Module::new("fx.key", &[include_str!("key.metal")]);

/// Largest disc that is searched pixel by pixel. Discs add up: what is larger goes on from there.
const WHOLE: f32 = 31.0;
/// Points on the outline of the discs that are added: what lies between them is within 0.04 px of a circle up to 100 px.
const RING: usize = 96;
const TILE: u32 = 8;
/// Output pixels.
const MOST: f32 = 255.0;

/// What one disc reads at a pixel.
struct Disc {
    /// Longest power of two of neighbours in a row that is asked for (1: none).
    row: u32,
    /// (line, half width) in whole pixels.
    rows: Vec<[f32; 4]>,
    /// What the outline reads: cells of four points of the first disc (see `arc` in key.metal), offsets of rings.
    points: Vec<[f32; 4]>,
}
impl Disc {
    /// Cells, or points.
    fn outline(&self) -> usize {
        if self.rows.is_empty() { self.points.len() } else { self.points.len() / 3 }
    }
}
/// `n` points of a circle, the first at `turn` steps.
fn circle(r: f32, n: usize, turn: f32) -> impl Iterator<Item = [f32; 4]> {
    (0..n).map(move |i| {
        let a = (i as f32 + turn) / n as f32 * std::f32::consts::TAU;
        [r * a.cos(), r * a.sin(), 0.0, 0.0]
    })
}
/// Everything within `r` px of the middle of a pixel. The interpolated key is largest on a pixel or on the outline. That goes through cells between the middles
/// of four pixels; in each it is looked at where it enters and three times on its way. Cells and pixels enter where the outline is already, so the result is
/// continuous in `r`.
fn disc(r: f32) -> Disc {
    let top = r.floor() as i32;
    let rows: Vec<[f32; 4]> = (-top..=top).map(|y| [y as f32, (r * r - (y * y) as f32).max(0.0).sqrt().floor(), 0.0, 0.0]).collect();
    // angles at which the outline crosses the lines of the grid
    let mut turns: Vec<f64> = vec![];
    for i in -top..=top {
        let (a, b) = ((i as f64 / r as f64).clamp(-1.0, 1.0).acos(), (i as f64 / r as f64).clamp(-1.0, 1.0).asin());
        turns.extend([a, -a, b, std::f64::consts::PI - b].map(|x| x.rem_euclid(std::f64::consts::TAU)))
    }
    turns.sort_by(f64::total_cmp);
    let last = turns[0] + std::f64::consts::TAU;
    turns.push(last);
    let mut points: Vec<[f32; 4]> = vec![];
    for (a, b) in turns.iter().zip(&turns[1..]).filter(|(a, b)| *b - *a > 1e-7) {
        let at = |k: f64| [r as f64 * (a + (b - a) * k).cos(), r as f64 * (a + (b - a) * k).sin()];
        let cell = at(0.5).map(f64::floor);
        let f: [f32; 8] = std::array::from_fn(|i| (at((i / 2) as f64 * 0.25)[i % 2] - cell[i % 2]).clamp(0.0, 1.0) as f32);
        points.extend([[cell[0] as f32, cell[1] as f32, 0.0, 0.0], [f[0], f[1], f[2], f[3]], [f[4], f[5], f[6], f[7]]])
    }
    Disc { row: 1 << (2 * top as u32 + 1).ilog2().min(4), rows, points }
}
/// The discs that add up to `r`: the first is searched whole, the others are no larger than what is there before them.
fn discs(r: f32) -> Vec<Disc> {
    let mut list = vec![disc(r.min(WHOLE))];
    let mut sum = r.min(WHOLE);
    while sum < r {
        let x = (r - sum).min(sum);
        let turn = if list.len() % 2 == 1 { 0.5 } else { 0.0 };
        list.push(Disc { row: 1, rows: vec![], points: circle(x, RING, turn).collect() });
        sum += x
    }
    list
}
/// `t`: single-channel key 0..1 (R16F). `px`: timeline pixels, + grows, - shrinks, continuous, 0 = unchanged (at most 255 output pixels). Outside the frame the
/// key goes on as at its edge, so the border neither eats nor feeds it.
pub(crate) fn grow(c: &mut Ctx, t: &Tex, px: f32) -> Result<Tex> {
    let r = (px * c.k).abs().min(MOST);
    if px == 0.0 || !r.is_finite() || r <= 0.0 {
        return Ok(t.clone());
    }
    let list = discs(r);
    // tiles that hold all a pixel can see: two pixels more per disc, for what is between pixels
    let reach = ((r + 2.0 * list.len() as f32) / TILE as f32).ceil();
    let (w, h) = (t.width().div_ceil(TILE), t.height().div_ceil(TILE));
    let mut tiles = c.pass(&M, "key_tiles").ins(&[t]).at(w, h, Fmt::RG16Float)?;
    for d in [[1.0, 0.0], [0.0, 1.0]] {
        tiles = c.pass(&M, "key_spread").ins(&[&tiles]).u(&[[d[0], d[1], reach, 0.0]]).like(&tiles)?
    }
    let min = [(0, Const::Bool(px < 0.0))];
    let mut out = t.clone();
    for (i, d) in list.iter().enumerate() {
        let data: Vec<[f32; 4]> = d.rows.iter().chain(&d.points).copied().collect();
        let u = [[d.rows.len() as f32, d.outline() as f32, 0.0, 0.0]];
        out = if i == 0 {
            let rows = if d.row > 1 {
                c.pass(&M, "key_rows").consts(&min).ins(&[t]).u(&[[d.row as f32, 0.0, 0.0, 0.0]]).at(t.width(), t.height(), fmt::RGBA16F)?
            } else {
                t.clone()
            };
            c.pass(&M, "key_disc").consts(&min).ins(&[&out, &rows, &tiles]).u(&u).data(&data).like(t)?
        } else {
            c.pass(&M, "key_ring").consts(&min).ins(&[&out, &tiles]).u(&u).data(&data).like(t)?
        }
    }
    Ok(out)
}
/// Levels of a key: at `low` and below it is 0, at `high` and above 1, linear between; (0, 1) = unchanged. `high` at or below `low`: a hard step at `low`.
pub(crate) fn levels(c: &mut Ctx, t: &Tex, low: f32, high: f32) -> Result<Tex> {
    if (low, high) == (0.0, 1.0) {
        return Ok(t.clone());
    }
    c.pass(&M, "key_levels").ins(&[t]).u(&[[low, high, 0.0, 0.0]]).like(t)
}
#[cfg(test)]
mod tests;
