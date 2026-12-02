// Artistic looks. They paint on the finished picture (code values of a display); patterns lie on the frame and do not move, what decides is soft: noise that is
// a code value large changes what is painted by no more than that.
constant int FC_MODE [[function_constant(0)]];
constant int FC_EDGE [[function_constant(1)]];
static inline float3 art_rgb(float4 c) { return c.a > 1e-4f ? c.rgb / c.a : float3(0); }
// ---- emboss: how brightness changes towards a light
struct EmbU { float4 a; /* step px, strength, code of mid grey */ };
kernel void at_emboss(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant EmbU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(shown(s), g); return; } const float2 is = 1.0f / tsize(t), p = float2(g) + 0.5f;
    const float v = (dot(art_rgb(bilin(t, p - u.a.xy, is)), LUMA) - dot(art_rgb(bilin(t, p + u.a.xy, is)), LUMA)) * u.a.z;
    o.write(shown(float4((FC_MODE == 0 ? float3(saturate(u.a.w + v)) : clamp(s.rgb / s.a + v, 0.0f, 1.0f)) * s.a, s.a)), g);
}
// ---- prism: the picture again beside itself, once for every face, its colours apart
struct PrismU { float4 a; /* distance px, angle, faces, share of the middle */ float4 b; /* colour spread */ };
kernel void at_prism(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant PrismU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float2 sz = tsize(t), is = 1.0f / sz, p = float2(g) + 0.5f; const int n = int(u.a.z); float3 s = float3(0), a = float3(0);
    for (int i = 0; i < n; i++) {
        const float th = u.a.y + PI2 * float(i) / float(n); const float2 d = float2(cos(th), sin(th)) * u.a.x;
        for (int k = 0; k < 3; k++) { const float4 c = to_linear(e, t.sample(sLin, edge_map(p - d * (1 + u.b.x * float(k - 1)), sz, FC_EDGE) * is, level(0))); s[k] += c[k]; a[k] += c.a; }
    }
    const float4 own = to_linear(e, t.read(g)); const float m = u.a.w; const float3 al = a / float(n);
    o.write(shown(from_linear(e, float4(mix(s / float(n), own.rgb, m), mix(max3(al.r, al.g, al.b), own.a, m)))), g);
}
// ---- what a brush makes of a picture: the mean of those of eight directions in which it changes least (a Kuwahara filter with soft choices)
struct KuwU { float4 a; /* radius texels, 1/scale, -, - */ };
kernel void at_brush(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant KuwU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const int r = int(ceil(u.a.x)); const int2 m = int2(t.get_width(), t.get_height()) - 1; float4 sum[8]; float3 sq[8]; const float4 own = t.read(g);
    for (int k = 0; k < 8; k++) { sum[k] = float4(own.rgb, 1) * 0.125f; sq[k] = own.rgb * own.rgb * 0.125f; }
    for (int j = -r; j <= r; j++) for (int i = -r; i <= r; i++) {
        const float2 v = float2(i, j) / max(u.a.x, 0.5f); const float l2 = dot(v, v); if (l2 > 1 || (i == 0 && j == 0)) continue;
        const float3 c = t.read(uint2(clamp(int2(g) + int2(i, j), int2(0), m))).rgb; const float2 d = v / sqrt(l2); const float w = exp(-2.5f * l2);
        for (int k = 0; k < 8; k++) { const float th = float(k) * 0.78539816f; float x = max(dot(d, float2(cos(th), sin(th))), 0.0f); x *= x; x = x * x * w; if (x <= 1e-3f) continue; sum[k] += float4(c * x, x); sq[k] += c * c * x; }
    }
    float4 out = float4(0);
    for (int k = 0; k < 8; k++) { const float3 c = sum[k].rgb / sum[k].w, v = max(sq[k] / sum[k].w - c * c, 0.0f); const float s2 = v.r + v.g + v.b + 1.2e-3f; out += float4(c, 1) / (s2 * s2 * s2) * 1e-9f; }
    o.write(float4(out.rgb / out.w, own.a), g);
}
kernel void at_small(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const uint f = uint(u.x); const uint2 m = uint2(t.get_width(), t.get_height()) - 1; float4 s = float4(0); for (uint j = 0; j < f; j++) for (uint i = 0; i < f; i++) s += t.read(min(g * f + uint2(i, j), m));
    s /= float(f * f); o.write(float4(art_rgb(s), s.a), g);
}
// how strong an edge is, 0..1: a step of brightness of 1 is 1 whatever the width (b: the picture blurred by it)
static inline float edge_at_(texture2d<float> b, float2 p, float gain) {
    const float2 is = 1.0f / tsize(b); float v[9]; for (int k = 0; k < 9; k++) v[k] = dot(art_rgb(b.sample(sLin, (p + float2(k % 3 - 1, k / 3 - 1)) * is, level(0))), LUMA);
    const float gx = (3 * (v[2] + v[8] - v[0] - v[6]) + 10 * (v[5] - v[3])) / 32, gy = (3 * (v[6] + v[8] - v[0] - v[2]) + 10 * (v[7] - v[1])) / 32; return sqrt(gx * gx + gy * gy) * gain;
}
// ---- pencil: lines where the picture has edges, hatching where it is dark. Lines of the hatching are as wide as the tone, whatever the size of the preview
struct PencilU { float4 color; float4 paper; float4 a; /* gain, lines, shading, spacing px */ float4 b; /* angle cos sin, 1080 px per px, - */ };
// share of an interval of `aa` around x that lines of width w cover, one a unit: exact, so that lines finer than a pixel are the tone that they make
static inline float hatched(float x, float w) { const float k = floor(x); return k * w + min(x - k, w); }
static inline float hatch(float x, float w, float aa) { w = saturate(w); return (hatched(x + 0.5f * aa, w) - hatched(x - 0.5f * aa, w)) / aa; }
kernel void at_pencil(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> b [[texture(5)]], texture2d<float> w [[texture(6)]], constant PencilU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(shown(s), g); return; } const float2 p = float2(g) + 0.5f;
    const float line = sstep(0.05f, 0.35f, edge_at_(b, p, u.a.x)) * u.a.y, tone = 1 - saturate(dot(art_rgb(w.sample(sLin, p / tsize(w), level(0))), LUMA));
    const float2 q = p / u.a.w + 0.25f * (float2(vnoise(p * u.b.z * 0.021f, 3u), vnoise(p * u.b.z * 0.021f, 5u)) - 0.5f), n = float2(-u.b.y, u.b.x); const float aa = max(1.0f / u.a.w, 0.06f); float h = 0;
    const float2 n2 = float2(n.x * 0.70710678f - n.y * 0.70710678f, (n.x + n.y) * 0.70710678f), n3 = float2(-n.y, n.x);
    h = 1 - (1 - hatch(dot(q, n), 0.9f * sstep(0.12f, 0.95f, tone), aa)) * (1 - hatch(dot(q, n2) + 0.31f, 0.8f * sstep(0.42f, 1.1f, tone), aa)) * (1 - hatch(dot(q, n3) + 0.17f, 0.8f * sstep(0.62f, 1.2f, tone), aa));
    const float k = 1 - (1 - line) * (1 - saturate(1.4f * u.a.z) * h) * (1 - 0.35f * u.a.z * tone * tone);
    o.write(shown(float4(mix(u.paper.rgb, u.color.rgb, saturate(k)) * s.a, s.a)), g);
}
// ---- watercolor: the brush, where its pigment gathers (edges, low places of the paper), and how it runs
struct WaterU { float4 a; /* 1/scale, dark edges, bleeding px, paper */ float4 b; /* saturation, 1080 px per px, seed, gain of the edge */ };
static inline float3 pigment(float3 c, float d) { return saturate(c - (c - c * c) * (d - 1)); } // what more or less of a pigment does to its colour on white
kernel void at_water(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> b [[texture(5)]], constant WaterU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(shown(s), g); return; } const float2 p = float2(g) + 0.5f, q = p * u.b.y; const uint S = uint(u.b.z);
    const float2 run = float2(gnoise3(float3(q * 0.011f, 0.5f), S + 1u) + 0.5f * gnoise3(float3(q * 0.034f, 1.5f), S + 2u), gnoise3(float3(q * 0.011f, 2.5f), S + 3u) + 0.5f * gnoise3(float3(q * 0.034f, 3.5f), S + 4u)) * u.a.z;
    const float2 r = (p + run) * u.a.x, is = 1.0f / tsize(b); const float3 c = b.sample(sLin, r * is, level(0)).rgb; float3 gx = float3(0), gy = float3(0);
    for (int k = -1; k <= 1; k += 2) { gx += b.sample(sLin, (r + float2(k, 0)) * is, level(0)).rgb * float(k); gy += b.sample(sLin, (r + float2(0, k)) * is, level(0)).rgb * float(k); }
    const float ed = sstep(0.02f, 0.5f, length(float2(dot(abs(gx), float3(1.0f / 3)), dot(abs(gy), float3(1.0f / 3)))) * u.b.w);
    const float grainp = gnoise3(float3(q * 0.19f, 7.5f), S + 11u) + 0.6f * gnoise3(float3(q * 0.43f, 8.5f), S + 12u), flow = gnoise3(float3(q * 0.0052f, 9.5f), S + 13u);
    float3 v = pigment(c, 1 + 1.1f * u.a.y * ed + 0.55f * u.a.w * grainp + 0.7f * (u.a.z > 0 ? flow : 0.0f)); const float l = dot(v, LUMA); v = saturate(l + (v - l) * (1 + u.b.x));
    o.write(shown(float4(v * s.a, s.a)), g);
}
// ---- abstraction: the brush in a few soft tones with lines where they meet
struct AbsU { float4 a; /* 1/scale, levels, softness, lines */ float4 b; /* gain of the edge */ };
kernel void at_abstract(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> b [[texture(5)]], texture2d<float> w [[texture(6)]], constant AbsU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(shown(s), g); return; } const float2 p = float2(g) + 0.5f; const float3 c = max(u.a.x > 0.99f ? b.read(g).rgb : bspline(b, p * u.a.x, 1.0f / tsize(b)).rgb, 0.0f);
    const float y = dot(c, LUMA), x = y * u.a.y, k = floor(x), soft = max(u.a.z, 0.08f) * 0.5f, f = smoothstep(0.5f - soft, 0.5f + soft, x - k); const float q = (k + f) / u.a.y;
    float3 v = y > 1e-4f ? c * (q / y) : c; v *= 1 - u.a.w * sstep(0.06f, 0.3f, edge_at_(w, p, u.b.x));
    o.write(shown(float4(saturate(v) * s.a, s.a)), g);
}
// ---- halftone: dots as large as the tone, in light: from afar it is the picture. tab: how high the hills of the screen are that cover a share (0..64 of 64)
struct HalfU { float4 ink; /* linear */ float4 paper; /* linear */ float4 a; /* distance px, cos, sin, softness */ float4 b; /* distance in px of the timeline */ };
static inline float screen_of(float2 p, float s, float2 r, float2 o) { const float2 q = float2(p.x * r.x + p.y * r.y, p.y * r.x - p.x * r.y) / s * PI2 + o; return 0.5f + 0.25f * (cos(q.x) + cos(q.y)); }
// `full`: their distance in the pixels of the timeline, which says how soft a dot is drawn, whatever the size of the preview
static inline float covered(float want, float2 p, float s, float2 r, float2 o, float soft, float full, constant float* tab) {
    const float x = saturate(want) * 64; const int i = min(int(x), 63); const float th = mix(tab[i], tab[i + 1], x - float(i)), w = max(soft * 0.35f, 1.7f / max(full, 4.0f));
    const float d = max(saturate((screen_of(p, s, r, o) - th) / w + 0.5f) * saturate(want * 48), saturate((want - 1) * 48 + 1)); return mix(d, saturate(want), saturate((w - 0.35f) * 2));
}
kernel void at_half(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> b [[texture(5)]], constant HalfU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], constant float* tab [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(shown(s), g); return; } const float3 c = saturate(enc_decode(e, art_rgb(b.sample(sLin, (float2(g) + 0.5f) / tsize(b), level(0))))); float3 v;
    const float2 r0 = u.a.yz; float3 sum = float3(0); const int k2 = int(clamp(ceil(8.0f / u.a.x), 1.0f, 5.0f));
    // (dots of a few pixels are looked at in parts of them)
    for (int j = 0; j < k2; j++) for (int i = 0; i < k2; i++) {
    const float2 p = float2(g) + (float2(i, j) + 0.5f) / float(k2);
#define TURN(d) float2(r0.x * cos(d) - r0.y * sin(d), r0.y * cos(d) + r0.x * sin(d))
    if (FC_MODE == 0) { v = mix(u.paper.rgb, u.ink.rgb, covered(1 - dot(c, LUMA), p, u.a.x, r0, float2(0), u.a.w, u.b.x, tab)); }
    else if (FC_MODE == 1) {
        const float m = max3(c.r, c.g, c.b); const float3 k = m > 1e-4f ? 1 - c / m : float3(0);
        v = float3(1 - covered(k.r, p, u.a.x, TURN(-0.5236f), float2(0), u.a.w, u.b.x, tab), 1 - covered(k.g, p, u.a.x, TURN(0.5236f), float2(0), u.a.w, u.b.x, tab), 1 - covered(k.b, p, u.a.x, TURN(-0.7854f), float2(0), u.a.w, u.b.x, tab)) * (1 - covered(1 - m, p, u.a.x, r0, float2(0), u.a.w, u.b.x, tab));
    } else v = float3(covered(c.r, p, u.a.x, TURN(-0.2618f), float2(0), u.a.w, u.b.x, tab), covered(c.g, p, u.a.x, TURN(0.7854f), float2(0), u.a.w, u.b.x, tab), covered(c.b, p, u.a.x, TURN(0.2618f), float2(0), u.a.w, u.b.x, tab));
#undef TURN
    sum += v; }
    o.write(shown(float4(enc_encode(e, sum / float(k2 * k2)) * s.a, s.a)), g);
}
// ---- dither: two of the tones that there are take turns, as often as it takes to be the light between them
struct DitU { float4 a; /* levels, size px, strength, mono */ float4 b; };
static inline float bayer8(uint2 q) { uint v = 0; const uint x = q.x ^ q.y, y = q.y; for (int i = 0; i < 3; i++) v |= (((x >> i) & 1u) << (5 - 2 * i)) | (((y >> i) & 1u) << (4 - 2 * i)); return (float(v) + 0.5f) / 64; }
kernel void at_dither(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> b [[texture(5)]], constant DitU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(shown(s), g); return; } const float n = u.a.x - 1; const int k = int(clamp(ceil(5.0f / u.a.y), 1.0f, 8.0f)); float3 sum = float3(0); const float3 own = art_rgb(s);
    for (int j = 0; j < k; j++) for (int i = 0; i < k; i++) {
        const float2 cell = floor((float2(g) + (float2(i, j) + 0.5f) / float(k)) / u.a.y); float3 v = saturate(art_rgb(b.sample(sLin, (cell + 0.5f) * u.a.y / tsize(b), level(0)))); float3 l = max(enc_decode(e, v), 0.0f);
        if (u.a.w > 0.5f) { l = float3(dot(l, e.luma.rgb)); v = max(enc_encode(e, l), 0.0f); }
        const float th = FC_MODE == 0 ? bayer8(uint2(int2(cell) & 7)) : ign(cell + 0.5f);
        const float3 x = saturate(v) * n, f = min(floor(x), n - 1), lo = enc_decode(e, f / n), hi = enc_decode(e, (f + 1) / n), share = saturate((l - lo) / max(hi - lo, 1e-6f));
        sum += select(lo, hi, share > th);
    }
    float3 v = enc_encode(e, sum / float(k * k)); float3 from = own; if (u.a.w > 0.5f) from = enc_encode(e, float3(dot(max(enc_decode(e, own), 0.0f), e.luma.rgb)));
    o.write(shown(float4(mix(from, v, u.a.z) * s.a, s.a)), g);
}
