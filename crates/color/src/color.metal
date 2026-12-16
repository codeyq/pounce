#include <metal_stdlib>
using namespace metal;
// ======================================================================= Pounce color library (mirrors pn-color)
constant float3 LUMA = float3(0.2126f, 0.7152f, 0.0722f);
constant float PI2 = 6.28318530718f;

struct TF { uint kind; float k[11]; };
enum { TF_LINEAR = 0, TF_LOGLIN, TF_NLOG, TF_APPLE, TF_SYMLOG, TF_CLOG3, TF_GAMMA, TF_PIECEWISE, TF_PQ, TF_HLG, TF_DUALLOG, TF_DLOG2, TF_SAMSUNG, TF_ACESCC };

// What is asked of light is asked of numbers: an exponent ends at EXP2_MOST (EXP_MOST of e), so that the light of a code far above any picture (a log is an exponent: 10 in S-Log3 is more than
// a float holds) is 10^28 at most, and goes through every matrix, gain and power behind it. Light that comes as numbers is held by `light_held`.
constant float EXP2_MOST = 93.0f, EXP_MOST = 64.0f, LIGHT_MOST = 1e28f;
inline float3 light_exp2(float3 x) { return exp2(min(x, EXP2_MOST)); }
inline float3 light_held(float3 l, float most = LIGHT_MOST) { // the same shares of its channels
    l = clamp(l, -3.4e38f, 3.4e38f); const float m = max(max(abs(l.x), abs(l.y)), abs(l.z));
    return m > most ? l * exp2(log2(most) - log2(m)) : l; // (not most / m: one over more than 8e37 is nothing to a GPU)
}
inline float3 spow(float3 v, float p) { return sign(v) * pow(abs(v), p); }
inline float3 pq_to_nits(float3 e) { float3 p = pow(max(e, 0.0f), 1.0f / 78.84375f); return 10000.0f * pow(max(p - 0.8359375f, 0.0f) / max(18.8515625f - 18.6875f * p, 1e-4f), 1.0f / 0.1593017578125f); }
inline float3 nits_to_pq(float3 n) { float3 y = pow(max(n, 0.0f) / 10000.0f, 0.1593017578125f); return pow((0.8359375f + 18.8515625f * y) / (1.0f + 18.6875f * y), 78.84375f); }
constant float HLG_A = 0.17883277f, HLG_B = 0.28466892f, HLG_C = 0.55991073f;
inline float3 hlg_inv(float3 s) { return select((exp(min((s - HLG_C) / HLG_A, EXP_MOST)) + HLG_B) / 12.0f, s * s / 3.0f, s <= 0.5f) * float3(s > 0.0f); }
inline float3 hlg_oetf(float3 e) { e = max(e, 0.0f); return select(HLG_A * log(max(12.0f * e - HLG_B, 1e-9f)) + HLG_C, sqrt(3.0f * e), e <= 1.0f / 12.0f); }

