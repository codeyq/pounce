// Several moments of a picture, one after the other into what is gathered: light, premultiplied.
constant int FC_MODE [[function_constant(0)]];
kernel void tm_begin(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) { o.write(to_linear(e, t.read(g)) * u.x, g); }
// mode 0: + share x moment, 1: the lighter, 2: the darker of what is gathered and the moment by its share, 3: behind it
kernel void tm_add(texture2d<float, access::write> o [[texture(0)]], texture2d<float> s [[texture(4)]], texture2d<float> t [[texture(5)]], constant float4& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 a = s.read(g), c = to_linear(e, t.read(g)); float4 r;
    switch (FC_MODE) { case 0: r = a + c * u.x; break; case 1: r = max(a, c * u.x); break; case 2: r = min(a, mix(a, c, u.x)); r.a = max(a.a, c.a * u.x); break; default: r = a + c * (u.x * (1 - saturate(a.a))); break; }
    o.write(r, g);
}
kernel void tm_end(texture2d<float, access::write> o [[texture(0)]], texture2d<float> s [[texture(4)]], constant float4& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) { float4 c = s.read(g) * u.x; c.a = saturate(c.a); o.write(from_linear(e, c), g); }
// ---- time displacement: how many frames back a place is, 0..1 of the most. Mode: rows, columns, rings, brightness, noise
struct MapU { float4 a; /* centre px, 1/half diagonal, inverted */ float4 b; /* 1/scale, seed, -, - */ };
kernel void tm_map(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant MapU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 p = float2(g) + 0.5f, sz = tsize(t); float m;
    switch (FC_MODE) { case 0: m = p.y / sz.y; break; case 1: m = p.x / sz.x; break; case 2: m = length(p - u.a.xy) * u.a.z; break; case 3: m = dot(unpremul(t.read(g)).rgb, LUMA); break; default: m = 0.5f + 0.9f * (gnoise3(float3(p * u.b.x, 0.5f), uint(u.b.y)) + 0.5f * gnoise3(float3(p * u.b.x * 2.1f, 1.5f), uint(u.b.y) + 31u)); break; }
    m = saturate(m); o.write(float4(u.a.w > 0.5f ? 1 - m : m), g);
}
// its share of a moment `u.x` of `u.y` frames back: the nearest, or the two that a place lies between
kernel void tm_displace(texture2d<float, access::write> o [[texture(0)]], texture2d<float> s [[texture(4)]], texture2d<float> t [[texture(5)]], texture2d<float> m [[texture(6)]], constant float4& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float x = m.read(g).r * u.y, w = FC_MODE == 1 ? saturate(1 - abs(x - u.x)) : (abs(floor(x + 0.5f) - u.x) < 0.25f ? 1.0f : 0.0f); const float4 a = s.read(g); o.write(w > 0 ? a + to_linear(e, t.read(g)) * w : a, g);
}
// the light goes, what is there stays
kernel void tm_dim(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) { float4 c = to_linear(e, t.read(g)); o.write(from_linear(e, float4(c.rgb * u.x, c.a)), g); }
