// ======================================================================= steps of OpenColorIO that pn_color::ocio::Chain::code writes (ops.rs `code`)
// What `ocio_run` takes of them: step 4 of kind 3 is `oc_halves_back(w + 8, v)`, step 11 is `oc_hue(v, w)`.

// ---- the way back of a table over every half float (Op::HalfBack): of each channel its sign (-1 where it falls), the value at +0 where its halves part, the
// first and last entries searched of zero and above and of below zero; then the table as it is searched (OpenColorIO 2.5.0, Lut1DOpCPU.cpp: FindLutInvHalf).
inline float oc_half_find(constant float* t, uint c, uint a, uint b, float flip, float y) {
    float cv = min(max(y * flip, t[a * 3 + c]), t[b * 3 + c]);
    uint i = a, n = b - a; // the first not below it (std::lower_bound), less one
    while (n > 0) { uint h = n / 2; if (t[(i + h) * 3 + c] < cv) { i += h + 1; n -= h + 1; } else n = h; }
    if (i > a) i--;
    uint j = i < b ? i + 1 : i; float p = t[i * 3 + c], q = t[j * 3 + c], d = q > p ? (cv - p) / (q - p) : 0.0f;
    float x0 = float(as_type<half>(ushort(i))), x1 = float(as_type<half>(ushort(i + 1)));
    return x0 + d * (x1 - x0);
}
inline float3 oc_halves_back(constant float* p, float3 v) {
    constant float* t = p + 18; float3 o;
    for (uint c = 0; c < 3; c++) { constant float* k = p + 6 * c; o[c] = (k[0] > 0) == (v[c] >= k[1]) ? oc_half_find(t, c, uint(k[2]), uint(k[3]), k[0], v[c]) : oc_half_find(t, c, uint(k[4]), uint(k[5]), -k[0], v[c]); }
    return o;
}

