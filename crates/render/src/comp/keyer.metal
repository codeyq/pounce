// ======================================================================= the screen keyer (keyer.rs). Linear light.
struct KeyU { float4 screen; float4 hot; float4 luma; float4 a; float4 b; float4 c; float4 replace; float4 has; float4 d; float4 e; };
inline float3 un(float4 c) { return c.a > 1e-5f ? c.rgb / c.a : float3(0); }
inline float3 chr(float3 c, float3 luma) { return c - dot(c, luma); }
// share of the chroma of `s` in c, and how far off that direction it is, both in units of it
inline float2 along_off(float3 c, float3 s) { float n = max(dot(s, s), 1e-10f), p = dot(c, s) / n; return float2(p, length(c - s * p) / sqrt(n)); }
inline float3 plate_at(texture2d<float> p, float2 uv, constant KeyU& u) { float4 s = p.sample(sLin, uv, level(0)); return s.w > 0.02f ? mix(u.screen.rgb, s.rgb / max(s.w, 1e-4f), sstep(0.02f, 0.15f, s.w)) : u.screen.rgb; }
inline float4 block(texture2d<float> t, uint2 g) { uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float4 c = float4(0); for (uint j = 0; j < 4; j++) for (uint i = 0; i < 4; i++) c += t.read(min(g * 4 + uint2(i, j), m)); return c / 16; }
inline float kept(texture2d<float> garbage, uint2 g, constant KeyU& u, texture2d<float, access::write> o) { return u.has.z > 0.5f ? 1 - garbage.sample(sLin, (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()), level(0)).r : 1.0f; }

// what surely is screen, first by the colour that was picked, then by what was found around here. Mixtures of screen and foreground are paler
kernel void ky_screen(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> garbage [[texture(5)]], constant KeyU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float3 sc = chr(u.screen.rgb, u.luma.xyz); float sy = dot(u.screen.rgb, u.luma.xyz); float4 s = float4(0);
    for (uint j = 0; j < 4; j++) for (uint i = 0; i < 4; i++) {
        float4 c = t.read(min(g * 4 + uint2(i, j), m)); float y = dot(c.rgb, u.luma.xyz); float2 h = along_off(chr(c.rgb, u.luma.xyz), sc);
        float w = sstep(0.18f, 0.36f, h.x) * (1 - sstep(2.2f, 3.2f, h.x)) * (1 - sstep(0.35f, 0.6f, h.y / max(h.x, 1e-3f))) * sstep(0.35f, 0.6f, h.x * sy / max(y, 1e-5f)) * c.a; s += float4(c.rgb * w, w);
    }
    o.write(s / 16, g);
}
kernel void ky_strict(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> near [[texture(5)]], texture2d<float> garbage [[texture(6)]], constant KeyU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float4 c = block(t, g); float4 n = near.sample(sLin, (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()), level(0)); float3 s = n.w > 0.02f ? n.rgb / n.w : u.screen.rgb;
    float y = dot(c.rgb, u.luma.xyz), sy = dot(s, u.luma.xyz); float2 h = along_off(chr(c.rgb, u.luma.xyz), chr(s, u.luma.xyz));
    float w = sstep(0.35f, 0.55f, h.x) * (1 - sstep(1.9f, 2.6f, h.x)) * (1 - sstep(0.10f, 0.22f, h.y / max(h.x, 1e-3f))) * sstep(0.90f, 0.97f, h.x * sy / max(y, 1e-5f)) * c.a;
    // an edge runs through here, or next to here: not screen alone
    float lo = 1e9f, hi = 0; for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) { float4 x = block(t, uint2(max(int2(g) + int2(i, j), int2(0)))); float v = dot(x.rgb, u.hot.xyz); lo = min(lo, v); hi = max(hi, v); }
    w *= 1 - sstep(0.06f, 0.16f, (hi - lo) / max(hi, 1e-4f));
    w *= u.has.z > 0.5f ? 1 - garbage.sample(sLin, (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()), level(0)).r : 1.0f; (void)m;
    o.write(float4(c.rgb * w, w), g);
}
kernel void ky_quotient(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> wide [[texture(5)]], uint2 g [[thread_position_in_grid]]) {
    float4 a = t.read(g), b = wide.sample(sLin, (float2(g) + 0.5f) / tsize(t), level(0)); float3 q = a.rgb / max(b.w > 1e-4f ? b.rgb / b.w : float3(1), 1e-5f); o.write(b.w > 1e-4f ? float4(q, a.w) : float4(0), g);
}
kernel void ky_product(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> wide [[texture(5)]], uint2 g [[thread_position_in_grid]]) {
    float4 a = t.read(g), b = wide.sample(sLin, (float2(g) + 0.5f) / tsize(t), level(0)); o.write(b.w > 1e-4f ? float4(a.rgb * (b.rgb / b.w), a.w) : float4(0), g);
}
kernel void ky_plate(texture2d<float, access::write> o [[texture(0)]], texture2d<float> p [[texture(4)]], constant KeyU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(plate_at(p, (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()), u), 1), g); }

