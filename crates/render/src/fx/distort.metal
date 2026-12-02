// Geometric effects. All of them compute, for every output pixel, where to read the input; `fetch` reads it bicubically with edge handling and
// adapts to minification, so that enlarged areas stay crisp and reduced ones do not alias.
constant int FC_MODE [[function_constant(0)]];
constant int FC_EDGE [[function_constant(1)]];

inline float4 fetch_bicubic(texture2d<float> t, float2 p, float2 sz, float2 is) {
    float2 q = edge_map(p, sz, FC_EDGE); float4 c = catmull_pm(t, q, is);
    if (FC_EDGE == 3) { float2 m = min(q, sz - q) + 0.5f; c *= saturate(m.x) * saturate(m.y); } // anti-aliased border, nothing outside
    return c;
}
// dx, dy: how far the read position moves per output pixel
inline float4 fetch(texture2d<float> t, float2 p, float2 dx, float2 dy) {
    float2 sz = tsize(t), is = 1.0f / sz; float r = max(length(dx), length(dy));
    if (r < 1.35f || !(r < 1e6f)) return fetch_bicubic(t, p, sz, is);
    int2 n = int2(int(clamp(ceil(r * 1.2f), 2.0f, 6.0f))); float4 s = float4(0);
    // steeper than that: as many along each way as it is long (48 in all), so that what is drawn together one way only is read whole that way and stays sharp across it
    if (r * 1.2f > 6) { float2 l = clamp(ceil(float2(length(dx), length(dy)) * 1.2f), 1.0f, 48.0f); l *= min(1.0f, sqrt(48 / (l.x * l.y))); n = int2(clamp(l, 1.0f, 48.0f)); }
    for (int j = 0; j < n.y; j++) for (int i = 0; i < n.x; i++) {
        float2 q = p + dx * ((float(i) + 0.5f) / float(n.x) - 0.5f) + dy * ((float(j) + 0.5f) / float(n.y) - 0.5f), m = edge_map(q, sz, FC_EDGE); float4 c = t.sample(sLin, m * is, level(0));
        if (FC_EDGE == 3) { float2 b = min(m, sz - m) + 0.5f; c *= saturate(b.x) * saturate(b.y); }
        s += c;
    }
    return s / float(n.x * n.y);
}
// ---- lens distortion (radial polynomial about a centre, radius 1 = half diagonal)
struct LensU { float4 a; /* centre px, 1/half diagonal, scale */ float4 k; /* k1, k2, -, - */ };
inline float2 lens_map(float2 p, constant LensU& u) { float2 d = (p - u.a.xy) / u.a.w; float r2 = dot(d, d) * u.a.z * u.a.z; return u.a.xy + d * (1 + u.k.x * r2 + u.k.y * r2 * r2); }
kernel void ds_lens(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant LensU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = float2(g) + 0.5f, q = lens_map(p, u); o.write(shown(fetch(t, q, lens_map(p + float2(1, 0), u) - q, lens_map(p + float2(0, 1), u) - q)), g);
}
// ---- chromatic aberration: the spectrum spread along the displacement, read bicubically
struct CaU { float4 a; /* centre px, amount px, falloff */ float4 b; /* direction, taps, 1/half diagonal */ };
kernel void ds_ca(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant CaU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = float2(g) + 0.5f, sz = tsize(t), is = 1.0f / sz, d = p - u.a.xy; float r = length(d) * u.b.w; float2 v;
    if (FC_MODE == 0) v = d * u.b.w * mix(1.0f, r, u.a.w) * u.a.z; else v = u.b.xy * u.a.z * mix(1.0f, sstep(0.0f, 1.0f, r), u.a.w);
    int n = int(u.b.z); float3 s = float3(0), a = float3(0), ws = float3(0);
    for (int i = 0; i < n; i++) { // i from red (+) to blue (-)
        float x = n == 1 ? 0.0f : float(i) / float(n - 1) * 2 - 1; float3 w = n <= 3 ? float3(x < -0.5f, abs(x) < 0.5f, x > 0.5f) : float3(saturate(-x * 1.6f + 0.1f), saturate(1 - abs(x) * 1.6f), saturate(x * 1.6f + 0.1f));
        float4 c = n <= 3 ? catmull_pm(t, p + v * x, is) : bilin(t, p + v * x, is); s += c.rgb * w; a += c.a * w; ws += w;
    }
    a /= ws; o.write(shown(float4(s / ws, max3(a.r, a.g, a.b))), g);
}
// ---- projective maps (corner pin, camera shake): output pixel -> input pixel, optionally averaged over a shutter
struct ProjU { float3x3 m[9]; float4 a; /* samples, -, -, - */ };
inline float2 proj(float3x3 m, float2 p) { float3 h = m * float3(p, 1); return h.xy / h.z; }
kernel void ds_proj(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant ProjU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = float2(g) + 0.5f; int n = int(u.a.x); float4 s = float4(0);
    // a second way of the shutter over a picture that is smeared along it: of light, which is added up as it is, and which is smooth where it is sampled
    if (FC_MODE == 3) { const float2 sz = tsize(t), is = 1.0f / sz; for (int i = 0; i < n; i++) s += t.sample(sLin, edge_map((u.m[i] * float3(p, 1)).xy, sz, FC_EDGE) * is, level(0)); o.write(shown(from_linear(e, s / float(n))), g); return; }
    for (int i = 0; i < n; i++) {
        float3 h = u.m[i] * float3(p, 1); float4 c;
        // moved, turned and enlarged: it changes the same way everywhere, and no pixel takes the place of more than one
        if (FC_MODE >= 1) { const float2 sz = tsize(t); c = fetch_bicubic(t, h.xy, sz, 1.0f / sz); }
        else { if (h.z <= 1e-6f) continue; float2 q = h.xy / h.z; c = fetch(t, q, proj(u.m[i], p + float2(1, 0)) - q, proj(u.m[i], p + float2(0, 1)) - q); }
        s += n > 1 ? to_linear(e, c) : c;
    }
    if (FC_MODE == 2) { o.write(s / float(n), g); return; }   // light, for the second way
    o.write(shown(n > 1 ? from_linear(e, s / float(n)) : s), g);
}
// the same with edges that end softly, in output pixels: the distance to each side over how fast it changes there
kernel void ds_proj_soft(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant ProjU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float2 p = float2(g) + 0.5f, sz = tsize(t); const int n = int(u.a.x); float4 s = float4(0);
    for (int i = 0; i < n; i++) {
        const float3 h = u.m[i] * float3(p, 1); if (h.z <= 1e-6f) continue; const float2 q = h.xy / h.z, dx = proj(u.m[i], p + float2(1, 0)) - q, dy = proj(u.m[i], p + float2(0, 1)) - q;
        const float2 slope = float2(length(float2(dx.x, dy.x)), length(float2(dx.y, dy.y))), d = min(q, sz - q) / max(slope, 1e-6f); const float k = sstep(0.0f, u.a.y, d.x) * sstep(0.0f, u.a.y, d.y);
        if (k <= 0) continue; const float4 c = fetch(t, q, dx, dy) * k; s += n > 1 ? to_linear(e, c) : c;
    }
    o.write(shown(n > 1 ? from_linear(e, s / float(n)) : s), g);
}
// ---- warps
struct WarpU { float4 a; /* centre px, amount, radius px */ float4 b; /* frequency, phase, cos, sin */ float4 c; /* height px, -, -, - */ };
inline float2 warp_map(float2 p, constant WarpU& u) {
    float2 d = p - u.a.xy; float r = length(d), R = u.a.w, H = u.c.x, A = u.a.z;
    float fall = sstep(1.0f, 0.0f, r / R);
    switch (FC_MODE) {
        case 0: { float w = sin(r / H * u.b.x * PI2 - u.b.y) * A * 0.03f * H * (R >= H * 3.9f ? 1.0f : fall); return p + (r > 1e-3f ? d / r : float2(0)) * w; }                                     // ripple
        case 1: { float2 n = float2(u.b.z, u.b.w); float w = sin(dot(p, n) / H * u.b.x * PI2 - u.b.y) * A * 0.05f * H; return p + float2(-n.y, n.x) * w; }                                       // wave
        case 2: return u.a.xy + d * exp(A * 1.1f * fall); // pinch (+) / bulge (-); 1.1 is the most that does not fold
        case 3: { float a = A * PI2 * fall * fall + u.b.y * fall; float c = cos(a), s = sin(a); return u.a.xy + float2(d.x * c - d.y * s, d.x * s + d.y * c); }                                  // twirl
        case 5: return p - float2(u.b.z, u.b.w) * (A * 0.25f * R * fall); // dent: pressed in from a side
        case 6: { float a = A * PI2 * fall * 0.25f / (0.25f + r / R) + u.b.y * fall, c = cos(a), s = sin(a); return u.a.xy + float2(d.x * c - d.y * s, d.x * s + d.y * c) * (1 + 0.5f * A * fall); } // vortex: turned and drawn in
        case 7: { float x = min(r / R, 1.0f); if (x >= 1 || x < 1e-4f) return p; float k = A >= 0 ? asin(x) / (0.25f * PI2) / x : sin(x * 0.25f * PI2) / x; return u.a.xy + d * mix(1.0f, k, abs(A)); } // spherize: on a ball, or in a bowl
        default: { float x = r / R; if (A >= 0) { float k = mix(1.0f, x < 1 ? tan(x * 0.5f * PI2 * 0.25f) / max(x, 1e-4f) : 1.0f, saturate(A)); return x < 1 ? u.a.xy + d * k : p; } float k = mix(1.0f, x < 1 ? atan(x) / (PI2 * 0.125f) / max(x, 1e-4f) : 1.0f, saturate(-A)); return x < 1 ? u.a.xy + d * k : p; } // fisheye
    }
}
kernel void ds_warp(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant WarpU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = float2(g) + 0.5f, q = warp_map(p, u); if (all(q == p)) { o.write(shown(t.read(g)), g); return; }
    o.write(shown(fetch(t, q, warp_map(p + float2(1, 0), u) - q, warp_map(p + float2(0, 1), u) - q)), g);
}
// ---- mirror
struct MirU { float4 a; /* centre px, axis normal */ };
kernel void ds_mirror(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant MirU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = float2(g) + 0.5f, q = p, n = u.a.zw, m = float2(-n.y, n.x), d = p - u.a.xy; float x = dot(d, n), y = dot(d, m);
    switch (FC_MODE) { case 0: if (x > 0) q -= 2 * x * n; break; case 1: if (x < 0) q -= 2 * x * n; break; case 2: if (y > 0) q -= 2 * y * m; break; case 3: if (y < 0) q -= 2 * y * m; break; default: if (x > 0) q -= 2 * x * n; if (y > 0) q -= 2 * y * m; break; }
    float2 sz = tsize(t); o.write(shown(all(q == p) ? t.read(g) : fetch_bicubic(t, q, sz, 1.0f / sz)), g);
}
// ---- kaleidoscope
struct KalU { float4 a; /* centre px, segments, angle */ float4 b; /* source rotation, 1/zoom, -, - */ };
inline float2 kal_map(float2 p, constant KalU& u) {
    float2 d = p - u.a.xy; float r = length(d), seg = PI2 / u.a.z, th = atan2(d.y, d.x) - u.a.w; th -= seg * floor(th / seg); th = abs(th - seg * 0.5f);
    th += u.b.x; return u.a.xy + r * u.b.y * float2(cos(th), sin(th));
}
kernel void ds_kaleido(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant KalU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    // the folds are creases of the map: supersampling keeps them smooth, more of it where the picture is reduced
    float2 p = float2(g) + 0.5f, sz = tsize(t), is = 1.0f / sz; float4 s = float4(0); int n = int(clamp(ceil(u.b.y * 1.2f), 2.0f, 6.0f));
    for (int j = 0; j < n; j++) for (int i = 0; i < n; i++) { float2 q = kal_map(p + (float2(i, j) + 0.5f) / float(n) - 0.5f, u); s += u.b.y < 1.2f ? fetch_bicubic(t, q, sz, is) : t.sample(sLin, edge_map(q, sz, FC_EDGE) * is, level(0)); }
    o.write(shown(s / float(n * n)), g);
}
