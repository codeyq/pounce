constant float3x3 TO = float3x3(0.299, 0.596, 0.211, 0.587, -0.274, -0.523, 0.114, -0.322, 0.312);

float3 bleached(float3 c, float l, float k) {
    float3 dark = 2.0 * c * l;
    float3 light = 1.0 - 2.0 * (1.0 - c) * (1.0 - l);
    return mix(c, select(light, dark, float3(l) < 0.5), k);
}

float4 shade(Pixel at, Params p, Picture source) {
    float4 c = straight(source.sample(at.uv));
    float l = saturate(luma(c.rgb));
    float k = p.strength / 100.0;
    float3 o = bleached(c.rgb, l, k) + p.lift;
    // colour turned round grey
    float3 y = TO * o;
    float2 q = rotate2(y.yz, p.turn * M_PI_F / 180.0);
    y.y = q.x;
    y.z = q.y;
    float3 r = float3(y.x + 0.956 * y.y + 0.621 * y.z, y.x - 0.272 * y.y - 0.647 * y.z, y.x - 1.106 * y.y + 1.703 * y.z);
    o = mix(o, r, step(0.001, abs(p.turn)));
    if (p.keep) o = max(o, c.rgb * step(0.95, l));
    return premultiplied(float4(o, c.a));
}
