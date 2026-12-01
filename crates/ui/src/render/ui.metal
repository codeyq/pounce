// ---- the uber shader: every toolkit primitive is one instance of this pipeline
struct Inst {
    float4 rect;      // quad bounds in device pixels (x0 y0 x1 y1), already expanded for antialiasing
    float4 a;
    float4 b;
    half4 c0;
    half4 c1;
    half4 c2;
    uint kind;        // low byte = kind, the rest = flags
    uint clip;
    float4 aux;
};
struct Clip { float4 rect; float4 radii; };

constant uint K_RECT = 0, K_SHADOW = 1, K_GLYPH = 2, K_EMOJI = 3, K_SEG = 4, K_ARC = 5, K_IMAGE = 6, K_POLY = 7, K_CHECK = 8, K_AREA = 9;
// flags (bits 8..)
constant uint F_GRAD = 1u << 8, F_HUE = 1u << 9, F_FLAT = 1u << 10, F_RADIAL = 1u << 11;
constant uint F_BUTT0 = 1u << 8, F_BUTT1 = 1u << 9, F_PREV = 1u << 10, F_NEXT = 1u << 11, F_DASH = 1u << 12;
constant uint F_FULL = 1u << 12, F_BUTT = 1u << 9;
constant uint F_OPAQUE = 1u << 8, F_STRAIGHT = 1u << 9, F_SRGB = 1u << 10, F_NEAREST = 1u << 11, F_GREY = 1u << 12;
constant uint F_CUT = 1u << 8;

struct V {
    float4 pos [[position]];
    half4 c0 [[flat]];
    half4 c1 [[flat]];
    half4 c2 [[flat]];
    uint id [[flat]];
};

vertex V ui_vs(uint vid [[vertex_id]], uint iid [[instance_id]], const device Inst* insts [[buffer(0)]], constant UiFrame& f [[buffer(1)]], const device Clip* clips [[buffer(2)]]) {
    const device Inst& i = insts[iid];
    uint kind = i.kind & 255;
    float2 c = float2(vid & 1, vid >> 1);
    float2 p;
    if (kind == K_SEG) {
        // Oriented quad around the segment; clipped per fragment.
        float2 d = i.a.zw - i.a.xy;
        float l = length(d);
        float2 t = l > 1e-4 ? d / l : float2(1, 0);
        float2 n = float2(-t.y, t.x);
        float e = i.aux.x + 1.0;
        p = i.a.xy + t * mix(-e, l + e, c.x) + n * mix(-e, e, c.y);
    } else {
        float4 cr = clips[i.clip].rect;
        p = clamp(mix(i.rect.xy, i.rect.zw, c), cr.xy, cr.zw);
    }
    V o;
    o.pos = float4(p / f.size * float2(2, -2) + float2(-1, 1), 0, 1);
    o.c0 = half4(half3(ui_color(float3(i.c0.rgb), f)), i.c0.a);
    o.c1 = half4(half3(ui_color(float3(i.c1.rgb), f)), i.c1.a);
    o.c2 = half4(half3(ui_color(float3(i.c2.rgb), f)), i.c2.a);
    o.id = iid;
    return o;
}

// Large plain rects (whole device pixels, square corners): nothing to compute per pixel.
struct FlatV {
    float4 pos [[position]];
    half4 c [[flat]];
};
vertex FlatV ui_flat_vs(uint vid [[vertex_id]], uint iid [[instance_id]], const device Inst* insts [[buffer(0)]], constant UiFrame& f [[buffer(1)]], const device Clip* clips [[buffer(2)]]) {
    const device Inst& i = insts[iid];
    float4 cr = clips[i.clip].rect;
    float2 p = clamp(mix(i.rect.xy, i.rect.zw, float2(vid & 1, vid >> 1)), cr.xy, cr.zw);
    FlatV o;
    o.pos = float4(p / f.size * float2(2, -2) + float2(-1, 1), 0, 1);
    o.c = half4(half3(ui_color(float3(i.c0.rgb), f)) * i.c0.a, i.c0.a);
    return o;
}
fragment half4 ui_flat_fs(FlatV v [[stage_in]]) { return v.c; }

