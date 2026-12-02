// Light effects: everything happens in linear light; the picture is premultiplied code values in and out.
struct BrightU { float4 a; /* threshold, knee, factor, limit (0 none) */ float4 tint; /* rgb, saturation */ float4 b; /* light -> units of the threshold, dim (0 none) */ };
// what is brighter than the threshold (soft knee), tinted, at 1/f size
inline float3 bright_part(float3 c, float thr, float knee) {
    float l = max3(c.r, c.g, c.b), k = max(thr * knee, 1e-4f), s = clamp(l - thr + k, 0.0f, 2 * k); s = s * s / (4 * k + 1e-5f);
    return c * (max(s, l - thr) / max(l, 1e-5f));
}
// what is dim counts less, the darker the less
inline float lit_share(float3 c, float dim) { return dim > 0 ? sstep(0.0f, dim, max3(c.r, c.g, c.b)) : 1.0f; }
// what is far above the threshold counts less: a display picture's white at the most. `x`: the part of the light above the threshold
inline float3 limited(float3 x, float limit) { if (limit <= 0) return x; float m = max3(x.r, x.g, x.b); if (m <= limit) return x; const float u = (m - limit) / limit; return x * (limit * (1 + u / (1 + u)) / m); }
kernel void li_bright(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant BrightU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    uint f = uint(u.a.z); uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float3 s = float3(0);
    for (uint j = 0; j < f; j++) for (uint i = 0; i < f; i++) { const float3 c = max(to_linear(e, t.read(min(g * f + uint2(i, j), m))).rgb, 0.0f) * u.b.x; s += limited(bright_part(c, u.a.x, u.a.y), u.a.w) * lit_share(c, u.b.y); }
    s /= float(f * f); float l = dot(s, e.luma.rgb); s = max(l + (s - l) * (1 + u.tint.w), 0.0f) * u.tint.rgb;
    o.write(float4(s, 0), g);
}
constant int FC_BLEND [[function_constant(0)]]; // 0 add, 1 screen, 2 soft light
// light added in front of a premultiplied picture; it also glows over transparency
inline float4 add_light(float4 c, float3 h) {
    float ha = saturate(max3(h.r, h.g, h.b));
    if (FC_BLEND == 1) return float4(c.rgb + h * (1 - saturate(c.rgb)), c.a + ha * (1 - c.a));
    if (FC_BLEND == 2) { float3 b = c.a > 1e-4f ? c.rgb / c.a : float3(0); float3 g2 = sqrt(saturate(b)), s = h / (1 + h), r = b + s * (2 * (g2 - saturate(b)) + (1 - g2) * s); return float4(r * c.a, c.a); }
    return float4(c.rgb + h, c.a + ha * (1 - c.a));
}
kernel void li_glow(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> b [[texture(5)]], constant float4& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 c = t.read(g); float3 h = max(bspline(b, (float2(g) + 0.5f) * u.y, 1.0f / tsize(b)).rgb, 0.0f) * u.x;
    o.write(from_linear(e, add_light(to_linear(e, c), h)), g);
}
// ---- halation: light that went through the emulsion, scattered in the base and exposed the red layer from behind
struct HalU { float4 color; /* linear, threshold */ float4 a; /* intensity, 1/scale, spread, knee */ float4 b; /* light -> units of the threshold, limit, gain of the picture under the halo, dim */ };
kernel void li_halation(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> n [[texture(5)]], texture2d<float> w [[texture(6)]], constant HalU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 c = to_linear(e, t.read(g)); float2 p = (float2(g) + 0.5f) * u.a.y;
    float a = max(bspline(n, p, 1.0f / tsize(n)).r, 0.0f), b = max(bspline(w, p, 1.0f / tsize(w)).r, 0.0f);
    // the far part of the halo loses the shorter wavelengths first
    float3 far = u.color.rgb * mix(float3(1), float3(1, 0.45f, 0.2f), u.a.z);
    // where the light itself hits, the red layer is exposed already: only what spreads beyond shows
    const float3 lc = max(c.rgb, 0.0f) * u.b.x; float own = dot(limited(bright_part(lc, u.color.a, u.a.w), u.b.y) * lit_share(lc, u.b.w), e.luma.rgb); a = max(a - own, 0.0f); b = max(b - own, 0.0f);
    float3 h = (u.color.rgb * a * (1 - 0.5f * u.a.z) + far * b * (0.5f + 0.5f * u.a.z)) * u.a.x;
    o.write(from_linear(e, float4(c.rgb * u.b.z + h * c.a, c.a)), g);
}
// ---- light rays: the bright part smeared away from the light with decay (one of three nested combs, geometric towards the light; mode 3: even, along a way)
struct RayU { float4 a; /* centre px (way), step, taps */ float4 b; /* decay, -, -, - */ };
kernel void li_rays(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant RayU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 sz = tsize(t), is = 1.0f / sz, p = float2(g) + 0.5f, d = p - u.a.xy; float3 s = float3(0); float ws = 0; int n = int(u.a.w);
    if (FC_BLEND == 3) for (int i = 0; i < n; i++) { float x = float(i) * u.a.z, w = exp(-x * u.b.x); s += t.sample(sLin, (p - u.a.xy * x) * is, level(0)).rgb * w; ws += w; }
    else for (int i = 0; i < n; i++) { float x = float(i) * u.a.z, w = exp(-x * u.b.x); s += t.sample(sLin, (u.a.xy + d * exp(-x)) * is, level(0)).rgb * w; ws += w; }
    o.write(float4(s / ws, 0), g);
}
// what rays come from that is not what is bright: what is there (mode 0), or all light of outlines (mode 1); at half size
kernel void li_covered(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> m [[texture(5)]], constant float4& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const uint2 last = uint2(t.get_width() - 1, t.get_height() - 1); float3 s = float3(0);
    for (uint k = 0; k < 4; k++) { const uint2 q = min(g * 2 + uint2(k & 1, k >> 1), last); const float4 c = t.read(q); s += FC_BLEND == 0 ? float3(c.a) : max(to_linear(e, c).rgb, 0.0f) * m.read(q).r; }
    o.write(float4(s * 0.25f * u.rgb, 0), g);
}
// the glow of rays that tremble: bands that go with them, around the light or across their way
struct ShimU { float4 a; /* intensity, 1/scale, share, time */ float4 b; /* centre px or way, 1/height, way */ float4 c; /* seed */ };
kernel void li_shimmer(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> b [[texture(5)]], constant ShimU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float2 p = float2(g) + 0.5f; float2 q;
    if (u.b.w > 0.5f) q = float2(dot(p, float2(-u.b.y, u.b.x)) * u.b.z * 24, 0); else { const float2 d = p - u.b.xy; q = d / max(length(d), 1e-3f) * 7; }
    const float n = gnoise3(float3(q, u.a.w), uint(u.c.x)) + 0.5f * gnoise3(float3(q * 2.1f + 9, u.a.w * 1.7f), uint(u.c.x) + 31u), k = max(1 + u.a.z * 1.8f * n, 0.0f);
    float4 c = t.read(g); float3 h = max(bspline(b, p * u.a.y, 1.0f / tsize(b)).rgb, 0.0f) * (u.a.x * k);
    o.write(from_linear(e, add_light(to_linear(e, c), h)), g);
}
// ---- graduated colour filter
struct SkyU { float4 color; /* linear */ float4 a; /* position px, direction */ float4 b; /* softness px, opacity, blend, exposure */ };
kernel void li_sky(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant SkyU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); float x = dot(float2(g) + 0.5f - u.a.xy, u.a.zw) / max(u.b.x, 1.0f); float m = 1 - sstep(-0.5f, 0.5f, x);
    if (m <= 0 || s.a <= 1e-5f) { o.write(s, g); return; }
    float3 v = s.rgb / s.a, l = enc_decode(e, v) * exp2(u.b.w * m); v = u.b.w != 0 ? enc_encode(e, l) : v;
    float3 k = enc_encode(e, u.color.rgb), r = blend_rgb(uint(u.b.z), v, k);
    o.write(float4(mix(v, r, m * u.b.y) * s.a, s.a), g);
}
