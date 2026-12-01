//! Coverage of outlines: exact areas of pixels under polygons (tiles of lines on the CPU, pixels on the GPU), and masks whose edge is soft by an
//! amount of its own at every point.
use super::ir::Area;
use super::outline::{Line, P};
use crate::fx::{Ctx, Module};
use crate::*;

pub(crate) static M: Module = Module::new("comp.raster", &[include_str!("raster.metal")]);
const TILE: f64 = 32.0;

/// Polygons that are filled together; several parts lie over each other, each with its own share.
#[derive(Clone, Debug, Default)]
pub(crate) struct Part {
    pub lines: Vec<Line>,
    pub weight: f32,
}
#[derive(Clone, Debug)]
pub(crate) struct Job {
    pub parts: Vec<Part>,
    pub even_odd: bool,
    /// Px by which every edge is softened (centred) beside the feathers of its points.
    pub soft: f64,
    /// Px by which the edge is moved outward.
    pub expand: f64,
    pub invert: bool,
    /// Lines are strokes: the two numbers at every point are its radius and how much of that is soft, px. Nothing is filled.
    pub stroke: bool,
    pub key: u64,
    /// Where it can be anything but zero.
    pub area: Area,
}
impl Job {
    pub fn new(parts: Vec<Part>, even_odd: bool, soft: f64, expand: f64, invert: bool) -> Job {
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        let mut reach: f64 = 0.0;
        for p in &parts {
            for l in &p.lines {
                for q in &l.pts {
                    b = [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])]
                }
                for f in &l.feather {
                    reach = reach.max(f[1])
                }
            }
        }
        let r = reach + soft * 0.5 + expand.max(0.0) + 1.0;
        let area = if b[0] > b[2] { Area::EMPTY } else { Area(b).grown(r, r) };
        let mut job = Job { parts, even_odd, soft, expand, invert, stroke: false, key: 0, area: if invert { Area::ALL } else { area } };
        job.key = hash64(&job.bytes(), 0x7261_7374);
        job
    }
    /// What a brush covers that goes along the lines.
    pub fn strokes(lines: Vec<Line>, weight: f32) -> Job {
        // (a line may be upright, or a place: it has no size of its own)
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for l in &lines {
            let r = l.feather.iter().fold(0.0f64, |a, f| a.max(f[0])) + 1.0;
            for q in &l.pts {
                b = [b[0].min(q[0] - r), b[1].min(q[1] - r), b[2].max(q[0] + r), b[3].max(q[1] + r)]
            }
        }
        let mut job = Job::new(vec![Part { lines, weight }], false, 0.0, 0.0, false);
        job.stroke = true;
        job.area = if b[0] > b[2] { Area::EMPTY } else { Area(b) };
        job.key = hash64(&job.bytes(), 0x7261_7374);
        job
    }
    /// All that the coverage is made of; what has a number has it before it.
    pub fn bytes(&self) -> Vec<u8> {
        let mut out: Vec<u8> = vec![self.even_odd as u8, self.invert as u8 | (self.stroke as u8) << 1];
        let mut put = |v: f64| out.extend(v.to_bits().to_le_bytes());
        put(self.soft);
        put(self.expand);
        put(self.parts.len() as f64);
        for Part { lines, weight } in &self.parts {
            put(*weight as f64);
            put(lines.len() as f64);
            for Line { pts, closed, feather } in lines {
                put(*closed as u8 as f64);
                put(pts.len() as f64);
                pts.iter().flatten().for_each(|v| put(*v));
                put(feather.len() as f64);
                feather.iter().flatten().for_each(|v| put(*v))
            }
        }
        out
    }
    /// The same under a map of frame pixels (points only: lengths are those of the result).
    pub fn mapped(&self, m: &Mat3) -> Option<Job> {
        let scale = (m.0[0] * m.0[4] - m.0[1] * m.0[3]).abs().sqrt() / m.0[8].abs().max(1e-9);
        let mut parts = self.parts.clone();
        for l in parts.iter_mut().flat_map(|p| &mut p.lines) {
            for p in &mut l.pts {
                let q = m.apply([p[0], p[1], 1.0]);
                if q[2] < 1e-4 {
                    return None;
                }
                *p = [q[0] / q[2], q[1] / q[2]]
            }
            l.feather.iter_mut().for_each(|f| *f = f.map(|x| x * scale))
        }
        if self.stroke {
            let Part { lines, weight } = parts.pop()?;
            return Some(Job::strokes(lines, weight));
        }
        Some(Job::new(parts, self.even_odd, self.soft * scale, self.expand * scale, self.invert))
    }
    fn is_soft(&self) -> bool {
        self.stroke || self.soft > 1.0 || self.expand != 0.0 || self.parts.iter().flat_map(|p| &p.lines).any(|l| !l.feather.is_empty())
    }
    fn reach(&self) -> f64 {
        let f = self.parts.iter().flat_map(|p| &p.lines).flat_map(|l| &l.feather).fold(0.0f64, |a, f| a.max(f[0]).max(f[1]));
        f + self.soft * 0.5 + self.expand.abs() + 1.0
    }
}
/// What the GPU looks at: tiles (first part, parts), parts of tiles (first line, lines, winding left of the tile, share), lines of them (a, b), and
/// for soft edges lines near the tile with the bands at both ends.
#[derive(Default)]
pub(crate) struct Tiles {
    pub cols: u32,
    pub tiles: Vec<[u32; 4]>,
    pub parts: Vec<[u32; 4]>,
    pub lines: Vec<[f32; 4]>,
    pub near: Vec<[[f32; 4]; 2]>,
}
/// `open`: without the one back to the beginning.
fn edges(l: &Line, open: bool) -> impl Iterator<Item = (P, P, [[f64; 2]; 2])> + '_ {
    let n = l.pts.len();
    let f = move |i: usize| l.feather.get(i).copied().unwrap_or([0.0; 2]);
    (0..if open { n - 1 } else { n }).map(move |i| (l.pts[i], l.pts[(i + 1) % n], [f(i), f((i + 1) % n)]))
}
pub(crate) fn tiles(job: &Job, rect: [i32; 4]) -> Tiles {
    let (cols, rows) = ((rect[2] as f64 / TILE).ceil() as usize, (rect[3] as f64 / TILE).ceil() as usize);
    let (ox, oy) = (rect[0] as f64, rect[1] as f64);
    let mut out = Tiles { cols: cols as u32, ..Default::default() };
    let soft = job.is_soft();
    let reach = job.reach();
    // per part, the edges that meet each row of tiles, in order along their outlines
    type E = (P, P, [[f64; 2]; 2], usize);
    let mut by_row: Vec<Vec<Vec<E>>> = vec![vec![vec![]; rows]; job.parts.len()];
    let mut near_row: Vec<Vec<Vec<E>>> = vec![vec![vec![]; if soft { rows } else { 0 }]; job.parts.len()];
    for (pi, part) in job.parts.iter().enumerate() {
        for (li, l) in part.lines.iter().enumerate().filter(|l| l.1.pts.len() > 1) {
            for (a, b, f) in edges(l, job.stroke && !l.closed) {
                let (a, b) = ([a[0] - ox, a[1] - oy], [b[0] - ox, b[1] - oy]);
                let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
                let range = |lo: f64, hi: f64| {
                    let r0 = (lo / TILE).floor().max(0.0) as usize;
                    let r1 = if hi < 0.0 { 0 } else { ((hi / TILE).floor() as usize + 1).min(rows) };
                    r0..r1
                };
                if y1 > y0 && !job.stroke {
                    range(y0, y1).for_each(|r| by_row[pi][r].push((a, b, f, li)))
                }
                if soft {
                    range(y0 - reach, y1 + reach).for_each(|r| near_row[pi][r].push((a, b, f, li)))
                }
            }
        }
    }
    for row in 0..rows {
        let (ty0, ty1) = (row as f64 * TILE, (row as f64 + 1.0) * TILE);
        for col in 0..cols {
            let (tx0, tx1) = (col as f64 * TILE, (col as f64 + 1.0) * TILE);
            let first = out.parts.len();
            for (pi, part) in job.parts.iter().enumerate() {
                let (l0, n0) = (out.lines.len(), out.near.len());
                let mut winding = 0i32;
                // edges left of the tile count by their heights only: what follows each other is one
                let mut run: Option<(f64, f64, usize)> = None;
                let flush = |run: &mut Option<(f64, f64, usize)>, lines: &mut Vec<[f32; 4]>, winding: &mut i32| {
                    let Some((a, b, _)) = run.take() else { return };
                    let (lo, hi) = (a.min(b), a.max(b));
                    if hi <= ty0 || lo >= ty1 || a == b {
                        return;
                    }
                    if lo <= ty0 && hi >= ty1 {
                        *winding += if b > a { 1 } else { -1 }
                    } else {
                        lines.push([tx0 as f32 - 1.0, a as f32, tx0 as f32 - 1.0, b as f32])
                    }
                };
                for (a, b, _, li) in &by_row[pi][row] {
                    let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
                    if x0 >= tx1 {
                        continue;
                    }
                    if x1 <= tx0 {
                        match &mut run {
                            Some((_, end, l)) if *end == a[1] && *l == *li => *end = b[1],
                            _ => {
                                flush(&mut run, &mut out.lines, &mut winding);
                                run = Some((a[1], b[1], *li))
                            }
                        }
                        continue;
                    }
                    out.lines.push([a[0] as f32, a[1] as f32, b[0] as f32, b[1] as f32])
                }
                flush(&mut run, &mut out.lines, &mut winding);
                if soft {
                    for (a, b, f, _) in &near_row[pi][row] {
                        // the box of the edge against the tile
                        let dx = (a[0].min(b[0]) - tx1).max(tx0 - a[0].max(b[0])).max(0.0);
                        let dy = (a[1].min(b[1]) - ty1).max(ty0 - a[1].max(b[1])).max(0.0);
                        if dx.hypot(dy) <= reach {
                            let s = job.soft * 0.5;
                            let f = f.map(|f| [f[0] + s, f[1] + s]);
                            out.near.push([
                                [a[0] as f32, a[1] as f32, b[0] as f32, b[1] as f32],
                                [f[0][0] as f32, f[0][1] as f32, f[1][0] as f32, f[1][1] as f32],
                            ])
                        }
                    }
                }
                let (n, m) = (out.lines.len() - l0, out.near.len() - n0);
                if n == 0 && m == 0 && winding == 0 {
                    continue;
                }
                out.parts.push([l0 as u32, n as u32 | (m as u32) << 16, winding as u32, part.weight.to_bits()]);
                if soft {
                    out.parts.push([n0 as u32, 0, 0, 0])
                }
            }
            out.tiles.push([first as u32, out.parts.len() as u32 - first as u32, 0, 0])
        }
    }
    out
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct RasterU {
    cols: u32,
    tile: u32,
    flags: u32,
    expand: f32,
}
/// Coverage over a region, R16F.
pub(crate) fn draw(c: &mut Ctx, job: &Job, rect: [i32; 4]) -> Result<Tex> {
    let t = tiles(job, rect);
    // tables cannot be empty
    let at_least = |v: Vec<[u32; 4]>| if v.is_empty() { vec![[0; 4]] } else { v };
    let lines = if t.lines.is_empty() { vec![[0f32; 4]] } else { t.lines };
    let near = if t.near.is_empty() { vec![[[0f32; 4]; 2]] } else { t.near };
    let q = c.env.q;
    let bufs = [q.buffer_with(&at_least(t.tiles)), q.buffer_with(&at_least(t.parts)), q.buffer_with(&lines), q.buffer_with(&near)];
    let soft = job.is_soft();
    let u = RasterU {
        cols: t.cols,
        tile: TILE as u32,
        flags: job.even_odd as u32 | (soft as u32) << 1 | (job.invert as u32) << 2 | (job.stroke as u32) << 3,
        expand: job.expand as f32,
    };
    c.pass(&M, "cv_raster").params(&[u]).bufs(&[&bufs[0], &bufs[1], &bufs[2], &bufs[3]]).at(rect[2] as u32, rect[3] as u32, fmt::R16F)
}
