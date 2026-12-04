// Repairs of pictures by the frames around them and by what is beside: dust, dead pixels, patches, frames, things that are taken away.
constant int FC_MODE [[function_constant(0)]];
struct RpU { float4 a; float4 b; float4 c; };
inline float3 rp_at(texture2d<float> t, int2 p) { const float4 c = t.read(uint2(clamp(p, int2(0), int2(t.get_width(), t.get_height()) - 1))); return c.rgb; }
// ---- a frame brought to where things are in this one; what comes from outside of the frame is not there (alpha of the mask). f: pixels of the motion's own size
kernel void rp_warp(texture2d<float, access::write> o [[texture(0)]], texture2d<float, access::write> there [[texture(1)]], texture2d<float> t [[texture(4)]], texture2d<float> f [[texture(5)]], texture2d<float> m [[texture(6)]], constant RpU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 sz = tsize(t), p = float2(g) + 0.5f, v = f.sample(sLin, p / sz, level(0)).rg * (sz / tsize(f)), q = p + v; const bool in = all(q > 0) && all(q < sz);
    const float4 w = catmull(t, q, 1.0f / sz); o.write(w, g); float c = in && w.a > 0.5f ? 1.0f : 0.0f; // (beyond the picture of a clip that is turned or smaller nothing is seen either)
    // what something covers there is not seen there
    if (FC_MODE == 1) c *= 1 - sstep(0.02f, 0.3f, m.sample(sLin, q / sz, level(0)).r); there.write(float4(c), g);
}
// ---- a spike: lighter or darker than anything near it in the frame before and in the one after, which look alike
struct DustU { float4 a; /* threshold, 0 any 1 dark 2 bright, - , - */ };
kernel void rp_spike(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> a [[texture(5)]], texture2d<float> b [[texture(6)]], texture2d<float> ia [[texture(7)]], texture2d<float> ib [[texture(8)]], constant DustU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const int2 p = int2(g); if (ia.read(g).r < 0.5f || ib.read(g).r < 0.5f) { o.write(float4(0), g); return; }
    float3 lo = float3(1e9f), hi = float3(-1e9f); float far = 0;
    for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) { const float3 x = rp_at(a, p + int2(i, j)), y = rp_at(b, p + int2(i, j)); lo = min(lo, min(x, y)); hi = max(hi, max(x, y)); const float3 d = abs(x - y); far += max3(d.r, d.g, d.b); }
    const float3 c = t.read(g).rgb, up = c - hi, dn = lo - c; const float bright = max(max3(up.r, up.g, up.b), 0.0f), dark = max(max3(dn.r, dn.g, dn.b), 0.0f);
    float e = u.a.y < 0.5f ? max(bright, dark) : u.a.y < 1.5f ? dark : bright;
    // where the two are unlike each other nothing is known
    const float T = u.a.x + far / 9 * 0.9f; o.write(float4(sstep(T, T * 1.6f, e)), g);
}
kernel void rp_off(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> a [[texture(5)]], texture2d<float> b [[texture(6)]], constant DustU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float3 c = t.read(g).rgb, x = abs(c - a.read(g).rgb), y = abs(c - b.read(g).rgb); o.write(float4(sstep(u.a.x, u.a.x * 1.5f, max(max3(x.r, x.g, x.b), max3(y.r, y.g, y.b)))), g);
}
kernel void rp_gone(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> a [[texture(5)]], texture2d<float> seen [[texture(6)]], texture2d<float> m [[texture(7)]], constant DustU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float3 x = abs(t.read(g).rgb - a.read(g).rgb); o.write(float4(max(max(m.read(g).r, 1 - seen.read(g).r), sstep(u.a.x, u.a.x * 1.6f, max3(x.r, x.g, x.b)))), g);
}
// one motion, then another one
kernel void rp_chain(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], uint2 g [[thread_position_in_grid]]) {
    const float2 v = a.read(g).rg; o.write(float4(v + b.sample(sLin, (float2(g) + 0.5f + v) / tsize(b), level(0)).rg, 0, 0), g);
}
// what is wider than dust is something else: the mean of the mask over its largest size is nearly one
kernel void rp_small(texture2d<float, access::write> o [[texture(0)]], texture2d<float> m [[texture(4)]], texture2d<float> wide [[texture(5)]], texture2d<float> back [[texture(6)]], uint2 g [[thread_position_in_grid]]) {
    (void)wide; o.write(float4(m.read(g).r * (1 - sstep(0.05f, 0.35f, back.read(g).r))), g);
}
kernel void rp_level(texture2d<float, access::write> o [[texture(0)]], texture2d<float> m [[texture(4)]], constant RpU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(sstep(u.a.x, u.a.y, m.read(g).r)), g); }
// discs by hand
kernel void rp_stamps(texture2d<float, access::write> o [[texture(0)]], texture2d<float> m [[texture(4)]], constant RpU& u [[buffer(0)]], constant float4* s [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    float v = m.read(g).r; const float2 p = float2(g) + 0.5f; for (int i = 0; i < int(u.a.x); i++) v = max(v, saturate(s[i].z - distance(p, s[i].xy) + 0.5f)); o.write(float4(v), g);
}
// motion where the mask is says nothing: it is found again from what is around (flow::filled)
kernel void rp_hole(texture2d<float, access::write> o [[texture(0)]], texture2d<float> f [[texture(4)]], texture2d<float> m [[texture(5)]], uint2 g [[thread_position_in_grid]]) {
    const float2 sz = tsize(f); const float c = m.sample(sLin, (float2(g) + 0.5f) / sz, level(0)).r; o.write(float4(f.read(g).rg, c > 0.02f ? 0 : 1, 0), g);
}
// what the frames before and after say, as much as each is there; nothing is known: the picture itself (its alpha is how much is)
kernel void rp_both(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], texture2d<float> ia [[texture(6)]], texture2d<float> ib [[texture(7)]], uint2 g [[thread_position_in_grid]]) {
    const float x = ia.read(g).r, y = ib.read(g).r; const float4 p = a.read(g), q = b.read(g); o.write(x + y > 0 ? float4((p.rgb * x + q.rgb * y) / (x + y), min(x + y, 1.0f)) : float4(0), g);
}
// ---- one more frame under what there is already: straight colour and how much is known
kernel void rp_under(texture2d<float, access::write> o [[texture(0)]], texture2d<float> acc [[texture(4)]], texture2d<float> t [[texture(5)]], texture2d<float> there [[texture(6)]], uint2 g [[thread_position_in_grid]]) {
    const float4 a = acc.read(g); const float4 c = t.read(g); const float k = (1 - a.a) * there.read(g).r; o.write(float4(a.rgb + c.rgb * k, a.a + k), g);
}
kernel void rp_none(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(0), g); }
// ---- how what is put in differs from the picture around the hole: told outside of it, filled in inside (push-pull), so that no seam is seen
kernel void rp_seam(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> w [[texture(5)]], texture2d<float> m [[texture(6)]], texture2d<float> near [[texture(7)]], uint2 g [[thread_position_in_grid]]) {
    const float4 x = w.read(g); const float k = m.read(g).r < 0.01f && x.a > 0.5f && t.read(g).a > 0.5f && near.read(g).r > 0.004f ? 1.0f : 0.0f; o.write(float4((t.read(g).rgb - x.rgb / max(x.a, 1e-4f)) * k, k), g);
}
kernel void rp_down(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) {
    const uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float4 s = float4(0); for (uint k = 0; k < 4; k++) s += t.read(min(g * 2 + uint2(k & 1, k >> 1), m)); o.write(s.a > 0 ? float4(s.rgb / s.a, 1) * min(s.a, 1.0f) : float4(0), g);
}
// (premultiplied by how much is known) what is not known here is what the smaller picture says
kernel void rp_up(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> s [[texture(5)]], uint2 g [[thread_position_in_grid]]) {
    const float4 c = t.read(g), d = bspline(s, (float2(g) + 0.5f) * 0.5f, 1.0f / tsize(s)); const float3 v = d.a > 1e-5f ? d.rgb / d.a : float3(0); o.write(float4(c.rgb + v * (1 - c.a), 1), g);
}
// the picture with what other frames told of the hole, and nothing where nobody told anything
kernel void rp_told(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> w [[texture(5)]], texture2d<float> seam [[texture(6)]], texture2d<float> m [[texture(7)]], constant RpU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float4 c = t.read(g), x = w.read(g); const bool out = m.read(g).r < 0.01f; const float k = c.a > 0.5f && (out || x.a > 0.6f) ? 1.0f : 0.0f; o.write(float4((out ? c.rgb / max(c.a, 1e-4f) : x.rgb / max(x.a, 1e-4f) + seam.read(g).rgb * u.a.x) * k, k), g);
}
// ---- what other frames know, mended at its seam; what nobody knows, as it was made from around; laid into the picture
struct HealU { float4 a; /* share of the seam's difference, what is shown */ };
kernel void rp_heal(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> w [[texture(5)]], texture2d<float> seam [[texture(6)]], texture2d<float> around [[texture(7)]], texture2d<float> m [[texture(8)]], constant HealU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float4 c = t.read(g), x = w.read(g); const float k = m.read(g).r; if (k <= 0) { o.write(c, g); return; }
    const float3 known = x.rgb / max(x.a, 1e-4f) + seam.read(g).rgb * u.a.x, v = mix(around.read(g).rgb, known, saturate(x.a)); o.write(float4(mix(c.rgb, v * c.a, k), c.a), g);
}
kernel void rp_show(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> m [[texture(5)]], constant RpU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { const float a = t.read(g).a; o.write(float4(float3(m.read(g).r * u.a.x) * a, a), g); }
// ---- what is made from around: every place of the hole looks for a patch of the rest that is like what is there so far. xy: where it is (texels), z: how unlike
constant int2 RP_OFF[8] = {int2(1, 0), int2(-1, 0), int2(0, 1), int2(0, -1), int2(1, 1), int2(-1, -1), int2(1, -1), int2(-1, 1)};
struct MatchU { float4 a; /* step of the spread, radius of the search, seed, first */ };
inline float rp_unlike(texture2d<float> t, texture2d<float> k, int2 p, int2 q, float best) {
    const int2 m = int2(t.get_width(), t.get_height()) - 1; if (any(q < 3) || any(q > m - 3)) return 1e9f; float s = 0, n = 0;
    for (int j = -3; j <= 3; j++) { for (int i = -3; i <= 3; i++) { const int2 b = q + int2(i, j); if (k.read(uint2(b)).r > 0.5f) return 1e9f; const int2 a = clamp(p + int2(i, j), int2(0), m); const float w = k.read(uint2(a)).r > 0.5f ? 0.35f : 1.0f; const float3 d = t.read(uint2(a)).rgb - t.read(uint2(b)).rgb; s += dot(d, d) * w; n += w; } if (s > best * 49) return 1e9f; }
    return s / n;
}
kernel void rp_match(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> k [[texture(5)]], texture2d<float> f [[texture(6)]], constant MatchU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const int2 p = int2(g); if (k.read(g).r <= 0.5f) { o.write(float4(float2(g), 0, 0), g); return; }
    const int2 m = int2(t.get_width(), t.get_height()) - 1; float3 best = float3(0, 0, 1e9f);
    if (u.a.w < 0.5f) { best.xy = f.read(g).xy; best.z = rp_unlike(t, k, p, int2(best.xy), 1e9f); }
    const int s = int(u.a.x); if (s > 0 && u.a.w < 0.5f) for (int d = 0; d < 8; d++) { const int2 off = RP_OFF[d] * s; const int2 n = clamp(p + off, int2(0), m); const int2 q = int2(f.read(uint2(n)).xy) - (n - p); const float e = rp_unlike(t, k, p, q, best.z); if (e < best.z) best = float3(float2(q), e); }
    float r = u.a.y; for (int n = 0; n < 12; n++) { const float2 h = hash22(p + int2(n * 131, n * 37), uint(u.a.z)); const int2 q = u.a.w > 0.5f || best.z > 1e8f ? int2(h * float2(m)) : int2(best.xy + (h * 2 - 1) * r); const float e = rp_unlike(t, k, p, q, best.z); if (e < best.z) best = float3(float2(q), e); r = max(r * 0.6f, 1.5f); }
    o.write(float4(best.xy, best.z, 0), g);
}
// where nothing is known; what is known, and the smaller picture where nothing is; the places of the smaller one, twice as far
kernel void rp_gap(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(t.read(g).a < 0.999f ? 1 : 0), g); }
kernel void rp_fill(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> s [[texture(5)]], uint2 g [[thread_position_in_grid]]) { const float4 c = t.read(g); o.write(float4(c.a < 0.999f ? s.sample(sLin, (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()), level(0)).rgb : c.rgb / c.a, 1), g); }
kernel void rp_finer(texture2d<float, access::write> o [[texture(0)]], texture2d<float> f [[texture(4)]], texture2d<float> k [[texture(5)]], uint2 g [[thread_position_in_grid]]) {
    const uint2 c = min(g / 2, uint2(f.get_width() - 1, f.get_height() - 1)); const float2 m = float2(o.get_width(), o.get_height()) - 1; o.write(float4(k.read(g).r > 0.5f ? clamp(f.read(c).xy * 2 + float2(g) - float2(c * 2), 0.0f, m) : float2(g), 0, 0), g);
}
// the mean of what the patches around say of a place
kernel void rp_vote(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> k [[texture(5)]], texture2d<float> f [[texture(6)]], uint2 g [[thread_position_in_grid]]) {
    if (k.read(g).r <= 0.5f) { o.write(t.read(g), g); return; } const int2 p = int2(g), m = int2(t.get_width(), t.get_height()) - 1; float3 s = float3(0); float ws = 0;
    for (int j = -2; j <= 2; j++) for (int i = -2; i <= 2; i++) { const int2 n = clamp(p + int2(i, j), int2(0), m); if (k.read(uint2(n)).r <= 0.5f) continue; const float4 v = f.read(uint2(n)); if (v.z > 1e8f) continue; const int2 q = clamp(int2(v.xy) - (n - p), int2(0), m); if (k.read(uint2(q)).r > 0.5f) continue; const float w = exp(-v.z * 60.0f) * exp(-float(i * i + j * j) * 0.25f) + 1e-6f; s += t.read(uint2(q)).rgb * w; ws += w; }
    o.write(ws > 0 ? float4(s / ws, 1) : t.read(g), g);
}
kernel void rp_take(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { o.write(t.sample(sLin, (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()), level(0)), g); }
// ---- dead pixels: the median of what is beside them in a ring, darker and brighter left out
struct DeadU { float4 a; /* count, radius px, strength, show */ };
kernel void rp_dead(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant DeadU& u [[buffer(0)]], constant float4* s [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    const float4 c = t.read(g); const float2 p = float2(g) + 0.5f; float k = 0; for (int i = 0; i < int(u.a.x); i++) k = max(k, saturate(u.a.y + 0.75f - distance(p, s[i].xy)));
    if (k <= 0) { o.write(u.a.w > 0.5f ? float4(0, 0, 0, c.a) : c, g); return; }
    if (u.a.w > 0.5f) { o.write(float4(float3(k) * c.a, c.a), g); return; }
    float3 v[16]; for (int i = 0; i < 16; i++) { const float a = float(i) * 0.39269908f; v[i] = t.sample(sLin, (p + float2(cos(a), sin(a)) * (u.a.y + (i & 1 ? 2.6f : 1.6f))) / tsize(t), level(0)).rgb; }
    for (int i = 1; i < 16; i++) { const float3 x = v[i]; int3 j = int3(i); for (int q = 0; q < 3; q++) { int n = i; while (n > 0 && v[n - 1][q] > x[q]) { v[n][q] = v[n - 1][q]; n--; } v[n][q] = x[q]; } (void)j; }
    o.write(float4(mix(c.rgb, (v[7] + v[8]) * 0.5f, k * u.a.z), c.a), g);
}
// ---- a patch: the picture from elsewhere. a: the way from here to there (2 x 3, px), b.zw: gain
kernel void rp_patch(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant RpU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 p = float2(g) + 0.5f, sz = tsize(t), q = float2(dot(u.a.xyz, float3(p, 1)), dot(float3(u.a.w, u.b.xy), float3(p, 1))); const float4 c = catmull(t, clamp(q, 0.5f, sz - 0.5f), 1.0f / sz); o.write(float4(c.a > 1e-5f ? c.rgb / c.a * u.b.z : float3(0), c.a > 0.5f ? 1 : 0), g);
}
// ---- the moment between two pictures, as fx::flow brings it there
kernel void rp_between(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], texture2d<float> mid [[texture(6)]], texture2d<float> ab [[texture(7)]], texture2d<float> ba [[texture(8)]], constant RpU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float t = u.a.x; const float2 sz = tsize(a), is = 1.0f / sz, bs = tsize(mid), r = (float2(g) + 0.5f) * is, f = mid.sample(sLin, r, level(0)).rg / bs, ra = r - f * t, rb = r + f * (1 - t);
    const float4 A = catmull(a, ra * sz, is), B = catmull(b, rb * sz, is); const float2 fa = ab.sample(sLin, ra, level(0)).rg - f * bs, fb = -ba.sample(sLin, rb, level(0)).rg - f * bs; const float tol = 1 + 0.04f * length(f * bs);
    const float agree = 1 - sstep(0.02f, 0.1f, length(A.rgb - B.rgb)); const float va = mix(exp(-dot(fa, fa) / (2 * tol * tol)), 1.0f, agree) * (all(ra > 0) && all(ra < 1) ? 1.0f : 1e-3f), vb = mix(exp(-dot(fb, fb) / (2 * tol * tol)), 1.0f, agree) * (all(rb > 0) && all(rb < 1) ? 1.0f : 1e-3f);
    const float wa = (1 - t) * (va + 1e-3f), wb = t * (vb + 1e-3f); o.write(max((A * wa + B * wb) / (wa + wb), float4(-60000, -60000, -60000, 0)), g);
}
kernel void rp_mix(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], constant RpU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(mix(a.read(g), b.read(g), u.a.x), g); }
kernel void rp_both_masks(texture2d<float, access::write> o [[texture(0)]], texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(a.read(g).r * b.read(g).r), g); }