static inline float sq(float x) { return x * x; }
static inline float2 ui_erf(float2 x) {
    float2 s = sign(x), a = abs(x);
    x = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    x *= x;
    return s - s / (x * x);
}
static inline float shadow_x(float x, float y, float sigma, float corner, float2 h) {
    float delta = min(h.y - corner - abs(y), 0.0);
    float curved = h.x - corner + sqrt(max(0.0, corner * corner - delta * delta));
    float2 integral = 0.5 + 0.5 * ui_erf((x + float2(-curved, curved)) * (sqrt(0.5) / sigma));
    return integral.y - integral.x;
}
// Gaussian-blurred rounded box (after Evan Wallace).
static float shadow_box(float2 p, float2 h, float sigma, float corner) {
    float low = p.y - h.y, high = p.y + h.y;
    float start = clamp(-3.0 * sigma, low, high), end = clamp(3.0 * sigma, low, high);
    float step = (end - start) / 6.0, y = start + step * 0.5, v = 0.0;
    for (int i = 0; i < 6; i++) {
        v += shadow_x(p.x, p.y - y, sigma, corner, h) * exp(-(y * y) / (2.0 * sigma * sigma)) / (2.50662827 * sigma) * step;
        y += step;
    }
    return v;
}
static float sd_poly(float2 p, const device float2* v, uint n) {
    float d = dot(p - v[0], p - v[0]);
    float s = 1.0;
    for (uint i = 0, j = n - 1; i < n; j = i, i++) {
        float2 e = v[j] - v[i], w = p - v[i];
        float2 b = w - e * saturate(dot(w, e) / max(dot(e, e), 1e-9));
        d = min(d, dot(b, b));
        bool3 c = bool3(p.y >= v[i].y, p.y < v[j].y, e.x * w.y > e.y * w.x);
        if (all(c) || all(!c)) s = -s;
    }
    return s * sqrt(d);
}
// Exact coverage of a one pixel wide box filter at signed distance `d` from the center of a line of half width `h`.
static inline float line_cov(float d, float h) { return saturate(min(d + 0.5, h) - max(d - 0.5, -h)); }
static inline half4 premul(half4 c) { return half4(c.rgb * c.a, c.a); }
// src over dst, both premultiplied
static inline half4 over(half4 s, half4 d) { return s + d * (1.0h - s.a); }

