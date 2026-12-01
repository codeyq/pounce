// ======================================================================= shared by all effect shaders (after color.metal)
// The last pass of a picture that nothing else is drawn over or under writes into the frame itself: over opaque black where the frame is opaque (what a draw of it
// would have stored, bit for bit)
constant bool FC_OVER [[function_constant(15)]];
constant bool OVER = is_function_constant_defined(FC_OVER) && FC_OVER;
inline float4 shown(float4 c) { return OVER ? float4(c.a > 1e-5f ? c.rgb : float3(0), 1) : c; }
struct EncU { TF tf; float4 luma; float4 info; /* code of mid grey, code of 1.0, code of 0.0, scene referred (2: in a log that is not the one tones are told in) */ float3x3 to709; float3x3 from709; };
constexpr sampler sLin(filter::linear, address::clamp_to_edge, coord::normalized);
constexpr sampler sNear(filter::nearest, address::clamp_to_edge, coord::normalized);
constexpr sampler sZero(filter::linear, address::clamp_to_zero, coord::normalized);
constexpr sampler sRep(filter::linear, address::repeat, coord::normalized);
constexpr sampler sMir(filter::linear, address::mirrored_repeat, coord::normalized);

// Code values of HDR pictures: 1.0 is the end of the encoding there (10 000 nits in PQ), white is `info.y`. Amplitudes that were made for pictures of a display
// are code values: one of them is what it is of the same number of stops here
inline bool hdr_code(constant EncU& e) { return e.tf.kind == TF_PQ || e.tf.kind == TF_HLG; }
inline float white_code(constant EncU& e) { return hdr_code(e) ? e.info.y : 1.0f; }
inline float code_amp(constant EncU& e) { return hdr_code(e) ? (e.info.y - e.info.x) / 0.5105f : 1.0f; }
inline float3 enc_decode(constant EncU& e, float3 v) { return tf_decode(e.tf.kind, e.tf.k, v); }
inline float3 enc_encode(constant EncU& e, float3 v) { return tf_encode(e.tf.kind, e.tf.k, v); }
// a tone on the scale of `tone_code`
inline float tone(constant EncU& e, float v) { return e.info.w > 1.5f ? tone_code(enc_decode(e, float3(v))).x : v; }
// premultiplied code values <-> premultiplied linear light
inline float4 to_linear(constant EncU& e, float4 c) { if (c.a <= 1e-5f) return float4(0); if (c.a >= 0.9999f) return float4(enc_decode(e, c.rgb), c.a); return float4(enc_decode(e, c.rgb / c.a) * c.a, c.a); }
inline float4 from_linear(constant EncU& e, float4 c) { if (c.a <= 1e-5f) return float4(0); if (c.a >= 0.9999f) return float4(enc_encode(e, c.rgb), c.a); return float4(enc_encode(e, c.rgb / c.a) * c.a, c.a); }
inline float4 unpremul(float4 c) { return c.a > 1e-5f ? float4(c.rgb / c.a, c.a) : float4(0); }
inline float4 premul(float4 c) { return float4(c.rgb * c.a, c.a); }
inline float luma_of(constant EncU& e, float3 c) { return dot(c, e.luma.rgb); }

