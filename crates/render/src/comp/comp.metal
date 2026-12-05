// ======================================================================= pixel operations of compositions (after color.metal, bound.metal)
// Pictures are premultiplied linear light, masks are in .x. `u`: numbers of the operation, `p`: position in frame pixels.
constexpr sampler cLin(filter::linear, address::clamp_to_edge, coord::normalized);
constexpr sampler cZero(filter::linear, address::clamp_to_zero, coord::normalized);
inline float cstep(float a, float b, float x) { float t = saturate((x - a) / (b - a)); return t * t * (3 - 2 * t); }
inline float3 straight(float4 c) { return c.a > 1e-5f ? c.rgb * (1.0f / c.a) : float3(0); }
inline float4 finite4(float4 c) { c = select(c, float4(0), isnan(c)); return clamp(c, -65504.0f, 65504.0f); }
inline float4 rd(texture2d<float> t, uint2 g, constant float4* u) { int2 q = int2(g) + int2(u[0].xy); if (any(q < 0) || q.x >= int(t.get_width()) || q.y >= int(t.get_height())) return float4(0); return t.read(uint2(q)); }

// ---- colour spaces
inline float4 px_decode(float4 a, constant float4* u, int kind) {
    a = finite4(a); if (a.a <= 1e-5f) return float4(0); constant TF& tf = *reinterpret_cast<constant TF*>(u);
    float3 c = a.a >= 0.9999f ? a.rgb : a.rgb * (1.0f / a.a); c = tf_decode(uint(kind), tf.k, c); c = float3(dot(u[3].xyz, c), dot(u[4].xyz, c), dot(u[5].xyz, c));
    return finite4(float4(a.a >= 0.9999f ? c : c * a.a, a.a));
}
inline float4 px_encode(float4 a, constant float4* u, int kind) {
    if (a.a <= 1e-5f) return float4(0); constant TF& tf = *reinterpret_cast<constant TF*>(u); float3 c = a.a >= 0.9999f ? a.rgb : a.rgb * (1.0f / a.a); c = tf_encode(uint(kind), tf.k, c);
    return finite4(float4(a.a >= 0.9999f ? c : c * a.a, a.a));
}
inline float4 px_opaque(float4 a) { return float4(a.a > 1e-5f ? a.rgb / a.a : a.rgb, 1); }
inline float4 px_finite(float4 a) { return finite4(a); }

