// ======================================================================= alpine ground materials and conifer forests. Requires atmos, terrain.
struct LandU { float4 a; /* treeline, snowline, snow softness, tree density */ float4 b; /* rock tint rgb, wetness */ float4 c; /* tree height, forest floor y min, green season, snow amount */ };
struct Surf { float3 alb, n; float rough, f0, snow, forest; };
// skewed planar coordinates: no stretching on walls
inline float2 skew(float3 p) { return p.xz + p.y * float2(0.71f, -0.53f); }
// bump gradient from a noise channel; returns (d/dx, d/dz) in skewed space and the height
inline float3 bump(texture2d<float> W, float2 q, float lod) { const float e = 1.0f / 512.0f; float a = W.sample(sLinR, q, level(lod)).r, b = W.sample(sLinR, q + float2(e, 0), level(lod)).r, c = W.sample(sLinR, q + float2(0, e), level(lod)).r; return float3(b - a, c - a, a); }
// gradient and value of the 3D fbm channel at a wavelength (m); fades out below the footprint
inline float4 bump3(texture3d<float> N, float3 p, float tile, float foot) {
    float f = 1 - smoothstep(tile * 0.06f, tile * 0.30f, foot); if (f <= 0) return float4(0); float3 q = p / tile; const float e = 0.012f;
    float a = N.sample(sLinR, q + e * float3(1, -1, -1), level(0)).a, b = N.sample(sLinR, q + e * float3(-1, -1, 1), level(0)).a, c = N.sample(sLinR, q + e * float3(-1, 1, -1), level(0)).a, d = N.sample(sLinR, q + e * float3(1, 1, 1), level(0)).a;
    float3 g = (float3(1, -1, -1) * a + float3(-1, -1, 1) * b + float3(-1, 1, -1) * c + float3(1, 1, 1) * d) / (4 * e); return float4(g, (a + b + c + d) * 0.25f) * f;
}
inline Surf land_surface(thread const Terr& T, texture2d<float> W, texture3d<float> N, float3 p, float foot, thread const LandU& G) {
    Surf s; float3 n0 = terr_n(T, p.xz, max(foot * 1.1f, T.dx)), nL = terr_n(T, p.xz, max(foot * 1.2f, T.dx * 6)); float4 ax = T.aux.sample(sLinC, terr_uv(T, p.xz), level(max(log2(foot / (2 * T.dx)), 0.0f)));
    float steep = 1 - nL.y; float rockAmt = smoothstep(0.16f, 0.42f, 1 - mix(n0.y, nL.y, 0.5f)); float4 b1 = bump3(N, p * float3(1, 0.55f, 1), 62.0f, foot), b2 = bump3(N, p.zxy + 31.0f, 17.0f, foot), b3 = bump3(N, p.yzx + 7.0f, 4.5f, foot);
    float3 gr = (b1.xyz * 0.30f + b2.zxy * 0.26f + b3.yzx * 0.20f) * G.b.w; float det = b1.w * 0.9f + b2.w * 0.7f + b3.w * 0.5f; gr *= mix(0.25f, 1.0f, rockAmt); float3 n = normalize(n0 - (gr - n0 * dot(gr, n0)));
    float w1 = W.sample(sLinR, p.xz / 5200.0f, level(max(log2(foot * 0.2f), 0.0f))).r, w2 = W.sample(sLinR, p.xz / 1700.0f + 0.3f, level(max(log2(foot * 0.6f), 0.0f))).g;
    // strata: tilted bands with noisy boundaries
    float st = (p.y + 0.22f * p.x - 0.11f * p.z) * 0.017f + w1 * 2.6f + det * 1.1f; float band = W.sample(sLinR, float2(st * 0.055f, 0.5f), level(max(log2(foot * 0.017f * 0.055f * 1024.0f), 0.0f))).r;
    float3 rock = G.b.rgb * max(1 + 0.75f * band + 0.80f * det + 0.35f * w2 - 0.35f * ax.b, 0.25f); rock = mix(rock, rock * float3(1.10f, 0.99f, 0.88f), saturate(0.45f + 1.4f * w1 + band * 0.5f));
    float gully = smoothstep(4.4f, 5.8f, ax.g); float3 scree = G.b.rgb * 1.30f * (1 + 0.35f * det); float3 dry = hex(0x6a6040) * 0.70f, grn = hex(0x4f5a2e) * 0.75f; float3 ground = mix(dry, grn, saturate(G.c.z + 0.7f * w2)) * (1 + 0.5f * det);
    float veg = smoothstep(G.a.x * 1.75f, G.a.x * 1.05f, p.y + det * 120 + w2 * 180) * smoothstep(0.52f, 0.30f, 1 - n.y);
    s.alb = mix(scree, rock, rockAmt); s.alb = mix(s.alb, ground, veg * (1 - 0.7f * gully)); s.alb = mix(s.alb, scree, gully * 0.4f * (1 - rockAmt));
    // snow: altitude, shade, gentle slopes and hollows; wind-scoured ribs stay bare
    float alt = (p.y - G.a.y) / G.a.z; float sn = alt * 0.60f + (mix(n0.y, n.y, 0.30f) - 0.66f + 0.10f * (G.c.w - 0.5f)) * 2.6f - ax.b * 1.5f - ax.a * 0.12f + 0.30f * det + 0.30f * w2 + 0.30f * gully; sn = smoothstep(0.0f, 0.22f, sn) * smoothstep(-1.1f, -0.1f, alt + 0.6f * w2);
    s.alb = mix(s.alb, float3(0.80f, 0.840f, 0.90f) * (1 + 0.05f * det + 0.04f * w2), sn); s.snow = sn; s.n = normalize(mix(n, n0, sn * 0.75f)); s.rough = mix(0.85f, 0.55f, sn); s.f0 = 0.03f;
    s.forest = smoothstep(G.a.x * 1.06f, G.a.x * 0.86f, p.y + 120.0f * w2 + 60.0f * ax.a) * smoothstep(0.50f, 0.40f, steep) * smoothstep(G.c.y, G.c.y + 3.0f, p.y) * G.a.w;
    return s;
}
// probability of a tree at a ground point
inline float tree_prob(thread const Terr& T, texture2d<float> W, float2 xz, float h, thread const LandU& G) {
    float3 n = terr_n(T, xz, T.dx * 4); float w = W.sample(sLinR, xz / 9000.0f, level(0)).r * 0.6f + W.sample(sLinR, xz / 2600.0f + 0.3f, level(0)).g * 0.4f;
    return smoothstep(G.a.x * 1.08f, G.a.x * 0.80f, h + 190.0f * w) * smoothstep(0.52f, 0.40f, 1 - n.y) * smoothstep(G.c.y, G.c.y + 2.0f, h) * G.a.w * saturate(0.85f + 1.2f * w);
}
struct Tree { float t, u, v, id; float2 c; float base, height, radius; };
// conifers on two jittered grids; first hit in [t0, t1]
inline bool conifers(thread const Terr& T, texture2d<float> W, float3 o, float3 d, float t0, float t1, float pix, thread const LandU& G, int maxCells, float noise, thread Tree& best) {
    float dl = length(d.xz); if (dl < 1e-4f) return false; float2 dn = d.xz / dl; float2 perp = float2(-dn.y, dn.x); bool hit = false; best.t = t1;
    for (int gi = 0; gi < 2; gi++) {
        float cs = gi == 0 ? 6.3f : 8.1f; float2 ofs = gi == 0 ? float2(0) : float2(311.7f, 97.3f); float ca = gi == 0 ? 0.9553f : 0.7648f, sa = gi == 0 ? 0.2955f : -0.6442f; float2x2 M = float2x2(float2(ca, sa), float2(-sa, ca));
        float2 go = (M * o.xz + ofs) / cs, gd = (M * d.xz) / cs; float t = t0; float2 st = step(0.0f, gd); int2 c = int2(floor(go + gd * t)); float2 tmax = (float2(c) + st - go) / gd, tdel = abs(1.0f / gd); int2 sg = int2(sign(gd));
        for (int i = 0; i < maxCells && t < best.t; i++) {
            float3 h = hash3i(c, 77u + uint(gi)); float2 q = float2(c) + 0.5f + (h.xy - 0.5f) * 0.62f; float2 wq = transpose(M) * (q * cs - ofs); // world position
            float2 rel = wq - o.xz; float tc = dot(rel, dn) / dl;
            if (tc > t0 * 0.98f && tc < best.t) {
                float lat = dot(o.xz + d.xz * tc - wq, perp); float hh = G.c.x * (0.45f + 0.55f * h.z); float rad = hh * (0.125f + 0.05f * h.x);
                if (abs(lat) < rad) {
                    float gy = terr_h(T, wq, 0); float y = o.y + d.y * tc; float v = (y - gy) / hh;
                    if (v > 0.0f && v < 1.0f && h.y < tree_prob(T, W, wq, gy, G)) {
                        float a = lat / rad; float tiers = 7.0f + 5.0f * h.x; float saw = fract(v * tiers + 0.15f * sign(a) + h.y); float px = pix * tc / rad; // pixel size in radii
                        float rag = (W.sample(sLinR, float2(a * 0.06f + h.x, v * hh * 0.016f + h.y), level(max(log2(px * 40.0f), 0.0f))).g);
                        float prof = (1 - v) * (0.60f + 0.40f * (1 - saw)) + 0.015f; prof *= 1 + 0.55f * rag; prof = min(prof, 1.0f) * smoothstep(0.0f, 0.10f, v + 0.02f);
                        if (abs(a) < prof + (noise - 0.5f) * px) { best.t = tc; best.u = a / max(prof, 1e-3f); best.v = v; best.id = h.x; best.c = wq; best.base = gy; best.height = hh; best.radius = rad; hit = true; break; }
                    }
                }
            }
            if (tmax.x < tmax.y) { t = tmax.x; tmax.x += tdel.x; c.x += sg.x; } else { t = tmax.y; tmax.y += tdel.y; c.y += sg.y; }
        }
    }
    return hit;
}
