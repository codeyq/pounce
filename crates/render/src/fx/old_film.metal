#if !FM_HDR
// ---- old film: damage that changes every projected frame
struct OldU { float4 a; /* scratches, dust marks, flicker gain, density drift */ float4 b; /* burns, sepia, vignette, - */ float4 c; /* frame height px, aspect, jitter x px, jitter y px */ uint4 s; /* seed, frame, -, - */ };
// places are in frame heights. Scratch: (x, half width, opacity, brightness) (wander frequency, phase, seed, -). Dust: (x, y, reach, half width of a hair
// or 0) (radius, opacity, brightness, seed) (middle and end of a hair)
struct MarkU { float4 a; float4 b; float4 c; };
inline float seg(float2 p, float2 a, float2 b) { float2 d = b - a, q = p - a; return length(q - d * saturate(dot(q, d) / max(dot(d, d), 1e-9f))); }
// what the sepia tone below makes of white on a display, as light of the same luminance
constant float3 SEPIA_WHITE = float3(1.172f, 0.9847f, 0.6456f);
inline float3 mark_color(float l) { return float3(0.02f) + l * float3(0.93f, 0.91f, 0.84f); }
#endif
#undef FM_MARK
#if FM_HDR
#define FM_MARK(c) min(c, e.info.y)
#else
#define FM_MARK(c) c
#endif
kernel void FM_OLD(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant OldU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], constant MarkU* marks [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    float2 sz = tsize(t), is = 1.0f / sz; float H = u.c.x, asp = u.c.y; float2 pos = (float2(g) + 0.5f), p = pos / H; uint S = u.s.x * 977u + u.s.y;
    float2 q = pos - u.c.zw; float4 s = (u.c.z != 0 || u.c.w != 0) ? catmull_pm(t, q, is) : t.read(g);
    float4 c = s.a > 1e-4f ? float4(s.rgb / s.a, s.a) : float4(0); float3 v = c.rgb; float px = 1.0f / H;
#if FM_HDR
    const float3 light0 = enc_decode(e, v); const float y0 = dot(light0, e.luma.rgb), high = sstep(0.5f, 1.0f, y0);
#endif
    // black and white stock with a sepia tone
    const float white = white_code(e); float y = dot(v, LUMA); float3 sep = pow(float3(saturate(y / white)), float3(0.85f, 1.0f, 1.25f)) * float3(1.0f, 0.93f, 0.78f) * white; v = mix(v, mix(float3(y), sep, 0.85f), u.b.y);
    // exposure flicker, uneven density drifting slowly
    const float gain = u.a.z * (1 + (vnoise(p * 1.3f + float2(float(u.s.y) * 0.21f, 0), S) - 0.5f) * u.a.w);
    // exposure is light: code values of HDR are not
    if (hdr_code(e)) v = enc_encode(e, enc_decode(e, v) * pow(max(gain, 0.0f), 2.4f)); else v *= gain;
#if FM_HDR
    // An HDR output shows what SDR hides in its white: what the stock and its flicker do to code values (of a log, or of HDR) is stops there. Highlights keep the
    // light they have, with the sepia of white and at the edge of the frame too, and marks are as bright as white and no brighter
    if (high > 0) { const float3 l = mix(light0, e.from709 * (y0 * mix(float3(1), SEPIA_WHITE, 0.85f)), u.b.y); v = enc_encode(e, mix(enc_decode(e, v), l, high)); }
#endif
    // scratches: long, thin, wandering
    int ns = int(u.a.x), nd = int(u.a.y);
    for (int i = 0; i < ns; i++) {
        constant MarkU& m = marks[i]; float x = p.x - m.a.x; if (abs(x) > 0.006f) continue;
        x -= sin(p.y * m.b.x + m.b.y) * 0.0012f; float k = line_cover(x / px, m.a.y / px) * sstep(0.25f, 0.5f, vnoise(float2(float(i) * 9.1f, p.y * 7 + m.b.y), uint(m.b.z))); v = mix(v, FM_MARK(mark_color(m.a.w) * white), k * m.a.z);
    }
    // dust, hairs and blotches
    for (int i = ns; i < ns + nd; i++) {
        constant MarkU& m = marks[i]; float2 d = p - m.a.xy; if (dot(d, d) > m.a.z * m.a.z) continue; float k;
        if (m.a.w > 0) { float2 a = m.a.xy, b = m.c.xy, n = m.c.zw; float D = min(seg(p, a, b), seg(p, b, n)); k = line_cover(D / px, m.a.w / px); }
        else { float R = m.b.x * (0.75f + 0.5f * vnoise(float2(atan2(d.y, d.x) * 1.6f + 10, float(i)), uint(m.b.w))); k = saturate((R - length(d)) / px + 0.5f) * min(R * R / (px * px) * 4, 1.0f); }
        v = mix(v, FM_MARK(mark_color(m.b.z) * white), k * m.b.y);
    }
    // burns: rare brown edges with a white hole
    if (u.b.x > 0 && hash11(int(u.s.y / 7), u.s.x + 77u) < u.b.x * 0.6f) {
        uint h = u.s.x * 31u + u.s.y / 7u; float2 a = float2(hash11(1, h) * asp, hash11(2, h)); float grow = (0.04f + 0.22f * hash11(3, h)) * (0.5f + 0.5f * float(u.s.y % 7) / 7);
        float r = length(p - a) / grow + (vnoise(p * 14, h) - 0.5f) * 0.7f + (vnoise(p * 45, h + 1) - 0.5f) * 0.25f;
        v = mix(v, v * float3(0.62f, 0.34f, 0.14f), sstep(1.35f, 0.95f, r)); v = mix(v, FM_MARK(float3(0.12f, 0.04f, 0.01f) * white), sstep(1.02f, 0.88f, r)); v = mix(v, FM_MARK(float3(1.0f, 0.72f, 0.28f) * white), sstep(0.9f, 0.78f, r)); v = mix(v, FM_MARK(float3(1.0f, 0.97f, 0.9f) * white), sstep(0.8f, 0.6f, r));
    }
    float2 vg = (pos * is - 0.5f) * 2; float vr = length(vg * float2(0.85f, 0.95f)); 
#if FM_HDR
    v *= mix(1 - u.b.z * 0.85f * sstep(0.45f, 1.35f, vr + (vnoise(p * 2.0f, S + 5) - 0.5f) * 0.08f), 1.0f, high);
#else
    v *= 1 - u.b.z * 0.85f * sstep(0.45f, 1.35f, vr + (vnoise(p * 2.0f, S + 5) - 0.5f) * 0.08f);
#endif
    o.write(float4(max(v, 0.0f) * c.a, c.a), g);
}
#if FM_HDR
// in the codes of a log, grain of highlights is stops of light: light from white on gets a quarter of it
kernel void fm_spare(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> before [[texture(5)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 b = before.read(g); o.write(mix(t.read(g), b, 0.75f * sstep(0.5f, 1.0f, dot(enc_decode(e, unpremul(b).rgb), e.luma.rgb))), g);
}
#endif
