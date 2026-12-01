// Neighbourhood operations shared by grade nodes and effects. With FC_ALPHA pictures are premultiplied; otherwise w is a key and is ignored.
constant int FC_LUMA [[function_constant(0)]];
constant int FC_ALPHA [[function_constant(1)]];
inline float3 straight(float4 c) { return FC_ALPHA ? (c.a > 1e-4f ? c.rgb / c.a : float3(0)) : c.rgb; }
kernel void sp_luma(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(dot(t.read(g).rgb, LUMA)), g); }
// what the sharpening mask is computed from: (Y a, a) or premultiplied colour
kernel void sp_detail(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) {
    float4 c = t.read(g); if (!FC_ALPHA) c.a = 1; o.write(FC_LUMA ? float4(dot(c.rgb, LUMA), c.a, 0, 0) : c, g);
}
// red of the first picture, green of the second, blue of the third, each on the coverage of the second
kernel void sp_channels(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], texture2d<float> d [[texture(6)]], uint2 g [[thread_position_in_grid]]) {
    float4 r = a.read(g), m = b.read(g), l = d.read(g);
    if (FC_ALPHA) { r.r = r.a > 1e-4f ? r.r * (m.a / r.a) : 0.0f; l.b = l.a > 1e-4f ? l.b * (m.a / l.a) : 0.0f; }
    o.write(float4(r.r, m.g, l.b, m.a), g);
}
kernel void sp_sharpen(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> st [[texture(5)]], texture2d<float> lt [[texture(6)]], constant float4* U [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 u = U[0]; uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); const uint2 nb[4] = {uint2(g.x ? g.x - 1 : 0, g.y), uint2(min(g.x + 1, m.x), g.y), uint2(g.x, g.y ? g.y - 1 : 0), uint2(g.x, min(g.y + 1, m.y))};
    float4 c = t.read(g); float a = FC_ALPHA ? c.a : 1.0f; if (a <= 1e-4f) { o.write(shown(c), g); return; }
    float3 v = straight(c), lo = float3(1e9f), hi = float3(-1e9f), x, y;
    if (FC_LUMA) { x = float3(dot(v, LUMA)); float2 l = lt.read(g).rg; y = float3(l.x / max(l.y, 1e-4f)); } else { x = v; float4 l = lt.read(g); y = l.rgb / max(l.a, 1e-4f); }
    for (int i = 0; i < 4; i++) { float3 n; float na; if (FC_LUMA) { float2 s = st.read(nb[i]).rg; na = s.y; n = float3(s.x / max(s.y, 1e-4f)); } else { float4 s = st.read(nb[i]); na = s.a; n = s.rgb / max(s.a, 1e-4f); } if (na > 0.5f) { lo = min(lo, n); hi = max(hi, n); } }
    lo = min(lo, x); hi = max(hi, x);
    float3 d = x - y; if (u.y > 0.0f) d *= sstep(0.0f, u.y, abs(d)); // coring keeps flat noise alone
    if (u.w > 0) { // edges only: the contrast of an edge as steep as the softened picture is here
        float3 l[4]; for (int i = 0; i < 4; i++) { float4 s = lt.read(nb[i]); l[i] = FC_LUMA ? float3(s.r / max(s.g, 1e-4f)) : s.rgb / max(s.a, 1e-4f); }
        float3 gx = (l[1] - l[0]) * 0.5f, gy = (l[3] - l[2]) * 0.5f, c2 = gx * gx + gy * gy; d *= sstep(u.w * 0.5f, u.w, sqrt(max3(c2.r, c2.g, c2.b)) * U[1].w);
    }
    d *= u.x * sstep(-0.02f, 0.12f, tone(e, dot(x, float3(1.0f / 3))));
    // halo limit: overshoot beyond the local range is compressed
    float3 n = x + d, r = (hi - lo) * u.z + 0.004f;
    n = select(n, hi + r * (1 - exp(-(n - hi) / r)), n > hi); n = select(n, lo - r * (1 - exp(-(lo - n) / r)), n < lo);
    o.write(shown(float4(c.rgb + (n - x) * a * U[1].rgb, c.a)), g);
}
kernel void sp_moments(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { float y = t.read(g).r; o.write(float4(y, y * y, 0, 0), g); }
kernel void sp_guided_ab(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 m = t.read(g).rg; float v = max(m.y - m.x * m.x, 0.0f), a = v / (v + u.x); o.write(float4(a, m.x * (1 - a), 0, 0), g);
}
kernel void sp_guided(texture2d<float, access::write> o [[texture(0)]], texture2d<float> y [[texture(4)]], texture2d<float> ab [[texture(5)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 c = bspline(ab, (float2(g) + 0.5f) * u.x, 1.0f / tsize(ab)).rg; o.write(float4(c.x * y.read(g).r + c.y), g);
}
kernel void sp_local(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> yt [[texture(5)]], texture2d<float> at [[texture(6)]], texture2d<float> bt [[texture(7)]], constant float4& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 c = t.read(g); float y = yt.read(g).r, d = y - 0.5f * (at.read(g).r + bt.read(g).r);
    float b = tone(e, y), w = sstep(0.0f, 0.18f, b) * (1 - sstep(0.72f, 1.0f, b));
    float k = u.x > 0 ? u.x / (1 + abs(d) * 6.0f) : u.x; // strong edges gain less
    o.write(float4(c.rgb + d * k * w, c.a), g);
}
kernel void sp_lin_half(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    uint2 m = uint2(t.get_width() - 1, t.get_height() - 1), p = g * 2; float4 s = float4(0);
    for (uint i = 0; i < 4; i++) { float4 c = t.read(min(p + uint2(i & 1, i >> 1), m)); if (!FC_ALPHA) c.a = 1; s += to_linear(e, c); }
    o.write(s * 0.25f, g);
}
kernel void sp_mist(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> b [[texture(5)]], constant float4* u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); float key = s.a; if (!FC_ALPHA) s.a = 1;
    float4 c = to_linear(e, s), h = bspline(b, (float2(g) + 0.5f) * u[0].y, 1.0f / tsize(b));
    if (h.a > 1e-4f) h *= c.a / h.a;
    float4 r = from_linear(e, float4(mix(c.rgb, h.rgb, saturate(u[0].x * u[1].rgb)), c.a)); if (!FC_ALPHA) r.a = key;
    o.write(r, g);
}
kernel void sp_matte_pick(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { float4 c = t.read(g); o.write(float4(u.x > 0.5f ? c.w : c.x), g); }
inline void s2(thread float& a, thread float& b) { float t = min(a, b); b = max(a, b); a = t; }
inline float median9(thread float* v) {
    s2(v[1], v[2]); s2(v[4], v[5]); s2(v[7], v[8]); s2(v[0], v[1]); s2(v[3], v[4]); s2(v[6], v[7]); s2(v[1], v[2]); s2(v[4], v[5]); s2(v[7], v[8]);
    s2(v[0], v[3]); s2(v[5], v[8]); s2(v[4], v[7]); s2(v[3], v[6]); s2(v[1], v[4]); s2(v[2], v[5]); s2(v[4], v[7]); s2(v[4], v[2]); s2(v[6], v[4]); s2(v[4], v[2]); return v[4];
}
kernel void sp_matte_median(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 is = 1.0f / tsize(t), p = float2(g) + 0.5f; float v[9], c = t.read(g).r;
    for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) v[(j + 1) * 3 + i + 1] = t.sample(sLin, (p + float2(i, j) * u.y) * is, level(0)).r;
    o.write(float4(mix(c, median9(v), u.x)), g);
}
kernel void sp_matte_sharpen(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(saturate((t.read(g).r - 0.5f) * u.x + 0.5f)), g); }
kernel void sp_matte_levels(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(saturate((t.read(g).r - u.x) / (u.y - u.x))), g); }
kernel void sp_matte_inout(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(saturate(t.read(g).r * (1 + abs(u.x)) - max(-u.x, 0.0f))), g); }
