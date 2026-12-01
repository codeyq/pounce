//! Images and custom shaders.
use super::*;

impl Painter {
    /// Draw a texture. Up to 8 different textures share one draw call.
    pub fn image(&mut self, r: Rect, t: &Tex, o: &ImageOpts) {
        let p = self.px(r);
        let top = self.stack.last().unwrap();
        if !self.enabled || p[2] <= p[0] || p[3] <= p[1] || p[0] >= top.px[2] || p[1] >= top.px[3] || p[2] <= top.px[0] || p[3] <= top.px[1]
        {
            return;
        }
        let l = &mut self.layers[self.cur];
        l.mode(Mode::Any);
        let slot = match l.tex.iter().position(|x| x.ptr_eq(t)) {
            Some(i) => i,
            None => {
                if l.tex.len() >= 8 {
                    l.flush();
                }
                l.tex.push(t.clone());
                l.tex.len() - 1
            }
        };
        let s = self.scale;
        let flags = (o.opaque as u32) << 8
            | (o.straight as u32) << 9
            | (o.srgb as u32) << 10
            | ((o.sampling == Sampling::Nearest) as u32) << 11
            | (o.grey as u32) << 12;
        let mut i = Inst {
            rect: p,
            a: o.uv,
            b: p,
            aux: [slot as f32, o.radius * s, o.border.map_or(0.0, |b| (b.0 * s).round().max(1.0)), 0.0],
            c0: self.col(o.tint),
            kind: k::IMAGE | flags,
            ..Z
        };
        if let Some((_, c)) = o.border {
            i.c2 = self.col(c);
        }
        self.push(i);
    }
    /// Draw a rect with a page-provided fragment function (see `Shader`).
    pub fn shader<U: bytemuck::Pod>(&mut self, r: Rect, radius: f32, shader: &Arc<Shader>, uniforms: &U, tex: &[Tex]) {
        self.shader_ex(r, radius, shader, bytemuck::bytes_of(uniforms), tex, &[])
    }
    /// Like `shader` with raw uniform bytes (buffer 0) and extra data buffers (buffer 2..).
    pub fn shader_ex(&mut self, r: Rect, radius: f32, shader: &Arc<Shader>, uniforms: &[u8], tex: &[Tex], bufs: &[Buf]) {
        let p = self.px(r);
        let top = self.stack.last().unwrap();
        if !self.enabled || p[2] <= p[0] || p[3] <= p[1] || p[0] >= top.px[2] || p[1] >= top.px[3] || p[2] <= top.px[0] || p[3] <= top.px[1]
        {
            return;
        }
        let clip = top.id;
        let radii = [radius * self.scale; 4];
        let l = &mut self.layers[self.cur];
        l.flush();
        l.ops.push(Op::Shader {
            rect: p,
            radii,
            clip,
            shader: shader.clone(),
            uniforms: uniforms.to_vec(),
            tex: tex.to_vec(),
            bufs: bufs.to_vec(),
        });
    }
    /// Record work into the frame's command buffer ahead of the UI pass (compute, resampling), in the order of the calls.
    pub fn prepass(&mut self, f: impl FnMut(&mut Prep) + 'static) {
        if self.enabled {
            self.pre.push(Box::new(f));
        }
    }
    /// Run arbitrary encoder code inside the UI pass, scissored to `r` ∩ clip.
    pub fn hook(&mut self, r: Rect, f: impl Fn(&mut crate::render::HookPass) + 'static) {
        let p = self.px(r);
        let top = self.stack.last().unwrap();
        if !self.enabled || p[2] <= p[0] || p[3] <= p[1] || p[0] >= top.px[2] || p[1] >= top.px[3] || p[2] <= top.px[0] || p[3] <= top.px[1]
        {
            return;
        }
        let clip = top.id;
        let l = &mut self.layers[self.cur];
        l.flush();
        l.ops.push(Op::Hook { rect: p, clip, f: Box::new(f) });
    }
}
