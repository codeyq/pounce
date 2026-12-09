// Haze and detail as photographs have them: what is done keeps to the edges of things.
struct PhotoU { float4 a; float4 b; };
// ---- haze: a veil of the colour of the air lies over what is far. The darkest channel around a place says how much of it there is (He, Sun, Tang: Single image haze
// removal using dark channel prior, 2009), never more than the darkest channel of the place itself (Tarel, Hautiere: Fast visibility restoration, 2009)
inline float3 ph_light(constant EncU& e, float4 c) { return max(e.to709 * enc_decode(e, c.rgb / max(c.a, 1e-4f)), 0.0f); }
kernel void ph_haze_prep(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) { // a quarter of the size: light, its darkest channel
    const uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float4 s = float4(0);
    for (uint i = 0; i < 16; i++) { const float4 c = t.read(min(g * 4 + uint2(i % 4, i / 4), m)); s += float4(ph_light(e, c) * c.a, c.a); }
    const float3 l = s.a > 1e-3f ? s.rgb / s.a : float3(0); o.write(float4(l, min3(l.r, l.g, l.b)), g);
}
// the least of a neighbourhood, then the most of it: what is small and pale is gone, and everything else ends where it ended
kernel void ph_haze_open(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant PhotoU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const int2 m = int2(t.get_width(), t.get_height()) - 1, d = int2(u.a.xy); const int r = int(u.a.z); const bool most = u.a.w > 0.5f; float v = most ? -1.0f : 1e9f;
    for (int i = -r; i <= r; i++) { const float x = t.read(uint2(clamp(int2(g) + d * i, int2(0), m))).w; v = most ? max(v, x) : min(v, x); } o.write(float4(t.read(g).rgb, v), g);
}
// the light of the air: that of the haziest places
kernel void ph_haze_air(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant PhotoU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float4 s = float4(0);
    for (uint i = 0; i < 16; i++) { const uint2 q = g * 4 + uint2(i % 4, i / 4); if (any(q > m)) continue; float4 c = t.read(q); if (u.a.x < 0.5f) { const float w = pow(c.w / (c.w + 0.6f), 6.0f) + 1e-8f; c = float4(c.rgb * w, w); } s += c; }
    o.write(s, g);
}
// it has hardly a colour: that of a low sun would turn everything else to the opposite hue
inline float3 ph_air(texture2d<float> air) { const float4 a = air.read(uint2(0)); const float3 c = max(a.rgb / max(a.w, 1e-12f), 0.02f); return mix(float3(dot(c, float3(0.2126f, 0.7152f, 0.0722f))), c, 0.3f); }
kernel void ph_haze_guide(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> air [[texture(5)]], uint2 g [[thread_position_in_grid]]) { // brightness, how much haze there is
    const float3 a = ph_air(air); const float4 c = t.read(g); o.write(float4(pow(max(dot(c.rgb, float3(0.2126f, 0.7152f, 0.0722f)), 0.0f), 1.0f / 3), saturate(c.w / min3(a.r, a.g, a.b)), 0, 0), g);
}
constant float ALIKE = 0.05f; // so far apart in brightness (a cube root), two places are of two things
// as much as is around a place, up to the edges of things
kernel void ph_haze_even(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant PhotoU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const int2 m = int2(t.get_width(), t.get_height()) - 1; const float2 c = t.read(g).rg; float s = 4 * c.g, n = 4; const int d = int(u.a.x);
    for (int i = 0; i < 9; i++) { if (i == 4) continue; const int2 k = int2(i % 3 - 1, i / 3 - 1); const float2 v = t.read(uint2(clamp(int2(g) + k * d, int2(0), m))).rg; const float x = (v.r - c.r) / ALIKE, w = (k.x == 0 || k.y == 0 ? 2.0f : 1.0f) * exp(-x * x); s += v.g * w; n += w; }
    o.write(float4(c.r, s / n, 0, 0), g);
}
kernel void ph_haze(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> haze [[texture(5)]], texture2d<float> air [[texture(6)]], constant PhotoU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); if (s.a <= 1e-4f) { o.write(s, g); return; } const float3 A = ph_air(air), W = float3(0.2126f, 0.7152f, 0.0722f);
    float3 l = e.to709 * enc_decode(e, s.rgb / s.a); const float y = max(dot(l, W), 0.0f);
    // how much haze there is: of the places around that are as bright
    float h = 0, hn = 1e-5f; { const float q = pow(y, 1.0f / 3); const float2 p = (float2(g) + 0.5f) * u.a.w - 0.5f; const int2 i = int2(floor(p)) - 1, m = int2(haze.get_width(), haze.get_height()) - 1;
        for (int k = 0; k < 16; k++) { const int2 j = i + int2(k % 4, k / 4); const float2 v = haze.read(uint2(clamp(j, int2(0), m))).rg, d = (float2(j) - p) / 1.2f; const float x = (v.r - q) / ALIKE, w = exp(-dot(d, d)) * (exp(-x * x) + 1e-4f / (1 + x * x)); h += v.g * w; hn += w; } h = saturate(h / hn); }
    if (u.a.x >= 0) {
        // (every ten of it changes about as much)
        const float w = 1.43f * u.a.x / (1 + 0.55f * u.a.x) * (1 - u.a.y * (1 - sstep(0.0f, 0.06f, y)));
        // (the smaller of the two, without a corner: nothing gets black)
        const float3 q = max(l, 0.0f) / A; const float own = 0.85f * min3(q.r, q.g, q.b) + 1e-5f, near = w * h + 1e-5f, a4 = own * own * own * own, b4 = near * near * near * near, v = own * near / pow(a4 + b4, 0.25f);
        l = (l - A * v) / (1 - v);
    } else {
        const float a = -u.a.x, f = pow(a, 1.3f) * (0.035f + 0.25f * h * h); l = mix(l, A, f);
    }
    const float ry = dot(l, W); l = ry + (l - ry) * (1 + u.a.z);
    o.write(float4(enc_encode(e, e.from709 * l) * s.a, s.a), g);
}
// ---- a base that keeps edges: means of nine places, every time twice as far apart, of which only those count that are about as bright (Dammertz and others, Edge-avoiding
// A-Trous wavelet transform, 2010)
kernel void ph_base(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant PhotoU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { // u.a: distance, 1 / (range of codes)
    const float2 is = 1.0f / tsize(t), p = (float2(g) + 0.5f) * is; const float c = t.read(g).r; float s = 4 * c, n = 4;
    for (int i = 0; i < 9; i++) {
        if (i == 4) continue; const int2 d = int2(i % 3 - 1, i / 3 - 1); const float v = t.sample(sLin, p + float2(d) * u.a.x * is).r, x = (v - c) * u.a.y, w = (d.x == 0 || d.y == 0 ? 2.0f : 1.0f) * exp(-x * x); s += v * w; n += w;
    }
    o.write(float4(s / n), g);
}
// detail by its size, off such a base: what is across an edge is no detail, so nothing glows beside it
kernel void ph_detail(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> y [[texture(5)]], texture2d<float> a [[texture(6)]], texture2d<float> b [[texture(7)]], texture2d<float> c [[texture(8)]], constant PhotoU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); if (s.a <= 1e-4f) { o.write(s, g); return; }
    const float v0 = y.read(g).r, v1 = a.read(g).r, v2 = b.read(g).r, v3 = c.read(g).r;
    float d = u.a.y * (v1 - v2) + u.a.x * (v2 - v3);
    // (a pixel of an edge belongs to neither side: it would be a thin line)
    const int2 m = int2(y.get_width(), y.get_height()) - 1; const int r = int(u.b.z); float e = 0; for (int i = 0; i < 8; i++) { const int2 q = int2(i < 3 ? -1 : i > 4 ? 1 : 0, i < 3 ? i - 1 : i > 4 ? i - 6 : (i - 3) * 2 - 1) * r; e = max(e, abs(y.read(uint2(clamp(int2(g) + q, int2(0), m))).r - v0)); }
    d = d / (1 + (e / 0.04f) * (e / 0.04f)) + u.a.z * (v0 - v1) / (1 + (e / 0.1f) * (e / 0.1f));
    const float x = saturate((v3 - u.b.x) / (u.b.y - u.b.x)); d *= mix(1.0f, 4 * x * (1 - x), u.a.w);
    o.write(float4(s.rgb + d * s.a, s.a), g);
}
// ---- the colour around a place: how far red and blue lie from the brightness, as a straight line of the brightness (a guided filter)
inline float3 ph_parts(float3 c) { const float y = dot(c, LUMA); return float3(y, c.r - y, c.b - y); }
inline float3 ph_half(texture2d<float> t, uint2 g, uint i) { const uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); return ph_parts(t.read(min(g * 2 + uint2(i & 1, i >> 1), m)).rgb); }
kernel void ph_colour_first(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { float4 s = float4(0); for (uint i = 0; i < 4; i++) { const float3 p = ph_half(t, g, i); s += float4(p, p.x * p.x); } o.write(s * 0.25f, g); }
kernel void ph_colour_second(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { float2 s = float2(0); for (uint i = 0; i < 4; i++) { const float3 p = ph_half(t, g, i); s += p.x * p.yz; } o.write(float4(s * 0.25f, 0, 0), g); }
kernel void ph_colour_line(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], uint2 g [[thread_position_in_grid]]) {
    const float4 m = a.read(g); const float2 k = (b.read(g).rg - m.x * m.yz) / (max(m.w - m.x * m.x, 0.0f) + 2e-4f); o.write(float4(k, m.yz - k * m.x), g);
}
constant int FC_COLOUR [[function_constant(0)]]; // 1: of that brightness, 2: of the one that is around it, whatever its own is (which grain is too)
kernel void ph_around(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> base [[texture(5)]], texture2d<float> k [[texture(6)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); const float3 p = ph_parts(s.rgb); float2 q = p.yz; const float y = base.read(g).r;
    if (FC_COLOUR > 0) { const float4 v = bspline(k, (float2(g) + 0.5f) * 0.5f, 1.0f / tsize(k)); const float most = FC_COLOUR == 2 ? 0.08f : 0.03f; q += clamp(v.xy * (FC_COLOUR == 2 ? y : p.x) + v.zw - q, -most, most); }
    o.write(float4(y + q.x, y - (LUMA.r * q.x + LUMA.b * q.y) / LUMA.g, y + q.y, s.a), g);
}
