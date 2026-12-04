// Dense optical flow: coarse-to-fine inverse search on 8x8 patches (stride 4), densified by photometric agreement, candidate propagation across
// motion boundaries, edge-aware smoothing. Flow is in pixels of the level it is stored at. Pictures are single-channel luma codes.
struct FlowU { float4 a; /* has coarse, iterations, search range, - */ };
inline float lum(texture2d<float> t, float2 p, float2 is) { return t.sample(sLin, p * is, level(0)).r; }

// Smallest zero-mean patch difference wins among candidates, then Gauss-Newton with the (constant) template Hessian. One SIMD group works on
// one patch, every thread on two of its 64 pixels, so nothing spills to memory and even tiny levels finish quickly.
kernel void fl_patch(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], texture2d<float> coarse [[texture(6)]], constant FlowU& u [[buffer(0)]],
                     uint2 g [[threadgroup_position_in_grid]], uint li [[thread_index_in_threadgroup]], uint lane [[thread_index_in_simdgroup]]) {
    float2 sz = tsize(A), is = 1.0f / sz, org = float2(g) * 4 - 1.5f; // centre of the first pixel of the patch
    int2 mx = int2(sz) - 1, bp = int2(g) * 4 - 2; uint2 xy = uint2((li * 2) & 7, (li * 2) >> 3); int2 q0 = bp + int2(xy), q1 = q0 + int2(1, 0);
    #define RD(p) A.read(uint2(clamp(p, int2(0), mx))).r
    float c0 = RD(q0), c1 = RD(q1); float2 T = float2(c0, c1);
    float2 gx = float2(c1 - RD(q0 - int2(1, 0)), RD(q1 + int2(1, 0)) - c0) * 0.5f, gy = float2(RD(q0 + int2(0, 1)) - RD(q0 - int2(0, 1)), RD(q1 + int2(0, 1)) - RD(q1 - int2(0, 1))) * 0.5f;
    float3 mean = simd_sum(float3(T.x + T.y, gx.x + gx.y, gy.x + gy.y)) / 64; T -= mean.x; gx -= mean.y; gy -= mean.z;
    // textureless patches keep their prediction
    float3 H = simd_sum(float3(dot(gx, gx), dot(gx, gy), dot(gy, gy))) + float3(2e-3f, 0, 2e-3f); float det = H.x * H.z - H.y * H.y;
    float2 p0 = org + float2(xy), ctr = org + 3.5f, best = float2(0); float cost = 1e9f;
    bool has = u.a.x > 0.5f; const int N = 13; int nc = has ? N + 1 : 1; float2 cis = 1.0f / tsize(coarse);
    // the motion predicted here and around; thin things are a texel wide in the coarser level. Every thread looks up one of them for all
    const float2 off[N] = {float2(0), float2(8, 0), float2(-8, 0), float2(0, 8), float2(0, -8), float2(2, 0), float2(-2, 0), float2(0, 2), float2(0, -2), float2(4, 0), float2(-4, 0), float2(0, 4), float2(0, -4)};
    const float2 seen = has ? coarse.sample(sLin, (ctr + off[min(lane, uint(N - 1))]) * 0.5f * cis, level(0)).rg * 2 : float2(0);
    for (int c = 0; c < nc; c++) {
        float2 f = has && c < N ? simd_shuffle(seen, ushort(c)) : float2(0);
        float2 v = float2(lum(B, p0 + f, is), lum(B, p0 + f + float2(1, 0), is)); float m = simd_sum(v.x + v.y) / 64; float2 d = v - m - T; float e = simd_sum(dot(d, d));
        e += c == 0 ? 0.0f : 64 * 2e-6f * (c == N ? 3 : 1); // prefer the plain prediction when nothing distinguishes the candidates
        if (e < cost) { cost = e; best = f; }
    }
    // nothing predicted fits: what moves by more than its width left no trace in coarser levels. Look for it here
    if (u.a.z > 0 && cost > 64 * 4e-4f) {
        int R = int(u.a.z); float2 at = best, from = best; float least = cost * 0.4f;
        for (int y = -R / 2; y <= R / 2; y++) for (int x = -R; x <= R; x++) {
            float2 f = from + float2(x, y); float2 v = float2(lum(B, p0 + f, is), lum(B, p0 + f + float2(1, 0), is)); float m = simd_sum(v.x + v.y) / 64; float2 d = v - m - T;
            float e = simd_sum(dot(d, d)) + 64 * 1e-6f * length(float2(x, y)); if (e < least) { least = e; at = f; }
        }
        if (least < cost * 0.4f) { cost = least; best = at; }
    }
    float2 f = best, init = best; float prev = cost; int it = int(u.a.y);
    for (int k = 0; k < it; k++) {
        float2 v = float2(lum(B, p0 + f, is), lum(B, p0 + f + float2(1, 0), is)); float m = simd_sum(v.x + v.y) / 64; float2 d = v - m - T;
        float3 s = simd_sum(float3(dot(gx, d), dot(gy, d), dot(d, d)));
        if (s.z < prev * 1.0001f) { best = f; cost = s.z; prev = s.z; } else if (k > 1) break;
        float2 du = float2(H.z * s.x - H.y * s.y, H.x * s.y - H.y * s.x) / det; f -= du; if (length(f - init) > 6.0f || dot(du, du) < 1e-5f) break;
    }
    if (li == 0) o.write(float4(best, cost / 64, 0), g);
}
kernel void fl_dense(texture2d<float, access::write> o [[texture(0)]], texture2d<float> P [[texture(4)]], texture2d<float> A [[texture(5)]], texture2d<float> B [[texture(6)]], uint2 g [[thread_position_in_grid]]) {
    float2 is = 1.0f / tsize(A), p = float2(g) + 0.5f; int2 pm = int2(P.get_width(), P.get_height()) - 1; float a = A.read(g).r; float2 s = float2(0); float ws = 0;
    // patches whose 8x8 support contains this pixel (centres at 4i + 2)
    float2 pc = (p - 2) * 0.25f; int2 b = int2(floor(pc));
    for (int j = 0; j <= 1; j++) for (int i = 0; i <= 1; i++) {
        int2 q = b + int2(i, j); float2 fr = abs(pc - float2(q)); float4 v = P.read(uint2(clamp(q, int2(0), pm)));
        float d = lum(B, p + v.xy, is) - a, w = max((1 - fr.x) * (1 - fr.y), 0.05f) / (d * d + v.z * 0.5f + 2e-5f); s += v.xy * w; ws += w;
    }
    o.write(float4(s / ws, 0, 0), g);
}
// Each pixel may adopt a neighbour's motion when that explains its surroundings clearly better (keeps motion boundaries on image edges).
kernel void fl_pick(texture2d<float, access::write> o [[texture(0)]], texture2d<float> F [[texture(4)]], texture2d<float> A [[texture(5)]], texture2d<float> B [[texture(6)]], constant FlowU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 is = 1.0f / tsize(A), p = float2(g) + 0.5f; int2 m = int2(A.get_width(), A.get_height()) - 1; const int R = 3;
    float a[9]; for (int k = 0; k < 9; k++) a[k] = A.read(uint2(clamp(int2(g) + int2(k % 3 - 1, k / 3 - 1), int2(0), m))).r;
    const int2 off[9] = {int2(0), int2(R, 0), int2(-R, 0), int2(0, R), int2(0, -R), int2(R, R), int2(-R, R), int2(R, -R), int2(-R, -R)};
    float2 best = float2(0); float cost = 1e9f;
    for (int c = 0; c < 9; c++) {
        float2 f = F.read(uint2(clamp(int2(g) + off[c], int2(0), m))).rg; float e = 0;
        for (int k = 0; k < 9; k++) e += min(abs(lum(B, p + float2(k % 3 - 1, k / 3 - 1) + f, is) - a[k]), 0.15f) * (k == 4 ? 2.0f : 1.0f);
        if (c) e = e * 1.15f + 0.02f;
        if (e < cost) { cost = e; best = f; }
    }
    o.write(float4(best, 0, 0), g);
}
kernel void fl_smooth(texture2d<float, access::write> o [[texture(0)]], texture2d<float> F [[texture(4)]], texture2d<float> A [[texture(5)]], constant FlowU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    int2 m = int2(A.get_width(), A.get_height()) - 1; float a = A.read(g).r; float2 f = F.read(g).rg, s = float2(0); float ws = 0, tol = 1 / (2 * pow(0.6f + 0.06f * length(f), 2.0f));
    for (int j = -2; j <= 2; j++) for (int i = -2; i <= 2; i++) {
        uint2 q = uint2(clamp(int2(g) + int2(i, j) * int(u.a.x), int2(0), m)); float2 v = F.read(q).rg, d = v - f; float l = A.read(q).r - a;
        float w = exp(-l * l * 300.0f - dot(d, d) * tol - float(i * i + j * j) * 0.12f); s += v * w; ws += w;
    }
    o.write(float4(s / ws, 0, 0), g);
}
// a place (middle and half size) that is elsewhere, larger or smaller in the other picture: all of it moves like that, its surroundings ever less
struct KnownU { float4 p; float4 q; };
kernel void fl_known(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant KnownU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 sz = float2(o.get_width(), o.get_height()), at = (float2(g) + 0.5f) / sz, d = at - u.p.xy; const float r = length(d / max(u.p.zw, 1e-3f));
    o.write(float4((u.q.xy - u.p.xy + d * (u.q.zw / max(u.p.zw, 1e-3f) - 1)) * sz * sstep(3.2f, 1.6f, r), 0, 0), g);
}
// luma of a decoded frame for matching (first plane of Y'CbCr pictures, weighted RGB otherwise), in raster orientation
kernel void fl_luma(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], constant float4& w [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()); float2 q = u.xy + p * u.zw, d = u.zw / float2(o.get_width(), o.get_height()) * 0.25f; float s = 0;
    for (int j = -1; j <= 1; j += 2) for (int i = -1; i <= 1; i += 2) s += dot(t.sample(sLin, q + d * float2(i, j), level(0)).rgb, w.rgb);
    o.write(float4(s * 0.25f * w.a), g);
}

