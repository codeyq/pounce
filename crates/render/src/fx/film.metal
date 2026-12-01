// Film effects.
// ---- grain: a field of Gaussian noise on a lattice tied to the frame (not to pixels), one independent field per frame
struct GrainU { uint4 a; /* seed, frame, columns, rows */ };
kernel void fm_lattice(texture2d<float, access::write> o [[texture(0)]], constant GrainU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    uint3 a = pcg3(uint3(g, u.a.y * 2 + u.a.x * 7919u)), b = pcg3(a ^ uint3(0x9e3779b9u, 0x7f4a7c15u, 0xf39cc060u));
    float r1 = sqrt(-2 * log(max(u01(a.x), 1e-7f))), r2 = sqrt(-2 * log(max(u01(a.z), 1e-7f))), t1 = PI2 * u01(a.y), t2 = PI2 * u01(b.x);
    o.write(float4(r1 * cos(t1), r1 * sin(t1), r2 * cos(t2), r2 * sin(t2)), g);
}
struct GrainMixU { float4 a; /* amount, softness, colour, lattice cells per pixel */ float4 b; /* shadows, midtones, highlights, samples per axis */ };
inline float grain_response(float y, float3 r) { float s = 1 - sstep(0.0f, 0.45f, y), h = sstep(0.45f, 1.0f, y); return (s * r.x + (1 - s - h) * r.y + h * r.z) * sstep(-0.02f, 0.06f, y) * (1 - 0.7f * sstep(0.9f, 1.08f, y)); }
inline float4 catmull5(texture2d<float> t, float2 p, float2 is) { // without the faint corners
    float2 b = floor(p - 0.5f) + 0.5f, f = p - b, w0 = f * (-0.5f + f * (1 - 0.5f * f)), w1 = 1 + f * f * (-2.5f + 1.5f * f), w2 = f * (0.5f + f * (2 - 1.5f * f)), w3 = f * f * (-0.5f + 0.5f * f), w12 = w1 + w2, p0 = (b - 1) * is, p3 = (b + 2) * is, m = (b + w2 / w12) * is;
    float4 w = float4(w12.x * w0.y, w0.x * w12.y, w3.x * w12.y, w12.x * w3.y); float c = w12.x * w12.y;
    return (t.sample(sLin, float2(m.x, p0.y), level(0)) * w.x + t.sample(sLin, float2(p0.x, m.y), level(0)) * w.y + t.sample(sLin, m, level(0)) * c + t.sample(sLin, float2(p3.x, m.y), level(0)) * w.z + t.sample(sLin, float2(m.x, p3.y), level(0)) * w.w) / (w.x + w.y + w.z + w.w + c);
}
// equal variance at any softness
inline float4 lattice_at(texture2d<float> n, float2 p, float soft) { float2 is = 1.0f / tsize(n); return mix(catmull5(n, p, is) * 1.17f, bspline(n, p, is) * 2.05f, soft); }
kernel void fm_grain(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> n [[texture(5)]], texture2d<float> n2 [[texture(6)]], constant GrainMixU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); if (s.a <= 1e-4f) { o.write(shown(s), g); return; }
    int m = int(u.b.w); float4 a = float4(0), b = float4(0);
    for (int j = 0; j < m; j++) for (int i = 0; i < m; i++) { float2 p = (float2(g) + (float2(i, j) + 0.5f) / float(m)) * u.a.w; a += lattice_at(n, p, u.a.y); b += bspline(n2, p * 0.5f, 1.0f / tsize(n2)) * 2.05f; }
    float4 k = (a * 0.86f + b * 0.5f * (0.4f + 0.6f * u.a.y)) / float(m * m); float3 v = s.rgb / s.a; float y = dot(v, LUMA);
    float3 d = mix(float3(k.w), k.rgb, u.a.z * 0.8f) * (u.a.x * 0.085f * code_amp(e) * grain_response(y / white_code(e), u.b.xyz));
    o.write(shown(float4((v + d) * s.a, s.a)), g);
}
// ---- vignette: exposure fall-off in linear light
struct VigU { float4 a; /* centre px, 1/half size px */ float4 b; /* amount, size, feather, exponent */ float4 c; /* colour linear, protect highlights */ };
kernel void fm_vignette(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant VigU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(shown(s), g); return; }
    float2 q = abs(float2(g) + 0.5f - u.a.xy) * u.a.zw; float r = pow(pow(q.x, u.b.w) + pow(q.y, u.b.w), 1 / u.b.w);
    float m = sstep(u.b.y - u.b.z, u.b.y + u.b.z + 1e-3f, r); m = m * m * (2 - m);
    float4 c = to_linear(e, s); float l = dot(c.rgb, e.luma.rgb) / c.a; m *= 1 - u.c.w * sstep(0.25f, 0.9f, l);
    // darkening multiplies the light towards the colour; a negative amount opens the corners up
    if (u.b.x >= 0) c.rgb *= mix(float3(1), u.c.rgb, m * u.b.x); else c.rgb *= exp2(-u.b.x * m * 1.6f);
    o.write(shown(m > 0 ? from_linear(e, c) : s), g);
}
// ---- film stock: exposure -> couplers -> per-layer curve -> dyes -> light
struct StockU { float4 slope; /* rgb contrast, toe */ float4 shift; /* rgb speed (stops), shoulder */ float4 m0, m1, m2; /* coupler rows */ float4 shTint, hiTint; /* rgb, - */ float4 a; /* strength, saturation, black, white */ float4 b; /* contrast, saturation user, fade, mono */ };
// 0..1 -> 0..1 with slope s at 1; hard = 0: slope 1/s at 0, hard = 1: flat at 0
inline float3 half_curve(float3 t, float3 s, float hard) { float3 soft = t / ((s - 1) * (1 - t) + 1); return s.r > 1 && hard > 0 ? mix(soft, pow(t, s), hard) : soft; }
inline float3 stock_curve(float3 v, float p, float3 s, float toe, float shoulder) { // keeps 0, 1 and the pivot
    float3 lo = p * half_curve(saturate(v / p), s, toe), hi = 1 - (1 - p) * half_curve(saturate((1 - v) / (1 - p)), s, shoulder); return select(hi, lo, v < p);
}
kernel void fm_stock(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant StockU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(s, g); return; }
    float3 v = s.rgb / s.a, l = max(e.to709 * enc_decode(e, v), 0.0f); const float pivot = 0.4895f; // display code of mid grey
    // highlights beyond the print's white keep most of their extra light on displays that can show it
    float over = max(1.0f, max3(l.r, l.g, l.b)); l /= over;
    if (u.b.w > 0.5f) l = float3(dot(l, float3(0.30f, 0.60f, 0.10f)));
    float3 x = log2(l / 0.18f + 0.0016f) + u.shift.rgb;
    float3 c = float3(dot(u.m0.rgb, x), dot(u.m1.rgb, x), dot(u.m2.rgb, x)); // couplers: each layer holds its neighbours back
    float3 d = saturate(pow(0.18f * max(exp2(c) - 0.0016f, 0.0f), 1 / 2.4f));
    float3 r = stock_curve(d, pivot, max(u.slope.rgb * (1 + u.b.x * 0.5f), 0.2f), u.slope.w, u.shift.w);
    float y = dot(r, LUMA); r = y + (r - y) * u.a.y * (1 + u.b.y);
    // dyes absorb: saturated colours get denser, not brighter
    float sat = saturate(max3(r.r, r.g, r.b) - min3(r.r, r.g, r.b)); r *= 1 - 0.09f * sat * sat;
    r += u.shTint.rgb * (1 - sstep(0.0f, 0.55f, y)) + u.hiTint.rgb * sstep(0.35f, 0.95f, y);
    float black = u.a.z + u.b.z * 0.11f; r = black + saturate(r) * (u.a.w - u.b.z * 0.05f - black);
    float3 out = enc_encode(e, e.from709 * (pow(max(r, 0.0f), 2.4f) * pow(over, 0.85f)));
    o.write(float4(mix(v, out, u.a.x) * s.a, s.a), g);
}
// ---- parts of the film look: the gate, the dyes, the lamp
kernel void fm_weave(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { const float2 sz = tsize(t), p = float2(g) + 0.5f - u.xy; o.write(catmull_pm(t, edge_map(p, sz, 1), 1.0f / sz), g); }
// light that a colour takes away, in proportion to how far it is from grey (neutral stays)
kernel void fm_density(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g), c = to_linear(e, s); if (c.a <= 1e-5f) { o.write(s, g); return; } const float3 l = max(e.to709 * c.rgb, 0.0f); const float m = max3(l.r, l.g, l.b), k = m > 1e-5f ? (m - min3(l.r, l.g, l.b)) / m : 0.0f;
    o.write(from_linear(e, float4(c.rgb * exp2(-u.x * k * k), c.a)), g);
}
kernel void fm_lamp(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float2 q = (float2(g) + 0.5f) * u.zw - 1; const float r2 = dot(q, q) * 0.5f; float4 c = to_linear(e, t.read(g)); const float x = 1 + r2 * r2 * 1.2f; c.rgb *= u.x * mix(1.0f, 1 / (x * x), u.y); o.write(from_linear(e, c), g);
}
