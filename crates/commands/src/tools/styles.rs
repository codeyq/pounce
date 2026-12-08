//! Style transfer where the effect is added (fx-artistic): the model that the project uses for it. Pounce has none of its own and downloads none.
use super::*;
use pn_vision::nets::{self, For};

/// The effect.
pub(super) const KIND: &str = "style_transfer";
/// Before the effect is added: the model that the project takes with it (None: it has one already), and the others that there are. Refused where this Mac has none.
pub(super) fn model(app: &App) -> Result<(Option<Network>, Vec<String>)> {
    let mut there = nets::given_ids(For::Style);
    there.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    if app.project().networks.contains_key(For::Style.id()) {
        return Ok((None, vec![]));
    }
    let Some(first) = there.first() else {
        bail!("there is no model for style transfer on this Mac, and Pounce has none of its own and downloads none: model(op=install, path=a .mlmodel file that makes a picture of a picture) brings one; nothing was added")
    };
    let m = &first.manifest;
    Ok((Some(Network { id: m.id.clone(), name: m.name.en.clone(), sha256: m.sha256.clone() }), there[1..].iter().map(|p| p.manifest.id.clone()).collect()))
}
/// In the same step as the effect: the project takes the model, and the answer says it.
pub(super) fn taken(p: &mut Project, (n, others): &(Option<Network>, Vec<String>), o: &mut Value) {
    let Some(n) = n else { return };
    p.networks.insert(For::Style.id().into(), n.clone());
    o["network"] = json!({"uses": n.id, "name": n.name, "note": "the project uses it for style transfer from now on, in the same undo step as the effect; model(op=use, id=...) takes another"});
    if !others.is_empty() {
        o["network"]["others"] = json!(others)
    }
}
