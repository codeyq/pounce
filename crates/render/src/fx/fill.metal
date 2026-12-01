// ======================================================================= background fill: what a picture of another shape leaves of the frame
constant int FC_MODE [[function_constant(0)]];
struct FillU {
    float4 inv[3]; // frame px -> uv of the picture (rows)
    float4 fwd[3]; // uv of the picture -> frame px
    float4 box;    // the part of it that is seen, uv
    float4 cover;  // its middle (uv), uv per frame px
    float4 inset;  // how far inside of its edges is taken, uv; -, -
};
inline float2 through(constant float4* m, float2 p) { float3 v = float3(p, 1), q = float3(dot(m[0].xyz, v), dot(m[1].xyz, v), dot(m[2].xyz, v)); return q.xy / q.z; }
// FC_MODE: 0 the picture over the whole frame, 1 the picture turned over at its edges
kernel void fl_spread(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant FillU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = float2(g) + 0.5f, sz = tsize(t), uv;
    if (FC_MODE == 0) uv = u.cover.xy + (p - 0.5f * sz) * u.cover.zw;
    else { float2 e = u.box.zw - u.box.xy, k = (through(u.inv, p) - u.box.xy) / e, m = k - 2 * floor(k * 0.5f); uv = u.box.xy + (1 - abs(1 - m)) * e; }
    uv = clamp(uv, u.box.xy + u.inset.xy, u.box.zw - u.inset.xy);
    float2 q = clamp(through(u.fwd, uv), float2(0.5f), sz - 0.5f);
    o.write(bilin(t, q, 1.0f / sz), g);
}
// the picture over its background; u.a.x: light of the background, u.a.y: the background has no holes
struct UnderU { float4 a; };
kernel void fl_under(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> b [[texture(5)]], constant UnderU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 c = t.read(g); if (c.a >= 1) { o.write(c, g); return; }
    float4 v = b.read(g);
    if (u.a.y > 0 && v.a > 1e-3f) v = float4(v.rgb / v.a, 1);
    if (u.a.x != 1) { v = to_linear(e, v); v.rgb *= u.a.x; v = from_linear(e, v); }
    o.write(c + v * (1 - c.a), g);
}
