// The apparent age of a face: the square that the network sees, what it makes of it put back inside a soft mask of the face. Nothing where that mask is 0
// changes.
struct AgeU { float4 box; /* first pixel, size of what is drawn */ float4 sq; /* top left corner of the square, its top edge as a vector (px) */ float4 net; /* side (px of the network), px of the frame per px of it, mix, amount */ float4 shown; /* colour of the mask, white x how much the face counts */ };
// points of a face, px of the frame (`pn_vision::landmarks`)
constant int FA_CO = 52;
inline float2 fa_p(constant float4* q, int i) { return i & 1 ? q[i >> 1].zw : q[i >> 1].xy; }
// where a place of the frame is in the square: 0..1 of its side
inline float2 fa_in(constant AgeU& u, float2 p) { const float2 x = u.sq.zw, y = float2(-x.y, x.x), d = p - u.sq.xy; const float k2 = max(dot(x, x), 1e-6f); return float2(dot(d, x), dot(d, y)) / k2; }
// the face: its contour, closed above the brows by the half of an ellipse that goes on as its ends do (as the face retouch has it); below 0 inside
inline float fa_outline(constant float4* q, float2 up, float2 p) {
    const float2 a = fa_p(q, FA_CO), b = fa_p(q, FA_CO + 14), m = (a + b) * 0.5f, r = (b - a) * 0.5f, top = up * length(r) * 1.15f; const int n = 15 + 10; float d = 1e9f; bool in = false; float2 last = float2(0);
    for (int i = 0; i <= n; i++) { float2 v; const int k = i % n; if (k < 15) v = fa_p(q, FA_CO + k); else { const float t = float(k - 14) / 11.0f * M_PI_F; v = m + r * cos(t) + top * sin(t); } if (i > 0) { const float2 e = last - v, w = p - v; const float2 z = w - e * saturate(dot(w, e) / max(dot(e, e), 1e-6f)); d = min(d, dot(z, z)); if ((v.y > p.y) != (last.y > p.y) && p.x < (last.x - v.x) * (p.y - v.y) / (last.y - v.y) + v.x) in = !in; } last = v; }
    return (in ? -1.0f : 1.0f) * sqrt(d);
}
// how much of what the network makes is taken at a place: inside the face (soft at its edge, a little beyond it), and within the square (soft at its border).
// The eyes are a quarter of the square apart (`Square` of face_age.rs)
inline float fa_mask(constant float4* q, constant AgeU& u, float2 p) {
    const float2 s = fa_in(u, p); if (any(s <= 0.0f) || any(s >= 1.0f)) return 0.0f;
    const float half_eyes = length(u.sq.zw) * 0.125f, e = 0.08f; const float2 up = -normalize(float2(-u.sq.w, u.sq.z));
    const float face = sstep(0.1f * half_eyes, -0.35f * half_eyes, fa_outline(q, up, p));
    return face * sstep(0.0f, e, s.x) * sstep(1.0f, 1.0f - e, s.x) * sstep(0.0f, e, s.y) * sstep(1.0f, 1.0f - e, s.y);
}
// The network sees the face as a display shows it: light of Rec. 709 encoded as sRGB (IEC 61966-2-1:1999, 5.2), what it was taught on; the same curve goes on
// above 1 and mirrored below 0, so that a pixel goes there and back as it was. (Light of a scene or of HDR counts 1 as the white of a display.)
inline float3 fa_srgb(float3 l) { const float3 a = abs(l); return sign(l) * select(1.055f * powr(a, 1.0f / 2.4f) - 0.055f, 12.92f * a, a <= 0.0031308f); }
inline float3 fa_linear(float3 v) { const float3 a = abs(v); return sign(v) * select(powr((a + 0.055f) / 1.055f, 2.4f), a / 12.92f, a <= 0.04045f); }
inline float3 fa_shown(constant EncU& e, float3 v) { return fa_srgb(e.to709 * enc_decode(e, v)); }
inline float3 fa_back(constant EncU& e, float3 d) { return enc_encode(e, e.from709 * fa_linear(d)); }
// ---- what the network sees: red, green, blue from 0 to 1 and the amount, for every place of the square ([y][x], one layer of four)
kernel void fa_seen(texture2d<float> t [[texture(4)]], constant AgeU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], device half4* a [[buffer(3)]], uint2 g [[thread_position_in_grid]]) {
    const uint side = uint(u.net.x); if (g.x >= side || g.y >= side) return; const float2 x = u.sq.zw, y = float2(-x.y, x.x), isz = 1.0f / tsize(t);
    // (a face that is larger than the square is averaged over each of its places)
    const int n = clamp(int(ceil(u.net.y)), 1, 4); float4 c = float4(0);
    for (int j = 0; j < n; j++) for (int i = 0; i < n; i++) { const float2 s = (float2(g) + (float2(i, j) + 0.5f) / float(n)) / float(side); c += t.sample(sLin, (u.sq.xy + x * s.x + y * s.y) * isz, level(0)); }
    c /= float(n * n);
    const float3 v = c.a > 1e-5f ? saturate(fa_shown(e, c.rgb / c.a)) : float3(0);
    a[g.y * side + g.x] = half4(half3(v), half(u.net.w));
}
// what the network made at a place of the square (0..1 of its side), between its four nearest
inline float3 fa_made(device const half4* b, uint side, float2 s) {
    const float2 f = s * float(side) - 0.5f, i = floor(f), w = f - i; const int n = int(side) - 1;
    const int x0 = clamp(int(i.x), 0, n), y0 = clamp(int(i.y), 0, n), x1 = clamp(int(i.x) + 1, 0, n), y1 = clamp(int(i.y) + 1, 0, n);
    const float3 a = float3(b[y0 * side + x0].rgb), c = float3(b[y0 * side + x1].rgb), d = float3(b[y1 * side + x0].rgb), h = float3(b[y1 * side + x1].rgb);
    return mix(mix(a, c, w.x), mix(d, h, w.x), w.y);
}
// ---- what it adds, inside the face
kernel void fa_put(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant AgeU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], constant float4* q [[buffer(2)]], device const half4* b [[buffer(3)]], uint2 g [[thread_position_in_grid]]) {
    const uint2 at = g + uint2(u.box.xy); if (at.x >= o.get_width() || at.y >= o.get_height()) return; const float2 p = float2(at) + 0.5f;
    const float m = fa_mask(q, u, p) * u.net.z; const float4 c = t.read(at);
    // (where it is 0 the picture is as it came: `o` is a copy of it)
    if (m <= 0.0f || c.a <= 1e-5f) return;
    const float3 d = fa_shown(e, c.rgb / c.a) + fa_made(b, uint(u.net.x), fa_in(u, p)) * m;
    o.write(float4(fa_back(e, d) * c.a, c.a), at);
}
kernel void fa_copy(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { o.write(t.read(g), g); }
// ---- the mask of each face, in a colour of its own (over what is shown of the others). Wherever the effect may change a pixel at all it is seen (at least
// 1/128 of its colour): what is black there is not touched.
kernel void fa_show(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> was [[texture(5)]], constant AgeU& u [[buffer(0)]], constant float4* q [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    const float4 w = was.read(g); const float2 lo = u.box.xy, hi = u.box.xy + u.box.zw; const float2 p = float2(g) + 0.5f;
    if (any(p < lo) || any(p > hi)) { o.write(w, g); return; }
    const float m = fa_mask(q, u, p), a = t.read(g).a; if (m <= 0.0f) { o.write(w, g); return; }
    o.write(float4(max(w.rgb, u.shown.rgb * (max(m, 1.0f / 128.0f) * u.shown.w * a)), w.a), g);
}
