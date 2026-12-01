// Colour fringes of a lens taken back: red and blue read at their own scale, purple and green rims of bright edges without their colour.
struct FringeU { float4 a; /* centre px, scale of red, scale of blue */ float4 b; /* purple, green, -, - */ };
kernel void fr_scale(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant FringeU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 is = 1.0f / tsize(t), p = float2(g) + 0.5f, d = p - u.a.xy; const float4 c = t.read(g);
    const float4 r = u.a.z != 1 ? catmull_pm(t, u.a.xy + d * u.a.z, is) : c, b = u.a.w != 1 ? catmull_pm(t, u.a.xy + d * u.a.w, is) : c;
    // each channel with the coverage it was read with; where there is none it stays as it is
    const float3 own = unpremul(c).rgb, v = float3(r.a > 0.02f ? r.r / r.a : own.r, own.g, b.a > 0.02f ? b.b / b.a : own.b); o.write(float4(v * c.a, c.a), g);
}
// brightness around a pixel: light and its square
kernel void fr_light(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 c = t.read(g); const float l = c.a > 1e-4f ? pow(max(luma_of(e, enc_decode(e, c.rgb / c.a)), 0.0f), 1 / 2.4f) : 0.0f; o.write(float4(l, l * l, 0, 0), g);
}
kernel void fr_defringe(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> m [[texture(5)]], constant FringeU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); if (s.a <= 1e-4f) { o.write(s, g); return; } const float3 l = max(e.to709 * enc_decode(e, s.rgb / s.a), 0.0f), v = pow(l, 1 / 2.4f);
    // where it is light on one side and dark on the other; inside of an even patch there is no edge
    const float2 k = bspline(m, (float2(g) + 0.5f) / tsize(t) * tsize(m), 1.0f / tsize(m)).rg; const float edge = sstep(0.05f, 0.20f, sqrt(max(k.y - k.x * k.x, 0.0f)));
    // purple: red and blue above green; green: the other way round
    const float mx = max3(v.r, v.g, v.b), purple = saturate((min(v.r, v.b) - v.g) / max(mx, 0.02f) * 4), violet = saturate((v.b - max(v.r, v.g)) / max(mx, 0.02f) * 3), green = saturate((v.g - max(v.r, v.b)) / max(mx, 0.02f) * 4);
    const float w = edge * max(max(purple, violet) * u.b.x, green * u.b.y); if (w <= 0) { o.write(s, g); return; }
    // the rim gets the grey of its green (of the two others): what the lens has not spread
    const float y = u.b.x * max(purple, violet) >= u.b.y * green ? l.g : 0.5f * (l.r + l.b); o.write(float4(enc_encode(e, e.from709 * mix(l, float3(y), w)) * s.a, s.a), g);
}
