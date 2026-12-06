//! The networks that a project has chosen in place of Pounce's own (ai-models): what asks for which, and what is said where one is not on this Mac.
use crate::*;
use pn_vision::nets::{self, For};

/// The network that the project asks for.
pub(crate) fn of(p: &Project, f: For) -> Result<nets::Chosen> {
    nets::get(f, p.networks.get(f.id()).map(|n| &*n.sha256))
}
/// Pictures that were made with other networks are others. Empty: the project has Pounce's own.
pub(crate) fn versions(p: &Project) -> Vec<u64> {
    nets::FOR.into_iter().filter(|f| p.networks.contains_key(f.id())).map(|f| of(p, f).map_or(0, |n| n.version)).collect()
}
/// Why another network stands for the one that was chosen, and what to do about it.
pub fn instead(p: &Project, f: For) -> Option<String> {
    let n = p.networks.get(f.id())?;
    let why = of(p, f).ok()?.instead?;
    Some(format!("the network {} cannot be used ({why}): Pounce's own stands in for it. model(op=install, path=its package) brings it to this Mac, model(op=use, id={}) leaves it", n.name, nets::own_id(f)))
}
/// What an effect (or the node of a composition of its name) asks a network for.
pub fn by_effect(kind: &str, p: &ParamSet) -> Option<For> {
    (kind.trim_start_matches("fx.") == "detail_recovery" && !p.is_default("method")).then_some(For::Detail)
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
