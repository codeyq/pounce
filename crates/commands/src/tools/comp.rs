//! Compositions (docs/design/compositing.md): the graph, its users, macros, links. Parameters of nodes are set with param_set target comp:<comp>/<node>.
use super::params::{Target, resolve, with_sets};
use super::*;
use pn_model::comp_kinds::{self, flags};
use pn_model::edit as ed;
use pn_model::vector::{self, ShapeOp, VPoint, VShape};
use pn_model::{links, vector::VState};
use std::sync::Arc;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "comp", title: "Compositions", zh: "合成", core: false, ro: false, destr: true, idem: false,
            ops: &["kinds", "list", "get", "create", "effect", "unique", "reset", "delete", "add", "write", "remove", "connect", "disconnect", "insert", "set", "move", "group", "ungroup", "publish", "unpublish", "copy", "paste", "duplicate", "shape_add", "shape_set", "shape_remove", "curve", "macro_save", "macro_list", "macro_add", "publish_set", "annotate", "instance", "independent", "version_add", "version_choose", "version_remove", "cache", "check", "script_save", "script_list", "passes", "crypto", "pick", "calibrate", "template_save", "import_3d", "export_camera", "variants", "export_3d", "review"],
            desc: "Node compositions: graphs of loaders, merges, keys, masks, colour, text and shapes that make one picture, used as clips (create) or as effects of clips (effect). Parameters of a node: param_set/param_get/keyframe target comp:<comp>/<node>; links between parameters: param_set values {\"opacity\": {\"link\": \"@comp/7.amount * 2\"}} (link op=help). op=kinds(category?, kind?) what nodes there are with ports and parameters ; list ; get(comp) the graph ; create(clips? name? bin? force?) a composition of clips that looks as they do (one clip of footage keeps everything that is set on it; what cannot be the same picture is refused with the reason, force=true makes it all the same), or an empty one, which place(source={comp}) puts on a timeline as a generator ; effect(clip, comp? | name?) adds a composition as effect of a clip: its node 'input' is the picture ; unique(clip, fx?) gives a user a copy of its own ; reset(comp) the graph as it was made of its clips, or empty ; delete(comp) when nobody uses it ; add(comp, kind, after? node whose place in the wires it takes | to + port a wire it is put into, group?, media? | path? a file, taken into the pool with its loader, timeline?, values?, label?, pos?) ; write(comp, node? a saver, at?) the pictures of its savers (kind saver: path with #### for the number, format, first number, colour space) of every frame of the clip that shows it, or of the moment at alone ; remove(comp, nodes) ; connect(comp, from, to, port) port by name or number, to 0 = the output; from a control node to a parameter (port = its name) a data wire, out = which value of the control ; disconnect(comp, to, port) ; insert(comp, node, to, port) puts a node into a wire ; set(comp, node?, values: {label, enabled, lut, lut_mix, media, timeline, stream, runs, drop_zone} of a node or {name, light: auto|scene|display} of the composition) ; move(comp, positions: {node: [x, y]}) ; group(comp, nodes, name?) ; ungroup(comp, node) ; publish(comp, node, param, name?) offers a parameter to users ; unpublish(comp, id, group?) ; copy(comp, nodes) then paste(comp, group?, pos?) ; duplicate(comp, nodes) ; shape_add(comp, node, shape=ellipse|rectangle|path, points? [[x,y],...] or [{p, in, out, feather}], smooth?, open?, op?) outlines of mask.path and shape nodes, strokes of paint and mask.paint (op_with=subtract erases; open, pressure), 0..1 of the frame ; shape_set(comp, node, shape id, points?, at? with key=true a keyed state, op?, invert?, opacity?, feather? [inside, outside] px@1080 of all points, name?, enabled?) ; shape_remove(comp, node, shape id) ; curve(comp, node, curve, points) of a grade node ; macro_save(comp, node? a group, name) ; macro_list ; macro_add(comp, name | path, group?) ; publish_set(comp, id, group?, name?, page?, range? [from, to] of its slider, [0, 0] as the parameter, place? in the list from 0) ; annotate(comp, group?, note=note|underlay|bookmark with text, rect [x, y, w, h] of the graph, color? | mark of one that is there: what is given changes, remove=true) ; instance(comp, node, pos?) the same node once more: what is set at one is set at all ; independent(comp, nodes) instances that go on alone ; version_add(comp, node, name?), version_choose(comp, node, number from 1), version_remove(comp, node, number) what else a node is set to ; cache(comp, node | nodes, on=true|false) keeps their pictures on disk, without on: what is kept ; check(code) a program of a custom node: what is wrong (kind syntax|name|type|arguments|limit, line, column), its values, its work; without code the language ; script_save(comp, node, name?) a custom node for the library, script_list ; add kind=custom script=<name> | values {code} ; passes(comp, media, group?) a loader for every layer of an OpenEXR file ; crypto(comp, node) what a Cryptomatte node can pick, pick(comp, node, at_xy [x, y] 0..1 of the frame | names, add=true|false) ; calibrate(comp, node, lines: [[[x, y], ...], ...] places of lines that are straight in the world, 0..1 of the frame) sets k1 and k2 of a lens node  ; review(comp, node, values? {code: what was read}) the person at this Mac has read the program of a custom node that came from elsewhere: until then it is not compiled and the node hands its first picture on; at the review it is compiled apart first (15 s, 1 GB), what is written into a node here is its writer's own ; template_save(comp, kind: title | generator | effect | transition, name? | path, dur?, intro?, outro?) a template: an effect has one input, a transition two (nodes of kind input; the second with set values {\"stream\": 1}), loaders that are drop zones are asked for where it is used, intro and outro stay as they are when it is stretched; title op=template_apply, fx(op=add, type=\"template:<name>\"), transition(op=set, type=custom, template) use it ; import_3d(comp, path of an FBX, OBJ, PLY, glTF, USD or Alembic file, group?, values? of the node, label?) things of a file with their materials, animation, cameras and lights as a node, wired to what draws the scene ; export_camera(comp, node of a camera or of what draws, path .usda or .gltf, at?, dur?) its way, frame by frame ; variants(comp, node of a model of a USD file, set?, choice?, prim?) its sets of variants with their choices and what is chosen; with set and choice that variant is drawn, with set alone the file's own ; export_3d(comp, node of things or of what draws, path .usda, at?, dur?) the scene as a USD file: meshes with their materials, lights, the camera, what moves frame by frame.",
            schema: || obj(with(super::comp_more::schema(), json!({
                "comp": st("Composition: id, comp:5, its name, or a clip that uses it."), "clips": clips_s(), "clip": st("Clip."), "fx": st("Effect id fx:88 (a composition that is an effect)."), "name": st("Name."),
                "kind": st("Kind of node, e.g. merge, transform, key.screen, fx.gaussian_blur (op=kinds lists them)."), "category": st("Filter for kinds."),
                "node": st("Node id, or address comp:5/7."), "nodes": strs("Node ids."), "from": st("Node whose output is read."), "out": st("Value of a control that goes over a data wire: value (default), a, b, c, point, color, color_b, switch."), "bin": st("Bin of a new composition."), "force": boolean("op=create: also when it will look different."), "to": st("Node that reads (0 = output)."), "port": json!({"type": ["string", "integer"], "description": "Port by name (fg, mask, ...) or number."}),
                "after": st("Put behind this node: it reads that one, and what read that one reads the new one."), "group": st("Group node the new one is put into."), "media": st("Media of a loader."), "source": st("Timeline of a loader."),
                "values": free("Parameters of the new node, or properties (op=set)."), "label": st("Label of a node."), "pos": nums("Place in the graph: x, y."), "positions": free("Node id -> [x, y]."), "param": st("Parameter id."), "id": st("Published parameter."),
                "shape": st("ellipse, rectangle, path; or the id of an outline."), "points": points_s("Points: [x, y], or {p, in, out, feather}; of a curve: [x, y] 0..1."), "smooth": boolean("Smooth handles through the points."), "open": boolean("The outline is not closed."), "op_with": en(&["add", "subtract", "intersect", "exclude"], "How an outline joins those before it."), "invert": boolean("Invert the outline."), "opacity": num("0..1"), "feather": nums("Soft band inside, outside (px@1080)."), "enabled": boolean("Outline has an effect."), "key": boolean("Keep the points as a keyed state at 'at'."), "interp": en(&["linear", "hold", "bezier"], "Between keyed states."),
                "at": time_s(), "curve": en(&["y", "r", "g", "b", "hue_hue", "hue_sat", "hue_lum", "lum_sat", "sat_sat", "sat_lum"], "Curve of a grade node."), "path": st("File."), "overwrite": boolean("Replace an existing macro or template."), "timeline": tl_s()
            }))), run: comp }.into(),
        D { name: "link", title: "Parameter links", zh: "参数链接", core: false, ro: false, destr: true, idem: true, ops: &["help", "list", "check", "set", "remove"],
            desc: "Values that are made by an expression over other parameters. op=help the language ; list(target?) every link with its expression, the value it makes now and what is wrong with it; who depends on target ; check(target, expression, at?) what an expression would make there, without setting it ; set(target with parameter, expression) as param_set {param: {\"link\": ...}} ; remove(target with parameter) keeps the own value (bake=true: the value it makes now).",
            schema: || obj(json!({"target": st("Address of a parameter: clip:12.opacity, comp:5/7.center, fx:88.radius, title:9.size, node:12/3.exposure."), "expression": st("Expression, e.g. @clip:12.opacity * 0.5 + 10."), "at": time_s(), "bake": boolean("Keep the value the link makes at 'at' as the own value."), "timeline": tl_s()})), run: link }.into(),
    ]
}
pub(super) fn number(v: &str) -> Option<Id> {
    v.rsplit(['/', ':']).next().and_then(|x| x.parse().ok())
}
/// The composition a call means.
pub(crate) fn comp_id(app: &App, a: &Args) -> Result<Id> {
    let p = app.project();
    let names = || p.comps.values().map(|c| format!("comp:{} {}", c.id, c.name)).collect::<Vec<_>>().join(", ");
    let Some(v) = a.get("comp") else {
        // the clip, the effect or the node that was given says it
        if let Some(n) = a.str("node").and_then(|n| n.strip_prefix("comp:")).and_then(|n| n.split_once('/')) {
            return n.0.parse().context("bad composition id");
        }
        if let (Some(_), Ok(s)) = (a.get("clip"), app.seq(a)) {
            let id = a.clip("clip", app, &s)?;
            let c = s.clip(id).with_context(|| format!("no clip:{id}"))?;
            let fx = a.opt_id("fx")?;
            if let Some(f) = fx.filter(|f| !c.fx.iter().any(|x| x.id == *f && x.comp != 0)) {
                bail!("fx:{f} is no composition of clip:{id}")
            }
            let of = match fx {
                Some(f) => c.fx.iter().find(|x| x.id == f).map_or(0, |x| x.comp),
                None if c.kind == ClipKind::Comp => c.comp,
                None => c.fx.iter().find(|f| f.comp != 0).map_or(0, |f| f.comp),
            };
            ensure!(of != 0, "clip:{id} has no composition; comp(op=effect) adds one");
            return Ok(of);
        }
        bail!("give comp. Compositions: {}", names())
    };
    let text = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
    let text = text.trim();
    if let Some(c) = text.strip_prefix("clip:") {
        return comp_id(app, &Args::new(json!({"clip": format!("clip:{c}")}))?);
    }
    let id = text.strip_prefix("comp:").unwrap_or(text).split('/').next().and_then(|x| x.parse::<Id>().ok());
    if let Some(id) = id.filter(|i| p.comps.contains_key(i)) {
        return Ok(id);
    }
    let all = p.comps.values().map(|c| (c.id, c.name.to_string(), format!("{} nodes", c.all_nodes().len())));
    crate::reasons::called("comp", text, all)?.with_context(|| format!("no composition '{text}'. There are: {}", names()))
}
/// The address of a node of another composition is not the node of that number in this one.
fn of_this(a: &Args, id: Id) -> Result<()> {
    let there = |s: &str| s.strip_prefix("comp:").and_then(|s| s.split('/').next()).and_then(|x| x.parse::<Id>().ok());
    for k in ["node", "nodes", "from", "to", "after", "group"] {
        for s in a.strings(k) {
            if let Some(o) = there(&s).filter(|o| *o != id) {
                bail!("{k}: {s} is a node of comp:{o}, not of comp:{id}")
            }
        }
    }
    Ok(())
}
pub(crate) fn node_id(a: &Args, key: &str) -> Result<Option<Id>> {
    match a.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n.as_u64().map(Some).with_context(|| format!("{key}: not a node id")),
        Some(Value::String(s)) if s.is_empty() => Ok(None),
        Some(Value::String(s)) if ["output", "out"].contains(&s.as_str()) => Ok(Some(0)),
        Some(Value::String(s)) => number(s).map(Some).with_context(|| format!("{key}: '{s}' is not a node id")),
        Some(v) => bail!("{key}: {v} is not a node id"),
    }
}
pub(super) fn need_node(a: &Args, key: &str) -> Result<Id> {
    node_id(a, key)?.with_context(|| format!("'{key}' is required"))
}
pub(super) fn nodes(a: &Args) -> Result<Vec<Id>> {
    let mut v: Vec<Id> = a.strings("nodes").iter().map(|s| number(s).with_context(|| format!("'{s}' is not a node id"))).collect::<Result<_>>()?;
    v.extend(node_id(a, "node")?);
    ensure!(!v.is_empty(), "'nodes' is required");
    Ok(v)
}
fn port_of(c: &Comp, to: Id, a: &Args) -> Result<usize> {
    let n = c.find(to).with_context(|| format!("there is no node {to}"))?;
    let k = n.info().context("this version does not know the kind of that node")?;
    match a.get("port") {
        None | Some(Value::Null) => Ok(0),
        Some(Value::Number(i)) => Ok(i.as_u64().with_context(|| format!("port: {i} is no number of a port"))? as usize),
        Some(Value::String(s)) => match s.parse::<usize>() {
            Ok(i) => Ok(i),
            Err(_) => k.port_named(s).with_context(|| format!("{} has no port '{s}': {}", k.en, k.ports.iter().map(|p| p.id).collect::<Vec<_>>().join(", "))),
        },
        Some(v) => bail!("port: {v} is neither a name nor a number"),
    }
}
/// The parameter that `port` names, where it names no port for pictures.
fn data_port<'a>(c: &Comp, to: Id, a: &'a Args) -> Option<&'a str> {
    let s = a.str("port")?;
    let k = c.find(to)?.info()?;
    (s.parse::<usize>().is_err() && k.port_named(s).is_none() && k.schema.def(s).is_some()).then_some(s)
}
/// A kind of node for a caller.
fn kind_json(id: &str, full: bool) -> Value {
    let Some(k) = comp_kinds::kind(id) else { return Value::Null };
    let mut o = json!({"kind": id, "name": k.en, "name_zh": k.zh, "category": k.category, "makes": k.out.word()});
    if !k.ports.is_empty() {
        o["ports"] = json!(k.ports.iter().map(|p| if full { json!({"port": p.id, "name": p.en, "name_zh": p.zh, "takes": p.ty.word(), "needed": p.needed}) } else { json!(p.id) }).collect::<Vec<_>>())
    }
    if k.is(flags::MANY) {
        o["more"] = json!(format!("the last port repeats, up to {} in all", comp_kinds::MAX_PORTS))
    }
    if k.is(flags::FRAME) {
        o["frame_only"] = json!("what lies outside of the frame is not kept behind it")
    }
    let gives: Vec<Value> = k.data_outs().map(|(d, t)| if full { json!({"out": d.id, "name": d.en, "name_zh": d.zh, "type": t.word()}) } else { json!(d.id) }).collect();
    if !gives.is_empty() {
        o["gives"] = json!(gives)
    }
    if full {
        o["data_ports"] = json!(k.data_ins().map(|(d, t)| json!({"port": d.id, "takes": comp_kinds::PortType::Data.word(), "type": t.word()})).collect::<Vec<_>>())
    }
    o["params"] = if full {
        json!(k.schema.defs.iter().map(|d| super::params::describe(k.schema, d)).collect::<Vec<_>>())
    } else {
        json!(k.schema.defs.iter().map(|d| d.id).collect::<Vec<_>>())
    };
    o
}
fn graph_json(c: &Comp, id: Id, whole: &Comp) -> Value {
    let nodes: Vec<Value> = c
        .nodes
        .iter()
        .map(|n| {
            let mut o = json!({"node": format!("comp:{id}/{}", n.id), "kind": n.kind});
            if !n.label.is_empty() {
                o["label"] = json!(n.label)
            }
            if !n.enabled {
                o["enabled"] = json!(false)
            }
            let k = n.info();
            if k.is_none() {
                o["unknown"] = json!("this version does not know this kind; its input is handed through")
            }
            if n.kind == "custom"
                && let Some(r) = super::comp_code::told(n.params.text(pn_model::pixel_code::CODE))
            {
                if r == false {
                    o["why"] = json!(format!("the program {}", super::comp_code::UNREVIEWED))
                }
                o["reviewed"] = r
            }
            let wires: serde_json::Map<String, Value> = n
                .inputs
                .iter()
                .enumerate()
                .filter(|x| *x.1 != 0)
                .map(|(i, from)| {
                    let name = k.and_then(|k| k.port(i).map(|p| if i < k.ports.len() { p.id.to_string() } else { format!("{}{}", p.id.trim_end_matches(char::is_numeric), i + 2 - k.ports.len()) }));
                    (name.unwrap_or_else(|| i.to_string()), json!(from))
                })
                .collect();
            if !wires.is_empty() {
                o["inputs"] = Value::Object(wires)
            }
            if let Some(s) = n.schema() {
                let v = pn_model::exact::view(&n.params, s, n.params.to_view(s, None));
                if v.as_object().is_some_and(|m| !m.is_empty()) {
                    o["values"] = v
                }
            }
            let data: serde_json::Map<String, Value> = n.params.links().filter_map(|(p, _)| ed::data_wire(whole, n, p).map(|(from, out)| (p.to_string(), json!({"from": from, "out": out})))).collect();
            if !data.is_empty() {
                o["data"] = Value::Object(data)
            }
            if n.media != 0 {
                o["media"] = json!(mid(n.media))
            }
            if n.sequence != 0 {
                o["timeline"] = json!(format!("timeline:{}", n.sequence))
            }
            if n.instance != 0 {
                o["instance_of"] = json!(format!("comp:{id}/{}", n.instance))
            }
            if !n.versions.is_empty() {
                o["versions"] = json!(n.versions.iter().enumerate().map(|(i, v)| json!({"number": i + 1, "name": v.name})).collect::<Vec<_>>());
                o["version"] = json!(n.version + 1)
            }
            if n.keep {
                o["cache"] = json!(true)
            }
            if !n.shapes.is_empty() {
                o["shapes"] = json!(n.shapes.iter().map(|s| json!({"shape": s.id, "name": s.name, "points": s.states.first().map_or(0, |x| x.points.len()), "states": s.states.len(), "op": s.op, "enabled": !s.off})).collect::<Vec<_>>())
            }
            if let Some(g) = &n.inner {
                o["graph"] = graph_json(g, id, whole)
            }
            o
        })
        .collect();
    let mut o = json!({"nodes": nodes, "output": c.output});
    if !c.published.is_empty() {
        o["published"] = json!(c.published.iter().map(|x| {
            let mut p = json!({"id": x.id, "name": x.name, "node": x.node, "param": x.param});
            if !x.page.is_empty() {
                p["page"] = json!(x.page)
            }
            if let Some(r) = x.range {
                p["range"] = json!(r)
            }
            p
        }).collect::<Vec<_>>())
    }
    if !c.marks.is_empty() {
        o["marks"] = json!(c.marks.iter().map(|m| json!({"mark": m.id, "note": m.kind, "text": m.text, "rect": m.rect, "color": m.color})).collect::<Vec<_>>())
    }
    o
}
fn macros() -> std::path::PathBuf {
    support_dir().join("Macros")
}
/// The graph in a macro file, for `into`.
fn read_macro(path: &std::path::Path, into: &Project) -> Result<Comp> {
    let text = pn_base::bounded::text(path, 32 << 20).with_context(|| format!("cannot open {}", path.display()))?;
    let v: Value = serde_json::from_str(&text).with_context(|| format!("{} is not a macro", path.display()))?;
    ensure!(v["pounce"] == "macro", "{} is not a macro", path.display());
    let mut g: Comp = serde_json::from_value(v["graph"].clone()).with_context(|| format!("{} is damaged", path.display()))?;
    // (one of 0.4.x said contrast and saturation of a grade node otherwise in its expressions, and so does one of now that 0.4.x saved again: every
    // expression that came without the one of now)
    pn_model::older_numbers::comp_of_04(&mut g, into);
    Ok(g)
}
/// The version of a macro of a composition since which its expressions say contrast and saturation of a node as they are said now (G-52a), in `now` beside
/// `link`, which says them for 0.4.x (it shares the library and reads every version alike).
const MACRO_NUMBERS: u64 = 2;
fn point(v: &Value) -> Result<VPoint> {
    let pair = |v: &Value| -> Result<[f32; 2]> {
        let a = v.as_array().filter(|a| a.len() == 2).context("a point is [x, y]")?;
        Ok([a[0].as_f64().context("points are numbers")? as f32, a[1].as_f64().context("points are numbers")? as f32])
    };
    if v.is_array() {
        let p = pair(v)?;
        return Ok(VPoint::corner(p[0], p[1]));
    }
    for k in v.as_object().context("a point is [x, y] or {p, in, out, feather}")?.keys() {
        ensure!(matches!(k.as_str(), "p" | "in" | "out" | "feather"), "a point has p, in, out and feather, not '{k}'");
    }
    let p = pair(&v["p"])?;
    let or = |k: &str, d: [f32; 2]| if v[k].is_null() { Ok(d) } else { pair(&v[k]) };
    Ok(VPoint { p, h_in: or("in", p)?, h_out: or("out", p)?, feather: or("feather", [0.0; 2])? })
}
/// The schema of the points of an outline.
pub(super) fn points_s(what: &str) -> Value {
    json!({"type": "array", "items": {"type": ["array", "object"]}, "description": what})
}
pub(crate) fn points(a: &Args, open: bool) -> Result<Option<Vec<VPoint>>> {
    let Some(list) = a.get("points").and_then(Value::as_array) else { return Ok(None) };
    let v: Vec<VPoint> = list.iter().map(point).collect::<Result<_>>()?;
    if a.bool("smooth") == Some(true) {
        let p: Vec<[f32; 2]> = v.iter().map(|x| x.p).collect();
        return Ok(Some(vector::smoothed(&p, open)));
    }
    Ok(Some(v))
}
/// `at`, inside of the timeline. (A person may stand behind its end: the window says where that is.)
pub(super) fn given_at(app: &App, a: &Args, s: &Sequence) -> Result<Option<Time>> {
    let t = a.time("at", app, s)?;
    if pn_model::actor() == "person" { Ok(t) } else { t.map(|t| crate::there::inside(s, t)).transpose() }
}
/// Comp time of a call: at the playhead of the clip that uses the composition.
pub(super) fn comp_at(app: &App, a: &Args, id: Id) -> Result<Time> {
    let Ok(s) = app.seq(a) else { return Ok(Time::ZERO) };
    let at = given_at(app, a, &s)?.unwrap_or(app.playhead(&s));
    let p = app.project();
    let user = p.comp_users(id).into_iter().find(|u| u.0 == s.id).and_then(|u| s.clip(u.1).cloned());
    Ok(user.map_or(Time::ZERO, |c| links::comp_time(&p, &c, at)))
}
fn comp(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    if a.op() == "write" {
        return super::comp_io::write(app, _c, a);
    }
    let p = app.project();
    match a.op() {
        "kinds" => {
            let one = a.str("kind");
            if let Some(k) = one {
                let v = kind_json(k, true);
                ensure!(!v.is_null(), "there is no kind of node '{k}'. Similar: {}", nearest(k, comp_kinds::all().iter().map(String::as_str)).join(", "));
                return Ok(v.into());
            }
            let cat = a.str("category");
            if let Some(c) = cat.filter(|c| !comp_kinds::all().iter().any(|k| comp_kinds::kind(k).is_some_and(|k| k.category == *c))) {
                let mut all: Vec<&str> = comp_kinds::all().iter().filter_map(|k| comp_kinds::kind(k).map(|k| k.category)).collect();
                all.sort_unstable();
                all.dedup();
                bail!("there is no category '{c}'. Categories: {}", all.join(", "))
            }
            let list: Vec<Value> = comp_kinds::all().iter().map(|k| kind_json(k, false)).filter(|v| cat.is_none_or(|c| v["category"] == c)).collect();
            return Ok(json!({"kinds": list}).into());
        }
        "list" => {
            let list: Vec<Value> = p
                .comps
                .values()
                .map(|c| json!({"comp": format!("comp:{}", c.id), "name": c.name, "nodes": c.all_nodes().len(), "light": c.light, "bin": (c.bin != 0).then(|| format!("bin:{}", c.bin)), "used_by": p.comp_users(c.id).iter().map(|u| cid(u.1)).collect::<Vec<_>>()}))
                .collect();
            return Ok(json!({"compositions": list}).into());
        }
        "get" => {
            let id = comp_id(app, a)?;
            let c = p.comp(id).context("composition")?;
            let mut o = graph_json(c, id, c);
            o["comp"] = json!(format!("comp:{id}"));
            o["name"] = json!(c.name);
            o["light"] = json!(c.light);
            o["used_by"] = json!(p.comp_users(id).iter().map(|u| cid(u.1)).collect::<Vec<_>>());
            return Ok(o.into());
        }
        "macro_list" => {
            let mut v = vec![];
            for f in std::fs::read_dir(macros()).into_iter().flatten().flatten() {
                let path = f.path();
                if path.extension().is_some_and(|e| e == "pouncemacro") {
                    let m = read_macro(&path, &p);
                    v.push(json!({"name": file_stem(&path.to_string_lossy()), "path": path, "parameters": m.as_ref().map(|m| m.published.iter().map(|x| x.name.clone()).collect::<Vec<_>>()).unwrap_or_default(), "problem": m.err().map(|e| format!("{e:#}"))}))
                }
            }
            v.sort_by_key(|x| x["name"].as_str().map(str::to_string));
            return Ok(json!({"macros": v}).into());
        }
        "copy" => {
            let id = comp_id(app, a)?;
            of_this(a, id)?;
            let v = ed::copy_comp_nodes(&p, id, &nodes(a)?)?;
            let n = v["nodes"].as_array().map_or(0, Vec::len);
            app.set_clipboard(v);
            return Ok(json!({"copied": n}).into());
        }
        "macro_save" => return macro_save(app, a),
        "template_save" => return super::title_templates::comp_save(app, a),
        "check" | "script_list" | "script_save" | "crypto" => return super::comp_more::read(app, a),
        "export_camera" => return super::comp_space::export(app, a),
        "export_3d" => return super::comp_space::export_scene(app, a),
        "variants" => return super::comp_space::variants(app, a),
        "review" => return super::comp_code::review(app, _c, a),
        "cache" if a.get("on").is_none() => return super::comp_more::read(app, a),
        _ => {}
    }
    match a.op() {
        "create" => {
            let s = app.seq(a)?;
            let clips = a.clips("clips", app, &s)?;
            let name = a.str("name").unwrap_or("").to_string();
            let bin = a.get("bin").map(|v| media::bin_of(&p, v)).transpose()?.unwrap_or(0);
            let (r, info) = app.mutate(a, "Composition", |p| {
                let kept = |p: &mut Project, id: Id| if bin != 0 { ed::mutate_comp(p, id, |_, c| { c.bin = bin; Ok(()) }) } else { Ok(()) };
                if clips.is_empty() {
                    let id = ed::new_comp(p, &name);
                    kept(p, id)?;
                    return Ok(json!({"comp": format!("comp:{id}")}));
                }
                let m = ed::comp_of_clips_with(p, s.id, &clips, &name, crate::nested::forced(a))
                    .map_err(|e| if e.to_string().contains("would look different") { anyhow!("{e}. force=true makes it all the same; nothing was changed") } else { e })?;
                kept(p, m.comp)?;
                let mut o = json!({"comp": format!("comp:{}", m.comp), "clip": cid(m.clip)});
                if !m.differs.is_empty() {
                    m.differs.iter().for_each(|w| crate::value::warn(format!("it looks different: {w}")));
                    o["differs"] = json!(m.differs)
                }
                Ok(o)
            })?;
            return Ok(with(info, r).into());
        }
        "effect" => {
            let s = app.seq(a)?;
            let clips = a.clips(if a.get("clips").is_some() { "clips" } else { "clip" }, app, &s)?;
            ensure!(!clips.is_empty(), "give clip or clips");
            pictures(&s, &clips)?;
            let given = if a.get("comp").is_some() { Some(comp_id(app, a)?) } else { None };
            let name = a.str("name").unwrap_or("").to_string();
            let (r, info) = app.mutate(a, "Composition", |p| {
                let id = match given {
                    Some(id) => id,
                    None => {
                        let id = ed::new_comp(p, &name);
                        let n = ed::add_comp_node(p, id, &ed::NewNode { kind: "input".into(), ..Default::default() })?;
                        ed::connect_comp_nodes(p, id, n, 0, 0)?;
                        id
                    }
                };
                let mut out = vec![];
                for c in &clips {
                    let f = p.new_id();
                    let k = p.clip_mut(s.id, *c)?;
                    k.fx.push(Effect { comp: id, ..Effect::new(f, "comp") });
                    out.push(format!("fx:{f}"));
                }
                // a composition that shows this timeline cannot be in it
                ed::mutate_comp(p, id, |_, _| Ok(()))?;
                Ok(json!({"comp": format!("comp:{id}"), "fx": out}))
            })?;
            return Ok(with(info, r).into());
        }
        "unique" => {
            let s = app.seq(a)?;
            let clip = a.id("clip")?;
            let fx = a.opt_id("fx")?;
            let (id, info) = app.mutate(a, "Composition of its own", |p| ed::unique_comp(p, s.id, clip, fx))?;
            return Ok(with(info, json!({"comp": format!("comp:{id}")})).into());
        }
        _ => {}
    }
    let id = comp_id(app, a)?;
    let c = p.comp(id).with_context(|| format!("no comp:{id}"))?.clone();
    of_this(a, id)?;
    let seq = app.seq(a).ok();
    let at = comp_at(app, a, id)?;
    let op = a.op();
    let group = node_id(a, "group")?.unwrap_or(0);
    let pos = || -> Result<Option<[f32; 2]>> {
        a.get("pos")
            .and_then(Value::as_array)
            .map(|v| match v[..] {
                [ref x, ref y] => Ok([x.as_f64().context("pos")? as f32, y.as_f64().context("pos")? as f32]),
                _ => bail!("pos is [x, y]"),
            })
            .transpose()
    };
    let label = match op {
        "add" | "macro_add" => "Add node",
        "remove" => "Remove nodes",
        "connect" | "disconnect" | "insert" => "Connect nodes",
        "group" => "Group nodes",
        "ungroup" => "Ungroup nodes",
        "paste" | "duplicate" => "Paste nodes",
        "move" => "Move nodes",
        "publish" | "unpublish" | "publish_set" => "Publish parameter",
        "annotate" => "Note in the graph",
        "instance" | "independent" => "Instance of a node",
        "version_add" | "version_choose" | "version_remove" => "Version of a node",
        "cache" => "Keep node on disk",
        "passes" => "Add node",
        "pick" => "Pick in the Cryptomatte",
        "calibrate" => "Calibrate lens",
        "import_3d" => "Import 3D file",
        "shape_add" | "shape_set" | "shape_remove" => "Outline",
        "delete" => "Delete composition",
        "reset" => "Reset composition",
        _ => "Composition",
    };
    let macro_ = if op == "macro_add" {
        let path = match a.str("path") {
            Some(p) => abs_path(p),
            None => macros().join(format!("{}.pouncemacro", a.need("name")?)),
        };
        // (what is made of a macro of the library is also of the agents who made it)
        crate::makers::file_used("Macros", &path);
        Some(read_macro(&path, &app.project())?)
    } else {
        None
    };
    // a loader of a file: read before anything is changed, taken into the pool with the node (one step)
    let file = match (op, a.str("kind"), a.str("path")) {
        ("add", Some("media"), Some(f)) => {
            ensure!(a.get("media").is_none(), "a loader shows media or a file: path or media, not both");
            let f = abs_path(f);
            let known = app.project().media.values().find(|m| std::path::Path::new(&m.path) == f).map(|m| m.id);
            Some(match known {
                Some(id) => Err(id),
                None => Ok(pn_engine::import::item(&f).with_context(|| format!("{} cannot be read as media", f.display()))?),
            })
        }
        ("add", Some(k), Some(_)) => bail!("path is of a loader of a file (kind media), not of {k}"),
        _ => None,
    };
    let clipboard = if op == "paste" { app.clipboard() } else { Value::Null };
    crate::value::pasted(&clipboard);
    let more = super::comp_more::ready(app, a, &c, op)?;
    let (r, info) = app.mutate(a, label, |p| {
        if let Some(m) = &more {
            return super::comp_more::write(p, id, group, a, m, at, pos()?);
        }
        Ok(match op {
            "delete" => {
                ed::delete_comp(p, id)?;
                json!({})
            }
            "reset" => {
                ed::reset_comp(p, id)?;
                json!({"nodes": p.comp(id).map_or(0, |c| c.nodes.len())})
            }
            "add" => {
                let kind = a.need("kind")?;
                let wire = match (node_id(a, "to")?, a.get("port")) {
                    (Some(to), _) if to != 0 && a.get("after").is_none() => {
                        let port = port_of(&c, to, a)?;
                        let from = c.find(to).map_or(0, |n| n.input(port));
                        // a port without a wire is simply connected afterwards
                        (from != 0).then_some((from, to, port))
                    }
                    _ => None,
                };
                let media = match (a.get("media"), &file) {
                    (Some(v), _) => id_of(v).context("media must be an id like media:7")?,
                    (None, Some(Err(id))) => *id,
                    (None, Some(Ok(item))) => p.add_media(MediaItem { id: 0, ..item.clone() }),
                    (None, None) => 0,
                };
                let sequence = match a.get("source") {
                    Some(v) => id_of(v).context("source must be a timeline id like timeline:3")?,
                    None => 0,
                };
                let k = comp_kinds::kind(kind).with_context(|| format!("there is no kind of node '{kind}'. Similar: {}", nearest(kind, comp_kinds::all().iter().map(String::as_str)).join(", ")))?;
                ensure!(media == 0 || matches!(kind, "media" | "channel.crypto"), "{} shows no media of its own: media is for a node of kind media", k.en);
                ensure!(sequence == 0 || kind == "timeline", "{} shows no timeline: source is for a node of kind timeline", k.en);
                let mut n = ed::NewNode { kind: kind.into(), group, after: node_id(a, "after")?, wire, pos: pos()?, label: a.str("label").unwrap_or("").into(), media, sequence, ..Default::default() };
                // (a custom node has the values that its program declares)
                let code = match a.str("script") {
                    Some(s) => {
                        ensure!(kind == "custom", "script is for a node of kind custom");
                        Some(super::comp_more::script(s)?)
                    }
                    None => a.get("values").and_then(|v| v["code"].as_str()).filter(|_| kind == "custom").map(str::to_string),
                };
                let mut schema = k.schema;
                if let Some(code) = &code {
                    n.params.set_text(pn_model::pixel_code::CODE, code);
                    schema = pn_model::pixel_code::schema(code);
                    if let (Ok(p), true) = (&*pn_model::pixel_code::program(code), n.label.is_empty()) {
                        n.label = p.name.clone()
                    }
                }
                if let Some(v) = a.get("values").and_then(Value::as_object) {
                    for (x, v) in v.iter().filter(|x| !(x.0 == "code" && code.is_some())) {
                        ensure!(schema.def(x).is_some(), "{} has no parameter '{x}'. Did you mean {}?", k.en, nearest(x, schema.defs.iter().map(|d| d.id)).join(", "));
                        value::set(&mut n.params, schema, x, v, None, seq.as_deref())?
                    }
                }
                let node = ed::add_comp_node(p, id, &n)?;
                // (the matte of a sequence begins where the loader of its pictures does)
                if kind == "channel.crypto" && media != 0 {
                    super::comp_more::beside_loader(p, id, node)?
                }
                // a grid to warp begins where the picture is
                if kind == "warp.grid" {
                    super::comp_more::fresh_grid(p, id, node)?
                }
                if let (Some(to), None, None) = (node_id(a, "to")?, wire, n.after) {
                    let port = if to == 0 { 0 } else { port_of(&c, to, a)? };
                    ed::connect_comp_nodes(p, id, node, to, port)?
                }
                json!({"node": format!("comp:{id}/{node}")})
            }
            "remove" => {
                ed::remove_comp_nodes(p, id, &nodes(a)?)?;
                json!({})
            }
            "connect" => {
                let (from, to) = (need_node(a, "from")?, need_node(a, "to")?);
                ensure!(from != 0, "from: the output gives nothing; comp(op=disconnect) cuts a wire");
                if let Some(param) = data_port(&c, to, a) {
                    let out = a.str("out").unwrap_or("value");
                    ed::connect_comp_data(p, id, from, out, to, param)?;
                    return Ok(json!({"link": format!("@comp/{from}.{out}")}));
                }
                ensure!(a.get("out").is_none(), "out is for data wires: port then names a parameter of the node that takes it");
                ed::connect_comp_nodes(p, id, from, to, if to == 0 { 0 } else { port_of(&c, to, a)? })?;
                json!({})
            }
            "disconnect" => {
                let to = need_node(a, "to")?;
                ensure!(to != 0, "the output has no wire to cut: connect another node to it");
                if let Some(param) = data_port(&c, to, a) {
                    ed::mutate_comp(p, id, |_, c| {
                        let n = c.find_mut(to).with_context(|| format!("there is no node {to}"))?;
                        ensure!(n.params.unlink(param), "no wire ends at '{param}' of {}", n.title());
                        Ok(())
                    })?;
                    return Ok(json!({}));
                }
                ed::connect_comp_nodes(p, id, 0, to, port_of(&c, to, a)?)?;
                json!({})
            }
            "insert" => {
                let to = need_node(a, "to")?;
                ed::insert_on_wire(p, id, need_node(a, "node")?, to, port_of(&c, to, a)?)?;
                json!({})
            }
            "move" => {
                let m = a.get("positions").and_then(Value::as_object).filter(|m| !m.is_empty()).context("'positions' is required: {node: [x, y]}")?.clone();
                ed::mutate_comp(p, id, |_, c| {
                    for (k, v) in &m {
                        let n = number(k).with_context(|| format!("'{k}' is not a node id"))?;
                        let x: [f64; 2] = serde_json::from_value(v.clone()).context("a position is [x, y]")?;
                        c.find_mut(n).with_context(|| format!("there is no node {n}"))?.pos = x.map(|x| x as f32)
                    }
                    Ok(())
                })?;
                json!({})
            }
            "set" => {
                set(p, id, a)?;
                json!({})
            }
            "group" => json!({"node": format!("comp:{id}/{}", ed::group_comp_nodes(p, id, &nodes(a)?, a.str("name").unwrap_or(""))?)}),
            "ungroup" => json!({"nodes": ed::ungroup_comp_nodes(p, id, need_node(a, "node")?)?}),
            "publish" => json!({"id": ed::publish(p, id, need_node(a, "node")?, a.need("param")?, a.str("name").unwrap_or(""))?}),
            "unpublish" => {
                ed::unpublish(p, id, group, a.need("id")?)?;
                json!({})
            }
            "paste" => json!({"nodes": ed::paste_comp_nodes(p, id, group, &clipboard, pos()?)?}),
            "duplicate" => {
                let load = ed::copy_comp_nodes(p, id, &nodes(a)?)?;
                json!({"nodes": ed::paste_comp_nodes(p, id, group, &load, pos()?)?})
            }
            "macro_add" => {
                let m = macro_.as_ref().context("macro")?;
                json!({"node": format!("comp:{id}/{}", ed::add_macro(p, id, group, m, pos()?)?)})
            }
            "curve" => {
                let k: pn_model::CurveKind = serde_json::from_value(json!(a.need("curve")?)).context("unknown curve")?;
                let pts = a.get("points").cloned().context("'points' is required; [] takes the curve away")?;
                let pts: Vec<[f32; 2]> = serde_json::from_value(pts).context("points are [x, y]")?;
                ensure!(pts.iter().flatten().all(|x| x.is_finite() && (-1.0..=2.0).contains(x)) && pts.len() <= 64, "a curve has up to 64 points between -1 and 2");
                let mut pts = pts;
                pts.sort_by(|a, b| a[0].total_cmp(&b[0]));
                let node = need_node(a, "node")?;
                ed::mutate_comp(p, id, |_, c| {
                    let n = c.find_mut(node).context("there is no such node")?;
                    ensure!(n.kind == "grade", "{} has no curves: they belong to grade nodes", n.title());
                    *n.curves.get_mut(k) = pts;
                    Ok(())
                })?;
                json!({})
            }
            "shape_add" | "shape_set" | "shape_remove" => shape(p, id, a, at)?,
            _ => bail!("unknown op '{op}'"),
        })
    })?;
    let mut out = with(info, r);
    out["comp"] = json!(format!("comp:{id}"));
    Ok(out.into())
}
/// Properties of a node or of the composition.
pub(super) fn set(p: &mut Project, id: Id, a: &Args) -> Result<()> {
    let v = a.get("values").and_then(Value::as_object).filter(|v| !v.is_empty()).context("'values' is required")?.clone();
    let node = node_id(a, "node")?;
    if let Some(b) = v.get("bin").and_then(id_of).filter(|b| *b != 0 && !p.bins.iter().any(|x| x.id == *b)) {
        bail!("bin: there is no bin:{b}")
    }
    let media = |v: &Value| -> Result<Id> { if v.is_null() { Ok(0) } else { id_of(v).context("an id like media:7 or timeline:3") } };
    for k in ["media", "timeline"] {
        if let Some(x) = v.get(k) {
            let i = media(x)?;
            let known = if k == "media" { p.media.contains_key(&i) } else { p.sequences.contains_key(&i) };
            ensure!(i == 0 || known, "no {k} with id {i}")
        }
    }
    ed::mutate_comp(p, id, |_, c| {
        let Some(node) = node else {
            for (k, x) in &v {
                match k.as_str() {
                    "name" => c.name = x.as_str().context("name: a text")?.into(),
                    "light" => c.light = serde_json::from_value(x.clone()).context("light must be auto|scene|display")?,
                    "bin" => c.bin = media(x)?,
                    _ => bail!("a composition has no property '{k}'; it has name, light, bin (and nodes: give node)"),
                }
            }
            return Ok(());
        };
        let n = c.find_mut(node).with_context(|| format!("there is no node {node}"))?;
        for (k, of) in [("media", &["media", "channel.crypto"][..]), ("stream", &["media", "input"]), ("timeline", &["timeline"])] {
            ensure!(!v.contains_key(k) || of.contains(&n.kind.as_str()), "{} has no {k}: that is for a node of kind {}", n.title(), of.join(", "))
        }
        for (k, x) in &v {
            match k.as_str() {
                "label" | "name" => n.label = x.as_str().context("label: a text")?.into(),
                "enabled" => n.enabled = x.as_bool().context("enabled: true or false")?,
                "lut" => n.lut = if x.as_str() == Some("") { String::new() } else { super::color::lut_id(x.as_str().context("lut: a path or builtin:<id>")?)? },
                "lut_mix" => n.lut_mix = value::capped("lut_mix", x.as_f64().context("lut_mix: a number")?, 1.0).max(0.0) as f32,
                "media" => n.media = media(x)?,
                "timeline" => n.sequence = media(x)?,
                "stream" => n.stream = x.as_u64().context("stream: a number")? as u32,
                "drop_zone" => n.drop_zone = x.as_bool().context("drop_zone: true or false")?,
                "runs" => n.runs = super::titles::runs(x)?,
                "pos" => n.pos = serde_json::from_value(x.clone()).context("pos: [x, y]")?,
                _ => bail!("a node has no property '{k}'; it has label, enabled, media, timeline, stream, lut, lut_mix, runs, drop_zone, pos; parameters are set with param_set target comp:{id}/{node}"),
            }
        }
        Ok(())
    })
}
fn shape(p: &mut Project, id: Id, a: &Args, at: Time) -> Result<Value> {
    let node = need_node(a, "node")?;
    let op: Option<ShapeOp> = a.str("op_with").map(|s| serde_json::from_value(json!(s))).transpose()?;
    ed::mutate_comp(p, id, |p, c| {
        let n = c.find_mut(node).with_context(|| format!("there is no node {node}"))?;
        ensure!(n.info().is_some_and(|k| k.is(flags::SHAPES)), "{} has no outlines: they belong to mask.path, mask.paint, paint, warp.grid and shape nodes", n.title());
        let open = a.bool("open").unwrap_or(false);
        if a.op() == "shape_add" {
            let pts = match a.str("shape").unwrap_or("path") {
                "ellipse" => vector::ellipse([0.5, 0.5], [0.2, 0.2]),
                "rectangle" => vector::rectangle([0.5, 0.5], [0.2, 0.2]),
                "path" => pressed(outline(points(a, open)?.context("'points' is required")?, open)?, a)?,
                s => bail!("shape must be ellipse, rectangle or path, not '{s}'"),
            };
            let mut s = VShape { open, op: op.unwrap_or_default(), ..VShape::new(p.new_id(), pts) };
            apply_shape(&mut s, a)?;
            let sid = s.id;
            n.shapes.push(Arc::new(s));
            return Ok(json!({"shape": sid}));
        }
        let sid: Id = a.str("shape").and_then(number).context("'shape' is the id of an outline")?;
        let i = n.shapes.iter().position(|s| s.id == sid).with_context(|| format!("node {node} has no outline {sid}"))?;
        if a.op() == "shape_remove" {
            n.shapes.remove(i);
            return Ok(json!({}));
        }
        let s = Arc::make_mut(&mut n.shapes[i]);
        if let Some(pts) = points(a, s.open)? {
            let pts = outline(pts, s.open)?;
            s.set_at(at, pts, a.bool("key").unwrap_or(false) || s.animated());
        }
        if let Some(i) = a.str("interp") {
            let i = serde_json::from_value(json!(i))?;
            if let Some(k) = s.states.iter_mut().rfind(|k| k.t <= at) {
                k.interp = i
            }
        }
        s.op = op.unwrap_or(s.op);
        apply_shape(s, a)?;
        Ok(json!({"shape": sid}))
    })
}
/// How hard each of `n` points of a stroke was pressed, 0..1: one number for each, or as many as there are, spread evenly. Empty: nothing is said of it.
pub(super) fn pressure(a: &Args, n: usize) -> Result<Vec<f32>> {
    let l: Vec<f64> = a.list("pressure").iter().filter_map(Value::as_f64).collect();
    ensure!(l.len() == a.list("pressure").len() && l.iter().all(|p| (0.0..=1.0).contains(p)), "pressure is numbers 0..1");
    if l.is_empty() {
        return Ok(vec![]);
    }
    let at = |i: usize| {
        let x = if n < 2 { 0.0 } else { i as f64 / (n - 1) as f64 * (l.len() - 1) as f64 };
        let (a, b) = (l[x.floor() as usize], l[(x.ceil() as usize).min(l.len() - 1)]);
        (a + (b - a) * x.fract()) as f32
    };
    Ok((0..n).map(at).collect())
}
fn pressed(mut v: Vec<VPoint>, a: &Args) -> Result<Vec<VPoint>> {
    let l = pressure(a, v.len())?;
    for (p, k) in v.iter_mut().zip(l) {
        p.feather = [1.0 - k, 0.0]
    }
    Ok(v)
}
/// A line has two points, what has an inside has three.
pub(super) fn outline(v: Vec<VPoint>, open: bool) -> Result<Vec<VPoint>> {
    let n = if open { 2 } else { 3 };
    ensure!(v.len() >= n, "points: {} of them make no outline, it needs {n}", v.len());
    Ok(v)
}
/// Clips that have a picture: what works on pictures says so of the others.
pub(super) fn pictures(s: &Sequence, clips: &[Id]) -> Result<()> {
    for c in clips {
        match s.find(*c).map(|f| (f.0.kind, f.0.id)) {
            Some((TrackKind::Video, _)) | None => {}
            Some((k, t)) => bail!("clip:{c} on {} is {}: a composition works on pictures", s.track_label(t), if k == TrackKind::Audio { "sound" } else { "a subtitle" }),
        }
    }
    Ok(())
}
pub(super) fn apply_shape(s: &mut VShape, a: &Args) -> Result<()> {
    if let Some(i) = a.bool("invert") {
        s.invert = i
    }
    if let Some(o) = a.f64("opacity") {
        s.opacity = o.clamp(0.0, 1.0) as f32
    }
    if let Some(e) = a.bool("enabled") {
        s.off = !e
    }
    if let Some(n) = a.str("name") {
        s.name = n.into()
    }
    if let Some(f) = a.get("feather").and_then(Value::as_array) {
        let f: Vec<f32> = f.iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect();
        ensure!(f.len() == 2 && f.iter().all(|x| (0.0..=10_000.0).contains(x)), "feather is [inside, outside] in px@1080");
        for st in &mut s.states {
            let VState { points, .. } = st;
            points.iter_mut().for_each(|p| p.feather = [f[0], f[1]])
        }
    }
    Ok(())
}
fn macro_save(app: &App, a: &Args) -> Result<Out> {
    let id = comp_id(app, a)?;
    of_this(a, id)?;
    let p = app.project();
    let c = p.comp(id).context("composition")?;
    let name = a.need("name")?;
    ensure!(!name.is_empty() && !name.contains(['/', ':']) && !name.starts_with('.') && name.len() < 120, "'{name}' cannot be the name of a file");
    let mut g = match node_id(a, "node")? {
        Some(n) => {
            let n = c.find(n).with_context(|| format!("there is no node {n}"))?;
            let inner = n.inner.as_ref().with_context(|| format!("{} is not a group: group the nodes first", n.title()))?;
            // the values of this instance become those of the macro
            inner.with_published(&n.params).unwrap_or_else(|| Comp::clone(inner))
        }
        None => Comp::clone(c),
    };
    (g.id, g.bin, g.name) = (0, 0, name.into());
    let graph = pn_model::older_numbers::Apart::of(&p).comps([&g]).write(|| serde_json::to_value(&g))?;
    let v = serde_json::to_string_pretty(&json!({"pounce": "macro", "version": MACRO_NUMBERS, "graph": graph}))?;
    let path = if a.get("path").is_some() {
        let path = crate::files::target(a, crate::files::MACRO)?;
        crate::files::put(app, a, &path, v.as_bytes())?;
        path
    } else {
        let path = macros().join(format!("{name}.pouncemacro"));
        ensure!(a.bool("overwrite") == Some(true) || !path.exists(), "the library has a macro '{name}'; overwrite=true replaces it");
        std::fs::create_dir_all(macros())?;
        write_own(&path, v.as_bytes(), Taken::said(a.bool("overwrite") == Some(true)))?;
        crate::makers::library_kept("Macros", v.as_bytes(), &[]);
        path
    };
    Ok(json!({"name": name, "path": path}).into())
}

