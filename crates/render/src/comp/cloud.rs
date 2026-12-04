//! Particles as they are seen: from the state of a system to squares in the frame, and those drawn.
use super::ir::Area;
use super::particles::{One, V};
use crate::fx::{Ctx, Module, dummy2};
use crate::*;
use pn_gpu::{Blend, PipelineDesc, Prim, Target};

pub(crate) static M: Module = Module::new("comp.particles", &[include_str!("particles.metal")]);
/// Pictures that particles of one system come from.
pub(crate) const PICTURES: usize = 4;

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Square {
    pub at: [f32; 4],
    pub dir: [f32; 4],
    pub color: [f32; 4],
    pub more: [f32; 4],
}
#[derive(Clone, Debug)]
pub(crate) struct Cloud {
    pub list: Vec<Square>,
    /// soft, dot, square, streak, image
    pub style: i32,
    pub add: bool,
    /// The first input is the picture of a particle; behind it those that particles come from.
    pub image: bool,
    pub area: Area,
    pub key: u64,
}
/// How particles of one stream look.
#[derive(Clone, Debug)]
pub(crate) struct Look {
    /// Premultiplied light at the beginning and at the end of a life.
    pub from: [f32; 4],
    pub to: [f32; 4],
    pub size_end: f64,
    pub fade_in: f64,
    pub fade_out: f64,
    /// Which picture its colours are of; 0: none.
    pub picture: usize,
}
/// Where they are seen from, and how they are drawn.
#[derive(Clone, Debug)]
pub(crate) struct View {
    /// Width and height of the frame, px of a 1080-line frame; px of the picture for one of them.
    pub frame: [f64; 2],
    pub px: f64,
    pub deep: bool,
    pub fov: f64,
    pub position: V,
    pub yaw: f64,
    pub tilt: f64,
    pub scale: f64,
    pub opacity: f64,
    pub streak: f64,
    pub orient: bool,
    pub style: i32,
    pub add: bool,
}
impl View {
    /// Where a place is seen (px of a 1080-line frame from the middle), how much larger than it is, and how far away.
    fn seen(&self, p: V) -> Option<([f64; 2], f64, f64)> {
        if !self.deep {
            return Some(([p[0], p[1]], 1.0, 0.0));
        }
        // the plane at 0 is as large as it is
        let d = 540.0 / (self.fov.to_radians() * 0.5).tan();
        let r = [p[0] - self.position[0], p[1] - self.position[1], p[2] + d - self.position[2]];
        let (s, c) = self.yaw.to_radians().sin_cos();
        let r = [r[0] * c - r[2] * s, r[1], r[0] * s + r[2] * c];
        let (s, c) = self.tilt.to_radians().sin_cos();
        let r = [r[0], r[1] * c + r[2] * s, r[2] * c - r[1] * s];
        (r[2] > 1.0).then(|| ([r[0] * d / r[2], r[1] * d / r[2]], d / r[2], r[2]))
    }
    /// `looks`: by stream.
    pub(crate) fn cloud(&self, list: &[One], looks: &[Look], image: bool) -> Cloud {
        let mut far: Vec<(f64, Square, [f64; 2], f64)> = Vec::with_capacity(list.len());
        for p in list {
            let Some(l) = looks.get(p.of as usize) else { continue };
            let Some((at, k, z)) = self.seen(p.pos) else { continue };
            let f = (p.age / p.life).clamp(0.0, 1.0);
            let come = if l.fade_in > 0.0 { (f / l.fade_in).min(1.0) } else { 1.0 };
            let go = if l.fade_out > 0.0 { ((1.0 - f) / l.fade_out).min(1.0) } else { 1.0 };
            let o = (come * go * self.opacity) as f32;
            let size = p.size * (1.0 + (l.size_end - 1.0) * f) * k * self.scale * self.px * 0.5;
            if o <= 0.0 || size <= 0.0 {
                continue;
            }
            let c: [f32; 4] = std::array::from_fn(|i| (l.from[i] + (l.to[i] - l.from[i]) * f as f32) * o);
            let mid = [self.frame[0] * 0.5 * self.px + at[0] * self.px, self.frame[1] * 0.5 * self.px + at[1] * self.px];
            let (mut half, mut turn, mut mid2) = ([size, size], p.turn.to_radians(), mid);
            let way = self.seen([p.pos[0] - p.vel[0] * 1e-3, p.pos[1] - p.vel[1] * 1e-3, p.pos[2] - p.vel[2] * 1e-3]).map(|b| [(at[0] - b.0[0]) * 1e3 * self.px, (at[1] - b.0[1]) * 1e3 * self.px]);
            if let Some(v) = way.filter(|v| (self.orient || self.style == 3) && v[0].hypot(v[1]) > 1e-6) {
                turn += v[1].atan2(v[0]);
                if self.style == 3 {
                    // from where it was to where it is
                    let long = v[0].hypot(v[1]) * self.streak * 0.5;
                    half[0] += long;
                    mid2 = [mid[0] - v[0] * self.streak * 0.5, mid[1] - v[1] * self.streak * 0.5]
                }
            }
            if self.style == 4 {
                half[0] *= self.frame[0] / self.frame[1].max(1.0)
            }
            let reach = half[0].hypot(half[1]) + 2.0;
            let sq = Square { at: [mid2[0] as f32, mid2[1] as f32, half[0] as f32, half[1] as f32], dir: [turn.cos() as f32, turn.sin() as f32, p.uv[0], p.uv[1]], color: c, more: [l.picture as f32, 0.0, 0.0, 0.0] };
            if sq.at.iter().chain(&sq.color).all(|x| x.is_finite()) {
                far.push((z, sq, mid2, reach))
            }
        }
        if self.deep {
            // the farthest first (the order of those that are equally far is that of their birth)
            far.sort_by(|a, b| b.0.total_cmp(&a.0))
        }
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for (_, _, m, r) in &far {
            b = [b[0].min(m[0] - r), b[1].min(m[1] - r), b[2].max(m[0] + r), b[3].max(m[1] + r)]
        }
        let list: Vec<Square> = far.into_iter().map(|x| x.1).collect();
        let area = if list.is_empty() { Area::EMPTY } else { Area(b) };
        let key = hash64(bytemuck::cast_slice(&list), 0x7061_7274 ^ self.style as u64 ^ (self.add as u64) << 8);
        Cloud { list, style: self.style, add: self.add, image, area, key }
    }
}
/// Draws them over a region, premultiplied light.
pub(crate) fn draw(c: &mut Ctx, j: &Cloud, rect: [i32; 4], pictures: &[Tex]) -> Result<Tex> {
    let out = c.env.q.drawn(rect[2] as u32, rect[3] as u32, fmt::RGBA16F);
    let blend = if j.add { Blend::Light } else { Blend::Premul };
    let pso = gpu().render_pipeline(&M.lib()?, &PipelineDesc { vs: "pt_vs", fs: "pt_fs", color: &[fmt::RGBA16F], blend, constants: &[(0, Const::Int(j.style))] })?;
    let (image, from) = pictures.split_at((j.image as usize).min(pictures.len()));
    let n = j.list.len();
    let mut buf = c.env.q.buffer_with(if n > 0 { &j.list } else { std::slice::from_ref(&ZERO) });
    if n > 0 && !from.is_empty() && j.list.iter().any(|s| s.more[0] > 0.0) {
        let to = c.env.q.buffer_with(&j.list);
        let ins: Vec<Tex> = (0..PICTURES).map(|i| from.get(i).cloned().unwrap_or_else(dummy2)).collect();
        let refs: Vec<&Tex> = ins.iter().collect();
        c.pass(&M, "pt_take").ins(&refs).params(&[[n as u32, 0, 0, 0]]).bufs(&[&buf, &to]).dispatch(&[], n, 1)?;
        buf = to
    }
    let u = [[rect[0] as f32, rect[1] as f32, rect[2] as f32, rect[3] as f32]];
    let texture = image.first().cloned().unwrap_or_else(dummy2);
    c.cmd.render("particles", &[Target::clear(&out, [0.0; 4])], |e| {
        e.pipeline(&pso);
        e.vs_slice(0, &pn_gpu::Slice::whole(&buf));
        e.vs(1, &u);
        e.tex(0, &texture);
        e.draw(Prim::Strip, 4, n);
    });
    Ok(out)
}
const ZERO: Square = Square { at: [0.0; 4], dir: [0.0; 4], color: [0.0; 4], more: [0.0; 4] };
