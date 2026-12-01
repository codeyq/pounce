//! Waveforms, hatches and dots in one instanced draw call each time a batch is flushed.
use super::wave::{Piece, UNIT};
use pn_base::{Rect, loge};
use pn_gpu::{Blend, Buf, PipelineDesc, Prim, Slice, gpu};
use pn_ui::prelude::Color;
use pn_ui::render::Painter;
use std::sync::OnceLock;

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct Inst {
    rect: [f32; 4],
    clip: [f32; 4],
    c0: [f32; 4],
    c1: [f32; 4],
    p: [f32; 4],
    q: [i32; 4],
}
const WAVE: i32 = 0;
const HATCH: i32 = 1;
const DOTS: i32 = 2;
const CHEVRON: i32 = 3;

const SRC: &str = r#"
#include <metal_stdlib>
using namespace metal;
struct Frame { float2 size; float scale; uint wide; float headroom; float time; float2 pad; };
struct Inst { float4 rect; float4 clip; float4 c0; float4 c1; float4 p; int4 q; };
struct V { float4 pos [[position]]; uint id [[flat]]; };
vertex V tl_vs(uint vid [[vertex_id]], uint iid [[instance_id]], const device Inst* insts [[buffer(0)]], constant Frame& f [[buffer(1)]]) {
    Inst i = insts[iid];
    float2 p = clamp(mix(i.rect.xy, i.rect.zw, float2(vid & 1, vid >> 1)), i.clip.xy, i.clip.zw);
    V o;
    o.pos = float4(p / f.size * float2(2, -2) + float2(-1, 1), 0, 1);
    o.id = iid;
    return o;
}
static float3 decode(float3 c) { float3 a = abs(c); return sign(c) * select(pow((a + 0.055) / 1.055, 2.4), a / 12.92, a <= 0.04045); }
static float3 encode(float3 c) { float3 a = abs(c); return sign(c) * select(1.055 * pow(a, 1.0 / 2.4) - 0.055, a * 12.92, a <= 0.0031308); }
static float3 target_color(float3 c, uint wide) {
    if (wide == 0 || (c.r == c.g && c.g == c.b)) return c;
    const float3x3 m = float3x3(float3(0.8224619687, 0.0331941989, 0.0170826307), float3(0.1775380313, 0.9668058011, 0.0723974407), float3(0.0, 0.0, 0.9105199286));
    return encode(m * decode(c));
}
fragment half4 tl_fs(V v [[stage_in]], const device Inst* insts [[buffer(0)]], constant Frame& f [[buffer(1)]], const device short4* peaks [[buffer(2)]]) {
    Inst i = insts[v.id];
    float2 p = v.pos.xy;
    float4 c = i.c0;
    float cov = 0.0;
    int kind = i.q.x & 255;
    if (kind == 0) {
        float x = floor(p.x - i.rect.x + 0.001);
        float a = i.p.x + x * i.p.y, b = a + i.p.y;
        if (b < a) { float t = a; a = b; b = t; }
        // always the bins the column touches, and the next one, so that neighbouring columns join
        int i0 = clamp(int(floor(a)), i.q.z, i.q.w - 1), i1 = clamp(int(floor(b)), i0, min(i0 + 7, i.q.w - 1));
        float mn = 1e9, mx = -1e9, sq = 0.0;
        for (int k = i0; k <= i1; k++) {
            float4 h = float4(peaks[i.q.y + k]) / UNIT;
            mn = min(mn, h.x); mx = max(mx, h.y); sq += h.z * h.z;
        }
        float g = max(i.p.z + x * i.p.w, 0.0);
        float rms = sqrt(sq / float(i1 - i0 + 1)) * g, amp = max(abs(mn), abs(mx)) * g;
        float h = i.rect.w - i.rect.y, y;
        float peak, body;
        // silence has no line; a sound is never thinner than one
        float least = amp > 0.0003 ? 1.0 : 0.0;
        if (i.q.x & 256) {
            // mirrored around the centre line
            y = (i.rect.y + i.rect.w) * 0.5 - p.y;
            float up = max(mx * g, rms) * h * 0.5, down = min(mn * g, -rms) * h * 0.5;
            peak = saturate(min(up - y, y - down) + 0.5);
            body = saturate(rms * h * 0.5 - abs(y) + 0.5);
            peak = least > 0.0 ? max(peak, saturate(1.0 - abs(y))) : 0.0;
        } else {
            y = i.rect.w - p.y;
            peak = least > 0.0 ? saturate(max(amp * h, 1.0) - y + 0.5) : 0.0;
            body = saturate(rms * h - y + 0.5);
        }
        bool over = amp >= 0.99999;
        float4 pk = over ? i.c1 : float4(i.c0.rgb, i.c0.a * 0.55);
        c = mix(pk, over ? float4(mix(i.c0.rgb, i.c1.rgb, 0.0), i.c0.a) : i.c0, body);
        cov = peak;
    } else if (kind == 1) {
        // 45 degree lines: pitch p.x, width p.y, phase p.z (device pixels)
        float s = (p.x + p.y + i.p.z) * 0.70710678;
        float d = abs(fract(s / i.p.x) - 0.5) * i.p.x;
        cov = saturate(i.p.y * 0.5 - d + 0.5);
    } else if (kind == 2) {
        float2 g = fract((p - float2(i.p.z, i.rect.y)) / i.p.x) * i.p.x - i.p.x * 0.5;
        cov = saturate(i.p.y - length(g) + 0.5);
    } else {
        // chevrons pointing left every p.x pixels
        float u = fract((p.x - i.p.z - abs(p.y - (i.rect.y + i.rect.w) * 0.5)) / i.p.x) * i.p.x;
        cov = saturate(i.p.y * 0.5 - abs(u - i.p.x * 0.5) + 0.5);
    }
    float a = c.a * cov;
    return half4(half3(target_color(c.rgb, f.wide) * a), half(a));
}
"#;

