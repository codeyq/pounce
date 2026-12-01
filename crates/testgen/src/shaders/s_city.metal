// ======================================================================= rainy neon street at night, shallow depth of field
// p[4]: time, rain, wetness, fog; p[5]: car z, car2 z, -, -; p[6..9] walkers: x, z, phase, dir/umbrella
struct Bulb { float4 p; float4 c; }; // position + occlusion flag, flux colour
struct Res { texture2d<float> W; texture3d<float> N; device const Bulb* B; };
#define RES_ARGS texture2d<float> W [[texture(1)]], texture3d<float> N [[texture(2)]], device const Bulb* B [[buffer(1)]],
#define RES_INIT {W, N, B}
constant float WX = 5.2f; // half street width
inline float3 neon(float h) { const float3 P[7] = {float3(1.0f, 0.10f, 0.22f), float3(0.06f, 0.55f, 1.0f), float3(1.0f, 0.36f, 0.05f), float3(0.75f, 0.10f, 1.0f), float3(0.05f, 0.95f, 0.75f), float3(1.0f, 0.80f, 0.55f), float3(0.25f, 1.0f, 0.25f)}; return lin709(P[int(h * 6.999f)]); }
// pseudo glyph strokes in a unit cell
inline float glyph(float2 q, int2 id, uint s) { float m = 0; float3 h = hash3i(id, s); for (int i = 0; i < 5; i++) { float3 k = hash3i(id + i * 17, s + 3); float2 a = float2(0.15f + 0.7f * k.x, 0.15f + 0.7f * k.y), b = a; if (k.z < 0.5f) b.x = 0.15f + 0.7f * fract(k.z * 7); else b.y = 0.15f + 0.7f * fract(k.z * 7); float2 pa = q - a, ba = b - a; float t = saturate(dot(pa, ba) / max(dot(ba, ba), 1e-4f)); m = max(m, 1 - smoothstep(0.035f, 0.075f, length(pa - ba * t))); } return m * step(h.x, 0.97f); }
// emission of a facade point; u along the street (z), y height, side -1/+1
float3 facade(float u, float y, int side, thread const Res& R, float t) {
    uint s = side > 0 ? 11u : 37u; float3 L = float3(0.004f, 0.0045f, 0.006f); int b = int(floor(u / 9.0f)); float f = u - float(b) * 9.0f; float3 hb = hash3i(int2(b, 1), s);
    if (y < 3.4f) { // shop fronts
        float w = 2.2f + hb.x; int k = int(floor(f / w)); float g = fract(f / w); float3 h = hash3i(int2(b * 8 + k, 5), s); if (h.x < 0.82f && g > 0.06f && g < 0.94f && y > 0.35f && y < 2.75f) { float3 c = mix(blackbody(mix(2600.0f, 5200.0f, h.y)), neon(h.z), h.y > 0.75f ? 0.65f : 0.08f); float n = R.W.sample(sLinR, float2(u * 0.011f, y * 0.019f) + h.xy, level(1)).b; float shelves = smoothstep(0.10f, 0.0f, abs(fract(y * 1.9f) - 0.5f) - 0.28f); L += c * (0.55f + 0.9f * h.z) * (0.35f + 0.9f * smoothstep(0.35f, 2.6f, y)) * (0.35f + 0.9f * n) * mix(1.0f, 0.65f, shelves); if (y < 0.75f) L *= 0.4f; }
        if (y > 2.85f && h.y > 0.25f) { float3 c = neon(fract(h.z * 3.7f + 0.2f)); float2 q = float2(g * 5, (y - 2.85f) / 0.55f); float gl = glyph(fract(q), int2(int(q.x) + k * 9, b), s + 5); L += c * (h.x < 0.5f ? 0.45f + 2.0f * gl : 2.6f * gl) * 1.1f; }
    } else {
        float2 q = float2(f / 1.5f, (y - 3.6f) / 2.6f); int2 id = int2(floor(q)) + int2(b * 13, 0); float2 c = fract(q); float3 h = hash3i(id, s + 9); if (h.x < 0.30f && c.x > 0.22f && c.x < 0.78f && c.y > 0.25f && c.y < 0.80f) L += blackbody(mix(2500.0f, 6000.0f, h.y * h.y)) * 0.16f * (0.4f + h.z) * (0.6f + 0.4f * step(0.5f, fract(c.x * 2 + h.z)));
        // flat wall signs
        float3 hs = hash3i(int2(b, 77), s); float x0 = 1.0f + 4.0f * hs.x, y0 = 3.7f + 3.0f * hs.y, ww = 2.0f + 2.5f * hs.z, hh = 0.9f + 0.8f * hs.x; float2 r = float2((f - x0) / ww, (y - y0) / hh); if (all(r > 0) && all(r < 1)) { float3 c1 = neon(hs.z), c2 = neon(fract(hs.x * 5.3f)); float n = floor(ww / hh + 0.5f); float gl = glyph(fract(r * float2(n, 1)), int2(int(r.x * n), b), s + 21); float ed = 1 - smoothstep(0.02f, 0.07f, min(min(r.x, 1 - r.x) * ww / hh, min(r.y, 1 - r.y))); L = c1 * 0.16f + c2 * gl * 2.2f + c1 * ed * 2.2f; }
    }
    return L;
}
// projecting vertical signs: quads facing the viewer at z = zi
inline bool signs(float3 o, float3 d, float tmax, thread float& tHit, thread float3& L, float tm) {
    bool hit = false; tHit = tmax; float st = d.z > 0 ? 1.0f : -1.0f; float z0 = ceil(o.z / 4.5f) * 4.5f; if (d.z < 0) z0 = floor(o.z / 4.5f) * 4.5f;
    for (int i = 0; i < 11; i++) { float z = z0 + st * 4.5f * float(i); float t = (z - o.z) / d.z; if (t <= 0.01f) continue; if (t >= tHit) break; float3 p = o + d * t; int k = int(round(z / 4.5f)); for (int s = -1; s <= 1; s += 2) { float3 h = hash3i(int2(k, s), 5), g = hash3i(int2(k, s), 6); if (h.x > 0.72f) continue; float cx = float(s) * (WX - 0.75f - 0.35f * h.y), w = 0.36f + 0.30f * g.x, y0 = 3.0f + 2.6f * h.z, hh = 1.6f + 2.6f * g.y; float2 q = float2((p.x - cx) / w * 0.5f + 0.5f, (p.y - y0) / hh); if (all(q > 0) && all(q < 1)) { float fl = 1.0f; if (g.z > 0.93f) fl = 0.55f + 0.45f * step(0.3f, fract(sin(floor(tm * 11.0f) * 12.7f) * 43.1f)); float3 c1 = neon(g.z), c2 = neon(fract(h.y * 9.1f)); float n = max(floor(hh / (2 * w)), 1.0f); float gl = glyph(float2(q.x, fract(q.y * n)), int2(k * 7 + int(q.y * n), s), 91); float ed = 1 - smoothstep(0.03f, 0.10f, min(min(q.x, 1 - q.x), min(q.y, 1 - q.y) * hh / (2 * w))); L = (h.y < 0.45f ? c1 * 1.15f * (1 - gl * 0.85f) : c1 * 0.10f + c2 * gl * 3.4f + c1 * ed * 2.8f) * fl; tHit = t; hit = true; } } }
    return hit;
}
struct Walk { float2 xz; float ph, dir, umb; };
inline Walk walk(constant FrameU& U, int i) { float4 a = U.p[6 + i]; Walk w; w.xz = a.xy; w.ph = a.z; w.dir = sign(a.w); w.umb = abs(a.w) > 1.5f ? 1.0f : 0.0f; return w; }
inline bool people(float3 o, float3 d, float tmax, constant FrameU& U, thread float& tH, thread float3& n, thread int& id, int steps) {
    bool hit = false; tH = tmax; for (int i = 0; i < 4; i++) { Walk w = walk(U, i); float3 c = float3(w.xz.x, 1.05f, w.xz.y); float2 b = isphere(o, d, c, 1.25f); if (b.x > b.y || b.y < 0 || b.x > tH) continue; float3 ro = o - float3(w.xz.x, 0, w.xz.y); float3 q0 = float3(ro.z * w.dir, ro.y, -ro.x * w.dir), qd = float3(d.z * w.dir, d.y, -d.x * w.dir); float t = max(b.x, 0.0f); int k; for (int j = 0; j < steps && t < min(b.y, tH); j++) { float e = sd_walker(q0 + qd * t, w.ph, w.umb, k); if (e < 0.004f) { tH = t; id = k + 10 * i; hit = true; float3 p = q0 + qd * t; const float ep = 0.006f; int kk; float3 m = float3(sd_walker(p + float3(ep, 0, 0), w.ph, w.umb, kk), sd_walker(p + float3(0, ep, 0), w.ph, w.umb, kk), sd_walker(p + float3(0, 0, ep), w.ph, w.umb, kk)) - e; m = normalize(m); n = float3(-m.z * w.dir, m.y, m.x * w.dir); break; } t += max(e, 0.003f); } }
    return hit;
}
inline bool people_block(float3 o, float3 p, constant FrameU& U) { float3 d = p - o; float L = length(d); d /= L; for (int i = 0; i < 4; i++) { Walk w = walk(U, i); float2 b = isphere(o, d, float3(w.xz.x, 1.05f, w.xz.y), 1.2f); if (b.x < b.y && b.y > 0 && b.x < L) { float3 ro = o - float3(w.xz.x, 0, w.xz.y); float3 q0 = float3(ro.z * w.dir, ro.y, -ro.x * w.dir), qd = float3(d.z * w.dir, d.y, -d.x * w.dir); float t = max(b.x, 0.0f); int k; for (int j = 0; j < 14 && t < min(b.y, L); j++) { float e = sd_walker(q0 + qd * t, w.ph, w.umb, k); if (e < 0.02f) return true; t += max(e, 0.02f); } } } return false; }
// everything except the ground: walls, signs, people, sky glow
float3 world(float3 o, float3 d, thread const Res& R, constant FrameU& U, thread Ctx& c, thread float& tOut) {
    float tw = 1e9f; int side = 0; if (abs(d.x) > 1e-5f) { float t1 = ((d.x > 0 ? WX : -WX) - o.x) / d.x; if (t1 > 0) { tw = t1; side = d.x > 0 ? 1 : -1; } } float3 pw = o + d * tw; float3 L; float fog = U.p[4].w;
    if (tw < 400 && pw.z > -40) { L = facade(pw.z, pw.y, side, R, U.p[4].x); if (pw.y > 22 + 14 * hash1i(int(floor(pw.z / 18.0f)) + 50 * side)) L = float3(0.010f, 0.011f, 0.016f); } else { L = float3(0.012f, 0.012f, 0.016f); tw = 200; }
    float ts; float3 Ls; if (signs(o, d, tw, ts, Ls, U.p[4].x)) { L = Ls; tw = ts; }
    float tp; float3 n; int id; if (people(o, d, tw, U, tp, n, id, 40)) { tw = tp; float3 p = o + d * tp; float3 alb = id % 10 == 3 ? float3(0.25f, 0.16f, 0.11f) : (id % 10 == 4 ? (id / 10 == 0 ? hex(0x8c1c24) : float3(0.03f)) : float3(0.02f, 0.02f, 0.025f)); float3 E = float3(0.10f, 0.09f, 0.10f); float rim = pow(saturate(1 - abs(dot(n, d))), 2.5f); float3 rc = mix(neon(hash1i(int(p.z) + 5)), blackbody(3000), 0.5f); E += rc * 0.5f * rim * 3; E += facade(p.z, 1.6f, n.x > 0 ? 1 : -1, R, 0) * 1.2f * saturate(abs(n.x)) + facade(p.z + 2, 3.2f, n.x > 0 ? 1 : -1, R, 0) * 0.8f; L = alb / PI * E * 2.2f + rc * 0.05f * rim; if (id % 10 == 4) L += float3(0.01f) + alb * 0.05f; }
    // luminous haze
    float h = 1 - exp(-tw * fog); L = mix(L, float3(0.030f, 0.022f, 0.034f) + float3(0.02f, 0.008f, 0.004f) * exp(-sq((o + d * tw).y / 6.0f)), h); tOut = tw; return L;
}
// rain rings on standing water: slope
inline float2 rings(float2 p, float t, float amt) { float2 g = float2(0); for (int k = 0; k < 3; k++) { float cs = 0.34f + 0.11f * float(k); float2 q = p / cs + float(k) * 7.3f; int2 i = int2(floor(q)); for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) { int2 c = i + int2(x, y); float per = 0.9f + 0.8f * hash2i(c + 31 * k); float ph = t / per + hash2i(c * 3 + 7 * k); float slot = floor(ph), a = fract(ph); float3 h = hash3i(c + int2(int(slot) * 13, k), 41); if (h.z > amt) continue; float2 r = (q - float2(c) - 0.15f - 0.7f * h.xy) * cs; float l = length(r); float age = a * per; float rad = 0.20f * sqrt(age + 0.004f) + 0.10f * age; float w = 0.010f + 0.022f * age; float x2 = (l - rad) / w; float am = exp(-x2 * x2 * 0.6f) * exp(-age * 2.6f) * smoothstep(0.0f, 0.02f, age); g += r / max(l, 1e-3f) * sin(x2 * 2.6f) * am * 0.34f; } } return g; }
inline float puddle(float2 p, texture2d<float> W, float blur = 0) { float n = W.sample(sLinR, p / 210.0f + 0.13f, level(0)).r + 0.45f * W.sample(sLinR, p / 64.0f + 0.5f, level(blur > 0 ? max(log2(blur * 16.0f), 0.0f) : 0.0f)).g + 0.16f * W.sample(sLinR, p / 17.0f, level(blur > 0 ? max(log2(blur * 60.0f), 0.0f) : 0.0f)).r; n += 0.34f * exp(-(sq((p.x - 0.15f) / 1.0f) + sq((p.y - 3.5f) / 1.5f))); return smoothstep(0.06f - blur * 0.9f, 0.16f + blur * 0.9f, n); }
// fallen leaves: returns coverage and colour
inline float4 leaves(float2 p, float fw) { float4 o = float4(0); for (int k = 0; k < 2; k++) { float cs = 0.55f; float2 q = p / cs + float(k) * 3.7f; int2 i = int2(floor(q)); float3 h = hash3i(i, 60 + k), g = hash3i(i, 70 + k); if (h.z > 0.30f) continue; float2 r = rot2((q - float2(i) - 0.3f - 0.4f * h.xy) * cs, g.x * TAU) / (0.045f + 0.035f * g.y); float an = atan2(r.y, r.x), l = length(r); float lob = 0.62f + 0.38f * pow(abs(cos(an * 2.5f)), 0.6f) * (0.75f + 0.25f * cos(an)); float cov = 1 - smoothstep(lob - 0.03f - fw * 8, lob + 0.03f + fw * 8, l); if (an > 2.9f || an < -2.9f) cov = max(cov, (1 - smoothstep(0.02f, 0.05f, abs(r.y))) * step(l, 1.5f)); float vein = 1 - 0.35f * (1 - smoothstep(0.0f, 0.06f, abs(fract(an * 2.5f / PI + 0.5f) - 0.5f) * l)); float3 col = mix(hex(0xb5651d), hex(0xc9a227), g.z) * 0.55f * vein; if (cov > o.a) o = float4(col, cov); } return o; }
float3 radiance(Ray r, thread Ctx& c, constant FrameU& U, thread const Res& R) {
    float3 fw = U.cam[3].xyz; float3 o = r.o, d = r.d; float tg = d.y < 0 ? -o.y / d.y : 1e9f; float tm = U.p[4].x + (c.t - U.time.x); float tw; float3 L = world(o, d, R, U, c, tw); float tSeen = tw;
    if (tg < tw) {
        tSeen = tg; float3 p = o + d * tg; float foot = tg * c.pixAngle; float lg = max(log2(foot * 1024 * 2.2f), 0.0f); float4 a1 = R.W.sample(sLinR, p.xz * 2.2f, level(lg)), a2 = R.W.sample(sLinR, p.xz * 0.35f + 0.3f, level(max(lg - 2.6f, 0.0f))); float pd = puddle(p.xz, R.W) * U.p[4].z;
        // zebra crossing bars far down the street and a kerb line
        float agg = a1.b; float3 alb = float3(0.035f, 0.035f, 0.037f) * (0.55f + 0.9f * agg + 0.4f * a2.r); float zb = step(0.5f, fract(p.x / 0.95f)) * step(7.2f, p.z) * step(p.z, 10.2f); float wear = saturate(0.55f + agg * 0.8f + a2.r * 0.6f - 0.25f); alb = mix(alb, float3(0.42f), zb * wear * 0.85f);
        float4 lf = leaves(p.xz, foot); float2 sl = float2(0); float rough; float wet = U.p[4].z; { float e = 0.006f; float lf2 = max(log2(foot * 1024 * 5.5f), 0.0f); float2 q = p.xz * 5.5f; float h0 = R.W.sample(sLinR, q, level(lf2)).b, hx = R.W.sample(sLinR, q + float2(e, 0), level(lf2)).b, hz = R.W.sample(sLinR, q + float2(0, e), level(lf2)).b; sl = -float2(hx - h0, hz - h0) / e * 0.0052f * 4; sl += a2.rg * 0.02f; }
        rough = mix(0.30f, 0.12f, wet * saturate(0.5f + a2.g)); sl *= 1 - pd * 0.985f; rough = mix(rough, 0.012f, pd); if (U.p[4].y > 0) sl += rings(p.xz, tm, U.p[4].y) * pd; sl += float2(gnoise(p.xz * 3 + tm * 0.7f, 3), gnoise(p.xz * 3 - tm * 0.6f, 4)) * 0.004f * pd;
        if (lf.a > 0) { alb = mix(alb, lf.rgb, lf.a); rough = mix(rough, 0.22f, lf.a); sl = mix(sl, a1.rg * 0.12f, lf.a); }
        float3 n = normalize(float3(-sl.x, 1, -sl.y)), v = -d; float3 t1, t2; onb(n, t1, t2); float3 vl = float3(dot(v, t1), dot(v, t2), dot(v, n)); if (vl.z < 0.01f) vl.z = 0.01f; float3 m = sample_vndf(normalize(vl), rough, ld2(c)); float3 h = t1 * m.x + t2 * m.y + n * m.z; float3 rd = reflect(d, h); float F = fresnel_diel(saturate(dot(v, h)), 1.333f); float3 Lr = float3(0); if (rd.y > 0.001f) { float tr; Lr = min(world(p + float3(0, 1e-3f, 0), rd, R, U, c, tr), 3.0f); }
        L = Lr * F;
        // diffuse: one ray towards the lit surroundings
        float3 dd = cos_hemi(float3(0, 1, 0), ld2(c)); float tr2; float3 Ld = world(p + float3(0, 1e-3f, 0), dd, R, U, c, tr2); L += alb * min(Ld, 1.0f) * (1 - F);
        // lamps and headlights on the rough wet surface
        for (int i = 0; i < 24; i++) { float3 bp = R.B[i].p.xyz, bc = R.B[i].c.rgb; float3 l = bp - p; float d2 = dot(l, l); l /= sqrt(d2); float nl = saturate(l.y); float k = 0.010f / d2; if (i < 2) { k *= smoothstep(0.55f, 0.95f, dot(-l, normalize(float3(0.02f, -0.06f, -1)))) * 14; } float3 sp = spec(n, v, l, float3(0.02f), max(rough, 0.16f)); L += bc * k * (alb / PI * nl + min(sp, 12.0f) * (1 - pd)); }
        if (pd > 0.0f) L += float3(0.0015f, 0.0016f, 0.002f) * pd;
    }
    // falling rain: thin streaks lit from behind
    if (U.p[4].y > 0) { for (int k = 0; k < 3; k++) { float z = 2.2f + 2.4f * float(k) + 1.5f * wn1(c); float3 p = o + d * (z / max(dot(d, fw), 0.2f)); float2 q = float2(p.x * (26.0f - 4.0f * float(k)), (p.y + tm * 8.5f) * 1.9f + 0.3f * p.x); int2 ci = int2(floor(q)); float2 f = fract(q); float3 h = hash3i(ci, 90 + k); if (h.z < 0.10f * U.p[4].y) { float s = exp(-sq((f.x - 0.2f - 0.6f * h.x) / 0.06f)) * smoothstep(0.0f, 0.3f, f.y) * smoothstep(1.0f, 0.7f, f.y); L += float3(0.16f, 0.15f, 0.18f) * s * 0.20f; } } }
    return L;
}

