// Gaussian pyramid primitives. All coordinates are in texels of the level so that levels stay exactly aligned for odd sizes.
constant int FC_EDGE [[function_constant(0)]];
kernel void blur_down(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4* u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    // u[1]: texels beyond the borders that the level above has, and that this one has
    float2 is = 1.0f / tsize(t), p = (float2(g) - u[1].y + 0.5f) * u[0].xy, d = select(float2(0), float2(0.75f), u[0].xy > 1.5f);
    float4 c = float4(0); for (int i = 0; i < 4; i++) c += t.sample(sLin, (edge_map(p + d * float2(i & 1 ? 1 : -1, i & 2 ? 1 : -1), u[0].zw, FC_EDGE) + u[1].x) * is, level(0));
    o.write(c * 0.25f, g);
}
kernel void blur_1d(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4* u [[buffer(0)]], constant float2* taps [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    // u[1].zw: texels beyond the borders, of what is read and of what is written
    float2 is = 1.0f / tsize(t), p = float2(g) - u[1].w + 0.5f; int n = int(u[0].z);
    float4 c = t.sample(sLin, (p + u[1].z) * is, level(0)) * taps[0].y;
    for (int i = 1; i < n; i++) { float2 x = u[0].xy * taps[i].x; c += (t.sample(sLin, (edge_map(p + x, u[1].xy, FC_EDGE) + u[1].z) * is, level(0)) + t.sample(sLin, (edge_map(p - x, u[1].xy, FC_EDGE) + u[1].z) * is, level(0))) * taps[i].y; }
    o.write(c, g);
}
inline float4 up_sample(texture2d<float> t, float2 p, float2 f, float2 is) {
    // B-spline only along enlarged axes
    float2 q = p - 0.5f, b = floor(q), x = q - b, x2 = x * x, x3 = x2 * x, y = 1 - x, y2 = y * y, y3 = y2 * y;
    float2 w0 = y3 / 6, w1 = (4 - 6 * x2 + 3 * x3) / 6, w2 = (4 - 6 * y2 + 3 * y3) / 6, w3 = x3 / 6, g0 = w0 + w1, g1 = w2 + w3, h0 = b - 0.5f + w1 / g0, h1 = b + 1.5f + w3 / g1;
    bool2 flat = f > 0.99f; g0 = select(g0, float2(1), flat); g1 = select(g1, float2(0), flat); h0 = select(h0, p, flat) * is; h1 = select(h1, p, flat) * is;
    return (t.sample(sLin, float2(h0.x, h0.y), level(0)) * g0.x + t.sample(sLin, float2(h1.x, h0.y), level(0)) * g1.x) * g0.y + (t.sample(sLin, float2(h0.x, h1.y), level(0)) * g0.x + t.sample(sLin, float2(h1.x, h1.y), level(0)) * g1.x) * g1.y;
}
kernel void blur_up(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    o.write(up_sample(t, (float2(g) + 0.5f) * u.xy + u.w, u.xy, 1.0f / tsize(t)), g);
}
// a picture of size u.xy that is repeated: with u.w texels of its neighbours around it, from one that has u.z
kernel void blur_around(texture2d<float, access::write> o [[texture(0)]], texture2d<float, access::read> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    int2 e = int2(u.xy), p = int2(g) - int(u.w); p = (p % e + e) % e;
    o.write(t.read(uint2(p + int(u.z))), g);
}
kernel void blur_up_add(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> s [[texture(5)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float4 c = up_sample(t, (float2(g) + 0.5f) * u.xy, u.xy, 1.0f / tsize(t)); if (u.z != 0) c += s.read(g) * u.z; o.write(c, g);
}
kernel void blur_add(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(a.read(g) * u.x + b.read(g) * u.y, g); }
kernel void blur_zero(texture2d<float, access::write> o [[texture(0)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(0), g); }