fn source() -> &'static str {
    static S: OnceLock<String> = OnceLock::new();
    S.get_or_init(|| SRC.replace("UNIT", &format!("{UNIT:.1}")))
}
#[derive(Default)]
pub struct Batch {
    insts: Vec<Inst>,
}
fn col(c: Color) -> [f32; 4] {
    c.to_array()
}
fn px(d: &Painter, r: Rect) -> [f32; 4] {
    let s = d.scale;
    [(r.x * s).round(), (r.y * s).round(), (r.r() * s).round(), (r.b() * s).round()]
}
impl Batch {
    fn push(&mut self, d: &Painter, r: [f32; 4], c0: Color, c1: Color, p: [f32; 4], q: [i32; 4]) {
        let clip = px(d, d.clip_rect());
        if r[0] < clip[2] && r[1] < clip[3] && r[2] > clip[0] && r[3] > clip[1] && d.enabled {
            self.insts.push(Inst { rect: r, clip, c0: col(c0), c1: col(c1), p, q });
        }
    }
    /// One piece of a waveform inside `r` (its left edge is the piece's first asked pixel). `gain` at both ends of `r`.
    pub fn wave(&mut self, d: &Painter, r: Rect, k: &Piece, gain: (f32, f32), ink: Color, over: Color, mirrored: bool) {
        let f = px(d, r);
        let n = (f[2] - f[0]).max(1.0);
        let slope = (gain.1 - gain.0) / n;
        let x0 = f[0] + k.px.0 as f32;
        let rect = [x0, f[1], (f[0] + k.px.1 as f32).min(f[2]), f[3]];
        self.push(d, rect, ink, over, [k.bin as f32, k.step as f32, gain.0 + slope * k.px.0 as f32, slope], [WAVE | if mirrored { 256 } else { 0 }, k.base as i32, k.lo, k.hi]);
    }
    /// 45° lines `width` points wide every `pitch` points, attached to the point `x0` of the content.
    pub fn hatch(&mut self, d: &Painter, r: Rect, x0: f32, c: Color, pitch: f32, width: f32) {
        let s = d.scale;
        let period = pitch * s * std::f32::consts::SQRT_2;
        let phase = -(x0 * s).rem_euclid(period) - (r.y * s).rem_euclid(period);
        self.push(d, px(d, r), c, c, [pitch * s, (width * s).max(1.0), phase, 0.0], [HATCH, 0, 0, 0]);
    }
    pub fn dots(&mut self, d: &Painter, r: Rect, x0: f32, c: Color, pitch: f32, radius: f32) {
        let s = d.scale;
        self.push(d, px(d, r), c, c, [pitch * s, radius * s, (x0 * s).round(), 0.0], [DOTS, 0, 0, 0]);
    }
    /// Left-pointing chevrons (reversed stretch).
    pub fn chevrons(&mut self, d: &Painter, r: Rect, x0: f32, c: Color, pitch: f32) {
        let s = d.scale;
        self.push(d, px(d, r), c, c, [pitch * s, 1.0, (x0 * s).round(), 0.0], [CHEVRON, 0, 0, 0]);
    }
    /// Draws what was collected, inside `area`, at this place of the painting order.
    pub fn flush(&mut self, d: &mut Painter, area: Rect, peaks: Option<Buf>) {
        if self.insts.is_empty() {
            return;
        }
        let insts = std::mem::take(&mut self.insts);
        let n = insts.len();
        let buf = gpu().main.buffer_with(&insts);
        self.insts = insts;
        self.insts.clear();
        let peaks = peaks.unwrap_or_else(|| gpu().main.buffer(256));
        d.hook(area, move |h| {
            let pso = gpu()
                .compile("timeline", source())
                .and_then(|lib| gpu().render_pipeline(&lib, &PipelineDesc { vs: "tl_vs", fs: "tl_fs", color: &[h.format], blend: Blend::Premul, constants: &[] }));
            match pso {
                Ok(p) => {
                    h.enc.pipeline(&p);
                    let (i, k) = (Slice::whole(&buf), Slice::whole(&peaks));
                    h.enc.vs_slice(0, &i);
                    h.enc.vs(1, &[h.frame]);
                    h.enc.fs_slice(0, &i);
                    h.enc.fs(1, &[h.frame]);
                    h.enc.fs_slice(2, &k);
                    h.enc.draw(Prim::Strip, 4, n);
                }
                Err(e) => loge!("timeline", "shader: {e:#}"),
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shader_compiles() {
        let lib = gpu().compile("timeline", source()).unwrap();
        gpu().render_pipeline(&lib, &PipelineDesc { vs: "tl_vs", fs: "tl_fs", color: &[pn_gpu::fmt::RGBA8], blend: Blend::Premul, constants: &[] }).unwrap();
    }
}
