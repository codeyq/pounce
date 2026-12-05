//! Pictures of a movie into codestreams of JPEG 2000 and HTJ2K, several at once. What comes before the block coder (the renderer's Y'CbCr into
//! codes, level shift, component transform, wavelets, quantization) is done by the GPU, which leaves sign and magnitude of every coefficient where the
//! processor's block coder reads them: nothing is copied. Where the GPU cannot, pn-j2k does it: the kernels do the operations of
//! `pn_j2k`'s `fwd.rs` one for one (single precision, every multiplication and addition of a step in one), so that the coefficients, and with them the
//! codestreams, are the same.
use crate::*;
use pn_gpu::{Buf, ComputePso, Fence, Fmt, gpu};
use pn_j2k::header::Comp;
use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;

/// What the pictures are that come from the renderer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Form {
    /// 16-bit Y'CbCr 4:4:4 of full range (`sv44`) by a matrix with these factors of red and blue: R'G'B' or X'Y'Z' of 12 bits is coded.
    Rgb12(f64, f64),
    /// Y'CbCr 4:2:2 of so many bits, coded as it is: 8 (`422v`), 10 (`x422`), 12 or 16 (`sv22`).
    Ycc422(u8),
}
impl Form {
    pub fn format(&self) -> u32 {
        pn_gpu::fourcc(match self {
            Form::Rgb12(..) => b"sv44",
            Form::Ycc422(8) => b"422v",
            Form::Ycc422(..=10) => b"x422",
            Form::Ycc422(_) => b"sv22",
        })
    }
    /// Bits of a component, and how the colours are sampled.
    fn coded(&self) -> (u8, u8) {
        match self {
            Form::Rgb12(..) => (12, 1),
            Form::Ycc422(bits) => (*bits, 2),
        }
    }
    fn ycc(&self) -> bool {
        matches!(self, Form::Ycc422(_))
    }
    /// From Y', Cb − 32768 and Cr − 32768: what red and blue take of Cr and Cb, green of both, and codes of 12 bits in one of 16.
    fn factors(&self) -> [f32; 5] {
        let Form::Rgb12(kr, kb) = *self else { return [0.0; 5] };
        let kg = 1.0 - kr - kb;
        [2.0 * (1.0 - kr), 2.0 * (1.0 - kb), -2.0 * kb * (1.0 - kb) / kg, -2.0 * kr * (1.0 - kr) / kg, 4095.0 / 65535.0].map(|v| v as f32)
    }
}
/// The pictures of a movie on their way into codestreams: several at once, never more than `at_once`, whatever the length of the movie.
pub struct Pictures {
    inner: Arc<Inner>,
    now: VecDeque<(i64, JoinHandle<Result<Vec<u8>>>)>,
}
struct Inner {
    size: (u32, u32),
    form: Form,
    reversible: bool,
    enc: pn_j2k::Encoder,
    plan: Option<Vec<pn_j2k::Plan>>,
}
impl Pictures {
    pub fn new(width: u32, height: u32, form: Form, s: &pn_j2k::Settings) -> Result<Pictures> {
        Ok(Pictures { inner: Arc::new(Inner::new(width, height, form, s)?), now: VecDeque::new() })
    }
    /// One picture alone leaves processors idle where it cannot be divided (rates, headers), and while one is in the GPU others are coded. Each holds its
    /// pixel buffer and its coefficients: 104 MB of 4K, 26 of 2K.
    pub fn at_once(&self) -> usize {
        if self.inner.size.0 as usize * self.inner.size.1 as usize > 4_000_000 { 4 } else { 8 }
    }
    /// Picture `n` begins to be coded; gives back those that had to be waited for.
    pub fn put(&mut self, n: i64, pb: PixelBuffer) -> Result<Vec<(i64, Vec<u8>)>> {
        let me = self.inner.clone();
        ensure!((pb.width(), pb.height()) == me.size && pb.format() == me.form.format(), "a picture of another size or form");
        ensure!(!self.now.iter().any(|x| x.0 == n), "frame {n} came twice");
        let ready = self.until(self.at_once() - 1)?;
        // (the GPU has it before this comes back: in the order in which pictures come)
        let front = me.front(&pb)?;
        self.now.push_back((n, std::thread::Builder::new().name("j2k".into()).spawn(move || me.code(&pb, front))?));
        Ok(ready)
    }
    /// The oldest pictures, until no more than `most` are being coded.
    pub fn until(&mut self, most: usize) -> Result<Vec<(i64, Vec<u8>)>> {
        let mut ready = vec![];
        while self.now.len() > most {
            let Some((n, h)) = self.now.pop_front() else { break };
            let coded = h.join().map_err(|_| anyhow!("frame {n}: the coder stopped"))?.with_context(|| format!("frame {n}"))?;
            ready.push((n, coded));
        }
        Ok(ready)
    }
}
/// What is being coded ends before anything else goes.
impl Drop for Pictures {
    fn drop(&mut self) {
        for (_, h) in self.now.drain(..) {
            let _ = h.join();
        }
    }
}
impl Inner {
    fn new(width: u32, height: u32, form: Form, s: &pn_j2k::Settings) -> Result<Inner> {
        let (bits, dx) = form.coded();
        let comps = [1, dx, dx].map(|dx| Comp { bits, signed: false, dx, dy: 1 });
        let enc = pn_j2k::Encoder::new(width, height, &comps, s).map_err(|e| anyhow!("{e}"))?;
        let plan = enc.plan().filter(|_| s.mct != form.ycc());
        Ok(Inner { size: (width, height), form, reversible: s.reversible, enc, plan })
    }
    /// The coefficients of a picture, being made by the GPU. None: it is not there, or the picture is none for it.
    fn front(&self, pb: &PixelBuffer) -> Result<Option<(Buf, Fence)>> {
        match &self.plan {
            Some(p) if pn_gpu::available() => coefficients(pb, self.form, self.reversible, p).map(Some),
            _ => Ok(None),
        }
    }
    fn code(&self, pb: &PixelBuffer, front: Option<(Buf, Fence)>) -> Result<Vec<u8>> {
        if let (Some((buf, done)), Some(plan)) = (front, &self.plan) {
            if done.wait().is_ok() {
                let sizes: Vec<usize> = plan.iter().map(|p| p.resolutions.last().map_or(0, |r| r.0 as usize * r.1 as usize)).collect();
                return buf.view(0, sizes.iter().sum(), |all: &[u32]| {
                    let mut rest = all;
                    let planes: Vec<&[u32]> = sizes
                        .iter()
                        .map(|n| {
                            let (a, b) = rest.split_at(*n);
                            rest = b;
                            a
                        })
                        .collect();
                    self.enc.code(&planes).map_err(|e| anyhow!("{e}"))
                });
            }
            pn_base::logw!("media", "the GPU could not transform a picture: the processor does");
        }
        let planes = samples(pb, self.form)?;
        let (bits, dx) = self.form.coded();
        let planes = planes.iter().zip([1, dx, dx]).map(|(d, dx)| pn_j2k::Plane { data: d, dx, dy: 1, bits, signed: false }).collect();
        self.enc.encode(&pn_j2k::Picture { width: self.size.0, height: self.size.1, planes }).map_err(|e| anyhow!("{e}"))
    }
}

