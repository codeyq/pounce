//! Outlines of polygon and Bezier windows, made ready for the shader. The distance to an outline of 200 edges is needed for every pixel of
//! every window; a grid over the outline tells which few edges matter where, and where none do. The picture is the same.
use parking_lot::Mutex;
use std::sync::Arc;

pub const MAX_POINTS: usize = 256;
/// Cells per side.
const DIM: usize = 24;
const KEPT: usize = 64;
type P = [f32; 2];

/// An outline in its own space, and its grid:
/// `data[..n]` the corners; from `cells` on `DIM`² cells: (-1, _) outside, (-2, _) inside, else (index in `data` of the list of its edges,
/// number of edges · 2 + 1 if the edges that are not listed enclose it); then the lists, two edges per entry, edge i from corner i-1 to i.
#[derive(Debug)]
pub struct Shape {
    pub data: Vec<P>,
    pub n: u32,
    pub cells: u32,
    /// Corner of the grid and cells per unit. Outside of the grid is outside of the window.
    pub grid: [f32; 4],
}
pub const CELLS_PER_SIDE: u32 = DIM as u32;

fn edge(pts: &[P], i: usize) -> (P, P) {
    (pts[i], pts[if i == 0 { pts.len() - 1 } else { i - 1 }])
}
fn dist2(p: P, (a, b): (P, P)) -> f32 {
    let (e, v) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let k = ((v[0] * e[0] + v[1] * e[1]) / (e[0] * e[0] + e[1] * e[1]).max(1e-12)).clamp(0.0, 1.0);
    let t = [v[0] - e[0] * k, v[1] - e[1] * k];
    t[0] * t[0] + t[1] * t[1]
}
/// A ray from p to the right crosses the edge.
fn crosses(p: P, (a, b): (P, P)) -> bool {
    (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
}
/// The outline with a grid that is right for distances up to `margin` on both sides.
pub fn shape(points: &[P], margin: f32) -> Arc<Shape> {
    static KEEP: Mutex<Vec<(Vec<P>, u32, Arc<Shape>)>> = Mutex::new(Vec::new());
    let points = &points[..points.len().min(MAX_POINTS)];
    // a margin that changes a little (a tracked size) finds the same grid
    let margin = 1.25f32.powf(margin.max(1e-5).log(1.25).ceil() + 0.01);
    let bits = margin.to_bits();
    let mut keep = KEEP.lock();
    if let Some(i) = keep.iter().rposition(|k| k.1 == bits && k.0 == points) {
        let k = keep.remove(i);
        let s = k.2.clone();
        keep.push(k);
        return s;
    }
    drop(keep);
    let s = Arc::new(build(points, margin));
    let mut keep = KEEP.lock();
    if keep.len() >= KEPT {
        keep.remove(0);
    }
    keep.push((points.to_vec(), bits, s.clone()));
    s
}
fn build(pts: &[P], margin: f32) -> Shape {
    let n = pts.len();
    let mut lo = [f32::MAX; 2];
    let mut hi = [f32::MIN; 2];
    for p in pts {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k] - margin);
            hi[k] = hi[k].max(p[k] + margin);
        }
    }
    let size = [0, 1].map(|k| ((hi[k] - lo[k]) / DIM as f32).max(1e-6));
    // a pixel next to a border may count as the neighbour's
    let slack = [0, 1].map(|k| size[k] * 2e-3 + 1e-6);
    let half = [0, 1].map(|k| size[k] * 0.5 + slack[k]);
    let h = (half[0] * half[0] + half[1] * half[1]).sqrt();
    let mut data = pts.to_vec();
    let cells = data.len();
    data.resize(cells + DIM * DIM, [-1.0, 0.0]);
    let mut d = vec![0f32; n];
    let mut list: Vec<u32> = Vec::with_capacity(n);
    for cy in 0..DIM {
        for cx in 0..DIM {
            let c = [lo[0] + (cx as f32 + 0.5) * size[0], lo[1] + (cy as f32 + 0.5) * size[1]];
            let mut least = f32::MAX;
            for (i, d) in d.iter_mut().enumerate() {
                *d = dist2(c, edge(pts, i));
                least = least.min(*d);
            }
            let least = least.sqrt();
            let cell = cells + cy * DIM + cx;
            if least > margin + h {
                let inside = (0..n).filter(|i| crosses(c, edge(pts, *i))).count() % 2 == 1;
                data[cell] = [if inside { -2.0 } else { -1.0 }, 0.0];
                continue;
            }
            // whichever edge is nearest to a point of the cell is this near to its middle
            let reach = (least + 2.0 * h) * (1.0 + 1e-4);
            let reach = reach * reach;
            let (x0, x1, y0, y1) = (c[0] - half[0], c[0] + half[0], c[1] - half[1], c[1] + half[1]);
            let mut inside = false;
            list.clear();
            for i in 0..n {
                let (a, b) = edge(pts, i);
                let (ey0, ey1) = (a[1].min(b[1]), a[1].max(b[1]));
                let (ex0, ex1) = (a[0].min(b[0]), a[0].max(b[0]));
                let in_band = ey1 > y0 && ey0 <= y1;
                let spans = ey0 <= y0 && ey1 > y1;
                if d[i] <= reach || in_band && ex1 >= x0 && !(spans && ex0 > x1) {
                    list.push(i as u32)
                } else if in_band && spans && ex0 > x1 {
                    // a ray from anywhere in the cell crosses it
                    inside = !inside
                }
            }
            data[cell] = [data.len() as f32, (list.len() * 2 + inside as usize) as f32];
            data.extend(list.chunks(2).map(|c| [c[0] as f32, c.get(1).map_or(0.0, |x| *x as f32)]));
        }
    }
    Shape { data, n: n as u32, cells: cells as u32, grid: [lo[0], lo[1], 1.0 / size[0], 1.0 / size[1]] }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Rng(u64);
    impl Rng {
        fn f(&mut self) -> f32 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40) as f32 / (1u64 << 24) as f32
        }
    }
    /// Signed distance over all edges: what the shader did before.
    fn plain(pts: &[P], p: P) -> f32 {
        let d = (0..pts.len()).map(|i| dist2(p, edge(pts, i))).fold(1e9, f32::min).sqrt();
        if (0..pts.len()).filter(|i| crosses(p, edge(pts, *i))).count() % 2 == 1 { -d } else { d }
    }
    /// What the shader does with the grid. Ok(distance) or Err(inside) where the distance is beyond the margin.
    fn by_grid(s: &Shape, p: P, looked: &mut usize) -> Result<f32, bool> {
        let g = [0, 1].map(|k| (p[k] - s.grid[k]) * s.grid[k + 2]);
        if g.iter().any(|x| !(*x >= 0.0 && *x < DIM as f32)) {
            return Err(false);
        }
        let cell = s.data[s.cells as usize + g[1] as usize * DIM + g[0] as usize];
        if cell[0] < 0.0 {
            return Err(cell[0] == -2.0);
        }
        let (count, mut inside) = (cell[1] as usize / 2, cell[1] as usize % 2 == 1);
        let mut d = 1e9f32;
        for k in 0..count {
            let e = edge(&s.data[..s.n as usize], s.data[cell[0] as usize + k / 2][k % 2] as usize);
            d = d.min(dist2(p, e));
            inside ^= crosses(p, e);
            *looked += 1;
        }
        Ok(if inside { -d.sqrt() } else { d.sqrt() })
    }
    fn outlines(g: &mut Rng) -> Vec<Vec<P>> {
        let mut v: Vec<Vec<P>> = vec![
            vec![[0.0, 0.0], [1.0, 0.0], [0.5, 0.8]],
            vec![[-0.4, -0.2], [0.4, -0.2], [0.4, 0.2], [-0.4, 0.2]],
            // ellipse of 192 edges, as eight Bezier vertices make
            (0..192).map(|i| i as f32 / 192.0 * std::f32::consts::TAU).map(|a| [0.5 * a.cos(), 0.3 * a.sin()]).collect(),
            // star
            (0..24).map(|i| (i as f32 / 24.0 * std::f32::consts::TAU, if i % 2 == 0 { 0.5 } else { 0.1 })).map(|(a, r)| [r * a.cos(), r * a.sin()]).collect(),
            // no area
            vec![[0.0, 0.0], [0.3, 0.0], [0.6, 0.0]],
            vec![[0.2, 0.2]; 4],
        ];
        // anything, crossing itself
        for n in [5, 17, 90, 256] {
            v.push((0..n).map(|_| [g.f() * 2.0 - 1.0, g.f() - 0.5]).collect());
        }
        v
    }
    #[test]
    fn the_grid_says_what_all_edges_say() {
        let mut g = Rng(77);
        for pts in outlines(&mut g) {
            for soft in [0.0, 0.004, 0.05, 0.4] {
                let margin = soft + 1e-4;
                let s = shape(&pts, margin);
                let mut looked = 0;
                let mut check = |p: P| {
                    let want = plain(&pts, p);
                    match by_grid(&s, p, &mut looked) {
                        Ok(d) => assert!((d - want).abs() < 1e-5 || d.abs() > margin && want.abs() > margin && d.signum() == want.signum(), "{p:?} {d} {want}"),
                        Err(inside) => assert!(want.abs() >= margin * 0.999 && inside == (want < 0.0), "{p:?} {inside} {want} margin {margin}"),
                    }
                };
                for _ in 0..4000 {
                    check([g.f() * 3.0 - 1.5, g.f() * 2.4 - 1.2]);
                }
                // on the borders of the cells and beside the corners
                for k in 0..=DIM {
                    let x = s.grid[0] + k as f32 / s.grid[2];
                    let y = s.grid[1] + k as f32 / s.grid[3];
                    for _ in 0..8 {
                        check([x, s.grid[1] + g.f() * DIM as f32 / s.grid[3]]);
                        check([s.grid[0] + g.f() * DIM as f32 / s.grid[2], y]);
                    }
                }
                for p in pts.iter().take(64) {
                    check(*p);
                    check([p[0] + (g.f() - 0.5) * 0.01, p[1]]);
                    check([p[0], p[1] + (g.f() - 0.5) * 0.01]);
                }
            }
        }
    }
    #[test]
    fn an_ellipse_is_cheap() {
        let pts: Vec<P> = (0..192).map(|i| i as f32 / 192.0 * std::f32::consts::TAU).map(|a| [0.5 * a.cos(), 0.3 * a.sin()]).collect();
        let s = shape(&pts, 0.02);
        let (mut looked, mut n) = (0, 0);
        for y in 0..90 {
            for x in 0..160 {
                let _ = by_grid(&s, [x as f32 / 90.0 - 0.89, y as f32 / 90.0 - 0.5], &mut looked);
                n += 1;
            }
        }
        let per = looked as f32 / n as f32;
        println!("{per:.2} edges per pixel instead of 192, {} entries", s.data.len());
        assert!(per < 6.0, "{per}");
        assert!(Arc::ptr_eq(&s, &shape(&pts, 0.0201)), "a little more margin is the same grid");
    }
}
