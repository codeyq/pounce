// ======================================================================= layer shader: source -> node space -> nodes -> output space -> composite
struct NodeU {
    float4x4 bal;             // 3x3 exposure/white balance in linear node RGB (w unused)
    float4x4 mixer;           // RGB mixer
    float4 lift, invGamma, gain, offset;
    float4 logSh, logMid, logHi, logRange;      // range: low, high, soft, -
    float4 hdrGlobal;         // rgb stops, w sat
    float4 tone;              // contrast, pivot, saturation, colorBoost
    float4 hueRot;            // cos, sin, lumMix, softLow
    float4 recov;             // shadows, highlights, softHigh, mono
    float4 qualHue, qualSat, qualLum, qualR, qualG, qualB, qualClean;
    float4 key;               // gain, offset, invert, mix
    float4 lutInfo;           // index, mix, preserveLum, qualMode
    int4 curveA;              // y, r, g, b offsets (-1 none)
    int4 curveB;              // hueHue, hueSat, hueLum, lumSat
    int4 curveC;              // satSat, satLum, tone zones (zones.rs), how the key that is connected and the own one become one (key_join)
    uint4 win;                // first, count, qualInvert, flags
    float4 spare;             // as long as XformU
};
struct WinU { uint4 a; /* type, op, invert, pointStart */ float4 c; /* center xy, size xy */ float4 r; /* cos, sin, opacity, aspect */ float4 soft; uint4 b; /* pointCount */ };
struct OpU { uint4 a; };  // x: type | node<<8, y: src regs (8 bit each), z: dst | keyReg<<8 | nsrc<<16 | blend<<24, w: feature flags
// op types: 0 corrector, 1 parallel, 2 layer, 3 combiner; with EXT_OPS also 4 colour space transform, 5 corrector with separate inputs
// (y = in | original<<8 | key source<<16 | external key<<24), 6 load image w into dst, 7 channel w as mono, 8 key only (y as 5)

enum { F_BALANCE = 1u, F_LGG = 2u, F_OFFSET = 4u, F_LOG = 8u, F_HDR = 16u, F_CONTRAST = 32u, F_SAT = 64u, F_HUE = 128u, F_BOOST = 256u, F_RECOV = 512u, F_MIXER = 1024u,
       F_CURVE_Y = 2048u, F_CURVE_RGB = 4096u, F_HUECURVES = 8192u, F_LUT = 16384u, F_QUAL = 32768u, F_WIN = 65536u, F_SOFTCLIP = 131072u, F_LUMMIX = 262144u, F_KEYIN = 524288u,
       F_EXTQ = 1048576u /* qualifier comes from a register */, F_EXTK = 2097152u /* finished key comes from a register */, F_RAWQ = 4194304u /* key-only op: unclean qualifier, nothing else */, F_KEYSRC = 8388608u /* qualifier reads its own input */,
       F_TONE = 16777216u /* the node space is a log of its own: limits of tone are codes of `tone_code` */, F_GAMMA = 33554432u /* with F_LGG: a gamma that is not 1 */, F_WARP = 67108864u /* colours taken to others: n.spare */, F_SLICE = 134217728u /* vectors of hue: n.mixer[3].x */,
       F_PICTURE = 268435456u /* of a picture that was made for a display: n.mixer[3].w */, F_SKIN = 536870912u /* with F_BOOST: less of skin */,
       F_SEEN = 1073741824u /* the qualifier is given codes of sRGB, as they are seen */, F_BRIGHT = 2147483648u /* with F_HUECURVES: hues by bright_hsv */ };

// What a node has, as a program knows it that is compiled for its nodes (grade::shape): what it has not is left out of the code. S_ASK: the node is asked
// (the interpreter). Curves of hue, channels, tables of zones; from S_KEY the kind of the key (2 bits), from S_JOIN how keys become one (3), from S_WINS what
// the windows are (3): 0 anything, 1 one circle, 2 one rectangle, 3 one gradient, 4 several of these; none of them tilted; from S_FIRST where they stand
// (5), 31: the node is asked (what is read at a place that is known costs a program nothing). S_OPEN: the key is used as it is found.
enum { S_HH = 1u, S_HS = 2u, S_HL = 4u, S_LS = 8u, S_SS = 16u, S_SL = 32u, S_R = 64u, S_G = 128u, S_B = 256u, S_ZONES = 512u, S_PERCEPTUAL = 1024u, S_KEY = 11u, S_JOIN = 13u, S_WINS = 16u, S_FIRST = 19u, S_OPEN = 16777216u, S_ASK = 2147483648u };
inline bool has(uint S, uint bit, bool asked) { return (S & S_ASK) ? asked : (S & bit) != 0; }
inline uint key_kind(uint S, constant NodeU& n) { return (S & S_ASK) ? uint(n.lutInfo.w) : (S >> S_KEY) & 3u; }
inline uint wins_are(uint S) { return (S & S_ASK) ? 0u : (S >> S_WINS) & 7u; }
inline uint wins_from(uint S, constant NodeU& n) { return (S & S_ASK) || ((S >> S_FIRST) & 31u) == 31u ? n.win.x : (S >> S_FIRST) & 31u; }
struct LayerU {
    float3x3 dst2src;         // output pixel -> layer uv (homogeneous)
    float4 srcRect;           // crop rect in luma texture uv (x, y, w, h)
    float4 chroma;            // as srcRect, of the chroma plane (siting included)
    float3x3 yuv;             // Y'CbCr -> R'G'B'
    float4 yuvOff;            // offsets y, cb, cr ; w = sample scale (16-bit container -> code)
    float3x3 srcToNode;       // linear source gamut -> linear node gamut
    float3x3 nodeToOut;       // linear node gamut -> linear Rec.709, the reference of hue/sat/lum keys
    float4 misc;              // linear gain, opacity, edge softness (layer uv px), lut mix
    float4 crop;              // crop in layer uv: l, t, r, b
    float4 outSize;           // output w, h, 1/w, 1/h
    float4 layerSize;         // layer w, h in output pixels (for AA), aspect, look mix
    uint4 kinds;              // srcKind, taps, blend, outStage
    uint4 flags;              // homographies per stabilised frame, orientation (rot90 count | mirror<<2), alphaMode (0 opaque 1 straight 2 premul), opCount
    float4 cubic;             // the cubic kernel's slope at 1 (-0.5: Catmull-Rom, lower: sharper), colour samples per axis; in reductions: how much of them is light (1), then
    float4 ext;               // second frame mix, lens distortion, distortion aspect, source pixel size (for adaptive taps)
    uint4 ext2;               // motion blur samples, stage stores, source alpha slot + 1, store that carries the source alpha + 1
    uint4 stores[2];          // registers written by a stage
    TF srcTf, nodeTf, outTf;
    DrtU drt;
    float3x3 lutToOut;        // linear LUT output gamut -> linear output gamut (inverse rendering: linear display gamut)
    float3x3 fromDisplay;     // inverse rendering: linear display gamut -> linear output gamut
    float3x3 lookIn, lookOut; // looks on HDR outputs: light of the output (1 = 203 nits) <-> linear Rec.709, 1 = paper white
    float4 stay, staySoft;    // a crop that stays in the frame: l, t, r, b in output pixels; width of its soft edge in x; y: pixels of the picture per pixel of the frame that it is sized in (0: it is not); zw: where the part of the frame begins that is drawn
    float3x3 apToNode;        // with FC_BITS & 131072: linear AP1 -> linear node gamut (srcToNode goes to AP1)
    uint4 strip;              // x: the row of the target that the first one of what is drawn into is (`LayerDraw::encode_rows`); y: the image of the source alpha has it alone; z: the second term of a lens (with FC_BITS & 256), the bits of a float
};
enum { SRC_YUV = 0, SRC_YUVA = 1, SRC_RGBA = 2, SRC_BAYER = 3, SRC_DST = 4, SRC_NODE = 5, SRC_SNAP = 6 /* processed copy of the target */, SRC_MOVED = 7 /* the same, moved: t1 is what was moved, t2 how much of every point it covers */ };
enum { OUT_NONE = 0, OUT_DRT = 1, OUT_LUT = 2, OUT_CONVERT = 3 };

struct VOut { float4 pos [[position]]; };
vertex VOut full_vs(uint i [[vertex_id]]) { float2 u = float2((i << 1) & 2, i & 2); return VOut{float4(u * float2(2, -2) + float2(-1, 1), 0, 1)}; }

constexpr sampler sLin(filter::linear, address::clamp_to_edge, coord::normalized);

inline float sm(float a, float b, float x) { return smoothstep(a, b, x); }
// limits at the end of the scale are open: a key up to 1 includes white
inline float band(float x, float4 r) { return (r.x <= 0.0f ? 1.0f : sm(r.x - r.z - 1e-5f, r.x + 1e-5f, x)) * (r.y >= 1.0f ? 1.0f : 1.0f - sm(r.y - 1e-5f, r.y + r.w + 1e-5f, x)); }

