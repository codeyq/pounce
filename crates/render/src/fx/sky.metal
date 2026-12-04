// Another sky behind what stands before it.
struct SkyU { float4 top, horizon; /* linear */ float4 a; /* way to the place of the sky: m00 m01 m10 m11 */ float4 b; /* its offset, horizon, clouds */ float4 c; /* scale of clouds, time, seed, haze */ float4 d; /* size px, from a picture, - */ };
// the sky itself, code values, opaque
kernel void sk_made(texture2d<float, access::write> o [[texture(0)]], texture2d<float> pic [[texture(4)]], constant SkyU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float2 p = float2(g) + 0.5f, q = float2(dot(u.a.xy, p), dot(u.a.zw, p)) + u.b.xy; const float H = u.d.y; float4 v;
    if (u.d.z > 0.5f) { const float2 s = tsize(pic), at = edge_map(q, u.d.xy, 1) / u.d.xy * s; v = catmull(pic, at, 1.0f / s); v = float4(v.a > 1e-4f ? v.rgb / v.a : enc_encode(e, u.horizon.rgb), 1); }
    else {
        const float y = q.y / H, t = saturate((u.b.z - y) / max(u.b.z, 1e-3f)); float3 c = mix(u.horizon.rgb, u.top.rgb, pow(t, 0.65f));
        if (u.b.w > 0) { // a layer above, seen from below: further away towards the horizon
            const float up = max(u.b.z - y, 0.0f); const float z = 0.25f / (up + 0.06f); const float2 m = float2((q.x / H - 0.5f * u.d.x / H) * z, z * 1.6f) * u.c.x;
            const float n = fbm3(float3(m.x * 1.6f + u.c.y, m.y * 1.6f + u.c.y * 0.3f, u.c.y * 0.35f), uint(u.c.z), 6); const float d = sstep(0.32f - 0.6f * u.b.w, 0.62f - 0.45f * u.b.w, n * 0.9f + 0.28f) * sstep(0.0f, 0.12f, up) * saturate(u.b.w * 1.6f);
            const float lit = saturate(0.62f + 0.5f * fbm3(float3(m * 3.1f + 9.0f, u.c.y * 0.5f), uint(u.c.z) + 7u, 4)); const float3 w = mix(u.horizon.rgb, float3(1), 0.75f) * mix(0.55f, 1.05f, lit); c = mix(c, w, d); }
        v = float4(enc_encode(e, c), 1);
    }
    o.write(v, g);
}
// mean of light over a weight, by halves: rgb weighted, a weight
kernel void sk_weigh(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> m [[texture(5)]], constant SkyU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float2 p = (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()); const float4 c = to_linear(e, t.sample(sLin, p, level(0))); const float k = sstep(0.6f, 0.95f, m.sample(sLin, p, level(0)).r) * c.a; o.write(float4(min(c.rgb, 16.0f) * k, k), g);
}
kernel void sk_half(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { const uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float4 s = float4(0); for (uint k = 0; k < 4; k++) s += t.read(min(g * 2 + uint2(k & 1, k >> 1), m)); o.write(s * 0.25f, g); }
struct LayU { float4 a; /* relight, keep brightness, haze, horizon y px */ float4 b; /* height px, white, -, - */ float4 horizon; };
kernel void sk_lay(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> s [[texture(5)]], texture2d<float> m [[texture(6)]], texture2d<float> was [[texture(7)]], texture2d<float> mo [[texture(8)]], texture2d<float> mn [[texture(9)]], texture2d<float> air [[texture(10)]], constant LayU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 c = t.read(g); const float k = m.read(g).r; const float4 C = to_linear(e, c); if (C.a <= 1e-5f) { o.write(c, g); return; }
    const float4 a = mo.read(uint2(0)), b = mn.read(uint2(0)); float3 gain = float3(1);
    if (a.a > 1e-4f && b.a > 1e-4f) { const float3 x = max(a.rgb / a.a, 1e-3f), y = max(b.rgb / b.a, 1e-3f); gain = y / x; const float l = dot(y, e.luma.rgb) / max(dot(x, e.luma.rgb), 1e-4f); gain = clamp(gain / pow(max(l, 1e-3f), u.a.y), 0.25f, 4.0f); /* (two stops: what stood before a much darker sky is not lit by all of that) */ gain = mix(float3(1), gain, u.a.x); }
    const float4 ow = was.read(g); const float3 old = ow.a > 1e-3f ? ow.rgb / ow.a : (a.a > 1e-4f ? a.rgb / a.a : float3(0)); float3 sky = enc_decode(e, s.read(g).rgb);
    // air before the sky where it meets the ground
    sky = mix(sky, u.horizon.rgb, u.a.z * air.read(g).r);
    const float3 col = C.rgb / C.a;
    // where an edge has some of the old sky in it, that is taken out and the new one put in; what the sky itself showed (clouds) goes with it
    const float3 fore = max(col - old * k, 0.0f) * gain + sky * k; const float3 v = mix(mix(col * gain, fore, sstep(0.0f, 0.15f, k)), sky, sstep(0.55f, 0.97f, k));
    o.write(from_linear(e, float4(v * C.a, C.a)), g);
}
kernel void sk_air(texture2d<float, access::write> o [[texture(0)]], texture2d<float> k [[texture(4)]], texture2d<float> b [[texture(5)]], constant LayU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(saturate(2 * (1 - b.read(g).r)) * k.read(g).r), g); }
