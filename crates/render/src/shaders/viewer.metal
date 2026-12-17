// ======================================================================= viewer: picture → layer color space with analysis overlays (appended to color.metal)
struct VwSrc {
    float4 map;        // target pixel -> texel: scale xy, offset xy
    float4 size;       // texels w, h, source texels per target pixel x, y
    float3x3 toLayer;  // linear source gamut -> linear layer gamut
    TF tf;
    float4 hdr;        // HLG peak / 203, HLG gamma - 1, source peak / 203, -
    float4 luma;       // weights on code values
    float4 lumaLin;    // luminance weights on linear light
    uint4 mode;        // sampling: 0 prescaled 1:1, 1 bicubic, 2 nearest ; -, -, -
};
struct VwZone { float4 lim; float4 rgb; };   // lo, hi ; linear layer color, w = 1 shows picture luma instead
struct VwU {
    float4 target;     // 1/w, 1/h of the render target ; split normal
    float4 rect;       // picture x, y, w, h in target pixels
    float4 rect2;      // of the second picture
    float4 clip;       // drawn area x0 y0 x1 y1
    float4 out;        // headroom, dither amplitude, roll-off on, clamp to 0..1
    float4 split;      // point on the split line, how far to both sides of it the pictures become each other, half width of the drawn line
    float4 cmp;        // difference gain, checker cell px, mix amount, pixels per point
    float4 zebra;      // high threshold (0 off), mid centre, mid half width (0 off), -
    float4 peak;       // rgb linear layer color, threshold (0 off)
    float4 warn;       // high, low, gamut ; any (0.9), or how far a channel is out to be illegal
    float4 mask;       // visible part x0 y0 x1 y1 in fractions of the picture
    float4 misc;       // mask opacity, alpha background (0 black, 1 checker), zone count, zones on linear luminance
    float4 peak2;      // desaturate
    uint4 sel;         // channel, compare mode, -, -
    float3x3 gamut;    // linear source -> linear warning gamut
    VwZone zone[16];
    VwSrc a, b;
};
enum { VW_CMP_NONE = 0, VW_CMP_WIPE, VW_CMP_SIDE, VW_CMP_CHECKER, VW_CMP_DIFF, VW_CMP_MIX, VW_CMP_MATTE };
struct VwV { float4 pos [[position]]; };
constexpr sampler vwLin(filter::linear, address::clamp_to_edge, coord::pixel);
vertex VwV vw_vs(uint i [[vertex_id]], constant VwU& u [[buffer(0)]]) {
    float2 p = mix(u.clip.xy, u.clip.zw, float2(i & 1, i >> 1));
    return VwV{float4(p * u.target.xy * float2(2, -2) + float2(-1, 1), 0, 1)};
}
inline float4 vw_cubic(texture2d<float> t, float2 p) { // Catmull-Rom, five bilinear taps
    float2 q = p - 0.5f, f = fract(q), b = floor(q) + 0.5f;
    float2 w0 = f * (-0.5f + f * (1 - 0.5f * f)), w1 = 1 + f * f * (-2.5f + 1.5f * f), w2 = f * (0.5f + f * (2 - 1.5f * f)), w3 = f * f * (-0.5f + 0.5f * f), w12 = w1 + w2;
    float2 p0 = b - 1, p3 = b + 2, pc = b + w2 / w12;
    float4 s = t.sample(vwLin, float2(pc.x, p0.y)) * (w12.x * w0.y) + t.sample(vwLin, float2(p0.x, pc.y)) * (w0.x * w12.y) + t.sample(vwLin, pc) * (w12.x * w12.y) + t.sample(vwLin, float2(p3.x, pc.y)) * (w3.x * w12.y) + t.sample(vwLin, float2(pc.x, p3.y)) * (w12.x * w3.y);
    return s / (w12.x * w0.y + w0.x * w12.y + w12.x * w12.y + w3.x * w12.y + w12.x * w3.y);
}
inline float4 vw_fetch(constant VwSrc& s, texture2d<float> t, float2 px) {
    float2 p = px * s.map.xy + s.map.zw; float2 n = float2(t.get_width(), t.get_height());
    if (s.mode.x == 1) return vw_cubic(t, p);
    return t.read(uint2(clamp(floor(p), 0.0f, n - 1.0f)));
}
// code values -> linear light, 1 = SDR white
inline float3 vw_linear(constant VwSrc& s, float3 c) {
    if (s.tf.kind == TF_HLG) { float3 e = hlg_inv(c); return e * (s.hdr.x * pow(max(dot(e, s.lumaLin.xyz), 1e-9f), s.hdr.y)); }
    return tf_decode(s.tf.kind, s.tf.k, c);
}
// BT.2390 style roll-off on the largest component, in PQ
inline float3 vw_rolloff(float3 l, float peak, float limit) {
    float m = max3(l.r, l.g, l.b); if (m <= 0.0f || peak <= limit) return l;
    float src = nits_to_pq(float3(peak * 203.0f)).x, top = nits_to_pq(float3(limit * 203.0f)).x / src, ks = 1.5f * top - 0.5f;
    float e = min(nits_to_pq(float3(m * 203.0f)).x / src, 1.0f); if (e <= ks) return l;
    float t = (e - ks) / (1.0f - ks), t2 = t * t, t3 = t2 * t;
    float p = (2 * t3 - 3 * t2 + 1) * ks + (t3 - 2 * t2 + t) * (1 - ks) + (-2 * t3 + 3 * t2) * top;
    return l * (pq_to_nits(float3(p * src)).x / 203.0f / m);
}
inline float3 vw_encode(float3 l) { float3 a = abs(l); return sign(l) * select(1.055f * pow(a, 1.0f / 2.4f) - 0.055f, a * 12.92f, a <= 0.0031308f); }
inline float3 tf_decode_srgb(float3 v) { return select(pow((v + 0.055f) / 1.055f, 2.4f), v / 12.92f, v <= 0.04045f); }
inline float3 vw_display(constant VwSrc& s, constant VwU& u, float3 c) {
    float3 l = s.toLayer * vw_linear(s, c);
    return u.out.z > 0 ? vw_rolloff(l, s.hdr.z, u.out.x) : l;
}
// a LUT between the picture and what is seen
inline float3 vw_seen(constant VwU& u, texture3d<float> lut, float3 c) { return u.sel.z ? lut3(lut, c) : c; }
inline float vw_noise(uint2 p) { uint h = p.x * 1664525u + p.y * 22695477u + 1013904223u; h ^= h >> 15; h *= 2246822519u; h ^= h >> 13; uint g = h * 3266489917u; g ^= g >> 16; return (float(h & 0xffff) + float(g & 0xffff)) / 65535.0f - 1.0f; }
inline float vw_lum(constant VwSrc& s, texture2d<float> t, int2 p) { return dot(t.read(uint2(clamp(p, int2(0), int2(s.size.xy) - 1))).rgb, s.luma.xyz); }
// largest Sobel magnitude (code values per source pixel) under this target pixel
inline float vw_focus(constant VwSrc& s, texture2d<float> t, float2 c) {
    int2 k = clamp(int2(ceil(s.size.zw - 0.01f)), 1, 3); float e = 0;
    for (int j = 0; j < k.y; j++) for (int i = 0; i < k.x; i++) {
        int2 p = int2(floor(c + ((float2(i, j) + 0.5f) / float2(k) - 0.5f) * s.size.zw)); float v[9];
        for (int n = 0; n < 9; n++) v[n] = vw_lum(s, t, p + int2(n % 3 - 1, n / 3 - 1));
        float2 g = float2(v[2] + 2 * v[5] + v[8] - v[0] - 2 * v[3] - v[6], v[6] + 2 * v[7] + v[8] - v[0] - 2 * v[1] - v[2]);
        e = max(e, length(g) * 0.125f);
    }
    return e;
}
// static 45° stripes, 6 points period: 1 = light, 0 = dark
inline float vw_stripe(float2 p, float dir, float pt) { float v = abs(fract((p.x + dir * p.y) / (6.0f * pt * 1.41421f)) - 0.5f) * 6.0f * pt; return smoothstep(1.5f * pt - 0.5f, 1.5f * pt + 0.5f, v); }

