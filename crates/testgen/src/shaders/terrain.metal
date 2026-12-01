// ======================================================================= heightfield tracing with a max pyramid
struct Terr { texture2d<float> H, aux, sh; device const float* P; float size, dx; int n; float hmin, hmax; };
inline Terr terr_init(texture2d<float> H, texture2d<float> aux, texture2d<float> sh, device const float* P, float4 a) { Terr T; T.H = H; T.aux = aux; T.sh = sh; T.P = P; T.size = a.x; T.n = int(a.y); T.dx = a.x / a.y; T.hmin = a.z; T.hmax = a.w; return T; }
inline float2 terr_uv(thread const Terr& T, float2 xz) { return xz / T.size + 0.5f; }
inline float terr_h(thread const Terr& T, float2 xz, float lod) { return T.H.sample(sLinC, terr_uv(T, xz), level(lod)).r; }
// bicubic B-spline height: smooth normals under magnification
inline float terr_hc(thread const Terr& T, float2 xz) {
    float2 st = terr_uv(T, xz) * float(T.n) - 0.5f, i = floor(st), f = st - i; float2 f2 = f * f, f3 = f2 * f; float2 w0 = (1 - f) * (1 - f) * (1 - f) / 6, w1 = (3 * f3 - 6 * f2 + 4) / 6, w3 = f3 / 6, w2 = 1 - w0 - w1 - w3;
    float2 g0 = w0 + w1, g1 = w2 + w3, h0 = (i - 0.5f + w1 / g0) / float(T.n), h1 = (i + 1.5f + w3 / g1) / float(T.n);
    return g0.y * (g0.x * T.H.sample(sLinC, h0, level(0)).r + g1.x * T.H.sample(sLinC, float2(h1.x, h0.y), level(0)).r) + g1.y * (g0.x * T.H.sample(sLinC, float2(h0.x, h1.y), level(0)).r + g1.x * T.H.sample(sLinC, h1, level(0)).r);
}
inline float3 terr_n(thread const Terr& T, float2 xz, float e) { e = max(e, T.dx); float lod = max(log2(e / T.dx), 0.0f); float a = terr_h(T, xz + float2(e, 0), lod), b = terr_h(T, xz - float2(e, 0), lod), c = terr_h(T, xz + float2(0, e), lod), d = terr_h(T, xz - float2(0, e), lod); return normalize(float3(b - a, 2 * e, d - c)); }
inline int pyr_off(int n, int L) { int m = n >> L; return (4 * n * n - 4 * m * m) / 3; }
// first intersection with terrain + off in [t0, t1]
inline bool terr_trace(thread const Terr& T, float3 o, float3 d, float t0, float t1, float off, int maxSteps, thread float& tHit) {
    int n = T.n; float inv = 1.0f / T.dx; float2 go = (o.xz + T.size * 0.5f) * inv - 0.5f, gd = d.xz * inv; gd = select(gd, float2(1e-7f), abs(gd) < 1e-7f);
    float2 ta = (0.001f - go) / gd, tb = (float(n) - 1.001f - go) / gd, tl = min(ta, tb), th = max(ta, tb); float t = max(t0, max(tl.x, tl.y)), te = min(t1, min(th.x, th.y)); if (te <= t) return false;
    if (d.y > 0) { te = min(te, (T.hmax + off - o.y) / d.y); } else if (o.y + d.y * t > T.hmax + off) t = max(t, (T.hmax + off - o.y) / d.y);
    int top = 8; int L = 5; float2 st = step(0.0f, gd);
    for (int it = 0; it < maxSteps && t < te; it++) {
        float tq = t + (t * 1.5e-6f + 2e-3f); float2 g = go + gd * tq; float cs = float(1 << L); int2 c = int2(floor(g / cs)); int m = n >> L; c = clamp(c, int2(0), int2(m - 1));
        float2 tx = ((float2(c) + st) * cs - go) / gd; float tn = min(min(tx.x, tx.y), te); tn = max(tn, tq);
        float y0 = o.y + d.y * t - off, y1 = o.y + d.y * tn - off; float hm = T.P[pyr_off(n, L) + c.y * m + c.x];
        if (min(y0, y1) > hm) { t = tn; L = min(L + 1, top); }
        else if (L > 0) { if (d.y < 0 && y0 > hm) t = max(t, min((hm + off - o.y) / d.y, tn)); L--; }
        else {
            int2 c1 = min(c + 1, int2(n - 1)); float h00 = T.H.read(uint2(c)).r, h10 = T.H.read(uint2(c1.x, c.y)).r, h01 = T.H.read(uint2(c.x, c1.y)).r, h11 = T.H.read(uint2(c1)).r;
            float2 fa = saturate(go + gd * t - float2(c)), fb = saturate(go + gd * tn - float2(c)); float ea = y0 - mix(mix(h00, h10, fa.x), mix(h01, h11, fa.x), fa.y), eb = y1 - mix(mix(h00, h10, fb.x), mix(h01, h11, fb.x), fb.y);
            if (ea <= 0) { tHit = t; return true; }
            if (eb <= 0) { float a = t, b = tn; for (int k = 0; k < 3; k++) { float tm = mix(a, b, ea / (ea - eb)); float2 f = saturate(go + gd * tm - float2(c)); float em = o.y + d.y * tm - off - mix(mix(h00, h10, f.x), mix(h01, h11, f.x), f.y); if (em <= 0) { b = tm; eb = em; } else { a = tm; ea = em; } } tHit = mix(a, b, ea / (ea - eb)); return true; }
            t = tn; L = 1;
        }
    }
    return false;
}
// fraction of the sun visible from a point (terrain shadow with penumbra)
inline float terr_sun(thread const Terr& T, float3 p, float lod) { float2 uv = terr_uv(T, p.xz); if (any(uv < 0) || any(uv > 1)) return 1; float2 s = T.sh.sample(sLinC, uv, level(lod)).rg; float w = 1.5f + s.g * 0.0050f + exp2(lod) * 1.0f; return smoothstep(-w, w, p.y - s.r); }

