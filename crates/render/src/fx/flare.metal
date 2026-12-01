// A lens flare: light of a lamp scattered in a lens, added to the picture in linear light.
struct FlareU { float4 a; /* place px, size px, intensity */ float4 b; /* ghosts, streak, glare, rays */ float4 c; /* aspect of ghosts, streak's thickness, turn of the rays, number of ghosts */ float4 tint; /* linear, - */ float4 warm; /* colour of the glare */ float4 cool; /* colour of the streak */ };
struct GhostU { float4 a; /* where on the line through the middle (0 lamp, 1 the middle), radius, strength, rim */ float4 color; };
// how much of the lamp is seen: the share of light in a disc about it
struct SeenU { float4 a; /* place px, radius px, threshold */ };
kernel void fl_seen(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant SeenU& u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    float s = 0, n = 0; const float2 is = 1.0f / tsize(t);
    for (int k = 0; k < 400; k++) { // points that fill a disc evenly
        const float r = sqrt((float(k) + 0.5f) / 400), th = float(k) * 2.39996323f; const float2 p = u.a.xy + u.a.z * r * float2(cos(th), sin(th)); const float4 c = t.sample(sZero, p * is, level(0)); n += 1;
        if (c.a > 1e-3f) { const float y = pow(max(luma_of(e, enc_decode(e, c.rgb / c.a)), 0.0f), 1 / 2.4f); s += sstep(u.a.w - 0.08f, u.a.w + 0.08f, y) * c.a; }
    }
    o.write(float4(s / n), g);
}
kernel void fl_flare(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], texture2d<float> seen [[texture(5)]], constant FlareU& u [[buffer(0)]], constant GhostU* ghosts [[buffer(2)]], constant EncU& e [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    const float4 s = t.read(g); const float2 sz = tsize(t), p = float2(g) + 0.5f, d = (p - u.a.xy) / u.a.z; const float r = length(d), amount = u.a.w * seen.read(uint2(0)).r; float3 l = float3(0);
    // glare: a core and a wide veil; nothing is left of it at the edge of its reach
    const float ends = sstep(1.0f, 0.4f, r * 0.45f); l += u.warm.rgb * (u.b.z * (exp(-r * r * 60) * 1.6f + 0.20f * exp(-r * 4.5f) + 0.03f * ends / (1 + 6 * r)) * ends);
    // rays of the aperture
    if (u.b.w > 0) { const float th = atan2(d.y, d.x) + u.c.z, n = 7; const float ray = pow(abs(cos(th * n)), 60.0f) + 0.5f * pow(abs(cos(th * n * 0.5f + 0.9f)), 120.0f); l += u.warm.rgb * (u.b.w * 0.5f * ray * exp(-r * 3.2f) * ends * sstep(0.02f, 0.30f, r)); }
    // a streak across
    if (u.b.y > 0) { const float y = abs(d.y) / u.c.y, x = abs(d.x) / 2.6f; l += u.cool.rgb * (u.b.y * (exp(-y * y * 4) * 0.9f + exp(-y * 1.5f) * 0.1f) * sstep(1.0f, 0.0f, x) * exp(-x * 2.2f)); }
    // ghosts: the lamp mirrored between the lenses, on the line through the middle of the frame
    const float2 axis = sz * 0.5f - u.a.xy; const float px = 1 / u.a.z;
    for (int i = 0; i < int(u.c.w); i++) { constant GhostU& k = ghosts[i]; const float2 q = (p - (u.a.xy + axis * k.a.x)) / (u.a.z * float2(1, u.c.x)); const float x = length(q) / k.a.y, inside = saturate((1 - x) * k.a.y / (3 * px) + 0.5f) ; l += k.color.rgb * (u.b.x * k.a.z * inside * mix(1.0f, x * x * x, k.a.w)); }
    const float4 c = to_linear(e, s); const float3 add = max(e.from709 * (l * u.tint.rgb * amount), 0.0f); const float ha = saturate(max3(add.r, add.g, add.b));
    o.write(from_linear(e, float4(c.rgb + add, c.a + ha * (1 - c.a))), g);
}