// tables of 128 points, one for each channel
inline float3 vw_table(device const float4* t, float3 x) {
    float3 p = saturate(x) * 127.0f, b = min(floor(p), 126.0f), f = p - b; uint3 i = uint3(b);
    return float3(mix(t[i.x].r, t[i.x + 1].r, f.x), mix(t[i.y].g, t[i.y + 1].g, f.y), mix(t[i.z].b, t[i.z + 1].b, f.z));
}
// d: on, lowest code and span; light of the window -> light of the display (3 rows) and back (3); code of a light at squares (128); light of a code (128); lights as codes of sRGB
inline float3 vw_video(device const float4* d, float3 lin) {
    float3 l = float3(dot(d[1].xyz, lin), dot(d[2].xyz, lin), dot(d[3].xyz, lin));
    float3 code = vw_table(d + 7, sqrt(saturate(vw_encode(l)))) * d[0].z + d[0].y;
    l = tf_decode_srgb(vw_table(d + 135, code));
    return float3(dot(d[4].xyz, l), dot(d[5].xyz, l), dot(d[6].xyz, l));
}
// the split is soft (a shader of its own: the one of every frame knows nothing of it)
constant bool VW_SOFT [[function_constant(0)]];
// one picture in all of its channels on a display without video levels, with whatever lies over it: what is seen nearly always has a shader of its own too, which
// knows nothing of a second picture (a third quicker, the same picture)
constant bool VW_ONE [[function_constant(1)]];
// the channel that is shown: v are the code values of the picture, q what is seen of them
inline float3 vw_channel(constant VwSrc& s, constant VwU& u, float3 v, float3 q, float alpha) {
    switch (u.sel.x) {
        case 1: return vw_display(s, u, float3(q.r));
        case 2: return vw_display(s, u, float3(q.g));
        case 3: return vw_display(s, u, float3(q.b));
        case 4: return vw_display(s, u, float3(u.sel.z ? dot(q, s.luma.xyz) : dot(v, s.luma.xyz)));
        case 5: return vw_display(s, u, float3(alpha));
        case 6: { float mx = max3(q.r, q.g, q.b), mn = min3(q.r, q.g, q.b); return vw_display(s, u, float3(mx > 1e-4f ? saturate((mx - mn) / mx) : 0.0f)); }
        default: return vw_display(s, u, q);
    }
}
fragment float4 vw_fs(VwV in [[stage_in]], constant VwU& u [[buffer(0)]], device const float4* levels [[buffer(1)]], texture2d<float> ta [[texture(0)]], texture2d<float> tb [[texture(1)]], texture2d<float> raw [[texture(2)]], texture2d<float> rawB [[texture(3)]], texture3d<float> monitor [[texture(4)]]) {
    float2 px = in.pos.xy; uint mode = VW_ONE ? uint(VW_CMP_NONE) : u.sel.y; bool second = false; float edge = 0, far = 1; // how far past a soft split
    float4 r = mode == VW_CMP_SIDE && px.x >= u.split.x ? u.rect2 : u.rect;
    float2 in0 = px - r.xy, e0 = in0 + 0.5f, e1 = r.zw - in0 + 0.5f; float cov = saturate(e0.x) * saturate(e0.y) * saturate(e1.x) * saturate(e1.y);
    if (cov <= 0.0f) discard_fragment();
    if (mode == VW_CMP_SIDE) second = px.x >= u.split.x;
    else if (mode == VW_CMP_WIPE) { float d = dot(px - u.split.xy, u.target.zw); second = d > 0; edge = u.split.w > 0 ? saturate(u.split.w + 0.5f - abs(d)) : 0.0f; if (VW_SOFT) far = abs(d) / u.split.z; }
    else if (mode == VW_CMP_CHECKER) { uint2 q = uint2(in0 / u.cmp.y); second = ((q.x + q.y) & 1) != 0; }
    float4 c = second ? vw_fetch(u.b, tb, px) : vw_fetch(u.a, ta, px);
    float alpha = c.a;
    constant VwSrc& s = second ? u.b : u.a;
    float3 v = c.rgb;                                              // code values of the picture being shown (premultiplied over black)
    float y = dot(v, s.luma.xyz);
    float3 q = vw_seen(u, monitor, v);                             // what is seen of them; zones, zebras, warnings and focus are of v
    float3 lin = VW_ONE ? vw_display(s, u, q) : vw_channel(s, u, v, q, alpha);
    if (u.misc.y > 0 && u.sel.x == 0 && alpha < 1.0f) { uint2 q = uint2(in0 / (8.0f * u.cmp.w)); lin += (1 - alpha) * (((q.x + q.y) & 1) != 0 ? 0.16f : 0.07f); }
    if (VW_SOFT && far < 1.0f) { // the other picture, as much of it as there is this near to the line
        constant VwSrc& t = second ? u.a : u.b; float4 w = second ? vw_fetch(u.a, ta, px) : vw_fetch(u.b, tb, px);
        lin = tf_decode_srgb(mix(vw_encode(max(vw_channel(t, u, w.rgb, vw_seen(u, monitor, w.rgb), w.a), 0.0f)), vw_encode(max(lin, 0.0f)), smoothstep(-1.0f, 1.0f, far)));
    }
    if (mode == VW_CMP_DIFF) {
        float3 d = abs(vw_encode(max(vw_display(u.a, u, vw_seen(u, monitor, vw_fetch(u.a, ta, px).rgb)), 0.0f)) - vw_encode(max(vw_display(u.b, u, vw_seen(u, monitor, vw_fetch(u.b, tb, px).rgb)), 0.0f))) * u.cmp.x;
        lin = tf_decode_srgb(d);
    } else if (mode == VW_CMP_MIX) lin = tf_decode_srgb(mix(vw_encode(max(lin, 0.0f)), vw_encode(max(vw_display(u.b, u, vw_seen(u, monitor, vw_fetch(u.b, tb, px).rgb)), 0.0f)), u.cmp.z));
    else if (mode == VW_CMP_MATTE && u.cmp.z < 0) lin = mix(lin, float3(0.75f, 0.02f, 0.03f) * (0.35f + 0.65f * saturate(dot(lin, float3(0.2126f, 0.7152f, 0.0722f)) * 1.6f)), saturate(vw_fetch(u.b, tb, px).r) * -u.cmp.z); // red, brighter where the picture is
    else if (mode == VW_CMP_MATTE) lin = mix(tf_decode_srgb(vw_encode(max(vw_display(s, u, float3(u.sel.z ? dot(q, s.luma.xyz) : y)), 0.0f)) * u.cmp.z), lin, saturate(vw_fetch(u.b, tb, px).r));
    int zones = int(u.misc.z);
    if (zones > 0) {
        float k = u.misc.w > 0 ? dot(vw_linear(s, v), s.lumaLin.xyz) : y; float3 g = vw_display(s, u, float3(y));
        for (int i = 0; i < zones; i++) if (k >= u.zone[i].lim.x && k < u.zone[i].lim.y) { if (u.zone[i].rgb.w < 0.5f) g = u.zone[i].rgb.rgb; break; }
        lin = g;
    }
    if (u.peak.w > 0 && u.peak2.x > 0) lin = mix(lin, float3(dot(lin, float3(0.2290f, 0.6917f, 0.0793f))), u.peak2.x);
    if (u.warn.w > 0) {
        if (u.warn.z > 0) {
            float3 l = vw_linear(s, v), g = u.gamut * l;
            if (min3(g.r, g.g, g.b) < -1e-3f * max(1.0f, max3(l.r, l.g, l.b))) { uint2 q = uint2(in0 / (2.0f * u.cmp.w)); lin = float3(((q.x + q.y) & 1) != 0 ? 0.1170f : 0.2159f); }   // #606060 / #808080
        }
        if (u.warn.y > 0 && max3(v.r, v.g, v.b) <= u.warn.y) lin = float3(0.03f, 0.18f, 1.0f);
        if (u.warn.x > 0 && max3(v.r, v.g, v.b) >= u.warn.x) lin = float3(1.0f, 0.06f, 0.04f);
        if (u.warn.w < 0.5f && (any(v < -u.warn.w) || any(v > 1.0f + u.warn.w))) lin = float3(0.85f, 0.04f, 0.85f);
    }
    if (u.zebra.z > 0 && abs(y - u.zebra.y) <= u.zebra.z) lin = float3(0.8879f) * vw_stripe(px, -1.0f, u.cmp.w);
    if (u.zebra.x > 0 && y >= u.zebra.x) lin = float3(0.8879f) * vw_stripe(px, 1.0f, u.cmp.w);
    if (u.peak.w > 0) { float2 f = in0 / r.zw; float d = second ? vw_focus(u.b, rawB, f * u.b.size.xy) : vw_focus(u.a, raw, f * u.a.size.xy); lin = mix(lin, u.peak.rgb, step(u.peak.w, d)); }
    if (u.misc.x > 0) { float2 m0 = in0 - u.mask.xy * r.zw + 0.5f, m1 = u.mask.zw * r.zw - in0 + 0.5f; lin *= 1 - u.misc.x * (1 - saturate(m0.x) * saturate(m0.y) * saturate(m1.x) * saturate(m1.y)); }
    lin = mix(lin, float3(0.8879f), edge);
    if (!VW_ONE && levels[0].x > 0) lin = vw_video(levels, lin);
    float3 o = vw_encode(lin);
    if (u.out.w > 0) o = saturate(o + vw_noise(uint2(px)) * u.out.y);
    return float4(o * cov, cov);
}

