// ---- colour space transforms (grade nodes: the parameters live in the node slot; effects: a uniform)
struct XformU { float3x3 m; float3x3 fromDisplay; TF inTf, outTf; DrtU drt; float4 mode; /* 0 none 1 drt 2 inverse drt 3 display light, gamut compression, 1 = into HLG scene light, 2 = SDR that was expanded, 3 = HDR that was shown as SDR, where the rows of ACES 2.0 begin; 5 to CIE L*a*b* (L / 100, a / 256 + 0.5, b / 256 + 0.5; m: light -> XYZ by its white), 6 back */ float4 rgc; /* as DrtU.rgc */ };
inline float3 gamut_compress(float3 c, float4 rgc) { float a = max3(c.r, c.g, c.b); return a <= 0.0f ? c : a - a * rgc_compress((a - c) / a, rgc.w, rgc.xyz); }
inline float3 lab_f(float3 t) { return select(t * (24389.0f / 27.0f / 116.0f) + 16.0f / 116.0f, pow(max(t, 1e-9f), 1.0f / 3.0f), t > 216.0f / 24389.0f); }
inline float3 lab_f_inv(float3 f) { return select((f - 16.0f / 116.0f) * (116.0f * 27.0f / 24389.0f), f * f * f, f > 6.0f / 29.0f); }
inline float3 xform(constant XformU& x, float3 v, constant float* tables, bool aces) {
    constant float* T = tables + uint(x.mode.w);
    if (x.mode.x == 1.0f) { float3 l = tf_decode(x.inTf.kind, x.inTf.k, v); return aces ? aces2_apply(x.drt, T, l) : x.drt.mode == 4 ? vivid_apply(x.drt, l) : drt_apply(x.drt, l); } // in gamut by construction
    if (x.mode.x == 5.0f) { float3 f = lab_f(x.m * tf_decode(x.inTf.kind, x.inTf.k, v)); return float3(1.16f * f.y - 0.16f, 500.0f / 256.0f * (f.x - f.y) + 0.5f, 200.0f / 256.0f * (f.y - f.z) + 0.5f); }
    if (x.mode.x == 6.0f) { float y = (v.x + 0.16f) / 1.16f; float3 f = float3(y + (v.y - 0.5f) * 256.0f / 500.0f, y, y - (v.z - 0.5f) * 256.0f / 200.0f); return tf_encode(x.outTf.kind, x.outTf.k, x.m * lab_f_inv(f)); }
    float3 l;
    if (x.mode.x == 0.0f) l = x.m * tf_decode(x.inTf.kind, x.inTf.k, v);
    else {
        l = x.mode.z == 3.0f ? to_sdr_inv(tf_decode(x.drt.outTf.kind, x.drt.outTf.k, v), x.drt) : display_decode(x.drt, v); // the rendering's display is where `v` comes from
        if (x.mode.x == 2.0f) { l *= x.drt.scale / x.drt.peak; l = aces ? aces2_inverse(x.drt, T, x.fromDisplay, l) : drt_inverse(x.drt, x.fromDisplay, l); }
        else { if (x.mode.z == 1.0f) l = hlg_light_inv(l, x.drt.luma.xyz); else if (x.mode.z == 2.0f) l = expanded_inv(l, x.drt.ts.xyz); l = x.m * l; }
    }
    if (x.mode.y > 0.0f) l = gamut_compress(l, x.rgc);
    return tf_encode(x.outTf.kind, x.outTf.k, l);
}
