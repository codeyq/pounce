// ======================================================================= FFT ocean: 3 cascades of 512²
#define ON 512
#define ON_LOG 9
struct OceanU { float4 L; /* patch sizes xyz, time */ float4 a; /* choppiness, depth, cascade, dt */ float4 f; /* foam threshold, gain, decay, - */ };
inline float2 cmul(float2 a, float2 b) { return float2(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x); }
kernel void ocean_spectrum(device const float4* h0 [[buffer(0)]], device float2* F [[buffer(1)]], constant OceanU& u [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {
    int c = int(u.a.z); float L = u.L[c]; int2 n = int2(g); n = select(n, n - ON, n >= ON / 2); float2 k = TAU / L * float2(n); float kl = length(k);
    float4 s = h0[c * ON * ON + int(g.y) * ON + int(g.x)]; float w = sqrt(9.81f * kl * tanh(min(kl * u.a.y, 20.0f)));
    float ph = w * u.L.w; float2 e = float2(cos(ph), sin(ph)); float2 h = cmul(s.xy, e) + cmul(float2(s.z, -s.w), float2(e.x, -e.y)), ih = float2(-h.y, h.x);
    float2 kn = kl > 1e-6f ? k / kl : float2(0);
    float2 Dx = ih * kn.x, Dz = ih * kn.y, dhx = ih * k.x, dhz = ih * k.y, dxx = -h * k.x * kn.x, dzz = -h * k.y * kn.y, dxz = -h * k.x * kn.y;
    uint b = g.y * ON + g.x, N2 = ON * ON;
    #define PACK(A, B) (A + float2(-B.y, B.x))
    F[b] = PACK(Dx, Dz); F[N2 + b] = PACK(h, dxz); F[2 * N2 + b] = PACK(dhx, dhz); F[3 * N2 + b] = PACK(dxx, dzz);
}
// one thread per line: g.x = line, g.y = field; dir 0 rows, 1 columns
kernel void ocean_fft(device float2* F [[buffer(0)]], constant uint& dir [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float2 a[ON], b[ON]; uint base = g.y * ON * ON + (dir == 0 ? g.x * ON : g.x), st = dir == 0 ? 1 : ON;
    for (int i = 0; i < ON; i++) a[i] = F[base + uint(i) * st];
    // Stockham radix-2, inverse transform (positive exponent), unnormalised
    for (int s = 0; s < ON_LOG; s++) {
        int m = 1 << s, l = ON >> (s + 1); thread float2* x = (s & 1) ? b : a; thread float2* y = (s & 1) ? a : b;
        for (int j = 0; j < l; j++) { float an = TAU * float(j) / float(2 * l); float2 w = float2(cos(an), sin(an)); for (int k = 0; k < m; k++) { float2 p = x[k + j * m], q = x[k + j * m + l * m]; y[k + 2 * j * m] = p + q; y[k + (2 * j + 1) * m] = cmul(p - q, w); } }
    }
    thread float2* r = (ON_LOG & 1) ? b : a;
    for (int i = 0; i < ON; i++) F[base + uint(i) * st] = r[i];
}
kernel void ocean_maps(device const float2* F [[buffer(0)]], texture2d<float, access::write> disp [[texture(0)]], texture2d<float, access::write> slope [[texture(1)]], texture2d<float, access::write> mom [[texture(2)]],
                       texture2d<float> foamIn [[texture(3)]], texture2d<float, access::write> foamOut [[texture(4)]], constant OceanU& u [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    uint b = g.y * ON + g.x, N2 = ON * ON; float lam = u.a.x;
    float2 f0 = F[b], f1 = F[N2 + b], f2 = F[2 * N2 + b], f3 = F[3 * N2 + b];
    disp.write(float4(f0.x * lam, f1.x, f0.y * lam, 0), g);
    float2 sl = f2 / max(1 + lam * f3, 0.25f); sl = clamp(sl, -2.5f, 2.5f);
    float J = (1 + lam * f3.x) * (1 + lam * f3.y) - sq(lam * f1.y);
    slope.write(float4(sl, J, 0), g); mom.write(float4(sl.x * sl.x, sl.y * sl.y, sl.x * sl.y, 0), g);
    float fo = foamIn.read(g).r; float add = saturate((u.f.x - J) * u.f.y); fo = max(fo * exp(-u.a.w * u.f.z), add);
    foamOut.write(float4(fo, 0, 0, 1), g);
}
struct Ocean { texture2d<float> d0, d1, d2, s0, s1, s2, m0, m1, m2, f0, f1; float3 L; };
// displacement of the undisplaced point q (x, height, z); n = number of cascades
inline float3 ocean_disp(thread const Ocean& O, float2 q, int n, float lod) {
    float3 d = O.d0.sample(sLinR, q / O.L.x, level(lod)).xyz; if (n > 1) d += O.d1.sample(sLinR, q / O.L.y, level(lod + 3.1f > 0 ? max(lod + 3.1f, 0.0f) : 0.0f)).xyz; if (n > 2) d += O.d2.sample(sLinR, q / O.L.z, level(max(lod + 6.0f, 0.0f))).xyz; return d;
}
// height of the surface above world point x; q returns the undisplaced coordinate
inline float ocean_h(thread const Ocean& O, float2 x, int n, float lod, thread float2& q) { q = x; float3 d = float3(0); for (int i = 0; i < 3; i++) { d = ocean_disp(O, q, n, lod); q = x - d.xz; } return ocean_disp(O, q, n, lod).y; }