// ---- hashing / noise (integer based: identical on every GPU and size)
inline uint pcg(uint v) { uint s = v * 747796405u + 2891336453u; uint w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u; return (w >> 22u) ^ w; }
inline uint3 pcg3(uint3 v) { v = v * 1664525u + 1013904223u; v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y; v ^= v >> 16u; v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y; return v; }
inline float u01(uint h) { return float(h >> 8) * (1.0f / 16777216.0f); }
inline float3 hash33(int3 p) { uint3 h = pcg3(uint3(p)); return float3(u01(h.x), u01(h.y), u01(h.z)); }
inline float hash13(int3 p) { return u01(pcg3(uint3(p)).x); }
inline float hash12(int2 p, uint s) { return u01(pcg3(uint3(uint2(p), s)).x); }
inline float2 hash22(int2 p, uint s) { uint3 h = pcg3(uint3(uint2(p), s)); return float2(u01(h.x), u01(h.y)); }
inline float hash11(int p, uint s) { return u01(pcg(uint(p) ^ pcg(s))); }
inline float2 fade2(float2 f) { return f * f * f * (f * (f * 6 - 15) + 10); }
inline float3 fade3(float3 f) { return f * f * f * (f * (f * 6 - 15) + 10); }
// value noise 0..1
inline float vnoise(float2 p, uint s) { float2 b = floor(p), f = fade2(p - b); int2 i = int2(b); return mix(mix(hash12(i, s), hash12(i + int2(1, 0), s), f.x), mix(hash12(i + int2(0, 1), s), hash12(i + int2(1, 1), s), f.x), f.y); }
// gradient noise about -0.7..0.7, third coordinate for evolution
inline float3 grad3(int3 p, uint s) { float3 h = hash33(p + int3(0, 0, int(s) * 7919)) * 2 - 1; return h; }
inline float gnoise3(float3 p, uint s) {
    float3 b = floor(p), f = p - b, w = fade3(f); int3 i = int3(b);
    float n000 = dot(grad3(i, s), f), n100 = dot(grad3(i + int3(1, 0, 0), s), f - float3(1, 0, 0)), n010 = dot(grad3(i + int3(0, 1, 0), s), f - float3(0, 1, 0)), n110 = dot(grad3(i + int3(1, 1, 0), s), f - float3(1, 1, 0));
    float n001 = dot(grad3(i + int3(0, 0, 1), s), f - float3(0, 0, 1)), n101 = dot(grad3(i + int3(1, 0, 1), s), f - float3(1, 0, 1)), n011 = dot(grad3(i + int3(0, 1, 1), s), f - float3(0, 1, 1)), n111 = dot(grad3(i + 1, s), f - 1);
    return mix(mix(mix(n000, n100, w.x), mix(n010, n110, w.x), w.y), mix(mix(n001, n101, w.x), mix(n011, n111, w.x), w.y), w.z);
}
inline float fbm3(float3 p, uint s, int oct) { float a = 0.5f, r = 0; for (int i = 0; i < oct; i++) { r += a * gnoise3(p, s + uint(i) * 31u); p = float3(p.xy * 2.03f + 17.3f, p.z * 1.7f + 3.1f); a *= 0.5f; } return r; }
inline float ign(float2 p) { return fract(52.9829189f * fract(dot(p, float2(0.06711056f, 0.00583715f)))); }
// triangular dither of +-1 LSB
inline float3 dither_tri(uint2 p, uint s, float lsb) { uint3 h = pcg3(uint3(p, s)), g = pcg3(h); return (float3(u01(h.x), u01(h.y), u01(h.z)) - float3(u01(g.x), u01(g.y), u01(g.z))) * lsb; }

