// New tones: split tone, monochrome, colours drawn towards one, threshold.
struct ToneU { float4 a; float4 b; float4 c; };
// where black and white are in these codes
inline float2 tone_ends(constant EncU& e) { return e.info.w > 0.5f ? float2(e.info.z, e.info.y) : float2(0, 1); }
kernel void to_split(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant ToneU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(shown(s), g); return; } const float2 ends = tone_ends(e); const float range = ends.y - ends.x; float3 v = s.rgb / s.a;
    // black and white stay: the tint is fullest in the middle. Where the one ends and the other begins is the balance
    const float x = saturate((dot(v, LUMA) - ends.x) / range), high = sstep(u.c.y - 0.35f, u.c.y + 0.35f, x);
    const float3 tint = mix(u.a.rgb, u.b.rgb, high) * (4 * x * (1 - x) * u.c.x * range);
    o.write(shown(float4((v + tint) * s.a, s.a)), g);
}
kernel void to_mono(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant ToneU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g), c = to_linear(e, s); const float y = max(dot(e.to709 * c.rgb, u.a.rgb), 0.0f); o.write(from_linear(e, float4(mix(c.rgb, e.from709 * float3(y), u.a.w), c.a)), g);
}
// colour as light: luminance, and the direction and length of what is not grey, in shares of the luminance
inline float2 chroma2(float3 l, float y) { return float2((2 * l.r - l.g - l.b) * 0.40824829f, (l.g - l.b) * 0.70710678f) / max(y, 1e-5f); }
inline float3 from_chroma2(float2 q, float y) {
    // the grey that has the luminance y with this colour on it
    const float3 d = float3(0.81649658f * q.x, -0.40824829f * q.x + 0.70710678f * q.y, -0.40824829f * q.x - 0.70710678f * q.y); const float3 k = 1 + d - dot(d, float3(0.2126f, 0.7152f, 0.0722f)); return k * y;
}
kernel void to_compress(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant ToneU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(s, g); return; } const float4 c = to_linear(e, s); const float3 l = e.to709 * (c.rgb / c.a); const float y = dot(l, float3(0.2126f, 0.7152f, 0.0722f)); if (y <= 1e-5f) { o.write(s, g); return; }
    const float2 q = chroma2(l, y), w = u.a.xy; const float len = length(q), far = length(w); if (len < 1e-4f || far < 1e-4f) { o.write(s, g); return; }
    const float a = atan2(q.y, q.x), b = atan2(w.y, w.x); float d = a - b; d -= PI2 * round(d / PI2);
    // within the range all of it, beyond it less, until nothing is left
    const float k = 1 - sstep(u.b.x, u.b.x + max(u.b.y, 1e-4f), abs(d)); if (k <= 0) { o.write(s, g); return; }
    const float th = b + d * (1 - k * u.c.x), len2 = len * pow(far / len, k * u.c.y), y2 = y * pow(max(u.a.z, 1e-4f) / y, k * u.c.z);
    const float3 r = from_chroma2(len2 * float2(cos(th), sin(th)), y2); o.write(from_linear(e, float4((e.from709 * r) * c.a, c.a)), g);
}
kernel void to_threshold(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant ToneU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(shown(s), g); return; } const float2 ends = tone_ends(e); const int2 m = int2(t.get_width(), t.get_height()) - 1; const float range = ends.y - ends.x;
    const float y = (dot(s.rgb / s.a, LUMA) - ends.x) / range; float2 d = float2(0);
    for (int k = -1; k <= 1; k += 2) d += float2(dot(unpremul(t.read(uint2(clamp(int2(g) + int2(k, 0), int2(0), m)))).rgb, LUMA), dot(unpremul(t.read(uint2(clamp(int2(g) + int2(0, k), int2(0), m)))).rgb, LUMA)) * float(k);
    // a step is never sharper than a pixel
    const float w = max(max(u.c.y * 0.5f, 1e-4f), min(0.25f * length(d) / range, 0.25f)); o.write(shown(float4(mix(u.a.rgb, u.b.rgb, saturate((y - u.c.x) / (2 * w) + 0.5f)) * s.a, s.a)), g);
}
// a negative: density in stops above the base, between its thinnest and densest part, is the light of the scene over so many stops; the darkest is black
kernel void to_negative(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant ToneU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float4 s = t.read(g); if (s.a <= 1e-5f) { o.write(s, g); return; } const float4 c = to_linear(e, s); const float3 l = max(c.rgb / c.a, float3(1e-7f));
    const float3 d = log2(max(u.a.rgb, float3(1e-6f)) / l); float3 x = (d - u.b.rgb) / max(u.c.rgb - u.b.rgb, float3(1e-3f));
    if (u.a.w > 0.5f) { x = float3(dot(x, float3(0.25f, 0.5f, 0.25f))); }
    const float top = 0.9f, range = clamp(u.b.w, 1.0f, 24.0f), e0 = top * exp2(-range); const float3 v = max(top * exp2(range * (min(x, 1 + 1 / range) - 1)) - e0, 0) * (top / (top - e0));
    o.write(from_linear(e, float4(v * c.a, c.a)), g);
}
