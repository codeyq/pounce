#include <metal_stdlib>
using namespace metal;
// ======================================================================= Pounce color library (mirrors pn-color)
constant float3 LUMA = float3(0.2126f, 0.7152f, 0.0722f);
constant float PI2 = 6.28318530718f;

struct TF { uint kind; float k[11]; };
enum { TF_LINEAR = 0, TF_LOGLIN, TF_NLOG, TF_APPLE, TF_SYMLOG, TF_CLOG3, TF_GAMMA, TF_PIECEWISE, TF_PQ, TF_HLG, TF_DUALLOG, TF_DLOG2, TF_SAMSUNG, TF_ACESCC };

inline float3 spow(float3 v, float p) { return sign(v) * pow(abs(v), p); }
inline float3 pq_to_nits(float3 e) { float3 p = pow(max(e, 0.0f), 1.0f / 78.84375f); return 10000.0f * pow(max(p - 0.8359375f, 0.0f) / (18.8515625f - 18.6875f * p), 1.0f / 0.1593017578125f); }
inline float3 nits_to_pq(float3 n) { float3 y = pow(max(n, 0.0f) / 10000.0f, 0.1593017578125f); return pow((0.8359375f + 18.8515625f * y) / (1.0f + 18.6875f * y), 78.84375f); }
constant float HLG_A = 0.17883277f, HLG_B = 0.28466892f, HLG_C = 0.55991073f;
inline float3 hlg_inv(float3 s) { return select((exp((s - HLG_C) / HLG_A) + HLG_B) / 12.0f, s * s / 3.0f, s <= 0.5f) * float3(s > 0.0f); }
inline float3 hlg_oetf(float3 e) { e = max(e, 0.0f); return select(HLG_A * log(max(12.0f * e - HLG_B, 1e-9f)) + HLG_C, sqrt(3.0f * e), e <= 1.0f / 12.0f); }

