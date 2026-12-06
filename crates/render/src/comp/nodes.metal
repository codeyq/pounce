// ======================================================================= kernels of nodes that look around themselves (after comp.metal, more.metal)
// u0: what is drawn (x, y, width, height in frame pixels); for every input where its texture lies and what its picture is (x0, y0, x1, y1); then numbers
inline float4 kn_at(texture2d<float> t, constant float4* r, int2 q, int edge) { // a whole pixel of the frame
    float2 c = float2(q) + 0.5f; if (edge == 0 && (any(c < r[1].xy - 1) || any(c > r[1].zw + 1))) return float4(0); if (edge != 0) c = edge_of(c, r[1], edge);
    int2 k = int2(floor(c)) - int2(r[0].xy); if (any(k < 0) || k.x >= int(t.get_width()) || k.y >= int(t.get_height())) return float4(0); return t.read(uint2(k));
}
inline float4 kn_smp(texture2d<float> t, constant float4* r, float2 p, int edge) { // between pixels
    float2 c = edge != 0 ? edge_of(p, r[1], edge) : p; return t.sample(cZero, (c - r[0].xy) / r[0].zw, level(0));
}
#define KN1 texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], constant float4* u [[buffer(0)]], constant int* l [[buffer(2)]], uint2 g [[thread_position_in_grid]]
#define KN2 texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], constant float4* u [[buffer(0)]], constant int* l [[buffer(2)]], uint2 g [[thread_position_in_grid]]
// ---- what is read into the light of the graph, and out of it, by a pass of its own (u2 on and l: as `px_decode`, `px_encode`)
kernel void kn_decode(KN1) { o.write(finite4(px_decode(rd(a, g, u + 1), u + 2, l[0])), g); }
kernel void kn_encode(KN1) { o.write(finite4(px_encode(rd(a, g, u + 1), u + 2, l[0])), g); }
// ---- defocus: sums along rows (of several rows together where the disc is large), then a chord of the disc from each
kernel void kn_rows(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], constant float4* u [[buffer(0)]], constant int* l [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    int w = int(o.get_width()); float4 s = float4(0); for (int x = 0; x < w; x++) { s += kn_at(a, u + 1, int2(u[0].xy) + int2(x, int(g.y)), l[0]); o.write(s, uint2(x, g.y)); }
}
kernel void kn_fold(KN1) { float4 v = float4(0); for (int j = 0; j < l[1]; j++) v += kn_at(a, u + 1, int2(u[0].xy) + int2(int(g.x), int(g.y) * l[1] + j), l[0]); o.write(v / float(l[1]), g); } // l: edge, rows together
kernel void kn_sum(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], uint2 g [[thread_position_in_grid]]) { uint w = o.get_width(); float4 s = float4(0); for (uint x = 0; x < w; x++) { s += a.read(uint2(x, g.y)); o.write(s, uint2(x, g.y)); } }
inline float4 row_to(texture2d<float> t, int y, float x) { // the sum up to a place between pixels
    x = clamp(x, 0.0f, float(t.get_width())); int k = int(floor(x)); float f = x - float(k); float4 p = k > 0 ? t.read(uint2(k - 1, y)) : float4(0); if (f <= 0 || k >= int(t.get_width())) return p; return mix(p, t.read(uint2(k, y)), f);
}
inline float4 disc_mean(texture2d<float> t, float2 c, float r, float aspect, int rows) { // c: place in what the sums are of, in its pixels
    if (r <= 0.5f) { r = 0.5f; aspect = 1; } float s = float(rows); int y0 = int(floor((c.y - r) / s)), y1 = int(floor((c.y + r) / s)); float4 sum = float4(0); float w = 0;
    for (int y = y0; y <= y1; y++) {
        float dy = (float(y) + 0.5f) * s - c.y, hw = sqrt(max(r * r - dy * dy, 0.0f)) * aspect; if (hw <= 0) continue; w += 2 * hw; if (y < 0 || y >= int(t.get_height())) continue; sum += row_to(t, y, c.x + hw) - row_to(t, y, c.x - hw);
    }
    return w > 0 ? sum / w : float4(0);
}
kernel void kn_disc(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> m [[texture(5)]], texture2d<float> many [[texture(6)]], constant float4* u [[buffer(0)]], constant int* l [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    // u0: as ever, u1: where the sums lie, u2: radius, aspect; u3: where the amounts lie; l: amounts, rows together in `many`
    float r = u[2].x; if (l[0]) { int2 k = int2(g) + int2(u[0].xy) - int2(u[3].xy); bool in = all(k >= 0) && k.x < int(m.get_width()) && k.y < int(m.get_height()); r *= in ? saturate(m.read(uint2(k)).x) : 0.0f; }
    float2 c = float2(g) + 0.5f + u[0].xy - u[1].xy; bool large = l[1] > 1 && r > 16; o.write(finite4(large ? disc_mean(many, c, r, u[2].y, l[1]) : disc_mean(t, c, r, u[2].y, 1)), g);
}
// ---- ambient occlusion: of points of a disc about a pixel (a spiral that fills it evenly), what share stands nearer by up to four times what hides wholly
kernel void kn_ao(KN2) { // u5: radius px, depth that hides wholly, strength, output (1: the matte); u6: luma; l: channel of the depth
    const float2 p = float2(g) + 0.5f + u[0].xy; const float z = chan(kn_at(b, u + 3, int2(floor(p)), 1), u[6].xyz, l[0]); float occ = 0; const int N = 64;
    for (int k = 0; k < N; k++) {
        const float r = u[5].x * sqrt((float(k) + 0.5f) / float(N)), th = float(k) * 2.39996323f; const float2 q = p + r * float2(cos(th), sin(th));
        const float dz = z - chan(kn_at(b, u + 3, int2(floor(q)), 1), u[6].xyz, l[0]); occ += dz > 0 && dz < 4 * u[5].y ? min(dz / u[5].y, 1.0f) : 0.0f;
    }
    occ /= float(N); const float4 c = kn_at(a, u + 1, int2(floor(p)), 0);
    o.write(finite4(u[5].w > 0.5f ? float4(float3(1 - occ), 1) : float4(c.rgb * (1 - u[5].z * occ), c.a)), g);
}
// ---- along vectors
inline float2 vector_of(float4 v, float4 k, float limit) { float2 d = v.xy * k.xy; float n = length(d); return n > limit ? d * (limit / n) : d; }
kernel void kn_vector_blur(KN2) { // u5: what one is in px (x, y), limit, samples; u6: shutter, centre; l: edge
    float2 p = float2(g) + 0.5f + u[0].xy; float2 d = vector_of(kn_at(b, u + 3, int2(floor(p)), 0), u[5], u[5].z) * u[6].x; int n = int(u[5].w); float4 s = float4(0);
    for (int i = 0; i < n; i++) s += kn_smp(a, u + 1, p + d * ((float(i) + 0.5f) / float(n) - 0.5f + u[6].y * 0.5f), l[0]);
    o.write(finite4(s / float(n)), g);
}
kernel void kn_vector_warp(KN2) { // u5: what one is in px, limit; u6: cos, sin
    float2 p = float2(g) + 0.5f + u[0].xy, d = vector_of(kn_at(b, u + 3, int2(floor(p)), 0), u[5], u[5].z); d = float2(d.x * u[6].x - d.y * u[6].y, d.x * u[6].y + d.y * u[6].x); o.write(finite4(kn_smp(a, u + 1, p - d, l[0])), g);
}
// ---- weights, ranks, relief
kernel void kn_convolve(KN1) { // u3: columns, rows, 1 / divisor, offset; u4: step px, alpha too; then the weights, four to a row
    float2 p = float2(g) + 0.5f + u[0].xy; int w = int(u[3].x), h = int(u[3].y); float4 s = float4(0); bool whole = u[4].x == floor(u[4].x);
    for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) {
        int k = y * w + x; float c = u[5 + k / 4][k % 4]; if (c == 0) continue; float2 d = float2(x - w / 2, y - h / 2) * u[4].x; s += c * (whole ? kn_at(a, u + 1, int2(floor(p + d)), l[0]) : kn_smp(a, u + 1, p + d, l[0]));
    }
    s *= u[3].z; float4 m = kn_at(a, u + 1, int2(floor(p)), l[0]); float al = u[4].y > 0.5f ? saturate(s.a) : m.a; s.rgb += u[3].w * al; o.write(finite4(float4(s.rgb, al)), g);
}
inline int4 order_of(half4 v) { int4 b = int4(as_type<ushort4>(v)); return select(b, 0x8000 - b, b >= 0x8000); } // halves in order as whole numbers
// a tile of pixels that lie `step` apart looks at the same places: they are read once; the value in its place is found by halving what it lies between
// u3: radius px, rank 0..1, step px, disc; a tile of 64 threads has room for a window of 49 pixels, one of 256 for 17
#define RANK(NAME, TILE, FAR) \
[[max_total_threads_per_threadgroup(256)]] kernel void NAME(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], constant float4* u [[buffer(0)]], constant int* l [[buffer(2)]], uint2 tile [[threadgroup_position_in_grid]], uint2 at [[thread_position_in_threadgroup]]) { \
    constexpr int T = TILE, MOST = FAR, WIDE = T + 2 * MOST; threadgroup short4 v[WIDE * WIDE]; \
    int r = min(int(u[3].x), MOST), st = max(int(u[3].z), 1), w = T + 2 * r; int2 first = int2(tile / uint(st)) * T * st + int2(tile % uint(st)), q = first + int2(at) * st, home = int2(u[0].xy) + first; \
    for (int k = int(at.y) * T + int(at.x); k < w * w; k += T * T) v[k] = short4(order_of(half4(kn_at(a, u + 1, home + (int2(k % w, k / w) - r) * st, l[0])))); \
    threadgroup_barrier(mem_flags::mem_threadgroup); \
    if (any(q >= int2(o.get_width(), o.get_height()))) return; \
    short reach[2 * MOST + 1]; int n = 0; for (int y = -r; y <= r; y++) { int h = u[3].w > 0.5f ? int(floor(sqrt(float(r * r - y * y)) + 1e-3f)) : r; reach[y + r] = short(h); n += 2 * h + 1; } \
    int c = (int(at.y) + r) * w + int(at.x) + r, k = clamp(int(floor(u[3].y * float(n - 1) + 0.5f)), 0, n - 1); short4 lo = v[c], hi = v[c]; \
    for (int y = -r; y <= r; y++) { int h = reach[y + r], b = c + y * w; for (int x = b - h; x <= b + h; x++) { short4 s = v[x]; lo = min(lo, s); hi = max(hi, s); } } \
    short4 place = short4(short(k)); \
    while (any(lo < hi)) { \
        short4 mid = short4((int4(lo) + int4(hi)) >> 1), below = short4(0); for (int y = -r; y <= r; y++) { int h = reach[y + r], b = c + y * w; for (int x = b - h; x <= b + h; x++) below += select(short4(0), short4(1), v[x] <= mid); } \
        bool4 up = below <= place; lo = select(lo, min(mid + short4(1), hi), up && lo < hi); hi = select(mid, hi, up); \
    } \
    int4 b = int4(lo); b = select(b, 0x8000 - b, b < 0); o.write(float4(as_type<half4>(ushort4(b))), uint2(q)); \
}
RANK(kn_rank, 16, 8)
RANK(kn_rank_wide, 8, 24)
kernel void kn_bump(KN1) { // u3: height px, step px, ambient; u4: direction of the light; u5: luma; l: edge, channel, normals
    int2 c = int2(floor(float2(g) + 0.5f + u[0].xy)); int s = max(int(u[3].y), 1); float h[9];
    for (int y = 0; y < 3; y++) for (int x = 0; x < 3; x++) h[y * 3 + x] = chan(kn_at(a, u + 1, c + int2(x - 1, y - 1) * s, l[0]), u[5].xyz, l[1]);
    float gx = (h[2] + 2 * h[5] + h[8] - h[0] - 2 * h[3] - h[6]) / (8 * float(s)), gy = (h[6] + 2 * h[7] + h[8] - h[0] - 2 * h[1] - h[2]) / (8 * float(s)); float3 n = normalize(float3(-gx * u[3].x, gy * u[3].x, 1)); float4 m = kn_at(a, u + 1, c, l[0]);
    o.write(finite4(l[2] ? float4(n * m.a, m.a) : float4(m.rgb * (u[3].z + (1 - u[3].z) * max(dot(n, u[4].xyz), 0.0f)), m.a)), g);
}
kernel void kn_extend(KN1) { o.write(kn_at(a, u + 1, int2(g) + int2(u[0].xy), l[0]), g); }
// ---- arrays
kernel void kn_replicate(KN1) { // u3: copies; then for each: three rows of the way back, its share in the third number of the third row
    float2 p = float2(g) + 0.5f + u[0].xy; float4 r = float4(0); int n = int(u[3].x);
    for (int i = 0; i < n; i++) { constant float4* m = u + 4 + i * 2; float2 q = float2(dot(m[0].xyz, float3(p, 1)), dot(m[1].xyz, float3(p, 1))); if (any(q < u[2].xy - 1) || any(q > u[2].zw + 1)) continue; float4 f = kn_smp(a, u + 1, q, 0) * m[0].w; r = f + r * (1 - f.a); }
    o.write(finite4(r), g);
}
kernel void kn_halftone(KN1) { // u3: size, cos, sin; u4: middle; u5: luma, channel; u6: ink, u7: paper; u8 on: radii of tones (256 of them, four to a row); l: dot, paper, own
    float2 p = float2(g) + 0.5f + u[0].xy, q = turn(p - u[4].xy, u[3].yzyz), c = floor(q / u[3].x) + 0.5f, d = q - c * u[3].x, at = float2(c.x * u[3].y - c.y * u[3].z, c.x * u[3].z + c.y * u[3].y) * u[3].x + u[4].xy;
    float4 m = kn_smp(a, u + 1, at, 0); float y = saturate(chan(m, u[5].xyz, int(u[5].w))), t = 1 - y, f = t * 255; int k = min(int(f), 254); float s = u[3].x, r, sd;
    switch (l[0]) { case 0: r = mix(u[8 + k / 4][k % 4], u[8 + (k + 1) / 4][(k + 1) % 4], f - float(k)) * s; sd = length(d) - r; break; case 1: sd = max(abs(d.x), abs(d.y)) - s * 0.5f * sqrt(t); break; default: sd = abs(d.y) - s * 0.5f * t; }
    float cover = t <= 0 ? 0.0f : t >= 1 ? 1.0f : saturate(0.5f - sd), al = m.a; float4 ink = l[2] ? float4(straight(m), 1) : u[6], pap = l[1] ? u[7] : float4(0); o.write(finite4(mix(pap, ink, cover * ink.a) * al), g);
}
// ---- fields
kernel void kn_field(KN1) { // l: edge, what (1 upper, 2 lower, 3 swapped)
    int2 c = int2(floor(float2(g) + 0.5f + u[0].xy)); int odd = c.y & 1; float4 v; if (l[1] == 3) v = kn_at(a, u + 1, int2(c.x, c.y + (odd ? -1 : 1)), l[0]); else if (odd == l[1] - 1) v = kn_at(a, u + 1, c, l[0]);
    else { float4 x = kn_at(a, u + 1, int2(c.x, c.y - 1), l[0]), y = kn_at(a, u + 1, int2(c.x, c.y + 1), l[0]); bool up = float(c.y) - 1 >= u[2].y, down = float(c.y) + 1 < u[2].w; v = up && down ? (x + y) * 0.5f : up ? x : y; }
    o.write(v, g);
}
// ---- warps
kernel void kn_displace(KN2) { // u5: amount px, zero, limit; u6: centre, luma in u7; l: edge, channel x, channel y, radial
    float2 p = float2(g) + 0.5f + u[0].xy; float4 m = kn_at(b, u + 3, int2(floor(p)), 0); float2 v = float2(chan(m, u[7].xyz, l[1]), chan(m, u[7].xyz, l[2])) - u[5].z, d;
    if (l[3]) { float2 e = p - u[6].xy; float n = length(e); d = n > 1e-6f ? e / n * v.x * u[5].x : float2(0); } else d = v * u[5].xy;
    float n = length(d); if (n > u[5].w) d *= u[5].w / n; o.write(finite4(kn_smp(a, u + 1, p + d, l[0])), g);
}
inline float2 lens(float2 x, constant float4* u) { float r = dot(x, x), k = 1 + r * (u[4].x + r * (u[4].y + r * u[4].z)); return x * k + float2(2 * u[5].x * x.x * x.y + u[5].y * (r + 2 * x.x * x.x), u[5].x * (r + 2 * x.y * x.y) + 2 * u[5].y * x.x * x.y); }
kernel void kn_lens(KN1) { // u3: centre, length that is one, 1 / scale; u4: k1 k2 k3; u5: p1 p2; l: edge, distort
    float2 p = float2(g) + 0.5f + u[0].xy, x = (p - u[3].xy) / u[3].z * u[3].w, y;
    if (l[1]) { y = x; for (int i = 0; i < 24; i++) { float2 e = lens(y, u) - x, dx = (lens(y + float2(1e-3f, 0), u) - lens(y - float2(1e-3f, 0), u)) / 2e-3f, dy = (lens(y + float2(0, 1e-3f), u) - lens(y - float2(0, 1e-3f), u)) / 2e-3f; float det = dx.x * dy.y - dy.x * dx.y; if (abs(det) < 1e-6f) break; y -= float2(e.x * dy.y - dy.x * e.y, dx.x * e.y - e.x * dx.y) / det; if (dot(e, e) < 1e-13f) break; } } else y = lens(x, u);
    o.write(finite4(kn_smp(a, u + 1, u[3].xy + y * u[3].z, l[0])), g);
}
kernel void kn_polar(KN1) { // u3: centre, radius, rotation; u4: size of the frame; l: edge, back
    float2 p = float2(g) + 0.5f + u[0].xy, q; const float tau = 6.283185307f;
    if (l[1] == 0) { float t = p.x / u[4].x * tau + u[3].w, r = p.y / u[4].y * u[3].z; q = u[3].xy + r * float2(cos(t), sin(t)); }
    else { float2 v = p - u[3].xy; float t = (atan2(v.y, v.x) - u[3].w) / tau; t -= floor(t); q = float2(t * u[4].x, length(v) / u[3].z * u[4].y); if (q.y > u[4].y) { o.write(float4(0), g); return; } }
    o.write(finite4(kn_smp(a, u + 1, q, l[0])), g);
}
// where a point of the undistorted picture goes: through the points, smoothly (Catmull-Rom, straight on beyond the rim) or straight between them
inline float2 grid_point(constant float4* u, int2 n, int2 k) {
    int2 c = clamp(k, int2(0), n); constant float4* t = u + 5; auto at = [&](int x, int y) { int i = y * (n.x + 1) + x; float4 v = t[i / 2]; return i & 1 ? v.zw : v.xy; }; float2 v = at(c.x, c.y);
    if (k.x < 0) v += (v - at(min(c.x + 1, n.x), c.y)); if (k.x > n.x) v += (v - at(max(c.x - 1, 0), c.y)); if (k.y < 0) v += (at(c.x, c.y) - at(c.x, min(c.y + 1, n.y))); if (k.y > n.y) v += (at(c.x, c.y) - at(c.x, max(c.y - 1, 0))); return v;
}
inline float4 cr(float t) { return float4(t * (-0.5f + t * (1 - 0.5f * t)), 1 + t * t * (-2.5f + 1.5f * t), t * (0.5f + t * (2 - 1.5f * t)), t * t * (-0.5f + 0.5f * t)); }
inline float4 cr_d(float t) { return float4(-0.5f + t * (2 - 1.5f * t), t * (-5 + 4.5f * t), 0.5f + t * (4 - 4.5f * t), t * (-1 + 1.5f * t)); }
inline void grid_map(constant float4* u, int2 n, float2 s, int lin, thread float2& f, thread float2& fx, thread float2& fy) {
    int2 b = clamp(int2(floor(s)), int2(0), n - 1); float2 t = s - float2(b), c = clamp(t, 0.0f, 1.0f), over = t - c; float4 wx, wy, dx, dy; if (lin) { wx = float4(0, 1 - c.x, c.x, 0); wy = float4(0, 1 - c.y, c.y, 0); dx = dy = float4(0, -1, 1, 0); } else { wx = cr(c.x); wy = cr(c.y); dx = cr_d(c.x); dy = cr_d(c.y); }
    f = fx = fy = float2(0); for (int j = 0; j < 4; j++) for (int i = 0; i < 4; i++) { float2 q = grid_point(u, n, b + int2(i - 1, j - 1)); f += wx[i] * wy[j] * q; fx += dx[i] * wy[j] * q; fy += wx[i] * dy[j] * q; }
    f += fx * over.x + fy * over.y;
}
kernel void kn_grid(KN1) { // u3: columns, rows; u4: size of the frame; from u5: where the points are, px, two to a row; l: edge, straight
    float2 p = float2(g) + 0.5f + u[0].xy, s = p / u[4].xy * u[3].xy; int2 n = int2(u[3].xy); float2 f, fx, fy;
    for (int i = 0; i < 20; i++) { grid_map(u, n, s, l[1], f, fx, fy); float2 e = p - f; float det = fx.x * fy.y - fy.x * fx.y; if (abs(det) < 1e-6f) break; float2 d = float2(e.x * fy.y - fy.x * e.y, fx.x * e.y - e.x * fx.y) / det; d = clamp(d, -0.75f, 0.75f); s += d; if (dot(e, e) < 1e-5f) break; }
    o.write(finite4(kn_smp(a, u + 1, s / u[3].xy * u[4].xy, l[0])), g);
}
// ======================================================================= custom code (pixel_code.rs writes what stands between)
struct CX { float2 at; float2 size; float2 frame_px; float time; float frame; float3 luma; constant float4* u; float4 p0; float4 p1; float4 p2; };
inline float4 cx_at(texture2d<float> t, constant float4* r, thread const CX& w, float2 at) { return t.sample(cZero, (at * w.frame_px - r[0].xy) / r[0].zw, level(0)); }
template <typename T> inline T cx_div(T a, T b) { return select(a / select(b, T(1), b == T(0)), T(0), b == T(0)); }
template <typename T> inline T cx_mod(T a, T b) { T c = select(b, T(1), b == T(0)); return select(a - c * floor(a / c), T(0), b == T(0)); }
template <typename T> inline T cx_pow(T x, T y) {
    T m = pow(select(abs(x), T(1), x == T(0)), y); auto whole = y == floor(y); auto odd = floor(y * T(0.5f)) * T(2) != y; T n = select(T(0), select(m, -m, odd), whole); return select(select(m, n, x < T(0)), select(T(0), T(1), y == T(0)), x == T(0));
}
template <typename T> inline T cx_sin(T x) { return sin(x); }
template <typename T> inline T cx_cos(T x) { return cos(x); }
template <typename T> inline T cx_tan(T x) { return tan(x); }
template <typename T> inline T cx_asin(T x) { return asin(clamp(x, T(-1), T(1))); }
template <typename T> inline T cx_acos(T x) { return acos(clamp(x, T(-1), T(1))); }
template <typename T> inline T cx_atan(T x) { return atan(x); }
template <typename T> inline T cx_atan2(T y, T x) { auto n = (x == T(0)) & (y == T(0)); return select(atan2(y, select(x, T(1), n)), T(0), n); }
template <typename T> inline T cx_exp(T x) { return exp(min(x, T(80))); }
template <typename T> inline T cx_log(T x) { return log(max(x, T(1e-30f))); }
template <typename T> inline T cx_log2(T x) { return log2(max(x, T(1e-30f))); }
template <typename T> inline T cx_sqrt(T x) { return sqrt(max(x, T(0))); }
template <typename T> inline T cx_abs(T x) { return abs(x); }
template <typename T> inline T cx_sign(T x) { return sign(x); }
template <typename T> inline T cx_floor(T x) { return floor(x); }
template <typename T> inline T cx_ceil(T x) { return ceil(x); }
template <typename T> inline T cx_round(T x) { return floor(x + T(0.5f)); }
template <typename T> inline T cx_fract(T x) { return x - floor(x); }
template <typename T> inline T cx_min(T x, T y) { return min(x, y); }
template <typename T> inline T cx_max(T x, T y) { return max(x, y); }
template <typename T> inline T cx_clamp(T x, T a, T b) { return min(max(x, a), b); }
template <typename T> inline T cx_mix(T a, T b, T t) { return a + (b - a) * t; }
template <typename T> inline T cx_step(T a, T x) { return select(T(0), T(1), x >= a); }
template <typename T> inline T cx_smoothstep(T a, T b, T x) { auto same = a == b; T t = select(clamp((x - a) / select(b - a, T(1), same), T(0), T(1)), select(T(0), T(1), x >= a), same); return t * t * (T(3) - T(2) * t); }
template <typename T> inline T cx_normalize(T v) { float d = length(v); return d > 0 ? v / d : T(0); }
inline float cx_normalize(float v) { return sign(v); }
inline float cx_noise(float x, float y, float z) { return cnoise(float3(x, y, z)); }
inline float cx_rand(float x, float y, float z) { return float(cpcg3(uint3(int3(floor(float3(x, y, z))))).x >> 8) * (1.0f / 16777216.0f); }
inline float4 cx_straight(float4 a) { return float4(straight(a), a.a); }
