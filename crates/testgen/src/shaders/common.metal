#include <metal_stdlib>
using namespace metal;
// ======================================================================= shared by every scene
constant float PI = 3.14159265358979f;
constant float TAU = 6.28318530717959f;
#define KEYS 5
struct FrameU {
    float4 res;        // w, h, 1/w, 1/h of the full frame
    uint4 tile;        // x0, y0, spp, seed
    float4 time;       // shutter-open scene time, shutter length (scene seconds), frame index, duration
    float4 misc;       // cat-eye, firefly clamp, filter radius, pixel angle (rad)
    float4 cam[KEYS * 4]; // per shutter key: pos|focus, right|tanx, up|aperture radius, fwd|tany
    float4 p[32];      // scene parameters
};
constexpr sampler sLinC(filter::linear, mip_filter::linear, address::clamp_to_edge, coord::normalized);
constexpr sampler sLinR(filter::linear, mip_filter::linear, address::repeat, coord::normalized);
constexpr sampler sPtC(filter::nearest, address::clamp_to_edge, coord::normalized);

// ----------------------------------------------------------------------- random numbers
inline uint hash_u(uint x) { x ^= x >> 16; x *= 0x7feb352du; x ^= x >> 15; x *= 0x846ca68bu; x ^= x >> 16; return x; }
inline uint hash_u2(uint2 v) { return hash_u(v.x * 0x8da6b343u ^ hash_u(v.y * 0xd8163841u + 0x9E3779B9u)); }
inline uint hash_u3(uint3 v) { return hash_u(v.x * 0x8da6b343u ^ hash_u(v.y * 0xd8163841u + hash_u(v.z + 0x9E3779B9u))); }
inline uint3 pcg3d(uint3 v) { v = v * 1664525u + 1013904223u; v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y; v ^= v >> 16u; v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y; return v; }
inline float u01(uint h) { return float(h >> 8) * (1.0f / 16777216.0f); }
inline float3 u013(uint3 h) { return float3(h >> 8) * (1.0f / 16777216.0f); }
inline float hash1i(int x) { return u01(hash_u(uint(x))); }
inline float hash2i(int2 p) { return u01(hash_u2(uint2(p))); }
inline float3 hash3i(int2 p, uint s) { return u013(pcg3d(uint3(uint2(p), s))); }
inline float3 hash33i(int3 p) { return u013(pcg3d(uint3(p))); }
// Owen-scrambled Sobol (0,2) pairs
inline uint lk(uint x, uint seed) { x += seed; x ^= x * 0x6c50b47cu; x ^= x * 0xb82f1e52u; x ^= x * 0xc7afe638u; x ^= x * 0x8d22f6e6u; return x; }
inline uint owen(uint x, uint seed) { return reverse_bits(lk(reverse_bits(x), seed)); }
inline uint sobol1(uint i) { uint r = 0; for (uint v = 1u << 31; i != 0; i >>= 1, v ^= v >> 1) if (i & 1) r ^= v; return r; }
inline float2 sobol2(uint i, uint seed) {
    i = owen(i, seed);
    uint x = owen(reverse_bits(i), hash_u(seed ^ 0x51633e2du)), y = owen(sobol1(i), hash_u(seed ^ 0x68bc21ebu));
    return float2(x >> 8, y >> 8) * (1.0f / 16777216.0f);
}
// per-sample context
struct Ctx { uint idx, seed, dim, spp; float t; float pixAngle; float2 ndc; };
inline float2 ld2(thread Ctx& c) { c.dim++; return sobol2(c.idx, hash_u(c.seed + c.dim * 0x9E3779B9u)); }
inline float ld1(thread Ctx& c) { return ld2(c).x; }
inline float wn1(thread Ctx& c) { c.dim++; return u01(hash_u(c.seed + c.idx * 0x9E3779B9u + hash_u(c.dim * 0x85ebca6bu))); }

