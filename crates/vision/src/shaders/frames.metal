// Decoded frame -> upright working pictures: luma pyramid, BGRA8 for detectors, half-float RGB for measurements.
#include <metal_stdlib>
using namespace metal;

struct P {
    float4 crop;        // x, y, w, h in luma pixels
    float4 range;       // luma scale, luma offset, chroma scale, chroma offset
    float4 m0, m1, m2;  // rows: RGB from (Y, Cb, Cr), or camera RGB to linear RGB
    float4 gain;        // camera white balance, overall gain
    float4 levels;      // raw black, raw white, -, -
    uint2 out;
    uint kind;          // 0 YCbCr, 1 YCbCr + alpha, 2 RGB, 3 Bayer
    uint turns;         // quarter turns clockwise
    uint mirror, premultiplied, taps, pattern;
    uint lut;           // 0 none, 1 table over code values, 2 table over log2 of linear light
    uint offset;        // first element of the output
};
static float2 source_uv(float2 p, constant P& c) {
    float2 s = p;
    switch (c.turns) { case 1: s = float2(p.y, 1 - p.x); break; case 2: s = 1 - p; break; case 3: s = float2(1 - p.y, p.x); break; default: break; }
    if (c.mirror) s.x = 1 - s.x;
    return s;
}
// half-size demosaic to linear light
static float3 bayer(texture2d<float> t, float2 px, constant P& c) {
    uint2 q = uint2(clamp(px, float2(0), float2(t.get_width() - 2, t.get_height() - 2))) & ~1u;
    float a = t.read(q).r, b = t.read(q + uint2(1, 0)).r, d = t.read(q + uint2(0, 1)).r, e = t.read(q + uint2(1, 1)).r;
    float3 v;
    switch (c.pattern) { case 0: v = float3(a, (b + d) * .5, e); break; case 1: v = float3(b, (a + e) * .5, d); break; case 2: v = float3(d, (a + e) * .5, b); break; default: v = float3(e, (b + d) * .5, a); break; }
    v = max(v - c.levels.x, 0.0) / max(c.levels.y - c.levels.x, 1e-6) * c.gain.rgb * c.gain.a;
    return float3(dot(c.m0.xyz, v), dot(c.m1.xyz, v), dot(c.m2.xyz, v));
}
// for looking at and for tracking: raw is linear
static float3 encoded(float3 v, constant P& c) { return c.kind == 3 ? pow(saturate(v), 1 / 2.2) : v; }
// footprint of output pixel g, averaged
template <typename F> static float4 area(uint2 g, constant P& c, F f) {
    float4 sum = 0;
    for (uint y = 0; y < c.taps; ++y) for (uint x = 0; x < c.taps; ++x) {
        float2 p = (float2(g) + (float2(x, y) + .5) / c.taps) / float2(c.out);
        sum += f(c.crop.xy + source_uv(p, c) * c.crop.zw);
    }
    return sum / float(c.taps * c.taps);
}

// Luma code values as stored (no range expansion, so nothing clips).
kernel void luma(texture2d<float> t0 [[texture(0)]], sampler lin [[sampler(0)]], constant P& c [[buffer(0)]], device ushort* o [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 size = float2(t0.get_width(), t0.get_height());
    float v = area(g, c, [&](float2 px) -> float4 {
        if (c.kind <= 1) return t0.sample(lin, px / size).r;
        float3 rgb = c.kind == 2 ? t0.sample(lin, px / size).rgb : encoded(bayer(t0, px, c), c);
        return dot(saturate(rgb), float3(0.2126, 0.7152, 0.0722));
    }).x;
    o[c.offset + g.y * c.out.x + g.x] = ushort(saturate(v) * 65535 + .5);
}

struct H { uint2 from, to; uint src, dst; };
// Half size, (1 3 3 1)/8 in both directions. Integer arithmetic: identical to Gray::half.
kernel void half_size(device ushort* b [[buffer(0)]], constant H& h [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const uint w[4] = {1, 3, 3, 1};
    uint s = 32;
    for (uint j = 0; j < 4; ++j) {
        uint y = min(max(2 * g.y + j, 1u) - 1, h.from.y - 1);
        for (uint i = 0; i < 4; ++i) {
            uint x = min(max(2 * g.x + i, 1u) - 1, h.from.x - 1);
            s += w[i] * w[j] * uint(b[h.src + y * h.from.x + x]);
        }
    }
    b[h.dst + g.y * h.to.x + g.x] = ushort(s >> 6);
}

static float3 table(texture3d<float> t, float3 v) {
    float n = float(t.get_width());
    float3 p = saturate(v) * (n - 1), b = min(floor(p), n - 2), f = p - b;
    uint3 i = uint3(b);
    float3 c = 0;
    for (uint k = 0; k < 8; ++k) {
        uint3 d = uint3(k & 1, k >> 1 & 1, k >> 2);
        float3 w = mix(1 - f, f, float3(d));
        c += t.read(i + d).rgb * (w.x * w.y * w.z);
    }
    return c;
}
static float3 rgb_of(uint2 g, texture2d<float> t0, texture2d<float> t1, texture3d<float> view, sampler lin, constant P& c) {
    float2 size = float2(t0.get_width(), t0.get_height());
    float3 v = area(g, c, [&](float2 px) -> float4 {
        float2 uv = px / size;
        if (c.kind <= 1) {
            float3 yc = float3(t0.sample(lin, uv).r * c.range.x + c.range.y, t1.sample(lin, uv).rg * c.range.z + c.range.w);
            return float4(dot(c.m0.xyz, yc), dot(c.m1.xyz, yc), dot(c.m2.xyz, yc), 1);
        }
        if (c.kind == 3) return float4(bayer(t0, px, c), 1);
        float4 s = t0.sample(lin, uv);
        return float4(c.premultiplied ? s.rgb : s.rgb * s.a, 1);
    }).rgb;
    if (c.lut == 2) v = select((log2(max(v, 1e-9)) + 9.72) / 17.52, v * 10.5402377 + 0.0729055, v <= 0.0078125);
    return c.lut ? table(view, v) : v;
}
kernel void bgra(texture2d<float> t0 [[texture(0)]], texture2d<float> t1 [[texture(1)]], texture3d<float> view [[texture(2)]], sampler lin [[sampler(0)]],
                 constant P& c [[buffer(0)]], device uchar4* o [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float3 v = rgb_of(g, t0, t1, view, lin, c);
    v = saturate(c.lut ? v : encoded(v, c));
    o[c.offset + g.y * c.out.x + g.x] = uchar4(uchar3(v.bgr * 255 + .5), 255);
}
kernel void rgba(texture2d<float> t0 [[texture(0)]], texture2d<float> t1 [[texture(1)]], texture3d<float> view [[texture(2)]], sampler lin [[sampler(0)]],
                 constant P& c [[buffer(0)]], device half4* o [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    o[c.offset + g.y * c.out.x + g.x] = half4(half3(rgb_of(g, t0, t1, view, lin, c)), 1);
}
