// Small conversions used by the effect framework.
kernel void ut_premul(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> w [[texture(5)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float a = u.x > 0.5f ? saturate(w.read(g).a) : 1.0f; o.write(float4(t.read(g).rgb * a, a), g);
}
// straight colour; w = coverage relative to the source (1 where an effect kept it)
kernel void ut_unpremul(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> w [[texture(5)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float4 c = t.read(g); float a = u.x > 0.5f ? w.read(g).a : 1.0f; o.write(c.a > 1e-4f ? float4(c.rgb / c.a, saturate(c.a / max(a, 1e-4f))) : float4(0), g);
}
kernel void ut_scale(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(t.read(g) * u.x, g); }
kernel void ut_solid(texture2d<float, access::write> o [[texture(0)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(u, g); }
kernel void ut_mix(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(mix(a.read(g), b.read(g), u.x), g); }
// the second picture where the mask is, the first elsewhere (outside of it the same bytes)
kernel void ut_mask(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], texture2d<float> m [[texture(6)]], uint2 g [[thread_position_in_grid]]) { float k = saturate(m.read(g).r); o.write(k <= 0 ? a.read(g) : mix(a.read(g), b.read(g), k), g); }
