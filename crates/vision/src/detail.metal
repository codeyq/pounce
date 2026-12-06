#include <metal_stdlib>
using namespace metal;
constexpr sampler sLin(filter::linear, address::clamp_to_edge, coord::normalized);
inline float2 tsize(texture2d<float> t) { return float2(t.get_width(), t.get_height()); }
inline int2 inside(int2 p, int2 n) { p = select(p, -p - 1, p < 0); p = select(p, 2 * n - 1 - p, p >= n); return clamp(p, int2(0), n - 1); }
struct Tile { int2 at; int2 size; float4 how; /* softness in pixels, 1: an enlarged picture, share of the change - */ };
constant float UNIT = 4;
// what is slow: means of 16 x 16
kernel void dt_slow(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 is = 1.0f / tsize(t); float s = 0;
    for (int j = 0; j < 8; j++) for (int i = 0; i < 8; i++) s += t.sample(sLin, (float2(g) * 16 + float2(i, j) * 2 + 1) * is, level(0)).r;
    o.write(float4(s / 64), g);
}
// four pixels and what is told of them, for every place of a tile
kernel void dt_see(texture2d<float> t [[texture(0)]], texture2d<float> low [[texture(1)]], device half4* o [[buffer(0)]], constant Tile& u [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    int2 org = u.at + int2(g) * 2, n = int2(t.get_width(), t.get_height()); float lo = low.sample(sLin, (float2(clamp(org, int2(0), n - 1)) + 1) / 16 / tsize(low), level(0)).r; uint at = g.y * u.size.x + g.x; half4 v;
    for (int k = 0; k < 4; k++) v[k] = half((t.read(uint2(inside(org + int2(k & 1, k >> 1), n))).r - lo) * UNIT);
    o[at] = v; o[u.size.x * u.size.y + at] = half4(u.how.x * 0.25f, u.how.y, lo, 0);
}
struct Out { int2 at; int2 size; int2 border; };
kernel void dt_with(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(1)]], device const half4* b [[buffer(0)]], constant Out& u [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    int2 p = u.at + int2(g); if (p.x >= int(t.get_width()) || p.y >= int(t.get_height())) return;
    int2 q = int2(g) + u.border; uint at = uint(q.y / 2) * u.size.x + uint(q.x / 2);
    o.write(float4(max(t.read(uint2(p)).r + float(b[at][(q.y & 1) * 2 + (q.x & 1)]) / UNIT, 0.0f)), uint2(p));
}
