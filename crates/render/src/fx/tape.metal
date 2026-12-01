// Damage of tape and of compression. Everything is tied to places of a frame of 1080 lines, so that previews show the same accident.
struct VhsU { float4 a; /* noise, tracking, bleed, softness */ float4 b; /* lines, jitter, output px per px@1080, height px@1080 */ float4 c; /* white, amplitude of a code, -, - */ uint4 s; /* seed, frame, -, - */ };
constant float VHS_LINES = 480;
// how far a line of the tape is out of place, px@1080; noise of a bad track in y
inline float2 vhs_line(float line, constant VhsU& u) {
    const uint S = u.s.x * 7919u + u.s.y; float x = 0, bad = 0;
    // lines tremble one by one, and in groups
    x += u.b.y * 6.0f * ((hash11(int(line), S) - 0.5f) + 1.4f * (vnoise(float2(line * 0.06f, 3.0f), S + 5u) - 0.5f));
    // a band of a bad track that travels through the frame, and what is always bad: the last lines, where the head changes
    if (u.a.y > 0) {
        const float place = fract(float(u.s.y) * 0.0031f + hash11(11, u.s.x)) * 1.3f - 0.15f, d = abs(line / VHS_LINES - place) / (0.02f + 0.06f * u.a.y), band = sstep(1.0f, 0.2f, d);
        x += u.a.y * band * (60.0f + 90.0f * (hash11(int(line / 3), S + 9u) - 0.5f)); bad = band * u.a.y;
        const float foot = sstep(0.965f, 0.99f, line / VHS_LINES) * u.a.y; x += foot * (90 * (line / VHS_LINES - 0.96f) * 25 + 30 * (hash11(int(line), S + 13u) - 0.5f)); bad = max(bad, foot * 0.8f);
    }
    return float2(x, bad);
}
inline float4 vhs_at(texture2d<float> t, float2 p, float2 to_uv, constant VhsU& u) { // p px@1080
    const float line = floor(p.y / u.b.w * VHS_LINES), row = u.b.w / VHS_LINES; const float2 d = vhs_line(line, u); const uint S = u.s.x * 104729u + u.s.y;
    // the line is one: what it shows is read from its middle, a share of it by softness
    const float y = mix(p.y, (line + 0.5f) * row, saturate(u.a.w * 1.5f)); const float2 q = float2(p.x - d.x, y);
    // brightness has few steps across a line, colour a tenth of them and late
    float yv = 0, ws = 0, al = 0; const float ys = u.a.w * 5.0f;
    for (int i = -2; i <= 2; i++) { const float w = ys > 0.05f ? exp(-0.5f * float(i * i)) : (i == 0 ? 1.0f : 0.0f); const float4 c = t.sample(sLin, (q + float2(float(i) * ys * 0.5f, 0)) * to_uv, level(0)); yv += dot(c.rgb, LUMA) * w; al += c.a * w; ws += w; }
    yv /= ws; al /= ws;
    float3 ch = float3(0); float cs = 0; const float reach = u.a.z * 34.0f;
    for (int i = -4; i <= 4; i++) { const float w = reach > 0.1f ? exp(-float(i * i) * 0.12f) : (i == 0 ? 1.0f : 0.0f); const float4 c = t.sample(sLin, (q + float2(float(i) * reach * 0.25f - reach * 0.35f, 0)) * to_uv, level(0)); ch += (c.rgb - dot(c.rgb, LUMA)) * w; cs += w; }
    float3 v = yv + ch / cs;
    // noise: grains three times as wide as they are high, more of it on a bad track; dropouts there
    const float2 cell = float2(p.x / 6.0f, line); const float n = (hash12(int2(floor(cell)), S) + hash12(int2(floor(cell * float2(2, 1))), S + 3u) - 1.0f) * 0.5f; float3 cn = float3(hash12(int2(floor(cell * float2(0.25f, 0.5f))), S + 7u), 0, hash12(int2(floor(cell * float2(0.25f, 0.5f))), S + 8u)) - float3(0.5f, 0, 0.5f); cn.g = -0.5f * (cn.r + cn.b);
    v += (n * 0.28f + cn * 0.12f) * (u.a.x * (1 + 1.5f * d.y) * u.c.y) * al;
    if (d.y > 0 && hash12(int2(floor(float2(p.x / 46.0f, line))), S + 21u) < 0.10f * d.y) v = mix(v, float3(u.c.x * al), 0.75f);
    // lines of the tube
    const float f = fract(p.y / u.b.w * VHS_LINES * 0.5f); v *= 1 - u.b.x * 0.55f * (f < 0.5f ? 0.0f : 1.0f);
    return float4(max(v, 0.0f), al);
}
kernel void tp_vhs(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant VhsU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    // pictures smaller than the pattern show its average
    const int n = int(clamp(ceil(1.6f / u.b.z), 1.0f, 4.0f)); const float2 to_uv = u.b.z / tsize(t); float4 s = float4(0);
    for (int j = 0; j < n; j++) for (int i = 0; i < n; i++) s += vhs_at(t, (float2(g) + (float2(i, j) + 0.5f) / float(n)) / u.b.z, to_uv, u);
    o.write(s / float(n * n), g);
}
// ---- blocks of 8 x 8 as a coder has them: brightness, and colour at half of the size
struct JpegU { float4 a; /* coder pixels per output pixel (1/x), step of the codes, coarse colour, size of the coder's picture x */ float4 b; };
kernel void tp_coder(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant JpegU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    // the picture on the coder's grid, as brightness and two colour differences (straight codes), alpha beside it
    const float k = u.a.x; const float2 is = 1.0f / tsize(t), p = float2(g) * k; const int n = int(clamp(ceil(k), 1.0f, 6.0f)); float4 s = float4(0);
    for (int j = 0; j < n; j++) for (int i = 0; i < n; i++) s += t.sample(sLin, (p + (float2(i, j) + 0.5f) / float(n) * k) * is, level(0));
    s /= float(n * n); const float3 v = s.a > 1e-4f ? s.rgb / s.a : float3(0); const float y = dot(v, LUMA);
    o.write(float4(y, (v.b - y) / 1.8556f, (v.r - y) / 1.5748f, s.a), g);
}
kernel void tp_half(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) { const uint2 m = uint2(t.get_width() - 1, t.get_height() - 1); float4 s = float4(0); for (uint k = 0; k < 4; k++) s += t.read(min(g * 2 + uint2(k & 1, k >> 1), m)); o.write(s * 0.25f, g); }
// how coarse the steps of a frequency are, in codes of eight bits at quality 50 %
inline float jpeg_step(uint u, uint v, bool colour) { const float f = float(u + v); return colour ? 14 + 9 * f : 10 + 4 * f + 0.6f * f * f; }
constant int FC_COLOUR [[function_constant(0)]];
kernel void tp_dct(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant JpegU& u [[buffer(0)]], uint2 l [[thread_position_in_threadgroup]], uint2 w [[threadgroup_position_in_grid]]) {
    threadgroup float4 a[64]; threadgroup float4 b[64]; const uint2 m = uint2(t.get_width() - 1, t.get_height() - 1), q = w * 8 + l; const uint i = l.y * 8 + l.x;
    a[i] = t.read(min(q, m)); threadgroup_barrier(mem_flags::mem_threadgroup);
    float cs[8]; // rows forward
    for (uint x = 0; x < 8; x++) cs[x] = cos((float(x) + 0.5f) * float(l.x) * PI2 * 0.5f / 8);
    float4 s = float4(0); for (uint x = 0; x < 8; x++) s += a[l.y * 8 + x] * cs[x]; b[i] = s * (l.x == 0 ? 0.35355339f : 0.5f); threadgroup_barrier(mem_flags::mem_threadgroup);
    for (uint y = 0; y < 8; y++) cs[y] = cos((float(y) + 0.5f) * float(l.y) * PI2 * 0.5f / 8); // columns forward
    s = float4(0); for (uint y = 0; y < 8; y++) s += b[y * 8 + l.x] * cs[y]; s *= l.y == 0 ? 0.35355339f : 0.5f;
    const float st = jpeg_step(l.x, l.y, FC_COLOUR == 1) * u.a.y; s = round(s / st) * st; a[i] = s; threadgroup_barrier(mem_flags::mem_threadgroup);
    s = float4(0); for (uint x = 0; x < 8; x++) s += a[l.y * 8 + x] * ((x == 0 ? 0.35355339f : 0.5f) * cos((float(l.x) + 0.5f) * float(x) * PI2 * 0.5f / 8)); b[i] = s; threadgroup_barrier(mem_flags::mem_threadgroup);
    s = float4(0); for (uint y = 0; y < 8; y++) s += b[y * 8 + l.x] * ((y == 0 ? 0.35355339f : 0.5f) * cos((float(l.y) + 0.5f) * float(y) * PI2 * 0.5f / 8));
    if (q.x <= m.x && q.y <= m.y) o.write(s, q);
}
// back on the picture: the coder's pixels with edges of one output pixel
inline float4 coded(texture2d<float> t, float2 p, float k) {
    const float2 b = floor(p - 0.5f) + 0.5f, f = saturate((p - b - 0.5f) * k + 0.5f), is = 1.0f / tsize(t); return t.sample(sLin, (b + f) * is, level(0));
}
kernel void tp_decoder(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> y [[texture(5)]], texture2d<float> c [[texture(6)]], constant JpegU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); const float2 p = (float2(g) + 0.5f) / u.a.x; const float yv = coded(y, p, u.a.x).r; const float2 ch = u.a.z > 0.5f ? coded(c, p * 0.5f, u.a.x * 2).gb : coded(c, p, u.a.x).gb;
    float3 v = float3(yv + 1.5748f * ch.y, 0, yv + 1.8556f * ch.x); v.g = (yv - 0.2126f * v.r - 0.0722f * v.b) / 0.7152f; o.write(float4(max(v, 0.0f) * s.a, s.a), g);
}