// ---- intermediate flow for frame interpolation: forward splatting with photometric depth test
struct SplatU { float4 a; /* t, w, h, direction (0: A->B, 1: B->A) */ };
kernel void fl_clear(device atomic_uint* z [[buffer(3)]], constant float4& u [[buffer(0)]], uint i [[thread_position_in_grid]]) { atomic_store_explicit(&z[i], 0xffffffffu, memory_order_relaxed); }
kernel void fl_splat(texture2d<float> F [[texture(4)]], texture2d<float> R [[texture(5)]], texture2d<float> A [[texture(6)]], texture2d<float> B [[texture(7)]], constant SplatU& u [[buffer(0)]], device atomic_uint* z [[buffer(3)]], uint2 g [[thread_position_in_grid]]) {
    float2 sz = tsize(A), is = 1.0f / sz, p = float2(g) + 0.5f; float2 f = F.read(g).rg;
    float dir = u.a.w, t = dir < 0.5f ? u.a.x : 1 - u.a.x; float2 q = p + f * t;
    float c = abs(lum(B, p + f, is) - A.read(g).r); float2 back = R.sample(sLin, (p + f) * is, level(0)).rg; float cons = length(f + back) / (1 + 0.05f * length(f));
    // occluded (inconsistent) motion loses against anything consistent; among consistent ones the better match wins, then the faster (usually nearer) one
    uint cost = uint(clamp(c * 450 + min(cons, 8.0f) * 100 + 12 - min(length(f) * 0.1f, 12.0f), 0.0f, 1022.0f));
    uint id = (g.y * uint(sz.x) + g.x) * 2 + (dir > 0.5f ? 1 : 0); uint key = (cost << 22) | (id & 0x3fffffu);
    int2 b = int2(floor(q - 0.5f));
    for (int j = 0; j <= 1; j++) for (int i = 0; i <= 1; i++) { int2 w = b + int2(i, j); if (w.x < 0 || w.y < 0 || w.x >= int(sz.x) || w.y >= int(sz.y)) continue; atomic_fetch_min_explicit(&z[w.y * int(sz.x) + w.x], key, memory_order_relaxed); }
}
// rg = motion A->B through this pixel at time t, b = validity
kernel void fl_resolve(texture2d<float, access::write> o [[texture(0)]], texture2d<float> F [[texture(4)]], texture2d<float> R [[texture(5)]], device atomic_uint* z [[buffer(3)]], uint2 g [[thread_position_in_grid]]) {
    uint W = F.get_width(); uint k = atomic_load_explicit(&z[g.y * W + g.x], memory_order_relaxed);
    if (k == 0xffffffffu) { o.write(float4(0), g); return; }
    uint id = k & 0x3fffffu, i = id >> 1; uint2 s = uint2(i % W, i / W); float2 f = (id & 1) ? -R.read(s).rg : F.read(s).rg; o.write(float4(f, 1, 0), g);
}
kernel void fl_fill_down(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) {
    uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float3 s = float3(0);
    for (uint k = 0; k < 4; k++) { float3 v = t.read(min(g * 2 + uint2(k & 1, k >> 1), m)).rgb; s += float3(v.rg, 1) * v.b; }
    o.write(s.z > 0 ? float4(s.xy / s.z, min(s.z, 1.0f), 0) : float4(0), g);
}
kernel void fl_fill_up(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> c [[texture(5)]], uint2 g [[thread_position_in_grid]]) {
    float4 v = t.read(g); if (v.b > 0) { o.write(v, g); return; }
    o.write(float4(c.sample(sLin, (float2(g) + 0.5f) * 0.5f / tsize(c), level(0)).rg, 1, 0), g);
}
// motion for a frame processor: smaller, of the pixels in the middle of its cell (a mean of two things moves as neither), in its own pixels
kernel void fl_hand(texture2d<float, access::write> o [[texture(0)]], texture2d<float> F [[texture(4)]], constant FlowU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 p = (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()) * tsize(F); const int2 m = int2(tsize(F)) - 1, q = int2(p); float2 v[5];
    v[0] = F.read(uint2(clamp(q, int2(0), m))).rg; v[1] = F.read(uint2(clamp(q + int2(1, 0), int2(0), m))).rg; v[2] = F.read(uint2(clamp(q - int2(1, 0), int2(0), m))).rg; v[3] = F.read(uint2(clamp(q + int2(0, 1), int2(0), m))).rg; v[4] = F.read(uint2(clamp(q - int2(0, 1), int2(0), m))).rg;
    // the one that is nearest to all others
    int best = 0; float least = 1e9f; for (int i = 0; i < 5; i++) { float s = 0; for (int j = 0; j < 5; j++) s += distance(v[i], v[j]); if (s < least) { least = s; best = i; } }
    o.write(float4(v[best] * u.a.xy, 0, 0), g);
}
// Where both frames show the same thing along the motion it stands as optical flow brings it there; everywhere else (what only one of them shows, what was not
// found) the picture of the processor stands. Upright pictures, straight code values.
kernel void fl_join(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], texture2d<float> m [[texture(6)]], texture2d<float> mid [[texture(7)]], texture2d<float> fl [[texture(8)]], constant FlowU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float t = u.a.x; const float2 sz = tsize(a), is = 1.0f / sz, bs = tsize(mid), r = (float2(g) + 0.5f) * is; const float3 W = float3(0.2126f, 0.7152f, 0.0722f);
    const float2 f0 = mid.sample(sLin, r, level(0)).rg / bs; float2 best = f0; float cost = 1e9f; const int2 q = int2(floor(r * bs - 0.5f)), mx = int2(bs) - 1;
    for (int k = 0; k < 5; k++) {
        const float2 f = k == 0 ? f0 : mid.read(uint2(clamp(q + int2((k - 1) & 1, (k - 1) >> 1), int2(0), mx))).rg / bs;
        const float e = abs(dot(a.sample(sLin, r - f * t, level(0)).rgb - b.sample(sLin, r + f * (1 - t), level(0)).rgb, W)) + (k ? 0.004f : 0.0f); if (e < cost) { cost = e; best = f; }
    }
    const float2 ra = r - best * t, rb = r + best * (1 - t); const float4 M = m.read(g); const bool in = all(ra > 0) && all(ra < 1) && all(rb > 0) && all(rb < 1);
    // how unlike the two are around here
    float e = 0; for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) { const float2 d = float2(i, j) * 1.5f * is; const float3 x = a.sample(sLin, ra + d, level(0)).rgb - b.sample(sLin, rb + d, level(0)).rgb; e += max(abs(x.r), max(abs(x.g), abs(x.b))); }
    const float w = in ? 1 - sstep(u.a.y, u.a.z, e / 9) : 0.0f;
    o.write(float4(mix(M.rgb, fl.read(g).rgb, w), 1), g);
}
// motion that comes back to where it began counts; the rest is hidden in the other picture and moves as what is around it
kernel void fl_there(texture2d<float, access::write> o [[texture(0)]], texture2d<float> F [[texture(4)]], texture2d<float> R [[texture(5)]], texture2d<float> A [[texture(6)]], texture2d<float> B [[texture(7)]], uint2 g [[thread_position_in_grid]]) {
    const float2 is = 1.0f / tsize(F), p = float2(g) + 0.5f, f = F.read(g).rg, q = p + f, back = R.sample(sLin, q * is, level(0)).rg; const bool in = all(q > 0) && all(q * is < 1);
    const float far = length(f + back), e = abs(lum(B, q, is) - A.read(g).r); o.write(float4(f, in && far < 1.0f + 0.05f * length(f) && e < 0.08f ? 1 : 0, 0), g);
}