// code value -> linear
inline float3 tf_decode(uint kind, constant float* k, float3 v) {
    switch (kind) {
        case TF_LOGLIN: return select((v - k[5]) / k[4], (exp2((v - k[3]) / k[2]) - k[1]) / k[0], v > k[7]);
        case TF_NLOG: { float3 t = v * (1023.0f / 650.0f); return select(exp((v * 1023.0f - 619.0f) / 150.0f), t * t * t - 0.0075f, v < k[1]); }
        case TF_APPLE: return select(select(float3(k[0]), sqrt(max(v, 0.0f) / k[2]) + k[0], v >= 0.0f), exp2((v - k[5]) / k[4]) - k[3], v >= k[6]);
        case TF_SYMLOG: { float3 d = (v - k[2]) / k[1]; return sign(d) * (exp2(abs(d)) - 1.0f) / k[0]; }
        case TF_CLOG3: return select(select((v - k[5]) / k[4], -(exp2((k[2] - v) / k[1]) - 1.0f) / k[0], v < k[7]), (exp2((v - k[3]) / k[1]) - 1.0f) / k[0], v > k[8]);
        case TF_GAMMA: return spow(v, k[0]);
        case TF_PIECEWISE: { float3 a = abs(v); return sign(v) * select(pow((a + k[2]) / k[1], k[0]), a / k[3], a <= k[5]); }
        case TF_PQ: return pq_to_nits(v) / k[0];
        case TF_HLG: return hlg_inv(v) / k[0];
        case TF_DUALLOG: { float3 t = exp2((v - k[1]) / k[0]); return select((t - k[3]) / k[2], (t - k[5]) / k[4], v > k[7]); }
        case TF_DLOG2: return select(select((v - k[5]) / k[4] + k[7], exp2((v - k[3]) / k[2]) * k[6], v >= k[5]), (exp2(k[0] * v) - 1.0f) / k[1], v >= k[3]);
        case TF_SAMSUNG: return select(k[4] - exp2((k[5] - v) / k[3]), exp2((v - k[2]) / k[0]) - k[1], v >= k[7]);
        case TF_ACESCC: return select((exp2(v * 17.52f - 9.72f) - 1.52587890625e-5f) * 2.0f, exp2(v * 17.52f - 9.72f), v >= -0.30136986f);
        default: return v;
    }
}
// linear -> code value
inline float3 tf_encode(uint kind, constant float* k, float3 x) {
    switch (kind) {
        case TF_LOGLIN: return select(k[4] * x + k[5], k[2] * log2(max(k[0] * x + k[1], 1e-10f)) + k[3], x > k[6]);
        case TF_NLOG: return select((150.0f * log(max(x, 1e-6f)) + 619.0f) / 1023.0f, (650.0f / 1023.0f) * spow(x + 0.0075f, 1.0f / 3.0f), x < k[0]);
        case TF_APPLE: { float3 p = x - k[0]; return select(select(float3(0), k[2] * p * p, x >= k[0]), k[4] * log2(max(x + k[3], 1e-9f)) + k[5], x >= k[1]); }
        case TF_SYMLOG: return sign(x) * k[1] * log2(1.0f + k[0] * abs(x)) + k[2];
        case TF_CLOG3: return select(select(k[4] * x + k[5], -k[1] * log2(max(1.0f - k[0] * x, 1e-9f)) + k[2], x < -k[6]), k[1] * log2(max(k[0] * x + 1.0f, 1e-9f)) + k[3], x > k[6]);
        case TF_GAMMA: return spow(x, 1.0f / k[0]);
        case TF_PIECEWISE: { float3 a = abs(x); return sign(x) * select(k[1] * pow(a, 1.0f / k[0]) - k[2], a * k[3], a <= k[4]); }
        case TF_PQ: return nits_to_pq(x * k[0]);
        case TF_HLG: return hlg_oetf(x * k[0]);
        case TF_DUALLOG: return k[0] * log2(max(select(k[2] * x + k[3], k[4] * x + k[5], x > k[6]), 1e-9f)) + k[1];
        case TF_DLOG2: return select(select(k[4] * (x - k[7]) + k[5], k[2] * log2(max(x, 1e-9f) / k[6]) + k[3], x >= k[7]), log2(max(x * k[1] + 1.0f, 1e-9f)) / k[0], x >= k[6]);
        case TF_SAMSUNG: return select(-k[3] * log2(max(k[4] - x, 1e-9f)) + k[5], k[0] * log2(max(x + k[1], 1e-9f)) + k[2], x >= k[6]);
        case TF_ACESCC: return (select(log2(1.52587890625e-5f + max(x, 0.0f) * 0.5f), log2(max(x, 1e-9f)), x >= 3.0517578125e-5f) + 9.72f) / 17.52f;
        default: return x;
    }
}

// the scale that limits of tone are given on, in every log: the code of DaVinci Intermediate of the same light (docs/research/color-spaces.md 9.4), and back
inline float3 tone_code(float3 l) { return select(l * 10.44426855f, (log2(max(l + 0.0075f, 1e-10f)) + 7.0f) * 0.07329248f, l > 0.00262409f); }
inline float3 tone_light(float3 v) { return select(v / 10.44426855f, exp2(v / 0.07329248f - 7.0f) - 0.0075f, v > 0.02740668f); }

