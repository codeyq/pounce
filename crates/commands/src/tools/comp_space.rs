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
pub(crate) const SCENE: &[&str] = &["usda"];
/// px of a unit of the files that are written: a metre of a scene of 1080 lines is a tenth of its height, as cameras are written too.
const UNIT: f64 = 100.0;

/// Sets of variants of the file of a model: what they may be and what is chosen; with set and choice, that one is chosen (one step; with set alone: the
/// file's own).
pub(super) fn variants(app: &App, a: &Args) -> Result<Out> {
    use read::usd::Choice;
    let id = super::comp::comp_id(app, a)?;
    let node = super::comp::need_node(a, "node")?;
    let p = app.project();
    let n = p.comp(id).context("composition")?.find(node).with_context(|| format!("there is no node {node}"))?.clone();
    ensure!(n.kind == "3d.model", "{} is no model of a file: variants are of nodes of kind 3d.model (comp op=import_3d)", n.title());
    let path = PathBuf::from(n.params.text("path"));
    let now = n.params.text("variants").to_string();
    let list = |chosen: &str| -> Result<Value> {
        let l = pn_render::three::assets::load_chosen(&path, chosen).with_context(|| format!("{} cannot be read", file_name(&path.to_string_lossy())))?;
        Ok(pn_render::three::assets::variants(&l.asset))
    };
    let addr = format!("comp:{id}/{node}");
    let Some(set) = a.str("set") else {
        let v = list(&now)?;
        let mut o = json!({"node": addr, "path": path, "variants": v, "chosen": now});
        if o["variants"].as_array().is_some_and(Vec::is_empty) {
            o["note"] = json!(if path.extension().is_some_and(|e| e.to_string_lossy().to_ascii_lowercase().starts_with("usd")) { "this file has no variants" } else { "variants are of USD files" })
        }
        return Ok(o.into());
    };
    let choice = a.str("choice").unwrap_or("").trim().to_string();
    let had = list(&now)?;
    let sets: Vec<&Value> = had.as_array().into_iter().flatten().filter(|v| v["set"] == set && a.str("prim").is_none_or(|p| v["prim"] == p)).collect();
    let all = || had.as_array().into_iter().flatten().map(|v| format!("{}{{{}}}", v["prim"].as_str().unwrap_or(""), v["set"].as_str().unwrap_or(""))).collect::<Vec<_>>();
    let it = match sets.as_slice() {
        [] => bail!("{} has no set of variants '{set}'{}: {}", file_name(&path.to_string_lossy()), a.str("prim").map_or(String::new(), |p| format!(" of {p}")), if all().is_empty() { "it has none".into() } else { all().join(", ") }),
        [one] => *one,
        more => bail!("'{set}' is a set of {} prims: give prim ({})", more.len(), more.iter().filter_map(|v| v["prim"].as_str()).collect::<Vec<_>>().join(", ")),
    };
    let prim = it["prim"].as_str().unwrap_or("").to_string();
    let choices: Vec<&str> = it["choices"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    ensure!(choice.is_empty() || choices.contains(&choice.as_str()), "'{set}' of {prim} has no variant '{choice}': {}", choices.join(", "));
    let mut pick = Choice::list(&now).unwrap_or_default();
    pick.retain(|c| !(c.set == set && (c.prim == prim || c.prim.is_empty())));
    if !choice.is_empty() {
        pick.push(Choice { prim: prim.clone(), set: set.to_string(), choice: choice.clone() })
    }
    let text = Choice::text(&pick);
    let label = if choice.is_empty() { format!("Variant of the file: {set}") } else { format!("Variant: {set} {choice}") };
    let ((), info) = app.mutate(a, &label, |p| {
        ed::mutate_comp(p, id, |_, c| {
            let x = c.find_mut(node).context("there is no such node")?;
            let s = x.schema().context("schema")?;
            x.params.set_json(s, "variants", &json!(text), None)
        })
    })?;
    Ok(with(info, json!({"node": addr, "variants": list(&text)?, "chosen": text})).into())
}

/// A scene as a USD file (text): what a node of things or what draws them holds, frame by frame, with meshes, materials, lights and the camera.
pub(super) fn export_scene(app: &App, a: &Args) -> Result<Out> {
    use pn_three::read::{Asset, Body, Corner, Geometry, How, Lamp, LampKind, Lens, Part, Reach, Step, Track, Y_UP, write};
    use pn_three::M34;
    let id = super::comp::comp_id(app, a)?;
    let node = super::comp::need_node(a, "node")?;
    let p = app.project();
    let c = p.comp(id).context("composition")?;
    let n = c.find(node).with_context(|| format!("there is no node {node}"))?;
    ensure!(n.out() == comp_kinds::PortType::Scene || n.kind == "3d.render", "{} has no scene: node is a thing, what joins things, or what draws a scene", n.title());
    let path = crate::files::target(a, SCENE)?;
    let s = app.seq(a)?;
    let user = p.comp_users(id).into_iter().find(|u| u.0 == s.id).and_then(|u| s.clip(u.1).cloned());
    let clip = match user {
        Some(c) => c,
        None => Arc::new(Clip { kind: ClipKind::Comp, comp: id, dur: Time::SECOND * 5, ..Default::default() }),
    };
    let dur = a.dur("dur", s.rate)?.unwrap_or(clip.dur);
    ensure!(dur.0 > 0 && dur <= Time::SECOND * 3600, "dur: up to an hour");
    let from = a.time("at", app, &s)?.unwrap_or(clip.start);
    let frames = s.rate.to_frame_round(dur).max(1);
    ensure!(frames <= 20_000, "more than 20000 frames");
    let mut seen = vec![];
    for i in 0..frames {
        let t = from + s.rate.from_frame(i);
        seen.push(pn_render::three::scene(&p, &s, &clip, id, node, t).with_context(|| format!("{} shows no scene at {}", n.title(), t.clock()))?);
    }
    let rate = s.rate.fps();
    let times: Vec<f64> = (0..frames).map(|i| i as f64 / rate).collect();
    // space of compositions (px, y down, z away) in that of the file (units of UNIT px, y up): C·m·C⁻¹, places C·p
    let c_of = Y_UP.mul(&M34::scaled([1.0 / UNIT; 3]));
    let back = M34::scaled([UNIT; 3]).mul(&Y_UP);
    let conj = |m: &M34| c_of.mul(m).mul(&back);
    let steps = |ms: Vec<M34>| -> Vec<Step> {
        if ms.windows(2).all(|w| w[0] == w[1]) || ms.len() < 2 {
            return vec![Step::Matrix(ms.first().copied().unwrap_or(M34::ID))];
        }
        let values = ms.iter().flat_map(|m| (0..4).flat_map(move |j| [m.0[0][j], m.0[1][j], m.0[2][j], if j == 3 { 1.0 } else { 0.0 }])).collect();
        Track::new(times.clone(), values, 16, How::Linear).map_or(vec![Step::Matrix(ms[0])], |t| vec![Step::Matrices(t)])
    };
    let first = &seen[0];
    let mut notes: Vec<String> = seen.iter().flat_map(|x| x.notes.clone()).collect();
    let mut asset = Asset { turn: Y_UP, metres: 0.01, length: times.last().copied().unwrap_or(0.0), surfaces: first.surfaces.clone(), ..Default::default() };
    if seen.iter().any(|x| x.surfaces != first.surfaces) {
        notes.push("materials are written as they are at the first frame".into())
    }
    if asset.surfaces.is_empty() {
        asset.surfaces.push(Default::default())
    }
    // things, by who they are from moment to moment
    let mut keys: Vec<(u32, usize)> = vec![];
    for x in &seen {
        let mut k: Vec<(u32, usize)> = vec![];
        for t in &x.things {
            let n = k.iter().filter(|q| q.0 == t.object).count();
            k.push((t.object, n));
            if !keys.contains(&(t.object, n)) {
                keys.push((t.object, n))
            }
        }
    }
    let mut triangles = 0;
    for key in keys.iter().take(4096) {
        let at: Vec<Option<&pn_render::three::SeenThing>> = seen.iter().map(|x| x.things.iter().filter(|t| t.object == key.0).nth(key.1)).collect();
        let Some(t0) = at.iter().flatten().next().copied() else { continue };
        let mesh = &t0.mesh;
        let mut g = Geometry { crease: 45.0, ..Default::default() };
        if mesh.balls {
            g.dots = true;
            for (x, a) in mesh.tris.iter().zip(&mesh.attrs) {
                g.places.push(c_of.point(x.p0.map(f64::from)).map(|v| v as f32));
                g.widths.push((x.p1[0] as f64 * 2.0 / UNIT) as f32);
                g.colors.push(a.color[0])
            }
        } else {
            for (x, a) in mesh.tris.iter().zip(&mesh.attrs) {
                let n = [a.n0, a.n1, a.n2];
                let uv = a.uv();
                for (k, q) in [x.p0, x.p1, x.p2].iter().enumerate() {
                    g.places.push(c_of.point(q.map(f64::from)).map(|v| v as f32));
                    let nn = Y_UP.dir(n[k].map(f64::from)).map(|v| v as f32);
                    g.corners.push(Corner { uv2: a.uv2[k], ..Corner::new(g.places.len() as u32 - 1, Some(nn), uv[k], a.color[k]) })
                }
                g.mats.push(x.mat)
            }
            triangles += mesh.tris.len();
            // a mesh that is another at another moment (bones, shapes): its places, frame by frame
            if at.iter().flatten().any(|t| t.mesh.key != mesh.key) {
                if at.iter().flatten().all(|t| t.mesh.tris.len() == mesh.tris.len()) && at.iter().all(Option::is_some) {
                    g.moved = at.iter().flatten().zip(&times).map(|(t, s)| (*s, t.mesh.tris.iter().flat_map(|x| [x.p0, x.p1, x.p2]).map(|q| c_of.point(q.map(f64::from)).map(|v| v as f32)).collect())).collect()
                } else {
                    notes.push(format!("{}: its triangles change in number, it is written as it is at its first frame", t0.name))
                }
            }
        }
        let places: Vec<M34> = at.iter().map(|t| conj(&t.map_or(t0.place, |t| t.place))).collect();
        asset.meshes.push(g);
        let mats = (0..mesh.mats.max(1) as usize).map(|j| t0.surfaces.get(j).or(t0.surfaces.last()).copied().filter(|s| *s < asset.surfaces.len())).collect();
        let hidden = !t0.seen;
        let name = t0.name.rsplit('/').next().unwrap_or(&t0.name).to_string();
        asset.parts.push(Part { name, steps: steps(places), hidden, bodies: vec![Body { mesh: asset.meshes.len() - 1, mats, ..Default::default() }], ..Default::default() });
        if at.iter().any(Option::is_none) {
            notes.push(format!("{}: it is not there at every frame, and is written where it is at its first", t0.name))
        }
    }
    // lights, one after the other
    let most = seen.iter().map(|x| x.lights.len()).max().unwrap_or(0);
    if seen.iter().any(|x| x.lights.len() != most) {
        notes.push("lights that come and go are written as they are where they are there".into())
    }
    for k in 0..most {
        let at: Vec<&pn_render::three::SeenLight> = seen.iter().filter_map(|x| x.lights.get(k)).collect();
        let l = at[0];
        // shines along -z of its part
        let place = |l: &pn_render::three::SeenLight| {
            let z = pn_three::math::unit(Y_UP.dir(l.dir)).map(|v| -v);
            let up = if z[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
            let x = pn_three::math::unit(pn_three::math::cross(up, z));
            let y = pn_three::math::cross(z, x);
            let p = c_of.point(l.at);
            M34([[x[0], y[0], z[0], p[0]], [x[1], y[1], z[1], p[1]], [x[2], y[2], z[2], p[2]]])
        };
        let (kind, unit, size) = match l.kind {
            0 => (LampKind::Sun, 0.0, (l.radius.atan() * 2.0).to_degrees()),
            1 => (LampKind::Point, l.reach / UNIT, l.radius * 2.0 / UNIT),
            2 => (LampKind::Spot, l.reach / UNIT, l.radius * 2.0 / UNIT),
            _ => (LampKind::Around, 0.0, 0.0),
        };
        if matches!(l.kind, 1 | 2) && l.falloff != 2 {
            notes.push("lights that do not fall off with the square of the distance do so in USD, from where they are full".into())
        }
        if l.shadows > 0.0 && l.shadows < 1.0 {
            notes.push("shadows that are not dense are written whole".into())
        }
        let reach = Reach { unit, shadows: l.shadows > 0.0, ..Default::default() };
        let lamp = Lamp { kind, color: l.color, cone: if l.kind == 2 { l.cone } else { 180.0 }, soft: l.soft, size };
        let name = ["Sun", "Point", "Spot", "Light"][l.kind.min(3) as usize];
        asset.parts.push(Part { name: name.into(), steps: steps(at.iter().map(|l| place(l)).collect()), light: Some(lamp), reach: Some(Box::new(reach)), ..Default::default() });
    }
    if let Some(c) = first.sky {
        asset.parts.push(Part { name: "Around".into(), light: Some(Lamp { kind: LampKind::Around, color: c, cone: 180.0, soft: 0.0, size: 0.0 }), reach: Some(Box::new(Reach::default())), ..Default::default() })
    }
    // the camera, frame by frame
    if let Some(cam) = first.camera {
        let fovs: Vec<f64> = seen.iter().map(|x| x.camera.map_or(cam.fov, |c| c.fov)).collect();
        let lens = Lens {
            fov: cam.fov,
            fovs: if fovs.windows(2).any(|w| w[0] != w[1]) { Track::new(times.clone(), fovs, 1, How::Linear) } else { None },
            flat: cam.flat.map(|h| h / UNIT),
            shift: cam.shift,
            focus: cam.focus / UNIT,
            lens: cam.lens / UNIT,
        };
        let places = seen.iter().map(|x| conj(&x.camera.unwrap_or(cam).place)).collect();
        asset.parts.push(Part { name: "Camera".into(), steps: steps(places), camera: Some(lens), ..Default::default() });
    }
    ensure!(!asset.parts.is_empty(), "{} holds nothing that can be written", n.title());
    // pictures on surfaces, in a folder beside it: each called by what it shows, so that none is ever written over another one
    let mut beside: Vec<(PathBuf, Vec<u8>)> = vec![];
    let folder = path.with_file_name(format!("{}_pictures", path.file_stem().map_or("scene".into(), |x| x.to_string_lossy().into_owned())));
    for (i, x) in first.pictures.iter().enumerate() {
        let of = asset.surfaces.iter().find_map(|s| s.pictures.iter().position(|t| t.as_ref().is_some_and(|t| t.picture == i)).map(|k| (s.name.clone(), k)));
        let (surface, slot) = of.unwrap_or_default();
        let img = x.image();
        let bytes = pn_media::encode_image(&img, pn_media::ImageFormat::Png16, 1.0)?;
        let word: String = surface.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).take(40).collect();
        let what = ["colour", "roughness", "metal", "height", "normals", "glow", "coverage"][slot.min(6)];
        let file = folder.join(format!("{word}_{what}_{}.png", &pn_engine::hash::sha256(&bytes)[..8]));
        asset.pictures.push(read::Source::File(file.clone()));
        beside.push((file, bytes))
    }
    if seen.iter().any(|x| x.pictures.iter().map(|p| p.key).ne(first.pictures.iter().map(|p| p.key))) {
        notes.push("pictures on surfaces are written as they are at the first frame".into())
    }
    let aspect = s.width as f64 / s.height.max(1) as f64;
    let name = n.title().to_string();
    let (text, said) = write::scene(&asset, &name, rate, aspect, path.parent());
    crate::files::may_put(app, a, &path)?;
    if !beside.is_empty() {
        pn_base::ground::folder(&folder)?
    }
    for (f, b) in beside.iter().filter(|x| !x.0.exists()) {
        crate::files::put(app, a, f, b)?
    }
    crate::files::put(app, a, &path, text.as_bytes())?;
    notes.extend(said);
    notes.sort();
    notes.dedup();
    let things = asset.parts.iter().filter(|p| !p.bodies.is_empty()).count();
    let lights = asset.parts.iter().filter(|p| p.light.is_some()).count();
    let mut o = json!({"path": path, "things": things, "triangles": triangles, "materials": asset.surfaces.len(), "lights": lights, "camera": first.camera.is_some(), "frames": frames, "unit_px": UNIT, "up": "y"});
    if !beside.is_empty() {
        o["pictures"] = json!(beside.iter().map(|x| &x.0).collect::<Vec<_>>())
    }
    if !notes.is_empty() {
        o["warnings"] = json!(notes)
    }
    Ok(o.into())
}
