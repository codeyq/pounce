//! Albums of the project: the tree on the left of the Photo page. Photos come in by themselves; what was looked for and kept is a smart album.
use crate::bg::Bg;
use crate::objects::*;
use crate::photo_grid;
use crate::session::{Page, Session};
use crate::viewer::state::Tiles;
use pn_commands::tools::photo_cull::{self as cull, STILL};
use pn_base::Id as Num;
use pn_commands::tools::photo_pairs as pairs;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;
use std::collections::HashSet;
use std::path::PathBuf;

pub const STRINGS: &[Entry] = &[
    ("photo.albums", "Albums", "相册"),
    ("photo.all", "All photos", "所有照片"),
    ("photo.loose", "{n} photos in no album", "{n} 张照片还不在相册里"),
    ("albums.import", "Import photos", "导入照片"),
    ("albums.smart", "New smart album of this search", "把当前搜索存为智能相册"),
    ("albums.smart_name", "Smart album {n}", "智能相册 {n}"),
    ("albums.add", "Add to {name}", "加入{name}"),
    ("albums.new", "New album", "新建相册"),
    ("albums.new_of", "New album of the chosen photos", "用所选照片新建相册"),
    ("albums.rename", "Rename", "重命名"),
    ("albums.remove", "Delete", "删除"),
    ("albums.write", "Write sidecar files", "写入附属文件"),
    ("albums.read", "Read sidecar files", "读取附属文件"),
];
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key {
    Album(Num),
    /// Albums lie in bins, as timelines do.
    Bin(Num),
    Smart(Num),
    /// A card of a camera, by its place among the volumes.
    Card(usize),
}
#[derive(Default)]
struct State {
    sel: Selection<Key>,
    closed: HashSet<Num>,
    menu: Option<Key>,
    /// Photos that were taken in once: taken out again they wait for the button.
    taken: HashSet<String>,
    /// How many photos the smart albums find.
    found: Option<Bg<Num, usize>>,
    /// Photos in no album, and whether each was in one before; of which state of the project, and whether a RAW and its picture are two.
    loose: Option<(pn_model::ProjectRef, bool, Vec<(Num, bool)>)>,
}
/// Albums of a bin, with the bins that hold some, as rows.
fn rows(p: &pn_model::Project, closed: &HashSet<Num>) -> Vec<(Key, u16, Option<bool>, String, usize)> {
    let photos = |q: &pn_model::Sequence| q.video.iter().flat_map(|t| &t.clips).filter(|c| p.media.get(&c.media).is_some_and(|m| m.info.is_still())).count();
    let all: Vec<_> = p.sequences.values().filter(|q| q.album).collect();
    // bins on the way to an album
    let mut on: HashSet<Num> = HashSet::new();
    for q in &all {
        let mut up = q.bin;
        while let Some(b) = p.bins.iter().find(|b| b.id == up && up != 0) {
            if !on.insert(b.id) {
                break;
            }
            up = b.parent
        }
    }
    let mut out = vec![];
    fn put(p: &pn_model::Project, all: &[&pn_model::SequenceRef], on: &HashSet<Num>, closed: &HashSet<Num>, photos: &dyn Fn(&pn_model::Sequence) -> usize, at: Num, depth: u16, out: &mut Vec<(Key, u16, Option<bool>, String, usize)>) {
        let here = |bin: Num| if bin == 0 || p.bins.iter().any(|b| b.id == bin) { bin } else { 0 };
        for b in p.bins.iter().filter(|b| on.contains(&b.id) && here(b.parent) == at && depth < 32) {
            let open = !closed.contains(&b.id);
            out.push((Key::Bin(b.id), depth, Some(open), b.name.clone(), 0));
            if open {
                put(p, all, on, closed, photos, b.id, depth + 1, out)
            }
        }
        for q in all.iter().filter(|q| here(q.bin) == at) {
            out.push((Key::Album(q.id), depth, None, q.name.clone(), photos(q)))
        }
    }
    put(p, &all, &on, closed, &photos, 0, 0, &mut out);
    // smart bins of photographs
    for b in p.bins.iter().filter(|b| cull::smart(b).is_some()) {
        out.push((Key::Smart(b.id), 0, None, b.name.clone(), 0))
    }
    out
}
/// The card that was pressed: its photos are looked at and copied on the Media page.
pub fn ui(ui: &mut Ui, s: &mut Session, area: Rect) -> Option<std::path::PathBuf> {
    let mut card = None;
    let id = Id::new("photo.albums");
    let mut st = std::mem::take(ui.state::<State>(id));
    let p = s.f.p.clone();
    let open = s.seq().filter(|q| q.album).map(|q| q.id);
    let asked = photo_grid::view(ui).ask.text.clone();
    let every = photo_grid::view(ui).all;
    let mut list = rows(&p, &st.closed);
    let found = st.found.get_or_insert_with(|| Bg::new("pounce.smart_albums", 1, 256));
    for r in &mut list {
        let Key::Smart(b) = r.0 else { continue };
        // (while something is dragged nothing is counted)
        r.4 = match p.bins.iter().find(|x| x.id == b).cloned().filter(|_| !s.dragging()) {
            Some(bin) => { let p = p.clone(); found.get(&b, s.f.rev, &ui.waker(), move || Ok(cull::found(&p, &bin))).0 }
            None => found.peek(&b),
        }
        .unwrap_or(0)
    }
    let disks = s.app.engine.files.volumes();
    let cards = || disks.iter().flat_map(|d| d.iter().enumerate()).filter(|v| v.1.card.is_some());
    list.extend(cards().map(|(i, v)| (Key::Card(i), 0, None, v.name.clone(), 0)));
    let query = |b: Num| p.bins.iter().find(|x| x.id == b).and_then(cull::smart).unwrap_or_default();
    let seen = crate::photo_card::looked_at(ui);
    let lit = |k: Key| match k {
        Key::Album(q) => Some(q) == open && !every && seen.is_none(),
        Key::Smart(b) => every && seen.is_none() && query(b) == asked.trim(),
        Key::Card(i) => seen.is_some() && disks.as_ref().and_then(|d| d.get(i)).map(|v| PathBuf::from(&*v.path)) == seen,
        Key::Bin(_) => false,
    };
    let coming: Vec<Num> = pn_commands::tools::photo_follow::now(&s.app).into_iter().map(|f| f.1).collect();
    let shown: Vec<TreeRow<Key>> = list
        .iter()
        .map(|(k, depth, open, name, n)| {
            let icon = match k {
                Key::Album(q) if coming.contains(q) => "camera",
                Key::Album(_) => "gallery",
                Key::Bin(_) => "bin",
                Key::Smart(_) => "smart_bin",
                Key::Card(_) => "camera",
            };
            TreeRow { open: *open, count: Some(*n).filter(|n| *n > 0), bold: lit(*k), container: matches!(k, Key::Album(_)), ..TreeRow::new(*k, *depth, icon, name) }
        })
        .collect();
    let mut body = area;
    let foot = body.cut_b(38.0);
    st.sel.set(list.iter().map(|r| r.0).filter(|k| lit(*k)));
    let out = TreeView::new("albums").row_h(24.0).single().show(ui, body, &shown, &mut st.sel);
    for e in &out.events {
        match e {
            ItemEvent::Selected(_) => match st.sel.lead {
                Some(Key::Album(q)) => {
                    // (what a smart album looks for goes with it)
                    crate::photo_card::close(ui);
                    let v = photo_grid::view(ui);
                    if std::mem::take(&mut v.all) {
                        v.ask.text.clear()
                    }
                    if Some(q) != open {
                        s.run(ui, "timeline", json!({"op": "activate", "timeline": format!("timeline:{q}")}));
                    }
                    ui.relayout()
                }
                // photos of all albums; a press on an album goes back to it
                Some(Key::Smart(b)) => {
                    crate::photo_card::close(ui);
                    let v = photo_grid::view(ui);
                    (v.all, v.ask.text) = (true, query(b));
                    s.viewer.tiles = Tiles::Lightbox;
                    s.toggles.compare = false;
                    ui.relayout()
                }
                Some(Key::Card(i)) => card = disks.as_ref().and_then(|d| d.get(i)).map(|v| v.path.clone().into()),
                _ => {}
            },
            ItemEvent::Menu(k, _) => {
                st.menu = *k;
                ui.open_context_menu(id)
            }
            _ => {}
        }
    }
    if let Some((Key::Bin(b), _)) = out.toggled {
        if !st.closed.remove(&b) {
            st.closed.insert(b);
        }
        ui.relayout()
    }
    if let Some((k, name)) = out.renamed {
        match k {
            Key::Card(_) => {}
            Key::Album(q) => drop(s.run(ui, "timeline", json!({"op": "rename", "timeline": format!("timeline:{q}"), "name": name}))),
            Key::Bin(b) | Key::Smart(b) => drop(s.run(ui, "media_set", json!({"op": "bin_rename", "bin": format!("bin:{b}"), "name": name}))),
        }
    }
    // photos that are dragged onto an album come into it
    if let Some((Key::Album(q), r)) = out.hover {
        let name = p.seq(q).map(|q| q.name.clone()).unwrap_or_default();
        let ok = |d: &ObjDrag| d.0.iter().all(|o| still(&p, o).is_some());
        if let Some(d) = ui.drop_target::<ObjDrag>(r, ok).filter(|d| d.over) {
            ui.drag_plate(&trf("albums.add", &[("name", &name)]), false);
            if d.dropped {
                let ids: Vec<String> = d.payload.0.iter().filter_map(|o| still(&p, o)).map(|m| format!("media:{m}")).collect();
                let a = json!({"op": "album", "album": format!("timeline:{q}"), "ids": ids, "apart": s.prefs.photo_apart, "plain": true, "label": trf("albums.add", &[("name", &name)])});
                if let Some(o) = s.run(ui, "photo", a) {
                    begin(ui, s, &o.json)
                }
            }
        }
    }
    if ui.popup_open(id) {
        menu(ui, s, id, st.menu, &asked)
    }
    come_in(ui, s, &p, &mut st, foot);
    *ui.state::<State>(id) = st;
    card
}
/// The photo that is dragged, from the pool or from another album.
fn still(p: &pn_model::Project, o: &Obj) -> Option<Num> {
    let m = match o {
        Obj::Media(m) => *m,
        Obj::Clip(c) => p.sequences.values().find_map(|q| q.clip(*c))?.media,
        _ => return None,
    };
    p.media.get(&m).filter(|m| m.info.is_still()).map(|m| m.id)
}
/// The photos that are selected, as their media. (Only asked when somebody wants them: thousands of clips may be selected.)
fn chosen(s: &Session) -> Vec<String> {
    let ids: HashSet<Num> = s.ids(Kind::Clip).into_iter().collect();
    let clips = s.f.p.sequences.values().flat_map(|q| q.video.iter().flat_map(|t| &t.clips)).filter(|c| ids.contains(&c.id));
    clips.filter(|c| s.f.p.media.get(&c.media).is_some_and(|m| m.info.is_still())).map(|c| format!("media:{}", c.media)).collect()
}
fn menu(ui: &mut Ui, s: &mut Session, id: Id, of: Option<Key>, asked: &str) {
    let made = || {
        let mut m = Menu::new();
        if !chosen(s).is_empty() {
            m = m.item("of", tr("albums.new_of").text).icon("plus")
        }
        m = m.item("new", tr("albums.new").text).icon("plus");
        if !asked.trim().is_empty() {
            m = m.item("smart", tr("albums.smart").text).icon("smart_bin")
        }
        if of.is_some() {
            m = m.sep().item("remove", tr("albums.remove").text).icon("trash")
        }
        m = m.sep().cmds(&["photo.merge", "photo.group", "photo.auto", "photo.export", "photo.follow", "photo.tether", "media.import"]).named(tr("albums.import").text);
        if matches!(of, Some(Key::Album(_))) {
            m = m.sep().item("write", tr("albums.write").text).item("read", tr("albums.read").text)
        }
        m
    };
    let Some(c) = ui.context_menu_at(id, made) else { return };
    let n = s.f.p.sequences.values().filter(|q| q.album).count() + 1;
    match (c.as_str(), of) {
        ("of" | "new", _) => {
            let name = trf("day.album", &[("n", &n.to_string())]);
            let mut a = json!({"op": "album", "name": name, "plain": true, "label": format!("{} · {name}", tr("albums.new").text)});
            if c == "of" {
                (a["ids"], a["apart"]) = (json!(chosen(s)), json!(s.prefs.photo_apart))
            }
            if let Some(o) = s.run(ui, "photo", a) {
                s.run(ui, "timeline", json!({"op": "activate", "timeline": o.json["album"]}));
                begin(ui, s, &o.json)
            }
        }
        ("smart", _) => {
            let n = s.f.p.bins.iter().filter(|b| !b.query.is_empty()).count() + 1;
            let name = trf("albums.smart_name", &[("n", &n.to_string())]);
            s.run(ui, "media_set", json!({"op": "bin_create", "name": name, "query": format!("{STILL} {asked}"), "label": name}));
        }
        (k @ ("write" | "read"), Some(Key::Album(q))) => {
            let op = if k == "write" { "sidecar_write" } else { "sidecar_read" };
            let label = tr(if k == "write" { "albums.write" } else { "albums.read" }).text;
            s.run(ui, "photo", json!({"op": op, "album": format!("timeline:{q}"), "label": label}));
        }
        ("remove", Some(Key::Album(q))) => {
            s.run(ui, "timeline", json!({"op": "delete", "timeline": format!("timeline:{q}")}));
        }
        ("remove", Some(Key::Bin(b) | Key::Smart(b))) => {
            s.run(ui, "media_set", json!({"op": "bin_remove", "bin": format!("bin:{b}")}));
        }
        _ => {}
    }
}
/// Photos need no step of a person to be there: each is taken in once, into the album of all photos. Those that were taken out of it wait for the button.
fn come_in(ui: &mut Ui, s: &mut Session, p: &pn_model::ProjectRef, st: &mut State, foot: Rect) {
    let apart = s.prefs.photo_apart;
    // (while something is dragged nothing comes)
    if !st.loose.as_ref().is_some_and(|l| (std::sync::Arc::ptr_eq(&l.0, p) || s.dragging()) && l.1 == apart) {
        st.loose = Some((p.clone(), apart, pairs::loose(p, apart)))
    }
    let loose = st.loose.as_ref().map(|l| l.2.clone()).unwrap_or_default();
    let new: Vec<String> = loose.iter().filter(|m| !m.1).map(|m| format!("media:{}", m.0)).filter(|m| !st.taken.contains(m)).collect();
    let mut r = foot.inset2(8.0, 6.0);
    if !new.is_empty() {
        st.taken.extend(new.iter().cloned());
        take_in(ui, s, &new)
    }
    // what was taken out of the albums can be put back
    let rest: Vec<String> = loose.iter().map(|m| format!("media:{}", m.0)).filter(|m| !new.contains(m)).collect();
    if !rest.is_empty() {
        let text = rest.len().to_string();
        let name = trf("photo.loose", &[("n", &text)]);
        let b = r.cut_r(ui.draw.text.width(&text, T11.weight(500)).ceil() + 34.0);
        r.cut_r(4.0);
        if Button::new(Caption::keyed("gather", &text)).icon("plus").tip(&name).at(b).show(ui).clicked {
            take_in(ui, s, &rest)
        }
    }
    if Button::new(Caption::keyed("import", tr("albums.import").text)).icon("import").at(r).show(ui).clicked {
        ui.run("media.import")
    }
}
fn take_in(ui: &mut Ui, s: &mut Session, ids: &[String]) {
    let name = tr("photo.all").text;
    let there = s.f.p.sequences.values().find(|q| q.album && (q.name == name || ["All photos", "所有照片"].contains(&q.name.as_str()))).map(|q| q.id);
    let mut a = json!({"op": "album", "ids": ids, "apart": s.prefs.photo_apart, "plain": true, "label": name});
    match there {
        Some(q) => a["album"] = json!(format!("timeline:{q}")),
        None => a["name"] = json!(name),
    }
    let Some(o) = s.run(ui, "photo", a) else { return };
    let album = o.json["album"].as_str().and_then(|a| a.strip_prefix("timeline:")?.parse().ok());
    if let Some(q) = album.filter(|_| s.page == Page::Photo && !s.seq().is_some_and(|q| q.album)) {
        let now = s.put_aside();
        if s.take_up(q, None).is_ok() {
            s.aside = now
        }
    }
    begin(ui, s, &o.json)
}
/// Camera RAW that came into an album begins as its camera showed it, in the background: the photos are there at once (`plain`). (What was in an album before is as it
/// was developed.)
fn begin(ui: &mut Ui, s: &mut Session, o: &serde_json::Value) {
    let album = pn_commands::id_of(&o["album"]);
    let raw = |c: &&str| {
        let Some(c) = pn_commands::parse_id(c).zip(album).and_then(|(i, q)| s.f.p.seq(q)?.clip(i)) else { return false };
        let began = c.grade.iter().flat_map(|g| &g.nodes).any(|n| n.label == pn_engine::photos::CAMERA);
        !began && s.f.p.media.get(&c.media).is_some_and(|m| m.is_raw_photo())
    };
    let raw: Vec<&str> = o["added"].as_array().into_iter().flatten().filter_map(|c| c["clip"].as_str()).filter(raw).collect();
    if !raw.is_empty() {
        let label = ui.cmds.label("photo.auto").to_string();
        // (nobody waits for it: what is looked at comes first, and the rest goes at the pace of background work)
        crate::verbs::grade::behind(s, ui, &label, "wheel", "photo", json!({"op": "auto", "album": o["album"], "ids": raw, "label": label}), |_| None);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_model::*;
    #[test]
    fn albums_lie_in_bins() {
        let mut p = Project::default();
        for (id, parent, name) in [(1, 0, "2026"), (2, 1, "May"), (3, 0, "Film")] {
            p.bins.push(Bin { id, parent, name: name.into(), ..serde_json::from_value(json!({"id": id, "name": name})).unwrap() })
        }
        p.bins.push(Bin { query: "kind:still rating:>=4".into(), ..serde_json::from_value(json!({"id": 4, "name": "Best"})).unwrap() });
        for (id, bin, name) in [(10, 0, "All"), (11, 2, "Dunes"), (12, 3, "Cut")] {
            p.sequences.insert(id, std::sync::Arc::new(Sequence { id, bin, name: name.into(), album: id != 12, ..Default::default() }));
        }
        let names = |c: &[Num]| rows(&p, &c.iter().copied().collect()).into_iter().map(|r| format!("{}{}", " ".repeat(r.1 as usize), r.3)).collect::<Vec<_>>();
        assert_eq!(names(&[]), ["2026", " May", "  Dunes", "All", "Best"]);
        assert_eq!(names(&[1]), ["2026", "All", "Best"]);
    }
}
