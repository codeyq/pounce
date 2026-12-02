struct MotionU { float4 a; float4 b; };
// Motion of every pixel over one frame, pixels of the picture: the mean of the way to the next frame and the way from the one before (a.zw: which there are).
// Where one of them leads to something else (what comes out from behind something, or goes there), the other one says more.
static inline float mo_off(texture2d<float> A, texture2d<float> B, float2 x, float2 f, float2 is) {
    float s = 0; for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) { float2 q = x + float2(i, j); s += abs(B.sample(sLin, (q + f) * is, level(0)).r - A.sample(sLin, q * is, level(0)).r); } return s / 9;
}
kernel void mo_vel(texture2d<float, access::write> o [[texture(0)]], texture2d<float> F [[texture(4)]], texture2d<float> P [[texture(5)]], texture2d<float> A [[texture(6)]], texture2d<float> B [[texture(7)]], texture2d<float> C [[texture(8)]], constant MotionU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    float2 f = F.read(g).rg, p = P.read(g).rg, is = 1.0f / tsize(A), x = float2(g) + 0.5f;
    float wf = 0, wp = 0; if (u.a.z > 0) { float e = mo_off(A, B, x, f, is); wf = 1 / (e * e + 2e-5f); } if (u.a.w > 0) { float e = mo_off(A, C, x, p, is); wp = 1 / (e * e + 2e-5f); }
    float2 v = (f * wf - p * wp) / max(wf + wp, 1e-9f) * u.a.xy; float l = length(v); if (l > u.b.x) v *= u.b.x / l; o.write(float4(v, 0, 0), g);
}
// The longest motion of a tile
kernel void mo_tile(texture2d<float, access::write> o [[texture(0)]], texture2d<float> V [[texture(4)]], constant MotionU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    int k = int(u.a.x); int2 m = int2(V.get_width(), V.get_height()) - 1; float2 best = float2(0); float far = -1;
    for (int j = 0; j < k; j++) for (int i = 0; i < k; i++) { float2 v = V.read(uint2(min(int2(g) * k + int2(i, j), m))).rg; float l = dot(v, v); if (l > far) { far = l; best = v; } }
    o.write(float4(best, 0, 0), g);
}
// ... and of the tiles around it
kernel void mo_near(texture2d<float, access::write> o [[texture(0)]], texture2d<float> T [[texture(4)]], uint2 g [[thread_position_in_grid]]) {
    int2 m = int2(T.get_width(), T.get_height()) - 1; float2 best = float2(0); float far = -1;
    for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) { float2 v = T.read(uint2(clamp(int2(g) + int2(i, j), int2(0), m))).rg; float l = dot(v, v); if (l > far) { far = l; best = v; } }
    o.write(float4(best, 0, 0), g);
}
// Light along the way of the motion while the shutter is open: what passes over a pixel, and what it passes itself; everywhere else the pixel stays what it is.
kernel void mo_blur(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> V [[texture(5)]], texture2d<float> N [[texture(6)]], constant MotionU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 sz = tsize(t), is = 1.0f / sz, x = float2(g) + 0.5f; float4 own = to_linear(e, t.read(g));
    float s = u.a.x; // share of a frame that the shutter is open
    float2 tile = u.b.xy; float2 vn = N.read(uint2(clamp(int2(x / tile), int2(0), int2(N.get_width(), N.get_height()) - 1))).rg, vx = V.sample(sLin, x * is, level(0)).rg;
    float ln = length(vn) * s, lx = length(vx) * s;
    if (ln < 0.5f) { o.write(t.read(g), g); return; }
    // what moves itself goes its own way; what stands is passed over the way of what is near
    float2 way = lx > 0.35f * ln || dot(vx, vn) < 0 && lx > 1.0f ? vx : vn; float len = length(way) * s; float2 dir = way / max(length(way), 1e-4f);
    int n = clamp(int(ceil(len)), 3, 96); if (!(n & 1)) n++;
    float4 sum = float4(0);
    for (int i = 0; i < n; i++) {
        float d = ((float(i) + 0.5f) / float(n) - 0.5f) * len; float2 y = x + dir * d; float2 vy = V.sample(sLin, y * is, level(0)).rg;
        // it comes as far as here along this way; or here is what moves, and sees what lies there
        float reach = abs(dot(vy, dir)) * s * 0.5f + 0.5f, mine = lx * 0.5f + 0.5f; float a = abs(d);
        float w = max(saturate(reach - a + 0.5f), saturate(mine - a + 0.5f));
        sum += w > 0 ? mix(own, to_linear(e, t.sample(sLin, y * is, level(0))), w) : own;
    }
    o.write(from_linear(e, sum / float(n)), g);
}
