// Effects that work in the depth of a picture: 1 is nearest, 0 farthest (R16F, over the frame).
constant int FC_MODE [[function_constant(0)]];
constant int FC_EDGE [[function_constant(1)]];
// ---- depth that was recorded beside the picture: its brightness, in the orientation of the picture (quarter turns, + 4 mirrored: `orient` of layers)
struct RecU { float4 a; /* black, scale, more is farther, turn */ float4 b; /* where it lies in the plane: x, y, width, height */ };
kernel void dp_recorded(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant RecU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 p = (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()); float2 s = p; const uint k = uint(u.a.w);
    switch (k & 3) { case 1: s = float2(p.y, 1 - p.x); break; case 2: s = 1 - p; break; case 3: s = float2(1 - p.y, p.x); break; default: break; }
    if (k & 4) s.x = 1 - s.x;
    const float v = saturate((t.read(uint2(clamp(s, 0.0f, 0.999999f) * u.b.zw + u.b.xy)).r - u.a.x) * u.a.y); o.write(float4(u.a.z > 0.5f ? 1 - v : v), g);
}
// ---- depth that follows the edges of the picture: the local straight line from its tone to the depth (guided filter), found at a quarter
struct GuideU { float4 a; /* reduction, 1/reduction, share, - */ };
kernel void dp_pair(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> d [[texture(5)]], constant GuideU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const uint f = uint(u.a.x); const uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float4 s = float4(0);
    for (uint j = 0; j < f; j++) for (uint i = 0; i < f; i++) { const uint2 q = min(g * f + uint2(i, j), m); const float y = dot(unpremul(t.read(q)).rgb, LUMA) - 0.5f, v = d.read(q).r - 0.5f; s += float4(y, v, y * v, y * y); }
    o.write(s / float(f * f), g);
}
kernel void dp_line(texture2d<float, access::write> o [[texture(0)]], texture2d<float> s [[texture(4)]], uint2 g [[thread_position_in_grid]]) {
    const float4 v = s.read(g); const float a = (v.z - v.x * v.y) / (max(v.w - v.x * v.x, 0.0f) + 8e-4f); o.write(float4(a, v.y - a * v.x, 0, 0), g);
}
kernel void dp_guided(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> d [[texture(5)]], texture2d<float> l [[texture(6)]], constant GuideU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 c = bspline(l, (float2(g) + 0.5f) * u.a.y, 1.0f / tsize(l)).rg; const float y = dot(unpremul(t.read(g)).rgb, LUMA) - 0.5f, v = d.read(g).r;
    o.write(float4(saturate(mix(v, c.x * y + c.y + 0.5f, u.a.z))), g);
}
// ---- the map, or a matte of what lies between two distances
struct ShowU { float4 a; /* from, to, softness, invert */ float4 b; /* code of white */ };
kernel void dp_show(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> d [[texture(5)]], constant ShowU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); const float x = 1 - d.read(g).r; float m;
    if (FC_MODE == 0) { m = 1 - saturate((x - u.a.x) / (abs(u.a.y - u.a.x) < 1e-4f ? 1e-4f : u.a.y - u.a.x)); m = mix(m, m * m * (3 - 2 * m), u.a.z); }
    else { const float lo = min(u.a.x, u.a.y), hi = max(u.a.x, u.a.y), w = max(u.a.z, 1e-3f); m = (lo <= 0 ? 1.0f : sstep(lo - w, lo, x)) * (hi >= 1 ? 1.0f : sstep(hi + w, hi, x)); }
    if (u.a.w > 0.5f) m = 1 - m;
    o.write(FC_MODE == 0 ? float4(float3(m * u.b.x) * s.a, s.a) : s * m, g);
}
// ---- focus: how near is what it is on (a disc around a point, or a number); two points and how far it is on the way from one to the other
struct AtU { float4 a; /* point, radius of the disc, all in shares of the frame, x from y */ float4 b; /* second point, how far, aspect */ float4 c; /* nearness, by the number, -, - */ };
static inline float near_at(texture2d<float> d, float2 p, float r, float aspect) {
    float s = 0; for (int j = -2; j <= 2; j++) for (int i = -2; i <= 2; i++) s += d.sample(sLin, saturate(p + float2(float(i) / aspect, float(j)) * (r * 0.5f)), level(0)).r; return s / 25;
}
kernel void dp_at(texture2d<float, access::write> o [[texture(0)]], texture2d<float> d [[texture(4)]], constant AtU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float n = u.c.y > 0.5f ? u.c.x : mix(near_at(d, u.a.xy, u.a.z, u.b.w), u.b.z > 0 ? near_at(d, u.b.xy, u.a.z, u.b.w) : 0.0f, u.b.z); o.write(float4(n), g);
}
// how near the thing is that stands out: of several the nearest counts most. Where nothing does, what is in the middle
kernel void dp_under(texture2d<float, access::write> o [[texture(0)]], texture2d<float> d [[texture(4)]], texture2d<float> m [[texture(5)]], uint2 g [[thread_position_in_grid]]) {
    float s = 0, n = 0; for (int j = 0; j < 64; j++) for (int i = 0; i < 64; i++) { const float2 p = (float2(i, j) + 0.5f) / 64; const float v = d.sample(sLin, p, level(0)).r, w = m.sample(sLin, p, level(0)).r * pow(v + 0.02f, 4.0f); s += v * w; n += w; }
    o.write(float4(n > 1e-5f ? s / n : near_at(d, float2(0.5f), 0.02f, float(d.get_width()) / d.get_height())), g);
}
kernel void dp_small(texture2d<float, access::write> o [[texture(0)]], texture2d<float> m [[texture(4)]], uint2 g [[thread_position_in_grid]]) {
    o.write(float4(m.sample(sLin, (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()), level(0)).r), g);
}
// how near what stands out is, by what lies well inside of its outline: the map is coarse, and beside the outline it is half of what is behind
kernel void dp_inside(texture2d<float, access::write> o [[texture(0)]], texture2d<float> d [[texture(4)]], texture2d<float> m [[texture(5)]], uint2 g [[thread_position_in_grid]]) {
    const float2 p = (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()); const float w = pow(saturate(m.sample(sLin, p, level(0)).r), 6.0f); o.write(float4(d.sample(sLin, p, level(0)).r * w, w, 0, 0), g);
}
// what stands out is sharp up to its outline, where it is as near as the focus: a second person far behind is not
constant float ALIKE = 0.15f;
kernel void dp_spare(texture2d<float, access::write> o [[texture(0)]], texture2d<float> k [[texture(4)]], texture2d<float> m [[texture(5)]], texture2d<float> d [[texture(6)]], texture2d<float> f [[texture(7)]], uint2 g [[thread_position_in_grid]]) {
    const float2 q = d.sample(sLin, (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()), level(0)).rg; const float x = q.y > 1e-4f ? abs(f.read(uint2(0)).r - q.x / q.y) : 0.0f;
    // (a little of what is behind is sharp with it: what is not all of it would be spread over what is behind, and glow)
    o.write(float4(k.read(g).r * (1 - sstep(0.03f, 0.3f, m.read(g).r) * (1 - sstep(ALIKE, 2 * ALIKE, x)))), g);
}
// How far a point is spread: px of the output, + behind what is sharp, - in front of it. Mode 0: as a lens (from the difference of nearness), 1: opens over a feather
struct CocU { float4 a; /* px per difference, half of what is sharp, share in front, most px */ float4 b; /* 1: radius, half, feather, - */ };
kernel void dp_coc(texture2d<float, access::write> o [[texture(0)]], texture2d<float> d [[texture(4)]], texture2d<float> f [[texture(5)]], constant CocU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float x = f.read(uint2(0)).r - d.read(g).r; // + behind
    float r = FC_MODE == 0 ? min(max(abs(x) - u.a.y, 0.0f) * u.a.x, u.a.w) : u.b.x * sstep(u.b.y, u.b.y + max(u.b.z, 1e-3f), abs(x));
    o.write(float4(x < 0 ? -r * u.a.z : r), g);
}
// light at a working size with the spread beside it: of the texels of a reduction the one that is in front decides
// (where there is no picture, beside one that does not fill its frame, there is no light to spread either)
constant float NOWHERE = 6e4f; static inline bool nowhere(float spread) { return spread > 3e3f; }
struct PrepU { float4 a; /* reduction, light of bright (1 = white), highlight boost, threshold */ };
kernel void dp_prep(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> k [[texture(5)]], constant PrepU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const uint f = uint(u.a.x); const uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float3 s = float3(0); float sum = 0, least = 1e9f, n = 0;
    for (uint j = 0; j < f; j++) for (uint i = 0; i < f; i++) {
        const uint2 q = min(g * f + uint2(i, j), m); float4 c = to_linear(e, t.read(q)); if (c.a < 0.5f) continue; const float l = max3(c.r, c.g, c.b); c.rgb *= 1 + u.a.z * sstep(u.a.w, max(u.a.w * 1.25f, 1.0f), l / u.a.y);
        // (what is sharp gives nothing away: at an edge the light of a reduction is that of what is spread)
        const float r = k.read(q).r, w = abs(r) + 1e-3f; s += c.rgb * w; sum += r * w; n += w; least = min(least, r);
    }
    o.write(n <= 0 ? float4(0, 0, 0, NOWHERE) : float4(s / n, least < -0.5f ? least : sum / n), g);
}
kernel void dp_prep_half(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) {
    const uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float3 s = float3(0); float sum = 0, least = 1e9f, n = 0;
    for (uint j = 0; j < 2; j++) for (uint i = 0; i < 2; i++) { const float4 c = t.read(min(g * 2 + uint2(i, j), m)); if (nowhere(c.a)) continue; const float w = abs(c.a) + 1e-3f; s += c.rgb * w; sum += c.a * w; n += w; least = min(least, c.a); }
    o.write(n <= 0 ? float4(0, 0, 0, NOWHERE) : float4(s / n, least < -0.5f ? least : sum / n), g);
}
// Every point of light gives its light to all that its spread covers (seen from where it arrives). What lies behind a point spreads over it no further than that
// point is spread itself: what is sharp keeps its edge. What is spread in front lies over it, as much as it covers (second picture); within it what is behind shows
// through where it does not cover. pts: offset in texels, weight (1 in all), how far out in the aperture (1 = its rim)
struct GatherU { float4 a; /* taps, largest spread in texels, px of the output per texel, rim in texels */ };
kernel void dp_gather(texture2d<float, access::write> o [[texture(0)]], texture2d<float, access::write> f [[texture(1)]], texture2d<float> t [[texture(4)]], constant GatherU& u [[buffer(0)]], constant float4* pts [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    const float2 sz = tsize(t), is = 1.0f / sz, p = float2(g) + 0.5f; const float4 own = t.read(g); const float rc = own.a / u.a.z, R2 = u.a.y * u.a.y; const int n = int(u.a.x);
    if (nowhere(own.a)) { // (what is made smaller is read between texels: beside the picture stands what is at its border)
        float4 s = float4(0); for (int i = 0; i < n; i++) { const float4 c = t.sample(sLin, edge_map(p + pts[i].xy, sz, FC_EDGE) * is, level(0)); if (!nowhere(c.a)) s += float4(c.rgb, 1) / (1 + dot(pts[i].xy, pts[i].xy)); }
        o.write(float4(s.a > 0 ? s.rgb / s.a : float3(0), 1), g); f.write(float4(0), g); return;
    }
    if (rc < -0.5f) {
        float4 near = float4(0), far = float4(0), over = float4(0);
        for (int i = 0; i < n; i++) {
            const float4 c = t.sample(sLin, edge_map(p + pts[i].xy, sz, FC_EDGE) * is, level(0)); if (nowhere(c.a)) continue; const float rs = c.a / u.a.z, at = pts[i].w * u.a.y;
            // what lies much further in front lies over it too
            if (rs < 1.5f * rc - 0.5f) { const float w = saturate((-rs - at) / u.a.w + 0.5f) * pts[i].z; if (w > 0) over += float4(c.rgb, 1) * (w * R2 / max(rs * rs, 1.0f)); continue; }
            const float w = saturate((-rc - at) / u.a.w + 0.5f) * pts[i].z; if (w <= 0) continue; if (rs < 0.5f * rc) near += float4(c.rgb, 1) * w; else far += float4(c.rgb, 1) * w;
        }
        const float3 a = near.a > 0 ? near.rgb / near.a : own.rgb; const float k = near.a > 0 ? near.a / (near.a + far.a) : 1.0f;
        o.write(float4(far.a > 0 ? mix(far.rgb / far.a, a, k) : a, 1), g); f.write(over.a > 0 ? float4(over.rgb / over.a, saturate(over.a)) : float4(0), g); return;
    }
    // (its own light counts as one of the taps)
    float4 s = float4(own.rgb, 1) * (1.0f / (max(rc * rc, 1.0f) * float(n))); float4 over = float4(0), around = float4(0);
    for (int i = 0; i < n; i++) {
        const float4 c = t.sample(sLin, edge_map(p + pts[i].xy, sz, FC_EDGE) * is, level(0)); if (nowhere(c.a)) continue; const float rs = c.a / u.a.z, far = pts[i].w * u.a.y;
        if (rs < -0.5f) { const float w = saturate((-rs - far) / u.a.w + 0.5f) * pts[i].z; if (w > 0) over += float4(c.rgb, 1) * (w * R2 / max(rs * rs, 1.0f)); continue; }
        if (rs > 1) around += float4(c.rgb, 1) / (1 + dot(pts[i].xy, pts[i].xy));
        const float reach = rs < rc - 0.5f ? rs : min(rs, rc), w = saturate((reach - far) / u.a.w + 0.5f); if (w <= 0) continue;
        s += float4(c.rgb, 1) * (w * pts[i].z / max(rs * rs, 1.0f));
    }
    // (what is sharp is taken from the picture: here stands what is around it, or its light would be read into the spread beside it when that is made larger)
    o.write(float4(rc < 0.25f && around.a > 0 ? around.rgb / around.a : s.rgb / s.a, 1), g); f.write(over.a > 0 ? float4(over.rgb / over.a, saturate(over.a)) : float4(0), g);
}
struct CompU { float4 a; /* 1/scale, scale, -, - */ };
kernel void dp_comp(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> b [[texture(5)]], texture2d<float> k [[texture(6)]], texture2d<float> f [[texture(7)]], constant CompU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 own = t.read(g); const float r = abs(k.read(g).r), m = sstep(0.35f, 1.0f, r / max(u.a.y, 1.0f)); const float2 q = (float2(g) + 0.5f) * u.a.x;
    const float4 fr = u.a.x > 0.99f ? f.read(g) : max(bspline(f, q, 1.0f / tsize(f)), 0.0f); if (m <= 0 && fr.a <= 1e-3f) { o.write(own, g); return; }
    float4 c = to_linear(e, own); if (m > 0) { const float3 v = u.a.x > 0.99f ? b.read(g).rgb : max(bspline(b, q, 1.0f / tsize(b)).rgb, 0.0f); c.rgb = mix(c.rgb, v, m); }
    o.write(from_linear(e, float4(mix(c.rgb, fr.rgb, saturate(fr.a)), c.a)), g);
}
// ---- haze: light of the way to a point that is lost, and light that the way gives. exp(-density x way), as in air
struct HazeU { float4 color; /* linear, - */ float4 a; /* thickness to the farthest, begins at, height, falloff */ float4 b; /* light px, towards the light, halos */ float4 c; /* turbulence, 1/scale in output px, time, seed */ float4 d; /* rays, aspect-free size px, -, - */ };
static inline float haze_way(constant HazeU& u, float n, float2 p, float2 sz) {
    float w = max(1 - n - u.a.y, 0.0f);
    const float up = 1 - p.y / sz.y; if (u.a.z < 1) w *= exp(-max(up - u.a.z, 0.0f) * (1 + 24 * u.a.w));
    if (u.c.x > 0) w *= max(1 + u.c.x * 2.2f * fbm3(float3(p * u.c.y, u.c.z), uint(u.c.w), 4), 0.0f);
    return w * u.a.x;
}
kernel void dp_haze(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> d [[texture(5)]], texture2d<float> h [[texture(6)]], texture2d<float> r [[texture(7)]], constant HazeU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(s, g); return; }
    const float2 p = float2(g) + 0.5f, sz = tsize(t); const float T = exp(-haze_way(u, d.read(g).r, p, sz)); float4 c = to_linear(e, s);
    const float2 q = (p - u.b.xy) / u.d.y; const float lit = 1 + 3 * u.b.z * exp(-dot(q, q) * 8); float3 air = u.color.rgb * lit;
    if (u.b.w > 0) air += max(bspline(h, p * 0.5f, 1.0f / tsize(h)).rgb, 0.0f) * (u.b.w * 1.5f);
    if (u.d.x > 0) air += max(bspline(r, p * 0.5f, 1.0f / tsize(r)).rgb, 0.0f) * (u.d.x * 3);
    c.rgb = c.rgb * T + air * ((1 - T) * c.a); o.write(from_linear(e, c), g);
}
