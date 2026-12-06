//! Things in space in the graph of a composition: what is added stands in the scene at once, files are brought in, cameras are tracked and handed on.
use crate::session::Session;
use pn_model::comp::{Comp, CompNode};
use pn_model::comp_kinds::{self, Kind, MAX_PORTS, PortType};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::path::PathBuf;

type Id = pn_base::Id;
pub const STRINGS: &[Entry] = &[
    ("space.model", "Model from a file…", "从文件导入模型…"),
    ("space.solve", "Track the camera of the footage", "从素材求解摄像机"),
    ("space.export", "Save camera…", "存储摄像机…"),
    ("space.solved", "Camera tracked: {error} px off in the mean, field of view {fov}°", "摄像机求解完成：平均误差 {error} 像素，视角 {fov}°"),
    ("space.exported", "Camera written to {name}", "摄像机已写入 {name}"),
    ("space.variants", "Variants", "变体"),
    ("space.export_scene", "Save scene…", "存储场景…"),
    ("space.scene_exported", "Scene written to {name}", "场景已写入 {name}"),
];
/// Answers of system panels that are waited for.
#[derive(Default)]
pub struct Asked {
    open: Option<(Ticket<Vec<PathBuf>>, Id, Id, Option<[f32; 2]>)>,
    save: Option<(Ticket<Option<PathBuf>>, Id, Id)>,
    scene: Option<(Ticket<Option<PathBuf>>, Id, Id)>,
}
/// Operations behind the one that adds a node of space, so that it stands in what is drawn. `chosen`: the node that is chosen.
pub fn join(g: &Comp, k: &Kind, chosen: Option<Id>, base: &Value) -> Vec<Value> {
    let op = |v: Value| {
        let mut a = base.clone();
        if let (Some(a), Some(v)) = (a.as_object_mut(), v.as_object()) {
            v.iter().for_each(|(k, x)| {
                a.insert(k.clone(), x.clone());
            })
        }
        json!({"tool": "comp", "args": a})
    };
    let wire = |from: Value, to: Value, port: usize| op(json!({"op": "connect", "from": from, "to": to, "port": port}));
    let node = |id: Id| g.node(id);
    if k.out == PortType::Material {
        // onto the thing that is chosen
        let to = chosen.and_then(node).and_then(|n| Some((n.id, n.info()?.ports.iter().position(|p| p.ty == PortType::Material)?)));
        return to.map(|(id, port)| wire(json!("$0.node"), json!(id), port)).into_iter().collect();
    }
    if k.out != PortType::Scene || k.ports.iter().any(|p| p.ty == PortType::Scene) {
        return vec![];
    }
    let mut out = vec![];
    match g.nodes.iter().find(|n| n.kind == "3d.render") {
        None => {
            // drawn over what is shown
            let below = chosen.and_then(node).filter(|n| n.out() == PortType::Image).map(|n| n.id).or((g.output != 0).then_some(g.output));
            let mut a = json!({"op": "add", "kind": "3d.render"});
            if let Some(b) = below.filter(|b| node(*b).is_some_and(|n| n.out() == PortType::Image)) {
                a["after"] = json!(b)
            }
            out.push(op(a));
            out.push(wire(json!("$0.node"), json!("$1.node"), 0))
        }
        Some(r) => {
            let had = r.input(0);
            match node(had) {
                None => out.push(wire(json!("$0.node"), json!(r.id), 0)),
                Some(m) if m.kind == "3d.merge" && (0..MAX_PORTS).any(|i| m.input(i) == 0) => {
                    let free = (0..MAX_PORTS).find(|i| m.input(*i) == 0).unwrap_or(0);
                    out.push(wire(json!("$0.node"), json!(m.id), free))
                }
                Some(m) => {
                    out.push(op(json!({"op": "add", "kind": "3d.merge"})));
                    out.push(wire(json!(m.id), json!("$1.node"), 0));
                    out.push(wire(json!("$0.node"), json!("$1.node"), 1));
                    out.push(wire(json!("$1.node"), json!(r.id), 0))
                }
            }
        }
    }
    out
}
/// Items of the menu of a node.
pub fn items(n: &CompNode, m: Menu) -> Menu {
    let scene = |m: Menu| m.item("space.export_scene", tr("space.export_scene").text);
    match n.kind.as_str() {
        "3d.camera" => m.sep().item("space.solve", tr("space.solve").text).item("space.export", tr("space.export").text),
        "3d.model" => {
            let mut m = m.sep();
            // the sets of variants of its file, each with its choices; the one that is drawn is ticked
            let sets = variants(n);
            if !sets.is_empty() {
                let mut v = Menu::new();
                let alone = sets.iter().filter(|x| sets.iter().filter(|y| y.set == x.set).count() > 1).count() == 0;
                for (i, x) in sets.iter().enumerate() {
                    let mut sub = Menu::new();
                    for (j, c) in x.choices.iter().enumerate() {
                        sub = sub.item(&format!("variant.{i}.{j}"), c).checked(x.chosen.as_deref() == Some(c.as_str()))
                    }
                    let name = if alone { x.set.clone() } else { format!("{} {}", x.prim, x.set) };
                    v = v.sub(format!("{name}##variant{i}"), sub)
                }
                m = m.sub(format!("{}##variants", tr("space.variants").text), v)
            }
            scene(m.item("space.export", tr("space.export").text))
        }
        "3d.render" => scene(m.sep().item("space.export", tr("space.export").text)),
        _ if comp_kinds::kind(&n.kind).is_some_and(|k| k.out == PortType::Scene) => scene(m.sep()),
        _ => m,
    }
}
/// Sets of variants of the file of a model, as it is drawn.
fn variants(n: &CompNode) -> Vec<pn_three::read::Variants> {
    let path = n.params.text("path");
    if path.is_empty() {
        return vec![];
    }
    pn_render::three::assets::load_chosen(std::path::Path::new(path), n.params.text("variants")).map_or(vec![], |l| l.asset.variants.clone())
}
/// A variant of a menu (`variant.<set>.<choice>`): what is chosen of the file of the node.
fn variant_args(comp: Id, n: &CompNode, key: &str) -> Option<(String, Value)> {
    let mut k = key.strip_prefix("variant.")?.split('.');
    let (i, j): (usize, usize) = (k.next()?.parse().ok()?, k.next()?.parse().ok()?);
    let sets = variants(n);
    let x = sets.get(i)?;
    let c = x.choices.get(j)?;
    Some((format!("{} {c}", x.set), json!({"op": "variants", "comp": comp, "node": n.id, "set": x.set, "choice": c, "prim": x.prim})))
}
/// A variant that is lit in the menu: it is seen in the viewer (G-81). False: it is none.
pub fn lit(ui: &mut Ui, s: &mut Session, comp: Id, n: &CompNode, key: &str) -> bool {
    let Some((name, args)) = variant_args(comp, n, key) else { return false };
    s.hover_preview(ui, &name, key, "comp", args);
    true
}
impl Asked {
    /// The file of a model that is added.
    pub fn model(&mut self, ui: &mut Ui, comp: Id, group: Id, pos: Option<[f32; 2]>) {
        let t = ui.plat.open_panel(OpenPanel::file().types(pn_three::read::ENDINGS).title(tr("space.model").text.trim_end_matches('…')));
        self.open = Some((t, comp, group, pos))
    }
    /// A choice of the menu of a node; false: it is none of these.
    pub fn choice(&mut self, ui: &mut Ui, s: &mut Session, comp: Id, n: &CompNode, x: &str) -> bool {
        match x {
            "space.solve" => {
                let name = tr("space.solve").text;
                let args = json!({"op": "camera", "target": format!("comp:{comp}/{}", n.id), "label": format!("{name} · {}", n.title())});
                crate::verbs::grade::background(s, ui, name, "track", "motion_track", args, |o| {
                    let num = |k: &str| o[k].as_f64().map_or(String::new(), |v| num!("{v:.2}"));
                    Some(trf("space.solved", &[("error", &num("error_px")), ("fov", &num("fov"))]))
                })
            }
            x if x.starts_with("variant.") => {
                if let Some((_, args)) = variant_args(comp, n, x) {
                    s.run(ui, "comp", args);
                }
            }
            "space.export_scene" => {
                let p = SavePanel { title: tr("space.export_scene").text.trim_end_matches('…').into(), name: format!("{}.usda", n.title().replace(['/', ':'], " ")), extensions: vec!["usda".into()], ..Default::default() };
                self.scene = Some((ui.plat.save_panel(p), comp, n.id))
            }
            "space.export" => {
                let p = SavePanel { title: tr("space.export").text.trim_end_matches('…').into(), name: format!("{}.usda", n.title().replace(['/', ':'], " ")), extensions: vec!["usda".into(), "gltf".into()], ..Default::default() };
                self.save = Some((ui.plat.save_panel(p), comp, n.id))
            }
            _ => return false,
        }
        true
    }
    /// Once per pass.
    pub fn frame(&mut self, ui: &mut Ui, s: &mut Session) -> Option<Id> {
        let mut made = None;
        if let Some(v) = self.open.as_ref().and_then(|t| t.0.poll()) {
            let (_, comp, group, pos) = self.open.take()?;
            for f in v {
                // (its label is that of the node: the name of the file)
                let mut a = json!({"op": "import_3d", "comp": comp, "path": f});
                if group != 0 {
                    a["group"] = json!(group)
                }
                if let Some(p) = pos {
                    a["pos"] = json!(p)
                }
                if let Some(o) = s.run(ui, "comp", a) {
                    made = o.json["node"].as_str().and_then(|n| n.rsplit('/').next()?.parse().ok())
                }
            }
        }
        if let Some(v) = self.save.as_ref().and_then(|t| t.0.poll()) {
            let (_, comp, node) = self.save.take()?;
            if let Some(f) = v
                // (the panel asked whether an existing file is replaced)
                && s.run(ui, "comp", json!({"op": "export_camera", "comp": comp, "node": node, "path": f, "overwrite": true})).is_some()
            {
                let n = pn_base::file_name(&f.to_string_lossy()).to_string();
                s.toast(ui, Toast::new(ToastKind::Ok, trf("space.exported", &[("name", &n)])))
            }
        }
        if let Some(v) = self.scene.as_ref().and_then(|t| t.0.poll()) {
            let (_, comp, node) = self.scene.take()?;
            if let Some(f) = v
                && s.run(ui, "comp", json!({"op": "export_3d", "comp": comp, "node": node, "path": f, "overwrite": true})).is_some()
            {
                let n = pn_base::file_name(&f.to_string_lossy()).to_string();
                s.toast(ui, Toast::new(ToastKind::Ok, trf("space.scene_exported", &[("name", &n)])))
            }
        }
        made
    }
}
/// What is drawn by itself when it is looked at (a thing, a material) has a picture; see `comp/space.rs` of the renderer.
pub fn has_picture(n: &CompNode) -> bool {
    comp_kinds::kind(&n.kind).is_some_and(|k| matches!(k.out, PortType::Scene | PortType::Material))
}
