#include <metal_stdlib>
using namespace metal;
// Layers of four channels each lie behind each other: [layer][y][x]. A weight is a matrix from four channels to four, [layer out][place of 3 x 3][layer in].
struct U { uint w, h, in, out, bend; };
kernel void conv(device const half4* a [[buffer(0)]], device half4* b [[buffer(1)]], device const half4x4* k [[buffer(2)]], constant U& u [[buffer(3)]], device const half4* off [[buffer(4)]], uint2 g [[thread_position_in_grid]]) {
    uint o = g.y / u.h;
    int2 p = int2(g.x, g.y - o * u.h);
    half4 s = off[o];
    device const half4x4* m = k + o * 9 * u.in;
    uint area = u.w * u.h;
    for (int j = -1; j <= 1; j++) {
        for (int i = -1; i <= 1; i++, m += u.in) {
            int2 q = p + int2(i, j);
            // (beyond the border there is nothing)
            if (q.x < 0 || q.y < 0 || q.x >= int(u.w) || q.y >= int(u.h)) continue;
            uint at = uint(q.y) * u.w + uint(q.x);
            for (uint l = 0; l < u.in; l++) s += m[l] * a[at + l * area];
        }
    }
    b[o * area + uint(p.y) * u.w + uint(p.x)] = u.bend ? max(s, 0.0h) : s;
}
// half as wide and high: the mean of four
kernel void less(device const half4* a [[buffer(0)]], device half4* b [[buffer(1)]], constant U& u [[buffer(3)]], uint2 g [[thread_position_in_grid]]) {
    uint hh = u.h / 2, hw = u.w / 2, o = g.y / hh, y = g.y - o * hh;
    device const half4* p = a + o * u.w * u.h + y * 2 * u.w + g.x * 2;
    b[o * hw * hh + y * hw + g.x] = (p[0] + p[1] + p[u.w] + p[u.w + 1]) * 0.25h;
}
// twice as wide and high, and what was there before it became small
kernel void more(device const half4* a [[buffer(0)]], device const half4* c [[buffer(2)]], device half4* b [[buffer(1)]], constant U& u [[buffer(3)]], uint2 g [[thread_position_in_grid]]) {
    uint o = g.y / u.h, y = g.y - o * u.h, at = o * u.w * u.h + y * u.w + g.x;
    b[at] = a[o * (u.w / 2) * (u.h / 2) + (y / 2) * (u.w / 2) + g.x / 2] + c[at];
}
// what was there before, added
kernel void sum(device half4* a [[buffer(0)]], device const half4* c [[buffer(2)]], constant U& u [[buffer(3)]], uint2 g [[thread_position_in_grid]]) {
    uint at = g.y * u.w + g.x;
    a[at] += c[at];
}
