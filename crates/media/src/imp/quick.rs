//! Rows of pictures converted by the vector unit, four or eight pixels at a time: the same values as one pixel at a time, step by step (no multiply and add in
//! one, the same tables, the same rounding). Each function returns how many pixels it did; the rest of a row is left to the plain loop.
#![cfg(target_arch = "aarch64")]
use std::arch::aarch64::*;

/// Half floats of linear Rec.2020 (RGBA, little-endian) in place to 16-bit codes of another space: a matrix, then a table of the curve, as `raw::Encoder` has it.
/// `t`: the table around black (`low` entries, even steps from -`even` to `even`), the table above (from the float bits `first` on, an entry every
/// 2^`shift` of them, `octaves` octaves), and two of 1.0 for what lies beyond.
pub struct Curve<'a> {
    pub m: &'a [f32; 9],
    pub t: &'a [f32],
    pub low: usize,
    pub even: f32,
    pub steps: usize,
    pub first: u32,
    pub octaves: u32,
}
const SHIFT: i32 = 12;
/// Four half floats to floats, by the processor's own instruction (FCVTL).
#[inline(always)]
fn floats(h: uint16x4_t) -> float32x4_t {
    let f: float32x4_t;
    // SAFETY: one instruction of the vector unit on registers, without memory.
    unsafe { std::arch::asm!("fcvtl {0:v}.4s, {1:v}.4h", out(vreg) f, in(vreg) h, options(pure, nomem, nostack)) };
    f
}
/// Codes of 16 bits of four values: the table where they fall, and the step between its entries.
#[inline(always)]
fn code(c: &Curve, v: float32x4_t) -> uint16x4_t {
    // SAFETY: arithmetic of the vector unit, which every arm64 processor has; each index into the table lies below its length less one, as `log_codes` checked
    // of the table and as the bounds of each case show (around black at most `steps`, above at most `low` + 2^11 `octaves` - 1, beyond the one before the last).
    unsafe {
        let zero = vdupq_n_f32(0.0);
        // around black: even steps
        let even = vdupq_n_f32(c.even);
        let low = vcltq_f32(v, even);
        let a = vmaxq_f32(vmulq_f32(vaddq_f32(v, even), vdupq_n_f32(c.steps as f32 / (2.0 * c.even))), zero);
        let (li, lk) = (vcvtq_u32_f32(a), vsubq_f32(a, vrndq_f32(a)));
        // above: the exponent and the first bits of the fraction; what is beyond, and what is no number, is as bright as it gets
        let b = vsubq_u32(vreinterpretq_u32_f32(v), vdupq_n_u32(c.first));
        let within = vcltq_u32(b, vdupq_n_u32(c.octaves << 23));
        let hi = vaddq_u32(vshrq_n_u32::<SHIFT>(b), vdupq_n_u32(c.low as u32));
        let hk = vmulq_f32(vcvtq_f32_u32(vandq_u32(b, vdupq_n_u32((1 << SHIFT) - 1))), vdupq_n_f32(1.0 / (1 << SHIFT) as f32));
        let i = vbslq_u32(low, li, vbslq_u32(within, hi, vdupq_n_u32((c.t.len() - 2) as u32)));
        let k = vbslq_f32(low, lk, vbslq_f32(within, hk, zero));
        let t = c.t.as_ptr();
        let at = |i: u32| (*t.add(i as usize), *t.add(i as usize + 1));
        let (a0, b0) = at(vgetq_lane_u32::<0>(i));
        let (a1, b1) = at(vgetq_lane_u32::<1>(i));
        let (a2, b2) = at(vgetq_lane_u32::<2>(i));
        let (a3, b3) = at(vgetq_lane_u32::<3>(i));
        let (lo, up) = ([a0, a1, a2, a3], [b0, b1, b2, b3]);
        let (lo, up) = (vld1q_f32(lo.as_ptr()), vld1q_f32(up.as_ptr()));
        let v = vaddq_f32(lo, vmulq_f32(vsubq_f32(up, lo), k));
        let v = vminq_f32(vmaxq_f32(v, zero), vdupq_n_f32(1.0));
        vmovn_u32(vcvtq_u32_f32(vaddq_f32(vmulq_f32(v, vdupq_n_f32(65535.0)), vdupq_n_f32(0.5))))
    }
}
pub fn log_codes(c: &Curve, r: &mut [u8]) -> usize {
    let n = r.len() / 32 * 4;
    assert!(c.low == c.steps + 2 && c.t.len() == c.low + ((c.octaves as usize) << (23 - SHIFT)) + 4 && c.octaves < 256 && c.even > 0.0);
    let m = c.m;
    // SAFETY: as above; 32 bytes from 32 q on, of the 32 n / 4 that the row has.
    unsafe {
        for q in 0..n / 4 {
            let at = r.as_mut_ptr().add(q * 32);
            let p = vld4_u16(at as *const u16);
            let (x, y, z) = (floats(p.0), floats(p.1), floats(p.2));
            let mix = |a: f32, b: f32, d: f32| vaddq_f32(vaddq_f32(vmulq_n_f32(x, a), vmulq_n_f32(y, b)), vmulq_n_f32(z, d));
            let out = uint16x4x4_t(code(c, mix(m[0], m[1], m[2])), code(c, mix(m[3], m[4], m[5])), code(c, mix(m[6], m[7], m[8])), vdup_n_u16(u16::MAX));
            vst4_u16(at as *mut u16, out);
        }
    }
    n
}
/// The noise of `pn_color::dither` of a row, for the components of pixels from x = 0 on: `n[c][x % 64]`, the values that `dither::Row` has.
fn noise(y: usize) -> [[f32; 64]; 3] {
    std::array::from_fn(|c| std::array::from_fn(|x| pn_color::dither::noise(x + c * 23, y + c * 41)))
}
/// Floats (RGBA, 0..1) to 8-bit codes with the noise of `pn_color::dither`, as `Rows::put` does them: three components weighed by the fourth, or four.
pub fn bytes8(px: &[[f32; 4]], out: &mut [u8], alpha: bool, y: usize) -> usize {
    let n = px.len() / 8 * 8;
    let nz = noise(y);
    // SAFETY: as above; 8 pixels of `px` from `x` on, 24 or 32 bytes of `out` from 3x or 4x on (asserted).
    unsafe {
        assert!(out.len() >= n * if alpha { 4 } else { 3 });
        let (zero, one, max, half) = (vdupq_n_f32(0.0), vdupq_n_f32(1.0), vdupq_n_f32(255.0), vdupq_n_f32(0.5));
        let q = |v: float32x4_t, c: usize, x: usize| -> uint32x4_t {
            let v = vmulq_f32(vminq_f32(vmaxq_f32(v, zero), one), max);
            let v = vrndaq_f32(vaddq_f32(v, vld1q_f32(nz[c].as_ptr().add(x % 64))));
            vcvtq_u32_f32(vminq_f32(vmaxq_f32(v, zero), max))
        };
        let eight = |a: uint32x4_t, b: uint32x4_t| vmovn_u16(vcombine_u16(vmovn_u32(a), vmovn_u32(b)));
        let mut x = 0;
        while x < n {
            let (p, r) = (vld4q_f32(px.as_ptr().add(x) as *const f32), vld4q_f32(px.as_ptr().add(x + 4) as *const f32));
            if alpha {
                let a = |v: float32x4_t| vcvtq_u32_f32(vaddq_f32(vmulq_f32(vminq_f32(vmaxq_f32(v, zero), one), max), half));
                let o = uint8x8x4_t(eight(q(p.0, 0, x), q(r.0, 0, x + 4)), eight(q(p.1, 1, x), q(r.1, 1, x + 4)), eight(q(p.2, 2, x), q(r.2, 2, x + 4)), eight(a(p.3), a(r.3)));
                vst4_u8(out.as_mut_ptr().add(x * 4), o);
            } else {
                let (w, v) = (p.3, r.3);
                let o = uint8x8x3_t(
                    eight(q(vmulq_f32(p.0, w), 0, x), q(vmulq_f32(r.0, v), 0, x + 4)),
                    eight(q(vmulq_f32(p.1, w), 1, x), q(vmulq_f32(r.1, v), 1, x + 4)),
                    eight(q(vmulq_f32(p.2, w), 2, x), q(vmulq_f32(r.2, v), 2, x + 4)),
                );
                vst3_u8(out.as_mut_ptr().add(x * 3), o);
            }
            x += 8
        }
    }
    n
}
/// Floats (RGBA, 0..1) to 16-bit codes, little-endian, as `Rows::put` does them: three components weighed by the fourth, or four.
pub fn bytes16(px: &[[f32; 4]], out: &mut [u8], alpha: bool) -> usize {
    let n = px.len() / 4 * 4;
    // SAFETY: as above; 4 pixels of `px` from `x` on, 24 or 32 bytes of `out` from 6x or 8x on (asserted).
    unsafe {
        assert!(out.len() >= n * if alpha { 8 } else { 6 });
        let (zero, one, max, half) = (vdupq_n_f32(0.0), vdupq_n_f32(1.0), vdupq_n_f32(65535.0), vdupq_n_f32(0.5));
        let q = |v: float32x4_t| vmovn_u32(vcvtq_u32_f32(vaddq_f32(vmulq_f32(vminq_f32(vmaxq_f32(v, zero), one), max), half)));
        let mut x = 0;
        while x < n {
            let p = vld4q_f32(px.as_ptr().add(x) as *const f32);
            if alpha {
                vst4_u16(out.as_mut_ptr().add(x * 8) as *mut u16, uint16x4x4_t(q(p.0), q(p.1), q(p.2), q(p.3)));
            } else {
                vst3_u16(out.as_mut_ptr().add(x * 6) as *mut u16, uint16x4x3_t(q(vmulq_f32(p.0, p.3)), q(vmulq_f32(p.1, p.3)), q(vmulq_f32(p.2, p.3))));
            }
            x += 4
        }
    }
    n
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    /// Instructions that the calling thread has carried out (the counters of the processor, which do not move when another process takes the core).
    fn instructions() -> u64 {
        #[repr(C)]
        #[derive(Clone, Copy, Default)]
        struct Level {
            instructions: u64,
            cycles: u64,
            user: u64,
            system: u64,
            energy: u64,
        }
        unsafe extern "C" {
            fn thread_selfcounts(kind: u32, buf: *mut std::ffi::c_void, size: usize) -> std::ffi::c_int;
        }
        let mut l = [Level::default(); 2];
        // SAFETY: two records of the layout of `thsc_time_energy_cpi` (kind 6), as the kernel fills them; it checks the size.
        let r = unsafe { thread_selfcounts(6, l.as_mut_ptr().cast(), size_of_val(&l)) };
        if r == 0 { l.iter().map(|x| x.instructions).sum() } else { 0 }
    }
    /// The fewest instructions of some runs of `f`.
    pub(crate) fn cost(mut f: impl FnMut()) -> u64 {
        (0..5).map(|_| { let t = instructions(); f(); instructions() - t }).min().unwrap_or(0)
    }
    /// Values that are hard: none, endless, below nothing, beyond white, the smallest, those that lie on the edges of the tables, and many of an even spread.
    pub(crate) fn hard() -> Vec<f32> {
        let mut v = vec![f32::NAN, -f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -0.0, 1.0, -1.0, 1e-8, -1e-8, 65504.0, -65504.0, 2048.0, 1024.0, 0.015625, -0.015625, 0.0156249, 6.1e-5, 5.96e-8];
        let mut x = 0x9e3779b97f4a7c15u64;
        for i in 0..20_000 {
            x = x.wrapping_mul(0x5851f42d4c957f2d).wrapping_add(0x14057b7ef767814f);
            let u = (x >> 40) as f32 / (1u64 << 24) as f32;
            v.push(match i % 4 {
                0 => u * 1.4 - 0.2,
                1 => (u * 40.0 - 20.0).exp2(),
                2 => (u - 0.5) * 0.04,
                _ => half::f16::from_bits((x >> 7) as u16).to_f32(),
            });
        }
        v
    }
    fn pixels(n: usize) -> Vec<[f32; 4]> {
        let v = hard();
        (0..n).map(|i| [v[(i * 4) % v.len()], v[(i * 4 + 1) % v.len()], v[(i * 4 + 2) % v.len()], if i % 3 == 0 { v[(i * 4 + 3) % v.len()] } else { 1.0 }]).collect()
    }
    /// Eight and sixteen bits: the same bytes as one at a time, also of rows whose length is no multiple of eight; and in a fraction of the instructions.
    #[test]
    fn bytes_are_those_of_one_at_a_time() {
        for (bits, alpha) in [(8, false), (8, true), (16, false), (16, true)] {
            for (w, y) in [(1usize, 0usize), (7, 5), (8, 63), (13, 64), (4099, 1000)] {
                let px = pixels(w);
                let n = if alpha { 4 } else { 3 };
                let (mut a, mut b) = (vec![0u8; w * n * bits / 8], vec![0u8; w * n * bits / 8]);
                super::super::image::put_plain(&px, &mut a, n, bits, alpha, y, 0);
                let done = if bits == 8 { bytes8(&px, &mut b, alpha, y) } else { bytes16(&px, &mut b, alpha) };
                super::super::image::put_plain(&px[done..], &mut b[done * n * bits / 8..], n, bits, alpha, y, done);
                assert!(a == b, "{bits} bits, alpha {alpha}, {w} pixels: {} bytes differ", a.iter().zip(&b).filter(|(p, q)| p != q).count());
            }
            let px = pixels(4096);
            let n = if alpha { 4 } else { 3 };
            let mut out = vec![0u8; 4096 * n * bits / 8];
            let plain = cost(|| super::super::image::put_plain(&px, &mut out, n, bits, alpha, 9, 0));
            let quick = cost(|| { let _ = if bits == 8 { bytes8(&px, &mut out, alpha, 9) } else { bytes16(&px, &mut out, alpha) }; });
            println!("{bits} bits, alpha {alpha}, 4096 pixels: {quick} instructions, one at a time {plain}");
            assert!(plain == 0 || quick * 3 < plain, "{bits} bits, alpha {alpha}: {quick} instructions, one at a time {plain}");
        }
    }
}
