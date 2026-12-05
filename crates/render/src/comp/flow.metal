// Optical flow in compositions (comp-flow). Pictures are of the graph: premultiplied light. Motion is that of fx.flow: pixels of its base level, which
// is smaller than the frame or as large; here it is used through normalized places.
struct CfU { float4 a; float4 b; };

// what is compared: light as codes of a display (a power of 1/2.4), what is brighter than white pressed together
inline float cf_code(float3 c) { const float y = max(dot(c, float3(0.2126f, 0.7152f, 0.0722f)), 0.0f); return y <= 1 ? pow(y, 1 / 2.4f) : 1 + log2(y) * 0.25f; }
inline float3 cf_codes(float3 c) { c = max(c, 0.0f); return select(1 + log2(max(c, 1e-6f)) * 0.25f, pow(c, 1 / 2.4f), c <= 1); }
inline bool cf_in(float2 r) { return all(r > 0) && all(r < 1); }
kernel void cf_luma(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], uint2 g [[thread_position_in_grid]]) {
    const float2 sz = float2(o.get_width(), o.get_height()), p = (float2(g) + 0.5f) / sz, d = 0.25f / sz; float s = 0;
    for (int j = -1; j <= 1; j += 2) for (int i = -1; i <= 1; i += 2) s += cf_code(t.sample(sLin, p + d * float2(i, j), level(0)).rgb);
    o.write(float4(s * 0.25f), g);
}
// how sure the motion F of a place r is: it comes back by R, and the two pictures look alike there
inline float cf_sure(texture2d<float> F, texture2d<float> R, texture2d<float> A, texture2d<float> B, float2 r) {
    const float2 bs = tsize(F), f = F.sample(sLin, r, level(0)).rg, q = r + f / bs, back = R.sample(sLin, q, level(0)).rg;
    const float far = length(f + back), tol = 0.6f + 0.05f * length(f), e = abs(A.sample(sLin, r, level(0)).r - B.sample(sLin, q, level(0)).r);
    return cf_in(q) ? exp(-far * far / (2 * tol * tol)) * (1 - sstep(0.04f, 0.15f, e)) : 0.0f;
}
// rg: the motion of the first picture to the second, frame pixels times u.a.xy (per pixel of the base level); b: how sure; a: 1
kernel void cf_vectors(texture2d<float, access::write> o [[texture(0)]], texture2d<float> F [[texture(4)]], texture2d<float> R [[texture(5)]], texture2d<float> A [[texture(6)]], texture2d<float> B [[texture(7)]],
                       constant CfU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 r = (float2(g) + 0.5f) / float2(o.get_width(), o.get_height());
    o.write(float4(F.sample(sLin, r, level(0)).rg * u.a.xy, cf_sure(F, R, A, B, r), 1), g);
}
// What the end r of a motion f (base pixels) in a picture says of it: x, how sure its own motion F to the other picture is (it comes back by R); y, how
// much that motion is f. Sure and f: it is seen moving so; sure and otherwise: something else is seen there (what moves as f is hidden behind it); unsure:
// what is there is hidden in the other picture, and says nothing.
inline float2 cf_end(texture2d<float> F, texture2d<float> R, float2 r, float2 f, float2 bs) {
    const float2 own = F.sample(sLin, r, level(0)).rg, q = r + own / bs, back = R.sample(sLin, q, level(0)).rg, d = own - f, e = own + back;
    const float tol = 1.0f + 0.04f * length(f), sure = cf_in(r) && cf_in(q) ? exp(-dot(e, e) / (2 * tol * tol)) : 0.0f;
    return float2(sure, exp(-dot(d, d) / (2 * tol * tol)));
}
// How little a motion f (base pixels) from ra in A to rb in B is seen at both ends (0: wholly): what lies about them looks alike, in colour and over 3 by 3
// pixels of the base; and a little, for what looks alike everywhere, whether each moves so and comes back.
inline float cf_both(texture2d<float> A, texture2d<float> B, texture2d<float> ab, texture2d<float> ba, texture2d<float> LA, texture2d<float> LB, float2 ra, float2 rb, float2 f, float2 bs) {
    const float2 ea = cf_end(ab, ba, ra, f, bs), eb = cf_end(ba, ab, rb, -f, bs); float d = 0;
    for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) { const float2 k = float2(i, j) / bs; d += abs(LA.sample(sLin, ra + k, level(0)).r - LB.sample(sLin, rb + k, level(0)).r); }
    const float3 c = abs(cf_codes(A.sample(sLin, ra, level(0)).rgb) - cf_codes(B.sample(sLin, rb, level(0)).rgb));
    return 2 * d / 9 + 4 * max(c.r, max(c.g, c.b)) + 0.25f * (2 - ea.x * ea.y - eb.x * eb.y);
}
// The moment u.a.x between A and B. Motions are taken from the place and from around it, as far as what one picture hides reaches, and each is explained in
// one of three ways: seen at both ends (they look alike and each moves so and comes back); seen in A alone (there it does not come back: B hides it; at its end
// in B something is seen that comes back and moves otherwise), or in B alone. One seen in a picture alone must be the motion of something beside it that is
// seen at both ends where it comes from and looks like what is seen. The picture that hides it counts for nothing; what neither shows fades over with the motion
// of its surroundings.
kernel void cf_tween(texture2d<float, access::write> o [[texture(0)]], texture2d<float> A [[texture(4)]], texture2d<float> B [[texture(5)]], texture2d<float> mid [[texture(6)]], texture2d<float> ab [[texture(7)]],
                     texture2d<float> ba [[texture(8)]], texture2d<float> LA [[texture(9)]], texture2d<float> LB [[texture(10)]], constant CfU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float2 r = (float2(g) + 0.5f) / float2(o.get_width(), o.get_height()), bs = tsize(mid); const float t = u.a.x;
    const float2 f0 = mid.sample(sLin, r, level(0)).rg / bs; float2 best = f0; float cost = 1e9f, hid_a = 0, hid_b = 0; const int2 b = int2(floor(r * bs - 0.5f)), m = int2(bs) - 1;
    for (int k = 0; k < 29; k++) {
        // here, the four nearest of the base, and eight ways at 5, 11 and 18 pixels of it
        const float an = float(k - 5) * (M_PI_F / 4), reach = k < 13 ? 5.0f : k < 21 ? 11.0f : 18.0f;
        const float2 off = k < 5 ? float2(0) : float2(cos(an), sin(an)) * reach / bs;
        const float2 f = k == 0 ? f0 : k < 5 ? mid.read(uint2(clamp(b + int2((k - 1) & 1, (k - 1) >> 1), int2(0), m))).rg / bs : mid.sample(sLin, r + off, level(0)).rg / bs;
        const float2 ra = r - f * t, rb = r + f * (1 - t), ea = cf_end(ab, ba, ra, f * bs, bs), eb = cf_end(ba, ab, rb, -f * bs, bs);
        const float both = cf_both(A, B, ab, ba, LA, LB, ra, rb, f * bs, bs);
        // (seen in one alone: of the place itself nothing says what it looks like)
        const float ha = ea.x * (1 - ea.y), hb = eb.x * (1 - eb.y);
        const float3 la = abs(cf_codes(A.sample(sLin, ra, level(0)).rgb) - cf_codes(A.sample(sLin, ra + off, level(0)).rgb));
        const float3 lb = abs(cf_codes(B.sample(sLin, rb, level(0)).rgb) - cf_codes(B.sample(sLin, rb + off, level(0)).rgb));
        const float from = k < 5 ? 0.3f : cf_both(A, B, ab, ba, LA, LB, ra + off, rb + off, f * bs, bs);
        const float in_a = 0.3f + (1 - hb) + ea.x + max(la.r, max(la.g, la.b)) + from, in_b = 0.3f + (1 - ha) + eb.x + max(lb.r, max(lb.g, lb.b)) + from;
        const float e = min(both, min(in_a, in_b)) + (k ? 0.004f : 0.0f);
        if (e < cost) { cost = e; best = f; hid_a = both <= min(in_a, in_b) ? 0.0f : in_b < in_a ? 1.0f : 0.0f; hid_b = both <= min(in_a, in_b) ? 0.0f : in_a <= in_b ? 1.0f : 0.0f; }
    }
    const float2 ra = r - best * t, rb = r + best * (1 - t);
    const float4 a = A.sample(sLin, ra, level(0)), c = B.sample(sLin, rb, level(0));
    float va = (1 - hid_a) * (cf_in(ra) ? 1.0f : 1e-3f), vb = (1 - hid_b) * (cf_in(rb) ? 1.0f : 1e-3f);
    // when both look alike there is no reason to prefer one
    const float3 d = abs(cf_codes(a.rgb) - cf_codes(c.rgb)); const float agree = 1 - sstep(0.02f, 0.08f, max(d.r, max(d.g, d.b))), known = max(agree, sstep(0.05f, 0.35f, max(va, vb)));
    va = mix(va, 1.0f, agree); vb = mix(vb, 1.0f, agree);
    const float wa = (1 - t) * (va + 1e-3f), wb = t * (vb + 1e-3f); float4 out = (a * wa + c * wb) / (wa + wb);
    if (known < 1) {
        float2 f = f0 * bs * 2; for (int k = 0; k < 8; k++) { const float an = float(k) * (M_PI_F / 4); f += mid.sample(sLin, r + float2(cos(an), sin(an)) * 12 / bs, level(0)).rg; } f /= 10 * bs;
        out = mix(mix(A.sample(sLin, r - f * t, level(0)), B.sample(sLin, r + f * (1 - t), level(0)), t), out, known);
    }
    o.write(out, g);
}
// ---- the first picture and others brought to it: a sum (o0) and its weight (o1)
kernel void cf_first(texture2d<float, access::write> o [[texture(0)]], texture2d<float, access::write> w [[texture(1)]], texture2d<float> C [[texture(4)]], constant CfU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    o.write(C.read(g) * u.a.x, g); w.write(float4(u.a.x), g);
}
// u.a: weight of this picture by how far away it is, noise (standard deviation, codes; 0: not looked at)
kernel void cf_add(texture2d<float, access::write> o [[texture(0)]], texture2d<float, access::write> wo [[texture(1)]], texture2d<float> S [[texture(4)]], texture2d<float> W [[texture(5)]], texture2d<float> C [[texture(6)]],
                   texture2d<float> N [[texture(7)]], texture2d<float> F [[texture(8)]], texture2d<float> R [[texture(9)]], texture2d<float> LC [[texture(10)]], texture2d<float> LN [[texture(11)]], constant CfU& u [[buffer(0)]],
                   uint2 g [[thread_position_in_grid]]) {
    const float2 sz = float2(o.get_width(), o.get_height()), r = (float2(g) + 0.5f) / sz, bs = tsize(F), f = F.sample(sLin, r, level(0)).rg / bs, q = r + f;
    float w = u.a.x * cf_sure(F, R, LC, LN, r);
    if (u.a.y > 0) {
        // as alike as noise lets two pictures of one thing be, over a patch of 3 by 3 (of what both are made of: of the base level)
        const float2 lp = 1.0f / tsize(LC); float d2 = 0;
        for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) { const float2 k = float2(i, j) * lp; const float e = LC.sample(sLin, r + k, level(0)).r - LN.sample(sLin, q + k, level(0)).r; d2 += e * e; }
        const float s2 = u.a.y * u.a.y; w *= exp(-max(d2 / 9 - 2 * s2, 0.0f) / (2 * s2));
    }
    o.write(S.read(g) + N.sample(sLin, q, level(0)) * w, g); wo.write(W.read(g) + w, g);
}
// u.a.x: 0 every channel, 1 colour alone, 2 alpha alone
kernel void cf_end(texture2d<float, access::write> o [[texture(0)]], texture2d<float> S [[texture(4)]], texture2d<float> W [[texture(5)]], texture2d<float> C [[texture(6)]], constant CfU& u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float4 c = C.read(g), m = S.read(g) / max(W.read(g).r, 1e-6f); const int ch = int(u.a.x);
    o.write(float4(ch == 2 ? c.rgb : m.rgb, ch == 1 ? c.a : m.a), g);
}
// the motion T (base pixels) followed by the motion F from where T leads
kernel void cf_chain(texture2d<float, access::write> o [[texture(0)]], texture2d<float> T [[texture(4)]], texture2d<float> F [[texture(5)]], uint2 g [[thread_position_in_grid]]) {
    const float2 t = T.read(g).rg; o.write(float4(t + F.sample(sLin, (float2(g) + 0.5f + t) / tsize(T), level(0)).rg, 0, 0), g);
}
// the picture I (of the reference) where the plate now shows what lay at the reference: along F (now to the reference)
kernel void cf_follow(texture2d<float, access::write> o [[texture(0)]], texture2d<float> I [[texture(4)]], texture2d<float> F [[texture(5)]], uint2 g [[thread_position_in_grid]]) {
    const float2 r = (float2(g) + 0.5f) / float2(o.get_width(), o.get_height());
    o.write(I.sample(sZero, r + F.sample(sLin, r, level(0)).rg / tsize(F), level(0)), g);
}
