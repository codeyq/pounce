//! One photo of several (docs/design/photo-page.md 4.4): the commands of the menu 合并 / Merge, what PH3 offers while several photos are chosen, and what is said
//! of a set whose exposures are meant for one picture.
use crate::objects::Obj;
use crate::photo_grid;
use crate::session::{Page, Session};
use crate::shots::Shot;
use pn_base::Id as Num;
use pn_model::ClipRef;
use pn_ui::i18n::{Entry, tr, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

pub const STRINGS: &[Entry] = &[
    ("merge.menu", "Merge", "合并"),
    ("merge.bracket", "{n} exposures", "{n} 张包围曝光"),
    ("merge.bracket_does", "{n} exposures of one picture: merge them to HDR", "{n} 张包围曝光：合并为 HDR"),
    ("merge.made", "{n} merged: {name}", "已合并 {n} 张：{name}"),
    ("merge.no_raw", "Only camera RAW has noise that can be told apart", "只有相机 RAW 能分辨出噪点"),
    ("merge.few", "It takes two photos or a group", "需要两张照片或一个分组"),
];
/// The commands, and what each makes; the first finds out what is meant.
pub const ALL: [(&str, &str); 9] = [("photo.merge", ""), ("photo.mergeHdr", "hdr"), ("photo.mergePanorama", "panorama"), ("photo.mergeHdrPanorama", "hdr_panorama"), ("photo.mergeFocus", "focus"), ("photo.mergeNoise", "noise"), ("photo.mergeTrails", "star_trails"), ("photo.mergeLong", "long_exposure"), ("photo.mergeEmpty", "without_people")];
/// Those that make another photo of each.
pub const OF_ONE: [(&str, &str); 2] = [("photo.denoise", "denoise"), ("photo.enlarge", "enlarge")];
pub fn menu() -> Menu {
    let ids = ALL.map(|a| a.0);
    Menu::new().cmds(&ids[..1]).sep().cmds(&ids[1..])
}
/// The photos that are merged: those that are chosen, else those of the set of the one that is looked at, without what was made of them before.
fn meant(s: &Session) -> Vec<ClipRef> {
    merged(s, photo_grid::meant(s))
}
/// Of the photos `v` that a key means, those that are merged.
fn merged(s: &Session, v: Vec<ClipRef>) -> Vec<ClipRef> {
    let v = match (&v[..], s.seq()) {
        ([c], Some(q)) if c.group != 0 => q.video.iter().flat_map(|t| &t.clips).filter(|x| x.group == c.group && x.enabled).cloned().collect(),
        _ => v,
    };
    v.into_iter().filter(|c| s.f.p.media.get(&c.media).is_some_and(|m| !pn_commands::tools::photo_merge::made(m))).collect()
}
/// Photos that were made of others.
#[derive(Default)]
struct New {
    of: Vec<Num>,
    photos: Vec<Num>,
    /// Their sets: they fold behind them.
    sets: Vec<Num>,
}
#[derive(Default)]
struct Made(Arc<Mutex<Vec<New>>>);
fn made(ui: &mut Ui) -> Arc<Mutex<Vec<New>>> {
    ui.state::<Made>(Id::new("photo.merge.made")).0.clone()
}
/// What was made is looked at and chosen, where those that it was made of still are. (Who went on to others stays with them.)
fn arrived(s: &mut Session, ui: &mut Ui) {
    if !s.hands_free() {
        // (what was made is there, and is gone to when they are done)
        if made(ui).lock().is_ok_and(|m| !m.is_empty()) {
            ui.repaint_after(MOMENT as f32)
        }
        return;
    }
    let done: Vec<New> = made(ui).lock().map(|mut m| m.drain(..).collect()).unwrap_or_default();
    if !done.is_empty() {
        // (they may have come after this pass began)
        s.renew()
    }
    for n in done {
        photo_grid::view(ui).folded.extend(n.sets);
        let here = |v: &[Num]| !v.is_empty() && v.iter().all(|c| s.clip_ref(*c).is_some());
        let stays = s.target_clips().iter().all(|c| n.of.contains(&c.id));
        if s.page == Page::Photo && stays && here(&n.photos) {
            s.reach(n.photos[0]);
            if n.photos.len() > 1 {
                s.sel.set(n.photos.into_iter().map(Obj::Clip));
                s.hold()
            }
        }
        ui.relayout()
    }
}
pub fn enable(s: &mut Session, ui: &mut Ui) {
    arrived(s, ui);
    let s = &*s;
    let album = s.seq().is_some_and(|q| q.album);
    // (what a key means, once a frame: in an album of 2,000 chosen photos it is a list of them)
    let all = if album { photo_grid::meant(s) } else { vec![] };
    let raw = |c: &ClipRef| s.f.p.media.get(&c.media).is_some_and(|m| pn_commands::tools::photo_merge::stops(m).is_some() || m.is_raw_photo() && !pn_commands::tools::photo_merge::made(m));
    let why = if !album { Some("day.not_album") } else if !all.iter().any(raw) { Some("merge.no_raw") } else { None };
    ui.cmds.enable("photo.denoise", why.map_or(Ok(()), |w| Err(tr(w).text)));
    let none = all.is_empty();
    let few = album && merged(s, all).len() < 2;
    let why = if !album { Some("day.not_album") } else if none { Some("photo.none") } else { None };
    ui.cmds.enable("photo.enlarge", why.map_or(Ok(()), |w| Err(tr(w).text)));
    let many = |q: &pn_model::Sequence| q.video.iter().flat_map(|t| &t.clips).filter(|c| c.enabled).count() > 1;
    let why = if !album { Some("day.not_album") } else if !s.seq().is_some_and(|q| many(q)) { Some("photo.none") } else { None };
    ui.cmds.enable("photo.film", why.map_or(Ok(()), |w| Err(tr(w).text)));
    let why = if !album { Some("day.not_album") } else if none { Some("photo.none") } else { None };
    ui.cmds.enable("photo.negative", why.map_or(Ok(()), |w| Err(tr(w).text)));
    for (id, kind) in ALL {
        let why = if !album { Some("day.not_album") } else if few && !kind.is_empty() { Some("merge.few") } else { None };
        ui.cmds.enable(id, why.map_or(Ok(()), |w| Err(tr(w).text)));
    }
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) {
    if id == "photo.negative" {
        return negative(s, ui);
    }
    let Some(kind) = ALL.into_iter().find(|a| a.0 == id).map(|a| a.1).or(OF_ONE.iter().any(|o| o.0 == id).then_some("")) else { return };
    if let Some((_, op)) = OF_ONE.iter().find(|o| o.0 == id) {
        let ids = addrs(photo_grid::meant(s).iter().map(|c| c.id));
        return start(s, ui, id, json!({"op": op, "ids": ids}));
    }
    let v = meant(s);
    if v.len() < 2 {
        // everything in the album that is meant for one picture
        let Some(q) = s.seq().filter(|q| q.album) else { return };
        return start(s, ui, id, json!({"op": "merge", "album": format!("timeline:{}", q.id)}));
    }
    let mut a = json!({"op": "merge", "ids": addrs(v.iter().map(|c| c.id))});
    if !kind.is_empty() {
        a["kind"] = json!(kind)
    }
    start(s, ui, id, a)
}
fn addrs(v: impl Iterator<Item = Num>) -> Vec<String> {
    v.map(|c| format!("clip:{c}")).collect()
}
/// In the background: it takes seconds, and one can go on.
fn start(s: &mut Session, ui: &mut Ui, id: &str, mut a: Value) {
    let name = ui.cmds.label(id).to_string();
    a["label"] = json!(name);
    let of: Vec<Num> = photo_grid::meant(s).iter().map(|c| c.id).collect();
    let (app, here, new) = (s.app.clone(), s.app.here(), made(ui));
    s.tasks.spawn_told(&name, "join", ui.waker(), move |t| {
        let told = |f: f64, what: &str| t.progress(f as f32, what);
        let ctx = pn_commands::Ctx { progress: &told, cancelled: &|| t.cancelled(), actor: "person" };
        let o = app.for_project(&here, || app.call(&ctx, "photo", a))?;
        let made = o.json["merged"].as_array().cloned().unwrap_or_default();
        let name = made.iter().filter_map(|m| m["path"].as_str()).next_back().map(|p| pn_base::file_name(p).to_string()).unwrap_or_default();
        let ids = |k: &str| made.iter().filter_map(|m| pn_commands::id_of(&m[k])).collect();
        if let Ok(mut m) = new.lock() {
            m.push(New { of, photos: ids("clip"), sets: ids("group") })
        }
        t.progress(1.0, &trf("merge.made", &[("n", &made.len().to_string()), ("name", &name)]));
        Ok(())
    });
}
/// Sets whose exposures differ as a camera brackets them, where nothing was made of them yet: their first photo says it.
pub fn brackets(shots: &mut [Shot]) {
    let mut i = 0;
    while i < shots.len() {
        let g = shots[i].clip.group;
        let n = shots[i..].iter().take_while(|x| x.clip.group == g).count();
        let stops: Option<Vec<f64>> = shots[i..i + n].iter().map(|x| x.photo.as_ref().and_then(|p| p.stops)).collect();
        let bracket = stops.filter(|_| g != 0).map_or(0, |e| pn_commands::tools::photo_merge::bracketed(&e));
        if let Some(p) = shots[i].photo.as_mut() {
            p.bracket = bracket
        }
        i += n
    }
}
/// Said on the first photo of such a set; a press makes one photo of them.
pub fn offer(ui: &mut Ui, photo: Rect, n: usize) -> bool {
    let n = n.to_string();
    let text = trf("merge.bracket", &[("n", &n)]);
    let room = photo.w - 60.0;
    let w = ui.draw.text.width(&text, N10).ceil() + 20.0;
    // (where there is no room for the words, the sign says it)
    let w = if w > room { 18.0 } else { w };
    let b = rect(photo.x + 4.0, photo.y + 4.0, w, 16.0);
    let id = ui.make_id("bracket");
    let o = ui.interact(b, id, Sense::CLICK);
    let t = ui.theme;
    ui.draw.rrect(b, R2, veil(if o.hovered { 0.85 } else { 0.6 }));
    ui.draw.icon(rect(b.x + 3.0, b.y, 12.0, b.h), "hdr", 10.0, t.text_1);
    if w > 18.0 {
        ui.draw.text_in(rect(b.x + 15.0, b.y, b.w - 18.0, b.h), &text, N10, t.text_1, Align::Right);
    }
    let name = trf("merge.bracket_does", &[("n", &n)]);
    ui.tooltip(&o, &name, None, None);
    ui.node(id, "bracket", b, Role::Button, &name, |_| {});
    o.clicked
}
pub fn merge_set(s: &mut Session, ui: &mut Ui, group: Num) {
    let Some(q) = s.seq().cloned() else { return };
    let ids = addrs(q.video.iter().flat_map(|t| &t.clips).filter(|c| c.group == group).map(|c| c.id));
    let a = json!({"op": "merge", "ids": ids, "kind": "hdr"});
    start(s, ui, "photo.mergeHdr", a)
}
/// At the foot of PH3 while several photos are chosen: merge them, as they are meant or as it is said.
pub fn foot(ui: &mut Ui, s: &mut Session, r: &mut Rect) {
    if photo_grid::meant(s).len() < 2 {
        return;
    }
    let line = r.cut_b(42.0).inset2(dim::PAD, 8.0);
    ui.scope("merge", |ui| {
        let mut line = line;
        let more = line.cut_r(28.0);
        Button::cmd("photo.merge").at(line).show(ui);
        let b = IconButton::new("chevron_down", tr("merge.menu")).at(more.inset2(2.0, 0.0)).show(ui);
        if let Some(c) = ui.menu_button(&b, menu) {
            ui.run(&c)
        }
    });
}
/// For menus of photos: the title and what is in it.
pub fn sub() -> (String, Menu) {
    (format!("{}##merge.menu", tr("merge.menu").text), menu())
}
/// Scans of negatives become the scene; where all of them are, that is taken away again.
fn negative(s: &mut Session, ui: &mut Ui) {
    let v = photo_grid::meant(s);
    if v.is_empty() {
        return;
    }
    let off = v.iter().all(|c| s.seq().and_then(|q| q.clip(c.id)).is_some_and(|c| pn_commands::tools::photo_negative::of_photo(c).is_some()));
    let name = ui.cmds.label("photo.negative").to_string();
    s.run(ui, "photo", json!({"op": "negative", "ids": addrs(v.iter().map(|c| c.id)), "off": off, "label": name}));
}
