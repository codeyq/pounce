float4 shade(Pixel at, Params p) {
    float w = p.width * at.px;
    float x = (at.position.x + at.position.y) * 0.70710678 + p.speed * at.px * at.time;
    float k = smoothstep(-0.5, 0.5, (abs(fract(x / (2.0 * w)) - 0.5) - 0.25) * 2.0 * w);
    float4 c = mix(p.a, p.b, k);
    return premultiplied(c);
}
