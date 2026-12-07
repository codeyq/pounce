//! fx-face-age where the effect is added: the network that changes apparent ages (Pounce has none of its own and downloads none), and what is said when it is
//! first used on a clip.
use super::params::Target;
use super::*;
use pn_vision::nets::{self, For};

/// The effect.
pub(super) const KIND: &str = "face_age";
/// What is said where the effect is first used on a clip (the window says it in its own language).
pub const NOTICE: &str = "This changes how old real people look. Use it only with their consent, and do not pass the picture off as unchanged: the content credentials of a film say that a model changed the apparent age of faces.";
/// The network that the project takes with the effect (None: it has one already), and the others that there are.
pub(super) struct Taken {
    pub network: Option<Network>,
    pub others: Vec<String>,
}
/// Before the effect is added: what it will change faces with. Refused where this Mac has no network for it.
pub(super) fn network(app: &App) -> Result<Taken> {
    let mut there = nets::given_ids(For::FaceAge);
    there.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    ensure!(
        !there.is_empty(),
        "there is no network for the age of faces on this Mac, and Pounce has none of its own and downloads none: model(op=install, path=its package) brings one that somebody gave, then the effect can be added; nothing was added"
    );
    let ids = |skip: &str| there.iter().map(|p| p.manifest.id.clone()).filter(|i| i != skip).collect::<Vec<_>>();
    match app.project().networks.get(For::FaceAge.id()) {
        Some(n) => {
            if !there.iter().any(|p| p.manifest.sha256.eq_ignore_ascii_case(&n.sha256)) {
                value::warn(format!("the project uses the network {} for the age of faces, which is not on this Mac: faces keep their age until model(op=install, path=its package) brings it, or model(op=use, id={}) takes another", n.name, there[0].manifest.id))
            }
            Ok(Taken { network: None, others: vec![] })
        }
        None => {
            let m = &there[0].manifest;
            Ok(Taken { network: Some(Network { id: m.id.clone(), name: m.name.en.clone(), sha256: m.sha256.clone() }), others: ids(&m.id) })
        }
    }
}
/// None of these targets has the effect yet (the clips of pictures among them, and grade groups).
pub(super) fn first(p: &Project, sid: Id, targets: &[Target]) -> bool {
    let has = |l: &[Effect]| l.iter().any(|e| e.kind == KIND);
    targets.iter().any(|t| match t {
        Target::Clip(c) => p.seq(sid).and_then(|s| s.find(*c)).is_some_and(|(track, _, c)| track.kind == TrackKind::Video && !has(&c.fx)),
        Target::Group(g) => p.groups.iter().find(|x| x.id == *g).is_some_and(|g| !has(&g.fx)),
        _ => false,
    })
}
/// In the same step as the effect: the project takes the network; the answer says it, and the notice where the effect is new to a clip.
pub(super) fn taken(p: &mut Project, t: &Taken, first: bool, o: &mut Value) {
    if let Some(n) = &t.network {
        p.networks.insert(For::FaceAge.id().into(), n.clone());
        let mut said = json!({"uses": n.id, "name": n.name, "note": format!("the project uses {} for the age of faces from now on, in the same undo step as the effect", n.id)});
        if !t.others.is_empty() {
            said["others"] = json!(t.others);
            said["note"] = json!(format!("the project uses {} for the age of faces from now on, the first of those on this Mac by id, in the same undo step as the effect; model(op=use, id=...) takes another", n.id));
        }
        o["network"] = said
    }
    if first {
        o["notice"] = json!(NOTICE)
    }
}