// ----------------------------------------------------------------------- separable Lanczos-3 reduction with per-pixel weights from the CPU
struct VwScale { int4 a; };   // taps, vertical, target length along the axis, -
// 32 neighbouring results share their source line: every texel is read once, not once per tap
kernel void vw_scale_line(texture2d<float, access::read> src [[texture(0)]], texture2d<float, access::write> dst [[texture(1)]], constant VwScale& u [[buffer(0)]], device const int* first [[buffer(1)]], device const float* weight [[buffer(2)]],
                          threadgroup half4* line [[threadgroup(0)]], uint2 group [[threadgroup_position_in_grid]], uint t [[thread_index_in_threadgroup]]) {
    bool vert = u.a.y != 0; int total = u.a.z, i0 = int(group.x) * 32, i1 = min(i0 + 31, total - 1), n = u.a.x, base = first[i0], len = first[i1] + n - base, lim = int(vert ? src.get_height() : src.get_width()) - 1;
    for (int k = int(t); k < len; k += 32) { uint q = uint(clamp(base + k, 0, lim)); line[k] = half4(src.read(vert ? uint2(group.y, q) : uint2(q, group.y))); }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    int i = i0 + int(t); if (i > i1) return;
    threadgroup const half4* l = line + (first[i] - base); device const float* w = weight + i * n;
    float4 s = float4(0); half4 lo = half4(65504.0h), hi = half4(-65504.0h);
    for (int k = 0; k < n; k++) { float g = w[k]; half4 c = l[k]; s += float4(c) * g; if (g > 0.0f) { lo = min(lo, c); hi = max(hi, c); } }   // main lobe: ringing may not leave its range
    dst.write(clamp(s, float4(lo), float4(hi)), vert ? uint2(group.y, uint(i)) : uint2(uint(i), group.y));
}
// the same for reductions whose lines do not fit into threadgroup memory
kernel void vw_scale(texture2d<float, access::read> src [[texture(0)]], texture2d<float, access::write> dst [[texture(1)]], constant VwScale& u [[buffer(0)]], device const int* first [[buffer(1)]], device const float* weight [[buffer(2)]], uint2 p [[thread_position_in_grid]]) {
    bool vert = u.a.y != 0; uint i = vert ? p.y : p.x; int n = u.a.x, f = first[i], lim = int(vert ? src.get_height() : src.get_width()) - 1;
    float4 s = float4(0), lo = float4(1e9f), hi = float4(-1e9f); device const float* w = weight + i * uint(n);
    for (int k = 0; k < n; k++) {
        float g = w[k]; if (g == 0.0f) continue;
        int q = clamp(f + k, 0, lim); float4 c = src.read(vert ? uint2(p.x, uint(q)) : uint2(uint(q), p.y)); s += c * g;
        if (g > 0.0f) { lo = min(lo, c); hi = max(hi, c); }      // main lobe: ringing may not leave its range
    }
    dst.write(clamp(s, lo, hi), p);
}
// ----------------------------------------------------------------------- pixel probe: centre texel and box average
kernel void vw_probe(texture2d<float, access::read> src [[texture(0)]], constant int4& u [[buffer(0)]], device float4* o [[buffer(1)]], uint i [[thread_position_in_grid]]) {
    if (i > 0) return; int2 n = int2(src.get_width(), src.get_height()), c = clamp(u.xy, int2(0), n - 1);
    float4 s = float4(0); float w = 0; for (int y = -u.z; y <= u.z; y++) for (int x = -u.z; x <= u.z; x++) { int2 p = c + int2(x, y); if (all(p >= 0) && all(p < n)) { s += src.read(uint2(p)); w += 1; } }
    o[0] = src.read(uint2(c)); o[1] = s / w;
}
// ----------------------------------------------------------------------- a picture through a LUT (scopes)
kernel void vw_lut(texture2d<float, access::read> src [[texture(0)]], texture2d<float, access::write> dst [[texture(1)]], texture3d<float> lut [[texture(2)]], uint2 p [[thread_position_in_grid]]) {
    if (p.x >= dst.get_width() || p.y >= dst.get_height()) return;
    float4 c = src.read(p); dst.write(float4(lut3(lut, c.rgb), c.a), p);
}