fragment half4 ui_fs(V v [[stage_in]], const device Inst* insts [[buffer(0)]], constant UiFrame& f [[buffer(1)]], const device Clip* clips [[buffer(2)]], const device float2* pts [[buffer(3)]],
                     texture2d<half> mask [[texture(0)]], texture2d<half> emoji [[texture(1)]], array<texture2d<half>, 8> imgs [[texture(2)]], sampler lin [[sampler(0)]], sampler nearest_s [[sampler(1)]]) {
    const device Inst& i = insts[v.id];
    uint flags = i.kind;
    uint kind = flags & 255;
    float2 p = v.pos.xy;
    half4 o;
    if (kind == K_GLYPH) {
        uint2 t = uint2(p - i.rect.xy + i.a.xy);
        half c = mask.read(t).r;
        o = half4(v.c0.rgb, 1.0h) * (v.c0.a * c);
    } else if (kind == K_RECT) {
        half4 fill = v.c0;
        float2 half_size = i.aux.xy, rel = p - i.a.xy;   // a.xy = center, aux.xy = half size
        if (flags & (F_GRAD | F_HUE | F_RADIAL)) {
            float2 u = rel / max(half_size * 2.0, 1e-4);
            float t = (flags & F_RADIAL) ? length(u) * 2.0 : dot(u, i.a.zw) + 0.5;
            if (flags & F_HUE) fill.rgb = half3(ui_color(ui_hsv(saturate(t), 1.0, 1.0), f));
            else {
                // Interpolate premultiplied so that fades to transparent keep their color.
                half4 g = mix(premul(v.c0), premul(v.c1), half(saturate(t)));
                fill = half4(g.a > 0.0h ? g.rgb / g.a : half3(0.0h), g.a);
                fill.rgb += half(ui_noise(p) / 400.0);
            }
        }
        if (flags & F_FLAT) o = premul(fill);
        else {
            float d = ui_sd_box(rel, half_size, i.b);
            half cov = half(saturate(0.5 - d));
            o = premul(fill) * cov;
            float bw = i.aux.z;
            if (bw > 0.0) {
                half ring = cov - half(saturate(0.5 - (d + bw)));
                o = over(premul(v.c2) * ring, o);
            }
        }
    } else if (kind == K_SEG) {
        float4 cr = clips[i.clip].rect;
        if (any(p < cr.xy) || any(p > cr.zw)) return half4(0.0h);
        float2 p0 = i.a.xy, p1 = i.a.zw, d = p1 - p0;
        float l = length(d);
        float2 t = l > 1e-4 ? d / l : float2(1, 0);
        float2 q = p - p0;
        float u = dot(q, t), w = dot(q, float2(-t.y, t.x));
        float hw = i.aux.x;
        if (flags & F_PREV) {
            float2 tp = p0 - i.b.xy;
            float2 n = normalize(tp) + t;
            if (dot(q, dot(n, n) > 1e-6 ? n : t) < 0.0) return half4(0.0h);
        }
        if (flags & F_NEXT) {
            float2 tn = i.b.zw - p1;
            float2 n = normalize(tn) + t;
            if (dot(p - p1, dot(n, n) > 1e-6 ? n : t) >= 0.0) return half4(0.0h);
        }
        float cov;
        if (u < 0.0 || u > l) {
            bool butt = u < 0.0 ? (flags & F_BUTT0) : (flags & F_BUTT1);
            float over_run = u < 0.0 ? -u : u - l;
            cov = butt ? line_cov(w, hw) * saturate(0.5 - over_run) : line_cov(length(float2(w, over_run)), hw);
        } else {
            cov = line_cov(w, hw);
            if ((flags & F_BUTT0)) cov *= saturate(u + 0.5);
            if ((flags & F_BUTT1)) cov *= saturate(l - u + 0.5);
        }
        if (flags & F_DASH) {
            float period = i.aux.z + i.aux.w;
            float s = fmod(i.aux.y + u, period);
            if (s < 0.0) s += period;
            float e = abs(s - i.aux.z * 0.5) - i.aux.z * 0.5;
            e = min(e, period - s);
            cov *= saturate(0.5 - e);
        }
        half4 c = mix(v.c0, v.c1, half(l > 1e-4 ? saturate(u / l) : 0.0));
        o = premul(c) * half(cov);
    } else if (kind == K_SHADOW) {
        float2 hs = i.aux.xy;
        float s = shadow_box(p - i.a.xy, hs, max(i.b.x, 0.01), i.b.y);
        if (flags & F_CUT) s *= saturate(0.5 + ui_sd_box(p - i.a.zw, i.aux.zw, float4(i.b.z)));
        s = saturate(s + ui_noise(p) / 255.0 * step(0.002, s));
        o = premul(v.c0) * half(s);
    } else if (kind == K_IMAGE) {
        float2 uv = mix(i.a.xy, i.a.zw, (p - i.b.xy) / max(i.b.zw - i.b.xy, 1e-4));
        uint slot = uint(i.aux.x);
        half4 t = (flags & F_NEAREST) ? imgs[slot].sample(nearest_s, uv) : imgs[slot].sample(lin, uv);
        if (flags & F_OPAQUE) t.a = 1.0h;
        if (flags & F_SRGB) t.rgb = half3(ui_color(float3((flags & F_STRAIGHT) ? t.rgb : t.rgb / max(t.a, 1e-4h)), f)) * ((flags & F_STRAIGHT) ? 1.0h : t.a);
        if (flags & F_STRAIGHT) t.rgb *= t.a;
        if (flags & F_GREY) t.rgb = half3(dot(t.rgb, half3(0.2126h, 0.7152h, 0.0722h)));
        float2 hs = (i.b.zw - i.b.xy) * 0.5;
        float d = ui_sd_box(p - i.b.xy - hs, hs, float4(i.aux.y));
        o = t * half4(v.c0.rgb, 1.0h) * v.c0.a * half(i.aux.y > 0.0 ? saturate(0.5 - d) : 1.0);
        if (i.aux.z > 0.0) {
            half ring = half(saturate(0.5 - d) - saturate(0.5 - (d + i.aux.z)));
            o = over(premul(v.c2) * ring, o);
        }
    } else if (kind == K_ARC) {
        float2 q = p - i.a.xy;
        float ra = i.a.z, hw = i.a.w, cov;
        if (flags & F_FULL) cov = line_cov(length(q) - ra, hw);
        else {
            // b.xy = direction of the arc's middle, b.zw = (sin, cos) of the half aperture
            float2 m = float2(-q.x * i.b.y + q.y * i.b.x, q.x * i.b.x + q.y * i.b.y); // x across, y along the middle
            m.x = abs(m.x);
            if (flags & F_BUTT) {
                float edge = m.x * i.b.w - m.y * i.b.z; // signed distance past the end line
                cov = line_cov(length(q) - ra, hw) * saturate(0.5 - edge);
            } else {
                bool past = i.b.w * m.x > i.b.z * m.y;
                cov = line_cov(past ? length(m - float2(i.b.z, i.b.w) * ra) : length(q) - ra, hw);
            }
        }
        half4 c = v.c0;
        if (flags & F_GRAD) {
            float a = atan2(q.y, q.x) - i.aux.x;
            a -= floor((a + i.aux.z) / 6.28318531) * 6.28318531;
            c = mix(v.c0, v.c1, half(saturate(a / i.aux.y)));
        }
        o = premul(c) * half(cov);
    } else if (kind == K_POLY) {
        float d = sd_poly(p, pts + uint(i.aux.x), uint(i.aux.y));
        half cov = half(saturate(0.5 - d));
        half4 fill = v.c0;
        if (flags & F_GRAD) {
            float t = dot((p - i.a.xy) / max(i.b.xy, 1e-4), i.a.zw) + 0.5;
            fill = mix(v.c0, v.c1, half(saturate(t)));
        }
        o = premul(fill) * cov;
        if (i.aux.z > 0.0) o = over(premul(v.c2) * half(line_cov(d, i.aux.z)), o);
    } else if (kind == K_AREA) {
        // aux = first point, count, x0, step; points hold (top, bottom) at uniform x steps
        float x = (p.x - i.aux.z) / i.aux.w;
        float n = i.aux.y - 1.0;
        float k = clamp(floor(x), 0.0, n - 1.0);
        float2 p0 = pts[uint(i.aux.x) + uint(k)], p1 = pts[uint(i.aux.x) + uint(k) + 1];
        float2 e = mix(p0, p1, saturate(x - k));
        float2 slope = (p1 - p0) / i.aux.w;
        float2 inv = 1.0 / sqrt(1.0 + slope * slope);
        float top = (p.y - e.x) * inv.x, bot = (e.y - p.y) * inv.y;
        half4 fill = v.c0;
        if (flags & F_GRAD) fill = mix(v.c0, v.c1, half(saturate((p.y - i.a.x) / max(i.a.y - i.a.x, 1e-4))));
        o = premul(fill) * half(saturate(top + 0.5) * saturate(bot + 0.5) * saturate(min(x * i.aux.w, (n - x) * i.aux.w) + 0.5));
    } else if (kind == K_EMOJI) {
        uint2 t = uint2(p - i.rect.xy + i.a.xy);
        o = emoji.read(t) * v.c0.a;
    } else if (kind == K_CHECK) {
        float2 rel = p - i.a.xy;
        float2 cell = floor((rel + i.aux.xy) / max(i.aux.z, 1.0));
        half4 c = fmod(cell.x + cell.y, 2.0) < 0.5 ? v.c0 : v.c1;
        o = premul(c) * half(saturate(0.5 - ui_sd_box(rel, i.aux.xy, i.b)));
    } else {
        o = half4(0.0h);
    }
    if (i.clip != 0) {
        Clip c = clips[i.clip];
        if (any(c.radii > 0.0)) {
            float2 h = (c.rect.zw - c.rect.xy) * 0.5;
            o *= half(saturate(0.5 - ui_sd_box(p - c.rect.xy - h, h, c.radii)));
        }
    }
    return o;
}
