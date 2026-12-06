//! Skins of dual quaternions: the turns and moves of the bones that hold a place are blended as dual quaternions, which keeps a limb that bends as thick as it was,
//! and their scales as numbers (L. Kavan, S. Collins, J. Žára, C. O'Sullivan, Geometric Skinning with Approximate Dual Quaternion Blending, ACM Transactions on
//! Graphics 27 (4), 2008, section 4; a transform taken apart into a move, a turn and a scale, and the scale blended beside, as ufbx does it, Samuli Raivio, MIT).
use crate::math::{M34, V, len, mul};

/// A transform taken apart: first its scale, then its turn (x, y, z, w), then its move.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Apart {
    pub scale: V,
    pub turn: [f64; 4],
    pub at: V,
}
/// A turn as a quaternion x, y, z, w (K. Shoemake, Animating rotation with quaternion curves, SIGGRAPH 1985, of the largest of the four).
fn quat(r: &[[f64; 3]; 3]) -> [f64; 4] {
    let t = r[0][0] + r[1][1] + r[2][2];
    let q = if t > 0.0 {
        let s = (t + 1.0).sqrt() * 2.0;
        [(r[2][1] - r[1][2]) / s, (r[0][2] - r[2][0]) / s, (r[1][0] - r[0][1]) / s, 0.25 * s]
    } else if r[0][0] > r[1][1] && r[0][0] > r[2][2] {
        let s = (1.0 + r[0][0] - r[1][1] - r[2][2]).max(0.0).sqrt() * 2.0;
        [0.25 * s, (r[0][1] + r[1][0]) / s, (r[0][2] + r[2][0]) / s, (r[2][1] - r[1][2]) / s]
    } else if r[1][1] > r[2][2] {
        let s = (1.0 + r[1][1] - r[0][0] - r[2][2]).max(0.0).sqrt() * 2.0;
        [(r[0][1] + r[1][0]) / s, 0.25 * s, (r[1][2] + r[2][1]) / s, (r[0][2] - r[2][0]) / s]
    } else {
        let s = (1.0 + r[2][2] - r[0][0] - r[1][1]).max(0.0).sqrt() * 2.0;
        [(r[0][2] + r[2][0]) / s, (r[1][2] + r[2][1]) / s, 0.25 * s, (r[1][0] - r[0][1]) / s]
    };
    let n = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    if n > 1e-12 && n.is_finite() { q.map(|v| v / n) } else { [0.0, 0.0, 0.0, 1.0] }
}
/// The lengths of its axes are its scale; where it turns a side inside out, the first axis that has a length is taken the other way.
pub fn apart(m: &M34) -> Apart {
    let mut scale: V = std::array::from_fn(|k| len(m.col(k)));
    if m.det() < 0.0
        && let Some(k) = (0..3).find(|k| scale[*k] > 0.0)
    {
        scale[k] = -scale[k]
    }
    let axes: [V; 3] = std::array::from_fn(|k| if scale[k] != 0.0 { mul(m.col(k), 1.0 / scale[k]) } else { [0.0; 3] });
    Apart { scale, turn: quat(&std::array::from_fn(|i| std::array::from_fn(|j| axes[j][i]))), at: m.col(3) }
}
/// Hamilton's product of two quaternions x, y, z, w.
fn times(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[3] * b[0] + b[3] * a[0] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] + b[3] * a[1] + a[2] * b[0] - a[0] * b[2],
        a[3] * b[2] + b[3] * a[2] + a[0] * b[1] - a[1] * b[0],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}
/// Where a place goes that so much of which bones hold (`w`: of `bones`, their sum `sum`), as dual quaternions; None where they say nothing.
pub fn blend(bones: &[Apart], w: &[(u16, f32)], sum: f64) -> Option<M34> {
    let (mut real, mut dual, mut scale) = ([0.0; 4], [0.0; 4], [0.0; 3]);
    let mut first: Option<[f64; 4]> = None;
    for (i, k) in w.iter().filter(|x| x.1 > 0.0) {
        let Some(b) = bones.get(*i as usize) else { continue };
        let k = *k as f64 / sum;
        // the same turn has two quaternions: the one on the side of the first
        let q0 = *first.get_or_insert(b.turn);
        let q = if (0..4).map(|j| q0[j] * b.turn[j]).sum::<f64>() < 0.0 { b.turn.map(|v| -v) } else { b.turn };
        let e = times([b.at[0] * 0.5, b.at[1] * 0.5, b.at[2] * 0.5, 0.0], q);
        for j in 0..4 {
            real[j] += q[j] * k;
            dual[j] += e[j] * k
        }
        for j in 0..3 {
            scale[j] += b.scale[j] * k
        }
    }
    let n = real.iter().map(|v| v * v).sum::<f64>();
    if !(n > 1e-24 && n.is_finite()) {
        return None;
    }
    // the move: twice the dual part times the conjugate of the real one, over the square of its length
    let c = [-real[0], -real[1], -real[2], real[3]];
    let t = times(dual, c);
    let at = [t[0] * 2.0 / n, t[1] * 2.0 / n, t[2] * 2.0 / n];
    Some(M34::moved(at).mul(&M34::of_quat(real)).mul(&M34::scaled(scale)))
}
/// A matrix of so much of one and the rest of the other.
pub fn mixed(a: &M34, b: &M34, share: f64) -> M34 {
    M34(std::array::from_fn(|i| std::array::from_fn(|j| a.0[i][j] * (1.0 - share) + b.0[i][j] * share)))
}
