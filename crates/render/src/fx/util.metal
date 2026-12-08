// Small conversions used by the effect framework.
kernel void ut_alpha(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(t.read(g).a), g); }
kernel void ut_premul(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> w [[texture(5)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float a = u.x > 0.5f ? saturate(w.read(g).a) : 1.0f; o.write(float4(t.read(g).rgb * a, a), g);
}
// straight colour; w = coverage relative to the source (1 where an effect kept it)
kernel void ut_unpremul(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> w [[texture(5)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float4 c = t.read(g); float a = u.x > 0.5f ? w.read(g).a : 1.0f; o.write(c.a > 1e-4f ? float4(c.rgb / c.a, saturate(c.a / max(a, 1e-4f))) : float4(0), g);
}
// one channel of a picture as a key: 0 luma, 1 alpha, 2 to 4 red, green, blue (nothing outside of it)
constant int UT_CHANNEL [[function_constant(0)]];
kernel void ut_channel(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) {
    float4 c = t.read(min(g, uint2(t.get_width() - 1, t.get_height() - 1))); float v = UT_CHANNEL == 0 ? dot(c.rgb, float3(0.2126f, 0.7152f, 0.0722f)) : UT_CHANNEL == 1 ? c.a : c[UT_CHANNEL - 2];
    o.write(float4(saturate(v)), g);
}
// a picture of everything around with what lies beyond its borders: at the sides the other side, above and below what lies on the other side of the pole
kernel void ut_around(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    int w = t.get_width(), h = t.get_height(), x = int(g.x) - int(u.x), y = int(g.y) - int(u.y);
    if (y < 0) { y = -1 - y; x += w / 2; } else if (y >= h) { y = 2 * h - 1 - y; x += w / 2; }
    o.write(t.read(uint2(((x % w) + w) % w, clamp(y, 0, h - 1))), g);
}
// and the picture out of it again
kernel void ut_within(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(t.read(g + uint2(u.xy)), g); }
kernel void ut_scale(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(t.read(g) * u.x, g); }
kernel void ut_solid(texture2d<float, access::write> o [[texture(0)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(u, g); }
kernel void ut_mix(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(mix(a.read(g), b.read(g), u.x), g); }
// the second picture where the mask is, the first elsewhere (outside of it the same bytes)
struct MaskU { float4 a; };
// what is outside of the outlines: as it was, or (x: share of it) not there; y: how much the outlines count
kernel void ut_mask(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], texture2d<float> m [[texture(6)]], constant MaskU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { float k = saturate(m.read(g).r * u.a.y); o.write(k <= 0 ? a.read(g) : mix(a.read(g), b.read(g), k), g); }
kernel void ut_cut(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> m [[texture(5)]], constant MaskU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { float k = saturate(m.read(g).r * u.a.y); o.write(a.read(g) * mix(1.0f, k, u.a.x), g); }
