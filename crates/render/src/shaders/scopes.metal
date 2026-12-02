// ======================================================================= scopes: accumulation → reduction → trace images (appended to color.metal)
// One bin per 10-bit code, 128 codes of foot- and headroom. Two 16-bit counters per cell: Y|R, G|B, Cb|Cr.
constant uint SC_COLS = 1024, SC_ROWS = 1280, SC_PLANE = SC_COLS * SC_ROWS, SC_N = 1024;
constant float SC_CODE = 1023.0f, SC_FOOT = 128.0f;

struct ScU {
    uint4 roi;        // x, y, w, h in texels
    uint4 grid;       // samples x, samples y, step x | step y << 16, sample columns per bin
    float4 luma;      // kr, kg, kb
    float4 chroma;    // Cb scale, Cr scale, darkest luma on the vectorscope, direction of skin in degrees
    float4 lumaLin;   // luminance weights on linear light
    float4 cie;       // bins per unit x, y ; 1 = CIE 1976 ; luminance floor
    float3x3 toXyz, to709, toP3;
    TF tf;
    float4 hdr;       // HLG peak, HLG gamma - 1, nits of SDR white, distance of the places that a low-pass averages
    float4 limits;    // codes up to which a pixel is crushed, from which on it is clipped ; -
};
constant bool SC_WAVE [[function_constant(0)]];
constant bool SC_CHROMA [[function_constant(1)]];
constant bool SC_VEC [[function_constant(2)]];
constant bool SC_CIE [[function_constant(3)]];
constant bool SC_HDR [[function_constant(4)]];
constant bool SC_TINT [[function_constant(5)]];
constant bool SC_HLS [[function_constant(6)]];
constant bool SC_COLOR [[function_constant(7)]];
constant bool SC_LOW [[function_constant(8)]];
constant uint SC_LIGHT = 1024;
constant float SC_RED = 1.7977f; // direction of red on the vectorscopes, 103°

kernel void sc_clear(device uint4* b [[buffer(0)]], constant uint& n [[buffer(1)]], uint2 p [[thread_position_in_grid]]) { uint i = p.y * 4096 + p.x; if (i < n) b[i] = uint4(0); }

// flat areas put a whole SIMD group into one bin: one atomic instead of 32
inline void sc_add(device atomic_uint* b, uint i) {
    uint f = simd_broadcast_first(i);
    if (simd_all(i == f)) { uint n = simd_sum(1u); if (simd_is_first()) atomic_fetch_add_explicit(&b[f], n, memory_order_relaxed); }
    else atomic_fetch_add_explicit(&b[i], 1u, memory_order_relaxed);
}
// hue as direction (red where Y'CbCr has it, yellow next), HLS saturation as radius 0..0.5
inline float2 sc_hls(float3 c) {
    float mx = max3(c.r, c.g, c.b), mn = min3(c.r, c.g, c.b), d = mx - mn; if (d < 1e-5f) return float2(0);
    float h = mx == c.r ? (c.g - c.b) / d : mx == c.g ? (c.b - c.r) / d + 2.0f : (c.r - c.g) / d + 4.0f, a = h * (M_PI_F / 3.0f) + SC_RED;
    return 0.5f * saturate(d / max(1.0f - abs(mx + mn - 1.0f), 1e-4f)) * float2(cos(a), sin(a));
}
inline uint sc_row(float v) { return uint(clamp(v * SC_CODE + SC_FOOT + 0.5f, 0.0f, float(SC_ROWS) - 1.0f)); }

