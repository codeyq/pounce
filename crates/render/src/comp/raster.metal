// ======================================================================= coverage of outlines (raster.rs)
struct RasterU { uint cols; uint tile; uint flags; /* 1 even-odd, 2 soft edges, 4 inverted, 8 strokes */ float expand; };
// area of the pixel with corner (0, 0) that lies right of the line a -> b, with the sign of its direction
inline float area_right(float2 a, float2 b) {
    float y0 = clamp(a.y, 0.0f, 1.0f), y1 = clamp(b.y, 0.0f, 1.0f), dy = y1 - y0; if (dy == 0) return 0;
    float k = (b.x - a.x) / (b.y - a.y), xa = a.x + (y0 - a.y) * k, xb = a.x + (y1 - a.y) * k, lo = min(xa, xb), hi = max(xa, xb);
    if (hi <= 0) return dy; if (lo >= 1) return 0;
    // mean over the piece of how much of the pixel is right of it
    float l = max(lo, 0.0f), h = min(hi, 1.0f), w = hi - lo; float m;
    if (w < 1e-5f) m = 1 - 0.5f * (l + h);
    else m = ((l - lo) + (h - l) * (1 - 0.5f * (l + h))) / w; // left of the pixel: all of it, inside: what is right, right of it: nothing
    return dy * m;
}
inline float seg_band(float2 p, constant float4* s, bool in, float expand) { // where between the inner and the outer limit of the soft band
    float2 a = s[0].xy, e = s[0].zw - a, v = p - a; float k = saturate(dot(v, e) / max(dot(e, e), 1e-12f)); float d = length(v - e * k) * (in ? -1.0f : 1.0f) - expand; float2 f = mix(s[1].xy, s[1].zw, k);
    float w = f.x + f.y; if (w <= 1) return saturate(0.5f - d); float x = saturate((f.y - d) / w); return x * x * (3 - 2 * x);
}
inline float brush(float2 p, constant float4* s) { // a round brush along a piece of line: radius and softness at both ends
    float2 a = s[0].xy, e = s[0].zw - a, v = p - a; float k = saturate(dot(v, e) / max(dot(e, e), 1e-12f)); float2 f = mix(s[1].xy, s[1].zw, k); float d = f.x - length(v - e * k);
    if (f.y <= 1) return saturate(d + 0.5f) - saturate(d + 0.5f - 2 * f.x); /* (thinner than a pixel: as much of it as it is) */ float x = saturate(d / f.y); return x * x * (3 - 2 * x);
}
kernel void cv_raster(texture2d<float, access::write> o [[texture(0)]], constant RasterU& u [[buffer(0)]], constant uint4* tiles [[buffer(3)]], constant uint4* parts [[buffer(4)]], constant float4* lines [[buffer(5)]], constant float4* near [[buffer(6)]], uint2 g [[thread_position_in_grid]]) {
    uint4 t = tiles[(g.y / u.tile) * u.cols + g.x / u.tile]; bool soft = u.flags & 2; float cover = 0; float2 p = float2(g);
    for (uint i = t.x; i < t.x + t.y; i += soft ? 2 : 1) {
        uint4 q = parts[i]; uint n = q.y & 0xffff, m = q.y >> 16; float sum = float(int(q.z));
        for (uint k = 0; k < n; k++) { float4 l = lines[q.x + k]; sum += area_right(l.xy - p, l.zw - p); }
        float c = u.flags & 1 ? abs(sum - 2 * round(sum * 0.5f)) : min(abs(sum), 1.0f);
        if (u.flags & 8) {
            constant float4* s = near + 2 * parts[i + 1].x; c = 0; for (uint k = 0; k < m; k++) c = max(c, brush(p + 0.5f, s + 2 * k));
        } else if (soft) {
            // the winding at the middle of the pixel says which side it is on
            bool in = c >= 0.5f; float x = in ? 1.0f : 0.0f; constant float4* s = near + 2 * parts[i + 1].x;
            for (uint k = 0; k < m; k++) { float b = seg_band(p + 0.5f, s + 2 * k, in, u.expand); x = in ? min(x, b) : max(x, b); }
            c = m > 0 ? x : c;
        }
        cover = cover + c * as_type<float>(q.w) * (1 - cover);
    }
    if (u.flags & 4) cover = 1 - cover; o.write(float4(cover), g);
}