// ---- masks
inline float4 px_a2m(float4 a) { return float4(saturate(a.a), 0, 0, 1); }
inline float4 px_one(constant float4* u) { return float4(u[0].x, 0, 0, 1); }
inline float4 px_mlevel(float4 m, constant float4* u) { float x = saturate((m.x - u[0].x) / max(u[0].y - u[0].x, 1e-4f)); x = pow(x, u[0].z); if (u[0].w > 0.5f) x = 1 - x; return float4(x, 0, 0, 1); }
inline float4 px_mscale(float4 m, constant float4* u) { float x = u[0].y > 0.5f ? 1 - m.x : m.x; return float4(x * u[0].x, 0, 0, 1); }
inline float4 px_combine(float4 a, float4 b, int op) {
    float x = saturate(a.x), y = saturate(b.x);
    switch (op) { case 0: x = x + y - x * y; break; case 1: x = x * (1 - y); break; case 2: x = x * y; break; case 3: x = x + y - 2 * x * y; break; default: x = y; }
    return float4(x, 0, 0, 1);
}
inline float4 px_max(float4 a, float4 b) { return float4(max(a.x, b.x), 0, 0, 1); }
inline float4 px_mask_out(float4 a, float4 g) { return float4(a.x * (1 - saturate(g.x)), 0, 0, 1); }
inline float4 px_mix(float4 a, float4 r, float4 m) { return mix(a, r, saturate(m.x)); }
inline float2 turn(float2 d, float4 cs) { return float2(d.x * cs.x + d.y * cs.y, -d.x * cs.y + d.y * cs.x); }
inline float band_of(float sd, float soft) { return soft > 1 ? 1 - cstep(-0.5f, 0.5f, sd / soft) : saturate(0.5f - sd); }
inline float4 px_rect(constant float4* u, float2 p) { // u0: centre, half size px; u1: cos, sin, softness, radius
    float2 q = abs(turn(p - u[0].xy, u[1])) - u[0].zw + u[1].w; float sd = min(max(q.x, q.y), 0.0f) + length(max(q, 0.0f)) - u[1].w; return float4(band_of(sd, u[1].z), 0, 0, 1);
}
inline float4 px_ellipse(constant float4* u, float2 p) {
    float2 r = max(u[0].zw, 0.01f), q = turn(p - u[0].xy, u[1]); float k0 = length(q / r), k1 = length(q / (r * r)); float sd = k1 > 1e-9f ? k0 * (k0 - 1) / k1 : -min(r.x, r.y); return float4(band_of(sd, u[1].z), 0, 0, 1);
}
inline float4 px_ramp(constant float4* u, float2 p) { float2 d = u[0].zw - u[0].xy; float x = 1 - saturate(dot(p - u[0].xy, d) / max(dot(d, d), 1e-6f)); return float4(x * x * (3 - 2 * x), 0, 0, 1); }
inline float chan(float4 a, float3 luma, int c) {
    float3 s = straight(a);
    switch (c) { case 0: return a.a; case 1: return dot(s, luma); case 2: return s.r; case 3: return s.g; case 4: return s.b; default: { float hi = max3(s.r, s.g, s.b), lo = min3(s.r, s.g, s.b); return hi > 1e-6f ? saturate((hi - lo) / hi) : 0; } }
}
inline float4 px_channel(float4 a, constant float4* u, int c) { float x = saturate(chan(a, u[0].xyz, c)); return float4(u[0].w > 0.5f ? 1 - x : x, 0, 0, 1); }
// light is measured on the scale of a display: white 1, its gamma
inline float4 px_range(float4 a, constant float4* u, int c) {
    float y = chan(a, u[0].xyz, c); if (c >= 1 && c <= 4) y = pow(max(y, 0.0f), 1 / 2.4f);
    float lo = u[1].x <= 0 && u[1].z <= 0 ? 1.0f : cstep(u[1].x - u[1].z - 1e-4f, u[1].x + 1e-4f, y), hi = u[1].y >= 1 && u[1].w <= 0 ? 1.0f : 1 - cstep(u[1].y - 1e-4f, u[1].y + u[1].w + 1e-4f, y);
    float m = lo * hi; return float4(u[0].w > 0.5f ? 1 - m : m, 0, 0, 1);
}

// ---- sources
inline float4 px_color(constant float4* u) { return u[0]; }
inline float3 sroot(float3 v) { return sign(v) * pow(abs(v), 1.0f / 3.0f); }
inline float4 mix_seen(float4 a, float4 b, float t) { // colours mixed about as they look
    float al = mix(a.a, b.a, t); if (al <= 1e-6f) return float4(0); float3 c = sroot(straight(a)), d = sroot(straight(b)); if (a.a <= 1e-5f) c = d; if (b.a <= 1e-5f) d = c; c = mix(c, d, t); return float4(c * c * c * al, al);
}
inline float4 px_gradient(constant float4* u, float2 p, int type) {
    float2 d = u[2].zw - u[2].xy, v = p - u[2].xy; float n = max(dot(d, d), 1e-6f), along = dot(v, d) / n, off = (d.x * v.y - d.y * v.x) / n, t; // along it, and across it, in lengths of it
    switch (type) { case 0: t = along; break; case 1: t = length(v) / max(length(d), 1e-3f); break; case 2: t = atan2(off, along) * 0.15915494f; t -= floor(t); break; default: t = abs(along) + abs(off); }
    return mix_seen(u[0], u[1], saturate(t));
}
inline uint3 cpcg3(uint3 v) { v = v * 1664525u + 1013904223u; v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y; v ^= v >> 16u; v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y; return v; }
inline float3 cgrad(int3 p) { uint3 h = cpcg3(uint3(p)); return float3(h >> 8) * (2.0f / 16777216.0f) - 1; }
inline float cnoise(float3 p) {
    float3 b = floor(p), f = p - b, w = f * f * f * (f * (f * 6 - 15) + 10); int3 i = int3(b); float r[2];
    for (int z = 0; z < 2; z++) {
        float n00 = dot(cgrad(i + int3(0, 0, z)), f - float3(0, 0, z)), n10 = dot(cgrad(i + int3(1, 0, z)), f - float3(1, 0, z)), n01 = dot(cgrad(i + int3(0, 1, z)), f - float3(0, 1, z)), n11 = dot(cgrad(i + int3(1, 1, z)), f - float3(1, 1, z));
        r[z] = mix(mix(n00, n10, w.x), mix(n01, n11, w.x), w.y);
    }
    return mix(r[0], r[1], w.z);
}
inline float4 px_noise(constant float4* u, float2 p, int oct) { // u2: 1/scale, time, gain, seed; centre of the frame in u3
    float2 q = (p - u[3].xy) * u[2].x; float a = 0.5f, r = 0; float3 x = float3(q + u[2].w * 17.13f, u[2].y);
    for (int i = 0; i < oct; i++) { r += a * cnoise(x); x = float3(x.xy * 2.03f + 17.3f, x.z * 1.7f + 3.1f); a *= 0.5f; }
    return mix_seen(u[0], u[1], saturate(0.5f + r * u[2].z));
}

