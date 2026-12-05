//! Vector slices (color-slice): seven vectors of hue, each with density, saturation and hue of its own, in a subtractive model. Colours become denser and
//! darker as they become more saturated, as dyes do, where they lie; greys stay.  9.7.
use pn_base::*;
use pn_color::Mat3;
use pn_model::*;

/// Degrees in the hue plane of Oklab: red, skin, yellow, green, cyan, blue, magenta. (Own design. Skin of every tone; the others are the corners of Rec.709, computed by Oklab, Ottosson 2020.)
pub const CENTERS: [f64; 7] = [29.2, 52.0, 109.8, 142.5, 194.8, 264.1, 328.4];
/// Purple lies between blue and magenta.
pub const PURPLE: f64 = 294.0;
/// Rows of the table, one a degree.
const ROWS: usize = 360;
/// What a hundred of density, hue and centre are: stops, degrees, degrees.
const STOPS: f64 = 1.0;
const TURN: f64 = 30.0;
const MOVE: f64 = 20.0;
fn vector(i: usize) -> (usize, usize) {
    (schemas::np::SLICE_RED + i, schemas::np::SLICE_RED_SOFT + i)
}
/// Density (stops), saturation (-1 to 1) and hue (degrees) that every degree of hue gets. None: none.
pub fn table(n: &Node, t: Time) -> Option<Vec<[f64; 3]>> {
    let s = schemas::node();
    let set: Vec<[f64; 4]> = (0..7).map(|i| n.params.get(s, vector(i).0, t).map(|v| v as f64 / 100.0)).collect();
    let purple = n.params.get(s, schemas::np::SLICE_PURPLE, t).map(|v| v as f64 / 100.0);
    if set.iter().chain([&purple]).all(|v| v[..3] == [0.0; 3]) {
        return None;
    }
    let purple_soft = (n.params.f(s, schemas::np::SLICE_PURPLE_SOFT, t) as f64 / 100.0).clamp(0.0, 1.0);
    let soft: Vec<f64> = (0..7).map(|i| (n.params.f(s, vector(i).1, t) as f64 / 100.0).clamp(0.0, 1.0)).collect();
    let mid: Vec<f64> = (0..7).map(|i| CENTERS[i] + set[i][3] * MOVE).collect();
    // (centres can be moved past each other: neighbours are those that lie beside it, not those that are called so)
    let mut order: [usize; 7] = std::array::from_fn(|i| i);
    order.sort_by(|a, b| mid[*a].total_cmp(&mid[*b]));
    let place = |i: usize| order.iter().position(|k| *k == i).unwrap_or(i);
    let way = |i: usize, by: usize| { let k = (place(i) + by) % 7; (mid[order[(k + 1) % 7]] - mid[order[k]]).rem_euclid(360.0) };
    let beside: [[f64; 2]; 7] = std::array::from_fn(|i| [way(i, 6), way(i, 0)]);
    let around = |d: f64| (d + 180.0).rem_euclid(360.0) - 180.0;
    let bump = |d: f64, reach: f64| if d.abs() >= reach { 0.0 } else { 0.5 + 0.5 * (std::f64::consts::PI * d / reach).cos() };
    let at = PURPLE + purple[3] * MOVE;
    // from blue to magenta, wherever those are
    let sides = [around(at - mid[5]).max(1.0), around(mid[6] - at).max(1.0)];
    Some(
        (0..ROWS)
            .map(|h| {
                let mut o = [0.0; 3];
                for i in 0..7 {
                    let d = around(h as f64 - mid[i]);
                    // as far as the next vector on that side; a hard one a quarter of that
                    let next = beside[i][(d >= 0.0) as usize];
                    let reach = next.max(1.0) * (0.25 + 0.75 * soft[i]);
                    let w = bump(d, reach);
                    o[0] += w * set[i][0] * STOPS;
                    o[1] += w * set[i][1];
                    o[2] += w * set[i][2] * TURN
                }
                if purple[..3] != [0.0; 3] {
                    let d = around(h as f64 - at);
                    let w = bump(d, sides[(d >= 0.0) as usize] * (0.25 + 0.75 * purple_soft));
                    (o[0], o[1], o[2]) = (o[0] + w * purple[0] * STOPS, o[1] + w * purple[1], o[2] + w * purple[2] * TURN)
                }
                [o[0], o[1].clamp(-1.0, 1.0), o[2]]
            })
            .collect(),
    )
}
/// What the shader reads: the matrix to the cones of Oklab and back, then the table. Where it begins.
pub(crate) fn bake(n: &Node, t: Time, to: &Mat3, o: &mut Vec<f32>) -> Option<usize> {
    let rows = table(n, t)?;
    let at = o.len();
    o.extend(to.0.iter().chain(&to.inverse().0).map(|v| *v as f32));
    o.extend(rows.iter().chain(&rows[..1]).flatten().map(|v| *v as f32));
    Some(at)
}
