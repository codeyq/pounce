//! Places (4.5 ME1): favourites, volumes with free space, cameras and cards, network. Folders open in the tree; a click shows a place in the files.
use super::lines::{Closed, Line, lines};
use super::menus;
use crate::objects::*;
use crate::session::Session;
use crate::verbs::media;
use pn_base::home_dir;
use pn_engine::files::{EntryKind, Volume, VolumeKind};
use pn_ui::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// Name of a file or folder for people: a volume's root has the volume's name.
pub fn place_name(path: &str) -> String {
    if path == "/" {
        return "Macintosh HD".into();
    }
    pn_base::file_name(path).to_string()
}
struct Place {
    name: String,
    icon: &'static str,
    depth: u16,
    /// Has folders inside, open.
    open: Option<bool>,
    volume: Option<usize>,
    favourite: bool,
}
#[derive(Default)]
pub struct Locations {
    open: HashSet<String>,
    closed: Closed,
    menu: Option<Obj>,
    recent: super::apply::Recent,
}
const ROW: f32 = 24.0;
impl Locations {
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect, dir: &mut Option<PathBuf>) {
        self.closed.load(ui, "browser/closed");
        let vols = s.app.engine.files.volumes().unwrap_or_default();
        let mut places: HashMap<Obj, Place> = HashMap::new();
        let mut list: Vec<Line> = vec![];
        let favs = media::favourites(ui);
        let head = |list: &mut Vec<Line>, closed: &Closed, k: &str, name: &str, n: usize| {
            let key = format!("places/{k}");
            let open = closed.open(&key);
            list.push(Line::head(key, name, n, open));
            open
        };
        if head(&mut list, &self.closed, "favourites", tr("browser.favourites").text, favs.len()) {
            if favs.is_empty() {
                list.push(Line::Note {
                    key: "no-favourites".into(),
                    icon: "drive",
                    text: tr("browser.no_favourites").text.into(),
                    tip: tr("browser.place_hint").text.into(),
                    actions: vec![("add".into(), tr("browser.add").text.into())],
                });
            }
            for f in &favs {
                self.place(s, f, place_name(f), "folder", 0, None, true, &mut list, &mut places);
            }
        }
        let recent: Vec<String> = self.recent.of(ui, media::RECENT_PLACES).into_iter().filter(|r| !favs.contains(r)).collect();
        if !recent.is_empty() && head(&mut list, &self.closed, "recent", tr("library.recent").text, recent.len()) {
            for f in &recent {
                self.place(s, f, place_name(f), "folder", 0, None, false, &mut list, &mut places);
            }
        }
        let group = |k: VolumeKind| vols.iter().enumerate().filter(move |(_, v)| v.kind == k);
        let disks: Vec<(usize, &Volume)> = group(VolumeKind::Internal).chain(group(VolumeKind::External)).filter(|(_, v)| v.card.is_none()).collect();
        if head(&mut list, &self.closed, "volumes", tr("browser.volumes").text, disks.len() + 1) {
            let home = home_dir().to_string_lossy().into_owned();
            self.place(s, &home, place_name(&home), "folder", 0, None, false, &mut list, &mut places);
            for (i, v) in disks {
                self.place(s, &v.path, v.name.to_string(), "drive", 0, Some(i), false, &mut list, &mut places);
            }
        }
        let cards: Vec<(usize, &Volume)> = vols.iter().enumerate().filter(|(_, v)| v.card.is_some()).collect();
        if !cards.is_empty() && head(&mut list, &self.closed, "cameras", tr("browser.cameras").text, cards.len()) {
            for (i, v) in cards {
                let system = v.card.as_ref().map(|c| c.system).unwrap_or_default();
                self.place(s, &v.path, format!("{} · {system}", v.name), "memory_card", 0, Some(i), false, &mut list, &mut places);
            }
        }
        let net: Vec<(usize, &Volume)> = group(VolumeKind::Network).collect();
        if !net.is_empty() && head(&mut list, &self.closed, "network", tr("browser.network").text, net.len()) {
            for (i, v) in net {
                self.place(s, &v.path, v.name.to_string(), "server", 0, Some(i), false, &mut list, &mut places);
            }
        }
        let shown = s.media.folder.to_string_lossy().into_owned();
        let mut sel = std::mem::replace(&mut s.sel, Selection::with_kind(Obj::kind_key));
        let mut toggled = None;
        let mut going = None;
        // a place that is chosen already is gone to as well (what is chosen beside it may be the same folder)
        let mut pressed = None;
        let away = s.media.ejecting.clone();
        let out = lines(ui, "places", area, &list, ROW, &mut sel, &|_| false, |ui, o, c, it| {
            let (Some(p), Obj::File(path)) = (places.get(o), o) else { return };
            let v = p.volume.and_then(|i| vols.get(i));
            if it.resp.clicked && it.selected {
                pressed = Some(PathBuf::from(&**path));
            }
            match row(ui, c, p, it, **path == *shown, v, v.is_some_and(|v| away.contains(&v.path))) {
                Some(Hit::Open) => toggled = Some(path.to_string()),
                Some(Hit::Eject) => going = v.cloned(),
                None => {}
            }
        });
        s.sel = sel;
        if let Some(p) = pressed.filter(|_| toggled.is_none() && going.is_none()) {
            *dir = Some(p);
        }
        if let Some(v) = going {
            crate::verbs::eject::eject(s, ui, &v);
        }
        if let Some(p) = toggled {
            if !self.open.remove(&p) {
                self.open.insert(p);
            }
            ui.relayout();
        }
        if let Some(k) = out.toggled {
            self.closed.toggle(ui, "browser/closed", &k);
        }
        if out.action.is_some() {
            media::ask_favourite(s, ui);
        }
        let mid = ui.id_of("menu");
        for e in out.events {
            match e {
                ItemEvent::Selected(_) => {
                    s.hold();
                    if let Some(Obj::File(p)) = s.sel.lead.clone() {
                        *dir = Some(PathBuf::from(&*p));
                    }
                }
                ItemEvent::Open(Obj::File(p)) => {
                    *dir = Some(PathBuf::from(&*p));
                    self.open.insert(p.to_string());
                    ui.relayout();
                }
                ItemEvent::Menu(o, _) => {
                    self.menu = o;
                    ui.open_context_menu(mid);
                }
                ItemEvent::Verb(v) => media::object(s, ui, &v),
                _ => {}
            }
        }
        if ui.popup_open(mid) {
            let m = self.menu.clone();
            let menu = match &m {
                Some(o) => menus::menu(ui, s, Some(o)),
                None => Menu::new().item("add", tr("browser.place_hint").text).cmd("media.refresh"),
            };
            match ui.context_menu_at(mid, || menu).as_deref() {
                Some("add") => media::ask_favourite(s, ui),
                Some(v) => menus::run(ui, s, m.as_ref(), v),
                None => {}
            }
        }
        self.drops(ui, s, area);
    }
    /// A place and, when it is open, the folders inside it.
    #[allow(clippy::too_many_arguments)]
    fn place(&self, s: &Session, path: &str, name: String, icon: &'static str, depth: u16, volume: Option<usize>, favourite: bool, list: &mut Vec<Line>, places: &mut HashMap<Obj, Place>) {
        let o = Obj::File(path.into());
        // the same folder in two groups is one object and stands in the first
        if places.contains_key(&o) || depth > 12 {
            return;
        }
        let open = self.open.contains(path);
        places.insert(o.clone(), Place { name, icon, depth, open: Some(open), volume, favourite });
        list.push(Line::Item(o));
        if !open {
            return;
        }
        if let Some(l) = s.app.engine.files.list(path, false) {
            for e in l.entries.iter().filter(|e| e.kind == EntryKind::Folder) {
                self.place(s, &e.path, e.name.to_string(), "folder", depth + 1, None, false, list, places);
            }
        }
    }
    /// Folders dropped here become favourites.
    fn drops(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let fits = |d: &ObjDrag| d.kind() == Some(Kind::File);
        if let Some(d) = ui.drop_target::<ObjDrag>(area, fits).filter(|d| d.over) {
            ui.drop_mark(area);
            ui.drag_plate(tr("browser.place_add").text, false);
            if d.dropped {
                for o in &d.payload.0 {
                    if let Obj::File(f) = o {
                        media::add_favourite(ui, f);
                    }
                }
            }
        }
        if let Some(f) = ui.files_over(area) {
            let folders: Vec<_> = f.paths.iter().filter(|p| p.extension().is_none()).collect();
            if folders.is_empty() {
                return;
            }
            super::take_files(ui);
            ui.drop_mark(area);
            ui.drag_plate(tr("browser.place_add").text, false);
            if f.dropped {
                for p in folders {
                    media::add_favourite(ui, &p.to_string_lossy());
                }
                s.hold();
            }
        }
    }
}
enum Hit {
    /// The disclosure.
    Open,
    Eject,
}
/// What was pressed besides the row. `away`: the volume is being ejected.
fn row(ui: &mut Ui, r: Rect, p: &Place, it: &ItemOut, shown: bool, v: Option<&Volume>, away: bool) -> Option<Hit> {
    let t = ui.theme;
    let mut pressed = None;
    if shown && !it.lit {
        ui.draw.rect(r, t.bg_sel_dim);
    }
    let x = r.x + 4.0 + p.depth as f32 * 14.0;
    if let Some(open) = p.open {
        let b = rect(x, r.y, 14.0, r.h);
        let id = it.resp.id.child("open");
        let o = ui.interact(b.inset2(-3.0, 0.0), id, Sense::PART);
        ui.draw.icon(b, if open { "chevron_down" } else { "chevron_right" }, 10.0, if o.hovered { t.text_1 } else { t.promote_if(t.text_3, it.lit) });
        pressed = o.clicked.then_some(Hit::Open);
        ui.node(id, "open", b, Role::Button, &p.name, |n| {
            n.flag(Flags::EXPANDED, open);
        });
    }
    let mut c = rect(x + 14.0, r.y, (r.r() - 8.0 - x - 14.0).max(0.0), r.h);
    let ic = c.cut_l(14.0);
    ui.draw.icon(ic, if p.favourite { "star" } else { p.icon }, 14.0, t.promote_if(t.text_2, it.lit));
    c.cut_l(6.0);
    // what can go out has its button beside it, always
    if let Some(v) = v.filter(|v| crate::verbs::eject::spare(v)) {
        let b = c.cut_r(22.0);
        let b = rect(b.x + 4.0, r.cy() - 11.0, 22.0, 22.0);
        c.cut_r(2.0);
        let id = it.resp.id.child("eject");
        if away {
            ui.push_reason(tr("eject.under_way").text);
        }
        let o = ui.interact(b, id, Sense::PART);
        if away {
            ui.pop_reason();
        }
        let name = trf("eject.of", &[("name", &v.name)]);
        ui.draw.icon(b, "eject", 14.0, if away { t.text_4 } else if o.hovered { t.text_1 } else { t.promote_if(t.text_3, it.lit) });
        ui.tooltip(&o, &name, None, away.then_some(tr("eject.under_way").text));
        ui.node(id, "eject", b, Role::Button, &name, |n| {
            n.icon_only = true;
            n.min_hit = 22.0;
        });
        if o.clicked && !away {
            pressed = Some(Hit::Eject);
        }
    }
    let mut tip = String::new();
    if v.is_some_and(|v| v.total > 0) {
        c.h -= 4.0;
    }
    if let Some(v) = v.filter(|v| v.total > 0) {
        let free = crate::status::bytes(v.free);
        let w = ui.draw.text.width(&free, N10).ceil();
        // with little room the name comes first: how full it is shows the bar
        let name = ui.draw.text.width(&p.name, T11).ceil();
        if c.w - w - 6.0 >= name.min(96.0) {
            let b = c.cut_r(w);
            // (on the row that is shown or under the pointer, as on a chosen one, the quiet ink is too faint to read)
            ui.draw.text_in(b, &free, N10, t.promote_if(t.text_3, it.lit || shown || ui.over_free(r)), Align::Right);
            c.cut_r(6.0);
        }
        let used = 1.0 - v.free as f32 / v.total as f32;
        let bar = rect(c.x, r.b() - 4.0, r.r() - 8.0 - c.x, 2.0);
        ui.draw.rect(bar, t.bg_well);
        let ink = if used > 0.97 { t.err } else if used > 0.9 { t.warn } else { t.text_3 };
        ui.draw.rect(rect(bar.x, bar.y, bar.w * used, 2.0), ink);
        tip = format!("{} / {} · {}", free, crate::status::bytes(v.total), v.fs);
    }
    let font = if shown { T11.weight(600) } else { T11 };
    ui.draw.text_elided(c, &p.name, font, t.promote_if(t.text_1, it.lit), Align::Left, Elide::End);
    ui.tooltip(&it.resp, &p.name, None, Some(&tip).filter(|t| !t.is_empty()).map(|t| t.as_str()));
    ui.node(it.resp.id, "row", r, Role::TreeItem, &p.name, |n| {
        n.flag(Flags::SELECTED, it.lit).value(tip.clone());
    });
    pressed
}