// ----------------------------------------------------------------------- display rendering transform (pn_color::DrtParams)
struct DrtU {
    float3x3 toDisplay;       // linear node RGB -> linear display RGB
    float4 rgc;               // gamut compression scale per channel, threshold
    float4 look;              // per-channel share, path-to-white power, toe of the share, green of blues
    float4 luma;              // luminance weights of the display gamut, lead of green on the way of blues to white
    float4 ts;                // g, t1, s2, m2
    float4 clip;              // shoulder of a camera that clips: display code at `from`, slope per stop, bend, stops
    float peak; float scale; uint light; /* what `drt_convert` is given: LIGHT_… */ uint mode; /* 0 none, 1 rendering, 2 one that keeps the hue */ float hlgInvGamma; float shoulder; float from; /* light where the shoulder of a camera begins, 0: none */ float clipped; /* light at which it clips */ TF outTf;
    float4 power;             // x: power of the light before the curve (1: none), what it is about is in ts.z
    float3x3 hueOf, shown;    // mode 2: linear node RGB and linear display RGB -> cones of OKLab
};
enum { LIGHT_CODED = 0 /* whatever the encoding means by 1 */, LIGHT_DISPLAY = 1 /* 1 = 203 nits on the display */, LIGHT_HLG = 2 /* HLG scene light, 1 = its reference white */ };
// scene light -> nits, without the shoulder of a camera
inline float4 tonescale(constant DrtU& d, float4 x) { x = clamp(x, 0.0f, 1e6f); if (d.power.x != 1.0f) x = pow(x, d.power.x); float4 f = d.ts.w * pow(x / (x + d.ts.z), d.ts.x); f = f * f / (f + d.ts.y); return f * rsqrt(1.0f + d.shoulder * f * f) * 100.0f; }
// light beyond `from` -> display light 0..1 on the shoulder of a camera
inline float camera_shoulder(constant DrtU& d, float x) { float s = min(log2(x / d.from), d.clip.w); return pow(min(d.clip.x + s * (d.clip.y - d.clip.z * s), 1.0f), 2.4f); }
inline float3 tonescale_inv(constant DrtU& d, float3 nits) {
    float3 n = clamp(nits, 0.0f, d.peak * 0.99999f), h = n / 100.0f; h *= rsqrt(1.0f - d.shoulder * h * h);
    float3 f = 0.5f * (h + sqrt(h * (h + 4.0f * d.ts.y))), r = pow(f / d.ts.w, 1.0f / d.ts.x);
    float3 x = d.ts.z * r / max(1.0f - r, 1e-6f); if (d.power.x != 1.0f) x = pow(x, 1.0f / d.power.x); if (d.from <= 0.0f) return x;
    float3 up = pow(n / d.peak, 1.0f / 2.4f) - d.clip.x, s = 2.0f * up / (d.clip.y + sqrt(max(d.clip.y * d.clip.y - 4.0f * d.clip.z * up, 0.0f)));
    return select(x, d.from * exp2(s), up > 0.0f);
}
inline float3 rgc_compress(float3 d, float thr, float3 s) { float3 x = max(d - thr, 0.0f) / s; return select(d, thr + s * x / pow(1.0f + pow(x, 1.2f), 1.0f / 1.2f), d > thr); }
// linear node RGB -> linear display RGB 0..1 (1 = peak); in gamut by construction
inline float3 drt_render(constant DrtU& u, float3 lin) {
    float3 d = u.toDisplay * lin; float a = max3(d.x, d.y, d.z);
    if (a <= 0.0f) return float3(0);
    float3 n = max(1.0f - rgc_compress((a - d) / a, u.rgc.w, u.rgc.xyz), 0.0f);
    float b = saturate(n.z - max(n.x, n.y)); b *= b * b; n.y += u.look.w * b;
    float4 y = tonescale(u, float4(a * n, a)) / u.peak; float t = min(y.w, 1.0f), w = pow(t, u.look.y);
    float3 hp = n * t; hp += (t - hp) * float3(w, w + u.luma.w * b * (t * sqrt(t) - w), w);
    float3 o = mix(hp, y.xyz, u.look.x * t / max(t + u.look.z, 1e-9f));
    if (u.from > 0.0f && a > u.from) { // a camera's shoulder is brightness alone (hue and purity are those of any camera), but what has clipped in all channels is white
        float s = camera_shoulder(u, a); o *= s / t; o += (s - o) * smoothstep(0.75f, 0.98f, min3(d.x, d.y, d.z) / u.clipped);
    }
    return saturate(o);
}
// mode 2: a picture `o` with the lightness and the chroma that it has and the hue of `lin` (OKLab); where the display cannot show as much of it, less chroma
constant float3 OK_L = float3(0.2104542553f, 0.7936177850f, -0.0040720468f), OK_A = float3(1.9779984951f, -2.4285922050f, 0.4505937099f), OK_B = float3(0.0259040371f, 0.7827717662f, -0.8086757660f);
inline float3 ok_roots(float3 v) { return sign(v) * pow(abs(v), 1.0f / 3.0f); }
inline float3 hue_kept(constant DrtU& u, float3 lin, float3 o) {
    float3 p = ok_roots(u.shown * o), q = ok_roots(u.hueOf * lin); float l = dot(OK_L, p); float2 c = float2(dot(OK_A, p), dot(OK_B, p)), h = float2(dot(OK_A, q), dot(OK_B, q));
    float far = length(h); if (!(l > 1e-6f) || far <= 1e-6f * abs(dot(OK_L, q))) return o; h /= far;
    float3 k = float3(0.3963377774f, -0.1055613458f, -0.0894841775f) * h.x + float3(0.2158037573f, -0.0638541728f, -1.2914855480f) * h.y;
    float3 x = u.shown[0], y = u.shown[1], z = u.shown[2]; float3 rx = cross(y, z), ry = cross(z, x), rz = cross(x, y); float d = 1.0f / dot(x, rx);
    float3 k1 = float3(dot(rx, k), dot(ry, k), dot(rz, k)) * (3.0f * d), k2 = float3(dot(rx, k * k), dot(ry, k * k), dot(rz, k * k)) * (3.0f * d), k3 = float3(dot(rx, k * k * k), dot(ry, k * k * k), dot(rz, k * k * k)) * d;
    float cube = l * l * l, top = 1.0f / cube, lo = 0, hi = 1.5f;
    for (int i = 0; i < 20; i++) { float m = 0.5f * (lo + hi); float3 v = 1.0f + m * (k1 + m * (k2 + m * k3)); if (all(v >= 0.0f) && all(v <= top)) lo = m; else hi = m; }
    float s = length(c) / l / max(lo, 1e-9f); if (s > 0.9f) s = 0.9f + 0.1f * (1.0f - exp(-(s - 0.9f) / 0.1f)); s *= lo;
    return saturate(cube * (1.0f + s * (k1 + s * (k2 + s * k3))));
}
// display nits -> HLG scene light with the luminance-based inverse OOTF (BT.2100)
inline float3 hlg_scene(constant DrtU& u, float3 nits) { float3 e = max(nits, 0.0f) / u.peak; float y = max(dot(e, u.luma.xyz), 1e-7f); return e * pow(y, u.hlgInvGamma - 1.0f); }
// HLG scene light (1 = its reference white) -> display light (1 = 203 nits) on the nominal display of 1000 nits, gamma 1.2
inline float3 hlg_light(float3 l, float3 luma) { l *= 0.26496256f; return l * (1000.0f / 203.0f * pow(max(dot(l, luma), 1e-7f), 0.2f)); }
inline float3 hlg_light_inv(float3 l, float3 luma) { l *= 203.0f / 1000.0f; return l * (pow(max(dot(l, luma), 1e-9f), 1.0f / 1.2f - 1.0f) / 0.26496256f); }
// highlights of a picture made for `from` nits on a display of `to`: EETF of BT.2408 annex 5 on the largest component
inline float3 eetf(float3 nits, float from, float to) {
    float m = max3(nits.x, nits.y, nits.z); if (to >= from || m <= 0.0f) return nits * min(to / max(m, 1e-9f), 1.0f);
    float3 q = nits_to_pq(float3(m, to, from)); float e = q.x / q.z, mx = q.y / q.z, ks = 1.5f * mx - 0.5f; if (e <= ks) return nits;
    float t = min((e - ks) / (1.0f - ks), 1.0f), t2 = t * t, t3 = t2 * t;
    return nits * (pq_to_nits(float3(((2 * t3 - 3 * t2 + 1) * ks + (t3 - 2 * t2 + t) * (1 - ks) + (3 * t2 - 2 * t3) * mx) * q.z)).x / m);
}
// display light (HDR: 1 = 203 nits) -> display code
inline float3 display_code(constant DrtU& d, float3 l) { return d.outTf.kind == TF_HLG ? hlg_oetf(hlg_scene(d, l * 203.0f)) : tf_encode(d.outTf.kind, d.outTf.k, l); }
// display code -> display light (HDR: 1 = 203 nits), the inverse of `display_code`
inline float3 display_decode(constant DrtU& d, float3 v) {
    if (d.outTf.kind != TF_HLG) return tf_decode(d.outTf.kind, d.outTf.k, v);
    float3 e = hlg_inv(v); return e * (pow(max(dot(e, d.luma.xyz), 1e-7f), 1.0f / d.hlgInvGamma - 1.0f) * d.peak / 203.0f);
}
// linear node-space RGB that is not rendered -> encoded output RGB
inline float3 drt_convert(constant DrtU& d, float3 lin) {
    float3 l = d.toDisplay * lin;
    if (d.light == LIGHT_HLG) l = eetf(hlg_light(l, d.luma.xyz) * 203.0f, 1000.0f, d.peak) / 203.0f;
    return d.light == LIGHT_CODED ? tf_encode(d.outTf.kind, d.outTf.k, l) : display_code(d, l);
}
// linear node-space RGB -> encoded display RGB
inline float3 drt_apply(constant DrtU& d, float3 lin) {
    if (d.mode == 0) return drt_convert(d, lin);
    float3 nits = drt_render(d, lin); if (d.mode == 2) nits = hue_kept(d, lin, nits); nits *= d.peak;
    if (d.outTf.kind == TF_PQ) return nits_to_pq(nits);
    if (d.outTf.kind == TF_HLG) { float3 e = hlg_scene(d, nits); return hlg_oetf(e / max(max3(e.x, e.y, e.z), 1.0f)); } // saturated light reaches less than white
    return tf_encode(d.outTf.kind, d.outTf.k, nits / d.scale);
}
// approximate inverse of the rendering for display-referred material entering a scene-referred node: per-channel inverse tonescale
// (`fromDisplay` = inverse of toDisplay). Exact for neutrals.
inline float3 drt_inverse(constant DrtU& u, float3x3 fromDisplay, float3 displayLinear01) { return fromDisplay * tonescale_inv(u, saturate(displayLinear01) * u.peak); }

