//! The wavelets of irreversible JPEG 2000 (9/7, T.800 F.3) and what follows them (ICT, level shift, RGB or XYZ into the pixel buffer) on the
//! GPU, from the coefficients that pn-j2k gives before its own synthesis: the processor does tier 1, the GPU what is most of the rest
//!  Speed). Lifting is done on the halves of every row and column in place, a step a dispatch; then the halves go into the
//! order of the signal.
use super::j2c::Kind;
use crate::*;
use pn_gpu::{Buf, ComputePso, Fmt, gpu};
use std::sync::OnceLock;

const MSL: &str = r#"
#include <metal_stdlib>
using namespace metal;
struct Lift {
    uint stride;    // floats from a row to the next
    uint lines;     // rows (across) or columns (down) to do
    uint n_own;     // samples of the half that changes
    uint n_other;   // samples of the half it is changed from
    uint own_at;    // where the half that changes begins
    uint other_at;
    int d;          // own[k] lies between other[k + d] and other[k + d + 1]
    float c;        // the constant of the step; 0: own *= scale
    float scale;
    uint down;      // columns
    uint op;        // of integers (5/3): 0 halved (a sample alone), 1 the low ones updated, 2 the high ones predicted
};
kernel void lift_int(device int* b [[buffer(0)]], constant Lift& u [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    uint k, line;
    if (u.down == 0) { k = g.x; line = g.y; } else { line = g.x; k = g.y; }
    if (k >= u.n_own || line >= u.lines) return;
    int a = clamp(int(k) + u.d, 0, max(int(u.n_other) - 1, 0));
    int z = clamp(int(k) + u.d + 1, 0, max(int(u.n_other) - 1, 0));
    uint own, x, y;
    if (u.down == 0) {
        own = line * u.stride + u.own_at + k;
        x = line * u.stride + u.other_at + a;
        y = line * u.stride + u.other_at + z;
    } else {
        own = (u.own_at + k) * u.stride + line;
        x = (u.other_at + a) * u.stride + line;
        y = (u.other_at + z) * u.stride + line;
    }
    if (u.op == 0) {
        b[own] = b[own] / 2;
    } else if (u.op == 1) {
        b[own] = b[own] - ((b[x] + b[y] + 2) >> 2);
    } else {
        b[own] = b[own] + ((b[x] + b[y]) >> 1);
    }
}
kernel void order_int(device const int* s [[buffer(0)]], device int* d [[buffer(1)]], constant uint* m [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    // (m: src_stride, dst_stride, w, h, nl, odd, down, plain, as Move has them)
    if (g.x >= m[2] || g.y >= m[3]) return;
    uint sx = g.x, sy = g.y;
    if (m[7] == 0) {
        uint i = m[6] == 0 ? g.x : g.y;
        bool low = ((i & 1) == 0) != (m[5] != 0);
        uint j = low ? i / 2 : m[4] + i / 2;
        if (m[6] == 0) { sx = j; } else { sy = j; }
    }
    d[g.y * m[1] + g.x] = s[sy * m[0] + sx];
}
kernel void lift(device float* b [[buffer(0)]], constant Lift& u [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    uint k, line;
    if (u.down == 0) { k = g.x; line = g.y; } else { line = g.x; k = g.y; }
    if (k >= u.n_own || line >= u.lines) return;
    int a = clamp(int(k) + u.d, 0, int(u.n_other) - 1);
    int z = clamp(int(k) + u.d + 1, 0, int(u.n_other) - 1);
    uint own, x, y;
    if (u.down == 0) {
        own = line * u.stride + u.own_at + k;
        x = line * u.stride + u.other_at + a;
        y = line * u.stride + u.other_at + z;
    } else {
        own = (u.own_at + k) * u.stride + line;
        x = (u.other_at + a) * u.stride + line;
        y = (u.other_at + z) * u.stride + line;
    }
    if (u.c == 0.0) {
        b[own] = b[own] * u.scale;
    } else if (u.n_other > 0) {
        b[own] = b[own] + u.c * (b[x] + b[y]);
    }
}
struct Move {
    uint src_stride;
    uint dst_stride;
    uint w;
    uint h;
    uint nl;        // low samples of the direction
    uint odd;       // the first sample is high
    uint down;      // rows are put in order (else columns)
    uint plain;     // copied as they are
};
kernel void order(device const float* s [[buffer(0)]], device float* d [[buffer(1)]], constant Move& u [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    if (g.x >= u.w || g.y >= u.h) return;
    uint sx = g.x, sy = g.y;
    if (u.plain == 0) {
        uint i = u.down == 0 ? g.x : g.y;
        bool low = ((i & 1) == 0) != (u.odd != 0);
        uint j = low ? i / 2 : u.nl + i / 2;
        if (u.down == 0) { sx = j; } else { sy = j; }
    }
    d[g.y * u.dst_stride + g.x] = s[sy * u.src_stride + sx];
}
struct Out {
    uint stride;
    uint w;
    uint h;
    uint comps;
    uint mct;
    float shift;    // the level shift (unsigned)
    float lo;       // the range of the samples
    float hi;
    float show;     // added to show a signed sample about the middle
    float top;      // the largest code
};
// the same of integers, with RCT in place of ICT
kernel void finish_int(device const int* p0 [[buffer(0)]], device const int* p1 [[buffer(1)]], device const int* p2 [[buffer(2)]],
                       device const int* p3 [[buffer(3)]], constant Out& u [[buffer(4)]], texture2d<float, access::write> out [[texture(0)]],
                       uint2 g [[thread_position_in_grid]]) {
    if (g.x >= u.w || g.y >= u.h) return;
    uint i = g.y * u.stride + g.x;
    int a = p0[i];
    int b = u.comps >= 3 ? p1[i] : a;
    int c = u.comps >= 3 ? p2[i] : a;
    int3 v = int3(a, b, c);
    if (u.mct != 0) {
        int gr = a - ((b + c) >> 2);
        v = int3(c + gr, gr, b + gr);
    }
    float3 f = clamp(float3(v) + u.shift, u.lo, u.hi) + u.show;
    float alpha = 1.0;
    if (u.comps >= 4 || u.comps == 2) {
        float q = float(u.comps == 2 ? p1[i] : p3[i]);
        alpha = (clamp(q + u.shift, u.lo, u.hi) + u.show) / u.top;
    }
    out.write(float4(f / u.top, alpha), g);
}
kernel void finish(device const float* p0 [[buffer(0)]], device const float* p1 [[buffer(1)]], device const float* p2 [[buffer(2)]],
                   device const float* p3 [[buffer(3)]], constant Out& u [[buffer(4)]], texture2d<float, access::write> out [[texture(0)]],
                   uint2 g [[thread_position_in_grid]]) {
    if (g.x >= u.w || g.y >= u.h) return;
    uint i = g.y * u.stride + g.x;
    float a = p0[i];
    float b = u.comps >= 3 ? p1[i] : a;
    float c = u.comps >= 3 ? p2[i] : a;
    float3 v = float3(a, b, c);
    if (u.mct != 0) {
        v = float3(a + 1.402 * c, a - 0.34413 * b - 0.71414 * c, a + 1.772 * b);
    }
    v = clamp(rint(v) + u.shift, u.lo, u.hi) + u.show;
    float alpha = 1.0;
    if (u.comps >= 4 || u.comps == 2) {
        float q = u.comps == 2 ? p1[i] : p3[i];
        alpha = (clamp(rint(q) + u.shift, u.lo, u.hi) + u.show) / u.top;
    }
    out.write(float4(v / u.top, alpha), g);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Lift {
    stride: u32,
    lines: u32,
    n_own: u32,
    n_other: u32,
    own_at: u32,
    other_at: u32,
    d: i32,
    c: f32,
    scale: f32,
    down: u32,
    op: u32,
}
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Move {
    src_stride: u32,
    dst_stride: u32,
    w: u32,
    h: u32,
    nl: u32,
    odd: u32,
    down: u32,
    plain: u32,
}
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Out {
    stride: u32,
    w: u32,
    h: u32,
    comps: u32,
    mct: u32,
    shift: f32,
    lo: f32,
    hi: f32,
    show: f32,
    top: f32,
}

/// The kernels of floats (9/7) and of integers (5/3): lift, order, finish.
type Kernels = [(ComputePso, ComputePso, ComputePso); 2];
fn pipelines() -> Result<&'static Kernels> {
    static P: OnceLock<Kernels> = OnceLock::new();
    if let Some(p) = P.get() {
        return Ok(p);
    }
    let lib = gpu().compile("media.j2k", MSL)?;
    let k = |n: &str| gpu().compute_pipeline(&lib, n, &[]);
    let p = [(k("lift")?, k("order")?, k("finish")?), (k("lift_int")?, k("order_int")?, k("finish_int")?)];
    Ok(P.get_or_init(|| p))
}

/// The steps of 9/7 in one direction of one level: (which half changes: true the low one, the constant), as the inverse goes (Table F.4).
const STEPS: [(bool, usize); 4] = [(true, 3), (false, 2), (true, 1), (false, 0)];

/// A picture of JPEG 2000 (9/7 or 5/3) into a pixel buffer as `j2c::buffer` makes it (RGB and X'Y'Z' as `l64r`), with the wavelets on the
/// GPU. None: the GPU is not there, or the picture is of another kind.
pub fn buffer(co: &pn_j2k::Coefficients, kind: Kind) -> Result<Option<NewPixelBuffer>> {
    let p = &co.planes;
    if !pn_gpu::available() || !matches!(kind, Kind::Rgb | Kind::Xyz) || p.is_empty() || p.len() > 4 {
        return Ok(None);
    }
    let (w, h, bits, signed, rev) = (p[0].width, p[0].height, p[0].bits, p[0].signed, p[0].reversible);
    if p.iter().any(|q| (q.width, q.height, q.bits, q.signed, q.reversible) != (w, h, bits, signed, rev))
        || (kind == Kind::Xyz && p.len() < 3)
    {
        return Ok(None);
    }
    let (lift, order, finish) = &pipelines()?[rev as usize];
    let q = &gpu().background;
    let [al, be, ga, de, k] = pn_j2k::LIFTING_97;
    let consts = [al, be, ga, de];
    let bufs: Vec<Buf> = p.iter().map(|x| if rev { q.buffer_with(&x.ints) } else { q.buffer_with(&x.data) }).collect();
    let tmp = q.buffer(p[0].stride * h as usize * 4);
    let mut cmd = q.cmd("media.j2k");
    for (c, plane) in p.iter().enumerate() {
        let b = &bufs[c];
        let stride = plane.stride as u32;
        for r in &plane.levels {
            let (lw, lh) = (r[2] - r[0], r[3] - r[1]);
            if lw == 0 || lh == 0 {
                continue;
            }
            for down in [false, true] {
                // across: halves are columns of every row; down: rows of every column
                let (u0, u1, lines) = if down { (r[1], r[3], lw) } else { (r[0], r[2], lh) };
                let n = u1 - u0;
                let nl = u1.div_ceil(2) - u0.div_ceil(2);
                let odd = u0 & 1 == 1;
                let base = Lift {
                    stride,
                    lines,
                    n_own: 0,
                    n_other: 0,
                    own_at: 0,
                    other_at: 0,
                    d: 0,
                    c: 0.0,
                    scale: 1.0,
                    down: down as u32,
                    op: 0,
                };
                let one = |cmd: &mut pn_gpu::Cmd, u: Lift| {
                    cmd.compute("j2k.lift", |e| {
                        e.pipeline(lift);
                        e.buf(0, b);
                        e.data(1, &[u]);
                        if down { e.dispatch(lines as usize, u.n_own as usize) } else { e.dispatch(u.n_own as usize, lines as usize) }
                    })
                };
                // (samples, where they begin) of a half, and of the other one
                let half = |low: bool| if low { (nl, 0u32, n - nl, nl) } else { (n - nl, nl, nl, 0u32) };
                // the sample of the other half before own[k] is other[k - 1] for the low half when x[0] is low, for the high one when it is high
                let d = |low: bool| if low != odd { -1 } else { 0 };
                if n == 1 {
                    if odd {
                        // (a sample alone at an odd place is halved: F.3.7)
                        let (n_own, own_at, _, _) = half(nl == 1);
                        one(&mut cmd, Lift { n_own, own_at, scale: 0.5, ..base });
                    }
                    continue;
                }
                if rev {
                    // 5/3 (F-5, F-6): the low samples updated, then the high ones predicted
                    for (low, op) in [(true, 1u32), (false, 2)] {
                        let (n_own, own_at, n_other, other_at) = half(low);
                        one(&mut cmd, Lift { n_own, own_at, n_other, other_at, d: d(low), op, ..base });
                    }
                } else {
                    for low in [true, false] {
                        let (n_own, own_at, _, _) = half(low);
                        one(&mut cmd, Lift { n_own, own_at, scale: if low { k } else { 1.0 / k }, ..base });
                    }
                    for (low, i) in STEPS {
                        let (n_own, own_at, n_other, other_at) = half(low);
                        one(&mut cmd, Lift { n_own, own_at, n_other, other_at, d: d(low), c: -consts[i], ..base });
                    }
                }
                // into the order of the signal, and back
                let m = Move { src_stride: stride, dst_stride: stride, w: lw, h: lh, nl, odd: odd as u32, down: down as u32, plain: 0 };
                for (from, to, m) in [(b, &tmp, m), (&tmp, b, Move { plain: 1, ..m })] {
                    cmd.compute("j2k.order", |e| {
                        e.pipeline(order);
                        e.buf(0, from);
                        e.buf(1, to);
                        e.data(2, &[m]);
                        e.dispatch(lw as usize, lh as usize)
                    });
                }
            }
        }
    }
    let pb = PixelBuffer::new(w, h, pn_gpu::fourcc(b"l64r"))?;
    let tex = pb.texture(0, Fmt::RGBA16Unorm)?;
    let (lo, hi) =
        if signed { (-(1i64 << (bits - 1)) as f32, ((1i64 << (bits - 1)) - 1) as f32) } else { (0.0, ((1i64 << bits) - 1) as f32) };
    let u = Out {
        stride: p[0].stride as u32,
        w,
        h,
        comps: p.len() as u32,
        mct: co.mct as u32,
        shift: if signed { 0.0 } else { (1i64 << (bits - 1)) as f32 },
        lo,
        hi,
        show: if signed { (1i64 << (bits - 1)) as f32 } else { 0.0 },
        top: ((1i64 << bits) - 1) as f32,
    };
    cmd.compute("j2k.finish", |e| {
        e.pipeline(finish);
        for i in 0..4 {
            e.buf(i, &bufs[i.min(bufs.len() - 1)]);
        }
        e.data(4, &[u]);
        e.tex(0, &tex);
        e.dispatch(w as usize, h as usize)
    });
    cmd.commit().wait()?;
    Ok(Some(pb))
}