// x: foreground by hue, 0 screen .. 1; y: darkening of pure screen (1 none); z: surely foreground; w: share of the screen's chroma
kernel void ky_raw(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> plate [[texture(5)]], constant KeyU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float4 src = t.read(g); if (src.a <= 1e-5f) { o.write(float4(1, 1, 0, 0), g); return; }
    float3 c = un(src), s = plate_at(plate, (float2(g) + 0.5f) / tsize(t), u); float y = max(dot(c, u.luma.xyz), 1e-6f), sy = max(dot(s, u.luma.xyz), 1e-6f); float2 h = along_off(chr(c, u.luma.xyz), chr(s, u.luma.xyz));
    float wedge = h.x - max(h.y - 0.05f, 0.0f) * 2.0f, m = 1 - sstep(0.02f, 0.9f, wedge);
    // of the screen's own chroma for its light: pure screen, darker or brighter
    float pure = sstep(0.8f, 0.95f, h.x * sy / y) * (1 - sstep(0.15f, 0.3f, h.y / max(h.x, 1e-3f)));
    float s1 = clamp(h.x, 0.0f, 1.0f); o.write(float4(m, mix(1.0f, s1, pure), 1 - sstep(0.0f, 0.04f, wedge), h.x), g);
}
// colour of what surely is foreground and evenly so (a soft edge is not)
kernel void ky_fore(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> raw [[texture(5)]], constant KeyU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    int2 m = int2(t.get_width() - 1, t.get_height() - 1), p = int2(g * 4); float lo = 1e9f, hi = -1e9f, sure = 1;
    for (int j = -1; j <= 2; j++) for (int i = -1; i <= 2; i++) { float4 r = raw.read(uint2(clamp(p + int2(i, j) * 4 + 1, int2(0), m))); lo = min(lo, r.w); hi = max(hi, r.w); sure = min(sure, r.z); }
    float w = sstep(0.9f, 0.99f, sure) * (1 - sstep(0.05f, 0.12f, hi - lo)); float4 c = block(t, g); w *= c.a; o.write(c.a > 1e-4f ? float4(c.rgb / c.a * w, w) : float4(0), g);
}
kernel void ky_dark(texture2d<float, access::write> o [[texture(0)]], texture2d<float> raw [[texture(4)]], uint2 g [[thread_position_in_grid]]) {
    uint2 m = uint2(raw.get_width() - 1, raw.get_height() - 1); float s = 0; for (uint j = 0; j < 4; j++) for (uint i = 0; i < 4; i++) { float d = 1 - raw.read(min(g * 4 + uint2(i, j), m)).y; s += d < 0.65f ? d : 0.0f; } o.write(float4(s / 16), g);
}
// b of C = b B + f F in the plane of B and F (f >= 0), and how far C is from it
inline float2 in_plane(float3 c, float3 b, float3 f) {
    float bb = dot(b, b), bf = dot(b, f), ff = dot(f, f), cb = dot(c, b), cf = dot(c, f), det = bb * ff - bf * bf; float x, y;
    if (det > 1e-4f * bb * ff) { x = (cb * ff - cf * bf) / det; y = (cf * bb - cb * bf) / det; } else { x = cb / max(bb, 1e-9f); y = 0; }
    if (y < 0) { y = 0; x = cb / max(bb, 1e-9f); } if (x < 0) { x = 0; y = cf / max(ff, 1e-9f); }
    return float2(x, length(c - b * x - f * y));
}
kernel void ky_solve(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> plate [[texture(5)]], texture2d<float> raw [[texture(6)]], texture2d<float> near [[texture(7)]], texture2d<float> wide [[texture(8)]], texture2d<float> shadow [[texture(9)]], texture2d<float> garbage [[texture(10)]], constant KeyU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float4 src = t.read(g); if (src.a <= 1e-5f) { o.write(float4(0), g); return; }
    float2 uv = (float2(g) + 0.5f) / tsize(t); float3 c = un(src), b = plate_at(plate, uv, u); float4 r = raw.read(g);
    // a shadow is screen with less light
    float sh = saturate(shadow.sample(sLin, uv, level(0)).r); b *= 1 - sh;
    float size = max(length(b), 1e-5f), sigma = (0.004f + 0.06f * u.a.x) * size + 0.004f * length(c);
    float4 n4 = near.sample(sLin, uv, level(0)), w4 = wide.sample(sLin, uv, level(0)); float3 grey = float3(length(b) * 0.577f);
    float2 k[3] = { in_plane(c, b, grey), in_plane(c, b, n4.w > 1e-4f ? n4.rgb / n4.w : grey), in_plane(c, b, w4.w > 1e-4f ? w4.rgb / w4.w : grey) };
    float prior[3] = { 0.5f, saturate(n4.w * 20), saturate(w4.w * 40) * 0.5f }, best = 1e9f; for (int i = 0; i < 3; i++) if (prior[i] > 0.01f) best = min(best, k[i].y);
    float sum = 0, x = 0; for (int i = 0; i < 3; i++) { float w = prior[i] * exp(-(k[i].y * k[i].y - best * best) / (2 * sigma * sigma)); sum += w; x += w * k[i].x; }
    float a = 1 - x / max(sum, 1e-6f);
    // on no plane: another colour. Its hue says it is foreground
    float other = sstep(2.5f, 7.0f, best / sigma); a = mix(a, max(a, r.x), other); a = mix(a, 1.0f, r.z * other);
    // surely screen or surely foreground within the noise; between them nothing is bent
    float eps = 0.012f + 0.06f * u.a.x; a = a < eps ? 0 : a < 3 * eps ? (a - eps) * 1.5f : a; float q = 1 - a; q = q < eps ? 0 : q < 3 * eps ? (q - eps) * 1.5f : q; a = saturate(1 - q);
    if (u.a.y != 1) a = saturate(1 - (1 - a) * u.a.y);
    a = saturate((a - u.b.x) / max(u.b.y - u.b.x, 1e-3f)); if (u.has.z > 0.5f) a *= 1 - saturate(garbage.read(g).r);
    o.write(float4(a * src.a, sh * src.a, 0, 0), g);
}
kernel void ky_core(texture2d<float, access::write> o [[texture(0)]], texture2d<float> m [[texture(4)]], constant KeyU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(sstep(u.b.z, max(u.b.w, u.b.z + 1e-3f), m.read(g).r)), g); }
inline float3 spill(float3 c, float3 s, int by, float amount) { float k = dot(c, s); float3 o = c * (1 - s); float hi = max3(o.r, o.g, o.b), sum = o.r + o.g + o.b, lim; switch (by) { case 0: lim = hi; break; case 1: lim = sum * 0.5f; break; case 2: lim = s.r > 0.5f ? o.g : c.r; break; default: lim = s.b > 0.5f ? o.g : c.b; } return s * (max(k - lim, 0.0f) * amount); }
kernel void ky_comp(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> plate [[texture(5)]], texture2d<float> soft [[texture(6)]], texture2d<float> core [[texture(7)]], texture2d<float> edge [[texture(8)]], texture2d<float> back [[texture(9)]], texture2d<float> keep [[texture(10)]], texture2d<float> garbage [[texture(11)]], constant KeyU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float4 src = t.read(g); float2 m = soft.read(g).rg; float a = m.r, k = u.e.x > 0.5f ? core.read(g).r : 0.0f; a = max(a, k * src.a); if (u.has.y > 0.5f) a = max(a, saturate(keep.read(g).r) * src.a); if (u.has.z > 0.5f) a *= 1 - saturate(garbage.read(g).r);
    if (u.a.w > 0.5f) a = src.a - a; float2 uv = (float2(g) + 0.5f) / tsize(t); int view = int(u.d.w);
    if (view == 1) { o.write(float4(float3(a), 1), g); return; } if (view == 2) { o.write(float4(float3(m.r), 1), g); return; } if (view == 3) { o.write(float4(float3(k), 1), g); return; }
    float3 b = plate_at(plate, uv, u); if (view == 4) { o.write(float4(b, 1), g); return; }
    if (u.a.w > 0.5f) { o.write(src.a > 1e-5f ? src * (a / src.a) : float4(0), g); return; }
    b *= 1 - m.g; float3 f = max(src.rgb - b * max(src.a - a, 0.0f), 0.0f);
    if (u.c.x > 0 && a > 1e-5f) { float y0 = dot(f, u.luma.xyz); f -= spill(f, u.hot.xyz, int(u.c.y), u.c.x); f = max(f, 0.0f); f += u.replace.rgb * (max(y0 - dot(f, u.luma.xyz), 0.0f) * u.c.z); }
    if (u.c.w > 0) { /* what noise leaves inside is not an edge */ float w = saturate((0.96f - edge.sample(sLin, uv, level(0)).r) / 0.96f) * a * u.c.w; f = mix(f, back.sample(sLin, uv, level(0)).rgb * a, w); }
    float veil = m.g * u.a.z * (1 - a); o.write(float4(f, a + veil), g); // a shadow stays as a black veil
}
// ---- the largest (smallest) value within a disc: rows of 2^k neighbours first
kernel void ky_row(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    uint m = t.get_width() - 1; float4 a = t.read(g), b = t.read(uint2(min(g.x + uint(u.x), m), g.y)); o.write(u.y > 0 ? max(a, b) : min(a, b), g);
}
constant int FC_ROWS [[function_constant(0)]];
inline float4 disc(array<texture2d<float>, 9> t, int2 p, int r, float sign) {
    int w = int(t[0].get_width()) - 1, h = int(t[0].get_height()) - 1; float4 v = t[0].read(uint2(p));
    for (int dy = -r; dy <= r; dy++) {
        int y = p.y + dy; if (y < 0 || y > h) continue; int hw = int(floor(sqrt(float(r * r - dy * dy) + 0.25f))), lo = max(p.x - hw, 0), hi = min(p.x + hw, w), k = min(31 - int(clz(uint(hi - lo + 1))), FC_ROWS - 1);
        float4 a = t[k].read(uint2(lo, y)), b = t[k].read(uint2(max(hi - (1 << k) + 1, lo), y)); v = sign > 0 ? max(v, max(a, b)) : min(v, min(a, b));
    }
    return v;
}
kernel void ky_up(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { o.write(t.sample(sLin, (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()), level(0)), g); }
kernel void ky_disc(texture2d<float, access::write> o [[texture(0)]], array<texture2d<float>, 9> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    int r = int(floor(u.x)); float f = u.x - float(r); float4 a = disc(t, int2(g), r, u.y); if (f > 0.02f) a = mix(a, disc(t, int2(g), r + 1, u.y), f); o.write(a, g);
}
// ---- the wand: how like the pixel at a place, and what hangs together with it (union of names by atomic minima: every join is followed up until
// both sides have one name, so one pass over all neighbours joins everything, whatever its shape)
inline float3 wand_lg(float3 x) { return sign(x) * log2(1 + 64 * abs(x)) * 0.1f; }
kernel void ky_like(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float4 a = t.read(g), b = t.read(uint2(u.xy)); float r = length(float4(wand_lg(un(a)) - wand_lg(un(b)), a.a - b.a));
    o.write(float4(u.w <= 0 ? float(r <= u.z) : 1 - sstep(u.z, u.z + u.w, r)), g);
}
inline uint root(device atomic_uint* n, uint i) { uint x = i, y = atomic_load_explicit(&n[x], memory_order_relaxed); while (y != x) { x = y; y = atomic_load_explicit(&n[x], memory_order_relaxed); } return x; }
inline void unite(device atomic_uint* n, uint a, uint b) {
    for (bool done = false; !done;) {
        a = root(n, a); b = root(n, b); if (a == b) return;
        if (a < b) { uint old = atomic_fetch_min_explicit(&n[b], a, memory_order_relaxed); done = old == b; b = old; }
        else { uint old = atomic_fetch_min_explicit(&n[a], b, memory_order_relaxed); done = old == a; a = old; }
    }
}
kernel void ky_names(texture2d<float> m [[texture(4)]], device atomic_uint* n [[buffer(3)]], uint2 g [[thread_position_in_grid]]) { uint i = g.y * m.get_width() + g.x; atomic_store_explicit(&n[i], i, memory_order_relaxed); }
kernel void ky_join(texture2d<float> m [[texture(4)]], device atomic_uint* n [[buffer(3)]], uint2 g [[thread_position_in_grid]]) {
    if (m.read(g).r <= 0) return; uint w = m.get_width(), i = g.y * w + g.x;
    if (g.x > 0 && m.read(uint2(g.x - 1, g.y)).r > 0) unite(n, i, i - 1);
    if (g.y > 0 && m.read(uint2(g.x, g.y - 1)).r > 0) unite(n, i, i - w);
}
kernel void ky_name(texture2d<float> m [[texture(4)]], device atomic_uint* n [[buffer(3)]], uint2 g [[thread_position_in_grid]]) { uint i = g.y * m.get_width() + g.x; atomic_store_explicit(&n[i], root(n, i), memory_order_relaxed); }
kernel void ky_connected(texture2d<float, access::write> o [[texture(0)]], texture2d<float> m [[texture(4)]], constant float4& u [[buffer(0)]], device const uint* n [[buffer(3)]], uint2 g [[thread_position_in_grid]]) {
    uint w = m.get_width(), at = uint(u.y) * w + uint(u.x); o.write(float4(n[g.y * w + g.x] == n[at] ? m.read(g).r : 0.0f), g);
}