// stats: 0..3 min Y R G B, 4..7 max, 8 samples, 9 below 0, 10 above 1, 11 outside 709, 12 outside P3, 13 skin-like, 14 and 15 their deviation from the skin line
// in 1/16 degrees (256s, rest), 16 crushed, 17 clipped; `light`: 1024 light levels (PQ codes), 256 saturations
kernel void sc_accumulate(texture2d<float, access::read> src [[texture(0)]], constant ScU& u [[buffer(0)]], device atomic_uint* wave [[buffer(1)]], device atomic_uint* vec [[buffer(2)]],
                          device atomic_uint* cie [[buffer(3)]], device atomic_int* st [[buffer(4)]], device atomic_uint* light [[buffer(5)]], device atomic_uint* tint [[buffer(6)]], uint2 p [[thread_position_in_grid]]) {
    uint2 s = uint2(u.grid.z & 0xffffu, u.grid.z >> 16), jit = (p.yx * (s / 2 + 1)) % s;   // rotate through the cell so that regular patterns do not alias
    int2 at = int2(u.roi.xy + min(p * s + jit, u.roi.zw - 1));
    float3 c = src.read(uint2(at)).rgb;
    if (SC_LOW) {
        int2 lo = int2(u.roi.xy), hi = int2(u.roi.xy + u.roi.zw) - 1; int d = int(u.hdr.w); c = float3(0);
        for (int j = -2; j <= 2; j++) for (int i = -2; i <= 2; i++) c += src.read(uint2(clamp(at + int2(i, j) * d, lo, hi))).rgb;
        c *= 0.04f;
    }
    float y = dot(c, u.luma.xyz);
    if (SC_WAVE) {
        uint col = min(p.x / u.grid.w, SC_COLS - 1);
        atomic_fetch_add_explicit(&wave[sc_row(y) * SC_COLS + col], 1u, memory_order_relaxed);
        atomic_fetch_add_explicit(&wave[sc_row(c.r) * SC_COLS + col], 0x10000u, memory_order_relaxed);
        atomic_fetch_add_explicit(&wave[SC_PLANE + sc_row(c.g) * SC_COLS + col], 1u, memory_order_relaxed);
        atomic_fetch_add_explicit(&wave[SC_PLANE + sc_row(c.b) * SC_COLS + col], 0x10000u, memory_order_relaxed);
    }
    float2 cc = float2(c.b - y, c.r - y) * u.chroma.xy;
    if (SC_WAVE && SC_CHROMA) {
        uint col = min(p.x / u.grid.w, SC_COLS - 1);
        atomic_fetch_add_explicit(&wave[2 * SC_PLANE + sc_row(cc.x + 0.5f) * SC_COLS + col], 1u, memory_order_relaxed);
        atomic_fetch_add_explicit(&wave[2 * SC_PLANE + sc_row(cc.y + 0.5f) * SC_COLS + col], 0x10000u, memory_order_relaxed);
    }
    if (SC_TINT) { // chroma sums of the luma waveform cells
        uint i = sc_row(y) * SC_COLS + min(p.x / u.grid.w, SC_COLS - 1); uint2 t = uint2(clamp(cc + 0.5f, 0.0f, 1.0f) * 255.0f + 0.5f);
        atomic_fetch_add_explicit(&tint[i], t.x, memory_order_relaxed); atomic_fetch_add_explicit(&tint[SC_PLANE + i], t.y, memory_order_relaxed);
    }
    if (SC_VEC && y >= u.chroma.z) { uint2 q = uint2(clamp((SC_HLS ? sc_hls(c) : cc) * SC_CODE + 512.5f, 0.0f, float(SC_N) - 1.0f)); sc_add(vec, q.y * SC_N + q.x); }
    float3 lin = tf_decode(u.tf.kind, u.tf.k, c);
    if (u.tf.kind == TF_HLG) { lin = hlg_inv(c); lin *= pow(max(dot(lin, u.lumaLin.xyz), 1e-9f), u.hdr.y); }   // display light, 1 = peak
    if (SC_CIE) {
        float3 x = u.toXyz * lin; float sum = x.x + x.y + x.z;
        if (x.y > u.cie.w && sum > 1e-6f) {
            float2 xy = u.cie.z > 0 ? float2(4.0f * x.x, 9.0f * x.y) / max(x.x + 15.0f * x.y + 3.0f * x.z, 1e-6f) : x.xy / sum;
            uint2 q = uint2(clamp(xy * u.cie.xy + 0.5f, 0.0f, float(SC_N) - 1.0f)); sc_add(cie, q.y * SC_N + q.x);
        }
    }
    if (SC_HDR) { float n = u.tf.kind == TF_HLG ? max3(lin.r, lin.g, lin.b) * u.hdr.x : max3(lin.r, lin.g, lin.b) * u.hdr.z; sc_add(light, uint(clamp(nits_to_pq(float3(n)).x * SC_CODE + 0.5f, 0.0f, SC_CODE))); }
    if (SC_COLOR) {
        float mx = max3(c.r, c.g, c.b), mn = min3(c.r, c.g, c.b), dev = atan2(cc.y, cc.x) * (180.0f / M_PI_F) - u.chroma.w;
        sc_add(light, SC_LIGHT + uint(saturate(mx > 1e-4f ? (mx - mn) / mx : 0.0f) * 255.0f + 0.5f));
        bool skin = dot(cc, cc) > 0.03f * 0.03f && y > 0.15f && y < 0.9f && abs(dev) < 25.0f;
        int2 k = simd_sum(int2(skin, skin ? int(rint(dev * 16.0f)) : 0));
        if (simd_is_first() && k.x > 0) { atomic_fetch_add_explicit(&st[13], k.x, memory_order_relaxed); atomic_fetch_add_explicit(&st[14], k.y >> 8, memory_order_relaxed); atomic_fetch_add_explicit(&st[15], k.y & 255, memory_order_relaxed); }
    }
    int4 v = int4(clamp(float4(y, c) * 65536.0f, -1e9f, 1e9f)), mn = simd_min(v), mx = simd_max(v);
    const float eps = 0.5f / SC_CODE;
    float3 a = u.to709 * lin, b = u.toP3 * lin; float lim = 1e-3f * max(1.0f, max3(abs(lin.r), abs(lin.g), abs(lin.b)));
    uint4 n = simd_sum(uint4(any(c < -eps), any(c > 1.0f + eps), any(a < -lim), any(b < -lim))); uint tot = simd_sum(1u);
    if (simd_is_first()) {
        for (int i = 0; i < 4; i++) { atomic_fetch_min_explicit(&st[i], mn[i], memory_order_relaxed); atomic_fetch_max_explicit(&st[4 + i], mx[i], memory_order_relaxed); if (n[i]) atomic_fetch_add_explicit(&st[9 + i], int(n[i]), memory_order_relaxed); }
        atomic_fetch_add_explicit(&st[8], int(tot), memory_order_relaxed);
    }
    float most = max3(c.r, c.g, c.b); uint2 k = simd_sum(uint2(most <= u.limits.x, most >= u.limits.y));
    if (simd_is_first() && any(k > 0)) { atomic_fetch_add_explicit(&st[16], int(k.x), memory_order_relaxed); atomic_fetch_add_explicit(&st[17], int(k.y), memory_order_relaxed); }
}
// histograms are the row sums of the waveform planes; 8 counters per row: Y R G B Cb Cr - -
kernel void sc_reduce(device const uint* wave [[buffer(0)]], device uint* hist [[buffer(1)]], constant uint4& u [[buffer(3)]], uint row [[thread_position_in_grid]]) {
    for (uint pl = 0; pl < u.y; pl++) {
        uint lo = 0, hi = 0; device const uint* r = wave + pl * SC_PLANE + row * SC_COLS;
        for (uint i = 0; i < u.x; i++) { uint v = r[i]; lo += v & 0xffffu; hi += v >> 16; }
        hist[row * 8 + pl * 2] = lo; hist[row * 8 + pl * 2 + 1] = hi;
    }
}

