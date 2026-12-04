#include <metal_stdlib>
using namespace metal;

constant int MOST = 60;

float weight(int i, float sigma) {
    float x = float(i) / sigma;
    return exp(-0.5 * x * x);
}

float4 along(Pixel at, constant Params &p, Picture t, float2 step) {
    const int r = clamp(int(ceil(p.radius * at.px)), 1, MOST);
    const float sigma = max(p.radius * at.px * 0.4, 0.5);
    float4 sum = 0.0;
    float all = 0.0;
    for (int i = -r; i <= r; i++) {
        const float k = weight(i, sigma);
        sum += t.sample(at.uv + step * float(i) / at.size) * k;
        all += k;
    }
    return sum / all;
}

// what is brighter than the threshold
float4 bright(Pixel at, constant Params &p, Picture source) {
    float4 c = straight(source.sample(at.uv));
    float l = luma(c.rgb);
    return float4(c.rgb * smoothstep(p.threshold, p.threshold + 0.2, l) * c.a, c.a);
}
float4 across(Pixel at, constant Params &p, Picture t) { return along(at, p, t, float2(1, 0)); }
float4 down(Pixel at, constant Params &p, Picture t) { return along(at, p, t, float2(0, 1)); }

float4 together(Pixel at, constant Params &p, Picture source, Picture glow) {
    float4 c = source.sample(at.uv);
    float3 g = glow.sample(at.uv).rgb * p.tint.rgb * (p.amount / 100.0);
    if (p.blend == 0) {
        c.rgb = c.rgb + g - c.rgb * g;
    } else {
        c.rgb += g;
    }
    return c;
}
