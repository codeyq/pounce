//! Presets of parts of a node (color-window-combine, color-hdr-wheels): its windows, its zones, its qualifier, whatever `copy_to` can name, kept for every
//! project; some come with Pounce. What is kept holds still: the values at the head, no tracks, no links, nothing of a clip.
use super::*;
use pn_model::edit as ed;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NodePreset {
    pub name: String,
    /// Parts of a node, as `copy_to` names them.
    pub params: Vec<String>,
    pub node: Node,
    /// Size of the timeline that it was kept from.
    pub frame: (u32, u32),
    /// Comes with Pounce, under this id.
    #[serde(skip)]
    pub delivered: Option<(&'static str, &'static str)>,
}
fn file() -> std::path::PathBuf {
    support_dir().join("NodePresets.json")
}
fn own() -> Result<Vec<NodePreset>> {
    match std::fs::read(file()) {
        Ok(b) => serde_json::from_slice(&b).with_context(|| format!("{} cannot be read", file().display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.into()),
    }
}
static WRITING: Mutex<()> = Mutex::new(());
fn keep<R>(f: impl FnOnce(&mut Vec<NodePreset>) -> Result<R>) -> Result<R> {
    let _one = WRITING.lock();
    let mut v = own()?;
    let r = f(&mut v)?;
    write_atomic(&file(), serde_json::to_string_pretty(&v)?.as_bytes())?;
    Ok(r)
}
/// Those that come with Pounce: (id, Chinese name, part, what it sets).
fn delivered() -> Vec<NodePreset> {
    let window = |id: &'static str, zh: &'static str, kind: WindowType, invert: bool, v: Value| {
        let mut w = Window { id: 1, kind, invert, name: id.into(), ..Default::default() };
        for (k, x) in v.as_object().into_iter().flatten() {
            let _ = w.params.set_json(schemas::window(), k, x, None);
        }
        NodePreset { name: id.into(), params: vec!["windows".into()], node: Node { windows: vec![w], ..Default::default() }, frame: (1920, 1080), delivered: Some((id, zh)) }
    };
    let zones = |id: &'static str, zh: &'static str, dark: [f32; 4], light: [f32; 3]| {
        let mut n = Node::default();
        let s = schemas::node();
        let _ = n.params.set(s, "hdr_ranges", dark, None);
        let _ = n.params.set(s, "hdr_ranges2", [light[0], light[1], light[2], 0.0], None);
        NodePreset { name: id.into(), params: vec!["hdr_ranges".into(), "hdr_ranges2".into()], node: n, frame: (1920, 1080), delivered: Some((id, zh)) }
    };
    vec![
        window("Vignette", "暗角", WindowType::Circle, true, json!({"size": [0.55, 0.55], "softness": [0.45, 0.25, 0.0, 0.0]})),
        window("Centre", "中心", WindowType::Circle, false, json!({"size": [0.25, 0.35], "softness": [0.2, 0.2, 0.0, 0.0]})),
        window("Top half", "上半部", WindowType::Linear, false, json!({"center": [0.5, 0.25], "size": [0.6, 0.25], "softness": [0.0, 0.0, 0.0, 0.25]})),
        window("Bottom half", "下半部", WindowType::Linear, false, json!({"center": [0.5, 0.75], "size": [0.6, 0.25], "softness": [0.0, 0.0, 0.25, 0.0]})),
        window("Left half", "左半部", WindowType::Linear, false, json!({"center": [0.25, 0.5], "size": [0.25, 0.6], "softness": [0.0, 0.25, 0.0, 0.0]})),
        window("Right half", "右半部", WindowType::Linear, false, json!({"center": [0.75, 0.5], "size": [0.25, 0.6], "softness": [0.25, 0.0, 0.0, 0.0]})),
        zones("Zones for HDR", "HDR 分区", [-6.0, -3.0, 0.0, 0.75], [0.0, 2.5, 5.0]),
        zones("Zones for SDR", "SDR 分区", [-3.0, -1.5, 0.0, 0.5], [0.0, 1.0, 2.0]),
        zones("Wide zones", "宽分区", [-4.0, -1.5, 1.0, 1.5], [-1.0, 1.5, 4.0]),
        zones("Narrow zones", "窄分区", [-4.0, -1.5, 1.0, 0.25], [-1.0, 1.5, 4.0]),
    ]
}
/// All of them, those of one's own first.
pub fn node_presets() -> Vec<NodePreset> {
    own().unwrap_or_default().into_iter().chain(delivered()).collect()
}
fn called(name: &str) -> Result<NodePreset> {
    let all: Vec<NodePreset> = own()?.into_iter().chain(delivered()).collect();
    let zh = |p: &NodePreset| p.delivered.is_some_and(|d| d.1 == name);
    all.iter().find(|p| sys::same_name(&p.name, name) || zh(p)).cloned().with_context(|| format!("there is no preset '{name}'. Presets: {}", all.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(", ")))
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    match a.op() {
        "presets" => {
            let one = |p: &NodePreset| {
                // (what the file keeps, in the numbers that are spoken)
                let mut v = p.node.params.to_view(p.node.schema(), None);
                pn_model::spoken::show_view(p.node.schema().id, &mut v);
                json!({"name": p.name, "params": p.params, "delivered": p.delivered.is_some(), "windows": p.node.windows.len(), "values": v})
            };
            return Ok(json!({"presets": own()?.iter().chain(&delivered()).map(one).collect::<Vec<_>>()}).into());
        }
        "preset_remove" => {
            let name = a.need("name")?;
            ensure!(!delivered().iter().any(|p| sys::same_name(&p.name, name)), "'{name}' comes with Pounce and stays");
            keep(|v| {
                let n = v.len();
                v.retain(|p| !sys::same_name(&p.name, name));
                ensure!(v.len() < n, "there is no preset '{name}' of your own");
                Ok(())
            })?;
            return Ok(json!({"removed": name}).into());
        }
        _ => {}
    }
    let seq = app.seq(a)?;
    let sid = seq.id;
    let p0 = app.project();
    if a.op() == "preset_save" {
        let (owner, n) = super::color::graph_args(app, a, &seq)?;
        let n = n.context("node is required")?;
        let src = super::color::ed_node(&p0, &seq, owner, n).with_context(|| format!("no node {n}"))?;
        let name = a.need("name")?.trim().to_string();
        ensure!(!name.is_empty(), "a preset needs a name");
        ensure!(!delivered().iter().any(|p| sys::same_name(&p.name, &name)), "'{name}' comes with Pounce: give it another name");
        let params = if a.get("params").is_some() { a.strings("params") } else { vec!["windows".to_string()] };
        let parts = ed::NodeParts { keys: ed::KeyGroups::Without, ..super::color::node_parts(&params, &src)? };
        ensure!(!parts.windows || !src.windows.is_empty(), "node {n} has no windows to keep");
        ensure!(!parts.windows || src.windows.iter().all(|w| w.outline.is_none()), "a window of node {n} is the outline of a subject in its clip: a preset has none");
        let mut node = Node { kind: src.kind, fx: src.fx.clone(), ..Default::default() };
        let ids: Vec<Id> = (1..=src.windows.len() as Id).collect();
        ed::copy_to_node(&mut node, &ed::node_later(&src, Time(-super::color::origin_of(&seq, owner))), &parts, Time::ZERO, &ids)?;
        // (a link names things of its project)
        let bare = |p: &mut ParamSet| p.links().map(|l| l.0.to_string()).collect::<Vec<_>>().iter().for_each(|l| drop(p.unlink(l)));
        bare(&mut node.params);
        // (nor has it media)
        pn_model::mattes::set_matte(&mut node, None);
        node.windows.iter_mut().for_each(|w| bare(&mut w.params));
        let x = NodePreset { name: name.clone(), params, node, frame: (seq.width, seq.height), delivered: None };
        // (who made it, and the agents of the colour of the clip that it was made of)
        let of = seq.clip(owner).map(|c| crate::makers::agents_of(&c.by_ai, &["colour"])).unwrap_or_default();
        let made = crate::makers::entry(&x);
        let replaced = keep(|v| {
            let at = v.iter().position(|p| sys::same_name(&p.name, &name));
            ensure!(at.is_none() || a.bool("overwrite") == Some(true), "there is a preset '{name}' already: overwrite replaces it");
            match at {
                Some(i) => v[i] = x,
                None => v.push(x),
            }
            Ok(at.is_some())
        })?;
        crate::makers::library_kept("NodePresets.json", &made, &of);
        return Ok(json!({"name": name, "replaced": replaced}).into());
    }
    let x = called(a.need("name")?)?;
    // (what is made of a preset of the library is also of the agents who made it)
    if x.delivered.is_none() {
        crate::makers::library_used("NodePresets.json", &crate::makers::entry(&x));
    }
    let to = if a.get("targets").is_some() {
        super::color::node_targets(app, &seq, a)?
    } else {
        let (owner, n) = super::color::graph_args(app, a, &seq)?;
        vec![(owner, n.context("node is required (or targets: node addresses)")?)]
    };
    let mut fit = ed::grade_into(&Grade { nodes: vec![x.node.clone()], ..Default::default() }, x.frame, (seq.width, seq.height)).nodes.pop().unwrap_or_default();
    if seq.album {
        ed::as_in_07(&mut fit)?
    }
    let (_, info) = app.mutate(a, "Node preset", |p| {
        for (owner, n) in &to {
            let ids: Vec<Id> = fit.windows.iter().map(|_| p.new_id()).collect();
            let parts = ed::NodeParts { keys: ed::KeyGroups::With, ..super::color::node_parts(&x.params, &fit)? };
            ed::as_copies(|| ed::mutate_graph(p, sid, *owner, *n, |g| ed::copy_to_node(crate::there::node(g, *n)?, &fit, &parts, Time::ZERO, &ids)))?
        }
        Ok(())
    })?;
    Ok(with(info, json!({"name": x.name, "nodes": to.iter().map(|(o, n)| format!("node:{o}/{n}")).collect::<Vec<_>>()})).into())
}
