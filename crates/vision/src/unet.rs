//! Small networks of Pounce's own, run where the picture is: on the GPU, as a part of the commands that draw it. They see a picture by four pixels at a time, in two
//! coarser scales and back. Their numbers are learned here (`tools/noise`) of pictures that are free for everybody.
use half::f16;
use pn_base::*;
use pn_gpu::{Buf, Cmd, ComputePso, Const, Queue, gpu};

/// What is there before and after each step: four places of a picture are `input` and become `output` channels.
pub(crate) const fn steps(input: usize, output: usize) -> [(usize, usize); 12] {
    [(input, 32), (32, 32), (32, 64), (64, 64), (64, 96), (96, 96), (96, 64), (64, 64), (64, 32), (32, 32), (32, 32), (32, output)]
}
pub struct Net {
    steps: [(usize, usize); 12],
    conv: Vec<ComputePso>,
    less: ComputePso,
    more: ComputePso,
    k: Vec<(Buf, Buf)>,
}
/// Room for what is on its way through a network, for places of one size: one tile uses it after the other.
pub(crate) struct Room {
    w: usize,
    h: usize,
    /// Of every scale: two to go back and forth between, and what is wanted again on the way back.
    b: Vec<[Buf; 3]>,
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct U {
    w: u32,
    h: u32,
}
impl Net {
    /// `numbers`: half floats, as they were learned (of every step [out][in][3][3], then what is added to each channel).
    pub(crate) fn new(numbers: &[u8], input: usize, output: usize) -> Result<Net> {
        let steps = steps(input, output);
        ensure!(numbers.len() == bytes(input, output), "the network is not whole: {} bytes instead of {}", numbers.len(), bytes(input, output));
        let lib = gpu().compile("vision.unet", include_str!("unet.metal"))?;
        let v: Vec<f16> = numbers.as_chunks::<2>().0.iter().map(|b| f16::from_le_bytes(*b)).collect();
        ensure!(v.iter().all(|x| x.is_finite()), "the network has numbers that are none");
        let (mut at, mut k, mut conv) = (0, vec![], vec![]);
        for (n, (i, o)) in steps.into_iter().enumerate() {
            let (w, off) = (&v[at..at + i * o * 9], &v[at + i * o * 9..at + i * o * 9 + o]);
            at += i * o * 9 + o;
            // columns of [out / 4][3 x 3][in / 4]
            let mut m = vec![f16::ZERO; i * o * 9];
            for a in 0..o {
                for b in 0..i {
                    for t in 0..9 {
                        m[((a / 4 * 9 + t) * (i / 4) + b / 4) * 16 + b % 4 * 4 + a % 4] = w[(a * i + b) * 9 + t]
                    }
                }
            }
            k.push((gpu().main.buffer_with(&m), gpu().main.buffer_with(off)));
            conv.push(gpu().compute_pipeline(&lib, "un_conv", &[(0, Const::Uint(i as u32 / 4)), (1, Const::Bool(n < 11))])?)
        }
        Ok(Net { steps, conv, less: gpu().compute_pipeline(&lib, "un_less", &[])?, more: gpu().compute_pipeline(&lib, "un_more", &[])?, k })
    }
    /// Room for a tile of `w` x `h` places (each divisible by 4).
    pub(crate) fn room(&self, q: &Queue, w: usize, h: usize) -> Room {
        let b = [(32, 1), (64, 2), (96, 4)].map(|(c, k): (usize, usize)| [0; 3].map(|_| q.buffer((w / k) * (h / k) * c * 2)));
        Room { w, h, b: b.into() }
    }
    /// From `a` (the channels of every place, in layers of four) to `out`. The kernels run one after the other.
    pub(crate) fn run(&self, cmd: &mut Cmd, r: &Room, a: &Buf, out: &Buf) {
        let size = |s: usize| U { w: (r.w >> s) as u32, h: (r.h >> s) as u32 };
        let conv = |cmd: &mut Cmd, n: usize, s: usize, from: &Buf, to: &Buf| {
            let o = self.steps[n].1 / 4;
            let u = size(s);
            cmd.compute("unet.conv", |e| {
                e.pipeline(&self.conv[n]);
                e.buf(0, from);
                e.buf(1, to);
                e.buf(2, &self.k[n].0);
                e.data(3, &[u]);
                e.buf(4, &self.k[n].1);
                e.dispatch(u.w as usize, u.h as usize * o);
            });
            // (a command is not longer than a tile takes: everybody else has a turn in between)
            cmd.did((self.steps[n].0 * self.steps[n].1 * 9) as f64 * u.w as f64 * u.h as f64, 4e10)
        };
        let other = |cmd: &mut Cmd, p: &ComputePso, s: usize, c: usize, (from, to, with): (&Buf, &Buf, Option<&Buf>), small: bool| {
            let u = size(s);
            let k = if small { 2 } else { 1 };
            cmd.compute("unet.size", |e| {
                e.pipeline(p);
                e.buf(0, from);
                e.buf(1, to);
                if let Some(w) = with {
                    e.buf(2, w)
                }
                e.data(3, &[u]);
                e.dispatch(u.w as usize / k, u.h as usize / k * (c / 4));
            })
        };
        let [f, m, l] = [&r.b[0], &r.b[1], &r.b[2]];
        conv(cmd, 0, 0, a, &f[0]);
        conv(cmd, 1, 0, &f[0], &f[2]);
        other(cmd, &self.less, 0, 32, (&f[2], &m[0], None), true);
        conv(cmd, 2, 1, &m[0], &m[1]);
        conv(cmd, 3, 1, &m[1], &m[2]);
        other(cmd, &self.less, 1, 64, (&m[2], &l[0], None), true);
        conv(cmd, 4, 2, &l[0], &l[1]);
        conv(cmd, 5, 2, &l[1], &l[0]);
        conv(cmd, 6, 2, &l[0], &l[1]);
        other(cmd, &self.more, 1, 64, (&l[1], &m[0], Some(&m[2])), false);
        conv(cmd, 7, 1, &m[0], &m[1]);
        conv(cmd, 8, 1, &m[1], &m[0]);
        other(cmd, &self.more, 0, 32, (&m[0], &f[0], Some(&f[2])), false);
        conv(cmd, 9, 0, &f[0], &f[1]);
        conv(cmd, 10, 0, &f[1], &f[0]);
        conv(cmd, 11, 0, &f[0], out);
    }
}
/// How many bytes the numbers of a network are.
pub(crate) fn bytes(input: usize, output: usize) -> usize {
    2 * steps(input, output).iter().map(|s| s.0 * s.1 * 9 + s.1).sum::<usize>()
}
/// Tiles of a picture that is `n` long: where each begins and how long it is, every one divisible by 8 (the coarsest place of a network is eight pixels).
pub(crate) fn tiles(n: usize, most: usize) -> Vec<(usize, usize)> {
    let whole = n.div_ceil(8);
    let k = n.div_ceil(most).max(1);
    let step = whole.div_ceil(k);
    (0..k).map(|i| (i * step * 8, (whole - (i * step).min(whole)).min(step) * 8)).filter(|t| t.1 > 0).collect()
}
#[cfg(test)]
mod tests {
    #[test]
    fn tiles_lie_beside_each_other_and_cover_everything() {
        for n in [16usize, 17, 100, 960, 1024, 1025, 1080, 2160, 3840, 4320, 7680, 8192] {
            let t = super::tiles(n, 1024);
            assert!(t.iter().all(|t| t.0 % 8 == 0 && t.1 % 8 == 0 && t.1 <= 1032), "{n}: {t:?}");
            assert!(t.windows(2).all(|w| w[0].0 + w[0].1 == w[1].0) && t[0].0 == 0 && t.last().is_some_and(|l| l.0 + l.1 >= n && l.0 < n), "{n}: {t:?}")
        }
    }
}
