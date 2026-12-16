// Pictures that a frame processor of the system writes: made into none before, looked at afterwards (apple/processor.rs). By their bits: what is no number is
// nothing that arithmetic may be asked about.
#include <metal_stdlib>
using namespace metal;
kernel void pr_none(texture2d<float, access::write> o [[texture(0)]], uint2 g [[thread_position_in_grid]]) { o.write(as_type<float4>(uint4(0x7fc00000u)), g); }
// how many pixels have a colour that is no number; all of them are opaque
kernel void pr_whole(texture2d<float, access::read_write> o [[texture(0)]], device atomic_uint& bad [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    const float4 c = o.read(g);
    if (any((as_type<uint3>(c.rgb) & 0x7f800000u) == 0x7f800000u)) atomic_fetch_add_explicit(&bad, 1u, memory_order_relaxed);
    if (as_type<uint>(c.a) != as_type<uint>(1.0f)) o.write(float4(c.rgb, 1), g);
}
