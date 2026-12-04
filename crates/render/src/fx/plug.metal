// ======================================================================= what the kernels of plug-ins are written with (pn_model::plug::emit)
// Where a kernel is. `p`: what the plug-in is set to, a row for each parameter.
struct PX { float2 uv; float2 position; float2 size; float px; float time; float frame; float progress; float seed; constant EncU* e; constant float4* p; };
inline PX pk_begin(constant float4* u, constant EncU* e, uint2 g) {
    PX w; w.position = float2(g) + 0.5f; w.size = u[0].xy; w.uv = w.position / u[0].xy; w.px = u[0].z; w.progress = u[0].w; w.time = u[1].x; w.frame = u[1].y; w.seed = u[1].z; w.e = e; w.p = u + 2;
    return w;
}
// What no number is, is nothing; what a half cannot hold is the largest it can. (By the bits: the compiler may take it that there is no NaN.)
inline float4 pk_end(float4 c) {
    uint4 b = as_type<uint4>(c) & 0x7fffffffu;
    c = select(c, float4(0), b > 0x7f7fffffu);
    return float4(clamp(c.rgb, -65000.0f, 65000.0f), clamp(c.a, 0.0f, 1.0f));
}
inline int pk_at(int i, int n) { return clamp(i, 0, n - 1); }
// whole numbers go round at their ends, and are divided by nothing without harm
#define PK_WHOLE(T, U, B) \
inline T pk_add(T a, T b) { return T(U(a) + U(b)); } \
inline T pk_sub(T a, T b) { return T(U(a) - U(b)); } \
inline T pk_mul(T a, T b) { return T(U(a) * U(b)); } \
inline T pk_shl(T a, T b) { return T(U(a) << (U(b) & U(31))); } \
inline T pk_shr(T a, T b) { return a >> T(U(b) & U(31)); }
#define PK_INT(T, U, B, F) PK_WHOLE(T, U, B) \
inline T pk_neg(T a) { return T(U(0) - U(a)); } \
inline T pk_abs(T a) { return select(a, pk_neg(a), a < T(0)); } \
inline T pk_div(T a, T b) { B z = b == T(0), m = b == T(-1); T q = a / select(b, T(1), z | m); return select(select(q, pk_neg(a), m), T(0), z); } \
inline T pk_mod(T a, T b) { B z = (b == T(0)) | (b == T(-1)); return select(a % select(b, T(1), z), T(0), z); } \
inline T pk_int(F x) { B no = (as_type<U>(x) & U(0x7fffffffu)) > U(0x7f800000u); return T(clamp(select(x, F(0), no), F(-2147483520.0f), F(2147483520.0f))); } \
inline U pk_uint(F x) { B no = (as_type<U>(x) & U(0x7fffffffu)) > U(0x7f800000u); return U(clamp(select(x, F(0), no), F(0), F(4294967040.0f))); }
#define PK_UINT(T, B) PK_WHOLE(T, T, B) \
inline T pk_abs(T a) { return a; } \
inline T pk_div(T a, T b) { B z = b == T(0); return select(a / select(b, T(1), z), T(0), z); } \
inline T pk_mod(T a, T b) { B z = b == T(0); return select(a % select(b, T(1), z), T(0), z); }
PK_INT(int, uint, bool, float)
PK_INT(int2, uint2, bool2, float2)
PK_INT(int3, uint3, bool3, float3)
PK_INT(int4, uint4, bool4, float4)
PK_UINT(uint, bool)
PK_UINT(uint2, bool2)
PK_UINT(uint3, bool3)
PK_UINT(uint4, bool4)
inline float pk_abs(float a) { return fabs(a); }
inline float2 pk_abs(float2 a) { return fabs(a); }
inline float3 pk_abs(float3 a) { return fabs(a); }
inline float4 pk_abs(float4 a) { return fabs(a); }
template <typename T> inline T pk_clamp(T x, T a, T b) { return min(max(x, a), b); }
template <typename T> inline T pk_smoothstep(T a, T b, T x) { auto same = a == b; T t = select(clamp((x - a) / select(b - a, T(1), same), T(0), T(1)), select(T(0), T(1), x >= a), same); return t * t * (T(3) - T(2) * t); }
template <typename T> inline T pk_normalize(T v) { float d = length(v); return d > 0 ? v / d : T(0); }
// pictures: premultiplied code values
inline float4 pk_sample(texture2d<float> t, float2 at) { return t.sample(sLin, at, level(0)); }
inline float4 pk_zero(texture2d<float> t, float2 at) { return t.sample(sZero, at, level(0)); }
inline float4 pk_repeat(texture2d<float> t, float2 at) { return t.sample(sRep, at, level(0)); }
inline float4 pk_mirror(texture2d<float> t, float2 at) { return t.sample(sMir, at, level(0)); }
inline float4 pk_read(texture2d<float> t, int2 at) { return t.read(uint2(clamp(at, int2(0), int2(t.get_width(), t.get_height()) - 1))); }
// light and colour
inline float pk_luma(thread const PX& w, float3 c) { return dot(c, w.e->luma.rgb); }
inline float3 pk_to_linear(thread const PX& w, float3 c) { return enc_decode(*w.e, c); }
inline float3 pk_from_linear(thread const PX& w, float3 c) { return enc_encode(*w.e, c); }
inline float3 pk_to_rec709(thread const PX& w, float3 c) { return w.e->to709 * c; }
inline float3 pk_from_rec709(thread const PX& w, float3 c) { return w.e->from709 * c; }
inline float pk_white(thread const PX& w) { return w.e->info.y; }
inline float pk_grey(thread const PX& w) { return w.e->info.x; }
inline float4 pk_straight(thread const PX& w, float4 c) { return unpremul(c); }
inline float4 pk_premultiplied(thread const PX& w, float4 c) { return premul(c); }
inline float2 pk_rotate2(thread const PX& w, float2 v, float a) { float s = sin(a), c = cos(a); return float2(c * v.x - s * v.y, s * v.x + c * v.y); }
// chance: the same for the same place and the same seed on every graphics processor
inline float pk_random2(thread const PX& w, float2 p) { return hash13(int3(pk_int(floor(p)), pk_int(w.seed))); }
inline float pk_random3(thread const PX& w, float3 p) { return u01(pcg3(uint3(pk_int(floor(p))) + uint3(0, 0, uint(pk_int(w.seed)) * 7919u)).x); }
inline float pk_noise2(thread const PX& w, float2 p) { return vnoise(clamp(p, -1e6f, 1e6f), pk_uint(w.seed)); }
inline float pk_noise3(thread const PX& w, float3 p) { return gnoise3(clamp(p, -1e6f, 1e6f), pk_uint(w.seed)); }
