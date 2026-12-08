//! The networks that a project has chosen in place of Pounce's own (ai-models): what asks for which, and what is said where one is not on this Mac.
use crate::*;
use pn_vision::nets::{self, For};

/// The network that the project asks for.
pub(crate) fn of(p: &Project, f: For) -> Result<nets::Chosen> {
    nets::get(f, p.networks.get(f.id()).map(|n| &*n.sha256))
}
/// Pictures that were made with other networks are others. Empty: the project has Pounce's own, and none for the age of faces.
pub(crate) fn versions(p: &Project) -> Vec<u64> {
    let mut v: Vec<u64> = nets::OWN.into_iter().filter(|f| p.networks.contains_key(f.id())).map(|f| of(p, f).map_or(0, |n| n.version)).collect();
    // (where the one for the age of faces is not on this Mac, faces keep their age)
    if p.networks.contains_key(For::FaceAge.id()) {
        v.push(face_age(p).map_or(0, |n| n.version))
    }
    if let Some(n) = p.networks.get(For::Style.id()) {
        v.push(pn_vision::style::version(&n.sha256))
    }
    v
}
/// The network for the age of faces that the project uses, as it is on this Mac; why there is none, with what helps. Pounce has none of its own.
pub(crate) fn face_age(p: &Project) -> Result<std::sync::Arc<pn_vision::face_age::Net>, String> {
    let Some(n) = p.networks.get(For::FaceAge.id()) else {
        return Err("the project uses no network for the age of faces, so faces keep their age: model(op=install, path=its package) brings one to this Mac, model(op=use, id=its id) uses it; Pounce has none of its own and downloads none".into());
    };
    pn_vision::face_age::of(&n.sha256).map_err(|why| format!("the network {} for the age of faces cannot be used ({why}), so faces keep their age: model(op=install, path=its package) brings it to this Mac", n.name))
}
/// The style that the project uses, as it is on this Mac; why there is none, with what helps. Pounce has none of its own.
pub(crate) fn style(p: &Project) -> Result<std::sync::Arc<pn_vision::style::Style>, String> {
    let Some(n) = p.networks.get(For::Style.id()) else {
        return Err("the project uses no model for style transfer, so the picture is as it was: model(op=install, path=a .mlmodel file) brings one to this Mac, model(op=use, id=its id) uses it; Pounce has none of its own and downloads none".into());
    };
    pn_vision::style::of(&n.sha256).map_err(|why| format!("the model {} for style transfer cannot be used ({why}), so the picture is as it was: model(op=install, path=its file) brings it to this Mac", n.name))
}
/// Why another network stands for the one that was chosen, and what to do about it.
pub fn instead(p: &Project, f: For) -> Option<String> {
    if f == For::FaceAge {
        return face_age(p).err();
    }
    if f == For::Style {
        return style(p).err();
    }
    let n = p.networks.get(f.id()).filter(|_| f.has_own())?;
    let why = of(p, f).ok()?.instead?;
    Some(format!("the network {} cannot be used ({why}): Pounce's own stands in for it. model(op=install, path=its package) brings it to this Mac, model(op=use, id={}) leaves it", n.name, nets::own_id(f)))
}
/// What an effect (or the node of a composition of its name) asks a network for.
pub fn by_effect(kind: &str, p: &ParamSet) -> Option<For> {
    (kind.trim_start_matches("fx.") == "detail_recovery" && !p.is_default("method")).then_some(For::Detail)
}
/// The same, also of purposes that Pounce has no network of its own for (the age of faces).
pub fn asked(kind: &str, p: &ParamSet) -> Option<For> {
    if kind.trim_start_matches("fx.") == "face_age" {
        return Some(For::FaceAge);
    }
    if kind.trim_start_matches("fx.") == "style_transfer" {
        return Some(For::Style);
    }
    by_effect(kind, p)
}
/// The same of a node of a grade.
pub fn by_node(n: &Node) -> Option<For> {
    if n.params.is_default("nr_net") { by_effect(&n.fx, &n.params) } else { Some(For::FilmNoise) }
}
/// Said once of a picture, whether what the network makes of it is made now or was kept.
pub(crate) fn told(p: &Project, asks: impl IntoIterator<Item = Option<For>>, info: &mut RenderInfo) {
    if p.networks.is_empty() {
        return;
    }
    for f in asks.into_iter().flatten() {
        if let Some(w) = instead(p, f).filter(|w| !info.warnings.contains(w)) {
            info.warn("network", w)
        }
    }
}
