// Warps by hand. What is computed for a pixel is where the picture is read there.
constant int FC_MODE [[function_constant(0)]];
constant int FC_EDGE [[function_constant(1)]];
inline float4 bd_fetch(texture2d<float> t, float2 p, float2 dx, float2 dy) {
    const float2 sz = tsize(t), is = 1.0f / sz; const float r = max(length(dx), length(dy)); float k = 1;
    // where nothing is outside a pixel of the output is covered as far as it lies inside
    if (FC_EDGE == 3) { const float2 slope = float2(length(float2(dx.x, dy.x)), length(float2(dx.y, dy.y))), d = min(p, sz - p) / max(slope, 1e-4f) + 0.5f; k = saturate(d.x) * saturate(d.y); if (k <= 0) return float4(0); }
    if (r < 1.35f || !(r < 1e6f)) return catmull_pm(t, edge_map(p, sz, FC_EDGE), is) * k;
    const int n = int(clamp(ceil(r * 1.2f), 2.0f, 6.0f)); float4 s = float4(0);
    for (int j = 0; j < n; j++) for (int i = 0; i < n; i++) s += t.sample(sLin, edge_map(p + dx * ((float(i) + 0.5f) / float(n) - 0.5f) + dy * ((float(j) + 0.5f) / float(n) - 0.5f), sz, FC_EDGE) * is, level(0));
    return s * (k / float(n * n));
}
// ---- pins: the similarity that takes where the pins are to where they were, weighted by how near they are (moving least squares)
struct PinU { float4 a; /* count */ float4 pin[6]; /* to px, from px */ };
inline float2 pinned(float2 v, constant PinU& u) {
    const int n = int(u.a.x); float W = 0; float2 p = float2(0), q = float2(0); float w[6];
    for (int i = 0; i < n; i++) { const float2 d = u.pin[i].xy - v; w[i] = 1 / (dot(d, d) + 1e-3f); W += w[i]; p += u.pin[i].xy * w[i]; q += u.pin[i].zw * w[i]; }
    p /= W; q /= W; float2 m = float2(0); float mu = 0;
    for (int i = 0; i < n; i++) { const float2 a = u.pin[i].xy - p, b = u.pin[i].zw - q; m += w[i] * float2(dot(a, b), a.x * b.y - a.y * b.x); mu += w[i] * dot(a, a); }
    const float2 d = v - p; if (mu < 1e-9f) return q + d; m /= mu; return q + float2(m.x * d.x - m.y * d.y, m.y * d.x + m.x * d.y);
}
kernel void bd_pin(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant PinU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 p = float2(g) + 0.5f, q = pinned(p, u); if (all(abs(q - p) < 1e-3f)) { o.write(shown(t.read(g)), g); return; }
    o.write(shown(bd_fetch(t, q, pinned(p + float2(1, 0), u) - q, pinned(p + float2(0, 1), u) - q)), g);
}
// ---- four curves around a picture: a patch that goes evenly from side to side (Coons); where a pixel lies in it is found by Newton's method
struct CurveU { float4 top[2], bottom[2], left[2], right[2]; /* points of a cubic, px: two each */ float4 a; /* size px */ };
inline float2 cubic(constant float4* c, float t, thread float2& d) {
    const float s = 1 - t; d = 3 * (s * s * (c[0].zw - c[0].xy) + 2 * s * t * (c[1].xy - c[0].zw) + t * t * (c[1].zw - c[1].xy));
    return s * s * s * c[0].xy + 3 * s * s * t * c[0].zw + 3 * s * t * t * c[1].xy + t * t * t * c[1].zw;
}
inline float2 patch_at(constant CurveU& c, float2 k, thread float2& du, thread float2& dv) {
    float2 dt, db, dl, dr; const float u = k.x, v = k.y; const float2 T = cubic(c.top, u, dt), B = cubic(c.bottom, u, db), L = cubic(c.left, v, dl), R = cubic(c.right, v, dr);
    const float2 tl = c.top[0].xy, tr = c.top[1].zw, bl = c.bottom[0].xy, br = c.bottom[1].zw; const float2 m = mix(mix(tl, tr, u), mix(bl, br, u), v);
    du = mix(dt, db, v) + R - L - mix(tr - tl, br - bl, v); dv = B - T + mix(dl, dr, u) - mix(bl - tl, br - tr, u);
    return mix(T, B, v) + mix(L, R, u) - m;
}
// where in the picture (px) a place of the output lies, and how that changes a pixel to the right and one down
inline float2 patch_inv(constant CurveU& c, float2 p, thread float2& dx, thread float2& dy) {
    float2 best = p / c.a.xy; float off = 1e9f;
    for (int s = 0; s < 3 && off > 0.05f; s++) {
        float2 k = s == 0 ? p / c.a.xy : s == 1 ? float2(0.5f) : clamp(p / c.a.xy, 0.1f, 0.9f), du, dv;
        for (int i = 0; i < 14; i++) {
            const float2 e = patch_at(c, k, du, dv) - p; const float l = length(e), det = du.x * dv.y - du.y * dv.x;
            if (abs(det) < 1e-6f) break;
            if (l < off) { off = l; best = k; dx = c.a.xy * float2(dv.y, -du.y) / det; dy = c.a.xy * float2(-dv.x, du.x) / det; } if (l < 0.01f) break;
            k -= clamp(float2(e.x * dv.y - e.y * dv.x, du.x * e.y - du.y * e.x) / det, -0.3f, 0.3f);
        }
    }
    // what cannot be reached lies far outside
    return off < 0.5f ? best * c.a.xy : float2(-1e5f);
}
kernel void bd_curves(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant CurveU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 dx = float2(1, 0), dy = float2(0, 1); const float2 q = patch_inv(u, float2(g) + 0.5f, dx, dy); if (q.x < -5e4f) { o.write(float4(0), g); return; }
    o.write(shown(bd_fetch(t, q, dx, dy)), g);
}
