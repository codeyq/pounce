//! More of compositions: notes, instances, versions, what is kept, custom nodes and their library, layers of a file, mattes by name, lenses.
use super::comp::{need_node, node_id, nodes, number};
use super::*;
use pn_model::comp::{GraphNote, GraphNoteKind};
use pn_model::edit as ed;
use pn_model::pixel_code as code;
use pn_model::vector::{VPoint, VShape};
use std::sync::Arc;

/// Arguments of these operations.
pub(super) fn schema() -> Value {
    json!({"dur": dur_s("template_save: its length (a transition: 1 s, a picture: 5 s; an effect has that of its clip)."), "intro": dur_s("template_save: this much at the beginning is not stretched."), "outro": dur_s("template_save: this much at the end is not stretched."), 
        "pressure": nums("shape_add: how hard the points of a stroke of a paint node were pressed, 0..1."), "page": st("publish_set: where it stands in the settings."), "range": nums("publish_set: the slider, [from, to]; [0, 0] as the parameter."), "place": int("publish_set: place in the list, from 0."), "note": en(&["note", "underlay", "bookmark"], "annotate: what it is."), "mark": st("annotate: id of a note."), "text": st("annotate: what it says."), "rect": nums("annotate: x, y, width, height in the graph."), "color": st("annotate: a label colour."), "remove": boolean("annotate: takes it away."), "number": int("Version, from 1."), "on": boolean("cache: keep or not."), "code": st("check: a program of a custom node."), "script": st("add: a custom node of the library."), "at_xy": nums("pick: a place, 0..1 of the frame."), "names": strs("pick: names or ids."), "add": boolean("pick: in (default) or out."), "lines": json!({"type": "array", "items": {"type": "array"}, "description": "calibrate: lines of points."}),
        "set": st("variants: a set of variants of the file, as op=variants lists them."), "choice": st("variants: the variant of the set that is drawn; left out: the file's own."), "prim": st("variants: the prim whose set it is (a path, /Chair), where several have one of that name.")
    })
}
// ------------------------------------------------------------------ the library of custom nodes
fn scripts() -> std::path::PathBuf {
    support_dir().join("Nodes")
}
/// The program of a custom node of the library.
pub(super) fn script(name: &str) -> Result<String> {
    ensure!(!name.contains(['/', ':']) && !name.starts_with('.'), "script is the name of a node of the library: comp op=script_list");
    let path = scripts().join(format!("{name}.pouncenode"));
    let text = std::fs::read_to_string(&path).with_context(|| format!("the library has no node '{name}': comp op=script_list"))?;
    ensure!(text.len() <= code::MAX_TEXT, "{} is too long for a custom node: {} characters at most", path.display(), code::MAX_TEXT);
    if let Err(e) = code::parse(&text) {
        bail!("{}: {e}", path.display())
    }
    // (what is made of a node of the library is also of the agents who made it)
    crate::makers::library_used("Nodes", text.as_bytes());
    Ok(text)
}
fn words() -> Value {
    let (vars, each, whole) = code::words();
    json!({
        "program": "one expression (a * 2), or statements: let v = ...; v += ...; for i in -4..4 { ... } if c { ... } else { ... } out = ...; with node \"Name\"; param gain = 1 in 0..4 \"Gain\"; (also #rrggbb, (x, y), true) and fn f(v) = ...; before them. // begins a comment.",
        "pictures": "a, b, c: the pixel of an input, red green blue alpha of linear light, premultiplied; at(a, x, y) elsewhere, 0..1 of the frame; near(a, dx, dy) px of a 1080-line frame away",
        "values": vars, "functions_of_each_number": each, "functions_of_the_whole": whole,
        "parts": ".r .g .b .a or .x .y .z .w, several together: a.rgb", "operators": "+ - * / % ^  < <= > >= == !=  && || !  ?:",
        "result": "4 numbers: a pixel; 3 or 1: its colour, as opaque as a", "limits": json!({"characters": code::MAX_TEXT, "steps_of_a_loop": code::MAX_STEPS, "operations_of_a_pixel": code::MAX_WORK, "readings_of_a_pixel": code::MAX_READS, "values": code::MAX_PARAMS}),
        "safe": "a program is parsed and typed here; the kernel is written anew from what was understood, nothing of its text is handed to the compiler. It ends, and reads nothing but its pictures, its values, the place and the time."
    })
}
/// What is only looked at.
pub(super) fn read(app: &App, a: &Args) -> Result<Out> {
    match a.op() {
        "check" => {
            let Some(text) = a.str("code") else { return Ok(words().into()) };
            Ok(match code::parse(text) {
                Ok(p) => json!({"sound": true, "name": p.name, "values": p.params.iter().map(|d| json!({"id": d.id, "name": d.label, "default": d.def[..d.n()], "range": d.range})).collect::<Vec<_>>(), "operations": p.work, "readings": p.reads, "reach": p.reach}),
                Err(e) => json!({"sound": false, "problem": e, "says": e.to_string()}),
            }
            .into())
        }
        "script_list" => {
            let mut v = vec![];
            for f in std::fs::read_dir(scripts()).into_iter().flatten().flatten() {
                let path = f.path();
                if path.extension().is_some_and(|e| e == "pouncenode") {
                    let text = std::fs::read_to_string(&path).unwrap_or_default();
                    let p = code::parse(&text);
                    v.push(json!({"script": file_stem(&path.to_string_lossy()), "path": path, "name": p.as_ref().map(|p| p.name.clone()).unwrap_or_default(), "values": p.as_ref().map(|p| p.params.iter().map(|d| d.id.clone()).collect::<Vec<_>>()).unwrap_or_default(), "problem": p.err()}))
                }
            }
            v.sort_by_key(|x| x["script"].as_str().map(str::to_string));
            Ok(json!({"scripts": v}).into())
        }
        "script_save" => {
            let id = super::comp::comp_id(app, a)?;
            let p = app.project();
            let n = p.comp(id).and_then(|c| c.find(need_node(a, "node").ok()?)).context("node: there is no such node")?;
            ensure!(n.kind == "custom", "{} is no custom node: those are kept as nodes of the library, groups with macro_save", n.title());
            let text = n.params.text(code::CODE);
            let prog = code::parse(text).map_err(|e| anyhow!("{}: {e}", n.title()))?;
            let name = match a.str("name").unwrap_or("") {
                "" if !n.label.is_empty() => n.label.clone(),
                "" => prog.name.clone(),
                s => s.to_string(),
            };
            ensure!(!name.is_empty() && !name.contains(['/', ':']) && !name.starts_with('.') && name.len() < 120, "'{name}' cannot be the name of a file: give name");
            let path = scripts().join(format!("{name}.pouncenode"));
            ensure!(a.bool("overwrite") == Some(true) || !path.exists(), "the library has a node '{name}'; overwrite=true replaces it");
            std::fs::create_dir_all(scripts())?;
            write_own(&path, text.as_bytes(), Taken::said(a.bool("overwrite") == Some(true)))?;
            crate::makers::library_kept("Nodes", text.as_bytes(), &[]);
            Ok(json!({"script": name, "path": path}).into())
        }
        "cache" => {
            let id = super::comp::comp_id(app, a)?;
            let p = app.project();
            let c = p.comp(id).context("composition")?;
            let (n, bytes) = pn_render::comp::kept_on_disk();
            let list: Vec<Value> = c.all_nodes().iter().filter(|n| n.keep).map(|n| json!(format!("comp:{id}/{}", n.id))).collect();
            Ok(json!({"nodes": list, "pictures": n, "bytes": bytes}).into())
        }
        _ => {
            let (_, n, path) = crypto_node(app, a)?;
            let m = pn_render::comp::crypto::of(&path)?;
            let layers: Vec<Value> = m.layers.iter().map(|l| json!({"layer": l.name, "names": l.names.iter().take(500).map(|x| x.0.as_str()).collect::<Vec<_>>(), "count": l.names.len()})).collect();
            Ok(json!({"layers": layers, "size": [m.width, m.height], "picked": pn_render::comp::crypto::picked(n.params.text("pick"))}).into())
        }
    }
}
fn crypto_node(app: &App, a: &Args) -> Result<(Id, CompNode, std::path::PathBuf)> {
    let id = super::comp::comp_id(app, a)?;
    let p = app.project();
    let c = p.comp(id).context("composition")?;
    let n = c.find(need_node(a, "node")?).context("node: there is no such node")?;
    ensure!(n.kind == "channel.crypto", "{} is no Cryptomatte node: add(kind=channel.crypto, media)", n.title());
    let m = p.media.get(&n.media).with_context(|| format!("{} has no media: comp(op=set, node, values {{media}}) gives it an OpenEXR file", n.title()))?;
    let at = super::comp::comp_at(app, a, id)?;
    let path = pn_render::comp::crypto::picture_at(m, n.src_in + at, FrameRate::new(24, 1)).context("the sequence has no pictures")?;
    Ok((id, n.clone(), path))
}
/// A Cryptomatte node begins in its pictures where the first loader of the same files does.
pub(super) fn beside_loader(p: &mut Project, id: Id, node: Id) -> Result<()> {
    let c = p.comp(id).context("composition")?;
    let path = |m: Id| p.media.get(&m).map(|m| m.path.clone());
    let own = c.find(node).map(|n| n.media).and_then(path);
    let at = c.all_nodes().iter().find(|n| n.kind == "media" && n.src_in.0 != 0 && path(n.media) == own).map(|n| n.src_in);
    if let Some(at) = at {
        ed::mutate_comp(p, id, |_, c| {
            c.find_mut(node).context("node")?.src_in = at;
            Ok(())
        })?
    }
    Ok(())
}

