// ---- colour space transforms (grade nodes: the parameters live in the node slot; effects: a uniform)
struct XformU { float3x3 m; float3x3 fromDisplay; TF inTf, outTf; DrtU drt; float4 mode; /* 0 none 1 drt 2 inverse drt 3 display light, gamut compression, 1 = into HLG scene light, - */ float4 rgc; /* as DrtU.rgc */ };
inline float3 gamut_compress(float3 c, float4 rgc) { float a = max3(c.r, c.g, c.b); return a <= 0.0f ? c : a - a * rgc_compress((a - c) / a, rgc.w, rgc.xyz); }
inline float3 xform(constant XformU& x, float3 v) {
    if (x.mode.x == 1.0f) return drt_apply(x.drt, tf_decode(x.inTf.kind, x.inTf.k, v)); // in gamut by construction
    float3 l;
    if (x.mode.x == 0.0f) l = x.m * tf_decode(x.inTf.kind, x.inTf.k, v);
    else {
        l = display_decode(x.drt, v); // the rendering's display is where `v` comes from
        if (x.mode.x == 2.0f) l = drt_inverse(x.drt, x.fromDisplay, l * (x.drt.scale / x.drt.peak));
        else { if (x.mode.z > 0.0f) l = hlg_light_inv(l, x.drt.luma.xyz); l = x.m * l; }
    }
    if (x.mode.y > 0.0f) l = gamut_compress(l, x.rgc);
    return tf_encode(x.outTf.kind, x.outTf.k, l);
}
