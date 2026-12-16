#include <metal_stdlib>
using namespace metal;
constexpr sampler sLin(filter::linear, address::clamp_to_edge, coord::normalized);
inline float3 opp(float3 c) { return float3((c.r + c.g + c.b) / 3, (c.r - c.b) * 0.5f, (2 * c.g - c.r - c.b) * 0.25f); }
inline float3 rgb(float3 o) { return float3(o.x + o.y - o.z * (2.0f / 3), o.x + o.z * (4.0f / 3), o.x - o.y - o.z * (2.0f / 3)); }
inline float2 tsize(texture2d<float> t) { return float2(t.get_width(), t.get_height()); }
inline float3 noise(texture2d<float> level) { float2 s = clamp(level.read(uint2(0)).rg, 1e-3f, 0.08f); s.y = max(s.y, 0.4f * s.x); return s.xyy; }
// Catmull-Rom, five taps
inline float3 sharp(texture2d<float> t, float2 p, float2 is) {
    float2 b = floor(p - 0.5f) + 0.5f, f = p - b, w0 = f * (-0.5f + f * (1 - 0.5f * f)), w1 = 1 + f * f * (-2.5f + 1.5f * f), w2 = f * (0.5f + f * (2 - 1.5f * f)), w3 = f * f * (-0.5f + 0.5f * f), w12 = w1 + w2;
    float2 p0 = (b - 1) * is, p3 = (b + 2) * is, m = (b + w2 / w12) * is; float a = w12.x * w0.y, c = w0.x * w12.y, d = w12.x * w12.y, e = w3.x * w12.y, g = w12.x * w3.y;
    return (t.sample(sLin, float2(m.x, p0.y), level(0)).rgb * a + t.sample(sLin, float2(p0.x, m.y), level(0)).rgb * c + t.sample(sLin, m, level(0)).rgb * d + t.sample(sLin, float2(p3.x, m.y), level(0)).rgb * e + t.sample(sLin, float2(m.x, p3.y), level(0)).rgb * g) / (a + c + d + e + g);
}
constant int N [[function_constant(0)]];
// The frame averaged with what flow brings to it of the frames around it, where a small patch is the same within the noise that there is; how much of them, in alpha.
// (Pounce's own noise reduction over time, nr_temporal, with the noise that was measured.)
kernel void fn_fuse(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(1)]], texture2d<float> lvl [[texture(2)]], array<texture2d<float>, 4> nb [[texture(3)]], array<texture2d<float>, 4> fl [[texture(7)]],
                    constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 is = 1.0f / tsize(t), p = float2(g) + 0.5f; float3 c0 = t.read(g).rgb, c = opp(c0), s = noise(lvl) * 1.9f;
    const float2 off[4] = {float2(1.5f, 0.5f), float2(-0.5f, 1.5f), float2(-1.5f, -0.5f), float2(0.5f, -1.5f)};
    float3 cr[4]; for (int k = 0; k < 4; k++) cr[k] = opp(t.sample(sLin, (p + off[k]) * is, level(0)).rgb);
    float iy = 1 / (s.x * s.x), ic = 1 / (s.y * s.y), w = 1; float3 acc = float3(0);
    for (int n = 0; n < N; n++) {
        float2 q = p + fl[n].sample(sLin, p * is, level(0)).rg * u.xy;
        if (any(q < 0) || any(q > tsize(t))) continue;
        float3 r = opp(sharp(nb[n], q, is)) - c, dm = r; float dy = 0, dc = 0;
        for (int k = 0; k < 4; k++) { float3 d = opp(nb[n].sample(sLin, (q + off[k]) * is, level(0)).rgb) - cr[k]; dm += d; dy += d.x * d.x; dc += dot(d.yz, d.yz); }
        dm *= 0.2f;
        float ey = (dy * 0.25f + dm.x * dm.x * 3.0f) * iy, ec = (dc * 0.125f + dot(dm.yz, dm.yz) * 1.5f) * ic;
        float a = exp(-1.2f * max(ey - 1.3f, 0.0f) - 0.8f * max(ec - 1.6f, 0.0f));
        acc += a * r; w += a;
    }
    o.write(float4(c0 + rgb(acc / w), N > 0 ? (w - 1) / float(N) : 0), g);
}
// what is slow: means of 16 x 16
kernel void fn_slow(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 is = 1.0f / tsize(t); float3 s = float3(0);
    for (int j = 0; j < 8; j++) for (int i = 0; i < 8; i++) s += t.sample(sLin, (float2(g) * 16 + float2(i, j) * 2 + 1) * is, level(0)).rgb;
    o.write(float4(s / 64, 1), g);
}
inline float3 slowly(texture2d<float> low, float2 p) { return low.sample(sLin, p / 16 / tsize(low), level(0)).rgb; }
struct Tile { int2 at; int2 size; /* left and top in pixels; places of four pixels */ };
inline int2 inside(int2 p, int2 n) { p = select(p, -p - 1, p < 0); p = select(p, 2 * n - 1 - p, p >= n); return clamp(p, int2(0), n - 1); }
// What the network sees of a tile, in widths of the noise and without what is slow: the frame, what it was averaged to, what Pounce's own noise reduction made of that, how
// much came from other frames, and how bright, how coloured and how noisy it is here: of colour no further from grey than a sky or skin. Told more, of balls of saturated
// colours, a red top, orange walls, it made what it found worse than both of the others did, by up to 3.7 dB (drawn balls) and 2.3 dB (photographs of others)
kernel void fn_see(texture2d<float> t [[texture(0)]], texture2d<float> f [[texture(1)]], texture2d<float> low [[texture(2)]], texture2d<float> lvl [[texture(3)]], texture2d<float> own [[texture(4)]], device half4* o [[buffer(0)]], constant Tile& u [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    int2 org = u.at + int2(g) * 2, n = int2(t.get_width(), t.get_height()); float3 s = 1 / noise(lvl), lo = opp(slowly(low, float2(clamp(org, int2(0), n - 1)) + 1)); uint area = u.size.x * u.size.y, at = g.y * u.size.x + g.x;
    float3 a[4], b[4], d[4]; half4 w;
    for (int k = 0; k < 4; k++) { uint2 p = uint2(inside(org + int2(k & 1, k >> 1), n)); float4 v = f.read(p); a[k] = clamp((opp(t.read(p).rgb) - lo) * s, -60, 60); b[k] = clamp((opp(v.rgb) - lo) * s, -60, 60); d[k] = clamp((opp(own.read(p).rgb) - lo) * s, -60, 60); w[k] = half(v.a); }
    for (int c = 0; c < 3; c++) { o[c * area + at] = half4(a[0][c], a[1][c], a[2][c], a[3][c]); o[(3 + c) * area + at] = half4(b[0][c], b[1][c], b[2][c], b[3][c]); o[(6 + c) * area + at] = half4(d[0][c], d[1][c], d[2][c], d[3][c]); }
    o[9 * area + at] = w; o[10 * area + at] = half4(float4(lo.x, clamp(4 * lo.yz, -0.6f, 0.6f), -0.25f * log2(s.x * 0.01f)));
}
// How much of its colour is to be believed. Of lines and letters, whose contrast is many times the noise from pixel to pixel, it makes colours that are not there: it has learned of
// light in front of a lens. How they step, over 25 places around it that lie on no row and column of their own, in widths of the noise
inline float coloured(texture2d<float> t, int2 g, float s) {
    int2 n = int2(t.get_width(), t.get_height()) - 2; float e = 0;
    for (int j = -2; j <= 2; j++) for (int i = -2; i <= 2; i++) {
        int2 p = clamp(g + int2(i * 2 + (j & 1), j * 2 + (i & 1)), int2(0), n);
        float y = opp(t.read(uint2(p)).rgb).x, a = y - opp(t.read(uint2(p + int2(1, 0))).rgb).x, b = y - opp(t.read(uint2(p + int2(0, 1))).rgb).x;
        e += a * a + b * b;
    }
    return 1 - smoothstep(12.0f, 20.0f, sqrt(e / 25) / s);
}
// what it found, taken out of what was made of the average. `amount`: how much of the way from the frame to that
struct Out { int2 at; int2 size; int2 border; float amount; float frames; };
// What it found is held to what the frames say of their noise. It learned of noise that a codec leaves blotchy, and takes away what is blotchy in a picture: where the
// noise is even from pixel to pixel, what is blotchy there is the picture's own, in every frame (the colour blocks of a photograph's compression on water, the grain of a
// door, a floor of tiles), and it made photographs worse than both of the others did, by up to 1.9 dB. So: over means of 4 x 4 (`COARSE`), what it makes may differ
// from the average of the frames by no more than the noise that the average keeps there (that of the frames over time, `coarse`, of which fusing kept 1 / (1 + n alpha));
// where it differs more, its change is taken to that share. The noise is even where means of 4 x 4 keep a quarter of what single pixels have (`fine`); a camera's
// demosaicing, which spreads the noise of every pixel over its neighbours (b_ml's footage before its codec: 0.6 of its own, 0.2 of each neighbour's), keeps 1.7
// quarters, and is held as even noise is; a codec's keeps 2.3 quarters (means of 3 x 3, as b_nr_third has it) to 9 (H.265 of the kit), and there neither the noise that
// it keeps from frame to frame nor the average under motion is known well enough: the hold goes above 1.9 quarters, and is gone at 2.3. Without frames around it
// there is no average, and nothing is held
// The same of single pixels where the photograph or the film stock has grain of its own, which every frame has and which is as fine as the noise: over the 4 x 4
// pixels around each, what comes out may lie from the average of the frames as far as the noise that the average keeps (its square, and a fifth more: 16 pixels
// do not say it better); what lies farther is taken back towards the average to that share of the squares (James and Stein, "Estimation with quadratic loss",
// Berkeley Symposium 1961: an estimate drawn so towards another is in the mean no worse than the one whose noise is known). `GRAIN`: how
// much more noise Pounce's own reduction is told there (`nr_told`)
constant float SINGLE = 1.2f, GRAIN = 0.05f;
kernel void fn_without(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(1)]], texture2d<float> f [[texture(2)]], texture2d<float> lvl [[texture(3)]],
                       texture2d<float> fz [[texture(4)]], texture2d<float> fine [[texture(5)]], texture2d<float> coarse [[texture(6)]], texture2d<float> told [[texture(7)]], device const half4* b [[buffer(0)]], constant Out& u [[buffer(1)]],
                       uint2 g [[thread_position_in_grid]]) {
    int2 p = u.at + int2(g); if (p.x >= int(t.get_width()) || p.y >= int(t.get_height())) return;
    int2 q = int2(g) + u.border; int k = (q.y & 1) * 2 + (q.x & 1); uint area = u.size.x * u.size.y, at = uint(q.y / 2) * u.size.x + uint(q.x / 2);
    float3 s = noise(lvl), n = float3(b[at][k], b[area + at][k], b[2 * area + at][k]) * s; float4 c = t.read(uint2(p)); n.yz *= coloured(f, p, s.x);
    float2 cn = clamp(coarse.read(uint2(0)).rg, 1e-5f, 0.08f), even = 1 - clamp((cn / clamp(fine.read(uint2(0)).rg, 1e-5f, 0.08f) * 4 - 1.9f) / 0.4f, 0.0f, 1.0f);
    if (u.frames > 0 && any(even > 0)) {
        // the 4 x 4 pixels around it (two by two places): what it changes there, and how far what it changes is from the average
        int2 s0 = (q - 1) / 2, x0 = u.at - u.border + s0 * 2; float2 is = 1.0f / tsize(t); float3 d = float3(0);
        for (int j = 0; j < 2; j++) for (int i = 0; i < 2; i++) {
            uint a2 = uint(s0.y + j) * u.size.x + uint(s0.x + i); half4 x = b[a2], y = b[area + a2], z = b[2 * area + a2];
            float2 w = (float2(x0 + int2(i, j) * 2) + 1) * is;
            d += opp(f.sample(sLin, w, level(0)).rgb) - opp(fz.sample(sLin, w, level(0)).rgb) - float3(x[0] + x[1] + x[2] + x[3], y[0] + y[1] + y[2] + y[3], z[0] + z[1] + z[2] + z[3]) * s * 0.25f;
        }
        d *= 0.25f;
        float2 kept = cn * rsqrt(1 + u.frames * fz.read(uint2(p)).a), far = float2(abs(d.x), length(d.yz) * 0.7071f);
        float2 share = mix(float2(1), min(float2(1), kept / max(far, 1e-7f)), even);
        n *= float3(share.x, share.y, share.y);
        // and of single pixels, where the picture has grain of its own and the noise is even (`told` is more than `fine`)
        float2 fn = clamp(fine.read(uint2(0)).rg, 1e-5f, 0.08f), grain = clamp((told.read(uint2(0)).rg / fn - 1) / GRAIN, 0.0f, 1.0f);
        if (any(grain > 0)) {
            int2 m = int2(t.get_width(), t.get_height()) - 1; float2 e = float2(0);
            for (int j = 0; j < 2; j++) for (int i = 0; i < 2; i++) {
                uint a2 = uint(s0.y + j) * u.size.x + uint(s0.x + i); half4 x = b[a2], y = b[area + a2], z = b[2 * area + a2];
                for (int l = 0; l < 4; l++) {
                    uint2 w = uint2(clamp(x0 + int2(i, j) * 2 + int2(l & 1, l >> 1), int2(0), m));
                    float3 v = opp(f.read(w).rgb) - opp(fz.read(w).rgb) - float3(x[l], y[l], z[l]) * s * share.xyy;
                    e += float2(v.x * v.x, dot(v.yz, v.yz) * 0.5f);
                }
            }
            float3 av = opp(fz.read(uint2(p)).rgb), fp = opp(f.read(uint2(p)).rgb); float2 k2 = fn * fn / (1 + u.frames * fz.read(uint2(p)).a);
            n = fp - mix(av, fp - n, mix(float2(1), min(float2(1), SINGLE * k2 / max(e / 16, 1e-12f)), grain).xyy);
        }
    }
    o.write(float4(mix(c.rgb, f.read(uint2(p)).rgb - rgb(n), u.amount), c.a), uint2(p));
}