// ------------------------------------------------------------------ edits
/// What an edit was made ready with.
pub(super) enum More {
    Plain,
    /// What the list of picked things is then.
    Pick(Id, String),
    /// k1, k2 of a lens.
    Lens(Id, [f64; 2], f64),
    /// A file of things in space.
    Model(super::comp_space::Model),
    /// Layers of a file: its media item (of the project, or a new one), name, numbers instead of colours.
    Layers(Vec<(Result<Id, MediaItem>, String, bool)>),
}
pub(super) fn ready(app: &App, a: &Args, c: &Comp, op: &str) -> Result<Option<More>> {
    Ok(Some(match op {
        "publish_set" | "annotate" | "instance" | "independent" | "version_add" | "version_choose" | "version_remove" | "cache" => More::Plain,
        "import_3d" => More::Model(super::comp_space::model(a)?),
        "pick" => {
            let (_, n, path) = crypto_node(app, a)?;
            let m = pn_render::comp::crypto::of(&path)?;
            let layer = n.params.text("layer");
            let l = if layer.is_empty() { m.layers.first() } else { m.layers.iter().find(|l| l.name == layer) };
            let l = l.with_context(|| format!("there is no Cryptomatte '{layer}': {}", m.layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>().join(", ")))?;
            let mut which = a.strings("names");
            for w in &which {
                ensure!(l.id_of(w).is_some(), "there is no '{w}' in {}. Similar: {}", l.name, nearest(w, l.names.iter().map(|n| n.0.as_str())).join(", "));
            }
            let at: Vec<f64> = a.list("at_xy").iter().filter_map(Value::as_f64).collect();
            if !at.is_empty() {
                ensure!(at.len() == 2 && at.iter().all(|v| (0.0..=1.0).contains(v)), "at_xy is [x, y], 0..1 of the frame");
                let q = app.seq(a)?;
                // the picture as a loader fits it into the frame
                let (fw, fh, w, h) = (q.width as f64, q.height as f64, m.width as f64, m.height as f64);
                let k = (fw / w).min(fh / h);
                let (x, y) = ((at[0] * fw - (fw - w * k) * 0.5) / k, (at[1] * fh - (fh - h * k) * 0.5) / k);
                ensure!(x >= 0.0 && y >= 0.0 && x < w && y < h, "the picture does not reach there");
                let v = l.at(y as usize * m.width as usize + x as usize);
                let (id, _) = v.first().context("nothing is there")?;
                which.push(l.name_of(*id).map_or_else(|| format!("{id:08x}"), str::to_string))
            }
            ensure!(!which.is_empty(), "give at_xy or names");
            let mut list = pn_render::comp::crypto::picked(n.params.text("pick"));
            for w in which {
                list.retain(|x| *x != w);
                if a.bool("add") != Some(false) {
                    list.push(w)
                }
            }
            More::Pick(n.id, pn_render::comp::crypto::list_text(&list))
        }
        "calibrate" => {
            let n = c.find(need_node(a, "node")?).context("node: there is no such node")?;
            ensure!(n.kind == "warp.lens", "{} is no lens: add(kind=warp.lens)", n.title());
            let q = app.seq(a)?;
            let lines: Vec<Vec<[f64; 2]>> = a
                .list("lines")
                .iter()
                .map(|l| serde_json::from_value::<Vec<[f64; 2]>>(l.clone()).context("lines: every line is a list of points [x, y], 0..1 of the frame"))
                .collect::<Result<_>>()?;
            ensure!(lines.iter().all(|l| l.len() >= 3 && l.iter().flatten().all(|v| v.is_finite() && (-1.0..=2.0).contains(v))), "every line has three points or more, 0..1 of the frame");
            ensure!(!lines.is_empty(), "lines is required: places of lines that are straight in the world");
            let s = n.schema().context("schema")?;
            let c = n.params.value(s, "center", Time::ZERO);
            let (k, off) = straighten(&lines, [c[0] as f64, c[1] as f64], [q.width as f64, q.height as f64])?;
            More::Lens(n.id, k, off)
        }
        "passes" => {
            let m = a.id("media")?;
            let p = app.project();
            let item = p.media.get(&m).with_context(|| format!("no media with id {m}"))?;
            let path = std::path::Path::new(&item.path);
            ensure!(path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exr")), "{} is no OpenEXR file: those have passes", item.name);
            let first = pn_render::comp::crypto::pictures(item).first().cloned();
            let layers = pn_media::layers(first.as_deref().unwrap_or(path))?;
            ensure!(layers.len() > 1, "{} has one layer: a loader shows it", item.name);
            ensure!(layers.len() <= 64, "{} has {} layers, at most 64 become nodes", item.name, layers.len());
            let mut list = vec![];
            for (i, l) in layers.iter().enumerate().filter(|l| !l.1.deep) {
                let part = i as u16 + 1;
                // (the first one is what the file itself shows)
                let there = p.media.values().find(|m| m.path == item.path && (m.decode.part == part || part == 1 && m.decode.part == 0));
                let one = match there {
                    Some(m) => Ok(m.id),
                    None => {
                        let mut m = MediaItem::clone(item);
                        m.id = 0;
                        m.decode.part = part;
                        m.name = format!("{} · {}", item.name, l.name);
                        m.info = pn_engine::import::facts(&m, path)?;
                        Err(m)
                    }
                };
                let is = |n: &[&str]| l.channels.iter().any(|c| n.iter().any(|n| c.eq_ignore_ascii_case(n)));
                let colour = is(&["r", "red"]) && is(&["g", "green"]) && is(&["b", "blue"]);
                list.push((one, if l.name.is_empty() { item.name.clone() } else { l.name.clone() }, !colour))
            }
            More::Layers(list)
        }
        _ => return Ok(None),
    }))
}
pub(super) fn write(p: &mut Project, id: Id, group: Id, a: &Args, m: &More, _at: Time, pos: Option<[f32; 2]>) -> Result<Value> {
    let op = a.op();
    Ok(match m {
        More::Model(m) => super::comp_space::import(p, id, group, a, m, pos)?,
        More::Pick(n, list) => {
            let t = list.clone();
            ed::mutate_comp(p, id, |_, c| {
                c.find_mut(*n).context("node")?.params.set_text("pick", &t);
                Ok(())
            })?;
            json!({"picked": pn_render::comp::crypto::picked(list)})
        }
        More::Lens(n, k, off) => {
            ed::mutate_comp(p, id, |_, c| {
                let x = c.find_mut(*n).context("node")?;
                let s = x.schema().context("schema")?;
                for (i, v) in ["k1", "k2"].iter().zip(k) {
                    x.params.set_json(s, i, &json!(*v as f32), None)?
                }
                for i in ["k3", "p1", "p2"] {
                    x.params.set_json(s, i, &json!(0), None)?
                }
                Ok(())
            })?;
            json!({"k1": k[0], "k2": k[1], "off_px": off})
        }
        More::Layers(list) => {
            let mut out = vec![];
            let s = comp_kinds::kind("media").context("kind")?.schema;
            for (i, (one, name, data)) in list.iter().enumerate() {
                let media = match one {
                    Ok(id) => *id,
                    Err(m) => p.add_media(m.clone()),
                };
                let at = pos.unwrap_or([0.0, 0.0]);
                let mut params = ParamSet::default();
                if *data {
                    params.set_json(s, "data", &json!(true), None)?
                }
                let node = ed::add_comp_node(p, id, &ed::NewNode { kind: "media".into(), group, label: name.clone(), media, params, pos: Some([at[0], at[1] + 110.0 * i as f32]), ..Default::default() })?;
                out.push(json!({"node": format!("comp:{id}/{node}"), "layer": name, "media": mid(media)}))
            }
            json!({"nodes": out})
        }
        More::Plain => match op {
            "publish_set" => {
                let range = match a.get("range") {
                    None => None,
                    Some(v) => {
                        let r = serde_json::from_value::<[f32; 2]>(v.clone()).context("range: [from, to]")?;
                        Some((r != [0.0; 2]).then_some(r))
                    }
                };
                let place = a.i64("place").map(|v| usize::try_from(v).context("place: a place in the list, from 0")).transpose()?;
                let set = ed::PublishedAs { name: a.str("name").map(str::to_string), page: a.str("page").map(str::to_string), range, at: place };
                ed::set_published(p, id, group, a.need("id")?, &set)?;
                json!({})
            }
            "annotate" => {
                let mark = a.str("mark").and_then(number).or_else(|| a.i64("mark").map(|v| v as Id));
                if a.bool("remove") == Some(true) {
                    ed::remove_marks(p, id, group, &[mark.context("'mark' is required")?])?;
                    return Ok(json!({}));
                }
                let c = p.comp(id).context("composition")?;
                let g = if group == 0 { Some(&**c) } else { c.find(group).and_then(|n| n.inner.as_deref()) }.with_context(|| format!("there is no group {group}"))?;
                let old = match mark {
                    Some(m) => Some(g.marks.iter().find(|x| x.id == m).with_context(|| format!("there is no note {m}"))?.clone()),
                    None => None,
                };
                let kind = match a.str("note") {
                    Some(k) => serde_json::from_value::<GraphNoteKind>(json!(k)).context("note")?,
                    None => old.as_ref().map(|m| m.kind).context("note is required: note, underlay or bookmark")?,
                };
                let rect = match a.get("rect") {
                    Some(v) => serde_json::from_value::<[f32; 4]>(v.clone()).context("rect is [x, y, width, height]")?,
                    None => old.as_ref().map_or([0.0, 0.0, 200.0, 100.0], |m| m.rect),
                };
                let of = |k: &str, o: Option<&String>| a.str(k).map(str::to_string).or_else(|| o.cloned()).unwrap_or_default();
                let m = GraphNote { id: mark.unwrap_or(0), kind, text: of("text", old.as_ref().map(|m| &m.text)), rect, color: of("color", old.as_ref().map(|m| &m.color)) };
                json!({"mark": ed::set_mark(p, id, group, &m)?})
            }
            "instance" => json!({"node": format!("comp:{id}/{}", ed::instance_comp_node(p, id, need_node(a, "node")?, pos)?)}),
            "independent" => {
                ed::free_instances(p, id, &nodes(a)?)?;
                json!({})
            }
            "version_add" => json!({"version": ed::add_node_version(p, id, need_node(a, "node")?, a.str("name").unwrap_or(""))?}),
            "version_choose" | "version_remove" => {
                let n = need_node(a, "node")?;
                let v = a.i64("number").and_then(|v| u32::try_from(v).ok()).context("'number' is required: a version, from 1")?;
                if op == "version_choose" { ed::choose_node_version(p, id, n, v)? } else { ed::remove_node_version(p, id, n, v)? }
                let n = p.comp(id).and_then(|c| c.find(n)).context("node")?;
                json!({"version": n.version + 1, "versions": n.versions.len().max(1)})
            }
            _ => {
                let on = a.bool("on").context("on: true or false")?;
                let v = nodes(a)?;
                ed::mutate_comp(p, id, |_, c| {
                    for n in &v {
                        let x = c.find_mut(*n).with_context(|| format!("there is no node {n}"))?;
                        ensure!(x.out() == comp_kinds::PortType::Image || !on, "{} makes a {}: pictures are kept", x.title(), x.out().word());
                        x.keep = on
                    }
                    Ok(())
                })?;
                json!({})
            }
        },
    })
}
/// The points of a grid where nothing is warped yet.
pub(super) fn fresh_grid(p: &mut Project, comp: Id, node: Id) -> Result<()> {
    ed::mutate_comp(p, comp, |p, c| {
        let n = c.find_mut(node).context("node")?;
        let s = n.schema().context("schema")?;
        let of = |id: &str| n.params.float(s, id, Time::ZERO).round().clamp(1.0, 16.0) as usize;
        let (c, r) = (of("columns"), of("rows"));
        let v = (0..(c + 1) * (r + 1)).map(|i| VPoint::corner((i % (c + 1)) as f32 / c as f32, (i / (c + 1)) as f32 / r as f32)).collect();
        n.shapes = vec![Arc::new(VShape { open: true, ..VShape::new(p.new_id(), v) })];
        Ok(())
    })
}
/// The radial numbers by which lines become straight: the least sum of squares of how far their points lie off the line through them (Brown's plumb
/// lines). Gives k1, k2 and what is left, px. `center` 0..1; half of the diagonal of the frame is one.
pub(crate) fn straighten(lines: &[Vec<[f64; 2]>], center: [f64; 2], size: [f64; 2]) -> Result<([f64; 2], f64)> {
    let one = 0.5 * size[0].hypot(size[1]);
    let pts: Vec<Vec<[f64; 2]>> = lines.iter().map(|l| l.iter().map(|p| [(p[0] - center[0]) * size[0] / one, (p[1] - center[1]) * size[1] / one]).collect()).collect();
    // the points lie on the distorted picture: where they were without it, by steps
    let back = |p: [f64; 2], k: [f64; 2]| {
        let mut q = p;
        for _ in 0..60 {
            let r = q[0] * q[0] + q[1] * q[1];
            let m = 1.0 + r * (k[0] + r * k[1]);
            if m.abs() < 1e-3 {
                return [f64::NAN; 2];
            }
            q = [p[0] / m, p[1] / m]
        }
        q
    };
    let off = |k: [f64; 2]| -> Vec<f64> {
        let mut out = vec![];
        for l in &pts {
            let v: Vec<[f64; 2]> = l.iter().map(|p| back(*p, k)).collect();
            let n = v.len() as f64;
            let m = [0, 1].map(|c| v.iter().map(|p| p[c]).sum::<f64>() / n);
            let (mut a, mut b, mut c) = (0.0, 0.0, 0.0);
            for p in &v {
                let (x, y) = (p[0] - m[0], p[1] - m[1]);
                a += x * x;
                b += x * y;
                c += y * y
            }
            let t = 0.5 * (2.0 * b).atan2(a - c);
            let (s, co) = t.sin_cos();
            out.extend(v.iter().map(|p| -(p[0] - m[0]) * s + (p[1] - m[1]) * co))
        }
        out
    };
    let sum = |v: &[f64]| v.iter().map(|x| x * x).sum::<f64>();
    let mut k = [0.0f64; 2];
    let mut now = off(k);
    let begin = sum(&now);
    // two unknowns: a quarter of the points is enough for neither if all lie on lines through the middle
    ensure!(begin.is_finite(), "lines: their points make no sense");
    let mut damp = 1e-4;
    for _ in 0..100 {
        let h = 1e-5;
        let j: Vec<Vec<f64>> = (0..2)
            .map(|i| {
                let mut q = k;
                q[i] += h;
                off(q).iter().zip(&now).map(|(a, b)| (a - b) / h).collect()
            })
            .collect();
        let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
        let (a, b, c) = (dot(&j[0], &j[0]), dot(&j[0], &j[1]), dot(&j[1], &j[1]));
        let g = [dot(&j[0], &now), dot(&j[1], &now)];
        ensure!(a > 1e-14, "lines: they say nothing about the lens: lines that do not go through its middle are needed");
        let (a, c) = (a * (1.0 + damp) + 1e-18, c * (1.0 + damp) + 1e-18);
        let det = a * c - b * b;
        if !det.is_finite() || det.abs() < 1e-30 {
            break;
        }
        let d = [-(g[0] * c - b * g[1]) / det, -(a * g[1] - b * g[0]) / det];
        let next = [(k[0] + d[0]).clamp(-2.0, 2.0), (k[1] + d[1]).clamp(-2.0, 2.0)];
        let v = off(next);
        if sum(&v).is_finite() && sum(&v) < sum(&now) {
            let done = (sum(&now) - sum(&v)) < 1e-18;
            (k, now) = (next, v);
            damp = (damp * 0.3).max(1e-9);
            if done {
                break;
            }
        } else {
            damp *= 10.0;
            if damp > 1e6 {
                break;
            }
        }
    }
    let left = (sum(&now) / now.len() as f64).sqrt() * one;
    let _ = node_id;
    Ok((k, left))
}
