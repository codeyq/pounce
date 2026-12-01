// Stylizing effects.
constant int FC_MODE [[function_constant(0)]];
constant int FC_SUB [[function_constant(1)]];
// ---- mosaic
struct MosU { float4 a; /* origin px, cell px, texels of the reduced picture per px */ float4 b; /* region centre px, half size px */ float4 c; /* feather px, region, columns, rows */ float4 d; /* first cell xy, -, - */ };
// exact area means of square cells: along the rows first, then down the columns; what lies outside of the picture counts nothing
inline float2 cell_span(float first, float size, float k, float end) { const float a = first + k * size; return float2(max(a, 0.0f), min(a + size, end)); }
kernel void st_rows(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant MosU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float w = float(t.get_width()); float2 x = cell_span(u.a.x + u.d.x * u.a.z, u.a.z, float(g.x), w); if (x.y <= x.x) { x.x = clamp(x.x, 0.0f, w - 1); x.y = x.x + 1; } float4 s = float4(0);
    for (int i = int(floor(x.x)); i < int(ceil(x.y)); i++) s += t.read(uint2(i, g.y)) * (min(float(i + 1), x.y) - max(float(i), x.x));
    o.write(s / (x.y - x.x), g);
}
kernel void st_columns(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant MosU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float h = float(t.get_height()); float2 y = cell_span(u.a.y + u.d.y * u.a.z, u.a.z, float(g.y), h); if (y.y <= y.x) { y.x = clamp(y.x, 0.0f, h - 1); y.y = y.x + 1; } float4 s = float4(0);
    for (int i = int(floor(y.x)); i < int(ceil(y.y)); i++) s += t.read(uint2(g.x, i)) * (min(float(i + 1), y.y) - max(float(i), y.x));
    o.write(s / (y.y - y.x), g);
}
kernel void st_half(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); o.write((t.read(min(g * 2, m)) + t.read(min(g * 2 + uint2(1, 0), m)) + t.read(min(g * 2 + uint2(0, 1), m)) + t.read(min(g * 2 + 1, m))) * 0.25f, g); }
// Cells of the other shapes: which one a place is in (column, row, which half), and its middle. Rows that are moved by half a cell are counted so that columns
// stand upright.
constant float ROW = 0.8660254f; // height of a row in cells
inline int half_floor(int r) { return (r - (r & 1)) / 2; }
inline int3 cell_id(float2 p, float s) {
    if (FC_MODE == 1) { // pointy-top hexagons, s from side to side
        float q = p.x / s - p.y / s * 0.57735027f, r = p.y / s * 1.15470054f, z = -q - r; float rx = round(q), ry = round(z), rz = round(r); float dx = abs(rx - q), dy = abs(ry - z), dz = abs(rz - r); if (dx > dy && dx > dz) rx = -ry - rz; else if (dz > dy) rz = -rx - ry;
        return int3(int(rx) + half_floor(int(rz)), int(rz), 0); }
    if (FC_MODE == 2) { // equilateral triangles of side s
        const float v = p.y / (s * ROW), u = p.x / s - v * 0.5f, iu = floor(u), iv = floor(v); return int3(int(iu) + half_floor(int(iv)), int(iv), (u - iu) + (v - iv) < 1 ? 0 : 1); }
    return int3(int2(floor(p / s)), 0);
}
inline float2 cell_mid(int3 c, float s) {
    if (FC_MODE == 1) return float2((float(c.x - half_floor(c.y)) + float(c.y) * 0.5f) * s, float(c.y) * ROW * s);
    if (FC_MODE == 2) { const float k = c.z == 0 ? 1.0f / 3 : 2.0f / 3, iu = float(c.x - half_floor(c.y)) + k, iv = float(c.y) + k; return float2((iu + iv * 0.5f) * s, iv * ROW * s); }
    return (float2(c.xy) + 0.5f) * s;
}
inline uint2 cell_place(int3 c, constant MosU& u) { const int2 q = c.xy - int2(u.d.xy); return uint2(clamp(FC_MODE == 2 ? int2(q.x * 2 + c.z, q.y) : q, int2(0), int2(u.c.zw) - 1)); }
// their means: the texels of the reduced picture whose quarters lie in the cell
kernel void st_cells_of(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant MosU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const int3 id = FC_MODE == 2 ? int3(int(g.x / 2) + int(u.d.x), int(g.y) + int(u.d.y), int(g.x & 1)) : int3(int2(g) + int2(u.d.xy), 0);
    const float s = u.a.z, k = u.a.w; const float2 m = cell_mid(id, s) + u.a.xy, sz = tsize(t), lo = max((m - s * 0.71f) * k, 0.0f), hi = min((m + s * 0.71f) * k, sz); float4 sum = float4(0); float n = 0;
    for (int y = int(floor(lo.y)); y < int(ceil(hi.y)); y++) for (int x = int(floor(lo.x)); x < int(ceil(hi.x)); x++) {
        float w = 0; const int c = s * k < 64 ? 4 : 2; // parts of a texel across: more where there are few texels
        for (int i = 0; i < c * c; i++) w += all(cell_id((float2(x, y) + (float2(i % c, i / c) + 0.5f) / float(c)) / k - u.a.xy, s) == id) ? 1.0f / float(c * c) : 0.0f;
        if (w > 0) { sum += t.read(uint2(x, y)) * w; n += w; }
    }
    o.write(n > 0 ? sum / n : t.read(uint2(clamp(m * k, float2(0), sz - 1))), g);
}
kernel void st_mosaic(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> cells [[texture(5)]], constant MosU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = float2(g) + 0.5f; float4 s = t.read(g), r = float4(0); float m = 1;
    if (u.c.y > 0.5f) { float2 d = p - u.b.xy; float sd; if (u.c.y < 1.5f) { float2 q = abs(d) - u.b.zw; sd = min(max(q.x, q.y), 0.0f) + length(max(q, 0.0f)); } else { float k0 = length(d / u.b.zw), k1 = length(d / (u.b.zw * u.b.zw)); sd = k1 > 1e-9f ? k0 * (k0 - 1) / k1 : -1e3f; } float f = max(u.c.x, 1.0f); m = sstep(0.5f, -0.5f, sd / f); if (m <= 0) { o.write(s, g); return; } }
    if (FC_MODE == 0) { float2 c = floor((p - u.a.xy) / u.a.z) - u.d.xy; r = cells.read(uint2(clamp(c, float2(0), float2(u.c.zw) - 1))); }
    else {
        // cell outlines are supersampled
        for (int k = 0; k < 4; k++) {
            const float2 q = p + (float2(k & 1, k >> 1) - 0.5f) * 0.5f - u.a.xy; const int3 id = cell_id(q, u.a.z); const float4 v = cells.read(cell_place(id, u));
            const float cov = FC_MODE == 3 ? saturate((u.a.z * 0.46f - length(q - cell_mid(id, u.a.z))) * 2 + 0.5f) : 1.0f; r += FC_MODE == 3 ? float4(v.rgb * (0.12f + 0.88f * cov), v.a) : v;
        }
        r *= 0.25f;
    }
    o.write(mix(s, r, m), g);
}
// ---- edges
struct EdgeU { float4 color; float4 bg; float4 a; /* threshold, gain, -, - */ };
inline float3 rgb_at(texture2d<float> t, float2 p, float2 is) { float4 c = t.sample(sLin, p * is, level(0)); return c.a > 1e-4f ? c.rgb / c.a : float3(0); }
kernel void st_edges(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> b [[texture(5)]], constant EdgeU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 is = 1.0f / tsize(b), p = float2(g) + 0.5f; float3 n[9]; for (int k = 0; k < 9; k++) n[k] = rgb_at(b, p + float2(k % 3 - 1, k / 3 - 1), is);
    float3 gx = (3 * (n[2] + n[8] - n[0] - n[6]) + 10 * (n[5] - n[3])) / 32, gy = (3 * (n[6] + n[8] - n[0] - n[2]) + 10 * (n[7] - n[1])) / 32, m3 = sqrt(gx * gx + gy * gy); float m = max3(m3.r, m3.g, m3.b) * u.a.y;
    float l = sstep(u.a.x, u.a.x + 0.16f, m); float4 s = t.read(g); float3 v = s.a > 1e-4f ? s.rgb / s.a : float3(0), r;
    switch (FC_MODE) {
        case 0: r = mix(u.bg.rgb, u.color.rgb, l); break;
        case 1: r = mix(v, u.color.rgb, l * u.color.w); break;
        case 2: { float3 h = n[4] / max(max3(n[4].r, n[4].g, n[4].b), 0.08f); float w = sstep(u.a.x, u.a.x + 0.5f, m); r = u.bg.rgb + h * u.color.rgb * (w * 1.15f + l * 0.35f) + u.color.rgb * sstep(0.75f, 1.2f, m) * 0.5f; break; }
        default: { // pencil: tone by dodging with the surroundings, plus contour
            float y = dot(v, LUMA), by = dot(n[4], LUMA); float tone = saturate(1 - saturate(y / max(by, 0.04f))) * 1.6f; float hatch = 0.75f + 0.5f * vnoise(p * float2(0.35f, 0.35f) + float2(p.y * 0.2f, 0), 7u); float k = saturate((max(l * 0.9f, tone * 1.1f) + 0.35f * saturate(0.45f - y)) * hatch); r = mix(u.bg.rgb, u.color.rgb, k); break; }
    }
    o.write(shown(float4(r * s.a, s.a)), g);
}
// ---- posterize, invert, tint
struct ToneU { float4 a; float4 b; float4 c; };
// `slope`: change of v per pixel; a step is never sharper than a pixel
inline float3 steps(float3 v, float n, float soft, float3 slope) { float3 w = max(max(soft * 0.5f, 1e-4f), slope * (n * 0.75f)); float3 x = v * n, b = round(x); return clamp(b - 1 + smoothstep(-w, w, x - b), 0.0f, n - 1) / (n - 1); }
kernel void st_posterize(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant ToneU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(shown(s), g); return; } const bool coded = e.info.w > 0.5f || hdr_code(e); float lo = coded ? e.info.z : 0.0f, hi = coded ? min(e.info.y * 1.25f, 1.0f) : 1.0f; float3 v = (s.rgb / s.a - lo) / (hi - lo);
    int2 m = int2(t.get_width(), t.get_height()) - 1; float3 gx = float3(0), gy = float3(0);
    for (int k = -1; k <= 1; k += 2) { gx += unpremul(t.read(uint2(clamp(int2(g) + int2(k, 0), int2(0), m)))).rgb * float(k); gy += unpremul(t.read(uint2(clamp(int2(g) + int2(0, k), int2(0), m)))).rgb * float(k); }
    float3 slope = sqrt(gx * gx + gy * gy) * (0.5f / (hi - lo));
    if (FC_MODE == 0) v = steps(v, u.a.x, u.a.y, slope); else { float y = dot(v, LUMA), q = steps(float3(y), u.a.x, u.a.y, float3(0.5f * length(float2(dot(gx, LUMA), dot(gy, LUMA))) / (hi - lo))).x; v = y > 1e-4f ? v * (q / y) : float3(q); }
    o.write(shown(float4((v * (hi - lo) + lo) * s.a, s.a)), g);
}
kernel void st_invert(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant ToneU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(shown(s), g); return; } float sum = e.info.w > 0.5f || hdr_code(e) ? e.info.z + e.info.y : 1.0f; float3 v = s.rgb / s.a, i = max(sum - v, 0.0f);
    switch (FC_MODE) { case 0: v = i; break; case 1: v += sum - 2 * dot(v, LUMA); break; case 2: v.r = i.r; break; case 3: v.g = i.g; break; default: v.b = i.b; break; }
    o.write(shown(float4(v * s.a, s.a)), g);
}
kernel void st_tint(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant ToneU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(shown(s), g); return; } float3 v = s.rgb / s.a; float lo = e.info.w > 0.5f ? e.info.z : 0.0f, hi = e.info.w > 0.5f ? e.info.y : 1.0f, y = dot(v, LUMA), k = (y - lo) / (hi - lo);
    float3 m = mix(u.a.rgb, u.b.rgb, k); if (u.c.y > 0.5f) m += y - dot(m, LUMA); o.write(shown(float4(mix(v, m, u.c.x) * s.a, s.a)), g);
}
// ---- scanlines: exact area coverage of the lines, whatever the preview size
struct ScanU { float4 a; /* spacing, duty, opacity, scroll (px@1080) */ float4 b; /* px@1080 per px, -, -, - */ };
inline float duty_int(float x, float p, float d) { float k = floor(x / p); return k * d * p + min(x - k * p, d * p); }
kernel void st_scan(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant ScanU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); float y0 = float(g.y) * u.b.x - u.a.w, y1 = y0 + u.b.x, p = u.a.x; float off = 4096 * p; float c = (duty_int(y1 + off, p, u.a.y) - duty_int(y0 + off, p, u.a.y)) / u.b.x; float lo = e.info.w > 0.5f ? e.info.z : 0.0f;
    o.write(float4(mix(s.rgb, float3(lo * s.a), saturate(c) * u.a.z), s.a), g);
}
// ---- glitch: every decision is a hash of position (in pixels of a 1080-line frame) and tick, so previews show the same accident
struct GlitchU { float4 a; /* amount, block, shift, noise: px@1080 */ float4 b; /* output px per px@1080, code of white, of an amplitude of one code */ uint4 s; /* seed, tick, slow tick, - */ };
inline float4 glitch_at(texture2d<float> t, float2 p, float2 to_uv, constant GlitchU& u) {
    float A = u.a.x; float2 d = float2(0); uint S = u.s.x * 7919u + u.s.y, S2 = u.s.x * 104729u + u.s.z;
    // rows of random height, a share of them torn sideways
    float k = floor(p.y / u.a.y), f = p.y / u.a.y - k; int row = int(k) * 2 + (f > 0.25f + 0.5f * hash11(int(k), S + 3u) ? 1 : 0); float h = hash11(row, S);
    if (h < A * 0.45f) d.x = (hash11(row, S + 1u) - 0.5f) * A * 360 * (hash11(row, S + 2u) > 0.8f ? 2.2f : 1.0f);
    // displaced rectangles
    float2 bl = floor(p / float2(u.a.y * 3.5f, u.a.y * 0.8f)); float hb = hash12(int2(bl), S + 9u); if (hb < A * 0.16f) d += (hash22(int2(bl), S + 10u) - 0.5f) * float2(300, 70) * A;
    // the whole frame rolls now and then, single lines tremble
    if (hash11(5, S2) < A * 0.10f) d.y += (hash11(6, S2) - 0.5f) * 320 * A;
    int line = int(p.y / 2); d.x += (hash11(line, S + 21u) - 0.5f) * 3 * A * (hash11(line / 5, S + 22u) < A * 0.5f ? 4.0f : 0.5f);
    float cs = u.a.z * (0.35f + 0.65f * hash11(7, S)) * (h < A * 0.6f ? 1.6f : 0.6f) * saturate(A * 1.5f); float2 q = p - d;
    float4 c = t.sample(sMir, q * to_uv, level(0)), r = t.sample(sMir, (q + float2(cs, 0)) * to_uv, level(0)), b = t.sample(sMir, (q - float2(cs, 0)) * to_uv, level(0)); // what is moved here is the only light there is: nothing below may be brighter than it
    const float most = max(max3(c.r, c.g, c.b), max(max3(r.r, r.g, r.b), max3(b.r, b.g, b.b))); c = float4(r.r, c.g, b.b, max3(c.a, r.a, b.a));
    if (hb > 1 - A * 0.05f) c.rgb = c.gbr; if (hb > 0.5f && hb < 0.5f + A * 0.04f) c.rgb = floor(c.rgb / max(c.a, 1e-3f) / u.b.y * 3 + 0.5f) / 3 * c.a * u.b.y;
    float n = hash12(int2(floor(p / 2)), S + 31u) - 0.5f; c.rgb += n * u.a.w * u.b.z * (hash11(line, S + 32u) < 0.06f * A ? 1.95f : 0.35f) * c.a;
    return float4(clamp(c.rgb, 0.0f, most), c.a);
}
kernel void st_glitch(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant GlitchU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    // pictures smaller than the pattern show its average
    int n = int(clamp(ceil(0.75f / u.b.x), 1.0f, 4.0f)); float2 to_uv = u.b.x / tsize(t); float4 s = float4(0);
    for (int j = 0; j < n; j++) for (int i = 0; i < n; i++) s += glitch_at(t, (float2(g) + (float2(i, j) + 0.5f) / float(n)) / u.b.x, to_uv, u);
    o.write(s / float(n * n), g);
}
// ---- data mosh: blocks whose movement goes on although their picture does not come any more. They drift with their neighbours, and leave smears
struct MoshU { float4 a; /* amount, block px@1080, output px per px@1080, share of the run */ uint4 s; /* seed and run, moments since, -, - */ float4 c; };
kernel void st_mosh(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant MoshU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 p = (float2(g) + 0.5f) / u.a.z, sz = tsize(t), bl = floor(p / u.a.y); const uint S = u.s.x;
    // whether a block is lost, and its way: the same for the whole run
    const float lost = vnoise(bl * 0.21f, S + 3u) + 0.25f * hash12(int2(bl), S + 5u); if (lost < 1.05f - 0.75f * u.a.x) { o.write(t.read(g), g); return; }
    const float2 way = float2(vnoise(bl * 0.13f, S + 11u), vnoise(bl * 0.13f, S + 17u)) - 0.5f, d = way * (u.a.x * 420 * u.a.w * u.a.w);
    o.write(t.sample(sMir, (p - d) * u.a.z / sz, level(0)), g);
}
