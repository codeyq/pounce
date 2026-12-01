// ======================================================================= night landscapes: milky way over the lake (mode 0) and aurora over a snowy fjord (mode 1)
// p[8] terrain; p[9..11] LandU; p[12]: ripple, mode, time, star gain; p[13] galactic pole, mw gain; p[14] galactic centre, sky angle; p[15] aurora; p[16] key light dir (moon), intensity; p[17] prop position xyz, yaw; p[18] ambient rgb, water darkness; p[19] celestial pole, -
struct Res { texture2d<float> T, M, V, W, H, aux, sh; texture3d<float> N; device const float* P; };
#define RES_ARGS texture2d<float> T [[texture(1)]], texture2d<float> M [[texture(2)]], texture2d<float> V [[texture(3)]], texture2d<float> W [[texture(4)]], texture2d<float> H [[texture(5)]], texture2d<float> aux [[texture(6)]], texture2d<float> sh [[texture(7)]], texture3d<float> N [[texture(8)]], device const float* P [[buffer(1)]],
#define RES_INIT {T, M, V, W, H, aux, sh, N, P}
struct Scn { Terr T; LandU G; int mode; float t; float3 amb; };
inline float3 axis_rot(float3 v, float3 k, float a) { float c = cos(a), s = sin(a); return v * c + cross(k, v) * s + k * dot(k, v) * (1 - c); }
float3 night_sky(float3 d, float pix, bool prim, thread const Scn& s, constant FrameU& U, thread const Res& R, thread Ctx& c) {
    float3 cd = axis_rot(d, U.p[19].xyz, U.p[14].w); float ext = exp(-0.16f / max(d.y + 0.06f, 0.05f)); float3 L = airglow(d) * (s.mode == 0 ? 1.0f : 0.55f);
    L += (stars(cd, prim ? pix : pix * 2.5f, U.p[12].w) + milky(cd, U.p[13].xyz, U.p[14].xyz, R.N) * U.p[13].w) * ext;
    // town glow and last twilight near the horizon
    L += float3(0.95f, 0.52f, 0.22f) * 0.10f * exp(-sq((d.x + 0.35f) * 2.4f)) * exp(-max(d.y, 0.0f) * 13.0f) * (s.mode == 0 ? 1.0f : 0.15f) * smoothstep(0.0f, 0.5f, d.z);
    if (s.mode == 1) L += aurora(d, s.t, ld1(c), prim ? 22 : 12, R.W, U.p[15]);
    return L;
}
// ---- props: tent + hiker (mode 0), cabin (mode 1)
struct PHit { float t; float3 n; int id; float3 q; };
inline float sdCaps(float3 p, float3 a, float3 b, float r) { float3 pa = p - a, ba = b - a; float h = saturate(dot(pa, ba) / dot(ba, ba)); return length(pa - ba * h) - r; }
inline float sdEll(float3 p, float3 r) { float k0 = length(p / r), k1 = length(p / (r * r)); return k0 * (k0 - 1) / k1; }
inline float sdBox(float3 p, float3 b) { float3 q = abs(p) - b; return length(max(q, 0.0f)) + min(max3(q.x, q.y, q.z), 0.0f); }
inline float prop_map(float3 p, int mode, thread int& id) {
    float d = 1e3f; id = 0;
    if (mode == 0) {
        float3 q = p; q.y += 0.02f; float tent = sdEll(q, float3(1.35f, 1.12f, 1.05f)); tent = max(tent, -q.y); tent = max(tent, dot(q - float3(0, 0, 0.0f), normalize(float3(0, 0.25f, 1))) - 0.95f); d = tent; id = 1; // dome
        float3 h = p - float3(2.4f, 0, -1.2f); float m = 1e3f; m = min(m, sdCaps(h, float3(-0.11f, 0.05f, 0), float3(-0.09f, 0.85f, 0.02f), 0.085f)); m = min(m, sdCaps(h, float3(0.13f, 0.05f, 0.06f), float3(0.09f, 0.85f, 0.02f), 0.085f)); m = smin(m, sdCaps(h, float3(0, 0.95f, 0), float3(0, 1.38f, -0.03f), 0.19f), 0.08f); m = smin(m, sdCaps(h, float3(-0.23f, 1.36f, 0), float3(-0.30f, 0.92f, 0.08f), 0.065f), 0.05f); m = smin(m, sdCaps(h, float3(0.23f, 1.36f, 0), float3(0.30f, 0.94f, 0.10f), 0.065f), 0.05f); m = min(m, length(h - float3(0, 1.66f, 0.01f)) - 0.125f); m = min(m, sdBox(h - float3(0, 1.22f, -0.24f), float3(0.15f, 0.24f, 0.07f)) - 0.06f); if (m < d) { d = m; id = 2; }
    } else {
        float3 q = p - float3(0, 1.5f, 0); float body = sdBox(q, float3(3.2f, 1.5f, 2.3f)); float3 r = float3(abs(q.z), q.y - 1.5f, q.x); float roof = max(dot(r.xy - float2(0, 1.9f), normalize(float2(1.9f, 2.5f))), abs(r.z) - 3.5f); roof = max(roof, -(q.y - 1.35f)); roof = max(roof, abs(q.z) - 2.75f); d = body; id = 3; if (roof < d) { d = roof; id = 4; }
        float ch = sdBox(p - float3(1.3f, 4.7f, 0.5f), float3(0.28f, 0.8f, 0.28f)); if (ch < d) { d = ch; id = 5; } float pole = sdBox(p - float3(0, 0.0f, 0), float3(3.1f, 1.2f, 2.2f)); if (pole < d && p.y < 0.2f) { d = pole; id = 6; }
    }
    return d;
}
inline bool prop_trace(float3 o, float3 d, float tmax, thread const Scn& s, constant FrameU& U, thread PHit& h) {
    float3 ro = o - U.p[17].xyz; float a = U.p[17].w; float ca = cos(a), sa = sin(a); ro = float3(ca * ro.x - sa * ro.z, ro.y, sa * ro.x + ca * ro.z); float3 rd = float3(ca * d.x - sa * d.z, d.y, sa * d.x + ca * d.z);
    float2 b = isphere(ro, rd, float3(s.mode == 0 ? 0.8f : 0.0f, 1.5f, 0), s.mode == 0 ? 4.6f : 7.0f); if (b.x > b.y || b.y < 0) return false; float t = max(b.x, 0.0f); int id = 0; b.y = min(b.y, tmax);
    for (int i = 0; i < 80 && t < b.y; i++) { float e = prop_map(ro + rd * t, s.mode, id); if (e < 0.0012f * max(t, 1.0f) * 0.4f) { h.t = t; h.id = id; float3 p = ro + rd * t; h.q = p; int k; const float ep = 0.004f; float3 n = float3(prop_map(p + float3(ep, 0, 0), s.mode, k) - prop_map(p - float3(ep, 0, 0), s.mode, k), prop_map(p + float3(0, ep, 0), s.mode, k) - prop_map(p - float3(0, ep, 0), s.mode, k), prop_map(p + float3(0, 0, ep), s.mode, k) - prop_map(p - float3(0, 0, ep), s.mode, k)); n = normalize(n); h.n = float3(ca * n.x + sa * n.z, n.y, -sa * n.x + ca * n.z); return true; } t += max(e, 0.002f); }
    return false;
}
// warm light from the tent / windows on the surroundings
inline float3 prop_light(float3 p, float3 n, thread const Scn& s, constant FrameU& U) { float3 c = U.p[17].xyz + float3(0, s.mode == 0 ? 0.55f : 1.6f, 0); float3 l = c - p; float d2 = dot(l, l); float3 ld = l / sqrt(d2); float I = s.mode == 0 ? 2.2f : 1.4f; return blackbody(2500) * I * (0.15f + 0.85f * saturate(dot(n, ld) * 0.7f + 0.3f)) / (d2 + 0.8f); }
float3 ground(float3 p, float3 d, float foot, thread const Scn& s, constant FrameU& U, thread const Res& R) {
    Surf m = land_surface(s.T, R.W, R.N, p, foot, s.G); float4 ax = s.T.aux.sample(sLinC, terr_uv(s.T, p.xz), level(0)); float fl = m.forest; m.alb = mix(m.alb, hex(0x2b3a22) * 0.6f, fl);
    // near-field pebbles and grass
    float nf = 1 - smoothstep(20.0f, 160.0f, length(p.xz - U.cam[0].xz)); if (nf > 0) { Worley w = worley(p.xz * 2.6f, 3); Worley w2 = worley(p.xz * 9.0f, 4); float3 g = normalize(float3(w.d.x * 0.6f + w2.d.x * 0.35f, 1, w.d.y * 0.6f + w2.d.y * 0.35f)); m.n = normalize(mix(m.n, g, nf * 0.7f * (1 - m.snow))); m.alb *= mix(1.0f, 0.55f + 0.7f * hash2i(w.id) * smoothstep(0.0f, 0.12f, w.f2 - w.f1), nf * (1 - m.snow)); }
    if (m.snow > 0.2f && nf > 0) { float2 q = p.xz; float2 g = float2(0); float a = 1, f = 0.22f; for (int i = 0; i < 4; i++) { float e = 0.02f / f; float b0 = gnoise(q * f, 41 + i), bx = gnoise((q + float2(e, 0)) * f, 41 + i), bz = gnoise((q + float2(0, e)) * f, 41 + i); g += float2(bx - b0, bz - b0) / e * a * 0.30f / f * f; a *= 0.55f; f *= 2.7f; } m.n = normalize(m.n - float3(g.x, 0, g.y) * 0.8f * nf); }
    float3 L = U.p[16].xyz; float sun = terr_sun(s.T, p, 1); float3 E = U.p[16].w * (s.mode == 0 ? float3(0.80f, 0.92f, 1.15f) : float3(0.75f, 0.9f, 1.15f)); float3 au = float3(0); if (s.mode == 1) au = float3(0.24f, 0.62f, 0.36f) * U.p[15].x * 0.055f * saturate(0.45f + 0.55f * dot(m.n, normalize(float3(0, 1, 0.6f))));
    return m.alb / PI * (E * saturate(dot(m.n, L)) * sun + (s.amb + au) * PI * ax.r * (0.6f + 0.4f * m.n.y)) + m.alb / PI * prop_light(p, m.n, s, U);
}
float3 land(float3 o, float3 d, float tmax, float pix, bool prim, thread const Scn& s, constant FrameU& U, thread const Res& R, thread Ctx& c, thread float& tOut) {
    float tg; bool hit = terr_trace(s.T, o, d, 0.05f, tmax, 0, 220, tg); float tE = hit ? tg : tmax; tOut = tE; float3 L; PHit ph; bool warmT = false;
    if (prop_trace(o, d, tE, s, U, ph)) {
        tOut = ph.t; float3 p = o + d * ph.t; float3 E = U.p[16].w * float3(0.8f, 0.92f, 1.15f) * saturate(dot(ph.n, U.p[16].xyz)); float3 A = s.amb * PI * (0.5f + 0.5f * ph.n.y);
        if (ph.id == 1) { float gl = exp(-sq((ph.q.y - 0.40f) / 0.55f)); float pole = min(abs(fract(atan2(ph.q.x, ph.q.z) / PI * 2.0f + 0.25f) - 0.5f) * 4, 1.0f); float rib = smoothstep(0.02f, 0.10f, pole); return blackbody(2350) * (0.16f + 0.62f * gl) * mix(0.55f, 1.0f, rib) * (0.75f + 0.25f * abs(dot(ph.n, d))) + 0.2f / PI * (E + A); }
        if (ph.id == 2) { float3 alb = float3(0.06f, 0.055f, 0.05f); float3 hl = float3(0); if (length(ph.q - float3(2.4f, 1.71f, -1.1f)) < 0.14f) hl = float3(0); return alb / PI * (E + A * 0.6f) + alb / PI * prop_light(p, ph.n, s, U) * 1.5f + hl; }
        if (ph.id == 3) { float3 alb = srgb(120, 32, 24) * (0.8f + 0.2f * smoothstep(0.02f, 0.06f, abs(fract(ph.q.x * 4.0f + ph.q.z * 4.0f) - 0.5f))); float2 w = abs(ph.q.z) > 2.28f ? float2(abs(abs(ph.q.x) - 1.5f), ph.q.y - 1.75f) : float2(abs(ph.q.z), ph.q.y - 1.75f); float win = step(w.x, 0.48f) * step(abs(w.y), 0.55f); float fr = step(abs(w.x), 0.04f) + step(abs(w.y), 0.035f) + step(0.43f, w.x) * step(w.x, 0.50f); if (win > 0 && fr < 0.5f) return blackbody(2700) * 1.35f * (0.75f + 0.25f * gnoise(ph.q.xy * 3.0f)); if (win > 0 || (w.x < 0.58f && abs(w.y) < 0.65f)) alb = float3(0.7f); return alb / PI * (E * terr_sun(s.T, p, 0) + A) + alb * float3(0.24f, 0.62f, 0.36f) * U.p[15].x * 0.04f; }
        float3 alb = ph.id == 4 ? float3(0.82f, 0.85f, 0.88f) : float3(0.10f); return alb / PI * (E + A) + alb * float3(0.24f, 0.62f, 0.36f) * U.p[15].x * 0.055f * saturate(ph.n.y);
    }
    Tree tr; float tc; float lim = 2600.0f; bool th = false; if (s.G.a.w > 0 && terr_trace(s.T, o, d, 0.5f, min(tE, lim), s.G.c.x, 150, tc)) th = conifers(s.T, R.W, o, d, tc, min(tE + 20.0f, lim), pix, s.G, prim ? 80 : 40, wn1(c), tr) && tr.t < tE + 1;
    if (th) { tOut = tr.t; float3 p = o + d * tr.t; float3 alb = hex(0x2c3a20) * 0.6f; float sn1 = R.W.sample(sLinR, float2(tr.u * 0.03f + tr.id, tr.v * tr.height * 0.012f + tr.id * 7.0f), level(1)).g; float snow = s.mode == 1 ? smoothstep(-0.05f, 0.45f, sn1 + 0.25f * tr.v) * 0.45f : 0.0f; alb = mix(alb, float3(0.7f), snow); L = alb / PI * (s.amb * PI * (0.3f + 0.7f * tr.v) + U.p[16].w * 0.35f * terr_sun(s.T, p, 0)); if (s.mode == 1) L += alb * float3(0.16f, 1.0f, 0.36f) * U.p[15].x * 0.05f; }
    else if (hit) L = ground(o + d * tg, d, tg * pix, s, U, R);
    else return night_sky(d, pix, prim, s, U, R, c);
    float hz = 1 - exp(-tOut / (s.mode == 0 ? 26000.0f : 22000.0f)); return mix(L, airglow(normalize(float3(d.x, 0.06f, d.z))) * 0.8f + s.amb * 0.3f, hz);
}
float3 radiance(Ray r, thread Ctx& c, constant FrameU& U, thread const Res& R) {
    Scn s; s.T = terr_init(R.H, R.aux, R.sh, R.P, U.p[8]); s.G.a = U.p[9]; s.G.b = U.p[10]; s.G.c = U.p[11]; s.mode = int(U.p[12].y); s.t = U.p[12].z + (c.t - U.time.x); s.amb = U.p[18].rgb;
    float3 o = r.o, d = r.d; float tw = d.y < -1e-5f ? -o.y / d.y : 1e9f; float tl; float3 L = land(o, d, min(tw, 30000.0f), c.pixAngle, true, s, U, R, c, tl);
    if (tw < 30000.0f && tl >= tw * 0.999f) {
        float3 p = o + d * tw; float fl = tw * c.pixAngle / sqrt(max(-d.y, 0.02f)); float2 sl = float2(0); float var = 0; float wl = 2.2f, am = 1; float t = U.p[12].z * (s.mode == 0 ? 0.02f : 1.0f);
        for (int i = 0; i < 4; i++) { float cells = wl * 64; float lod = log2(max(fl * 1024.0f / cells, 1e-3f)); float2 dr = rot2(float2(1, 0), float(i) * 1.9f + 0.4f) * t * sqrt(wl) * 0.75f; float3 b = bump(R.W, rot2(p.xz + dr, float(i) * 0.7f) / cells, max(lod, 0.0f)); float2 gg = rot2(b.xy, -float(i) * 0.7f) * 7.0f; float k = am * U.p[12].x; sl += gg * k; var += sq(k) * 0.35f * saturate(lod * 0.5f + 0.2f); wl *= 0.45f; am *= 0.85f; }
        float2 u2 = ld2(c); float rr = sqrt(-2 * log(max(1 - u2.x, 1e-6f))) * sqrt(var); sl += rr * float2(cos(TAU * u2.y), sin(TAU * u2.y)); float3 n = normalize(float3(-sl.x, 1, -sl.y)); float F = fresnel_diel(saturate(dot(n, -d)), 1.333f); float3 rd = reflect(d, n); rd.y = max(rd.y, 0.003f); rd = normalize(rd); float tr; float3 Lr = land(p + float3(0, 0.02f, 0), rd, 30000.0f, c.pixAngle, false, s, U, R, c, tr); L = Lr * F + float3(0.004f, 0.010f, 0.014f) * U.p[18].w;
    }
    return L;
}
