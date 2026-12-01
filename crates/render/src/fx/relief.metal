// What a matte makes of its picture: shadows inside, bevels, and the matte itself.
constant bool FC_EMBOSS [[function_constant(0)]];
struct ReliefU { float4 a; float4 b; float4 c; };
// a softened matte, also beyond the frame: there it falls off as it rises inside
inline float soft_at(texture2d<float> b, float2 p, float2 sz) { const float v = b.sample(sMir, p / sz, level(0)).r; return any(p < 0) || any(p > sz) ? min(v, 1 - v) : v; }
kernel void rl_inner(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> b [[texture(5)]], constant ReliefU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); float k = 1 - soft_at(b, float2(g) + 0.5f - u.b.xy, tsize(t)); k = saturate(k / max(1 - u.b.z, 0.02f)) * u.a.w; o.write(float4(mix(s.rgb, u.a.rgb * s.a, k), s.a), g);
}
// the slope of a softened matte towards the light: 1 at the steepest place of an edge that faces it
kernel void rl_bevel(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> b [[texture(5)]], constant ReliefU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); const float2 p = float2(g) + 0.5f;
    const float2 sz = tsize(b); const float gx = soft_at(b, p + float2(1, 0), sz) - soft_at(b, p - float2(1, 0), sz), gy = soft_at(b, p + float2(0, 1), sz) - soft_at(b, p - float2(0, 1), sz);
    // (the light falls on what rises towards it: the slope against its direction)
    const float k = clamp(dot(float2(gx, gy) * 0.5f, u.c.xy) * u.c.z, -1.0f, 1.0f) * u.c.w; const float4 paint = k > 0 ? u.a : u.b; const float m = abs(k) * paint.a;
    if (FC_EMBOSS) { o.write(float4(mix(s.rgb, paint.rgb * max(s.a, m), m), s.a + m * (1 - s.a)), g); return; }
    o.write(float4(mix(s.rgb, paint.rgb * s.a, m), s.a), g);
}
kernel void rl_matte(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(saturate(t.read(g).a)), g); }
kernel void rl_levels(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant ReliefU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float m = saturate((t.read(g).r - u.a.x) / max(u.a.y - u.a.x, 1e-3f)); m = pow(m, 1 / u.a.z); o.write(float4(m), g);
}
// despill of a chosen screen: its channel is held at the larger (the mean) of the two others
kernel void rl_apply(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> mt [[texture(5)]], texture2d<float> beyond [[texture(6)]], constant ReliefU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); float m = mt.read(g).r; if (u.a.x > 0.5f) m = 1 - m; if (u.a.y > 0.5f) { o.write(float4(float3(m), 1), g); return; }
    if (s.a < 0.02f && m > 0) { const float4 f = beyond.read(g); if (f.a > 1e-4f) s = f; }
    if (s.a <= 1e-5f || m <= 0) { o.write(float4(0), g); return; } float3 v = s.rgb / s.a;
    if (u.b.w > 0) {
        float3 l = e.to709 * enc_decode(e, v); const int k = int(u.a.z); const float x = l[(k + 1) % 3], y = l[(k + 2) % 3], most = u.a.w > 0.5f ? 0.5f * (x + y) : max(x, y); const float over = max(l[k] - most, 0.0f);
        if (over > 0) { l[k] -= over * u.b.w; v = enc_encode(e, e.from709 * l); }
    }
    o.write(float4(v * m, m), g);
}
