//! Things in space of compositions: files that are brought in, cameras that are handed on.
use super::*;
use pn_model::edit as ed;
use pn_three::read;
use std::path::PathBuf;

/// A file that becomes a node, and what is in it.
pub(super) struct Model {
    path: PathBuf,
    told: Value,
}
pub(super) fn model(a: &Args) -> Result<Model> {
    let path = abs_path(a.need("path")?);
    ensure!(read::reads(&path), "{} is none of the files of things in space that are read: {}", file_name(&path.to_string_lossy()), read::ENDINGS.join(", "));
    let told = pn_render::three::assets::told(&path).with_context(|| format!("{} cannot be used as a thing in space", file_name(&path.to_string_lossy())))?;
    Ok(Model { path, told })
}
/// The node, joined to what is drawn; a picture of it when there is none.
pub(super) fn import(p: &mut Project, id: Id, group: Id, a: &Args, m: &Model, pos: Option<[f32; 2]>) -> Result<Value> {
    let name = m.path.file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned());
    let k = comp_kinds::kind("3d.model").context("kind")?;
    let mut params = ParamSet::default();
    params.set_text("path", &m.path.to_string_lossy());
    let c = p.comp(id).context("composition")?;
    let graph = |c: &Comp| if group == 0 { Some(c.clone()) } else { c.find(group).and_then(|n| n.inner.as_deref().cloned()) };
    let g = graph(c).with_context(|| format!("there is no group {group}"))?;
    let has = |kind: &str| g.nodes.iter().any(|n| n.kind == kind);
    // a file that brings its camera or its lights shows them where there are none
    let some = |key: &str| m.told[key].as_array().map_or(m.told[key].as_u64().unwrap_or(0) > 0, |v| !v.is_empty());
    if some("cameras") && !has("3d.camera") && !has("3d.model") {
        params.set_json(k.schema, "camera", &json!(true), None)?
    }
    if some("lights") && !has("3d.light") && !has("3d.sky") && !has("3d.model") {
        params.set_json(k.schema, "lights", &json!(true), None)?
    }
    // (with a camera of its own it stands where that looks: as large as it is)
    if params.find("camera").is_some() {
        params.set_json(k.schema, "fit", &json!(0), None)?
    }
    for (x, v) in a.get("values").and_then(Value::as_object).into_iter().flatten() {
        ensure!(k.schema.def(x).is_some(), "{} has no parameter '{x}'. Did you mean {}?", k.en, nearest(x, k.schema.defs.iter().map(|d| d.id)).join(", "));
        value::set(&mut params, k.schema, x, v, None, None)?
    }
    let label = a.str("label").map_or(name, str::to_string);
    let new = |kind: &str, params: ParamSet, label: String, pos| ed::NewNode { kind: kind.into(), group, label, params, pos, ..Default::default() };
    let node = ed::add_comp_node(p, id, &new("3d.model", params, label, pos))?;
    let render = g.nodes.iter().find(|n| n.kind == "3d.render").map(|n| (n.id, n.input(0)));
    let (drawn, had) = match render {
        Some(r) => r,
        None => {
            // over what is shown
            let below = g.node(g.output).filter(|n| n.out() == comp_kinds::PortType::Image).map(|n| n.id);
            let pos = pos.map(|q| [q[0] + 360.0, q[1]]);
            (ed::add_comp_node(p, id, &ed::NewNode { after: below, ..new("3d.render", ParamSet::default(), String::new(), pos) })?, 0)
        }
    };
    let merge = g.nodes.iter().find(|n| n.id == had && n.kind == "3d.merge");
    match (had, merge) {
        (0, _) => ed::connect_comp_nodes(p, id, node, drawn, 0)?,
        (_, Some(x)) => {
            let free = (0..comp_kinds::MAX_PORTS).find(|i| x.input(*i) == 0).with_context(|| format!("{} is full: wire the new node to another Merge 3D", x.title()))?;
            ed::connect_comp_nodes(p, id, node, x.id, free)?
        }
        _ => {
            let x = ed::add_comp_node(p, id, &new("3d.merge", ParamSet::default(), String::new(), None))?;
            ed::connect_comp_nodes(p, id, had, x, 0)?;
            ed::connect_comp_nodes(p, id, node, x, 1)?;
            ed::connect_comp_nodes(p, id, x, drawn, 0)?
        }
    }
    let mut o = json!({"node": format!("comp:{id}/{node}"), "drawn_by": format!("comp:{id}/{drawn}"), "path": m.path});
    for (k, v) in m.told.as_object().into_iter().flatten() {
        o[k] = v.clone()
    }
    Ok(o)
}
/// A camera as a file of other programs: a transform for every frame.
pub(super) fn export(app: &App, a: &Args) -> Result<Out> {
    use read::write::{self, Shot};
    let id = super::comp::comp_id(app, a)?;
    let node = super::comp::need_node(a, "node")?;
    let p = app.project();
    let c = p.comp(id).context("composition")?;
    let n = c.find(node).with_context(|| format!("there is no node {node}"))?;
    ensure!(
        n.out() == comp_kinds::PortType::Scene || n.kind == "3d.render",
        "{} has no camera: node is a camera, a model that brings one, or what draws a scene",
        n.title()
    );
    let path = crate::files::target(a, CAMERA)?;
    let s = app.seq(a)?;
    // the clip that shows it; without one the composition by itself
    let user = p.comp_users(id).into_iter().find(|u| u.0 == s.id).and_then(|u| s.clip(u.1).cloned());
    let clip = match user {
        Some(c) => c,
        None => Arc::new(Clip { kind: ClipKind::Comp, comp: id, dur: Time::SECOND * 5, ..Default::default() }),
    };
    let dur = a.dur("dur", s.rate)?.unwrap_or(clip.dur);
    ensure!(dur.0 > 0 && dur <= Time::SECOND * 3600, "dur: up to an hour");
    let from = a.time("at", app, &s)?.unwrap_or(clip.start);
    let frames = s.rate.to_frame_round(dur).max(1);
    ensure!(frames <= 200_000, "more than 200000 frames");
    let mut shots = vec![];
    for i in 0..frames {
        let t = from + s.rate.from_frame(i);
        let cam = pn_render::three::camera(&p, &s, &clip, id, node, t).with_context(|| format!("{} shows no camera at {}", n.title(), t.clock()))?;
        shots.push(Shot { t: s.rate.from_frame(i).secs(), cam })
    }
    let aspect = s.width as f64 / s.height.max(1) as f64;
    const UNIT: f64 = 100.0;
    let name = n.title().to_string();
    let text = match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "gltf" => write::gltf(&name, &shots, aspect, UNIT)?,
        _ => write::usda(&name, &shots, s.rate.fps(), aspect, UNIT),
    };
    crate::files::put(app, a, &path, text.as_bytes())?;
    let mut o = json!({"path": path, "camera": name, "frames": shots.len(), "unit_px": UNIT, "up": "y"});
    // glTF 2.0 animates places and turns of nodes, not what a camera is (5.12, cameras; 3.11, animation paths)
    let (lo, hi) = shots.iter().fold((f64::MAX, f64::MIN), |(l, h), x| (l.min(x.cam.fov), h.max(x.cam.fov)));
    if o["path"].as_str().is_some_and(|p| p.to_ascii_lowercase().ends_with(".gltf")) && hi - lo > 1e-6 {
        o["warnings"] = json!([format!("glTF has no keys for a lens: the field of view of the first frame ({:.2}°) stands in the file, where it goes from {lo:.2}° to {hi:.2}°; .usda keeps it", shots[0].cam.fov)]);
    }
    Ok(o.into())
}
pub(crate) const CAMERA: &[&str] = &["usda", "gltf"];