// ----------------------------------------------------------------------- mapping helpers
inline float2 disc(float2 u) {
    float2 o = 2 * u - 1; if (o.x == 0 && o.y == 0) return float2(0);
    float r, th; if (abs(o.x) > abs(o.y)) { r = o.x; th = (PI / 4) * (o.y / o.x); } else { r = o.y; th = (PI / 2) - (PI / 4) * (o.x / o.y); }
    return r * float2(cos(th), sin(th));
}
inline void onb(float3 n, thread float3& t, thread float3& b) {
    float s = n.z >= 0 ? 1.0f : -1.0f, a = -1.0f / (s + n.z), k = n.x * n.y * a;
    t = float3(1 + s * n.x * n.x * a, s * k, -s * n.x); b = float3(k, s + n.y * n.y * a, -n.y);
}
inline float3 to_world(float3 v, float3 n) { float3 t, b; onb(n, t, b); return t * v.x + b * v.y + n * v.z; }
inline float3 cos_hemi(float3 n, float2 u) { float2 d = disc(u); return to_world(float3(d, sqrt(max(0.0f, 1 - dot(d, d)))), n); }
inline float3 uniform_sphere(float2 u) { float z = 1 - 2 * u.x, r = sqrt(max(0.0f, 1 - z * z)), a = TAU * u.y; return float3(r * cos(a), r * sin(a), z); }
inline float3 cone_dir(float3 axis, float cosMax, float2 u) { float c = 1 - u.x * (1 - cosMax), s = sqrt(max(0.0f, 1 - c * c)), a = TAU * u.y; return to_world(float3(s * cos(a), s * sin(a), c), axis); }
inline float sq(float x) { return x * x; }
inline float2 rot2(float2 p, float a) { float c = cos(a), s = sin(a); return float2(c * p.x - s * p.y, s * p.x + c * p.y); }
inline float remap(float x, float a, float b, float c, float d) { return c + (d - c) * saturate((x - a) / (b - a)); }
inline float smin(float a, float b, float k) { float h = saturate(0.5f + 0.5f * (b - a) / k); return mix(b, a, h) - k * h * (1 - h); }
inline float smax(float a, float b, float k) { return -smin(-a, -b, k); }

// ----------------------------------------------------------------------- colour
// constants measured in sRGB/Rec.709 primaries are converted into the rendering space (linear Rec.2020)
constant float3x3 REC709_TO_2020 = float3x3(float3(0.6274039f, 0.0690973f, 0.0163914f), float3(0.3292830f, 0.9195404f, 0.0880133f), float3(0.0433131f, 0.0113623f, 0.8955953f));
inline float3 lin709(float3 c) { return REC709_TO_2020 * c; }
inline float3 srgb_dec(float3 c) { return select(pow((c + 0.055f) / 1.055f, 2.4f), c / 12.92f, c <= 0.04045f); }
inline float3 srgb(float r, float g, float b) { return REC709_TO_2020 * srgb_dec(float3(r, g, b) / 255.0f); }
inline float3 hex(uint h) { return srgb(float((h >> 16) & 255), float((h >> 8) & 255), float(h & 255)); }
constant float3 LUMA2020 = float3(0.2627f, 0.6780f, 0.0593f);
inline float luma(float3 c) { return dot(c, LUMA2020); }
// Planckian-like illuminant tint in Rec.2020 relative to D65 (Kang approximation through xy), luminance 1
inline float3 blackbody(float k) {
    float t = 1e3f / k;
    float x = k < 4000.0f ? -0.2661239f * t * t * t - 0.2343589f * t * t + 0.8776956f * t + 0.179910f : -3.0258469f * t * t * t + 2.1070379f * t * t + 0.2226347f * t + 0.240390f;
    float y = k < 2222.0f ? -1.1063814f * x * x * x - 1.34811020f * x * x + 2.18555832f * x - 0.20219683f : k < 4000.0f ? -0.9549476f * x * x * x - 1.37418593f * x * x + 2.09137015f * x - 0.16748867f : 3.0817580f * x * x * x - 5.87338670f * x * x + 3.75112997f * x - 0.37001483f;
    float3 X = float3(x / y, 1, (1 - x - y) / y);
    float3 c = float3(dot(X, float3(1.7166512f, -0.3556708f, -0.2533663f)), dot(X, float3(-0.6666844f, 1.6164812f, 0.0157685f)), dot(X, float3(0.0176399f, -0.0427706f, 0.9421031f)));
    return max(c, 0.0f);
}

// ----------------------------------------------------------------------- procedural noise (integer lattice, no precision loss far from the origin)
inline float quint(float t) { return t * t * t * (t * (t * 6 - 15) + 10); }
inline float2 quint(float2 t) { return t * t * t * (t * (t * 6 - 15) + 10); }
inline float3 quint(float3 t) { return t * t * t * (t * (t * 6 - 15) + 10); }
inline float2 grad2(int2 p, uint s) { float a = u01(hash_u3(uint3(uint2(p), s))) * TAU; return float2(cos(a), sin(a)); }
inline float gnoise(float2 p, uint s = 0) {
    int2 i = int2(floor(p)); float2 f = p - floor(p), u = quint(f);
    float a = dot(grad2(i, s), f), b = dot(grad2(i + int2(1, 0), s), f - float2(1, 0)), c = dot(grad2(i + int2(0, 1), s), f - float2(0, 1)), d = dot(grad2(i + 1, s), f - 1);
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y) * 1.41f;
}
inline float vnoise(float2 p, uint s = 0) {
    int2 i = int2(floor(p)); float2 f = p - floor(p), u = f * f * (3 - 2 * f);
    float a = u01(hash_u3(uint3(uint2(i), s))), b = u01(hash_u3(uint3(uint2(i + int2(1, 0)), s))), c = u01(hash_u3(uint3(uint2(i + int2(0, 1)), s))), d = u01(hash_u3(uint3(uint2(i + 1), s)));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}
