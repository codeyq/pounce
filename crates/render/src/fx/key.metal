// Single-channel keys: shrink and grow, levels.
constant bool FC_MIN [[function_constant(0)]];
constant int TILE = 8;
inline float more(float a, float b) { return FC_MIN ? min(a, b) : max(a, b); }
// ---- where the key is flat: (smallest, largest) value of tiles of 8 x 8 pixels, then of all the tiles a grown pixel can see
kernel void key_tiles(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) {
    uint2 a = g * uint(TILE), b = min(a + uint(TILE), uint2(t.get_width(), t.get_height())); float2 m = float2(t.read(a).r);
    for (uint y = a.y; y < b.y; y++) for (uint x = a.x; x < b.x; x++) { float v = t.read(uint2(x, y)).r; m = float2(min(m.x, v), max(m.y, v)); }
    o.write(float4(m, 0, 0), g);
}
kernel void key_spread(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]] /* direction, tiles */, uint2 g [[thread_position_in_grid]]) {
    int2 d = int2(u.xy), e = int2(t.get_width(), t.get_height()) - 1; int n = int(u.z); float2 m = t.read(g).rg;
    for (int i = -n; i <= n; i++) { float2 v = t.read(uint2(clamp(int2(g) + d * i, int2(0), e))).rg; m = float2(min(m.x, v.x), max(m.y, v.y)); }
    o.write(float4(m, 0, 0), g);
}
// ---- rows: the largest (smallest) of 2, 4, 8 and 16 neighbours to the right
kernel void key_rows(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]] /* longest row */, uint2 g [[thread_position_in_grid]]) {
    uint e = t.get_width() - 1; int n = int(u.x); float v = t.read(g).r; float4 r = float4(v);
    for (int i = 1, k = 0; i < n; i++) { v = more(v, t.read(uint2(min(g.x + uint(i), e), g.y)).r); if (i + 1 == (2 << k)) { r[k] = v; k++; } }
    o.write(r, g);
}
// value between the pixels, offset from the middle of one; outside the frame the key goes on as at its edge
inline float between(texture2d<float> t, uint2 g, float2 off, float2 e) {
    float2 p = clamp(float2(g) + off, 0.0f, e), b = floor(p), f = p - b; float4 q = t.gather(sNear, (b + 1) / (e + 1));
    // equal values stay exactly what they are
    float top = q.w + (q.z - q.w) * f.x, low = q.x + (q.y - q.x) * f.x; return top + (low - top) * f.y;
}
// ---- the largest (smallest) value of a disc: rows of whole pixels within it, then its outline
struct DiscU { float4 a; /* rows, points, -, - */ };
// four points of the outline in one cell between the middles of four pixels, read once: (cell, -, -), (points 1 and 2), (points 3 and 4)
inline float arc(texture2d<float> t, int2 p, constant float4* d, int2 e) {
    int2 b = p + int2(d[0].xy); float4 q;
    // the frame's border: the key goes on as at its edge
    if (all(b >= 0) && all(b < e)) q = t.gather(sNear, (float2(b) + 1) / float2(e + 1)).wzxy;
    else { int2 a = clamp(b, int2(0), e), c = clamp(b + 1, int2(0), e); q = float4(t.read(uint2(a)).r, t.read(uint2(c.x, a.y)).r, t.read(uint2(a.x, c.y)).r, t.read(uint2(c)).r); }
    // equal values stay exactly what they are
    float4 fx = float4(d[1].xz, d[2].xz), fy = float4(d[1].yw, d[2].yw), top = q.x + (q.y - q.x) * fx, low = q.z + (q.w - q.z) * fx, v = top + (low - top) * fy;
    return more(more(v.x, v.y), more(v.z, v.w));
}
kernel void key_disc(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> rows [[texture(5)]], texture2d<float> tiles [[texture(6)]], constant DiscU& u [[buffer(0)]], constant float4* d [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    float2 m = tiles.read(g / uint(TILE)).rg; if (m.x == m.y) { o.write(float4(m.x), g); return; } // nothing else is in reach
    const float end = FC_MIN ? m.x : m.y; int2 e = int2(t.get_width(), t.get_height()) - 1; int nr = int(u.a.x), np = int(u.a.y); float v = t.read(g).r;
    for (int i = 0; i < nr && v != end; i++) {
        int y = clamp(int(g.y) + int(d[i].x), 0, e.y), w = int(d[i].y), lo = max(int(g.x) - w, 0), hi = min(int(g.x) + w, e.x), k = 31 - int(clz(uint(hi - lo + 1)));
        if (k == 0) { v = more(v, t.read(uint2(lo, y)).r); continue; }
        // two runs that overlap, or as many of the longest as there are
        k = min(k, 4); const int n = 1 << k; for (int x = lo; x + n <= hi; x += n) v = more(v, rows.read(uint2(x, y))[k - 1]);
        v = more(v, rows.read(uint2(hi - n + 1, y))[k - 1]);
    }
    for (int i = 0; i < np && v != end; i++) v = more(v, arc(t, int2(g), d + nr + 3 * i, e));
    o.write(float4(v), g);
}
// ---- a key that has been grown by a disc, grown by another that is no larger: its outline is enough
kernel void key_ring(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> tiles [[texture(5)]], constant DiscU& u [[buffer(0)]], constant float4* d [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    float2 m = tiles.read(g / uint(TILE)).rg; if (m.x == m.y) { o.write(float4(m.x), g); return; }
    const float end = FC_MIN ? m.x : m.y; float2 e = float2(t.get_width(), t.get_height()) - 1; int np = int(u.a.y); float v = t.read(g).r;
    for (int i = 0; i < np && v != end; i++) v = more(v, between(t, g, d[i].xy, e));
    o.write(float4(v), g);
}
// ---- levels: a hard step at `low` where there is nothing between
kernel void key_levels(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]] /* low, high */, uint2 g [[thread_position_in_grid]]) {
    float v = t.read(g).r; o.write(float4(v <= u.x ? 0.0f : v >= u.y ? 1.0f : saturate((v - u.x) / (u.y - u.x))), g);
}
