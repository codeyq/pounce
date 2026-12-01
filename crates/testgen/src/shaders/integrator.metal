// ======================================================================= appended after a scene: scene must define RES_ARGS / RES_INIT / struct Res and
// float3 radiance(Ray r, thread Ctx& c, constant FrameU& U, thread const Res& R)
kernel void render(texture2d<float, access::write> out [[texture(0)]], constant FrameU& U [[buffer(0)]], RES_ARGS uint2 gid [[thread_position_in_grid]]) {
    uint2 px = gid + U.tile.xy;
    uint spp = U.tile.z, pseed = hash_u3(uint3(px, U.tile.w));
    Res R = RES_INIT;
    float3 sum = float3(0); float wsum = 0;
    for (uint i = 0; i < spp; i++) {
        Ctx c; c.idx = i; c.seed = pseed; c.dim = 0; c.spp = spp; c.pixAngle = U.misc.w;
        float2 u = ld2(c); // tent filter
        float2 j = float2(u.x < 0.5f ? sqrt(2 * u.x) - 1 : 1 - sqrt(2 - 2 * u.x), u.y < 0.5f ? sqrt(2 * u.y) - 1 : 1 - sqrt(2 - 2 * u.y)) * U.misc.z;
        float2 ln = disc(ld2(c)); float s01 = ld1(c);
        c.t = U.time.x + U.time.y * s01;
        float2 p = float2(px) + 0.5f + j; c.ndc = p * U.res.zw;
        float w; Ray r = camera_ray(U, p, ln, s01, w);
        if (w > 0) { float3 v = radiance(r, c, U, R); if (all(isfinite(v))) { v = max(v, 0.0f); float m = max3(v.x, v.y, v.z); if (m > U.misc.y) v *= U.misc.y / m; sum += v; } }
        wsum += 1; // clipped pupil samples count as dark: natural vignetting
    }
    out.write(float4(sum / wsum, 1), px);
}
