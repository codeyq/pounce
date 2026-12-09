//! Favourites 1 to 9 (`⇧1` to `⇧9`) and what applying a look means: one place for keys, cards, menus and drops.
use crate::objects::*;
use crate::session::Session;
use pn_base::Id;
use pn_ui::prelude::{Ui, tr};
use serde_json::{Value, json};

/// Prefix of saved grades among presets: "grade:/path/Night.pgrade".
pub const GRADE: &str = "grade:";
fn key(n: usize) -> String {
    format!("favourite/{n}")
}
/// What is kept under a number (1 to 9) in the project that is open.
pub fn get(ui: &Ui, s: &Session, n: usize) -> Option<Obj> {
    let t = ui.persist.get(&key(n))?;
    if let Some(x) = t.strip_prefix("still:") {
        let (uuid, id) = x.split_once('/')?;
        let id = id.parse::<Id>().ok()?;
        return (uuid == s.f.p.uuid && s.f.p.stills.iter().any(|x| x.id == id)).then_some(Obj::Still(id));
    }
    if let Some(x) = t.strip_prefix("lut:") {
        return Some(Obj::Lut(x.into()));
    }
    t.starts_with(GRADE).then(|| Obj::Preset(t.into()))
}
/// Keeps something under a number; nothing else keeps two numbers.
pub fn set(ui: &mut Ui, s: &Session, n: usize, o: Option<&Obj>) {
    let text = match o {
        Some(Obj::Still(i)) => format!("still:{}/{i}", s.f.p.uuid),
        Some(Obj::Lut(p)) => format!("lut:{p}"),
        Some(Obj::Preset(p)) if p.starts_with(GRADE) => p.to_string(),
        _ => {
            ui.persist.remove(&key(n));
            return;
        }
    };
    for k in 1..=9 {
        if ui.persist.get(&key(k)) == Some(text.as_str()) {
            ui.persist.remove(&key(k));
        }
    }
    ui.persist.set(&key(n), text);
}
/// Number of an object.
pub fn number(ui: &Ui, s: &Session, o: &Obj) -> Option<usize> {
    (1..=9).find(|n| get(ui, s, *n).as_ref() == Some(o))
}
/// Name of a still, LUT or saved grade.
pub fn name(s: &Session, o: &Obj) -> String {
    match o {
        Obj::Preset(p) => match p.strip_prefix(GRADE) {
            Some(f) => pn_base::file_stem(f).to_string(),
            None => s.name(o),
        },
        Obj::Lut(p) if p.starts_with("builtin:") || pn_engine::library::shelf().name(&format!("lut:{p}")).is_some() => crate::browser::colour::lut_name(p),
        o => s.name(o),
    }
}
/// The command that puts a look onto clips. Err = why it cannot.
pub fn apply(s: &Session, o: &Obj, clips: &[Id]) -> Result<(&'static str, Value), &'static str> {
    if matches!(o, Obj::Preset(p) if p.starts_with("own:")) {
        return crate::browser::apply::command(s, o, clips);
    }
    let v: Vec<Id> = clips.iter().copied().filter(|c| s.is_video(*c)).collect();
    if v.is_empty() {
        return Err(tr("reason.no_clip").text);
    }
    let c: Vec<String> = v.iter().map(|c| format!("clip:{c}")).collect();
    // photos of a group that is lit: it is the group's
    let photos: Vec<_> = v.iter().filter_map(|i| s.photo_of(*i)).collect();
    if photos.iter().any(|c| s.set_node(c).is_some()) && !photos.iter().any(|c| s.is_apart(c)) {
        let from = match o {
            Obj::Still(i) => Some(format!("still:{i}")),
            Obj::Preset(p) => p.strip_prefix(GRADE).map(String::from),
            _ => None,
        };
        if let Some(from) = from {
            return Ok(("photo", json!({"op": "paste", "from": from, "ids": c})));
        }
    }
    Ok(match o {
        Obj::Still(i) => ("still", json!({"op": "apply", "id": format!("still:{i}"), "clips": c})),
        Obj::Lut(p) => return Ok(crate::browser::apply::look(s, p, &v)),
        Obj::Preset(p) if p.starts_with(GRADE) => ("grade", json!({"op": "load", "clips": c, "path": &p[GRADE.len()..]})),
        Obj::Clip(i) => ("grade", json!({"op": "apply", "from": format!("clip:{i}"), "clips": c})),
        _ => return Err(tr("grade.not_a_look").text),
    })
}
/// The command that puts a look into a graph after a node: a LUT becomes the node's LUT, grades bring their nodes.
pub fn apply_to_node(s: &Session, o: &Obj, owner: Id, node: Id) -> Option<(&'static str, Value)> {
    let paste = |k: &str, v: Value| {
        let mut j = json!({"op": "paste", "clip": crate::desk::target::owner_address(s, owner), k: v});
        if node != 0 {
            j["after"] = json!(node);
        }
        ("grade_node", j)
    };
    Some(match o {
        Obj::Lut(p) => ("lut", json!({"op": "apply", "targets": [s.node_addr(owner, node)], "lut": &**p})),
        Obj::Still(i) => paste("still", json!(format!("still:{i}"))),
        Obj::Preset(p) if p.starts_with(GRADE) => paste("path", json!(&p[GRADE.len()..])),
        _ => return None,
    })
}
