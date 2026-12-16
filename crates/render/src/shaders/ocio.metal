// ---- the steps of a transform of OpenColorIO (pn_color::ocio::Chain::code): how many, then for each its number, how many floats follow, those floats.
// `A`: rows of ACES 2.0 where one of the steps is its output transform, `u` what it reads beside them.
inline float oc_mon(float x, constant float* k) { // forward, gamma, offset, break, slope, mirror
    if (k[5] > 0 && x < 0) { float y = -x; y = k[0] > 0 ? (y >= k[3] ? pow((y + k[2]) / (1 + k[2]), k[1]) : y * k[4]) : (y >= k[3] * k[4] ? (1 + k[2]) * pow(y, 1 / k[1]) - k[2] : y / k[4]); return -y; }
    return k[0] > 0 ? (x >= k[3] ? pow(max(x + k[2], 0.0f) / (1 + k[2]), k[1]) : x * k[4]) : (x >= k[3] * k[4] ? (1 + k[2]) * pow(max(x, 0.0f), 1 / k[1]) - k[2] : x / k[4]);
}
inline float oc_curve(float x, constant float* k) {
    switch (int(k[0])) {
    case 0: return k[1] > 0 ? log2(max(x, 1.17549435e-38f)) / k[2] : exp2(x * k[2]);
    case 1: return x <= k[5] ? k[7] + k[6] * (x - k[5]) : k[1] * log2(max(k[3] * x + k[4], 1.17549435e-38f)) + k[2];
    case 2: return x <= k[7] ? k[5] + (x - k[7]) / k[6] : (exp2((x - k[2]) / k[1]) - k[4]) / k[3];
    case 3: return k[2] == 0 ? pow(max(x, 0.0f), k[1]) : k[2] == 1 ? copysign(pow(abs(x), k[1]), x) : x <= 0 ? x : pow(x, k[1]);
    default: return oc_mon(x, k + 1);
    }
}
inline float oc_spline(float x, constant float* k, uint n, bool back) { // end, value and slope there; knot, A, B, C of each piece
    constant float* p = k + 3; constant float* l = p + 4 * (n - 1);
    if (!back) {
        if (x <= p[0]) return (x - p[0]) * p[2] + p[3];
        if (x >= k[0]) return (x - k[0]) * k[2] + k[1];
        uint a = 0, b = n; while (b - a > 1) { uint m = (a + b) / 2; if (p[4 * m] <= x) a = m; else b = m; }
        constant float* q = p + 4 * a; float t = x - q[0]; return (q[1] * t + q[2]) * t + q[3];
    }
    if (x <= p[3]) return abs(p[2]) < 1e-5f ? p[0] : (x - p[3]) / p[2] + p[0];
    if (x >= k[1]) return abs(k[2]) < 1e-5f ? k[0] : (x - k[1]) / k[2] + k[0];
    constant float* q = l; while (q > p && q[3] > x) q -= 4;
    float c = q[3] - x, d = sqrt(max(q[2] * q[2] - 4 * q[1] * c, 0.0f)); return q[0] - 2 * c / (d + q[2]);
}
inline float oc_table(constant float* t, uint n, float x, uint c) { float p = clamp(x, 0.0f, 1.0f) * float(n - 1); uint i = min(uint(p), n > 1 ? n - 2 : 0u); return mix(t[i * 3 + c], t[min(i + 1, n - 1) * 3 + c], p - float(i)); }
inline float oc_place(constant float* t, uint n, float y, uint c) {
    bool up = t[(n - 1) * 3 + c] >= t[c]; uint a = 0, b = n - 1; while (b - a > 1) { uint k = (a + b) / 2; if ((t[k * 3 + c] <= y) == up) a = k; else b = k; }
    float p = t[a * 3 + c], q = t[b * 3 + c]; return (float(a) + (p == q ? 0.0f : clamp((y - p) / (q - p), 0.0f, 1.0f))) / float(n - 1);
}
inline float oc_halves(constant float* t, float x, uint c) {
    float v = clamp(x, -65504.0f, 65504.0f); uint f = as_type<uint>(v), s = f >> 16 & 0x8000; int e = int(f >> 23 & 0xff) - 127; uint m = f & 0x7fffff;
    uint h = e >= -14 ? s | uint(e + 15) << 10 | m >> 13 : e >= -25 ? s | (0x800000 | m) >> uint(-e - 1) : s, up = (h & 0x7fff) < 0x7bff ? h + 1 : h;
    float a = float(as_type<half>(ushort(h))), b = float(as_type<half>(ushort(up))); return mix(t[h * 3 + c], t[up * 3 + c], a == b ? 0.0f : clamp((v - a) / (b - a), 0.0f, 1.0f));
}
inline float3 oc_cube(constant float* t, uint n, float3 p, bool tetra) {
    p = clamp(p, 0.0f, 1.0f) * float(n - 1); uint3 i = min(uint3(p), uint3(n - 2)); float3 f = p - float3(i);
    #define OC_AT(r, g, b) float3(t[(((i.z + b) * n + i.y + g) * n + i.x + r) * 3], t[(((i.z + b) * n + i.y + g) * n + i.x + r) * 3 + 1], t[(((i.z + b) * n + i.y + g) * n + i.x + r) * 3 + 2])
    if (!tetra) return mix(mix(mix(OC_AT(0, 0, 0), OC_AT(1, 0, 0), f.x), mix(OC_AT(0, 1, 0), OC_AT(1, 1, 0), f.x), f.y), mix(mix(OC_AT(0, 0, 1), OC_AT(1, 0, 1), f.x), mix(OC_AT(0, 1, 1), OC_AT(1, 1, 1), f.x), f.y), f.z);
    float3 a = OC_AT(0, 0, 0), d = OC_AT(1, 1, 1);
    if (f.x >= f.y) {
        if (f.y >= f.z) { float3 b = OC_AT(1, 0, 0), c = OC_AT(1, 1, 0); return a + (b - a) * f.x + (c - b) * f.y + (d - c) * f.z; }
        if (f.x >= f.z) { float3 b = OC_AT(1, 0, 0), c = OC_AT(1, 0, 1); return a + (b - a) * f.x + (c - b) * f.z + (d - c) * f.y; }
        float3 b = OC_AT(0, 0, 1), c = OC_AT(1, 0, 1); return a + (b - a) * f.z + (c - b) * f.x + (d - c) * f.y;
    }
    if (f.x >= f.z) { float3 b = OC_AT(0, 1, 0), c = OC_AT(1, 1, 0); return a + (b - a) * f.y + (c - b) * f.x + (d - c) * f.z; }
    if (f.y >= f.z) { float3 b = OC_AT(0, 1, 0), c = OC_AT(0, 1, 1); return a + (b - a) * f.y + (c - b) * f.z + (d - c) * f.x; }
    float3 b = OC_AT(0, 0, 1), c = OC_AT(0, 1, 1); return a + (b - a) * f.z + (c - b) * f.y + (d - c) * f.x;
    #undef OC_AT
}
inline float oc_hue_weight(float3 v, float width) {
    float y = 1.7320508f * (v.g - v.b), x = 2 * v.r - v.g - v.b, k = (x == 0 && y == 0 ? 0.0f : atan2(y, x)) * width + 2; // (a grey has no hue)
    int j = int(trunc(k)); float t = k - float(j);
    if (k < 0) return 0;
    switch (j) { case 0: return 0.25f * t * t * t; case 1: return ((-0.75f * t + 0.75f) * t + 0.75f) * t + 0.25f; case 2: return (0.75f * t - 1.5f) * t * t + 1; case 3: return ((-0.25f * t + 0.75f) * t - 0.75f) * t + 0.25f; default: return 0; }
}
inline float oc_sat_weight(float3 v) { float hi = max3(v.r, v.g, v.b), lo = min3(v.r, v.g, v.b); return (max(hi, 1e-10f) - max(lo, 1e-10f)) / max(hi, 1e-2f); }
inline float oc_luv_l(float y) { return y <= 0.008856451679f ? 9.0329629629629608f * y : 1.16f * pow(y, 1.0f / 3.0f) - 0.16f; }
inline float3 oc_fixed(float3 v, constant float* k) {
    bool back = k[0] > 0; constant float* p = k + 2;
    switch (int(k[1])) {
    case 0: { // the red modifier: width, 1 - scale, the hue is kept
        float f = oc_hue_weight(v, p[0]); if (f <= 0) return v; float to;
        if (back) { float lo = min(v.g, v.b), a = f * p[1] - 1, q = v.r - f * (0.03f + lo) * p[1], c = f * 0.03f * lo * p[1]; to = (-q - sqrt(max(q * q - 4 * a * c, 0.0f))) / (2 * a); }
        else to = v.r + f * oc_sat_weight(v) * (0.03f - v.r) * p[1];
        if (p[2] == 0) return float3(to, v.gb);
        return v.g >= v.b ? float3(to, (v.g - v.b) / max(v.r - v.b, 1e-10f) * (to - v.b) + v.b, v.b) : float3(to, v.g, (v.b - v.g) / max(v.r - v.g, 1e-10f) * (to - v.g) + v.g);
    }
    case 1: { // glow: gain, middle
        float yc = (v.r + v.g + v.b + 1.75f * sqrt(max(v.b * (v.b - v.g) + v.g * (v.g - v.r) + v.r * (v.r - v.b), 0.0f))) / 3, x = (oc_sat_weight(v) - 0.4f) * 5, s = x < 0 ? -1 : 1, t = max(0.0f, 1 - 0.5f * s * x), g = p[0] * (1 + s * (1 - t * t)) * 0.5f, m = p[1], by;
        if (yc >= m * 2) by = 0; else if (back) by = yc <= (1 + g) * m * 2 / 3 ? -g / (1 + g) : g * (m / yc - 0.5f) / (g * 0.5f - 1); else by = yc <= m * 2 / 3 ? g : g * (m / yc - 0.5f);
        return v * (1 + by);
    }
    case 2: { float y = dot(v, float3(p[2], p[3], p[4])); return v * pow(max(p[1] > 1e-9f ? abs(y) : y, p[1]), p[0]); } // power - 1, least, weights
    case 3: { // power, thresholds, scales
        float a = max3(v.r, v.g, v.b); if (a == 0) return 0;
        for (uint i = 0; i < 3; i++) { float t = p[1 + i], s = p[4 + i], d = (a - v[i]) / abs(a); if (d < t || (back && d >= t + s)) continue; float n = (d - t) / s, q = pow(n, p[0]), c = back ? t + s * pow(-(q / (q - 1)), 1 / p[0]) : t + s * n / pow(1 + q, 1 / p[0]); v[i] = a - c * abs(a); }
        return v;
    }
    case 4: {
        if (!back) {
            float hi = max3(v.r, v.g, v.b), lo = min3(v.r, v.g, v.b), d = hi - lo, h = 0, s = 0;
            if (hi != lo) { if (hi != 0) s = d / hi; h = v.r == hi ? (v.g - v.b) / d : v.g == hi ? 2 + (v.b - v.r) / d : 4 + (v.r - v.g) / d; if (h < 0) h += 6; h /= 6; }
            float y = hi; if (lo < 0) y += lo; if (-lo > hi) s = (hi - lo) / -lo; return float3(h, s, y);
        }
        float h = (v.x - floor(v.x)) * 6, s = clamp(v.y, 0.0f, 1.999f), y = v.z, hi = y, lo = y * (1 - s); float3 c = clamp(float3(abs(h - 3) - 1, 2 - abs(h - 2), 2 - abs(h - 4)), 0.0f, 1.0f);
        if (s > 1) { lo = y * (1 - s) / (2 - s); hi = y - lo; } if (y < 0) { lo = y / (2 - s); hi = y - lo; } return c * (hi - lo) + lo;
    }
    case 5: if (!back) { float d = v.x + v.y + v.z; d = d == 0 ? 0 : 1 / d; return float3(v.x * d, v.y * d, v.y); } else { float d = v.y == 0 ? 0 : 1 / v.y; return float3(v.z * v.x * d, v.z, v.z * (1 - v.x - v.y) * d); }
    case 6: if (!back) { float d = v.x + 15 * v.y + 3 * v.z; d = d == 0 ? 0 : 1 / d; return float3(4 * v.x * d, 9 * v.y * d, v.y); } else { float d = v.y == 0 ? 0 : 1 / v.y; return float3(2.25f * v.z * v.x * d, v.z, v.z / 12 * (36 - 9 * v.x - 60 * v.y) * d); }
    case 7:
        if (!back) { float d = v.x + 15 * v.y + 3 * v.z; d = d == 0 ? 0 : 1 / d; float l = oc_luv_l(v.y); return float3(l, 13 * l * (4 * v.x * d - 0.19783001f), 13 * l * (9 * v.y * d - 0.46831999f)); }
        else { float d = v.x == 0 ? 0 : 0.076923077f / v.x, a = v.y * d + 0.19783001f, b = v.z * d + 0.46831999f, t = (v.x + 0.16f) * 0.86206896f, y = v.x <= 0.08f ? 0.11070564598794539f * v.x : t * t * t; d = b == 0 ? 0 : 0.25f / b; return float3(9 * y * a * d, y, y * (12 - 3 * a - 20 * b) * d); }
    case 8: { float3 s = select(float3(1), float3(-1), v < 0); return back ? s * pq_to_nits(abs(v)) / 100 : s * nits_to_pq(abs(v) * 100); }
    case 9: { // mirror and break on the side that comes in; power, scale, offset; log2 of the base, log slope and offset, lin slope and offset
        float3 s = select(float3(1), float3(-1), v < p[0]), e = abs(v - p[0]) + p[0], lo, hi;
        if (back) { lo = pow(max(e / p[3], 0.0f), 1 / p[2]) - p[4]; hi = (exp2((e - p[7]) / p[6] * p[5]) - p[9]) / p[8]; } else { lo = p[3] * pow(max(e + p[4], 0.0f), p[2]); hi = p[6] * log2(p[8] * e + p[9]) / p[5] + p[7]; }
        return s * select(hi, lo, e < p[1]);
    }
    case 10: { // two breaks, log2 of the base, two logarithms, a line
        float3 a, b, l; if (back) { a = (exp2((v - p[4]) / p[3] * p[2]) - p[6]) / p[5]; b = (exp2((v - p[8]) / p[7] * p[2]) - p[10]) / p[9]; l = (v - p[12]) / p[11]; } else { a = p[3] * log2(p[5] * v + p[6]) / p[2] + p[4]; b = p[7] * log2(p[9] * v + p[10]) / p[2] + p[8]; l = p[11] * v + p[12]; }
        return select(select(l, b, v >= p[1]), a, v <= p[0]);
    }
    default: { float3 t = (-v + 1) / 0.5f; float y0 = -p[0], a = y0 + 0.5f + 0.5f, b = 2 * (-0.5f - y0) - 0.5f; return select(select(-((t * a + b) * t + y0), v, t > 1), -(t * b + y0), t < 0); }
    }
}
inline float oc_piece(float x, constant float* q) { // its kind, then where, A, B, C of a parabola, or p, e, a, b, s, o of the root of one
    if (q[0] == 0) { float t = x - q[1]; return (q[2] * t + q[3]) * t + q[4]; }
    float c = q[2] - q[1] * x, d = sqrt(max(q[4] * q[4] - 4 * q[3] * c, 0.0f)); return q[5] * (-2 * c) / (d + q[4]) + q[6];
}
inline float3 ocio_run(constant float* P, constant DrtU& u, constant float* A, float3 v) {
    v = light_held(v, 1e15f); // (some of these steps square it)
    uint n = uint(P[0]); constant float* k = P + 1;
    for (uint i = 0; i < n; i++) {
        uint len = uint(k[1]); constant float* w = k + 2;
        switch (int(k[0])) {
        case 1: v = float3(dot(v, float3(w[0], w[1], w[2])) + w[3], dot(v, float3(w[4], w[5], w[6])) + w[7], dot(v, float3(w[8], w[9], w[10])) + w[11]); break;
        case 2: v = min(max(v * w[0] + w[1], w[2]), w[3]); break;
        case 3: v = float3(oc_curve(v.x, w), oc_curve(v.y, w + 8), oc_curve(v.z, w + 16)); break;
        case 4: {
            uint m = uint(w[0]); constant float* t = w + 8; float3 a(w[2], w[3], w[4]), b(w[5], w[6], w[7]);
            if (w[1] == 1) v = float3(oc_halves(t, v.x, 0), oc_halves(t, v.y, 1), oc_halves(t, v.z, 2));
            else if (w[1] == 3) v = oc_halves_back(w + 8, v);
            else if (w[1] == 2) v = a + (b - a) * float3(oc_place(t, m, v.x, 0), oc_place(t, m, v.y, 1), oc_place(t, m, v.z, 2));
            else { float3 x = (v - a) / (b - a); v = float3(oc_table(t, m, x.x, 0), oc_table(t, m, x.y, 1), oc_table(t, m, x.z, 2)); }
            break;
        }
        case 5: { float3 a(w[2], w[3], w[4]), b(w[5], w[6], w[7]); v = oc_cube(w + 8, uint(w[0]), (v - a) / (b - a), w[1] > 0); break; }
        case 6: {
            float3 s(w[0], w[1], w[2]), o(w[3], w[4], w[5]), p(w[6], w[7], w[8]); bool held = w[10] > 0; const float3 L(0.2126f, 0.7152f, 0.0722f);
            if (w[11] > 0) { if (held) v = saturate(v); float y = dot(v, L); v = y + (v - y) / w[9]; if (held) v = saturate(v); v = select(v, pow(max(v, 0.0f), 1 / p), v >= 0); v = (v - o) / s; if (held) v = saturate(v); }
            else { v = v * s + o; if (held) v = saturate(v); v = select(v, pow(max(v, 0.0f), p), v >= 0); float y = dot(v, L); v = y + w[9] * (v - y); if (held) v = saturate(v); }
            break;
        }
        case 7: {
            bool back = w[0] > 0; constant float* c[4]; uint m[4]; constant float* q = w + 1;
            for (uint j = 0; j < 4; j++) { m[j] = uint(q[0]); c[j] = q + 1; q += m[j] ? 4 + 4 * m[j] : 1; }
            for (uint j = 0; j < 3; j++) { if (back && m[3]) v[j] = oc_spline(v[j], c[3], m[3], true); if (m[j]) v[j] = oc_spline(v[j], c[j], m[j], back); if (!back && m[3]) v[j] = oc_spline(v[j], c[3], m[3], false); }
            break;
        }
        case 8: v = oc_fixed(v, w); break;
        case 9: { float peak = A[13]; v = u.mode == 5 ? aces2_unrender(u, A, saturate(v / peak)) : aces2_render(u, A, v) * peak; break; }
        case 11: v = oc_hue(v, w); break;
        case 10: { // of each channel: how many pieces, then of each where it begins and what it is
            constant float* q = w;
            for (uint j = 0; j < 3; j++) {
                uint m = uint(q[0]); constant float* p = q + 1;
                if (m) { uint a = 0; for (uint i = 1; i < m; i++) if (p[8 * i] <= v[j]) a = i; v[j] = oc_piece(v[j], p + 8 * a + 1); }
                q = p + 8 * m;
            }
            break;
        }
        }
        k = w + len;
    }
    return v;
}
