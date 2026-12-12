//! The menu of a photo, wherever it stands: what is done to photos, in their words (docs/design/photo-page.md, 4.4). An album is a timeline, so a photo is a clip there;
//! nothing of film is offered for it.
use crate::objects::Obj;
use crate::photo_grid;
use crate::session::Session;
use pn_model::{Clip, ClipRef};
use pn_ui::i18n::{Entry, tr, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("shot.photo", "Photo", "照片"),
    ("shot.no_stars", "Not rated", "未评分"),
    ("shot.some", "Reset some settings…", "重置部分设置…"),
    ("shot.before", "Settings of the photo before", "套用前一张的设置"),
    ("shot.paste", "Paste settings…", "粘贴设置…"),
    ("shot.join", "Make one group", "编为一个分组"),
    ("shot.leave", "Take out of the group", "移出分组"),
    ("shot.own", "Out of the group, as it looks now", "移出分组并保留现在的样子"),
    ("shot.group", "Group", "分组"),
    ("shot.make", "Merge, denoise, enlarge", "合并、降噪与放大"),
    ("shot.kept", "Versions and looks", "版本与风格"),
    ("shot.of_it", "Collage, ID photo, cutout", "拼图、证件照与抠图"),
    ("shot.paper", "Print and proof", "打印与校样"),
];
/// Commands that a photo has; what an agent is told of its menu as well.
pub const OF: &[&str] = &[
    "photo.camera",
    "photo.auto",
    "photo.denoise",
    "photo.enlarge",
    "photo.takeOver",
    "photo.merge",
    "photo.mergeHdr",
    "photo.mergePanorama",
    "photo.mergeHdrPanorama",
    "photo.mergeFocus",
    "photo.mergeNoise",
    "photo.mergeTrails",
    "photo.mergeLong",
    "photo.mergeEmpty",
    "photo.negative",
    "photo.export",
    "photo.film",
    "photo.print",
    "photo.collage",
    "photo.tiles",
    "photo.gallery",
    "photo.document",
    "photo.cutout",
    "photo.privacy",
    "viewer.proof",
    "viewer.gamut",
    "grade.auto",
    "grade.fromPrev",
    "grade.group",
    "grade.ungroup",
    "grade.collapse",
    "grade.save",
    "clip.removeAttributes",
    "version.new",
    "version.next",
    "version.prev",
    "media.show",
    "object.note",
    "flag.orange",
    "flag.apricot",
    "flag.yellow",
    "flag.lime",
    "flag.olive",
    "flag.green",
    "flag.teal",
    "flag.navy",
    "flag.blue",
    "flag.purple",
    "flag.violet",
    "flag.pink",
    "flag.tan",
    "flag.beige",
    "flag.brown",
    "flag.chocolate",
    "flag.clear",
];
impl Session {
    /// A clip of the open album.
    pub fn photo_of(&self, id: pn_base::Id) -> Option<&ClipRef> {
        self.seq().filter(|q| q.album)?.clip(id)
    }
    /// What an object is, as a word: the clips of an album are photos.
    pub fn noun(&self, o: &Obj) -> &'static str {
        match o {
            Obj::Clip(i) if self.photo_of(*i).is_some() => tr("shot.photo").text,
            Obj::Lut(_) | Obj::Still(_) if self.page == crate::session::Page::Photo => tr("photo.look").text,
            _ => o.kind().name(),
        }
    }
    /// "3 photos" in an album, else "3 clips".
    pub fn clips_said(&self, n: usize) -> String {
        if self.seq().is_some_and(|q| q.album) { crate::photo_parts::photos(n) } else { trf("tl.n_clips", &[("n", &n.to_string())]) }
    }
}
/// What is used most stands there; the rest is one step further, so that all of it fits on a small display.
pub fn items(s: &Session, c: &Clip) -> Menu {
    let name = |k: &'static str, id: &str| format!("{}##{id}", tr(k).text);
    let with = |mut m: Menu, more: Menu| {
        m.items.extend(more.items);
        m
    };
    let rating = s.f.p.media.get(&c.media).map_or(0, |m| m.rating);
    let stars = (1..=5).rev().fold(Menu::new(), |m, n| m.item(&format!("shot.star.{n}"), "★".repeat(n)).checked(rating == n as i8));
    let set = c.group != 0 && s.f.p.groups.iter().any(|g| g.id == c.group);
    // (as many as wanted: those of the photo, in all of its albums)
    let flags = OF.iter().filter(|x| x.starts_with("flag.") && **x != "flag.clear").fold(Menu::new(), |m, x| m.cmd(x)).sep().cmd("flag.clear");
    let mut m = Menu::new()
        .sub(name("grid.rate", "rate"), stars.sep().item("shot.star.0", tr("shot.no_stars").text))
        .sub(name("grid.colour", "label"), Menu::new().labels())
        .sub(name("menu.flags", "flags"), flags);
    // ------------------------------------------------ its settings
    let mut kept = Menu::new().cmds(&["version.new", "version.next", "version.prev"]);
    let v = pn_commands::tools::color::versions_of(&s.f.p, c);
    if v.len() > 1 {
        kept = kept.sep();
        for (k, v) in v.iter().enumerate() {
            kept = kept.item(&format!("version.{k}"), crate::gallery::version_name(&v.name, k)).checked(v.current)
        }
    }
    let kept = kept.sep().cmds(&["grade.save", "photo.takeOver"]);
    m = m
        .sep()
        .cmd("grade.auto")
        .named(tr("photo.tone").text)
        .cmd("photo.camera")
        .cmd("clip.removeAttributes")
        .named(tr("shot.some").text)
        .cmd("grade.fromPrev")
        .named(tr("shot.before").text)
        .sub(name("shot.kept", "versions"), kept);
    // ------------------------------------------------ what belongs together, and what is made of it
    m = m.sep();
    let mut group = Menu::new();
    if photo_grid::meant(s).len() > 1 {
        group = group.cmd("grade.group").named(tr("shot.join").text)
    }
    if set {
        group = group.cmd("grade.ungroup").named(tr("shot.leave").text).cmd("grade.collapse").named(tr("shot.own").text)
    }
    if !group.items.is_empty() {
        m = m.sub(name("shot.group", "group"), group)
    }
    m = m.sub(name("shot.make", "make"), crate::photo_merge::menu().sep().cmds(&["photo.denoise", "photo.enlarge"]));
    // ------------------------------------------------ where it goes
    let paper = with(Menu::new().cmd("photo.print").sep().section(tr("proof.name").text), crate::photo_proof::menu(s));
    let made = Menu::new().cmds(&["photo.collage", "photo.tiles", "photo.gallery", "photo.document", "photo.cutout", "photo.privacy"]).sep().cmd("photo.film");
    m.sep().cmd("photo.export").sub(name("shot.of_it", "of_it"), made).sub(name("shot.paper", "paper"), paper).cmds(&["media.show", "object.note"])
}
/// What was chosen of it, as far as it is no command and is not the same for clips.
pub fn choice(s: &mut Session, ui: &mut Ui, c: &ClipRef, choice: &str) -> bool {
    let v = photo_grid::meant(s);
    let v = if v.iter().any(|x| x.id == c.id) { v } else { vec![c.clone()] };
    if let Some(l) = choice.strip_prefix("label.") {
        photo_grid::tag(s, ui, &v, json!({"color": l}), &photo_grid::colour_name(l))
    } else if let Some(n) = choice.strip_prefix("shot.star.").and_then(|n| n.parse::<usize>().ok()) {
        photo_grid::tag(s, ui, &v, json!({"rating": n}), &photo_grid::stars_name(n))
    } else if crate::photo_proof::choose(s, ui, choice) {
        return true;
    } else {
        return false;
    }
    true
}
/// Photos as they came in: what makes camera RAW look like the picture of its camera stays. Of photos in a set all of them, unless "This photo" is lit.
pub fn reset(s: &mut Session, ui: &mut Ui, v: &[ClipRef], name: &str) {
    let ids: Vec<String> = v.iter().map(|c| format!("clip:{}", c.id)).collect();
    let (Some(first), alone) = (v.first(), crate::photo_desk::alone(s)) else { return };
    let who = if v.len() == 1 { first.name.clone() } else { crate::photo_parts::photos(v.len()) };
    s.run(ui, "photo", json!({"op": "reset", "ids": ids, "alone": alone, "label": format!("{name} · {who}")}));
}
