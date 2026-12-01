//! GPU conversion of any decoded frame to a small upright BGRA8 picture: crop, YCbCr -> RGB, rotation, area-averaged scaling. No grading.
use crate::*;
use pn_gpu::{ComputePso, Samp, gpu};

const MSL: &str = r#"
#include <metal_stdlib>
using namespace metal;
struct P {
    float4 crop;      // x, y, w, h in luma pixels
    float4 range;     // luma scale, luma offset, chroma scale, chroma offset
    float4 m0, m1, m2;// rows: RGB from (Y, Cb, Cr) or camera RGB
    float4 gain;      // camera white balance (r, g, b) and overall gain
    float4 levels;    // raw black, raw white, -, -
    uint2 out;
    uint kind;        // 0 YCbCr, 1 YCbCr + alpha, 2 RGBA, 3 Bayer
    uint turns;       // quarter turns clockwise
    uint mirror, premultiplied, taps, pattern;
};
static float2 source_uv(float2 p, constant P& c) {
    float2 s = p;
    switch (c.turns) { case 1: s = float2(p.y, 1 - p.x); break; case 2: s = 1 - p; break; case 3: s = float2(1 - p.y, p.x); break; default: break; }
    if (c.mirror) s.x = 1 - s.x;
    return s;
}
static float4 bayer(texture2d<float> t, float2 px, constant P& c) {
    uint2 q = uint2(clamp(px, float2(0), float2(t.get_width() - 2, t.get_height() - 2))) & ~1u;
    float a = t.read(q).r, b = t.read(q + uint2(1, 0)).r, d = t.read(q + uint2(0, 1)).r, e = t.read(q + uint2(1, 1)).r;
    float3 v;
    switch (c.pattern) { case 0: v = float3(a, (b + d) * .5, e); break; case 1: v = float3(b, (a + e) * .5, d); break; case 2: v = float3(d, (a + e) * .5, b); break; default: v = float3(e, (b + d) * .5, a); break; }
    v = saturate((v - c.levels.x) / max(c.levels.y - c.levels.x, 1e-6)) * c.gain.rgb * c.gain.a;
    v = float3(dot(c.m0.xyz, v), dot(c.m1.xyz, v), dot(c.m2.xyz, v));
    return float4(pow(saturate(v), 1 / 2.2), 1);
}
kernel void thumb(texture2d<float> t0 [[texture(0)]], texture2d<float> t1 [[texture(1)]], texture2d<float> t2 [[texture(2)]],
                  sampler lin [[sampler(0)]], constant P& c [[buffer(0)]], device uchar4* o [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 sum = 0;
    float2 size = float2(t0.get_width(), t0.get_height());
    for (uint y = 0; y < c.taps; ++y) for (uint x = 0; x < c.taps; ++x) {
        float2 p = (float2(g) + (float2(x, y) + .5) / c.taps) / float2(c.out);
        float2 px = c.crop.xy + source_uv(p, c) * c.crop.zw;
        float2 uv = px / size;
        float4 v;
        if (c.kind <= 1) {
            float3 yc = float3(t0.sample(lin, uv).r * c.range.x + c.range.y, t1.sample(lin, uv).rg * c.range.z + c.range.w);
            float a = c.kind == 1 ? t2.sample(lin, uv).r : 1;
            v = float4(dot(c.m0.xyz, yc), dot(c.m1.xyz, yc), dot(c.m2.xyz, yc), a);
        } else if (c.kind == 2) v = t0.sample(lin, uv);
        else v = bayer(t0, px, c);
        // composite over black
        sum += float4(c.premultiplied ? v.rgb : v.rgb * v.a, 1);
    }
    float3 v = saturate(sum.rgb / float(c.taps * c.taps));
    o[g.y * c.out.x + g.x] = uchar4(uchar3(v.bgr * 255 + .5), 255);
}
"#;
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct P {
    crop: [f32; 4],
    range: [f32; 4],
    m: [[f32; 4]; 3],
    gain: [f32; 4],
    levels: [f32; 4],
    out: [u32; 2],
    kind: u32,
    turns: u32,
    mirror: u32,
    premultiplied: u32,
    taps: u32,
    pattern: u32,
}

/// (luma scale, luma offset, chroma scale, chroma offset) turning sampled values into Y in 0..1 and C in -0.5..0.5.
pub fn range(bits: u8, full: bool) -> [f32; 4] {
    let n = bits.clamp(8, 16) as f64;
    // sampled value -> code value of an n-bit signal
    let code = if bits <= 8 { 255. } else { 65535. / 2f64.powf(16. - n) };
    let v = if full {
        let m = 2f64.powf(n) - 1.;
        [code / m, 0., code / m, -2f64.powf(n - 1.) / m]
    } else {
        let s = 2f64.powf(n - 8.);
        [code / (219. * s), -16. / 219., code / (224. * s), -128. / 224.]
    };
    v.map(|x| x as f32)
}
/// Rows of the (Y, Cb, Cr) -> RGB matrix for an H.273 matrix code.
pub fn ycc(matrix: u16) -> [[f32; 4]; 3] {
    let (kr, kb): (f64, f64) = match matrix {
        5 | 6 => (0.299, 0.114),
        7 => (0.212, 0.087),
        9 | 10 => (0.2627, 0.0593),
        _ => (0.2126, 0.0722),
    };
    let kg = 1. - kr - kb;
    [[1., 0., 2. * (1. - kr), 0.], [1., -2. * kb * (1. - kb) / kg, -2. * kr * (1. - kr) / kg, 0.], [1., 2. * (1. - kb), 0., 0.]]
        .map(|r| r.map(|x| x as f32))
}
/// Largest size with the picture's aspect that fits max_w × max_h (never enlarged).
pub fn fit(w: f64, h: f64, max_w: u32, max_h: u32) -> (u32, u32) {
    let s = (max_w.max(1) as f64 / w).min(max_h.max(1) as f64 / h).min(1.);
    ((w * s).round().max(1.) as u32, (h * s).round().max(1.) as u32)
}
fn pipeline() -> Result<ComputePso> {
    gpu().compute_pipeline(&gpu().compile("media.thumb", MSL)?, "thumb", &[])
}
/// Compile the shader ahead of its first use.
pub fn warm_up() -> Result<()> {
    pipeline().map(|_| ())
}
/// Upright BGRA8 picture fitting max_w × max_h. `par`: pixel aspect ratio of the stored picture.
pub fn to_bgra(f: &VideoFrame, rotation: u16, mirrored: bool, par: f64, max_w: u32, max_h: u32) -> Result<(u32, u32, Vec<u8>)> {
    let (dw, dh) = (f.crop[2] as f64 * if par > 0. { par } else { 1. }, f.crop[3] as f64);
    let turns = (rotation / 90 % 4) as u32;
    let (w, h) = if turns % 2 == 1 { fit(dh, dw, max_w, max_h) } else { fit(dw, dh, max_w, max_h) };
    let shrink = (dw.max(dh) / w.max(h) as f64).max(1.);
    let mut p = P {
        crop: f.crop,
        range: range(8, true),
        m: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
        gain: f.color.raw_gain,
        levels: [f.color.raw_levels[0], f.color.raw_levels[1], 0., 0.],
        out: [w, h],
        kind: 2,
        turns,
        mirror: mirrored as u32,
        premultiplied: f.color.premultiplied as u32,
        taps: ((shrink / 2.).ceil() as u32).clamp(1, 8),
        pattern: 0,
    };
    match f.layout {
        Layout::BiPlanar { bits, .. } => {
            p.kind = 0;
            p.range = range(bits, f.color.full_range);
            p.m = ycc(f.color.matrix)
        }
        Layout::BiPlanarAlpha { bits, .. } => {
            p.kind = 1;
            p.range = range(bits, f.color.full_range);
            p.m = ycc(f.color.matrix)
        }
        Layout::Rgba => {}
        Layout::Bayer { pattern } => {
            p.kind = 3;
            p.pattern = pattern as u32;
            let m = f.color.raw_matrix;
            p.m = [[m[0], m[1], m[2], 0.], [m[3], m[4], m[5], 0.], [m[6], m[7], m[8], 0.]]
        }
    }
    let pso = pipeline()?;
    let q = &gpu().background;
    let out = q.buffer(w as usize * h as usize * 4);
    let mut cmd = q.cmd("media.thumb");
    cmd.compute("thumb", |e| {
        e.pipeline(&pso);
        for i in 0..3 {
            e.tex(i, f.planes.get(i).unwrap_or(&f.planes[0]))
        }
        e.sampler(0, Samp::Linear);
        e.data(0, &[p]);
        e.buf(1, &out);
        e.dispatch(w as usize, h as usize);
    });
    cmd.keep(f.pb.clone());
    cmd.commit().wait()?;
    Ok((w, h, out.read::<u8>(0, w as usize * h as usize * 4)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranges() {
        let at = |r: [f32; 4], y: f32, c: f32| (y * r[0] + r[1], c * r[2] + r[3]);
        let near = |a: (f32, f32), b: (f32, f32)| assert!((a.0 - b.0).abs() < 2e-5 && (a.1 - b.1).abs() < 2e-5, "{a:?} {b:?}");
        near(at(range(8, false), 16. / 255., 128. / 255.), (0., 0.));
        near(at(range(8, false), 235. / 255., 240. / 255.), (1., 0.5));
        let m = |c: u32, n: u32| (c << (16 - n)) as f32 / 65535.;
        near(at(range(10, false), m(64, 10), m(512, 10)), (0., 0.));
        near(at(range(10, false), m(940, 10), m(960, 10)), (1., 0.5));
        near(at(range(16, false), 60160. / 65535., 4096. / 65535.), (1., -0.5));
        near(at(range(10, true), m(1023, 10), m(0, 10)), (1., -512. / 1023.));
        near(at(range(8, true), 1., 128. / 255.), (1., 0.));
        let k = ycc(1);
        assert!((k[0][2] - 1.5748).abs() < 1e-4 && (k[2][1] - 1.8556).abs() < 1e-4 && (k[1][1] + 0.1873).abs() < 1e-4);
        assert_eq!(fit(3840., 2160., 320, 320), (320, 180));
        assert_eq!(fit(100., 50., 320, 320), (100, 50));
    }
}
