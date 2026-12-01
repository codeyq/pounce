// ======================================================================= snowy ridges above a sea of clouds (time-lapse)
// p[8] terrain; p[9..11] LandU; p[12]: valley haze, cloud-top relief, -, -
struct Res { texture2d<float> T, M, V, W, dome, H, aux, sh; texture3d<float> N; device const float* P; };
#define RES_ARGS texture2d<float> T [[texture(1)]], texture2d<float> M [[texture(2)]], texture2d<float> V [[texture(3)]], texture2d<float> W [[texture(4)]], texture2d<float> dome [[texture(5)]], texture2d<float> H [[texture(6)]], texture2d<float> aux [[texture(7)]], texture2d<float> sh [[texture(8)]], texture3d<float> N [[texture(9)]], device const float* P [[buffer(1)]],
#define RES_INIT {T, M, V, W, dome, H, aux, sh, N, P}
struct Scn { Sky S; CloudU C; Terr T; LandU G; };
// cloud sea: rolling top surface, dense body
inline float sea_top(float2 xz, thread const CloudU& C, texture2d<float> W) { float2 q = xz + C.b.xz; return C.a.y + 0.11f * W.sample(sLinR, q / 210.0f, level(0)).r + 0.055f * W.sample(sLinR, q / 74.0f + 0.3f, level(0)).g; }
inline float sea_den(float3 p, float alt, thread const CloudU& C, texture3d<float> N, texture2d<float> W, bool fine) {
    float top = sea_top(p.xz, C, W); float h = (top - alt); if (h < -0.35f || alt < C.a.x - 0.2f) return 0; float3 q = p * float3(1, 1.5f, 1) + C.b.xyz; float4 n = N.sample(sLinR, q / C.c.z, level(0)); float d = h * 3.4f + (n.r - 0.5f) * 1.25f + n.a * 0.5f; d -= max(C.a.x + 0.10f - alt, 0.0f) * 6.0f;
    if (d <= -0.15f) return 0; if (fine) { float3 e = N.sample(sLinR, q / C.c.z * 5.3f + 0.31f, level(0)).rgb; float4 e2 = N.sample(sLinR, q / C.c.z * 19.0f, level(0)); d += ((e.g * 0.65f + e2.g * 0.35f) - 0.47f) * 1.15f * C.c.w; }
    return saturate(d * 1.5f) * saturate(0.35f + h * 2.5f + 0.3f);
}
float3 world_sky(float3 o, float3 d, thread const Scn& s, thread const Res& R, thread Ctx& c, bool prim) {
    float3 L = sky(s.S, d); Cloud ci = cirrus(o * 1e-3f, d, s.S.A.b.x + o.y * 1e-3f, s.S, s.C, R.W); if (ci.T < 1) { Air a = aerial(s.S, o, d, ci.dist * 1e3f, 1, 0.5f, 4); L = L * mix(1.0f, ci.T, a.T.g) + ci.L * a.T; } if (prim) L += sun_disc(s.S, d, s.S.A.b.x + o.y * 1e-3f) * ci.T; return L;
}
float3 radiance(Ray r, thread Ctx& c, constant FrameU& U, thread const Res& R) {
    Scn s; s.S.T = R.T; s.S.M = R.M; s.S.V = R.V; s.S.A = atmos_u(U); s.C = cloud_u(U); s.T = terr_init(R.H, R.aux, R.sh, R.P, U.p[8]); s.G.a = U.p[9]; s.G.b = U.p[10]; s.G.c = U.p[11];
    float3 o = r.o, d = r.d; float tg; bool hit = terr_trace(s.T, o, d, 1.0f, 40000.0f, 0, 260, tg); float tmax = hit ? tg : (d.y < 0 ? (s.T.hmin - o.y) / d.y : 120000.0f); float3 L; float3 sd = s.S.A.sun.xyz; float3 Ta = float3(1);
    if (hit) {
        float3 p = o + d * tg; float foot = tg * c.pixAngle; Surf m = land_surface(s.T, R.W, R.N, p, foot, s.G); float4 ax = s.T.aux.sample(sLinC, terr_uv(s.T, p.xz), level(max(log2(foot / (2 * s.T.dx)), 0.0f))); float sun = terr_sun(s.T, p, max(log2(foot / (2 * s.T.dx)), 0.0f)); float3 E = sun_irr(s.S, s.S.A.b.x + p.y * 1e-3f); float nl = saturate(dot(m.n, sd));
        // cloud shadow
        float od = 0, ts = 0.05f; for (int i = 0; i < 5; i++) { float3 q = p * 1e-3f + sd * ts; od += sea_den(q, q.y + s.S.A.b.x, s.C, R.N, R.W, false) * ts * 0.7f; ts *= 1.9f; } sun *= exp(-od * s.C.a.w * 0.35f);
        float3 amb = sky(s.S, normalize(float3(m.n.x * 0.5f, 1, m.n.z * 0.5f))) * ax.r; float3 up = (sun_irr(s.S, s.S.A.b.x) * max(sd.y, 0.02f) * 0.55f / PI + sky(s.S, float3(0, 1, 0)) * 0.6f) * saturate(0.55f - 0.45f * m.n.y); // light bounced from the cloud deck
        L = m.alb / PI * E * nl * sun + m.alb * amb + m.alb * up; float3 h = normalize(sd - d); L += E * sun * nl * m.snow * 0.03f * pow(saturate(dot(m.n, h)), 30.0f);
        float back = m.snow * pow(saturate(dot(d, sd)), 6.0f) * 0.12f; L += E * sun * back * 0.3f * saturate(0.4f + dot(m.n, sd)); // forward scattering at sunlit snow edges
        float vis = 0; float j = ld1(c); for (int i = 0; i < 4; i++) vis += terr_sun(s.T, o + d * tg * (float(i) + j) / 4.0f, 2); vis *= 0.25f; Air a = aerial(s.S, o, d, tg, vis, j, 5); L = L * a.T + a.L;
    } else L = world_sky(o, d, s, R, c, true);
    // cloud sea
    float altTop = s.C.a.y + 0.30f, alt0 = s.S.A.b.x + o.y * 1e-3f; float mu = d.y; float ta = 0, tb = tmax * 1e-3f; if (alt0 > altTop) { if (mu >= -0.0005f) return L; float D = mu * mu * RG * RG - 2 * RG * (alt0 - altTop); if (D < 0) return L; ta = (-mu * RG - sqrt(D)); } ta = max(ta, 0.0f); tb = min(tb, ta + 14.0f + ta * 0.4f); tb = min(tb, 90.0f);
    if (tb > ta) {
        float3 ok = float3(o.x, 0, o.z) * 1e-3f; float j = ld1(c); float T = 1; float3 A = float3(0); float cs = dot(d, sd); float t = ta; float dtb = max(0.03f, ta * 0.012f); t -= dtb * j; bool near = false; int empty = 0; float3 sunE = sun_irr(s.S, s.C.a.y), ambT = sky(s.S, normalize(float3(-sd.x * 0.6f, 1, -sd.z * 0.6f))) * 1.15f + sky(s.S, normalize(float3(sd.x, 0.35f, sd.z))) * 0.12f; float wd = 0, ws = 0; float ju = fract(j * 7.31f);
        for (int i = 0; i < 72; i++) {
            float dt = max(dtb, t * 0.012f) * (near ? 0.28f : 1.0f); float ts = t + dt * ju; if (ts > tb) break; ju = fract(ju + 0.618034f); if (ts < ta) { t += dt; continue; } float3 p = ok + d * ts; float alt = alt0 + d.y * ts + ts * ts / (2 * RG) * (1 - mu * mu); float den = sea_den(p, alt, s.C, R.N, R.W, near);
            if (!near) { if (den > 0) { near = true; empty = 0; t = max(t - dt * 0.5f, ta); } else t += dt; continue; } t += dt; if (den < 0.001f) { if (++empty > 6) near = false; continue; } empty = 0;
            float od = 0, l = 0.035f; for (int k = 0; k < 5; k++) { float3 q = p + sd * l * (0.7f + 0.6f * ju); od += sea_den(q, alt + sd.y * l, s.C, R.N, R.W, k < 2) * l * 0.75f; l *= 2.0f; } od *= s.C.a.w;
            float vis = terr_sun(s.T, float3(p.x * 1e3f, (alt - s.S.A.b.x) * 1e3f, p.z * 1e3f), 1.5f); float a = 1, b = 1, k2 = 1, ph = 0; for (int m = 0; m < 4; m++) { ph += a * exp(-od * b) * cloud_phase(cs, k2); a *= 0.60f; b *= 0.36f; k2 *= 0.5f; }
            float top = sea_top(p.xz, s.C, R.W); float exposed = saturate(1.0f - (top - alt) * 2.2f); float3 src = sunE * ph * vis + ambT / (4 * PI) * 3.4f * mix(0.35f, 1.0f, exposed); float st = exp(-den * s.C.a.w * dt); A += T * src * (1 - st); wd += T * (1 - st) * ts; ws += T * (1 - st); T *= st; if (T < 0.02f) { T = 0; break; }
        }
        if (ws > 0) { float dist = wd / ws * 1e3f; float vis = 0; for (int i = 0; i < 3; i++) vis += terr_sun(s.T, o + d * dist * (float(i) + j) / 3.0f, 2); Air a = aerial(s.S, o, d, dist, vis / 3, j, 5); L = L * T + (A * a.T + a.L * (1 - T)); }
    }
    return L;
}
