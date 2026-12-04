// Lights of one's own: the form of what is seen, guessed (how near things are, the outline of who and what stands out, the fine of the surface), and how it shines.
constant int FC_MODE [[function_constant(0)]];
struct FormU { float4 a; /* size of the output in px of this level, - */ };
// ---- a body from its outline: the surface u with lap u = -4 that is 0 at the edge; its root is the height (of a disc: the ball). By halves from coarse to fine
kernel void rl_begin(texture2d<float, access::write> o [[texture(0)]], texture2d<float> m [[texture(4)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(0, m.sample(sLin, (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()), level(0)).r, 0, 0), g); }
kernel void rl_grow(texture2d<float, access::write> o [[texture(0)]], texture2d<float> m [[texture(4)]], texture2d<float> c [[texture(5)]], uint2 g [[thread_position_in_grid]]) {
    const float2 p = (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()); const float k = m.sample(sLin, p, level(0)).r; const float s = float(o.get_width()) / float(c.get_width()); o.write(float4(c.sample(sLin, p, level(0)).r * s * s * saturate(k * 2), k, 0, 0), g);
}
kernel void rl_relax(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) {
    const int2 p = int2(g), m = int2(t.get_width(), t.get_height()) - 1; const float2 c = t.read(g).rg;
    // beyond the frame it goes on as it is
    #define RL(dx, dy) t.read(uint2(clamp(p + int2(dx, dy), int2(0), m))).r
    const float v = (RL(1, 0) + RL(-1, 0) + RL(0, 1) + RL(0, -1) + 4) * 0.25f; o.write(float4(mix(0.0f, c.r + (v - c.r) * 1.0f, sstep(0.35f, 0.65f, c.g)), c.g, 0, 0), g);
}
struct NormU { float4 a; /* relief, detail, texels of the form per px, height of the frame px */ };
// ---- slopes: of the body, of the depth where there is no body, of the fine; out: normal, how much of a body
kernel void rl_normal(texture2d<float, access::write> o [[texture(0)]], texture2d<float> b [[texture(4)]], texture2d<float> d [[texture(5)]], texture2d<float> y0 [[texture(6)]], texture2d<float> y1 [[texture(7)]], constant NormU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 sz = float2(o.get_width(), o.get_height()), p = (float2(g) + 0.5f) / sz, bs = tsize(b), q = p * bs;
    // the root of a smooth surface: its slope by the surface's own, so that the rim is steep and not torn
    const float2 c = bspline(b, q, 1.0f / bs).rg; const float ux = (bspline(b, q + float2(1, 0), 1.0f / bs).r - bspline(b, q - float2(1, 0), 1.0f / bs).r) * 0.5f, uy = (bspline(b, q + float2(0, 1), 1.0f / bs).r - bspline(b, q - float2(0, 1), 1.0f / bs).r) * 0.5f;
    const float h = sqrt(max(c.r, 0.0f)); float2 s = float2(ux, uy) / max(2 * h, 0.35f); s *= u.a.x; const float body = sstep(0.4f, 0.75f, c.g);
    // a depth of 1 is a third of the frame
    const float2 is = 1.0f / tsize(d); float2 w = float2(d.sample(sLin, p + float2(is.x, 0), level(0)).r - d.sample(sLin, p - float2(is.x, 0), level(0)).r, d.sample(sLin, p + float2(0, is.y), level(0)).r - d.sample(sLin, p - float2(0, is.y), level(0)).r) * (0.5f * u.a.w * 0.35f * u.a.x);
    // (a step from one thing to another is no slope of either)
    const float lw = length(w); w *= min(1.0f, 0.8f / max(lw, 1e-5f)) * sstep(3.0f, 1.0f, lw);
    float2 all = mix(w, s, body);
    const uint2 m = uint2(sz) - 1; const float2 f = float2(y0.read(min(g + uint2(1, 0), m)).r - y1.read(min(g + uint2(1, 0), m)).r - y0.read(g.x > 0 ? g - uint2(1, 0) : g).r + y1.read(g.x > 0 ? g - uint2(1, 0) : g).r, y0.read(min(g + uint2(0, 1), m)).r - y1.read(min(g + uint2(0, 1), m)).r - y0.read(g.y > 0 ? g - uint2(0, 1) : g).r + y1.read(g.y > 0 ? g - uint2(0, 1) : g).r) * 0.5f;
    all += f * u.a.y; const float height = mix(d.sample(sLin, p, level(0)).r * 0.35f, h / bs.y * (u.a.x > 0 ? 1.0f : 0.0f) + 0.1f, body); o.write(float4(normalize(float3(-all, 1)), height), g);
}
struct LightU { float4 at; /* x y px, height px, kind */ float4 to; /* x y px, reach px, cos of the cone */ float4 color; /* linear x intensity */ float4 c; /* soft, -, -, - */ };
struct ShadeU { float4 a; /* ambient, shine, lights, white */ float4 b; /* height px, share of who, -, - */ };
kernel void rl_shade(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> n [[texture(5)]], texture2d<float> m [[texture(6)]], constant ShadeU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], constant LightU* L [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    const float4 c = t.read(g); if (c.a <= 1e-5f) { o.write(c, g); return; } const float2 p = float2(g) + 0.5f; const float4 f = n.sample(sLin, p / tsize(t), level(0)); const float3 N = normalize(f.xyz);
    if (FC_MODE == 2) { o.write(float4((N * float3(0.5f, -0.5f, 0.5f) + 0.5f) * (u.a.w * c.a), c.a), g); return; }
    const float3 P = float3(p, f.w * u.b.x); float3 add = float3(0), spec = float3(0); float all = 0;
    for (int i = 0; i < int(u.a.z); i++) {
        const int kind = int(L[i].at.w); const float3 A = L[i].at.xyz; float3 l; float k = 1;
        if (kind == 1) l = normalize(A - float3(L[i].to.xy, 0));
        else { const float3 d = A - P; const float far = length(d); l = d / max(far, 1e-3f); const float r = far / L[i].to.z; k = 1 / (1 + r * r); k *= sstep(4.0f, 2.0f, r);
            if (kind == 3) { const float3 ax = normalize(float3(L[i].to.xy, 0) - A); const float cs = dot(-l, ax), c1 = L[i].to.w, c0 = mix(c1, 1.0f, L[i].c.x * 0.9f + 0.02f); k *= sstep(c1, c0, cs); } }
        const float df = max(dot(N, l), 0.0f) * k; add += L[i].color.rgb * df; all += L[i].color.a * df; const float3 h = normalize(l + float3(0, 0, 1)); spec += L[i].color.rgb * (pow(max(dot(N, h), 0.0f), 40.0f) * k * step(0.0f, dot(N, l)));
    }
    const float who = mix(1.0f, m.read(g).r, u.b.y); all = saturate(all) * who;
    if (FC_MODE == 1) { o.write(c * all, g); return; }
    const float4 C = to_linear(e, c); const float3 col = C.rgb / C.a; const float3 v = mix(col, col * (u.a.x + add) + spec * u.a.y, who); o.write(from_linear(e, float4(v * C.a, C.a)), g);
}
