// Diffraction of an aperture and reflections of a lens (fx-optics), in light of the scene.
struct OpU { float4 a; float4 b; float4 c; float4 d; };
// what lies above the level (light, premultiplied), kept as colour: the share of each pixel above it
inline float3 op_high(float4 c, float level) { const float m = max(c.r, max(c.g, c.b)); return m > level ? c.rgb * ((m - level) / m) : float3(0); }
// the mean of a block of d by d of what lies above the level: a.x level, a.y d
kernel void op_down(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant OpU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const int d = int(u.a.y); const int2 m = int2(t.get_width(), t.get_height()); float3 s = float3(0);
    for (int j = 0; j < d; j++) for (int i = 0; i < d; i++) { const int2 q = int2(g) * d + int2(i, j); if (q.x < m.x && q.y < m.y) s += op_high(to_linear(e, t.read(uint2(q))), u.a.x); }
    o.write(float4(s / float(d * d), 0), g);
}
struct Tap { float4 at; float4 w; };
// light that falls here from every place of the pattern about it (a.x: how many)
kernel void op_spread(texture2d<float, access::write> o [[texture(0)]], texture2d<float> h [[texture(4)]], constant OpU& u [[buffer(0)]], constant Tap* taps [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    const int2 m = int2(h.get_width(), h.get_height()); float3 s = float3(0);
    for (int k = 0; k < int(u.a.x); k++) { const int2 q = int2(g) - int2(taps[k].at.xy); if (all(q >= 0) && all(q < m)) s += h.read(uint2(q)).rgb * taps[k].w.rgb; }
    o.write(float4(s, 0), g);
}
// the picture with the light of its highlights moved into their patterns: a.x level; b: share of each colour that leaves; c.xy: the frame in the gathered picture; d: amount of each colour
kernel void op_diffract(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> s [[texture(5)]], constant OpU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float2 r = (float2(g) + 0.5f) / float2(t.get_width(), t.get_height()) / u.c.xy; const float4 c = to_linear(e, t.read(g));
    const float3 add = s.sample(sLin, r, level(0)).rgb * u.d.rgb - op_high(c, u.a.x) * u.b.rgb;
    const float ha = saturate(max(add.r, max(add.g, add.b)));
    o.write(shown(from_linear(e, float4(c.rgb + add, c.a + ha * (1 - c.a)))), g);
}
struct Element { float4 a; /* place on the line, blur level, share of the light, - */ float4 tint; };
// a: middle (share of the frame), amount, how many; b.x: how much further red is than blue, b.yz: the frame in the gathered pictures
kernel void op_reflect(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> b0 [[texture(5)]], texture2d<float> b1 [[texture(6)]], texture2d<float> b2 [[texture(7)]],
                       constant OpU& u [[buffer(0)]], constant Element* el [[buffer(2)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float2 r = (float2(g) + 0.5f) / float2(t.get_width(), t.get_height()), mid = u.a.xy; const float4 c = to_linear(e, t.read(g)); float3 add = float3(0);
    for (int k = 0; k < int(u.a.w); k++) {
        const float4 a = el[k].a; float3 l;
        for (int ch = 0; ch < 3; ch++) {
            // the reflection of every colour a little larger or smaller: the glass bends them differently
            const float s = a.x * (1 + u.b.x * float(1 - ch)); const float2 f = float2(s);
            const float2 q = (mid + (r - mid) / f) / u.b.yz;
            const float4 v = a.y < 0.5f ? b0.sample(sZero, q, level(0)) : a.y < 1.5f ? b1.sample(sZero, q, level(0)) : b2.sample(sZero, q, level(0));
            l[ch] = v[ch] / abs(f.x * f.y);
        }
        add += l * a.z * el[k].tint.rgb;
    }
    add *= u.a.z; const float ha = saturate(max(add.r, max(add.g, add.b)));
    o.write(shown(from_linear(e, float4(c.rgb + add, c.a + ha * (1 - c.a)))), g);
}
