// Restoration.
// ---- edge-preserving smoothing: local mean where the local variance is below eps², the pixel itself where it is above
kernel void rs_var(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> m [[texture(5)]], uint2 g [[thread_position_in_grid]]) { float4 d = t.read(g) - m.read(g); o.write(d * d, g); }
struct FlatU { float4 a; /* eps², 1/scale, joint (0 per channel, 1 luma), - */ };
inline float4 keep_weight(float4 v, float eps2, float joint) { if (joint > 0.5f) v = float4(max3(v.r, v.g, v.b)); return v / (v + eps2); }
// ---- deband
constant int FC_MATCH [[function_constant(0)]]; // 1 grain as the picture has it
constant bool FC_MATCHED = FC_MATCH == 1;
struct BandU { float4 a; /* eps², 1/scale, grain, share of the picture's own noise that comes back */ uint4 s; /* frame, -, -, - */ };
// a diagonal difference of brightness at half the size: noise of a standard deviation s has 0.798 s in the mean
kernel void rs_noise(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) {
    uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float s[4]; for (uint i = 0; i < 4; i++) { float4 c = t.read(min(g * 2 + uint2(i & 1, i >> 1), m)); s[i] = dot(c.rgb, LUMA); }
    o.write(float4(abs(s[0] - s[1] - s[2] + s[3]) * 0.5f, 0, 0, 0), g);
}
kernel void rs_deband(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> m [[texture(5)]], texture2d<float> v [[texture(6)]], texture2d<float> ns [[texture(7), function_constant(FC_MATCHED)]], constant BandU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); float2 p = (float2(g) + 0.5f) * u.a.y; float4 b = bspline(m, p, 1.0f / tsize(m)), k = keep_weight(max(bspline(v, p, 1.0f / tsize(v)), 0.0f), u.a.x, 1); k = sstep(0.35f, 0.75f, k);
    float4 r = mix(b, s, k); r.a = s.a; float flat = 1 - k.r; r.rgb += dither_tri(g, 17u, u.a.z) * (0.25f + 0.75f * flat) * s.a;
    if (FC_MATCHED) { // what was smoothed away with the steps, anew in every frame
        uint3 h = pcg3(uint3(g, u.s.x * 2 + 977u)); float n = sqrt(-2 * log(max(u01(h.x), 1e-7f))) * cos(PI2 * u01(h.y)), level = max(bspline(ns, (float2(g) + 0.5f) / tsize(t) * tsize(ns), 1.0f / tsize(ns)).r, 0.0f) * 1.2533f;
        r.rgb += n * level * flat * u.a.w * s.a;
    }
    o.write(float4(r.rgb, s.a), g);
}
// ---- dehaze (dark channel prior)
struct HazeU { float4 a; /* amount, protect shadows, saturation, 1/scale */ };
kernel void rs_haze_prep(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) { // quarter size: linear colour, dark channel in w
    uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float3 s = float3(0); float n = 0; for (uint j = 0; j < 4; j++) for (uint i = 0; i < 4; i++) { float4 c = to_linear(e, t.read(min(g * 4 + uint2(i, j), m))); s += c.rgb; n += c.a; }
    s = n > 1e-3f ? max(s / n, 0.0f) : float3(0); o.write(float4(s, min3(s.r, s.g, s.b)), g);
}
kernel void rs_haze_min(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    int2 m = int2(t.get_width(), t.get_height()) - 1, d = int2(u.xy); int r = int(u.z); float v = 1e9f; for (int i = -r; i <= r; i++) v = min(v, t.read(uint2(clamp(int2(g) + d * i, int2(0), m))).w); o.write(float4(t.read(g).rgb, v), g);
}
// air light: mean colour of the haziest parts (weights grow steeply with the dark channel)
kernel void rs_haze_air(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    // u.x: 0 first reduction (weights), else averaging of weighted sums; 4x4 each
    uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float4 s = float4(0); for (uint j = 0; j < 4; j++) for (uint i = 0; i < 4; i++) { uint2 q = g * 4 + uint2(i, j); if (any(q > m)) continue; float4 c = t.read(q); if (u.x < 0.5f) { float w = pow(saturate(c.w), 6.0f) + 1e-7f; c = float4(c.rgb * w, w); } s += c; }
    o.write(s, g);
}
// haze is nearly neutral; a strongly coloured estimate (a low sun) would push everything else to the opposite hue
inline float3 air_light(texture2d<float> air) { float4 a = air.read(uint2(0)); float3 c = max(a.rgb / max(a.w, 1e-9f), 0.02f); return mix(float3(dot(c, LUMA)), c, 0.3f); }
kernel void rs_haze_guide(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> air [[texture(5)]], uint2 g [[thread_position_in_grid]]) {
    // moments for a guided filter of the dark channel of I / A by luma (linear cube root)
    float3 a = air_light(air); float4 c = t.read(g); float y = pow(max(dot(c.rgb, LUMA), 0.0f), 1.0f / 3), d = saturate(c.w / max(min3(a.r, a.g, a.b), 0.02f)); o.write(float4(y, d, y * d, y * y), g);
}
kernel void rs_haze_ab(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { float4 m = t.read(g); float k = (m.z - m.x * m.y) / (max(m.w - m.x * m.x, 0.0f) + 4e-4f); o.write(float4(k, m.y - k * m.x, 0, 0), g); }
kernel void rs_haze(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> ab [[texture(5)]], texture2d<float> air [[texture(6)]], constant HazeU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); if (s.a <= 1e-4f) { o.write(s, g); return; } float3 A = air_light(air);
    float4 c = to_linear(e, s); float3 l = max(c.rgb / c.a, 0.0f); float2 k = bspline(ab, (float2(g) + 0.5f) * u.a.w, 1.0f / tsize(ab)).rg; float y = dot(l, LUMA), dark = saturate(k.x * pow(y, 1.0f / 3) + k.y);
    if (u.a.x >= 0) {
        float w = u.a.x * 0.92f * (1 - u.a.y * (1 - sstep(0.0f, 0.06f, y))); float tr = max(1 - w * dark, 0.12f); float3 r = (l - A * (1 - tr)) / tr; float ry = max(dot(r, LUMA), 0.0f); r = ry + (r - ry) * (1 + u.a.z); l = max(r, 0.0f);
    } else { float f = -u.a.x * (0.35f + 0.5f * dark); l = mix(l, A, f); float ry = dot(l, LUMA); l = max(ry + (l - ry) * (1 + u.a.z), 0.0f); }
    o.write(float4(enc_encode(e, l) * s.a, s.a), g);
}
// ---- beauty
struct SkinU { float4 hue; /* centre, width, soft, - */ float4 a; /* amount, keep texture, brighten, warmth */ float4 b; /* 1/scale of the base, eps², show mask, blemishes */ };
inline float skin_mask(float3 v, float4 h) {
    float3 hsv = rgb2hsv(saturate(v)); float d = abs(fract(hsv.x - h.x + 0.5f) - 0.5f), w = h.y * 0.5f; return (1 - sstep(w, w + h.z + 1e-3f, d)) * sstep(0.08f, 0.2f, hsv.y) * (1 - sstep(0.72f, 0.95f, hsv.y)) * sstep(0.12f, 0.28f, hsv.z);
}
kernel void rs_skin(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant SkinU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) { // half size
    uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float4 c = (t.read(min(g * 2, m)) + t.read(min(g * 2 + uint2(1, 0), m)) + t.read(min(g * 2 + uint2(0, 1), m)) + t.read(min(g * 2 + 1, m))) * 0.25f; float3 v = c.a > 1e-4f ? c.rgb / c.a : float3(0);
    if (e.info.w > 0.5f) { float3 l = max(e.to709 * enc_decode(e, v), 0.0f) * 1.6f; v = pow(saturate(l / (l + 0.8f) * 1.35f), 0.4545f); } o.write(float4(skin_mask(v, u.hue)), g);
}
kernel void rs_beauty(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> base [[texture(5)]], texture2d<float> var [[texture(6)]], texture2d<float> fine [[texture(7)]], texture2d<float> mask [[texture(8)]], constant SkinU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); float2 uv = (float2(g) + 0.5f); float m = saturate(bspline(mask, uv * 0.5f, 1.0f / tsize(mask)).r);
    if (u.b.z > 0.5f) { o.write(float4(float3(m * s.a), s.a), g); return; } if (m <= 0.002f || s.a <= 1e-4f) { o.write(s, g); return; }
    float2 p = uv * u.b.x; float4 b = bspline(base, p, 1.0f / tsize(base)), k = keep_weight(max(bspline(var, p, 1.0f / tsize(var)), 0.0f), u.b.y, 1);
    float4 f = fine.read(g); float3 v = s.rgb / s.a, smooth = mix(b.rgb / max(b.a, 1e-4f), v, k.rgb), tex = v - f.rgb / max(f.a, 1e-4f); // pores and hairs finer than the blemishes
    // blemishes: what is darker or redder than the skin around it by a little, smaller than the radius; the texture on it stays
    if (u.b.w > 0) {
        const float3 around = b.rgb / max(b.a, 1e-4f), low = f.rgb / max(f.a, 1e-4f), d = low - around; const float dark = -dot(d, LUMA), red = (d.r - d.g) - max(d.b - d.g, 0.0f);
        const float spot = max(sstep(0.010f, 0.045f, dark) * (1 - sstep(0.12f, 0.22f, dark)), sstep(0.010f, 0.04f, red)) * u.b.w * m; v = mix(v, around + tex, spot); smooth = mix(smooth, around, spot);
    }
    v = mix(v, smooth + tex * u.a.y * (1 - k.rgb), u.a.x * m); float y = dot(v, LUMA);
    v += u.a.z * m * 0.22f * y * (1 - saturate(y)) * 2; v += float3(0.055f, -0.006f, 0.008f) * u.a.w * m * sstep(0.05f, 0.4f, y) * (1 - 0.5f * saturate(y));
    o.write(float4(v * s.a, s.a), g);
}
// ---- flicker: log brightness of cells of every frame in one table (x = cell, y = frame)
struct FlickU { float4 a; /* columns, rows, slot, colour */ };
kernel void rs_stat(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant FlickU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    int cols = int(u.a.x), rows = int(u.a.y); if (g.y != uint(u.a.z)) return; int2 cell = int2(int(g.x) % cols, int(g.x) / cols), sz = int2(t.get_width(), t.get_height()), a = cell * sz / int2(cols, rows), b = max((cell + 1) * sz / int2(cols, rows), a + 1); float3 s = float3(0); float n = 0;
    // brightness for all three channels, or each by itself
    for (int y = a.y; y < b.y; y++) for (int x = a.x; x < b.x; x++) { float4 c = to_linear(e, t.read(uint2(x, y))); if (c.a > 0.02f) { const float3 l = u.a.w > 0.5f ? c.rgb / c.a : float3(dot(c.rgb, e.luma.rgb) / c.a); s += sqrt(max(l, 0.0f)) * c.a; n += c.a; } }
    // the logarithm of the mean of the roots: a gain of the light moves it by exactly that gain, and a light that comes and goes hardly counts
    o.write(float4(n > 0 ? 2 * log(s / n + 0.003f) : float3(0), n), g);
}
struct FlickMixU { float4 a; /* columns, rows, frames, strength */ float4 b; /* locked, -, -, - */ float4 w[17]; /* weight of frame, -, -, - ; frame 0 is the current one */ };
kernel void rs_gain(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant FlickMixU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    int cols = int(u.a.x), n = int(u.a.z); uint cell = g.y * uint(cols) + g.x; float3 cur = t.read(uint2(cell, 0)).rgb, s = float3(0), ws = float3(0);
    // frames that differ too much show something else (a cut, an object crossing) and do not count; what is locked to a reference is told that it does not
    for (int i = 0; i < n; i++) { float4 v = t.read(uint2(cell, i)); float3 d = v.rgb - cur, q = d * d * 2.37f, w = u.w[i].x * (u.b.x > 0.5f ? float3(1) : exp(-q * q)) * (v.a > 0 ? 1.0f : 0.0f); s += v.rgb * w; ws += w; }
    float3 k = select(float3(0), (s / max(ws, 1e-9f) - cur) * u.a.w, ws > 0); const float most = u.b.x > 0.5f ? 2.0f : 0.9f; o.write(float4(clamp(k, -most, most), 1), g);
}
kernel void rs_flicker(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> k [[texture(5)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = (float2(g) + 0.5f) / tsize(t) * tsize(k); float4 c = to_linear(e, t.read(g)); c.rgb *= exp(bspline(k, p, 1.0f / tsize(k)).rgb); o.write(from_linear(e, c), g);
}