// ---- merge
inline float3 lg(float3 x) { return sign(x) * log2(1 + 64 * abs(x)) * 0.1f; }
inline float3 unlg(float3 y) { return sign(y) * (exp2(abs(y) * 10) - 1) / 64; }
inline float4 to_lg(float4 c) { return c.a > 1e-5f ? float4(lg(c.rgb / c.a) * c.a, c.a) : float4(0, 0, 0, c.a); }
inline float4 from_lg(float4 c) { return c.a > 1e-5f ? float4(unlg(c.rgb / c.a) * c.a, c.a) : float4(0, 0, 0, c.a); }
inline float4 px_merge(float4 b, float4 f, constant float4* u, int op, int blend, int log_) { // u0: opacity, additive, burn in, gain
    f.rgb *= u[0].w * mix(f.a, 1.0f, u[0].y); f *= u[0].x;
    if (log_) { b = to_lg(b); f = to_lg(f); }
    if (blend != 0) { float3 m = blend_rgb(uint(blend), straight(b), straight(f)); f.rgb = f.rgb * (1 - b.a) + m * (f.a * b.a); }
    float4 r;
    switch (op) {
        case 0: r = float4(f.rgb + b.rgb * (1 - f.a * (1 - u[0].z)), f.a + b.a * (1 - f.a)); break;
        case 1: r = f * b.a; break;
        case 2: r = f * (1 - b.a); break;
        case 3: r = f * b.a + b * (1 - f.a); break;
        case 4: r = f * (1 - b.a) + b * (1 - f.a); break;
        case 5: r = f * (1 - b.a) + b; break;
        case 6: r = float4(f.rgb + b.rgb, min(f.a + b.a, 1.0f)); break;
        case 7: r = b * f.a; break;
        case 8: r = b * (1 - f.a); break;
        case 9: r = f.a >= b.a ? f : f + b * (1 - f.a / max(b.a, 1e-6f)); break;
        default: r = f + b * (b.a > 1e-6f ? min(1.0f, (1 - f.a) / b.a) : 0.0f); break;
    }
    if (log_) r = from_lg(r);
    return r;
}
inline float4 px_dissolve(float4 a, float4 b, constant float4* u) { return mix(a, b, u[0].x); }
inline float4 px_scale(float4 a, constant float4* u) { return a * u[0]; }
inline float4 px_add(float4 a, float4 b, constant float4* u) { return a * u[0].x + b * u[0].y; }
inline float4 px_lighter(float4 a, float4 b) { return max(a, b); }
inline float4 px_alpha(float4 a, float4 m, constant float4* u, int op) { // u0: invert, multiply colour
    float x = u[0].x > 0.5f ? 1 - saturate(m.x) : saturate(m.x), n;
    switch (op) { case 0: n = x; break; case 1: n = a.a * x; break; case 2: n = saturate(a.a + x); break; default: n = saturate(a.a - x); }
    if (u[0].y > 0.5f) return float4(a.a > 1e-5f ? a.rgb * (n / a.a) : a.rgb * n, n);
    return float4(a.rgb, n);
}
inline float4 px_mul(float4 a) { return float4(a.rgb * a.a, a.a); }
inline float4 px_div(float4 a) { return float4(a.a > 1e-5f ? a.rgb / a.a : a.rgb, a.a); }
inline float pick(float4 a, float4 b, float3 luma, int c) { switch (c) { case 0: return a.r; case 1: return a.g; case 2: return a.b; case 3: return a.a; case 4: return dot(a.rgb, luma); case 5: return b.r; case 6: return b.g; case 7: return b.b; case 8: return b.a; case 9: return dot(b.rgb, luma); case 10: return 0; default: return 1; } }
inline float chan_op(float x, float y, int op) { switch (op) { case 0: return y; case 1: return x + y; case 2: return x - y; case 3: return x * y; case 4: return abs(y) > 1e-6f ? x / y : 0; case 5: return min(x, y); case 6: return max(x, y); default: return abs(x - y); } }
inline float4 px_channels(float4 a, float4 b, constant float4* u, int op, int r, int g, int bl, int al) {
    float4 s = float4(pick(a, b, u[0].xyz, r), pick(a, b, u[0].xyz, g), pick(a, b, u[0].xyz, bl), pick(a, b, u[0].xyz, al));
    return float4(chan_op(a.r, s.r, op), chan_op(a.g, s.g, op), chan_op(a.b, s.b, op), saturate(chan_op(a.a, s.a, op)));
}
// ---- geometry that is a matter of position
inline float4 px_crop(float4 a, constant float4* u, float2 p) { // u0: rectangle px, u1.x: softness
    float2 d = min(p - u[0].xy, u[0].zw - p); float s = u[1].x; float2 k = s > 1 ? smoothstep(0.0f, s, d) : saturate(d + 0.5f); return a * (k.x * k.y);
}
inline float4 px_letterbox(float4 a, constant float4* u, float2 p) { float2 d = min(p - u[0].xy, u[0].zw - p); float k = saturate(min(d.x, d.y) + 0.5f); float4 c = u[1]; return mix(c + a * (1 - c.a), a, k); }
// ---- colour
inline float4 px_gain(float4 a, constant float4* u, int divide, int alpha) { // u0 gain, u1 lift, u2 1/gamma, u3 offset, u4: contrast, pivot, saturation, -; u5 luma
    float3 c = divide ? straight(a) : a.rgb; c = c * u[0].rgb; c = c + u[1].rgb * (1 - c); c = sign(c) * pow(abs(c), u[2].rgb); c += u[3].rgb;
    if (u[4].x != 1) c = sign(c) * u[4].y * pow(abs(c) * (1.0f / u[4].y), u[4].x);
    if (u[4].z != 1) { float y = dot(c, u[5].xyz); c = y + (c - y) * u[4].z; }
    float al = a.a; if (alpha) { al = saturate(pow(max(al * u[0].w + u[1].w * (1 - al * u[0].w), 0.0f), u[2].w) + u[3].w); }
    if (divide) c = a.a > 1e-5f ? c * al : a.rgb;
    return float4(c, al);
}
inline float4 px_matrix(float4 a, constant float4* u, int divide) { float3 c = divide ? straight(a) : a.rgb; c = float3(dot(u[0], float4(c, 1)), dot(u[1], float4(c, 1)), dot(u[2], float4(c, 1))); if (divide) c = a.a > 1e-5f ? c * a.a : a.rgb; return float4(c, a.a); }
inline float4 px_log(float4 a, int dir) { return dir == 0 ? to_lg(a) : from_lg(a); }
// ---- keys (u: see plan.rs)
inline float4 keyed(float4 a, float m, int view) { m = saturate(m); if (view == 1) return float4(float3(m), 1); return a * m; }
inline float3 chroma_dir(float3 c, float3 luma) { float y = dot(c, luma); return c - y; }
inline float3 px_limit(float3 c, float3 s, int by, float amount) { // light of the screen's hue above the limit; s: which channel is the screen's (one hot)
    float k = dot(c, s); float3 o = c * (1 - s); float hi = max3(o.r, o.g, o.b), sum = o.r + o.g + o.b, lo = sum - hi, lim;
    switch (by) { case 0: lim = hi; break; case 1: lim = sum * 0.5f; break; case 2: lim = s.r > 0.5f ? o.g : c.r; break; default: lim = s.b > 0.5f ? o.g : c.b; }
    return float3(max(k - lim, 0.0f) * amount, lim, lo);
}
inline float4 px_despill(float4 a, constant float4* u, int by) { // u0: one hot, amount; u1: replacement rgb (luma 1), keep light; u2 luma
    if (a.a <= 1e-5f) return a; float3 c = straight(a), x = px_limit(c, u[0].xyz, by, u[0].w); float y0 = dot(c, u[2].xyz); c -= u[0].xyz * x.x; float y1 = dot(c, u[2].xyz);
    c += u[1].rgb * (max(y0 - y1, 0.0f) * u[1].w); return float4(c * a.a, a.a);
}
inline float4 px_key_luma(float4 a, constant float4* u, int view) { float m = px_range(a, u, 1).x; return keyed(a, m, view); }
inline float4 px_key_chroma(float4 a, constant float4* u, int view) { // u0: key chroma dir, its length²; u1: tol, soft, despill, invert; u2 luma
    float3 c = straight(a), d = chroma_dir(c, u[2].xyz); float y = max(dot(c, u[2].xyz), 1e-4f), n = max(u[0].w, 1e-8f), along = dot(d, u[0].xyz) / n, off = length(d - u[0].xyz * along) / sqrt(n);
    float k = along - off, sat = along * u[2].w / y; float hi = max(1 - u[1].x, 0.02f), lo = hi * (1 - u[1].y); float s = cstep(lo, hi, min(k, sat)); float m = u[1].w > 0.5f ? s : 1 - s;
    if (u[1].z > 0 && along > 0) { c -= u[0].xyz * max(along - off, 0.0f) * u[1].z; a = float4(max(c, 0.0f) * a.a, a.a); }
    if (view == 2) return a;
    return keyed(a, m, view);
}
// the share of the key's chroma, wedged by how far off its hue a pixel is; shadows and highlights of the screen are measured by their own light.
// u0: key chroma, its length squared; u1: background from, foreground to, tolerance; u2: shadows, highlights; u3: luma, light of the key
inline float4 px_key_ultra(float4 a, constant float4* u) {
    float3 c = straight(a), d = chroma_dir(c, u[3].xyz); float y = max(dot(c, u[3].xyz), 0.0f) / max(u[3].w, 1e-5f), n = max(u[0].w, 1e-8f), along = dot(d, u[0].xyz) / n, off = length(d - u[0].xyz * along) / sqrt(n);
    float w = mix(1.0f, clamp(y, 0.02f, 50.0f), y < 1 ? u[2].x : u[2].y); float k = (along - 2 * max(off - u[1].z * max(along, 0.0f), 0.0f)) / w;
    float m = 1 - saturate((k - u[1].x) / max(u[1].y - u[1].x, 1e-3f)); return float4(a.a > 1e-5f ? m * a.a : 0.0f, 0, 0, 1);
}
inline float4 px_key_volume(float4 a, constant float4* u, int view) { // u0: key colour lg, -; u1: radius light, colour, softness, invert; u2 luma
    float3 c = lg(max(straight(a), 0.0f)), d = c - u[0].xyz; float l = dot(d, float3(1.0f / 3)); float3 h = d - l; float r = length(float2(l / max(u[1].x, 1e-4f), length(h) / max(u[1].y, 1e-4f)));
    float s = 1 - cstep(1 - u[1].z * 0.5f, 1 + u[1].z, r); return keyed(a, u[1].w > 0.5f ? s : 1 - s, view);
}
inline float4 px_key_diff(float4 a, float4 b, constant float4* u, int view) { // u0: low, high, ignore shadows, invert
    float3 c = lg(max(straight(a), 0.0f)), d = lg(max(straight(b), 0.0f)), e = c - d; float l = dot(e, float3(1.0f / 3)); float3 h = e - l; float r = u[0].z > 0.5f && l < 0 ? length(h) + max(-l - 0.15f, 0.0f) : length(e);
    float m = cstep(u[0].x, max(u[0].y, u[0].x + 1e-3f), r); return keyed(a, u[0].w > 0.5f ? 1 - m : m, view);
}
inline float4 px_wrap(float4 a, float4 m, float4 soft, float4 bg, constant float4* u, int plus) { // light from behind inside of the edge
    float w = saturate(1 - soft.x) * saturate(m.x) * u[0].x; return float4(plus ? a.rgb + bg.rgb * w : mix(a.rgb, bg.rgb * a.a, w), a.a);
}
inline float4 px_edge(float4 a, float4 f, constant float4* u) { // colour of what is solid nearby, where the matte is soft
    if (a.a <= 1e-5f || f.a <= 1e-4f) return a; float k = (1 - cstep(u[0].y * 0.8f, u[0].y, a.a)) * u[0].x * saturate(f.a * 4); return float4(mix(a.rgb, f.rgb / f.a * a.a, k), a.a);
}
inline float4 px_solid(float4 a, constant float4* u) { float k = cstep(u[0].y * 0.9f, u[0].y, a.a); return a.a > 1e-5f ? float4(a.rgb / a.a * k, k) : float4(0); }
inline float4 px_view(float4 m, constant float4* u) { return float4(u[0].xyz * pow(saturate(m.x), u[0].w), 1); }

