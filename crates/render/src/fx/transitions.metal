// Transitions: A and B are premultiplied code-value pictures of the whole frame (transparent where a side has nothing).
constant int FC_MODE [[function_constant(0)]];
constant int FC_SHAPE [[function_constant(1)]];
struct TrU { float4 p; /* progress, softness, width px, height px */ float4 a; float4 b; float4 color; /* code values */ };

// ---- dissolves: 0 cross, 1 additive (two exposures of one film), 2 film (linear light), 3 dip to colour, 4 by brightness, 5 the lighter one
kernel void tr_dissolve(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], texture2d<float> R [[texture(6)]], constant TrU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 a = A.read(g), b = B.read(g); float p = u.p.x; float4 r;
    switch (FC_MODE) {
        case 0: r = mix(a, b, p); break;
        case 1: { r = to_linear(e, a) * (1 - sstep(0.5f, 1.0f, p)) + to_linear(e, b) * sstep(0.0f, 0.5f, p); r.a = saturate(r.a); r = from_linear(e, r); break; }
        case 2: r = from_linear(e, mix(to_linear(e, a), to_linear(e, b), p)); break;
        case 3: { float k = max(a.a, b.a) * u.color.a; /* wherever one of them is: what is not there comes and goes with the colour */ r = mix(u.p.y < 0.5f ? a : b, float4(u.color.rgb * k, k), p); break; }
        case 4: { float y = saturate((a.a > 1e-4f ? dot(a.rgb / a.a, LUMA) : b.a > 1e-4f ? dot(b.rgb / b.a, LUMA) : 0.0f) * R.read(uint2(0)).y + R.read(uint2(0)).x), v = u.a.x > 0.5f ? y : 1 - y, s = max(u.p.y, 0.004f); r = mix(a, b, sstep(0.0f, 1.0f, (p * (1 + s) - v) / s)); break; }
        default: r = max(a * min(2 - 2 * p, 1.0f), b * min(2 * p, 1.0f)); break;
    }
    o.write(shown(r), g);
}
// how the brightness of a picture spreads: offset and scale that bring it to 0..1
kernel void tr_range(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], uint2 g [[thread_position_in_grid]]) {
    const int2 n = int2(64, 36); float2 is = 1.0f / float2(n); float m = 0, v = 0, w = 0, lo = 1e9f, hi = -1e9f;
    for (int j = 0; j < n.y; j++) for (int i = 0; i < n.x; i++) { float4 c = float4(0); for (int k = 0; k < 4; k++) c += A.sample(sLin, (float2(i, j) + 0.25f + 0.5f * float2(k & 1, k >> 1)) * is, level(0)); if (c.a < 0.01f) continue; float y = dot(c.rgb / c.a, LUMA); m += y; v += y * y; w += 1; lo = min(lo, y); hi = max(hi, y); }
    if (w < 1) { o.write(float4(0, 1, 0, 0), g); return; } m /= w; float s = sqrt(max(v / w - m * m, 0.0f)); lo = max(lo, m - 2.2f * s); hi = min(hi, m + 2.2f * s); float k = 1 / max(hi - lo, 0.02f); o.write(float4(-lo * k, k, 0, 0), g);
}
// the mixed picture (0) or one picture (1) in linear light, four times smaller
kernel void tr_light(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], constant TrU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    uint2 m = uint2(A.get_width() - 1, A.get_height() - 1); float4 s = float4(0);
    for (uint k = 0; k < 16; k++) { uint2 q = min(g * 4 + uint2(k & 3, k >> 2), m); float4 c = to_linear(e, A.read(q)); if (FC_MODE == 0) c = mix(c, to_linear(e, B.read(q)), u.p.x); s += c; }
    o.write(s / 16, g);
}
// ---- flash
// never lighter than white (or than the picture is): the same in a picture for 100 and for 1000 nits
inline float3 rise(float3 x, float3 c, float3 w) { float3 room = max(max(w, c) - c, 1e-4f); return c + room * (1 - exp(-max(x - c, 0.0f) / room)); }
kernel void tr_flash(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], texture2d<float> N [[texture(6)]], texture2d<float> W [[texture(7)]], constant TrU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float k = u.p.y, amount = u.p.z; float2 p = float2(g) + 0.5f, uv = p / tsize(A); float4 c = mix(to_linear(e, A.read(g)), to_linear(e, B.read(g)), u.p.x);
    float4 n = bspline(N, uv * tsize(N), 1 / tsize(N)), w = bspline(W, uv * tsize(W), 1 / tsize(W)); float a = max(c.a, k * max(A.read(g).a, B.read(g).a)); // light on the whole frame, also where one of the pictures is empty
    float gain = exp2(k * (1.5f + 4.5f * amount)) - 1; float3 x = c.rgb + c.rgb * gain + (n.rgb * 0.5f + w.rgb * 0.8f) * gain * 0.6f * k, white = u.color.rgb * a; float3 r = rise(x, c.rgb, white);
    float wash = sstep(0.0f, 1.0f, k * k * (0.25f + 0.85f * amount)); r = mix(r, white, wash); o.write(shown(from_linear(e, float4(r, a))), g);
}
// ---- pixelate: averages of blocks, then blocks with exact edges
struct CellsU { float4 a; /* block, width, height in texels of the source, share of B */ float4 n; /* blocks across, down */ };
kernel void tr_cells(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], constant CellsU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 sz = u.a.yz, lo = (float2(g) - u.n.xy * 0.5f) * u.a.x + sz * 0.5f, hi = lo + u.a.x; float2 a0 = clamp(lo, float2(0), sz), a1 = clamp(hi, float2(0), sz); if (any(a1 - a0 < 0.01f)) { a0 = clamp(lo, float2(0), sz - 1); a1 = a0 + 1; }
    int2 n = int2(clamp(ceil(a1 - a0), 1.0f, 12.0f)); float4 s = float4(0); float2 isA = 1 / tsize(A), isB = 1 / tsize(B);
    for (int j = 0; j < n.y; j++) for (int i = 0; i < n.x; i++) {
        float2 q = a0 + (a1 - a0) * (float2(i, j) + 0.5f) / float2(n); float4 c = float4(0); if (u.a.w < 1) { float4 v = A.sample(sLin, q * isA, level(0)); c = (FC_MODE ? v : to_linear(e, v)) * (1 - u.a.w); } if (u.a.w > 0) { float4 v = B.sample(sLin, q * isB, level(0)); c += (FC_MODE ? v : to_linear(e, v)) * u.a.w; } s += c;
    }
    o.write(from_linear(e, s / float(n.x * n.y)), g);
}
kernel void tr_mosaic(texture2d<float, access::write> o [[texture(0)]], texture2d<float> C [[texture(4)]], constant CellsU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 q = (float2(g) + 0.5f - u.a.yz * 0.5f) / u.a.x + u.n.xy * 0.5f, b = floor(q), f = (q - b - 0.5f) * u.a.x; // px from the middle of the block
    float2 k = saturate(abs(f) - u.a.x * 0.5f + 0.5f) * select(float2(-1), float2(1), f > 0), m = u.n.xy - 1;
    float4 c = C.read(uint2(clamp(b, float2(0), m))); if (k.x != 0) c = mix(c, C.read(uint2(clamp(b + float2(sign(k.x), 0), float2(0), m))), abs(k.x)); if (k.y != 0) { float4 d = C.read(uint2(clamp(b + float2(0, sign(k.y)), float2(0), m))); c = mix(c, d, abs(k.y)); }
    o.write(shown(c), g);
}
// A and B each through a similarity about the centre (mirrored outside), then mixed: 0 code values, 1 linear light
struct SimU { float4 a; /* scale A, angle A, scale B, angle B */ float4 b; /* mix, offset px of both, B offset extra px */ float4 c; /* centre px, - */ };
inline float4 sim_at(texture2d<float> t, float2 p, float2 ctr, float sc, float an, float2 off) { float2 d = p - ctr - off; float c = cos(an), s = sin(an); d = float2(d.x * c + d.y * s, -d.x * s + d.y * c) / sc; float2 sz = tsize(t); if (sc == 1 && an == 0 && all(off == 0)) return t.sample(sLin, p / sz, level(0)); return t.sample(sMir, (ctr + d) / sz, level(0)); }
kernel void tr_sim(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], constant SimU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = float2(g) + 0.5f; float m = u.b.x; float4 a = m < 1 ? sim_at(A, p, u.c.xy, u.a.x, u.a.y, u.b.yz) : float4(0), b = m > 0 ? sim_at(B, p, u.c.xy, u.a.z, u.a.w, u.b.yz + float2(u.b.w, u.c.z)) : float4(0);
    // (FC_SHAPE: as light, for what goes on with light)
    if (FC_SHAPE) { o.write(m <= 0 ? to_linear(e, a) : m >= 1 ? to_linear(e, b) : mix(to_linear(e, a), to_linear(e, b), m), g); return; }
    o.write(shown(m <= 0 ? a : m >= 1 ? b : FC_MODE ? from_linear(e, mix(to_linear(e, a), to_linear(e, b), m)) : mix(a, b, m)), g);
}
// ---- glitch: blocks change sides at their own moment
struct GlU { float4 a; /* progress, px, block, - */ uint4 s; };
kernel void tr_blocks(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], constant GlU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float t = sstep(0.12f, 0.88f, u.a.x), k = 0; if (t <= 0 || t >= 1) { o.write(t <= 0 ? A.read(g) : B.read(g), g); return; }
    int n = int(clamp(ceil(0.75f / u.a.y), 1.0f, 4.0f)); // pixels larger than the pattern show their share of it
    for (int i = 0; i < n * n; i++) {
        float2 q = (float2(g) + (float2(i % n, i / n) + 0.5f) / float(n)) / u.a.y; float h = mix(hash12(int2(floor(q / float2(u.a.z * 4, u.a.z * 0.7f))), 3u), hash11(int(q.y / 5), u.s.x * 31u + 7u), 0.45f);
        k += h * 0.98f + 0.01f < t ? 1.0f : 0.0f;
    }
    o.write(mix(A.read(g), B.read(g), k / float(n * n)), g);
}
kernel void tr_limit(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> P [[texture(5)]], constant TrU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float4 c = t.read(g), p = P.read(g); c.rgb = min(c.rgb, max(u.color.rgb * c.a, p.rgb)); o.write(shown(c), g);
}
// Light that is added to a picture: the film saturates, so that colours go to white instead of clipping. `top` is where it ends: a little above white,
// higher where the display can show more.
inline float3 expose(float3 c, float3 light, float a, float top) { float3 x = c + light, w = max(float3(top * a), c); return rise(x, c, w); }
// ---- light leak: light gets into the camera at its sides
struct LeakU { float4 a; /* progress, amount, seed, aspect */ float4 c; /* colour, linear */ float4 b; /* highest light, - */ };
// the light alone is soft: a picture four times smaller
kernel void tr_leak_light(texture2d<float, access::write> o [[texture(0)]], constant LeakU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float p = u.a.x; float2 x = (float2(g) + 0.5f) * u.b.y; float as = u.a.w, env = sin(PI2 * 0.5f * p); uint S = uint(u.a.z);
    float n = fbm3(float3(x * 0.8f + float2(-p * 0.5f, p * 0.2f), p * 1.1f), S, 3), n2 = fbm3(float3(x * 2.4f + float2(p * 0.4f, 0), p * 1.7f + 5), S + 9u, 2); float3 L = float3(0);
    for (int i = 0; i < 4; i++) {
        float h = hash11(i, S + 40u), k = hash11(i, S + 41u), y0 = hash11(i, S + 42u), t = saturate((p - 0.045f * float(i)) / 0.82f), life = sstep(0.0f, 0.45f, t) * sstep(0.97f, 0.5f, t) * sstep(0.86f, 0.50f, p); bool left = ((i + S) & 1u) == 0u;
        // each comes in over its side, reaches into the frame and is gone
        float2 q = float2(mix(-0.35f, as * (0.10f + 0.30f * h), sstep(0.0f, 0.62f, t)), 0.1f + 0.8f * y0 + (k - 0.5f) * 0.5f * t); if (!left) q.x = as - q.x;
        float2 d = x - q; float an = (k - 0.5f) * 1.0f + n * 0.5f; d = float2(d.x * cos(an) + d.y * sin(an), -d.x * sin(an) + d.y * cos(an)); d += n * 0.22f; d /= float2(0.13f + 0.17f * h, 0.42f + 0.40f * k) * (0.75f + 0.45f * u.a.y);
        // red reaches further through than green, green further than blue
        float r2 = dot(d, d) * (1 - 0.35f * n2); float3 w = exp(-r2 * float3(0.75f, 1.35f, 2.2f)) - float3(0.030f); L += max(w, 0.0f) * life * (0.7f + 0.6f * h) * (1 + 0.6f * n2);
    }
    L += max(L.r - 0.75f, 0.0f) * float3(0.9f, 0.8f, 0.6f); // the core is too bright to have a colour
    o.write(float4(max(L * mix(u.c.rgb, float3(u.c.r, u.c.r, u.c.r), 0.15f) * (1.2f + 2.4f * u.a.y) * sqrt(env), 0.0f), 1), g);
}
kernel void tr_leak(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], texture2d<float> L [[texture(6)]], constant LeakU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 a0 = A.read(g), b0 = B.read(g), c = mix(to_linear(e, a0), to_linear(e, b0), sstep(0.30f, 0.70f, u.a.x)); float2 is = 1.0f / tsize(L); float3 light = bspline(L, (float2(g) + 0.5f) * 0.25f, is).rgb;
    float a = max(c.a, saturate(max3(light.r, light.g, light.b)) * max(a0.a, b0.a)); o.write(shown(from_linear(e, float4(expose(c.rgb, light * a, a, u.b.x), a))), g);
}
// ---- film burn: the gate holds the frame too long; it browns, blisters and burns through
struct BurnU { float4 a; /* progress, amount, seed, aspect */ float4 b; /* flicker, highest light, - */ };
// the heat alone is soft: noise of a few pixels at 1080 and up, so half the size is enough
kernel void tr_burn_heat(texture2d<float, access::write> o [[texture(0)]], constant BurnU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float p = u.a.x; float2 x = (float2(g) + 0.5f) * u.b.z; uint S = uint(u.a.z);
    float n = fbm3(float3(x * 2.0f, p * 1.2f), S, 4), f = fbm3(float3(x * 8.0f, p * 2.5f + 3), S + 5u, 3), hot = 0;
    for (int i = 0; i < 3; i++) { float2 q = float2((0.15f + 0.7f * hash11(i, S + 1u)) * u.a.w, 0.15f + 0.7f * hash11(i, S + 2u)); hot = max(hot, 1 - length(x - q) / (0.75f + 0.5f * hash11(i, S + 3u))); }
    o.write(float4(hot * 0.80f + n * 0.85f + f * 0.14f * u.a.y), g);
}
kernel void tr_burn(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], texture2d<float> Heat [[texture(6)]], constant BurnU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float p = u.a.x; float4 a = A.read(g), b = B.read(g); float env = sin(PI2 * 0.5f * p);
    float heat = bspline(Heat, (float2(g) + 0.5f) * 0.5f, 1.0f / tsize(Heat)).x;
    float front = mix(1.20f, -0.90f, saturate((p - 0.04f) / 0.92f)), d = heat - front; // > 0 burnt through
    float4 c = to_linear(e, a), v = to_linear(e, b); float w = 0.10f + 0.12f * u.a.y, k = sstep(-0.015f, 0.04f, d), top = u.b.y, ra = max(c.a, v.a);
    // before the front: the lamp shines through, the emulsion browns, then chars in a narrow band
    float soak = sstep(-0.34f, -0.06f, d) * u.a.y, charr = sstep(-w * 1.2f, -w * 0.15f, d) * (1 - k); float3 src = c.rgb * (1 + soak * float3(0.9f, 0.35f, 0.05f)) + soak * soak * float3(0.16f, 0.045f, 0.006f) * c.a; src = mix(src, float3(0.020f, 0.007f, 0.002f) * c.a, charr * 0.92f);
    // at the front a thin ember, behind it the bare lamp that settles into B
    float calm = 1 - sstep(0.80f, 1.0f, p), start = sstep(0.0f, 0.1f, p); float rim = exp(-d * d / (w * w * 0.020f)), glow = exp(-max(d, 0.0f) / (w * 0.95f)) * k, warm = exp(-d * d * 16);
    float4 r = mix(float4(src, c.a), v, k); r.a = mix(c.a, v.a, k); float3 light = (rim * float3(2.6f, 0.75f, 0.10f) + glow * float3(3.4f, 2.3f, 1.25f) * u.a.y + warm * float3(0.16f, 0.044f, 0.006f) * u.b.x * env) * (0.35f + 0.65f * u.a.y) * calm * start * ra;
    r.rgb = expose(r.rgb, light, ra, top); r.a = max(r.a, saturate(max3(light.r, light.g, light.b)) * ra); o.write(shown(from_linear(e, r)), g);
}
// ---- morph cut: both sides warped along the motion between them
// how far the motion can be believed: both directions agree and the pictures look alike along it (x), everywhere 1 (y)
kernel void tr_trust(texture2d<float, access::write> o [[texture(0)]], texture2d<float> mid [[texture(4)]], texture2d<float> ab [[texture(5)]], texture2d<float> ba [[texture(6)]], texture2d<float> A [[texture(7)]], texture2d<float> B [[texture(8)]], constant TrU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 is = 1.0f / tsize(mid), p = float2(g) + 0.5f, f = mid.read(g).rg, pa = (p - f * u.p.x) * is, pb = (p + f * (1 - u.p.x)) * is;
    float2 fa = ab.sample(sLin, pa, level(0)).rg - f, fb = -ba.sample(sLin, pb, level(0)).rg - f; float tol = 1.0f + 0.06f * length(f), c = max(exp(-dot(fa, fa) / (2 * tol * tol)), exp(-dot(fb, fb) / (2 * tol * tol)));
    float d = (A.sample(sLin, pa, level(0)).r - B.sample(sLin, pb, level(0)).r) / 0.07f; o.write(float4(c * exp(-d * d), 1, 0, 0), g);
}
inline float believed(texture2d<float> near, texture2d<float> wide, float2 uv) { return sstep(0.35f, 0.7f, near.sample(sLin, uv, level(0)).r) * sstep(0.3f, 0.55f, wide.sample(sLin, uv, level(0)).r); }
kernel void tr_share(texture2d<float, access::write> o [[texture(0)]], texture2d<float> near [[texture(4)]], texture2d<float> wide [[texture(5)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(believed(near, wide, (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()))), g); }
kernel void tr_morph(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], texture2d<float> mid [[texture(6)]], texture2d<float> near [[texture(7)]], texture2d<float> wide [[texture(8)]], constant TrU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 sz = tsize(A), is = 1.0f / sz, p = float2(g) + 0.5f, uv = p * is; float t = u.p.x; float2 f = mid.sample(sLin, uv, level(0)).rg * sz / tsize(mid);
    float4 plain = mix(to_linear(e, A.read(g)), to_linear(e, B.read(g)), t);
    // where the motion cannot be believed the pictures simply dissolve; unrelated pictures do so as a whole
    float k = believed(near, wide, uv); float4 r = plain;
    if (k > 0) r = mix(plain, mix(to_linear(e, catmull_pm(A, p - f * t, is)), to_linear(e, catmull_pm(B, p + f * (1 - t), is)), t), k);
    r.a = saturate(r.a); o.write(shown(from_linear(e, r)), g);
}
