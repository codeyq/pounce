//! fx-surface-track: a graphic (the composition of the effect) on a surface that bends, followed as a mesh (`pn_vision::surface`), hidden by what covers it.
use super::*;
use pn_vision::surface::{CELLS, Mesh};

pub(super) static M: Module = Module::new("fx.surface", &[include_str!("surface.metal")]);

/// The surface that an effect follows. None: none yet.
pub(crate) fn followed(p: &P) -> Option<Outline> {
    serde_json::from_str::<Outline>(p.text("track")).ok().filter(|o| o.of == OutlineOf::Surface && o.quad.is_some() && o.first <= o.last)
}
pub(crate) fn run(r: &Renderer, cmd: &mut Cmd, env: &Env, l: &Layer, f: &Effect, p: &P, input: &Tex, space: ColorSpace, info: &mut RenderInfo) -> Result<Tex> {
    let Some(o) = followed(p) else {
        info.warn("fx", "surface: it follows nothing yet (motion_track op=surface)".into());
        return Ok(input.clone());
    };
    let Some(found) = r.numbers(env, l, &o, "surface", info) else { return Ok(input.clone()) };
    let meshes: Vec<(f32, Mesh)> = found.iter().filter_map(|(k, m)| Some((*k, m.as_ref().and_then(|m| Mesh::of(m))?))).collect();
    let sum: f32 = meshes.iter().map(|m| m.0).sum();
    if sum <= 0.0 {
        return Ok(input.clone());
    }
    let to = onto_frame(env, l);
    let n = CELLS + 1;
    let at: Vec<[f32; 2]> = (0..n * n)
        .map(|i| to([0, 1].map(|k| meshes.iter().map(|(w, m)| m.p[i][k] * w).sum::<f32>() / sum)))
        .collect();
    let Some((_, most)) = meshes.iter().max_by(|a, b| a.0.total_cmp(&b.0)) else { return Ok(input.clone()) };
    let map = &most.hidden;
    let pic = match f.comp {
        0 => {
            if !p.on("show_mesh") {
                info.warn("fx", "surface: it has no graphic yet (fx op=graphic)".into());
            }
            None
        }
        _ => Some(comp::apply(r, cmd, env, l, f, input, info)?),
    };
    if pic.is_none() && !p.on("show_mesh") {
        return Ok(input.clone());
    }
    let pic = pic.unwrap_or_else(|| plain([0.0; 4]));
    let mut ctx = Ctx::new(cmd, env, l.local_t, space);
    let c = &mut ctx;
    let (w, h) = (input.width(), input.height());
    let uv = c.tex(w, h, Fmt::RG32Float);
    c.pass(&M, "sf_clear").into(&[&uv])?;
    for y in 0..CELLS {
        for x in 0..CELLS {
            let v = |i: usize, j: usize| at[(y + j) * n + x + i];
            let (a, b, d, e) = (v(0, 0), v(1, 0), v(1, 1), v(0, 1));
            let ends = (x == 0) as u32 | ((y == 0) as u32) << 1 | ((x + 1 == CELLS) as u32) << 2 | ((y + 1 == CELLS) as u32) << 3;
            // (beyond the edge of the graphic a little, where it is softened)
            let lo = [0, 1].map(|k| a[k].min(b[k]).min(d[k]).min(e[k]));
            let hi = [0, 1].map(|k| a[k].max(b[k]).max(d[k]).max(e[k]));
            let more = if ends != 0 { 0.4 * (hi[0] - lo[0]).max(hi[1] - lo[1]) + 1.0 } else { 1.0 };
            let x0 = (lo[0] - more).floor().clamp(0.0, w as f32);
            let y0 = (lo[1] - more).floor().clamp(0.0, h as f32);
            let (dw, dh) = ((hi[0] + more).ceil().clamp(0.0, w as f32) - x0, (hi[1] + more).ceil().clamp(0.0, h as f32) - y0);
            if dw < 1.0 || dh < 1.0 || !dw.is_finite() || !dh.is_finite() {
                continue;
            }
            let s = 1.0 / CELLS as f32;
            let u = [[a[0], a[1], b[0], b[1]], [d[0], d[1], e[0], e[1]], [x as f32 * s, y as f32 * s, s, s], [x0, y0, ends as f32, 0.0]];
            c.pass(&M, "sf_cell").u(&u).dispatch(&[&uv], dw as usize, dh as usize)?
        }
    }
    let map = c.env.q.texture_from(map.w, map.h, fmt::R8, &map.v);
    let mut hidden = c.pass(&M, "sf_hidden").ins(&[&uv, &map]).at(w, h, fmt::R16F)?;
    if p.pct("occlude") > 0.0 {
        hidden = depth::along_edges(c, input, &hidden, p.pct("edges"))?;
        let s = p.f("feather") * c.px * 0.5;
        if s > 0.3 {
            hidden = blur::gaussian(c, &hidden, s, s)?
        }
    }
    let soft = if p.pct("shade") > 0.0 { blur::gaussian(c, input, 40.0 * c.px, 40.0 * c.px)? } else { input.clone() };
    let white = if pn_color::is_hdr(c.space) { c.space.tf.encode(1.0) as f32 } else { 1.0 };
    let u = [[p.pct("opacity"), p.pct("shade"), p.pct("occlude"), p.on("show_mesh") as u8 as f32], [CELLS as f32, white, 0.9 * c.px, 0.0]];
    c.pass(&M, "sf_lay").modes(&[p.i("blend")]).ins(&[input, &uv, &pic, &hidden, &soft]).u(&u).like(input)
}
