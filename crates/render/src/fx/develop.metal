// The mosaic of a sensor (ProRes RAW) becomes a picture. Every sensel has one colour; the other two come from around it: from the next ones alone, or with what
// the sensel's own colour says of the detail there (Malvar, He and Cutler 2004). Then white balance, the matrix of the camera and the encoding that the pipeline
// reads the recording in.
constant int FC_PATTERN [[function_constant(0)]]; // 0 RGGB, 1 GRBG, 2 GBRG, 3 BGGR
constant int FC_FINE [[function_constant(1)]];
constant int FC_BIN [[function_constant(3)]]; // a picture of half the size: one colour of each two by two sensels (playback that may give up detail)
constant int FC_REBUILD [[function_constant(2)]]; // of highlights: what is missing comes from the channels that are not full
struct DevelopU { float4 lev; /* black, 1 / (white - black), -, - */ float4 wb; float4 m0, m1, m2; /* rows: linear light of the encoding's gamut */ };
// 0 red, 1 green, 2 blue
inline uint colour(int2 p) {
    uint k = (uint(p.y) & 1) * 2 + (uint(p.x) & 1);
    switch (FC_PATTERN) { case 0: return k == 0 ? 0 : k == 3 ? 2 : 1; case 1: return k == 1 ? 0 : k == 2 ? 2 : 1; case 2: return k == 2 ? 0 : k == 1 ? 2 : 1; default: return k == 3 ? 0 : k == 0 ? 2 : 1; }
}
// the sensor, balanced; beyond its edge the sensels of the same colour repeat
inline float sensel(texture2d<float> t, constant DevelopU& u, int2 p) {
    int2 m = int2(t.get_width(), t.get_height()) - 1, q = abs(p); q = select(q, 2 * m - q, q > m);
    return (t.read(uint2(clamp(q, int2(0), m))).r - u.lev.x) * u.lev.y * u.wb[colour(q)];
}
#define AT(X, Y) sensel(t, u, p + int2(X, Y))
kernel void dv_mosaic(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant DevelopU& u [[buffer(0)]], constant EncU& e [[buffer(1)]],
                      uint2 g [[thread_position_in_grid]]) {
    int2 p = int2(g);
    float3 v;
    if (FC_BIN) {
        p *= 2; v = float3(0);
        for (int i = 0; i < 4; i++) { int2 d = int2(i & 1, i >> 1); uint c = colour(d); v[c] += AT(d.x, d.y) * (c == 1 ? 0.5f : 1.0f); }
    } else {
    uint k = colour(p);
    float c = AT(0, 0), w = AT(-1, 0), r = AT(1, 0), n = AT(0, -1), d = AT(0, 1);
    float nw = AT(-1, -1), ne = AT(1, -1), sw = AT(-1, 1), se = AT(1, 1);
    float side = (w + r) * 0.5f, up = (n + d) * 0.5f, cross4 = (w + r + n + d) * 0.25f, diag = (nw + ne + sw + se) * 0.25f;
    float a1, a2, a3;
    if (k == 1) {
        // green: red and blue lie beside it and above it, or the other way round
        bool redBeside = colour(p + int2(1, 0)) == 0;
        a1 = side; a2 = up;
        if (FC_FINE) {
            float w2 = AT(-2, 0), r2 = AT(2, 0), n2 = AT(0, -2), d2 = AT(0, 2), dg = nw + ne + sw + se;
            a1 = (5 * c + 4 * (w + r) - (w2 + r2) - dg + 0.5f * (n2 + d2)) * 0.125f;
            a2 = (5 * c + 4 * (n + d) - (n2 + d2) - dg + 0.5f * (w2 + r2)) * 0.125f;
        }
        v = redBeside ? float3(a1, c, a2) : float3(a2, c, a1);
    } else {
        a1 = cross4; a3 = diag;
        if (FC_FINE) {
            float far = AT(-2, 0) + AT(2, 0) + AT(0, -2) + AT(0, 2);
            a1 = (4 * c + 2 * (w + r + n + d) - far) * 0.125f; a3 = (6 * c + 2 * (nw + ne + sw + se) - 1.5f * far) * 0.125f;
        }
        v = k == 0 ? float3(c, a1, a3) : float3(a3, a1, c);
    }
    }
    if (FC_REBUILD) {
        // a channel that is full is as bright as the mean of those that are not says, where that is more; where all are full nothing says a colour: as bright as
        // the brightest, and neutral
        float3 full = smoothstep(float3(0.97f), float3(1.0f), v / u.wb.xyz), some = 1.0f - full, q = v * some;
        float3 other = (q.r + q.g + q.b - q) / max(some.r + some.g + some.b - some, float3(1e-3f)), b = max(v, mix(v, other, full));
        v = mix(b, float3(max3(b.r, b.g, b.b)), min3(full.r, full.g, full.b));
    } else v = min(v, min3(u.wb.x, u.wb.y, u.wb.z)); // white is where the first channel is full
    float3 l = float3(dot(u.m0.xyz, v), dot(u.m1.xyz, v), dot(u.m2.xyz, v));
    o.write(float4(enc_encode(e, l), 1), g);
}
#undef AT
