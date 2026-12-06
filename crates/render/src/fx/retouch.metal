// Repaired places of a photograph: each in a part of the picture of its own. Places are told in heights of the photo.
struct RtU {
    float4 photo[2];  // frame px -> photo (heights; rows: x, y, shift, -)
    float4 at;        // left, top of the part in the picture; px of the picture in a height; points of the stroke
    float4 spot;      // radius, soft, amount, how: 0 removed or healed, 1 cloned, 2 red eye
    float4 from;      // where it is taken from, px (patches: a part of a cell to the right); patches: 1 (2: with light of their own), -
    float4 area;      // of the patches: left, top, and cells in a height (x, y)
    float4 grid;      // cells: w, h; a part of a cell down, px
};
inline float rt_far(float2 q, constant float2* p, int n) {
    float d = 1e9f; if (n == 1) return distance(q, p[0]);
    for (int i = 0; i + 1 < n; i++) { const float2 e = p[i + 1] - p[i], v = q - p[i]; d = min(d, distance(v, e * saturate(dot(v, e) / max(dot(e, e), 1e-12f)))); }
    return d;
}
inline float2 rt_photo(constant RtU& u, float2 p) { return float2(dot(u.photo[0].xyz, float3(p, 1)), dot(u.photo[1].xyz, float3(p, 1))); }
inline int2 rt_way(constant RtU& u, constant int2* w, int2 c) { return all(c >= 0) && c.x < int(u.grid.x) && c.y < int(u.grid.y) ? w[c.y * int(u.grid.x) + c.x] : int2(INT_MIN); }
// (ways are told in parts of cells: at the rim of a photo one can end a few pixels outside of it, where nothing is; the nearest place inside is meant)
inline float4 rt_inside(texture2d<float> t, constant RtU& u, int2 at, float4 x) {
    const float2 a = normalize(u.from.xy + float2(1e-6f, 0)), b = normalize(u.grid.zw + float2(0, 1e-6f)); const int2 size = int2(t.get_width(), t.get_height());
    for (int n = 1; n <= 24 && x.a < 0.5f; n++) for (int k = 0; k < 4 && x.a < 0.5f; k++) {
        const int2 q = at + int2(rint((k < 2 ? b : a) * float(k & 1 ? n : -n))); if (all(q >= 0) && all(q < size)) x = t.read(uint2(q));
    }
    return x;
}
// what is laid there (straight colour), and how much of it there is
inline float4 rt_source(texture2d<float> t, constant RtU& u, constant EncU& e, constant int2* w, constant float4* l, int2 p, float2 q) {
    const int2 top = int2(t.get_width(), t.get_height()) - 1;
    if (u.from.z < 0.5f) { const float4 c = t.read(uint2(clamp(p + int2(rint(u.from.xy)), int2(0), top))); return float4(c.rgb / max(c.a, 1e-4f), c.a > 0.5f); }
    const float2 c = (q - u.area.xy) * u.area.zw - 0.5f, k = fract(c); const int2 b = int2(floor(c)); float4 s = float4(0); float all = 0;
    for (int i = 0; i < 4; i++) {
        const int2 o = int2(i & 1, i >> 1), v = rt_way(u, w, b + o); float a = (o.x ? k.x : 1 - k.x) * (o.y ? k.y : 1 - k.y); if (v.x == INT_MIN || a <= 0) continue;
        // (seams are as wide as half a cell: between two ways nothing becomes soft that is not at one)
        const int2 at = clamp(p + int2(rint(float(v.x) * u.from.xy + float(v.y) * u.grid.zw)), int2(0), top); const float4 x = rt_inside(t, u, at, t.read(uint2(at))); const float g = a * a * a;
        float3 v3 = x.rgb / max(x.a, 1e-4f); if (u.from.z > 1.5f) { const int2 n = b + o; const float3 k3 = l[n.y * int(u.grid.x) + n.x].rgb; if (any(k3 != 0)) v3 = from_linear(e, float4(to_linear(e, float4(v3, 1)).rgb * exp(k3), 1)).rgb; }
        s += float4(v3, 1) * g; all += a;
    }
    return s.a > 0 ? float4(s.rgb / s.a, all) : float4(0);
}
inline float rt_cover(constant RtU& u, constant float2* path, float2 q, float has) {
    const int n = int(u.at.w); if (n == 0) return sstep(0.35f, 0.75f, has);
    const float d = rt_far(q, path, n), px = 1 / u.at.z, rim = max(u.spot.x * u.spot.y, px); return saturate((u.spot.x - d) / rim + (rim <= px ? 0.5f : 0.0f));
}
// how what is laid there differs from what is around it. u.from.w: e is what was found first, and what is far from that counts less
kernel void rt_seam(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> e [[texture(5)]], constant RtU& u [[buffer(0)]], constant EncU& enc [[buffer(1)]], constant float2* path [[buffer(3)]], constant int2* ways [[buffer(4)]], constant float4* lit [[buffer(5)]], uint2 g [[thread_position_in_grid]]) {
    const int2 p = int2(g) + int2(u.at.xy); const float2 q = rt_photo(u, float2(p) + 0.5f); const float4 s = rt_source(t, u, enc, ways, lit, p, q), c = t.read(uint2(p));
    const int n = int(u.at.w); const float ring = max(u.spot.x * 0.35f, 3 / u.at.z);
    // beside a patchwork nothing is copied: there its rim is
    const float d = n > 0 ? rt_far(q, path, n) - u.spot.x : 0; const bool at = n > 0 ? d > -0.5f / u.at.z && d < ring : s.a > 0.05f && s.a < 0.6f;
    const float3 v = c.rgb / max(c.a, 1e-4f) - s.rgb; float k = at && s.a > 0.02f && c.a > 0.5f ? 1.0f : 0.0f;
    if (u.from.w > 0.5f && k > 0) { const float3 d = abs(v - e.read(g).rgb); const float far = max3(d.r, d.g, d.b) / 0.035f; k = 1 / (1 + far * far * far * far); if (k < 0.1f) k = 0; }
    o.write(float4(v * k, k), g);
}
kernel void rt_lay(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> seam [[texture(5)]], constant RtU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], constant float2* path [[buffer(3)]], constant int2* ways [[buffer(4)]], constant float4* lit [[buffer(5)]], uint2 g [[thread_position_in_grid]]) {
    const int2 p = int2(g) + int2(u.at.xy); const float4 c = t.read(uint2(p)); const float2 q = rt_photo(u, float2(p) + 0.5f);
    if (u.spot.w == 2) { // red that is lit from behind becomes as dark as the rest of it (skin and brown eyes are below 1.9)
        const float k = rt_cover(u, path, q, 0) * u.spot.z; if (k <= 0 || c.a <= 0) { o.write(c, g); return; }
        float4 l = to_linear(e, float4(c.rgb / c.a, 1)); const float o2 = max(l.g, l.b), red = sstep(1.8f, 2.6f, l.r / max(o2, 1e-4f)); l.rgb = mix(l.rgb, float3(0.5f * (l.g + l.b)), red * k); o.write(float4(from_linear(e, l).rgb * c.a, c.a), g); return;
    }
    const float4 s = rt_source(t, u, e, ways, lit, p, q); const float k = rt_cover(u, path, q, s.a) * u.spot.z * (s.a > 0 ? 1.0f : 0.0f); if (k <= 0) { o.write(c, g); return; }
    const float3 v = s.rgb + (u.spot.w == 1 || u.from.z > 1.5f ? float3(0) : seam.read(g).rgb); o.write(float4(mix(c.rgb, v * c.a, k), c.a), g);
}
kernel void rt_put(texture2d<float, access::write> o [[texture(0)]], texture2d<float> s [[texture(4)]], constant RtU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(s.read(g), g + uint2(u.at.xy)); }
kernel void rt_copy(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { o.write(t.read(g), g); }
