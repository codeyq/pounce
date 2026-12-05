// Colour fringes of a lens taken back: red and blue read at their own scale, purple and green rims of bright edges without their colour.
struct FringeU { float4 a; /* centre px, scale of red, scale of blue */ float4 b; /* purple, green, -, - */ };
// (red and blue are those of Rec.709, near the colours of a sensor: in a wide gamut each is a mixture, and what lies beside its place would stay in the others)
kernel void fr_scale(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant FringeU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float2 is = 1.0f / tsize(t), p = float2(g) + 0.5f, d = p - u.a.xy; const float4 c = t.read(g);
    const float4 r = u.a.z != 1 ? catmull_pm(t, u.a.xy + d * u.a.z, is) : c, b = u.a.w != 1 ? catmull_pm(t, u.a.xy + d * u.a.w, is) : c;
    // each channel with the coverage it was read with; where there is none it stays as it is
    const float3 own = e.to709 * enc_decode(e, unpremul(c).rgb);
    const float3 v = float3(r.a > 0.02f ? (e.to709 * enc_decode(e, r.rgb / r.a)).r : own.r, own.g, b.a > 0.02f ? (e.to709 * enc_decode(e, b.rgb / b.a)).b : own.b);
    o.write(float4(enc_encode(e, e.from709 * v) * c.a, c.a), g);
}
// A fringe has a colour that neither side of its edge has. Across the steepest of four ways what lies beyond it on both sides is looked at, and the pixel gets no more
// colour than they have; it keeps its light. So a thing of that colour stays, and nothing is changed further from an edge than a fringe is wide.
kernel void fr_defringe(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant FringeU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); if (s.a <= 1e-4f) { o.write(s, g); return; }
    const float3 W = float3(0.2126f, 0.7152f, 0.0722f); const int2 last = int2(t.get_width(), t.get_height()) - 1;
    // (colour as a share of the brightness: the dark side of an edge has as much of it as the light one)
    const float3 v = pow(max(e.to709 * enc_decode(e, s.rgb / s.a), 0.0f), 1 / 2.4f); const float y = dot(v, W), r = u.b.z; const float3 c = (v - y) / (y + 0.04f);
    const float2 ways[4] = { float2(1, 0), float2(0, 1), float2(0.7071f, 0.7071f), float2(0.7071f, -0.7071f) };
    float steep = -1; float3 ca = c, cb = c;
    for (int i = 0; i < 4; i++) {
        const int2 d = int2(round(ways[i] * r)); const float4 p = t.read(uint2(clamp(int2(g) + d, int2(0), last))), q = t.read(uint2(clamp(int2(g) - d, int2(0), last)));
        if (p.a <= 1e-4f || q.a <= 1e-4f) continue;
        const float3 a = pow(max(e.to709 * enc_decode(e, p.rgb / p.a), 0.0f), 1 / 2.4f), b = pow(max(e.to709 * enc_decode(e, q.rgb / q.a), 0.0f), 1 / 2.4f); const float ya = dot(a, W), yb = dot(b, W);
        const float k = max3(y, ya, yb) - min3(y, ya, yb); if (k > steep) { steep = k; ca = (a - ya) / (ya + 0.04f); cb = (b - yb) / (yb + 0.04f); }
    }
    // how far its colour lies beyond those of both sides, and which way: violet to magenta, or green
    const float3 to = clamp(c, min(ca, cb), max(ca, cb)), d = c - to;
    const float purple = sstep(0.03f, 0.12f, d.b) * sstep(-0.40f, -0.10f, d.r / max(d.b, 1e-4f)) * sstep(0.0f, 0.02f, -d.g + 0.1f * d.b), green = sstep(0.02f, 0.08f, d.g) * (1 - sstep(0.1f, 0.5f, max(d.r, d.b) / max(d.g, 1e-4f)));
    const float w = sstep(0.04f, 0.14f, steep) * saturate(purple * u.b.x + green * u.b.y); if (w <= 0) { o.write(s, g); return; }
    const float3 l = pow(max(y + mix(c, to, w) * (y + 0.04f), 0.0f), 2.4f); o.write(float4(enc_encode(e, e.from709 * l) * s.a, s.a), g);
}

// ---- `method` classic: as films have it that do not say how. Nothing here is changed: they would look otherwise.
kernel void fr_scale_classic(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant FringeU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 is = 1.0f / tsize(t), p = float2(g) + 0.5f, d = p - u.a.xy; const float4 c = t.read(g);
    const float4 r = u.a.z != 1 ? catmull_pm(t, u.a.xy + d * u.a.z, is) : c, b = u.a.w != 1 ? catmull_pm(t, u.a.xy + d * u.a.w, is) : c;
    // each channel with the coverage it was read with; where there is none it stays as it is
    const float3 own = unpremul(c).rgb, v = float3(r.a > 0.02f ? r.r / r.a : own.r, own.g, b.a > 0.02f ? b.b / b.a : own.b); o.write(float4(v * c.a, c.a), g);
}
// brightness around a pixel: light and its square
kernel void fr_light(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 c = t.read(g); const float l = c.a > 1e-4f ? pow(max(luma_of(e, enc_decode(e, c.rgb / c.a)), 0.0f), 1 / 2.4f) : 0.0f; o.write(float4(l, l * l, 0, 0), g);
}
kernel void fr_defringe_classic(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> m [[texture(5)]], constant FringeU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); if (s.a <= 1e-4f) { o.write(s, g); return; } const float3 l = max(e.to709 * enc_decode(e, s.rgb / s.a), 0.0f), v = pow(l, 1 / 2.4f);
    // where it is light on one side and dark on the other; inside of an even patch there is no edge
    const float2 k = bspline(m, (float2(g) + 0.5f) / tsize(t) * tsize(m), 1.0f / tsize(m)).rg; const float edge = sstep(0.05f, 0.20f, sqrt(max(k.y - k.x * k.x, 0.0f)));
    // purple: red and blue above green; green: the other way round
    const float mx = max3(v.r, v.g, v.b), purple = saturate((min(v.r, v.b) - v.g) / max(mx, 0.02f) * 4), violet = saturate((v.b - max(v.r, v.g)) / max(mx, 0.02f) * 3), green = saturate((v.g - max(v.r, v.b)) / max(mx, 0.02f) * 4);
    const float w = edge * max(max(purple, violet) * u.b.x, green * u.b.y); if (w <= 0) { o.write(s, g); return; }
    // the rim gets the grey of its green (of the two others): what the lens has not spread
    const float y = u.b.x * max(purple, violet) >= u.b.y * green ? l.g : 0.5f * (l.r + l.b); o.write(float4(enc_encode(e, e.from709 * mix(l, float3(y), w)) * s.a, s.a), g);
}
