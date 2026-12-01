// ======================================================================= studio reference chart with VFX balls
// p[4..28): 24 patch reflectances (linear Rec.2020); p[28]: key light centre, gain; p[29]: fill centre, gain
struct Res { int dummy; };
#define RES_ARGS
#define RES_INIT {0}
constant float2 BOARD = float2(0.88f, 0.495f);
constant float3 BC = float3(0, 1.35f, 0);
struct SHit { float t; float3 n; int id; };
inline SHit trace(float3 o, float3 d, float tmax, bool shadow) {
    SHit h; h.t = tmax; h.id = -1; h.n = float3(0, 1, 0);
    float t = (BC.z - o.z) / d.z; if (t > 1e-3f && t < h.t) { float2 q = (o + d * t - BC).xy; if (abs(q.x) < BOARD.x && abs(q.y) < BOARD.y) { h.t = t; h.n = float3(0, 0, 1); h.id = 0; } }
    const float4 S[4] = {float4(-1.12f, 1.53f, 0.12f, 0.135f), float4(-1.12f, 1.17f, 0.12f, 0.135f), float4(1.12f, 1.53f, 0.12f, 0.135f), float4(1.12f, 1.17f, 0.12f, 0.135f)};
    for (int i = 0; i < 4; i++) { float2 x = isphere(o, d, S[i].xyz, S[i].w); if (x.x > 1e-3f && x.x < h.t) { h.t = x.x; h.id = 1 + i; h.n = normalize(o + d * x.x - S[i].xyz); } }
    // stands
    for (int i = 0; i < 2; i++) { float x0 = i == 0 ? -1.12f : 1.12f; float3 q = o - float3(x0, 0, 0.12f); float A = dot(d.xz, d.xz), B = dot(q.xz, d.xz), C = dot(q.xz, q.xz) - 0.012f * 0.012f, D = B * B - A * C; if (D > 0) { float s = (-B - sqrt(D)) / A; float y = o.y + d.y * s; if (s > 1e-3f && s < h.t && y < 1.4f && y > 0) { h.t = s; h.id = 6; float3 pp = o + d * s; h.n = normalize(float3(pp.x - x0, 0, pp.z - 0.12f)); } } }
    if (!shadow) {
        t = (-1.6f - o.z) / d.z; if (t > 1e-3f && t < h.t) { h.t = t; h.id = 8; h.n = float3(0, 0, 1); }
        t = (0 - o.y) / d.y; if (t > 1e-3f && t < h.t) { h.t = t; h.id = 9; h.n = float3(0, 1, 0); }
    }
    return h;
}
inline float seg(float x, float w) { return saturate(0.5f - x / w); }
// board albedo (rgb) and emission (w = 1 when emissive)
inline float4 board(float2 q, constant FrameU& U, float fw) {
    float3 base = float3(0.18f); float2 u = q / BOARD; // -1..1
    // black frame
    if (max(abs(u.x), abs(u.y) * 1.0f) > 0.975f) return float4(float3(0.031f), 0);
    // colour checker, left
    float2 c = (q - float2(-0.80f, 0.40f)) * float2(1, -1); float2 sz = float2(0.78f, 0.52f);
    if (all(c > -0.02f) && all(c < sz + 0.02f)) {
        float2 g = c / sz * float2(6, 4); int2 k = int2(floor(g)); float2 f = fract(g);
        if (all(c > 0) && all(c < sz) && all(f > 0.07f) && all(f < 0.93f)) return float4(U.p[4 + k.y * 6 + k.x].rgb, 0);
        return float4(float3(0.032f), 0);
    }
    // siemens star, 96 cycles
    float2 s = q - float2(0.23f, 0.16f); float rr = length(s);
    if (rr < 0.215f) { float a = atan2(s.y, s.x) * 96; float per = rr * TAU / 96; float m = clamp(sin(a) * per / max(fw, 1e-6f) * 0.5f, -0.5f, 0.5f) + 0.5f; if (rr < 0.012f) return float4(float3(rr < 0.006f ? 0.9f : 0.03f), 0); return float4(float3(mix(0.03f, 0.88f, m)), 0); }
    // hyperbolic-like line wedges: five groups of decreasing pitch, horizontal and vertical
    float2 w = q - float2(0.50f, 0.36f);
    if (w.x > 0 && w.x < 0.33f && w.y < 0 && w.y > -0.40f) {
        int row = int(-w.y / 0.08f); int col = w.x < 0.16f ? 0 : 1; float pitch = 0.0075f * pow(0.62f, float(row)); float2 l = float2(fmod(w.x, 0.165f), fmod(-w.y, 0.08f));
        if (l.y > 0.008f && l.y < 0.072f && l.x > 0.01f && l.x < 0.15f) { float ph = (col == 0 ? l.x : l.y) / pitch * TAU; float m = clamp(sin(ph) * pitch / max(fw, 1e-6f) * 0.5f / PI * 2, -0.5f, 0.5f) + 0.5f; return float4(float3(mix(0.03f, 0.88f, m)), 0); }
        return float4(float3(0.60f), 0);
    }
    // reflective grey steps, 11 patches from 3 % to 90 %
    float2 st = q - float2(0.03f, -0.09f);
    if (st.x > 0 && st.x < 0.80f && st.y < 0 && st.y > -0.075f) { int k = clamp(int(st.x / 0.80f * 11), 0, 10); float x = fract(st.x / 0.80f * 11); if (x < 0.04f || x > 0.96f) return float4(float3(0.18f), 0); return float4(float3(0.031f * pow(0.90f / 0.031f, float(k) / 10.0f)), 0); }
    // transmissive 21-step wedge, one stop per step: 18 % x 2^(k-14)
    float2 x = q - float2(-0.80f, -0.22f);
    if (x.x > 0 && x.x < 1.63f && x.y < 0 && x.y > -0.16f) { int k = clamp(int(x.x / 1.63f * 21), 0, 20); float f = fract(x.x / 1.63f * 21); if (f < 0.05f || f > 0.95f || x.y > -0.012f || x.y < -0.148f) return float4(float3(0.002f), 1); return float4(float3(0.18f * exp2(float(20 - k) - 14.0f)), 1); }
    // focus crosses and slanted edge
    float2 e = q - float2(0.16f, -0.425f); float2 er = rot2(e, 0.087f);
    if (abs(e.x) < 0.1f && abs(e.y) < 0.03f) return float4(float3(mix(0.05f, 0.80f, saturate(er.x / max(fw, 1e-6f) + 0.5f))), 0);
    return float4(base, 0);
}
inline float3 env(float3 d) { float g = saturate(d.y * 0.5f + 0.5f); return mix(float3(0.02f), float3(0.045f, 0.047f, 0.052f), g); }
inline float3 light_rect(float3 o, float3 d, float tmax, float3 c, float hw, float hh, float3 col) {
    float3 n = normalize(BC - c), rgt = normalize(cross(float3(0, 1, 0), n)), up = cross(n, rgt); float dn = dot(d, n); if (dn >= 0) return float3(0);
    float t = dot(c - o, n) / dn; if (t < 1e-3f || t > tmax) return float3(0); float3 q = o + d * t - c; float a = abs(dot(q, rgt)) / hw, b = abs(dot(q, up)) / hh; if (a > 1 || b > 1) return float3(0);
    return col * mix(1.0f, 0.75f, saturate(a * a + b * b));
}
inline float3 direct(float3 p, float3 n, float3 v, float3 alb, float rough, float3 f0, constant FrameU& U, thread Ctx& c, float wrap) {
    float3 L = float3(0);
    for (int i = 0; i < 2; i++) {
        float4 lc = U.p[28 + i]; float hw = i == 0 ? 0.75f : 0.5f, hh = i == 0 ? 0.75f : 0.9f; float3 nl = normalize(BC - lc.xyz), rgt = normalize(cross(float3(0, 1, 0), nl)), up = cross(nl, rgt);
        float2 u = ld2(c) * 2 - 1; float3 lp = lc.xyz + rgt * u.x * hw + up * u.y * hh, l = lp - p; float d2 = dot(l, l); float dd = sqrt(d2); l /= dd;
        float cl = -dot(l, nl); if (cl <= 0) continue; float G = cl * 4 * hw * hh / d2; float3 E = float3(1) * lc.w * G;
        float nd = dot(n, l); if (nd <= 0 && wrap <= 0) continue;
        SHit s = trace(p + n * 1e-3f, l, dd, true); float sh = s.id >= 0 ? 0.0f : 1.0f;
        if (wrap > 0) { float3 w = float3(0.42f, 0.20f, 0.12f) * wrap; float3 sss = saturate((nd + w) / (1 + w)); sss *= sss; L += sh * E * alb / PI * sss; } else L += sh * E * alb / PI * max(nd, 0.0f);
        if (nd > 0) L += sh * E * spec(n, v, l, f0, rough);
    }
    return L;
}
float3 radiance(Ray r, thread Ctx& c, constant FrameU& U, thread const Res& R) {
    float3 T = float3(1), L = float3(0); float3 o = r.o, d = r.d;
    for (int b = 0; b < 3; b++) {
        SHit h = trace(o, d, 1e3f, false); float3 p = o + d * h.t, v = -d;
        if (b > 0) L += T * (light_rect(o, d, h.t, U.p[28].xyz, 0.75f, 0.75f, float3(1) * U.p[28].w) + light_rect(o, d, h.t, U.p[29].xyz, 0.5f, 0.9f, float3(1) * U.p[29].w));
        if (h.id < 0) { L += T * env(d); break; }
        float3 alb = float3(0.18f); float rough = 0.6f; float3 f0 = float3(0.04f); float wrap = 0, amb = 0.055f;
        if (h.id == 0) { float fw = h.t * c.pixAngle; float4 bd = board(p.xy - BC.xy, U, fw); if (bd.w > 0) { L += T * bd.rgb; break; } alb = bd.rgb; f0 = float3(0.0f); amb = 0.02f; }
        else if (h.id == 1) { alb = float3(0.18f); f0 = float3(0.02f); rough = 0.8f; }
        else if (h.id == 2) { // chrome
            T *= F_schlick(float3(0.62f, 0.60f, 0.57f), saturate(dot(h.n, v))); float3 t = reflect(d, h.n); o = p + h.n * 1e-3f; d = normalize(t + 0.004f * uniform_sphere(ld2(c))); continue; }
        else if (h.id == 3) { alb = srgb(224, 172, 142); wrap = 1; rough = 0.45f; f0 = float3(0.028f); }
        else if (h.id == 4) { alb = srgb(112, 72, 52); wrap = 0.7f; rough = 0.40f; f0 = float3(0.028f); }
        else if (h.id == 6) { alb = float3(0.03f); rough = 0.35f; }
        else if (h.id == 8) { float n = fbm(p.xy * 1.7f, 4, 3) * 0.5f + fbm(p.xy * 40.0f, 2, 9) * 0.12f; alb = float3(0.052f, 0.056f, 0.064f) * (1 + 0.35f * n); rough = 0.9f; }
        else { float n = fbm(p.xz * 6.0f, 4, 5); alb = float3(0.045f) * (1 + 0.5f * n); rough = 0.35f + 0.15f * n; }
        L += T * (direct(p, h.n, v, alb, rough * rough, f0, U, c, wrap) + alb * amb);
        if (h.id != 9 || b > 0) break;
        // faint floor reflection
        float F = fresnel_diel(saturate(dot(h.n, v)), 1.4f); T *= F; float3 tv; { float3 t1, t2; onb(h.n, t1, t2); float3 vl = float3(dot(v, t1), dot(v, t2), dot(v, h.n)); float3 m = sample_vndf(vl, 0.22f, ld2(c)); tv = t1 * m.x + t2 * m.y + h.n * m.z; }
        d = reflect(d, tv); o = p + h.n * 1e-3f; if (dot(d, h.n) <= 0) break;
    }
    return L;
}
