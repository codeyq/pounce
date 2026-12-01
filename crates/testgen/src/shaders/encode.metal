// ======================================================================= scene-linear Rec.2020 -> camera code values. Curves come from the f64 reference (1D LUT), display rendering from a baked 3D LUT.
#include <metal_stdlib>
using namespace metal;
constant float PI2 = 6.28318530718f;
struct CamU {
    float3x3 toCam;       // Rec.2020 -> camera gamut (exposure and white balance included)
    float3x3 yuv;         // rows: Y, Cb, Cr (from R'G'B')
    float4 off;           // y, cb, cr offsets in code units, dither
    float4 scale;         // y, c scale in code units, container scale, max code
    float4 noise;         // shot, read, chroma blotch, seed
    float4 misc;          // sensor clip (linear), mode 0 log / 1 display transform, knee, 1 = coded picture is rotated 90 degrees (display flag)
    uint4 sub;            // chroma w, h subsampling, bits, frame
    float4 crv;           // OETF table: n, K, lo, 1/log2(1 + K (hi - lo))
};
constexpr sampler sL3(filter::linear, address::clamp_to_edge, coord::normalized);
inline float curve(constant float* lut, float x, float n, float K, float lo, float den) { float p = clamp(log2(1 + K * max(x - lo, 0.0f)) * den, 0.0f, 1.0f) * n; float i = min(floor(p), n - 1); return mix(lut[int(i)], lut[int(i) + 1], p - i); }
inline uint h3(uint3 v) { v = v * 1664525u + 1013904223u; v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y; v ^= v >> 16u; v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y; return v.x ^ v.y * 31u ^ v.z * 17u; }
inline float3 gauss3(int2 p, uint f) { uint a = h3(uint3(uint2(p), f)), b = h3(uint3(uint2(p) + 7919u, f + 104729u)); float4 u = (float4(a & 0xffffu, a >> 16, b & 0xffffu, b >> 16) + 0.5f) / 65536.0f; float2 r = sqrt(-2 * log(u.xz)); return float3(r.x * cos(PI2 * u.y), r.x * sin(PI2 * u.y), r.y * cos(PI2 * u.w)); }
// camera R'G'B' code values (normalised signal) of one pixel
inline float3 camera_rgb(texture2d<float> s, int2 p, constant CamU& U, constant float* lut, texture3d<float> drt) {
    int2 wh = int2(s.get_width(), s.get_height()); int2 q = U.misc.w > 0.5f ? int2(wh.x - 1 - p.y, p.x) : p; float3 x = U.toCam * s.read(uint2(clamp(q, int2(0), wh - 1))).rgb;
    if (U.noise.x > 0 || U.noise.y > 0) { // demosaiced sensor noise: short correlation, stronger and blotchier chroma
        uint f = U.sub.w * 2654435761u + uint(U.noise.w); float3 n = 0.62f * gauss3(p, f) + 0.30f * (gauss3(p + int2(1, 0), f) + gauss3(p + int2(-1, 0), f) + gauss3(p + int2(0, 1), f) + gauss3(p + int2(0, -1), f)); n /= 0.8627f;
        float3 m = gauss3(p >> 1, f + 5u); float l = (n.x + n.y + n.z) * 0.577f; n = mix(n, float3(l), 0.35f) / 0.9f + U.noise.z * (m - (m.x + m.y + m.z) / 3.0f); x += n * sqrt(U.noise.x * max(x, 0.0f) + U.noise.y * U.noise.y); }
    // sensor saturation: soft per-channel shoulder just below clip
    float c = U.misc.x, k = U.misc.z * c; x = select(x, k + (c - k) * (1 - exp(-(x - k) / max(c - k, 1e-6f))), x > k);
    if (U.misc.y > 0.5f) { float3 q = saturate(log2(1 + 400.0f * max(x, 0.0f)) / log2(1 + 400.0f * 100.0f)); float n = float(drt.get_width()); return drt.sample(sL3, (q * (n - 1) + 0.5f) / n, level(0)).rgb; }
    return float3(curve(lut, x.r, U.crv.x, U.crv.y, U.crv.z, U.crv.w), curve(lut, x.g, U.crv.x, U.crv.y, U.crv.z, U.crv.w), curve(lut, x.b, U.crv.x, U.crv.y, U.crv.z, U.crv.w));
}
inline float tri(uint2 p, uint s) { uint h = h3(uint3(p, s)); return (float(h & 0xffff) + float(h >> 16)) / 65535.0f - 1.0f; }
// planes: luma R, chroma RG, MSB-aligned; one thread per chroma sample
kernel void to_camera(texture2d<float> src [[texture(0)]], texture2d<float, access::write> Y [[texture(1)]], texture2d<float, access::write> C [[texture(2)]], constant CamU& U [[buffer(0)]], constant float* lut [[buffer(1)]], texture3d<float> drt [[texture(3)]], uint2 g [[thread_position_in_grid]]) {
    int cw = int(U.sub.x), ch = int(U.sub.y); int2 b = int2(g) * int2(cw, ch); float3 acc = float3(0); float w = 0; int W = int(Y.get_width()), H = int(Y.get_height());
    for (int j = 0; j < ch; j++) { int y = min(b.y + j, H - 1);
        if (cw == 1) { float3 v = camera_rgb(src, int2(b.x, y), U, lut, drt); float yy = dot(U.yuv[0], v) * U.scale.x + U.off.x; Y.write(float4(clamp(rint(yy + U.off.w * tri(uint2(b.x, y), U.sub.w)), 0.0f, U.scale.w) * U.scale.z), uint2(b.x, y)); acc += v; w += 1; }
        else { float3 l = camera_rgb(src, int2(max(b.x - 1, 0), y), U, lut, drt), m = camera_rgb(src, int2(b.x, y), U, lut, drt), r = camera_rgb(src, int2(min(b.x + 1, W - 1), y), U, lut, drt);
            float2 yy = float2(dot(U.yuv[0], m), dot(U.yuv[0], r)) * U.scale.x + U.off.x; yy += U.off.w * float2(tri(uint2(b.x, y), U.sub.w), tri(uint2(b.x + 1, y), U.sub.w)); yy = clamp(rint(yy), 0.0f, U.scale.w) * U.scale.z; Y.write(float4(yy.x), uint2(b.x, y)); Y.write(float4(yy.y), uint2(b.x + 1, y)); acc += l + 2 * m + r; w += 4; }
    }
    float3 c = acc / w; float2 uv = float2(dot(U.yuv[1], c), dot(U.yuv[2], c)) * U.scale.y + U.off.yz; uv += U.off.w * float2(tri(g, U.sub.w + 7), tri(g, U.sub.w + 11)); C.write(float4(clamp(rint(uv), 0.0f, U.scale.w) * U.scale.z, 0, 0), g);
}
