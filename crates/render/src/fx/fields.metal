// Deinterlacing: the lines of one field stay untouched, the lines between them come from the fields around it. Where nothing moves the two
// fields make one sharp picture; where something moves the other field shows another moment, so the line is made from this field along its
// edges, kept within what the fields before and after allow. Works on any plane (luma, chroma, alpha); rows alternate between the fields.
constant int FC_TEMPORAL [[function_constant(0)]]; // 0: this field alone, 1: the frames before and after are there, 2: both fields at once, 3: the second field is another frame's
struct FieldsU { float4 a; /* parity of the kept rows, the shown field is the later one, -, - */ };
inline float4 at(texture2d<float> t, int2 p, int2 m) {
    // beyond the picture the rows of the same field repeat
    if (p.y < 0) p.y += 2 * ((1 - p.y) / 2); if (p.y > m.y) p.y -= 2 * ((p.y - m.y + 1) / 2); return t.read(uint2(clamp(p, int2(0), m)));
}
// between the rows above and below: a cubic across the field's own rows, vertical or along a direction that four of them agree on
inline float4 between(texture2d<float> t, int2 p, int2 m) {
    const float A = 5077.0f / 8192, B = 981.0f / 8192; float4 r = float4(0); float base = 0, best = 1e9f; int dir = 0;
    for (int n = 0; n < 7; n++) {
        int k = n == 0 ? 0 : n & 1 ? (n + 1) / 2 : -n / 2; float s = 0; float4 v = float4(0);
        for (int j = -1; j <= 1; j++) {
            float4 u1 = at(t, p + int2(k + j, -1), m), d1 = at(t, p + int2(j - k, 1), m), u3 = at(t, p + int2(3 * k + j, -3), m), d3 = at(t, p + int2(j - 3 * k, 3), m), x = abs(u1 - d1) + 0.5f * (abs(u3 - u1) + abs(d3 - d1));
            s += max(max3(x.r, x.g, x.b), x.a); if (j == 0) v = (u1 + d1) * A - (u3 + d3) * B;
        }
        if (n == 0) { base = s; r = v; if (base < 0.06f) break; } // nothing to follow
        s += abs(float(k)) * 0.01f; if (s < best) { best = s; dir = k; if (dir) { float w = saturate((base - s) / base * 5.0f - 3.2f); r = mix(r, v, w); } }
    }
    return r;
}
kernel void fd_weave(texture2d<float, access::write> o [[texture(0)]], texture2d<float> C [[texture(4)]], texture2d<float> P [[texture(5)]], texture2d<float> N [[texture(6)]], constant FieldsU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    int2 p = int2(g), m = int2(C.get_width(), C.get_height()) - 1;
    if (FC_TEMPORAL == 2) { o.write(C.read(g) * 0.5f + (C.read(uint2(g.x, g.y == 0 ? 1 : g.y - 1)) + C.read(uint2(g.x, int(g.y) == m.y ? uint(max(m.y - 1, 0)) : g.y + 1))) * 0.25f, g); return; }
    if ((g.y & 1) == uint(u.a.x)) { o.write(C.read(g), g); return; }
    float4 c = at(C, p + int2(0, -1), m), e = at(C, p + int2(0, 1), m), s = between(C, p, m);
    if (!FC_TEMPORAL) { o.write(s, g); return; }
    if (FC_TEMPORAL == 3) { o.write(N.read(g), g); return; }
    // the missing rows half a frame before and after: the later field lies between this frame's and the next one's earlier fields
    bool late = u.a.y > 0.5f; float4 b0, b2, b4, bm2, bm4, a0, a2, am2, a4, am4; 
    b0 = late ? C.read(g) : P.read(g); a0 = late ? N.read(g) : C.read(g);
    b2 = late ? at(C, p + int2(0, 2), m) : at(P, p + int2(0, 2), m); bm2 = late ? at(C, p - int2(0, 2), m) : at(P, p - int2(0, 2), m);
    a2 = late ? at(N, p + int2(0, 2), m) : at(C, p + int2(0, 2), m); am2 = late ? at(N, p - int2(0, 2), m) : at(C, p - int2(0, 2), m);
    b4 = late ? at(C, p + int2(0, 4), m) : at(P, p + int2(0, 4), m); bm4 = late ? at(C, p - int2(0, 4), m) : at(P, p - int2(0, 4), m);
    a4 = late ? at(N, p + int2(0, 4), m) : at(C, p + int2(0, 4), m); am4 = late ? at(N, p - int2(0, 4), m) : at(C, p - int2(0, 4), m);
    float4 d = (b0 + a0) * 0.5f, t0 = abs(b0 - a0);
    // how much this field's own rows changed since the frame before and until the one after
    float4 t1 = (abs(at(P, p + int2(0, -1), m) - c) + abs(at(P, p + int2(0, 1), m) - e)) * 0.5f, t2 = (abs(at(N, p + int2(0, -1), m) - c) + abs(at(N, p + int2(0, 1), m) - e)) * 0.5f, diff = max(t0 * 0.5f, max(t1, t2));
    // a still picture may differ from the rows around it as much as the rows two further away do
    float4 b = (bm2 + am2) * 0.5f - c, f = (b2 + a2) * 0.5f - e, dc = d - c, de = d - e, hi = max(max(de, dc), min(b, f)), lo = min(min(de, dc), max(b, f)); diff = max(diff, max(lo, -hi));
    // fine detail that all fields agree on is added to what this field alone gives
    float4 detail = ((b0 + a0) * (5570.0f / 32768) - (bm2 + am2 + b2 + a2) * (3801.0f / 32768) + (bm4 + am4 + b4 + a4) * (1016.0f / 32768)) + (c + e) * (4309.0f / 8192) - (at(C, p + int2(0, -3), m) + at(C, p + int2(0, 3), m)) * (213.0f / 8192);
    float4 r = select(s, detail, abs(c - e) > t0); r = clamp(r, d - diff, d + diff); o.write(clamp(r, 0.0f, 1.0f), g);
}