// histogram bins (4 codes wide, foot- and headroom included): Y R G B each, behind the 99th percentile of the R, G, B bins over 0..1023, which is what
// heights are normalized to
constant uint SC_BINS = SC_ROWS / 4, SC_HEAD = 4;
kernel void sc_norm(device const uint* hist [[buffer(0)]], device uint* top [[buffer(1)]], uint i [[thread_position_in_grid]]) {
    if (i > 0) return; uint best[8] = {0, 0, 0, 0, 0, 0, 0, 0}, foot = uint(SC_FOOT) / 4;
    for (uint bin = 0; bin < SC_BINS; bin++) for (uint ch = 0; ch < 4; ch++) {
        uint v = 0; for (uint k = 0; k < 4; k++) v += hist[(bin * 4 + k) * 8 + ch];
        top[SC_HEAD + bin * 4 + ch] = v; if (ch == 0 || bin < foot || bin >= foot + 256) continue;
        for (uint k = 0; k < 8; k++) if (v > best[k]) { uint t = best[k]; best[k] = v; v = t; }
    }
    top[0] = best[7];
}

// ----------------------------------------------------------------------- drawing
struct ScD {
    float4 target;     // 1/w, 1/h of the render target ; trace width, gap between panes in pixels
    float4 rect;       // x, y, w, h in target pixels
    float4 range;      // value at the bottom and top ; intensity ; -
    float4 norm;       // samples in a column, in the last column, all samples, CIE bins per unit
    uint4 dims;        // columns, panes, channels, flags (1 colorize, 2 square root histogram, 4 fill, 8 HLS)
    float4 view;       // vectorscope: half range, Cb and Cr scale ; CIE: x0, y0, units per pixel, 1 = CIE 1976
    float4 luma;       // weights of the Y'CbCr matrix
    float4 col[6];     // linear trace colors: Y R G B Cb Cr ; CIE: 3 and 4 the corners of the gamut beyond which the trace is red, 4.z 1 = there is one
};
struct ScV { float4 pos [[position]]; float2 p; };
vertex ScV sc_vs(uint i [[vertex_id]], constant ScD& u [[buffer(0)]]) {
    float2 c = float2(i & 1, i >> 1), p = c * u.rect.zw;
    return ScV{float4((u.rect.xy + p) * u.target.xy * float2(2, -2) + float2(-1, 1), 0, 1), p};
}
// density -> light of the phosphor
inline float sc_light(float d, constant ScD& u) { return 1.0f - exp(-d * u.range.z); }
// linear light -> premultiplied display color
inline float4 sc_out(float3 l) { l = saturate(l); float3 c = select(1.055f * pow(l, 1.0f / 2.4f) - 0.055f, l * 12.92f, l <= 0.0031308f); return float4(c, max3(c.r, c.g, c.b)); }
// linear color of a hue at fixed luma and chroma (code values)
inline float3 sc_hue(float2 cc, float y, float mag, constant ScD& u) {
    float r = length(cc); float2 n = r > 1e-5f ? cc / r * mag : float2(0);
    float3 c = float3(y + n.y / u.view.z, 0, y + n.x / u.view.y); c.g = (y - u.luma.x * c.r - u.luma.z * c.b) / u.luma.y;
    return pow(saturate(c), 2.2f);
}

