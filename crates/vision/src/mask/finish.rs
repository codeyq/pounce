//! Finishing masks on the GPU: flicker taken out along the motion, edges moved onto the edges of the picture.
use super::Mask;
use crate::frames::Picture;
use pn_base::*;
use pn_gpu::{ComputePso, Fmt, Samp, Tex, TexDesc, autorelease, fmt, gpu};

struct Shaders {
    first: ComputePso,
    half: ComputePso,
    flow: ComputePso,
    median: ComputePso,
    blend: ComputePso,
    boxed: ComputePso,
    moments: ComputePso,
    solve: ComputePso,
    apply: ComputePso,
}
fn shaders() -> Result<&'static Shaders> {
    static S: pn_gpu::Kept<std::result::Result<Shaders, String>> = pn_gpu::Kept::new();
    S.get_or_init(|| {
        (|| -> Result<Shaders> {
            let lib = gpu().compile("vision.mask", include_str!("../shaders/mask.metal"))?;
            let p = |n: &str| gpu().compute_pipeline(&lib, n, &[]);
            Ok(Shaders {
                first: p("luma_first")?,
                half: p("luma_half")?,
                flow: p("flow_level")?,
                median: p("flow_median")?,
                blend: p("blend")?,
                boxed: p("box")?,
                moments: p("gf_moments")?,
                solve: p("gf_solve")?,
                apply: p("gf_apply")?,
            })
        })()
        .map_err(|e| format!("{e:#}"))
    })
    .as_ref()
    .map_err(|e| anyhow!("{e}"))
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct FlowU {
    coarsest: u32,
    reach: i32,
    smooth: f32,
    pad: u32,
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct BlendU {
    count: u32,
    sigma: f32,
    strength: f32,
    pad: f32,
    weight: [[f32; 4]; 4],
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct BoxU {
    step: [i32; 2],
    radius: i32,
    pad: i32,
}
/// One picture prepared for finishing: the picture itself and its luma pyramid for motion.
#[derive(Clone)]
pub struct Plate {
    picture: Tex,
    luma: Vec<Tex>,
    /// Whether the pyramid was made: what is drawn with it is good only then.
    made: pn_gpu::Fence,
}
fn size(t: &Tex) -> (usize, usize) {
    (t.width() as usize, t.height() as usize)
}
impl Plate {
    pub fn new(p: &Picture) -> Result<Plate> {
        let (q, sh) = (&gpu().background, shaders()?);
        let picture = q.texture_from(p.w, p.h, fmt::BGRA8, &p.bgra);
        let mut luma = vec![];
        let (mut w, mut h) = ((p.w / 2).max(8), (p.h / 2).max(8));
        while luma.len() < 4 && w >= 8 && h >= 8 {
            luma.push(q.texture(w, h, fmt::R16F));
            (w, h) = (w / 2, h / 2);
        }
        let mut cmd = q.cmd("mask.plate");
        cmd.compute("luma", |e| {
            e.pipeline(&sh.first);
            e.tex(0, &picture);
            e.tex(1, &luma[0]);
            e.sampler(0, Samp::Linear);
            e.dispatch(size(&luma[0]).0, size(&luma[0]).1);
            e.pipeline(&sh.half);
            for w in luma.windows(2) {
                e.tex(0, &w[0]);
                e.tex(1, &w[1]);
                e.dispatch(size(&w[1]).0, size(&w[1]).1);
            }
        });
        let made = cmd.commit();
        Ok(Plate { picture, luma, made })
    }
    /// Motion from this picture to another one (RGBA16F: x, y in pixels of the half-size picture, residual).
    fn flow(&self, cmd: &mut pn_gpu::Cmd, to: &Plate, sh: &Shaders) -> Tex {
        self.flow_read(cmd, to, sh, false)
    }
    /// `read`: the processor reads it when the command has ended.
    fn flow_read(&self, cmd: &mut pn_gpu::Cmd, to: &Plate, sh: &Shaders, read: bool) -> Tex {
        let q = &gpu().background;
        cmd.after(&self.made);
        cmd.after(&to.made);
        let mut parent: Option<Tex> = None;
        for l in (0..self.luma.len()).rev() {
            let (w, h) = (self.luma[l].width(), self.luma[l].height());
            let (raw, out) = (q.texture(w, h, fmt::RGBA16F), if read && l == 0 { shared(w, h, fmt::RGBA16F) } else { q.texture(w, h, fmt::RGBA16F) });
            let u = FlowU { coarsest: parent.is_none() as u32, reach: 5, smooth: 0.004, pad: 0 };
            cmd.compute("flow", |e| {
                e.pipeline(&sh.flow);
                e.tex(0, &self.luma[l]);
                e.tex(1, &to.luma[l]);
                e.tex(2, parent.as_ref().unwrap_or(&self.luma[l]));
                e.tex(3, &raw);
                e.sampler(0, Samp::Linear);
                e.data(0, &[u]);
                e.dispatch(w as usize, h as usize);
                e.pipeline(&sh.median);
                e.tex(0, &raw);
                e.tex(1, &out);
                e.dispatch(w as usize, h as usize);
            });
            parent = Some(out);
        }
        parent.unwrap()
    }
}
fn shared(w: u32, h: u32, f: Fmt) -> Tex {
    gpu().background.texture_desc(&TexDesc { w, h, fmt: f, shared: true, ..Default::default() })
}
/// The motion from one picture to another at each pixel of its half: width, height, and how far (in those pixels) it went.
pub(super) fn motion(from: &Plate, to: &Plate) -> Result<(usize, usize, Vec<[f32; 2]>)> {
    autorelease(|| {
        let mut cmd = gpu().background.cmd("mask.motion");
        let t = from.flow_read(&mut cmd, to, shaders()?, true);
        cmd.keep((from.clone(), to.clone()));
        cmd.commit().wait()?;
        let v = t.read().as_chunks::<8>().0.iter().map(|c| [0, 2].map(|k| half::f16::from_le_bytes([c[k], c[k + 1]]).to_f32())).collect();
        Ok((size(&t).0, size(&t).1, v))
    })
}
/// Edges of `mask` moved onto the edges of `plate` (color guided filter). `radius` in pixels of the result, which has the size of the mask.
fn guided(cmd: &mut pn_gpu::Cmd, plate: &Plate, mask: &Tex, radius: i32, gently: bool, sh: &Shaders) -> Tex {
    let q = &gpu().background;
    let (w, h) = (mask.width(), mask.height());
    let (gw, gh) = (w as usize, h as usize);
    // variances are differences of nearly equal numbers: half floats would lose them entirely
    let rgba = || q.texture(w, h, fmt::RGBA32F);
    let set: Vec<Tex> = (0..4).map(|_| rgba()).collect();
    cmd.compute("gf.moments", |e| {
        e.pipeline(&sh.moments);
        e.tex(0, &plate.picture);
        e.tex(1, mask);
        for (i, t) in set.iter().enumerate() {
            e.tex(2 + i, t);
        }
        e.sampler(0, Samp::Linear);
        e.dispatch(gw, gh);
    });
    let blur = |cmd: &mut pn_gpu::Cmd, t: &Tex| -> Tex {
        let (a, b) = (rgba(), rgba());
        cmd.compute("gf.box", |e| {
            e.pipeline(&sh.boxed);
            for (src, dst, step) in [(t, &a, [1, 0]), (&a, &b, [0, 1])] {
                e.tex(0, src);
                e.tex(1, dst);
                e.data(0, &[BoxU { step, radius, pad: 0 }]);
                e.dispatch(gw, gh);
            }
        });
        b
    };
    let means: Vec<Tex> = set.iter().map(|t| blur(cmd, t)).collect();
    let coef = rgba();
    cmd.compute("gf.solve", |e| {
        e.pipeline(&sh.solve);
        for (i, t) in means.iter().enumerate() {
            e.tex(i, t);
        }
        e.tex(4, &coef);
        e.data(0, &[1.2e-4f32, 0.0, 0.0, 0.0]);
        e.dispatch(gw, gh);
    });
    let coef = blur(cmd, &coef);
    let out = shared(w, h, fmt::R8);
    cmd.compute("gf.apply", |e| {
        e.pipeline(&sh.apply);
        e.tex(0, &plate.picture);
        e.tex(1, &coef);
        e.tex(2, mask);
        e.tex(3, &out);
        e.sampler(0, Samp::Linear);
        e.data(0, &[0.06f32, 0.94, gently as u8 as f32, 0.0]);
        e.dispatch(gw, gh);
    });
    out
}
/// What becomes of the edges of a mask.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Edges {
    Stay,
    /// They are the picture's where the mask itself is not sure (hair). What tells people and things from what is around them is sure of the rest, and right: what
    /// looks for other edges there finds those of clothes, shadows and the ground.
    Gently,
    /// They go onto the edges of the picture, of a mask that is rough.
    Moved,
}
/// Finishes the mask of one frame. `near`: up to four neighbours (distance in frames, plate, raw mask).
pub fn finish(plate: &Plate, mask: &Mask, near: &[(i64, &Plate, &Mask)], steady: f32, refine: bool) -> Result<Mask> {
    finish_with(plate, mask, near, steady, if refine { Edges::Moved } else { Edges::Stay })
}
pub fn finish_with(plate: &Plate, mask: &Mask, near: &[(i64, &Plate, &Mask)], steady: f32, edges: Edges) -> Result<Mask> {
    finished(plate, mask, 1.0, near, steady, edges)
}
/// `own_counts`: how much `mask` counts beside its neighbours.
fn finished(plate: &Plate, mask: &Mask, own_counts: f32, near: &[(i64, &Plate, &Mask)], steady: f32, edges: Edges) -> Result<Mask> {
    autorelease(|| {
        let q = &gpu().background;
        let upload = |m: &Mask| q.texture_from(m.w, m.h, fmt::R8, &m.v);
        let own = upload(mask);
        let near = &near[..near.len().min(4)];
        let masks: Vec<Tex> = if steady > 0.0 && !near.is_empty() { near.iter().map(|(_, _, m)| upload(m)).collect() } else { vec![] };
        let near: Vec<(i64, &Plate, &Tex)> = near.iter().zip(&masks).map(|((d, p, _), t)| (*d, *p, t)).collect();
        finished_on(plate, &own, (mask.w, mask.h), own_counts, &near, steady, edges, &mut vec![])
    })
}
/// A raw mask on the GPU: `segment` puts every one there once, for all the frames that it is finished with.
pub(super) fn up(m: &Mask) -> Tex {
    gpu().background.texture_from(m.w, m.h, fmt::R8, &m.v)
}
/// `finish_with` (of `own`, the frame's raw mask) of raw masks that are on the GPU (`up`) as large as `size`. None: nobody looked for it in this frame,
/// it is made of its neighbours (one at least, the nearest first) along the motion, of the nearest one's mask counting little. `flows`: see `Flows`.
pub(super) fn finished_up(plate: &Plate, own: Option<&Tex>, size: (u32, u32), near: &[(i64, &Plate, &Tex)], steady: f32, edges: Edges, flows: &mut Flows) -> Result<Mask> {
    match own {
        Some(t) => finished_on(plate, t, size, 1.0, near, steady, edges, flows),
        None => finished_on(plate, near[0].2, size, 0.02, near, 1.0, edges, flows),
    }
}
/// The motion from a picture to its neighbours (how many frames away each is), made for the first of its masks that needs it: it is that of the pictures, the same for
/// every mask of them.
pub(super) type Flows = Vec<(i64, Tex)>;
/// `finished` of what is on the GPU: `own` and the masks of `near` (the first four of them) as large as `size`. `flows`: what is known of the motion of
/// `plate` already (by commands that have ended), and what is made here.
#[allow(clippy::too_many_arguments)]
fn finished_on(plate: &Plate, own: &Tex, size: (u32, u32), own_counts: f32, near: &[(i64, &Plate, &Tex)], steady: f32, edges: Edges, flows: &mut Flows) -> Result<Mask> {
    let (w, h) = size;
    autorelease(|| {
        let (q, sh) = (&gpu().background, shaders()?);
        let mut cmd = q.cmd("mask.finish");
        let near = &near[..near.len().min(4)];
        let mut t = own.clone();
        if steady > 0.0 && !near.is_empty() {
            let mut flow = |d: i64, p: &Plate| match flows.iter().find(|f| f.0 == d) {
                Some(f) => f.1.clone(),
                None => {
                    let t = plate.flow(&mut cmd, p, sh);
                    flows.push((d, t.clone()));
                    t
                }
            };
            let flows: Vec<Tex> = near.iter().map(|(d, p, _)| flow(*d, p)).collect();
            let mut u = BlendU {
                count: near.len() as u32,
                sigma: 0.045,
                strength: steady.clamp(0.0, 1.0) * 1.6,
                pad: 0.0,
                weight: [[0.0, 0.0, 0.0, own_counts]; 4],
            };
            for (i, (d, _, _)) in near.iter().enumerate() {
                u.weight[i][0] = (-0.25 * (*d as f32).powi(2)).exp();
            }
            let out = q.texture(w, h, fmt::R16F);
            cmd.compute("blend", |e| {
                e.pipeline(&sh.blend);
                e.tex(0, &plate.picture);
                e.tex(1, own);
                for i in 0..4 {
                    let k = i.min(near.len() - 1);
                    e.tex(2 + i, &near[k].1.picture);
                    e.tex(6 + i, near[k].2);
                    e.tex(10 + i, &flows[k]);
                }
                e.tex(14, &out);
                e.sampler(0, Samp::Linear);
                e.data(0, &[u]);
                e.dispatch(w as usize, h as usize);
            });
            t = out;
        }
        if edges == Edges::Gently {
            t = guided(&mut cmd, plate, &t, (w.max(h) as i32 / 200).clamp(3, 16), true, sh)
        } else if edges == Edges::Moved {
            // the window must be wide enough to see the true edge from a wrong one; the second pass starts from the corrected mask
            let r = (w.max(h) as i32 / 48).clamp(4, 40);
            for _ in 0..2 {
                t = guided(&mut cmd, plate, &t, r, false, sh);
            }
        } else {
            let out = shared(w, h, fmt::R8);
            cmd.compute("store", |e| {
                e.pipeline(&sh.half);
                e.tex(0, &t);
                e.tex(1, &out);
                e.sampler(0, Samp::Linear);
                e.dispatch(w as usize, h as usize);
            });
            t = out;
        }
        cmd.keep(plate.clone());
        cmd.commit().wait()?;
        Ok(Mask { w, h, v: t.read() })
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::disc;
    use super::*;
    use crate::fit::Rng;
    #[test]
    fn edges_follow_the_picture() {
        // a red disc on green; the mask is a rough, wobbly version of it
        let (w, h, c, r) = (640u32, 360u32, [330.0f32, 190.0f32], 100.0f32);
        let truth = disc(w, h, c, r, 1.5);
        let mut rgb = vec![];
        let mut noise = Rng::new(3);
        for v in &truth.v {
            let k = *v as f32 / 255.0;
            let n = noise.normal() as f32 * 2.0;
            rgb.extend([(60.0 + 120.0 * k + n) as u8, (120.0 - 70.0 * k + n) as u8, (70.0 - 10.0 * k + n) as u8]);
        }
        let p = Picture::from_rgb(w, h, &rgb);
        let rough = Mask {
            v: (0..w * h)
                .map(|i| {
                    let (x, y) = ((i % w) as f32 + 0.5 - c[0], (i / w) as f32 + 0.5 - c[1]);
                    let wob = 3.5 * (y.atan2(x) * 9.0).sin();
                    ((((r + wob) - x.hypot(y)) / 7.0 + 0.5).clamp(0.0, 1.0) * 255.0) as u8
                })
                .collect(),
            w,
            h,
        };
        let err = |m: &Mask| m.v.iter().zip(&truth.v).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() as f32 / 255.0;
        let plate = Plate::new(&p).unwrap();
        let fine = finish(&plate, &rough, &[], 0.0, true).unwrap();
        let (before, after) = (err(&rough), err(&fine));
        assert!(after < before * 0.1, "{before} -> {after}");
        assert!(fine.iou(&truth) > 0.99, "{}", fine.iou(&truth));
        // without refinement the mask passes through unchanged
        let same = finish(&plate, &rough, &[], 0.0, false).unwrap();
        assert!(same.v.iter().zip(&rough.v).all(|(a, b)| a.abs_diff(*b) <= 1));
    }
    #[test]
    fn flicker_is_removed_along_the_motion() {
        let (w, h) = (480u32, 270u32);
        // a textured disc moving 7 px per frame over a textured background
        let tex = crate::synth::Texture::new(41);
        let bg = crate::synth::Texture::new(42);
        let place = |t: i64| [120.0 + 7.0 * t as f32, 130.0 + 2.0 * t as f32];
        let picture = |t: i64| {
            let c = place(t);
            let m = disc(w, h, c, 60.0, 1.5);
            let rgb: Vec<u8> = (0..w * h)
                .flat_map(|i| {
                    let (x, y) = ((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
                    let k = m.v[i as usize] as f32 / 255.0;
                    let (a, b) = (tex.at(x - c[0] as f64, y - c[1] as f64), bg.at(x, y));
                    [(0.2 + 0.8 * a) * k + b * (1.0 - k) * 0.5, a * 0.6 * k + b * (1.0 - k), a * 0.5 * k + b * (1.0 - k) * 0.7]
                        .map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8)
                })
                .collect();
            Picture::from_rgb(w, h, &rgb)
        };
        // the detector's radius flickers
        let raw = |t: i64| disc(w, h, place(t), 60.0 + [0.0, 5.0, -4.0, 3.0, -5.0, 4.0, 0.0, -3.0, 5.0, -2.0][t as usize % 10], 3.0);
        let plates: Vec<Plate> = (0..10).map(|t| Plate::new(&picture(t)).unwrap()).collect();
        let raws: Vec<Mask> = (0..10).map(raw).collect();
        // area of the object, frame by frame
        let spread = |v: &[f32]| {
            let m = v.iter().sum::<f32>() / v.len() as f32;
            (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt() / m
        };
        let (mut done, mut gently) = (vec![], vec![]);
        for t in 2..8i64 {
            let near: Vec<(i64, &Plate, &Mask)> =
                [-2, -1, 1, 2].iter().map(|d| (*d, &plates[(t + d) as usize], &raws[(t + d) as usize])).collect();
            done.push(finish(&plates[t as usize], &raws[t as usize], &near, 1.0, true).unwrap());
            gently.push(finish_with(&plates[t as usize], &raws[t as usize], &near, 1.0, Edges::Gently).unwrap());
        }
        let before = spread(&raws[2..8].iter().map(|m| m.area()).collect::<Vec<_>>());
        let after = spread(&done.iter().map(|m| m.area()).collect::<Vec<_>>());
        assert!(after < before * 0.15, "{before} -> {after}");
        let after = spread(&gently.iter().map(|m| m.area()).collect::<Vec<_>>());
        assert!(after < before * 0.35, "gently: {before} -> {after}");
        // and it did not smear along the motion
        for (k, m) in done.iter().enumerate() {
            let truth = disc(w, h, place(k as i64 + 2), 60.0, 1.5);
            assert!(m.iou(&truth) > 0.96, "frame {k}: {}", m.iou(&truth));
        }
    }
    /// Masks that are on the GPU once for all frames that they are finished with are finished to the same bytes as masks that are put there for each:
    /// of every way of the edges, with neighbours and without, and a frame on which nobody looked for the subject; also with the motion to the neighbours that
    /// was made for another mask of the frame, whichever of them it has and in whatever order.
    #[test]
    fn masks_on_the_gpu_are_finished_as_masks_that_are_put_there() {
        let (w, h) = (320u32, 180u32);
        let mut r = Rng::new(5);
        let picture = |t: i64, r: &mut Rng| {
            let m = disc(w, h, [90.0 + 6.0 * t as f32, 80.0], 40.0, 1.5);
            let rgb: Vec<u8> = m.v.iter().flat_map(|k| { let n = r.normal() as f32 * 9.0; [70.0 + 0.5 * *k as f32 + n, 140.0 - 0.3 * *k as f32 + n, 90.0 + n].map(|v| v.clamp(0.0, 255.0) as u8) }).collect();
            Picture::from_rgb(w, h, &rgb)
        };
        let plates: Vec<Plate> = (0..5).map(|t| Plate::new(&picture(t, &mut r)).unwrap()).collect();
        let raws: Vec<Mask> = (0..5).map(|t| disc(w, h, [90.0 + 6.0 * t as f32, 80.0], 40.0 + [0.0, 4.0, -3.0, 2.0, -4.0][t as usize], 3.0)).collect();
        let ups: Vec<Tex> = raws.iter().map(up).collect();
        let mut flows = Flows::new();
        for edges in [Edges::Stay, Edges::Gently, Edges::Moved] {
            for (steady, d) in [(0.0, vec![]), (1.0, vec![-2i64, -1, 1, 2]), (0.7, vec![1, -1])] {
                let near: Vec<(i64, &Plate, &Mask)> = d.iter().map(|d| (*d, &plates[(2 + d) as usize], &raws[(2 + d) as usize])).collect();
                let on: Vec<(i64, &Plate, &Tex)> = d.iter().map(|d| (*d, &plates[(2 + d) as usize], &ups[(2 + d) as usize])).collect();
                let a = finish_with(&plates[2], &raws[2], &near, steady, edges).unwrap();
                assert_eq!(a, finished_up(&plates[2], Some(&ups[2]), (w, h), &on, steady, edges, &mut flows).unwrap(), "{edges:?} {steady} {d:?}");
                if near.len() >= 2 {
                    let mut near = near.clone();
                    near.sort_by_key(|x| x.0.abs());
                    let mut on = on.clone();
                    on.sort_by_key(|x| x.0.abs());
                    let a = finished(&plates[2], near[0].2, 0.02, &near, 1.0, edges).unwrap();
                    assert_eq!(a, finished_up(&plates[2], None, (w, h), &on, steady, edges, &mut flows).unwrap(), "missed, {edges:?} {d:?}");
                }
            }
        }
        assert_eq!(flows.len(), 4, "the motion to each neighbour is made once");
    }
    /// A mask that is right stays so, however many edges there are beside its own, and what it is not sure of is the picture's.
    #[test]
    fn what_is_sure_stays() {
        let (w, h, c) = (640u32, 360u32, [330.0f32, 190.0f32]);
        let truth = disc(w, h, c, 90.0, 2.0);
        // light and dark patches that have nothing to do with it, and a disc of nearly the same ones
        let mut r = Rng::new(9);
        let patch: Vec<f32> = (0..64 * 36 * 2).map(|_| r.normal() as f32 * 45.0).collect();
        let rgb: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let k = truth.v[i as usize] as f32 / 255.0;
                let at = |o: usize| patch[(i / w / 10) as usize * 64 + (i % w / 10) as usize + o];
                let v = 120.0 + at(0) * (1.0 - k) + at(64 * 36) * k;
                [v + 12.0 * k, v, v - 12.0 * k].map(|v| v.clamp(0.0, 255.0) as u8)
            })
            .collect();
        let plate = Plate::new(&Picture::from_rgb(w, h, &rgb)).unwrap();
        let of = |e: Edges| finish_with(&plate, &truth, &[], 0.0, e).unwrap().iou(&truth);
        let (gently, moved) = (of(Edges::Gently), of(Edges::Moved));
        assert!(gently > 0.985 && gently > moved, "{gently} {moved}");
        // hardly a trace of something is none, and nearly all of it is all of it
        let faint = Mask { w, h, v: truth.v.iter().map(|v| (*v as u32 * 243 / 255 + 6) as u8).collect() };
        let m = finish_with(&plate, &faint, &[], 0.0, Edges::Gently).unwrap();
        assert!(m.at([0.1, 0.1]) == 0.0 && m.at([c[0] / w as f32, c[1] / h as f32]) == 1.0);
    }
}
