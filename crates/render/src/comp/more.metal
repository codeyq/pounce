// ======================================================================= pixel operations of more nodes (after comp.metal)
inline float4 mixed(float4 a, float4 b, float t, int seen) { return seen ? mix_seen(a, b, t) : mix(a, b, t); }
inline float4 px_background(constant float4* u, float2 p, int type, int seen) { // u0 to u3: colours, u4: size of the frame
    float2 k = saturate(p / u[4].xy);
    switch (type) { case 0: return u[0]; case 1: return mixed(u[0], u[1], k.x, seen); case 2: return mixed(u[0], u[1], k.y, seen); default: return mixed(mixed(u[0], u[1], k.x, seen), mixed(u[2], u[3], k.x, seen), k.y, seen); }
}
inline float4 px_plasma(constant float4* u, float2 p) { // u0 to u2: colours, u3: 1/scale, phase, seed; u4: middle of the frame
    const float tau = 6.283185307f; float2 q = (p - u[4].xy) * u[3].x; float4 f = fract(u[3].z * 0.618034f * float4(1, 2, 3, 4)) * tau + u[3].y * tau * float4(1, 0.8f, 1.3f, 0.6f);
    float v = sin(q.x * tau + f.x) + sin(q.y * tau * 1.13f + f.y) + sin((q.x + q.y) * tau * 0.7f + f.z) + sin(length(q) * tau + f.w), t = v * 0.125f + 0.5f;
    return t < 0.5f ? mix_seen(u[0], u[1], saturate(2 * t)) : mix_seen(u[1], u[2], saturate(2 * t - 1));
}
inline float4 px_fractal(constant float4* u, float2 p, int julia) { // u0 colour a, u1 colour b, u2 inside, u3: centre, what a pixel is (cos, sin); u4: constant, iterations, cycle; u5: middle of the frame
    float2 d = p - u[5].xy, c = u[3].xy + float2(d.x * u[3].z - d.y * u[3].w, d.x * u[3].w + d.y * u[3].z), z = julia ? c : float2(0), k = julia ? u[4].xy : c; int n = int(u[4].z), i = 0; float r = 0;
    for (; i < n; i++) { z = float2(z.x * z.x - z.y * z.y, 2 * z.x * z.y) + k; r = dot(z, z); if (r > 65536) break; }
    if (i >= n) return u[2];
    float mu = float(i) + 1 - log2(0.5f * log2(r)), t = 1 - abs(2 * fract(mu / u[4].w) - 1); return mix_seen(u[0], u[1], t);
}
// u0 zenith, u1 haze, u2 ground, u3 sun; u4: direction of the view, focal length px, line of the horizon px, middle px; u5: azimuth and zenith angle of the sun, light, sun size (rad);
// u6: a b c d of the sky, u7: e, light of the zenith under this sun
inline float4 px_sky(constant float4* u, float2 p, int sun) {
    float3 v = normalize(float3(p.x - u[4].w, u[4].z - p.y, u[4].y)); if (v.y < 0) return u[2];
    float az = u[4].x + atan2(v.x, v.z), cz = max(v.y, 1e-3f), zs = u[5].y, chi = acos(clamp(cos(zs) * v.y + sin(zs) * sqrt(max(1 - v.y * v.y, 0.0f)) * cos(az - u[5].x), -1.0f, 1.0f));
    float phi = 1 + u[6].x * exp(u[6].y / cz), f = 1 + u[6].z * (exp(u[6].w * chi) - exp(u[6].w * 1.5707963f)) + u[7].x * cos(chi) * cos(chi), l = max(f * phi / u[7].y, 0.0f);
    float4 c = mix(u[1], u[0], sqrt(v.y)); float3 o = c.rgb * l * u[5].z;
    if (sun) o += u[3].rgb * 8 * u[5].z * saturate((u[5].w * 0.5f - chi) * u[4].y + 0.5f);
    return float4(o, 1);
}
inline float4 px_pattern(constant float4* u, float2 p, int type) { // u0, u1: colours, u2: middle, cos, sin; u3: size, share, softness
    float2 q = turn(p - u[2].xy, u[2].zwzw); float s = u[3].x, share = u[3].y, sd; const float r3 = 1.7320508f;
    switch (type) {
        case 0: { float2 t = abs(fract(q / (2 * s)) - 0.5f) * 2 * s - s * 0.5f; sd = (t.x * t.y > 0 ? -1.0f : 1.0f) * min(abs(t.x), abs(t.y)); break; }
        case 1: sd = abs(q.x - s * round(q.x / s)) - s * share * 0.5f; break;
        case 2: sd = length(q - s * round(q / s)) - s * sqrt(share * 0.31830989f); break;
        case 3: { float2 b = float2(1, r3) * s, h = b * 0.5f, x = q - b * floor(q / b + 0.5f), y = q - h - b * floor((q - h) / b + 0.5f); float2 g = abs(dot(x, x) < dot(y, y) ? x : y); sd = max(g.x, dot(g, float2(0.5f, r3 * 0.5f))) - s * 0.5f * sqrt(share); break; }
        case 4: { float h = s * r3 * 0.5f, a = q.y / h, b = (q.x - q.y / r3) / s, fa = fract(a), fb = fract(b), y = fa * h, x = fb * s + fa * s * 0.5f, in = min(y, min((r3 * x - y) * 0.5f, (r3 * (s - x) - y) * 0.5f)); sd = h / 3 * (1 - min(sqrt(2 * share), 1.0f)) - in; break; }
        default: { float w = q.y + s * 0.25f * sin(q.x * 3.1415927f / s), k = s * 0.25f * 3.1415927f / s * cos(q.x * 3.1415927f / s); sd = (abs(w - s * round(w / s)) - s * share * 0.5f) / sqrt(1 + k * k); break; }
    }
    return mix(u[1], u[0], band_of(sd, u[3].z));
}
inline float2 gauss2(uint3 h) { float a = (float(h.x >> 8) + 1) * (1.0f / 16777217.0f), b = float(h.y >> 8) * (6.283185307f / 16777216.0f); return sqrt(-2 * log(a)) * float2(cos(b), sin(b)); }
inline float3 grain_of(float2 p, constant float4* u, int mono) {
    float2 q = p / u[0].y; int2 b = int2(floor(q)); float3 sum = float3(0); float w2 = 0; int r = u[0].y <= 1 ? 0 : 2;
    for (int j = -r; j <= r; j++) for (int i = -r; i <= r; i++) {
        int2 c = b + int2(i, j); float2 d = q - (float2(c) + 0.5f); float w = r ? exp(-0.5f * dot(d, d)) : 1; uint s = uint(int(u[0].w)) * 31u;
        float2 n = gauss2(cpcg3(uint3(uint(c.x), uint(c.y), uint(int(u[0].z)) * 4u + s))); float3 v = n.xxx; if (!mono) { v.y = n.y; v.z = gauss2(cpcg3(uint3(uint(c.x), uint(c.y), uint(int(u[0].z)) * 4u + s + 1u))).x; }
        sum += w * v; w2 += w * w;
    }
    return sum / sqrt(w2);
}
inline float4 px_grain(float4 a, constant float4* u, float2 p, int mono) { // u0: amount, pitch px, moment, seed; u1: red, green, blue
    if (a.a <= 1e-5f) return a; float3 c = a.rgb / a.a; c += (abs(c) + 0.02f) * grain_of(p, u, mono) * u[0].x * u[1].xyz; return float4(c * a.a, a.a);
}
inline float4 px_depth(float4 a, constant float4* u, int c) { // u0: near, far, gamma, invert; u1 luma
    float v = chan(a, u[1].xyz, c), d = u[0].y - u[0].x, x = pow(saturate((v - u[0].x) / (abs(d) < 1e-9f ? 1e-9f : d)), u[0].z); return float4(u[0].w > 0.5f ? 1 - x : x, 0, 0, 1);
}
inline float4 px_fog(float4 a, float4 d, constant float4* u, int c) { // u0: near, density; u1: fog (light); u2: luma
    float z = chan(d, u[2].xyz, c), t = exp(-u[0].y * max(z - u[0].x, 0.0f)); return float4(a.rgb * t + u[1].rgb * (1 - t) * a.a, a.a);
}
inline float4 px_position(float4 a, constant float4* u, int box, int inv) { // u0: centre; u1: size (of a ball its radius first); u2.x: softness, a share
    float3 q = (a.rgb - u[0].xyz) / max(u[1].xyz, float3(1e-9f)); float d = box ? max(abs(q.x), max(abs(q.y), abs(q.z))) : length(a.rgb - u[0].xyz) / max(u[1].x, 1e-9f);
    float s = u[2].x, m = s > 0 ? 1 - smoothstep(1 - s, 1.0f, d) : (d <= 1 ? 1.0f : 0.0f); return float4(inv ? 1 - m : m, 0, 0, 1);
}
inline float4 px_relight(float4 a, float4 n, constant float4* u, int halved, int flip, int unit) { // u0: direction of the light, ambient; u1: its colour
    float3 v = halved ? n.rgb * 2 - 1 : n.rgb; if (flip == 0) v.y = -v.y; float l = length(v); if (unit) v = l > 1e-6f ? v / l : float3(0); return float4(a.rgb * (u[0].w + u[1].rgb * max(dot(v, u[0].xyz), 0.0f)), a.a);
}
inline float4 px_weave(float4 a, float4 b, float2 p, int first) { int row = int(floor(p.y)) & 1; return row == first ? a : b; }
