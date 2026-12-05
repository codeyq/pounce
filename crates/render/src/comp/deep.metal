// The flat picture of a deep one (comp-deep): its tidy samples, nearest first, each over what lies behind it. A sample: light and alpha, then up to four
// colours of flat pictures (so much of the colour without alpha that one of them has at a pixel of the frame). Words of `d`: where the samples of each pixel begin, then the samples.
struct DpU { float4 a; /* width, height of the deep picture */ };
inline float4 dp_of(texture2d<float> t, uint2 p) { if (p.x >= t.get_width() || p.y >= t.get_height()) return float4(0); return t.read(p); }
kernel void dp_flat(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t1 [[texture(4)]], texture2d<float> t2 [[texture(5)]], texture2d<float> t3 [[texture(6)]], texture2d<float> t4 [[texture(7)]],
                    constant DpU& u [[buffer(0)]], device const uint* d [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    const uint w = uint(u.a.x), h = uint(u.a.y);
    if (g.x >= w || g.y >= h) { o.write(float4(0), g); return; }
    const uint i = g.y * w + g.x, base = w * h + 1; float4 out = float4(0);
    for (uint k = d[i]; k < d[i + 1]; k++) {
        const uint s = base + k * 20; float3 c = float3(as_type<float>(d[s]), as_type<float>(d[s + 1]), as_type<float>(d[s + 2])); const float a = as_type<float>(d[s + 3]);
        for (uint r = 0; r < 4; r++) {
            const uint q = s + 4 + r * 4; const int of = int(as_type<float>(d[q + 1])); if (of == 0) continue;
            const uint2 p = uint2(max(float2(as_type<float>(d[q + 2]), as_type<float>(d[q + 3])), float2(0)));
            const float4 v = of == 1 ? dp_of(t1, p) : of == 2 ? dp_of(t2, p) : of == 3 ? dp_of(t3, p) : dp_of(t4, p);
            c += as_type<float>(d[q]) * (v.a > 1e-6f ? v.rgb / v.a : float3(0));
        }
        out += float4(c, a) * (1 - out.a);
    }
    o.write(out, g);
}
