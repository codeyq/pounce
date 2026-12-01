//! Colour space transform, LUT, gamut compression.
use super::*;

pub(super) static M: Module = Module::new("fx.color", &[include_str!("../shaders/xform.metal"), include_str!("color.metal")]);

pub(crate) fn transform(c: &mut Ctx, p: &P, t: &Tex, info: &mut RenderInfo) -> Result<Tex> {
    let a = grade::named_space(p.text("in_space"), c.space, &mut info.warnings);
    let b = grade::named_space(p.text("out_space"), c.space, &mut info.warnings);
    match grade::xform(a, b, p.i("tone_map"), p.on("gamut_map"), c.env.plan.rendering()) {
        None => Ok(t.clone()),
        Some(u) => c.pass(&M, "cl_xform").ins(&[t]).params(&[u]).out(t),
    }
}
/// A finished picture (output space) as the light in the space of the effect that the output stage of `l` would show as such.
pub(crate) fn unrendered(c: &mut Ctx, l: &Layer, t: &Tex) -> Result<Tex> {
    let (plan, node) = (c.env.plan, c.space);
    let mut pass = |t: &Tex, u: Option<XformU>| match u {
        None => Ok(t.clone()),
        Some(u) => c.pass(&M, "cl_xform").ins(&[t]).params(&[u]).within().like(t),
    };
    let r = plan.rendering();
    let shows = |p: &DrtParams, mode: f32| XformU {
        from_display: p.to_display.inverse().msl(),
        drt: DrtU::new(p),
        mode: [mode, 0.0, 0.0, 0.0],
        ..grade::xform_to(plan.out, node, r)
    };
    let out = plan.stages(l).out;
    if let Some((p, _)) = plan.inverse(l.src_space).filter(|_| out != OutStage::None) {
        // scene light is below: it is rendered for the display the picture was made for
        let display = p.out;
        let shown = pass(t, Some(XformU { out_tf: display.tf.into(), ..shows(&p, 1.0) }))?;
        return pass(&shown, grade::xform(display, node, 0, false, r));
    }
    if plan.rendered(l.src_space) && plan.drt != Drt::None && out != OutStage::None {
        return pass(t, Some(shows(&plan.rendering_of(l, node.gamut), 2.0)));
    }
    // the reverse of `Plan::converted`
    let d = plan.converted(l.src_space, node.gamut);
    if !is_hdr(plan.out) || d.light == uniforms::light::CODED {
        return pass(t, grade::xform(plan.out, node, 0, false, r));
    }
    let k = 1.0 / plan.white_gain(l.src_space);
    let m = plan.out.gamut.to(node.gamut).mul(&Mat3::diag(k, k, k)).msl();
    let hlg = (d.light == uniforms::light::HLG) as u8 as f32;
    pass(t, Some(XformU { m, drt: d, mode: [3.0, 0.0, hlg, 0.0], ..grade::xform_to(plan.out, node, r) }))
}
pub(crate) fn lut(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let path = p.text("path");
    if path.is_empty() {
        return Ok(t.clone());
    }
    let l = luts::LutStore::global().texture(path)?;
    c.pass(&M, "cl_lut").modes(&[p.i("interpolation")]).ins(&[t, &l]).out(t)
}
pub(crate) fn gamut_compress(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (th, li) = (p.v("threshold"), p.v("limit"));
    c.pass(&M, "cl_gamut").ins(&[t]).u(&[[th[0], th[1], th[2], 0.0], [li[0], li[1], li[2], p.f("power")]]).like(t)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose::Picture;

    /// What lies below a clip, as light for its effects, is shown by its output stage as it was: for every kind of clip and output.
    #[test]
    fn the_picture_below_survives_the_way_through_a_layer() {
        let (w, h) = (16u32, 4u32);
        let q = &gpu().main;
        let mut p = Project::default();
        let video =
            VideoStream { width: w, height: h, coded_w: w, coded_h: h, rate: FrameRate::new(24, 1), frames: 240, ..Default::default() };
        let m = p.add_media(MediaItem {
            info: MediaInfo { video: vec![video], duration: Time::SECOND * 10, ..Default::default() },
            ..Default::default()
        });
        let outs = [("rec709", 100.0), ("display-p3", 100.0), ("pq", 1000.0), ("hlg", 1000.0), ("hlg", 600.0), ("acescg", 100.0)];
        for (out, peak) in outs {
            for src in ["rec709", "srgb", "slog3-sgamut3cine", "nlog", "hlg", "pq"] {
                for (graded, paper) in [(false, 203.0), (true, 203.0), (false, 100.0)] {
                    let mut p = p.clone();
                    (p.color.output, p.color.peak_nits, p.color.paper_white) = (out.into(), peak, paper);
                    p.media_mut(m).unwrap().info.color_space = src.into();
                    let mut c = Clip { id: 900, media: m, dur: Time::SECOND * 5, ..Default::default() };
                    if graded {
                        c.grade =
                            Some(Arc::new(Grade { output: 5, nodes: vec![Node { id: 5, ..Default::default() }], ..Default::default() }))
                    }
                    let track = Track { id: 901, clips: vec![Arc::new(c)], ..Default::default() };
                    let s =
                        Sequence { width: w, height: h, rate: FrameRate::new(24, 1), video: vec![Arc::new(track)], ..Default::default() };
                    let s = p.add_sequence(s);
                    let p = Arc::new(p);
                    let plan = Plan::build(&p, p.seq(s).unwrap(), Time::ZERO, &RenderOpts { exact: true, ..RenderOpts::new(w, h) });
                    let Item::Layer(l) = &plan.items[0] else { panic!() };
                    let st = plan.stages(l);
                    if st.out == OutStage::None {
                        continue;
                    }
                    // greys and soft colours below what either side clips
                    let top = match out {
                        "acescg" => 1.2,
                        "pq" => 0.56,
                        "hlg" => 0.7,
                        _ => 0.9,
                    };
                    let px: Vec<half::f16> = (0..w * h)
                        .flat_map(|i| {
                            let v = 0.05 + (top - 0.05) * (i % w) as f32 / (w - 1) as f32;
                            let tint = if i / w == 1 { [1.0, 0.9, 0.82] } else { [1.0; 3] };
                            [v * tint[0], v * tint[1], v * tint[2], 1.0].map(half::f16::from_f32)
                        })
                        .collect();
                    let below = q.texture_from(w, h, fmt::RGBA16F, bytemuck::cast_slice(&px));
                    let mut cmd = q.cmd("unrendered");
                    let frames = |_: &Need| None;
                    let env = Env { plan: &plan, frames: &frames, q, below: None };
                    let mut info = RenderInfo::default();
                    let light = unrendered(&mut Ctx::new(&mut cmd, &env, Time::ZERO, st.node), l, &below).unwrap();
                    let r = Renderer::global();
                    let pic = r.show(&mut cmd, &env, Layer::unshown(&plan, l), Picture { tex: light, shown: false }, &mut info).unwrap();
                    cmd.commit().wait().unwrap();
                    let got = read_image(q, &pic.tex, out).unwrap().px;
                    for (i, (a, b)) in got.iter().zip(px.chunks(4)).enumerate() {
                        for k in 0..3 {
                            let (a, b) = (a[k], b[k].to_f32());
                            // the inverse of the rendering is exact for neutrals
                            let tol = if i as u32 / w == 1 { 0.07 } else { 0.008 } * f32::max(top, 1.0);
                            assert!(
                                (a - b).abs() < tol,
                                "{src} in {out} ({peak} nit, white {paper}, graded {graded}) pixel {i} channel {k}: {a} want {b}"
                            );
                        }
                    }
                }
            }
        }
    }
}
