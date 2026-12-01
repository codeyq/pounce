// ======================================================================= physically based sky (transmittance / multiple scattering / sky-view tables)
// Reserved parameters: p[0] sun direction, TOA irradiance; p[1] mie scale, ground haze extinction (1/km), haze scale height (km), phase g;
// p[2] altitude of world y=0 (km), ground albedo, haze base altitude (km), sky gain; p[3] sun tint rgb (TOA), sun angular radius (rad)
constant float RG = 6360.0f, RT = 6460.0f;
// effective Rec.2020 coefficients: spectra integrated with the CIE 1931 observer
constant float3 RAY_S = float3(10.0e-3f, 13.5e-3f, 29.9e-3f);
constant float3 OZO_A = float3(2.36e-3f, 1.815e-3f, 0.177e-3f);
constant float MIE_S = 3.996e-3f, MIE_A = 0.444e-3f;
struct AtmosU { float4 sun, a, b, tint; };
inline AtmosU atmos_u(constant FrameU& U) { AtmosU A; A.sun = U.p[0]; A.a = U.p[1]; A.b = U.p[2]; A.tint = U.p[3]; return A; }
struct Medium { float3 sr; float sm, ext_m; float3 ext; };
inline Medium medium(float h, thread const AtmosU& A) {
    Medium m; float dr = exp(-max(h, 0.0f) / 8.0f), dm = exp(-max(h, 0.0f) / 1.2f) * A.a.x;
    float hz = A.a.y > 0 ? A.a.y * exp(-max(h - A.b.z, 0.0f) / max(A.a.z, 1e-3f)) : 0.0f;
    float oz = max(0.0f, 1 - abs(h - 25.0f) / 15.0f);
    m.sr = RAY_S * dr; m.sm = MIE_S * dm + hz * 0.96f; m.ext_m = (MIE_S + MIE_A) * dm + hz;
    m.ext = m.sr + m.ext_m + OZO_A * oz; return m;
}
inline float ray_sphere_far(float r, float mu, float R) { float d = r * r * (mu * mu - 1) + R * R; return d < 0 ? -1 : -r * mu + sqrt(d); }
inline bool hits_ground(float r, float mu) { return mu < 0 && r * r * (mu * mu - 1) + RG * RG >= 0; }
inline float2 trans_uv(float r, float mu) {
    float H = sqrt(RT * RT - RG * RG), rho = sqrt(max(0.0f, r * r - RG * RG)); float d = max(0.0f, ray_sphere_far(r, mu, RT)), dmin = RT - r, dmax = rho + H;
    return float2((d - dmin) / max(dmax - dmin, 1e-4f), rho / H);
}
inline float3 trans_lut(texture2d<float> T, float r, float mu) { return T.sample(sLinC, trans_uv(clamp(r, RG, RT), mu), level(0)).rgb; }
// sun transmittance with a soft planetary shadow
inline float3 sun_T(texture2d<float> T, float r, float mu) { float mh = -sqrt(max(0.0f, 1 - sq(RG / r))); return trans_lut(T, r, max(mu, mh + 1e-4f)) * smoothstep(-0.012f, 0.012f, mu - mh); }
inline float ph_r(float c) { return 3.0f / (16.0f * PI) * (1 + c * c); }
inline float ph_m(float c, float g) { return 0.78f * hg(c, g) + 0.22f * hg(c, 0.25f); }
inline float3 multi(texture2d<float> M, float r, float mu) { return M.sample(sLinC, float2(mu * 0.5f + 0.5f, saturate((r - RG) / (RT - RG))), level(0)).rgb; }