// ----------------------------------------------------------------------- LUT sampling
// `Lut::texels`: a cube over 0..1 (depth = width), or a header, shaper rows and a cube in the slices behind them
struct LutCube { uint first; uint n; float3 p; };   // first slice, side (0: no cube), position in entries (without cube: the result)
inline float4 lut_row(texture3d<float> t, uint i, uint w) { return t.read(uint3(i % w, (i / w) % w, i / (w * w))); }
inline LutCube lut_open(texture3d<float> t, float3 v) {
    uint w = t.get_width();
    if (t.get_depth() == w) return {0, w, saturate(v) * (float(w) - 1.0f)};
    float4 h = lut_row(t, 0, w); uint n = uint(h.x), rows = uint(h.y);
    if (rows > 0) {
        float3 x = clamp((v - lut_row(t, 1, w).rgb) * lut_row(t, 2, w).rgb, 0.0f, float(rows) - 1.0f), b = min(floor(x), float(rows) - 2.0f), f = x - b; uint3 i = uint3(b) + 5;
        v = float3(mix(lut_row(t, i.x, w).r, lut_row(t, i.x + 1, w).r, f.x), mix(lut_row(t, i.y, w).g, lut_row(t, i.y + 1, w).g, f.y), mix(lut_row(t, i.z, w).b, lut_row(t, i.z + 1, w).b, f.z));
    }
    if (n == 0) return {0, 0, v};
    return {uint(h.z), n, clamp((v - lut_row(t, 3, w).rgb) * lut_row(t, 4, w).rgb, 0.0f, float(n) - 1.0f)};
}
inline float3 lut3(texture3d<float> t, float3 v) { // tetrahedral
    LutCube q = lut_open(t, v); if (q.n == 0) return q.p;
    float3 p = q.p, b = min(floor(p), float(q.n) - 2.0f), f = p - b; uint3 i = uint3(b) + uint3(0, 0, q.first);
    float3 c0 = t.read(i).rgb, c1 = t.read(i + 1).rgb;
    float3 a, d; float4 w;
    if (f.x > f.y) {
        if (f.y > f.z) { a = t.read(i + uint3(1, 0, 0)).rgb; d = t.read(i + uint3(1, 1, 0)).rgb; w = float4(1 - f.x, f.x - f.y, f.y - f.z, f.z); }
        else if (f.x > f.z) { a = t.read(i + uint3(1, 0, 0)).rgb; d = t.read(i + uint3(1, 0, 1)).rgb; w = float4(1 - f.x, f.x - f.z, f.z - f.y, f.y); }
        else { a = t.read(i + uint3(0, 0, 1)).rgb; d = t.read(i + uint3(1, 0, 1)).rgb; w = float4(1 - f.z, f.z - f.x, f.x - f.y, f.y); }
    } else if (f.z > f.y) { a = t.read(i + uint3(0, 0, 1)).rgb; d = t.read(i + uint3(0, 1, 1)).rgb; w = float4(1 - f.z, f.z - f.y, f.y - f.x, f.x); }
    else if (f.z > f.x) { a = t.read(i + uint3(0, 1, 0)).rgb; d = t.read(i + uint3(0, 1, 1)).rgb; w = float4(1 - f.y, f.y - f.z, f.z - f.x, f.x); }
    else { a = t.read(i + uint3(0, 1, 0)).rgb; d = t.read(i + uint3(1, 1, 0)).rgb; w = float4(1 - f.y, f.y - f.x, f.x - f.z, f.z); }
    return c0 * w.x + a * w.y + d * w.z + c1 * w.w;
}
// baked 1D curve, N samples over 0..1, linear outside extrapolation
constant int CURVE_N = 1024;
inline float curve1(constant float* c, float x) {
    float p = x * float(CURVE_N - 1); int i = clamp(int(floor(p)), 0, CURVE_N - 2); return mix(c[i], c[i + 1], p - float(i));
}
constant int HCURVE_N = 512;
inline float curve_wrap(constant float* c, float x) { float p = fract(x) * float(HCURVE_N); int i = int(p); float f = p - float(i); return mix(c[i % HCURVE_N], c[(i + 1) % HCURVE_N], f); }
inline float curve_clamp(constant float* c, float x) { float p = saturate(x) * float(HCURVE_N - 1); int i = min(int(p), HCURVE_N - 2); return mix(c[i], c[i + 1], p - float(i)); }

