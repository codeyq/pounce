// ======================================================================= titles: glyph coverage → soft layers → composite (appended to color.metal)
struct TGlyph {
    float4 o;      // corner of the quad (px), how much of it is a halo
    float4 ax;     // its x and y axis (px)
    float4 uv;     // atlas texel rect
    float4 cell;   // clamp rect (texel centres); everything outside reads zero
    float4 p;      // alpha, blur sigma (texels of this level), largest texels per pixel, mode
    float4 foot;   // texels per pixel along x and y of the frame
    float4 wipe;   // visible range from, to, softness, axis (0 off, 1 x, 2 y)
    float4 clip;   // px rect outside of which nothing is drawn
    float4 paint;  // fill of its own (code values, opacity)
    float4 spaint; // first stroke of its own
    float4 grad;   // place in the gradient: at the corner, at the opposite corner
};
// modes: 1 no stroke channel, 2 painted later (color glyph), 4 fill of its own, 8 stroke of its own, 16 plain rectangle (uv: px from its middle, cell.xy: half size, cell.z: radius)
struct TGOut { float4 pos [[position]]; float2 uv; float2 px; float2 grad; float halo [[flat]]; float4 cell [[flat]]; float4 p [[flat]]; float4 foot [[flat]]; float4 wipe [[flat]]; float4 clip [[flat]]; float4 paint [[flat]]; float4 spaint [[flat]]; };
struct TFOut { float4 pos [[position]]; };
constexpr sampler tLin(filter::linear, address::clamp_to_edge, coord::pixel);
constexpr sampler tZero(filter::linear, address::clamp_to_zero, coord::pixel);
constexpr sampler tRamp(filter::linear, address::clamp_to_edge, coord::normalized);

