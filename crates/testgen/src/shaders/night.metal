// ======================================================================= night sky: stars, milky way, airglow, aurora (radiance in arbitrary night units)
inline float3 cube_uv(float3 d, thread int& face) { float3 a = abs(d); float2 uv; float m; if (a.x >= a.y && a.x >= a.z) { face = d.x > 0 ? 0 : 1; m = a.x; uv = float2(-sign(d.x) * d.z, d.y); } else if (a.y >= a.z) { face = d.y > 0 ? 2 : 3; m = a.y; uv = float2(d.x, -sign(d.y) * d.z); } else { face = d.z > 0 ? 4 : 5; m = a.z; uv = float2(sign(d.z) * d.x, d.y); } return float3(uv / m * 0.5f + 0.5f, m); }
inline float3 stars(float3 d, float pix, float gain) {
    float3 L = float3(0); int face; float3 c = cube_uv(d, face); const float N[4] = {38, 110, 270, 620}; const float B[4] = {2.6f, 0.55f, 0.13f, 0.040f};
    for (int k = 0; k < 4; k++) {
        float2 g = c.xy * N[k]; int2 i = int2(floor(g)); float3 h = u013(pcg3d(uint3(uint2(i), uint(face * 7 + k * 91 + 5)))), h2 = u013(pcg3d(uint3(uint2(i) + 77u, uint(face * 13 + k * 37)))); if (h2.x > 0.62f) continue;
        float2 q = 0.14f + 0.72f * h.xy; float2 dl = (g - float2(i) - q) / N[k]; float cellAng = 2.0f * c.z * c.z; float dist = length(dl) * cellAng / c.z; // approx angular distance
        float s = max(pix * 0.80f, 1.6e-4f); float mag = B[k] * pow(max(h.z, 0.004f), -0.85f) * 0.35f; float3 col = blackbody(mix(3600.0f, 13000.0f, h2.y * h2.y * 0.7f + 0.3f * h2.z)); col = mix(float3(luma(col)), col, 0.75f);
        L += col * mag * exp(-0.5f * sq(dist / s)) * sq(3.0e-4f / s);
    }
    return L * gain;
}
// galactic frame: pole and centre direction
inline float3 milky(float3 d, float3 pole, float3 ctr, texture3d<float> N) {
    float b = asin(clamp(dot(d, pole), -1.0f, 1.0f)); float3 e = cross(pole, ctr); float l = atan2(dot(d, e), dot(d, ctr)); float3 q = d * 0.9f;
    float n1 = N.sample(sLinR, q * 0.55f + 0.1f, level(0)).a, n2 = N.sample(sLinR, q * 1.7f + 0.4f, level(0)).a, n3 = N.sample(sLinR, q * 4.6f + 0.8f, level(0)).a, n4 = N.sample(sLinR, q * 11.0f, level(0)).a;
    float wb = b + 0.06f * n1; float core = exp(-sq(l / 0.55f)); float w = mix(0.115f, 0.175f, core); float band = exp(-sq(wb / w)) * mix(0.42f, 1.0f, core) + 0.18f * exp(-sq(wb / 0.36f)); float cl = saturate(1 + 1.5f * n2 + 1.1f * n3 + 0.8f * n4); band *= 0.35f + 0.85f * cl;
    float lane = 1 - smoothstep(0.02f, 0.15f, abs(wb + 0.045f * n2 + 0.022f * sin(l * 5 + n1 * 6) + 0.03f * n3 - 0.010f)); lane *= saturate(0.55f + 2.2f * n2 + 1.8f * n3 + 1.3f * n4); float dust = exp(-2.5f * lane);
    float3 warm = float3(1.0f, 0.80f, 0.60f), cool = float3(0.72f, 0.82f, 1.0f); float3 col = mix(cool, warm, saturate(core * 0.9f + 0.25f)); col = mix(col * float3(0.95f, 0.62f, 0.42f), col, dust);
    float3 neb = float3(1.0f, 0.22f, 0.30f) * pow(saturate(n3 * 1.6f + n4 * 0.9f - 0.12f), 3.0f) * exp(-sq(wb / 0.07f)) * 2.0f; return band * dust * col + neb * 0.25f * band;
}
inline float3 airglow(float3 d) { float z = saturate(d.y); float vr = 1.0f / (z + 0.12f); return float3(0.36f, 0.62f, 0.50f) * (0.018f * vr) + float3(0.10f, 0.13f, 0.24f) * 0.12f; }
// emission of folded curtains between 95 and 320 km
inline float3 aurora(float3 d, float t, float j, int n, texture2d<float> W, float4 A /* intensity, azimuth drift, scale, seed */) {
    if (d.y < 0.03f) return float3(0); float3 L = float3(0); float h0 = 95, h1 = 330; float tp = 0;
    for (int i = 0; i < n; i++) {
        float f = (float(i) + j) / float(n); float h = h0 + (h1 - h0) * f * f; float s = h / (d.y + 0.02f); float2 p = d.xz * s; float dh = (h1 - h0) * 2 * f / float(n) / max(d.y, 0.08f);
        float2 q = p / (900.0f * A.z) + float2(t * 0.0030f, A.w); float2 w1 = float2(gnoise(q * 1.3f + t * 0.012f, 3), gnoise(q * 1.3f + 7.3f - t * 0.010f, 4)); float2 w2 = float2(gnoise(q * 4.1f + w1 * 1.6f + t * 0.030f, 5), gnoise(q * 4.1f + w1 * 1.6f + 3.1f, 6)); float2 r = q + w1 * 0.42f + w2 * 0.075f;
        float f1 = r.y * 1.55f + 0.30f * sin(r.x * 2.3f) + 0.15f * w1.x; float sheet = abs(fract(f1) - 0.5f) * 2; float cur = exp(-sq((1 - sheet) / 0.050f)) + 0.10f * exp(-sq((1 - sheet) / 0.26f)); float along = r.x * 8.0f + w2.x * 0.7f; float rays = 0.30f + 1.0f * pow(saturate(0.5f + 0.8f * gnoise(float2(along * 2.2f, t * 0.22f), 8) + 0.55f * gnoise(float2(along * 8.0f, t * 0.5f), 9) + 0.3f * gnoise(float2(along * 23.0f, t * 0.7f), 10)), 1.5f); float act = smoothstep(0.15f, 0.95f, 0.55f + 0.9f * gnoise(float2(r.x * 0.9f - t * 0.02f, r.y * 0.55f + 4.0f), 12));
        float e = cur * rays * act; float low = exp(-sq((h - 112.0f) / 16.0f)), mid = exp(-max(h - 108.0f, 0.0f) / 58.0f) * smoothstep(97.0f, 108.0f, h), hi = exp(-sq((h - 235.0f) / 70.0f));
        L += e * dh * (float3(0.30f, 1.0f, 0.42f) * mid * 1.0f + float3(0.75f, 0.12f, 0.22f) * hi * 0.14f + float3(0.50f, 0.14f, 0.75f) * low * 0.16f);
    }
    return L * A.x * 0.02f * smoothstep(0.03f, 0.16f, d.y);
}
