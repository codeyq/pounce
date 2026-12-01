// Moves: pictures travel over the frame as rigid sheets. Their edges are covered exactly; a shutter integrates linear light along the way.
constant int FC_MODE [[function_constant(0)]];
constant int FC_SIDE [[function_constant(1)]]; // halves: which of them, bits x and y
struct MoveU { float4 a0; /* offset of A, of B when the shutter opens, px */ float4 a1; /* when it closes */ float4 c; /* samples, axis of the halves, first samples, pad px */ float4 d; /* size of the picture, way of one first sample */ float4 e; /* first pixel of the strip that is drawn */ float4 f; /* where what moves is seen in the strip, and one pixel around it: nothing outside of it is read */ };
// one sheet with a soft border of one pixel; empty outside
inline float4 sheet(texture2d<float> t, float2 p, float2 sz) { float4 c = t.sample(sLin, p / sz, level(0)); float2 m = min(p, sz - p) + 0.5f; return c * (saturate(m.x) * saturate(m.y)); }
inline float4 sheet_fine(texture2d<float> t, float2 p, float2 sz) { float2 m = min(p, sz - p) + 0.5f; float k = saturate(m.x) * saturate(m.y); return k <= 0 ? float4(0) : catmull_pm(t, p, 1.0f / sz) * k; }
// The rectangle a sheet covers, whatever its picture is: what it passes over is hidden by it also where the sheet itself is transparent, so that nothing
// appears or disappears at the ends of the move.
inline float rect_cover(float2 p, float2 sz) { float2 m = min(p, sz - p) + 0.5f; return saturate(m.x) * saturate(m.y); }
inline float halves_cover(float2 p, float2 o, float2 sz, int axis) {
    float r = 0; float2 mid = sz * 0.5f; int nx = axis == 1 ? 1 : 2, ny = axis == 0 ? 1 : 2;
    for (int j = 0; j < ny; j++) for (int i = 0; i < nx; i++) {
        float2 side = float2(nx == 1 ? 0 : i * 2 - 1, ny == 1 ? 0 : j * 2 - 1), q = p - side * o; float k = rect_cover(q, sz);
        if (nx == 2) k *= saturate((q.x - mid.x) * side.x + 0.5f); if (ny == 2) k *= saturate((q.y - mid.y) * side.y + 0.5f); r += k;
    }
    return min(r, 1.0f);
}
// the part of A that moved by o: one half (quarter) lies on each side of the middle, but for the seam before they part
inline float4 halves(texture2d<float> t, float2 p, float2 o, float2 sz, int axis, bool fine) {
    float4 r = float4(0); float2 mid = sz * 0.5f; int nx = axis == 1 ? 1 : 2, ny = axis == 0 ? 1 : 2;
    for (int j = 0; j < ny; j++) for (int i = 0; i < nx; i++) {
        float2 side = float2(nx == 1 ? 0 : i * 2 - 1, ny == 1 ? 0 : j * 2 - 1); if ((nx == 2 && (p.x - mid.x) * side.x < -1) || (ny == 2 && (p.y - mid.y) * side.y < -1)) continue;
        float2 q = p - side * o; float k = 1;
        if (nx == 2) k *= saturate((q.x - mid.x) * side.x + 0.5f); if (ny == 2) k *= saturate((q.y - mid.y) * side.y + 0.5f);
        if (k > 0) r += (fine ? sheet_fine(t, q, sz) : sheet(t, q, sz)) * k;
    }
    return r;
}
// one of them, where it has moved to
inline float half_cover(float2 p, float2 o, float2 sz, int axis) {
    float2 mid = sz * 0.5f, side = float2(axis == 1 ? 0 : (FC_SIDE & 1) * 2 - 1, axis == 0 ? 0 : (FC_SIDE >> 1) * 2 - 1), q = p - side * o; float k = rect_cover(q, sz);
    if (axis != 1) k *= saturate((q.x - mid.x) * side.x + 0.5f); if (axis != 0) k *= saturate((q.y - mid.y) * side.y + 0.5f); return k;
}
inline float4 half_at(texture2d<float> t, float2 p, float2 o, float2 sz, int axis) {
    float2 mid = sz * 0.5f, side = float2(axis == 1 ? 0 : (FC_SIDE & 1) * 2 - 1, axis == 0 ? 0 : (FC_SIDE >> 1) * 2 - 1), q = p - side * o; float k = 1;
    if (axis != 1) k *= saturate((q.x - mid.x) * side.x + 0.5f); if (axis != 0) k *= saturate((q.y - mid.y) * side.y + 0.5f); return k <= 0 ? float4(0) : sheet(t, q, sz) * k;
}
// FC_MODE: 0 A over B, 1 B over A, 2 side by side, 3 halves of A over B. Without blur
kernel void tr_move(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], constant MoveU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = float2(g) + 0.5f, sz = tsize(A);
    float4 w = (u.a0 + u.a1) * 0.5f, a = FC_MODE == 3 ? halves(A, p, w.xy, sz, int(u.c.y), true) : all(w.xy == 0) ? A.read(g) : sheet_fine(A, p - w.xy, sz), b = all(w.zw == 0) ? B.read(g) : sheet_fine(B, p - w.zw, sz);
    float k = FC_MODE == 3 ? halves_cover(p, w.xy, sz, int(u.c.y)) : FC_MODE == 1 ? rect_cover(p - w.zw, sz) : rect_cover(p - w.xy, sz);
    o.write(shown(FC_MODE == 2 ? a + b : FC_MODE == 1 ? b + a * (1 - k) : a + b * (1 - k)), g);
}
// Only what moves is blurred; what it passes over stands still. Sheets that move as one are averaged in two nested steps, the first over a strip
// that is longer than the frame by what the second one reaches.
inline float4 moving(texture2d<float> A, texture2d<float> B, constant MoveU& u, constant EncU& e, float2 p, float4 w, float2 sz) {
    if (FC_MODE == 3) return to_linear(e, half_at(A, p, w.xy, sz, int(u.c.y)));
    float4 s = float4(0); float2 q = p - w.xy; if (FC_MODE != 1 && all(q > -0.5f) && all(q < sz + 0.5f)) s += sheet(A, q, sz); q = p - w.zw; if (FC_MODE != 0 && all(q > -0.5f) && all(q < sz + 0.5f)) s += sheet(B, q, sz); return to_linear(e, s);
}
kernel void tr_strip(texture2d<float, access::write> o [[texture(0)]], texture2d<float, access::write> cv [[texture(1)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], constant MoveU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 at [[thread_position_in_grid]]) {
    uint2 g = at + uint2(u.e.xy); float2 sz = u.d.xy, p = float2(g) + 0.5f - u.c.w * float2(u.d.z != 0, u.d.w != 0); int n = int(u.c.z); float4 s = float4(0), m = (u.a0 + u.a1) * 0.5f;
    if (FC_MODE == 3) { float2 side = float2((FC_SIDE & 1) * 2 - 1, (FC_SIDE >> 1) * 2 - 1), d = (p - sz * 0.5f) * side; if ((int(u.c.y) != 1 && d.x < -u.c.w - 2) || (int(u.c.y) != 0 && d.y < -u.c.w - 2)) { o.write(float4(0), g); cv.write(float4(0), g); return; } }
    float r = 0; // what the sheet covers, measured with the same steps as what it shows: the two agree to the pixel
    for (int i = 0; i < n; i++) { float2 x = u.d.zw * (float(i) - float(n - 1) * 0.5f); float4 w = m + float4(x, x); s += moving(A, B, u, e, p, w, sz); r += FC_MODE == 3 ? half_cover(p, w.xy, sz, int(u.c.y)) : FC_MODE == 1 ? rect_cover(p - w.zw, sz) : rect_cover(p - w.xy, sz); }
    o.write(s / float(n), g); if (FC_MODE != 2) cv.write(float4(r / float(n)), g);
}
kernel void tr_strip_over(texture2d<float, access::write> o [[texture(0)]], texture2d<float> S [[texture(4)]], texture2d<float> U [[texture(5)]], texture2d<float> C [[texture(6)]], constant MoveU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = float2(g) + 0.5f + u.c.w * float2(u.d.z != 0, u.d.w != 0), is = 1.0f / tsize(S), step = u.d.zw * u.c.z; int n = int(u.c.x); float4 s = float4(0); float k = 0;
    for (int i = 0; i < n; i++) { float2 q = p - step * (float(i) - float(n - 1) * 0.5f); if (any(q < u.f.xy) || any(q > u.f.zw)) continue; q *= is; s += S.sample(sLin, q, level(0)); if (FC_MODE != 2) k += C.sample(sLin, q, level(0)).r; }
    s /= float(n); if (FC_MODE != 2) s += to_linear(e, U.read(g)) * (1 - k / float(n)); o.write(shown(from_linear(e, s)), g);
}
// the second step of the halves: each strip is averaged along its own way, then they lie over B, beside each other
kernel void tr_halves_over(texture2d<float, access::write> o [[texture(0)]], texture2d<float> S0 [[texture(4)]], texture2d<float> S1 [[texture(5)]], texture2d<float> S2 [[texture(6)]], texture2d<float> S3 [[texture(7)]], texture2d<float> C0 [[texture(8)]], texture2d<float> C1 [[texture(9)]], texture2d<float> C2 [[texture(10)]], texture2d<float> C3 [[texture(11)]], texture2d<float> U [[texture(12)]], constant MoveU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = float2(g) + 0.5f + u.c.w * float2(u.d.z != 0, u.d.w != 0), is = 1.0f / tsize(S0), step = u.d.zw * u.c.z, mid = u.d.xy * 0.5f, f = float2(g) + 0.5f - mid; int n = int(u.c.x), axis = int(u.c.y), k0 = axis == 2 ? 4 : 2; float4 s = float4(0); float cov = 0;
    for (int k = 0; k < k0; k++) {
        int c = axis == 0 ? k : axis == 1 ? k * 2 : k; float2 side = float2(axis == 1 ? 0 : (c & 1) * 2 - 1, axis == 0 ? 0 : (c >> 1) * 2 - 1); if ((axis != 1 && f.x * side.x < -u.c.w - 2) || (axis != 0 && f.y * side.y < -u.c.w - 2)) continue;
        for (int i = 0; i < n; i++) { float2 q = (p - side * step * (float(i) - float(n - 1) * 0.5f)) * is; s += c == 0 ? S0.sample(sLin, q, level(0)) : c == 1 ? S1.sample(sLin, q, level(0)) : c == 2 ? S2.sample(sLin, q, level(0)) : S3.sample(sLin, q, level(0)); cov += c == 0 ? C0.sample(sLin, q, level(0)).r : c == 1 ? C1.sample(sLin, q, level(0)).r : c == 2 ? C2.sample(sLin, q, level(0)).r : C3.sample(sLin, q, level(0)).r; }
    }
    s /= float(n); s += to_linear(e, U.read(g)) * (1 - min(cov / float(n), 1.0f)); o.write(shown(from_linear(e, s)), g);
}
kernel void tr_zero(texture2d<float, access::write> o [[texture(0)]], uint2 g [[thread_position_in_grid]]) { o.write(float4(0), g); }
// ---- whip: the camera swings from A to B over a surrounding that mirrors what it left; the join passes through the frame inside the blur
struct WhipU { float4 a; /* offset A px, offset B px */ float4 b; /* direction, seam px along it, - */ };
kernel void tr_whip(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], constant WhipU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = float2(g) + 0.5f, sz = tsize(A); float k = saturate(0.5f + (u.b.z - dot(p, u.b.xy)));
    float4 a = k > 0 ? A.sample(sMir, (p - u.a.xy) / sz, level(0)) : float4(0), b = k < 1 ? B.sample(sMir, (p - u.a.zw) / sz, level(0)) : float4(0); float4 c = mix(b, a, k); o.write(FC_MODE ? to_linear(e, c) : shown(c), g);
}
// ---- film strip: the pictures are frames on a strip of film that runs past
struct FilmU { float4 a; /* direction, scale, way in frames */ float4 b; /* half of the way while this is open, the last frame, samples, encode */ float4 c; /* size of a picture, place of this one */ };
kernel void tr_film(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], constant FilmU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 sz = u.c.xy, ctr = sz * 0.5f, d = u.a.xy, nrm = float2(-d.y, d.x); bool up = d.x == 0; float H = up ? sz.y : sz.x, W = up ? sz.x : sz.y; // along and across
    float gap = 0.055f * H, pitch = H + gap, edge = 0.105f * W, z = u.a.z; int n = int(u.b.z); float4 sum = float4(0); const float3 base = float3(0.006f, 0.0055f, 0.005f);
    // pictures that are as large as they were are read where they are: nothing softens when the film sets off
    float sharp = saturate((1 / z - 1) * 4);
    for (int k = 0; k < n; k++) {
        // samples lie on a grid inside of the pixel and along the shutter at once
        float f = (float(k) + 0.5f) / float(n); float2 jit = float2(fract(float(k) * 0.754877666f + 0.25f), fract(float(k) * 0.569840296f + 0.5f)) - 0.5f; float2 mid = (float2(g) + 0.5f + u.c.zw - ctr) / z, q = mid + jit / z; float s = dot(q, d) + H * 0.5f, x = dot(q, nrm) + W * 0.5f, run = (u.a.w + u.b.x * (f * 2 - 1)) * pitch;
        s += run; float fr = floor(s / pitch), local = s - fr * pitch; float4 c;
        if (x < -edge || x > W + edge) c = float4(0, 0, 0, 1);
        else if (x < 0 || x > W) { // the rim with its holes: four to a frame, light behind them
            float ph = s / (pitch * 0.25f); ph = (ph - floor(ph) - 0.5f) * pitch * 0.25f; float xe = x < 0 ? -x : x - W; float2 h = abs(float2(ph, xe - edge * 0.52f)) - float2(pitch * 0.068f, edge * 0.24f) + edge * 0.07f; float dist = length(max(h, 0.0f)) - edge * 0.07f; c = float4(dist < 0 ? float3(0.80f, 0.76f, 0.68f) : base, 1); }
        else if (local >= H) c = float4(base, 1);
        else { float2 w = mid + jit / z * sharp; w += d * (run - fr * pitch); float2 at = clamp(w + ctr, 0.5f, sz - 0.5f) / sz; float4 v = fr < u.b.y ? A.sample(sLin, at, level(0)) : B.sample(sLin, at, level(0)); c = to_linear(e, v); }
        sum += c;
    }
    sum /= float(n); o.write(u.b.w > 0.5f ? shown(from_linear(e, sum)) : sum, g);
}
struct FilmOverU { float4 a; /* way px, samples, - */ float4 b; /* where the picture is in the strip */ };
kernel void tr_film_over(texture2d<float, access::write> o [[texture(0)]], texture2d<float> S [[texture(4)]], constant FilmOverU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 is = 1.0f / tsize(S), p = float2(g) + 0.5f + u.b.xy; int n = int(u.a.z); float4 s = float4(0);
    for (int k = 0; k < n; k++) s += S.sample(sLin, (p + u.a.xy * ((float(k) + 0.5f) / float(n) - 0.5f)) * is, level(0));
    o.write(shown(from_linear(e, s / float(n))), g);
}
// ---- faces in space: a card that flips, a cube that turns. Each face: rows of the matrix from the screen into the picture
struct FaceU { float4 m[3]; float4 k; /* light, shown */ };
struct FacesU { FaceU f[2]; float4 c; };
inline float4 face(texture2d<float> t, constant FaceU& f, constant EncU& e, float2 p, float2 sz) {
    if (f.k.y < 0.5f) return float4(0);
    auto at = [&](float2 x) { float3 h = float3(x, 1); float z = dot(f.m[2].xyz, h); return float3(dot(f.m[0].xyz, h) / z, dot(f.m[1].xyz, h) / z, z); };
    float3 q = at(p); if (q.z <= 0) return float4(0); float2 dx = at(p + float2(1, 0)).xy - q.xy, dy = at(p + float2(0, 1)).xy - q.xy;
    float2 w = max(sqrt(dx * dx + dy * dy), 1e-4f), m = min(q.xy, sz - q.xy) / w + 0.5f; float k = saturate(m.x) * saturate(m.y); if (k <= 0) return float4(0);
    // where the picture is compressed every texel still counts
    int nx = int(clamp(ceil(length(dx)), 1.0f, 6.0f)), ny = int(clamp(ceil(length(dy)), 1.0f, 6.0f)); float4 c = float4(0);
    if (nx * ny == 1) c = catmull_pm(t, clamp(q.xy, 0.5f, sz - 0.5f), 1.0f / sz);
    else { for (int j = 0; j < ny; j++) for (int i = 0; i < nx; i++) c += t.sample(sLin, (q.xy + dx * ((float(i) + 0.5f) / float(nx) - 0.5f) + dy * ((float(j) + 0.5f) / float(ny) - 0.5f)) / sz, level(0)); c /= float(nx * ny); }
    c *= k; if (f.k.x < 0.9999f) { c = to_linear(e, c); c.rgb *= f.k.x; c = from_linear(e, c); }
    return c;
}
kernel void tr_faces(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], constant FacesU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = float2(g) + 0.5f, sz = tsize(A); float4 a = face(A, u.f[0], e, p, sz), b = face(B, u.f[1], e, p, sz);
    float4 c = a + b; o.write(shown(c / max(c.a, 1.0f)), g); // they never lie over each other, and share an edge
}
// ---- page turn: the sheet A rolls up around a cylinder that travels over it; its back shows its own picture through the paper
struct PageU { float4 a; /* direction, front px, radius px */ float4 b; /* shadow, - */ };
inline float inside(float2 q, float2 sz) { float2 m = min(q, sz - q) + 0.5f; return saturate(m.x) * saturate(m.y); }
inline float beyond(float2 q, float2 sz) { return length(max(max(-q, q - sz), 0.0f)); } // how far outside of the page
kernel void tr_page(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], constant PageU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 sz = tsize(A), ctr = sz * 0.5f, d = u.a.xy; float C = u.a.z, R = u.a.w, SH = u.b.x, PI1 = PI2 * 0.5f; float4 sum = float4(0); const int n = 2;
    for (int k = 0; k < n * n; k++) {
        float2 p = float2(g) + (float2(k & 1, k >> 1) + float2(0.25f + 0.25f * float(k >> 1), 0.5f - 0.25f * float(k & 1))) * 0.5f; float x = dot(p - ctr, d), t = x - C; float4 r;
        if (t < 0) { // flat sheet, perhaps with the part that has already turned lying on it
            r = to_linear(e, A.sample(sLin, p / sz, level(0))); float2 q = p + d * (PI1 * R - 2 * t); float in = inside(q, sz), out = beyond(q, sz);
            r.rgb *= 1 - SH * 0.75f * exp(-out / (R * 0.55f)) * saturate(1 + t / (R * 8));
            if (in > 0) { float4 b = to_linear(e, A.sample(sLin, q / sz, level(0))); float l = luma_of(e, b.rgb); b.rgb = mix(mix(float3(l), b.rgb, 0.6f), float3(0.65f) * b.a, 0.30f) * (1 - SH * 0.45f * exp(t / (R * 0.7f))); r = b * in + r * (1 - b.a * in); }
        } else {
            r = to_linear(e, B.sample(sLin, p / sz, level(0))); float s = min(t / R, 1.0f), th = asin(s);
            // the roll keeps the light from what lies under and beside it
            float2 edge = p + d * (R * PI1 * 0.5f - t); float there = exp(-beyond(edge, sz) / (R * 0.6f)); r.rgb *= 1 - SH * there * (t < R ? 0.85f : 0.85f * exp(-(t - R) / (R * 0.9f)));
            if (t < R + 0.5f) {
                float cyl = saturate(R - t + 0.5f); float2 q1 = p + d * (R * th - t), q2 = p + d * (R * (PI1 - th) - t); float in1 = inside(q1, sz) * cyl, in2 = inside(q2, sz) * cyl;
                if (in1 > 0) { float4 a = to_linear(e, A.sample(sLin, q1 / sz, level(0))); a.rgb *= mix(1.0f, 0.25f + 0.75f * cos(th), SH); r = a * in1 + r * (1 - a.a * in1); }
                if (in2 > 0) { float4 a = to_linear(e, A.sample(sLin, q2 / sz, level(0))); float l = luma_of(e, a.rgb), up = cos(th); a.rgb = mix(mix(float3(l), a.rgb, 0.6f), float3(0.65f) * a.a, 0.30f) * mix(1.0f, 0.35f + 0.65f * up + 0.22f * pow(max(1 - abs(up - 0.86f) * 4, 0.0f), 2.0f), SH); r = a * in2 + r * (1 - a.a * in2); }
            }
        }
        sum += r;
    }
    o.write(shown(from_linear(e, sum / float(n * n))), g);
}