// ----------------------------------------------------------------------- color models
inline float3 rgb2hsv(float3 c) {
    float4 K = float4(0.0f, -1.0f / 3.0f, 2.0f / 3.0f, -1.0f);
    float4 p = mix(float4(c.bg, K.wz), float4(c.gb, K.xy), step(c.b, c.g));
    float4 q = mix(float4(p.xyw, c.r), float4(c.r, p.yzx), step(p.x, c.r));
    float d = q.x - min(q.w, q.y);
    return float3(abs(q.z + (q.w - q.y) / (6.0f * d + 1e-10f)), d / (q.x + 1e-10f), q.x);
}
inline float3 hsv2rgb(float3 c) { float3 p = abs(fract(c.xxx + float3(1.0f, 2.0f / 3.0f, 1.0f / 3.0f)) * 6.0f - 3.0f); return c.z * mix(float3(1), saturate(p - 1.0f), c.y); }
// rotate hue around the luma axis (YIQ-like, preserves dot(c,LUMA))
inline float3 hue_rotate(float3 c, float cs, float sn) {
    float y = dot(c, LUMA); float cb = (c.b - y) * 0.5389f, cr = (c.r - y) * 0.6350f;
    float cb2 = cb * cs - cr * sn, cr2 = cb * sn + cr * cs;
    float r = y + cr2 / 0.6350f, b = y + cb2 / 0.5389f; float g = (y - LUMA.r * r - LUMA.b * b) / LUMA.g;
    return float3(r, g, b);
}

