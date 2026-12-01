// ======================================================================= asset generation and post
// tiling gradient noise helpers
inline float gnoise_t(float2 p, int per, uint s) {
    int2 i = int2(floor(p)); float2 f = p - floor(p), u = quint(f);
    #define W(q) (((q) % per + per) % per)
    float a = dot(grad2(W(i), s), f), b = dot(grad2(W(i + int2(1, 0)), s), f - float2(1, 0)), c = dot(grad2(W(i + int2(0, 1)), s), f - float2(0, 1)), d = dot(grad2(W(i + 1), s), f - 1);
    #undef W
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y) * 1.41f;
}
inline float2 worley_t(float2 p, int per, uint s) {
    int2 i = int2(floor(p)); float2 f = p - floor(p); float m = 9, m2 = 9;
    for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) { int2 c = int2(x, y), q = ((i + c) % per + per) % per; float2 o = float2(c) + hash3i(q, s).xy - f; float d = dot(o, o); if (d < m) { m2 = m; m = d; } else m2 = min(m2, d); }
    return sqrt(float2(m, m2));
}
// RGBA: gradient noise A, gradient noise B, worley F1, worley F2-F1. 1024², 64 cells per tile.
kernel void gen_noise2(texture2d<float, access::write> o [[texture(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = (float2(g) + 0.5f) / 1024.0f * 64.0f; float2 w = worley_t(p, 64, 5);
    o.write(float4(gnoise_t(p, 64, 1), gnoise_t(p, 64, 2), w.x, w.y - w.x), g);
}
inline float gnoise3_t(float3 p, int per) {
    int3 i = int3(floor(p)); float3 f = p - floor(p), u = quint(f);
    #define G(a, b, c) dot(hash33i((((i + int3(a, b, c)) % per) + per) % per) * 2 - 1, f - float3(a, b, c))
    float r = mix(mix(mix(G(0, 0, 0), G(1, 0, 0), u.x), mix(G(0, 1, 0), G(1, 1, 0), u.x), u.y), mix(mix(G(0, 0, 1), G(1, 0, 1), u.x), mix(G(0, 1, 1), G(1, 1, 1), u.x), u.y), u.z);
    #undef G
    return r * 1.15f;
}
// 128³ RGBA: perlin-worley, worley fbm mid, worley fbm high, gradient fbm
kernel void gen_noise3(device float4* o [[buffer(0)]], constant uint4& a [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    uint n = a.x; float3 p = (float3(g.x, g.y % n, g.y / n) + 0.5f) / float(n);
    float pf = 0, am = 0.5f; int fr = 4; for (int i = 0; i < 3; i++) { pf += am * gnoise3_t(p * float(fr), fr); am *= 0.5f; fr *= 2; }
    float w0 = (1 - worley3(p * 4, 4)) * 0.625f + (1 - worley3(p * 8, 8)) * 0.25f + (1 - worley3(p * 16, 16)) * 0.125f;
    float w1 = (1 - worley3(p * 8, 8)) * 0.68f + (1 - worley3(p * 16, 16)) * 0.32f;
    float w2 = (1 - worley3(p * 16, 16)) * 0.72f + (1 - worley3(p * 24, 24)) * 0.28f;
    float p01 = saturate(0.5f + pf * 1.5f), x = w0 + p01 * (1 - w0); float pw = saturate((x - 0.74f) / 0.12f * 0.2f + 0.5f);
    o[g.y * n + g.x] = float4(pw, w1, w2, pf);
}
// ---- bloom / veiling glare: energy conserving multi-scale PSF
kernel void down2(texture2d<float> s [[texture(0)]], texture2d<float, access::write> o [[texture(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 d = 1.0f / float2(s.get_width(), s.get_height()), uv = (float2(g) * 2 + 1) * d; float3 c = float3(0);
    const float w[4] = {0.125f, 0.375f, 0.375f, 0.125f};
    for (int j = 0; j < 4; j++) for (int i = 0; i < 4; i++) c += w[i] * w[j] * s.sample(sLinC, uv + (float2(i, j) - 1.5f) * d, level(0)).rgb;
    o.write(float4(c, 1), g);
}
kernel void up2(texture2d<float> lo [[texture(0)]], texture2d<float> hi [[texture(1)]], texture2d<float, access::write> o [[texture(2)]], constant float4& k [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 uv = (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()), d = 1.0f / float2(lo.get_width(), lo.get_height()); float3 c = float3(0);
    const float w[3] = {0.25f, 0.5f, 0.25f};
    for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) c += w[i + 1] * w[j + 1] * lo.sample(sLinC, uv + float2(i, j) * d, level(0)).rgb;
    float3 h = hi.read(g).rgb;
    o.write(float4(mix(h, c, k.x), 1), g);
}
// ---- lens: lateral CA, vignette, veiling glare (texture 1 = half-res glare pyramid result)
struct LensU { float4 a; /* bloom mix, CA px at corner, vignette, exposure gain */ float4 wb; /* rgb gain */ };
kernel void lens(texture2d<float> s [[texture(0)]], texture2d<float> gl [[texture(1)]], texture2d<float, access::write> o [[texture(2)]], constant LensU& L [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 r = float2(s.get_width(), s.get_height()), uv = (float2(g) + 0.5f) / r, c = (uv - 0.5f) * float2(1, r.y / r.x) * 2; float r2 = dot(c, c);
    float3 v;
    if (L.a.y > 0) { float2 k = (uv - 0.5f) * r2 * L.a.y / r.x * 2; v = float3(s.sample(sLinC, uv + k, level(0)).r, s.read(g).g, s.sample(sLinC, uv - k, level(0)).b); } else v = s.read(g).rgb;
    float3 b = gl.sample(sLinC, uv, level(0)).rgb;
    v = mix(v, b, L.a.x);
    v *= 1.0f / sq(1 + L.a.z * r2 * 0.75f);
    o.write(float4(v * L.a.w * L.wb.rgb, 1), g);
}
kernel void copy_region(texture2d<float> s [[texture(0)]], texture2d<float, access::write> o [[texture(1)]], uint2 g [[thread_position_in_grid]]) { o.write(s.sample(sLinC, (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()), level(0)), g); }