// analytic defocused lamps (smooth discs) and their mirror images in standing water
kernel void bokeh(texture2d<float> src [[texture(0)]], texture2d<float, access::write> out [[texture(1)]], texture2d<float> W [[texture(2)]], constant FrameU& U [[buffer(0)]], device const Bulb* B [[buffer(1)]], constant uint4& K [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    float3 L = float3(0); float2 px = float2(g) + 0.5f; float2 sp = (px * U.res.zw * 2 - 1) * float2(1, -1) * float2(U.cam[1].w, U.cam[3].w); float A = U.cam[2].w, Fd = U.cam[0].w, pa = U.misc.w; float3 o = U.cam[0].xyz, fw = U.cam[3].xyz, rt = U.cam[1].xyz, up = U.cam[2].xyz; float3 d = normalize(fw + rt * sp.x + up * sp.y); float tg = d.y < 0 ? -o.y / d.y : 1e9f; float3 gp = o + d * tg; float pd = -1; uint seed = hash_u3(uint3(g, U.tile.w));
    for (uint i = 0; i < K.x; i++) {
        float3 bc = B[i].c.rgb; if (bc.r + bc.g + bc.b <= 0) continue;
        for (int m = 0; m < 2; m++) {
            float3 bp = B[i].p.xyz; if (m) bp.y = -bp.y; float3 q = bp - o; float z = dot(q, fw); if (z < 1.0f) continue; float2 s = float2(dot(q, rt), dot(q, up)) / z; float coc = A * abs(z - Fd) / (z * Fd) + 0.045f / z; float2 e = sp - s; if (m) e.y *= 0.82f; float l = length(e); if (l > coc * 1.02f) continue;
            float a = 1 - smoothstep(coc - pa * 1.6f, coc + pa * 0.2f, l); float2 cen = s / float2(U.cam[1].w, U.cam[3].w); float2 e2 = e / coc + cen * 0.42f * U.misc.x; a *= 1 - smoothstep(1.05f, 1.12f, length(e2)); if (a <= 0) continue; float ring = 0.86f + 0.24f * smoothstep(0.72f, 0.97f, l / coc) + 0.035f * sin(l / coc * 38 + float(i)) ; float occ = 1;
            if (m == 0) { if (tg < z * 0.97f && bp.y < 0.05f) continue; const int NO = 3; int hit = 0; for (int k = 0; k < NO; k++) { float2 ln = disc(sobol2(uint(k) + hash_u(seed) % 64u, i * 77u + 5u)) * A; if (people_block(o + rt * ln.x + up * ln.y, bp, U)) hit++; } occ = 1 - float(hit) / float(NO); }
            else { if (tg > 1e8f || tg > z * 0.98f) continue; if (pd < 0) { float cg = A * abs(tg - Fd) / Fd / max(-d.y, 0.02f) * 0.30f; pd = puddle(gp.xz, W, cg) * U.p[4].z; } if (pd <= 0.01f) continue; float2 rg = rings(gp.xz, U.p[4].x, U.p[4].y); occ = pd * fresnel_diel(saturate(-d.y), 1.333f) * 0.9f * saturate(1 - 2.2f * length(rg)) * (0.72f + 0.28f * gnoise(gp.xz * float2(9, 2.2f) + U.p[4].x * 0.8f, 5)); }
            L += bc * (a * ring * occ * 2.2e-5f / (coc * coc)) * exp(-z * U.p[4].w * 0.7f);
        }
    }
    out.write(float4(src.read(g).rgb + L, 1), g);
}