// ----------------------------------------------------------------------- blend modes (display-referred, unpremultiplied)
inline float bl_soft(float b, float s) { return s <= 0.5f ? b - (1 - 2 * s) * b * (1 - b) : b + (2 * s - 1) * ((b <= 0.25f ? ((16 * b - 12) * b + 4) * b : sqrt(max(b, 0.0f))) - b); }
inline float bl_dodge(float b, float s) { return b <= 0 ? 0 : (s >= 1 ? 1 : min(1.0f, b / (1 - s))); }
inline float bl_burn(float b, float s) { return b >= 1 ? 1 : (s <= 0 ? 0 : 1 - min(1.0f, (1 - b) / s)); }
inline float lum3(float3 c) { return dot(c, float3(0.3f, 0.59f, 0.11f)); }
inline float3 clip_color(float3 c) { float l = lum3(c), n = min3(c.r, c.g, c.b), x = max3(c.r, c.g, c.b); if (n < 0) c = l + (c - l) * l / max(l - n, 1e-6f); if (x > 1) c = l + (c - l) * (1 - l) / max(x - l, 1e-6f); return c; }
inline float3 set_lum(float3 c, float l) { return clip_color(c + (l - lum3(c))); }
inline float sat3(float3 c) { return max3(c.r, c.g, c.b) - min3(c.r, c.g, c.b); }
inline float3 set_sat(float3 c, float s) { float mn = min3(c.r, c.g, c.b), mx = max3(c.r, c.g, c.b); return mx > mn ? (c - mn) * s / (mx - mn) : float3(0); }
inline float3 blend_rgb(uint m, float3 b, float3 s) {
    switch (m) {
        case 1: return b + s;
        case 2: return b - s;
        case 3: return b * s;
        case 4: return b + s - b * s;
        case 5: return select(1 - 2 * (1 - b) * (1 - s), 2 * b * s, b < 0.5f);
        case 6: return float3(bl_soft(b.r, s.r), bl_soft(b.g, s.g), bl_soft(b.b, s.b));
        case 7: return select(1 - 2 * (1 - b) * (1 - s), 2 * b * s, s < 0.5f);
        case 8: return min(b, s);
        case 9: return max(b, s);
        case 10: return abs(b - s);
        case 11: return b + s - 2 * b * s;
        case 12: return float3(bl_dodge(b.r, s.r), bl_dodge(b.g, s.g), bl_dodge(b.b, s.b));
        case 13: return float3(bl_burn(b.r, s.r), bl_burn(b.g, s.g), bl_burn(b.b, s.b));
        case 14: return b + s - 1;
        case 15: return b + 2 * s - 1;
        case 16: return select(float3(bl_dodge(b.r, 2 * s.r - 1), bl_dodge(b.g, 2 * s.g - 1), bl_dodge(b.b, 2 * s.b - 1)), float3(bl_burn(b.r, 2 * s.r), bl_burn(b.g, 2 * s.g), bl_burn(b.b, 2 * s.b)), s < 0.5f);
        case 17: return select(max(b, 2 * s - 1), min(b, 2 * s), s < 0.5f);
        case 18: return set_lum(set_sat(s, sat3(b)), lum3(b));
        case 19: return set_lum(set_sat(b, sat3(s)), lum3(b));
        case 20: return set_lum(s, lum3(b));
        case 21: return set_lum(b, lum3(s));
        case 22: return b / max(s, 1e-4f);
        default: return s;
    }
}
// dst and result premultiplied; src straight colour with coverage a
inline float4 composite(uint mode, float4 dst, float3 src, float a) {
    if (mode == 0) return float4(dst.rgb * (1 - a) + src * a, dst.a * (1 - a) + a);
    if (mode == 23) return dst * a;                       // stencil alpha: keep what is below where this layer is opaque
    if (mode == 24) return dst * (a * saturate(dot(src, LUMA)));
    float3 b = dst.a > 1e-5f ? dst.rgb / dst.a : float3(0);
    float3 m = mix(src, blend_rgb(mode, b, src), dst.a);
    return float4(dst.rgb * (1 - a) + m * a, dst.a * (1 - a) + a);
}
