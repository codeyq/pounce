// ======================================================================= alpine lake at sunrise
// p[8] terrain; p[9..11] LandU; p[12]: mist density, mist height, ripple, time; p[13]: lake colour rgb, -
struct Res { texture2d<float> T, M, V, W, dome, H, aux, sh; texture3d<float> N; texture2d<float> vs; device const float* P; };
#define RES_ARGS texture2d<float> T [[texture(1)]], texture2d<float> M [[texture(2)]], texture2d<float> V [[texture(3)]], texture2d<float> W [[texture(4)]], texture2d<float> dome [[texture(5)]], texture2d<float> H [[texture(6)]], texture2d<float> aux [[texture(7)]], texture2d<float> sh [[texture(8)]], texture3d<float> N [[texture(9)]], texture2d<float> vs [[texture(10)]], device const float* P [[buffer(1)]],
#define RES_INIT {T, M, V, W, dome, H, aux, sh, N, vs, P}
// low mist over the lake: optical depth and lit fraction
inline float mist_den(float3 p, constant FrameU& U, texture3d<float> N) { float h = p.y / U.p[12].y; if (h > 1 || h < -0.1f) return 0; float t = U.p[12].w; float n = N.sample(sLinR, float3(p.x + t * 1.3f, p.y * 2.2f, p.z + t * 0.6f) / 620.0f, level(0)).a * 2.2f + N.sample(sLinR, float3(p.x + t * 2.0f, p.y * 2.0f - t * 0.3f, p.z) / 170.0f, level(0)).a * 1.1f; float w = saturate(0.35f + n); return U.p[12].x * w * w * exp(-3.2f * max(h, 0.0f)) * (1 - max(h, 0.0f)); }
struct Scn { Sky S; CloudU C; Terr T; LandU G; };
inline float3 amb_sky(thread const Scn& s, float3 n) { float3 a = sky(s.S, normalize(float3(n.x * 0.6f, 0.75f + 0.5f * n.y, n.z * 0.6f))); return a; }
inline float3 shade_ground(thread const Scn& s, texture2d<float> W, texture3d<float> N, float3 p, float3 v, float foot, float bounce) {
    Surf m = land_surface(s.T, W, N, p, foot, s.G); float4 ax = s.T.aux.sample(sLinC, terr_uv(s.T, p.xz), level(max(log2(foot / (2 * s.T.dx)), 0.0f)));
    if (m.forest > 0) { float fl = saturate(m.forest); float tx = W.sample(sLinR, p.xz / 380.0f, level(max(log2(foot * 1024.0f / 380.0f), 0.0f))).b; float tx2 = W.sample(sLinR, p.xz / 97.0f, level(max(log2(foot * 1024.0f / 97.0f), 0.0f))).b; m.alb = mix(m.alb, hex(0x2b3a22) * (0.35f + 0.5f * tx + 0.5f * tx2), fl); m.n = normalize(mix(m.n, m.n + 0.0f, fl)); m.f0 = mix(m.f0, 0.0f, fl); }
    float3 L = s.S.A.sun.xyz; float sun = terr_sun(s.T, p, max(log2(foot / (2 * s.T.dx)), 0.0f)); float nl = saturate(dot(m.n, L)); float3 E = sun_irr(s.S, s.S.A.b.x + p.y * 1e-3f);
    float ao = ax.r * (0.82f + 0.18f * saturate(1 - 3 * ax.b)); float3 amb = amb_sky(s, m.n) * ao; float3 col = m.alb / PI * E * nl * sun + m.alb * amb * 1.0f + m.alb * E * 0.035f * bounce * (1 - ao * 0.5f);
    if (m.snow > 0.3f) { float3 h = normalize(v + L); col += E * sun * nl * 0.02f * pow(saturate(dot(m.n, h)), 40.0f) * m.snow; }
    col += spec(m.n, v, L, float3(m.f0), m.rough * m.rough) * E * sun * 0.6f; return col;
}
inline float3 shade_tree(thread const Scn& s, texture2d<float> W, float3 p, float3 d, thread const Tree& t) {
    float3 side = normalize(float3(-d.z, 0, d.x)); float3 n = normalize(side * t.u * 0.9f - float3(d.x, 0, d.z) * sqrt(max(0.0f, 1 - t.u * t.u)) + float3(0, 0.42f, 0)); float3 L = s.S.A.sun.xyz;
    float tx = W.sample(sLinR, float2(t.u * 0.05f + t.id, p.y * 0.012f), level(1)).b; float3 alb = mix(hex(0x2c3a20), hex(0x3f4a26), t.id) * (0.45f + 0.9f * tx); float sun = terr_sun(s.T, p, 0); float3 E = sun_irr(s.S, s.S.A.b.x + p.y * 1e-3f);
    float occ = saturate(0.18f + 0.95f * t.v); float wrap = saturate((dot(n, L) + 0.25f) / 1.25f); float back = pow(saturate(dot(d, L)), 4.0f) * (1 - t.u * t.u) * 0.25f + 0.0f;
    return alb / PI * E * sun * (wrap * occ + back * 0.8f) + alb * amb_sky(s, n) * occ * 0.9f;
}
float3 scene_sky(float3 d, thread const Scn& s, constant FrameU& U, thread const Res& R, thread Ctx& c, bool prim) {
    if (!prim) return R.dome.sample(sDome, dome_uv(d), level(0)).rgb;
    float tr; float3 L = view_sky(U, R.vs, d, tr); return L + sun_disc(s.S, d, s.S.A.b.x) * tr;
}
// everything above the water
float3 land(float3 o, float3 d, float tmax, float pix, bool prim, thread const Scn& s, constant FrameU& U, thread const Res& R, thread Ctx& c, thread float& tOut) {
    float tg, t; bool hit = terr_trace(s.T, o, d, 0.5f, tmax, 0, 220, tg); float tEnd = hit ? tg : tmax; tOut = tEnd; float3 L;
    Tree tr; bool th = false; float tc; float lim = prim ? 4200.0f : 3000.0f;
    if (terr_trace(s.T, o, d, 0.5f, min(tEnd, lim), s.G.c.x, 160, tc)) th = conifers(s.T, R.W, o, d, tc, min(tEnd + 20.0f, lim), pix, s.G, prim ? 90 : 50, wn1(c), tr) && tr.t < tEnd + 1;
    if (th) { t = tr.t; tOut = t; L = shade_tree(s, R.W, o + d * t, d, tr); }
    else if (hit) { t = tg; L = shade_ground(s, R.W, R.N, o + d * t, -d, t * pix, 1); }
    else return scene_sky(d, s, U, R, c, prim);
    // haze: sample the lit fraction along the path through the terrain shadow
    float vis = 0; const int NV = 4; float j = ld1(c); for (int i = 0; i < NV; i++) { float3 q = o + d * t * (float(i) + j) / float(NV); vis += terr_sun(s.T, q, 2); } vis /= float(NV);
    Air a = aerial(s.S, o, d, t, vis, j, 5); return L * a.T + a.L;
}
float3 radiance(Ray r, thread Ctx& c, constant FrameU& U, thread const Res& R) {
    Scn s; s.S.T = R.T; s.S.M = R.M; s.S.V = R.V; s.S.A = atmos_u(U); s.C = cloud_u(U); s.T = terr_init(R.H, R.aux, R.sh, R.P, U.p[8]); s.G.a = U.p[9]; s.G.b = U.p[10]; s.G.c = U.p[11];
    float3 o = r.o, d = r.d; float tw = d.y < -1e-5f ? -o.y / d.y : 1e9f; float tl; float3 L = land(o, d, min(tw, 30000.0f), c.pixAngle, true, s, U, R, c, tl); float tEnd = tl;
    if (tw < 30000.0f && tl >= tw - 1e-3f * tw) {
        float3 p = o + d * tw; float foot = tw * c.pixAngle; float fl = foot / sqrt(max(-d.y, 0.02f)); float t = U.p[12].w; float2 sl = float2(0); float var = 0;
        // gentle ripples: drifting noise gradients at several scales, fading with the footprint; breeze patches
        float breeze = saturate(0.5f + 1.4f * R.W.sample(sLinR, (p.xz + float2(t * 2.0f, t)) / 30000.0f, level(0)).r + 0.8f * R.W.sample(sLinR, (p.xz + t) / 7000.0f, level(0)).g); breeze = 0.16f + 0.84f * breeze * breeze; float wl = 2.6f, am = 1.0f;
        for (int i = 0; i < 5; i++) { float cells = wl * 64; float lod = log2(max(fl * 1024.0f / cells, 1e-3f)); float2 dr = rot2(float2(1, 0), float(i) * 1.9f + 0.4f) * t * sqrt(wl) * 0.75f; float2 q = rot2(p.xz + dr, float(i) * 0.7f) * float2(1.0f, 0.62f) / cells; float3 b = bump(R.W, q, max(lod, 0.0f)); float2 gg = rot2(b.xy * float2(1, 0.62f), -float(i) * 0.7f) * 7.0f; float k = am * U.p[12].z * breeze; sl += gg * k; var += sq(k) * 0.35f * saturate(lod * 0.5f); wl *= 0.45f; am *= 0.85f; }
        float2 u2 = ld2(c); float rr = sqrt(-2 * log(max(1 - u2.x, 1e-6f))) * sqrt(var); sl += rr * float2(cos(TAU * u2.y), sin(TAU * u2.y)); float3 n = normalize(float3(-sl.x, 1, -sl.y)); float F = fresnel_diel(saturate(dot(n, -d)), 1.333f); float3 rd = reflect(d, n); rd.y = max(rd.y, 0.002f); rd = normalize(rd);
        float tr; float3 Lr = land(p + float3(0, 0.02f, 0), rd, 30000.0f, c.pixAngle * 1.5f, false, s, U, R, c, tr);
        float depth = max(-terr_h(s.T, p.xz, 0), 0.0f); float3 E = sky(s.S, float3(0, 1, 0)) * PI; float3 ext = float3(0.45f, 0.10f, 0.085f); float3 bed = hex(0x8a8468) * 0.5f * exp(-ext * depth * 2.6f) + U.p[13].rgb * (1 - exp(-ext * depth * 1.2f)); L = Lr * F + bed * E / PI * (1 - F); Air a = aerial(s.S, o, d, tw, terr_sun(s.T, p, 2), ld1(c), 4); L = L * a.T + a.L; tEnd = tw;
    }
    // lake mist
    float yh = U.p[12].y; float ta = 0, tb = tEnd; if (o.y > yh) { if (d.y >= 0) return L; ta = (yh - o.y) / d.y; } else if (d.y > 0) tb = min(tb, (yh - o.y) / d.y); tb = min(tb, 9000.0f); if (tb > ta) { float T = 1; float3 A = float3(0); const int NS = 7; float j = ld1(c); float tp = ta; float cs = dot(d, s.S.A.sun.xyz); float3 amb = sky(s.S, float3(0, 1, 0)) * 1.1f + sky(s.S, normalize(float3(d.x, 0.25f, d.z))) * 0.25f; for (int i = 0; i < NS; i++) { float e = float(i + 1) / float(NS); float tn = ta + (tb - ta) * e * e; float dt = tn - tp; float3 q = o + d * (tp + dt * j); tp = tn; float den = mist_den(q, U, R.N); if (den <= 0) continue; float st = exp(-den * dt); float sun = terr_sun(s.T, q, 2); float3 Li = amb * 0.8f + sun_irr(s.S, s.S.A.b.x) * sun * (ph_m(cs, 0.65f) + 0.06f); A += T * (1 - st) * Li * 0.95f; T *= st; } L = L * T + A; }
    return L;
}
