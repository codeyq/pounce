// Detail that a soft lens, a small original or a moving camera took, as far as it is still there.
constant int FC_MODE [[function_constant(0)]];
constant int FC_NET [[function_constant(1)]];      // b3 is what a network makes of it
constant bool NET = is_function_constant_defined(FC_NET) && FC_NET == 1;
// ---- softness: what a Gaussian took is put back by the first terms of the series of its inverse, 4 - 6 G + 4 G^2 - G^3 (G^n: n times as blurred)
struct RecU { float4 a; /* amount, noise, overshoot, texture only */ float4 b; /* reach of the neighbourhood px */ };
kernel void rc_luma(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) { const float4 c = to_linear(e, t.read(g)); o.write(float4(sqrt(max(dot(c.rgb, e.luma.rgb), 0.0f))), g); }
kernel void rc_soft(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> l [[texture(5)]], texture2d<float> b1 [[texture(6)]], texture2d<float> b2 [[texture(7)]], texture2d<float> b3 [[texture(8)]], constant RecU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float y = l.read(g).r, g1 = b1.read(g).r, g2 = b2.read(g).r, g3 = b3.read(g).r; float d = NET ? g3 - y : 3 * y - 6 * g1 + 4 * g2 - g3;
    // where the picture is even what stands out is noise
    const float lo0 = abs(y - g1) + abs(g1 - g2); d *= mix(1.0f, sstep(0.25f, 1.0f, lo0 / max(u.a.y, 1e-5f)), u.a.y > 0 ? 1.0f : 0.0f);
    float v = y + d * u.a.x;
    // rings: no further beyond what is around than is allowed
    const int2 m = int2(l.get_width(), l.get_height()) - 1; float lo = y, hi = y; const int r = int(u.b.x);
    for (int k = 0; k < 8; k++) { const float th = float(k) * 0.78539816f; const float2 q = float2(cos(th), sin(th)) * float(r); const float x = l.read(uint2(clamp(int2(g) + int2(round(q)), int2(0), m))).r; lo = min(lo, x); hi = max(hi, x); }
    if (FC_MODE == 2) { // texture: edges stay, and what is beside them
        float l2 = lo, h2 = hi; for (int k = 0; k < 8; k++) { const float th = float(k) * 0.78539816f; const float x = l.read(uint2(clamp(int2(g) + int2(round(float2(cos(th), sin(th)) * float(3 * r))), int2(0), m))).r; l2 = min(l2, x); h2 = max(h2, x); }
        v = y + (v - y) * (1 - sstep(0.1f, 0.25f, h2 - l2));
    }
    const float over = (hi - lo) * u.a.z; v = clamp(v, max(lo - over, 0.0f), hi + over);
    const float4 s = t.read(g); float4 c = to_linear(e, s); const float y2 = y * y, v2 = v * v; c.rgb = y2 > 1e-7f ? c.rgb * (v2 / y2) : c.rgb + (v2 - y2); o.write(from_linear(e, c), g);
}
// ---- motion: light along the way of the shutter is brought back to where it came from (Richardson-Lucy; the way there is the way back)
struct DebU { float4 a; /* share of a frame that the shutter is open, noise, amount, - */ };
static inline float3 along(texture2d<float> t, float2 p, float2 v, float2 is) { const float len = length(v); const int n = clamp(int(ceil(len)), 1, 48) | 1; float3 s = float3(0); for (int i = 0; i < n; i++) s += t.sample(sLin, (p + v * ((float(i) + 0.5f) / float(n) - 0.5f)) * is, level(0)).rgb; return s / float(n); }
kernel void rc_begin(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(max(to_linear(e, t.read(g)).rgb, 0.0f) + 4e-3f, 1), g); }
kernel void rc_ratio(texture2d<float, access::write> o [[texture(0)]], texture2d<float> x [[texture(4)]], texture2d<float> b [[texture(5)]], texture2d<float> V [[texture(6)]], constant DebU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 is = 1.0f / tsize(x), p = float2(g) + 0.5f, v = V.sample(sLin, p * is, level(0)).rg * u.a.x; const float3 w = b.read(g).rgb, a = along(x, p, v, is), r = w / max(a, 1e-4f); const float3 d = abs(w - a) / max(sqrt(w) * u.a.y, 1e-5f);
    o.write(float4(mix(float3(1), clamp(r, 0.25f, 4.0f), u.a.y > 0 ? saturate(d * d) : float3(1)), 1), g);
}
kernel void rc_back(texture2d<float, access::write> o [[texture(0)]], texture2d<float> x [[texture(4)]], texture2d<float> r [[texture(5)]], texture2d<float> V [[texture(6)]], constant DebU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 is = 1.0f / tsize(x), p = float2(g) + 0.5f, v = V.sample(sLin, p * is, level(0)).rg * u.a.x; const float3 c = x.read(g).rgb; if (length(v) < 1) { o.write(float4(c, 1), g); return; } o.write(float4(c * along(r, p, v, is), 1), g);
}
kernel void rc_end(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> x [[texture(5)]], texture2d<float> V [[texture(6)]], constant DebU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); const float2 p = float2(g) + 0.5f; const float k = u.a.z * sstep(0.8f, 2.0f, length(V.sample(sLin, p / tsize(t), level(0)).rg) * u.a.x); if (k <= 0) { o.write(s, g); return; }
    float4 c = to_linear(e, s); c.rgb = mix(c.rgb, max(x.read(g).rgb - 4e-3f, 0.0f) * c.a, k); o.write(from_linear(e, c), g);
}
