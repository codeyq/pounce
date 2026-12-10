// Mask finishing: motion between neighbouring pictures, motion-compensated temporal smoothing, color guided filter.
#include <metal_stdlib>
using namespace metal;

// ---------------------------------------------------------------- small luma pyramid
kernel void luma_first(texture2d<float> src [[texture(0)]], texture2d<float, access::write> dst [[texture(1)]], sampler lin [[sampler(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 size = float2(dst.get_width(), dst.get_height()), px = 1 / size;
    float2 uv = (float2(g) + .5) * px;
    float4 c = 0;
    for (int k = 0; k < 4; ++k) c += src.sample(lin, uv + (float2(k & 1, k >> 1) - .5) * .5 * px) * .25;
    dst.write(float4(dot(c.rgb, float3(0.2126, 0.7152, 0.0722))), g);
}
kernel void luma_half(texture2d<float> src [[texture(0)]], texture2d<float, access::write> dst [[texture(1)]], sampler lin [[sampler(0)]], uint2 g [[thread_position_in_grid]]) {
    dst.write(src.sample(lin, (float2(g) + .5) / float2(dst.get_width(), dst.get_height())), g);
}

// ---------------------------------------------------------------- motion a -> b, in pixels of the level
struct FlowU { uint coarsest; int reach; float smooth; uint pad; };
static float sad(texture2d<float> a, texture2d<float> b, sampler lin, uint2 g, float2 f) {
    float2 size = float2(a.get_width(), a.get_height());
    float s = 0;
    for (int y = -2; y <= 2; ++y) for (int x = -2; x <= 2; ++x) {
        float2 p = float2(g) + float2(x, y) + .5;
        s += abs(a.sample(lin, p / size).r - b.sample(lin, (p + f) / size).r);
    }
    return s / 25;
}
kernel void flow_level(texture2d<float> a [[texture(0)]], texture2d<float> b [[texture(1)]], texture2d<float> parent [[texture(2)]], texture2d<float, access::write> dst [[texture(3)]],
                       sampler lin [[sampler(0)]], constant FlowU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 size = float2(a.get_width(), a.get_height());
    float2 best = 0, base = 0;
    float cost = 1e9;
    if (u.coarsest) {
        for (int y = -u.reach; y <= u.reach; ++y) for (int x = -u.reach; x <= u.reach; ++x) {
            float2 f = float2(x, y);
            float c = sad(a, b, lin, g, f) + u.smooth * length(f);
            if (c < cost) { cost = c; best = f; }
        }
    } else {
        float2 ps = float2(parent.get_width(), parent.get_height());
        float2 q = (float2(g) + .5) / size * ps;
        base = parent.sample(lin, q / ps).xy * 2;
        const float2 around[6] = {float2(0), float2(-1, 0), float2(1, 0), float2(0, -1), float2(0, 1), float2(0)};
        for (int k = 0; k < 6; ++k) {
            float2 f = k == 5 ? float2(0) : parent.sample(lin, (q + around[k] * 1.5) / ps).xy * 2;
            float c = sad(a, b, lin, g, f) + u.smooth * length(f - base);
            if (c < cost) { cost = c; best = f; }
        }
    }
    for (float r = u.coarsest ? .5 : 1; r > .2; r *= .5) {
        float2 here = best;
        for (int y = -1; y <= 1; ++y) for (int x = -1; x <= 1; ++x) {
            if (x == 0 && y == 0) continue;
            float2 f = here + float2(x, y) * r;
            float c = sad(a, b, lin, g, f) + u.smooth * length(f - base);
            if (c < cost) { cost = c; best = f; }
        }
    }
    dst.write(float4(best, cost, 0), g);
}
static void order(thread float& a, thread float& b) { float t = min(a, b); b = max(a, b); a = t; }
static float mid9(thread float* v) {
    order(v[1], v[2]); order(v[4], v[5]); order(v[7], v[8]); order(v[0], v[1]); order(v[3], v[4]); order(v[6], v[7]); order(v[1], v[2]); order(v[4], v[5]); order(v[7], v[8]);
    order(v[0], v[3]); order(v[5], v[8]); order(v[4], v[7]); order(v[3], v[6]); order(v[1], v[4]); order(v[2], v[5]); order(v[4], v[7]); order(v[4], v[2]); order(v[6], v[4]); order(v[4], v[2]);
    return v[4];
}
kernel void flow_median(texture2d<float> src [[texture(0)]], texture2d<float, access::write> dst [[texture(1)]], uint2 g [[thread_position_in_grid]]) {
    float x[9], y[9];
    int2 top = int2(src.get_width(), src.get_height()) - 1;
    for (int k = 0; k < 9; ++k) { float2 f = src.read(uint2(clamp(int2(g) + int2(k % 3, k / 3) - 1, int2(0), top))).xy; x[k] = f.x; y[k] = f.y; }
    dst.write(float4(mid9(x), mid9(y), src.read(g).z, 0), g);
}

// ---------------------------------------------------------------- temporal smoothing
struct BlendU { uint count; float sigma, strength, pad; float4 weight[4]; };
// mask of this frame plus up to four neighbours, each fetched along the motion and trusted as far as the picture there looks the same
kernel void blend(texture2d<float> picture [[texture(0)]], texture2d<float> mask [[texture(1)]], array<texture2d<float>, 4> pictures [[texture(2)]], array<texture2d<float>, 4> masks [[texture(6)]],
                  array<texture2d<float>, 4> flows [[texture(10)]], texture2d<float, access::write> dst [[texture(14)]], sampler lin [[sampler(0)]], constant BlendU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 size = float2(dst.get_width(), dst.get_height()), uv = (float2(g) + .5) / size;
    float3 c = picture.sample(lin, uv).rgb;
    float own = u.weight[0].w;
    float sum = mask.sample(lin, uv).r * own, w = own;
    for (uint k = 0; k < u.count; ++k) {
        float2 fs = float2(flows[k].get_width(), flows[k].get_height());
        float2 at = uv + flows[k].sample(lin, uv).xy / fs;
        if (any(at < 0) || any(at > 1)) continue;
        // a 3 x 3 patch decides, so that noise does not
        float d = 0;
        for (int j = 0; j < 9; ++j) { float2 o = (float2(j % 3, j / 3) - 1) / size; float3 e = picture.sample(lin, uv + o).rgb - pictures[k].sample(lin, at + o).rgb; d += dot(e, e); }
        float t = u.weight[k].x * exp(-d / 9 / (2 * u.sigma * u.sigma)) * u.strength;
        sum += masks[k].sample(lin, at).r * t;
        w += t;
    }
    dst.write(float4(w > 1e-6 ? sum / w : 0), g);
}

// ---------------------------------------------------------------- guided filter (He, Sun, Tang), color guide
struct BoxU { int2 step; int radius; int pad; };
kernel void box(texture2d<float> src [[texture(0)]], texture2d<float, access::write> dst [[texture(1)]], constant BoxU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    int2 top = int2(src.get_width(), src.get_height()) - 1;
    float4 s = 0;
    for (int k = -u.radius; k <= u.radius; ++k) s += src.read(uint2(clamp(int2(g) + u.step * k, int2(0), top)));
    dst.write(s / float(2 * u.radius + 1), g);
}
kernel void gf_moments(texture2d<float> picture [[texture(0)]], texture2d<float> mask [[texture(1)]], texture2d<float, access::write> mean [[texture(2)]], texture2d<float, access::write> cross [[texture(3)]],
                       texture2d<float, access::write> var_a [[texture(4)]], texture2d<float, access::write> var_b [[texture(5)]], sampler lin [[sampler(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 uv = (float2(g) + .5) / float2(mean.get_width(), mean.get_height());
    float3 c = picture.sample(lin, uv).rgb;
    float p = mask.sample(lin, uv).r;
    mean.write(float4(c, p), g);
    cross.write(float4(c * p, 0), g);
    var_a.write(float4(c.r * c.r, c.r * c.g, c.r * c.b, 0), g);
    var_b.write(float4(c.g * c.g, c.g * c.b, c.b * c.b, 0), g);
}
kernel void gf_solve(texture2d<float> mean [[texture(0)]], texture2d<float> cross_ [[texture(1)]], texture2d<float> var_a [[texture(2)]], texture2d<float> var_b [[texture(3)]],
                     texture2d<float, access::write> coef [[texture(4)]], constant float& eps [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float4 m = mean.read(g);
    float3 cp = cross_.read(g).rgb - m.rgb * m.a;
    float3 va = var_a.read(g).rgb - m.r * m.rgb, vb = var_b.read(g).rgb - float3(m.g * m.g, m.g * m.b, m.b * m.b);
    float rr = va.r + eps, rg = va.g, rb = va.b, gg = vb.r + eps, gb = vb.g, bb = vb.b + eps;
    float3 i0 = float3(gg * bb - gb * gb, gb * rb - rg * bb, rg * gb - gg * rb), i1 = float3(i0.y, rr * bb - rb * rb, rb * rg - rr * gb), i2 = float3(i0.z, i1.z, rr * gg - rg * rg);
    float det = rr * i0.x + rg * i0.y + rb * i0.z;
    float3 a = float3(dot(i0, cp), dot(i1, cp), dot(i2, cp)) / max(det, 1e-12);
    coef.write(float4(a, m.a - dot(a, m.rgb)), g);
}
struct OutU { float low, high, gently, pad; };
kernel void gf_apply(texture2d<float> picture [[texture(0)]], texture2d<float> coef [[texture(1)]], texture2d<float> mask [[texture(2)]], texture2d<float, access::write> dst [[texture(3)]], sampler lin [[sampler(0)]],
                     constant OutU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 uv = (float2(g) + .5) / float2(dst.get_width(), dst.get_height());
    float4 c = coef.read(g);
    float q = dot(c.rgb, picture.sample(lin, uv).rgb) + c.a;
    // far away from the edge of the original mask the filter has nothing to say
    float near = mask.sample(lin, uv).r;
    q = saturate((q - u.low) / (u.high - u.low));
    if (u.gently > 0) {
        // (what the mask is sure of stays, and is sure)
        near = saturate((near - u.low) / (u.high - u.low));
        dst.write(float4(mix(near, q, saturate(near * (1 - near) * 5.2))), g);
        return;
    }
    dst.write(float4(q * smoothstep(0, .02, near + q * .5)), g);
}
