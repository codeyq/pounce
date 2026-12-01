// Wipes: a field says when a pixel changes sides. Edges are covered exactly (a ramp of one pixel along the field's own slope, many samples where the
// field jumps), softness is a share of the way, borders are measured in pixels at right angles to the edge.
// 0 straight, 1 iris, 2 clock, 3 barn door, 4 blinds, 5 bands, 6 checkers, 7 X, 8 spiral, 9 gradient, 10 a picture
constant int FC_MODE [[function_constant(0)]];
constant int FC_SHAPE [[function_constant(1)]];
struct WipeU { float4 p; /* edge, softness, width px, height px */ float4 a; float4 b; float4 c; /* border px, seed, reverse, 1 / px */ float4 color; /* code values */ };

inline float poly_gauge(float2 p, float n, float inner) { // radius over outline radius of a regular polygon (inner 1) or star, first corner up
    float an = PI2 * 0.5f / n, th = clock_angle(p), r = length(p); if (inner >= 0.999f) { th -= an; th -= 2 * an * round(th / (2 * an)); return r * cos(th) / cos(an); }
    th = abs(th - 2 * an * round(th / (2 * an))); float2 a = float2(0, 1), b = inner * float2(sin(an), cos(an)), d = b - a, dir = float2(sin(th), cos(th)); float k = (a.x * d.y - a.y * d.x) / (dir.x * d.y - dir.y * d.x); return r / max(k, 1e-5f);
}
inline float heart_gauge(float2 p) { // implicit heart (x² + y² - 1)³ = x² y³, solved along the ray
    float r = length(p); if (r < 1e-6f) return 0; float2 d = float2(p.x, -p.y) / r; float lo = 0.2f, hi = 1.6f; for (int i = 0; i < 14; i++) { float m = (lo + hi) * 0.5f; float2 q = d * m; float f = q.x * q.x + q.y * q.y - 1; if (f * f * f - q.x * q.x * q.y * q.y * q.y < 0) lo = m; else hi = m; } return r / ((lo + hi) * 0.5f);
}
// outline of a star-shaped polygon given by its corners: how far out the ray through p meets it
inline float ray_gauge(float2 p, thread const float2* v, int n) {
    float r = length(p); if (r < 1e-6f) return 0; float2 d = p / r; float k = 1e-4f;
    for (int i = 0; i < n; i++) { float2 a = v[i], e = v[(i + 1) % n] - a; float den = d.x * e.y - d.y * e.x; if (abs(den) < 1e-7f) continue; float t = (a.x * e.y - a.y * e.x) / den, s = (a.x * d.y - a.y * d.x) / den; if (t > 0 && s >= -1e-4f && s <= 1.0001f) k = max(k, t); }
    return r / k;
}
// shapes are one unit high or wide around their middle; aspect is the frame's
inline float iris_gauge(float2 d, float aspect) {
    switch (FC_SHAPE) {
        case 0: return length(d);
        case 1: return max(abs(d.x) / aspect, abs(d.y));
        case 2: return abs(d.x) + abs(d.y);
        case 3: return poly_gauge(d, 3, 1.0f);
        case 4: return poly_gauge(d, 5, 0.42f);
        case 5: return heart_gauge(d);
        case 6: return length(d / float2(aspect, 1));
        case 7: return max(abs(d.x), abs(d.y));
        case 8: return poly_gauge(d, 5, 1.0f);
        case 9: return poly_gauge(d, 6, 1.0f);
        case 10: { const float2 v[12] = {float2(-0.32f, -1), float2(0.32f, -1), float2(0.32f, -0.32f), float2(1, -0.32f), float2(1, 0.32f), float2(0.32f, 0.32f), float2(0.32f, 1), float2(-0.32f, 1), float2(-0.32f, 0.32f), float2(-1, 0.32f), float2(-1, -0.32f), float2(-0.32f, -0.32f)}; return ray_gauge(d, v, 12); }
        case 11: { const float2 v[7] = {float2(0, -1.1f), float2(0.95f, 0.05f), float2(0.4f, 0.05f), float2(0.4f, 0.9f), float2(-0.4f, 0.9f), float2(-0.4f, 0.05f), float2(-0.95f, 0.05f)}; return ray_gauge(d, v, 7); }
        default: { float y = abs(d.y), k = 0.55f; float b = (1 - k * k) / (2 * k), R = 1 / (2 * k) + k * 0.5f; // two arcs that meet in corners at left and right: |p + (0, b)| = R
            float s = length(d); if (s < 1e-6f) return 0; float2 n = float2(abs(d.x), y) / s; float q = n.y * b; return s / (sqrt(max(q * q + R * R - b * b, 1e-6f)) - q); }
    }
}
inline float spread(float x) { return 0.5f + 0.5f * tanh(1.2f * x); } // a normal variable made even
inline float gradient_at(float2 q, constant WipeU& u) { // q px
    float2 sz = u.p.zw, x = q * u.c.w / u.b.x, n = (q - sz * 0.5f) * u.c.w; uint S = uint(u.c.y);
    switch (FC_SHAPE) {
        case 0: return spread(fbm3(float3(x / 420.0f, 0.5f), S, 6) / 0.17f);
        case 1: { // drops that spread and run together
            float2 c = x / 260.0f; c += 0.35f * float2(gnoise3(float3(c * 2.3f, 1), S + 3u), gnoise3(float3(c * 2.3f, 7), S + 5u)); float2 b = floor(c); float m = 9; for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) { int2 k = int2(b) + int2(i, j); m = min(m, length(float2(k) + hash22(k, S + 11u) - c) + 0.35f * hash12(k, S + 17u)); }
            return spread((m + 0.22f * fbm3(float3(x / 60.0f, 3), S + 23u, 4) - 0.60f) / 0.22f); }
        case 2: return saturate((dot(n, normalize(sz)) / (length(sz) * u.c.w) + 0.5f) * 0.86f + 0.07f + 0.16f * fbm3(float3(x / 160.0f, 2), S, 5));
        case 3: return saturate(length(n) / (0.5f * length(sz) * u.c.w) * 0.9f + 0.2f * fbm3(float3(x / 200.0f, 4), S, 4));
        case 4: { float t = fract(x.x / 240.0f); return abs(t * 2 - 1); }
        default: { float2 c = floor(x / 5.0f); return (hash12(int2(c), S + 31u) * 0.98f + 0.01f); }
    }
}
// value, change per pixel, distance in pixels to where the value jumps
inline float3 wipe_field(float2 q, constant WipeU& u, texture2d<float> F) {
    float2 sz = u.p.zw; const float far = 1e6f;
    switch (FC_MODE) {
        case 0: return float3(dot(q - sz * 0.5f, u.a.xy) / u.a.z + 0.5f, 1 / u.a.z, far);
        case 1: {
            float2 d = q - u.a.xy; d = float2(d.x * u.b.x + d.y * u.b.y, -d.x * u.b.y + d.y * u.b.x) / sz.y; float as = sz.x / sz.y, h = 1 / sz.y, f = iris_gauge(d, as), fx = iris_gauge(d + float2(h, 0), as), fy = iris_gauge(d + float2(0, h), as);
            return float3(f, max(length(float2(fx - f, fy - f)), 1e-7f), far) / float3(u.a.z, u.a.z, 1); }
        case 2: {
            float2 d = q - u.a.xy; if (u.a.w > 0.5f) d.x = -d.x; float r = max(length(d), 0.25f), n = u.a.z, t = (clock_angle(d) / PI2 - u.b.x) * n; t -= floor(t);
            return float3(t, n / (PI2 * r), min(t, 1 - t) / n * PI2 * r); }
        case 3: return float3(abs(dot(q - sz * 0.5f, u.a.xy)) / u.a.z, 1 / u.a.z, far);
        case 4: { float n = u.b.x, x = (dot(q - sz * 0.5f, u.a.xy) / u.a.z + 0.5f) * n, f = x - floor(x), g = n / u.a.z; return float3(f, g, min(f, 1 - f) / g); }
        case 5: { float n = u.b.x, y = (dot(q - sz * 0.5f, float2(-u.a.y, u.a.x)) / u.a.w + 0.5f) * n, k = floor(y), f = dot(q - sz * 0.5f, u.a.xy) / u.a.z + 0.5f; bool odd = (int(k) & 1) != 0; return float3(odd ? 1 - f : f, 1 / u.a.z, min(y - k, k + 1 - y) * u.a.w / n); }
        case 6: {
            float s = u.a.z / u.b.x; float2 c = float2(dot(q - sz * 0.5f, u.a.xy), dot(q - sz * 0.5f, float2(-u.a.y, u.a.x))) / s + 512.0f, k = floor(c), t = c - k; bool odd = ((int(k.x) + int(k.y)) & 1) != 0;
            return float3(odd ? 0.5f + 0.5f * t.x : 0.5f * t.x, 0.5f / s, min(min(t.x, 1 - t.x), min(t.y, 1 - t.y)) * s); }
        case 7: { float2 c = q - sz * 0.5f, d = abs(float2(c.x * u.a.x + c.y * u.a.y, -c.x * u.a.y + c.y * u.a.x)) / (sz * 0.5f); return float3(abs(d.x - d.y) * u.a.z, length(2.0f / sz) * u.a.z, far); }
        case 8: { // an arm of a spiral that gets wider, from the middle outwards a little earlier
            float2 d = q - u.a.xy; if (u.a.w > 0.5f) d.x = -d.x; float r = max(length(d), 0.25f), R = u.a.z, th = clock_angle(d) / PI2 - u.b.y, T = u.b.x, x = r / R * T - th, f = x - floor(x);
            return float3(mix(f, r / R, 0.3f), length(float2(0.7f * T / R + 0.3f / R, 0.7f / (PI2 * r))), min(f, 1 - f) / length(float2(T / R, 1 / (PI2 * r)))); }
        case 10: { // the brightness of a picture between two levels, as it is in the file; smoothed over a texel, so that the steps of eight bits make no stairs
            float2 is = 1.0f / tsize(F); float4 c = bspline(F, q, is), x = bspline(F, q + float2(1, 0), is), y = bspline(F, q + float2(0, 1), is); auto lum = [&](float4 v) { return v.a > 1e-3f ? dot(v.rgb / v.a, float3(0.2126f, 0.7152f, 0.0722f)) : 1.0f; };
            float3 l = saturate((float3(lum(c), lum(x), lum(y)) - u.b.x) * u.b.y); return float3(u.b.z > 0.5f ? 1 - l.x : l.x, max(length(l.yz - l.x), 1.0f / 1024), far); }
        default: {
            float f; float2 d;
            if (FC_SHAPE < 4) { float2 is = 1.0f / tsize(F), x = q * u.b.z; f = bspline(F, x, is).x; d = float2(bspline(F, x + float2(1, 0), is).x - f, bspline(F, x + float2(0, 1), is).x - f) * u.b.z; } // soft patterns come from a picture of half the size
            else { f = gradient_at(q, u); d = float2(gradient_at(q + float2(1, 0), u) - f, gradient_at(q + float2(0, 1), u) - f); }
            float2 cell = fract(q * u.c.w / u.b.x / 5.0f); cell = min(cell, 1 - cell); return float3(u.b.y > 0.5f ? 1 - f : f, max(length(d), 1e-6f), FC_SHAPE == 5 ? min(cell.x, cell.y) * 5.0f * u.b.x / u.c.w : far); }
    }
}
kernel void tr_pattern(texture2d<float, access::write> o [[texture(0)]], constant WipeU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(gradient_at((float2(g) + 0.5f) / u.b.z, u)), g); }
inline float2 wipe_cover(float3 f, constant WipeU& u, float ramp) { // share of B, of the border
    float v = u.c.z > 0.5f ? 1 - f.x : f.x, d = v - u.p.x, g = f.y, s = u.p.y; float m = s > g ? sstep(0.5f, -0.5f, d / s) : saturate(0.5f - d / max(g * ramp, FC_MODE == 3 ? u.a.w : 0.0f)); float w = u.c.x; if (w <= 0) return float2(m, 0);
    return float2(m, saturate((w * 0.5f - abs(d) / g) / max(s / g, ramp) + 0.5f) * saturate(w));
}
kernel void tr_wipe(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], texture2d<float> F [[texture(6)]], constant WipeU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 pos = float2(g) + 0.5f; float4 a = A.read(g), b = B.read(g); float3 f = wipe_field(pos, u, F); float2 m;
    if (f.z < 1.5f) { m = float2(0); for (int k = 0; k < 16; k++) m += wipe_cover(wipe_field(pos + (float2(k & 3, k >> 2) + float2(0.5f + 0.22f * float((k >> 2) - 1), 0.5f - 0.22f * float((k & 3) - 1))) * 0.25f - 0.5f, u, F), u, 0.35f) / 16; }
    else m = wipe_cover(f, u, 1.0f);
    float4 r = mix(a, b, m.x);
    // doors that move while the shutter is open: what is behind them is seen for a part of the time, and light adds up
    if (FC_MODE == 3 && u.a.w > 0 && m.x > 0 && m.x < 1) r = from_linear(e, mix(to_linear(e, a), to_linear(e, b), m.x));
    if (m.y > 0) r = mix(r, float4(u.color.rgb, 1), m.y * u.color.a * max(a.a, b.a));
    o.write(shown(r), g);
}
