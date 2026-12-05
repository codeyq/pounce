// ---- what a finished picture ends with: the white that it is shown with, and the part of the gamut of its output that its colours stay in (ends.rs)
struct EndU { float3x3 into, back; TF tf; float4 luma; /* , 1 / system gamma of HLG */ float4 rgc; /* scale, threshold */ float4 a; /* 1: limited, light of the peak (HLG: 1), 1: gamut or white */
    float4 legal; /* lowest, highest, 1: broadcast safe, 1: striped */ float4 k; /* Y' */ };
struct EOut { float4 pos [[position]]; };
vertex EOut end_vs(uint i [[vertex_id]]) { float2 u = float2((i << 1) & 2, i & 2); return EOut{float4(u * float2(2, -2) + float2(-1, 1), 0, 1)}; }
constant bool FC_HALF [[function_constant(0)]];
fragment float4 end_fs(EOut in [[stage_in]], float4 dst [[color(0)]], constant EndU& u [[buffer(0)]]) {
    if (dst.a <= 1e-5f) return dst;
    float3 v = dst.rgb / dst.a, l = v; bool hlg = u.tf.kind == TF_HLG;
    if (u.a.z > 0.0f) {
        if (hlg) { l = hlg_inv(v); l *= pow(max(dot(l, u.luma.xyz), 1e-7f), 1.0f / u.luma.w - 1.0f); } else l = tf_decode(u.tf.kind, u.tf.k, v);
        l = u.into * l;
        if (u.a.x > 0.0f) {
            float a = max3(l.x, l.y, l.z);
            l = a <= 0.0f ? float3(0) : clamp(a - a * rgc_compress((a - l) / a, u.rgc.w, u.rgc.xyz), 0.0f, u.a.y);
        }
        l = max(u.back * l, 0.0f);
        if (hlg) l = hlg_oetf(l * pow(max(dot(l, u.luma.xyz), 1e-7f), u.luma.w - 1.0f)); else l = tf_encode(u.tf.kind, u.tf.k, l);
    }
    // broadcast safe (pn_color::legal::limit): Y' held at its edge, the colour taken towards its grey as far as the components are inside
    if (u.legal.z > 0.0f && (any(l < u.legal.x) || any(l > u.legal.y))) {
        float y = dot(l, u.k.xyz), yc = clamp(y, u.legal.x, u.legal.y), t = 1.0f;
        for (int i = 0; i < 3; i++) {
            float c = l[i] - y;
            if (c > 0.0f) t = min(t, (u.legal.y - yc) / c); else if (c < 0.0f) t = min(t, (u.legal.x - yc) / c);
        }
        l = clamp(yc + max(t, 0.0f) * (l - y), u.legal.x, u.legal.y);
        // stripes of the picture, black, the picture, white
        int s = int(floor((in.pos.x + in.pos.y) / 4.0f)) & 3;
        if (u.legal.w > 0.0f && (s & 1)) l = float3(s == 1 ? 0.0f : 1.0f);
    } else if (u.a.z <= 0.0f) return dst;
    float4 o = float4(l * dst.a, dst.a);
    return FC_HALF ? float4(half4(clamp(o, -65504.0f, 65504.0f))) : o;
}
