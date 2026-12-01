#include <metal_stdlib>
using namespace metal;

// ---- shared by the UI renderer and every custom page shader
struct UiFrame {
    float2 size;     // target size in device pixels
    float scale;     // device pixels per point
    uint wide;       // 1 = target is Display P3 (else sRGB)
    float headroom;  // EDR headroom, 1 = SDR
    float time;      // seconds
    float2 _pad;
};

static inline float3 ui_decode(float3 c) {
    float3 a = abs(c);
    return sign(c) * select(pow((a + 0.055) / 1.055, 2.4), a / 12.92, a <= 0.04045);
}
static inline float3 ui_encode(float3 c) {
    float3 a = abs(c);
    return sign(c) * select(1.055 * pow(a, 1.0 / 2.4) - 0.055, a * 12.92, a <= 0.0031308);
}
// sRGB-encoded (extended range) color → encoded color of the target.
static inline float3 ui_color(float3 srgb, constant UiFrame& f) {
    if (f.wide == 0 || (srgb.r == srgb.g && srgb.g == srgb.b)) return srgb;
    const float3x3 m = float3x3(float3(0.8224619687, 0.0331941989, 0.0170826307), float3(0.1775380313, 0.9668058011, 0.0723974407), float3(0.0, 0.0, 0.9105199286));
    return ui_encode(m * ui_decode(srgb));
}
// Linear Rec.709/sRGB primaries → encoded color of the target.
static inline float3 ui_linear(float3 lin, constant UiFrame& f) { return ui_color(ui_encode(lin), f); }
static inline float3 ui_hsv(float h, float s, float v) {
    float3 k = fmod(float3(5.0, 3.0, 1.0) + h * 6.0, 6.0);
    return v - v * s * saturate(min(k, 4.0 - k));
}
// Signed distance to a rounded box centered at the origin, radii = (tl, tr, br, bl), y down.
static inline float ui_sd_box(float2 p, float2 half_size, float4 radii) {
    float r = p.x < 0.0 ? (p.y < 0.0 ? radii.x : radii.w) : (p.y < 0.0 ? radii.y : radii.z);
    float2 q = abs(p) - half_size + r;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}
// Interleaved gradient noise, ±0.5.
static inline float ui_noise(float2 px) { return fract(52.9829189 * fract(dot(floor(px), float2(0.06711056, 0.00583715)))) - 0.5; }

// ---- custom page shaders
struct UiQuad { float4 rect; float4 clip; float4 clip_radii; float4 radii; };
struct UiV {
    float4 pos [[position]];
    float2 uv;                // 0..1 over the rect
    float2 px;                // device pixels from the rect's top-left corner
    float2 size [[flat]];     // rect size in device pixels
    float4 clip [[flat]];
    float4 clip_radii [[flat]];
    float4 radii [[flat]];
};
vertex UiV ui_quad_vs(uint vid [[vertex_id]], constant UiQuad& q [[buffer(0)]], constant UiFrame& f [[buffer(1)]]) {
    float2 c = float2(vid & 1, vid >> 1);
    float2 p = clamp(mix(q.rect.xy, q.rect.zw, c), q.clip.xy, q.clip.zw);
    UiV o;
    o.pos = float4(p / f.size * float2(2, -2) + float2(-1, 1), 0, 1);
    o.px = p - q.rect.xy;
    o.size = q.rect.zw - q.rect.xy;
    o.uv = o.px / max(o.size, 1e-6);
    o.clip = q.clip;
    o.clip_radii = q.clip_radii;
    o.radii = q.radii;
    return o;
}
// Coverage of the rounded clip and of the quad's own corner radii. Multiply your premultiplied result with it.
static inline float ui_mask(UiV v) {
    float m = 1.0;
    if (any(v.clip_radii > 0.0)) {
        float2 h = (v.clip.zw - v.clip.xy) * 0.5;
        m = saturate(0.5 - ui_sd_box(v.pos.xy - v.clip.xy - h, h, v.clip_radii));
    }
    if (any(v.radii > 0.0)) m *= saturate(0.5 - ui_sd_box(v.px - v.size * 0.5, v.size * 0.5, v.radii));
    return m;
}
// Encoded target color + straight alpha → what the fragment function returns.
static inline half4 ui_out(UiV v, float3 rgb, float a) {
    a *= ui_mask(v);
    return half4(half3(rgb * a), half(a));
}