inline float3 grad3(int3 p) { float3 h = hash33i(p) * 2 - 1; return h; }
inline float gnoise3(float3 p) {
    int3 i = int3(floor(p)); float3 f = p - floor(p), u = quint(f);
    float n000 = dot(grad3(i), f), n100 = dot(grad3(i + int3(1, 0, 0)), f - float3(1, 0, 0)), n010 = dot(grad3(i + int3(0, 1, 0)), f - float3(0, 1, 0)), n110 = dot(grad3(i + int3(1, 1, 0)), f - float3(1, 1, 0));
    float n001 = dot(grad3(i + int3(0, 0, 1)), f - float3(0, 0, 1)), n101 = dot(grad3(i + int3(1, 0, 1)), f - float3(1, 0, 1)), n011 = dot(grad3(i + int3(0, 1, 1)), f - float3(0, 1, 1)), n111 = dot(grad3(i + 1), f - 1);
    return mix(mix(mix(n000, n100, u.x), mix(n010, n110, u.x), u.y), mix(mix(n001, n101, u.x), mix(n011, n111, u.x), u.y), u.z) * 1.15f;
}
inline float vnoise3(float3 p) {
    int3 i = int3(floor(p)); float3 f = p - floor(p), u = f * f * (3 - 2 * f);
    #define H3(a, b, c) u01(hash_u3(uint3(i + int3(a, b, c))))
    return mix(mix(mix(H3(0, 0, 0), H3(1, 0, 0), u.x), mix(H3(0, 1, 0), H3(1, 1, 0), u.x), u.y), mix(mix(H3(0, 0, 1), H3(1, 0, 1), u.x), mix(H3(0, 1, 1), H3(1, 1, 1), u.x), u.y), u.z);
    #undef H3
}
constant float2x2 ROT2 = float2x2(float2(0.8f, 0.6f), float2(-0.6f, 0.8f));
inline float fbm(float2 p, int oct, uint s = 0) { float a = 0.5f, r = 0; for (int i = 0; i < oct; i++) { r += a * gnoise(p, s + uint(i) * 131u); p = ROT2 * p * 2.03f + 17.3f; a *= 0.5f; } return r; }
inline float ridged(float2 p, int oct, uint s = 0) { float a = 0.5f, r = 0, w = 1; for (int i = 0; i < oct; i++) { float n = 1 - abs(gnoise(p, s + uint(i) * 177u)); n *= n * w; w = saturate(n * 1.8f); r += a * n; p = ROT2 * p * 2.03f + 5.7f; a *= 0.5f; } return r; }
inline float fbm3(float3 p, int oct) { float a = 0.5f, r = 0; for (int i = 0; i < oct; i++) { r += a * gnoise3(p); p = p.yzx * 2.03f + 7.1f; a *= 0.5f; } return r; }
// F1, F2 and cell id
struct Worley { float f1, f2; int2 id; float2 d; };
inline Worley worley(float2 p, uint s = 0) {
    int2 i = int2(floor(p)); float2 f = p - floor(p); Worley w; w.f1 = 9; w.f2 = 9; w.id = i; w.d = float2(0);
    for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) { int2 c = int2(x, y); float2 o = float2(c) + hash3i(i + c, s).xy - f; float d = dot(o, o); if (d < w.f1) { w.f2 = w.f1; w.f1 = d; w.id = i + c; w.d = o; } else if (d < w.f2) w.f2 = d; }
    w.f1 = sqrt(w.f1); w.f2 = sqrt(w.f2); return w;
}
inline float worley3(float3 p, int period) {
    int3 i = int3(floor(p)); float3 f = p - floor(p); float m = 9;
    for (int z = -1; z <= 1; z++) for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) { int3 c = int3(x, y, z); int3 q = i + c; q = ((q % period) + period) % period; float3 o = float3(c) + hash33i(q + 1000) - f; m = min(m, dot(o, o)); }
    return sqrt(m);
}

