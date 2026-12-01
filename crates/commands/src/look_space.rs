//! Whether LUTs get what they were made for. A LUT is a table of codes: fed with the codes of another space it still makes a picture, a wrong one, and
//! nothing in the picture says so.
use crate::App;
use pn_base::*;
use pn_color::{ColorSpace, find_space, space};
use pn_engine::looks::LutFile;
use pn_model::schemas::{self, tn};
use pn_model::*;
use pn_render::plan::Item;
use pn_render::{Plan, RenderOpts};
use std::collections::HashMap;

/// Space that a LUT expects, as far as anything says so: "rec709" = a finished picture.
pub fn expects(lut: &str) -> Option<&'static str> {
    match lut.strip_prefix("builtin:") {
        Some(b) => pn_color::looks::input(b),
        None => Some(LutFile::read(std::path::Path::new(lut)).input).filter(|i| !i.is_empty()),
    }
}
fn name(lut: &str) -> &str {
    if lut.starts_with("builtin:") { lut } else { file_name(lut) }
}
fn called(s: ColorSpace) -> &'static str {
    pn_color::space_def(s).map_or("another space", |d| d.name)
}
/// A LUT in a place where it gets `gets`: what is wrong with that. `hint`: where it would get what it expects.
fn judge(lut: &str, place: &str, gets: ColorSpace, hint: (&str, &str)) -> Option<String> {
    let e = find_space(expects(lut)?)?;
    let scene = e.space.scene_referred();
    let wrong = if scene { e.space != gets } else { gets.scene_referred() };
    let kind = if scene { e.name.to_string() } else { "a finished picture (Rec.709)".into() };
    wrong.then(|| format!("{} expects {kind}; {place} it gets {}: {}", name(lut), called(gets), if scene { hint.0 } else { hint.1 }))
}
/// What is wrong with the LUTs of a clip, one sentence each.
pub fn of_clip(p: &ProjectRef, seq: &SequenceRef, clip: Id) -> Vec<String> {
    let Some(c) = seq.clip(clip) else { return vec![] };
    let plan = Plan::build(p, seq, c.start, &RenderOpts { only: Some(clip), ..RenderOpts::new(64, 36) });
    let layer = plan.items.iter().rev().find_map(|i| match i {
        Item::Layer(l) if l.clip.id == clip => Some(l),
        _ => None,
    });
    let Some(l) = layer else { return vec![] };
    let (node_space, pl, mut out) = (plan.stages(l).node, &l.pipeline, vec![]);
    const AS_LOOK: &str = "lut(op=look) gives it the finished picture";
    const AS_CAMERA: &str = "lut(op=apply, stage=camera) gives it its own space";
    if !pl.look.is_empty() && pl.look_mix > 0.0 {
        if plan.scene_out() {
            out.push(format!(
                "{}: looks are made for displays, and the output {} holds scene light",
                name(&pl.look),
                called(space(&p.color.output))
            ))
        } else {
            out.extend(judge(&pl.look, "as a look", space("rec709"), (AS_CAMERA, AS_LOOK)))
        }
    }
    if pl.mode == PipelineMode::Lut && !pl.lut.is_empty() && pl.lut_mix > 0.0 {
        out.extend(judge(&pl.lut, "as the camera LUT", node_space, ("lut_input=auto feeds it with its own space", AS_LOOK)))
    }
    // nodes: what a conversion node gives is what the nodes after it work on
    let Some(g) = c.grade.as_deref() else { return out };
    let mut at: HashMap<Id, ColorSpace> = HashMap::from([(0, node_space)]);
    for id in pn_model::edit::topo_order(g).unwrap_or_default() {
        let Some(n) = g.node(id) else { continue };
        let own = n.inputs.first().and_then(|i| at.get(i)).copied().unwrap_or(node_space);
        let gives = match n.kind {
            NodeType::Transform if n.enabled => {
                find_space(n.params.str(schemas::transform_node(), tn::OUT_SPACE)).map_or(node_space, |d| d.space)
            }
            _ => own,
        };
        at.insert(id, gives);
        if n.enabled && !n.lut.is_empty() && n.lut_mix > 0.0 {
            let place = format!("in node:{clip}/{id}");
            out.extend(judge(&n.lut, &place, gives, (AS_CAMERA, AS_LOOK)))
        }
    }
    out
}
/// Says it with the result of the command that is running.
pub fn say(app: &App, seq: Id, clips: &[Id]) {
    let p = app.project();
    let Some(s) = p.seq(seq).cloned() else { return };
    let mut said: Vec<String> = vec![];
    for c in clips {
        for w in of_clip(&p, &s, *c) {
            let w = format!("clip:{c}: {w}");
            if !said.contains(&w) && said.len() < 8 {
                crate::value::warn(w.clone());
                said.push(w)
            }
        }
    }
}
/// Whether a built-in LUT is made for what a clip is: a look for every picture on a display, a film look for camera light, a conversion for its space.
pub fn fits(p: &Project, media: &MediaItem, id: &str) -> bool {
    let (own, out) = (space(media.color_space()), space(&p.color.output));
    match pn_color::looks::input(id) {
        Some("rec709") => !out.scene_referred(),
        Some(_) if id.ends_with("_to_rec709") => pn_color::looks::input(id) == find_space(media.color_space()).map(|d| d.id),
        Some(_) => own.scene_referred(),
        None => false,
    }
}
