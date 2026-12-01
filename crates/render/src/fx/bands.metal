// Contrast by the size of detail, and light scattered by a filter in front of the lens.
struct BandsU { float4 a; /* gains of structure, clarity, texture, midtones only */ float4 b; /* range of codes: black, white, how large a detail may be */ };
inline float band_at(texture2d<float> t, uint2 g) { float4 c = t.read(g); return c.g > 1e-4f ? c.r / c.g : 0.0f; }
inline float tame(float d, float most) { float x = d / most; return d / (1 + x * x); } // what is large (edges) is raised less: no rims
kernel void bd_clarity(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> y [[texture(5)]], texture2d<float> a [[texture(6)]], texture2d<float> b [[texture(7)]], texture2d<float> c [[texture(8)]], constant BandsU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); if (s.a <= 1e-4f) { o.write(s, g); return; }
    const float v0 = band_at(y, g), v1 = band_at(a, g), v2 = band_at(b, g), v3 = band_at(c, g), most = u.b.z;
    float d = u.a.z * tame(v0 - v1, most) + u.a.y * tame(v1 - v2, most) + u.a.x * tame(v2 - v3, most);
    const float x = saturate((v3 - u.b.x) / (u.b.y - u.b.x)); d *= mix(1.0f, 4 * x * (1 - x), u.a.w);
    o.write(float4(s.rgb + d * s.a, s.a), g);
}
// ---- diffusion: a share of the light leaves its place. Light of bright places more than that of dark ones, when that is asked for
struct DiffU { float4 a; /* share, favour highlights, veil, size of the halo's texels */ };
inline float scattered(float3 l, constant DiffU& u) { const float m = max3(l.r, l.g, l.b); return u.a.x * mix(1.0f, sstep(0.0f, 1.0f, m), u.a.y); }
constant int FC_STEP [[function_constant(0)]];
kernel void bd_scatter(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant DiffU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float4 s = float4(0);
    const uint n = uint(FC_STEP); for (uint k = 0; k < n * n; k++) { float4 c = to_linear(e, t.read(min(g * n + uint2(k % n, k / n), m))); s += float4(c.rgb * scattered(c.a > 1e-4f ? c.rgb / c.a : float3(0), u), c.a); }
    o.write(s / float(n * n), g);
}
kernel void bd_diffuse(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> h [[texture(5)]], texture2d<float> w [[texture(6)]], constant DiffU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 c = to_linear(e, t.read(g)); if (c.a <= 1e-5f) { o.write(float4(0), g); return; } const float2 p = float2(g) + 0.5f;
    float4 x = bspline(h, p * u.a.w, 1.0f / tsize(h)); x.rgb = max(x.rgb, 0.0f) * (x.a > 1e-4f ? c.a / x.a : 0.0f);
    float3 r = c.rgb * (1 - scattered(c.rgb / c.a, u)) + x.rgb;
    // the veil: light of the whole picture lies over its blacks
    if (u.a.z > 0) { float4 v = bspline(w, p / tsize(t) * tsize(w), 1.0f / tsize(w)); r = mix(r, max(v.rgb, 0.0f) * (v.a > 1e-4f ? c.a / v.a : 0.0f), u.a.z); }
    o.write(from_linear(e, float4(r, c.a)), g);
}
