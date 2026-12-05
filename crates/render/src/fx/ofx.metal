// Pictures to and from OpenFX plug-ins: rows turned over (OpenFX counts them from the bottom), colours converted where the plug-in works in another space.
constant int OFX_CONVERT [[function_constant(0)]];
// What comes back has its alpha in its colours (0), beside them (1), or nothing of it is clear (2).
constant int OFX_ALPHA [[function_constant(1)]];
// There is a picture that it was made of.
constant int OFX_MADE [[function_constant(2)]];
static float3 ofx_light(constant XformU& u, float3 c, constant float* tables) {
    return OFX_CONVERT != 0 ? xform(u, c, tables, u.drt.mode == 3) : c;
}
kernel void ofx_turn(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant XformU& u [[buffer(0)]], constant float* tables [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    if (g.x >= o.get_width() || g.y >= o.get_height()) return;
    float4 s = t.read(uint2(g.x, t.get_height() - 1 - g.y));
    if (OFX_CONVERT != 0 && s.a > 1e-5f) s = float4(ofx_light(u, s.rgb / s.a, tables) * s.a, s.a);
    o.write(s, g);
}
// Numbers that are none, or more than a picture can hold (the exponent alone is looked at: fast arithmetic takes every number for one).
static bool ofx_none(float4 s) {
    return any((as_type<uint4>(s) & 0x7fffffff) >= as_type<uint>(65504.0f));
}
// The way back. A pixel that is no number is the one that was there before (or clear), and counted: the next blur would carry it all over the picture.
kernel void ofx_back(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> made [[texture(5)]], constant XformU& u [[buffer(0)]],
                     constant float* tables [[buffer(2)]], device atomic_uint* odd [[buffer(3)]], uint2 g [[thread_position_in_grid]]) {
    if (g.x >= o.get_width() || g.y >= o.get_height()) return;
    float4 s = t.read(uint2(g.x, t.get_height() - 1 - g.y));
    bool none = ofx_none(s);
    if (!none) {
        if (OFX_ALPHA == 2) s = float4(ofx_light(u, s.rgb, tables), 1.0f);
        else if (OFX_ALPHA == 1) s = float4(ofx_light(u, s.rgb, tables) * s.a, s.a);
        else if (OFX_CONVERT != 0 && s.a > 1e-5f) s = float4(ofx_light(u, s.rgb / s.a, tables) * s.a, s.a);
        none = ofx_none(s);
    }
    if (none) {
        atomic_fetch_add_explicit(odd, 1u, memory_order_relaxed);
        s = OFX_MADE != 0 && g.x < made.get_width() && g.y < made.get_height() ? made.read(g) : float4(0.0f);
    }
    o.write(s, g);
}
