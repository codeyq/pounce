// Faces by their points: what is moved (shape), what is made smoother, brighter, of another colour (regions). Nothing beyond the face and its soft edge changes.
struct FaceU { float4 box; /* first pixel, size of what is drawn */ float4 mid; /* middle, half distance of the eyes as a vector, px */ float4 a; /* counts, slim, jaw, nose */ float4 b; /* eyes, lips, smooth, shine */ float4 c; /* forehead, cheeks, blush, eyes bright */ float4 d; /* eyes clear, circles, lips amount, teeth */ float4 blush, lips; /* linear */ float4 e; /* show, white, -, - */ };
// points of a face, px of the frame
constant int F_LE = 0, F_RE = 8, F_LB = 16, F_RB = 21, F_NO = 26, F_LI = 32, F_MO = 44, F_CO = 52;
inline float2 fp(constant float4* q, int i) { return i & 1 ? q[i >> 1].zw : q[i >> 1].xy; }
// distance to a closed line of points, below 0 inside
inline float fc_inside(constant float4* q, int from, int n, float2 p) {
    float d = 1e9f; bool in = false; for (int i = 0, j = n - 1; i < n; j = i++) { const float2 a = fp(q, from + i), b = fp(q, from + j), e = b - a, w = p - a; const float2 k = w - e * saturate(dot(w, e) / max(dot(e, e), 1e-6f)); d = min(d, dot(k, k)); if ((a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x) in = !in; }
    return (in ? -1.0f : 1.0f) * sqrt(d);
}
// the face: its contour, closed above the brows by the half of an ellipse that goes on as its ends do
struct Frame { float2 o, x, y; float s; };
inline Frame fc_frame(constant FaceU& u) { Frame f; f.o = u.mid.xy; f.s = max(length(u.mid.zw), 1e-3f); f.x = u.mid.zw / f.s; f.y = float2(-f.x.y, f.x.x); return f; }
inline float2 fc_own(Frame f, float2 p) { const float2 d = p - f.o; return float2(dot(d, f.x), dot(d, f.y)) / f.s; }
inline float fc_face(constant float4* q, constant FaceU& u, float2 p) {
    const Frame f = fc_frame(u); const float2 a = fp(q, F_CO), b = fp(q, F_CO + 14); float d = 1e9f; bool in = false; const int up = 10, n = 15 + up; const float2 m = (a + b) * 0.5f, r = (b - a) * 0.5f, top = -f.y * length(r) * 1.15f; float2 last = float2(0);
    for (int i = 0; i <= n; i++) { float2 v; const int k = i % n; if (k < 15) v = fp(q, F_CO + k); else { const float t = float(k - 14) / float(up + 1) * M_PI_F; v = m + r * cos(t) + top * sin(t); } if (i > 0) { const float2 e = last - v, w = p - v; const float2 z = w - e * saturate(dot(w, e) / max(dot(e, e), 1e-6f)); d = min(d, dot(z, z)); if ((v.y > p.y) != (last.y > p.y) && p.x < (last.x - v.x) * (p.y - v.y) / (last.y - v.y) + v.x) in = !in; } last = v; }
    return (in ? -1.0f : 1.0f) * sqrt(d);
}
inline float2 fc_mean(constant float4* q, int from, int n) { float2 s = float2(0); for (int i = 0; i < n; i++) s += fp(q, from + i); return s / float(n); }
inline float bump(float r) { r = saturate(1 - r * r); return r * r; }
// ---- shape: where what is seen at a place came from
kernel void fc_warp(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant FaceU& u [[buffer(0)]], constant float4* q [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    const uint2 at = g + uint2(u.box.xy); if (at.x >= o.get_width() || at.y >= o.get_height()) return; const float2 p = float2(at) + 0.5f; const Frame f = fc_frame(u); float2 q0 = p;
    const float2 le = fc_mean(q, F_LE, 8), re = fc_mean(q, F_RE, 8), li = fc_mean(q, F_LI, 12), no = fc_mean(q, F_NO, 6);
    if (u.b.x != 0) { for (int k = 0; k < 2; k++) { const float2 c = k ? re : le, d = p - c; const float R = f.s * 0.72f; q0 -= d * (u.b.x * 0.32f * bump(length(d) / R)); } }
    if (u.b.y != 0) { const float2 d = p - li; const float w = max(distance(fp(q, F_LI), fp(q, F_LI + 6)), f.s * 0.6f); const float2 e = float2(dot(d, f.x) / (w * 0.95f), dot(d, f.y) / (w * 0.62f)); q0 -= (f.y * dot(d, f.y) * 0.4f + f.x * dot(d, f.x) * 0.12f) * (u.b.y * bump(length(e))); }
    if (u.a.w != 0) { const float2 d = p - no; const float2 e = float2(dot(d, f.x) / (f.s * 0.85f), dot(d, f.y) / (f.s * 0.8f)); q0 += f.x * dot(d, f.x) * (u.a.w * 0.35f * bump(length(e))); }
    if (u.a.y != 0 || u.a.z != 0) { const float2 m = (fp(q, F_CO) + fp(q, F_CO + 14)) * 0.5f; for (int i = 0; i < 15; i++) { const float2 c = fp(q, F_CO + i); const float down = saturate(1 - abs(float(i) - 7) / 5.0f), side = saturate(abs(float(i) - 7) / 4.0f) * saturate((8.5f - abs(float(i) - 7)) / 2.0f); const float2 ax = f.x * dot(m - c, f.x), d = p - c; const float w = bump(length(d) / (f.s * 0.8f)); q0 -= ax * (u.a.y * 0.085f * side * w) - f.y * f.s * (u.a.z * 0.07f * down * w) + ax * (u.a.z * 0.05f * down * w); } }
    // (a picture that is sharpened between its pixels goes beyond what it was made of, also in how much of a pixel it covers)
    const float2 sz = tsize(t); float4 c = all(abs(q0 - p) < 1e-4f) ? t.read(at) : catmull(t, q0, 1.0f / sz); c.a = saturate(c.a); o.write(c, at);
}
// ---- regions: face skin (without eyes, brows, lips), eyes, lips, mouth
struct Reg { float skin, eye, lips, mouth; };
inline Reg fc_regions(constant float4* q, constant FaceU& u, float2 p) {
    const Frame f = fc_frame(u); Reg r; const float s = f.s; const float face = sstep(0.1f * s, -0.35f * s, fc_face(q, u, p));
    const float e = min(fc_inside(q, F_LE, 8, p), fc_inside(q, F_RE, 8, p)), l = fc_inside(q, F_LI, 12, p), m = fc_inside(q, F_MO, 8, p); r.eye = sstep(0.04f * s, -0.04f * s, e); const float soft = 0.05f * s; r.lips = sstep(soft, -soft, l) * sstep(-soft * 0.6f, soft * 0.6f, m); r.mouth = sstep(soft * 0.4f, -soft * 0.6f, m);
    float brow = 1e9f; for (int b = 0; b < 2; b++) for (int i = 0; i < 4; i++) { const float2 a = fp(q, (b ? F_RB : F_LB) + i), c = fp(q, (b ? F_RB : F_LB) + i + 1), v = c - a, w = p - a; brow = min(brow, distance(w, v * saturate(dot(w, v) / max(dot(v, v), 1e-6f)))); }
    r.skin = face * sstep(0.02f * s, 0.16f * s, e) * sstep(0.02f * s, 0.12f * s, l) * sstep(0.08f * s, 0.22f * s, brow); return r;
}
kernel void fc_show(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant FaceU& u [[buffer(0)]], constant float4* q [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    const uint2 at = g + uint2(u.box.xy); if (at.x >= o.get_width() || at.y >= o.get_height()) return; const Reg r = fc_regions(q, u, float2(at) + 0.5f); const float4 c = t.read(at); o.write(float4((float3(0.15f, 0.55f, 0.2f) * r.skin + float3(0.2f, 0.4f, 1) * r.eye + float3(1, 0.2f, 0.25f) * r.lips + float3(1) * r.mouth) * (u.e.y * c.a * u.a.x), c.a), at);
}
// ---- skin, eyes, mouth. f1: a little blurred, f2: more, f3: wide (all premultiplied code values)
kernel void fc_retouch(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> f1 [[texture(5)]], texture2d<float> f2 [[texture(6)]], texture2d<float> f3 [[texture(7)]], constant FaceU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], constant float4* q [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    const uint2 at = g + uint2(u.box.xy); if (at.x >= o.get_width() || at.y >= o.get_height()) return; const float4 c = t.read(at); const float2 p = float2(at) + 0.5f; const Frame f = fc_frame(u); const float2 own = fc_own(f, p); if (c.a <= 1e-5f) { o.write(c, at); return; }
    const Reg r = fc_regions(q, u, p); const float A = u.a.x; float3 v = c.rgb / c.a; const float4 a1 = f1.read(at), a2 = f2.read(at), a3 = f3.read(at); const float3 b1 = a1.rgb / max(a1.a, 1e-4f), b2 = a2.rgb / max(a2.a, 1e-4f), b3 = a3.rgb / max(a3.a, 1e-4f); const float amp = code_amp(e);
    // skin: what is between its grain and its form (spots, pores, lines) is taken out; what is large there is a feature
    if (u.b.z > 0) { const float3 mid = b1 - b2; const float3 k = 1 - sstep(0.05f * amp, 0.16f * amp, abs(mid)); v -= mid * k * (u.b.z * r.skin * A); const float3 fine = v - (b1 - mid * k * (u.b.z * r.skin * A)); v -= fine * (u.b.z * u.b.z * 0.55f * r.skin * A) * (1 - sstep(0.03f * amp, 0.12f * amp, abs(fine))); }
    if (u.b.w > 0) { const float y = dot(v, e.luma.rgb), m = dot(b3, e.luma.rgb), over = max(y - m - 0.02f * amp, 0.0f); v -= (over * u.b.w * 0.75f * r.skin * A) * mix(float3(1), float3(1.08f, 1.0f, 0.9f), 0.6f); }
    const float brow = min(dot(fc_mean(q, F_LB, 5) - f.o, f.y), dot(fc_mean(q, F_RB, 5) - f.o, f.y)) / f.s;
    if (u.c.x != 0) { const float w = r.skin * sstep(brow + 0.05f, brow - 0.45f, own.y) * A; if (w > 0) v = from_linear(e, float4(to_linear(e, float4(v, 1)).rgb * exp2(u.c.x * 0.8f * w), 1)).rgb; }
    if (u.c.y != 0 || u.c.z > 0) {
        const float2 no = fc_mean(q, F_NO, 6), li = fc_mean(q, F_LI, 12); float w = 0; for (int k = 0; k < 2; k++) { const float2 ey = fc_mean(q, k ? F_RE : F_LE, 8); const float2 out = fp(q, F_CO + (k ? 11 : 3)); const float2 m = mix(mix(ey, out, 0.35f), mix(no, li, 0.2f), 0.18f) + f.y * f.s * 0.1f; const float2 d = p - m; w = max(w, bump(length(float2(dot(d, f.x) / (f.s * 0.75f), dot(d, f.y) / (f.s * 0.55f))))); } w *= r.skin * A; if (w > 0) {
        float3 l = to_linear(e, float4(v, 1)).rgb * exp2(u.c.y * 0.8f * w); if (u.c.z > 0) { const float y = dot(l, e.luma.rgb), by = max(dot(u.blush.rgb, e.luma.rgb), 1e-3f); l = mix(l, u.blush.rgb * (y / by), u.c.z * 0.45f * w); } v = from_linear(e, float4(l, 1)).rgb; }
    }
    if (u.d.y > 0) { float w = 0; for (int k = 0; k < 2; k++) { const float2 m = fc_mean(q, k ? F_RE : F_LE, 8) + f.y * f.s * 0.42f, d = p - m; w = max(w, bump(length(float2(dot(d, f.x) / (f.s * 0.62f), dot(d, f.y) / (f.s * 0.3f))))); } const float y = dot(v, e.luma.rgb), m = dot(b3, e.luma.rgb); v += (max(m - y, 0.0f) * u.d.y * 0.8f * w * r.skin * A); }
    if (r.eye > 0 && (u.c.w != 0 || u.d.x > 0)) { float3 l = to_linear(e, float4(v, 1)).rgb; const float mx = max3(l.r, l.g, l.b), mn = min(l.r, min(l.g, l.b)); const float white = 1 - saturate((mx - mn) / max(mx, 1e-4f) * 1.6f); l *= exp2(u.c.w * mix(0.35f, 0.9f, white) * r.eye * A); if (u.d.x > 0) { const float3 d = v - b1; l = max(l + (enc_decode(e, v + d * (1.6f * u.d.x)) - enc_decode(e, v)) * r.eye * A, 0.0f); } v = from_linear(e, float4(l, 1)).rgb; }
    if (u.d.z > 0 && r.lips > 0) { float3 l = to_linear(e, float4(v, 1)).rgb; const float y = dot(l, e.luma.rgb), by = max(dot(u.lips.rgb, e.luma.rgb), 1e-3f); l = mix(l, u.lips.rgb * mix(1.0f, y / by, 0.75f), u.d.z * 0.8f * r.lips * A); v = from_linear(e, float4(l, 1)).rgb; }
    if (u.d.w > 0 && r.mouth > 0) { float3 l = to_linear(e, float4(v, 1)).rgb; const float y = dot(l, e.luma.rgb), mx = max3(l.r, l.g, l.b), sat = (mx - min(l.r, min(l.g, l.b))) / max(mx, 1e-4f); const float lip = dot(enc_decode(e, b3), e.luma.rgb); const float w = sstep(0.9f, 0.45f, sat) * sstep(0.25f * lip, 0.6f * lip, y) * r.mouth * u.d.w * A; l = mix(l, float3(y) * float3(0.99f, 1.0f, 1.03f), 0.85f * w) * exp2(0.55f * w); v = from_linear(e, float4(l, 1)).rgb; }
    o.write(float4(v * c.a, c.a), at);
}
kernel void fc_copy(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { o.write(t.read(g), g); }
