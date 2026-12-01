// ======================================================================= sand sea, low sun
// p[8] terrain; p[9]: sand rgb, ripple gain; p[10]: walker pos xyz, phase; p[11]: walker dir xz, scale, blow amount; p[12] time,...
struct Res { texture2d<float> T, M, V, W, dome, H, aux, sh; texture3d<float> N; texture2d<float> vs; device const float* P; };
#define RES_ARGS texture2d<float> T [[texture(1)]], texture2d<float> M [[texture(2)]], texture2d<float> V [[texture(3)]], texture2d<float> W [[texture(4)]], texture2d<float> dome [[texture(5)]], texture2d<float> H [[texture(6)]], texture2d<float> aux [[texture(7)]], texture2d<float> sh [[texture(8)]], texture3d<float> N [[texture(9)]], texture2d<float> vs [[texture(10)]], device const float* P [[buffer(1)]],
#define RES_INIT {T, M, V, W, dome, H, aux, sh, N, vs, P}
struct Scn { Sky S; CloudU C; Terr T; };
// smooth (bicubic) surface intersection
inline bool dune_trace(thread const Terr& T, float3 o, float3 d, float t0, float t1, float pix, thread float& tHit) {
    float t = t0; for (int k = 0; k < 16; k++) { float ta; if (!terr_trace(T, o, d, t, t1, 0.9f, 260, ta)) return false; t = ta; float prev = 1e3f; for (int i = 0; i < 48; i++) { float3 p = o + d * t; if (any(abs(p.xz) > T.size * 0.498f)) return false; float e = p.y - terr_hc(T, p.xz); if (e < t * pix * 0.3f + 0.001f) { tHit = t; return true; } if (e > 1.15f && e > prev) break; prev = e; t += max(e * 0.75f, 0.01f + t * pix * 0.7f); if (t > t1) return false; } t += 0.3f + t * pix; }
    tHit = t; return t < 2600.0f; // grazing ray that never left the surface shell
}
inline float sdCaps(float3 p, float3 a, float3 b, float r) { float3 pa = p - a, ba = b - a; float h = saturate(dot(pa, ba) / dot(ba, ba)); return length(pa - ba * h) - r; }
// walking figure, 1.8 m, facing +x
inline float walker(float3 p, float ph, thread int& id) {
    float s = sin(ph), c = cos(ph); float bob = 0.02f * cos(2 * ph); float3 hip = float3(0, 0.95f + bob, 0); id = 1; float d = 1e3f;
    for (int k = 0; k < 2; k++) { float sg = k == 0 ? 1.0f : -1.0f; float sw = sg * s; float bend = saturate(sg * c) * 0.55f + 0.08f; float3 h0 = hip + float3(0, 0, sg * 0.10f); float a = sw * 0.46f; float3 kn = h0 + 0.46f * float3(sin(a), -cos(a), 0); float a2 = a - bend; float3 ft = kn + 0.45f * float3(sin(a2), -cos(a2), 0); d = min(d, sdCaps(p, h0, kn, 0.085f)); d = min(d, sdCaps(p, kn, ft, 0.065f)); d = min(d, sdCaps(p, ft, ft + float3(0.17f, -0.02f, 0), 0.05f)); }
    float3 ch = hip + float3(0.05f, 0.50f, 0); d = smin(d, sdCaps(p, hip, ch, 0.155f), 0.06f);
    for (int k = 0; k < 2; k++) { float sg = k == 0 ? 1.0f : -1.0f; float a = -sg * s * 0.40f; float3 sh = ch + float3(0, 0.02f, sg * 0.20f); float3 el = sh + 0.30f * float3(sin(a), -cos(a), 0); float a2 = a + 0.45f; float3 hd = el + 0.28f * float3(sin(a2), -cos(a2), 0); d = min(d, sdCaps(p, sh, el, 0.055f)); d = min(d, sdCaps(p, el, hd, 0.045f)); }
    float hd = length(p - (ch + float3(0.06f, 0.30f, 0))) - 0.125f; if (hd < d) { d = hd; id = 2; } float pk = sdCaps(p, ch + float3(-0.24f, -0.28f, 0), ch + float3(-0.22f, 0.08f, 0), 0.17f); if (pk < d) { d = pk; id = 3; } return d;
}
inline float3 to_local(float3 p, constant FrameU& U) { float2 f = U.p[11].xy; float3 q = p - U.p[10].xyz; return float3(dot(q.xz, f), q.y, dot(q.xz, float2(-f.y, f.x))); }
inline bool walker_trace(float3 o, float3 d, float tmax, constant FrameU& U, thread float& t, thread int& id, int steps) {
    if (U.p[11].z <= 0) return false; float3 ro = to_local(o, U); float2 f = U.p[11].xy; float3 rd = float3(dot(d.xz, f), d.y, dot(d.xz, float2(-f.y, f.x))); float2 b = isphere(ro, rd, float3(0, 0.95f, 0), 1.15f); if (b.x > b.y || b.y < 0 || b.x > tmax) return false; t = max(b.x, 0.0f); float te = min(b.y, tmax);
    for (int i = 0; i < steps && t < te; i++) { float e = walker(ro + rd * t, U.p[10].w, id); if (e < 0.004f) return true; t += e; } return false;
}
inline float3 sand(float3 p, float3 d, float foot, float t, thread const Scn& s, constant FrameU& U, thread const Res& R, thread Ctx& c) {
    float2 e = float2(max(foot, s.T.dx * 0.75f), 0); float3 n0 = normalize(float3(terr_hc(s.T, p.xz - e.xy) - terr_hc(s.T, p.xz + e.xy), 2 * e.x, terr_hc(s.T, p.xz - e.yx) - terr_hc(s.T, p.xz + e.yx))); float slope = 1 - n0.y; float slip = smoothstep(0.105f, 0.150f, slope);
    // wind ripples run across the slope; they fade on slip faces and with distance
    float2 wind = normalize(float2(0.86f, 0.5f)); float2 dw = float2(R.W.sample(sLinR, p.xz / 900.0f, level(0)).r, R.W.sample(sLinR, p.xz / 900.0f + 0.5f, level(0)).g); float2 g = float2(0); float var = 0; float rip = (1 - slip) * saturate(0.55f + 1.2f * R.W.sample(sLinR, p.xz / 2600.0f, level(0)).g);
    const float WL[3] = {3.6f, 0.60f, 0.125f}; const float AM[3] = {0.055f, 0.14f, 0.22f};
    for (int i = 0; i < 3; i++) { float wl = WL[i]; float vis = 1 - smoothstep(wl * 0.10f, wl * 0.45f, foot); float2 dir = rot2(wind, float(i) * 0.21f - 0.2f); float ph = dot(p.xz, dir) / wl + 1.5f * R.W.sample(sLinR, p.xz / (wl * 420.0f), level(0)).r + 0.45f * R.W.sample(sLinR, p.xz / (wl * 130.0f) + 0.3f, level(0)).g; float f = fract(ph); float sl = f < 0.68f ? 1.0f : -2.1f; sl = cos(TAU * f + 0.6f * sin(TAU * f)); float am = AM[i] * rip * U.p[9].w; g += dir * sl * am * vis; var += sq(am) * 0.5f * (1 - vis); }
    float gr = R.W.sample(sLinR, p.xz * 3.1f, level(max(log2(foot * 1024 * 3.1f), 0.0f))).r; float lw = R.W.sample(sLinR, p.xz / 5200.0f, level(0)).r; float st = slip * R.W.sample(sLinR, float2(dot(p.xz, normalize(float2(-n0.z, n0.x) + 1e-4f)) / 26.0f, p.y / 900.0f), level(max(log2(foot * 40.0f), 0.0f))).g;
    float3 n = normalize(n0 - float3(g.x, 0, g.y)); float3 alb = U.p[9].rgb * (1 + 0.10f * gr + 0.13f * lw + 0.10f * st); alb *= mix(float3(1), float3(0.97f, 1.0f, 1.06f), saturate(dot(g, wind) * 2)); float3 L = s.S.A.sun.xyz, v = -d; float sun = terr_sun(s.T, p, max(log2(foot / (2 * s.T.dx)), 0.0f)); { float tw; int id; if (t < 900 && walker_trace(p + n0 * 0.02f, L, 60.0f, U, tw, id, 24)) sun = 0; }
    float nl = saturate(dot(n, L)); float ao = s.T.aux.sample(sLinC, terr_uv(s.T, p.xz), level(0)).r; float3 E = sun_irr(s.S, s.S.A.b.x + p.y * 1e-3f); float nv = saturate(dot(n, v));
    // rough (Oren-Nayar like) sand with a little retro/forward scatter
    float sa = 0.45f; float LdV = dot(L, v) - nl * nv; float on = 1 - 0.5f * sa / (sa + 0.33f) + 0.45f * sa / (sa + 0.09f) * LdV / max(max(nl, nv), 0.25f) * step(0.0f, LdV); float3 col = alb / PI * E * nl * sun * on; float2 fl = float2(L.x, L.z);
    float3 amb = sky(s.S, normalize(float3(n.x * 0.7f, 1, n.z * 0.7f))) * ao; float3 bounce = alb * E * (1 - ao * 0.75f) * 0.22f * 0.32f; col += alb * amb + alb * bounce * (1 - 0.5f * sun);
    float3 h = normalize(L + v); float a = 0.30f + 4 * var; col += E * sun * nl * F_schlick(float3(0.03f), saturate(dot(h, v))) * D_ggx(saturate(dot(n, h)), a) * 0.22f; return col;
}
float3 radiance(Ray r, thread Ctx& c, constant FrameU& U, thread const Res& R) {
    Scn s; s.S.T = R.T; s.S.M = R.M; s.S.V = R.V; s.S.A = atmos_u(U); s.C = cloud_u(U); s.T = terr_init(R.H, R.aux, R.sh, R.P, U.p[8]); float3 o = r.o, d = r.d; float3 L; float t = 1e5f; float th; bool hit = dune_trace(s.T, o, d, 0.2f, 12000.0f, c.pixAngle, th); if (hit) t = th; float tw; int id; float3 sd = s.S.A.sun.xyz;
    if (walker_trace(o, d, t, U, tw, id, 48)) { t = tw; float3 p = o + d * t; int k; float3 q = to_local(p, U); const float ep = 0.01f; float3 nl = normalize(float3(walker(q + float3(ep, 0, 0), U.p[10].w, k) - walker(q - float3(ep, 0, 0), U.p[10].w, k), walker(q + float3(0, ep, 0), U.p[10].w, k) - walker(q - float3(0, ep, 0), U.p[10].w, k), walker(q + float3(0, 0, ep), U.p[10].w, k) - walker(q - float3(0, 0, ep), U.p[10].w, k))); float2 f = U.p[11].xy; float3 n = float3(nl.x * f.x - nl.z * f.y, nl.y, nl.x * f.y + nl.z * f.x); float3 alb = id == 2 ? hex(0xc9b18c) * 0.8f : id == 3 ? hex(0x8c2f22) * 0.8f : q.y < 0.9f ? hex(0x2e3138) : hex(0x55606b); L = alb / PI * (sun_irr(s.S, 0.5f) * saturate(dot(n, sd)) + sky(s.S, float3(n.x * 0.5f, 1, n.z * 0.5f)) * PI * (0.6f + 0.4f * n.y)); hit = true; }
    else if (hit) L = sand(o + d * t, d, t * c.pixAngle, t, s, U, R, c);
    else if (d.y < 0.0f) { t = min(o.y / max(-d.y, 1e-4f), 40000.0f); float3 E = sun_irr(s.S, 0.5f); L = U.p[9].rgb / PI * (E * sd.y * 0.75f + sky(s.S, float3(0, 1, 0)) * PI * 0.8f); }
    else { float tr; L = view_sky(U, R.vs, d, tr) + sun_disc(s.S, d, s.S.A.b.x) * tr; return L; }
    float vis = 0; float j = ld1(c); for (int i = 0; i < 4; i++) vis += terr_sun(s.T, o + d * t * (float(i) + j) / 4.0f, 2); Air a = aerial(s.S, o, d, t, vis * 0.25f, j, 5); return L * a.T + a.L;
}
