// Blur effects. Optical and motion blurs integrate linear light; inputs and outputs are premultiplied code values.
constant int FC_MODE [[function_constant(0)]];   // path: 0 line, 1 spin, 2 zoom
constant int FC_EDGE [[function_constant(1)]];
constant int FC_LAST [[function_constant(2)]];   // encode the output

// light of a picture: what lies between two pixels is between their lights, not between their codes
kernel void bl_light(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) { o.write(to_linear(e, t.read(g)), g); }
struct PathU { float4 a; /* direction or centre (px), step, taps */ float4 b; /* borders of the input and the output beyond the picture (px), size of the picture */ float4 s; /* strength along x and y, their mean rate */ };
// one of two or three combs along a line, an arc or a ray, from the coarse to the fine: their product is a dense box. What the later ones need from
// outside of the picture the earlier ones have made there
kernel void bl_path(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant PathU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], constant float2x2* steps [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    float2 is = 1.0f / tsize(t), p = float2(g) + 0.5f - u.b.y, d = p - u.a.xy; float4 s = float4(0); int n = int(u.a.w);
    for (int i = 0; i < n; i++) {
        float2 k = steps[i][0], q;
        if (FC_MODE == 0) q = p + u.a.xy * k.x;
        else if (FC_MODE == 1) q = u.a.xy + float2(d.x * k.x - u.s.x * d.y * k.y, u.s.y * d.x * k.y + d.y * k.x);
        else q = u.a.xy + d * k;
        q = (q + u.b.x) * is; s += FC_EDGE == 1 ? t.sample(sMir, q, level(0)) : FC_EDGE == 2 ? t.sample(sRep, q, level(0)) : t.sample(sLin, q, level(0));
    }
    s /= float(n); o.write(FC_LAST ? shown(from_linear(e, s)) : s, g);
}
// the same in one go: the integral of what lies between the pixels. Along a straight piece inside of four pixels that is a quadratic: its middle, and a third of what it
// bends. A line is cut where it goes over into other four; arcs and rays are chords that stay within a ten-thousandth of a pixel of them
inline float2 path_at(constant PathU& u, float2 p, float2 d, float x) {
    if (FC_MODE == 0) return p + u.a.xy * x;
    if (FC_MODE == 1) { float w = u.s.z, c = cos(w * x), k = w > 1e-4f ? sin(w * x) / w : x; return u.a.xy + float2(d.x * c - u.s.x * d.y * k, u.s.y * d.x * k + d.y * c); }
    return u.a.xy + d * exp(x * u.s.xy);
}
inline int2 edge_at(int2 i, int2 n) {
    if (FC_EDGE == 1) { int2 m = ((i % (2 * n)) + 2 * n) % (2 * n); return select(2 * n - 1 - m, m, m < n); }
    if (FC_EDGE == 2) return ((i % n) + n) % n;
    return clamp(i, int2(0), n - 1);
}
kernel void bl_whole(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant PathU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const int2 size = int2(t.get_width(), t.get_height()); const float2 p = float2(g) + 0.5f, d = p - u.a.xy;
    const int n = FC_MODE == 0 ? 1 : clamp(int(ceil(abs(u.a.z) * length(d) * u.s.w / clamp(sqrt(length(d) * 0.0006f), 0.05f, 1.0f))), 1, 4096);
    float2 a = path_at(u, p, d, -0.5f * u.a.z) - 0.5f; int2 c = int2(floor(a)); float4 sum = float4(0);
#define AT(i, j) t.read(uint2(edge_at(c + int2(i, j), size)))
    float4 q00 = AT(0, 0), q10 = AT(1, 0), q01 = AT(0, 1), q11 = AT(1, 1);
    for (int i = 0; i < n; i++) {
        float2 b = path_at(u, p, d, (float(i + 1) / float(n) - 0.5f) * u.a.z) - 0.5f, v = b - a; float at = 0;
        for (int k = 0; k < 8192; k++) {
            float2 next = max(select((float2(c) + float2(v > 0.0f) - a) / v, float2(1e9f), v == 0.0f), at); float to = min(min(next.x, next.y), 1.0f), part = to - at;
            float2 f = a + v * (0.5f * (at + to)) - float2(c), r = v * (0.5f * part);
            sum += part * (mix(mix(q00, q10, f.x), mix(q01, q11, f.x), f.y) + (q00 - q10 - q01 + q11) * (r.x * r.y / 3.0f));
            if (to >= 1.0f) break;
            at = to; // into the next four: two of them are known
            if (next.x <= next.y) { if (v.x > 0) { c.x++; q00 = q10; q01 = q11; q10 = AT(1, 0); q11 = AT(1, 1); } else { c.x--; q10 = q00; q11 = q01; q00 = AT(0, 0); q01 = AT(0, 1); } }
            else { if (v.y > 0) { c.y++; q00 = q01; q10 = q11; q01 = AT(0, 1); q11 = AT(1, 1); } else { c.y--; q01 = q00; q11 = q10; q00 = AT(0, 0); q10 = AT(1, 0); } }
        }
        a = b;
    }
#undef AT
    o.write(shown(from_linear(e, sum / float(n))), g);
}
// ---- lens blur
struct LensU { float4 a; /* reduction, light of bright (1 = white), highlight boost, threshold */ };
// linear light at 1/f size, highlights raised so that small lamps open up into discs
kernel void bl_lens_prep(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant LensU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    uint f = uint(u.a.x); uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float4 s = float4(0);
    for (uint j = 0; j < f; j++) for (uint i = 0; i < f; i++) {
        float4 c = to_linear(e, t.read(min(g * f + uint2(i, j), m)));
        float l = max3(c.r, c.g, c.b); c.rgb *= 1 + u.a.z * sstep(u.a.w, max(u.a.w * 1.25f, 1.0f), l / u.a.y); s += c;
    }
    o.write(s / float(f * f), g);
}
kernel void bl_lens(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], constant float4* pts [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    float2 sz = tsize(t), is = 1.0f / sz, p = float2(g) + 0.5f; int n = int(u.x); float4 s = float4(0);
    if (u.y > 0) {
        // Towards the corners the barrel hides a part of the aperture: what is left is what two discs share, one of them moved outwards. (A tap is where the light
        // of this pixel comes from: the bokeh of a point is the aperture turned round)
        const float2 d = (p - sz * 0.5f) * 2 / length(sz) * u.y; float ws = 0;
        for (int i = 0; i < n; i++) { const float x = length(pts[i].xy * u.zw - d), w = pts[i].z * saturate((1 - x) / max(u.z, u.w) + 0.5f); if (w <= 0) continue; s += t.sample(sLin, edge_map(p + pts[i].xy, sz, FC_EDGE) * is, level(0)) * w; ws += w; }
        o.write(ws > 0 ? s / ws : t.sample(sLin, p * is, level(0)), g); return;
    }
    for (int i = 0; i < n; i++) s += t.sample(sLin, edge_map(p + pts[i].xy, sz, FC_EDGE) * is, level(0)) * pts[i].z;
    o.write(s, g);
}
// the working size enlarged to a pixel of the picture
inline float4 enlarged(texture2d<float> t, float k, uint2 g) {
    float4 c; if (k > 0.99f) c = t.read(g); else {
        // bicubic, kept within its neighbours: discs stay crisp without rims
        float2 is = 1.0f / tsize(t), p = (float2(g) + 0.5f) * k; int2 b = int2(floor(p - 0.5f)), m = int2(tsize(t)) - 1; float4 lo = float4(1e9f), hi = float4(-1e9f), v[4]; Taps s = taps_none();
        for (int k = 0; k < 4; k++) { v[k] = t.read(uint2(clamp(b + int2(k & 1, k >> 1), int2(0), m))); lo = min(lo, v[k]); hi = max(hi, v[k]); }
        taps_add(s, clamp(catmull(t, p, is), lo, hi), 1); c = taps_end(s, v, 4, true);
    }
    c.a = saturate(c.a); return c;
}
kernel void bl_encode_up(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) { o.write(from_linear(e, enlarged(t, u.x, g)), g); }
// ---- a lens that is tilted: how far its aperture is open at a place
struct FocusU { float4 a; /* centre px, axis (unit vector) */ float4 b; /* half of what is sharp px, feather px, ellipse, - */ };
inline float opened(float2 p, constant FocusU& f) { float2 d = p - f.a.xy; float x = dot(d, float2(-f.a.w, f.a.z)), y = dot(d, f.a.zw); return sstep(f.b.x, f.b.x + f.b.y, f.b.z < 0.5f ? abs(x) : length(float2(x, y * 0.6f))); }
struct LensFocusU { float4 u; FocusU f; };
kernel void bl_lens_focus(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant LensFocusU& v [[buffer(0)]], constant float4* pts [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    const float4 u = v.u; float2 sz = tsize(t), is = 1.0f / sz, p = float2(g) + 0.5f; const float m = opened(p, v.f); int n = int(u.x); float4 s = float4(0);
    if (m <= 0) { o.write(t.read(g), g); return; }
    const float2 d = (p - sz * 0.5f) * 2 / length(sz) * u.y; float ws = 0;
    for (int i = 0; i < n; i++) { const float w = u.y > 0 ? pts[i].z * saturate((1 - length(pts[i].xy * u.zw - d)) / max(u.z, u.w) + 0.5f) : pts[i].z; if (w <= 0) continue; s += t.sample(sLin, edge_map(p + pts[i].xy * m, sz, FC_EDGE) * is, level(0)) * w; ws += w; }
    o.write(ws > 0 ? s / ws : t.sample(sLin, p * is, level(0)), g);
}
struct EncodeFocusU { float4 u; /* 1/scale, radius px, scale, - */ FocusU f; };
kernel void bl_encode_focus(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> src [[texture(5)]], constant EncodeFocusU& v [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 own = src.read(g); const float r = opened(float2(g) + 0.5f, v.f) * v.u.y, k = sstep(0.35f, 1.0f, r / max(v.u.z, 1.0f)); if (k <= 0) { o.write(own, g); return; }
    const float4 c = enlarged(t, v.u.x, g); o.write(from_linear(e, k < 1 ? mix(to_linear(e, own), c, k) : c), g);
}
// ---- tilt shift: the blur radius follows a focus mask; neighbouring Gaussian levels are mixed so that their variances add up exactly
struct TiltU { float4 a; /* centre px, axis (unit vector) */ float4 b; /* focus half width px, feather px, shape, saturation */ float4 s; /* sigmas of the four levels, output px */ float4 f; /* 1 / scale of the levels */ };
kernel void bl_tilt(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> l0 [[texture(5)]], texture2d<float> l1 [[texture(6)]], texture2d<float> l2 [[texture(7)]], texture2d<float> l3 [[texture(8)]],
                    constant TiltU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = float2(g) + 0.5f, d = p - u.a.xy; float x = dot(d, float2(-u.a.w, u.a.z)), y = dot(d, u.a.zw);
    float r = u.b.z < 0.5f ? abs(x) : length(float2(x, y * 0.6f));
    float m = sstep(u.b.x, u.b.x + max(u.b.y, 1.0f), r), sg = u.s.w * m * m, v = sg * sg; float4 c0 = t.read(g); float4 c = to_linear(e, c0);
    if (m > 0) {
        float4 b0 = bspline(l0, p * u.f.x, 1.0f / tsize(l0)), b1 = bspline(l1, p * u.f.y, 1.0f / tsize(l1)), b2 = bspline(l2, p * u.f.z, 1.0f / tsize(l2)), b3 = bspline(l3, p * u.f.w, 1.0f / tsize(l3)); float4 q = u.s * u.s;
        if (v < q.x) c = mix(c, b0, v / q.x); else if (v < q.y) c = mix(b0, b1, (v - q.x) / (q.y - q.x)); else if (v < q.z) c = mix(b1, b2, (v - q.y) / (q.z - q.y)); else c = mix(b2, b3, saturate((v - q.z) / (q.w - q.z)));
    }
    if (u.b.w != 0) { float l = dot(c.rgb, e.luma.rgb); c.rgb = max(l + (c.rgb - l) * (1 + u.b.w), 0.0f); }
    o.write(m > 0 || u.b.w != 0 ? from_linear(e, c) : c0, g);
}
// ---- soft focus
struct SoftU { float4 a; /* amount, favour highlights, contrast, 1/scale */ };
kernel void bl_soft(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> b [[texture(5)]], constant SoftU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g), c = to_linear(e, s), h = bspline(b, (float2(g) + 0.5f) * u.a.w, 1.0f / tsize(b)); if (h.a > 1e-4f) h *= c.a / h.a;
    float l = dot(h.rgb, e.luma.rgb), w = u.a.x * mix(1.0f, sstep(0.02f, 0.6f, l), u.a.y);
    // the sharp picture keeps its outlines, the blurred one veils it: between a plain mix and a screen
    float3 veil = mix(h.rgb, c.rgb + h.rgb - c.rgb * min(h.rgb, 1.0f), 0.45f); c.rgb = mix(c.rgb, veil, w);
    float4 r = from_linear(e, c);
    if (u.a.z != 0 && r.a > 1e-4f) { float m = e.info.x; r.rgb = (m + (r.rgb / r.a - m) * (1 + u.a.z)) * r.a; }
    o.write(r, g);
}