kernel void atmos_trans(texture2d<float, access::write> o [[texture(0)]], constant AtmosU& Ac [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    AtmosU A = Ac; float2 uv = (float2(g) + 0.5f) / float2(o.get_width(), o.get_height());
    float H = sqrt(RT * RT - RG * RG), rho = H * uv.y, r = sqrt(rho * rho + RG * RG), dmin = RT - r, dmax = rho + H, d = dmin + uv.x * (dmax - dmin);
    float mu = d == 0 ? 1.0f : (H * H - rho * rho - d * d) / (2 * r * d); mu = clamp(mu, -1.0f, 1.0f);
    float L = max(0.0f, ray_sphere_far(r, mu, RT)); float3 od = float3(0); const int N = 128;
    for (int i = 0; i < N; i++) { float t = (float(i) + 0.5f) / float(N) * L; float ri = sqrt(r * r + t * t + 2 * r * mu * t); od += medium(ri - RG, A).ext * (L / float(N)); }
    o.write(float4(exp(-od), 1), g);
}
kernel void atmos_multi(texture2d<float> T [[texture(0)]], texture2d<float, access::write> o [[texture(1)]], constant AtmosU& Ac [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    AtmosU A = Ac; float2 uv = (float2(g) + 0.5f) / float2(o.get_width(), o.get_height());
    float mus = uv.x * 2 - 1, r = RG + clamp(uv.y * (RT - RG), 0.01f, RT - RG - 0.01f); float3 sd = float3(sqrt(max(0.0f, 1 - mus * mus)), mus, 0);
    float3 L2 = float3(0), F = float3(0); const int ND = 64, NS = 24;
    for (int i = 0; i < ND; i++) {
        float3 d = uniform_sphere(float2((float(i) + 0.5f) / float(ND), fract(float(i) * 0.61803399f))); float mu = d.y; bool gr = hits_ground(r, mu);
        float L = gr ? -r * mu - sqrt(max(0.0f, r * r * (mu * mu - 1) + RG * RG)) : ray_sphere_far(r, mu, RT); float3 Tr = float3(1), l = float3(0), f = float3(0); float dt = L / float(NS);
        for (int k = 0; k < NS; k++) {
            float t = (float(k) + 0.3f) * dt; float3 p = float3(0, r, 0) + d * t; float ri = length(p); Medium m = medium(ri - RG, A); float ms = dot(p, sd) / ri;
            float3 sT = exp(-m.ext * dt); float3 sc = m.sr + m.sm; float3 Li = sun_T(T, ri, ms) * sc / (4 * PI); float3 e = max(m.ext, 1e-7f);
            l += Tr * (Li - Li * sT) / e; f += Tr * (sc - sc * sT) / e; Tr *= sT;
        }
        if (gr) { float3 p = float3(0, r, 0) + d * L; float ms = dot(normalize(p), sd); l += Tr * sun_T(T, RG, ms) * max(ms, 0.0f) * A.b.y / PI; }
        L2 += l; F += f;
    }
    L2 /= float(ND); F /= float(ND);
    o.write(float4(L2 / max(1 - F, 1e-3f), 1), g);
}
// sky-view parametrisation: u = azimuth around the zenith relative to the sun, v = elevation with extra resolution at the horizon
inline float2 sky_uv(float3 d, float3 sd) {
    float el = asin(clamp(d.y, -1.0f, 1.0f)); float v = 0.5f + 0.5f * sign(el) * sqrt(abs(el) / (PI / 2));
    float az = atan2(d.x, d.z) - atan2(sd.x, sd.z); return float2(fract(az / TAU + 1.0f), v);
}
kernel void atmos_sky(texture2d<float> T [[texture(0)]], texture2d<float> M [[texture(1)]], texture2d<float, access::write> o [[texture(2)]], constant AtmosU& Ac [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    AtmosU A = Ac; float2 uv = (float2(g) + 0.5f) / float2(o.get_width(), o.get_height());
    float az = uv.x * TAU, s = uv.y * 2 - 1, el = sign(s) * s * s * (PI / 2); float3 d = float3(sin(az) * cos(el), sin(el), cos(az) * cos(el));
    float3 sd = float3(0, A.sun.y, sqrt(max(0.0f, 1 - A.sun.y * A.sun.y)));
    float r = RG + max(A.b.x, 0.002f); float mu = d.y; bool gr = hits_ground(r, mu);
    float L = gr ? -r * mu - sqrt(max(0.0f, r * r * (mu * mu - 1) + RG * RG)) : ray_sphere_far(r, mu, RT); L = min(L, 900.0f);
    float c = dot(d, sd), pr = ph_r(c), pm = ph_m(c, A.a.w); float3 Tr = float3(1), l = float3(0); const int N = 64; float tp = 0;
    for (int k = 0; k < N; k++) {
        float e0 = (float(k) + 1) / float(N); float tn = e0 * e0 * L, dt = tn - tp, t = tp + dt * 0.4f; tp = tn;
        float3 p = float3(0, r, 0) + d * t; float ri = length(p); Medium m = medium(ri - RG, A); float ms = dot(p, sd) / ri; float3 sT = exp(-m.ext * dt);
        float3 S = sun_T(T, ri, ms) * (m.sr * pr + m.sm * pm) + multi(M, ri, ms) * (m.sr + m.sm);
        l += Tr * (S - S * sT) / max(m.ext, 1e-7f); Tr *= sT;
    }
    o.write(float4(l, luma(Tr)), g);
}
struct Sky { texture2d<float> T, M, V; AtmosU A; };
// sky radiance without the solar disc
inline float3 sky(thread const Sky& S, float3 d) {
    float3 v = S.V.sample(sampler(filter::linear, s_address::repeat, t_address::clamp_to_edge), sky_uv(d, S.A.sun.xyz), level(0)).rgb;
    return v * S.A.tint.rgb * (S.A.sun.w * S.A.b.w);
}
inline float3 sun_irr(thread const Sky& S, float hkm) { float r = RG + max(hkm, 0.002f); return sun_T(S.T, r, S.A.sun.y) * S.A.tint.rgb * S.A.sun.w; }
// solar disc radiance for a direction (limb darkened)
inline float3 sun_disc(thread const Sky& S, float3 d, float hkm) {
    float ang = S.A.tint.w, c = dot(d, S.A.sun.xyz); if (c < cos(ang)) return float3(0);
    float x = saturate(acos(min(c, 1.0f)) / ang), ld = 0.4f + 0.6f * sqrt(max(0.0f, 1 - x * x)); return sun_irr(S, hkm) * ld * (1.25f / (PI * ang * ang));
}
// in-scattering and transmittance over a finite path (metres). vis: fraction of the path lit by the sun.
struct Air { float3 L, T; };
inline Air aerial(thread const Sky& S, float3 o, float3 d, float dist, float vis, float j, int N) {
    Air a; a.L = float3(0); a.T = float3(1); float c = dot(d, S.A.sun.xyz), pr = ph_r(c), pm = ph_m(c, S.A.a.w); float tp = 0, L = dist * 1e-3f; float3 ok = o * 1e-3f;
    for (int k = 0; k < N; k++) {
        float e = float(k + 1) / float(N); float tn = e * e * L, dt = tn - tp, t = tp + dt * (N > 1 ? j : 0.5f); tp = tn;
        float3 p = ok + d * t; float h = max(p.y + S.A.b.x + dot(p.xz, p.xz) / (2 * RG), 0.0f); Medium m = medium(h, S.A); float3 sT = exp(-m.ext * dt);
        float r = RG + h; float3 Sc = sun_T(S.T, r, S.A.sun.y) * (m.sr * pr + m.sm * pm) * vis + multi(S.M, r, S.A.sun.y) * (m.sr + m.sm);
        a.L += a.T * (Sc - Sc * sT) / max(m.ext, 1e-7f); a.T *= sT;
    }
    a.L *= S.A.tint.rgb * (S.A.sun.w * S.A.b.w); return a;
}
