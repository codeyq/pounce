// ======================================================================= filters with negative lobes over premultiplied pictures
// They ring: coverage leaves 0..1, and beside a soft edge colour appears where nothing covers, which a log decode turns into sparkles without
// limit. Every such filter (layer shader, resampling, effects) adds its taps here. The result covers no more and no less than they do, and its
// colour is one of theirs but for a bounded overshoot: in code values a share of their range, in linear light (where that would draw black rings
// around lamps) about half a stop.
struct Taps { float4 sum; float weight; };
inline Taps taps_none() { return Taps{float4(0), 0}; }
inline void taps_add(thread Taps& t, float4 v, float w) { t.sum += v * w; t.weight += w; }
inline float3 taps_bound(float3 c, float3 lo, float3 hi, bool linear) {
    if (linear) return clamp(c, lo - 0.3f * abs(lo), hi + 0.4f * abs(hi)); float3 r = (hi - lo) * 0.15f; return clamp(c, lo - r, hi + r);
}
// v: the taps the result lies between
inline float4 taps_end(Taps t, thread const float4* v, int n, bool linear) {
    float4 c = t.sum / t.weight, lo = v[0], hi = v[0]; for (int i = 1; i < n; i++) { lo = min(lo, v[i]); hi = max(hi, v[i]); }
    if (lo.a >= 0.9999f) return float4(taps_bound(c.rgb / c.a, lo.rgb, hi.rgb, linear), 1); // nothing shows through: the usual case
    float a = saturate(clamp(c.a, lo.a, hi.a)); if (a <= 1e-4f) return float4(0);
    float3 l = float3(1e9f), h = float3(-1e9f); for (int i = 0; i < n; i++) if (v[i].a > 1e-4f) { float3 s = v[i].rgb / v[i].a; l = min(l, s); h = max(h, s); }
    return float4(taps_bound(c.rgb / max(c.a, 1e-3f), l, h, linear) * a, a);
}
