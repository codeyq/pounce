// ======================================================================= desert highway with sandstone buttes
// p[8] terrain; p[9]: sand rgb, scrub density; p[10]: rock rgb, strata freq; p[11]: car z, car x, shimmer, time
struct Res { texture2d<float> T, M, V, W, dome, H, aux, sh; texture3d<float> N; texture2d<float> vs; device const float* P; };
#define RES_ARGS texture2d<float> T [[texture(1)]], texture2d<float> M [[texture(2)]], texture2d<float> V [[texture(3)]], texture2d<float> W [[texture(4)]], texture2d<float> dome [[texture(5)]], texture2d<float> H [[texture(6)]], texture2d<float> aux [[texture(7)]], texture2d<float> sh [[texture(8)]], texture3d<float> N [[texture(9)]], texture2d<float> vs [[texture(10)]], device const float* P [[buffer(1)]],
#define RES_INIT {T, M, V, W, dome, H, aux, sh, N, vs, P}
struct Scn { Sky S; CloudU C; Terr T; };
inline float sdBox(float3 p, float3 b, float r) { float3 q = abs(p) - b + r; return length(max(q, 0.0f)) + min(max3(q.x, q.y, q.z), 0.0f) - r; }
inline float road_y(thread const Terr& T, float z) { return terr_hc(T, float2(0, z)); }
// tapered body + cabin + wheels, 4.5 m
inline float car(float3 p, thread int& id) { id = 1; float w = 0.90f - 0.10f * smoothstep(0.5f, 1.4f, p.y); float b = sdBox(float3(p.x, p.y - 0.62f, p.z), float3(0.90f, 0.34f, 2.2f), 0.16f); float c = sdBox(float3(p.x * (0.9f / w), p.y - 1.10f, p.z + 0.25f + 0.25f * (p.y - 1.1f)), float3(0.74f, 0.36f, 1.15f), 0.22f); float d = smin(b, c, 0.10f); if (c < b + 0.03f && p.y > 0.98f) id = 2; for (int i = 0; i < 2; i++) { float3 q = float3(abs(p.x) - 0.78f, p.y - 0.33f, p.z - (i == 0 ? 1.35f : -1.35f)); float wh = max(length(q.yz) - 0.33f, abs(q.x) - 0.11f); if (wh < d) { d = wh; id = 3; } } return d; }
struct PHit { float t; float3 n; int id; float3 q; };
inline bool props(float3 o, float3 d, float tmax, thread const Scn& s, constant FrameU& U, float pix, float rnd, thread PHit& h) {
    h.t = tmax; bool hit = false;
    // telephone poles every 48 m at x = -11 (image right)
    const float X = -11.0f, SP = 48.0f; float tp = (X - o.x) / d.x;
    for (int k = 0; k < 2; k++) { /* pole cylinders near the crossing of the plane */ }
    if (tp > 0.1f && tp < tmax) {
        float3 p = o + d * tp; float g = road_y(s.T, p.z); float px = pix * tp; float zi = round(p.z / SP) * SP; float dz = p.z - zi;
        // crossarm seen edge-on is negligible; pole as a ribbon facing the viewer
        float3 rel = float3(X, 0, zi) - o; float2 dn = normalize(d.xz); float lat = abs(rel.x * dn.y - rel.z * dn.x); float tc = dot(rel.xz, dn) / length(d.xz); float yy = o.y + d.y * tc; float gy = road_y(s.T, zi); float rw = 0.15f - 0.004f * (yy - gy);
        if (tc > 0 && tc < h.t && yy > gy && yy < gy + 9.6f && lat < rw + (rnd - 0.5f) * px) { h.t = tc; h.id = 1; h.q = float3(lat, yy - gy, zi); h.n = normalize(float3(-dn.x, 0, -dn.y) + float3(-dn.y, 0, dn.x) * 0.5f); hit = true; }
        // wires: three parabolas hanging between the poles, in planes x = X + k
        for (int k = -1; k <= 1; k++) { float tw = (X + float(k) * 0.85f - o.x) / d.x; if (tw <= 0 || tw >= h.t) continue; float3 q = o + d * tw; float u = fract(q.z / SP); float gw = mix(road_y(s.T, floor(q.z / SP) * SP), road_y(s.T, (floor(q.z / SP) + 1) * SP), u); float yw = gw + 9.15f - 3.4f * u * (1 - u); float r = 0.016f, pw = pix * tw; float cov = min(2 * r / max(pw, 1e-5f), 1.0f); if (abs(q.y - yw) < max(r, pw * 0.5f) && rnd < cov) { h.t = tw; h.id = 2; h.n = float3(0, 1, 0); hit = true; } }
    }
    // crossarms
    { float zn = round(o.z / SP) * SP; for (int k = 0; k < 10; k++) { float z0 = zn + float(k) * SP; float tz = (z0 - o.z) / d.z; if (tz > 0 && tz < h.t) { float3 p = o + d * tz; float g = road_y(s.T, z0); if (abs(p.x - X) < 1.15f && abs(p.y - g - 9.0f) < 0.075f) { h.t = tz; h.id = 1; h.q = float3(0, p.y - g, z0); h.n = float3(0, 0, -1); hit = true; } } } }
    // car
    float3 cp = float3(U.p[11].y, 0, U.p[11].x); cp.y = road_y(s.T, cp.z); float3 ro = o - cp; float2 b = isphere(ro, d, float3(0, 0.8f, 0), 2.6f); if (b.x < b.y && b.y > 0 && b.x < h.t) { float t = max(b.x, 0.0f); int id; for (int i = 0; i < 50 && t < min(b.y, h.t); i++) { float3 q = ro + d * t; float e = car(float3(q.x, q.y, -q.z), id); if (e < 0.004f) { int k; const float ep = 0.01f; float3 q2 = float3(q.x, q.y, -q.z); float3 n = float3(car(q2 + float3(ep, 0, 0), k) - car(q2 - float3(ep, 0, 0), k), car(q2 + float3(0, ep, 0), k) - car(q2 - float3(0, ep, 0), k), car(q2 + float3(0, 0, ep), k) - car(q2 - float3(0, 0, ep), k)); n.z = -n.z; h.n = normalize(n); h.t = t; h.id = 10 + id; h.q = q2; hit = true; break; } t += max(e * 0.9f, 0.003f); } }
    return hit;
}
inline bool car_shadow(float3 p, float3 sd, thread const Scn& s, constant FrameU& U) { float3 cp = float3(U.p[11].y, 0, U.p[11].x); cp.y = road_y(s.T, cp.z); float2 b = ibox(p - cp, sd, float3(-0.9f, 0.2f, -2.2f), float3(0.9f, 1.4f, 2.2f)); return b.x < b.y && b.y > 0; }
inline bool pole_shadow(float3 p, float3 sd) { const float X = -11.0f, SP = 48.0f; float2 l = normalize(sd.xz); float2 rel = float2(X, round((p.z + (X - p.x) * sd.z / sd.x) / SP) * SP) - p.xz; float lat = abs(rel.x * l.y - rel.y * l.x), al = dot(rel, l); float y = al * sd.y / length(sd.xz); return al > 0 && lat < 0.14f && y < 9.5f; }
struct Bush { float3 c, r; float id; };
inline bool bush_at(int2 c, float cs, thread const Scn& s, constant FrameU& U, texture2d<float> W, thread Bush& b) { float3 h = hash3i(c, 5), k = hash3i(c, 9); float2 q = (float2(c) + 0.15f + 0.7f * h.xy) * cs; if (abs(q.x) < 7.2f) return false; float den = U.p[9].w * saturate(0.55f + 1.2f * W.sample(sLinR, q / 2100.0f, level(0)).r) * smoothstep(7.0f, 11.0f, abs(q.x)); if (h.z > den) return false; float sz = mix(0.35f, 1.0f, k.x * k.x) ; b.r = float3(0.95f + 0.4f * k.y, 0.62f + 0.35f * k.z, 0.95f + 0.3f * k.x) * sz; b.c = float3(q.x, terr_hc(s.T, q) + b.r.y * 0.72f, q.y); b.id = k.y; return true; }
float3 ground(float3 p, float3 d, float t, float foot, thread const Scn& s, constant FrameU& U, thread const Res& R, thread Ctx& c) {
    float3 sd = s.S.A.sun.xyz; float lodA = max(log2(foot / (2 * s.T.dx)), 0.0f); float4 ax = s.T.aux.sample(sLinC, terr_uv(s.T, p.xz), level(lodA)); float e = max(foot, s.T.dx); float3 n0 = normalize(float3(terr_hc(s.T, p.xz - float2(e, 0)) - terr_hc(s.T, p.xz + float2(e, 0)), 2 * e, terr_hc(s.T, p.xz - float2(0, e)) - terr_hc(s.T, p.xz + float2(0, e)))); float steep = 1 - n0.y; float3 n = n0; float3 alb; float rough = 0.9f, f0 = 0.02f, spk = 0;
    float lg = max(log2(foot * 1024.0f * 1.7f), 0.0f); float4 g1 = R.W.sample(sLinR, p.xz * 1.7f, level(lg)), g2 = R.W.sample(sLinR, p.xz * 0.21f + 0.3f, level(max(lg - 3, 0.0f))), g3 = R.W.sample(sLinR, p.xz / 310.0f, level(max(lg - 9, 0.0f)));
    float ax0 = abs(p.x); float edge = 3.75f + 0.10f * g2.r;
    if (ax0 < edge + 1.6f && steep < 0.2f && p.z < 2300.0f) {
        float road = 1 - smoothstep(edge - 0.06f, edge + 0.06f, ax0); // asphalt
        float agg = R.W.sample(sLinR, p.xz * 4.3f, level(max(log2(foot * 1024 * 4.3f), 0.0f))).b; float3 asp = float3(0.088f, 0.087f, 0.086f) * (0.80f + 0.45f * agg + 0.22f * g2.r + 0.25f * g3.r); float wheel = exp(-sq((ax0 - 0.95f) / 0.32f)) + exp(-sq((ax0 - 2.75f) / 0.32f)); asp *= 1 - 0.16f * wheel; asp *= 1 - 0.22f * exp(-sq((ax0 - 1.85f) / 0.22f)); // oil strip
        // tar snakes and transverse cracks
        Worley w = worley(p.xz * float2(0.42f, 0.16f) + 0.35f * float2(g2.r, g2.g), 7); float cr = 1 - smoothstep(0.004f, 0.018f + foot * 0.5f, w.f2 - w.f1); asp = mix(asp, float3(0.026f), cr * 0.85f * smoothstep(0.3f, 0.8f, hash2i(w.id) + 0.2f)); float dust = smoothstep(2.9f, 3.75f, ax0 + 0.35f * g2.g); asp = mix(asp, U.p[9].rgb * 0.75f, dust * 0.45f);
        float fw = max(foot * 0.6f, 0.004f); float wear = saturate(0.62f + 0.9f * agg + 0.45f * g2.r - 0.35f); float yl = saturate((0.065f - abs(ax0 - 0.16f)) / fw + 0.5f) * wear, wl = saturate((0.06f - abs(ax0 - 3.42f)) / fw + 0.5f) * wear; asp = mix(asp, hex(0xc9962b) * 0.75f, yl); asp = mix(asp, float3(0.52f), wl);
        float3 gv = mix(U.p[9].rgb, float3(0.30f, 0.27f, 0.24f), 0.45f) * (0.75f + 0.5f * g1.b); alb = mix(gv, asp, road); rough = mix(0.9f, 0.55f, road); f0 = mix(0.02f, 0.04f, road); spk = road; n = normalize(n0 + float3(g1.r, 0, g1.g) * 0.05f);
    } else {
        // wash plain and talus
        float3 s1 = U.p[9].rgb * (1 + 0.16f * g1.r + 0.22f * g2.r + 0.25f * g3.r); float peb = smoothstep(0.50f, 0.75f, g1.a); s1 = mix(s1, s1 * 0.70f, peb * 0.6f); float gr = smoothstep(0.05f, 0.5f, g3.g + 0.5f * g2.g) * smoothstep(0.12f, 0.03f, steep); s1 = mix(s1, hex(0xa8925a) * 0.62f, gr * 0.55f); n = normalize(n0 + float3(g1.r, 0, g1.g) * 0.16f + float3(g2.r, 0, g2.g) * 0.10f);
        // layered sandstone
        float4 b1 = bump3(R.N, p * float3(1, 0.35f, 1), 70.0f, foot), b2 = bump3(R.N, p.zxy, 16.0f, foot); float rk = smoothstep(0.13f, 0.34f, steep); float st = p.y * U.p[10].w + 0.9f * g3.r + 0.5f * b1.w; float band = R.W.sample(sLinR, float2(st * 0.11f, 0.37f), level(max(log2(foot * U.p[10].w * 0.11f * 1024), 0.0f))).r; float band2 = R.W.sample(sLinR, float2(st * 0.43f, 0.71f), level(max(log2(foot * U.p[10].w * 0.43f * 1024), 0.0f))).g; float3 rc = U.p[10].rgb * (1 + 0.55f * band + 0.35f * band2 + 0.55f * b1.w + 0.35f * b2.w); rc = mix(rc, rc * float3(0.62f, 0.55f, 0.52f), saturate(band2 * 1.2f)); rc = mix(rc, float3(luma(rc)) * float3(1.12f, 1.0f, 0.86f), 0.22f + 0.25f * saturate(band)); rc = mix(rc, float3(0.07f, 0.05f, 0.045f), saturate(-b1.w * 1.3f - 0.08f) * smoothstep(0.35f, 0.6f, steep)); alb = mix(s1, max(rc, 0.02f), rk); float3 gd = b1.xyz * 0.22f + b2.zxy * 0.18f; n = normalize(mix(n, n0 - (gd - n0 * dot(gd, n0)), rk));
        // far scrub cover
        float far = smoothstep(120.0f, 420.0f, t) * (1 - rk); float tx = R.W.sample(sLinR, p.xz / 60.0f, level(max(log2(foot * 1024 / 60), 0.0f))).b; alb = mix(alb, hex(0x6d6a45) * 0.6f, far * U.p[9].w * smoothstep(0.55f, 0.25f, tx) * 0.75f);
    }
    float3 L = sd, v = -d; float sun = terr_sun(s.T, p, lodA); float3 cp = p + n0 * 0.02f; if (t < 1200 && sun > 0) { if (car_shadow(cp, sd, s, U)) sun = 0; if (t < 500 && pole_shadow(cp, sd)) sun *= 0.05f; }
    // bush shadows
    if (t < 140 && sun > 0 && ax0 > 4) { float2 dir = normalize(sd.xz); float cot = length(sd.xz) / max(sd.y, 0.05f); for (int k = 0; k < 3; k++) { float2 q = p.xz + dir * min(cot * 0.55f, 4.5f) * (float(k) * 0.5f); int2 cc = int2(floor(q / 3.6f)); for (int m = 0; m < 1; m++) { Bush b; if (bush_at(cc, 3.6f, s, U, R.W, b)) { float3 oo = (cp - b.c) / b.r, dd = sd / b.r; float A = dot(dd, dd), B = dot(oo, dd), C = dot(oo, oo) - 1, D = B * B - A * C; if (D > 0) { float ch = 2 * sqrt(D) / A; if (-B / A > 0) sun *= exp(-ch * 2.2f); } } } } }
    float3 E = sun_irr(s.S, s.S.A.b.x + p.y * 1e-3f); float nl = saturate(dot(n, L)); float3 amb = sky(s.S, normalize(float3(n.x * 0.5f, 1, n.z * 0.5f))) * ax.r; float3 col = alb / PI * E * nl * sun + alb * amb + alb * U.p[9].rgb * E * sd.y * (1 - ax.r * 0.8f) * 0.10f; col += spec(n, v, L, float3(f0), rough * rough) * E * sun;
    // grazing sky reflection on asphalt, hot-road mirage far away
    float gz = saturate(-d.y); if (spk > 0) { float F = fresnel_diel(gz, 1.45f) * 0.16f; float3 rd = reflect(d, normalize(n0)); rd.y = abs(rd.y); col = mix(col, sky(s.S, rd), F * spk); }
    float mir = smoothstep(0.010f, 0.0035f, gz) * smoothstep(120.0f, 350.0f, t) * smoothstep(6.0f, 3.0f, ax0) * U.p[11].z * step(d.y, 0.0f) * step(p.z, 2300.0f) * step(steep, 0.1f); if (mir > 0) { float wv = gnoise(float2(p.x * 0.6f, U.p[11].w * 1.7f + t * 0.02f), 3); col = mix(col, sky(s.S, normalize(float3(d.x, 0.02f + 0.01f * wv, d.z))) * 0.95f, saturate(mir * (0.75f + 0.5f * wv))); }
    return col;
}
float3 radiance(Ray r, thread Ctx& c, constant FrameU& U, thread const Res& R) {
    Scn s; s.S.T = R.T; s.S.M = R.M; s.S.V = R.V; s.S.A = atmos_u(U); s.C = cloud_u(U); s.T = terr_init(R.H, R.aux, R.sh, R.P, U.p[8]); float3 o = r.o, d = r.d; float3 sd = s.S.A.sun.xyz;
    // heat shimmer close to the horizon
    if (U.p[11].z > 0) { float sh = exp(-sq(d.y / 0.011f)) * U.p[11].z; float tm = U.p[11].w + c.t - U.time.x; float2 q = float2(d.x / d.z * 260.0f, d.y * 700.0f - tm * 2.6f); d.y += sh * 0.00042f * (gnoise(q, 1) + 0.5f * gnoise(q * 2.3f + 5, 2)); d.x += sh * 0.00022f * gnoise(q * 1.4f + 9, 4); d = normalize(d); }
    float tg; bool hit = terr_trace(s.T, o, d, 0.2f, 40000.0f, 0, 240, tg); float t = hit ? tg : 1e6f; if (hit && tg < 400) { for (int i = 0; i < 3; i++) { float3 p = o + d * tg; float e = p.y - terr_hc(s.T, p.xz); tg += e / max(-d.y + 0.02f, 0.02f) * 0.7f; } t = tg; }
    float3 L; PHit ph; float3 T = float3(1); float3 acc = float3(0); bool isSky = false;
    bool pr = props(o, d, t, s, U, c.pixAngle, wn1(c), ph); if (pr) t = ph.t;
    // scrub in front
    if (t > 2 && d.y < 0.25f) {
        const float cs = 3.6f; float tb = min(t, 260.0f); if (d.y < -0.001f) tb = min(tb, t); float2 go = o.xz / cs, gd = d.xz / cs; float tt = o.y > road_y(s.T, o.z) + 2.2f && d.y < 0 ? max((o.y - road_y(s.T, o.z) - 6.0f) / max(-d.y, 1e-3f) * 0.0f, 0.5f) : 0.5f; int2 ci = int2(floor(go + gd * tt)); float2 st = step(0.0f, gd); float2 tm = (float2(ci) + st - go) / gd, td = abs(1 / gd); int2 sg = int2(sign(gd)); float3 sunE = sun_irr(s.S, s.S.A.b.x); float3 amb = sky(s.S, float3(0, 1, 0)) * 0.85f; float tr = 1;
        for (int i = 0; i < 90 && tt < tb && tr > 0.03f; i++) { float tn = min(tm.x, tm.y); float y0 = o.y + d.y * tt; float2 cc = (float2(ci) + 0.5f) * cs; float gy = terr_h(s.T, cc, 1); if (min(y0, o.y + d.y * tn) < gy + 1.9f && abs(cc.x) > 5) { Bush b; if (bush_at(ci, cs, s, U, R.W, b)) { float dist = length(b.c - o); float ext = 5.0f; float3 alb = mix(hex(0x6f7050), hex(0x8f8a5c), b.id) * 0.75f; Fol f = foliage(o, d, t, b.c, b.r, b.id, R.N, 0.10f, ext, alb, sunE, sd, amb, wn1(c), dist < 60 ? 12 : 6); acc += tr * f.L; tr *= f.T; } } if (tm.x < tm.y) { tt = tm.x; tm.x += td.x; ci.x += sg.x; } else { tt = tm.y; tm.y += td.y; ci.y += sg.y; } }
        T *= tr;
    }
    if (pr) { float3 E = sun_irr(s.S, s.S.A.b.x); float3 p = o + d * t; float sun = terr_sun(s.T, p, 0); float3 amb = sky(s.S, normalize(float3(ph.n.x * 0.6f, 0.9f, ph.n.z * 0.6f))); if (ph.id == 1) { float3 alb = hex(0x5d4a3a) * (0.7f + 0.3f * gnoise(float2(ph.q.x * 30, ph.q.y * 2))); L = alb / PI * E * saturate(dot(ph.n, sd)) * sun + alb * amb; } else if (ph.id == 2) L = float3(0.02f) * E * 0.2f + amb * 0.05f; else { int k = ph.id - 10; float3 rd = reflect(d, ph.n); float F = fresnel_diel(saturate(dot(-d, ph.n)), 1.5f); float3 env = rd.y > 0 ? sky(s.S, rd) : U.p[9].rgb * (E * sd.y / PI + sky(s.S, float3(0, 1, 0))); float3 alb = k == 1 ? hex(0x8e1f1a) * 0.7f : k == 2 ? float3(0.015f) : float3(0.02f); L = alb / PI * E * saturate(dot(ph.n, sd)) * sun + alb * amb + env * F * (k == 3 ? 0.2f : 1.0f); if (k < 3) L += spec(ph.n, -d, sd, float3(0.04f), 0.02f) * E * sun; float3 q = ph.q; if (q.z > 2.0f && abs(abs(q.x) - 0.62f) < 0.16f && abs(q.y - 0.68f) < 0.07f) L = float3(1.0f, 0.95f, 0.85f) * 14.0f; } }
    else if (hit) L = ground(o + d * t, d, t, t * c.pixAngle, s, U, R, c);
    else { float tr; L = view_sky(U, R.vs, d, tr) + sun_disc(s.S, d, s.S.A.b.x) * tr; isSky = true; }
    if (!isSky) { Air a = aerial(s.S, o, d, t, 1, ld1(c), 5); L = L * a.T + a.L; }
    return L * T + acc;
}
