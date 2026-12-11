// Generators: code values of the generator's own space (Rec.709 display), premultiplied. Pixel-exact where a test signal demands it.
struct GenU { float4 a; float4 b; float4 c; float4 d; };
kernel void gn_gradient(texture2d<float, access::write> o [[texture(0)]], constant GenU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 sz = float2(o.get_width(), o.get_height()), p = float2(g) + 0.5f - sz * 0.5f; float t = u.c.z > 0.5f ? length(p) / (0.5f * length(sz)) : dot(p, u.c.xy) / (abs(u.c.x) * sz.x + abs(u.c.y) * sz.y) + 0.5f;
    o.write(mix(float4(u.a.rgb * u.a.a, u.a.a), float4(u.b.rgb * u.b.a, u.b.a), saturate(t)), g); // what is transparent has no colour to mix in
}
kernel void gn_ramp(texture2d<float, access::write> o [[texture(0)]], constant GenU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float w = float(o.get_width()), n = u.a.x, v = n < 1.5f ? float(g.x) / (w - 1) : floor(float(g.x) * n / w) / (n - 1); o.write(float4(float3(v), 1), g);
}
kernel void gn_checker(texture2d<float, access::write> o [[texture(0)]], constant GenU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    // squares are laid out from the middle; edges between pixels are weighted by area
    float2 sz = float2(o.get_width(), o.get_height()), p = float2(g) - sz * 0.5f; float s = u.c.x; float2 x0 = p / s, x1 = (p + 1) / s, f0 = floor(x0), k = clamp((f0 + 1 - x0) / (x1 - x0), 0.0f, 1.0f); float2 odd = fmod(abs(f0), 2.0f); float2 m = select(1 - k, k, odd < 0.5f); // share of the pixel on an even square
    float e = m.x * m.y + (1 - m.x) * (1 - m.y); float4 c = mix(float4(u.b.rgb * u.b.a, u.b.a), float4(u.a.rgb * u.a.a, u.a.a), e); o.write(c, g);
}
kernel void gn_grid(texture2d<float, access::write> o [[texture(0)]], constant GenU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 sz = float2(o.get_width(), o.get_height()), p = abs(float2(g) + 0.5f - sz * 0.5f); float s = u.c.x, w = u.c.y * 0.5f; float2 d = abs(p - s * round(p / s)); float2 c = saturate(w - d + 0.5f) - saturate(-w - d + 0.5f); c = min(c, min(2 * w, 1.0f)); float m = 1 - (1 - c.x) * (1 - c.y); o.write(float4(u.a.rgb, 1) * (u.a.a * m), g);
}
kernel void gn_noise(texture2d<float, access::write> o [[texture(0)]], constant GenU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = (float2(g) + 0.5f - float2(o.get_width(), o.get_height()) * 0.5f) / u.a.x; float n = fbm3(float3(p, u.a.y), 1u, 5); float v = saturate(0.5f + n * u.a.z); o.write(float4(float3(v), 1), g);
}
// cos(k r²): local frequency grows linearly; at reduced preview sizes it fades exactly as area averaging would
inline float sinc1(float x) { return abs(x) < 1e-4f ? 1.0f : sin(x) / x; }
kernel void gn_zone(texture2d<float, access::write> o [[texture(0)]], constant GenU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = (float2(g) + 0.5f - float2(o.get_width(), o.get_height()) * 0.5f) * u.a.y; float k = u.a.x, r2 = dot(p, p), n = u.a.y; float2 w = k * abs(p); // half the angular frequency per timeline px
    float att = n > 1.001f ? sinc1(w.x * n) / max(sinc1(w.x), 0.1f) * sinc1(w.y * n) / max(sinc1(w.y), 0.1f) : 1.0f; if (n > 1.001f) att *= saturate((1.5708f * 1.15f - max(w.x, w.y) * n) * 4); o.write(float4(float3(0.5f + 0.5f * att * cos(k * r2)), 1), g);
}
// rectangles with hard pixel edges, back to front: (x0, y0, x1, y1) px, code value left and right
struct BoxU { float4 r; float4 a; float4 b; };
kernel void gn_boxes(texture2d<float, access::write> o [[texture(0)]], constant GenU& u [[buffer(0)]], constant BoxU* boxes [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = float2(g); float4 c = u.a; int n = int(u.b.x); for (int i = 0; i < n; i++) { constant BoxU& b = boxes[i]; if (all(p >= b.r.xy) && all(p < b.r.zw)) { float len = b.r.z - b.r.x, t = len > 1 ? (p.x - b.r.x) / (len - 1) : 0.0f; if (b.a.w > 1.5f) t = floor((p.x - b.r.x) * b.a.w / len + 1e-3f) / (b.a.w - 1); c = float4(mix(b.a.rgb, b.b.rgb, t), 1); } } o.write(c, g);
}
// the bands of a sound: bars that stand on a line, bars on both sides of it, a wave, bars around a ring
inline float spectrum_level(constant float4* v, int n, int i) { i = clamp(i, 0, n - 1); return v[i >> 2][i & 3]; }
inline float spectrum_bar(float2 p, float2 half_size, float r) { float2 q = abs(p) - half_size + r; return saturate(0.5f - (min(max(q.x, q.y), 0.0f) + length(max(q, 0.0f)) - r)); }
kernel void gn_spectrum(texture2d<float, access::write> o [[texture(0)]], constant GenU& u [[buffer(0)]], constant float4* v [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = float2(g) + 0.5f - u.c.xy; float W = u.c.z, H = u.c.w, along, k = 0; int n = int(u.d.x), style = int(u.d.y);
    if (style == 2) {
        float x = (p.x / W + 0.5f) * n - 0.5f; along = p.x / W + 0.5f;
        auto high = [&](float x) { int i = int(floor(x)); float t = x - i; t = t * t * (3 - 2 * t); float e = saturate((x + 0.5f) / n); return (mix(spectrum_level(v, n, i), spectrum_level(v, n, i + 1), t) * H * 0.5f + 1) * sqrt(saturate(8 * e * (1 - e))); };
        float y = high(x), d = (high(x + 0.5f * n / W) - high(x - 0.5f * n / W)); if (along >= 0 && along <= 1) k = saturate(0.5f + (y - abs(p.y)) / sqrt(1 + d * d));
    } else if (style == 3) {
        // the lowest at the top, the same on both sides
        float R = W * 0.5f, r = length(p), a = abs(atan2(p.x, -p.y)) / (PI2 * 0.5f); along = a; float step = (PI2 * 0.5f) / n, hw = max(0.5f * u.d.z * step * R, 0.5f); int i = clamp(int(a * n), 0, n - 1);
        for (int j = i - 1; j <= i + 1; j++) { int b = j < 0 ? -1 - j : j >= n ? 2 * n - 1 - j : j; float high = max(spectrum_level(v, n, b) * H, 2 * hw); float2 q = float2((a * (PI2 * 0.5f) - (j + 0.5f) * step) * r, r - R - high * 0.5f); k = max(k, spectrum_bar(q, float2(hw, high * 0.5f), u.d.w > 0.5f ? hw : 0.0f)); }
    } else {
        float step = W / n, x = p.x + W * 0.5f, hw = max(0.5f * u.d.z * step, 0.5f); along = x / W; int i = int(floor(x / step));
        for (int j = max(i - 1, 0); j <= min(i + 1, n - 1); j++) { float high = max(spectrum_level(v, n, j) * H, 2 * hw); float2 q = float2(x - (j + 0.5f) * step, style == 0 ? p.y + high * 0.5f : p.y); k = max(k, spectrum_bar(q, float2(hw, high * 0.5f), u.d.w > 0.5f ? hw : 0.0f)); }
    }
    float4 c = mix(u.a, u.b, saturate(along)); k *= c.a; o.write(float4(c.rgb * k, k), g);
}
// film leader: cross, circles, a clock hand sweeping once per second
kernel void gn_leader(texture2d<float, access::write> o [[texture(0)]], constant GenU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 sz = float2(o.get_width(), o.get_height()), p = float2(g) + 0.5f - sz * 0.5f; float H = sz.y, r = length(p), lw = H * 0.0022f, px = 1; float th = clock_angle(p) / PI2; if (th < 0) th += 1;
    float v = 0.62f; float d = (th - u.a.x) * PI2 * r; float swept = th < u.a.x ? 1.0f : saturate(0.5f - d / px); v = mix(v, 0.50f, swept); v *= 1 - 0.18f * sstep(0.4f, 1.1f, r / (0.5f * length(sz)));
    float line = saturate(lw - abs(p.x) + 0.5f) + saturate(lw - abs(p.y) + 0.5f); float hand = saturate(lw * 1.2f - abs(p.x * cos(u.a.x * PI2) + p.y * sin(u.a.x * PI2)) + 0.5f) * (p.x * sin(u.a.x * PI2) - p.y * cos(u.a.x * PI2) > 0 ? 1.0f : 0.0f);
    float ring = saturate(lw * 1.4f - abs(r - H * 0.40f) + 0.5f) + saturate(lw * 1.4f - abs(r - H * 0.335f) + 0.5f); v = mix(v, 0.10f, saturate(line * 0.85f + hand)); v = mix(v, 0.93f, saturate(ring)); o.write(float4(float3(v), 1), g);
}
// coverage mask in one colour over a picture, at an integer position
kernel void gn_text(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> m [[texture(5)]], constant GenU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float4 c = t.read(g); int2 q = int2(g) - int2(u.b.xy), ms = int2(m.get_width(), m.get_height());
    if (u.c.w > 0) { float2 d = abs(float2(g) + 0.5f - u.c.xy) - u.d.xy + u.c.z; float sd = min(max(d.x, d.y), 0.0f) + length(max(d, 0.0f)) - u.c.z; float k = saturate(0.5f - sd) * u.c.w; c = c * (1 - k) + float4(0, 0, 0, k); }
    if (all(q >= 0) && all(q < ms)) { float k = m.read(uint2(q)).a * u.a.a; c = c * (1 - k) + float4(u.a.rgb * k, k); } o.write(c, g);
}
