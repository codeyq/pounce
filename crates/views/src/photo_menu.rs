//! The menu of a photo, wherever it stands: what is done to photos, in their words (docs/design/photo-page.md, 4.4). An album is a timeline, so a photo is a clip there;
//! nothing of film is offered for it.
use crate::objects::{Kind, Obj};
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
    "photo.export",
    "photo.print",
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
    "go.reveal",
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
            _ => o.kind().name(),
        }
    }
    /// "3 photos" in an album, else "3 clips".
    pub fn clips_said(&self, n: usize) -> String {
        if self.seq().is_some_and(|q| q.album) { crate::photo_parts::photos(n) } else { trf("tl.n_clips", &[("n", &n.to_string())]) }
    }
}
pub fn items(s: &Session, c: &Clip) -> Menu {
    let name = |k: &'static str, id: &str| format!("{}##{id}", tr(k).text);
    let rating = s.f.p.media.get(&c.media).map_or(0, |m| m.rating);
    let stars = (1..=5).rev().fold(Menu::new(), |m, n| m.item(&format!("shot.star.{n}"), "★".repeat(n)).checked(rating == n as i8));
    let set = c.group != 0 && s.f.p.groups.iter().any(|g| g.id == c.group);
    // (as many as wanted: those of the photo, in all of its albums)
    let flags = OF.iter().filter(|x| x.starts_with("flag.") && **x != "flag.clear").fold(Menu::new(), |m, x| m.cmd(x)).sep().cmd("flag.clear");
    let mut m = Menu::new()
        .sub(name("grid.rate", "rate"), stars.sep().item("shot.star.0", tr("shot.no_stars").text))
        .sub(name("grid.colour", "label"), Menu::new().labels())
        .sub(name("menu.flags", "flags"), flags)
        .sep()
        .cmd("photo.camera")
        .cmd("clip.removeAttributes")
        .named(tr("shot.some").text)
        .cmd("grade.fromPrev")
        .named(tr("shot.before").text)
        .cmd("photo.takeOver")
        .cmd("grade.auto")
        .named(tr("photo.tone").text);
    // ------------------------------------------------ what belongs together
    m = m.sep();
    if photo_grid::meant(s).len() > 1 {
        m = m.cmd("grade.group").named(tr("shot.join").text)
    }
    if set {
        m = m.cmd("grade.ungroup").named(tr("shot.leave").text).cmd("grade.collapse").named(tr("shot.own").text)
    }
    m = m.sub(crate::photo_merge::sub().0, crate::photo_merge::menu()).cmds(&["photo.denoise", "photo.enlarge"]);
    // ------------------------------------------------ how it was, and where it goes
    let mut versions = Menu::new().cmds(&["version.new", "version.next", "version.prev"]);
    let v = pn_commands::tools::color::versions_of(&s.f.p, c);
    if v.len() > 1 {
        versions = versions.sep();
        for (k, v) in v.iter().enumerate() {
            versions = versions.item(&format!("version.{k}"), crate::gallery::version_name(&v.name, k)).checked(v.current)
        }
    }
    m = m.sep().sub(format!("{}##versions", Kind::Version.name()), versions).cmd("grade.save").sub(format!("{}##proof", tr("proof.name").text), crate::photo_proof::menu(s)).cmds(&["photo.print", "photo.export"]);
    m.sep().cmds(&["go.reveal", "media.show", "object.note"])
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
