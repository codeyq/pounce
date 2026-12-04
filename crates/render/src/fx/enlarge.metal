// A picture with k times as many pixels along each side, without a model: along edges it is read along them, and what averaging it down again would not give back
// is put in (back projection). Straight code values; the fourth channel is carried along.
// ---- how the brightness changes around a texel: gx gx, gx gy, gy gy
kernel void en_slopes(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) {
    const int2 m = int2(t.get_width(), t.get_height()) - 1, q = int2(g); const float3 W = float3(0.2126f, 0.7152f, 0.0722f);
    #define EL(dx, dy) dot(t.read(uint2(clamp(q + int2(dx, dy), int2(0), m))).rgb, W)
    const float a = EL(-1, -1), b = EL(0, -1), c = EL(1, -1), d = EL(-1, 0), f = EL(1, 0), h = EL(-1, 1), i = EL(0, 1), j = EL(1, 1);
    const float x = (3 * (c - a) + 10 * (f - d) + 3 * (j - h)) / 32, y = (3 * (h - a) + 10 * (i - b) + 3 * (j - c)) / 32;
    o.write(float4(x * x, x * y, y * y, 0), g);
}
// windowed sinc of three lobes
inline float en_l3(float x) { x = abs(x); if (x < 1e-4f) return 1; if (x >= 3) return 0; const float p = M_PI_F * x; return 3 * sin(p) * sin(p / 3) / (p * p); }
struct EnU { float4 a; /* k, how much of the direction counts, gain, noise */ };
// ---- along the edges: the kernel is as wide as ever across them and longer along them
kernel void en_up(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> s [[texture(5)]], constant EnU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 p = (float2(g) + 0.5f) / u.a.x - 0.5f, b = floor(p), f = p - b; const int2 m = int2(t.get_width(), t.get_height()) - 1; const int2 i0 = int2(b);
    const float3 T = s.sample(sLin, (p + 0.5f) / tsize(s), level(0)).rgb; const float tr = T.x + T.z, df = T.x - T.z, root = sqrt(df * df + 4 * T.y * T.y), l1 = (tr + root) * 0.5f, l2 = max((tr - root) * 0.5f, 0.0f);
    // how much of an edge it is, and that there is something at all
    const float coh = (l1 + l2 > 1e-9f ? pow((l1 - l2) / (l1 + l2), 2) : 0.0f) * sstep(2e-4f, 2e-3f, l1) * u.a.y;
    const float an = 0.5f * atan2(2 * T.y, df); const float2 n = float2(cos(an), sin(an)), e = float2(-n.y, n.x); // n: across
    const float along = mix(1.0f, 0.5f, coh); float4 sum = float4(0); float ws = 0; float4 lo = float4(1e9f), hi = float4(-1e9f);
    for (int j = -2; j <= 3; j++) for (int i = -2; i <= 3; i++) {
        const float2 d = float2(i, j) - f; const float w = mix(en_l3(d.x) * en_l3(d.y), en_l3(dot(d, n)) * en_l3(dot(d, e) * along), coh); const float4 v = t.read(uint2(clamp(i0 + int2(i, j), int2(0), m)));
        sum += v * w; ws += w; if (i >= 0 && i <= 1 && j >= 0 && j <= 1) { lo = min(lo, v); hi = max(hi, v); }
    }
    // (rings: no further beyond the four texels around than a quarter of their range)
    const float4 over = (hi - lo) * 0.25f + 0.002f; o.write(clamp(sum / ws, lo - over, hi + over), g);
}
// ---- what is missing when the large picture is averaged down to the small one
kernel void en_miss(texture2d<float, access::write> o [[texture(0)]], texture2d<float> x [[texture(4)]], texture2d<float> t [[texture(5)]], texture2d<float> n [[texture(6)]], constant EnU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const uint k = uint(u.a.x); const uint2 m = uint2(x.get_width() - 1, x.get_height() - 1); float4 s = float4(0);
    for (uint j = 0; j < k; j++) for (uint i = 0; i < k; i++) s += x.read(min(g * k + uint2(i, j), m));
    float4 d = t.read(g) - s / float(k * k);
    // (what is as small as the noise of the picture is none of it)
    const float s0 = 1.5f * n.read(uint2(0)).r + u.a.w; d *= d * d / (d * d + s0 * s0 + 1e-10f);
    o.write(d, g);
}
kernel void en_back(texture2d<float, access::write> o [[texture(0)]], texture2d<float> x [[texture(4)]], texture2d<float> d [[texture(5)]], texture2d<float> t [[texture(6)]], constant EnU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 p = (float2(g) + 0.5f) / u.a.x; const float4 v = x.read(g) + catmull(d, p, 1.0f / tsize(d)) * u.a.z;
    const int2 m = int2(t.get_width(), t.get_height()) - 1, b = int2(floor(p - 0.5f)); float4 lo = float4(1e9f), hi = float4(-1e9f);
    for (int j = -1; j <= 2; j++) for (int i = -1; i <= 2; i++) { const float4 c = t.read(uint2(clamp(b + int2(i, j), int2(0), m))); lo = min(lo, c); hi = max(hi, c); }
    const float4 over = (hi - lo) * 0.35f + 0.002f; o.write(clamp(v, lo - over, hi + over), g);
}
// ---- crisper than it was: brightness alone, no further beyond what is around than a little
kernel void en_crisp(texture2d<float, access::write> o [[texture(0)]], texture2d<float> x [[texture(4)]], texture2d<float> l [[texture(5)]], constant EnU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float4 c = x.read(g); const float3 W = float3(0.2126f, 0.7152f, 0.0722f); const float d = dot(c.rgb - l.read(g).rgb, W); const int2 m = int2(x.get_width(), x.get_height()) - 1; const int r = max(int(u.a.x), 1); float lo = 1e9f, hi = -1e9f;
    for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) { const float y = dot(x.read(uint2(clamp(int2(g) + int2(i, j) * r, int2(0), m))).rgb, W); lo = min(lo, y); hi = max(hi, y); }
    const float y = dot(c.rgb, W), v = clamp(y + d * u.a.z, lo - (hi - lo) * 0.15f, hi + (hi - lo) * 0.15f); o.write(float4(c.rgb + (v - y), c.a), g);
}
// ---- a larger picture reduced to k times the small one (both sides by the same factor, from 1 to 4), and a tile of it laid into its place
struct EnTile { float4 a; /* where the tile begins in the large picture of the model, factor of the model over k */ float4 b; /* the part of the output that is this tile's: x0 y0 x1 y1 */ };
kernel void en_tile(texture2d<float, access::read_write> o [[texture(0)]], texture2d<float> x [[texture(4)]], constant EnTile& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 q = u.b.xy + float2(g) + 0.5f; if (any(q >= u.b.zw)) return;
    const float f = u.a.z; const float2 c = q * f - u.a.xy, lo = c - 0.5f * f, hi = c + 0.5f * f; const int2 m = int2(x.get_width(), x.get_height()) - 1; float4 s = float4(0); float ws = 0;
    for (int j = int(floor(lo.y)); j < int(ceil(hi.y)); j++) for (int i = int(floor(lo.x)); i < int(ceil(hi.x)); i++) {
        const float2 w = max(min(float2(i, j) + 1, hi) - max(float2(i, j), lo), 0.0f); s += x.read(uint2(clamp(int2(i, j), int2(0), m))) * (w.x * w.y); ws += w.x * w.y;
    }
    o.write(s / max(ws, 1e-6f), uint2(q));
}
kernel void en_mix(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], constant EnU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 x = a.read(g), y = b.read(g); o.write(float4(enc_encode(e, mix(enc_decode(e, x.rgb), enc_decode(e, y.rgb), u.a.z)), mix(x.a, y.a, u.a.z)), g);
}
kernel void en_cut(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant EnU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    o.write(float4(t.read(min(g + uint2(u.a.xy), uint2(t.get_width() - 1, t.get_height() - 1))).rgb, 1), g);
}
// ---- what a model made, where there are edges; elsewhere (texture, flat things) what was recorded, enlarged
kernel void en_edges(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], texture2d<float> s [[texture(6)]], constant EnU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float3 T = bspline(s, (float2(g) + 0.5f) / u.a.x, 1.0f / tsize(s)).rgb; const float tr = T.x + T.z, df = T.x - T.z, root = sqrt(df * df + 4 * T.y * T.y), l1 = (tr + root) * 0.5f, l2 = max((tr - root) * 0.5f, 0.0f);
    const float w = (l1 + l2 > 1e-9f ? pow((l1 - l2) / (l1 + l2), 2) : 0.0f) * sstep(4e-4f, 4e-3f, l1); o.write(mix(a.read(g), b.read(g), w), g);
}
