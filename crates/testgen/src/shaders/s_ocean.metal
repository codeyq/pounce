// ======================================================================= open ocean at golden hour
// p[8]: patch sizes xyz, hmax; p[9]: water scatter rgb, sss gain; p[10]: base roughness, foam gain, headland amount, time
struct Res { texture2d<float> T, M, V, W, dome, d0, d1, d2, s0, s1, s2, m0, m1, m2, f0, f1; texture3d<float> N; texture2d<float> vs; };
#define RES_ARGS texture2d<float> T [[texture(1)]], texture2d<float> M [[texture(2)]], texture2d<float> V [[texture(3)]], texture2d<float> W [[texture(4)]], texture2d<float> dome [[texture(5)]], texture2d<float> d0 [[texture(6)]], texture2d<float> d1 [[texture(7)]], texture2d<float> d2 [[texture(8)]], texture2d<float> s0 [[texture(9)]], texture2d<float> s1 [[texture(10)]], texture2d<float> s2 [[texture(11)]], texture2d<float> m0 [[texture(12)]], texture2d<float> m1 [[texture(13)]], texture2d<float> m2 [[texture(14)]], texture2d<float> f0 [[texture(15)]], texture2d<float> f1 [[texture(16)]], texture3d<float> N [[texture(17)]], texture2d<float> vs [[texture(18)]],
#define RES_INIT {T, M, V, W, dome, d0, d1, d2, s0, s1, s2, m0, m1, m2, f0, f1, N, vs}
inline float headland(float3 d, constant FrameU& U) { // elevation angle (tan) of a distant coast
    float az = atan2(d.x, d.z) * 10.0f; float a = U.p[10].z; if (a <= 0) return -1; float m = smoothstep(-1.9f, -3.4f, az) * smoothstep(-9.0f, -6.0f, az); float h = 0.55f + 0.45f * fbm(float2(az * 0.9f, 3.1f), 3, 4) + 0.10f * fbm(float2(az * 9.0f, 1.0f), 4, 8); return m * h * a;
}
float3 sky_all(float3 d, float3 o, thread const Sky& S, thread const CloudU& C, thread const Res& R, thread Ctx& c, constant FrameU& U) {
    float tr; float3 L = view_sky(U, R.vs, d, tr); L += sun_disc(S, d, S.A.b.x) * tr;
    float hl = headland(d, U); if (d.y < hl && hl > 0) { Air a = aerial(S, o, d, 9000.0f, 1, ld1(c), 5); float n = fbm(float2(atan2(d.x, d.z) * 90.0f, d.y * 220.0f), 5, 2); float3 alb = mix(hex(0x3a3d2c), hex(0x5a4c3c), saturate(0.5f + n)); float3 E = sky(S, float3(0, 1, 0)) * 1.2f; L = alb * E / PI * (0.8f + 0.5f * n) * a.T + a.L; }
    return L;
}
float3 radiance(Ray r, thread Ctx& c, constant FrameU& U, thread const Res& R) {
    Sky S; S.T = R.T; S.M = R.M; S.V = R.V; S.A = atmos_u(U); CloudU C = cloud_u(U);
    Ocean O; O.d0 = R.d0; O.d1 = R.d1; O.d2 = R.d2; O.s0 = R.s0; O.s1 = R.s1; O.s2 = R.s2; O.m0 = R.m0; O.m1 = R.m1; O.m2 = R.m2; O.f0 = R.f0; O.f1 = R.f1; O.L = U.p[8].xyz;
    float3 o = r.o, d = r.d; float hm = U.p[8].w;
    float dip = -0.00060f; // horizon dip from earth curvature at a couple of metres
    if (d.y > dip + hm / 9000.0f) return sky_all(d, o, S, C, R, c, U);
    // march the displaced surface
    float t = o.y > hm ? (hm - o.y) / min(d.y, -1e-5f) : 0.02f; float tEnd = d.y < -1e-5f ? (-hm - o.y) / d.y : 1e5f; tEnd = min(tEnd, 12000.0f); float2 q = o.xz; bool hit = false; float tp = t, yp = 1; float ch = length(d.xz);
    for (int i = 0; i < 110; i++) {
        float3 p = o + d * t; float lod = log2(max(t * c.pixAngle * 512.0f / O.L.x, 1e-3f)); int n = t < 60 ? 3 : t < 900 ? 2 : 1; float curv = t * t / (2 * 6.36e6f); float h = ocean_h(O, p.xz, n, max(lod, 0.0f), q) - curv; float dy = p.y - h;
        if (dy < t * c.pixAngle * 0.35f) { hit = true; if (dy < 0 && i > 0) { float k = yp / (yp - dy); t = mix(tp, t, k); p = o + d * t; ocean_h(O, p.xz, n, max(lod, 0.0f), q); } break; }
        tp = t; yp = dy; t += max(dy / (abs(d.y) + 0.55f * ch), t * c.pixAngle * 1.5f); if (t > tEnd) break;
    }
    if (!hit) { if (d.y >= dip) return sky_all(d, o, S, C, R, c, U); t = min(o.y / max(-d.y, 1e-5f), 12000.0f); q = (o + d * t).xz; }
    float3 p = o + d * t; float foot = t * c.pixAngle; float graze = max(abs(d.y), 0.015f); float footL = foot / sqrt(graze);
    // slopes and filtered variance from the mip chain (LEAN)
    float2 sl = float2(0); float3 var = float3(0); float lods[3]; texture2d<float> st[3] = {O.s0, O.s1, O.s2}, mt[3] = {O.m0, O.m1, O.m2};
    for (int i = 0; i < 3; i++) { float l = max(log2(max(footL * 512.0f / O.L[i], 1e-3f)), 0.0f); lods[i] = l; float2 s = st[i].sample(sLinR, q / O.L[i], level(l)).xy; float3 m = mt[i].sample(sLinR, q / O.L[i], level(l)).xyz; sl += s; var += max(m - float3(s.x * s.x, s.y * s.y, s.x * s.y), float3(0, 0, -1)); }
    float base = U.p[10].x; var.xy += base; float3 n = normalize(float3(-sl.x, 1, -sl.y)), v = -d;
    // sample a micro-facet slope for the sky reflection
    float2 g0 = ld2(c); float rr = sqrt(-2 * log(max(1 - g0.x, 1e-6f))); float2 gs = rr * float2(cos(TAU * g0.y), sin(TAU * g0.y)); float sx = sqrt(max(var.x, 1e-6f)), k = var.z / sx; float sy = sqrt(max(var.y - k * k, 1e-6f));
    float2 ms = sl + float2(sx * gs.x, k * gs.x + sy * gs.y); float3 mn = normalize(float3(-ms.x, 1, -ms.y)); if (dot(mn, v) < 0.02f) mn = normalize(mn + v * (0.02f - dot(mn, v) + 0.05f));
    float vm = saturate(dot(mn, v)); float F = fresnel_diel(vm, 1.333f); float3 rd = reflect(d, mn); rd.y = abs(rd.y) + 0.004f; rd = normalize(rd);
    float shadowG = saturate(1.0f - 0.35f * sqrt(var.x + var.y) * saturate(1 - 3 * rd.y)); // low rays often meet another wave
    float3 envL = R.dome.sample(sDome, dome_uv(rd), level(1.0f)).rgb; float hl = headland(rd, U); if (hl > 0 && rd.y < hl) envL *= 0.45f;
    float3 L = envL * F * mix(0.55f, 1.0f, shadowG);
    // sun glitter: Beckmann lobe with the full slope variance, widened by the solar disc
    float3 sd = S.A.sun.xyz; float csh = C.a.z > -0.5f ? exp(-cloud_sun_od(float3(p.x, p.y, p.z) * 1e-3f + float3(0, 0, 0) + sd * max(C.a.x - S.A.b.x, 0.0f) / max(sd.y, 0.02f), S.A.b.x, sd, C, R.N, R.W, 0.5f, 4)) : 1.0f; csh = mix(0.25f, 1.0f, csh);
    float3 sunE = sun_irr(S, S.A.b.x) * csh; float3 hv = normalize(v + sd);
    { float2 hs = -hv.xz / max(hv.y, 1e-3f) - sl; float vx = var.x + 2.5e-5f, vy = var.y + 2.5e-5f, vxy = var.z, det = max(vx * vy - vxy * vxy, 1e-9f); float e = (hs.x * hs.x * vy - 2 * hs.x * hs.y * vxy + hs.y * hs.y * vx) / (2 * det); float Dm = exp(-e) / (2 * PI * sqrt(det)) / max(sq(sq(hv.y)), 1e-3f); float nl = saturate(dot(n, sd)); float Fh = fresnel_diel(saturate(dot(hv, v)), 1.333f); float nv = max(dot(n, v), 0.02f); L += sunE * min(Dm, 4000.0f) * Fh / (4 * nv) * smoothstep(0.0f, 0.08f, nl) * float3(1); }
    // water body: upwelling light + light carried through thin crests towards the viewer
    float3 Ed = sky(S, float3(0, 1, 0)) * PI * 0.9f + sunE * max(sd.y, 0.0f); float3 wc = U.p[9].rgb; float crest = saturate((p.y + 0.15f) / max(hm, 0.1f) * 1.6f); float through = pow(saturate(dot(d, normalize(sd + float3(0, 0.12f, 0)) )), 6.0f) * crest * crest; float face = saturate(0.35f + 1.8f * length(sl));
    float3 body = wc * Ed / PI * (0.8f + 0.5f * crest) + U.p[9].w * sunE * wc * float3(0.55f, 1.35f, 0.95f) * through * face; L += body * (1 - F);
    // foam
    float f = R.f0.sample(sLinR, q / O.L.x, level(lods[0])).r + 0.55f * R.f1.sample(sLinR, q / O.L.y, level(lods[1])).r; float fl = max(log2(footL * 16.0f), 0.0f);
    float4 n1 = R.W.sample(sLinR, q * 0.047f, level(fl * 0.8f)), n2 = R.W.sample(sLinR, q * 0.171f + 0.4f, level(fl)); float tex = saturate(0.45f + 0.5f * n1.r + 0.35f * (n2.b - 0.5f) + 0.25f * n2.g); f = smoothstep(0.30f, 1.0f, saturate(f * U.p[10].y) * 0.75f + tex * 0.55f * saturate(f * 3)); f = saturate(f) * 0.85f;
    float3 foamL = float3(0.78f, 0.80f, 0.80f) / PI * (sunE * (0.25f + 0.75f * saturate(dot(n, sd))) * 0.8f + sky(S, float3(0, 1, 0)) * PI * 0.8f); L = mix(L, foamL, f);
    Air a = aerial(S, o, d, t, 1, ld1(c), 5); return L * a.T + a.L;
}