// ----------------------------------------------------------------------- camera
struct Ray { float3 o, d; };
inline Ray camera_ray(constant FrameU& U, float2 px, float2 lens, float s01, thread float& w) {
    float k = s01 * float(KEYS - 1); uint a = min(uint(k), uint(KEYS - 2)); float f = k - float(a);
    float4 pos = mix(U.cam[a * 4], U.cam[a * 4 + 4], f), rgt = mix(U.cam[a * 4 + 1], U.cam[a * 4 + 5], f), up = mix(U.cam[a * 4 + 2], U.cam[a * 4 + 6], f), fw = mix(U.cam[a * 4 + 3], U.cam[a * 4 + 7], f);
    float2 n = (px * U.res.zw * 2 - 1) * float2(1, -1);
    float3 d = normalize(fw.xyz) + normalize(rgt.xyz) * (n.x * rgt.w) + normalize(up.xyz) * (n.y * fw.w);
    Ray r; r.o = pos.xyz; w = 1;
    if (up.w > 0) {
        float2 asp = U.res.xy / max(U.res.x, U.res.y);
        float2 c = lens + n * asp * U.misc.x; // optical vignetting: the exit pupil is clipped towards the corners
        if (U.misc.x > 0 && dot(c, c) > sq(1.0f + 0.25f * U.misc.x)) w = 0;
        float3 fp = r.o + d * pos.w; // d has unit forward component: plane of focus
        r.o += (normalize(rgt.xyz) * lens.x + normalize(up.xyz) * lens.y) * up.w;
        d = fp - r.o;
    }
    r.d = normalize(d); return r;
}

// ----------------------------------------------------------------------- microfacet BRDF
inline float D_ggx(float nh, float a) { float a2 = a * a, d = nh * nh * (a2 - 1) + 1; return a2 / max(PI * d * d, 1e-9f); }
inline float V_smith(float nv, float nl, float a) { float a2 = a * a; return 0.5f / max(nl * sqrt(nv * nv * (1 - a2) + a2) + nv * sqrt(nl * nl * (1 - a2) + a2), 1e-6f); }
inline float3 F_schlick(float3 f0, float vh) { return f0 + (1 - f0) * pow(saturate(1 - vh), 5.0f); }
inline float fresnel_diel(float c, float eta) { // c = cos incident, eta = n2/n1
    float g2 = eta * eta - 1 + c * c; if (g2 < 0) return 1; float g = sqrt(g2); float a = (g - c) / (g + c), b = (c * (g + c) - 1) / (c * (g - c) + 1); return 0.5f * a * a * (1 + b * b);
}
// visible-normal sampling (isotropic); v and result in tangent space
inline float3 sample_vndf(float3 v, float a, float2 u) {
    float3 vh = normalize(float3(a * v.x, a * v.y, v.z)); float l2 = vh.x * vh.x + vh.y * vh.y;
    float3 t1 = l2 > 0 ? float3(-vh.y, vh.x, 0) / sqrt(l2) : float3(1, 0, 0), t2 = cross(vh, t1);
    float2 d = disc(u); float s = 0.5f * (1 + vh.z); d.y = (1 - s) * sqrt(max(0.0f, 1 - d.x * d.x)) + s * d.y;
    float3 n = d.x * t1 + d.y * t2 + sqrt(max(0.0f, 1 - dot(d, d))) * vh;
    return normalize(float3(a * n.x, a * n.y, max(0.0f, n.z)));
}
inline float3 spec(float3 n, float3 v, float3 l, float3 f0, float a) {
    float nl = dot(n, l), nv = max(dot(n, v), 1e-3f); if (nl <= 0) return float3(0);
    float3 h = normalize(v + l); float nh = saturate(dot(n, h)), vh = saturate(dot(v, h));
    return F_schlick(f0, vh) * (D_ggx(nh, a) * V_smith(nv, nl, a) * nl);
}
// ----------------------------------------------------------------------- analytic intersections
inline float2 isphere(float3 o, float3 d, float3 c, float r) { float3 q = o - c; float b = dot(q, d), k = dot(q, q) - r * r, h = b * b - k; if (h < 0) return float2(1e9f, -1e9f); h = sqrt(h); return float2(-b - h, -b + h); }
inline float2 ibox(float3 o, float3 d, float3 lo, float3 hi) { float3 t0 = (lo - o) / d, t1 = (hi - o) / d; float3 a = min(t0, t1), b = max(t0, t1); return float2(max3(a.x, a.y, a.z), min3(b.x, b.y, b.z)); }
inline float hg(float c, float g) { float g2 = g * g; return (1 - g2) / (4 * PI * pow(max(1 + g2 - 2 * g * c, 1e-4f), 1.5f)); }
