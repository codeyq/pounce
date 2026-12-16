// Colour effects on straight code values.
kernel void cl_xform(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant XformU& u [[buffer(0)]], constant float* tables [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); o.write(shown(s.a > 1e-5f ? float4(xform(u, s.rgb / s.a, tables, u.drt.mode == 3) * s.a, s.a) : s), g);
}
constant int FC_INTERP [[function_constant(0)]]; // 0 tetrahedral, 1 trilinear
inline float3 lut3_trilinear(texture3d<float> t, float3 v) {
    LutCube q = lut_open(t, v); if (q.n == 0) return q.p;
    float3 p = q.p, b = min(floor(p), float(q.n) - 2), f = p - b; uint3 i = uint3(b) + uint3(0, 0, q.first); float3 c[2];
    for (uint z = 0; z < 2; z++) c[z] = mix(mix(t.read(i + uint3(0, 0, z)).rgb, t.read(i + uint3(1, 0, z)).rgb, f.x), mix(t.read(i + uint3(0, 1, z)).rgb, t.read(i + uint3(1, 1, z)).rgb, f.x), f.y);
    return mix(c[0], c[1], f.z);
}
kernel void cl_lut(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture3d<float> l [[texture(5)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(shown(s), g); return; } float3 v = s.rgb / s.a; o.write(shown(float4((FC_INTERP ? lut3_trilinear(l, v) : lut3(l, v)) * s.a, s.a)), g);
}
// ACES reference gamut compression: distance from the achromatic axis is squeezed so that `limit` lands on the gamut boundary
struct GamU { float4 thr; float4 lim; /* w = power */ };
kernel void cl_gamut(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant GamU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(s, g); return; }
    float3 l = enc_decode(e, s.rgb / s.a); float a = max3(l.r, l.g, l.b); if (a <= 0) { o.write(s, g); return; }
    float3 d = min((a - l) / a, FAR_MOST), th = u.thr.rgb, p = float3(u.lim.w), sc = (u.lim.rgb - th) / pow(pow((1 - th) / (u.lim.rgb - th), -p) - 1, 1 / p), x = max(d - th, 0.0f) / sc, c = th + sc * x / pow(1 + pow(x, p), 1 / p);
    if (all(d <= th)) { o.write(s, g); return; }
    o.write(float4(enc_encode(e, a - select(d, c, d > th) * a) * s.a, s.a), g);
}
// a transform of an OpenColorIO configuration
struct OcioU { DrtU drt; float4 how; /* light comes in, light goes out */ };
kernel void cl_ocio(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant OcioU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], constant float* rows [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(shown(s), g); return; }
    float3 v = s.rgb / s.a; if (u.how.x > 0) v = enc_decode(e, v);
    v = ocio_run(rows + u.drt.light, u.drt, rows, v); if (u.how.y > 0) v = enc_encode(e, v);
    o.write(shown(float4(clamp(select(v, float3(0), isnan(v)), -65504.0f, 65504.0f) * s.a, s.a)), g);
}
