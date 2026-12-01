// ======================================================================= volumetric clouds + cirrus. Requires atmos.
// p[4] base km, top km, coverage, extinction 1/km; p[5] wind offset (km) xyz, shape (0 stratus .. 1 cumulus); p[6] cirrus amount, cirrus scale km, noise scale km, detail; p[7] cell size km, ambient gain, max distance km, seed offset
struct CloudU { float4 a, b, c, d; };
inline CloudU cloud_u(constant FrameU& U) { CloudU C; C.a = U.p[4]; C.b = U.p[5]; C.c = U.p[6]; C.d = U.p[7]; return C; }
inline float shell_alt(float3 p, float alt0) { return p.y + alt0 + dot(p.xz, p.xz) / (2 * RG); }
// p in km relative to the observer's ground point; alt = altitude km
inline float cloud_cov(float2 xz, thread const CloudU& C, texture2d<float> W) {
    float k = 1.0f / (64.0f * C.d.x); float2 q = xz * k + C.d.w; float4 n = W.sample(sLinR, q, level(0)), m = W.sample(sLinR, q * 2.7f + 0.37f, level(0));
    return C.a.z + n.r * 0.42f + m.g * 0.20f;
}
inline float cloud_density(float3 p, float alt, thread const CloudU& C, texture3d<float> N, texture2d<float> W, bool fine, float lod) {
    float h = (alt - C.a.x) / (C.a.y - C.a.x); if (h <= 0 || h >= 1) return 0;
    float3 q = p + C.b.xyz; float cov = cloud_cov(q.xz, C, W); if (cov <= 0) return 0; cov = min(cov, 1.0f);
    float top = mix(0.75f, saturate(0.25f + cov * 0.9f), C.b.w); // denser columns tower higher
    float prof = smoothstep(0.0f, 0.10f, h) * (1 - smoothstep(top * 0.45f, top, h));
    float ns = 1.0f / C.c.z; float4 n = N.sample(sLinR, q * ns, level(lod));
    float b = n.r + n.a * 0.25f; float d = saturate((b - (1 - cov * prof)) / 0.26f); if (d <= 0) return 0;
    if (fine) {
        float3 e = N.sample(sLinR, q * ns * 4.7f + 0.31f, level(lod)).rgb, e2 = N.sample(sLinR, q * ns * 17.3f + 0.17f, level(lod)).rgb;
        float w = e.g * 0.60f + e.b * 0.15f + e2.g * 0.25f; w = saturate((w - 0.28f) * 2.3f); w = mix(w, 1 - w, saturate(h * 5 - 0.1f)); // wispy base, billowy top
        d = saturate((d - w * C.c.w * (1 - d * 0.6f)) / (1 - w * C.c.w * 0.7f));
    }
    return d;
}
inline float2 shell_hit(float r, float mu, float R) { float D = r * r * mu * mu + (R - r) * (R + r); if (D < 0) return float2(1e9f, -1e9f); D = sqrt(D); return float2(-r * mu - D, -r * mu + D); }
inline float2 cloud_span(float alt0, float mu, thread const CloudU& C) {
    float r = RG + alt0; float2 b = shell_hit(r, mu, RG + C.a.x), t = shell_hit(r, mu, RG + C.a.y); float2 s;
    if (alt0 < C.a.x) { if (mu < -0.02f) return float2(0, -1); s = float2(b.y, t.y); }
    else if (alt0 > C.a.y) { if (t.y < 0 || t.x > 1e8f) return float2(0, -1); s = float2(t.x, (b.x < 1e8f && b.x > 0) ? b.x : t.y); }
    else s = float2(0, (b.x > 0 && b.x < 1e8f) ? b.x : t.y);
    s.x = max(s.x, 0.0f); s.y = min(s.y, s.x + 60.0f); return s;
}
// optical depth towards the sun
inline float cloud_sun_od(float3 p, float alt0, float3 sd, thread const CloudU& C, texture3d<float> N, texture2d<float> W, float j, int n) {
    float od = 0, t = 0, dt = 0.045f * (C.a.y - C.a.x) / max(sd.y + 0.25f, 0.25f) * 6.0f / float(n);
    for (int i = 0; i < n; i++) { float3 q = p + sd * (t + dt * j); od += cloud_density(q, shell_alt(q, alt0), C, N, W, i < 2, 0.0f) * dt; t += dt; dt *= 1.7f; }
    return od * C.a.w;
}
inline float cloud_phase(float c, float k) { return mix(hg(c, 0.78f * k), hg(c, -0.22f * k), 0.28f); }
struct Cloud { float3 L; float T; float dist; };
inline Cloud cloud_march(float3 o, float3 d, float alt0, float tmax, thread const Sky& S, thread const CloudU& C, texture3d<float> N, texture2d<float> W, float j, int steps, int lsteps, bool fine) {
    Cloud r; r.L = float3(0); r.T = 1; r.dist = tmax; float mu = d.y; float2 s = cloud_span(alt0, mu, C); s.y = min(s.y, tmax); if (s.y <= s.x || s.x > C.d.z) return r;
    float3 sd = S.A.sun.xyz; float c = dot(d, sd); float wsum = 0, dsum = 0;
    float3 sunE = float3(0), ambT = float3(0), ambB = float3(0); bool init = false;
    // coarse steps of constant angular size through empty space; on contact step back and refine
    float q = 1.0f / float(steps); float base = max((s.y - s.x) * q * 0.8f, 0.03f); float t = s.x - max(base, s.x * q * 0.6f) * j; int empty = 0; float ju = fract(j * 7.31f); bool near = false;
    for (int i = 0; i < steps * 2; i++) {
        float dtc = max(base, t * q * 0.6f), dt = near ? dtc * 0.22f : dtc; float ts = t + dt * ju; if (ts > s.y) break; if (ts < s.x) { t += dt; continue; } ju = fract(ju + 0.61803399f);
        float3 p = o + d * ts; float alt = shell_alt(p, alt0); float lod = clamp(log2(ts * 0.015f), 0.0f, 3.0f);
        float den = cloud_density(p, alt, C, N, W, fine && near, lod); 
        if (!near) { if (den > 0) { near = true; empty = 0; t = max(t - dt * 0.5f, s.x); } else t += dt; continue; }
        t += dt; if (den <= 0.0005f) { if (++empty > 7) near = false; continue; } empty = 0;
        if (!init) { init = true; float rr = RG + 0.5f * (C.a.x + C.a.y); sunE = sun_T(S.T, rr, sd.y) * S.A.tint.rgb * S.A.sun.w; float3 m = multi(S.M, rr, sd.y) * S.A.tint.rgb * S.A.sun.w; ambT = sky(S, normalize(float3(-sd.x, 1.2f, -sd.z))) * 1.1f + m * 0.6f; ambB = sky(S, normalize(float3(-sd.x, 0.12f, -sd.z))) * 0.45f; }
        float sig = den * C.a.w, od = cloud_sun_od(p, alt0, sd, C, N, W, ju, lsteps);
        float h = saturate((alt - C.a.x) / (C.a.y - C.a.x));
        float a = 1, b = 1, k = 1, ph = 0; for (int o2 = 0; o2 < 4; o2++) { ph += a * exp(-od * b) * cloud_phase(c, k); a *= 0.56f; b *= 0.42f; k *= 0.55f; }
        float powder = mix(1.0f, 1 - exp(-od * 1.5f - den * 2), 0.35f * saturate(0.5f - 0.5f * c));
        float3 amb = mix(ambB, ambT, 0.25f + 0.75f * h) * C.d.y * mix(0.55f, 1.0f, exp(-den * 1.5f));
        float3 src = sunE * ph * powder + amb / (4 * PI) * 3.0f * 1.35f;
        float sT = exp(-sig * dt); float fade = 1 - smoothstep(C.d.z * 0.6f, C.d.z, ts); float a1 = (1 - sT) * fade;
        r.L += r.T * src * a1; wsum += r.T * a1; dsum += r.T * a1 * ts; r.T *= 1 - a1; if (r.T < 0.015f) { r.T = 0; break; }
    }
    if (wsum > 0) r.dist = dsum / wsum; return r;
}
// thin high ice clouds: colour + transmittance
inline Cloud cirrus(float3 o, float3 d, float alt0, thread const Sky& S, thread const CloudU& C, texture2d<float> W) {
    Cloud r; r.L = float3(0); r.T = 1; r.dist = 0; if (C.c.x <= 0 || d.y < 0.005f) return r; float t = shell_hit(RG + alt0, d.y, RG + 8.5f).y; float2 p = (o + d * t).xz + C.b.xz * 1.6f;
    float lod = max(log2(max(t * 0.0008f * 1024.0f / (64.0f * C.c.y), 1e-3f)), 0.0f);
    float2 q = rot2(p, 0.55f) / (64.0f * C.c.y); float2 w = W.sample(sLinR, q * 0.9f + 0.2f, level(lod)).rg; float2 w2 = W.sample(sLinR, q * 3.1f + 0.6f, level(lod)).rg; float2 x = q + w * 0.0055f + w2 * 0.0016f;
    float cov = W.sample(sLinR, q * 0.45f + 0.7f, level(lod)).r + 0.5f * W.sample(sLinR, q * 1.3f + 0.1f, level(lod)).g;
    float f = 0, a = 0.5f, fr = 1; for (int i = 0; i < 6; i++) { float an = mix(0.34f, 0.10f, float(i) / 5.0f); float4 n = W.sample(sLinR, x * fr * float2(an, 1.0f) + float(i) * 0.37f, level(max(lod + log2(fr), 0.0f))); f += a * (i & 1 ? n.g : n.r); fr *= 2.13f; a *= 0.62f; }
    float den = smoothstep(0.0f, 0.95f, f * 0.95f + cov * 0.95f + C.c.x - 0.45f); den = den * den * (0.6f + 0.4f * den); den *= smoothstep(0.015f, 0.12f, d.y);
    float c = dot(d, S.A.sun.xyz); float rr = RG + 8.5f; float3 sunE = sun_T(S.T, rr, S.A.sun.y) * S.A.tint.rgb * S.A.sun.w; float od = den * 0.85f;
    r.L = (sunE * (0.75f * hg(c, 0.70f) + 0.25f * hg(c, 0.0f)) * 1.5f + multi(S.M, rr, S.A.sun.y) * S.A.tint.rgb * S.A.sun.w * 0.9f) * (1 - exp(-od)); r.T = exp(-od); r.dist = t; return r;
}
// sky, cirrus and clouds in one direction (no solar disc); T returns the transmittance to space
inline float3 sky_clouds(float3 d, float alt0, thread const Sky& S, thread const CloudU& C, texture3d<float> N, texture2d<float> W, float j, int steps, int lsteps, bool fine, thread float& T) {
    float3 bg = sky(S, d); Cloud ci = cirrus(float3(0), d, alt0, S, C, W);
    // what the atmosphere between us and the layer adds and removes
    float3 L = bg; T = 1;
    if (C.c.x > 0 && ci.T < 1) { Air a = aerial(S, float3(0), d, ci.dist * 1e3f, 1, 0.5f, 5); L = bg * mix(1.0f, ci.T, saturate(a.T.g)) + ci.L * a.T; T *= ci.T; }
    if (C.a.z > -0.5f) { Cloud cl = cloud_march(float3(0), d, alt0, 1e6f, S, C, N, W, j, steps, lsteps, fine); if (cl.T < 1) { Air a = aerial(S, float3(0), d, cl.dist * 1e3f, 1, 0.5f, 6); L = L * cl.T + (cl.L * a.T + a.L * (1 - cl.T)); T *= cl.T; } }
    return L;
}
// equirect dome: u azimuth 0..2pi (atan2(x, z)), v elevation -4°..90° with sqrt warp
inline float2 dome_uv(float3 d) { float el = asin(clamp(d.y, -1.0f, 1.0f)) + 0.07f; return float2(fract(atan2(d.x, d.z) / TAU + 1.0f), sqrt(saturate(el / (PI / 2 + 0.07f)))); }
inline float3 dome_dir(float2 uv) { float el = uv.y * uv.y * (PI / 2 + 0.07f) - 0.07f, az = uv.x * TAU; return float3(sin(az) * cos(el), sin(el), cos(az) * cos(el)); }
constexpr sampler sDome(filter::linear, mip_filter::linear, s_address::repeat, t_address::clamp_to_edge, coord::normalized);
kernel void cloud_dome(texture2d<float, access::write> o [[texture(0)]], texture2d<float> T [[texture(1)]], texture2d<float> M [[texture(2)]], texture2d<float> V [[texture(3)]], texture2d<float> W [[texture(4)]], texture3d<float> N [[texture(5)]], constant float4* P [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    Sky S; S.T = T; S.M = M; S.V = V; S.A.sun = P[0]; S.A.a = P[1]; S.A.b = P[2]; S.A.tint = P[3]; CloudU C; C.a = P[4]; C.b = P[5]; C.c = P[6]; C.d = P[7];
    float2 uv = (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()); float3 d = dome_dir(uv); float tr;
    float j = fract(52.9829189f * fract(dot(float2(g), float2(0.06711056f, 0.00583715f))));
    float3 L = sky_clouds(d, S.A.b.x, S, C, N, W, j, 64, 5, true, tr); o.write(float4(L, tr), g);
}

// low-resolution view of the sky for primary rays: rgb = sky with clouds (no disc), a = transmittance
inline float2 view_uv(constant FrameU& U, float3 d) { float z = dot(d, U.cam[3].xyz); return float2(dot(d, U.cam[1].xyz) / (z * U.cam[1].w), dot(d, U.cam[2].xyz) / (z * U.cam[3].w)) * float2(0.5f, -0.5f) / 1.06f + 0.5f; }
kernel void cloud_view(texture2d<float, access::write> o [[texture(0)]], texture2d<float> T [[texture(1)]], texture2d<float> M [[texture(2)]], texture2d<float> V [[texture(3)]], texture2d<float> W [[texture(4)]], texture3d<float> N [[texture(5)]], constant FrameU& U [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    Sky S; S.T = T; S.M = M; S.V = V; S.A = atmos_u(U); CloudU C = cloud_u(U); float3 sum = float3(0); float ts = 0; uint n = U.tile.z; float2 sz = float2(o.get_width(), o.get_height());
    for (uint i = 0; i < n; i++) { Ctx c; c.idx = i; c.seed = hash_u3(uint3(g, U.tile.w)); c.dim = 0; float2 j = ld2(c); float2 q = ((float2(g) + j) / sz * 2 - 1) * 1.06f * float2(1, -1); float3 d = normalize(U.cam[3].xyz + U.cam[1].xyz * (q.x * U.cam[1].w) + U.cam[2].xyz * (q.y * U.cam[3].w)); float tr = 1; float3 L = d.y > -0.02f ? sky_clouds(d, S.A.b.x, S, C, N, W, ld1(c), 48, 4, true, tr) : sky(S, d); sum += L; ts += tr; }
    o.write(float4(sum, ts) / float(n), g);
}
inline float3 view_sky(constant FrameU& U, texture2d<float> vs, float3 d, thread float& tr) { float4 v = vs.sample(sLinC, view_uv(U, d), level(0)); tr = v.a; return v.rgb; }
