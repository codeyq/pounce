// ======================================================================= particles: a square for each, from far to near
struct PI { float4 at; /* middle, half sizes along and across, px */ float4 dir; /* cos, sin; where in its picture it comes from */ float4 color; /* premultiplied light */ float4 more; /* which picture (0: none) */ };
struct PV { float4 pos [[position]]; float2 q; float2 half_size [[flat]]; float4 color [[flat]]; };
vertex PV pt_vs(uint v [[vertex_id]], uint i [[instance_id]], device const PI* list [[buffer(0)]], constant float4& u [[buffer(1)]]) {
    PI p = list[i]; float2 c = float2(v & 1, v >> 1) * 2 - 1;
    // a pixel more on each side, for its edge
    float2 h = p.at.zw + 1.0f; float2 d = c * h; float2 x = p.at.xy + float2(p.dir.x * d.x - p.dir.y * d.y, p.dir.y * d.x + p.dir.x * d.y) - u.xy;
    PV o; o.pos = float4(x / u.zw * float2(2, -2) + float2(-1, 1), 0, 1); o.q = d; o.half_size = p.at.zw; o.color = p.color; return o;
}
constant int STYLE [[function_constant(0)]];
fragment float4 pt_fs(PV in [[stage_in]], texture2d<float> image [[texture(0)]]) {
    float2 h = max(in.half_size, 1e-3f), q = in.q / h; float k;
    if (STYLE == 4) {
        // the picture of a particle: all of the frame in its square
        constexpr sampler s(filter::linear, address::clamp_to_zero, coord::normalized);
        float2 in_edge = saturate(h - abs(in.q) + 0.5f);
        return image.sample(s, q * 0.5f + 0.5f, level(0)) * in.color * (in_edge.x * in_edge.y);
    }
    if (STYLE == 2) { float2 e = saturate(h - abs(in.q) + 0.5f); k = e.x * e.y; }
    else if (STYLE == 3) { // a streak: a line with round ends
        float r = h.y; float2 d = float2(max(abs(in.q.x) - (h.x - r), 0.0f), in.q.y); k = saturate(r - length(d) + 0.5f); }
    else if (STYLE == 1) { float m = min(h.x, h.y); k = saturate((1.0f - length(q)) * m + 0.5f); }
    else { float l = saturate(1.0f - length(q)); k = l * l * (3 - 2 * l); }
    // (smaller than a pixel: as much light as it has)
    k *= saturate(in.half_size.x * 2.0f) * saturate(in.half_size.y * 2.0f);
    return in.color * k;
}
// the colours of the places that particles come from
kernel void pt_take(texture2d<float> a [[texture(4)]], texture2d<float> b [[texture(5)]], texture2d<float> c [[texture(6)]], texture2d<float> d [[texture(7)]], constant uint4& n [[buffer(0)]], device const PI* from [[buffer(3)]], device PI* to [[buffer(4)]], uint i [[thread_position_in_grid]]) {
    constexpr sampler s(filter::linear, address::clamp_to_edge, coord::normalized);
    if (i >= n.x) return;
    PI p = from[i]; int k = int(p.more.x); float4 v = float4(1);
    if (k == 1) v = a.sample(s, p.dir.zw, level(0)); else if (k == 2) v = b.sample(s, p.dir.zw, level(0)); else if (k == 3) v = c.sample(s, p.dir.zw, level(0)); else if (k == 4) v = d.sample(s, p.dir.zw, level(0));
    p.color *= v; to[i] = p;
}
