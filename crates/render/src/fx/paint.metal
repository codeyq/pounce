// Effects that are recipes for the code values of a display picture, on an HDR picture: light relative to reference white as a display of BT.1886 would show it,
// in Rec.709 primaries and gamma 2.4. What is brighter than white stays what it is, by the same factor.
constant int FC_TONE [[function_constant(0)]]; // the effect answers white and darker only; light above white goes past it: 0 no, 1 each channel by itself, 2 by brightness
inline float3 paint_code(float3 l) { return sign(l) * pow(abs(l), float3(1.0f / 2.4f)); }
inline float3 paint_light(float3 c) { return sign(c) * pow(abs(c), float3(2.4f)); }
inline float3 paint_decode(constant EncU& e, float3 v) { float3 l = enc_decode(e, v); if (e.tf.kind == TF_HLG) l = hlg_light(l, e.luma.rgb); return e.to709 * l; }
inline float3 paint_encode(constant EncU& e, float3 l) { l = max(e.from709 * l, 0.0f); if (e.tf.kind == TF_HLG) l = hlg_light_inv(l, e.luma.rgb); return enc_encode(e, l); }
kernel void pt_in(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]] /* reference white */, constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(float4(0), g); return; }
    float3 c = paint_code(paint_decode(e, s.rgb / s.a) / u.x); if (FC_TONE > 0) c = saturate(c); /* colours outside of Rec.709 have none of one of its channels */ o.write(float4(c * s.a, s.a), g);
}
kernel void pt_out(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> orig [[texture(5)]], constant float4& u [[buffer(0)]] /* reference white */, constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(float4(0), g); return; } float3 v = s.rgb / s.a;
    if (FC_TONE > 0) {
        float4 p = orig.read(g); float3 q = p.a > 1e-5f ? max(paint_code(paint_decode(e, p.rgb / p.a) / u.x), 0.0f) : float3(0);
        if (FC_TONE == 1) v *= max(q, 1.0f); else v *= max(1.0f, dot(q, LUMA) / max(dot(min(q, 1.0f), LUMA), 1e-3f));
    }
    o.write(float4(paint_encode(e, paint_light(v) * u.x) * s.a, s.a), g);
}