// what the viewer roughly sees: used for hue/sat/lum keys so that they behave the same for every node space
inline float3 key_color(constant LayerU& u, float3 c, uint tfk) {
    if (tfk == TF_GAMMA || tfk == TF_PIECEWISE) return saturate(c);
    float3 l = max(u.nodeToOut * tf_decode(tfk, u.nodeTf.k, c), 0.0f);
    l = l * 1.6f; l = l / (l + 0.8f) * 1.35f;
    return pow(saturate(l), 0.4545f);
}
// how light a colour of sRGB looks, 0 black to 1 white: L* and what a colour adds to it (keyed.rs)
inline float seen_light(float3 c) {
    float3 v = saturate(c), l = select(pow((v + 0.055f) / 1.055f, 2.4f), v / 12.92f, v <= 0.04045f);
    float3 x = float3(dot(float3(0.4338f, 0.3763f, 0.1899f), l), dot(float3(0.2127f, 0.7151f, 0.0722f), l), dot(float3(0.0178f, 0.1095f, 0.8727f), l));
    x = select(pow(max(x, 1e-6f), 1.0f / 3.0f), 7.787f * x + 16.0f / 116.0f, x <= 0.008856f);
    float L = 116.0f * x.y - 16.0f; float2 ab = float2(500.0f * (x.x - x.y), 200.0f * (x.y - x.z)); float C = length(ab);
    if (C > 1e-3f) L += (2.5f - 0.025f * L) * (0.116f * sqrt(saturate(0.5f - 0.5f * ab.y / C)) + 0.085f) * C * saturate(L / 40.0f);
    return saturate(L * 0.01f);
}
// its hue and saturation. A black that is one by a step of 8 bits has none, whatever its channels differ by (the last bit of a float is as saturated as a colour)
inline float3 key_hsv(float3 kc) { float3 h = rgb2hsv(kc); h.y *= sm(1.0f / 255.0f, 2.0f / 255.0f, h.z); return h; }
// the same whatever the light is: what is brighter than white has the hue that it has in the shade. (Clipped channel by channel an orange glow is a yellow and then white, and a blue that is stronger than
// a display has it is a cyan as soon as its green is more than nothing: a curve of hue draws a ring there.)
inline float3 bright_hsv(constant LayerU& u, float3 c, uint tfk, float3 kc) {
    if (tfk == TF_GAMMA || tfk == TF_PIECEWISE) return key_hsv(kc);
    float3 l = u.nodeToOut * tf_decode(tfk, u.nodeTf.k, c); float a = max3(l.r, l.g, l.b); if (a <= 0.0f) return key_hsv(kc);
    float3 d = 1.0f - l / a; d = select(d, 1.0f - 0.2f * exp((0.8f - d) * 5.0f), d > 0.8f);
    float3 h = rgb2hsv(pow(1.0f - d, 0.4545f)); h.y *= sm(1.0f / 255.0f, 2.0f / 255.0f, max3(kc.r, kc.g, kc.b)); return h;
}
// pictures a program reads: node images by pixel, masks of windows (frame-sized)
#ifdef EXT_OPS
typedef array<texture2d<float>, 8> Imgs;
typedef array<texture2d<float>, 8> Mattes;
#define IMG_PARAM , uint2 px, Imgs imgs, Mattes mattes
#define IMG_ARG , px, imgs, mattes
#else
#define IMG_PARAM
#define IMG_ARG
#endif
inline float window_mask(constant WinU& w, float2 uv, constant float2* pts, uint are IMG_PARAM) {
    if (are == 0 && (w.a.z >> 1)) { // tilted: back to where it is flat (WinU::a.z: 1 = inverted, from 2 on: where its matrix stands among the points)
        constant float2* h = pts + ((w.a.z >> 1) - 1); float3 p = float3(uv, 1); float z = dot(float3(h[3], h[4].x), p);
        if (z <= 1e-4f) return w.a.z & 1 ? w.r.z : 0.0f; // past its horizon
        uv = float2(dot(float3(h[0], h[1].x), p), dot(float3(h[1].y, h[2]), p)) / z;
    }
    float asp = w.r.w; float2 q = (uv - w.c.xy) * float2(asp, 1);
    q = float2(q.x * w.r.x + q.y * w.r.y, -q.x * w.r.y + q.y * w.r.x);
    float m = 0;
    switch (are == 0 || are == 4 ? w.a.x : are == 1 ? 0u : are == 2 ? 1u : 4u) {
        case 0: { float2 p = q / max(w.c.zw * float2(asp, 1), 1e-5f); float d = length(p); m = 1.0f - sm(1.0f - w.soft.x, 1.0f + w.soft.y, d); break; }
        case 1: { float2 p = q / max(w.c.zw * float2(asp, 1), 1e-5f); float4 e = float4(-p.x, p.x, -p.y, p.y) - 1.0f; float4 s = max(w.soft, 1e-4f); float4 k = 1.0f - smoothstep(-s, s, e); m = k.x * k.y * k.z * k.w; break; }
        case 4: { float s = max(w.soft.x + w.soft.y, 1e-4f); m = 1.0f - sm(-s, s, q.y); break; }
#ifdef EXT_OPS
        case 5: m = mattes[w.b.y & 7].sample(sLin, uv).r; break;
#endif
        default: { // polygon (bezier is flattened on the CPU): signed distance in aspect-corrected space, in the space of the outline (shape.rs)
            if (are != 0) break;
            constant float2* s = pts + w.a.w; uint n = w.b.x, dim = w.b.w; float d = 1e9f;
            float2 f = uv * float2(asp, 1) - w.soft.zw, p = float2(f.x * w.r.x + f.y * w.r.y, f.y * w.r.x - f.x * w.r.y), g = (p - w.c.xy) * w.c.zw;
            if (!(all(g >= 0) && all(g < float(dim)))) break;
            float2 cell = s[w.b.z + uint(g.y) * dim + uint(g.x)];
            if (cell.x < 0) { m = cell.x == -2 ? 1.0f : 0.0f; break; }
            uint count = uint(cell.y) >> 1; bool in = uint(cell.y) & 1;
            for (uint k = 0; k < count; k++) {
                float2 l = s[uint(cell.x) + k / 2]; uint i = uint(k & 1 ? l.y : l.x);
                float2 a = s[i], b = s[i == 0 ? n - 1 : i - 1], e = b - a, v = p - a;
                float2 t = v - e * saturate(dot(v, e) / max(dot(e, e), 1e-12f)); d = min(d, dot(t, t));
                if ((a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x) in = !in;
            }
            float sd = (in ? -1.0f : 1.0f) * sqrt(d) * as_type<float>(w.b.y); m = 1.0f - sm(-w.soft.x - 1e-4f, w.soft.y + 1e-4f, sd); break;
        }
    }
    if (w.a.z & 1) m = 1.0f - m;
    return m * w.r.z;
}

// qualifier matte of a colour as the viewer sees it (kc, hsv), after clean black / clean white
// a colour as it is seen in the axes of a key space (grade::key_axes)
inline float3 key_axes(float3 c, float3 hsv, int sp) {
    if (sp == 1) { float y = dot(c, LUMA); return float3(0.5f * y, (c.b - y) / 1.8556f, (c.r - y) / 1.5748f); }
    if (sp == 2) {
        float3 l = pow(max(c, 0.0f), 2.2f);
        l = pow(max(float3(dot(float3(0.4122214708f, 0.5363325363f, 0.0514459929f), l), dot(float3(0.2119034982f, 0.6806995451f, 0.1073969566f), l), dot(float3(0.0883024619f, 0.2817188376f, 0.6299787005f), l)), 0.0f), 1.0f / 3.0f);
        return float3(0.5f * dot(l, float3(0.2104542553f, 0.7936177850f, -0.0040720468f)), 2.5f * dot(l, float3(1.9779984951f, -2.4285922050f, 0.4505937099f)), 2.5f * dot(l, float3(0.0259040371f, 0.7827717662f, -0.8086757660f)));
    }
    if (sp == 3) { float a = hsv.x * PI2; return float3(0.5f * hsv.y * cos(a), 0.5f * hsv.y * sin(a), 0.5f * hsv.z); }
    return c;
}
// the key by volume: around the nearest of the colours that are in it, and not where one that was taken out is nearer
inline float volume_key(float3 kc, float3 hsv, constant NodeU& n, constant float* cv) {
    int na = int(n.qualHue.y), ns = int(n.qualHue.z); if (na == 0) return 0;
    constant packed_float3* p = reinterpret_cast<constant packed_float3*>(cv + int(n.qualHue.x)); float3 x = key_axes(kc, hsv, int(n.qualHue.w)); float da = 1e9f, ds = 1e9f;
    for (int i = 0; i < na; i++) { float3 d = x - float3(p[i]); da = min(da, dot(d, d)); }
    for (int i = 0; i < ns; i++) { float3 d = x - float3(p[na + i]); ds = min(ds, dot(d, d)); }
    da = sqrt(da); float k = 1.0f - sm(n.qualSat.x, n.qualSat.x + n.qualSat.y + 1e-4f, da);
    if (ns > 0) { float w = 0.5f * n.qualSat.y + 1e-4f; k *= sm(-w, w, sqrt(ds) - da); }
    return k;
}
inline float node_qual(float3 kc, float3 hsv, constant NodeU& n, uint F, uint S, constant float* cv, bool clean) {
    float q = 1, l = (F & F_SEEN) ? seen_light(kc) : dot(kc, LUMA); uint m = key_kind(S, n); float4 lum = n.qualLum; if (F & F_SEEN) lum.zw += 0.015f; // (a limit without softness has no steps)
    if (m == 0) { float d = abs(fract(hsv.x - n.qualHue.x + 0.5f) - 0.5f), hw = n.qualHue.y * 0.5f; q = (hw >= 0.499f ? 1.0f : 1.0f - sm(hw, hw + n.qualHue.z + 1e-4f, d)) * band(hsv.y, n.qualSat) * band(l, lum); if (hw < 0.499f) q *= sm(0.0f, 0.03f, hsv.y); }
    else if (m == 3) q = volume_key(kc, hsv, n, cv);
    else if (m == 1) q = band(kc.r, n.qualR) * band(kc.g, n.qualG) * band(kc.b, n.qualB);
    else q = band(l, lum);
    return clean ? saturate((q - n.qualClean.y) / max(n.qualClean.z - n.qualClean.y, 1e-3f)) : q;
}
inline float node_windows(float2 uv, constant NodeU& n, uint S, constant WinU* wins, constant float2* pts IMG_PARAM) {
    uint are = wins_are(S), count = are >= 1 && are <= 3 ? 1u : n.win.y, from = wins_from(S, n);
    float a = wins[from].a.y == 0 ? 0.0f : 1.0f;
    for (uint i = 0; i < count; i++) { constant WinU& w = wins[from + i]; float m = window_mask(w, uv, pts, are IMG_ARG); a = w.a.y == 0 ? max(a, m) : w.a.y == 1 ? a * (1 - m) : a * m; }
    return a;
}
// the node's own key (1 without a qualifier and windows) and the one that is connected: 1 add, 2 subtract, 3 the larger, 4 the smaller; else their product
inline float key_join(float own, float in, int how) {
    switch (how) { case 1: return saturate(own + in); case 2: return saturate(own - in); case 3: return max(own, in); case 4: return min(own, in); default: return own * in; }
}
// the wheels in the hue plane of Oklab (grade::perceptual_wheels): a table of stops, colour and saturation over the tones, and the matrices behind it
inline float3 hdr_perceptual(float3 l, constant NodeU& n, constant float* cv) {
    constant packed_float4* z = reinterpret_cast<constant packed_float4*>(cv + n.curveC.z); constant float* m = cv + n.curveC.z + 4096;
    float st = log2(max(dot(l, float3(m[18], m[19], m[20])), 1e-7f) / 0.18f);
    float p = clamp((st + 21.0f) * (1023.0f / 40.0f), 0.0f, 1023.0f); int i = min(int(p), 1022); float4 e = mix(float4(z[i]), float4(z[i + 1]), p - float(i));
    l *= exp2(e.x + n.hdrGlobal.x);
    float3 c = float3(dot(float3(m[0], m[1], m[2]), l), dot(float3(m[3], m[4], m[5]), l), dot(float3(m[6], m[7], m[8]), l)); c = sign(c) * pow(abs(c), 1.0f / 3.0f);
    float L = dot(c, float3(0.2104542553f, 0.7936177850f, -0.0040720468f));
    float2 ab = float2(dot(c, float3(1.9779984951f, -2.4285922050f, 0.4505937099f)), dot(c, float3(0.0259040371f, 0.7827717662f, -0.8086757660f)));
    ab = (ab + L * (e.yz + n.hdrGlobal.yz)) * (e.w * n.hdrGlobal.w);
    c = float3(L + 0.3963377774f * ab.x + 0.2158037573f * ab.y, L - 0.1055613458f * ab.x - 0.0638541728f * ab.y, L - 0.0894841775f * ab.x - 1.2914855480f * ab.y); c = c * c * c;
    return float3(dot(float3(m[9], m[10], m[11]), c), dot(float3(m[12], m[13], m[14]), c), dot(float3(m[15], m[16], m[17]), c));
}
// a field of 65 by 65 displacements over -1 to 1 (warp::Field), through its vertices
inline float2 warp_at(constant float* t, float2 p) {
    float2 q = clamp((p * 0.5f + 0.5f) * 64.0f, 0.0f, 64.0f); int2 b = min(int2(q), 63); float2 f = q - float2(b), f2 = f * f, f3 = f2 * f;
    float2 w0 = -0.5f * f3 + f2 - 0.5f * f, w1 = 1.5f * f3 - 2.5f * f2 + 1, w2 = -1.5f * f3 + 2 * f2 + 0.5f * f, w3 = 0.5f * f3 - 0.5f * f2; float2 o = float2(0);
    for (int j = 0; j < 4; j++) for (int i = 0; i < 4; i++) { int2 v = clamp(b + int2(i - 1, j - 1), 0, 64); constant float* d = t + (v.y * 65 + v.x) * 2; o += float2(d[0], d[1]) * ((i == 0 ? w0.x : i == 1 ? w1.x : i == 2 ? w2.x : w3.x) * (j == 0 ? w0.y : j == 1 ? w1.y : j == 2 ? w2.y : w3.y)); }
    return o;
}
// points that are finer than that: how many, then place, 1 / range and displacement of each (warp.rs `bump`)
inline float2 warp_near(constant float* t, float2 p) {
    float2 o = float2(0); int n = int(t[0]); t += 1;
    for (int i = 0; i < n; i++, t += 5) { float r = length(p - float2(t[0], t[1])) * t[2]; if (r < 1) { float k = 1 - r; k *= k; o += float2(t[3], t[4]) * (k * k * (4 * r + 1)); } }
    return o;
}
// warp.rs: light of the node through its planes of colours; the hue plane of Oklab by shares of the lightness (0.8 is saturation 1), lightness up to 1.5
inline float3 color_warp(float3 l, constant NodeU& n, constant float* cv) {
    constant float* m = cv + int(n.spare.x); int which = int(n.spare.y);
    float3 c = float3(dot(float3(m[0], m[1], m[2]), l), dot(float3(m[3], m[4], m[5]), l), dot(float3(m[6], m[7], m[8]), l)); c = sign(c) * pow(abs(c), 1.0f / 3.0f);
    float L = dot(c, float3(0.2104542553f, 0.7936177850f, -0.0040720468f)); if (L <= 1e-3f) return l;
    float2 r = float2(dot(c, float3(1.9779984951f, -2.4285922050f, 0.4505937099f)), dot(c, float3(0.0259040371f, 0.7827717662f, -0.8086757660f))) / (0.8f * L);
    constant float* t = m + 18;
    if (which & 5) {
        float2 d = float2(0);
        if (which & 1) { d = warp_at(t, r); t += 65 * 65 * 2; }
        if (which & 4) { d += warp_near(t, r); t += 1 + 5 * int(t[0]); }
        r += d;
    }
    if (which & 10) {
        float2 q = float2(dot(r, n.spare.zw), L * (2.0f / 1.5f) - 1), d = float2(0);
        if (which & 2) { d = warp_at(t, q); t += 65 * 65 * 2; }
        if (which & 8) d += warp_near(t, q);
        r += n.spare.zw * d.x; L = max(L + d.y * 0.75f, 0.0f);
    }
    float2 ab = r * (0.8f * L);
    c = float3(L + 0.3963377774f * ab.x + 0.2158037573f * ab.y, L - 0.1055613458f * ab.x - 0.0638541728f * ab.y, L - 0.0894841775f * ab.x - 1.2914855480f * ab.y); c = c * c * c;
    return float3(dot(float3(m[9], m[10], m[11]), c), dot(float3(m[12], m[13], m[14]), c), dot(float3(m[15], m[16], m[17]), c));
}
// slice.rs: light of the node by seven vectors of hue, in a subtractive model: hue turns, what the dyes hold back of the darker channels grows or shrinks, and the whole gets denser
inline float3 color_slice(float3 l, constant float* m) {
    float3 c = float3(dot(float3(m[0], m[1], m[2]), l), dot(float3(m[3], m[4], m[5]), l), dot(float3(m[6], m[7], m[8]), l)); c = sign(c) * pow(abs(c), 1.0f / 3.0f);
    float L = dot(c, float3(0.2104542553f, 0.7936177850f, -0.0040720468f)); if (L <= 1e-3f) return l;
    float2 ab = float2(dot(c, float3(1.9779984951f, -2.4285922050f, 0.4505937099f)), dot(c, float3(0.0259040371f, 0.7827717662f, -0.8086757660f)));
    float g = smoothstep(0.02f, 0.12f, length(ab) / (0.8f * L)); if (g <= 0.0f) return l;
    float h = atan2(ab.y, ab.x) * (180.0f / M_PI_F); if (h < 0) h += 360.0f; h = min(h, 359.999f); int i = int(h); constant float* t = m + 18 + i * 3; float f = h - float(i);
    float3 v = mix(float3(t[0], t[1], t[2]), float3(t[3], t[4], t[5]), f) * g;
    float a = v.z * (M_PI_F / 180.0f), cs = cos(a), sn = sin(a); ab = float2(ab.x * cs - ab.y * sn, ab.x * sn + ab.y * cs);
    c = float3(L + 0.3963377774f * ab.x + 0.2158037573f * ab.y, L - 0.1055613458f * ab.x - 0.0638541728f * ab.y, L - 0.0894841775f * ab.x - 1.2914855480f * ab.y); c = c * c * c;
    if (v.z != 0) l = float3(dot(float3(m[9], m[10], m[11]), c), dot(float3(m[12], m[13], m[14]), c), dot(float3(m[15], m[16], m[17]), c));
    float3 d = -log2(max(l, 1e-6f)); float least = min3(d.x, d.y, d.z);
    return exp2(-(least + v.x + (d - least) * (1.0f + v.y)));
}
// the same, told by `look`: what has less of its colour beside an edge than around it (a lens and a camera take some of it) changes as much as what is around it
inline float3 color_slice_even(float3 l, float3 look, constant float* m) {
    float3 q = float3(dot(float3(m[0], m[1], m[2]), look), dot(float3(m[3], m[4], m[5]), look), dot(float3(m[6], m[7], m[8]), look)); q = sign(q) * pow(abs(q), 1.0f / 3.0f);
    float QL = dot(q, float3(0.2104542553f, 0.7936177850f, -0.0040720468f)); if (QL <= 1e-3f) return l;
    float2 qab = float2(dot(q, float3(1.9779984951f, -2.4285922050f, 0.4505937099f)), dot(q, float3(0.0259040371f, 0.7827717662f, -0.8086757660f)));
    float g = smoothstep(0.02f, 0.12f, length(qab) / (0.8f * QL)); if (g <= 0.0f) return l;
    float h = atan2(qab.y, qab.x) * (180.0f / M_PI_F); if (h < 0) h += 360.0f; h = min(h, 359.999f); int i = int(h); constant float* t = m + 18 + i * 3; float f = h - float(i);
    float3 v = mix(float3(t[0], t[1], t[2]), float3(t[3], t[4], t[5]), f) * g;
    if (v.z != 0) {
        float3 c = float3(dot(float3(m[0], m[1], m[2]), l), dot(float3(m[3], m[4], m[5]), l), dot(float3(m[6], m[7], m[8]), l)); c = sign(c) * pow(abs(c), 1.0f / 3.0f);
        float L = dot(c, float3(0.2104542553f, 0.7936177850f, -0.0040720468f)); float2 ab = float2(dot(c, float3(1.9779984951f, -2.4285922050f, 0.4505937099f)), dot(c, float3(0.0259040371f, 0.7827717662f, -0.8086757660f)));
        float a = v.z * (M_PI_F / 180.0f), cs = cos(a), sn = sin(a); ab = float2(ab.x * cs - ab.y * sn, ab.x * sn + ab.y * cs);
        c = float3(L + 0.3963377774f * ab.x + 0.2158037573f * ab.y, L - 0.1055613458f * ab.x - 0.0638541728f * ab.y, L - 0.0894841775f * ab.x - 1.2914855480f * ab.y); c = c * c * c;
        l = float3(dot(float3(m[9], m[10], m[11]), c), dot(float3(m[12], m[13], m[14]), c), dot(float3(m[15], m[16], m[17]), c));
    }
    float3 d = -log2(max(l, 1e-6f)); float least = min3(d.x, d.y, d.z);
    return exp2(-(least + v.x + (d - least) * (1.0f + v.y)));
}
// hue and saturation as skin has them, whatever its tone
inline float like_skin(float3 hsv) { const float h = hsv.x < 0.5f ? hsv.x : hsv.x - 1.0f; return sm(-0.045f, 0.02f, h) * (1.0f - sm(0.10f, 0.17f, h)) * sm(0.02f, 0.11f, hsv.y) * (1.0f - 0.6f * sm(0.65f, 0.9f, hsv.y)); }
// pictures.rs: exposure and contrast of a picture that was made for a display; `l`: light of the node
inline float3 rows3(constant float* m, float3 v) { return float3(dot(float3(m[0], m[1], m[2]), v), dot(float3(m[3], m[4], m[5]), v), dot(float3(m[6], m[7], m[8]), v)); }
inline float3 picture_gain(constant float* t, float3 x) {
    const float3 p = clamp((log2(max(x, 1e-7f) / 0.18f) + 14.0f) * t[256], 0.0f, 254.999f), f = fract(p); const int3 i = int3(p);
    return exp2(float3(mix(t[i.x], t[i.x + 1], f.x), mix(t[i.y], t[i.y + 1], f.y), mix(t[i.z], t[i.z + 1], f.z)));
}
// what is brighter than white, or has less than nothing of a colour, gets paler until it has not (not more than it had when it came)
inline float3 picture_fit(float3 v, float lo, float hi) {
    const float y = clamp(dot(v, LUMA), 0.0f, hi), a = max3(v.r, v.g, v.b), b = min3(v.r, v.g, v.b); float k = 1.0f;
    if (a > hi) k = (hi - y) / max(a - y, 1e-6f);
    if (b < lo) k = min(k, (y - lo) / max(y - b, 1e-6f));
    return k < 1.0f ? y + (v - y) * max(k, 0.0f) : v;
}
inline float3 picture_tone(float3 l, constant float* m) {
    const float3 v = rows3(m + 1, l); const float hi = max3(v.r, v.g, v.b), lo = min3(v.r, v.g, v.b), y = max(dot(v, LUMA), 0.0f);
    const float3 g = picture_gain(m + 19, float3(abs(hi), abs(lo), y)); const float3 b = picture_fit(v * g.z, min(lo, 0.0f), max(hi, m[276]));
    const float th = hi * g.x, tl = lo * g.y; const float3 a = hi - lo > 1e-6f ? tl + (th - tl) * (v - lo) / (hi - lo) : v * g.x;
    return rows3(m + 10, mix(b, a, m[0]));
}
inline float3 tones_rows(constant packed_float4* z, float3 v) { return float3(dot(float3(z[0].z, z[1].z, z[2].z), v), dot(float3(z[3].z, z[4].z, z[5].z), v), dot(float3(z[6].z, z[7].z, z[8].z), v)); }
// one corrector node: `in` is graded, the result is mixed over `orig` by the key (qualifier looks at `ks`)
inline float4 corrector(float4 in, float4 orig, float4 ks, float ext, float keyMul, float2 uv, constant LayerU& u, constant NodeU& n, uint F, uint S, uint tfk, constant WinU* wins, constant float2* pts, constant float* cv, array<texture3d<float>, 8> luts IMG_PARAM) {
    float3 c = in.rgb, kc = float3(0), hsv = float3(0);
    if (F & (F_QUAL | F_HUECURVES | F_BOOST)) { kc = key_color(u, c, tfk); hsv = (F & F_BRIGHT) ? bright_hsv(u, c, tfk, kc) : key_hsv(kc); }
    if (F & (F_BALANCE | F_HDR | F_RECOV | F_PICTURE)) {
        float3 l = tf_decode(tfk, u.nodeTf.k, c);
        if (F & F_BALANCE) l = (n.bal * float4(l, 0)).rgb;
        if (F & F_PICTURE) l = picture_tone(l, cv + int(n.mixer[3].w));
        if (F & (F_HDR | F_RECOV)) {
            float Y = max(dot(l, LUMA), 1e-7f), st = log2(Y / 0.18f);
            float3 g = float3(0); float s = 1;
            if ((F & F_HDR) && has(S, S_PERCEPTUAL, n.logRange.w > 0)) l = hdr_perceptual(l, n, cv);
            else if (F & F_HDR) {
                g = n.hdrGlobal.rgb; s = n.hdrGlobal.w;
                if (has(S, S_ZONES, n.curveC.z >= 0)) { // zones::{FIRST, SPAN, N}
                    constant packed_float4* z = reinterpret_cast<constant packed_float4*>(cv + n.curveC.z);
                    float p = clamp((st + 21.0f) * (1023.0f / 40.0f), 0.0f, 1023.0f); int i = min(int(p), 1022); float4 e = mix(float4(z[i]), float4(z[i + 1]), p - float(i));
                    g += e.rgb; s *= e.w;
                }
            }
            if (F & F_RECOV) g += n.recov.y * sm(0.3f, 4.2f, st) + n.recov.x * (1 - sm(-4.5f, -0.3f, st));
            if ((F & F_RECOV) && n.mixer[3].z > 0) { // by how bright it is around a place, up to its edges: what is in there keeps its contrast
                constant packed_float4* z = reinterpret_cast<constant packed_float4*>(cv + int(n.mixer[3].z) - 1);
                const float2 b = log2(max(float2(dot(tf_decode(tfk, u.nodeTf.k, float3(dot(ks.rgb, LUMA))), LUMA), dot(tf_decode(tfk, u.nodeTf.k, float3(dot(orig.rgb, LUMA))), LUMA)), 1e-7f));
                const float p = clamp((st + b.x - b.y + 21.0f) * (1023.0f / 40.0f), 0.0f, 1023.0f); const int i = min(int(p), 1022); g += mix(float4(z[i]), float4(z[i + 1]), p - float(i)).rgb;
            } else if ((F & F_RECOV) && n.mixer[3].z < 0) { // tones.rs: highlights and shadows the same way, then whites and blacks of the tone that comes of it
                constant packed_float4* z = reinterpret_cast<constant packed_float4*>(cv - int(n.mixer[3].z) - 1);
                const float2 b = log2(max(float2(dot(tf_decode(tfk, u.nodeTf.k, float3(dot(ks.rgb, LUMA))), LUMA), dot(tf_decode(tfk, u.nodeTf.k, float3(dot(orig.rgb, LUMA))), LUMA)), 1e-7f));
                // (what differs much from what is around it goes by itself, and so does what is white: z is where the file ends)
                float d = b.x - b.y; d *= exp(d * d * -0.4f); if (d < 0) d *= 1 - sm(z[0].z - 0.8f, z[0].z, st);
                float p = clamp((st + d + 21.0f) * (1023.0f / 40.0f), 0.0f, 1023.0f); int i = min(int(p), 1022); float e = mix(z[i].x, z[i + 1].x, p - float(i));
                const float3 seen = l.r > l.b && st + 1.3f > z[19].z ? tones_rows(z + 1, l) : float3(0); // in the colours of a display (what is bright and may be yellow)
                if ((F & F_PICTURE) && e < 0) { // what was nearly white in a picture and gets darker gets richer, or it would be grey: half of the way its brightest and its darkest channel go by themselves
                    const float w = 0.5f * sm(z[0].z - 0.77f, z[0].z - 0.12f, st + d);
                    if (w > 0) {
                        constant float* m = cv + int(n.mixer[3].w); const float3 v = rows3(m + 1, l); const float hi = max3(v.r, v.g, v.b), lo = min3(v.r, v.g, v.b);
                        const float2 q = clamp((log2(max(float2(hi, lo), 1e-7f) / 0.18f) + d + 21.0f) * (1023.0f / 40.0f), 0.0f, 1022.999f); const int2 k = int2(q);
                        const float2 t = float2(hi, lo) * exp2(float2(mix(z[k.x].x, z[k.x + 1].x, q.x - float(k.x)), mix(z[k.y].x, z[k.y + 1].x, q.y - float(k.y))) - e);
                        if (hi - lo > 1e-6f) l = mix(l, rows3(m + 10, t.y + (t.x - t.y) * (v - lo) / (hi - lo)), w);
                    }
                }
                p = clamp((st + e + 21.0f) * (1023.0f / 40.0f), 0.0f, 1023.0f); i = min(int(p), 1022); const float a = e + mix(z[i].y, z[i + 1].y, p - float(i)); g += a;
                if (!(F & F_PICTURE) && a < 0) { // the rendering shows light near white pale, and darker it would be as blue as the shade is: what has little colour stays as pale as it was seen (if cold; warm light comes back), of whites a part of everything
                    const float hi = max3(l.r, l.g, l.b), far = hi - min3(l.r, l.g, l.b), keep = max((1 - sm(0.35f, 0.6f, far / max(hi, 1e-7f))) * saturate(0.65f + 0.35f * (l.b - l.r) / max(far, 1e-7f)), 0.3f * saturate((a - e) / a));
                    const float2 x = clamp((float2(st, st + a) + 21.0f) * (1023.0f / 40.0f), 0.0f, 1022.999f); const int2 k = int2(x);
                    s *= exp2(min(mix(z[k.x].w, z[k.x + 1].w, x.x - float(k.x)) - mix(z[k.y].w, z[k.y + 1].w, x.y - float(k.y)), 0.0f) * keep);
                }
                // a bright yellow that gets darker and keeps its hue is olive to the eye: it goes on to gold. By where green lies between blue and red: not orange and skin, not what is green
                const float far = seen.r - seen.b, green = seen.g - seen.b;
                if (a < 0 && far > 1e-6f && green > 0.3f * far && green < 1.02f * far) {
                    const float2 x = clamp((float2(st, st + a) + 21.0f) * (1023.0f / 40.0f), 0.0f, 1022.999f); const int2 k = int2(x); const float p = green / far;
                    const float rich = saturate(far / max(seen.r, 1e-7f)) * exp2(mix(z[k.x].w, z[k.x + 1].w, x.x - float(k.x)));
                    const float w = sm(0.3f, 0.6f, p) * (1 - sm(0.92f, 1.02f, p)) * sm(0.1f, 0.35f, rich) * sm(z[19].z, z[20].z, log2(max(seen.r, 1e-7f) / 0.18f));
                    if (w > 0) {
                        const float d = w * (mix(z[k.y].z, z[k.y + 1].z, x.y - float(k.y)) - mix(z[k.x].z, z[k.x + 1].z, x.x - float(k.x))), y = dot(l, LUMA);
                        float3 v = tones_rows(z + 1, l); const float at = (v.g - v.b) / max(v.r - v.b, 1e-6f);
                        v.b *= exp2(d); v.g = v.b + (v.r - v.b) * at * exp2((0.3f + 0.5f * rich) * d);
                        v = tones_rows(z + 10, v); l = v * (y / max(dot(v, LUMA), 1e-7f)); g -= 0.2f * w * a * sm(0.1f, 0.6f, rich);
                    }
                }
            }
            l *= exp2(g); float Y2 = dot(l, LUMA); l = Y2 + (l - Y2) * s;
        }
        c = tf_encode(tfk, u.nodeTf.k, l);
    }
    if (F & F_MIXER) { float3 m = (n.mixer * float4(c, 0)).rgb; if (n.recov.w > 0) m = float3(m.r); if (n.lutInfo.z > 0) m += dot(c, LUMA) - dot(m, LUMA); c = m; }
    float y0 = dot(c, LUMA);
    if (F & F_LGG) { c = (c + n.lift.rgb * (1.0f - c)) * n.gain.rgb; if (F & F_GAMMA) c = select(c, pow(max(c, 1e-7f), n.invGamma.rgb), c > 0.0f); }
    if (F & F_OFFSET) c += n.offset.rgb;
    if (F & F_LUMMIX) { float y1 = dot(c, LUMA); c += (y0 - y1) * n.hueRot.z; }
    if (F & F_CONTRAST) c = (c - n.tone.y) * n.tone.x + n.tone.y;
    if (F & F_LOG) {
        float s = n.logRange.z; float3 t = (F & F_TONE) ? tone_code(tf_decode(tfk, u.nodeTf.k, c)) : c;
        float3 wS = 1.0f - smoothstep(n.logRange.x - s, n.logRange.x + s, t), wH = smoothstep(n.logRange.y - s, n.logRange.y + s, t), wM = max(1.0f - wS - wH, 0.0f);
        c += wS * n.logSh.rgb + wM * n.logMid.rgb + wH * n.logHi.rgb;
    }
    if (F & F_CURVE_Y) { float y = dot(c, LUMA); c += curve1(cv + n.curveA.x, y) - y; }
    if (F & F_CURVE_RGB) { if (has(S, S_R, n.curveA.y >= 0)) c.r = curve1(cv + n.curveA.y, c.r); if (has(S, S_G, n.curveA.z >= 0)) c.g = curve1(cv + n.curveA.z, c.g); if (has(S, S_B, n.curveA.w >= 0)) c.b = curve1(cv + n.curveA.w, c.b); }
    if (F & F_HUECURVES) {
        float h = hsv.x, s = hsv.y, l = dot(kc, LUMA), cw = sm(0.02f, 0.2f, s); float dh = 0, ks = 1, dl = 0;
        if (has(S, S_HH, n.curveB.x >= 0)) dh += (curve_wrap(cv + n.curveB.x, h) - 0.5f) * (PI2 / 3.0f) * cw; // the canvas spans ±60° (ui-spec C-30)
        if (has(S, S_HS, n.curveB.y >= 0)) ks *= mix(1.0f, curve_wrap(cv + n.curveB.y, h) * 2.0f, cw);
        if (has(S, S_HL, n.curveB.z >= 0)) dl += (curve_wrap(cv + n.curveB.z, h) - 0.5f) * 0.5f * cw;
        if (has(S, S_LS, n.curveB.w >= 0)) ks *= curve_clamp(cv + n.curveB.w, l) * 2.0f;
        if (has(S, S_SS, n.curveC.x >= 0)) ks *= curve_clamp(cv + n.curveC.x, s) * 2.0f;
        if (has(S, S_SL, n.curveC.y >= 0)) dl += (curve_clamp(cv + n.curveC.y, s) - 0.5f) * 0.5f;
        if (has(S, S_HH, true) && dh != 0) c = hue_rotate(c, cos(dh), sin(dh));
        float y = dot(c, LUMA); c = y + (c - y) * ks + dl;
    }
    if (F & F_WARP) c = tf_encode(tfk, u.nodeTf.k, color_warp(tf_decode(tfk, u.nodeTf.k, c), n, cv));
    if (F & F_SLICE) {
        const float3 l = tf_decode(tfk, u.nodeTf.k, c); constant float* m = cv + int(n.mixer[3].x);
        c = tf_encode(tfk, u.nodeTf.k, n.mixer[3].y > 0 ? color_slice_even(l, tf_decode(tfk, u.nodeTf.k, c + (ks.rgb - dot(ks.rgb, LUMA)) - (orig.rgb - dot(orig.rgb, LUMA))), m) : color_slice(l, m));
    }
    if (F & (F_SAT | F_BOOST)) { float y = dot(c, LUMA), k = (F & F_SAT) ? n.tone.z : 1.0f; if (F & F_SKIN) k *= 1.0f + n.tone.w * (0.8f - 0.5f * sm(0.05f, 0.95f, hsv.y)) * (1.0f - 0.72f * like_skin(hsv));
        else if (F & F_BOOST) k *= 1.0f + n.tone.w * (1.0f - sm(0.05f, 0.65f, hsv.y)); c = y + (c - y) * k; }
    if (F & F_HUE) c = hue_rotate(c, n.hueRot.x, n.hueRot.y);
    if (F & F_SOFTCLIP) {
        float hi = n.recov.z, lo = n.hueRot.w; float3 v = (F & F_TONE) ? tone_code(tf_decode(tfk, u.nodeTf.k, c)) : c, was = v;
        if (hi > 0) { float t = 1.0f - hi * 0.5f, r = 1.0f - t; v = select(v, t + r * (1.0f - exp(-(v - t) / r)), v > t); }
        if (lo > 0) { float t = lo * 0.25f; v = select(v, t * exp((v - t) / t), v < t); }
        c = (F & F_TONE) ? select(c, tf_encode(tfk, u.nodeTf.k, tone_light(v)), v != was) : v;
    }
    if (F & F_PICTURE) {
        constant float* m = cv + int(n.mixer[3].w); const float3 was = rows3(m + 1, tf_decode(tfk, u.nodeTf.k, in.rgb)), l = rows3(m + 1, tf_decode(tfk, u.nodeTf.k, c));
        const float lo = min(min3(was.r, was.g, was.b), 0.0f), hi = max(max3(was.r, was.g, was.b), 1.0f);
        if (max3(l.r, l.g, l.b) > hi || min3(l.r, l.g, l.b) < lo) c = tf_encode(tfk, u.nodeTf.k, rows3(m + 10, picture_fit(l, lo, hi)));
    }
    if ((F & F_QUAL) && key_kind(S, n) == 3 && n.qualLum.w > 0) { float y = dot(c, LUMA); c -= n.qualLum.xyz * (max(dot(c - y, n.qualLum.xyz), 0.0f) * n.qualLum.w); }   // despill: what lies in the direction of the key's colour goes
    if (F & F_LUT) c = mix(c, lut3(luts[uint(n.lutInfo.x)], c), n.lutInfo.y);
    // far beyond any picture, but still a number in every space: long chains of extreme nodes must not end in NaN
    float lim = tfk == TF_LINEAR ? 60000.0f : 4.0f; c = clamp(c, -lim, lim);
    int how = (F & F_KEYIN) ? ((S & S_ASK) ? n.curveC.w : int((S >> S_JOIN) & 7u)) : 0; float k = how > 0 ? 1.0f : keyMul;
    if (F & F_EXTK) k = ext;
    else {
        if (F & F_QUAL) {
            float q;
            if (F & F_EXTQ) q = ext;
            else { if (F & (F_KEYSRC | F_SEEN | F_BRIGHT)) { kc = (F & F_SEEN) ? saturate(ks.rgb) : key_color(u, ks.rgb, tfk); hsv = key_hsv(kc); } q = node_qual(kc, hsv, n, F, S, cv, true); }
            k *= n.win.z ? 1.0f - q : q;
        }
        if (F & F_WIN) k *= node_windows(uv, n, S, wins, pts IMG_ARG);
        if (how > 0) k = key_join(k, keyMul, how);
        if (S & S_OPEN) { if (!(F & (F_QUAL | F_WIN | F_KEYIN))) return float4(c, 1); k = saturate(k); return float4(mix(orig.rgb, c, k), k); }
        k = saturate(k * n.key.x + n.key.y); if (n.key.z > 0) k = 1 - k;
    }
    return float4(mix(orig.rgb, c, k * n.key.w), k);
}
#ifdef EXT_OPS
//@@XFORM@@
#endif
inline float4 run_op(uint4 a, uint S, thread float4* r, float2 uv, constant LayerU& u, constant NodeU* nodes, uint tfk, constant WinU* wins, constant float2* pts, constant float* cv, array<texture3d<float>, 8> luts IMG_PARAM) {
    uint type = a.x & 255, ni = a.x >> 8, n = (a.z >> 16) & 255, bl = a.z >> 24; constant NodeU& N = nodes[ni];
    float4 s0 = r[a.y & 15];
    switch (type) {
        case 0: { float km = (a.w & F_KEYIN) ? r[(a.z >> 8) & 15].w : 1.0f; return corrector(s0, s0, s0, 0, km, uv, u, N, a.w, S, tfk, wins, pts, cv, luts IMG_ARG); }
        case 1: { float3 s = s0.rgb; for (uint i = 1; i < n; i++) s += r[(a.y >> (8 * i)) & 15].rgb; return float4(mix(s0.rgb, s / float(n), N.key.w), 1); }   // parallel
        case 2: { float3 s = s0.rgb; for (uint i = 1; i < n; i++) { float4 x = r[(a.y >> (8 * i)) & 15]; float3 m = bl == 0 ? x.rgb : blend_rgb(bl, s, x.rgb); s = mix(s, m, x.w * N.key.w); } return float4(s, 1); }   // layer
        case 3: return float4(s0.r, r[(a.y >> 8) & 15].g, r[(a.y >> 16) & 15].b, 1);   // combiner
#ifdef EXT_OPS
        case 4: return float4(xform(*reinterpret_cast<constant XformU*>(&N), s0.rgb, cv, false), 1);
        case 14: return float4(xform(*reinterpret_cast<constant XformU*>(&N), s0.rgb, cv, true), 1);   // a transform by ACES 2.0
        case 5: {
            float km = (a.w & F_KEYIN) ? r[(a.z >> 8) & 15].w : 1.0f; float4 m = r[(a.y >> 8) & 15], o = corrector(s0, m, r[(a.y >> 16) & 15], r[(a.y >> 24) & 15].w, km, uv, u, N, a.w | F_KEYSRC, S, tfk, wins, pts, cv, luts IMG_ARG);
            if (bl == 0) return o;
            // an effect that decides how much of the picture there is (a key, a corner pin) does so where it works: elsewhere all of it is there
            float k = o.w * N.key.w, c = mix(1.0f, s0.w, k); return float4(c > 1e-5f ? mix(m.rgb, s0.rgb * s0.w, k) / c : m.rgb, c);
        }
        case 6: { float4 c = imgs[a.w & 7].read(px); return (a.w & 8) ? float4(c.rgb, 1) : (a.w & 16) ? c.xxxx : c; }
        case 9: { float4 s = s0; for (uint i = 1; i < n; i++) s += r[(a.y >> (8 * i)) & 15]; return s; }                                  // sum (mixers with many inputs)
        case 10: return float4(mix(s0.rgb, r[(a.y >> 8) & 15].rgb / float(a.w), N.key.w), 1);                                           // parallel of a sum
        case 11: return float4(s0.rgb + (r[(a.y >> 8) & 15].rgb - s0.rgb * float(a.w)) * N.key.w, 1);                                   // what the branches change, added to where they begin
        case 7: return float4(float3(s0[a.w & 3]), s0.w);
        case 13: return float4(s0.rgb, s0.w * r[(a.y >> 8) & 15].w);   // two keys together
        case 16: { float4 was = r[(a.y >> 8) & 15]; return float4((a.w & 1) ? s0.r : was.r, (a.w & 2) ? s0.g : was.g, (a.w & 4) ? s0.b : was.b, s0.w); }   // some channels of it
        case 17: return float4(s0.rgb, r[(a.y >> 8) & 15].w);   // a picture with the key of another
        case 12: { // a node whose picture is sized (what came out, what went in, the sized picture): where it keys and has no picture it is black, and has no key
            float3 under = r[(a.y >> 8) & 15].rgb; float cov = r[(a.y >> 16) & 15].w, k = s0.w * N.key.w; under *= 1 - k;
            return float4(under + (s0.rgb - under) * cov + tf_encode(tfk, u.nodeTf.k, float3(0)) * (k * (1 - cov)), s0.w * cov);
        }
        case 8: { // key only: the raw qualifier (F_RAWQ), or the finished key of a node
            float3 kc = r[(a.y >> 16) & 15].rgb; kc = (a.w & F_SEEN) ? saturate(kc) : key_color(u, kc, tfk); float q = 1;
            if (a.w & F_QUAL) q = (a.w & F_EXTQ) ? r[(a.y >> 24) & 15].w : node_qual(kc, key_hsv(kc), N, a.w, S, cv, !(a.w & F_RAWQ));
            if (a.w & F_RAWQ) return float4(s0.rgb, q);
            float in = (a.w & F_KEYIN) ? r[(a.z >> 8) & 15].w : 1.0f; int how = (a.w & F_KEYIN) ? ((S & S_ASK) ? N.curveC.w : int((S >> S_JOIN) & 7u)) : 0; float k = how > 0 ? 1.0f : in;
            if (a.w & F_QUAL) k *= N.win.z ? 1.0f - q : q;
            if (a.w & F_WIN) k *= node_windows(uv, N, S, wins, pts IMG_ARG);
            if (how > 0) k = key_join(k, in, how);
            k = saturate(k * N.key.x + N.key.y); if (N.key.z > 0) k = 1 - k;
            return float4(s0.rgb, k);
        }
#endif
        default: return s0;
    }
}
//@@GRADE@@
#ifndef JIT_GRADE
inline float4 grade_program(thread float4* r, float2 uv, constant LayerU& u, constant NodeU* nodes, constant OpU* ops, uint tfk, constant WinU* wins, constant float2* pts, constant float* cv, array<texture3d<float>, 8> luts IMG_PARAM) {
    uint n = u.flags.w; float4 o = r[0];
    for (uint i = 0; i < n; i++) { o = run_op(ops[i].a, S_ASK, r, uv, u, nodes, tfk, wins, pts, cv, luts IMG_ARG); r[ops[i].a.z & 15] = o; }
    return o;
}
#endif

// ---- source fetch (layer uv 0..1, upright) -> straight RGBA in source encoding. While filtering every colour is weighted by its own coverage:
// what hides under transparent pixels must not show at their edges. flags.z: 0 opaque, 1 straight, 2 premultiplied
constant uint FC_SRC_TF [[function_constant(4)]];
constexpr sampler sNear(filter::nearest, address::clamp_to_edge, coord::normalized);
// the mirror applies to the picture as it is stored, the turns after that
inline float2 orient(float2 p, uint o) { float2 s = p; switch (o & 3) { case 1: s = float2(p.y, 1 - p.x); break; case 2: s = 1 - p; break; case 3: s = float2(1 - p.y, p.x); break; default: break; } if (o & 4) s.x = 1 - s.x; return s; }
inline float4 fetch_associated(float2 t, constant LayerU& u, uint kind, texture2d<float> t0, texture2d<float> t1, texture2d<float> t2) { // bilinear by hand
    float2 z = float2(t0.get_width(), t0.get_height()), q = t * z - 0.5f, f = fract(q); int2 b = int2(floor(q)), m = int2(z) - 1; float4 s = float4(0);
    for (int k = 0; k < 4; k++) {
        int2 o = int2(k & 1, k >> 1); uint2 p = uint2(clamp(b + o, int2(0), m)); float4 c;
        if (kind == SRC_RGBA) c = t0.read(p);
        else { float3 y = float3(t0.read(p).r, t1.sample(sLin, (float2(p) + 0.5f) / z + u.chroma.xy - u.srcRect.xy).rg) * u.yuvOff.w - u.yuvOff.xyz; c = float4(u.yuv * y, t2.read(p).r * u.yuvOff.w); }
        s += float4(c.rgb * c.a, c.a) * ((o.x ? f.x : 1 - f.x) * (o.y ? f.y : 1 - f.y));
    }
    return s;
}
// r: picture coordinates in the orientation of the source
inline float4 fetch_tex(float2 r, constant LayerU& u, uint kind, texture2d<float> t0, texture2d<float> t1, texture2d<float> t2) {
    float2 t = u.srcRect.xy + r * u.srcRect.zw;
    if (kind != SRC_YUV && u.flags.z == 1) return fetch_associated(t, u, kind, t0, t1, t2);
    if (kind == SRC_RGBA) { float4 c = t0.sample(sLin, t); if (u.flags.z == 0) c.a = 1; return c; }
    float3 y = float3(t0.sample(sLin, t).r, t1.sample(sLin, u.chroma.xy + r * u.chroma.zw).rg) * u.yuvOff.w - u.yuvOff.xyz;
    float a = kind == SRC_YUVA ? t2.sample(sLin, t).r * u.yuvOff.w : 1.0f;
    return float4(u.yuv * y, a);
}
inline float4 fetch_one(float2 uv, constant LayerU& u, uint kind, texture2d<float> t0, texture2d<float> t1, texture2d<float> t2) { return fetch_tex(orient(uv, u.flags.y), u, kind, t0, t1, t2); }
inline float4 fetch_near(float2 uv, constant LayerU& u, uint kind, texture2d<float> t0, texture2d<float> t1, texture2d<float> t2) {
    float2 r = orient(uv, u.flags.y), t = u.srcRect.xy + r * u.srcRect.zw;
    float4 c;
    if (kind == SRC_RGBA) { c = t0.sample(sNear, t); if (u.flags.z == 0) c.a = 1; }
    else {
        float3 y = float3(t0.sample(sNear, t).r, t1.sample(sNear, u.chroma.xy + r * u.chroma.zw).rg) * u.yuvOff.w - u.yuvOff.xyz;
        c = float4(u.yuv * y, kind == SRC_YUVA ? t2.sample(sNear, t).r * u.yuvOff.w : 1.0f);
    }
    if (u.flags.z == 1) c.rgb *= c.a;
    return c;
}
// ---- reductions: a cubic kernel as wide as the reduction asks for, with negative lobes. Its weights come from a table of phases per axis
// (resample.rs); two texels of the same sign are one sample. The corners, where both axes are negative, are left out. Brightness within the main
// lobe is averaged as light, by the transfer of the source applied to it, so that small bright things keep theirs.
constexpr sampler sQuad(coord::pixel, filter::linear, address::clamp_to_edge);
constant int PHASES = 128;
inline float4 light4(float4 v, constant LayerU& u, float2 k) { v = v * k.x + k.y; return float4(tf_decode(FC_SRC_TF, u.srcTf.k, v.xyz), tf_decode(FC_SRC_TF, u.srcTf.k, float3(v.w, 0, 0)).x); }
inline float4 fetch_reduced(float2 uv, float2 dx, float2 dy, constant LayerU& u, uint kind, int n, bool light, constant float2* table, texture2d<float> t0, texture2d<float> t1, texture2d<float> t2) {
    const float2 r = orient(uv, u.flags.y), z = float2(t0.get_width(), t0.get_height()), t = (u.srcRect.xy + r * u.srcRect.zw) * z - 0.5f, b = floor(t), f = t - b;
    // the picture may lie inside a larger plane
    const float2 lo = u.srcRect.xy * z + 0.5f, hi = (u.srcRect.xy + u.srcRect.zw) * z - 0.5f;
    constant float2* X = table + int(f.x * float(PHASES)) * n; constant float2* Y = table + (PHASES + int(f.y * float(PHASES))) * n;
    const int q = n / 4;
    if (kind == SRC_YUV) {
        const float2 k = float2(u.yuvOff.w, -u.yuvOff.x) * u.yuv[0][0]; // container value -> code
        float main = 0, code = 0, wm = 0, rest = 0, wr = 0, least = 1e9f, most = -1e9f; // the range of the main lobe, which overshoot leaves by a share only
        for (int j = 0; j < n; j++) for (int i = 0; i < n; i++) {
            const bool ox = i < q || i >= n - q, oy = j < q || j >= n - q; if (ox && oy) continue;
            const float2 a = X[i], c = Y[j]; const float w = a.y * c.y;
            if (light && n == 4 && !ox && !oy) { // four texels, each with its own weight
                const float2 want = b + float2(i == 1 ? 0 : 2, j == 1 ? 0 : 2), at = clamp(want, lo + 0.5f, hi - 0.5f), m0 = float2(i == 1 ? -1 : 1, j == 1 ? -1 : 1), sum = float2(a.y, c.y);
                // beyond the edges the picture goes on as its last texel
                const float2 w1 = select(select(sum * saturate(float2(a.x, c.x) - m0), float2(0), at > want), sum, at < want), w0 = sum - w1;
                const float4 v = t0.gather(sQuad, at); least = min(least, min(min(v.x, v.y), min(v.z, v.w))); most = max(most, max(max(v.x, v.y), max(v.z, v.w)));
                const float4 vw = float4(w0.x * w1.y, w1.x * w1.y, w1.x * w0.y, w0.x * w0.y); main += dot(light4(v, u, k), vw); code += dot(v, vw); wm += w; continue;
            }
            const float v = t0.sample(sQuad, clamp(b + 0.5f + float2(a.x, c.x), lo, hi)).r;
            if (ox || oy) { rest += v * w; wr += w; } else { least = min(least, v); most = max(most, v); code += v * w; main += (light ? tf_decode(FC_SRC_TF, u.srcTf.k, float3(v * k.x + k.y, 0, 0)).x : v) * w; wm += w; }
        }
        // What the main lobe averages to as light, and the detail the negative lobes add: the difference of the two means as light. Means are decoded,
        // not their texels: both have about the same spread, so what averages to nothing adds no light (sharpening code values brightens every lamp)
        float y; const float o = (most - least) * 0.15f;
        if (light) {
            const float mo = wr < -1e-4f ? rest / wr : code / wm; const float3 d = tf_decode(FC_SRC_TF, u.srcTf.k, float3(code / wm, mo, 0) * k.x + k.y);
            y = (tf_encode(FC_SRC_TF, u.srcTf.k, float3(max(main / wm - wr / (wm + wr) * (d.x - d.y), 0.0f), 0, 0)).x - k.y) / k.x; y = mix((code + rest) / (wm + wr), y, u.cubic.x);
        } else y = (code + rest) / (wm + wr);
        y = clamp(y, least - o, most + o); float2 c = float2(0); const int m = int(u.cubic.y);
        for (int j = 0; j < m; j++) for (int i = 0; i < m; i++) c += t1.sample(sLin, u.chroma.xy + orient(uv + dx * ((float(i) + 0.5f) / float(m) - 0.5f) + dy * ((float(j) + 0.5f) / float(m) - 0.5f), u.flags.y) * u.chroma.zw).rg;
        return float4(u.yuv * (float3(y, c / float(m * m)) * u.yuvOff.w - u.yuvOff.xyz), 1);
    }
    float4 sum = float4(0); float weight = 0; float2 cover = float2(1e9f, -1e9f); float3 sl = float3(1e9f), sh = float3(-1e9f); // straight colour
    for (int j = 0; j < n; j++) for (int i = 0; i < n; i++) {
        const bool ox = i < q || i >= n - q, oy = j < q || j >= n - q; if (ox && oy) continue;
        const float4 v = fetch_tex((clamp(b + 0.5f + float2(X[i].x, Y[j].x), lo, hi) / z - u.srcRect.xy) / u.srcRect.zw, u, kind, t0, t1, t2);
        sum += v * (X[i].y * Y[j].y); weight += X[i].y * Y[j].y;
        if (!ox && !oy) { cover = float2(min(cover.x, v.a), max(cover.y, v.a)); if (v.a > 1e-4f) { const float3 p = u.flags.z != 0 ? v.rgb / v.a : v.rgb; sl = min(sl, p); sh = max(sh, p); } }
    }
    sum /= weight; if (u.flags.z == 0 || cover.x >= 0.9999f) return float4(taps_bound(sum.rgb / sum.a, sl, sh, FC_SRC_TF == TF_LINEAR), 1);
    // at edges of coverage as in bound.metal
    const float a = saturate(clamp(sum.a, cover.x, cover.y)); return a <= 1e-4f ? float4(0) : float4(taps_bound(sum.rgb / max(sum.a, 1e-3f), sl, sh, FC_SRC_TF == TF_LINEAR) * a, a);
}
inline float4 fetch_filtered(float2 uv, float2 dx, float2 dy, constant LayerU& u, uint kind, uint taps, constant float2* table, texture2d<float> t0, texture2d<float> t1, texture2d<float> t2) {
    if (taps == 0) return fetch_near(uv, u, kind, t0, t1, t2);
    if (taps == 1) return fetch_one(uv, u, kind, t0, t1, t2);
    uint nx = taps, ny = taps;
    if (taps == 200) { // perspective: footprint differs per pixel and axis
        nx = uint(clamp(ceil(length(dx * u.ext.zw) - 0.05f), 1.0f, 12.0f)); ny = uint(clamp(ceil(length(dy * u.ext.zw) - 0.05f), 1.0f, 12.0f));
    }
    if (taps == 100 || (taps == 200 && nx * ny == 1)) { // cubic, five bilinear taps (the faint corners are left out)
        float2 sz = u.ext.zw, p = uv * sz - 0.5f, f = fract(p), b = floor(p) + 0.5f, f2 = f * f, f3 = f2 * f; float A = u.cubic.x;
        float2 w0 = A * (f3 - 2 * f2 + f), w1 = (A + 2) * f3 - (A + 3) * f2 + 1, w3 = A * (f2 - f3), w2 = 1 - w0 - w1 - w3;
        float2 w12 = w1 + w2, o12 = w2 / w12, p0 = (b - 1) / sz, p3 = (b + 2) / sz, p12 = (b + o12) / sz;
        const float2 q[5] = {p12, float2(p12.x, p0.y), float2(p0.x, p12.y), float2(p3.x, p12.y), float2(p12.x, p3.y)}; const float w[5] = {w12.x * w12.y, w12.x * w0.y, w0.x * w12.y, w3.x * w12.y, w12.x * w3.y};
        if (kind == SRC_YUV) { // brightness; colour has no detail to keep between the pixels
            float y = 0, ws = 0; for (int k = 0; k < 5; k++) { y += t0.sample(sLin, u.srcRect.xy + orient(q[k], u.flags.y) * u.srcRect.zw).r * w[k]; ws += w[k]; }
            float2 c = t1.sample(sLin, u.chroma.xy + orient(uv, u.flags.y) * u.chroma.zw).rg;
            return float4(u.yuv * (float3(y / ws, c) * u.yuvOff.w - u.yuvOff.xyz), 1);
        }
        float4 v[5]; Taps r = taps_none(); for (int k = 0; k < 5; k++) { v[k] = fetch_one(q[k], u, kind, t0, t1, t2); taps_add(r, v[k], w[k]); }
        return taps_end(r, v, 5, FC_SRC_TF == TF_LINEAR);
    }
    if (taps >= 110 && taps < 130) return fetch_reduced(uv, dx, dy, u, kind, int(taps % 10) * 4, taps >= 120, table, t0, t1, t2);
    if (taps == 101) { // Lanczos of linear pictures
        float2 sz = u.ext.zw, p = uv * sz - 0.5f, b = floor(p), f = p - b; Taps r = taps_none(); float4 near[4]; int n = 0;
        for (int j = -2; j <= 3; j++) for (int i = -2; i <= 3; i++) {
            float2 d = abs(float2(i, j) - f), w = select(sin(M_PI_F * d) * sin(M_PI_F * d / 3) * 3 / (M_PI_F * M_PI_F * d * d), float2(1), d < 1e-4f) * float2(d < 3);
            float4 v = fetch_one((b + float2(i, j) + 0.5f) / sz, u, kind, t0, t1, t2); taps_add(r, v, w.x * w.y); if (uint(i) < 2 && uint(j) < 2) near[n++] = v;
        }
        return taps_end(r, near, 4, true);
    }
    float4 s = float4(0); float2 n = float2(nx, ny);
    for (uint j = 0; j < ny; j++) for (uint i = 0; i < nx; i++) s += fetch_one(uv + dx * ((float(i) + 0.5f) / n.x - 0.5f) + dy * ((float(j) + 0.5f) / n.y - 0.5f), u, kind, t0, t1, t2);
    return s / (n.x * n.y);
}
inline float4 fetch(float2 uv, float2 dx, float2 dy, constant LayerU& u, uint kind, uint taps, constant float2* table, texture2d<float> t0, texture2d<float> t1, texture2d<float> t2) {
    float4 c = fetch_filtered(uv, dx, dy, u, kind, taps, table, t0, t1, t2);
    if (u.flags.z != 0 && c.a > 1e-5f) c.rgb /= c.a;
    return c;
}

constant uint FC_KIND [[function_constant(0)]];
constant uint FC_TAPS [[function_constant(1)]];
constant uint FC_OUT [[function_constant(2)]];
constant uint FC_BLEND [[function_constant(3)]];
constant uint FC_NODE_TF [[function_constant(5)]];
constant uint FC_BITS [[function_constant(6)]];   // 1 convert source to node space, 2 has look, 4 has nodes, 8 identity transform, 32 lut output conversion, 64 blend with a second frame, 128 transform motion blur, 256 lens distortion, 512 coverage stored with the node image, 1024 graph output carries alpha, 2048 stabilised, 4096 display light into a scene-referred output, 8192 look on an HDR output, 16384 half float target, 32768 crop that stays, 65536 rendering by ACES 2.0, 131072 light compressed into AP1, 524288 stabilised by recorded turns, 1048576 a rendering that keeps the hue of colourful light

// Looks are made for SDR pictures: on HDR outputs they see the display light up to paper white in Rec.709 gamma 2.4. What is brighter keeps its
// ratio to that, what is outside Rec.709 its distance.
inline float3 look_hdr(float3 v, constant LayerU& u, texture3d<float> lut) {
    float3 l = u.lookIn * display_decode(u.drt, v); float r = max(1.0f, max3(l.r, l.g, l.b)); l /= r; float3 in = saturate(l), e = pow(in, 1 / 2.4f), o = mix(e, lut3(lut, e), u.layerSize.w);
    return display_code(u.drt, max(u.lookOut * ((spow(o, 2.4f) + (l - in)) * r), 0.0f));
}
// output pixel -> layer uv; w <= 0: behind the camera
inline float3 layer_point(float3 h, constant LayerU& u) {
    float2 uv = h.xy / h.z;
    // a lens: r = 1 at the corners; what lies at p (1 / (1 - k1 r²) + k2 r⁴) of the recording (`pn_vision::lens::Model`, of Brown and Conrady); with k2 = 0
    // the second part is nothing, and the first is what it always was
    if (FC_BITS & 256) { float asp = u.layerSize.z; float2 c = (uv - 0.5f) * float2(asp, 1); float r2 = dot(c, c) * 4.0f / (1 + asp * asp); float2 d = uv - 0.5f; uv = 0.5f + d / max(1.0f - u.ext.y * r2, 0.02f) + d * (as_type<float>(u.strip.z) * r2 * r2); }
    return float3(uv, h.z);
}
inline float3 layer_uv(float2 p, float3x3 m, constant LayerU& u) { return layer_point(m * float3(p, 1), u); }
// a lens: a point over the focal length from the middle -> its direction, and back (the angle a lies at a + k0 a^3 + ... from the middle)
inline float3 lens_ray(float2 p, float4 k) {
    float r = length(p); if (r < 1e-6f) return float3(p, 1);
    float a = min(r, 1.5f);
    for (int i = 0; i < 6; i++) { float t = a * a, d = 1 + t * (3 * k.x + t * (5 * k.y + t * (7 * k.z + t * 9 * k.w))); if (abs(d) < 1e-3f) break; a = clamp(a - (a * (1 + t * (k.x + t * (k.y + t * (k.z + t * k.w)))) - r) / d, 0.0f, 3.1f); }
    return float3(p / r * sin(a), cos(a));
}
inline float2 lens_point(float3 d, float4 k) {
    float s = length(d.xy), a = atan2(s, d.z), t = a * a;
    return s > 1e-9f ? d.xy * (a * (1 + t * (k.x + t * (k.y + t * (k.z + t * k.w)))) / s) : d.xy;
}
// point of a stabilised picture -> point of its source frame (rolling shutter: one homography per source row; recorded turns: before them lie what comes
// before the turn, and k0 k1 k2 | k3, scale | bends, by columns)
// everything around: 1 a flat view of it, 2 the whole of it turned, 3 a flat picture inside of it (l[0].x: how much of the way round the picture holds)
inline float2 around_uv(float2 uv, constant float3x3* rows, uint from, uint kind) {
    float3 d; float3x3 l = rows[1];
    if (kind == 1) { float3 h = rows[0] * float3(uv, 1); d = float3(h.xy, 1); }
    // (rows[0][0].x: radians across the picture of the timeline, all around or the half in front)
    else { float lon = (uv.x - 0.5f) * rows[0][0].x, lat = (uv.y - 0.5f) * M_PI_F, c = cos(lat); d = float3(sin(lon) * c, sin(lat), cos(lon) * c); }
    d = rows[2 + from] * d;
    if (kind == 3) return d.z > 1e-4f ? 0.5f + l[1].yz * d.xy / d.z : float2(-9);
    // of all of it, then of the part that the picture holds (l[0].xz how much, l[0].y and l[1].x where it begins), then of the eye (l[2].x: 1 left, 2 right, 3 top, 4 bottom half);
    // of a fisheye (l[2].y: half of its angle) the angle from its middle, out to its rim (l[0].xz) from its middle (l[0].y, l[1].x)
    float2 f;
    if (l[2].y > 0) {
        float s = length(d.xy), a = atan2(s, d.z);
        if (a > l[2].y) return float2(-9);
        f = float2(l[0].y, l[1].x) + (s > 1e-9f ? d.xy / s : float2(0)) * (a / l[2].y) * l[0].xz;
    } else f = (float2(atan2(d.x, d.z) / (2 * M_PI_F) + 0.5f, atan2(d.y, length(d.xz)) / M_PI_F + 0.5f) - float2(l[0].y, l[1].x)) / l[0].xz;
    uint part = uint(l[2].x);
    if (part == 0) return f;
    if (any(f < 0) || any(f > 1)) return float2(-9);
    return part <= 2 ? float2(f.x * 0.5f + (part == 2 ? 0.5f : 0), f.y) : float2(f.x, f.y * 0.5f + (part == 4 ? 0.5f : 0));
}
// the picture goes on from its right border at its left one
inline bool endless(constant float3x3* rows) { if (!(FC_BITS & 524288)) return false; uint k = uint(rows[1][2].z), part = uint(rows[1][2].x); return (k == 1 || k == 2) && rows[1][0].x == 1 && rows[1][0].z == 1 && (part == 0 || part >= 3); }
inline float2 turned_uv(float2 uv, constant float3x3* rows, uint n, uint from) {
    float3x3 l = rows[1]; if (l[2].z > 0) return around_uv(uv, rows, from, uint(l[2].z)); float4 k = float4(l[0], l[1].x); float2 f = l[1].yz; bool bends = l[2].x > 0, across = l[2].y > 0;
    float3 h = rows[0] * float3(uv, 1); if (h.z <= 0) return float2(-9);
    float2 p = h.xy / h.z; float3 d = bends ? lens_ray(p, k) : float3(p, 1);
    rows += 2 + from;
    float3 q = rows[n / 2] * d; if (!bends && q.z <= 0) return float2(-9);
    float2 s = 0.5f + f * (bends ? lens_point(q, k) : q.xy / q.z);
    if (n > 1) {
        float r = saturate(across ? s.x : s.y) * float(n - 1); uint i = min(uint(r), n - 2); float3 a = rows[i] * d, b = rows[i + 1] * d;
        q = mix(a, b, r - float(i)); if (!bends && q.z <= 0) return float2(-9);
        s = 0.5f + f * (bends ? lens_point(q, k) : q.xy / q.z);
    }
    return s;
}
inline float2 steady_uv(float2 uv, constant float3x3* rows, uint n, uint from) {
    if (FC_BITS & 524288) return turned_uv(uv, rows, n, from);
    rows += from;
    float3 p = float3(uv, 1), q = rows[n / 2] * p; if (q.z <= 0) return float2(-9); float2 s = q.xy / q.z;
    if (n > 1) { float r = saturate(s.y) * float(n - 1); uint i = min(uint(r), n - 2); float3 a = rows[i] * p, b = rows[i + 1] * p; s = mix(a.xy / a.z, b.xy / b.z, r - float(i)); }
    return s;
}
// coverage: crop + layer edges (and, stabilised, the edges of the source), analytic anti-aliasing in output pixels
inline float layer_cover(float3 uv, float2 g, constant LayerU& u, constant float3x3* rows) {
    g = max(g, 1e-7f); float2 soft = max(u.misc.z * g, g);
    float2 lo = (uv.xy - u.crop.xy) / soft + 0.5f, hi = (u.crop.zw - uv.xy) / soft + 0.5f;
    if (uv.z <= 0) return 0;
    float a = saturate(lo.x) * saturate(lo.y) * saturate(hi.x) * saturate(hi.y);
    if ((FC_BITS & 2048) && !endless(rows)) { if (u.staySoft.y > 0) g *= u.staySoft.y; float2 s = steady_uv(uv.xy, rows, u.flags.x, 0), l = s / g + 0.5f, h = (1.0f - s) / g + 0.5f; a *= saturate(l.x) * saturate(l.y) * saturate(h.x) * saturate(h.y); }
    return a;
}
inline float dither_ign(float2 p) { return fract(52.9829189f * fract(dot(p, float2(0.06711056f, 0.00583715f)))); }
// source colour (straight, source encoding) and source alpha at a layer uv
inline float4 source_at(float2 uv, float2 dx, float2 dy, constant LayerU& u, constant float3x3* rows, constant float2* table, texture2d<float> t0, texture2d<float> t1, texture2d<float> t2, texture2d<float> t3, texture2d<float> t4, texture2d<float> t5) {
    float2 p = uv, px = dx, py = dy; uint n = u.flags.x;
    if (FC_BITS & 2048) { p = steady_uv(uv, rows, n, 0); px = steady_uv(uv + dx, rows, n, 0) - p; py = steady_uv(uv + dy, rows, n, 0) - p; if (endless(rows)) { px.x -= round(px.x); py.x -= round(py.x); p.x -= floor(p.x); } p = saturate(p); }
    float4 c = fetch(p, px, py, u, FC_KIND, FC_TAPS, table, t0, t1, t2);
    if (endless(rows)) { // the last column lies beside the first one
        float w = u.ext.z, x = p.x * w;
        if (x < 0.5f) c = mix(fetch(float2(1 - 0.5f / w, p.y), px, py, u, FC_KIND, FC_TAPS, table, t0, t1, t2), fetch(float2(0.5f / w, p.y), px, py, u, FC_KIND, FC_TAPS, table, t0, t1, t2), x + 0.5f);
        else if (x > w - 0.5f) c = mix(fetch(float2(1 - 0.5f / w, p.y), px, py, u, FC_KIND, FC_TAPS, table, t0, t1, t2), fetch(float2(0.5f / w, p.y), px, py, u, FC_KIND, FC_TAPS, table, t0, t1, t2), x - w + 0.5f);
    }
    if (FC_BITS & 64) { // frame blending mixes light, not code values
        if (FC_BITS & 2048) p = saturate(steady_uv(uv, rows, n, n));
        float4 d = fetch(p, px, py, u, FC_KIND, FC_TAPS, table, t3, t4, t5);
        float wc = c.a * (1 - u.ext.x), wd = d.a * u.ext.x, w = wc + wd;
        if (w > 1e-5f) c.rgb = tf_encode(FC_SRC_TF, u.srcTf.k, (tf_decode(FC_SRC_TF, u.srcTf.k, c.rgb) * wc + tf_decode(FC_SRC_TF, u.srcTf.k, d.rgb) * wd) / w);
        c.a = w;
    }
    return c;
}
// shutter integration of an animated transform: straight colour and coverage
inline float4 source_blurred(float2 p, constant LayerU& u, constant float3x3* path, constant float3x3* rows, constant float2* table, texture2d<float> t0, texture2d<float> t1, texture2d<float> t2, texture2d<float> t3, texture2d<float> t4, texture2d<float> t5) {
    uint n = u.ext2.x; float j = dither_ign(p); float4 acc = float4(0);
    // how big a pixel is on the layer changes little over the shutter interval
    const float3x3 mid = path[n / 2]; const float3 at = layer_uv(p, mid, u); const float2 dx = layer_uv(p + float2(1, 0), mid, u).xy - at.xy, dy = layer_uv(p + float2(0, 1), mid, u).xy - at.xy, g = abs(dx) + abs(dy);
    float3 h0 = path[0] * float3(p, 1);
    for (uint i = 0; i < n; i++) {
        float3 h1 = path[i + 1] * float3(p, 1), uv = layer_point(mix(h0, h1, j), u); h0 = h1;
        float a = layer_cover(uv, g, u, rows);
        if (a <= 0) continue;
        float4 c = source_at(saturate(uv.xy), dx, dy, u, rows, table, t0, t1, t2, t3, t4, t5);
        a *= c.a; acc += float4(tf_decode(FC_SRC_TF, u.srcTf.k, c.rgb) * a, a);
    }
    if (acc.a <= 1e-6f) return float4(0);
    return float4(tf_encode(FC_SRC_TF, u.srcTf.k, acc.rgb / acc.a), acc.a / float(n));
}
inline float3 to_node(float3 v, constant LayerU& u) {
    if (FC_BITS & 1) { float3 l = tf_decode(FC_SRC_TF, u.srcTf.k, v); if (FC_SRC_TF == TF_LINEAR) l = light_held(l); l = u.srcToNode * (l * u.misc.x); if (FC_BITS & 131072) l = u.apToNode * gamut_compress_13(l); v = tf_encode(FC_NODE_TF, u.nodeTf.k, l); }
    return v;
}

// light rendered for the display, and the way back
//@@OCIO@@
inline float3 rendered(constant LayerU& u, constant float* aces, float3 l) { if (FC_BITS & 262144) return ocio_run(aces + u.drt.light, u.drt, aces, l); if (FC_BITS & 1048576) return vivid_apply(u.drt, l, (FC_BITS & 2097152) != 0); return FC_BITS & 65536 ? aces2_apply(u.drt, aces, l) : drt_apply(u.drt, l); }
inline float3 unrendered(constant LayerU& u, constant float* aces, float3 l) { return FC_BITS & 65536 ? u.fromDisplay * aces2_unrender(u.drt, aces, saturate(l)) : drt_inverse(u.drt, u.fromDisplay, l); }

struct FOut { float4 c [[color(0)]]; };
// the target would cut half floats off (white 0.9995, an eighth of a 10-bit code too dark everywhere); this rounds them
inline float4 stored(float4 v) { return FC_BITS & 16384 ? float4(half4(clamp(v, -65504.0f, 65504.0f))) : v; }
fragment FOut layer_fs(VOut in [[stage_in]], float4 dst [[color(0)]], constant LayerU& u [[buffer(0)]], constant NodeU* nodes [[buffer(1)]], constant WinU* wins [[buffer(2)]],
                       constant float2* pts [[buffer(3)]], constant float* cv [[buffer(4)]], constant OpU* ops [[buffer(5)]], constant float3x3* path [[buffer(6)]], constant float3x3* steady [[buffer(7)]], constant float2* reduce [[buffer(8)]], constant float* aces [[buffer(9)]],
                       texture2d<float> t0 [[texture(0)]], texture2d<float> t1 [[texture(1)]], texture2d<float> t2 [[texture(2)]], texture3d<float> camLut [[texture(3)]], texture3d<float> lookLut [[texture(4)]],
                       texture2d<float> t3 [[texture(5)]], texture2d<float> t4 [[texture(6)]], texture2d<float> t5 [[texture(7)]],
                       array<texture3d<float>, 8> luts [[texture(8)]]
#ifdef EXT_OPS
                       , Imgs imgs [[texture(16)]], Mattes mattes [[texture(32)]]
#endif
) {
    // (a part of the frame may be drawn alone: places are those of the frame, pixels of other pictures those of the part)
    const float2 at = in.pos.xy + u.staySoft.zw;
    float2 fuv = at * u.outSize.zw; float a = 1; float4 c;
    if (FC_KIND == SRC_MOVED) {
        uint2 g = uint2(in.pos.xy); float4 s = t0.read(g); a = saturate(s.a + t2.read(g).a - t1.read(g).a); if (a <= 0) discard_fragment();
        c = s.a > 1e-5f ? float4(s.rgb / s.a, saturate(s.a / a)) : float4(0);
    }
    else if (FC_KIND == SRC_DST || FC_KIND == SRC_SNAP) {
        float4 s = FC_KIND == SRC_DST ? dst : t0.read(uint2(in.pos.xy)); c = s.a > 1e-5f ? float4(s.rgb / s.a, s.a) : float4(0);
        if (!(FC_BITS & 8)) { float3 uv = layer_uv(at, u.dst2src, u); a = layer_cover(uv, fwidth(uv.xy), u, steady); if (a <= 0) discard_fragment(); }
    }
    else if (FC_BITS & 128) { c = source_blurred(at, u, path, steady, reduce, t0, t1, t2, t3, t4, t5); a = c.a; if (a <= 0) { if (FC_BLEND >= 23) return FOut{float4(0)}; discard_fragment(); } }
    else {
        float3 uv = layer_uv(at, u.dst2src, u);
        float2 dx = dfdx(uv.xy), dy = dfdy(uv.xy);
        // a stencil keeps nothing where it is not
        if (!(FC_BITS & (8 | 512))) { a = layer_cover(uv, fwidth(uv.xy), u, steady); if (a <= 0) { if (FC_BLEND >= 23) return FOut{float4(0)}; discard_fragment(); } }
        if (FC_KIND == SRC_NODE) c = float4(0, 0, 0, 1);
        else c = source_at(saturate(uv.xy), dx, dy, u, steady, reduce, t0, t1, t2, t3, t4, t5);
        a *= c.a;
    }
    float3 v = to_node(c.rgb, u);
#ifdef EXT_OPS
    if (u.ext2.z) { float4 s = imgs[u.ext2.z - 1].read(uint2(in.pos.xy) + uint2(0, u.strip.x)); a *= u.strip.y ? s.r : s.a; }
#endif
    if (FC_BITS & 4) {
        float4 r[16]; r[0] = float4(v, 1);
#ifdef EXT_OPS
        uint2 px = uint2(in.pos.xy) + uint2(0, u.strip.x);
#endif
        float4 o = grade_program(r, fuv, u, nodes, ops, FC_NODE_TF, wins, pts, cv, luts IMG_ARG); v = o.rgb;
        if (FC_BITS & 1024) a *= o.w;
    }
    if (FC_OUT == OUT_DRT) v = rendered(u, aces, tf_decode(FC_NODE_TF, u.nodeTf.k, v));
    else if (FC_OUT == OUT_LUT) {
        float3 o = lut3(camLut, v);
        if (FC_BITS & 32) { o = u.lutToOut * tf_decode(u.outTf.kind, u.outTf.k, o); if (FC_BITS & 4096) o = unrendered(u, aces, o); else if (u.outTf.kind == TF_HLG) o = hlg_light(o, u.drt.luma.xyz); o = display_code(u.drt, o); }
        if (u.misc.w != 1.0f) { // less of the LUT is more of the managed picture, and more of it less
            float3 l = tf_decode(FC_NODE_TF, u.nodeTf.k, v);
            bool inverse = (FC_BITS & 4096) && u.drt.light == LIGHT_DISPLAY;
            o = mix(inverse ? tf_encode(u.drt.outTf.kind, u.drt.outTf.k, unrendered(u, aces, u.drt.toDisplay * l)) : rendered(u, aces, l), o, u.misc.w);
        }
        v = o;
    }
    else if (FC_OUT == OUT_CONVERT) {
        float3 l = tf_decode(FC_NODE_TF, u.nodeTf.k, v);
        v = FC_BITS & 4096 ? tf_encode(u.drt.outTf.kind, u.drt.outTf.k, unrendered(u, aces, u.drt.toDisplay * l)) : drt_convert(u.drt, l);
    }
    if (FC_BITS & 2) v = FC_BITS & 8192 ? look_hdr(v, u, lookLut) : mix(v, lut3(lookLut, v), u.layerSize.w);
    if (FC_BITS & 32768) { const float s = max(u.staySoft.x, 1.0f); const float2 lo = (at - u.stay.xy) / s + 0.5f, hi = (u.stay.zw - at) / s + 0.5f; a *= saturate(lo.x) * saturate(lo.y) * saturate(hi.x) * saturate(hi.y); }
    a *= u.misc.y;
    if (FC_KIND == SRC_DST || FC_KIND == SRC_SNAP || FC_KIND == SRC_MOVED) {
        if (FC_BLEND != 0) v = blend_rgb(FC_BLEND, dst.a > 1e-5f ? dst.rgb / dst.a : float3(0), v);
        return FOut{stored(mix(dst, float4(v * c.a, c.a), a))};
    }
    return FOut{stored(composite(FC_BLEND, dst, v, a))};
}
#ifdef EXT_OPS
// ---- one fused segment of a node graph that has neighbourhood nodes: evaluates pixel programs into node-space images
kernel void stage_cs(constant LayerU& u [[buffer(0)]], constant NodeU* nodes [[buffer(1)]], constant WinU* wins [[buffer(2)]], constant float2* pts [[buffer(3)]], constant float* cv [[buffer(4)]], constant OpU* ops [[buffer(5)]], constant float3x3* path [[buffer(6)]], constant float3x3* steady [[buffer(7)]], constant float2* reduce [[buffer(8)]],
                     texture2d<float> t0 [[texture(0)]], texture2d<float> t1 [[texture(1)]], texture2d<float> t2 [[texture(2)]], texture2d<float> t3 [[texture(5)]], texture2d<float> t4 [[texture(6)]], texture2d<float> t5 [[texture(7)]],
                     array<texture3d<float>, 8> luts [[texture(8)]], Imgs imgs [[texture(16)]], Mattes mattes [[texture(32)]], array<texture2d<float, access::write>, 7> outs [[texture(24)]], uint2 px [[thread_position_in_grid]]) {
    float2 p = float2(px) + 0.5f + u.staySoft.zw, fuv = p * u.outSize.zw; float4 c = float4(0, 0, 0, 1);
    if (FC_KIND != SRC_NODE) {
        if (FC_BITS & 128) c = source_blurred(p, u, path, steady, reduce, t0, t1, t2, t3, t4, t5);
        else { // the picture is continued past its edges so that neighbourhood operations never see a border; coverage is applied when compositing
            float3 uv = layer_uv(p, u.dst2src, u), ux = layer_uv(p + float2(1, 0), u.dst2src, u), uy = layer_uv(p + float2(0, 1), u.dst2src, u);
            float2 dx = ux.xy - uv.xy, dy = uy.xy - uv.xy, g = (abs(dx) + abs(dy)) * (u.misc.z * 0.5f + 0.5f);
            c = source_at(clamp(uv.xy, saturate(u.crop.xy - g), saturate(u.crop.zw + g)), dx, dy, u, steady, reduce, t0, t1, t2, t3, t4, t5);
        }
    }
    float4 r[16]; r[0] = float4(to_node(c.rgb, u), 1);
    if (FC_BITS & 4) grade_program(r, fuv, u, nodes, ops, FC_NODE_TF, wins, pts, cv, luts IMG_ARG);
#ifdef JIT_STORES
    for (uint i = 0; i < JIT_STORES; i++) { uint st = JIT_STORE_REG[i];
#else
    for (uint i = 0; i < u.ext2.y; i++) { uint st = u.stores[i >> 2][i & 3];
#endif
        float4 v = r[st & 15];
        if (u.ext2.w == i + 1) v.w = c.a;
        if (st & 256) v = v.wwww; // matte-only image
        outs[i].write(clamp(v, -60000.0f, 60000.0f), px);
    }
}
// ---- a mask of the source laid over the frame as the picture is; smooth when it is enlarged, averaged when it is reduced
inline float mask_at(texture2d<float> t, float2 uv) { // cubic B-spline in four bilinear taps
    float2 z = float2(t.get_width(), t.get_height()), p = uv * z - 0.5f, f = fract(p), b = floor(p), g = 1 - f;
    float2 w0 = g * g * g / 6, w3 = f * f * f / 6, w1 = 2.0f / 3 - 0.5f * f * f * (2 - f), w2 = 1 - w0 - w1 - w3;
    float2 a = w0 + w1, c = w2 + w3, l = (b - 0.5f + w1 / a) / z, h = (b + 1.5f + w3 / c) / z;
    return (t.sample(sLin, l).r * a.x + t.sample(sLin, float2(h.x, l.y)).r * c.x) * a.y + (t.sample(sLin, float2(l.x, h.y)).r * a.x + t.sample(sLin, h).r * c.x) * c.y;
}
kernel void matte_cs(constant LayerU& u [[buffer(0)]], constant float3x3* steady [[buffer(7)]], texture2d<float> mask [[texture(0)]], texture2d<float, access::write> out [[texture(24)]], uint2 g [[thread_position_in_grid]]) {
    float2 p = float2(g) + 0.5f, z = float2(mask.get_width(), mask.get_height()); float3 uv = layer_uv(p, u.dst2src, u), ux = layer_uv(p + float2(1, 0), u.dst2src, u), uy = layer_uv(p + float2(0, 1), u.dst2src, u);
    uint n = uint(clamp(ceil(max(length((ux.xy - uv.xy) * z), length((uy.xy - uv.xy) * z)) - 0.25f), 1.0f, 4.0f)); float m = 0;
    for (uint j = 0; j < n; j++) for (uint i = 0; i < n; i++) {
        float2 q = uv.xy + (ux.xy - uv.xy) * ((float(i) + 0.5f) / float(n) - 0.5f) + (uy.xy - uv.xy) * ((float(j) + 0.5f) / float(n) - 0.5f);
        if (FC_BITS & 2048) q = steady_uv(q, steady, u.flags.x, 0);
        if (uv.z > 0 && all(q >= 0) && all(q <= 1)) m += n == 1 ? mask_at(mask, q) : mask.sample(sLin, q).r;
    }
    out.write(float4(m / float(n * n)), g);
}
// ---- frame between two decoded frames: both are warped along the motion that passes through each output pixel (upright, source code values)
inline float4 fetch_smooth(float2 r, constant LayerU& u, texture2d<float> t0, texture2d<float> t1, texture2d<float> t2) { // Catmull-Rom in raster space
    float2 sz = u.ext.zw, p = r * sz - 0.5f, f = fract(p), b = floor(p) + 0.5f;
    float2 w0 = f * (-0.5f + f * (1 - 0.5f * f)), w1 = 1 + f * f * (-2.5f + 1.5f * f), w2 = f * (0.5f + f * (2 - 1.5f * f)), w3 = f * f * (-0.5f + 0.5f * f), w12 = w1 + w2;
    float2 p0 = (b - 1) / sz, p3 = (b + 2) / sz, p12 = (b + w2 / w12) / sz; Taps c = taps_none();
    float2 q[5] = {float2(p12.x, p0.y), float2(p0.x, p12.y), p12, float2(p3.x, p12.y), float2(p12.x, p3.y)}; float w[5] = {w12.x * w0.y, w0.x * w12.y, w12.x * w12.y, w3.x * w12.y, w12.x * w3.y};
    float4 v[5]; for (int i = 0; i < 5; i++) { v[i] = fetch_tex(saturate(q[i]), u, FC_KIND, t0, t1, t2); taps_add(c, v[i], w[i]); }
    return taps_end(c, v, 5, false);
}
kernel void warp_cs(constant LayerU& u [[buffer(0)]], texture2d<float> t0 [[texture(0)]], texture2d<float> t1 [[texture(1)]], texture2d<float> t2 [[texture(2)]], texture2d<float> t3 [[texture(5)]], texture2d<float> t4 [[texture(6)]], texture2d<float> t5 [[texture(7)]],
                    texture2d<float> mid [[texture(8)]], texture2d<float> ab [[texture(9)]], texture2d<float> ba [[texture(10)]], texture2d<float, access::write> out [[texture(24)]], uint2 g [[thread_position_in_grid]]) {
    float2 r = orient((float2(g) + 0.5f) / float2(out.get_width(), out.get_height()), u.flags.y), bs = float2(mid.get_width(), mid.get_height()); float t = u.ext.x;
    // motion at this pixel: of the surrounding estimates, the one under which both frames agree best (keeps object outlines sharp)
    float2 f0 = mid.sample(sLin, r).rg / bs, best = f0; float cost = 1e9f; float2 q = r * bs - 0.5f; int2 b = int2(floor(q)), m = int2(bs) - 1;
    for (int k = 0; k < 5; k++) {
        float2 f = k == 0 ? f0 : mid.read(uint2(clamp(b + int2(k - 1 & 1, (k - 1) >> 1), int2(0), m))).rg / bs;
        float ya = t0.sample(sLin, u.srcRect.xy + saturate(r - f * t) * u.srcRect.zw).r, yb = t3.sample(sLin, u.srcRect.xy + saturate(r + f * (1 - t)) * u.srcRect.zw).r;
        float e = abs(ya - yb) + (k ? 0.004f : 0.0f); if (e < cost) { cost = e; best = f; }
    }
    float2 ra = r - best * t, rb = r + best * (1 - t);
    float4 A = fetch_smooth(ra, u, t0, t1, t2), B = fetch_smooth(rb, u, t3, t4, t5);
    // a frame in which this point is hidden (its own motion says otherwise) or outside does not contribute
    float2 fa = ab.sample(sLin, ra).rg - best * bs, fb = -ba.sample(sLin, rb).rg - best * bs; float tol = 1.0f + 0.04f * length(best * bs);
    float va = exp(-dot(fa, fa) / (2 * tol * tol)), vb = exp(-dot(fb, fb) / (2 * tol * tol));
    va *= all(ra > 0) && all(ra < 1) ? 1.0f : 1e-3f; vb *= all(rb > 0) && all(rb < 1) ? 1.0f : 1e-3f;
    // when the frames agree there is no reason to prefer one
    float agree = 1 - smoothstep(0.02f, 0.08f, length(A.rgb - B.rgb)), known = max(agree, smoothstep(0.05f, 0.35f, max(va, vb))); va = mix(va, 1.0f, agree); vb = mix(vb, 1.0f, agree);
    float wa = (1 - t) * (va + 1e-3f), wb = t * (vb + 1e-3f);
    float4 o = (A * wa + B * wb) / (wa + wb);
    if (known < 1) { // what was not found in either frame (thin, fast things) fades over with the motion of its surroundings instead of being torn
        float2 f = f0 * bs * 2; for (int k = 0; k < 8; k++) { float an = float(k) * (M_PI_F / 4); f += mid.sample(sLin, r + float2(cos(an), sin(an)) * 12 / bs).rg; } f /= 10 * bs;
        o = mix(mix(fetch_smooth(r - f * t, u, t0, t1, t2), fetch_smooth(r + f * (1 - t), u, t3, t4, t5), t), o, known);
    } if (u.flags.z != 0 && o.a > 1e-5f) o.rgb /= o.a; out.write(o, g);
}
#endif

// ---- viewer: display-encoded composite -> layer color space (extended sRGB-encoded P3), bicubic-free resample handled by caller
struct ViewU { float3x3 toP3; TF srcTf; float4 a; /* gain, showMode, -, - */ };
fragment float4 copy_fs(VOut in [[stage_in]], texture2d<float> t [[texture(0)]], constant float4& r [[buffer(0)]]) { return t.sample(sLin, in.pos.xy * r.xy + r.zw); }
