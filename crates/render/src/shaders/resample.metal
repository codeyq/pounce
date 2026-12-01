// ======================================================================= resampling in linear premultiplied light, one axis at a time
struct ResU {
    float3x3 yuv; float4 yuvOff;   // as LayerU
    float4 chroma;                 // chroma uv offset xy
    int4 rect;                     // first texel and size of the picture in the source texture
    float4 grid;                   // source position of output t: a * t + b; widest support in source texels, kernel units per table
    int4 info;                     // first source row of this pass, alpha mode, table entries per unit
    float4 k[3];                   // transfer constants
};
constant int RS_KIND [[function_constant(0)]];   // as SRC_*
constant int RS_TF [[function_constant(1)]];
constant int RS_STEP [[function_constant(2)]];   // source pixels per texel and axis: previews of far larger opaque sources start from averages
inline float4 rs_texel(int2 p, constant ResU& u, texture2d<float> t0, texture2d<float> t1, texture2d<float> t2) {
    p = clamp(p, int2(0), u.rect.zw - 1); float4 c;
    if (RS_STEP > 1) {
        float2 z = float2(t0.get_width(), t0.get_height()), m = float2(u.rect.xy) + (float2(p) + 0.5f) * float(RS_STEP); float3 v = float3(0);
        for (int i = 0; i < (RS_STEP > 2 ? 4 : 1); i++) {
            float2 uv = (m + (RS_STEP > 2 ? float2(i & 1, i >> 1) * 2 - 1 : float2(0))) / z;
            v += RS_KIND == 2 ? t0.sample(sLin, uv).rgb : u.yuv * (float3(t0.sample(sLin, uv).r, t1.sample(sLin, uv + u.chroma.xy).rg) * u.yuvOff.w - u.yuvOff.xyz);
        }
        return float4(tf_decode(uint(RS_TF), (constant float*)u.k, RS_STEP > 2 ? v * 0.25f : v), 1);
    }
    p += u.rect.xy;
    if (RS_KIND == 2) { c = t0.read(uint2(p)); if (u.info.y == 0) c.a = 1; else if (u.info.y == 2 && c.a > 1e-5f) c.rgb /= c.a; }
    else {
        float2 uv = (float2(p) + 0.5f) / float2(t0.get_width(), t0.get_height());
        float3 y = float3(t0.read(uint2(p)).r, t1.sample(sLin, uv + u.chroma.xy).rg) * u.yuvOff.w - u.yuvOff.xyz;
        c = float4(u.yuv * y, RS_KIND == 1 ? t2.read(uint2(p)).r * u.yuvOff.w : 1.0f);
        if (u.info.y == 2 && c.a > 1e-5f) c.rgb /= c.a;
    }
    float3 l = tf_decode(uint(RS_TF), (constant float*)u.k, c.rgb); return float4(l * c.a, c.a);
}
// the kernel is a table over the distance from its middle
inline float rs_weight(constant float* table, float n, float x) { float p = abs(x) * n; uint i = uint(p); return mix(table[i], table[i + 1], p - float(i)); }
// A threadgroup makes runs of neighbouring texels along the axis in 8 lines: each source texel is fetched and decoded once for a whole run.
#define RS_CACHE 128
#define RS_LINES 8
#define RS_RUN(ALONG, ACROSS, SHIFT, ROOM, TEXEL, AT) \
    threadgroup float4 cache[RS_LINES][RS_CACHE]; \
    uint n = size / RS_LINES, t = index % n, line = index / n; \
    float w = u.grid.z, scale = max(abs(u.grid.x), 1.0f), off = u.grid.y - float(SHIFT), p = u.grid.x * (float(ALONG * n) + 0.5f) + off, q = p + u.grid.x * float(n - 1); \
    int first = int(ceil(min(p, q) - w - 0.5f)), count = min(int(floor(max(p, q) + w - 0.5f)) - first + 1, RS_CACHE); \
    uint across = ACROSS * RS_LINES + line; \
    for (int k = int(t); k < count; k += int(n)) { int i = first + k; cache[line][k] = TEXEL; } \
    threadgroup_barrier(mem_flags::mem_threadgroup); \
    uint o = ALONG * n + t; if (o >= ROOM) return; \
    float s = u.grid.x * (float(o) + 0.5f) + off; int a = int(ceil(s - w - 0.5f)), b = min(int(floor(s + w - 0.5f)), first + RS_CACHE - 1); \
    Taps sum = taps_none(); float step = 1 / scale, x = (float(a) + 0.5f - s) * step; float4 lo = float4(1e9f), hi = float4(-1e9f); \
    for (int i = a - first; i <= b - first; i++, x += step) { float4 v = cache[line][i]; taps_add(sum, v, rs_weight(table, float(u.info.z), x)); if (abs(x) < 1) { lo = min(lo, v); hi = max(hi, v); } } \
    float4 c = sum.sum / sum.weight; \
    if (lo.a >= 0.9999f) c = float4(taps_bound(c.rgb / c.a, lo.rgb, hi.rgb, true), 1); \
    else { \
        float3 l = float3(1e9f), h = float3(-1e9f); x = (float(a) + 0.5f - s) * step; \
        for (int i = a - first; i <= b - first; i++, x += step) { float4 v = cache[line][i]; if (abs(x) < 1 && v.a > 1e-4f) { float3 q = v.rgb / v.a; l = min(l, q); h = max(h, q); } } \
        float al = saturate(clamp(c.a, lo.a, hi.a)); c = al <= 1e-4f ? float4(0) : float4(taps_bound(c.rgb / max(c.a, 1e-3f), l, h, true) * al, al); \
    } \
    out.write(c, AT);
kernel void rs_x(texture2d<float, access::write> out [[texture(0)]], texture2d<float> t0 [[texture(4)]], texture2d<float> t1 [[texture(5)]], texture2d<float> t2 [[texture(6)]], constant ResU& u [[buffer(0)]], constant float* table [[buffer(2)]],
                 uint2 g [[threadgroup_position_in_grid]], uint index [[thread_index_in_threadgroup]], uint2 sizes [[threads_per_threadgroup]]) {
    uint size = sizes.x;
    RS_RUN(g.x, g.y, 0, out.get_width(), rs_texel(int2(i, int(across) + u.info.x), u, t0, t1, t2), uint2(o, across))
}
kernel void rs_y(texture2d<float, access::write> out [[texture(0)]], texture2d<float> src [[texture(4)]], constant ResU& u [[buffer(0)]], constant float* table [[buffer(2)]],
                 uint2 g [[threadgroup_position_in_grid]], uint index [[thread_index_in_threadgroup]], uint2 sizes [[threads_per_threadgroup]]) {
    uint size = sizes.x; int m = int(src.get_height()) - 1;
    RS_RUN(g.y, g.x, u.info.x, out.get_height(), src.read(uint2(across, uint(clamp(i, 0, m)))), uint2(across, o))
}
// the source as it is
kernel void rs_copy(texture2d<float, access::write> out [[texture(0)]], texture2d<float> t0 [[texture(4)]], texture2d<float> t1 [[texture(5)]], texture2d<float> t2 [[texture(6)]], constant ResU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { out.write(rs_texel(int2(g), u, t0, t1, t2), g); }