/// The components of a picture as codes: R'G'B' or X'Y'Z' of 12 bits, the inverse of the renderer's matrix (its colour differences lie around 32768),
/// or Y', Cb and Cr as they are.
pub fn samples(pb: &PixelBuffer, form: Form) -> Result<[Vec<i32>; 3]> {
    let (w, h) = (pb.width() as usize, pb.height() as usize);
    let cw = if form.ycc() { w.div_ceil(2) } else { w };
    let (bytes, down) = if form == Form::Ycc422(8) { (1, 0) } else { (2, 16 - form.coded().0 as u32) };
    let mut v = [Vec::with_capacity(w * h), Vec::with_capacity(cw * h), Vec::with_capacity(cw * h)];
    let [red, blue, green_blue, green_red, code] = form.factors();
    pb.map_read(0, |y, ys| {
        pb.map_read(1, |c, cs| {
            for k in 0..h {
                let (line, colour) = (&y[k * ys..][..w * bytes], &c[k * cs..][..cw * 2 * bytes]);
                if bytes == 1 {
                    v[0].extend(line.iter().map(|x| *x as i32));
                    v[1].extend(colour.iter().step_by(2).map(|x| *x as i32));
                    v[2].extend(colour.iter().skip(1).step_by(2).map(|x| *x as i32));
                    continue;
                }
                let (line, colour) = (line.as_chunks::<2>().0, colour.as_chunks::<4>().0);
                if form.ycc() {
                    v[0].extend(line.iter().map(|x| (u16::from_le_bytes(*x) >> down) as i32));
                    v[1].extend(colour.iter().map(|x| (u16::from_le_bytes([x[0], x[1]]) >> down) as i32));
                    v[2].extend(colour.iter().map(|x| (u16::from_le_bytes([x[2], x[3]]) >> down) as i32));
                    continue;
                }
                let at = |c: f32| (c.mul_add(code, 0.5)).floor().clamp(0.0, 4095.0) as i32;
                for (l, x) in line.iter().zip(colour) {
                    let l = u16::from_le_bytes(*l) as f32;
                    let (cb, cr) = (u16::from_le_bytes([x[0], x[1]]) as f32 - 32768.0, u16::from_le_bytes([x[2], x[3]]) as f32 - 32768.0);
                    v[0].push(at(red.mul_add(cr, l)));
                    v[1].push(at(green_red.mul_add(cr, green_blue.mul_add(cb, l))));
                    v[2].push(at(blue.mul_add(cb, l)));
                }
            }
        })
    })??;
    Ok(v)
}