vertex TFOut title_full_vs(uint i [[vertex_id]]) { float2 u = float2((i << 1) & 2, i & 2); return TFOut{float4(u * float2(2, -2) + float2(-1, 1), 0, 1)}; }
vertex TGOut title_glyph_vs(uint v [[vertex_id]], uint n [[instance_id]], constant TGlyph* g [[buffer(0)]], constant float4& view [[buffer(1)]]) {
    constant TGlyph& i = g[n];
    float2 c = float2(v & 1, v >> 1), px = i.o.xy + c.x * i.ax.xy + c.y * i.ax.zw;
    float2 ndc = (px - view.xy) * view.zw * float2(2, -2) + float2(-1, 1);
    return TGOut{float4(ndc, 0, 1), mix(i.uv.xy, i.uv.zw, c), px, mix(i.grad.xy, i.grad.zw, c), i.o.z, i.cell, i.p, i.foot, i.wipe, i.clip, i.paint, i.spaint};
}
// exact box over the pixel footprint for 1..n texels per pixel, Gaussian when blurred
inline float4 title_sample(texture2d<float> t, float2 uv, float4 cell, float4 p, float4 foot) {
    float4 m = float4(0);
    if (p.y <= 0.0f && foot.y == 0.0f && foot.z == 0.0f && p.z > 1.001f) {
        // upright letters: the share of every texel in the pixel, which is the area of the glyph in it
        float2 h = min(0.5f * abs(foot.xw), 3.0f), lo = uv - h, hi = uv + h; int2 a = int2(floor(lo)), b = int2(ceil(hi)) - 1;
        int2 c0 = int2(floor(cell.xy)), c1 = int2(floor(cell.zw));
        for (int y = a.y; y <= b.y; y++) {
            float wy = min(float(y + 1), hi.y) - max(float(y), lo.y);
            for (int x = a.x; x <= b.x; x++) { float wx = min(float(x + 1), hi.x) - max(float(x), lo.x); if (all(int2(x, y) >= c0) && all(int2(x, y) <= c1)) m += wx * wy * t.read(uint2(x, y)); }
        }
        return m / (4.0f * h.x * h.y);
    }
    if (p.y <= 0.0f) {
        int n = clamp(int(ceil(p.z - 0.01f)), 1, 6); float o = 0.5f - 0.5f * float(n), k = 1.0f / float(n);
        for (int j = 0; j < n; j++) for (int i = 0; i < n; i++) m += t.sample(tLin, clamp(uv + (foot.xy * (float(i) + o) + foot.zw * (float(j) + o)) * k, cell.xy, cell.zw));
        return m * (k * k);
    }
    float sp = max(p.y * 0.75f, p.z * 0.25f), ws = 0.0f;
    for (int j = -3; j <= 3; j++) for (int i = -3; i <= 3; i++) { float w = exp(-0.28125f * float(i * i + j * j)); m += w * t.sample(tLin, clamp(uv + float2(i, j) * sp, cell.xy, cell.zw)); ws += w; }
    return m / ws;
}
inline float title_wipe(float2 px, float4 w) { if (w.w <= 0.0f) return 1.0f; float x = w.w > 1.5f ? px.y : px.x; return smoothstep(w.x, w.x + w.z, x) * (1.0f - smoothstep(w.y - w.z, w.y, x)); }
inline float title_clip(float2 px, float4 c) { float2 a = saturate(px - c.xy + 0.5f) * saturate(c.zw - px + 0.5f); return a.x * a.y; }
inline float title_rr(float2 p, float4 r, float rad) { float2 q = abs(p - r.xy) - r.zw + rad; return saturate(0.5f - (length(max(q, 0.0f)) + min(max(q.x, q.y), 0.0f) - rad)); }
// coverage of one glyph: fill, grown by one, two, three strokes
inline float4 title_glyph(TGOut in, texture2d<float> atlas) {
    uint mode = uint(in.p.w); float4 m;
    if (mode & 16u) m = float4(title_rr(in.uv, float4(0, 0, in.cell.xy), in.cell.z));
    else {
        m = title_sample(atlas, in.uv, in.cell, in.p, in.foot);
        if (mode & 1u) m = m.rrrr;       // no stroke channel
    }
    if (mode & 2u) m.r = 0.0f;           // color glyph: painted later, only casts shadow / carries the outline
    return m * (in.p.x * title_wipe(in.px, in.wipe) * title_clip(in.px, in.clip));
}
// union of sharp shapes keeps fades free of overlap seams; soft halos add up; so do the two parts of a letter that comes to rest
inline float4 title_union(float4 dst, float4 m, TGOut in) { return in.halo > 1.5f ? min(dst + m, 1.0f) : mix(max(dst, m), dst + m - dst * m, in.halo); }
// R = fill coverage, G = coverage grown by the stroke
fragment float2 title_cov_fs(TGOut in [[stage_in]], float2 dst [[color(0)]], texture2d<float> atlas [[texture(0)]]) {
    return title_union(float4(dst, 0, 0), title_glyph(in, atlas), in).rg;
}
struct TRich { float4 cov [[color(0)]]; float4 paint [[color(1)]]; float4 spaint [[color(2)]]; };
// place in a gradient: q is 0..1 over the part of the text it runs over (y down)
inline float title_at(float2 q, constant float4& k, float kind) {
    float2 c = q - 0.5f; float t;
    if (kind > 1.5f) t = length(c) * 1.4142136f;
    else t = dot(c, k.xy) / (abs(k.x) + abs(k.y)) + 0.5f;
    return (t - k.z) * k.w;
}
struct TFill { float4 k; float4 fill; float4 stroke; float4 kind; };   // kind: fill (0 solid, 1 linear, 2 radial), stroke (0 solid, 1 like a linear fill)
inline float4 title_ramp(texture2d<float> ramp, float t, float row) { return ramp.sample(tRamp, float2((saturate(t) * 255.0f + 0.5f) / 256.0f, row)); }
// four coverages, and the colour of what covers most
fragment TRich title_rich_fs(TGOut in [[stage_in]], TRich dst, constant TFill& f [[buffer(0)]], texture2d<float> atlas [[texture(0)]], texture2d<float> ramp [[texture(1)]]) {
    float4 m = title_glyph(in, atlas); uint mode = uint(in.p.w); TRich o; o.cov = title_union(dst.cov, m, in);
    float4 c = f.fill, s = f.stroke;
    if (mode & 4u) c = in.paint; else if (f.kind.x > 0) c = title_ramp(ramp, title_at(in.grad, f.k, f.kind.x), 0.25f);
    if (mode & 8u) s = in.spaint; else if (f.kind.y > 0) s = title_ramp(ramp, title_at(in.grad, f.k, f.kind.x > 0 ? f.kind.x : 1.0f), 0.75f);
    o.paint = m.r > dst.cov.r || dst.paint.a < 0 ? c : dst.paint;
    o.spaint = m.g > dst.cov.g || dst.spaint.a < 0 ? s : dst.spaint;
    return o;
}
struct TEmoji { float3x3 m; TF src; TF dst; float4 k; float4 hlg; };   // k: linear scale (HLG: nits / peak), opacity, the scales of BT.2446 A where SDR is expanded (else 0); hlg: luminance weights, 1 / system gamma - 1
fragment float4 title_emoji_fs(TGOut in [[stage_in]], texture2d<float> atlas [[texture(0)]], constant TEmoji& u [[buffer(0)]]) {
    float4 c = title_sample(atlas, in.uv, in.cell, in.p, in.foot);
    float a = c.a; if (a <= 1e-5f) return float4(0);
    float3 l = u.m * tf_decode(u.src.kind, u.src.k, saturate(c.rgb / a));
    if (u.k.z > 0) l = expanded(l, float3(u.k.zw, 1));
    l *= u.k.x;
    a *= in.p.x * title_wipe(in.px, in.wipe) * title_clip(in.px, in.clip) * u.k.y;
    if (u.dst.kind == TF_HLG) { l = max(l, 0.0f); return float4(hlg_oetf(l * pow(max(dot(l, u.hlg.xyz), 1e-7f), u.hlg.w)) * a, a); }
    return float4(tf_encode(u.dst.kind, u.dst.k, l) * a, a);
}
// fields behind lines and characters: of one colour, they unite
fragment float4 title_under_fs(TGOut in [[stage_in]], float4 dst [[color(0)]]) {
    float a = title_rr(in.uv, float4(0, 0, in.cell.xy), in.cell.z) * in.p.x * title_wipe(in.px, in.wipe) * title_clip(in.px, in.clip) * in.paint.a;
    return a > dst.a ? float4(in.paint.rgb * a, a) : dst;
}
// source of a soft layer: box reduction by u.x; channel u.y of the coverage, or an already reduced image
kernel void title_down(texture2d<float> t [[texture(0)]], texture2d<float, access::write> o [[texture(1)]], constant float4& u [[buffer(0)]], uint2 p [[thread_position_in_grid]]) {
    float2 b = float2(p) * u.x; uint g = uint(u.y); float v;
    if (u.x < 1.5f) v = t.read(uint2(b))[g];
    else if (u.x < 2.5f) v = t.sample(tZero, b + 1.0f)[g];
    else { float4 m = t.sample(tZero, b + 1.0f) + t.sample(tZero, b + float2(3, 1)) + t.sample(tZero, b + float2(1, 3)) + t.sample(tZero, b + 3.0f); v = m[g] * 0.25f; }
    o.write(float4(v), p);
}
kernel void title_blur(texture2d<float> t [[texture(0)]], texture2d<float, access::write> o [[texture(1)]], constant float4& u [[buffer(0)]], uint2 p [[thread_position_in_grid]]) {
    float2 dir = u.xy, at = float2(p) + 0.5f; float k = -0.5f / (u.z * u.z); int r = int(u.w);
    float s = t.read(p).r, w = 1.0f;
    for (int i = 1; i <= r; i += 2) {
        float a = exp(k * float(i * i)), b = exp(k * float((i + 1) * (i + 1))), g = a + b, o = (float(i) * a + float(i + 1) * b) / g;
        s += g * (t.sample(tZero, at + dir * o).r + t.sample(tZero, at - dir * o).r); w += 2.0f * g;
    }
    o.write(float4(s / w), p);
}
inline float title_bspline(texture2d<float> t, float2 uv) {
    float2 p = uv - 0.5f, f = fract(p), b = floor(p) + 0.5f, g = 1.0f - f;
    float2 w0 = g * g * g / 6.0f, w1 = (4.0f - 6.0f * f * f + 3.0f * f * f * f) / 6.0f, w3 = f * f * f / 6.0f, w2 = 1.0f - w0 - w1 - w3;
    float2 s0 = w0 + w1, s1 = w2 + w3, o0 = b - 1.0f + w1 / s0, o1 = b + 1.0f + w3 / s1;
    return s0.y * (s0.x * t.sample(tZero, float2(o0.x, o0.y)).r + s1.x * t.sample(tZero, float2(o1.x, o0.y)).r) + s1.y * (s0.x * t.sample(tZero, float2(o0.x, o1.y)).r + s1.x * t.sample(tZero, float2(o1.x, o1.y)).r);
}
struct TitleU {
    float4 view;                                    // coverage origin xy, size
    float4 fill, stroke, shadow, boxC, lineC;       // straight color in the target encoding
    float4 boxR, boxM;                              // centre xy, half size; radius, opacity, clip line, outline width
    float4 lineR, lineM;                            // centre xy, half size; radius, opacity
    float4 sh;                                      // shadow offset px xy, 1/reduction, smooth
    float4 on;                                      // box, line, shadow, stroke
    float4 misc;                                    // group opacity, text present, rich, under present
    float4 hi, hiR, hiM;                            // colour of lit words; field behind one: centre xy, half size; radius, opacity, lit letters present
    float4 stroke2, stroke3, boxS;                  // further strokes, outline of the box
    float4 inner, innerP;                           // inner shadow; offset px xy, 1/reduction, smooth
    float4 glow, glowP;                             // glow; 1/reduction and smoothness of the wide and the narrow one
    float4 bevel, bevelP;                           // light xy, strength, size px ; 1/reduction, smooth, on, -
    float4 shine, flags;                            // band of light: place and direction xy, half width, strength ; inner, glow, glow strength, shine
    float4 at;                                      // where the first pixel that is drawn lies in the frame
};
inline float title_soft(texture2d<float> t, float2 q, float k, float smooth) { return smooth > 0 ? title_bspline(t, q * k) : t.sample(tZero, q * k).r; }
fragment float4 title_comp_fs(TFOut in [[stage_in]], constant TitleU& u [[buffer(0)]], texture2d<float> cov [[texture(0)]], texture2d<float> sh [[texture(1)]], texture2d<float> hi [[texture(2)]],
                              texture2d<float> paint [[texture(3)]], texture2d<float> spaint [[texture(4)]], texture2d<float> inner [[texture(5)]], texture2d<float> glow [[texture(6)]], texture2d<float> glow2 [[texture(7)]],
                              texture2d<float> bevel [[texture(8)]], texture2d<float> under [[texture(9)]]) {
    float2 p = in.pos.xy + u.at.xy, q = p - u.view.xy; float4 o = float4(0), c; float bx = 0;
    if (u.on.x > 0) {
        bx = title_rr(p, u.boxR, u.boxM.x); o = float4(u.boxC.rgb, 1) * (u.boxC.a * bx * u.boxM.y);
        if (u.boxM.w > 0) { float w = u.boxM.w, in_ = title_rr(p, float4(u.boxR.xy, max(u.boxR.zw - w, 0.0f)), max(u.boxM.x - w, 0.0f)); c = float4(u.boxS.rgb, 1) * (u.boxS.a * max(bx - in_, 0.0f) * u.boxM.y); o = c + o * (1 - c.a); }
    }
    if (u.on.y > 0) { float l = title_rr(p, u.lineR, u.lineM.x); if (u.boxM.z > 0) l = min(l, bx) * u.boxM.y; c = float4(u.lineC.rgb, 1) * (u.lineC.a * l * u.lineM.y); o = c + o * (1 - c.a); }
    if (u.hiM.y > 0) { c = float4(u.hi.rgb, 1) * (u.hi.a * title_rr(p, u.hiR, u.hiM.x) * u.hiM.y); o = c + o * (1 - c.a); }
    bool inside = all(q >= 0.0f) && all(q < u.view.zw);
    if (u.misc.w > 0 && inside) { c = under.read(uint2(q)); o = c + o * (1 - c.a); }
    if (u.misc.y > 0) {
        // its strength: as often laid over itself
        if (u.on.z > 0) { float v = saturate(title_soft(sh, q - u.sh.xy, u.sh.z, u.sh.w)); if (u.on.z != 1.0f) v = 1.0f - pow(1.0f - v, u.on.z); c = float4(u.shadow.rgb, 1) * (u.shadow.a * v); o = c + o * (1 - c.a); }
        if (u.flags.y > 0) {
            // a wide halo and a narrow, stronger one
            float v = 0.75f * title_soft(glow, q, u.glowP.x, u.glowP.y) + 0.55f * title_soft(glow2, q, u.glowP.z, u.glowP.w);
            c = float4(u.glow.rgb, 1) * (u.glow.a * saturate(1.0f - exp(-1.6f * v * u.flags.z))); o = c + o * (1 - c.a);
        }
        if (inside) {
            float4 m4 = cov.read(uint2(q)); float2 m = m4.rg; float l = u.hiM.z > 0 ? min(hi.read(uint2(q)).r, m.r) : 0.0f;
            float4 fc = u.fill, sc = u.stroke;
            if (u.misc.z > 0) { fc = paint.read(uint2(q)); sc = spaint.read(uint2(q)); }
            if (u.flags.x > 0) { float v = saturate(1.0f - title_soft(inner, q - u.innerP.xy, u.innerP.z, u.innerP.w)); fc.rgb = mix(fc.rgb, u.inner.rgb, u.inner.a * v); }
            if (u.bevelP.z > 0) {
                float e = max(u.bevel.w * 0.25f, 0.75f);
                float2 d = float2(title_soft(bevel, q + float2(e, 0), u.bevelP.x, u.bevelP.y) - title_soft(bevel, q - float2(e, 0), u.bevelP.x, u.bevelP.y),
                                  title_soft(bevel, q + float2(0, e), u.bevelP.x, u.bevelP.y) - title_soft(bevel, q - float2(0, e), u.bevelP.x, u.bevelP.y)) / (2.0f * e);
                float k = clamp(-dot(d, u.bevel.xy) * u.bevel.w * 1.4f, -1.0f, 1.0f) * u.bevel.z;
                fc.rgb = k > 0 ? mix(fc.rgb, float3(u.bevelP.w), k * 0.85f) : fc.rgb * (1.0f + k * 0.8f);
            }
            if (u.flags.w > 0) {
                float t = abs(dot(p - u.shine.xy, normalize(float2(1.0f, 0.35f)))) / u.shine.z, light = saturate(max(fc.r, max(fc.g, fc.b)) / max(u.bevelP.w, 1e-4f));
                float k = exp(-t * t * 2.0f); fc.rgb *= 1.0f - (u.flags.w - 1.0f) * light * light * (1.0f - k); fc.rgb = mix(fc.rgb, float3(u.bevelP.w), u.shine.w * k);
            }
            float f = fc.a * (m.r - l), g = u.hi.a * l, s = u.on.w > 0 ? sc.a * max(m.g - m.r, 0.0f) : 0.0f;
            float s2 = u.on.w > 1 ? u.stroke2.a * max(m4.b - m.g, 0.0f) : 0.0f, s3 = u.on.w > 2 ? u.stroke3.a * max(m4.a - m4.b, 0.0f) : 0.0f;
            o = float4(fc.rgb * f + u.hi.rgb * g + sc.rgb * s + u.stroke2.rgb * s2 + u.stroke3.rgb * s3, f + g + s + s2 + s3) + o * (1 - f - g - s - s2 - s3);
        }
    }
    return o * u.misc.x;
}
