// ======================================================================= space: rays through triangles and balls, lit, from far or near
// Light is linear; surfaces hand premultiplied light out. Every number of chance is made of the pixel, the sample and what it is for (Sobol's points scrambled by
// hashes: B. Burley, Practical Hash-based Owen Scrambling, JCGT 9(4), 2020).
struct Node { packed_float3 lo0; uint a0; packed_float3 hi0; int n0; packed_float3 lo1; uint a1; packed_float3 hi1; int n1; };
struct Tri { packed_float3 p0; uint mat; packed_float3 p1; uint face; packed_float3 p2; uint pad; };
struct Attr { packed_float3 n0; float u0; packed_float3 n1; float v0; packed_float3 n2; float u1; float v1, u2, v2; uint c0, c1, c2; packed_float2 w0, w1, w2; /* colours and the second texture places of the corners */ };
struct Inst { float4 inv[3]; float4 fwd[3]; uint4 a; /* first node, first triangle, first of its materials, flags */ uint4 b; /* object, materials */ float4 cut[3]; float4 wipe, clip; /* what is seen of it, in a plane of its own */ };
struct Mat { float4 color, emit, a, spec, b, c; int4 t0, t1; float4 m0, m1, m2; float4 pj[3]; float4 p0, p1; };
struct Light { float4 pos, dir, color, more; };
struct Cam { float4 m[3]; float4 a, b, c; };
struct Moment { uint4 at; /* first node of the tree, first thing, first light, unused */ Cam cam; float4 sky[3]; };
struct TexU { float4 at; /* part of the picture */ int4 kind; /* what its colour is, channel, unused */ };
struct U { float4 rect, frame, look, look2, sky, ambient, pass; int4 n, k; float4 gamut[3]; };
constant int BALLS = 1, CASTS = 2, SEEN = 4, TWO = 8, CUT = 16;
// what a picture of a material is read with beside its index and channel: its own edges across and down, the second set of texture places, a map of its own
constant int OWN_EDGES = 1 << 18, SECOND = 1 << 16, MAP_A = 1 << 19, MAP_B = 1 << 20;
constant int PBR = 0, BLINN = 1, PHONG = 2, PLAIN = 3, CATCHER = 4, PROJECT = 5;
#define SP_TEX 32
constant float PI_ = 3.14159265358979f;
struct Sc {
    constant U& u; device const Node* nodes; device const Tri* tris; device const Attr* attrs; device const Inst* insts; device const Mat* mats;
    device const uint* slots; device const Light* lights; device const Moment* moments; device const float4* table; constant TexU* tex;
    thread const array<texture2d<float>, SP_TEX>& t;
    uint seed; uint index; uint m;
};
// ----------------------------------------------------------------------- chance
inline uint sp_hash(uint x) { x ^= x >> 16; x *= 0x7feb352du; x ^= x >> 15; x *= 0x846ca68bu; x ^= x >> 16; return x; }
inline uint sp_mix(uint a, uint b) { return sp_hash(a ^ (b * 0x9e3779b9u + 0x7f4a7c15u + (a << 6) + (a >> 2))); }
inline uint sp_owen(uint x, uint s) { x = reverse_bits(x); x += s; x ^= x * 0x6c50b47cu; x ^= x * 0xb82f1e52u; x ^= x * 0xc7afe638u; x ^= x * 0x8d22f6e6u; return reverse_bits(x); }
inline uint sp_second(uint i) { uint r = 0; for (uint v = 1u << 31; i != 0; i >>= 1, v ^= v >> 1) if (i & 1) r ^= v; return r; }
inline float2 sp_draw(thread const Sc& s, uint what) {
    uint h = sp_mix(s.seed, what); uint i = sp_owen(s.index, h);
    uint a = sp_owen(reverse_bits(i), sp_hash(h ^ 0x52a1u)), b = sp_owen(sp_second(i), sp_hash(h ^ 0x9d17u));
    return float2(a >> 8, b >> 8) * (1.0f / 16777216.0f);
}
inline float2 sp_disc(float2 r) { // concentric (P. Shirley, K. Chiu, 1997)
    float2 q = 2 * r - 1; if (q.x == 0 && q.y == 0) return float2(0);
    float k, p; if (abs(q.x) > abs(q.y)) { k = q.x; p = PI_ * 0.25f * (q.y / q.x); } else { k = q.y; p = PI_ * 0.5f - PI_ * 0.25f * (q.x / q.y); }
    return k * float2(cos(p), sin(p));
}
inline void sp_frame(float3 n, thread float3& x, thread float3& y) { // T. Duff et al., Building an Orthonormal Basis, Revisited, JCGT 6(1), 2017
    float s = n.z >= 0 ? 1.0f : -1.0f, a = -1.0f / (s + n.z), b = n.x * n.y * a; x = float3(1 + s * n.x * n.x * a, s * b, -s * n.x); y = float3(b, s + n.y * n.y * a, -n.y);
}
// ----------------------------------------------------------------------- rays
struct Ray { float3 o, d; float near, far; };
struct Hit { float t; uint inst, tri; float3 b; bool back; };
// S. Woop, C. Benthin, I. Wald, Watertight Ray/Triangle Intersection, JCGT 2(1), 2013
struct Shear { uint3 k; float3 s; };
inline Shear sp_shear(float3 d) {
    float3 a = abs(d); uint z = a.x > a.y ? (a.x > a.z ? 0 : 2) : (a.y > a.z ? 1 : 2); uint x = (z + 1) % 3, y = (x + 1) % 3;
    if (d[z] < 0) { uint q = x; x = y; y = q; }
    Shear r; r.k = uint3(x, y, z); r.s = float3(d[x] / d[z], d[y] / d[z], 1.0f / d[z]); return r;
}
inline bool sp_tri(float3 o, thread const Shear& w, float3 p0, float3 p1, float3 p2, float near, float far, thread float& t, thread float3& b, thread bool& back) {
    float3 A = p0 - o, B = p1 - o, C = p2 - o; uint3 k = w.k;
    float ax = A[k.x] - w.s.x * A[k.z], ay = A[k.y] - w.s.y * A[k.z], bx = B[k.x] - w.s.x * B[k.z], by = B[k.y] - w.s.y * B[k.z], cx = C[k.x] - w.s.x * C[k.z], cy = C[k.y] - w.s.y * C[k.z];
    float u = cx * by - cy * bx, v = ax * cy - ay * cx, q = bx * ay - by * ax;
    if ((u < 0 || v < 0 || q < 0) && (u > 0 || v > 0 || q > 0)) return false;
    float det = u + v + q; if (det == 0) return false;
    float x = (u * A[k.z] + v * B[k.z] + q * C[k.z]) * w.s.z / det;
    if (!(x > near && x < far)) return false;
    t = x; b = float3(u, v, q) / det; back = det < 0; return true;
}
inline bool sp_ball(float3 o, float3 d, float3 c, float r, float near, float far, thread float& t, thread bool& back) {
    float3 f = o - c; float a = dot(d, d), b = dot(f, d); float3 l = f - d * (b / a); float q = r * r - dot(l, l); if (q < 0) return false;
    float h = sqrt(q / a), x0 = -b / a - h, x1 = -b / a + h;
    float x = x0 > near ? x0 : x1; if (!(x > near && x < far)) return false; t = x; back = x0 <= near; return true;
}
inline bool sp_box(float3 lo, float3 hi, float3 o, float3 inv, float near, float far, thread float& t) {
    float3 a = (lo - o) * inv, b = (hi - o) * inv; float3 l = min(a, b), h = max(a, b);
    float e = max(max(l.x, l.y), max(l.z, near)), x = min(min(h.x, h.y), min(h.z, far)); t = e; return e <= x * 1.0000004f + 1e-6f;
}
inline float3 sp_point(device const float4* m, float3 p) { float4 q = float4(p, 1); return float3(dot(float4(m[0]), q), dot(float4(m[1]), q), dot(float4(m[2]), q)); }
inline float3 sp_dir(device const float4* m, float3 p) { return float3(dot(m[0].xyz, p), dot(m[1].xyz, p), dot(m[2].xyz, p)); }
inline float3 sp_safe(float3 d) { return select(d, float3(1e-20f), abs(d) < 1e-20f); }
struct Surf { float3 p, ng, n, v; float2 uv, uv2; float3 du, dv, du2, dv2; float texel; /* texture sides per px */ float foot; /* px of the pixel here */ float3 tint; float tint_a; uint mat; uint object; float t; };
float4 sp_mat_alpha(thread const Sc& s, uint m, float4 uv, float foot, float texel, float3 p);
// how much of a thing that is cut is there at a place (as `title_wipe`, `title_clip`)
inline float sp_cut(device const Inst& in, float3 p) {
    float3 q = float3(dot(in.cut[0], float4(p, 1)), dot(in.cut[1], float4(p, 1)), dot(in.cut[2], float4(p, 1))); float4 w = in.wipe, c = in.clip; float k = 1;
    if (w.w > 0) { float x = w.w > 1.5f ? q.y : q.x; k = smoothstep(w.x, w.x + w.z, x) * (1 - smoothstep(w.y - w.z, w.y, x)); }
    return k * float(all(q.xy >= c.xy) && all(q.xy <= c.zw));
}
inline float sp_cover(uint c0, uint c1, uint c2, float3 b) { return (float(c0 >> 24) * b.x + float(c1 >> 24) * b.y + float(c2 >> 24) * b.z) / 255.0f; }
// The nearest that is met (`what`: which things count); or, for shadows, how much light comes through.
bool sp_walk(thread const Sc& s, Ray r, int what, bool shadow, bool backs, thread Hit& h, thread float& through) {
    uint stack[64]; int top = 0; uint root = s.moments[s.m].at.x; float best = r.far; bool met = false; through = 1; int steps = 0;
    if (s.u.n.x == 0) return false;
    float3 inv = 1.0f / sp_safe(r.d); stack[top++] = root; uint first = s.moments[s.m].at.y;
    while (top > 0 && steps++ < 8192) {
        device const Node& n = s.nodes[stack[--top]]; float ta, tb; bool a = n.n0 >= 0 && sp_box(n.lo0, n.hi0, r.o, inv, r.near, best, ta), b = n.n1 >= 0 && sp_box(n.lo1, n.hi1, r.o, inv, r.near, best, tb);
        uint leaf[2]; int leaves = 0; uint inner[2]; int inners = 0;
        bool order = a && b && tb < ta;
        for (int i = 0; i < 2; i++) { bool second = (i == 1) != order; if (!(second ? b : a)) continue; int k = second ? n.n1 : n.n0; uint at = second ? n.a1 : n.a0; if (k > 0) leaf[leaves++] = at; else inner[inners++] = root + at; }
        for (int i = inners - 1; i >= 0; i--) if (top < 22) stack[top++] = inner[i];
        for (int q = 0; q < leaves; q++) {
            // (trees of things are made with one thing in a leaf)
            uint id = first + leaf[q]; device const Inst& in = s.insts[id]; if ((int(in.a.w) & what) != what) continue;
            float3 o = sp_point(in.inv, r.o), d = sp_dir(in.inv, r.d), iv = 1.0f / sp_safe(d); Shear w = sp_shear(d); int base = top; stack[top++] = in.a.x; bool balls = (in.a.w & BALLS) != 0;
            while (top > base && steps++ < 8192) {
                device const Node& x = s.nodes[stack[--top]]; float tx, ty; bool ha = x.n0 >= 0 && sp_box(x.lo0, x.hi0, o, iv, r.near, best, tx), hb = x.n1 >= 0 && sp_box(x.lo1, x.hi1, o, iv, r.near, best, ty);
                bool swap = ha && hb && ty < tx; uint next[2]; int nn = 0;
                for (int i = 0; i < 2; i++) {
                    bool second = (i == 1) != swap; if (!(second ? hb : ha)) continue; int k = second ? x.n1 : x.n0; uint at = second ? x.a1 : x.a0;
                    if (k == 0) { next[nn++] = in.a.x + at; continue; }
                    for (int j = 0; j < k; j++) {
                        uint id2 = in.a.y + at + uint(j); device const Tri& tr = s.tris[id2]; float t; float3 bc = float3(1, 0, 0); bool back;
                        bool ok = balls ? sp_ball(o, d, tr.p0, tr.p1[0], r.near, best, t, back) : sp_tri(o, w, tr.p0, tr.p1, tr.p2, r.near, best, t, bc, back);
                        if (!ok || (back && !backs)) continue;
                        if (shadow) {
                            uint m = s.slots[in.a.z + min(tr.mat, in.b.y - 1)]; device const Mat& mt = s.mats[m];
                            // (a body that is seen through is so once, as it is entered)
                            if (back && mt.m2.w > 0) continue;
                            float k = (in.a.w & CUT) ? sp_cut(in, r.o + r.d * t) : 1.0f;
                            if (mt.c.x > 0 || k < 1) { // it may be seen through
                                float al = k;
                                if (mt.c.x > 0) { device const Attr& at2 = s.attrs[id2]; float4 uv = float4(float2(at2.u0, at2.v0) * bc.x + float2(at2.u1, at2.v1) * bc.y + float2(at2.u2, at2.v2) * bc.z, float2(at2.w0) * bc.x + float2(at2.w1) * bc.y + float2(at2.w2) * bc.z);
                                    al *= sp_mat_alpha(s, m, uv, 0, 0, r.o + r.d * t).w * (mt.c.y > 0 ? sp_cover(at2.c0, at2.c1, at2.c2, bc) : 1.0f); }
                                through *= 1 - saturate(al);
                                if (through > 0.002f) continue;
                            }
                            through = 0; return true;
                        }
                        best = t; met = true; h.t = t; h.inst = id; h.tri = id2; h.b = bc; h.back = back;
                    }
                }
                for (int i = nn - 1; i >= 0; i--) if (top < 64) stack[top++] = next[i];
            }
            top = base;
        }
    }
    return met;
}
inline float sp_shadow(thread const Sc& s, float3 p, float3 d, float far) { Ray r; r.o = p; r.d = d; r.near = 0; r.far = far; Hit h; float k; sp_walk(s, r, CASTS, true, true, h, k); return k; }
// ----------------------------------------------------------------------- pictures on surfaces
inline float4 sp_take(thread const Sc& s, int i, float2 px, float lod) {
    constexpr sampler lin(filter::linear, mip_filter::linear, address::clamp_to_edge, coord::normalized);
    texture2d<float> t = s.t[i]; return t.sample(lin, px / float2(t.get_width(), t.get_height()), level(lod));
}
// The map of a picture of a material: rows of its own, or those of the material.
inline float2x3 sp_rows(device const Mat& m, int use) {
    if (use & MAP_A) return float2x3(m.pj[0].xyz, m.pj[1].xyz); if (use & MAP_B) return float2x3(m.pj[2].xyz, m.p0.xyz); return float2x3(float3(1, 0, 0), float3(0, 1, 0));
}
// one side of a place on a picture, by what lies beyond its edges: again, mirrored, the edge, nothing (`a` 0)
inline float sp_edge(float v, int w, thread float& a) {
    if (w == 0) return v - floor(v); if (w == 1) { float q = v * 0.5f; q = (q - floor(q)) * 2; return 1 - abs(1 - q); }
    if (w == 3 && (v < 0 || v > 1)) a = 0; return saturate(v);
}
// uv: 0..1 of the picture, by the first set of places and by the second. rho: how many sides of the picture a pixel of the frame is.
float4 sp_tex(thread const Sc& s, int use, float4 uv4, int wrap, float rho, bool smooth_, device const Mat& m) {
    int i = use & 255, chan = (use >> 8) & 15; constant TexU& u = s.tex[i]; float2 size = float2(s.t[i].get_width(), s.t[i].get_height()); float2 part = u.at.zw - u.at.xy; float a = 1;
    float2 uv = (use & SECOND) ? uv4.zw : uv4.xy;
    if (use & (MAP_A | MAP_B)) { float2x3 r = sp_rows(m, use); uv = float2(dot(r[0], float3(uv, 1)), dot(r[1], float3(uv, 1))); }
    if (!all(isfinite(uv))) uv = float2(0);
    int2 ways = (use & OWN_EDGES) ? int2((use >> 12) & 3, (use >> 14) & 3) : int2(wrap); uv = float2(sp_edge(uv.x, ways.x, a), sp_edge(uv.y, ways.y, a));
    float2 px = (u.at.xy + uv * part) * size;
    // inside of its part, so that nothing of the outside comes in
    float2 lo = u.at.xy * size + 0.5f, hi = max(lo, u.at.zw * size - 0.5f);
    float tex = rho * max(part.x * size.x, part.y * size.y); // texels that a pixel is
    float lod = max(0.0f, log2(max(tex / s.u.look.x, 1e-6f)));
    // as sharp as it is when a pixel is a texel: the samples of the pixel make the mean; between texels where it is enlarged
    float w = smooth_ ? saturate(2 * (1 - tex)) : 0.0f; float2 c = px - 0.5f, f = floor(c); float2 k = c - f;
    k = w > 1e-3f ? saturate((k - 0.5f) / w + 0.5f) : step(0.5f, k);
    float4 v = sp_take(s, i, lod > 0 ? clamp(px, lo, hi) : clamp(f + k + 0.5f, lo, hi), lod);
    if (u.kind.x == 1) { float al = v.w; v = al > 1e-6f ? float4(v.xyz / al, al) : float4(0); }
    if (chan == 1) v = float4(v.xxx, 1); else if (chan == 2) v = float4(v.yyy, 1); else if (chan == 3) v = float4(v.zzz, 1); else if (chan == 4) v = float4(v.www, 1);
    else v.w *= a;
    return v;
}
inline float2 sp_map(device const Mat& m, float2 uv) { return float2(dot(m.m0.xyz, float3(uv, 1)), dot(m.m1.xyz, float3(uv, 1))); }
// what a place of a surface is in pictures: (u, v) and how many of them a px is
inline float2 sp_uv(device const Mat& m, float2 uv, float3 p, float3 n, float2 screen, float wide, thread float& texel) {
    int k = int(m.m0.w); float2 z = max(m.m2.xy, 1e-4f); if (k == 0) return sp_map(m, uv);
    float2 q; float each = 1 / min(z.x, z.y);
    if (k == 1) q = p.xy / z; else if (k == 2) q = p.xz / z; else if (k == 3) q = p.zy / z;
    else if (k == 4) { float3 a = abs(n); q = a.z >= a.x && a.z >= a.y ? p.xy / z : (a.y >= a.x ? p.xz / z : p.zy / z); }
    else if (k == 5) { q = float2(atan2(p.x, -p.z) / (2 * PI_), p.y / z.y); each = max(1 / z.y, 1 / (2 * PI_ * max(length(p.xz), 1e-3f))); }
    else if (k == 6) { float l = max(length(p), 1e-6f); q = float2(atan2(p.x, -p.z) / (2 * PI_), asin(clamp(p.y / l, -1.0f, 1.0f)) / PI_); each = 1 / (PI_ * l); }
    else { q = screen - 0.5f; each = -1 / wide; /* of a pixel, not of a px of space */ }
    texel = each; return sp_map(m, q + 0.5f);
}
float4 sp_mat_alpha(thread const Sc& s, uint mi, float4 uv0, float foot, float texel, float3 p) {
    device const Mat& m = s.mats[mi]; int kind = int(m.emit.w); if (kind == CATCHER) return float4(0);
    float a = m.color.w; float4 uv = float4(sp_uv(m, uv0.xy, p, float3(0, 0, 1), float2(0.5f), 1, texel), uv0.zw); int wrap = int(m.m1.w); bool sm = m.m2.z > 0;
    if (kind == PROJECT) return float4(0, 0, 0, a);
    if (m.t0.x >= 0 && m.c.z <= 0) a *= sp_tex(s, m.t0.x, uv, wrap, foot * texel, sm, m).w;
    if (m.t1.z >= 0) a *= sp_tex(s, m.t1.z, uv, wrap, foot * texel, sm, m).x;
    if (m.c.w > 0) a = a >= m.c.w ? 1.0f : 0.0f;
    return float4(0, 0, 0, a);
}
// ----------------------------------------------------------------------- surroundings
float3 sp_sky(thread const Sc& s, float3 d, float lod) {
    float3 c = s.u.sky.xyz; int i = s.u.k.x;
    if (i == -2) { // a room: dark below, lighter above, with a long light on either side and one overhead
        float up = -d.y; float3 v = float3(0.10f + 0.5f * smoothstep(-0.4f, 1.0f, up)); float soft = 0.06f + 0.03f * lod;
        float l = smoothstep(soft, -soft, abs(d.x + 0.62f) - 0.16f) * smoothstep(-0.5f, -0.2f, up) * smoothstep(0.9f, 0.6f, up), r = smoothstep(soft, -soft, abs(d.x - 0.74f) - 0.07f) * smoothstep(-0.5f, -0.2f, up) * smoothstep(0.9f, 0.6f, up), o = smoothstep(soft, -soft, abs(up - 0.72f) - 0.10f);
        return c * (v + 2.2f * l + 1.4f * r + 1.6f * o); }
    if (i < 0) return c;
    device const float4* m = s.moments[s.m].sky; float3 q = normalize(sp_dir(m, d));
    // the middle of the picture lies ahead, its left side to the left; its upper edge is above
    float2 uv = float2(0.5f + atan2(q.x, q.z) / (2 * PI_), 0.5f + asin(clamp(q.y, -1.0f, 1.0f)) / PI_);
    constant TexU& u = s.tex[i]; float2 size = float2(s.t[i].get_width(), s.t[i].get_height()), part = u.at.zw - u.at.xy;
    float2 px = (u.at.xy + uv * part) * size; float2 lo = u.at.xy * size + 0.5f, hi = max(lo, u.at.zw * size - 0.5f);
    float4 v = sp_take(s, i, clamp(px, lo, hi), lod); return c * v.xyz;
}
inline float sp_sky_lod(thread const Sc& s, float pdf) {
    int i = s.u.k.x; if (i < 0) return 0; float texels = float(s.t[i].get_width()) * float(s.t[i].get_height()); float each = 1 / max(s.u.look.x * s.u.look.x * pdf, 1e-6f);
    return max(0.0f, 0.5f * log2(texels * each / (4 * PI_)) + 0.5f);
}
// ----------------------------------------------------------------------- materials
inline float4 sp_row(thread const Sc& s, float mu, float rough) {
    float x = saturate(mu) * 31, y = saturate(rough) * 31; int i = min(int(x), 30), j = min(int(y), 30); float fx = x - i, fy = y - j;
    return mix(mix(s.table[j * 32 + i], s.table[j * 32 + i + 1], fx), mix(s.table[j * 32 + 32 + i], s.table[j * 32 + 33 + i], fx), fy);
}
inline float3 sp_means(thread const Sc& s, float rough) { float y = saturate(rough) * 31; int j = min(int(y), 30); return mix(s.table[1024 + j], s.table[1025 + j], y - j).xyz; }
struct Made { int kind; float3 color; float alpha; float3 emit; float rough, a, metal; float3 f0; float ior0; float3 spec; float exponent, reflect; float3 n; float density; float3 p0; bool lit; float ess, nv; float3 boost; };
inline float3 sp_fresnel(float3 f0, float c) { float k = 1 - saturate(c); float k2 = k * k; return f0 + (1 - f0) * (k2 * k2 * k); }
Made sp_made(thread const Sc& s, thread Surf& x, float2 screen) {
    uint mi = x.mat; Made r; float3 proj = float3(1); bool projected = false; float4 pic = float4(0);
    for (int go = 0; go < 4; go++) {
        device const Mat& m = s.mats[mi]; if (int(m.emit.w) != PROJECT) break;
        // through the eye of another camera
        float4 q = float4(x.p, 1); float3 c = float3(dot(m.pj[0], q), dot(m.pj[1], q), dot(m.pj[2], q)); bool in = c.z > 1e-4f || m.p1.x > 0;
        float2 at = m.p1.x > 0 ? c.xy : c.xy / max(c.z, 1e-6f); at = at * float2(m.p1.y, 1) + m.p1.zw + 0.5f;
        float3 to = m.p1.x > 0 ? -m.p0.xyz : m.p0.xyz - x.p; float far = m.p1.x > 0 ? 1e9f : length(to); to = normalize(to);
        if (in && m.p0.w > 0 && dot(x.ng, to) <= 0) in = false;
        int edge = int(m.m1.w); if (in && edge == 3 && (any(at < 0) || any(at > 1))) in = false;
        if (in && m.b.x > 0) { float e = 4e-5f * max(max(abs(x.p.x), abs(x.p.y)), max(abs(x.p.z), x.t)) + 1e-4f; float side = dot(x.ng, to) >= 0 ? 1.0f : -1.0f; in = sp_shadow(s, x.p + x.ng * (e * side), to, far) > 0.5f; }
        if (in && m.t0.x >= 0) { float wide = x.foot * m.m2.x * m.p1.y / (m.p1.x > 0 ? 1.0f : max(c.z, 1e-6f)); pic = sp_tex(s, m.t0.x, float4(at, at), edge, wide, true, m); pic.w *= m.color.w; projected = true; r.lit = m.b.y > 0; break; }
        if (m.b.z < 0) { r.kind = PLAIN; r.alpha = 0; r.color = r.emit = float3(0); r.n = x.n; r.lit = false; return r; }
        mi = uint(m.b.z);
    }
    device const Mat& m = s.mats[mi]; r.kind = projected ? (r.lit ? PBR : PLAIN) : int(m.emit.w);
    float texel = x.texel; float4 uv = float4(sp_uv(m, x.uv, x.p, x.ng, screen, s.u.frame.x, texel), x.uv2); int wrap = int(m.m1.w); bool sm = m.m2.z > 0; float rho = texel < 0 ? -texel : x.foot * texel;
    float4 c = projected ? float4(pic) : m.color; if (!projected) { if (m.t0.x >= 0) { float4 q = sp_tex(s, m.t0.x, uv, wrap, rho, sm, m); if (m.c.z > 0) q.w = 1; c *= q; } if (m.t1.z >= 0) c.w *= sp_tex(s, m.t1.z, uv, wrap, rho, sm, m).x; if (m.c.y > 0) { c.xyz *= x.tint; c.w *= x.tint_a; } if (m.c.w > 0) c.w = c.w >= m.c.w ? 1.0f : 0.0f; }
    r.color = max(c.xyz, 0.0f); r.alpha = saturate(c.w); r.emit = float3(0); r.n = x.n; r.density = m.b.w; r.reflect = m.b.x; r.spec = m.spec.xyz; r.exponent = m.spec.w; r.p0 = m.p0.xyz;
    if (projected) { r.rough = 1; r.metal = 0; r.f0 = float3(0); r.ior0 = 0; r.spec = float3(0); r.reflect = 0; if (!r.lit) r.emit = c.xyz; }
    else {
        if (r.kind == PLAIN) { r.emit = c.xyz * m.a.x; r.color = float3(0); }
        else { r.emit = m.emit.xyz; if (m.t1.y >= 0) r.emit *= sp_tex(s, m.t1.y, uv, wrap, rho, sm, m).xyz; }
        r.rough = saturate(m.a.x); r.metal = saturate(m.a.y);
        if (r.kind == PBR) { if (m.t0.y >= 0) r.rough *= saturate(sp_tex(s, m.t0.y, uv, wrap, rho, sm, m).x); if (m.t0.z >= 0) r.metal *= saturate(sp_tex(s, m.t0.z, uv, wrap, rho, sm, m).x); }
        else if (m.t1.w >= 0) r.spec *= sp_tex(s, m.t1.w, uv, wrap, rho, sm, m).x;
        r.ior0 = m.a.z; r.f0 = mix(float3(m.a.z), r.color, r.metal);
        if (r.kind != PLAIN && (m.t0.w >= 0 || m.t1.x >= 0)) {
            // (the directions of the places that its pictures lie by)
            bool by2 = ((m.t1.x >= 0 ? m.t1.x : m.t0.w) & SECOND) != 0; float3 tu = by2 ? x.du2 : x.du, tv = by2 ? x.dv2 : x.dv; float lu = length(tu), lv = length(tv);
            if (lu > 1e-9f && lv > 1e-9f) {
                if (m.t1.x >= 0) { float3 q = sp_tex(s, m.t1.x, uv, wrap, rho, sm, m).xyz * 2 - 1; q.xy *= m.b.y; float3 a = normalize(tu - x.n * dot(x.n, tu)), b = normalize(tv - x.n * dot(x.n, tv)); r.n = normalize(a * q.x - b * q.y + x.n * max(q.z, 1e-3f)); }
                if (m.t0.w >= 0 && m.a.w != 0) {
                    // the slope of the height, by texels or pixels whichever are larger
                    int i = m.t0.w & 255; float2 sz = float2(s.t[i].get_width(), s.t[i].get_height()) * (s.tex[i].at.zw - s.tex[i].at.xy); float e = max(1 / max(sz.x, sz.y), rho * 0.5f);
                    float4 ex = float4(e, 0, e, 0), ey = float4(0, e, 0, e);
                    float hx = sp_tex(s, m.t0.w, uv + ex, wrap, rho, true, m).x - sp_tex(s, m.t0.w, uv - ex, wrap, rho, true, m).x, hy = sp_tex(s, m.t0.w, uv + ey, wrap, rho, true, m).x - sp_tex(s, m.t0.w, uv - ey, wrap, rho, true, m).x;
                    // along the surface: places of the mapped picture per place of the thing's own
                    float2 g = float2(hx, hy) * (m.a.w / (2 * e)); float2x3 own = sp_rows(m, m.t0.w); bool mapped = (m.t0.w & (MAP_A | MAP_B)) != 0; float2 r0 = mapped ? own[0].xy : m.m0.xy, r1 = mapped ? own[1].xy : m.m1.xy; g = float2(g.x * r0.x + g.y * r1.x, g.x * r0.y + g.y * r1.y);
                    float3 cu = cross(tv, x.n), cv = cross(x.n, tu); float det = dot(tu, cu); if (abs(det) > 1e-12f) r.n = normalize(r.n - (cu * g.x + cv * g.y) / det);
                }
                if (dot(r.n, x.v) < 0.02f) r.n = normalize(r.n + x.v * (0.02f - dot(r.n, x.v)));
            }
        }
        if (r.kind == BLINN || r.kind == PHONG) { r.rough = sqrt(sqrt(2 / (r.exponent + 2))); }
    }
    r.a = max(r.rough * r.rough, 1e-3f); r.nv = saturate(dot(r.n, x.v)); float4 e = sp_row(s, r.nv, r.rough); r.ess = max(e.x + e.y, 1e-6f); r.boost = 1 + r.f0 * ((1 - r.ess) / r.ess);
    return r;
}
// what is reflected of a uniform surrounding by the specular part
inline float3 sp_albedo(thread const Sc& s, float3 f0, float mu, float rough) { float4 e = sp_row(s, mu, rough); float q = max(e.x + e.y, 1e-6f); return (f0 * e.x + e.y) * (1 + f0 * ((1 - q) / q)); }
// what the diffuse part takes of light from a direction, before its colour
inline float sp_left(thread const Sc& s, thread const Made& m, float nl) {
    if (m.ior0 <= 0) return 1 - m.metal;
    float3 q = sp_means(s, m.rough); float f = m.ior0, mean = q.x + f * q.y + f * f * q.z;
    float a = sp_albedo(s, float3(f), nl, m.rough).x, b = sp_albedo(s, float3(f), m.nv, m.rough).x; return (1 - m.metal) * (1 - a) * (1 - b) / max(1 - mean, 1e-6f);
}
// pi times the reflectance times the cosine, for light from l
float3 sp_lit(thread const Sc& s, thread const Made& m, float3 l, float3 v) {
    float nl = dot(m.n, l); if (nl <= 0) return float3(0); float3 h = normalize(l + v); float nh = saturate(dot(m.n, h)), vh = saturate(dot(v, h));
    if (m.kind == PBR) {
        float a2 = m.a * m.a, k = nh * nh * (a2 - 1) + 1, d = a2 / (PI_ * k * k), nv = max(m.nv, 1e-3f); float vis = 0.5f / max(nl * sqrt(nv * nv * (1 - a2) + a2) + nv * sqrt(nl * nl * (1 - a2) + a2), 1e-7f);
        float3 sp = m.ior0 <= 0 && m.metal <= 0 ? float3(0) : sp_fresnel(m.f0, vh) * (d * vis) * m.boost; return (sp * PI_ + m.color * sp_left(s, m, nl)) * nl;
    }
    float e = m.exponent, lobe;
    if (m.kind == PHONG) { float3 r = reflect(-l, m.n); lobe = (e + 2) * 0.5f * pow(max(dot(r, v), 0.0f), e); }
    else lobe = (e + 2) * (e + 4) / (8 * (exp2(-e * 0.5f) + e)) * pow(nh, e);
    return (m.color + m.spec * lobe) * nl;
}
// ----------------------------------------------------------------------- a picture
kernel void space(texture2d<float, access::write> out [[texture(0)]], array<texture2d<float>, SP_TEX> t [[texture(4)]], constant U& u [[buffer(0)]], constant TexU* tex [[buffer(2)]], device const Node* nodes [[buffer(3)]],
    device const Tri* tris [[buffer(4)]], device const Attr* attrs [[buffer(5)]], device const Inst* insts [[buffer(6)]], device const Mat* mats [[buffer(7)]], device const uint* slots [[buffer(8)]], device const Light* lights [[buffer(9)]],
    device const Moment* moments [[buffer(10)]], device const float4* table [[buffer(11)]], constant float4& band [[buffer(12)]], uint2 gid [[thread_position_in_grid]]) {
    uint2 at = gid + uint2(0, uint(band.x)); if (at.x >= out.get_width() || at.y >= out.get_height()) return;
    float2 px = float2(at) + u.rect.xy; int N = u.n.y; float4 sum = float4(0); uint pixel = sp_mix(sp_hash(uint(int(px.x)) + 0x1000u), uint(int(px.y))) ^ uint(u.n.w);
    int moments_n = u.k.y, lights_n = u.n.z, bounces = u.k.z; int pass = int(u.pass.x); bool dof = u.look.y > 0, shadows = u.look.z > 0, two = u.look.w > 0;
    for (int i = 0; i < N; i++) {
        Sc s = { u, nodes, tris, attrs, insts, mats, slots, lights, moments, table, tex, t, pixel, uint(i), 0 };
        // every moment as often as the others, in an order of the pixel's own
        s.m = moments_n > 1 ? uint(min(int((float(sp_owen(reverse_bits(uint(i)), sp_mix(pixel, 77u)) >> 8) / 16777216.0f) * moments_n), moments_n - 1)) : 0;
        device const Moment& mo = moments[s.m]; device const Cam& cam = mo.cam;
        float2 j = N == 1 ? float2(0.5f) : 0.002f + 0.996f * sp_draw(s, 1); /* (not on the rim: texels begin there) */ float2 f = (px + j - u.frame.xy * 0.5f) / u.frame.y - cam.c.xy; float half_ = cam.a.x; bool flat_ = cam.a.z > 0;
        float2 screen = (px + j) / u.frame.xy; float3 d, o = float3(0);
        if (flat_) { o = float3(f * 2 * half_, 0); d = float3(0, 0, 1); } else d = float3(f * 2 * half_, 1);
        if (dof && cam.b.x > 0) { float3 focus = o + d * cam.a.w; float2 l = sp_disc(sp_draw(s, 2)) * (cam.b.x * 0.5f); o += float3(l, 0); d = (focus - o) / cam.a.w; }
        float3 ow = sp_point(cam.m, o), dw = sp_dir(cam.m, d); float long_ = length(dw); dw /= long_;
        float per = flat_ ? 2 * half_ / u.frame.y : 0, spread = flat_ ? 0 : 2 * half_ / u.frame.y / long_; // px of space that a pixel of the frame is, at 0 and for every px farther
        // what is still to be followed: where, with what share, how often it was reflected
        struct Todo { float3 o, d; float near, far; float3 w; float t0, wide; int deep; bool eye, soft; };
        Todo todo[6]; int n = 0; Todo first; first.o = ow; first.d = dw; first.near = cam.b.y * long_; first.far = cam.b.z * long_; first.w = float3(1); first.t0 = 0; first.wide = 1; first.deep = 0; first.eye = true; first.soft = false; todo[n++] = first;
        float3 light = float3(0); float cover = 0, open = 1; float4 aux = float4(0); bool told = false;
        for (int go = 0; go < 32 && n > 0; go++) {
            Todo q = todo[--n]; Ray r; r.o = q.o; r.d = q.d; r.near = q.near; r.far = q.far; Hit h; float no; uint salt = uint(go) * 16u + 100u;
            if (!sp_walk(s, r, q.eye ? SEEN : 0, false, two, h, no)) {
                if (q.eye) { if (u.k.w > 0) { light += q.w * sp_sky(s, q.d, 0); cover += open; open = 0; } }
                else light += q.w * (u.sky.w > 0 ? sp_sky(s, q.d, q.wide) : float3(0));
                continue;
            }
            device const Inst& in = insts[h.inst]; device const Tri& tr = tris[h.tri]; device const Attr& a = attrs[h.tri]; bool balls = (in.a.w & BALLS) != 0;
            Surf x; x.v = -q.d; x.t = q.t0 + h.t; x.object = in.b.x; x.mat = slots[in.a.z + min(tr.mat, in.b.y - 1)]; x.du = x.dv = x.du2 = x.dv2 = float3(0); x.uv = x.uv2 = float2(0); x.texel = 0; float3 b = h.b;
            if (balls) { float3 c = sp_point(in.fwd, float3(tr.p0)); x.p = q.o + q.d * h.t; float3 pl = sp_point(in.inv, x.p) - float3(tr.p0); x.ng = normalize(float3(in.inv[0].x * pl.x + in.inv[1].x * pl.y + in.inv[2].x * pl.z, in.inv[0].y * pl.x + in.inv[1].y * pl.y + in.inv[2].y * pl.z, in.inv[0].z * pl.x + in.inv[1].z * pl.y + in.inv[2].z * pl.z)); x.n = x.ng; (void)c; }
            else {
                float3 w0 = sp_point(in.fwd, float3(tr.p0)), w1 = sp_point(in.fwd, float3(tr.p1)), w2 = sp_point(in.fwd, float3(tr.p2)); float3 e1 = w1 - w0, e2 = w2 - w0;
                x.p = w0 * b.x + w1 * b.y + w2 * b.z; float3 g = cross(e1, e2); float area = length(g); x.ng = area > 0 ? g / area : -q.d;
                float3 nn = float3(a.n0) * b.x + float3(a.n1) * b.y + float3(a.n2) * b.z; // normals by the inverse, turned over
                float3 nw = float3(in.inv[0].x * nn.x + in.inv[1].x * nn.y + in.inv[2].x * nn.z, in.inv[0].y * nn.x + in.inv[1].y * nn.y + in.inv[2].y * nn.z, in.inv[0].z * nn.x + in.inv[1].z * nn.y + in.inv[2].z * nn.z);
                if (in.b.w) x.ng = -x.ng; // (a thing that is mirrored)
                float l = length(nw); x.n = l > 0 ? nw / l : x.ng; if (dot(x.n, x.ng) < 0) x.n = -x.n;
                float2 u0 = float2(a.u0, a.v0), u1 = float2(a.u1, a.v1) - u0, u2 = float2(a.u2, a.v2) - u0; x.uv = u0 + u1 * b.y + u2 * b.z; float det = u1.x * u2.y - u1.y * u2.x;
                if (abs(det) > 1e-20f) { x.du = (e1 * u2.y - e2 * u1.y) / det; x.dv = (e2 * u1.x - e1 * u2.x) / det; x.texel = max(1 / max(length(x.du), 1e-9f), 1 / max(length(x.dv), 1e-9f)); }
                if (in.a.w & TWO) {
                    float2 w0 = float2(a.w0), w1 = float2(a.w1) - w0, w2 = float2(a.w2) - w0; x.uv2 = w0 + w1 * b.y + w2 * b.z; float d2 = w1.x * w2.y - w1.y * w2.x;
                    if (abs(d2) > 1e-20f) { x.du2 = (e1 * w2.y - e2 * w1.y) / d2; x.dv2 = (e2 * w1.x - e1 * w2.x) / d2; }
                }
            }
            bool back = dot(x.ng, x.v) < 0; if (back) { x.ng = -x.ng; x.n = -x.n; } if (dot(x.n, x.v) < 1e-3f) x.n = normalize(x.n + x.v * (1e-3f - dot(x.n, x.v)));
            x.foot = per + spread * x.t; x.tint = float3(1); x.tint_a = 1;
            // colours of the corners, in light, between them (only where the material has them)
            if (mats[x.mat].c.y > 0) {
                uint3 col = uint3(a.c0, a.c1, a.c2); float3 sr = float3(0);
                for (int k = 0; k < 3; k++) { float3 c = float3(col[k] & 255, col[k] >> 8 & 255, col[k] >> 16 & 255) / 255.0f; sr += select(pow((c + 0.055f) / 1.055f, 2.4f), c / 12.92f, c <= 0.04045f) * (balls ? float(k == 0) : b[k]); }
                x.tint = float3(dot(u.gamut[0].xyz, sr), dot(u.gamut[1].xyz, sr), dot(u.gamut[2].xyz, sr)); x.tint_a = balls ? float(a.c0 >> 24) / 255.0f : sp_cover(a.c0, a.c1, a.c2, b);
            }
            Made m = sp_made(s, x, screen); float eps = 4e-5f * max(max(abs(x.p.x), abs(x.p.y)), max(abs(x.p.z), x.t)) + 1e-4f; float3 off = x.p + x.ng * eps;
            float alpha = m.alpha; float3 got = m.emit;
            // what is cut off is not there; a body that is seen through is so once
            if (in.a.w & CUT) alpha *= sp_cut(in, x.p);
            if (back && mats[x.mat].m2.w > 0) alpha = 0;
            if (pass != 0) {
                if (!told && alpha > 0.5f) { told = true; float z = x.t / long_; if (pass == 1) aux = float4(float3(1 - saturate((z - u.pass.y) / max(u.pass.z - u.pass.y, 1e-6f))), 1); else if (pass == 2) { float3 k = float3(dot(float3(cam.m[0].x, cam.m[1].x, cam.m[2].x), m.n), dot(float3(cam.m[0].y, cam.m[1].y, cam.m[2].y), m.n), dot(float3(cam.m[0].z, cam.m[1].z, cam.m[2].z), m.n)) / 1.0f; k = normalize(k); aux = float4(k * 0.5f + 0.5f, 1); } else if (pass == 3) aux = float4(x.p, 1); else if (pass == 4) aux = float4(x.uv, 0, 1); else { uint w = sp_hash(x.object + 1); aux = float4(float3(w & 255, w >> 8 & 255, w >> 16 & 255) / 255.0f, 1); } n = 0; break; }
                if (n < 6) { Todo c = q; c.o = x.p - x.ng * eps; c.near = 0; c.far = q.far - h.t; c.t0 = x.t; todo[n++] = c; } continue;
            }
            float3 wt = q.w;
            if (m.kind == CATCHER) {
                // what the lights would be, and what is left of them
                float all = 0, left = 0;
                for (int k = 0; k < lights_n; k++) {
                    device const Light& li = lights[mo.at.z + k]; int kind = int(li.pos.w); if (kind == 3) continue; float3 l; float far = 1e9f, e = 1;
                    if (kind == 0) l = -li.dir.xyz; else { l = li.pos.xyz - x.p; far = length(l); l /= far; int fall = int(li.more.y); float z = far / li.more.z; e = fall == 1 ? 1 / z : (fall == 2 ? 1 / (z * z) : 1.0f); if (kind == 2) { float c = dot(-l, li.dir.xyz); e *= li.color.w >= li.dir.w + 1e-6f ? smoothstep(li.dir.w, li.color.w, c) : step(li.dir.w, c); } }
                    float y = e * max(dot(x.n, l), 0.0f) * dot(li.color.xyz, float3(0.2126f, 0.7152f, 0.0722f)); all += y; if (y <= 0) continue;
                    if (shadows && li.more.w > 0) { float3 to = l; if (li.more.x > 0) { float3 ax, ay; sp_frame(l, ax, ay); float2 di = sp_disc(sp_draw(s, salt + uint(k) * 64u)) * li.more.x; to = kind == 0 ? normalize(l + ax * di.x + ay * di.y) : (li.pos.xyz + ax * di.x + ay * di.y - x.p); if (kind != 0) { far = length(to); to /= far; } } y *= 1 - li.more.w * (1 - sp_shadow(s, off, to, far)); }
                    left += y;
                }
                if (u.sky.w == 1 && shadows) { float2 rr = sp_draw(s, salt + 5); float3 ax, ay; sp_frame(x.n, ax, ay); float rad = sqrt(rr.x), ph = 2 * PI_ * rr.y; float3 dir = normalize(ax * (rad * cos(ph)) + ay * (rad * sin(ph)) + x.n * sqrt(max(1 - rr.x, 0.0f))); float y = dot(sp_sky(s, dir, sp_sky_lod(s, dot(x.n, dir) / PI_)), float3(0.2126f, 0.7152f, 0.0722f)); all += y; left += y * sp_shadow(s, off, dir, 1e9f); }
                alpha = all > 0 ? saturate(1 - left / all) * m.density : 0.0f; light += wt * m.color * alpha; if (q.eye) { cover += open * alpha; open *= 1 - alpha; }
                if (m.reflect > 0 && q.deep < bounces && n < 5) { Todo c; c.o = off; c.d = reflect(q.d, x.n); c.near = 0; c.far = 1e9f; c.w = wt * m.reflect; c.t0 = x.t; c.wide = 0; c.deep = bounces; c.eye = false; c.soft = q.soft; todo[n++] = c; }
                if (n < 6 && alpha < 0.998f) { Todo c = q; c.o = x.p - x.ng * eps; c.near = 0; c.far = q.far - h.t; c.t0 = x.t; c.w = wt * (1 - alpha); todo[n++] = c; }
                continue;
            }
            if (m.kind != PLAIN && alpha > 0) {
                bool phys = m.kind == PBR; float3 spec_all = phys ? sp_albedo(s, m.f0, m.nv, m.rough) : m.spec;
                float3 dif_all = phys ? m.color * ((1 - m.metal) * (m.ior0 > 0 ? 1 - sp_albedo(s, float3(m.ior0), m.nv, m.rough).x : 1.0f)) : m.color;
                got += u.ambient.xyz * (dif_all + (phys && (m.ior0 > 0 || m.metal > 0) ? spec_all : float3(0)));
                // (behind two surfaces one of the lights stands for all of them)
                int asked = go < 2 ? lights_n : min(lights_n, 1);
                for (int kk = 0; kk < asked; kk++) {
                    int k = go < 2 ? kk : min(int(sp_draw(s, salt + 9).x * lights_n), lights_n - 1);
                    device const Light& li = lights[mo.at.z + k]; int kind = int(li.pos.w); float3 c = li.color.xyz * (go < 2 ? 1.0f : float(lights_n));
                    if (kind == 3) { got += c * (dif_all + (phys ? spec_all : float3(0))); continue; }
                    float3 l; float far = 1e9f, e = 1; float3 to; float2 di = li.more.x > 0 ? sp_disc(sp_draw(s, salt + uint(k) * 64u)) * li.more.x : float2(0);
                    if (kind == 0) { l = -li.dir.xyz; if (li.more.x > 0) { float3 ax, ay; sp_frame(l, ax, ay); l = normalize(l + ax * di.x + ay * di.y); } }
                    else { to = li.pos.xyz - x.p; if (li.more.x > 0) { float3 ax, ay; sp_frame(normalize(to), ax, ay); to += ax * di.x + ay * di.y; } far = length(to); l = to / max(far, 1e-9f); int fall = int(li.more.y); float z = far / li.more.z; e = fall == 1 ? 1 / z : (fall == 2 ? 1 / (z * z) : 1.0f);
                        if (kind == 2) { float cc = dot(-l, li.dir.xyz); e *= li.color.w >= li.dir.w + 1e-6f ? smoothstep(li.dir.w, li.color.w, cc) : step(li.dir.w, cc); } }
                    if (e <= 0 || dot(m.n, l) <= 0 || dot(x.ng, l) <= 0) continue;
                    float3 y = sp_lit(s, m, l, x.v) * c * e; if (all(y <= 0)) continue;
                    if (shadows && li.more.w > 0) y *= 1 - li.more.w * (1 - sp_shadow(s, off, l, far));
                    got += y;
                }
                if (u.sky.w == 1 && any(dif_all > 1e-4f)) {
                    float2 rr = sp_draw(s, salt + 5); float3 ax, ay; sp_frame(m.n, ax, ay); float rad = sqrt(rr.x), ph = 2 * PI_ * rr.y; float3 dir = normalize(ax * (rad * cos(ph)) + ay * (rad * sin(ph)) + m.n * sqrt(max(1 - rr.x, 0.0f))); float nl = dot(m.n, dir);
                    if (dot(x.ng, dir) > 0) { float3 y = sp_sky(s, dir, sp_sky_lod(s, nl / PI_)); float3 k = phys ? m.color * sp_left(s, m, nl) : m.color; if (shadows) y *= sp_shadow(s, off, dir, 1e9f); got += y * k; }
                }
                // what is mirrored
                float3 w = phys ? float3(1) : m.spec * m.reflect; bool mirrors = phys ? (m.ior0 > 0 || m.metal > 0) : any(w > 0.002f);
                if (mirrors && n < 5 && (u.sky.w > 0 || bounces > 0) && q.deep <= bounces) {
                    float3 ax, ay; sp_frame(m.n, ax, ay); float3 vl = float3(dot(ax, x.v), dot(ay, x.v), max(dot(m.n, x.v), 1e-3f)); float3 hl = float3(0, 0, 1); float al = m.a; float pdf = 1e9f;
                    if (m.a > 1.5e-3f) { // normals of facets that are seen (E. Heitz, Sampling the GGX Distribution of Visible Normals, JCGT 7(4), 2018)
                        float2 rr = sp_draw(s, salt + 7); float3 vh = normalize(float3(al * vl.x, al * vl.y, vl.z)); float lq = vh.x * vh.x + vh.y * vh.y; float3 t1 = lq > 0 ? float3(-vh.y, vh.x, 0) / sqrt(lq) : float3(1, 0, 0), t2 = cross(vh, t1);
                        float rd = sqrt(rr.x), ph = 2 * PI_ * rr.y, p1 = rd * cos(ph), p2 = rd * sin(ph), sv = 0.5f * (1 + vh.z); p2 = (1 - sv) * sqrt(max(1 - p1 * p1, 0.0f)) + sv * p2;
                        float3 nh = p1 * t1 + p2 * t2 + sqrt(max(0.0f, 1 - p1 * p1 - p2 * p2)) * vh; hl = normalize(float3(al * nh.x, al * nh.y, max(0.0f, nh.z)));
                    }
                    float vhd = dot(vl, hl); float3 ll = 2 * vhd * hl - vl; if (ll.z > 0 && vhd > 0) {
                        float3 dir = normalize(ax * ll.x + ay * ll.y + m.n * ll.z); float a2 = al * al, nl = ll.z, nv = vl.z; float lv = sqrt(nv * nv * (1 - a2) + a2), l1 = sqrt(nl * nl * (1 - a2) + a2);
                        // shadowing of both over that of the eye
                        float g = nl * (nv + lv) / max(nl * lv + nv * l1, 1e-7f); float k = hl.z * hl.z * (a2 - 1) + 1, dd = a2 / (PI_ * k * k); pdf = m.a > 1.5e-3f ? dd / (2 * (nv + lv)) : 1e9f;
                        float3 fr = phys ? sp_fresnel(m.f0, vhd) * g * m.boost : w; float3 nw = wt * alpha * fr; float top = max(nw.x, max(nw.y, nw.z));
                        if (top > 0.002f && dot(x.ng, dir) > 0) {
                            if (q.deep < bounces) { Todo c; c.o = off; c.d = dir; c.near = 0; c.far = 1e9f; c.w = nw; c.t0 = x.t; c.wide = sp_sky_lod(s, pdf); c.deep = q.deep + 1; c.eye = false; c.soft = q.soft || m.a > 0.02f; todo[n++] = c; }
                            else if (u.sky.w > 0) light += nw * sp_sky(s, dir, sp_sky_lod(s, pdf)) * (shadows ? sp_shadow(s, off, dir, 1e9f) : 1.0f);
                        }
                    }
                }
            }
            float3 add = wt * got * alpha; if (q.soft && u.look2.x > 0) { /* (a mirror has no chance in it) */ float top = max(add.x, max(add.y, add.z)); if (top > u.look2.x) add *= u.look2.x / top; }
            light += add; if (q.eye) { cover += open * alpha; open *= 1 - alpha; }
            if (alpha < 0.998f && n < 6) { Todo c = q; c.o = x.p - x.ng * eps; c.near = 0; c.far = q.far - h.t; c.t0 = x.t; c.w = wt * (1 - alpha); todo[n++] = c; }
        }
        sum += pass != 0 ? aux : float4(light, cover);
    }
    sum /= float(N); if (pass == 0) sum *= u.look2.y; else { sum.xyz *= u.look2.y; sum.w *= u.look2.y; }
    if (!all(isfinite(sum))) sum = float4(0);
    out.write(float4(clamp(sum.xyz, -65504.0f, 65504.0f), saturate(sum.w)), at);
}
