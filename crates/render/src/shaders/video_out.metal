// ---- a video output: pictures (display codes) -> Y'CbCr 4:2:2 of 10 bits, packed as v210 (six pixels in four words), on black.
struct VoU {
    int4 place[2];   // where the picture of the upper and of the lower lines lies: x, y, right, bottom
    uint4 size;      // width, height of the frame; 1: the lines of two moments, each softened a little up and down; what is done (1 LUT, 2 other space, 4 beyond black and white)
    float4 m[3];     // R'G'B' -> Y', Cb, Cr
    float4 codes;    // code of black, codes to white; code without colour, codes of colour
    float4 to[3];    // light of the picture -> light of the output
    TF from, into;
    uint4 noise;     // x, y of the noise: luma; colour
};
inline float3 vo_read(texture2d<float, access::read> t, int4 r, int2 p) {
    return any(p < r.xy) || any(p >= r.zw) ? float3(0) : t.read(uint2(p - r.xy)).rgb;
}
inline float3 vo_pixel(texture2d<float, access::read> upper, texture2d<float, access::read> lower, texture3d<float> lut, constant VoU& u, int2 p) {
    const bool odd = p.y & 1; const int4 r = u.place[odd];
    if (any(p < r.xy) || any(p >= r.zw)) return float3(0);
    float3 c = odd ? vo_read(lower, r, p) : vo_read(upper, r, p);
    // what is thinner than a line of a field would flicker: 1-2-1 over the lines of the whole picture
    if (u.size.z) {
        const int2 a = int2(p.x, max(p.y - 1, r.y)), b = int2(p.x, min(p.y + 1, r.w - 1));
        c = 0.25f * (2.0f * c + (odd ? vo_read(lower, r, a) + vo_read(lower, r, b) : vo_read(upper, r, a) + vo_read(upper, r, b)));
    }
    if (u.size.w & 1) c = lut3(lut, c);
    if (u.size.w & 2) {
        const float3 l = tf_decode(u.from.kind, u.from.k, c);
        c = tf_encode(u.into.kind, u.into.k, max(float3(dot(u.to[0].xyz, l), dot(u.to[1].xyz, l), dot(u.to[2].xyz, l)), 0.0f));
    }
    return u.size.w & 4 ? clamp(c, -0.0685f, 1.0902f) : saturate(c);
}
inline uint vo_code(float v, uint2 p, uint2 at) {
    const float n = ((float(BLUE[((p.y + at.y) & 63) * 64 + ((p.x + at.x) & 63)]) + 0.5f) / 4096.0f - 0.5f) * 0.998f;
    // (codes 0 to 3 and 1020 to 1023 belong to the wire: SMPTE ST 274, ST 292-1)
    return uint(clamp(floor(v + n + 0.5f), 4.0f, 1019.0f));
}
// one thread for six pixels
kernel void v210(texture2d<float, access::read> upper [[texture(0)]], texture2d<float, access::read> lower [[texture(1)]], texture3d<float> lut [[texture(2)]], texture2d<uint, access::write> out [[texture(3)]], constant VoU& u [[buffer(0)]], uint2 p [[thread_position_in_grid]]) {
    uint y[6], cb[3], cr[3];
    const int x0 = int(p.x) * 6;
    // (the pixel on the left as well: colour lies on the even ones, of which it has half, of both neighbours a quarter)
    float3 c[7];
    for (int i = 0; i < 7; i++) c[i] = vo_pixel(upper, lower, lut, u, int2(x0 + i - 1 < 0 ? 0 : x0 + i - 1, int(p.y)));
    for (int i = 0; i < 6; i++) y[i] = vo_code(dot(u.m[0].xyz, c[i + 1]) * u.codes.y + u.codes.x, uint2(uint(x0 + i), p.y), u.noise.xy);
    for (int i = 0; i < 3; i++) {
        const float3 v = 0.25f * (c[2 * i] + 2.0f * c[2 * i + 1] + c[2 * i + 2]); const uint2 q = uint2(uint(x0 / 2 + i), p.y);
        cb[i] = vo_code(dot(u.m[1].xyz, v) * u.codes.w + u.codes.z, q, u.noise.zw);
        cr[i] = vo_code(dot(u.m[2].xyz, v) * u.codes.w + u.codes.z, q, u.noise.zw + uint2(23, 41));
    }
    const uint w[4] = { cb[0] | y[0] << 10 | cr[0] << 20, y[1] | cb[1] << 10 | y[2] << 20, cr[1] | y[3] << 10 | cb[2] << 20, y[4] | cr[2] << 10 | y[5] << 20 };
    for (uint i = 0; i < 4; i++) if (p.x * 4 + i < out.get_width()) out.write(uint4(w[i], 0, 0, 0), uint2(p.x * 4 + i, p.y));
}