// ---- sampling a picture through homographies (output pixel -> input pixel)
inline float2 edge_of(float2 q, float4 r, int edge) {
    float2 o = r.xy, e = max(r.zw - r.xy, 1e-3f), x = q - o;
    if (edge == 1) return clamp(q, r.xy + 0.5f, r.zw - 0.5f);
    if (edge == 2) { float2 m = x - 2 * e * floor(x / (2 * e)); return o + e - abs(m - e); }
    if (edge == 3) return o + x - e * floor(x / e);
    return q;
}
// the bicubic of the effects (fx/common.metal), transparent outside
inline float4 bicubic_zero(texture2d<float> t, float2 p, float2 isz) {
    float2 q = p - 0.5f, b = floor(q) + 0.5f, f = p - b;
    float2 w0 = f * (-0.5f + f * (1 - 0.5f * f)), w1 = 1 + f * f * (-2.5f + 1.5f * f), w2 = f * (0.5f + f * (2 - 1.5f * f)), w3 = f * f * (-0.5f + 0.5f * f), w12 = w1 + w2;
    float2 a = (b - 1) * isz, m = (b + w2 / w12) * isz, c = (b + 2) * isz;
    const float2 at[5] = {m, float2(m.x, a.y), float2(a.x, m.y), float2(c.x, m.y), float2(m.x, c.y)}; const float w[5] = {w12.x * w12.y, w12.x * w0.y, w0.x * w12.y, w3.x * w12.y, w12.x * w3.y};
    float4 v[5]; Taps s = taps_none(); for (int k = 0; k < 5; k++) { v[k] = t.sample(cZero, at[k], level(0)); taps_add(s, v[k], w[k]); }
    return taps_end(s, v, 5, true);
}
// u0: origin and size of the texture in input pixels; u1: the picture's rectangle (edges); from u2: n homographies, three rows each
inline float4 xf(texture2d<float> t, constant float4* u, float2 p, int edge, int filt, int n, int taps) {
    float4 sum = float4(0); float2 isz = 1.0f / u[0].zw;
    for (int m = 0; m < n; m++) {
        constant float4* h = u + 2 + m * 3;
        for (int j = 0; j < taps; j++) for (int i = 0; i < taps; i++) {
            float2 o = p + (float2(i, j) + 0.5f) / float(taps) - 0.5f; float3 q = float3(dot(h[0].xyz, float3(o, 1)), dot(h[1].xyz, float3(o, 1)), dot(h[2].xyz, float3(o, 1)));
            if (q.z <= 1e-6f) continue; float2 x = edge_of(q.xy * (1.0f / q.z), u[1], edge) - u[0].xy;
            if (filt == 3) { int2 k = int2(floor(x)); if (all(k >= 0) && all(k < int2(u[0].zw))) sum += t.read(uint2(k)); }
            else if (filt == 1 || taps > 1) sum += t.sample(cZero, x * isz, level(0));
            else sum += bicubic_zero(t, x, isz);
        }
    }
    return sum / float(n * taps * taps);
}
