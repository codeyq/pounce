// Keying and matte effects.
// ---- chroma key: the screen colour is estimated everywhere from the picture itself (uneven light, vignetting), the matte is the share of that
// colour left in a pixel, and the foreground is what remains after subtracting it. All in linear light.
struct KeyU {
    float4 screen;  // linear key colour, its luminance
    float4 a;       // tolerance, softness, keep shadows, despill
    float4 b;       // clip black, clip white, -, -
    float4 spill;   // replacement colour linear, light wrap
};
inline float3 chroma_of(float3 c, float y) { return c - y; }
// (amount along the screen hue, distance from it) relative to a screen chroma s
inline float2 split_hue(float3 c, float3 s) { float n = max(dot(s, s), 1e-8f), p = dot(c, s) / n; return float2(p, length(c - s * p) / sqrt(n)); }
// averages of 4x4 pixels in linear light, where noise is small: what everything that looks at the surroundings starts from
kernel void mk_quarter(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float4 c = float4(0); for (uint j = 0; j < 4; j++) for (uint i = 0; i < 4; i++) c += to_linear(e, t.read(min(g * 4 + uint2(i, j), m)));
    o.write(c / 16, g);
}
kernel void mk_screen(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant KeyU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    // a quarter of that size: colour of what surely is screen, weight in w
    uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float3 sc = chroma_of(u.screen.rgb, u.screen.w); float4 s = float4(0);
    for (uint j = 0; j < 4; j++) for (uint i = 0; i < 4; i++) {
        float4 c = t.read(min(g * 4 + uint2(i, j), m)); float y = dot(c.rgb, e.luma.rgb); float2 h = split_hue(chroma_of(c.rgb, y), sc);
        // hue close to the key, not much darker, brighter or greyer than it
        float w = sstep(0.22f, 0.4f, h.x) * (1 - sstep(1.7f, 2.4f, h.x)) * (1 - sstep(0.35f, 0.6f, h.y / max(h.x, 1e-3f))) * sstep(0.35f, 0.6f, h.x * u.screen.w / max(y, 1e-5f)) * c.a;
        s += float4(c.rgb * w, w);
    }
    o.write(s / 16, g);
}
// the same against what the first pass found around here: mixtures of screen and foreground (glass, soft edges) are not screen, however the
// screen colour was picked
kernel void mk_screen_strict(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> near [[texture(5)]], constant KeyU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 c = t.read(g), n = near.sample(sLin, (float2(g) + 0.5f) / tsize(t), level(0)); float3 s = n.w > 0.02f ? n.rgb / n.w : u.screen.rgb;
    float y = dot(c.rgb, e.luma.rgb), sy = dot(s, e.luma.rgb); float2 h = split_hue(chroma_of(c.rgb, y), chroma_of(s, sy));
    float w = sstep(0.3f, 0.5f, h.x) * (1 - sstep(1.7f, 2.4f, h.x)) * (1 - sstep(0.15f, 0.3f, h.y / max(h.x, 1e-3f))) * sstep(0.84f, 0.95f, h.x * sy / max(y, 1e-5f)) * c.a;
    o.write(float4(c.rgb * w, w), g);
}
kernel void mk_pull(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { float2 is = 1.0f / tsize(t), p = (float2(g) + 0.5f) * 2; o.write(t.sample(sLin, p * is, level(0)), g); }
kernel void mk_push(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> c [[texture(5)]], uint2 g [[thread_position_in_grid]]) {
    float4 a = t.read(g), b = bspline(c, (float2(g) + 0.5f) * 0.5f, 1.0f / tsize(c)); float k = saturate(a.w * 1.6f); float4 r = a + b * (1 - k) * (b.w > 1e-6f ? 1.0f : 0.0f); o.write(r, g);
}
kernel void mk_lit(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant KeyU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 c = t.read(g); const float y = c.w > 1e-4f ? dot(c.rgb, e.luma.rgb) / c.w : 0.0f; o.write(c * clamp(pow(max(y, 0.0f) / max(u.screen.w, 1e-4f), 8.0f), 0.01f, 8.0f), g);
}
inline float3 plate_color(float4 s, constant KeyU& u) { return s.w > 0.02f ? mix(u.screen.rgb, s.rgb / max(s.w, 1e-4f), sstep(0.02f, 0.15f, s.w)) : u.screen.rgb; }
// share of the screen colour -> matte
inline float key_curve(float k, constant KeyU& u) { float hi = mix(0.97f, 0.45f, u.a.x * u.a.x), lo = hi * 0.55f * pow(1 - u.a.y, 6.0f); return 1 - saturate((k - lo) / max(hi - lo, 1e-3f)); }
// matte before clean-up (0 screen .. 1 foreground), shadow density, the least matte the amount of screen colour allows, that amount. v: straight colour
inline float4 matte_of(float3 v, float3 sl, float2 uv, texture2d<float> wide, constant KeyU& u, constant EncU& e) {
    float sy = dot(sl, e.luma.rgb), y = dot(v, e.luma.rgb); float2 h = split_hue(chroma_of(v, y), chroma_of(sl, sy));
    // a wedge around the screen hue: what deviates from the hue counts as foreground
    float slope = mix(2.6f, 0.45f, saturate(u.a.x * 1.15f)), m = key_curve(h.x - max(h.y - 0.06f, 0.0f) * slope, u), least = key_curve(h.x, u); if (m >= 1) return float4(1, 0, least, h.x);
    // of the screen's hue but darker than the screen around here: a shadow. Uneven light is wide, noise and quantization are faint: neither counts
    float4 w = wide.sample(sLin, uv, level(0)); float wy = w.w > 0.02f ? dot(w.rgb / w.w, e.luma.rgb) : u.screen.w, d = saturate(1 - y / max(wy, 1e-4f));
    return float4(m, d * sstep(0.02f, 0.12f, d) * sstep(0.35f, 0.75f, h.x * sy / max(y, 1e-4f) * 0.8f) * (1 - m), least, h.x);
}
// colour of what surely is foreground and evenly so (a soft edge is not): an eighth of the size, weight in w
kernel void mk_fore(texture2d<float, access::write> o [[texture(0)]], texture2d<float> quarter [[texture(4)]], texture2d<float> plate [[texture(5)]], texture2d<float> wide [[texture(6)]], constant KeyU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    int2 m = int2(quarter.get_width(), quarter.get_height()) - 1, p = int2(g * 2); float lo = 1e9f, hi = -1e9f, sure = 1; float2 is = 1.0f / tsize(quarter); float4 mean = float4(0);
    for (int j = -1; j <= 2; j++) for (int i = -1; i <= 2; i++) {
        int2 q = clamp(p + int2(i, j), int2(0), m); float4 c = quarter.read(uint2(q)); if (c.a <= 1e-5f) { o.write(float4(0), g); return; }
        float2 uv = (float2(q) + 0.5f) * is; float4 r = matte_of(c.rgb / c.a, plate_color(plate.sample(sLin, uv, level(0)), u), uv, wide, u, e);
        if (i >= 0 && i < 2 && j >= 0 && j < 2) mean += c * 0.25f; lo = min(lo, r.w); hi = max(hi, r.w); sure = min(sure, r.x); if (sure <= 0.95f || hi - lo >= 0.16f) { o.write(float4(0), g); return; }
    }
    float w = sstep(0.95f, 0.99f, sure) * (1 - sstep(0.08f, 0.16f, hi - lo));     w *= mean.a; o.write(mean.a > 1e-4f ? float4(mean.rgb / mean.a * w, w) : float4(0), g);
}
// the matte. Where a pixel lies between the screen and the foreground around it, how far along says how much of each there is. The result stays
// between what the hue alone and the amount alone say; then the clean-up
inline float2 matte_at(float4 src, float4 c, float3 s, float2 uv, texture2d<float> wide, texture2d<float> fore, constant KeyU& u, constant EncU& e) {
    if (src.a <= 1e-5f) return float2(0);
    float3 v = c.rgb / c.a;
    float4 r = matte_of(v, s, uv, wide, u, e); float m = r.x, sh = r.y;
    // Where the hue says "solid" because the foreground's own red or yellow cancels the screen's green (skin does), the place on the line between screen
    // and foreground still tells a soft edge. Only what lies very close to that line and well inside it: a shaded surface is off it.
    float4 f4 = fore.sample(sLin, uv, level(0));
    if (f4.w > 1e-4f) {
        const float3 F = f4.rgb / f4.w, d = F - s; const float n = max(dot(d, d), 1e-8f), k = dot(v - s, d) / n, off = length(v - s - d * k) / sqrt(n), conf = sstep(0.01f, 0.1f, f4.w);
        // Light of the screen on a solid surface lies near that line too, but it adds to the surface's own light; transparency takes of it. The channel in
        // which the surface is strongest over the screen tells them apart
        const int e0 = d.r >= d.g && d.r >= d.b ? 0 : d.g >= d.b ? 1 : 2; const float strong = d[e0];
        const float agree = strong > 0.2f * sqrt(n) ? 1 - sstep(0.04f, 0.10f, abs(k - (v[e0] - s[e0]) / strong)) : 0.0f, tight = (1 - sstep(0.025f, 0.05f, off)) * agree;
        if (r.z < m) {
            // on that line the place says how much: no curve of the settings comes in between (0.67 is 0.67); only what is screen by the amount alone stays it
            float line = clamp(k, min(r.z, 1 - saturate(r.w)), m); line = mix(line, saturate(k), tight); line = mix(line, clamp(key_curve(1 - k, u), r.z, m), sstep(0.02f, 0.0f, k));
            m = mix(m, line, (1 - sstep(0.06f, 0.16f, off)) * conf);
        } else m = mix(m, saturate(k), tight * (1 - sstep(0.78f, 0.90f, k)) * conf * sstep(0.0f, 0.15f, k));
        sh *= (1 - m) / max(1 - r.x, 1e-4f);
    }
    m = saturate((m - u.b.x) / max(u.b.y - u.b.x, 1e-3f));
    return float2(m * src.a, min(sh, 1 - m) * u.a.z * src.a);
}
kernel void mk_matte(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> plate [[texture(5)]], texture2d<float> wide [[texture(6)]], texture2d<float> fore [[texture(7)]], constant KeyU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float2 uv = (float2(g) + 0.5f) / tsize(t); const float4 src = t.read(g);
    o.write(float4(matte_at(src, to_linear(e, src), plate_color(plate.sample(sLin, uv, level(0)), u), uv, wide, fore, u, e), 0, 0), g);
}
// moves the edge: the matte is blurred and cut where a straight edge would have moved by `s` blur radii
kernel void mk_shift(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { float4 m = t.read(g); o.write(float4(saturate((m.r - u.x) / max(u.y - u.x, 1e-3f)), m.g, 0, 0), g); }
// Spill of a green screen on a foreground colour `v` (straight, linear light of the working gamut), taken out by `k` of the screen's light of one
// channel. Green beyond the strongest of red and blue is spill, whatever else it is. Warm surfaces have less green than that: unspilled skin and wood lie on a line
// between neutral and skin, hair and cloth on one a little more to yellow, so green beyond these is spill where the colour cannot be a natural yellow.
// Plates that are no green screen keep the plain rule.
inline float3 despill(constant EncU& e, float3 v, float3 sl, float k) {
    float3 s = e.to709 * sl, c = e.to709 * v; const bool green = s.g > max(s.r, s.b), blue = s.b > max(s.r, s.g); if (!(green || blue)) return v;
    float hot = green ? c.g : c.b; const float other = green ? c.b : c.g, mx = max(c.r, other); float x = max(hot - mx, 0.0f);
    if (green) {
        const float warm = c.r > c.b ? 1.0f : 0.0f, bg = c.b / max(c.r, 1e-5f), gr = c.g / max(c.r, 1e-5f), lo = c.b;
        // a natural yellow has hardly any blue (bg below 0.1); between 0.1 and 0.2 the rules fade in
        const float rule = warm * sstep(0.08f, 0.2f, bg);
        // beyond red there is spill whatever it is, and a surface that is darker in blue than in red had as much again: neutral ones had no more
        x *= 1 + rule * 1.4f * saturate((0.7f - bg) / 0.45f); x = min(x, max(c.g - (lo + 0.58f * (c.r - lo)), hot - mx));
        // skin, red and brown lie on a line of their own; unspilled, the green is below half of the red
        // (dark ones also when spill has made them nearly as green as red: cloth of that green is hardly ever so dark)
        const float dark = (1 - sstep(0.08f, 0.16f, c.r)) * (1 - sstep(1.5f, 2.2f, gr));
        const float skin = rule * sstep(0.12f, 0.2f, bg) * (1 - sstep(0.4f, 0.5f, bg)) * max(1 - sstep(0.58f, 0.72f, gr), dark); x = max(x, skin * max(c.g - (lo + 0.25f * (c.r - lo)), 0.0f));
    }
    x *= k;
    float3 d = float3(0); if (green) d.g = x; else d.b = x; return e.from709 * max(c - d, 0.0f);
}
constant int FC_VIEW [[function_constant(0)]];
constant int FC_HERE [[function_constant(2)]]; // the matte is made where it is used (nothing softens or moves it), with the bits it would have in its picture
kernel void mk_comp(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> mt [[texture(5)]], texture2d<float> plate [[texture(6)]], texture2d<float> soft [[texture(7)]], texture2d<float> below [[texture(8)]], texture2d<float> wide [[texture(9)]], texture2d<float> fore [[texture(10)]], constant KeyU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 src = t.read(g); float2 uv = (float2(g) + 0.5f) / tsize(t); float4 c = to_linear(e, src); float3 sl = plate_color(plate.sample(sLin, uv, level(0)), u);
    float2 ms = FC_HERE ? float2(half2(matte_at(src, c, sl, uv, wide, fore, u, e))) : mt.read(g).rg; float m = min(ms.r, src.a);
    if (FC_VIEW == 1) { o.write(shown(float4(float3(m), 1)), g); return; }
    // unmix: what is left after taking the screen's share out
    float3 f = max(c.rgb - sl * max(c.a - m, 0.0f), 0.0f);
    // residual spill: what is left of the screen's own channel beyond what surfaces of these colours have
    if (u.a.w > 0) { const float3 v = f / max(m, 1e-4f), w = despill(e, v, sl, u.a.w * (2 - u.a.w)); f = max(w, 0.0f) * m + u.spill.rgb / max(dot(u.spill.rgb, e.luma.rgb), 1e-4f) * (max(dot((v - w) * m, e.luma.rgb), 0.0f) * min(dot(u.spill.rgb, e.luma.rgb) * 2, 1.0f)); }
    if (u.spill.w > 0) { // light from behind wraps around the edge
        float edge = saturate(1 - soft.sample(sLin, uv, level(0)).r) * m; float4 b = below.sample(sLin, uv, level(0)); f += to_linear(e, b).rgb * edge * u.spill.w;
    }
    float a = m + ms.g * (1 - m); // shadows stay as black veil
    o.write(shown(from_linear(e, float4(f, a))), g);
}
// ---- luma key
struct LumU { float4 a; /* low, high, low soft, high soft */ float4 b; /* invert, -, -, - */ };
kernel void mk_luma(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant LumU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); float y = 0;
    // scene light is measured on the scale of a display: white 1, its gamma
    if (s.a > 1e-4f) y = e.info.w > 0.5f ? pow(max(luma_of(e, enc_decode(e, s.rgb / s.a)), 0.0f), 1 / 2.4f) : dot(s.rgb / s.a, LUMA);
    float lo = u.a.x <= 0 && u.a.z <= 0 ? 1.0f : sstep(u.a.x - u.a.z - 1e-4f, u.a.x + 1e-4f, y), hi = u.a.y >= 1 && u.a.w <= 0 ? 1.0f : 1 - sstep(u.a.y - 1e-4f, u.a.y + u.a.w + 1e-4f, y);
    float m = lo * hi; if (u.b.x > 0.5f) m = 1 - m; o.write(float4(m * s.a), g);
}
kernel void mk_apply(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> mt [[texture(5)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); float m = min(mt.read(g).r, s.a); if (FC_VIEW == 1) { o.write(shown(float4(float3(m), 1)), g); return; } o.write(shown(s.a > 1e-5f ? s * (m / s.a) : float4(0)), g);
}
// ---- shapes (signed distance in px, negative inside)
struct ShapeU { float4 a; /* centre px, half size px */ float4 b; /* cos, sin, roundness, sides */ float4 c; /* feather px, invert, -, - */ };
inline float sd_box(float2 p, float2 b, float r) { float2 q = abs(p) - b + r; return min(max(q.x, q.y), 0.0f) + length(max(q, 0.0f)) - r; }
inline float sd_ellipse(float2 p, float2 ab) { // first-order distance: exact on the outline, accurate near it
    float k0 = length(p / ab), k1 = length(p / (ab * ab)); return k1 > 1e-9f ? k0 * (k0 - 1) / k1 : -min(ab.x, ab.y);
}
// regular polygon, circumradius 1, first corner up
inline float sd_poly(float2 p, int n, float r) {
    float an = PI2 * 0.5f / float(n), th = clock_angle(p) - an; th -= 2 * an * round(th / (2 * an)); float2 q = length(p) * float2(cos(th), abs(sin(th)));
    float ap = cos(an) - r, hw = tan(an) * ap; float2 d = q - float2(ap, hw); return (d.x <= 0 ? d.x : length(float2(d.x, max(d.y, 0.0f)))) - r;
}
inline float sd_star(float2 p, int n, float inner, float r) {
    float an = PI2 * 0.5f / float(n), th = clock_angle(p); th = abs(th - 2 * an * round(th / (2 * an))); float2 q = length(p) * float2(sin(th), cos(th)), a = float2(0, 1 - r * 2), b = (inner - r * 0.4f) * float2(sin(an), cos(an)), d = b - a, w = q - a;
    return length(w - d * saturate(dot(w, d) / dot(d, d))) * (d.x * w.y - d.y * w.x < 0 ? -1.0f : 1.0f) - r;
}
inline float sd_heart(float2 p) { p = float2(abs(p.x) * 0.604f, 0.5f - p.y * 0.553f); if (p.y + p.x > 1) return length(p - float2(0.25f, 0.75f)) - 0.35355339f; float2 a = p - float2(0, 1), b = p - 0.5f * max(p.x + p.y, 0.0f); return sqrt(min(dot(a, a), dot(b, b))) * sign(p.x - p.y); }
constant int FC_SHAPE [[function_constant(1)]];
inline float shape_fn(float2 p, float2 half_, float round_, int sides) {
    switch (FC_SHAPE) {
        case 0: return sd_ellipse(p, max(half_, 0.01f));
        case 1: return sd_box(p, half_, round_ * min(half_.x, half_.y));
        case 2: return sd_poly(p / half_, sides, round_ * 0.9f * cos(PI2 * 0.5f / float(sides)));
        case 3: return sd_star(p / half_, sides, 0.45f, round_ * 0.2f);
        default: return sd_heart(p / half_);
    }
}
kernel void mk_shape(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant ShapeU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 d = float2(g) + 0.5f - u.a.xy, ax = float2(u.b.x, -u.b.y), ay = float2(u.b.y, u.b.x), p = d.x * ax + d.y * ay;
    // the value over its slope is the distance in output pixels, whatever the proportions of the shape
    float v = shape_fn(p, u.a.zw, u.b.z, int(u.b.w)); float2 gr = float2(shape_fn(p + ax, u.a.zw, u.b.z, int(u.b.w)), shape_fn(p + ay, u.a.zw, u.b.z, int(u.b.w))) - v; float sd = v / max(length(gr), 1e-5f);
    float f = max(u.c.x, 1.0f); float m = u.c.x > 1 ? sstep(0.5f, -0.5f, sd / f) : saturate(0.5f - sd); if (u.c.y > 0.5f) m = 1 - m;
    o.write(shown(t.read(g) * m), g);
}
// ---- drop shadow
struct ShadowU { float4 color; /* code, opacity */ float4 a; /* offset px, spread, only */ };
kernel void mk_alpha(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(t.read(g).a), g); }
kernel void mk_shadow(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> b [[texture(5)]], constant ShadowU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 is = 1.0f / tsize(t); float4 s = t.read(g); float a = b.sample(sZero, (float2(g) + 0.5f - u.a.xy) * is, level(0)).r; a = saturate(a / max(1 - u.a.z, 0.02f)) * u.color.w;
    float4 sh = float4(u.color.rgb * a, a); o.write(shown(u.a.w > 0.5f ? sh : s + sh * (1 - s.a)), g);
}
// ---- border: jump flooding gives the distance to the outline of whatever the layer shows
struct JfaU { float4 a; /* step, source (0 alpha, 1 distance), threshold, offset of the result */ float4 b; /* output px per cell xy, output px per input texel xy */ };
inline float jfa_side(texture2d<float> t, constant JfaU& u, float2 x, float2 is) { return u.a.y < 0.5f ? t.sample(sZero, x * is, level(0)).a - 0.5f : u.a.z - t.sample(sLin, x * is, level(0)).r; }
kernel void mk_jfa_seed(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant JfaU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    // a seed is a point of the outline between an inside and an outside sample; positions are output px
    float2 is = 1.0f / tsize(t), sc = u.b.xy / u.b.zw, p = (float2(g) + 0.5f) * sc; float c = 0; float2 best = float2(1e6f); float bd = 1e12f; const int2 n[5] = {int2(0), int2(1, 0), int2(-1, 0), int2(0, 1), int2(0, -1)};
    for (int i = 0; i < 5; i++) {
        float2 x = p + float2(n[i]) * sc; float v = jfa_side(t, u, x, is); if (i == 0) { c = v; continue; }
        if ((c > 0) != (v > 0)) { float2 q = p + float2(n[i]) * sc * (c / (c - v)); float d = dot(q - p, q - p); if (d < bd) { bd = d; best = q; } }
    }
    o.write(float4(bd < 1e11f ? best * u.b.zw : best, 0, 0), g);
}
kernel void mk_jfa(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant JfaU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    int2 m = int2(t.get_width(), t.get_height()) - 1; int st = int(u.a.x); float4 c = t.read(g); float2 p = (float2(g) + 0.5f) * u.b.xy, best = c.xy; float bd = dot(best - p, best - p);
    for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) { if (i == 0 && j == 0) continue; int2 q = int2(g) + int2(i, j) * st; if (any(q < 0) || any(q > m)) continue; float2 s = t.read(uint2(q)).xy; float d = dot(s - p, s - p); if (d < bd) { bd = d; best = s; } }
    o.write(float4(best, 0, 0), g);
}
// signed distance in output px, negative inside
kernel void mk_jfa_sd(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> src [[texture(5)]], constant JfaU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = (float2(g) + 0.5f) * u.b.xy, sc = u.b.xy / u.b.zw; float d = min(length(t.read(g).xy - p), 8000.0f);
    o.write(float4((jfa_side(src, u, (float2(g) + 0.5f) * sc, 1.0f / tsize(src)) > 0 ? -d : d) + u.a.w), g);
}
struct BorderU { float4 color; /* code, opacity */ float4 a; /* inner limit, outer limit, softness, rounded */ };
kernel void mk_border(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> sdt [[texture(5)]], constant BorderU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); float sd = sdt.sample(sLin, (float2(g) + 0.5f) / tsize(t), level(0)).r, f = max(u.a.z, 1.0f);
    if (u.a.w > 0.5f) s *= saturate(0.5f - sd); // rounded outline cuts the corners off
    float m = saturate((sd - u.a.x) / f + 0.5f) * saturate((u.a.y - sd) / f + 0.5f) * u.color.w; float4 b = float4(u.color.rgb * m, m);
    o.write(shown(b + s * (1 - m)), g);
}
