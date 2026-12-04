// A graphic on a surface that bends: a mesh of cells, each with its place on the graphic.
struct CellU { float4 a; /* corners: top left, top right */ float4 b; /* bottom right, bottom left */ float4 c; /* where the cell begins on the graphic, its size */ float4 d; /* first pixel, how far beyond its edges: left/top, right/bottom as bits */ };
// the place in a bilinear cell: by Newton's steps
inline float2 sf_inverse(float2 p, float2 a, float2 b, float2 c, float2 d) {
    float2 s = float2(0.5f); for (int i = 0; i < 8; i++) { const float2 q = mix(mix(a, b, s.x), mix(d, c, s.x), s.y) - p, du = mix(b - a, c - d, s.y), dv = mix(d - a, c - b, s.x); const float det = du.x * dv.y - du.y * dv.x; if (abs(det) < 1e-9f) break; const float2 st = float2(dv.y * q.x - dv.x * q.y, du.x * q.y - du.y * q.x) / det; s = clamp(s - st, -1.0f, 2.0f); if (dot(st, st) < 1e-12f) break; }
    return s;
}
kernel void sf_clear(texture2d<float, access::write> o [[texture(0)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(-100), g); }
kernel void sf_cell(texture2d<float, access::write> o [[texture(0)]], constant CellU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const uint2 at = g + uint2(u.d.xy); if (at.x >= o.get_width() || at.y >= o.get_height()) return; const float2 s = sf_inverse(float2(at) + 0.5f, u.a.xy, u.a.zw, u.b.xy, u.b.zw);
    const uint f = uint(u.d.z); const float e = 1e-4f, w = 0.35f; const float2 lo = float2(f & 1 ? -w : -e, f & 2 ? -w : -e), hi = float2(f & 4 ? 1 + w : 1 + e, f & 8 ? 1 + w : 1 + e);
    if (all(s >= lo) && all(s <= hi)) o.write(float4(u.c.xy + s * u.c.zw, 0, 0), at);
}
struct SurfU { float4 a; /* opacity, share of light, share hidden, mesh */ float4 b; /* cells, white, half a line of the mesh */ };
inline float3 sf_blend(int m, float3 b, float3 s) {
    if (m == 1) return b * s; if (m == 2) return 1 - (1 - b) * (1 - s);
    if (m == 3) return select(1 - 2 * (1 - b) * (1 - s), 2 * b * s, b < 0.5f);
    if (m == 4) return select(b + (2 * s - 1) * (select(sqrt(max(b, 0.0f)), ((16 * b - 12) * b + 4) * b, b <= 0.25f) - b), b - (1 - 2 * s) * b * (1 - b), s <= 0.5f);
    return s;
}
constant int FC_MODE [[function_constant(0)]];
kernel void sf_lay(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> uv [[texture(5)]], texture2d<float> pic [[texture(6)]], texture2d<float> hid [[texture(7)]], texture2d<float> soft [[texture(8)]], constant SurfU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 c = t.read(g); const float2 p = uv.read(g).rg; if (p.x < -50) { o.write(c, g); return; }
    const uint2 m = uint2(uv.get_width() - 1, uv.get_height() - 1); const float2 x1 = uv.read(min(g + uint2(1, 0), m)).rg, x0 = uv.read(g.x > 0 ? g - uint2(1, 0) : g).rg, y1 = uv.read(min(g + uint2(0, 1), m)).rg, y0 = uv.read(g.y > 0 ? g - uint2(0, 1) : g).rg;
    float2 dx = x1.x > -50 && x0.x > -50 && g.x > 0 && g.x < m.x ? (x1 - x0) * 0.5f : x1.x > -50 && g.x < m.x ? x1 - p : x0.x > -50 ? p - x0 : float2(0.001f, 0), dy = y1.x > -50 && y0.x > -50 && g.y > 0 && g.y < m.y ? (y1 - y0) * 0.5f : y1.x > -50 && g.y < m.y ? y1 - p : y0.x > -50 ? p - y0 : float2(0, 0.001f);
    const float2 wide = max(float2(length(float2(dx.x, dy.x)), length(float2(dx.y, dy.y))), 1e-7f); const float2 in = saturate(min(p, 1 - p) / wide + 0.5f); const float cov = in.x * in.y; if (cov <= 0) { o.write(c, g); return; }
    const float2 sz = tsize(pic); const float far = max(length(dx * sz), length(dy * sz)); const int n = clamp(int(ceil(far)), 1, 8); float4 s = float4(0);
    for (int j = 0; j < n; j++) for (int i = 0; i < n; i++) { const float2 q = p + dx * ((float(i) + 0.5f) / float(n) - 0.5f) + dy * ((float(j) + 0.5f) / float(n) - 0.5f); s += n == 1 ? catmull_pm(pic, clamp(q, 0.0f, 1.0f) * sz, 1.0f / sz) : pic.sample(sLin, clamp(q, 0.0f, 1.0f), level(0)); } s /= float(n * n);
    float3 col = s.a > 1e-5f ? s.rgb / s.a : float3(0); const float3 base = c.a > 1e-5f ? c.rgb / c.a : float3(0);
    if (u.a.y > 0) { const float3 l = enc_decode(e, base); const float3 w = e.luma.rgb; const float y = max(dot(l, w), 1e-5f), mean = max(dot(enc_decode(e, soft.read(g).rgb), w), 1e-4f); col = enc_encode(e, enc_decode(e, col) * mix(1.0f, clamp(y / mean, 0.1f, 4.0f), u.a.y)); }
    const float white = u.b.y; const float3 v = FC_MODE == 0 ? col : sf_blend(FC_MODE, base / white, col / white) * white; float k = s.a * cov * u.a.x * (1 - hid.read(g).r * u.a.z);
    float3 r = mix(base, v, k);
    if (u.a.w > 0.5f) { const float2 q = abs(fract(p * u.b.x + 0.5f) - 0.5f) / (wide * u.b.x); const float2 on = saturate(clamp(q + 0.5f, -u.b.z, u.b.z) - clamp(q - 0.5f, -u.b.z, u.b.z)); /* (how much of the pixel it covers: thinner than one it is weaker) */ const float line = max(on.x, on.y) * cov; r = mix(r, float3(0.1f, 1.0f, 0.4f) * white, line * 0.8f); }
    const float a = max(c.a, k); o.write(float4(r * (c.a > 0 ? max(c.a, k) : k), a), g);
}
// what is hidden, from the places of the surface to those of the frame
kernel void sf_hidden(texture2d<float, access::write> o [[texture(0)]], texture2d<float> uv [[texture(4)]], texture2d<float> h [[texture(5)]], uint2 g [[thread_position_in_grid]]) { const float2 p = uv.read(g).rg; o.write(float4(p.x < -50 ? 0.0f : bspline(h, clamp(p, 0.0f, 1.0f) * tsize(h), 1.0f / tsize(h)).r), g); }
