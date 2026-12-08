// A style of the person's own (a model that makes a picture of a picture): the picture as the model sees it; what it made of this frame and of those beside it, each where what
// it shows is now; put back.
struct StyleU { float4 fit; /* the share of the model's picture that the picture fills, across and down; pixels of the picture per one of the model; how much of the frames beside */ float4 put; /* keep the colours */ };
// the picture lies in the middle of the model's, the rest is its mirror image
inline float2 st_from(constant StyleU& u, float2 s) { return (s - 0.5f) / u.fit.xy + 0.5f; }
inline float2 st_to(constant StyleU& u, float2 p) { return (p - 0.5f) * u.fit.xy + 0.5f; }
// The model sees what a display shows: light of Rec. 709 encoded as sRGB (IEC 61966-2-1:1999, 5.2). (Light of a scene or of HDR counts 1 as the white of a display.)
inline float3 st_srgb(float3 l) { const float3 a = saturate(l); return select(1.055f * powr(a, 1.0f / 2.4f) - 0.055f, 12.92f * a, a <= 0.0031308f); }
inline float3 st_linear(float3 v) { const float3 a = saturate(v); return select(powr((a + 0.055f) / 1.055f, 2.4f), a / 12.92f, a <= 0.04045f); }
inline float3 st_shown(constant EncU& e, float4 c) { return c.a > 1e-5f ? st_srgb(e.to709 * enc_decode(e, c.rgb / c.a)) : float3(0); }
// ---- what the model sees: bytes of blue, green, red
kernel void st_seen(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant StyleU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float2 sz = float2(o.get_width(), o.get_height()); const int n = clamp(int(ceil(u.fit.z)), 1, 8); float4 c = float4(0);
    for (int j = 0; j < n; j++) for (int i = 0; i < n; i++) c += t.sample(sMir, st_from(u, (float2(g) + (float2(i, j) + 0.5f) / float(n)) / sz), level(0));
    o.write(float4(st_shown(e, c / float(n * n)).bgr, 1), g);
}
kernel void st_first(texture2d<float, access::write> o [[texture(0)]], texture2d<float> s [[texture(4)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(s.read(g).rgb, 1), g); }
// ---- what it made of a frame beside this one (S), from where that shows the same: F the way there (pixels of A), A and B how bright this frame and that one are
kernel void st_add(texture2d<float, access::write> o [[texture(0)]], texture2d<float> sum [[texture(4)]], texture2d<float> S [[texture(5)]], texture2d<float> F [[texture(6)]], texture2d<float> A [[texture(7)]], texture2d<float> B [[texture(8)]], constant StyleU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 p = saturate(st_from(u, (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()))), is = 1.0f / tsize(A); const float2 f = F.sample(sLin, p, level(0)).rg, q = p + f * is;
    float off = 0; for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) { const float2 d = float2(i, j) * is * 1.5f; off += abs(B.sample(sLin, q + d, level(0)).r - A.sample(sLin, p + d, level(0)).r); } off /= 9.0f;
    // another scene (behind a cut) has something as bright as this somewhere, but not around it as well, and not all of it the same way off
    float far = 0, apart = 0; for (int j = -2; j <= 2; j++) for (int i = -2; i <= 2; i++) { const float2 d = float2(i, j) * is * 10.0f, v = F.sample(sLin, p + d, level(0)).rg; far += abs(B.sample(sLin, p + d + v * is, level(0)).r - A.sample(sLin, p + d, level(0)).r); apart += length(v - f); } far /= 25.0f; apart /= 25.0f;
    const float e = max(off, far), w = any(q < 0.0f) || any(q > 1.0f) ? 0.0f : u.fit.w * exp(-e * e / (0.035f * 0.035f) - apart * apart / 9.0f);
    o.write(sum.read(g) + float4(S.sample(sLin, st_to(u, q), level(0)).rgb * w, w), g);
}
// Catmull-Rom of the four lines around a place
inline float4 st_cubic(texture2d<float> t, float2 p) {
    const float2 sz = tsize(t), x = p * sz - 0.5f, b = floor(x), f = x - b; float4 s = float4(0);
    const float4 wx = float4(f.x * (-0.5f + f.x * (1 - 0.5f * f.x)), 1 + f.x * f.x * (-2.5f + 1.5f * f.x), f.x * (0.5f + f.x * (2 - 1.5f * f.x)), f.x * f.x * (-0.5f + 0.5f * f.x));
    const float4 wy = float4(f.y * (-0.5f + f.y * (1 - 0.5f * f.y)), 1 + f.y * f.y * (-2.5f + 1.5f * f.y), f.y * (0.5f + f.y * (2 - 1.5f * f.y)), f.y * f.y * (-0.5f + 0.5f * f.y));
    for (int j = 0; j < 4; j++) for (int i = 0; i < 4; i++) { const float4 c = t.read(uint2(clamp(int2(b) + int2(i - 1, j - 1), int2(0), int2(sz) - 1))); s += float4(c.rgb / max(c.a, 1e-4f), 1) * wx[i] * wy[j]; }
    return s;
}
// ---- put back
kernel void st_put(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> sum [[texture(5)]], constant StyleU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 c = t.read(g); if (c.a <= 1e-5f) { o.write(c, g); return; }
    float3 v = saturate(st_cubic(sum, st_to(u, (float2(g) + 0.5f) / tsize(t))).rgb);
    // the colours of the picture, as bright as the style makes them
    if (u.put.x > 0.5f) { const float3 was = st_shown(e, c); v = saturate(was + dot(v - was, LUMA)); }
    o.write(float4(enc_encode(e, e.from709 * st_linear(v)) * c.a, c.a), g);
}