kernel void terrain_aux(texture2d<float> H [[texture(0)]], texture2d<float> flow [[texture(1)]], texture2d<float, access::write> o [[texture(2)]], constant float4& a [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    // R: sky visibility, G: log10 drainage area, B: convexity (small scale), A: convexity (large scale)
    float2 uv = (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()); float size = a.x, dx = a.x / a.y; float h = H.sample(sLinC, uv, level(0)).r; float vis = 0; const int ND = 16;
    for (int i = 0; i < ND; i++) { float an = (float(i) + 0.5f) / float(ND) * TAU; float2 d = float2(cos(an), sin(an)); float mx = 0; float s = dx * 2; for (int k = 0; k < 16; k++) { float lod = max(log2(s * 0.25f / dx), 0.0f); float hh = H.sample(sLinC, uv + d * s / size, level(lod)).r; mx = max(mx, (hh - h) / s); s *= 1.5f; } vis += 1 - mx * mx / (1 + mx * mx); }
    float c1 = H.sample(sLinC, uv, level(4)).r, c2 = H.sample(sLinC, uv, level(6.5f)).r;
    o.write(float4(vis / float(ND), flow.sample(sLinC, uv).r, (h - c1) / (dx * 8), (h - c2) / (dx * 45)), g);
}
kernel void terrain_shadow(texture2d<float> H [[texture(0)]], texture2d<float, access::write> o [[texture(1)]], constant float4* a [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 uv = (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()); float size = a[0].x, dx = a[0].x / a[0].y; float3 sd = a[1].xyz; float l = max(length(sd.xz), 1e-4f); float2 d = sd.xz / l; float tanE = sd.y / l;
    float best = -1e5f, bs = 0; float s = dx * 1.5f; for (int i = 0; i < 400; i++) { float2 u = uv + d * s / size; if (any(u < 0) || any(u > 1)) break; if (s * tanE > a[0].w - a[0].z) break; float lod = max(log2(s * 0.018f / dx), 0.0f); float v = H.sample(sLinC, u, level(lod)).r - s * tanE; if (v > best) { best = v; bs = s; } s += max(dx, s * 0.018f); }
    o.write(float4(best, bs, 0, 0), g);
}

// gullies and ribs that follow the fall line at several scales (stripe noise oriented by the local slope), added to an upsampled base
inline float3 gully(float2 p, float2 dir, uint s) {
    int2 ip = int2(floor(p)); float2 fp = p - floor(p); float3 va = float3(0); float wt = 0;
    for (int i = -2; i <= 1; i++) for (int j = -2; j <= 1; j++) { int2 o = int2(i, j); float2 h = (hash3i(ip - o, s).xy - 0.5f) * 0.9f; float2 pp = fp + float2(o) - h; float w = exp(-dot(pp, pp) * 2.0f); wt += w; float m = dot(pp, dir) * TAU; va += float3(cos(m), -sin(m) * TAU * dir) * w; }
    return va / wt;
}
struct DetailU { float4 a; /* size, n out, first wavelength m, amplitude m */ float4 b; /* slope gain, branch gain, seed, min height */ float4 c; /* roughness amplitude, -, -, - */ };
kernel void terrain_detail(texture2d<float> H [[texture(0)]], device float* o [[buffer(0)]], constant DetailU& u [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    int n = int(u.a.y); float size = u.a.x; float2 uv = (float2(g) + 0.5f) / float(n), xz = (uv - 0.5f) * size; Terr T; T.H = H; T.size = size; T.n = int(H.get_width()); T.dx = size / float(T.n);
    float h = terr_hc(T, xz); float e = T.dx * 1.5f; float2 gr = float2(terr_hc(T, xz + float2(e, 0)) - terr_hc(T, xz - float2(e, 0)), terr_hc(T, xz + float2(0, e)) - terr_hc(T, xz - float2(0, e))) / (2 * e); float sl = length(gr); float2 perp = float2(gr.y, -gr.x) * u.b.x / (0.35f + sl);
    float2 warp = float2(gnoise(xz / 410.0f, 3), gnoise(xz / 410.0f, 4)) * 60.0f; float2 p = (xz + warp) / u.a.z; float a = 1, f = 1; float3 acc = float3(0); float wt = 0;
    for (int i = 0; i < 6; i++) { float3 v = gully(p * f, perp + float2(acc.z, -acc.y) * u.b.y, uint(u.b.z) + uint(i) * 31u); acc += v * a * float3(1, f * 0.16f, f * 0.16f); wt += a; a *= 0.50f; f *= 1.93f; }
    float m = smoothstep(0.06f, 0.65f, sl) * smoothstep(u.b.w, u.b.w + 60.0f, h); float rough = (ridged(xz / 46.0f, 5, 11) - 0.35f) * u.c.x * smoothstep(0.35f, 1.0f, sl) * smoothstep(u.b.w, u.b.w + 30.0f, h);
    o[g.y * n + g.x] = h + (acc.x / wt) * u.a.w * m * (0.4f + 0.6f * saturate(sl)) + rough;
}