const MSL: &str = r#"
#include <metal_stdlib>
using namespace metal;
#pragma METAL fp math_mode(safe)
#pragma METAL fp contract(off)

// every operation is that of pn-j2k's fwd.rs: the bits of the result are the same
constant float ALPHA = -1.5861343;
constant float BETA = -0.05298012;
constant float GAMMA = 0.8829111;
constant float DELTA = 0.44350687;
constant uint SIGN = 0x80000000;

struct Take {
    uint w, h;          // the picture
    uint cw;            // columns of the colour planes
    uint ycc;           // Y'CbCr as it is: its bits
    uint reversible;
    float red, blue, green_blue, green_red, code;
};
static int of12(float v, float code) { return int(clamp(floor(fma(v, code, 0.5f)), 0.0f, 4095.0f)); }
static uint from(int v, bool rev) { return rev ? as_type<uint>(v) : as_type<uint>(float(v)); }

kernel void take(texture2d<float, access::read> y [[texture(0)]], texture2d<float, access::read> c [[texture(1)]],
                 device uint* out [[buffer(0)]], constant Take& u [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    uint n = u.w * u.h, i = g.y * u.w + g.x;
    float l = rint(y.read(g).x * 65535.0f);
    bool rev = u.reversible != 0;
    if (u.ycc != 0) {
        // they are the upper ones of 16 (a code of 8 bits comes as 257 of it), shifted to lie around 0
        int down = 16 - int(u.ycc), mid = 1 << (u.ycc - 1);
        out[i] = from((int(l) >> down) - mid, rev);
        if (g.x < u.cw) {
            float2 d = rint(c.read(g).xy * 65535.0f);
            uint j = g.y * u.cw + g.x;
            out[n + j] = from((int(d.x) >> down) - mid, rev);
            out[n + u.cw * u.h + j] = from((int(d.y) >> down) - mid, rev);
        }
        return;
    }
    float2 d = rint(c.read(g).xy * 65535.0f) - 32768.0f;
    int r = of12(fma(u.red, d.y, l), u.code) - 2048;
    int gr = of12(fma(u.green_red, d.y, fma(u.green_blue, d.x, l)), u.code) - 2048;
    int b = of12(fma(u.blue, d.x, l), u.code) - 2048;
    if (rev) {
        // RCT (T.800 G.2)
        out[i] = as_type<uint>((r + 2 * gr + b) >> 2);
        out[n + i] = as_type<uint>(b - gr);
        out[2 * n + i] = as_type<uint>(r - gr);
    } else {
        // ICT (T.800 G.3)
        float x = float(r), yy = float(gr), z = float(b);
        out[i] = as_type<uint>(fma(0.114f, z, fma(0.587f, yy, 0.299f * x)));
        out[n + i] = as_type<uint>(fma(0.5f, z, fma(-0.33126f, yy, -0.16875f * x)));
        out[2 * n + i] = as_type<uint>(fma(-0.08131f, z, fma(-0.41869f, yy, 0.5f * x)));
    }
}

struct Level {
    uint stride;        // between rows
    uint w, h;          // of the level
    uint nlx, nly;      // low columns and rows
    uint base;          // where the component begins
    uint scratch;       // where its scratch begins
    float3 mul;         // HL, LH, HH (LL in all three)
    uint3 most;
};
// the sample that stands for one outside of a signal of n (F.3.7)
static uint mirror(int i, int n) {
    int p = 2 * (n - 1);
    i = abs(i);
    if (n < 8) i %= p;
    return uint(i >= n ? p - i : i);
}
// a low sample and the high one behind it, from the nine samples around the low one (9/7), or from five (5/3)
static float2 lift(thread const float* x) {
    float a0 = fma(ALPHA, x[0] + x[2], x[1]), a1 = fma(ALPHA, x[2] + x[4], x[3]);
    float a2 = fma(ALPHA, x[4] + x[6], x[5]), a3 = fma(ALPHA, x[6] + x[8], x[7]);
    float b0 = fma(BETA, a0 + a1, x[2]), b1 = fma(BETA, a1 + a2, x[4]), b2 = fma(BETA, a2 + a3, x[6]);
    float c0 = fma(GAMMA, b0 + b1, a1), c1 = fma(GAMMA, b1 + b2, a2);
    return float2(fma(DELTA, c0 + c1, b1), c1);
}
static int2 lift(thread const int* x) {
    int d0 = x[1] - ((x[0] + x[2]) >> 1), d1 = x[3] - ((x[2] + x[4]) >> 1);
    return int2(x[2] + ((d0 + d1 + 2) >> 2), d1);
}
static uint quantized(float v, float mul, uint most) { return min(uint(fabs(v) * mul), most) | (v < 0.0f ? SIGN : 0); }
static uint quantized(int v, float, uint most) { return min(uint(abs(v)) << 4, most) | (v < 0 ? SIGN : 0); }

// columns: pairs of rows of the level into low rows and, below them, high rows
template <typename T, int R> void down(device const uint* a, device uint* b, constant Level& u, uint2 g) {
    uint k = g.y;
    device const uint* s = a + u.base;
    device uint* d = b + u.scratch;
    if (u.h == 1) { d[g.x] = s[g.x]; return; }
    T x[2 * R + 1];
    for (int i = -R; i <= R; i++) x[i + R] = as_type<T>(s[mirror(2 * int(k) + i, int(u.h)) * u.stride + g.x]);
    auto p = lift(x);
    d[k * u.stride + g.x] = as_type<uint>(p.x);
    if (2 * k + 1 < u.h) d[(u.nly + k) * u.stride + g.x] = as_type<uint>(p.y);
}
// rows: pairs of columns into low and high ones; what is not low in both directions is quantized
template <typename T, int R> void across(device const uint* a, device uint* b, constant Level& u, uint2 g) {
    uint k = g.x, row = g.y * u.stride;
    device const uint* s = a + u.scratch + row;
    device uint* d = b + u.base + row;
    bool low = g.y < u.nly;
    T lo, hi = 0;
    if (u.w == 1) {
        lo = as_type<T>(s[0]);
    } else {
        T x[2 * R + 1];
        for (int i = -R; i <= R; i++) x[i + R] = as_type<T>(s[mirror(2 * int(k) + i, int(u.w))]);
        auto p = lift(x);
        lo = p.x;
        hi = p.y;
    }
    d[k] = low ? as_type<uint>(lo) : quantized(lo, u.mul.y, u.most.y);
    if (2 * k + 1 < u.w) d[u.nlx + k] = low ? quantized(hi, u.mul.x, u.most.x) : quantized(hi, u.mul.z, u.most.z);
}
template <typename T> void lowest(device uint* b, constant Level& u, uint2 g) {
    device uint* d = b + u.base + g.y * u.stride + g.x;
    *d = quantized(as_type<T>(*d), u.mul.x, u.most.x);
}
kernel void down_float(device const uint* a [[buffer(0)]], device uint* b [[buffer(1)]], constant Level& u [[buffer(2)]], uint2 g [[thread_position_in_grid]]) { down<float, 4>(a, b, u, g); }
kernel void down_int(device const uint* a [[buffer(0)]], device uint* b [[buffer(1)]], constant Level& u [[buffer(2)]], uint2 g [[thread_position_in_grid]]) { down<int, 2>(a, b, u, g); }
kernel void across_float(device const uint* a [[buffer(0)]], device uint* b [[buffer(1)]], constant Level& u [[buffer(2)]], uint2 g [[thread_position_in_grid]]) { across<float, 4>(a, b, u, g); }
kernel void across_int(device const uint* a [[buffer(0)]], device uint* b [[buffer(1)]], constant Level& u [[buffer(2)]], uint2 g [[thread_position_in_grid]]) { across<int, 2>(a, b, u, g); }
kernel void lowest_float(device uint* b [[buffer(0)]], constant Level& u [[buffer(1)]], uint2 g [[thread_position_in_grid]]) { lowest<float>(b, u, g); }
kernel void lowest_int(device uint* b [[buffer(0)]], constant Level& u [[buffer(1)]], uint2 g [[thread_position_in_grid]]) { lowest<int>(b, u, g); }
"#;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Take {
    w: u32,
    h: u32,
    cw: u32,
    ycc: u32,
    reversible: u32,
    factors: [f32; 5],
}
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Level {
    stride: u32,
    w: u32,
    h: u32,
    nlx: u32,
    nly: u32,
    base: u32,
    scratch: u32,
    _to16: u32,
    mul: [f32; 4],
    most: [u32; 4],
}
struct Kernels {
    take: ComputePso,
    /// Columns, rows, the lowest band: of floats (9/7), of integers (5/3).
    level: [[ComputePso; 3]; 2],
}
fn kernels() -> Result<&'static Kernels> {
    static P: OnceLock<Kernels> = OnceLock::new();
    if let Some(p) = P.get() {
        return Ok(p);
    }
    let lib = gpu().compile("media.j2k.encode", MSL)?;
    let k = |n: &str| gpu().compute_pipeline(&lib, n, &[]);
    let p = Kernels {
        take: k("take")?,
        level: [[k("down_float")?, k("across_float")?, k("lowest_float")?], [k("down_int")?, k("across_int")?, k("lowest_int")?]],
    };
    Ok(P.get_or_init(|| p))
}
/// Hands a picture to the GPU; its components' coefficients will lie one after the other in the buffer, when the fence is through.
fn coefficients(pb: &PixelBuffer, form: Form, reversible: bool, plan: &[pn_j2k::Plan]) -> Result<(Buf, Fence)> {
    let k = kernels()?;
    let [down, across, lowest] = &k.level[reversible as usize];
    let q = &gpu().background;
    let sizes: Vec<(u32, u32)> = plan.iter().map(|p| p.resolutions.last().copied().unwrap_or_default()).collect();
    let total: usize = sizes.iter().map(|s| s.0 as usize * s.1 as usize).sum();
    let (w, h) = sizes[0];
    let out = q.buffer(total * 4);
    // (a component at a time goes through it)
    let scratch = q.buffer(w as usize * h as usize * 4);
    let mut cmd = q.cmd("media.j2k.encode");
    cmd.keep(pb.clone());
    let eight = form == Form::Ycc422(8);
    let (y, c) = (pb.texture(0, if eight { Fmt::R8Unorm } else { Fmt::R16Unorm })?, pb.texture(1, if eight { Fmt::RG8Unorm } else { Fmt::RG16Unorm })?);
    cmd.compute("j2k.take", |e| {
        e.pipeline(&k.take);
        e.tex(0, &y);
        e.tex(1, &c);
        e.buf(0, &out);
        e.data(
            1,
            &[Take { w, h, cw: sizes[1].0, ycc: if form.ycc() { form.coded().0 as u32 } else { 0 }, reversible: reversible as u32, factors: form.factors() }],
        );
        e.dispatch(w as usize, h as usize)
    });
    let mut base = 0;
    for (p, (cw, ch)) in plan.iter().zip(&sizes) {
        for r in (1..p.resolutions.len()).rev() {
            let (w, h) = p.resolutions[r];
            let [a, b, c] = p.scales[r];
            let u = Level {
                stride: *cw,
                w,
                h,
                nlx: w.div_ceil(2),
                nly: h.div_ceil(2),
                base,
                mul: [a.0, b.0, c.0, 0.0],
                most: [a.1, b.1, c.1, 0],
                ..Level::default()
            };
            cmd.compute("j2k.down", |e| {
                e.pipeline(down);
                e.buf(0, &out);
                e.buf(1, &scratch);
                e.data(2, &[u]);
                e.dispatch(w as usize, u.nly as usize)
            });
            cmd.compute("j2k.across", |e| {
                e.pipeline(across);
                e.buf(0, &scratch);
                e.buf(1, &out);
                e.data(2, &[u]);
                e.dispatch(u.nlx as usize, h as usize)
            });
        }
        let (w, h) = p.resolutions[0];
        let s = p.scales[0][0];
        cmd.compute("j2k.lowest", |e| {
            e.pipeline(lowest);
            e.buf(0, &out);
            e.data(1, &[Level { stride: *cw, w, h, base, mul: [s.0; 4], most: [s.1; 4], ..Level::default() }]);
            e.dispatch(w as usize, h as usize)
        });
        base += cw * ch;
    }
    Ok((out, cmd.commit()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn picture(w: u32, h: u32, form: Form, seed: u64) -> PixelBuffer {
        let mut s = seed;
        let mut rnd = move || {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (s >> 48) as u16
        };
        let mut pb = PixelBuffer::new(w, h, form.format()).unwrap();
        let cw = if form.ycc() { w.div_ceil(2) } else { w } as usize;
        let eight = form == Form::Ycc422(8);
        pb.map_write_all(|planes| {
            let [y, c] = planes else { panic!("two planes") };
            for k in 0..h as usize {
                for x in 0..w as usize {
                    // gradients, a part of noise, a part of full swings
                    let v = if k % 64 < 8 { rnd() } else { ((x * 37 + k * 11) % 60000) as u16 + (rnd() >> 10) };
                    match eight {
                        true => y.0[k * y.1 + x] = (v >> 8) as u8,
                        false => y.0[k * y.1 + 2 * x..][..2].copy_from_slice(&v.to_le_bytes()),
                    }
                }
                for x in 0..2 * cw {
                    let v = if k % 64 < 8 { rnd() } else { 32768u16.wrapping_add(((x * 13 + k * 7) % 9000) as u16) };
                    match eight {
                        true => c.0[k * c.1 + x] = (v >> 8) as u8,
                        false => c.0[k * c.1 + 2 * x..][..2].copy_from_slice(&v.to_le_bytes()),
                    }
                }
            }
        })
        .unwrap();
        pb.freeze()
    }
    /// The GPU's coefficients make the codestream that the processor's make, byte for byte: 9/7 and 5/3, R'G'B' and Y'CbCr, even and odd sizes, Part 1
    /// and HT.
    #[test]
    fn the_gpu_gives_the_same_codestream() {
        if !pn_gpu::available() {
            println!("SKIPPED the_gpu_gives_the_same_codestream: no GPU");
            return;
        }
        let rgb = Form::Rgb12(0.2126, 0.0722);
        for (i, (w, h, form, reversible, ht, budget)) in [
            (256u32, 144u32, rgb, false, false, None),
            (333, 217, rgb, false, false, Some(30_000)),
            (333, 217, rgb, true, false, None),
            (130, 67, rgb, false, true, Some(6_000)),
            (640, 361, Form::Ycc422(10), true, false, None),
            (640, 361, Form::Ycc422(10), true, true, None),
            (510, 300, Form::Ycc422(10), false, false, Some(40_000)),
            (333, 217, Form::Ycc422(8), true, false, None),
            (333, 217, Form::Ycc422(12), true, false, None),
            (333, 217, Form::Ycc422(16), true, false, None),
            (334, 216, Form::Ycc422(16), true, true, None),
            (510, 300, Form::Ycc422(8), false, false, Some(20_000)),
            (510, 300, Form::Ycc422(16), false, false, Some(60_000)),
            (1998, 1080, rgb, false, false, Some(1_302_083)),
        ]
        .into_iter()
        .enumerate()
        {
            let s = pn_j2k::Settings {
                reversible,
                ht,
                budget,
                mct: !form.ycc(),
                levels: 5,
                block: (5, 5),
                step: 2.0,
                ..Default::default()
            };
            let c = Inner::new(w, h, form, &s).unwrap();
            let pb = picture(w, h, form, i as u64 + 1);
            let front = c.front(&pb).unwrap();
            assert!(front.is_some(), "{w} × {h} {form:?}: the GPU was not asked");
            let gpu = c.code(&pb, front).unwrap();
            let cpu = c.code(&pb, None).unwrap();
            assert!(gpu == cpu, "{w} × {h} {form:?} reversible {reversible} ht {ht}: {} and {} bytes", gpu.len(), cpu.len());
            if reversible {
                let d = pn_j2k::decode(&gpu, &pn_j2k::Options::default()).unwrap();
                let want = samples(&pb, form).unwrap();
                for (a, b) in d.components.iter().zip(&want) {
                    assert!(a.data == *b, "{w} × {h} {form:?}: not what went in");
                }
            }
        }
    }
    /// However many pictures there are, so many are held at a time; each comes back once, in their order; one that the GPU fails for is coded all the same.
    #[test]
    fn pictures_on_their_way_are_bounded() {
        let s = pn_j2k::Settings { reversible: false, budget: Some(9_000), block: (5, 5), step: 2.0, ..Default::default() };
        let form = Form::Rgb12(0.2126, 0.0722);
        let mut p = Pictures::new(160, 90, form, &s).unwrap();
        let pics: Vec<PixelBuffer> = (0..5).map(|i| picture(160, 90, form, i + 1)).collect();
        let want: Vec<Vec<u8>> = pics.iter().map(|pb| p.inner.code(pb, None).unwrap()).collect();
        let (mut got, mut most) = (vec![], 0);
        for n in 0..60i64 {
            if n == 20 {
                pn_base::fault::arm("gpu.media.j2k.encode", 2);
            }
            got.extend(p.put(n, pics[n as usize % 5].clone()).unwrap());
            most = most.max(p.now.len());
        }
        assert_eq!(most, p.at_once(), "pictures held at a time");
        got.extend(p.until(0).unwrap());
        assert_eq!(got.iter().map(|g| g.0).collect::<Vec<_>>(), (0..60).collect::<Vec<_>>());
        for (n, g) in &got {
            assert!(*g == want[*n as usize % 5], "picture {n}: other bytes");
        }
    }
    /// What a picture costs on the GPU: `cargo test --release -p pn-media --lib speed_of_the_gpu -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn speed_of_the_gpu() {
        for (w, h, four) in [(1998u32, 1080u32, false), (3996, 2160, true)] {
            let p = if four { pn_j2k::profile::Profile::Cinema4k } else { pn_j2k::profile::Profile::Cinema2k };
            let c = Inner::new(w, h, Form::Rgb12(0.2126, 0.0722), &p.settings(w, h, 24.0, None).unwrap()).unwrap();
            let pb = picture(w, h, c.form, 3);
            let t = std::time::Instant::now();
            let runs: Vec<(Buf, Fence)> = (0..4).map(|_| c.front(&pb).unwrap().unwrap()).collect();
            let encoded = t.elapsed().as_secs_f64() * 250.0;
            let ms: Vec<f64> = runs.iter().map(|r| r.1.wait().unwrap().gpu_ms).collect();
            println!("{w} × {h}: {ms:.1?} ms on the GPU, {encoded:.1} ms to hand it over, {:.1} ms until four are done", t.elapsed().as_secs_f64() * 1e3);
        }
    }
}
