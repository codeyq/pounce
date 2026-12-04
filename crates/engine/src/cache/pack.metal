#include <metal_stdlib>
using namespace metal;
// Half float pictures, packed without loss. Tiles of 16 x 16 pixels; a tile is four quadrants of 8 x 8. Codes are the bits of the halves in an order
// that counts up with the value; red and blue count from green. The first pixel of a tile is kept as it is (`base`), all others as the difference
// from what the pixels left of and above them suggest, with as many bits as the largest difference of a quadrant and channel needs.
// table: one word per quadrant: bits of g, r, b, a (5 each), then 1 where the tile predicts with edges (the same in all four).
constant uint T = 16;
// shift: so many of the last bits of a half are not kept (0: every bit is); a value is rounded to the nearest that is left.
struct U { uint w, h, tiles_x, shift; };

static ushort4 code(ushort4 v, uint shift) {
    ushort4 m = select(v ^ ushort4(0x8000), ~v, (v & 0x8000) != 0);
    if (shift) m = ushort4(min(uint4(m) + (1u << (shift - 1)), uint4(0xffff)) >> shift);
    return ushort4(m.g, m.r - m.g, m.b - m.g, m.a);
}
static ushort4 uncode(ushort4 c, uint shift) {
    ushort4 m = ushort4(c.y + c.x, c.x, c.z + c.x, c.w) << shift;
    return select(~m, m ^ ushort4(0x8000), (m & 0x8000) != 0);
}
static ushort4 fold(ushort4 d) {
    short4 s = short4(d);
    return (d << 1) ^ ushort4(s >> 15);
}
static ushort4 unfold(ushort4 z) { return (z >> 1) ^ ushort4(-short4(z & 1)); }
// edges: the gradient where it lies between the neighbours, else the nearer of them; else their mean
static ushort4 predict(short4 a, short4 b, short4 c, bool edges) {
    if (!edges) return ushort4((int4(a) + int4(b)) >> 1);
    int4 x = int4(a), y = int4(b), z = int4(c);
    int4 lo = min(x, y), hi = max(x, y);
    return ushort4(select(select(x + y - z, hi, z <= lo), lo, z >= hi));
}
static ushort4 pixel(device const ushort4 *px, constant U &u, uint2 at) {
    at = min(at, uint2(u.w, u.h) - 1);
    return code(px[at.y * u.w + at.x], u.shift);
}
// differences of a tile from its prediction, zero for the first pixel
static void residuals(device const ushort4 *px, constant U &u, uint2 tile, bool edges, thread ushort4 *res) {
    ushort4 up[T];
    ushort4 left = 0, corner = 0;
    for (uint y = 0; y < T; y++) {
        for (uint x = 0; x < T; x++) {
            ushort4 v = pixel(px, u, tile * T + uint2(x, y));
            ushort4 p;
            if (x == 0 && y == 0) p = v;
            else if (y == 0) p = left;
            else if (x == 0) p = up[0];
            else p = predict(short4(left), short4(up[x]), short4(corner), edges);
            res[y * T + x] = fold(v - p);
            corner = up[x];
            up[x] = v;
            left = v;
        }
    }
}
static uint quadrant(uint x, uint y) { return (x >> 3) | (y >> 3) << 1; }
kernel void measure(device const ushort4 *px [[buffer(0)]], constant U &u [[buffer(1)]], device uint4 *table [[buffer(2)]],
                    device ushort4 *base [[buffer(3)]], uint2 tile [[thread_position_in_grid]]) {
    uint best = ~0u;
    uint4 words = 0;
    for (uint mode = 0; mode < 2; mode++) {
        ushort4 res[T * T];
        residuals(px, u, tile, mode == 1, res);
        ushort4 top[4] = {0, 0, 0, 0};
        for (uint y = 0; y < T; y++)
            for (uint x = 0; x < T; x++) top[quadrant(x, y)] |= res[y * T + x];
        uint cost = 0;
        uint4 t;
        for (uint q = 0; q < 4; q++) {
            uint4 bits = uint4(16 - clz(top[q]));
            cost += bits.x + bits.y + bits.z + bits.w;
            t[q] = bits.x | bits.y << 5 | bits.z << 10 | bits.w << 15 | mode << 20;
        }
        if (cost < best) { best = cost; words = t; }
    }
    uint i = tile.y * u.tiles_x + tile.x;
    table[i] = words;
    base[i] = pixel(px, u, tile * T);
}
static uint4 widths(uint t) { return uint4(t & 31, t >> 5 & 31, t >> 10 & 31, t >> 15 & 31); }
kernel void pack(device const ushort4 *px [[buffer(0)]], constant U &u [[buffer(1)]], device const uint4 *table [[buffer(2)]],
                 device const uint *offs [[buffer(3)]], device uint *out [[buffer(4)]], uint2 tile [[thread_position_in_grid]]) {
    uint i = tile.y * u.tiles_x + tile.x;
    uint4 t = table[i];
    ushort4 res[T * T];
    residuals(px, u, tile, (t[0] >> 20 & 1) != 0, res);
    device uint *at = out + offs[i];
    for (uint q = 0; q < 4; q++) {
        uint4 bits = widths(t[q]);
        uint2 o = uint2(q & 1, q >> 1) * 8;
        for (uint c = 0; c < 4; c++) {
            uint b = bits[c];
            if (b == 0) continue;
            ulong acc = 0;
            uint n = 0;
            for (uint k = 0; k < 64; k++) {
                acc |= ulong(res[(o.y + (k >> 3)) * T + o.x + (k & 7)][c]) << n;
                n += b;
                if (n >= 32) { *at++ = uint(acc); acc >>= 32; n -= 32; }
            }
        }
    }
}
kernel void unpack(device const uint *in [[buffer(0)]], constant U &u [[buffer(1)]], device const uint4 *table [[buffer(2)]],
                   device const ushort4 *base [[buffer(3)]], device const uint *offs [[buffer(4)]],
                   texture2d<half, access::write> out [[texture(0)]], uint2 tile [[thread_position_in_grid]]) {
    uint i = tile.y * u.tiles_x + tile.x;
    uint4 t = table[i];
    bool edges = (t[0] >> 20 & 1) != 0;
    uint4 bits[4], start[4];
    uint at = offs[i];
    for (uint q = 0; q < 4; q++) {
        bits[q] = widths(t[q]);
        for (uint c = 0; c < 4; c++) { start[q][c] = at; at += 2 * bits[q][c]; }
    }
    ushort4 up[T];
    ushort4 left = 0, corner = 0;
    for (uint y = 0; y < T; y++) {
        for (uint x = 0; x < T; x++) {
            uint q = quadrant(x, y), k = (y & 7) << 3 | (x & 7);
            ushort4 z;
            for (uint c = 0; c < 4; c++) {
                uint b = bits[q][c];
                if (b == 0) { z[c] = 0; continue; }
                uint bit = k * b, w = start[q][c] + (bit >> 5), s = bit & 31;
                uint v = in[w] >> s;
                if (s + b > 32) v |= in[w + 1] << (32 - s);
                z[c] = ushort(v & ((1u << b) - 1));
            }
            ushort4 p;
            if (x == 0 && y == 0) p = base[i];
            else if (y == 0) p = left;
            else if (x == 0) p = up[0];
            else p = predict(short4(left), short4(up[x]), short4(corner), edges);
            ushort4 v = p + unfold(z);
            corner = up[x];
            up[x] = v;
            left = v;
            uint2 pos = tile * T + uint2(x, y);
            if (pos.x < u.w && pos.y < u.h) out.write(as_type<half4>(uncode(v, u.shift)), pos);
        }
    }
}
// Floats as two halves: the nearest half, and what is missing to the value.
kernel void split(texture2d<float, access::read> in [[texture(0)]], texture2d<half, access::write> hi [[texture(1)]], texture2d<half, access::write> lo [[texture(2)]],
                  uint2 at [[thread_position_in_grid]]) {
    float4 v = clamp(in.read(at), -60000.0f, 60000.0f);
    half4 h = half4(v);
    hi.write(h, at);
    lo.write(half4(v - float4(h)), at);
}
kernel void join(texture2d<half, access::read> hi [[texture(0)]], texture2d<half, access::read> lo [[texture(1)]], texture2d<float, access::write> out [[texture(2)]],
                 uint2 at [[thread_position_in_grid]]) {
    out.write(float4(hi.read(at)) + float4(lo.read(at)), at);
}
