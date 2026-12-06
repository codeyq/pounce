//! Small networks of steps of 3 x 3 on the GPU, whose numbers are Pounce's own (`tools/noise`, `tools/enlarge`). Four channels are one layer; layers lie behind each other.
use half::f16;
use pn_base::*;
use pn_gpu::{Buf, ComputeEnc, ComputePso, gpu};

pub(crate) struct Net {
    conv: ComputePso,
    less: ComputePso,
    more: ComputePso,
    sum: ComputePso,
    steps: &'static [(usize, usize)],
    k: Vec<(Buf, Buf)>,
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct U {
    w: u32,
    h: u32,
    i: u32,
    o: u32,
    bend: u32,
}
impl Net {
    /// `steps`: channels before and after each; `numbers`: as they were learned, [out][in][3][3] and what is added, as half floats.
    pub fn of(at: &'static pn_gpu::Kept<Result<Net, String>>, steps: &'static [(usize, usize)], numbers: &[u8]) -> Result<&'static Net> {
        at.get_or_init(|| Net::new(steps, numbers).map_err(|e| format!("{e:#}"))).as_ref().map_err(|e| anyhow!("{e}"))
    }
    fn new(steps: &'static [(usize, usize)], numbers: &[u8]) -> Result<Net> {
        let lib = gpu().compile("vision.net", include_str!("net.metal"))?;
        let p = |n: &str| gpu().compute_pipeline(&lib, n, &[]);
        let v: Vec<f16> = numbers.as_chunks::<2>().0.iter().map(|b| f16::from_le_bytes(*b)).collect();
        ensure!(v.len() == steps.iter().map(|s| s.0 * s.1 * 9 + s.1).sum::<usize>(), "the network is not whole");
        let mut at = 0;
        let mut k = vec![];
        for (i, o) in steps.iter().copied() {
            // as the kernel has them: columns of [out / 4][3 x 3][in / 4]
            let w = &v[at..at + i * o * 9];
            at += i * o * 9;
            let off = &v[at..at + o];
            at += o;
            let mut m = vec![f16::ZERO; i * o * 9];
            for a in 0..o {
                for b in 0..i {
                    for t in 0..9 {
                        m[((a / 4 * 9 + t) * (i / 4) + b / 4) * 16 + b % 4 * 4 + a % 4] = w[(a * i + b) * 9 + t]
                    }
                }
            }
            k.push((gpu().main.buffer_with(&m), gpu().main.buffer_with(off)))
        }
        Ok(Net { conv: p("conv")?, less: p("less")?, more: p("more")?, sum: p("sum")?, steps, k })
    }
    /// Step `s` of a picture of `w` x `h`.
    pub fn conv(&self, e: &mut ComputeEnc, s: usize, (w, h): (usize, usize), a: &Buf, b: &Buf, bend: bool) {
        let (i, o) = self.steps[s];
        e.pipeline(&self.conv);
        e.buf(0, a);
        e.buf(1, b);
        e.buf(2, &self.k[s].0);
        e.buf(4, &self.k[s].1);
        e.data(3, &[U { w: w as u32, h: h as u32, i: (i / 4) as u32, o: (o / 4) as u32, bend: bend as u32 }]);
        e.dispatch(w, h * (o / 4))
    }
    /// Half as wide and high.
    pub fn less(&self, e: &mut ComputeEnc, c: usize, (w, h): (usize, usize), a: &Buf, b: &Buf) {
        e.pipeline(&self.less);
        e.buf(0, a);
        e.buf(1, b);
        e.data(3, &[U { w: w as u32, h: h as u32, i: 0, o: 0, bend: 0 }]);
        e.dispatch(w / 2, h / 2 * (c / 4))
    }
    /// Twice as wide and high (`w` x `h` then), and what was there before it became small.
    pub fn more(&self, e: &mut ComputeEnc, c: usize, (w, h): (usize, usize), a: &Buf, was: &Buf, b: &Buf) {
        e.pipeline(&self.more);
        e.buf(0, a);
        e.buf(1, b);
        e.buf(2, was);
        e.data(3, &[U { w: w as u32, h: h as u32, i: 0, o: 0, bend: 0 }]);
        e.dispatch(w, h * (c / 4))
    }
    /// `a` and `was` together, in `a`.
    pub fn sum(&self, e: &mut ComputeEnc, c: usize, (w, h): (usize, usize), a: &Buf, was: &Buf) {
        e.pipeline(&self.sum);
        e.buf(0, a);
        e.buf(2, was);
        e.data(3, &[U { w: w as u32, h: h as u32, i: 0, o: 0, bend: 0 }]);
        e.dispatch(w, h * (c / 4))
    }
}
/// Beyond the border of a picture lies what is before it.
pub(crate) fn mirror(v: i64, n: usize) -> usize {
    let n = n as i64;
    let v = if v < 0 { -v - 1 } else { v };
    (if v >= n { 2 * n - 1 - v } else { v }).clamp(0, n - 1) as usize
}
