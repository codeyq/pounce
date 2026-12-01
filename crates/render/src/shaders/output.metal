// ---- output: composite (display encoded RGBA) -> Y'CbCr planes for the encoder. Values are codes; a code is rounded here, with noise of ±½ code
// (pn_color::dither), because encoders cut off what lies below the codes of their container.
struct YuvU { float4 m[3]; float4 off; /* code of zero (Y, Cb, Cr), w: first usable code or 0 = nothing beyond black and white */ float4 scale; /* codes per unit (Y, C), code -> texel, largest code */ uint4 a; /* chroma w, h subsample, siting, dither */ uint4 noise; /* x, y of the noise tile: luma; chroma */ };
inline float3 encodable(float3 c, constant YuvU& u) { return u.off.w > 0 ? clamp(c, -0.0685f, 1.0902f) : saturate(c); }
inline float texel(float code, uint2 p, constant YuvU& u, uint2 at) {
    float n = u.a.w ? ((float(BLUE[((p.y + at.y) & 63) * 64 + ((p.x + at.x) & 63)]) + 0.5f) / 4096.0f - 0.5f) * 0.998f : 0.0f;
    return clamp(floor(code + n + 0.5f), u.off.w, u.scale.w - u.off.w) * u.scale.z;
}
kernel void rgb_to_yuv(texture2d<float, access::read> src [[texture(0)]], texture2d<float, access::write> yp [[texture(1)]], texture2d<float, access::write> cp [[texture(2)]], constant YuvU& u [[buffer(0)]], uint2 p [[thread_position_in_grid]]) {
    // one thread per chroma sample
    uint cw = u.a.x, ch = u.a.y; uint W = src.get_width(), H = src.get_height(); uint2 base = p * uint2(cw, ch);
    float3 acc = float3(0); float wsum = 0;
    // every pixel is read once, and the one on the left of them where the chroma lies there
    for (uint j = 0; j < ch; j++) {
        const uint yq = min(base.y + j, H - 1); float3 v[2];
        for (uint i = 0; i < cw; i++) {
            const uint2 q = base + uint2(i, j); v[i] = encodable(src.read(uint2(min(q.x, W - 1), yq)).rgb, u);
            yp.write(float4(texel(dot(u.m[0].rgb, v[i]) * u.scale.x + u.off.x, q, u, u.noise.xy)), q);
        }
        if (cw == 1) { acc = v[0]; wsum = 1; }
        // left-sited: 1-2-1 horizontally around the even column; centre-sited: box
        else if (u.a.z == 0) { const float3 l = encodable(src.read(uint2(base.x > 0 ? base.x - 1 : 0, yq)).rgb, u); acc += l + 2 * v[0] + v[1]; wsum += 4; }
        else { acc += v[0] + v[1]; wsum += 2; }
    }
    float3 c = acc / wsum; float2 uv = float2(dot(u.m[1].rgb, c), dot(u.m[2].rgb, c)) * u.scale.y + u.off.yz;
    cp.write(float4(texel(uv.x, p, u, u.noise.zw), texel(uv.y, p, u, u.noise.zw + uint2(23, 41)), 0, 0), p);
}
