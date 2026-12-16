// Spatial noise reduction: multi-scale non-local means in an opponent space. Similarity is judged on patch features (smoothed luma and its
// gradient, an orthogonal summary of the 3x3 patch) relative to the noise expected at that brightness, so equal differences mean equal evidence.
constant int FC_R [[function_constant(0)]];       // search radius
constant bool FC_DIFF [[function_constant(1)]];   // coarse level: write only the change
constant bool FC_CORR [[function_constant(2)]];   // low frequencies were cleaned at the coarser level
constant bool FC_LUMA [[function_constant(3)]];
constant bool FC_CHROMA [[function_constant(4)]];
constant bool FC_ALPHA [[function_constant(6)]];  // premultiplied picture: work on straight colour, weighted by coverage
constant bool FC_FUSED [[function_constant(7)]];  // fused over time: of the noise that `amount` says, each pixel keeps 1 / √(1 + u.s.w · alpha) (alpha: its share of the u.s.w frames around it)
struct NrU { float4 s; /* luma, chroma: noise to take out in units of what there is; blend; frames around (FC_FUSED) */ };

inline float3 rgb2opp(float3 c) { return float3((c.r + c.g + c.b) / 3, (c.r - c.b) * 0.5f, (2 * c.g - c.r - c.b) * 0.25f); }
inline float3 opp2rgb(float3 o) { return float3(o.x + o.y - o.z * (2.0f / 3), o.x + o.z * (4.0f / 3), o.x - o.y - o.z * (2.0f / 3)); }
// code-value noise of a log or gamma picture: more in the shadows, less in the highlights
inline float noise_shade(float y) { return mix(1.35f, 0.8f, sstep(0.08f, 0.6f, y)); }

