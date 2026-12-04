float4 shade(Pixel at, Params p, Picture from, Picture to) {
    float2 d = (at.uv - p.center) * at.size;
    float r = length(d) / at.size.y;
    // the wave is nothing at both ends
    float bell = sin(at.progress * M_PI_F);
    float wave = sin(r * float(p.waves) * 2.0 * M_PI_F - at.progress * 12.0) * p.amount * at.px * bell;
    float2 off = normalize(d) * wave / at.size;
    return mix(from.sample(at.uv + off), to.sample(at.uv + off), smoothstep(0.0, 1.0, at.progress));
}