// ------------------------------------------------------------------ links
/// The parameter an address means.
pub(super) fn slot(app: &App, seq: &Sequence, address: &str) -> Result<(links::Owner, String, Target)> {
    let (addr, param, _) = super::params::split_param(address);
    let param = param.with_context(|| format!("'{address}' names no parameter: write clip:12.opacity"))?;
    let t = resolve(app, seq, &addr)?;
    let o = match &t {
        Target::Clip(c) => links::Owner::Clip(*c),
        Target::Fx(f) => links::Owner::Fx(*f),
        Target::Title(c) | Target::Generator(c) => links::Owner::Own(*c),
        Target::Node(c, n) => links::Owner::Node(*c, *n),
        Target::CompNode(c, n) => links::Owner::Comp(*c, *n),
        _ => bail!("parameters of {addr} have no links: links are for clips, effects, titles, generators, grade nodes and compositions"),
    };
    Ok((o, param, t))
}
/// What `link op=list` is asked about: an object, or a parameter of it.
fn wanted(app: &App, seq: &Sequence, address: &str) -> Result<(Target, Option<String>)> {
    if let Ok(t) = resolve(app, seq, address) {
        return Ok((t, None));
    }
    let (_, param, t) = slot(app, seq, address)?;
    Ok((t, Some(param)))
}
/// An owner of parameters belongs to an object.
fn owns(seq: &Sequence, t: &Target, o: links::Owner) -> bool {
    use links::Owner as O;
    match (t, o) {
        (Target::Clip(c), O::Clip(x) | O::Own(x) | O::Node(x, _)) => *c == x,
        (Target::Clip(c), O::Fx(f)) => seq.clip(*c).is_some_and(|c| c.fx.iter().any(|x| x.id == f)),
        (Target::Title(c) | Target::Generator(c), O::Own(x)) => *c == x,
        (Target::Fx(f), O::Fx(x)) => *f == x,
        (Target::Node(c, n), O::Node(x, y)) => (*c, *n) == (x, y),
        (Target::Comp(c), O::Comp(x, _)) => *c == x,
        (Target::CompNode(c, n), O::Comp(x, y)) => (*c, *n) == (x, y),
        _ => false,
    }
}
/// Whose parameter a reference of `o` means.
fn who(w: pn_model::expr::Who, o: links::Owner, seq: &Sequence) -> Option<links::Owner> {
    use links::Owner as O;
    use pn_model::expr::Who;
    Some(match (w, o) {
        (Who::This, o) => o,
        (Who::OwnClip, O::Clip(c) | O::Own(c) | O::Node(c, _)) => O::Clip(c),
        (Who::OwnClip, O::Fx(f)) => O::Clip(seq.video.iter().flat_map(|t| &t.clips).find(|c| c.fx.iter().any(|x| x.id == f))?.id),
        (Who::OwnNode(n), O::Comp(c, _)) => O::Comp(c, n),
        (Who::Clip(c), _) => O::Clip(c),
        (Who::Fx(f), _) => O::Fx(f),
        (Who::Title(c) | Who::Generator(c), _) => O::Own(c),
        (Who::Node(c, n), _) => O::Node(c, n),
        (Who::Comp(c, n), _) => O::Comp(c, n),
        // (what is heard and played is no parameter)
        _ => return None,
    })
}
use super::formulas::shown;
/// The evaluator of an owner: compositions as their first user in the timeline shows them.
pub(super) fn eval<'a>(p: &'a Project, seq: &'a Sequence, o: links::Owner, at: Time) -> links::Eval<'a> {
    if let links::Owner::Comp(c, _) = o {
        let user = p.comp_users(c).into_iter().find(|u| u.0 == seq.id).and_then(|u| seq.clip(u.1));
        if let Some(clip) = user {
            let fx = if clip.kind == ClipKind::Comp && clip.comp == c { None } else { clip.fx.iter().find(|f| f.comp == c).map(|f| f.id) };
            return links::Eval::of_comp(p, seq, links::User::new(p, clip, fx, c, at));
        }
    }
    links::Eval::new(p, seq)
}
fn link(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a).unwrap_or_default();
    let p = app.project();
    let at = given_at(app, a, &seq)?.unwrap_or(app.playhead(&seq));
    match a.op() {
        "help" => {
            let (f, v) = pn_model::expr::words();
            Ok(json!({
                "references": ["@this.param (same object)", "@clip.param (the clip it is in)", "@comp/7.param (node 7 of the same composition)", "@clip:12.opacity", "@fx:88.radius", "@title:9.size", "@generator:9.color", "@node:12/3.exposure", "@comp:5/7.center"],
                "heard": "@clip, @clip:12, @A1 (kept as @track:7), @timeline with .level (0 to 1) .db .beat (seconds since the last one) .beats (how many so far) .bar (place in the bar, from 1): as loud as its clips are with their volume, fades and faders, before effects", "played": "@midi:4 with .velocity (0 to 1) .gate .note .since; keyframe(op=modifier, type=midi, file) reads a file",
                "modifiers": format!("value | shake(amount: 10, speed: 4) | audio(@A1, amount: 20): {}. keyframe(op=modifier) lists their arguments", pn_model::expr::MODS.iter().map(|m| m.id).collect::<Vec<_>>().join(", ")),
                "components": "@clip.position.x, value[1], (vec(1,2)).y", "operators": "+ - * / % ^  < <= > >= == !=  && || !  ?:  & (joins texts)", "functions": f, "variables": v,
                "examples": ["@clip:12.opacity * 0.5", "value + 10 * sin(time * 2 * pi)", "noise(time * 4, 7) * 20", "vec(0.5 + 0.2 * cos(time), 0.5)", "text(@comp/3.amount, 0, 1) & \" km\"", "100 - 60 * @A1.level", "at(@clip:12.position, time - 0.5)", "value | shake(5, 8, seed: 3) | beat(@timeline, 20)"],
                "rules": "Links have no circles. One number fits all components (scale and zoom: both directions). A broken link uses the own value of the parameter. at(x, seconds): x at another time of this clip. The same number in every render: noise and random have seeds, there is no clock."
            }).into())
        }
        "list" => {
            let mut out = vec![];
            let want = a.str("target").map(|t| wanted(app, &seq, t)).transpose()?;
            if let Some((t, Some(id))) = &want {
                let mut known = false;
                with_sets(&mut (*p).clone(), seq.id, t, |_, s| {
                    known |= s.def(id).is_some();
                    Ok(())
                })?;
                ensure!(known, "{} has no parameter '{id}'", a.str("target").unwrap_or(""))
            }
            for (sid, o, id, e) in links::all(&p) {
                let s = p.seq(sid).unwrap_or(&seq);
                let ev = eval(&p, s, o, at);
                let v = ev.value(o, &id, at);
                let refs: Vec<String> = e.refs().iter().map(|r| format!("{}.{}", r.who.address(), r.param)).collect();
                let address = format!("{}.{id}", o.address());
                if let Some((wt, wp)) = &want {
                    let mine = owns(&seq, wt, o) && wp.as_deref().is_none_or(|p| p == &*id);
                    let reads = e.refs().iter().any(|r| who(r.who, o, &seq).is_some_and(|w| owns(&seq, wt, w)) && wp.as_deref().is_none_or(|p| p == &*r.param));
                    if !mine && !reads {
                        continue;
                    }
                }
                let mut problems = ev.problems();
                problems.extend(e.error().map(str::to_string));
                let mut x = json!({"param": address, "expression": &*e.text, "reads": refs});
                match v {
                    Ok(v) => x["now"] = shown(&v),
                    Err(w) => problems.push(w),
                }
                if !problems.is_empty() {
                    x["problems"] = json!(problems)
                }
                out.push(x)
            }
            Ok(json!({"links": out}).into())
        }
        "check" | "set" => {
            let place = slot(app, &seq, a.need("target")?)?;
            let text = a.need("expression")?.to_string();
            Ok(super::formulas::put(app, c, a, &seq, &place, &text, "Link parameter", a.op() == "check")?.json().into())
        }
        _ => {
            let (o, param, t) = slot(app, &seq, a.need("target")?)?;
            let bake = a.bool("bake") == Some(true);
            let now = eval(&p, &seq, o, at).value(o, &param, at);
            let ((), info) = app.mutate(a, "Remove link", |p| {
                let mut done = false;
                with_sets(p, seq.id, &t, |ps, s| {
                    let Some(d) = s.def(&param) else { return Ok(()) };
                    if !ps.unlink(&param) {
                        return Ok(());
                    }
                    done = true;
                    match &now {
                        Ok(pn_model::expr::Val::Num(x, _)) if bake => ps.set(s, &param, std::array::from_fn(|c| if c < d.ty.comps() { x[c] as f32 } else { 0.0 }), None),
                        Ok(pn_model::expr::Val::Text(t)) if bake => {
                            ps.set_text(&param, t);
                            Ok(())
                        }
                        _ => Ok(()),
                    }
                })?;
                ensure!(done, "{}.{param} has no link", o.address());
                Ok(())
            })?;
            Ok(info.into())
        }
    }
}
