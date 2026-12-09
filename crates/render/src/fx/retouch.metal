// Repaired places of a photograph: each in a part of the picture of its own. Places are told in heights of the photo.
struct RtU {
    float4 photo[2];  // frame px -> photo (heights; rows: x, y, shift, -)
    float4 at;        // left, top of the part in the picture; px of the picture in a height; points of the stroke
    float4 spot;      // radius, soft, amount, how: 0 removed or healed, 1 cloned, 2 red eye
    float4 from;      // where it is taken from, px (patches: a part of a cell to the right); patches: 1 (2: with light of their own, 3: some of them plain, 4: those that end in the hole); how firmly what is out of focus keeps the colours that it is copied with
    float4 area;      // of the patches: left, top, and cells in a height (x, y)
    float4 grid;      // cells: w, h; a part of a cell down, px
    float4 fine;      // parts of cells: w, h, parts a side; 1: they say the ways
    float4 plain;     // left, top of the cells that what is plain is made of, from the first of the patches; px of the frame where those begin
    float4 edge;      // the first and the last cell (x, y each) of a photo whose rim the patches reach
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
// What is plain (a sky): its fine differences are copied, its colours are those of what is around the hole. `n`: the mean of what is around every cell, premultiplied by how
// much there is; `c`: the cell that it comes from. (Alpha 0: it lies outside of the frame)
inline float4 rt_mean(texture2d<float> n, constant RtU& u, float2 c) { const float4 a = bspline(n, c - u.plain.xy, 1.0f / tsize(n)); return a.a > 0.01f ? float4(a.rgb / a.a, 1) : float4(0); }
inline float3 rt_plain(texture2d<float> n, constant RtU& u, float2 c, float3 v, float3 sky) { const float4 m = rt_mean(n, u, c); return m.a > 0 ? v + sky - m.rgb : sky; }
// Where its edge is, what is of its colour where it comes from is of its colour here, the more the more it is; `o`: the same in the light that other things have here.
inline float3 rt_edge(texture2d<float> n, constant RtU& u, float2 c, float3 v, float3 o, float3 sky) { const float4 m = rt_mean(n, u, c); const float3 d = abs(v - m.rgb); return m.a > 0 ? mix(o, v + sky - m.rgb, saturate(1 - max3(d.r, d.g, d.b) / 0.15f)) : o; }
// what is laid there (straight colour), and how much of it there is
inline float4 rt_source(texture2d<float> t, texture2d<float> near, texture2d<float> mem, constant RtU& u, constant EncU& e, constant int2* w, constant float4* l, constant int2* fw, constant float4* fl, int2 p, float2 q) {
    const int2 top = int2(t.get_width(), t.get_height()) - 1;
    if (u.from.z < 0.5f) { const float4 c = t.read(uint2(clamp(p + int2(rint(u.from.xy)), int2(0), top))); return float4(c.rgb / max(c.a, 1e-4f), c.a > 0.5f); }
    const bool fine = u.fine.w > 0.5f; const float2 own = (q - u.area.xy) * u.area.zw; const float3 sky = u.from.z > 2.5f ? bspline(mem, own, 1.0f / tsize(mem)).rgb : float3(0);
    float2 c = own - 0.5f; if (u.from.z > 2.5f) c = clamp(c, u.edge.xy, u.edge.zw); // (a place at the rim of the photo is as covered as its cell)
    const float2 k = fract(c); const int2 b = int2(floor(c)); float4 s = float4(0); float all = 0;
    // (where what is plain ends, the parts of cells say what is what)
    bool whole = true; if (u.from.z > 3.5f) for (int i = 0; i < 4; i++) { const int2 n = b + int2(i & 1, i >> 1); if (rt_way(u, w, n).x != INT_MIN && l[n.y * int(u.grid.x) + n.x].a < 0.5f) whole = false; }
    for (int i = 0; i < 4; i++) {
        const int2 o = int2(i & 1, i >> 1), v = rt_way(u, w, b + o); float a = (o.x ? k.x : 1 - k.x) * (o.y ? k.y : 1 - k.y); if (v.x == INT_MIN || a <= 0) continue;
        // (seams are as wide as half a cell: between two ways nothing becomes soft that is not at one. In what is plain there is nothing to become soft)
        const int2 n = b + o; const float4 k4 = u.from.z > 1.5f ? l[n.y * int(u.grid.x) + n.x] : float4(0); const bool open = k4.a > 0.5f && any(sky != 0); all += a; if (fine && !(open && whole)) continue;
        const int2 at = clamp(p + int2(rint(float(v.x) * u.from.xy + float(v.y) * u.grid.zw)), int2(0), top); const float4 x = rt_inside(t, u, at, t.read(uint2(at))); const float g = open ? a : a * a * a;
        float3 v3 = x.rgb / max(x.a, 1e-4f); if (u.from.z > 1.5f) { const float3 k3 = k4.rgb; if (open) v3 = rt_plain(near, u, own + float2(v) / u.fine.z, v3, sky); else if (any(k3 != 0)) v3 = from_linear(e, float4(to_linear(e, float4(v3, 1)).rgb * exp(k3), 1)).rgb; }
        s += float4(v3, 1) * g;
    }
    // where seams were moved to where both sides agree, the parts of cells say it (a seam is as soft as a part)
    if (fine && all > 0 && !(u.from.z > 3.5f && whole && s.a > 0)) {
        const float2 c = (q - u.area.xy) * u.area.zw * u.fine.z - 0.5f, k = fract(c); const int2 b = int2(floor(c)), n = int2(u.fine.xy);
        for (int i = 0; i < 4; i++) {
            const int2 o = int2(i & 1, i >> 1), m = b + o; if (any(m < 0) || m.x >= n.x || m.y >= n.y) continue;
            const int2 v = fw[m.y * n.x + m.x]; const float a = (o.x ? k.x : 1 - k.x) * (o.y ? k.y : 1 - k.y); if (v.x == INT_MIN || a <= 0) continue;
            const float4 k4 = u.from.z > 1.5f ? fl[m.y * n.x + m.x] : float4(0); const float of = any(sky != 0) ? k4.a : 0; if (of > 0.5f && u.from.z < 3.5f) continue;
            const int2 at = clamp(p + int2(rint(float(v.x) * u.from.xy + float(v.y) * u.grid.zw)), int2(0), top); const float4 x = rt_inside(t, u, at, t.read(uint2(at)));
            const float3 raw = x.rgb / max(x.a, 1e-4f); float3 v3 = raw; if (u.from.z > 1.5f) { const float3 k3 = k4.rgb; if (any(k3 != 0)) v3 = from_linear(e, float4(to_linear(e, float4(v3, 1)).rgb * exp(k3), 1)).rgb; }
            if (of > 1.5f) v3 = rt_edge(near, u, own + float2(v) / u.fine.z, raw, v3, sky); else if (of > 0.5f) v3 = rt_plain(near, u, own + float2(v) / u.fine.z, raw, sky);
            s += float4(v3, 1) * a;
        }
    }
    return s.a > 0 ? float4(s.rgb / s.a, all) : float4(0);
}
inline float rt_cover(constant RtU& u, constant float2* path, float2 q, float has) {
    const int n = int(u.at.w); if (n == 0) return sstep(0.35f, 0.75f, has);
    const float d = rt_far(q, path, n), px = 1 / u.at.z, rim = max(u.spot.x * u.spot.y, px); return saturate((u.spot.x - d) / rim + (rim <= px ? 0.5f : 0.0f));
}
// how what is laid there differs from what is around it. u.from.w: e is what was found first, and what is far from that counts less
kernel void rt_seam(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> e [[texture(5)]], constant RtU& u [[buffer(0)]], constant EncU& enc [[buffer(1)]], constant float2* path [[buffer(3)]], constant int2* ways [[buffer(4)]], constant float4* lit [[buffer(5)]], constant int2* fine [[buffer(6)]], constant float4* fine_lit [[buffer(7)]], uint2 g [[thread_position_in_grid]]) {
    const int2 p = int2(g) + int2(u.at.xy); const float2 q = rt_photo(u, float2(p) + 0.5f); const float4 s = rt_source(t, t, t, u, enc, ways, lit, fine, fine_lit, p, q), c = t.read(uint2(p));
    const int n = int(u.at.w); const float ring = max(u.spot.x * 0.35f, 3 / u.at.z);
    // beside a patchwork nothing is copied: there its rim is
    const float d = n > 0 ? rt_far(q, path, n) - u.spot.x : 0; const bool at = n > 0 ? d > -0.5f / u.at.z && d < ring : s.a > 0.05f && s.a < 0.6f;
    const float3 v = c.rgb / max(c.a, 1e-4f) - s.rgb; float k = at && s.a > 0.02f && c.a > 0.5f ? 1.0f : 0.0f;
    if (u.from.w > 0.5f && k > 0) { const float3 d = abs(v - e.read(g).rgb); const float far = max3(d.r, d.g, d.b) / 0.035f; k = 1 / (1 + far * far * far * far); if (k < 0.1f) k = 0; }
    o.write(float4(v * k, k), g);
}
kernel void rt_lay(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> seam [[texture(5)]], texture2d<float> near [[texture(6)]], texture2d<float> mem [[texture(7)]], constant RtU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], constant float2* path [[buffer(3)]], constant int2* ways [[buffer(4)]], constant float4* lit [[buffer(5)]], constant int2* fine [[buffer(6)]], constant float4* fine_lit [[buffer(7)]], uint2 g [[thread_position_in_grid]]) {
    const int2 p = int2(g) + int2(u.at.xy); const float4 c = t.read(uint2(p)); const float2 q = rt_photo(u, float2(p) + 0.5f);
    if (u.spot.w == 2) { // red that is lit from behind becomes as dark as the rest of it (skin and brown eyes are below 1.9)
        const float k = rt_cover(u, path, q, 0) * u.spot.z; if (k <= 0 || c.a <= 0) { o.write(c, g); return; }
        float4 l = to_linear(e, float4(c.rgb / c.a, 1)); const float o2 = max(l.g, l.b), red = sstep(1.8f, 2.6f, l.r / max(o2, 1e-4f)); l.rgb = mix(l.rgb, float3(0.5f * (l.g + l.b)), red * k); o.write(float4(from_linear(e, l).rgb * c.a, c.a), g); return;
    }
    const float4 s = rt_source(t, near, mem, u, e, ways, lit, fine, fine_lit, p, q); const float k = rt_cover(u, path, q, s.a) * u.spot.z * (s.a > 0 ? 1.0f : 0.0f); if (k <= 0) { o.write(c, g); return; }
    const float3 v = s.rgb + (u.spot.w == 1 || u.from.z > 1.5f ? float3(0) : seam.read(g).rgb); o.write(float4(mix(c.rgb, v * c.a, k), c.a), g);
}
// ---- what is plain
// for every cell of what it is made of and goes on from the colour that most of what is around it has, whatever lies in front of it (twigs), premultiplied by how much
// that is; nothing of the hole, and of what ends in it only where nothing else is (`bare`)
kernel void rt_cells(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant RtU& u [[buffer(0)]], constant int2* ways [[buffer(4)]], constant uint* bare [[buffer(6)]], uint2 g [[thread_position_in_grid]]) {
    const int2 c = int2(g) + int2(u.plain.xy), grid = int2(o.get_width(), o.get_height()); const bool ends = u.from.z > 3.5f; const int2 size = int2(t.get_width(), t.get_height()); float3 v[64]; int n = 0;
    if (rt_way(u, ways, c).x == INT_MIN) for (int k = 0; k < 64; k++) {
        const float2 q = float2(c) - 1 + (float2(k & 7, k >> 3) + 0.5f) * 0.375f; if (rt_way(u, ways, int2(floor(q))).x != INT_MIN) continue;
        if (ends) { const int2 a = int2(floor(q)) - int2(u.plain.xy); if (any(a < 0) || any(a >= grid) || bare[a.y * grid.x + a.x] == 0) continue; }
        const int2 p = int2(floor(u.plain.zw + (q.x * u.from.xy + q.y * u.grid.zw) * u.fine.z)); if (any(p < 0) || any(p >= size)) continue;
        const float4 x = t.read(uint2(p)); if (x.a >= 0.5f) v[n++] = x.rgb / x.a;
    }
    int best = 0, at = 0; for (int i = 0; i < n; i += max(n / 16, 1)) { int m = 0; for (int j = 0; j < n; j++) m += all(abs(v[i] - v[j]) < 0.025f) ? 1 : 0; if (m > best) { best = m; at = i; } }
    float4 s = float4(0); for (int j = 0; j < n; j++) if (all(abs(v[at] - v[j]) < 0.025f)) s += float4(v[j], 1); o.write(s / float(max(n, 1)), g);
}
// of the cells of the patches those around the hole that are plain
kernel void rt_around(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant RtU& u [[buffer(0)]], constant int2* ways [[buffer(4)]], constant float4* lit [[buffer(5)]], uint2 g [[thread_position_in_grid]]) {
    const int n = int(g.y) * int(u.grid.x) + int(g.x); o.write(ways[n].x == INT_MIN && lit[n].a > 0.5f ? t.read(uint2(int2(g) - int2(u.plain.xy))) : float4(0), g);
}
// their colour, where there is enough of it
kernel void rt_known(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant RtU& u [[buffer(0)]], constant int2* ways [[buffer(4)]], constant float4* lit [[buffer(5)]], uint2 g [[thread_position_in_grid]]) {
    const int n = int(g.y) * int(u.grid.x) + int(g.x); const float4 c = t.read(g); o.write(ways[n].x == INT_MIN && lit[n].a > 0.5f && c.a > 0.02f ? float4(c.rgb / c.a, 1) : float4(0), g);
}
// how the colours of what is copied go on from every cell to its neighbours: the steps from them, added up, and how many neighbours there are (0: it is known). Where two ways
// meet they go on as both say (Pérez, Gangnet, Blake, "Poisson image editing", SIGGRAPH 2003); where nothing is copied they do not change. Only the smaller differences of a sky, from
// `wide`: what is larger is how it is where it comes from (light around what is removed, that would be made again from all sides)
inline float3 rt_step(texture2d<float> near, texture2d<float> wide, constant RtU& u, int2 c, int2 q, int2 w) {
    const float2 d = float2(w) / u.fine.z + 0.5f, a = float2(c) + d, b = float2(q) + d; const float4 m = rt_mean(near, u, a), n = rt_mean(near, u, b), o = rt_mean(wide, u, a), p = rt_mean(wide, u, b);
    return m.a * n.a * o.a * p.a > 0 ? m.rgb - o.rgb - n.rgb + p.rgb : float3(0);
}
kernel void rt_steps(texture2d<float, access::write> o [[texture(0)]], texture2d<float> near [[texture(4)]], texture2d<float> known [[texture(5)]], texture2d<float> wide [[texture(6)]], constant RtU& u [[buffer(0)]], constant int2* ways [[buffer(4)]], constant float4* lit [[buffer(5)]], uint2 g [[thread_position_in_grid]]) {
    if (known.read(g).a > 0.5f) { o.write(float4(0), g); return; }
    const int2 c = int2(g), size = int2(u.grid.xy); const int n = c.y * size.x + c.x; const int2 a = lit[n].a > 0.5f ? ways[n] : int2(INT_MIN); float4 s = float4(0);
    for (int i = 0; i < 4; i++) {
        const int2 q = c + int2(i < 2 ? i * 2 - 1 : 0, i < 2 ? 0 : i * 2 - 5); if (any(q < 0) || any(q >= size)) continue;
        const int m = q.y * size.x + q.x; const int2 b = lit[m].a > 0.5f ? ways[m] : int2(INT_MIN); s.a += 1; if (a.x == INT_MIN) continue;
        if (b.x != INT_MIN) s.rgb += 0.5f * (rt_step(near, wide, u, c, q, a) + rt_step(near, wide, u, c, q, b)); else if (known.read(uint2(q)).a > 0.5f) s.rgb += rt_step(near, wide, u, c, q, a);
    }
    o.write(s, g);
}
// ---- what is out of focus
// for every cell of what it is made of and goes over into its colour (nothing of the hole)
kernel void rt_soft(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant RtU& u [[buffer(0)]], constant int2* ways [[buffer(4)]], uint2 g [[thread_position_in_grid]]) {
    const int2 c = int2(g) + int2(u.plain.xy), size = int2(t.get_width(), t.get_height()); float4 s = float4(0);
    if (rt_way(u, ways, c).x == INT_MIN) for (int k = 0; k < 64; k++) {
        const float2 q = float2(c) + (float2(k & 7, k >> 3) + 0.5f) * 0.125f; const int2 p = int2(floor(u.plain.zw + (q.x * u.from.xy + q.y * u.grid.zw) * u.fine.z)); if (any(p < 0) || any(p >= size)) continue;
        const float4 x = t.read(uint2(p)); if (x.a >= 0.5f) s += float4(x.rgb / x.a, 1);
    }
    o.write(s / 64.0f, g);
}
// as `rt_steps`: colours go on as those of what is copied do, and are those of what is copied a few cells from where two ways meet and from the rim of the hole (Bhat, Curless, Cohen, Zitnick,
// "Fourier analysis of the 2D screened Poisson equation for gradient domain problems", ECCV 2008): u.from.w is one over the square of that many cells
inline float4 rt_lit(texture2d<float> near, constant RtU& u, constant EncU& e, float2 c, float3 k) { const float4 m = rt_mean(near, u, c); return m.a > 0 && any(k != 0) ? float4(from_linear(e, float4(to_linear(e, float4(m.rgb, 1)).rgb * exp(k), 1)).rgb, 1) : m; }
inline float3 rt_soft_step(texture2d<float> near, constant RtU& u, constant EncU& e, int2 c, int2 q, int2 w, float3 k) { const float2 d = float2(w) / u.fine.z + 0.5f; const float4 m = rt_lit(near, u, e, float2(c) + d, k), n = rt_lit(near, u, e, float2(q) + d, k); return m.a * n.a > 0 ? m.rgb - n.rgb : float3(0); }
kernel void rt_soft_steps(texture2d<float, access::write> o [[texture(0)]], texture2d<float> near [[texture(4)]], texture2d<float> known [[texture(5)]], constant RtU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], constant int2* ways [[buffer(4)]], constant float4* lit [[buffer(5)]], uint2 g [[thread_position_in_grid]]) {
    if (known.read(g).a > 0.5f) { o.write(float4(0), g); return; }
    const int2 c = int2(g), size = int2(u.grid.xy); const int n = c.y * size.x + c.x; const int2 a = lit[n].a > 0.5f ? ways[n] : int2(INT_MIN); float4 s = float4(0);
    if (a.x != INT_MIN) { const float4 m = rt_lit(near, u, e, float2(c) + float2(a) / u.fine.z + 0.5f, lit[n].rgb); if (m.a > 0) s = float4(m.rgb, 1) * u.from.w; }
    for (int i = 0; i < 4; i++) {
        const int2 q = c + int2(i < 2 ? i * 2 - 1 : 0, i < 2 ? 0 : i * 2 - 5); if (any(q < 0) || any(q >= size)) continue;
        const int m = q.y * size.x + q.x; const int2 b = lit[m].a > 0.5f ? ways[m] : int2(INT_MIN); s.a += 1; if (a.x == INT_MIN) continue;
        if (b.x != INT_MIN) s.rgb += 0.5f * (rt_soft_step(near, u, e, c, q, a, lit[n].rgb) + rt_soft_step(near, u, e, c, q, b, lit[m].rgb)); else if (known.read(uint2(q)).a > 0.5f) s.rgb += rt_soft_step(near, u, e, c, q, a, lit[n].rgb);
    }
    o.write(s, g);
}
// one turn of making it so: every cell that is not known from its neighbours, and by how much further than that from what it was the turn before
kernel void rt_even(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> d [[texture(5)]], texture2d<float> was [[texture(6)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float4 k = d.read(g); if (k.a < 0.5f) { o.write(t.read(g), g); return; }
    const int2 size = int2(t.get_width(), t.get_height()); float3 s = k.rgb;
    for (int i = 0; i < 4; i++) { const int2 q = int2(g) + int2(i < 2 ? i * 2 - 1 : 0, i < 2 ? 0 : i * 2 - 5); if (all(q >= 0) && all(q < size)) s += t.read(uint2(q)).rgb; }
    const float3 b = was.read(g).rgb; o.write(float4(b + (s / k.a - b) * u.x, 1), g);
}
kernel void rt_put(texture2d<float, access::write> o [[texture(0)]], texture2d<float> s [[texture(4)]], constant RtU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(s.read(g), g + uint2(u.at.xy)); }
kernel void rt_copy(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { o.write(t.read(g), g); }
