// ======================================================================= studio portrait of a sculpted head: skin, knitwear, key + rim light. Requires sdf.
// p[4]: head yaw, pitch, breath, time; p[5]: key position, gain; p[6]: rim position, gain; p[7]: fill rgb, skin tone index
struct Bulb { float4 p, c; };
struct Res { texture2d<float> W; texture3d<float> N; device const Bulb* B; };
#define RES_ARGS texture2d<float> W [[texture(1)]], texture3d<float> N [[texture(2)]], device const Bulb* B [[buffer(1)]],
#define RES_INIT {W, N, B}
enum { P_SKIN = 1, P_LIP, P_LASH, P_BROW, P_HAT, P_KNIT, P_CUFF };
// head frame: x right of the subject's left ear.. z forward, y up, centre between the ears; units: metres (head ~0.24 high)
inline float head(float3 p, thread int& id) {
    float3 q = p; q.x = abs(q.x); id = P_SKIN;
    float d = sd_ell(p - float3(0, 0.050f, -0.018f), float3(0.0775f, 0.090f, 0.0980f));                                // cranium
    d = smin(d, sd_ell(p - float3(0, -0.012f, 0.030f), float3(0.0640f, 0.0820f, 0.0610f)), 0.035f);                    // face mass
    d = smin(d, sd_ell(q - float3(0.0405f, -0.022f, 0.050f), float3(0.0260f, 0.0225f, 0.0225f)), 0.028f);              // cheekbones
    d = smin(d, sd_cone(q, float3(0.0560f, -0.030f, -0.004f), float3(0.0190f, -0.0890f, 0.0490f), 0.0165f, 0.0150f), 0.030f); // jaw
    d = smin(d, sd_ell(p - float3(0, -0.0880f, 0.0620f), float3(0.0190f, 0.0150f, 0.0150f)), 0.018f);                  // chin
    d = smin(d, sd_ell(p - float3(0, -0.0540f, 0.0600f), float3(0.0300f, 0.0240f, 0.0220f)), 0.022f);                  // muzzle
    d = smin(d, sd_caps(p, float3(-0.030f, 0.0320f, 0.0735f), float3(0.030f, 0.0320f, 0.0735f), 0.0125f), 0.020f);     // brow ridge
    d = smax(d, -sd_ell(q - float3(0.0310f, 0.0120f, 0.0930f), float3(0.0190f, 0.0125f, 0.0155f)), 0.016f);            // sockets
    // closed eyes: lids over eyeballs
    float lid = length(q - float3(0.0305f, 0.0105f, 0.0655f)) - 0.0136f; d = smin(d, lid, 0.0055f);
    { float3 k = q - float3(0.0305f, 0.0105f, 0.0655f); float sph = length(k) - 0.0136f, dx2 = k.x * k.x; float g1 = length(float2(sph, k.y - (-0.0068f + 24.0f * dx2))) - 0.00065f, g2 = length(float2(sph - 0.0022f, k.y - (0.0068f - 17.0f * dx2))) - 0.00080f + max(abs(k.x) - 0.0085f, 0.0f) * 0.5f; if (k.z > 0) { d = smax(d, -g1, 0.0016f); d = smax(d, -g2, 0.0036f); } }
    // nose
    float ns = sd_cone(p, float3(0, 0.0250f, 0.0790f), float3(0, -0.0240f, 0.1035f), 0.0075f, 0.0098f); d = smin(d, ns, 0.011f); d = smin(d, sd_ell(q - float3(0.0105f, -0.0270f, 0.0920f), float3(0.0078f, 0.0068f, 0.0090f)), 0.0065f); d = smin(d, sd_ell(p - float3(0, -0.0255f, 0.1045f), float3(0.0098f, 0.0085f, 0.0085f)), 0.0060f); d = smax(d, -sd_ell(q - float3(0.0078f, -0.0330f, 0.0950f), float3(0.0031f, 0.0028f, 0.0048f)), 0.0028f);
    d = smax(d, -sd_caps(p, float3(0, -0.0400f, 0.0930f), float3(0, -0.0460f, 0.0920f), 0.0030f), 0.0060f);            // philtrum
    // lips
    float up = smin(sd_ell(q - float3(0.0068f, -0.0515f, 0.0795f), float3(0.0140f, 0.0046f, 0.0078f)), sd_ell(p - float3(0, -0.0522f, 0.0795f), float3(0.0060f, 0.0036f, 0.0078f)), 0.003f); float lo = sd_ell(p - float3(0, -0.0612f, 0.0788f), float3(0.0185f, 0.0060f, 0.0082f)); float lips = smin(up, lo, 0.0016f); d = smin(d, lips, 0.0048f); float mouth = (length(float3(max(q.x - 0.0135f, 0.0f), (p.y + 0.0560f - 1.5f * q.x * q.x) * 2.4f, p.z - 0.0882f)) - 0.0036f) * 0.6f; d = smax(d, -mouth, 0.0016f);
    { float u = q.x / 0.0222f, ym = -0.0560f + 1.5f * q.x * q.x, e = saturate(1 - u * u); float yu = ym + 0.0078f * pow(e, 0.85f) * (1 - 0.20f * exp(-sq(q.x / 0.0032f))), yl = ym - 0.0098f * pow(e, 0.65f); if (p.y < yu && p.y > yl && p.z > 0.055f) id = P_LIP; }
    d = smin(d, sd_ell(p - float3(0, -0.0735f, 0.0700f), float3(0.0200f, 0.0060f, 0.0080f)) + 0.003f, 0.010f);
    // temples, ears, neck
    d = smax(d, -sd_ell(q - float3(0.0985f, 0.0250f, 0.0400f), float3(0.0230f, 0.0300f, 0.0330f)), 0.022f);
    { float3 e = q - float3(0.0770f, -0.0020f, -0.0160f); e.xz = rot2(e.xz, -0.38f); e.yz = rot2(e.yz, 0.16f); float ear = sd_ell(e, float3(0.0085f, 0.0310f, 0.0180f)); ear = smax(ear, -sd_ell(e - float3(0.0075f, 0.0025f, 0.0015f), float3(0.0062f, 0.0230f, 0.0120f)), 0.004f); ear = smin(ear, sd_ell(e - float3(-0.001f, -0.0250f, 0.0040f), float3(0.0055f, 0.0090f, 0.0080f)), 0.006f); d = smin(d, ear, 0.006f); }
    float neck = sd_cone(p, float3(0, -0.060f, -0.028f), float3(0, -0.145f, -0.040f), 0.0480f, 0.0480f); d = smin(d, neck, 0.022f);
    return d;
}
inline float2 knit(float3 p, float a, float sc) { float u = a * sc, v = p.y * 170.0f; float col = abs(fract(u) - 0.5f) * 2; float w = fract(v + 0.5f * abs(fract(u) - 0.5f) * 2); return float2(1 - col * col, w); }
struct MapR { float d; int id; float3 q; };
inline MapR map_p(float3 p, constant FrameU& U) {
    MapR r; r.q = p; float3 h = p - float3(0, 0.012f * U.p[4].z * 0.3f, 0); h.y -= -0.09f; h.yz = rot2(h.yz, U.p[4].y); h.xz = rot2(h.xz, U.p[4].x); h.y += -0.09f; int id; float d = head(h, id); r.d = d; r.id = id; r.q = h;
    // beanie: thick rib shell over the cranium with a turned-up cuff
    { float3 q = h - float3(0, 0.072f, -0.026f); q.yz = rot2(q.yz, -0.24f); float a = atan2(q.x, q.z); float rib = 0.0016f * cos(a * 56.0f); float s = sd_ell(q - float3(0, 0.004f, 0), float3(0.0885f, 0.1080f, 0.1080f)) - rib * smoothstep(0.11f, 0.06f, q.y); s = max(s, -(q.y + 0.004f)); float rc = length(q.xz * float2(1.18f, 0.97f)); float cuff = max(abs(rc - 0.1050f) - 0.0070f - rib * 1.2f, abs(q.y - 0.006f) - 0.0260f); cuff = length(max(float2(abs(rc - 0.1035f) - 0.0025f - rib, abs(q.y - 0.008f) - 0.021f), 0.0f)) - 0.0055f; if (s < r.d) { r.d = s; r.id = P_HAT; r.q = float3(a, q.y, 0); } if (cuff * 0.9f < r.d) { r.d = cuff * 0.9f; r.id = P_CUFF; r.q = float3(a, q.y, 1); } }
    // turtleneck and shoulders
    { float3 q = p; float br = 0.0025f * U.p[4].z; float a = atan2(q.x, q.z + 0.05f); float coll = length(float2(length((q - float3(0, 0, -0.036f)).xz * float2(1.0f, 0.97f)) - 0.0665f - 0.006f * smoothstep(-0.10f, -0.16f, q.y), max(abs(q.y + 0.139f) - 0.030f, 0.0f))) - 0.0095f - 0.0012f * cos(a * 64.0f); float3 sq2 = q; sq2.x = abs(sq2.x); float body = sd_ell(q - float3(0, -0.360f, -0.055f), float3(0.185f + br, 0.195f, 0.125f + br)); body = smin(body, sd_cone(sq2, float3(0.045f, -0.185f, -0.055f), float3(0.195f, -0.262f, -0.060f), 0.052f, 0.062f), 0.06f); body = smin(body, sd_cone(sq2, float3(0.200f, -0.270f, -0.060f), float3(0.245f, -0.52f, -0.020f), 0.062f, 0.055f), 0.05f); body -= 0.0009f * cos(q.y * 520.0f + 0.6f * sin(q.x * 70.0f)) ; float k = smin(coll, body, 0.012f); if (k < r.d) { r.d = k; r.id = P_KNIT; r.q = float3(a, q.y, q.x); } }
    return r;
}
inline float3 nrm(float3 p, float e, constant FrameU& U) { float2 k = float2(1, -1) * 0.5773f; return normalize(k.xyy * map_p(p + k.xyy * e, U).d + k.yyx * map_p(p + k.yyx * e, U).d + k.yxy * map_p(p + k.yxy * e, U).d + k.xxx * map_p(p + k.xxx * e, U).d); }
inline bool march(float3 o, float3 d, float tmax, int n, constant FrameU& U, thread float& t, thread MapR& r) { float2 b = isphere(o, d, float3(0, -0.12f, -0.02f), 0.52f); if (b.x > b.y || b.y < 0) return false; t = max(b.x, 0.0f); tmax = min(tmax, b.y); for (int i = 0; i < n && t < tmax; i++) { r = map_p(o + d * t, U); if (r.d < 0.00018f + 0.00012f * t) return true; t += r.d * 0.82f; } return false; }
inline float shadow(float3 o, float3 l, float tmax, constant FrameU& U) { float t = 0.004f; for (int i = 0; i < 24 && t < tmax; i++) { float d = map_p(o + l * t, U).d; if (d < 0.0004f) return 0; t += max(d, 0.0025f); if (t > 0.6f) break; } return 1; }
inline float ao(float3 p, float3 n, constant FrameU& U) { float a = 0, w = 1; for (int i = 1; i <= 4; i++) { float h = 0.006f * float(i * i); a += (h - map_p(p + n * h, U).d) * w / h; w *= 0.6f; } return saturate(1 - 0.5f * a); }
inline float3 skin_tone(float k) { const float3 S[4] = {float3(0.62f, 0.40f, 0.29f), float3(0.52f, 0.31f, 0.205f), float3(0.34f, 0.185f, 0.112f), float3(0.17f, 0.088f, 0.052f)}; return lin709(S[int(k)]); }
// pre-integrated subsurface falloff: red wraps further than green and blue
inline float3 sss(float nl, float curv, float k) { float3 w = float3(0.36f, 0.15f, 0.09f) * k * saturate(0.35f + curv); float3 x = saturate((nl + w) / (1 + w)); return x * mix(float3(1), x, 0.65f); }
float3 backdrop(float3 o, float3 d, constant FrameU& U, thread const Res& R) { float t = (-2.6f - o.z) / d.z; if (t < 0) return float3(0.01f); float2 p = (o + d * t).xy; float n = R.W.sample(sLinR, p * 0.05f, level(3)).r * 0.5f + R.W.sample(sLinR, p * 0.17f + 0.3f, level(3)).g * 0.25f; float g = exp(-dot(p - float2(-0.35f, 0.05f), p - float2(-0.35f, 0.05f)) * 0.55f); return (float3(0.018f, 0.024f, 0.032f) + float3(0.085f, 0.075f, 0.062f) * g) * (1 + 0.5f * n); }
float3 radiance(Ray r, thread Ctx& c, constant FrameU& U, thread const Res& R) {
    float3 o = r.o, d = r.d; float t; MapR h; if (!march(o, d, 6.0f, 110, U, t, h)) return backdrop(o, d, U, R);
    float3 p = o + d * t; float foot = t * c.pixAngle; float3 n = nrm(p, max(0.00035f, foot * 0.7f), U), n0 = n, v = -d; float3 alb; float rough = 0.5f, f0 = 0.028f, ss = 0, sheen = 0; float3 q = h.q;
    if (h.id == P_SKIN || h.id == P_LIP) {
        float3 s = skin_tone(U.p[7].w); float m1 = R.N.sample(sLinR, q * 5.0f, level(0)).a, m2 = R.N.sample(sLinR, q * 17.0f + 0.3f, level(0)).a; alb = s * (1 + 0.10f * m1 + 0.07f * m2); float ax = abs(q.x);
        float blush = exp(-(sq((ax - 0.040f) / 0.020f) + sq((q.y + 0.020f) / 0.018f))) * step(0.0f, q.z) + 0.9f * exp(-(sq(q.x / 0.012f) + sq((q.y + 0.026f) / 0.012f))) * step(0.08f, q.z) + 0.8f * smoothstep(0.066f, 0.078f, ax) * smoothstep(0.045f, 0.02f, abs(q.y)); alb *= mix(float3(1), float3(1.12f, 0.82f, 0.80f), saturate(blush) * 0.75f); float eye = exp(-(sq((ax - 0.031f) / 0.020f) + sq((q.y - 0.006f) / 0.014f))) * step(0.04f, q.z); alb *= mix(float3(1), float3(0.86f, 0.74f, 0.76f), eye * 0.55f);
        float frk = smoothstep(0.70f, 0.82f, R.N.sample(sLinR, q * 21.0f, level(0)).b) * exp(-sq((q.y + 0.012f) / 0.028f)) * step(0.05f, q.z); alb *= 1 - 0.14f * frk;
        // eyebrows: soft hair strokes following the ridge
        float bx = (ax - 0.032f) / 0.021f; float by = (q.y - 0.0345f + 0.0052f * bx * bx - 0.0030f * bx) / 0.0046f; float br = smoothstep(1.0f, 0.3f, abs(by)) * smoothstep(1.05f, 0.75f, abs(bx)) * step(0.05f, q.z); float hair = R.W.sample(sLinR, float2(ax * 11.0f + q.y * 9.0f, q.y * 1.4f), level(max(log2(foot * 9000.0f), 0.0f))).g; br *= saturate(0.62f + 0.9f * hair); alb = mix(alb, float3(0.030f, 0.020f, 0.014f), br * 0.85f);
        // lashes along the lid crease
        float la = exp(-sq((q.y - 0.0030f - 22.0f * sq(ax - 0.0305f)) / 0.00085f)) * smoothstep(0.0148f, 0.0115f, abs(ax - 0.0305f)) * step(0.06f, q.z); float lt = R.W.sample(sLinR, float2(ax * 26.0f, q.y * 4.0f), level(0)).r; float ls = smoothstep(0.0f, 0.0024f, 0.0032f + 22.0f * sq(ax - 0.0305f) - q.y) * smoothstep(0.0052f, 0.0015f, 0.0030f + 22.0f * sq(ax - 0.0305f) - q.y) * smoothstep(0.0150f, 0.0120f, abs(ax - 0.0305f)) * step(0.06f, q.z) * smoothstep(-0.1f, 0.5f, lt); alb = mix(alb, float3(0.02f, 0.014f, 0.011f), saturate(la * 0.9f + ls * 0.55f));
        float lu = ax / 0.0222f, lym = -0.0560f + 1.5f * ax * ax, le = saturate(1 - lu * lu); float lyu = lym + 0.0078f * pow(le, 0.85f) * (1 - 0.20f * exp(-sq(ax / 0.0032f))), lyl = lym - 0.0098f * pow(le, 0.65f); float lipm = smoothstep(0.0f, 0.0016f, lyu - q.y) * smoothstep(0.0f, 0.0020f, q.y - lyl) * step(0.055f, q.z); alb *= 1 - 0.55f * exp(-sq((q.y - lym) / 0.0007f)) * smoothstep(0.0215f, 0.0170f, ax) * step(0.055f, q.z);
        if (h.id == P_LIP) { alb = mix(alb, s * float3(0.86f, 0.50f, 0.50f), 0.80f * lipm); rough = 0.30f; f0 = 0.035f; float wr = R.W.sample(sLinR, float2(q.x * 9.0f, q.y * 0.8f), level(0)).g; n = normalize(n + float3(wr * 0.12f, 0, 0)); } else rough = 0.42f - 0.08f * saturate(blush);
        // pores and fine relief
        float pf = 1 - smoothstep(0.0002f, 0.0009f, foot); if (pf > 0) { float e = 0.0004f; float3 k = q * 95.0f; float b0 = R.N.sample(sLinR, k, level(0)).b; float3 g = float3(R.N.sample(sLinR, k + float3(e * 95, 0, 0), level(0)).b, R.N.sample(sLinR, k + float3(0, e * 95, 0), level(0)).b, R.N.sample(sLinR, k + float3(0, 0, e * 95), level(0)).b) - b0; n = normalize(n - g * 0.55f * pf); alb *= 1 + 0.05f * (b0 - 0.5f) * pf; } ss = 1;
    } else {
        bool hat = h.id != P_KNIT; float a = q.x, y = q.y; float st = hat ? 112.0f / TAU : 128.0f / TAU; float2 kk = knit(float3(0, y, 0), a, st); float fuzz = R.N.sample(sLinR, p * 33.0f, level(0)).b; float3 base = hat ? hex(0x9c4a2f) : hex(0x2c3440); alb = base * 0.62f * (0.62f + 0.45f * kk.x) * (0.86f + 0.28f * fuzz); float e = (kk.y - 0.5f); n = normalize(n + float3(0, e * 0.45f, 0) + (fuzz - 0.5f) * 0.35f); if (h.id == P_CUFF) alb *= 0.95f; rough = 0.95f; f0 = 0.02f; sheen = 0.5f; ss = 0.25f;
    }
    float curv = saturate(length(n0 - nrm(p + n0 * 0.004f, 0.0035f, U)) * 3.0f + 0.2f); float3 L = float3(0); float occ = ao(p, n0, U);
    for (int k = 0; k < 3; k++) {
        float3 lc, E; float hw, hh; if (k == 0) { lc = U.p[5].xyz; E = float3(1.0f, 0.975f, 0.95f) * U.p[5].w; hw = 0.45f; hh = 0.60f; } else if (k == 1) { lc = U.p[6].xyz; E = mix(float3(1), blackbody(3300), 0.85f) * U.p[6].w; hw = 0.16f; hh = 0.55f; } else { lc = float3(1.25f, 0.25f, 0.9f); E = float3(0.62f, 0.80f, 1.0f) * U.p[7].x; hw = 0.8f; hh = 0.8f; }
        float3 ld0 = normalize(-lc), rg = normalize(cross(float3(0, 1, 0), ld0)), up = cross(ld0, rg); float2 u = ld2(c) * 2 - 1; float3 lp = lc + rg * u.x * hw + up * u.y * hh; float3 l = lp - p; float d2 = dot(l, l), dl = sqrt(d2); l /= dl; float cl = saturate(-dot(l, ld0)); E *= cl * 4 * hw * hh / d2; float nl = dot(n, l), nl0 = dot(n0, l); float3 df = ss > 0.5f ? sss(mix(nl, nl0, 0.55f), curv, 1.0f) : float3(saturate((nl + 0.15f) / 1.15f)); float sh = (k < 2 && nl0 > -0.35f) ? shadow(p + n0 * 0.002f, l, dl, U) : 1.0f; float3 shc = ss > 0.5f ? float3(sh) : float3(sh);
        L += alb / PI * df * E * shc * (k == 2 ? occ : 1.0f); if (nl > 0) { if (ss > 0.5f) L += (0.75f * spec(n, v, l, float3(f0), rough * rough) + 0.35f * spec(n0, v, l, float3(f0), 0.36f)) * E * sh; else L += spec(n, v, l, float3(f0), 0.7f) * E * sh * 0.4f; }
        if (sheen > 0) L += alb * E * sh * sheen * 0.10f * pow(1 - saturate(dot(n0, v)), 3.0f) * saturate(0.3f + nl0);
        // light bleeding through thin parts (ears, nostrils)
        if (ss > 0.5f && k == 1 && abs(q.x) > 0.060f) { float th = 0; for (int i = 1; i <= 3; i++) th += saturate(-map_p(p - n0 * 0.004f * float(i), U).d * 260.0f); float tr = exp(-th * 1.2f); L += alb * float3(1.0f, 0.22f, 0.10f) * E * tr * 0.10f * saturate(dot(-l, n0) * 0.5f + 0.5f); }
    }
    float3 amb = mix(float3(0.020f, 0.018f, 0.017f), float3(0.034f, 0.036f, 0.040f), 0.5f + 0.5f * n.y); L += alb * amb * occ * (ss > 0.5f ? mix(float3(1), float3(1.2f, 0.95f, 0.9f), 1 - occ) : float3(1)) ; float3 rd = reflect(d, n); L += backdrop(p, normalize(float3(rd.x, rd.y, -abs(rd.z))), U, R) * 0.4f * pow(1 - saturate(dot(n, v)), 4.0f) * occ; return L;
}
kernel void bokeh_p(texture2d<float> src [[texture(0)]], texture2d<float, access::write> out [[texture(1)]], constant FrameU& U [[buffer(0)]], device const Bulb* B [[buffer(1)]], constant uint4& K [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    float3 L = float3(0); float2 px = float2(g) + 0.5f; float2 sp = (px * U.res.zw * 2 - 1) * float2(1, -1) * float2(U.cam[1].w, U.cam[3].w); float A = U.cam[2].w, Fd = U.cam[0].w, pa = U.misc.w; float3 o = U.cam[0].xyz, rt = U.cam[1].xyz, up = U.cam[2].xyz;
    for (uint i = 0; i < K.x; i++) { float3 q = B[i].p.xyz - o; float z = dot(q, U.cam[3].xyz); if (z < 0.1f) continue; float2 s = float2(dot(q, rt), dot(q, up)) / z; float coc = A * abs(z - Fd) / (z * Fd) + 0.01f / z; float2 e = sp - s; float l = length(e); if (l > coc * 1.02f) continue; float2 cen = s / float2(U.cam[1].w, U.cam[3].w); float a = (1 - smoothstep(coc - pa * 2, coc, l)) * (1 - smoothstep(1.05f, 1.12f, length(e / coc + cen * 0.42f * U.misc.x))); if (a <= 0) continue; int hit = 0; for (int k = 0; k < 5; k++) { float2 ln = disc(sobol2(uint(k) + hash_u2(g) % 64u, i * 77u + 5u)) * A; float3 oo = o + rt * ln.x + up * ln.y; float3 dd = B[i].p.xyz - oo; float L2 = length(dd); dd /= L2; float tt; MapR h; if (march(oo, dd, L2, 40, U, tt, h)) hit++; } L += B[i].c.rgb * a * (0.9f + 0.18f * smoothstep(0.75f, 0.97f, l / coc)) * (1 - float(hit) / 5.0f); }
    out.write(float4(src.read(g).rgb + L, 1), g);
}