// Noise of 16x16 blocks, u.x pixels apart: what second differences see. They are taken over two pixels, as the noise of cameras is smooth from pixel to pixel.
// 0 = nothing to measure (clipped, empty)
kernel void nr_noise(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    int2 m = int2(t.get_width(), t.get_height()) - 1; float2 s = float2(0); int n = 0;
    for (int j = 0; j < 4; j++) for (int i = 0; i < 4; i++) {
        int2 p = int2(g) * int(u.x) + int2(i, j) * 4 + int2((j & 1) * 2, 0); float3 d = float3(0); bool flat_ = true;
        for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
            float4 v = t.read(uint2(clamp(p + int2(x, y) * 2, int2(0), m))); if (FC_ALPHA) { flat_ &= v.a > 0.99f; v.rgb /= max(v.a, 1e-3f); }
            d += rgb2opp(v.rgb) * (x == 0 ? 2.0f : -1.0f) * (y == 0 ? 2.0f : -1.0f);
        }
        if (flat_) { s += float2(abs(d.x), length(d.yz) * 0.7071f); n++; }
    }
    o.write(float4(n > 8 ? s / float(n) * (1.2533f / 6) : float2(0), 0, 0), g);
}
// what a share of the blocks stays below, by a histogram of sixteenths of octaves; one thread group for all blocks
constant int BINS = 224;
kernel void nr_level(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint i [[thread_index_in_threadgroup]], uint2 size [[threads_per_threadgroup]]) {
    threadgroup atomic_uint bins[2][BINS]; int w = t.get_width(), n = w * int(t.get_height()), step = int(size.x);
    for (int k = int(i); k < 2 * BINS; k += step) atomic_store_explicit(&bins[k / BINS][k % BINS], 0, memory_order_relaxed);
    threadgroup_barrier(mem_flags::mem_threadgroup);
    for (int k = int(i); k < n; k += step) {
        float2 v = t.read(uint2(k % w, k / w)).rg; if (v.x <= 1e-5f) continue; int2 b = int2(clamp((log2(max(v, 1e-5f)) + 15) * 16, 0.0f, float(BINS - 1)));
        atomic_fetch_add_explicit(&bins[0][b.x], 1, memory_order_relaxed); atomic_fetch_add_explicit(&bins[1][b.y], 1, memory_order_relaxed);
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (i != 0) return; float2 r = float2(0);
    for (int c = 0; c < 2; c++) {
        float all = 0, sum = 0; for (int b = 0; b < BINS; b++) all += float(atomic_load_explicit(&bins[c][b], memory_order_relaxed));
        if (all <= 0) break; float want = all * u.x;
        for (int b = 0; b < BINS; b++) { float k = float(atomic_load_explicit(&bins[c][b], memory_order_relaxed)); if (sum + k >= want && k > 0) { r[c] = exp2((float(b) + (want - sum) / k) / 16 - 15); break; } sum += k; }
    }
    o.write(float4(r, 0, 0), uint2(0));
}
constant int TG = 32, TMAX = 42;
constant float NR_UNIT = 64;   // codes are kept in these units: squares of differences relative to little noise would not fit into a half
kernel void nr_spatial(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> corr [[texture(5)]], texture2d<float> amount [[texture(6)]], constant NrU& u [[buffer(0)]],
                       uint2 g [[thread_position_in_grid]], uint2 lp [[thread_position_in_threadgroup]], uint2 gid [[threadgroup_position_in_grid]], uint li [[thread_index_in_threadgroup]]) {
    threadgroup half4 raw[TMAX * TMAX]; threadgroup half4 feat[TMAX * TMAX];
    const int A = FC_R + 1, S = TG + 2 * A; int2 org = int2(gid) * TG - A, mx = int2(t.get_width(), t.get_height()) - 1; float2 cs = 0.5f / float2(corr.get_width(), corr.get_height());
    for (int i = int(li); i < S * S; i += TG * TG) {
        int2 p = clamp(org + int2(i % S, i / S), int2(0), mx); float4 v = t.read(uint2(p)); float3 c = FC_ALPHA ? (v.a > 1e-3f ? v.rgb / v.a : float3(0)) : v.rgb;
        if (FC_CORR) c += corr.sample(sLin, (float2(p) + 0.5f) * cs, level(0)).rgb;
        raw[i] = half4(half3(rgb2opp(c) * NR_UNIT), FC_ALPHA ? half(v.a) : 1.0h);
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    for (int i = int(li); i < S * S; i += TG * TG) {
        int x = i % S, y = i / S; if (x == 0 || y == 0 || x == S - 1 || y == S - 1) continue;
        half a = raw[i - S - 1].x, b = raw[i - S].x, c = raw[i - S + 1].x, d = raw[i - 1].x, e = raw[i].x, f = raw[i + 1].x, h = raw[i + S - 1].x, k = raw[i + S].x, l = raw[i + S + 1].x;
        feat[i] = half4((a + c + h + l + 2 * (b + d + f + k) + 4 * e) * (1.0h / 16), (c + l - a - h + 2 * (f - d)) * (1.0h / 8), (h + l - a - c + 2 * (k - b)) * (1.0h / 8), 0);
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (g.x > uint(mx.x) || g.y > uint(mx.y)) return;
    int c = (int(lp.y) + A) * S + int(lp.x) + A; half3 p = raw[c].xyz, fp = feat[c].xyz;
    float sh = noise_shade(float(fp.x) / NR_UNIT) * (FC_FUSED ? rsqrt(1 + u.s.w * t.read(g).a) : 1.0f); float2 sg = u.s.xy * clamp(amount.read(uint2(0)).rg, 2e-4f, 0.06f) * (sh * NR_UNIT), iv = 1 / (max(sg, 5e-3f) * max(sg, 5e-3f));
    // each term has expectation ~1 for pure noise of the assumed strength (variances of the 3x3 filters: 0.14, 0.19)
    const half3 kf = half3(float3(0.40f / (2 * 0.1406f), 0.20f / (2 * 0.1875f), 0.20f / (2 * 0.1875f)) * iv.x); const half kr = half(0.20f * 0.5f * iv.x), kc = half(0.5f / 3.0f * iv.y);
    half3 acc = half3(0); half wy = 1, wc = 1;
    for (int dy = -FC_R; dy <= FC_R; dy++) for (int dx = -FC_R; dx <= FC_R; dx++) {
        if (dx == 0 && dy == 0) continue;
        int q = c + dy * S + dx; half3 f = feat[q].xyz - fp, r = raw[q].xyz - p; half cov = FC_ALPHA ? raw[q].w : 1.0h;
        half dY = dot(f * f, kf) + r.x * r.x * kr, dC = dot(r.yz, r.yz) * kc;
        if (FC_LUMA) { half a = cov * exp2(-2.3h * max(dY - 0.9h, 0.0h) - 0.72h * max(dC - 1.5h, 0.0h)); acc.x += a * r.x; wy += a; }
        if (FC_CHROMA) { half b = cov * exp2(-1.3h * max(dY - 1.2h, 0.0h) - 1.15h * max(dC - 0.9h, 0.0h)); acc.yz += b * r.yz; wc += b; }
    }
    float3 d = float3(float(acc.x / wy), float2(acc.yz / wc)) / NR_UNIT;
    if (FC_CORR) d += rgb2opp(corr.sample(sLin, (float2(g) + 0.5f) * cs, level(0)).rgb);
    float3 change = opp2rgb(d); float4 v = t.read(g); if (FC_DIFF) { o.write(float4(change, 1), g); return; }
    o.write(shown(float4(v.rgb + change * ((FC_ALPHA ? v.a : 1.0f) * u.s.z), v.a)), g);
}

// ---- motion-compensated temporal: the current picture averaged with warped neighbours where a small patch agrees with them
constant int FC_N [[function_constant(5)]];
struct NtU { float4 s; /* sigma luma, sigma chroma, luma on, chroma on */ float4 m; /* motion tolerance, flow texel per pixel xy, - */ };
inline float3 nb_smooth(texture2d<float> t, float2 p, float2 is) { // Catmull-Rom, five taps
    float2 b = floor(p - 0.5f) + 0.5f, f = p - b, w0 = f * (-0.5f + f * (1 - 0.5f * f)), w1 = 1 + f * f * (-2.5f + 1.5f * f), w2 = f * (0.5f + f * (2 - 1.5f * f)), w3 = f * f * (-0.5f + 0.5f * f), w12 = w1 + w2;
    float2 p0 = (b - 1) * is, p3 = (b + 2) * is, m = (b + w2 / w12) * is; float a = w12.x * w0.y, c = w0.x * w12.y, d = w12.x * w12.y, e = w3.x * w12.y, g = w12.x * w3.y;
    return (t.sample(sLin, float2(m.x, p0.y), level(0)).rgb * a + t.sample(sLin, float2(p0.x, m.y), level(0)).rgb * c + t.sample(sLin, m, level(0)).rgb * d + t.sample(sLin, float2(p3.x, m.y), level(0)).rgb * e + t.sample(sLin, float2(m.x, p3.y), level(0)).rgb * g) / (a + c + d + e + g);
}
kernel void nr_temporal(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], array<texture2d<float>, 6> nb [[texture(5)]], array<texture2d<float>, 6> fl [[texture(11)]], constant NtU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 is = 1.0f / tsize(t), p = float2(g) + 0.5f; float4 c0 = t.read(g); float3 c = rgb2opp(c0.rgb);
    const float2 off[4] = {float2(1.5f, 0.5f), float2(-0.5f, 1.5f), float2(-1.5f, -0.5f), float2(0.5f, -1.5f)}; // four 2x2 means around the pixel
    float3 cr[4]; float3 cm = c; for (int k = 0; k < 4; k++) { cr[k] = rgb2opp(t.sample(sLin, (p + off[k]) * is, level(0)).rgb); cm += cr[k]; }
    cm *= 0.2f; float sh = noise_shade(cm.x); float iy = 1 / pow(max(u.s.x, 1e-5f) * sh, 2.0f), ic = 1 / pow(max(u.s.y, 1e-5f) * sh, 2.0f);
    float3 acc = float3(0); float wy = 1, wc = 1;
    for (int n = 0; n < FC_N; n++) {
        float2 f = fl[n].sample(sLin, p * is, level(0)).rg * u.m.yz, q = p + f;
        if (any(q < 0) || any(q > tsize(t))) continue;
        float3 v = rgb2opp(nb_smooth(nb[n], q, is)), r = v - c, dm = v - c; float dy = 0, dc = 0;
        for (int k = 0; k < 4; k++) { float3 d = rgb2opp(nb[n].sample(sLin, (q + off[k]) * is, level(0)).rgb) - cr[k]; dm += d; dy += d.x * d.x; dc += dot(d.yz, d.yz); }
        dm *= 0.2f;
        // the mean difference of the patch reveals real change long before single pixels do (its noise is six times smaller);
        // both evidences have expectation 1/2 for pure noise of the assumed strength
        float ey = (dy * 0.25f + dm.x * dm.x * 3.0f) * iy / u.m.x, ec = (dc * 0.125f + dot(dm.yz, dm.yz) * 1.5f) * ic / u.m.x;
        float a = exp(-1.4f * max(ey - 1.2f, 0.0f) - 0.4f * max(ec - 1.6f, 0.0f)), b = exp(-1.2f * max(ec - 1.2f, 0.0f) - 0.6f * max(ey - 1.6f, 0.0f));
        acc += float3(a, b, b) * r; wy += a; wc += b;
    }
    float3 d = float3(acc.x / wy * u.s.z, acc.yz / wc * u.s.w);
    o.write(shown(float4(c0.rgb + opp2rgb(d), c0.a)), g);
}

// ---- noise as frames that follow each other have it: how far blocks of them are apart where their motion is taken out, in standard deviations of one. Of two frames
// beside it the nearer one counts (something may have come before the other). What is blotchy, or comes and goes with a codec, is seen here and not from pixel to pixel
kernel void nr_apart(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> a [[texture(5)]], texture2d<float> b [[texture(6)]], texture2d<float> fa [[texture(7)]], texture2d<float> fb [[texture(8)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 is = 1.0f / tsize(t); float2 s = float2(0), r = float2(0);
    for (int j = 0; j < 4; j++) for (int i = 0; i < 4; i++) {
        float2 p = min(float2(int2(g) * int(u.x) + int2(i, j) * 4) + 0.5f, tsize(t) - 0.5f); float3 c = rgb2opp(t.sample(sLin, p * is, level(0)).rgb);
        float3 d = abs(rgb2opp(nb_smooth(a, p + fa.sample(sLin, p * is, level(0)).rg * u.yz, is)) - c), e = abs(rgb2opp(nb_smooth(b, p + fb.sample(sLin, p * is, level(0)).rg * u.yz, is)) - c);
        s += float2(d.x, length(d.yz) * 0.7071f); r += float2(e.x, length(e.yz) * 0.7071f);
    }
    o.write(float4((s.x + s.y < r.x + r.y ? s : r) * (1.2533f * 0.7071f / 16), 0, 0), g);
}
kernel void nr_most(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], uint2 g [[thread_position_in_grid]]) { o.write(max(a.read(g), b.read(g)), g); }
// The same where texture cannot raise it: each of the two frames beside it at the pixel that its motion leads to, as it is (an interpolation would smooth the noise of the
// other frame, the more so the less sure the motion is: by 0.8 at noise of 3 %). What moves otherwise, or comes in front, is left to the flatter blocks
kernel void nr_still(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> a [[texture(5)]], texture2d<float> b [[texture(6)]], texture2d<float> fa [[texture(7)]], texture2d<float> fb [[texture(8)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 is = 1.0f / tsize(t); float2 s = float2(0); int2 mx = int2(t.get_width(), t.get_height()) - 1;
    for (int j = 0; j < 4; j++) for (int i = 0; i < 4; i++) {
        float2 p = min(float2(int2(g) * int(u.x) + int2(i, j) * 4) + 0.5f, tsize(t) - 0.5f); float3 c = rgb2opp(t.read(uint2(p)).rgb);
        int2 qa = clamp(int2(floor(p + fa.sample(sLin, p * is, level(0)).rg * u.yz)), int2(0), mx), qb = clamp(int2(floor(p + fb.sample(sLin, p * is, level(0)).rg * u.yz)), int2(0), mx);
        float3 d = abs(rgb2opp(a.read(uint2(qa)).rgb) - c), e = abs(rgb2opp(b.read(uint2(qb)).rgb) - c);
        s += float2(d.x, length(d.yz) * 0.7071f) + float2(e.x, length(e.yz) * 0.7071f);
    }
    o.write(float4(s * (1.2533f * 0.7071f / 32), 0, 0), g);
}
kernel void nr_least(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], uint2 g [[thread_position_in_grid]]) { o.write(min(a.read(g), b.read(g)), g); }
// What its own noise reduction is told (`a`: the noise of the frame as it is, `b`: as the frames around it have it, `c`: that of means of 4 x 4, `n`: the lesser of the first
// two): `n`, and up to a twentieth more where the frame says more than the frames around it, so that it has grain of its own, and the noise is even from pixel to pixel
// (means of 4 x 4 keep a quarter of it). Told `n` alone, it left noise in pictures with grain that both of the others took out: they take the grain for noise as well
kernel void nr_told(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], texture2d<float> c [[texture(6)]], texture2d<float> n [[texture(7)]], uint2 g [[thread_position_in_grid]]) {
    float2 f = max(n.read(g).rg, 1e-5f), grain = clamp((a.read(g).rg / max(b.read(g).rg, 1e-5f) - 1.02f) / 0.08f, 0.0f, 1.0f), even = 1 - clamp((c.read(g).rg / f * 4 - 1.2f) / 0.3f, 0.0f, 1.0f);
    o.write(float4(n.read(g).rg * (1 + 0.05f * grain * even), 0, 0), g);
}
// Means of u.x x u.x pixels: of noise that is even from pixel to pixel 1 / u.x of it is left in them, of what is blotchy more
kernel void nr_box(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    int m = int(u.x); float2 is = 1.0f / tsize(t); float4 c = float4(0);
    for (int j = 0; j < m / 2; j++) for (int i = 0; i < m / 2; i++) c += t.sample(sLin, (float2(int2(g) * m + int2(i, j) * 2) + 1) * is, level(0));
    o.write(c / float(m * m / 4), g);
}
