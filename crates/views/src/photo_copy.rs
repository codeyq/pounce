//! Settings of photos on their way to others, under the keys that clips have: ⌥⌘V with boxes for what goes along, `;` those of the photo before, ⌘D a second one.
use crate::objects::Obj;
use crate::photo_grid;
use crate::session::Session;
use pn_model::{ClipRef, Sequence};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("copy.light", "Light", "光线"),
    ("copy.color", "Colour", "颜色"),
    ("copy.detail", "Detail", "细节"),
    ("copy.effects", "Effects", "效果"),
    ("copy.lens", "Lens", "镜头"),
    ("copy.masks", "Masks", "蒙版"),
    ("copy.frame", "Frame", "构图"),
    ("copy.repair", "Repair", "修复"),
    ("copy.there", "Already in this album. To paste its settings: {key}", "照片已在此相册中。粘贴它的设置：{key}"),
    ("copy.none_before", "There is no photo before it", "前面没有照片"),
];
/// The groups of settings of `photo op=paste`, what they are called, and whether they go along at first.
pub const PARTS: [(&str, &str, bool); 8] = [
    ("light", "copy.light", true),
    ("color", "copy.color", true),
    ("detail", "copy.detail", true),
    ("effects", "copy.effects", true),
    ("lens", "copy.lens", true),
    ("masks", "copy.masks", true),
    ("frame", "copy.frame", false),
    ("repair", "copy.repair", false),
];
fn addrs(v: &[ClipRef]) -> Vec<String> {
    v.iter().map(|c| format!("clip:{}", c.id)).collect()
}
fn who(v: &[ClipRef]) -> String {
    if v.len() == 1 { v[0].name.clone() } else { trf("grid.photos", &[("n", &v.len().to_string())]) }
}
/// The call that puts groups of settings onto photos, or takes them back: of their sets, unless "This photo" is lit.
pub fn call(photos: &[String], what: &[&str], remove: bool, alone: bool, label: &str) -> Value {
    json!({"op": if remove { "reset" } else { "paste" }, "ids": photos, "what": what, "alone": alone, "label": label.replace('…', "")})
}
/// The photo whose settings `;` puts onto the chosen ones: the `n`th before the first of them, in the order that is shown, of another set (photos of one set have
/// the same already). None: there is none. Of an album only.
pub fn before(s: &Session, ui: &mut Ui, n: usize) -> Option<ClipRef> {
    let v = photo_grid::meant(s);
    let q = s.seq().filter(|q| q.album)?;
    let shown = photo_grid::view(ui).clone();
    let all: Vec<ClipRef> = photo_grid::list(&s.f.p, q, &shown).0.into_iter().filter_map(|f| f.clip).collect();
    let at = all.iter().position(|c| v.iter().any(|x| x.id == c.id))?;
    let first = &all[at];
    let other = |c: &&ClipRef| first.group == 0 || c.group != first.group;
    all[..at].iter().rev().filter(other).nth(n.max(1) - 1).cloned()
}
/// Whether there is one, for the menu: found again when the photos, the choice or what is shown changed.
pub fn has_before(s: &Session, ui: &mut Ui, n: usize) -> bool {
    #[derive(Default)]
    struct Known(Option<(u64, u64, Vec<Obj>, photo_grid::View, [bool; 2])>);
    let key = (s.app.engine.doc.revision(), s.seq().map_or(0, |q| q.id), s.sel.to_vec(), photo_grid::view(ui).clone());
    let k = ui.state::<Known>(Id::new("photo.copy.before"));
    if let Some(x) = k.0.as_ref().filter(|x| (x.0, x.1, &x.2, &x.3) == (key.0, key.1, &key.2, &key.3)) {
        return x.4[n.clamp(1, 2) - 1];
    }
    let found = [before(s, ui, 1).is_some(), before(s, ui, 2).is_some()];
    ui.state::<Known>(Id::new("photo.copy.before")).0 = Some((key.0, key.1, key.2, key.3, found));
    found[n.clamp(1, 2) - 1]
}
/// Settings of the photo before, in the order that is shown, onto all that are chosen.
pub fn from_before(s: &mut Session, ui: &mut Ui, n: usize) -> bool {
    let v = photo_grid::meant(s);
    if !s.seq().is_some_and(|q| q.album) || v.is_empty() {
        return false;
    }
    match before(s, ui, n) {
        Some(from) => {
            let label = format!("{} · {} → {}", ui.cmds.label("grade.fromPrev"), from.name, who(&v));
            s.run(ui, "photo", json!({"op": "paste", "from": format!("clip:{}", from.id), "ids": addrs(&v), "alone": crate::photo_desk::alone(s), "label": label}));
        }
        None => ui.set_hint(tr("copy.none_before").text),
    }
    true
}
/// Settings of one photo for those that are chosen.
pub fn take(s: &mut Session, ui: &mut Ui, from: &ClipRef) {
    let v: Vec<ClipRef> = photo_grid::meant(s).into_iter().filter(|c| c.id != from.id).collect();
    if v.is_empty() {
        return ui.set_hint(tr("shots.own_grade").text);
    }
    let label = trf("shots.grade_of", &[("name", &from.name), ("who", &who(&v))]);
    s.run(ui, "photo", json!({"op": "paste", "from": format!("clip:{}", from.id), "ids": addrs(&v), "alone": crate::photo_desk::alone(s), "label": label}));
}
/// Copied photos come into an album, and are chosen then. One that is there already stays: whoever copied it for its settings is told how they are pasted.
pub fn put_in(s: &mut Session, ui: &mut Ui, q: &Sequence, copied: &Value, name: &str) {
    let media = copied["clips"].as_array().into_iter().flatten().filter_map(|c| c["clip"]["media"].as_u64());
    let ids: Vec<String> = media.filter(|m| s.f.p.media.get(m).is_some_and(|m| m.info.is_still())).map(|m| format!("media:{m}")).collect();
    if ids.is_empty() {
        return ui.set_hint(tr("here.film").text);
    }
    let has = |m: &String| q.video.iter().flat_map(|t| &t.clips).any(|c| *m == format!("media:{}", c.media));
    if ids.iter().all(has) {
        let key = ui.cmds.shortcut("object.pasteOnto").map_or_else(|| ui.cmds.label("object.pasteOnto"), |k| k.label());
        return ui.set_hint(&trf("copy.there", &[("key", &key)]));
    }
    let who = trf("grid.photos", &[("n", &ids.len().to_string())]);
    if let Some(o) = s.run(ui, "photo", json!({"op": "album", "album": format!("timeline:{}", q.id), "ids": ids, "apart": s.prefs.photo_apart, "plain": true, "label": format!("{name} · {who}")})) {
        let made: Vec<_> = o.json["added"].as_array().into_iter().flatten().filter_map(|x| pn_commands::id_of(&x["clip"])).collect();
        if let Some(c) = made.first() {
            s.reach(*c)
        }
        s.sel.set(made.into_iter().map(Obj::Clip))
    }
}
/// Second ones of photos; they are chosen then. False: what is open is no album.
pub fn double(s: &mut Session, ui: &mut Ui, q: &Sequence, clips: &[String], label: &str) -> bool {
    if !q.album {
        return false;
    }
    if let Some(o) = s.run(ui, "photo", json!({"op": "duplicate", "ids": clips, "label": label})) {
        let made: Vec<_> = o.json["photos"].as_array().into_iter().flatten().filter_map(|x| pn_commands::id_of(&x["clip"])).collect();
        if let Some(c) = made.first() {
            s.reach(*c)
        }
        s.sel.set(made.into_iter().map(Obj::Clip))
    }
    true
}
#[cfg(test)]
mod tests {
    /// The boxes are the groups that the command knows, and what is checked at first is what it takes without being told.
    #[test]
    fn boxes_are_groups() {
        let all: Vec<&str> = super::PARTS.iter().map(|p| p.0).collect();
        assert_eq!(all, pn_commands::tools::photo_copy::PARTS);
        assert!(super::PARTS.iter().enumerate().all(|(i, p)| p.2 == (i < 6)));
    }
}