// ---- GradingHueCurveTransform (Op::Hue): the way back, the style (0 log, 1 linear, 2 video), hue-saturation-luma; then its eight curves (hue-hue, hue-sat,
// hue-lum, lum-sat, sat-sat, lum-lum, sat-lum, hue-fx), each as step 7 writes a spline: pieces; the end, its value and slope; knot, A, B, C of each.
// OpenColorIO 2.5.0: GradingHueCurveOpCPU.cpp, FixedFunctionOpCPU.cpp (applyRGBToHSY, applyHSYToRGB), GradingBSplineCurve.cpp (evalCurve, evalCurveRev,
// evalCurveRevHue); the same as ops.rs `Hue::apply`.
inline float oc_hc_at(constant float* c, float x, float none) {
    uint n = uint(c[0]); if (n == 0) return none; constant float* k = c + 1; constant float* p = k + 3;
    if (x <= p[0]) return (x - p[0]) * p[2] + p[3];
    if (x >= k[0]) return (x - k[0]) * k[2] + k[1];
    uint i = 0; while (i + 1 < n && p[4 * (i + 1)] <= x) i++;
    constant float* q = p + 4 * i; float t = x - q[0]; return (q[1] * t + q[2]) * t + q[3];
}
inline float oc_hc_back(constant float* c, float y) {
    uint n = uint(c[0]); if (n == 0) return y; constant float* k = c + 1; constant float* p = k + 3;
    if (y <= p[3]) return abs(p[2]) < 1e-5f ? p[0] : (y - p[3]) / p[2] + p[0];
    if (y >= k[1]) return abs(k[2]) < 1e-5f ? k[0] : (y - k[1]) / k[2] + k[0];
    uint i = n - 1; while (i > 0 && p[4 * i + 3] > y) i--;
    constant float* q = p + 4 * i; float e = q[3] - y, d = sqrt(max(q[2] * q[2] - 4 * q[1] * e, 0.0f)); return q[0] - 2 * e / (d + q[2]);
}
inline float oc_hc_round(constant float* c, float y, bool fx) { // hue-hue, or hue-fx (what it gives is added to the hue), brought round into its range
    uint n = uint(c[0]); if (n == 0) return y; constant float* k = c + 1; constant float* p = k + 3;
    float lo = p[3] + (fx ? p[0] : 0.0f), hi = k[1] + (fx ? k[0] : 0.0f);
    if (y < lo) y += ceil(lo - y); else if (y > hi) y -= ceil(y - hi);
    uint i = 0; while (i + 1 < n && !(y < p[4 * (i + 1) + 3] + (fx ? p[4 * (i + 1)] : 0.0f))) i++;
    constant float* q = p + 4 * i; float b = q[2] + (fx ? 1.0f : 0.0f), e = q[3] + (fx ? q[0] : 0.0f) - y;
    return q[0] - 2 * e / (sqrt(max(b * b - 4 * q[1] * e, 0.0f)) + b);
}
inline float3 oc_rgb_hsy(float3 v, int style) {
    float lo = min3(v.r, v.g, v.b), hi = max3(v.r, v.g, v.b), y = dot(v, float3(0.2126f, 0.7152f, 0.0722f)), dist = abs(v.r - y) + abs(v.g - y) + abs(v.b - y), s;
    if (style == 1) { float high = dist / max(0.07f * dist + 1e-6f, 0.15f + v.r + v.g + v.b), low = dist * 5, a = clamp((y - 0.001f) / 0.009f, 0.0f, 1.0f); s = (low + a * (high - low)) * 1.4f; }
    else s = dist * (style == 0 ? 4.0f : 1.25f);
    float h = 0; if (lo != hi) { float d = hi - lo; h = (v.r == hi ? 1 + (v.g - v.b) / d : v.g == hi ? 3 + (v.b - v.r) / d : 5 + (v.r - v.g) / d) * (1.0f / 6.0f); }
    return float3(h, s, y);
}
inline float3 oc_hsy_rgb(float3 v, int style) {
    float h = v.x - 1.0f / 6.0f, s = v.y, y = v.z; if (y < 0) h += 0.5f; h = (h - floor(h)) * 6;
    float3 c = clamp(float3(abs(h - 3) - 1, 2 - abs(h - 2), 2 - abs(h - 4)), 0.0f, 1.0f); c *= y / dot(c, float3(0.2126f, 0.7152f, 0.0722f));
    float dist = abs(c.r - y) + abs(c.g - y) + abs(c.b - y), g;
    if (style == 1) {
        float sum = c.r + c.g + c.b, k = 0.15f; s /= 1.4f;
        float s1 = min(s * (k + 3 * y) / max(-s * sum + s * 3 * y + dist, 1e-6f), 50.0f), s0 = s / max(dist * 5, 1e-10f), a = clamp((y - 0.001f) / 0.009f, 0.0f, 1.0f);
        if (a == 1) g = s1; else if (a == 0) g = s0;
        else { float qa = dist * 5 * (1 - a) * (sum - 3 * y), qb = dist * 5 * (1 - a) * (k + 3 * y) + dist * a - s * (sum - 3 * y), qc = -s * (k + 3 * y), d = sqrt(qb * qb - 4 * qa * qc); g = 2 * qc / (-d - qb); if (!(g >= 0)) g = 2 * qc / (-d - qb + 2 * d); }
    } else g = s / max(dist * (style == 0 ? 4.0f : 1.25f), 1e-10f);
    return y + g * (c - y);
}
inline float oc_hc_log(float y) { return y < 0.0041318374739483946f ? y * 363.034608563f - 7 : log2((y - 0.000157849851665374f) / (0.18f - 0.000157849851665374f)); }
inline float oc_hc_lin(float y) { return y < -5.5f ? (y + 7) / 363.034608563f : exp2(y) * (0.18f - 0.000157849851665374f) + 0.000157849851665374f; }
inline float3 oc_hue(float3 v, constant float* w) {
    bool back = w[0] > 0, lin = w[1] == 1, hsy = w[2] > 0; int style = int(w[1]);
    constant float* c[8]; constant float* q = w + 3;
    for (uint i = 0; i < 8; i++) { c[i] = q; uint n = uint(q[0]); q += n ? 4 + 4 * n : 1; }
    float3 o = hsy ? oc_rgb_hsy(v, style) : v;
    if (!back) {
        if (lin) o.z = oc_hc_log(o.z);
        float hs = max(0.0f, oc_hc_at(c[1], o.x, 1)), hl = max(0.0f, oc_hc_at(c[2], o.x, 1));
        o.x = oc_hc_at(c[0], o.x, o.x);
        o.y = max(0.0f, oc_hc_at(c[4], o.y, o.y));
        o.y *= max(0.0f, oc_hc_at(c[3], o.z, 1)) * hs;
        float sl = max(0.0f, oc_hc_at(c[6], o.y, 1));
        o.z = oc_hc_at(c[5], o.z, o.z);
        if (lin) o.z = oc_hc_lin(o.z);
        hl = 1 - (1 - hl) * min(o.y, 1.0f);
        o.z = lin ? o.z * hl * sl : o.z + (hl + sl - 2) * 0.1f;
        o.x -= floor(o.x);
        o.x += oc_hc_at(c[7], o.x, 0);
    } else {
        o.x = oc_hc_round(c[0], oc_hc_round(c[7], o.x, true), false);
        o.x -= floor(o.x);
        float hs = max(0.0f, oc_hc_at(c[1], o.x, 1)), hl = max(0.0f, oc_hc_at(c[2], o.x, 1));
        o.y = max(0.0f, o.y);
        float sl = max(0.0f, oc_hc_at(c[6], o.y, 1));
        hl = 1 - (1 - hl) * min(o.y, 1.0f);
        o.z = lin ? o.z / max(0.01f, hl * sl) : o.z - (hl + sl - 2) * 0.1f;
        if (lin) o.z = oc_hc_log(o.z);
        o.z = oc_hc_back(c[5], o.z);
        float ls = max(0.0f, oc_hc_at(c[3], o.z, 1));
        if (lin) o.z = oc_hc_lin(o.z);
        o.y = max(0.0f, oc_hc_back(c[4], o.y / max(0.01f, ls * hs)));
    }
    return hsy ? oc_hsy_rgb(o, style) : o;
}