// share of a column's samples inside this pixel, per 1/512 of full scale, for channel pair `pl`
inline float2 sc_density(device const uint* wave, uint pl, float2 x, float2 y, constant ScD& u) {
    float cols = float(u.dims.x);
    if (x.y - x.x < 1.0f) { float m = 0.5f * (x.x + x.y); x = float2(m - 0.5f, m + 0.5f); }     // never narrower than a bin: linear interpolation
    float dy = y.y - y.x;
    if (dy < 1.0f) { float m = 0.5f * (y.x + y.y); y = float2(m - 0.5f, m + 0.5f); }
    x = float2(max(x.x, 0.0f), min(x.y, cols)); if (x.y <= x.x) return float2(0);
    int c0 = int(x.x), c1 = min(int(ceil(x.y)), int(u.dims.x)) - 1, r0 = max(int(floor(y.x)), 0), r1 = min(int(ceil(y.y)), int(SC_ROWS)) - 1;
    float2 s = float2(0); float ws = 0;
    for (int c = c0; c <= c1; c++) {
        float wx = min(x.y, float(c) + 1.0f) - max(x.x, float(c)); ws += wx;
        wx /= c == int(u.dims.x) - 1 ? u.norm.y : u.norm.x; float2 col = float2(0);
        for (int r = r0; r <= r1; r++) { float wy = min(y.y, float(r) + 1.0f) - max(y.x, float(r)); uint v = wave[pl * SC_PLANE + uint(r) * SC_COLS + uint(c)]; if (v) col += wy * float2(v & 0xffffu, v >> 16); }
        s += col * wx;
    }
    return s / max(ws, 1e-6f) / (y.y - y.x) * (SC_CODE / 512.0f);
}
fragment float4 sc_wave_fs(ScV in [[stage_in]], constant ScD& u [[buffer(0)]], device const uint* wave [[buffer(1)]], device const uint* tint [[buffer(2)]]) {
    float panes = float(u.dims.y), gap = panes > 1 ? u.target.w : 0.0f, pw = (u.rect.z - gap * (panes - 1)) / panes;
    float pane = floor(in.p.x / (pw + gap)), px = floor(in.p.x - pane * (pw + gap)); if (px >= pw) return float4(0);
    float k = float(u.dims.x) / pw, g = 0.5f * (u.target.z - 1.0f); float2 x = float2(px - g, px + 1 + g) * k;
    float span = (u.range.y - u.range.x) * SC_CODE / u.rect.w, top = u.range.y * SC_CODE + SC_FOOT + 0.5f, py = floor(in.p.y); float2 y = float2(top - (py + 1 + g) * span, top - (py - g) * span);
    float3 o = float3(0); bool colored = (u.dims.w & 1) != 0;
    if (panes > 1) {
        uint ch = u.dims.z == 6 ? (pane == 0 ? 0u : uint(pane) + 3u) : u.dims.z == 4 ? uint(pane) : uint(pane) + 1u;   // YCbCr, YRGB, RGB
        float2 d = sc_density(wave, ch >> 1, x, y, u); o = u.col[colored ? ch : 0].rgb * sc_light(ch & 1 ? d.y : d.x, u);
    } else if (u.dims.z == 1) {
        o = u.col[0].rgb * sc_light(sc_density(wave, 0, x, y, u).x, u);
    } else if (u.dims.z == 2) { // luma tinted with the mean chroma of its pixels, limited so that no hue loses its light
        o = u.col[0].rgb * sc_light(sc_density(wave, 0, x, y, u).x, u);
        int c0 = max(int(x.x), 0), c1 = min(int(ceil(x.y)), int(u.dims.x)) - 1, r0 = max(int(floor(y.x)), 0), r1 = min(int(ceil(y.y)), int(SC_ROWS)) - 1; float2 t = float2(0); float n = 0;
        for (int c = c0; c <= c1; c++) for (int r = r0; r <= r1; r++) { uint i = uint(r) * SC_COLS + uint(c), w = wave[i] & 0xffffu; if (w) { n += float(w); t += float2(tint[i], tint[SC_PLANE + i]); } }
        if (n > 0) { float2 cc = t / n / 255.0f - 0.5f; float3 h = sc_hue(cc, 0.75f, min(length(cc) * 1.6f, 0.24f), u); o *= h / max(dot(h, u.luma.xyz), 1e-3f); }
    } else {
        float2 a = sc_density(wave, 0, x, y, u), b = sc_density(wave, 1, x, y, u); float3 i = float3(sc_light(a.y, u), sc_light(b.x, u), sc_light(b.y, u));
        o = colored ? u.col[1].rgb * i.r + u.col[2].rgb * i.g + u.col[3].rgb * i.b : u.col[0].rgb * max3(i.r, i.g, i.b);
    }
    return sc_out(o);
}
inline float sc_cloud(device const uint* b, float2 c, float2 half_, float total, float unit_) {
    float2 h = max(half_, 0.5f), lo = c - h, hi = c + h;
    int2 a = max(int2(floor(lo)), 0), e = min(int2(ceil(hi)), int(SC_N)) - 1; float s = 0;
    for (int y = a.y; y <= e.y; y++) { float wy = min(hi.y, float(y) + 1.0f) - max(lo.y, float(y)); for (int x = a.x; x <= e.x; x++) { uint v = b[uint(y) * SC_N + uint(x)]; if (v) s += float(v) * wy * (min(hi.x, float(x) + 1.0f) - max(lo.x, float(x))); } }
    return s / (4.0f * h.x * h.y) / total * unit_;
}
constant float SC_SPOT = 2000.0f; // share of all samples per bin -> density
// sharp core with a faint halo, so that single spots stay visible
inline float sc_spot(device const uint* b, float2 c, float bins, constant ScD& u) {
    float core = sc_cloud(b, c, float2(0.5f * max(bins * u.target.z, 1.2f)), u.norm.z, SC_SPOT), halo = sc_cloud(b, c, float2(max(bins * u.target.z * 1.4f, 2.0f)), u.norm.z, SC_SPOT);
    return max(sc_light(core, u), 0.14f * sc_light(halo, u));
}
fragment float4 sc_vector_fs(ScV in [[stage_in]], constant ScD& u [[buffer(0)]], device const uint* vec [[buffer(1)]]) {
    float size = min(u.rect.z, u.rect.w); float2 q = (floor(in.p) + 0.5f - 0.5f * u.rect.zw) / size * 2.0f * u.view.x * float2(1, -1);   // Cb right, Cr up
    float i = sc_spot(vec, q * SC_CODE + 512.5f, 2.0f * u.view.x * SC_CODE / size, u);
    float2 hue = q;
    if (u.dims.w & 8) { float h = (atan2(q.y, q.x) - SC_RED) * (3.0f / M_PI_F); float3 c = saturate(abs(fmod(h + float3(0, 4, 2) + 12.0f, 6.0f) - 3.0f) - 1.0f); hue = float2(c.b, c.r) - dot(c, u.luma.xyz); hue *= u.view.yz * length(q) / max(length(hue * u.view.yz), 1e-4f); }
    return sc_out((u.dims.w & 1 ? sc_hue(hue, 0.75f, min(0.14f, length(q) * 4.0f), u) : u.col[0].rgb) * i);
}
fragment float4 sc_hist_fs(ScV in [[stage_in]], constant ScD& u [[buffer(0)]], device const uint* top [[buffer(1)]]) {
    float h = u.rect.w, yv = 1.0f - (floor(in.p.y) + 0.5f) / h, per = (u.range.y - u.range.x) * SC_CODE / u.rect.z, x0 = u.range.x * SC_CODE + SC_FOOT;
    float px = floor(in.p.x) + 0.5f, full = max(float(top[0]), u.norm.z / 2000.0f);
    float3 fill = float3(0), edge = float3(0); float outline = 0;
    for (uint ch = 0; ch < 4; ch++) {
        float v[3];
        for (int k = 0; k < 3; k++) { // 256 bins of 4 codes, joined by straight lines
            float b = ((px + float(k - 1)) * per + x0) * 0.25f - 0.5f, f = fract(b); int i = int(floor(b)); float s[2];
            for (int j = 0; j < 2; j++) s[j] = i + j >= 0 && i + j < int(SC_BINS) ? float(top[SC_HEAD + uint(i + j) * 4 + ch]) : 0.0f;
            float q = mix(s[0], s[1], f) / full; v[k] = min(u.dims.w & 2 ? sqrt(q) : q, 1.15f) * 0.86f;
        }
        float slope = (v[2] - v[0]) * 0.5f * h, d = (yv - v[1]) * h;
        float line = saturate(0.5f * u.target.z + 0.5f - abs(d) / sqrt(1.0f + slope * slope)) * step(1e-4f, max3(v[0], v[1], v[2]));
        if (ch == 0) outline = line;
        else { fill += u.col[ch].rgb * 0.16f * saturate(0.5f - d); edge = max(edge, u.col[ch].rgb * 0.75f * line); }
    }
    return sc_out(mix(max(fill, edge), u.col[0].rgb, outline));
}
fragment float4 sc_cie_fs(ScV in [[stage_in]], constant ScD& u [[buffer(0)]], device const uint* cie [[buffer(1)]], constant float2* locus [[buffer(2)]]) {
    // view: x0, y0 (bottom left), units per pixel, 1 = 1976
    float2 p = floor(in.p) + 0.5f; float2 q = u.view.xy + float2(p.x, u.rect.w - p.y) * u.view.z; uint n = u.dims.z;
    float d = 1e9f; bool inside = false;
    for (uint i = 0, j = n - 1; i < n; j = i++) {
        float2 a = locus[i], b = locus[j], e = b - a, v = q - a, t = v - e * saturate(dot(v, e) / max(dot(e, e), 1e-12f)); d = min(d, dot(t, t));
        if ((a.y > q.y) != (b.y > q.y) && q.x < (b.x - a.x) * (q.y - a.y) / (b.y - a.y) + a.x) inside = !inside;
    }
    float cov = saturate((inside ? 1.0f : -1.0f) * sqrt(d) / u.view.z + 0.5f);
    float2 xy = u.view.w > 0 ? float2(9.0f * q.x, 4.0f * q.y) / max(6.0f * q.x - 16.0f * q.y + 12.0f, 1e-4f) : q;
    float3 X = float3(xy.x, xy.y, 1.0f - xy.x - xy.y) / max(xy.y, 1e-3f);
    float3 rgb = float3(dot(X, float3(3.2404542f, -1.5371385f, -0.4985314f)), dot(X, float3(-0.9692660f, 1.8760108f, 0.0415560f)), dot(X, float3(0.0556434f, -0.2040259f, 1.0572252f)));
    rgb = max(rgb, 0.0f); rgb /= max(max3(rgb.r, rgb.g, rgb.b), 1e-4f); rgb = pow(rgb, 1.0f / 2.2f);
    float i = sc_spot(cie, q * float2(u.norm.w) + 0.5f, u.norm.w * u.view.z, u); rgb = pow(rgb, 2.2f);
    float3 trace = u.dims.w & 1 ? mix(rgb, float3(0.8f), 0.35f) : u.col[0].rgb;
    if (u.col[4].z > 0) { // how far outside of the gamut, with a bin or two of room at its edge
        float2 a[3] = {u.col[3].xy, u.col[3].zw, u.col[4].xy}; float far = -1e9f;
        float turn = sign((a[1].x - a[0].x) * (a[2].y - a[0].y) - (a[1].y - a[0].y) * (a[2].x - a[0].x));
        for (uint k = 0; k < 3; k++) { float2 e = a[(k + 1) % 3] - a[k], v = q - a[k]; far = max(far, -turn * (e.x * v.y - e.y * v.x) / length(e)); }
        if (far > 0.003f) trace = float3(1.0f, 0.06f, 0.04f);
    }
    return sc_out((u.dims.w & 4 ? rgb * cov * 0.035f : float3(0)) + trace * i);
}