// code value -> linear
inline float3 tf_decode(uint kind, constant float* k, float3 v) {
    switch (kind) {
        case TF_LOGLIN: return select((v - k[5]) / k[4], (light_exp2((v - k[3]) / k[2]) - k[1]) / k[0], v > k[7]);
        case TF_NLOG: { float3 t = max(v, -1e8f) * (1023.0f / 650.0f); return select(exp(min((v * 1023.0f - 619.0f) / 150.0f, EXP_MOST)), t * t * t - 0.0075f, v < k[1]); }
        case TF_APPLE: return select(select(v / k[7] + k[0], sqrt(max(v, 0.0f) / k[2]) + k[0], v >= 0.0f), light_exp2((v - k[5]) / k[4]) - k[3], v >= k[6]);
        case TF_SYMLOG: { float3 d = (v - k[2]) / k[1]; return sign(d) * (light_exp2(abs(d)) - 1.0f) / k[0]; }
        case TF_CLOG3: return select(select((v - k[5]) / k[4], -(light_exp2((k[2] - v) / k[1]) - 1.0f) / k[0], v < k[7]), (light_exp2((v - k[3]) / k[1]) - 1.0f) / k[0], v > k[8]);
        case TF_GAMMA: return spow(clamp(v, -1e10f, 1e10f), k[0]);
        case TF_PIECEWISE: { float3 a = min(abs(v), 1e10f); return sign(v) * select(pow((a + k[2]) / k[1], k[0]), a / k[3], a <= k[5]); }
        case TF_PQ: return pq_to_nits(v) / k[0];
        case TF_HLG: return hlg_inv(v) / k[0];
        case TF_DUALLOG: { float3 t = light_exp2((v - k[1]) / k[0]); return select((t - k[3]) / k[2], (t - k[5]) / k[4], v > k[7]); }
        case TF_DLOG2: return select(select((v - k[5]) / k[4] + k[7], light_exp2((v - k[3]) / k[2]) * k[6], v >= k[5]), (light_exp2(k[0] * v) - 1.0f) / k[1], v >= k[3]);
        case TF_SAMSUNG: return select(k[4] - light_exp2((k[5] - v) / k[3]), light_exp2((v - k[2]) / k[0]) - k[1], v >= k[7]);
        case TF_ACESCC: return select((exp2(v * 17.52f - 9.72f) - 1.52587890625e-5f) * 2.0f, light_exp2(v * 17.52f - 9.72f), v >= -0.30136986f);
        default: return v;
    }
}
// linear -> code value
inline float3 tf_encode(uint kind, constant float* k, float3 x) {
    switch (kind) {
        case TF_LOGLIN: return select(k[4] * x + k[5], k[2] * log2(max(k[0] * x + k[1], 1e-10f)) + k[3], x > k[6]);
        case TF_NLOG: return select((150.0f * log(max(x, 1e-6f)) + 619.0f) / 1023.0f, (650.0f / 1023.0f) * spow(x + 0.0075f, 1.0f / 3.0f), x < k[0]);
        case TF_APPLE: { float3 p = x - k[0]; return select(select(p * k[7], k[2] * p * p, x >= k[0]), k[4] * log2(max(x + k[3], 1e-9f)) + k[5], x >= k[1]); }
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
inline float3 tone_light(float3 v) { return select(v / 10.44426855f, light_exp2(v / 0.07329248f - 7.0f) - 0.0075f, v > 0.02740668f); }

// ----------------------------------------------------------------------- display rendering transform (pn_color::DrtParams)
struct DrtU {
    float3x3 toDisplay;       // linear node RGB -> linear display RGB
    float4 rgc;               // gamut compression scale per channel, threshold
    float4 look;              // per-channel share, path-to-white power, toe of the share, green of blues
    float4 luma;              // luminance weights of the display gamut, lead of green on the way of blues to white
    float4 ts;                // g, t1, s2, m2
    float4 clip;              // shoulder of a camera that clips: display code at `from`, slope per stop, bend, stops
    float peak; float scale; uint light; /* what `drt_convert` is given: LIGHT_… */ uint mode; /* 0 none, 1 rendering, 2 one that keeps the hue, 3 ACES 2.0 (`toDisplay` goes to AP1), 4 one that keeps the hue of colourful light */ float hlgInvGamma; /* with `power.y`: its share */ float shoulder; float from; /* light where the shoulder of a camera begins, 0: none */ float clipped; /* light at which it clips */ TF outTf;
    float4 power;             // x: power of the light before the curve (1: none), what it is about is in ts.z (mode 3: about 0.18); yzw: a photograph in HDR (pn_color::Above): light where it begins (0: none), display code there, slope per stop
    float3x3 hueOf, shown;    // mode 2: linear node RGB and linear display RGB -> cones of OKLab; mode 3: linear RGB of the output -> of the gamut it is limited to, and back; mode 4: linear node RGB -> linear display RGB -> cones
};
enum { LIGHT_CODED = 0 /* whatever the encoding means by 1 */, LIGHT_DISPLAY = 1 /* 1 = 203 nits on the display */, LIGHT_HLG = 2 /* HLG scene light, 1 = its reference white */, LIGHT_EXPANDED = 3 /* SDR, ts: the scales of BT.2446 A, reference white */, LIGHT_TO_SDR = 4 /* HDR for SDR, ts: peak, reference white, HLG */ };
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
// (a channel a million times as far below zero as the brightest is above it, or farther, is where a million times is: at the end of the curve)
constant float FAR_MOST = 1e6f;
inline float3 rgc_compress(float3 d, float thr, float3 s) { float3 x = max(min(d, FAR_MOST) - thr, 0.0f) / s; return select(d, thr + s * x / pow(1.0f + pow(x, 1.2f), 1.0f / 1.2f), d > thr); }
// reference gamut compression of ACES 1.3 (linear AP1)
inline float3 gamut_compress_13(float3 c) {
    const float3 thr = float3(0.815f, 0.803f, 0.880f), s = float3(0.327301877f, 0.285938029f, 0.146821458f); float a = max3(c.x, c.y, c.z); if (a == 0.0f) return c;
    float3 d = min((a - c) / abs(a), FAR_MOST), x = max(d - thr, 0.0f) / s; return a - select(d, thr + s * x / pow(1.0f + pow(x, 1.2f), 1.0f / 1.2f), d >= thr) * abs(a);
}
// pn_color::drt::per_channel_light: the light that the tone of each channel takes of `a`, at most PER_CHANNEL_LIGHT (400), as smoothly (power 6). From 4e8 on it
// is 400 to every digit; the power of more than 1e9 leaves the range of a float, and the light would be none
inline float per_channel_light(float a) { a = min(a, 4e8f); return a / pow(1.0f + pow(a / 400.0f, 6.0f), 1.0f / 6.0f); }
// linear node RGB -> linear display RGB 0..1 (1 = peak); in gamut by construction
inline float3 drt_render(constant DrtU& u, float3 lin) {
    float3 d = u.toDisplay * lin; float a = max3(d.x, d.y, d.z);
    if (a <= 0.0f) return float3(0);
    float3 n = max(1.0f - rgc_compress((a - d) / a, u.rgc.w, u.rgc.xyz), 0.0f);
    float b = saturate(n.z - max(n.x, n.y)); b *= b * b; n.y += u.look.w * b;
    float4 y = tonescale(u, float4(per_channel_light(a) * n, a)) / u.peak; float t = min(y.w, 1.0f), w = pow(t, u.look.y);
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
// mode 4 (pn_color::Vivid): the hue of light, and how colourful it is; with `sky`, by how much more it goes to white later because it is blue
inline float4 vivid_of(constant DrtU& u, float3 lin, bool sky) {
    float3 d = u.hueOf * lin; float top = max3(d.x, d.y, d.z); if (top <= 0.0f) return float4(0);
    d = max(d / top, -FAR_MOST); float3 p = ok_roots(u.shown * (0.5f * (d + sqrt(d * d + 1e-4f)))); float2 h = float2(dot(OK_A, p), dot(OK_B, p)); float c = dot(h, h), l = dot(OK_L, p);
    if (sky && h.y < 0.0f && h.y * h.y > 0.5f * c) {
        float n = rsqrt(c), x = c * n / l, b = 2.0f * smoothstep(0.86602540f, 1.0f, dot(h, float2(-0.17364818f, -0.98480775f)) * n) * smoothstep(0.02f, 0.2f, x);
        return float4(h * n, smoothstep(0.12f, 0.22f, x), b);
    }
    if (c <= 0.0144f * l * l) return float4(0); float n = rsqrt(c); return float4(h * n, smoothstep(0.12f, 0.22f, c * n / l), 0);
}
// a picture `o` with the lightness and the chroma that it has, turned to the hue `v.xy` by `v.z`; what is then outside of the display goes towards grey
inline float3 vivid_turned(constant DrtU& u, float3 o, float3 v) {
    float3 q = ok_roots(u.shown * o); float l = dot(OK_L, q); float2 c = float2(dot(OK_A, q), dot(OK_B, q)); float far = length(c); if (!(l > 1e-6f) || far <= 1e-6f * l) return o;
    float2 h = mix(c, v.xy * far, v.z); h *= far / (l * max(length(h), 1e-6f * far));
    float3 k = 1.0f + (float3(0.3963377774f, -0.1055613458f, -0.0894841775f) * h.x + float3(0.2158037573f, -0.0638541728f, -1.2914855480f) * h.y); k *= k * k;
    float3 x = u.shown[0], y = u.shown[1], z = u.shown[2], rx = cross(y, z), ry = cross(z, x), rz = cross(x, y); float d = 1.0f / dot(x, rx), grey = l * l * l;
    float3 p = float3(dot(rx, k), dot(ry, k), dot(rz, k)) * d - 1.0f;
    float f = -min3(p.x, p.y, p.z); f = f > 0.9f ? (1.0f - 0.1f * exp((0.9f - f) * 10.0f)) / f : 1.0f; f = min(f, 1.0f / max(max3(p.x, p.y, p.z) / max(1.0f / grey - 1.0f, 1e-6f), 1.0f));
    return saturate(grey * (1.0f + p * f));
}
// `drt_render` of the default look, in which colourful light keeps its hue and goes to white later. Most of a picture is neither colourful nor near the edge of the display and is
// not asked: there is no colourful light whose darkest channel is less than 0.36 below the brightest (X'Y'Z': 0.2).
// (with `sky`: no blue that counts has another brightest channel, or a darkest one that is less than 0.04 below.)
inline float3 vivid_render(constant DrtU& u, float3 lin, bool sky) {
    float3 d = u.toDisplay * lin; float a = max3(d.x, d.y, d.z);
    if (a <= 0.0f) return float3(0);
    float3 e = (a - d) / a; float4 v = float4(0); float m = max3(e.x, e.y, e.z);
    if (m > (u.luma.x > 0.0f ? 0.36f : 0.2f) || (sky && m > 0.04f && d.z == a)) v = vivid_of(u, lin, sky);
    if (m > u.rgc.w) e = rgc_compress(e, u.rgc.w, u.rgc.xyz);
    float3 n = max(1.0f - e, 0.0f);
    float b = saturate(n.z - max(n.x, n.y)); b *= b * b; n.y += u.look.w * b;
    float4 y = tonescale(u, float4(per_channel_light(a) * n, a)) / u.peak; float t = min(y.w, 1.0f), w = t * t * t; if (sky) { if (v.z + v.w > 0.0f) w *= pow(w, v.z + v.w); } else if (v.z > 0.0f) w *= pow(w, v.z);
    float3 hp = n * t; hp += (t - hp) * float3(w, w + u.luma.w * b * (sqrt(w) - w), w);
    float3 o = mix(hp, y.xyz, u.look.x * t / max(t + u.look.z, 1e-9f));
    if (u.from > 0.0f && a > u.from) { float s = camera_shoulder(u, a); o *= s / t; o += (s - o) * smoothstep(0.75f, 0.98f, min3(d.x, d.y, d.z) / u.clipped); }
    o = saturate(o); return v.z > 0.0f ? vivid_turned(u, o, float3(v.xy, v.z * (1.0f - smoothstep(0.5f, 1.0f, t)))) : o;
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
// SDR with its highlights stretched to reference white (pn_color::Expansion, on the largest component), and back
inline float3 expanded(float3 l, float3 k) {
    float m = max3(l.x, l.y, l.z) / k.z; if (m <= 0.0f || m >= 1.0f) return l;
    float y = log(1.0f + (k.x - 1.0f) * pow(m, 1.0f / 2.4f)) / log(k.x);
    float p = y < 1.077f * 0.7399f ? y / 1.077f : y < 0.99545f ? (2.7811f - sqrt(max(2.7811f * 2.7811f - 4.604f * (0.6302f + y), 0.0f))) / 2.302f : 2.0f * y - 1.0f;
    return l * (pow((exp(log(k.y) * p) - 1.0f) / (k.y - 1.0f), 2.4f) / m);
}
inline float3 expanded_inv(float3 l, float3 k) {
    float m = max3(l.x, l.y, l.z) / k.z; if (m <= 0.0f || m >= 1.0f) return l;
    float p = log(1.0f + (k.y - 1.0f) * pow(m, 1.0f / 2.4f)) / log(k.y);
    float y = p < 0.7399f ? 1.077f * p : p < 0.9909f ? (-1.151f * p + 2.7811f) * p - 0.6302f : 0.5f * p + 0.5f;
    return l * (pow((exp(log(k.x) * y) - 1.0f) / (k.x - 1.0f), 2.4f) / m);
}
// light of HDR -> light of SDR (1 = its white): reference white where that of SDR is, what is above it by the EETF of BT.2408
inline float3 to_sdr(float3 l, constant DrtU& d) { if (d.ts.z > 0.0f) l = hlg_light(l, d.luma.xyz); return eetf(max(l, 0.0f) * d.ts.y, d.ts.x, 100.0f) / 100.0f; }
inline float3 to_sdr_inv(float3 l, constant DrtU& d) {
    l *= 100.0f; float m = max3(l.x, l.y, l.z); if (m <= 0.0f) return l;
    float lo = min(m, d.ts.x), hi = d.ts.x; // (the curve rises; above its end there is nothing)
    for (int i = 0; i < 24; i++) { float c = 0.5f * (lo + hi); if (eetf(float3(c), d.ts.x, 100.0f).x < m) lo = c; else hi = c; }
    l *= hi / m / d.ts.y; return d.ts.z > 0.0f ? hlg_light_inv(l, d.luma.xyz) : l;
}
// linear node-space RGB that is not rendered -> encoded output RGB
inline float3 drt_convert(constant DrtU& d, float3 lin) {
    float3 l = d.toDisplay * light_held(lin);
    if (d.light == LIGHT_HLG) l = eetf(hlg_light(l, d.luma.xyz) * 203.0f, 1000.0f, d.peak) / 203.0f;
    if (d.light == LIGHT_EXPANDED) l = expanded(l, d.ts.xyz);
    if (d.light == LIGHT_DISPLAY && d.power.y > 0.0f) { float m = max3(l.x, l.y, l.z); if (m > 1.0f) l *= min(pow(m, d.hlgInvGamma), 1000.0f / 203.0f) / m; } // a photograph: its share of what lies above white
    if (d.light == LIGHT_TO_SDR) return tf_encode(d.outTf.kind, d.outTf.k, to_sdr(l, d));
    return d.light == LIGHT_CODED ? tf_encode(d.outTf.kind, d.outTf.k, l) : display_code(d, l);
}
// how many times as much light a photograph has on an HDR display as on one of SDR (pn_color::Above::gain)
inline float above_white(constant DrtU& u, float3 lin) {
    float3 d = u.toDisplay * lin; float a = max3(d.x, d.y, d.z); if (a <= u.power.y) return 1.0f;
    float sdr = u.from > 0.0f && a > u.from ? camera_shoulder(u, a) : min(tonescale(u, float4(a)).x / u.peak, 1.0f);
    return min(pow(max(pow(u.power.z + u.power.w * log2(a / u.power.y), 2.4f) / sdr, 1.0f), u.hlgInvGamma), 1000.0f / 203.0f / sdr);
}
// linear node-space RGB -> encoded display RGB
inline float3 drt_apply(constant DrtU& d, float3 lin) {
    if (d.mode == 0) return drt_convert(d, lin);
    lin = light_held(lin);
    float3 nits = drt_render(d, lin); if (d.mode == 2) nits = hue_kept(d, lin, nits); nits *= d.power.y > 0.0f ? d.scale * above_white(d, lin) : d.peak;
    if (d.outTf.kind == TF_PQ) return nits_to_pq(nits);
    if (d.outTf.kind == TF_HLG) { float3 e = hlg_scene(d, nits); return hlg_oetf(e / max(max3(e.x, e.y, e.z), 1.0f)); } // saturated light reaches less than white
    return tf_encode(d.outTf.kind, d.outTf.k, nits / d.scale);
}
// the same of mode 4, in programs of their own: what others render by does not carry it along
inline float3 vivid_apply(constant DrtU& d, float3 lin, bool sky = false) {
    lin = light_held(lin);
    float3 nits = vivid_render(d, lin, sky) * (d.power.y > 0.0f ? d.scale * above_white(d, lin) : d.peak);
    if (d.outTf.kind == TF_PQ) return nits_to_pq(nits);
    if (d.outTf.kind == TF_HLG) { float3 e = hlg_scene(d, nits); return hlg_oetf(e / max(max3(e.x, e.y, e.z), 1.0f)); }
    return tf_encode(d.outTf.kind, d.outTf.k, nits / d.scale);
}
// approximate inverse of the rendering for display-referred material entering a scene-referred node: per-channel inverse tonescale
// (`fromDisplay` = inverse of toDisplay). Exact for neutrals.
inline float3 drt_inverse(constant DrtU& u, float3x3 fromDisplay, float3 displayLinear01) { return fromDisplay * tonescale_inv(u, saturate(displayLinear01) * u.peak); }

// ----------------------------------------------------------------------- the output transform of ACES 2.0 (pn_color::aces2), T: `Aces2::rows`
constant uint ACES_HUES = 360, ACES_DEG = 16, ACES_CUSPS = 376;
inline float4 aces_row(constant float* T, uint i) { return float4(T[4 * i], T[4 * i + 1], T[4 * i + 2], T[4 * i + 3]); }
inline float3 aces_mul(constant float* T, uint i, float3 v) { return float3(dot(aces_row(T, i).xyz, v), dot(aces_row(T, i + 1).xyz, v), dot(aces_row(T, i + 2).xyz, v)); }
inline float3 aces_cone(float fl, float3 v) { float3 x = pow(fl * 0.01f * abs(v), 0.42f); return sign(v) * 400.0f * x / (27.13f + x); }
inline float3 aces_cone_inv(float fl, float3 v) { float3 a = min(abs(v), 399.9f); return sign(v) * (100.0f / fl) * pow(27.13f * a / (400.0f - a), 1.0f / 0.42f); }
// light -> what a neutral as bright gives the cones, colourfulness, hue (cos, sin, degrees)
struct AcesSeen { float p, m; float2 dir; float h; };
inline AcesSeen aces_seen(constant float* T, uint cones, float3 rgb) {
    float4 k = aces_row(T, 3); float3 c = aces_cone(k.z, aces_mul(T, cones, rgb)); float2 ab = float2(c.x - 12.0f / 11.0f * c.y + c.z / 11.0f, (c.x + c.y - 2.0f * c.z) / 9.0f);
    float len = length(ab), h = atan2(ab.y, ab.x) * (180.0f / M_PI_F); if (h < 0) h += 360.0f;
    return {max(2.0f * c.x + c.y + 0.05f * c.z, 0.0f) / 3.05f, 43.0f * 0.9f * len, len > 0 ? ab / len : float2(1, 0), h >= 360.0f ? 0.0f : h};
}
inline float3 aces_light(constant float* T, uint back, AcesSeen s) {
    float2 ab = s.dir * (s.m / (43.0f * 0.9f)); float b = 460.0f * 3.05f * s.p;
    float3 v = float3(b + 451.0f * ab.x + 288.0f * ab.y, b - 891.0f * ab.x - 261.0f * ab.y, b - 220.0f * ab.x - 6300.0f * ab.y) / 1403.0f;
    return aces_mul(T, back, aces_cone_inv(aces_row(T, 3).z, v));
}
constant float ACES_CZ = 0.59f * 1.92721359549996f;
inline float aces_meets(float at, float slope, float power, float j, float m, float of) { return of * pow(max(at / of, 0.0f), power) * m / (j - slope * m); }
inline float aces_toe(float x, float limit, float k1, float k2) {
    if (x > limit) return x; k2 = max(k2, 0.001f); k1 = sqrt(k1 * k1 + k2 * k2); float k3 = (limit + k1) / (limit + k2), b = k3 * x - k1; return 0.5f * (b + sqrt(b * b + 4.0f * k2 * k3 * x));
}
inline float aces_toe_inv(float x, float limit, float k1, float k2) { if (x > limit) return x; k2 = max(k2, 0.001f); k1 = sqrt(k1 * k1 + k2 * k2); return (x * x + k1 * x) / ((limit + k1) / (limit + k2) * (x + k2)); }
// what is known of a hue: how far AP1 reaches, the cusp (lightness, colourfulness) and the bend above it
struct AcesHue { float reach, j, m, upper; };
inline AcesHue aces_hue(constant float* T, float h) {
    uint d = min(uint(h), ACES_HUES - 1); float4 deg = aces_row(T, ACES_DEG + d); uint i = uint(deg.z);
    for (int k = 0; k < 4 && i + 1 < ACES_HUES && T[4 * (ACES_CUSPS + i + 1)] <= h; k++) i++;
    float4 a = aces_row(T, ACES_CUSPS + i), b = aces_row(T, ACES_CUSPS + i + 1); float3 c = mix(a.yzw, b.yzw, saturate((h - a.x) / (b.x - a.x)));
    return {mix(deg.x, deg.y, h - float(d)), c.x, c.y, c.z};
}
inline float aces_axis(float j, float m, float focus, float gain, float jmax) {
    float a = m / (focus * gain), b = j < focus ? 1.0f - m / gain : -(1.0f + m / gain + jmax * m / (focus * gain)), c = j < focus ? -j : jmax * m / gain + j, root = sqrt(max(b * b - 4.0f * a * c, 0.0f));
    return 2.0f * c / (j < focus ? -b - root : -b + root);
}
inline float aces_gain(constant float* T, float j, float cusp) {
    float4 q = aces_row(T, 0); float from = mix(cusp, q.x, 0.3f), g = j > from ? log10((q.x - from) / max(q.x - j, 1e-4f)) : 0.0f; return q.w * (1.0f + g * g);
}
// along the line through a colour (of `gain`) into the gamut, or back out of it; lightness, colourfulness
inline float2 aces_moved(constant float* T, float j, float m, AcesHue H, float gain, bool back) {
    float4 q = aces_row(T, 0); float focus = mix(H.j, q.y, min(1.0f, 1.3f - H.j / q.x));
    float at = aces_axis(j, m, focus, gain, q.x), slope = (at < focus ? at : q.x - at) * (at - focus) / (focus * gain), of = aces_axis(H.j, H.m, focus, gain, q.x);
    float lo = aces_meets(at, slope, q.z, H.j, H.m, of), hi = aces_meets(q.x - at, -slope, H.upper, q.x - H.j, H.m, q.x - of), s = 0.12f * H.m, x = max(s - abs(lo - hi), 0.0f) / s;
    float edge = min(lo, hi) - x * x * x * s / 6.0f; if (edge <= 0.0f) return float2(j, 0);
    float reach = aces_meets(at, slope, 1.0f / ACES_CZ, q.x, H.reach, q.x), share = max(edge / reach, 0.75f), from = share * edge;
    // (the scale k of the curve, all / (all / (edge - from) - 1), written so that nothing is divided by what is left between two numbers that are nearly one: where the edge of the display comes
    // to the reach of AP1 both differences are nothing to a float, and 0 / 0 was a black pixel in bright blue)
    if (m > from && share < 1.0f) {
        const float x = m - from, k = (reach - from) * (share > 0.75f ? edge / reach : 0.25f * edge / (reach - edge));
        m = from + (back ? x / (1.0f - min(x / max(k, 1e-20f), 0.999f)) : x * (k / max(k + x, 1e-20f)));
    }
    return float2(at + m * slope, m);
}
inline float aces_norm(constant float* T, float2 d) {
    float c = d.x, s = d.y, c2 = 2 * c * c - 1, s2 = 2 * s * c, c3 = c * (4 * c * c - 3), s3 = s * (3 - 4 * s * s);
    return (11.34072f * c + 16.46899f * c2 + 7.88380f * c3 + 14.66441f * s - 6.37224f * s2 + 9.19364f * s3 + 77.12896f) * T[7];
}
// linear node RGB -> linear display RGB 0..1 (1 = peak)
inline float3 aces2_render(constant DrtU& u, constant float* T, float3 lin) {
    float4 q = aces_row(T, 0), ch = aces_row(T, 1), ts = aces_row(T, 2), k = aces_row(T, 3);
    AcesSeen s = aces_seen(T, 4, clamp(u.toDisplay * lin, 0.0f, k.x)); if (s.p <= 0.0f) return float3(0);
    // the tone scale: what a neutral as bright becomes
    float y = aces_cone_inv(k.z, float3(s.p)).x * 0.01f; if (u.power.x != 1.0f) y = 0.18f * pow(y / 0.18f, u.power.x);
    float f = ts.w * pow(y / (y + ts.z), ts.x); f = f * f / (f + ts.y); float p = aces_cone(k.z, float3(f * 100.0f)).x, j = 100.0f * pow(p / k.w, ACES_CZ);
    AcesHue H = aces_hue(T, s.h);
    if (s.m > 0.0f && p > 0.0f && j <= q.x) {
        float norm = aces_norm(T, s.dir), n = j / q.x, rest = max(1.0f - n, 0.0f), top = k.w * pow(q.x * 0.01f, 1.0f / ACES_CZ), limit = p / top * H.reach / norm;
        float m = s.m * (p / s.p) / norm; m = limit - aces_toe(limit - m, limit - 0.001f, rest * ch.y, sqrt(n * n + ch.z)); m = max(aces_toe(m, limit, n * ch.x, rest) * norm, 0.0f);
        float2 o = aces_moved(T, j, m, H, aces_gain(T, j, H.j), false); j = o.x; s.m = o.y; p = k.w * pow(max(j, 0.0f) * 0.01f, 1.0f / ACES_CZ);
    } else s.m = 0;
    s.p = p; return saturate(u.shown * (clamp(aces_light(T, 7, s), 0.0f, k.y) / k.y));
}
// linear display RGB 0..1 -> linear AP1 that is rendered as it
inline float3 aces2_unrender(constant DrtU& u, constant float* T, float3 shown) {
    float4 q = aces_row(T, 0), ch = aces_row(T, 1), ts = aces_row(T, 2), k = aces_row(T, 3);
    AcesSeen s = aces_seen(T, 10, clamp(u.hueOf * shown, 0.0f, 1.0f) * k.y); if (s.p <= 0.0f) return float3(0);
    float j = 100.0f * pow(s.p / k.w, ACES_CZ); AcesHue H = aces_hue(T, s.h);
    if (s.m > 0.0f && j <= q.x) {
        float from = j, bend = mix(H.j, q.x, 0.3f); float2 o = float2(j, s.m);
        for (int i = 0; i < 16; i++) { o = aces_moved(T, j, s.m, H, aces_gain(T, from, H.j), true); if (abs(o.x - from) < 1e-4f || (from <= bend && o.x <= bend)) break; from = o.x; }
        j = o.x; s.m = o.y;
    }
    float p = k.w * pow(max(j, 0.0f) * 0.01f, 1.0f / ACES_CZ), v = clamp(aces_cone_inv(k.z, float3(p)).x * 0.01f, 0.0f, k.y * 0.99999f), h = 0.5f * (v + sqrt(v * (4.0f * ts.y + v)));
    float y = h > 0.0f ? ts.z / (pow(ts.w / h, 1.0f / ts.x) - 1.0f) : 0.0f; if (u.power.x != 1.0f) y = 0.18f * pow(y / 0.18f, 1.0f / u.power.x);
    s.p = aces_cone(k.z, float3(y * 100.0f)).x;
    if (s.m > 0.0f && p > 0.0f) {
        float norm = aces_norm(T, s.dir), n = j / q.x, rest = max(1.0f - n, 0.0f), limit = p / (k.w * pow(q.x * 0.01f, 1.0f / ACES_CZ)) * H.reach / norm;
        float m = aces_toe_inv(s.m / norm, limit, n * ch.x, rest); m = limit - aces_toe_inv(limit - m, limit - 0.001f, rest * ch.y, sqrt(n * n + ch.z)); s.m = max(m * norm * (s.p / p), 0.0f);
    }
    return aces_light(T, 13, s);
}
// linear node-space RGB -> encoded display RGB
inline float3 aces2_apply(constant DrtU& d, constant float* T, float3 lin) {
    if (d.mode != 3) return drt_apply(d, lin);
    float3 nits = aces2_render(d, T, light_held(lin)) * d.peak;
    if (d.outTf.kind == TF_PQ) return nits_to_pq(nits);
    if (d.outTf.kind == TF_HLG) { float3 e = hlg_scene(d, nits); return hlg_oetf(e / max(max3(e.x, e.y, e.z), 1.0f)); }
    return tf_encode(d.outTf.kind, d.outTf.k, nits / d.scale);
}
// `drt_inverse` of every rendering (`fromDisplay`: AP1 -> where it goes)
inline float3 aces2_inverse(constant DrtU& u, constant float* T, float3x3 fromDisplay, float3 shown) { return u.mode == 3 ? fromDisplay * aces2_unrender(u, T, saturate(shown)) : drt_inverse(u, fromDisplay, shown); }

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
    float p = x * float(CURVE_N - 1); int i = clamp(int(floor(p)), 0, CURVE_N - 2); float2 v = float2(*reinterpret_cast<constant packed_float2*>(c + i)); return mix(v.x, v.y, p - float(i));
}
constant int HCURVE_N = 512;
// (after its last value stands the first one again)
inline float curve_wrap(constant float* c, float x) { float p = fract(x) * float(HCURVE_N); int i = int(p); float2 v = float2(*reinterpret_cast<constant packed_float2*>(c + (i & (HCURVE_N - 1)))); return mix(v.x, v.y, p - float(i)); }
inline float curve_clamp(constant float* c, float x) { float p = saturate(x) * float(HCURVE_N - 1); int i = min(int(p), HCURVE_N - 2); float2 v = float2(*reinterpret_cast<constant packed_float2*>(c + i)); return mix(v.x, v.y, p - float(i)); }

// ----------------------------------------------------------------------- color models
inline float3 rgb2hsv(float3 c) {
    float4 p = c.g >= c.b ? float4(c.g, c.b, 0.0f, -1.0f / 3.0f) : float4(c.b, c.g, -1.0f, 2.0f / 3.0f);
    float4 q = c.r >= p.x ? float4(c.r, p.y, p.z, p.x) : float4(p.x, p.y, p.w, c.r);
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