// Angle from twelve o'clock, clockwise. What lies exactly beside the middle has a height of -0, which arithmetic without signed zeros takes for the other side
inline float clock_angle(float2 p) { return atan2(p.x, 1e-20f - p.y); }
// smoothstep that may run in either direction (the library function is undefined for descending edges)
inline float sstep(float a, float b, float x) { float t = saturate((x - a) / (b - a)); return t * t * (3 - 2 * t); }
inline float3 sstep(float a, float b, float3 x) { float3 t = saturate((x - a) / (b - a)); return t * t * (3 - 2 * t); }
inline float4 sstep(float a, float b, float4 x) { float4 t = saturate((x - a) / (b - a)); return t * t * (3 - 2 * t); }
// share of a one-pixel interval covered by a line of half width w whose middle is d pixels away (thin lines get fainter, not wider)
inline float line_cover(float d, float w) { return max(min(d + w, 0.5f) - max(d - w, -0.5f), 0.0f); }
// ---- sampling
// position outside a picture of size e -> position inside (0 clamp, 1 mirror, 2 wrap, 3 outside is transparent)
inline float2 edge_map(float2 p, float2 e, int mode) {
    if (mode == 1) { float2 m = p - 2 * e * floor(p / (2 * e)); return e - abs(m - e); }
    if (mode == 2) return p - e * floor(p / e);
    return p;
}
inline float2 tsize(texture2d<float> t) { return float2(t.get_width(), t.get_height()); }
// cubic B-spline by four bilinear taps; p in texels
inline float4 bspline(texture2d<float> t, float2 p, float2 isz) {
    float2 q = p - 0.5f, b = floor(q), f = q - b, f2 = f * f, f3 = f2 * f, o = 1 - f, o2 = o * o, o3 = o2 * o;
    float2 w0 = o3 / 6, w1 = (4 - 6 * f2 + 3 * f3) / 6, w2 = (4 - 6 * o2 + 3 * o3) / 6, w3 = f3 / 6;
    float2 g0 = w0 + w1, g1 = w2 + w3, h0 = (b - 0.5f + w1 / g0) * isz, h1 = (b + 1.5f + w3 / g1) * isz;
    return (t.sample(sLin, float2(h0.x, h0.y), level(0)) * g0.x + t.sample(sLin, float2(h1.x, h0.y), level(0)) * g1.x) * g0.y + (t.sample(sLin, float2(h0.x, h1.y), level(0)) * g0.x + t.sample(sLin, float2(h1.x, h1.y), level(0)) * g1.x) * g1.y;
}
// Catmull-Rom, 9 bilinear taps (exact at texel centres); p in texels
inline float4 catmull(texture2d<float> t, float2 p, float2 isz) {
    float2 q = p - 0.5f, b = floor(q) + 0.5f, f = p - b;
    float2 w0 = f * (-0.5f + f * (1 - 0.5f * f)), w1 = 1 + f * f * (-2.5f + 1.5f * f), w2 = f * (0.5f + f * (2 - 1.5f * f)), w3 = f * f * (-0.5f + 0.5f * f), w12 = w1 + w2;
    float2 a = (b - 1) * isz, m = (b + w2 / w12) * isz, c = (b + 2) * isz;
    float4 r = (t.sample(sLin, float2(a.x, a.y), level(0)) * w0.x + t.sample(sLin, float2(m.x, a.y), level(0)) * w12.x + t.sample(sLin, float2(c.x, a.y), level(0)) * w3.x) * w0.y;
    r += (t.sample(sLin, float2(a.x, m.y), level(0)) * w0.x + t.sample(sLin, float2(m.x, m.y), level(0)) * w12.x + t.sample(sLin, float2(c.x, m.y), level(0)) * w3.x) * w12.y;
    r += (t.sample(sLin, float2(a.x, c.y), level(0)) * w0.x + t.sample(sLin, float2(m.x, c.y), level(0)) * w12.x + t.sample(sLin, float2(c.x, c.y), level(0)) * w3.x) * w3.y;
    return r;
}
// premultiplied bicubic of code values (see bound.metal), without the faint corners
inline float4 catmull_pm(texture2d<float> t, float2 p, float2 isz) {
    float2 q = p - 0.5f, b = floor(q) + 0.5f, f = p - b;
    float2 w0 = f * (-0.5f + f * (1 - 0.5f * f)), w1 = 1 + f * f * (-2.5f + 1.5f * f), w2 = f * (0.5f + f * (2 - 1.5f * f)), w3 = f * f * (-0.5f + 0.5f * f), w12 = w1 + w2;
    float2 a = (b - 1) * isz, m = (b + w2 / w12) * isz, c = (b + 2) * isz;
    const float2 at[5] = {m, float2(m.x, a.y), float2(a.x, m.y), float2(c.x, m.y), float2(m.x, c.y)}; const float w[5] = {w12.x * w12.y, w12.x * w0.y, w0.x * w12.y, w3.x * w12.y, w12.x * w3.y};
    float4 v[5]; Taps s = taps_none(); for (int k = 0; k < 5; k++) { v[k] = t.sample(sLin, at[k], level(0)); taps_add(s, v[k], w[k]); }
    return taps_end(s, v, 5, false);
}
inline float4 bilin(texture2d<float> t, float2 p, float2 isz) { return t.sample(sLin, p * isz, level(0)); }
