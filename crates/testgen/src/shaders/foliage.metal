// ======================================================================= fuzzy foliage volumes: leaf density from 3D noise inside blobs, self-shadowed
struct Fol { float T; float3 L; float t; };
inline float fol_den(float3 p, float3 c, float3 r, float seed, texture3d<float> N, float leaf) {
    float3 q = (p - c) / r; float e = dot(q, q); if (e > 1) return 0; e += 1.15f * (0.52f - N.sample(sLinR, q * 0.085f + seed * 3.7f, level(0)).g); if (e > 1) return 0; float3 s = p / leaf + seed * 17.3f; float a = N.sample(sLinR, s * 0.033f, level(0)).g, b = N.sample(sLinR, s * 0.13f + 0.4f, level(0)).b, k = N.sample(sLinR, s * 0.47f + 0.2f, level(0)).b; float shell = 1 - smoothstep(0.35f, 1.0f, e); return saturate((a * 0.8f + b * 0.55f + k * 0.35f - 0.86f + 0.30f * shell) * 5.0f) * smoothstep(0.0f, 0.12f, q.y + 0.95f);
}
// n steps through one blob; returns transmittance and lit colour (albedo, sun, ambient are supplied)
inline Fol foliage(float3 o, float3 d, float tmax, float3 c, float3 r, float seed, texture3d<float> N, float leaf, float ext, float3 alb, float3 sunE, float3 sd, float3 amb, float j, int n) {
    Fol f; f.T = 1; f.L = float3(0); f.t = 1e9f; float3 oo = (o - c) / r, dd = d / r; float A = dot(dd, dd), B = dot(oo, dd), C = dot(oo, oo) - 1, D = B * B - A * C; if (D <= 0) return f; D = sqrt(D); float t0 = max((-B - D) / A, 0.0f), t1 = min((-B + D) / A, tmax); if (t1 <= t0) return f;
    float dt = (t1 - t0) / float(n); float cs = dot(d, sd); float ph = 0.62f + 0.9f * hg(cs, 0.55f) * 4; 
    for (int i = 0; i < n; i++) { float t = t0 + (float(i) + j) * dt; float3 p = o + d * t; float den = fol_den(p, c, r, seed, N, leaf); if (den <= 0.01f) continue; float od = 0; float l = length(r) * 0.16f; for (int k = 0; k < 3; k++) { od += fol_den(p + sd * l * (0.6f + 0.5f * float(k)), c, r, seed, N, leaf) * l * 0.5f; l *= 1.5f; } float h = saturate((p.y - c.y) / r.y * 0.5f + 0.5f); float3 Li = alb / PI * (sunE * (exp(-od * ext * 0.9f) * ph * 0.85f + 0.05f * exp(-od * ext * 0.2f)) + amb * PI * (0.25f + 0.75f * h)); float st = exp(-den * ext * dt); f.L += f.T * (1 - st) * Li; if (f.T > 0.5f && f.T * st <= 0.5f) f.t = t; f.T *= st; if (f.T < 0.02f) { f.T = 0; break; } }
    if (f.t > 1e8f && f.T < 0.98f) f.t = 0.5f * (t0 + t1); return f;
}
