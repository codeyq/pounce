//! The pool (4.5 ME4, 4.6 ED1): bins, smart bins and cameras as a tree; media, timelines and bins as a grid or a table; offline media with
//! suggestions; cameras with their colour.
use super::card::{self, CardHit};
use super::catalog::{Catalog, bin_name, codec_of, date_of, smart};
use super::{colour, menus, relink_row};
use crate::objects::{Kind, Obj, ObjDrag};
use crate::session::Session;
use pn_base::*;
use pn_engine::looks::short_space;
use pn_engine::relink::Candidate;
use pn_engine::thumbs::Prio;
use pn_model::*;
use pn_ui::prelude::*;
use serde_json::json;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

type Id = pn_base::Id;
type WidgetId = pn_ui::prelude::Id;

/// What the controls of the pool say.
#[derive(Clone, Debug)]
pub struct Tools {
    pub table: bool,
    pub size: f32,
    pub search: String,
    pub sort: Sort,
}
impl Default for Tools {
    fn default() -> Self {
        Tools { table: false, size: card::SIZES[1], search: String::new(), sort: vec![("name".into(), false)] }
    }
}
struct Cached {
    key: (u64, u64, u64),
    bin: Id,
    search: String,
    sort: Sort,
    v: Arc<Vec<Obj>>,
}
#[derive(Default)]
struct Relink {
    /// Offline items the suggestions are for.
    asked: Vec<Id>,
    running: Option<crate::tasks::Task>,
    found: Arc<parking_lot::Mutex<HashMap<Id, Vec<Candidate>>>>,
}
#[derive(Default)]
pub struct Pool {
    /// Bin whose contents are shown.
    pub open: Id,
    pub tools: Tools,
    /// Search field, for `find.open`.
    pub field: Option<WidgetId>,
    loaded: bool,
    /// A bin in a window of its own, and under which name its view is kept.
    own: Option<(Id, String)>,
    closed: HashSet<Id>,
    list: Option<Cached>,
    rename: Option<(Obj, String)>,
    /// Cell of the table that is being written.
    typing: Option<super::columns::Typing>,
    menu: Option<Obj>,
    /// Items whose colour popover is open and where it points.
    colour: Option<(Vec<Id>, Rect)>,
    relink: Relink,
    /// Shown once: the object to scroll to.
    reveal: Option<Obj>,
    last_search: String,
    /// Closed bin under a drag, since when.
    spring: Option<(Id, f64)>,
}
/// Ask the pool to show an object: its bin is opened and it is selected.
pub struct Reveal(pub Obj);
/// Ask the pool to look for an item by its name, as if it were typed: it is in sight then, and not chosen.
pub struct Show(pub Id);
/// Ask the pool for its sorting and view as delivered (R on a bin).
pub struct ResetView;
/// Ask the pool to show what is in a bin.
pub struct OpenBin(pub Id);
/// Ask the pool to show how items reach the screen.
pub struct ShowColour(pub Vec<Id>);
const SORTS: [&str; 11] = ["manual", "name", "date", "dur", "kind", "camera", "space", "rate", "res", "rating", "used"];
impl Pool {
    fn load(&mut self, ui: &mut Ui) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        let p = &ui.persist;
        let [table, size, search, sort] = ["table", "size", "search", "sort"].map(|k| self.key(k));
        self.tools.table = p.bool(&table).unwrap_or(false);
        self.tools.size = p.f32(&size).unwrap_or(card::SIZES[1]).clamp(card::SIZES[0], card::SIZES[2]);
        if self.own.is_some() {
            self.tools.search = p.get(&search).unwrap_or_default().to_string();
        }
        if let Some(x) = p.get(&sort) {
            self.tools.sort = x.split(' ').filter_map(|c| c.split_once(':')).map(|(k, d)| (k.to_string(), d == "1")).collect();
        }
        self.closed = p.get("browser/pool/closed").map(|x| x.split(' ').filter_map(|i| i.parse().ok()).collect()).unwrap_or_default();
    }
    fn key(&self, k: &str) -> String {
        self.own.as_ref().map_or_else(|| format!("browser/pool/{k}"), |o| format!("browser/{}/{k}", o.1))
    }
    fn save(&self, ui: &mut Ui) {
        ui.persist.set_bool(&self.key("table"), self.tools.table);
        ui.persist.set_f32(&self.key("size"), self.tools.size);
        let sort: Vec<String> = self.tools.sort.iter().map(|(k, d)| format!("{k}:{}", *d as u8)).collect();
        ui.persist.set(&self.key("sort"), sort.join(" "));
        if self.own.is_some() {
            return ui.persist.set(&self.key("search"), self.tools.search.clone());
        }
        let mut c: Vec<String> = self.closed.iter().map(Id::to_string).collect();
        c.sort();
        ui.persist.set("browser/pool/closed", c.join(" "));
    }
    /// Controls, laid out from the right edge.
    pub fn controls(ui: &mut Ui, t: &RefCell<Tools>, field: &RefCell<Option<WidgetId>>, narrow: bool) {
        let mut t = t.borrow_mut();
        // laid out from the right, in the same order as the files
        let gid = ui.id_of("controls");
        ui.group_begin(gid);
        if !narrow {
            Pool::search(ui, &mut t, field, 180.0);
        }
        let cur = t.sort.first().cloned().unwrap_or(("name".into(), false));
        let r = IconButton::new("sort", tr("browser.sort")).menu().show(ui);
        let chosen = ui.menu_button(&r, || {
            let mut m = Menu::new();
            for k in SORTS {
                m = m.item(k, col_title(k)).checked(cur.0 == k);
            }
            m.sep().item("desc", tr("browser.descending").text).checked(cur.1)
        });
        match chosen.as_deref() {
            Some("desc") => t.sort = vec![(cur.0, !cur.1)],
            Some(k) => t.sort = vec![(k.to_string(), cur.1 && cur.0 == k)],
            None => {}
        }
        Pool::filter(ui, &mut t);
        if IconButton::new("list_view", tr("browser.table")).on(t.table).show(ui).clicked {
            t.table = true;
        }
        if IconButton::new("grid_view", tr("browser.grid")).on(!t.table).show(ui).clicked {
            t.table = false;
        }
        if !t.table && !narrow {
            const D: ParamDesc = ParamDesc::float("size", "").range(card::SIZES[0], card::SIZES[2]).def(card::SIZES[1]);
            let d = ParamDesc { name: tr("browser.card_size").text, ..D };
            let a = ui.alloc(72.0, 22.0);
            card_slider(ui, a, &d, &mut t.size);
        }
        if narrow {
            let w = ui.avail().w;
            Pool::search(ui, &mut t, field, w);
        }
        ui.group_end();
    }
    /// Filters are words of the search, so that they can be combined, read and kept as a smart bin.
    fn filter(ui: &mut Ui, t: &mut Tools) {
        const TERMS: [(&str, &str); 9] = [
            ("kind:video", "browser.kind_video"),
            ("kind:audio", "browser.kind_audio"),
            ("kind:still", "browser.kind_image"),
            ("log:yes", "browser.filter_log"),
            ("used:0", "browser.filter_unused"),
            ("used:>0", "browser.filter_used"),
            ("rating:>2", "browser.filter_rated"),
            ("proxy:no", "browser.filter_proxy"),
            ("offline:yes", "browser.filter_offline"),
        ];
        let has = |q: &str, x: &str| q.split_whitespace().any(|w| w == x);
        let on = TERMS.iter().any(|x| has(&t.search, x.0));
        let r = IconButton::new("filter", tr("browser.filter")).menu().on(on).show(ui);
        let search = t.search.clone();
        let chosen = ui.menu_button(&r, || {
            let mut m = Menu::new();
            for (i, (x, k)) in TERMS.iter().enumerate() {
                if i == 3 {
                    m = m.sep();
                }
                m = m.item(x, tr(k).text).checked(has(&search, x));
            }
            m.sep().item("clear", tr("browser.filter_clear").text)
        });
        match chosen.as_deref() {
            Some("clear") => t.search.clear(),
            Some(x) => {
                let mut w: Vec<&str> = t.search.split_whitespace().collect();
                // one kind at a time, used or unused
                let field = x.split(':').next().unwrap_or("");
                let was = w.contains(&x);
                w.retain(|y| y.split(':').next() != Some(field) || !y.contains(':'));
                if !was {
                    w.push(x);
                }
                t.search = w.join(" ");
            }
            None => {}
        }
    }
    fn search(ui: &mut Ui, t: &mut Tools, field: &RefCell<Option<WidgetId>>, w: f32) {
        let w = w.min(ui.avail().w).max(60.0);
        let a = ui.alloc(w, 22.0);
        let mut q = std::mem::take(&mut t.search);
        let o = SearchField::new("search").at(a).placeholder(tr("ui.search").text).show(ui, &mut q);
        *field.borrow_mut() = Some(o.id);
        t.search = q;
    }
    /// What is shown, in order.
    pub fn shown(&self) -> Vec<Obj> {
        self.list.as_ref().map(|c| c.v.to_vec()).unwrap_or_default()
    }
    /// A bin for a window of its own.
    pub fn of(bin: Id, project: &str) -> Pool {
        Pool { own: Some((bin, format!("bin.{project}.{bin}"))), open: bin, ..Default::default() }
    }
    /// What is in it, as it is looked at there: the panel of the pool stays at its bin.
    pub fn window(&mut self, ui: &mut Ui, s: &mut Session, cat: &Catalog, area: Rect) {
        let Some((bin, _)) = self.own.clone() else { return };
        self.load(ui);
        let kept = (s.media.bin, s.media.manual);
        (s.media.bin, s.media.manual) = (bin, self.tools.sort.first().is_some_and(|x| x.0 == "manual") && self.tools.search.trim().is_empty());
        let mut c = area;
        let bar = c.cut_t(dim::HEADER);
        let t = ui.theme;
        let hair = ui.draw.hair();
        ui.draw.rect(rect(bar.x, bar.b() - hair, bar.w, hair), t.line_soft);
        let cell = RefCell::new(std::mem::take(&mut self.tools));
        let field = RefCell::new(self.field);
        ui.row_right_in(bar.inset2(6.0, 3.0), |ui| {
            ui.gap(2.0);
            Pool::controls(ui, &cell, &field, true);
        });
        self.tools = cell.into_inner();
        self.field = field.into_inner();
        self.content(ui, s, cat, c);
        self.drops(ui, s, c, bin);
        self.popups(ui, s);
        self.save(ui);
        (s.media.bin, s.media.manual) = kept;
        // a bin that is opened in it is opened in the pool
        if self.open != bin {
            ui.post(OpenBin(self.open));
            self.open = bin;
        }
    }
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, cat: &Catalog, area: Rect, tools_in_header: bool) {
        self.load(ui);
        for r in ui.drain::<Reveal>() {
            self.show_object(s, r.0);
        }
        for x in ui.drain::<Show>() {
            if let Some(m) = s.f.p.media.get(&x.0) {
                self.open = m.bin;
                // (signs mean something in it)
                self.tools.search = m.name.split(|c: char| !c.is_alphanumeric() && !matches!(c, '.' | '_')).max_by_key(|w| w.len()).unwrap_or("").to_string();
                ui.relayout()
            }
        }
        if !ui.drain::<ResetView>().is_empty() {
            let search = std::mem::take(&mut self.tools.search);
            self.tools = Tools { search, ..Default::default() };
            ui.relayout();
        }
        s.media.manual = self.tools.sort.first().is_some_and(|x| x.0 == "manual") && self.tools.search.trim().is_empty();
        s.media.automatic = cat.automatic_seen(&s.f.p);
        s.media.sought.set(&self.tools.search);
        for b in ui.drain::<OpenBin>() {
            self.open = b.0;
            self.tools.search.clear();
            ui.relayout();
        }
        for c in ui.drain::<ShowColour>() {
            let p = ui.input.mouse;
            self.colour = Some((c.0, rect(p.x, p.y, 1.0, 1.0)));
            let id = ui.id_of("colour-pop");
            ui.open_popup(id, WidgetId::NONE);
        }
        let wide = area.w >= 400.0;
        let panes = if wide {
            Split::x("pool.split").pane(Pane::fixed((0.14 * ui.size().x).round().clamp(150.0, 320.0), 120.0, 480.0)).pane(Pane::flex(200.0)).show(ui, area)
        } else {
            Split::y("pool.rows").pane(Pane::fixed((0.30 * area.h).round().max(80.0), 60.0, area.h * 0.7)).pane(Pane::flex(100.0)).show(ui, area)
        };
        self.tree(ui, s, cat, panes[0]);
        let mut c = panes[1];
        if !tools_in_header {
            let bar = c.cut_t(dim::HEADER);
            let t = ui.theme;
            let hair = ui.draw.hair();
            ui.draw.rect(rect(bar.x, bar.b() - hair, bar.w, hair), t.line_soft);
            let cell = RefCell::new(std::mem::take(&mut self.tools));
            let field = RefCell::new(self.field);
            ui.row_right_in(bar.inset2(6.0, 3.0), |ui| {
                ui.gap(2.0);
                Pool::controls(ui, &cell, &field, true);
            });
            self.tools = cell.into_inner();
            self.field = field.into_inner();
        }
        if !cat.offline.is_empty() && self.open != smart::OFFLINE {
            let b = c.cut_t(28.0);
            let text = trf("browser.n_offline", &[("n", &cat.offline.len().to_string())]);
            let action = [tr("browser.show").text];
            if (Banner { kind: ToastKind::Error, text: &text, actions: &action, dismiss: false }).show(ui, b) == Some(0) {
                self.open = smart::OFFLINE;
            }
        }
        s.media.bin = if smart::is(self.open) || s.f.p.bins.iter().any(|b| b.id == self.open && (b.trash || !b.query.is_empty())) { 0 } else { self.open };
        if self.tools.search != self.last_search {
            self.last_search = self.tools.search.clone();
            ui.persist.set("browser/pool/last_search", self.tools.search.clone());
        }
        self.content(ui, s, cat, c);
        self.drops(ui, s, panes[1], self.open);
        self.popups(ui, s);
        self.save(ui);
    }
    /// Open the bin of an object and select it.
    fn show_object(&mut self, s: &mut Session, o: Obj) {
        match &o {
            Obj::Media(i) => {
                if let Some(m) = s.f.p.media.get(i) {
                    self.open = m.bin;
                }
            }
            Obj::Timeline(i) => {
                if let Some(q) = s.f.p.sequences.glance(i) {
                    self.open = q.bin;
                }
            }
            Obj::Bin(i) => {
                let up = s.f.p.bins.iter().find(|b| b.id == *i).map_or(0, |b| b.parent);
                self.closed.remove(&up);
                self.closed.remove(&if s.f.p.bins.iter().any(|b| b.id == *i && !b.query.is_empty()) { smart::ROOT } else { up });
                self.open = up;
            }
            _ => {}
        }
        // the bin that is open is in sight in the tree, whatever was folded over it
        let (mut up, mut n) = (self.open, 0);
        while let Some(b) = s.f.p.bins.iter().find(|b| b.id == up).filter(|_| n <= s.f.p.bins.len()) {
            (up, n) = (b.parent, n + 1);
            self.closed.remove(&up);
        }
        self.tools.search.clear();
        // what is shown as one of several selected ones leaves the others selected
        if !s.sel.contains(&o) {
            s.sel.replace(o.clone());
        }
        s.hold();
        self.reveal = Some(o);
    }
    // ---------------------------------------------------------------- tree
    fn tree(&mut self, ui: &mut Ui, s: &mut Session, cat: &Catalog, r: Rect) {
        let p = s.f.p.clone();
        ui.draw.rect(r, ui.theme.bg_panel);
        // (id, depth, has children)
        let mut rows: Vec<(Id, u16, Option<bool>)> = vec![];
        // however deep they lie inside each other: from a list, not from calls inside of calls
        let inside = pn_engine::files::bins_by_parent(&p);
        let walk = |root: Id, closed: &HashSet<Id>, out: &mut Vec<(Id, u16, Option<bool>)>, smart: bool| {
            let of = |parent: Id, depth: u16| inside.get(&parent).into_iter().flatten().filter(move |b| smart || b.query.is_empty()).rev().map(move |b| (b.id, depth)).collect::<Vec<_>>();
            let mut todo = of(root, 1);
            while let Some((id, depth)) = todo.pop() {
                let kids = inside.get(&id).is_some_and(|v| v.iter().any(|c| c.query.is_empty()));
                let open = !closed.contains(&id);
                out.push((id, depth, kids.then_some(open)));
                if kids && open {
                    todo.extend(of(id, depth.saturating_add(1)));
                }
            }
        };
        rows.push((0, 0, None));
        walk(0, &self.closed, &mut rows, false);
        let open = |id: Id| !self.closed.contains(&id);
        rows.push((smart::ROOT, 0, Some(open(smart::ROOT))));
        if open(smart::ROOT) {
            rows.push((smart::ALL, 1, None));
            for id in [smart::UNUSED, smart::OFFLINE, smart::UNSURE, smart::REJECTED] {
                let n = cat.count(&p, id);
                if n > 0 || self.open == id || id == smart::UNUSED {
                    rows.push((id, 1, None));
                }
            }
            if p.sequences.len() > 1 {
                rows.push((smart::TIMELINES, 1, None));
            }
            rows.push((smart::GENERATORS, 1, None));
            let mut own: Vec<&Bin> = p.bins.iter().filter(|b| !b.query.is_empty() && !cat.gone.contains(&b.id)).collect();
            own.sort_by_key(|b| if b.order == 0 { u32::MAX } else { b.order });
            rows.extend(own.iter().map(|b| (b.id, 1, None)));
        }
        if !cat.cameras.is_empty() {
            rows.push((smart::CAMERAS, 0, Some(open(smart::CAMERAS))));
            if open(smart::CAMERAS) {
                rows.extend(cat.cameras.iter().map(|c| (c.bin, 1, None)));
            }
        }
        if let Some(t) = cat.trash {
            let kids = p.bins.iter().any(|b| b.parent == t);
            rows.push((t, 0, kids.then(|| open(t))));
            if kids && open(t) {
                let mut inside = vec![];
                walk(t, &self.closed, &mut inside, true);
                rows.extend(inside);
            }
        }
        let names: Vec<String> = rows.iter().map(|x| bin_name(&p, Some(cat), x.0)).collect();
        let list: Vec<TreeRow<Obj>> = rows
            .iter()
            .zip(&names)
            .map(|((id, depth, open), name)| {
                let b = p.bins.iter().find(|b| b.id == *id);
                let icon = match *id {
                    0 => "project",
                    smart::CAMERAS => "camera",
                    smart::TIMELINES => "timeline",
                    smart::GENERATORS => "generator",
                    smart::OFFLINE => "offline",
                    i if cat.cameras.iter().any(|c| c.bin == i) => "camera",
                    i if smart::is(i) => "smart_bin",
                    _ if b.is_some_and(|b| b.trash) => "trash",
                    _ if b.is_some_and(|b| !b.query.is_empty()) => "smart_bin",
                    _ => "bin",
                };
                let n = if matches!(*id, smart::ROOT | smart::CAMERAS) { None } else { Some(cat.count(&p, *id)).filter(|n| *n > 0 || *id == smart::ALL) };
                TreeRow {
                    open: *open,
                    count: n,
                    chip: b.and_then(|b| card::label_color(ui.theme, b.label)),
                    bold: *id == self.open,
                    container: !smart::is(*id) && b.is_none_or(|b| b.query.is_empty()),
                    dim: cat.quiet.contains(id) && b.is_some_and(|b| !b.trash),
                    ..TreeRow::new(Obj::Bin(*id), *depth, icon, name)
                }
            })
            .collect();
        let mut sel = std::mem::replace(&mut s.sel, Selection::with_kind(Obj::kind_key));
        let out = TreeView::new("bins").verbs().show(ui, r, &list, &mut sel);
        s.sel = sel;
        for e in &out.events {
            match e {
                ItemEvent::Selected(_) => {
                    s.hold();
                    if let Some(Obj::Bin(id)) = s.sel.lead.clone() {
                        if id != smart::ROOT {
                            self.open = id;
                        }
                    }
                }
                ItemEvent::Open(Obj::Bin(id)) => self.open = *id,
                ItemEvent::Menu(k, _) => {
                    self.menu = k.clone();
                    let id = ui.id_of("tree-menu");
                    ui.open_context_menu(id);
                }
                ItemEvent::Verb(v) => {
                    crate::verbs::media::object(s, ui, v);
                }
                _ => {}
            }
        }
        if let Some((Obj::Bin(id), all)) = out.toggled {
            let close = !self.closed.contains(&id);
            let mut ids = vec![id];
            if all {
                let mut k = 0;
                while k < ids.len() {
                    let up = ids[k];
                    ids.extend(p.bins.iter().filter(|b| b.parent == up).map(|b| b.id));
                    k += 1;
                }
            }
            for i in ids {
                if close { self.closed.insert(i) } else { self.closed.remove(&i) };
            }
            ui.relayout();
        }
        if let Some(Obj::Bin(id)) = out.spring {
            self.closed.remove(&id);
        }
        // a closed bin opens under media that is dragged over it
        let over = out.hover.as_ref().and_then(|(o, _)| if let Obj::Bin(i) = o { Some(*i) } else { None }).filter(|i| self.closed.contains(i) && ui.dragged::<ObjDrag>().is_some());
        match (over, self.spring) {
            (Some(i), Some((j, at))) if i == j => {
                if ui.time() - at >= 0.6 {
                    self.closed.remove(&i);
                    self.spring = None;
                    ui.relayout();
                } else {
                    ui.repaint_after(0.1);
                }
            }
            (Some(i), _) => {
                self.spring = Some((i, ui.time()));
                ui.repaint_after(0.6);
            }
            (None, _) => self.spring = None,
        }
        let was = |o: &Obj| s.name(o);
        let renamed = out.renamed.map(|(o, name)| (was(&o), o, name));
        if let Some((_, Obj::Bin(id), name)) = renamed.filter(|x| !crate::said::needs_name(s, ui, &x.2, &x.0)) {
            let label = format!("{} · {name}", ui.cmds.label("object.edit"));
            s.run(ui, "media_set", json!({"op": "bin_set", "bin": format!("bin:{id}"), "name": name, "label": label}));
        }
        if let Some((moved, Obj::Bin(to), pos, _)) = out.moved {
            let parent = if pos == DropPos::Into { to } else { p.bins.iter().find(|b| b.id == to).map_or(0, |b| b.parent) };
            for o in moved {
                if let Obj::Bin(b) = o {
                    let Some(x) = p.bins.iter().find(|x| x.id == b).filter(|_| b != parent && !smart::is(parent)) else {
                        ui.held_back("that bin does not go there");
                        continue;
                    };
                    // beside another bin: there, not only in the same place
                    let mut ops = vec![];
                    if x.parent != parent {
                        ops.push(json!({"tool": "media_set", "args": {"op": "bin_set", "bin": format!("bin:{b}"), "parent": if parent == 0 { json!(0) } else { json!(format!("bin:{parent}")) }}}));
                    }
                    if pos != DropPos::Into && to != 0 && b != to && !smart::is(to) {
                        let key = if pos == DropPos::Before { "before" } else { "after" };
                        ops.push(json!({"tool": "media_set", "args": {"op": "order", "ids": [format!("bin:{b}")], key: format!("bin:{to}")}}));
                    }
                    if !ops.is_empty() {
                        let label = format!("{} · {}", tr("browser.order"), x.name);
                        s.run(ui, "batch", json!({"ops": ops, "label": label}));
                    } else {
                        ui.held_back("that bin is there already");
                    }
                }
            }
        }
        // media, timelines and files dropped on a bin
        if let Some((Obj::Bin(id), rr)) = out.hover {
            let takes = list.iter().any(|x| x.container && x.key == Obj::Bin(id));
            if takes {
                self.drops(ui, s, rr, id);
            }
        }
        let mid = ui.id_of("tree-menu");
        let m = self.menu.clone();
        if ui.popup_open(mid) {
            let menu = menus::menu(ui, s, m.as_ref());
            if let Some(v) = ui.context_menu_at(mid, || menu) {
                menus::run(ui, s, m.as_ref(), &v);
            }
        }
    }
    /// Objects and Finder files dropped into a bin.
    fn drops(&mut self, ui: &mut Ui, s: &mut Session, r: Rect, bin: Id) {
        let real = !smart::is(bin) && s.f.p.bins.iter().find(|b| b.id == bin).is_none_or(|b| b.query.is_empty());
        let target = if real { bin } else { 0 };
        if let Some(f) = ui.files_over(r) {
            ui.drop_outline(r);
            let n = f.paths.len();
            ui.drag_plate(&trf("browser.import_n", &[("n", &n.to_string()), ("bin", &bin_name(&s.f.p, None, target))]), false);
            super::take_files(ui);
            if f.dropped {
                let v: Vec<String> = f.paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
                crate::verbs::media::import(s, ui, v, target);
            }
            return;
        }
        let p = s.f.p.clone();
        let fits = |d: &ObjDrag| match d.kind() {
            Some(Kind::Media) => real && d.media().iter().any(|i| p.media.get(i).is_some_and(|m| m.bin != bin)),
            Some(Kind::Timeline) => real && d.0.iter().any(|o| if let Obj::Timeline(i) = o { p.sequences.glance(i).is_some_and(|q| q.bin != bin) } else { false }),
            Some(Kind::Bin) => real && d.0.iter().any(|o| if let Obj::Bin(i) = o { *i != bin && p.bins.iter().any(|b| b.id == *i && b.parent != bin) } else { false }),
            Some(Kind::File) => true,
            _ => false,
        };
        let Some(d) = ui.drop_target::<ObjDrag>(r, |d| fits(d)) else { return };
        if !d.over {
            return;
        }
        ui.drop_outline(r);
        let n = d.payload.0.len();
        let files = d.payload.kind() == Some(Kind::File);
        let key = if files { "browser.import_n" } else { "browser.move_n" };
        ui.drag_plate(&trf(key, &[("n", &n.to_string()), ("bin", &bin_name(&p, None, target))]), false);
        if !d.dropped {
            return;
        }
        if files {
            let v: Vec<String> = d.payload.0.iter().filter_map(|o| if let Obj::File(f) = o { Some(f.to_string()) } else { None }).collect();
            crate::verbs::media::import(s, ui, v, target);
        } else {
            move_to(s, ui, &d.payload.0, target);
        }
    }
    // ---------------------------------------------------------------- content
    fn objects(&mut self, s: &Session, cat: &Catalog) -> Arc<Vec<Obj>> {
        let t = &self.tools;
        let key = cat.list_key(&s.f.p, self.open, &t.search);
        if let Some(c) = &self.list {
            if c.key == key && c.bin == self.open && c.search == t.search && c.sort == t.sort {
                return c.v.clone();
            }
        }
        let v = Arc::new(cat.list(&s.f.p, self.open, &t.search, &t.sort));
        self.list = Some(Cached { key, bin: self.open, search: t.search.clone(), sort: t.sort.clone(), v: v.clone() });
        v
    }
    fn content(&mut self, ui: &mut Ui, s: &mut Session, cat: &Catalog, mut r: Rect) {
        // a bin that was removed
        let known = smart::is(self.open) || self.open == 0 || s.f.p.bins.iter().any(|b| b.id == self.open);
        if !known {
            self.open = 0;
        }
        if self.open == smart::CAMERAS && self.tools.search.is_empty() {
            return self.cameras(ui, s, cat, r);
        }
        if self.open == smart::OFFLINE && self.tools.search.is_empty() {
            return self.offline(ui, s, cat, r);
        }
        if let Some(c) = cat.cameras.iter().find(|c| c.bin == self.open).filter(|_| self.tools.search.is_empty() && r.w >= 360.0) {
            let top = r.cut_t(colour::strip_h(r.w));
            ui.draw.rect(top, ui.theme.bg_header);
            let hair = ui.draw.hair();
            let line = ui.theme.bg_app;
            ui.draw.rect(rect(top.x, top.b() - hair, top.w, hair), line);
            ui.scope("strip", |ui| colour::strip(ui, s, top, &c.key, c.ids.len()));
        }
        let list = self.objects(s, cat);
        if list.is_empty() {
            return self.empty(ui, s, r);
        }
        if self.tools.table { self.table(ui, s, cat, r, &list) } else { self.grid(ui, s, cat, r, &list) }
    }
    fn empty(&mut self, ui: &mut Ui, s: &mut Session, r: Rect) {
        // pressing the empty area clears the selection (G-17)
        let id = ui.make_id("empty");
        if ui.interact(r, id, Sense::CLICK).clicked {
            s.sel.clear();
        }
        if !self.tools.search.is_empty() {
            super::no_match(ui, r, &mut self.tools.search);
        } else if s.f.p.media.is_empty() && s.f.p.sequences.is_empty() {
            EmptyState { icon: "import", text: tr("browser.no_media").text, hint: "", cmds: &["media.import"] }.show(ui, r);
        } else {
            EmptyState { icon: "bin", text: tr("browser.empty_bin").text, hint: "", cmds: &[] }.show(ui, r);
        }
    }
    fn grid(&mut self, ui: &mut Ui, s: &mut Session, cat: &Catalog, r: Rect, list: &Arc<Vec<Obj>>) {
        let w = self.tools.size.round().min(r.w - 20.0);
        zoomable(ui, r, &mut self.tools.size);
        let mut sel = std::mem::replace(&mut s.sel, Selection::with_kind(Obj::kind_key));
        if let Some(o) = self.reveal.take() {
            // a changed lead scrolls to its card
            sel.lead = None;
            let _ = o;
        }
        let want = sel.iter().last().cloned();
        let mut rename = self.rename.take();
        let mut drag: Option<(Response, Obj)> = None;
        let mut hit = None;
        let mut heard = None;
        let mut typed = None;
        let mut placed = None;
        let manual = s.media.manual;
        let names = namer(s, list);
        let events = ThumbGrid::new("grid", w, w * 9.0 / 16.0 + card::footer_h(w)).names(&names).verbs().clears().show(ui, r, &**list, &mut sel, |ui, i, c, it| {
            let o = &list[i];
            ui.item_is(|| s.addr(o));
            let name = rename.as_mut().filter(|x| x.0 == *o).map(|x| &mut x.1);
            if manual {
                if let Some(x) = place_mark(ui, s, o, c, true) {
                    placed = Some(x);
                }
            }
            let done = match o {
                Obj::Media(id) => match s.f.p.media.get(id).cloned() {
                    Some(m) => {
                        let (h, f) = card::media(ui, s, cat, c, &m, it, name);
                        match h {
                            CardHit::Colour(at) => hit = Some((*id, at)),
                            CardHit::Listen(at) => heard = Some((*id, at)),
                            CardHit::None => {}
                        }
                        f
                    }
                    None => None,
                },
                o => other_card(ui, s, cat, c, o, it, name),
            };
            if done.is_some_and(|f| f.ended || f.cancelled) {
                typed = done;
            }
            if it.resp.drag_started && it.resp.button == MouseButton::Left {
                drag = Some((it.resp, o.clone()));
            }
        });
        if sel.lead.is_none() {
            sel.lead = want.filter(|o| sel.contains(o));
        }
        s.sel = sel;
        self.rename = rename;
        self.finish_rename(ui, s, typed);
        self.after(ui, s, events, drag, hit);
        if let Some((id, at)) = heard {
            crate::verbs::media::listen(s, ui, id, at);
        }
        if let Some((ids, to, after)) = placed {
            reorder(s, ui, &ids, to, after);
        }
    }
    fn table(&mut self, ui: &mut Ui, s: &mut Session, cat: &Catalog, r: Rect, list: &Arc<Vec<Obj>>) {
        let cols = columns();
        let mut sort = self.tools.sort.clone();
        let mut sel = std::mem::replace(&mut s.sel, Selection::with_kind(Obj::kind_key));
        let (mut rename, mut typing) = (self.rename.take(), self.typing.take());
        let (mut drag, mut hit, mut typed) = (None, None, None);
        let names = namer(s, list);
        let out = Table::new("table", &cols).row_h(24.0).names(&names).verbs().clears().show(ui, r, &**list, &mut sel, &mut sort, |ui, i, col, c, it| {
            let o = &list[i];
            if col == "name" {
                ui.item_is(|| s.addr(o));
                let name = rename.as_mut().filter(|x| x.0 == *o).map(|x| &mut x.1);
                if let Some(f) = name_cell(ui, s, cat, c, o, it, name).filter(|f| f.ended || f.cancelled) {
                    typed = Some(f);
                }
                if it.resp.drag_started && it.resp.button == MouseButton::Left {
                    drag = Some((it.resp, o.clone()));
                }
                return;
            }
            if let Obj::Media(id) = o
                && let Some(m) = s.f.p.media.get(id).cloned()
                && super::columns::show(ui, s, &mut typing, &m, col, c, it)
            {
                return;
            }
            let Some(h) = cell(ui, s, cat, c, o, col, it) else { return };
            if let Obj::Media(id) = o {
                hit = Some((*id, h));
            }
        });
        s.sel = sel;
        self.tools.sort = sort;
        (self.rename, self.typing) = (rename, typing);
        self.finish_rename(ui, s, typed);
        self.after(ui, s, out.events, drag, hit);
    }
    fn finish_rename(&mut self, ui: &mut Ui, s: &mut Session, typed: Option<Response>) {
        let Some(f) = typed else { return };
        let Some((o, name)) = self.rename.take() else { return };
        ui.relayout();
        let was = s.name(&o);
        if f.cancelled || crate::said::needs_name(s, ui, &name, &was) || name.trim().is_empty() || name == was {
            return;
        }
        rename(s, ui, &o, name.trim());
    }
    fn after(&mut self, ui: &mut Ui, s: &mut Session, events: Vec<ItemEvent<Obj>>, drag: Option<(Response, Obj)>, hit: Option<(Id, Rect)>) {
        let mid = ui.id_of("pool-menu");
        for e in events {
            match e {
                ItemEvent::Selected(_) => s.hold(),
                ItemEvent::Open(o) => self.open(ui, s, o),
                ItemEvent::Rename(o) => {
                    self.rename = Some((o.clone(), s.name(&o)));
                    ui.relayout();
                }
                ItemEvent::Verb(v) => {
                    crate::verbs::media::object(s, ui, &v);
                }
                ItemEvent::Menu(o, _) => {
                    self.menu = o.or(Some(Obj::Bin(self.open)));
                    ui.open_context_menu(mid);
                }
                ItemEvent::Create(_) => {}
            }
        }
        let m = self.menu.clone();
        if ui.popup_open(mid) {
            let menu = menus::menu(ui, s, m.as_ref());
            if let Some(v) = ui.context_menu_at(mid, || menu) {
                menus::run(ui, s, m.as_ref(), &v);
            }
        }
        if let Some((resp, o)) = drag {
            start_drag(ui, s, &resp, &o);
        }
        if let Some((id, at)) = hit {
            // the popover is for the selection when the pressed card is part of it
            let mut ids = s.ids(Kind::Media);
            if !ids.contains(&id) {
                ids = vec![id];
            }
            self.colour = Some((ids, at));
            let pid = ui.id_of("colour-pop");
            ui.open_popup(pid, WidgetId::NONE);
        }
    }
    fn open(&mut self, ui: &mut Ui, s: &mut Session, o: Obj) {
        match o {
            Obj::Bin(id) => {
                self.open = id;
                ui.relayout();
            }
            Obj::Media(id) => {
                s.click(Obj::Media(id), None);
                s.show_source(id);
            }
            // into the timeline, as from the library
            Obj::Preset(_) => super::apply::open(s, ui, &o),
            // an album opens on the Photo page
            Obj::Timeline(id) if s.f.p.sequences.glance(&id).is_some_and(|q| q.album) => {
                crate::verbs::view::go_page(s, ui, crate::session::Page::Photo);
                if s.seq().is_none_or(|q| q.id != id) {
                    let now = s.put_aside();
                    if s.take_up(id, None).is_ok() {
                        s.aside = now
                    }
                }
            }
            Obj::Timeline(id) => {
                let label = format!("{} · {}", ui.cmds.label("object.open"), s.name(&Obj::Timeline(id)));
                s.run(ui, "timeline", json!({"op": "activate", "timeline": format!("timeline:{id}"), "label": label}));
            }
            _ => {}
        }
    }
    fn popups(&mut self, ui: &mut Ui, s: &mut Session) {
        let id = ui.id_of("colour-pop");
        if !ui.popup_open(id) {
            self.colour = None;
            return;
        }
        if let Some((ids, at)) = self.colour.clone() {
            colour::popover(ui, s, id, at, &colour::Subject::Items(ids));
        }
    }
    // ---------------------------------------------------------------- cameras
    fn cameras(&mut self, ui: &mut Ui, s: &mut Session, cat: &Catalog, r: Rect) {
        if cat.cameras.is_empty() {
            return EmptyState { icon: "camera", text: tr("browser.no_cameras").text, hint: "", cmds: &["media.import"] }.show(ui, r);
        }
        let cams = cat.cameras.clone();
        let lib = s.app.engine.looks.library(&s.f.p);
        ScrollArea::vertical("cameras").gap(1.0).show(ui, r, |ui| {
            for c in &cams {
                let t = ui.theme;
                let h = colour::strip_h(ui.avail().w);
                let a = ui.alloc_fill(h);
                let hov = ui.over_free(a);
                let o = Obj::Bin(c.bin);
                let on = s.sel.contains(&o);
                ui.draw.rect(a, if on { t.bg_sel } else if hov { t.bg_hover } else { t.bg_panel });
                let id = ui.make_id(c.bin);
                let it = ui.press_row("cameras", a, id);
                if it.clicked {
                    s.sel.replace(o.clone());
                    s.hold();
                }
                if it.double_clicked || ui.pressed_by_key(id) {
                    self.open = c.bin;
                }
                ui.node(id, c.name().as_str(), a, Role::Row, &c.name(), |n| {
                    n.flag(Flags::SELECTED, on);
                });
                ui.scope(c.bin, |ui| colour::strip(ui, s, a, &c.key, c.ids.len()));
                if let Some(o) = colour::lut_status(lib.as_deref(), &c.key.space) {
                    let mut b = ui.alloc_fill(30.0);
                    ui.draw.rect(b, t.bg_panel);
                    b.cut_l(116.0);
                    b.cut_r(10.0);
                    let mut l = b;
                    let i = l.cut_l(16.0);
                    let (icon, ink, mut text) = o.says(t);
                    ui.draw.icon(i, icon, 12.0, ink);
                    if let colour::LutStatus::Missing(h) = &o {
                        text += &format!(" · {} {}", trf("colour.put", &[("file", h.example)]), h.folder);
                    }
                    ui.scope(("hint", c.bin), |ui| {
                        ui.row_right_in(l, |ui| {
                            ui.gap(4.0);
                            if let colour::LutStatus::Missing(h) = &o {
                                if let Some(page) = h.page && Button::new(tr("colour.page")).small().ghost().tip(page.url()).show(ui).clicked {
                                    colour::open_page(ui, page);
                                }
                                Button::cmd("lut.import").small().show(ui);
                            }
                            if !matches!(o, colour::LutStatus::Searching) && Button::new(tr("colour.folder")).small().show(ui).clicked {
                                o.show_folder(ui);
                            }
                            let rest = ui.avail();
                            ui.draw.text_elided(rest, &text, T10, t.text_2, Align::Left, Elide::Middle);
                        });
                    });
                }
            }
        });
    }
    // ---------------------------------------------------------------- offline
    fn offline(&mut self, ui: &mut Ui, s: &mut Session, cat: &Catalog, mut r: Rect) {
        let list: Vec<Obj> = cat.offline.iter().filter(|i| s.f.p.media.contains_key(i)).map(|i| Obj::Media(*i)).collect();
        if list.is_empty() {
            return EmptyState { icon: "check", text: tr("browser.none_offline").text, hint: "", cmds: &[] }.show(ui, r);
        }
        let ids: Vec<Id> = cat.offline.iter().copied().collect();
        if self.relink.asked != ids && self.relink.running.as_ref().is_none_or(|t| t.state() != crate::tasks::TaskState::Running) {
            self.relink.asked = ids;
            self.relink.running = Some(suggest(s, ui, self.relink.found.clone(), None));
        }
        // in folders that a person chose every file is looked into: by when it was recorded, too
        if let Some(chosen) = s.media.chosen.take() {
            if let Some(t) = &self.relink.running {
                t.cancel();
            }
            self.relink.running = Some(suggest(s, ui, self.relink.found.clone(), Some(chosen)));
        }
        let found = self.relink.found.lock().clone();
        let t = ui.theme;
        let sure: Vec<(Id, String)> = found.iter().filter_map(|(i, v)| v.first().filter(|c| c.sure()).map(|c| (*i, c.path.clone()))).filter(|x| cat.offline.contains(&x.0)).collect();
        let busy = self.relink.running.as_ref().filter(|t| t.state() == crate::tasks::TaskState::Running).cloned();
        let all = trf("browser.relink_found", &[("n", &sure.len().to_string())]);
        let count = trf("browser.n_offline", &[("n", &list.len().to_string())]);
        let status = busy.as_ref().map_or(count.clone(), |t| format!("{} {}", tr("browser.searching"), t.note()));
        // how many are offline is always whole: with little room it has a line of its own
        let word = |ui: &mut Ui, x: &str| ui.draw.text.width(x, T11.weight(500)).ceil() + 24.0;
        let need = word(ui, &count) + word(ui, &all) + word(ui, &ui.cmds.label("media.relink")) + 46.0;
        let mut line = (need > r.w).then(|| r.cut_t(24.0));
        if let Some(l) = &line {
            ui.draw.rect(*l, t.bg_header);
        }
        let bar = r.cut_t(dim::TOOL);
        ui.draw.rect(bar, t.bg_header);
        ui.row_right_in(bar.inset2(10.0, 7.0), |ui| {
            if Button::new(all.as_str()).key("relink-all").unavailable(sure.is_empty().then_some(tr("browser.nothing_found").text)).show(ui).clicked {
                relink_all(s, ui, &sure);
            }
            Button::cmd("media.relink").show(ui);
            let rest = ui.avail();
            let at = line.take().map_or(rest, |l| rect(l.x + 10.0, l.y + 5.0, l.w - 20.0, l.h - 5.0));
            ui.draw.text_elided(at, &status, T11, t.text_2, Align::Left, Elide::End);
            if ui.draw.text.width(&status, T11) > at.w {
                let id = ui.make_id("status");
                let o = ui.interact(at, id, Sense::HOVER);
                ui.tooltip(&o, &status, None, None);
            }
        });
        let mut sel = std::mem::replace(&mut s.sel, Selection::with_kind(Obj::kind_key));
        let mut one: Option<(Id, String)> = None;
        let names = namer(s, &Arc::new(list.clone()));
        let events = ListView::new("offline").names(&names).row_h(relink_row::height(r.w)).stripes().verbs().clears().show(ui, r, &list, &mut sel, |ui, i, rr, it| {
            let Obj::Media(id) = &list[i] else { return };
            let Some(m) = s.f.p.media.get(id) else { return };
            let cand = found.get(id).and_then(|v| v.first());
            if let (true, Some(x)) = (relink_row::row(ui, rr, m, cand, it), cand) {
                one = Some((*id, x.path.clone()));
            }
        });
        s.sel = sel;
        self.after(ui, s, events, None, None);
        if let Some((id, path)) = one {
            let label = format!("{} · {}", ui.cmds.label("media.relink"), s.name(&Obj::Media(id)));
            crate::verbs::media::background_then(s, ui, &label.clone(), "relink", "media_relink", json!({"op": "set", "id": format!("media:{id}"), "path": path, "label": label}), crate::verbs::media::After::Relinked(id));
        }
    }
}
/// Looks for the files of offline media on a thread.
fn suggest(s: &Session, ui: &Ui, out: Arc<parking_lot::Mutex<HashMap<Id, Vec<Candidate>>>>, chosen: Option<Vec<std::path::PathBuf>>) -> crate::tasks::Task {
    let p = s.f.p.clone();
    s.tasks.spawn(tr("browser.searching").text, "relink", ui.waker(), move |t| {
        let ids = pn_engine::relink::offline(&p);
        let by_time = chosen.is_some();
        let folders = chosen.unwrap_or_else(|| pn_engine::relink::likely_folders(&p, &ids));
        let (v, missed) = pn_engine::relink::search(&p, &ids, &folders, by_time, &|| t.cancelled(), &|n| t.progress(-1.0, &format!("{n}")));
        if let Some(x) = missed.first() {
            logd!("browser", "not searched: {missed:?}");
            t.progress(-1.0, &trf("browser.n_unreadable", &[("n", &missed.len().to_string()), ("name", &super::locations::place_name(&x.0)), ("why", &x.1)]));
        }
        let mut m: HashMap<Id, Vec<Candidate>> = HashMap::new();
        for c in v {
            m.entry(c.id).or_default().push(c);
        }
        if t.cancelled() {
            return Ok(());
        }
        // what was found elsewhere before stays unless this is better
        let mut g = out.lock();
        if !by_time {
            g.clear()
        }
        for (id, v) in m {
            let first = |v: &[Candidate]| v.first().map(|c| c.evidence);
            if g.get(&id).is_none_or(|old| first(old) < first(&v)) {
                g.insert(id, v);
            }
        }
        Ok(())
    })
}
fn relink_all(s: &mut Session, ui: &mut Ui, v: &[(Id, String)]) {
    let label = format!("{} · {}", ui.cmds.label("media.relink"), trf("browser.n_items", &[("n", &v.len().to_string())]));
    for part in v.chunks(400) {
        let ops: Vec<serde_json::Value> = part.iter().map(|(i, p)| json!({"tool": "media_relink", "args": {"op": "set", "id": format!("media:{i}"), "path": p}})).collect();
        crate::verbs::media::background(s, ui, &label, "relink", "batch", json!({"ops": ops, "label": label}));
    }
}
/// Card of a bin or timeline.
fn other_card(ui: &mut Ui, s: &mut Session, cat: &Catalog, r: Rect, o: &Obj, it: &ItemOut, rename: Option<&mut String>) -> Option<Response> {
    let name = bin_or_name(s, cat, o);
    match o {
        Obj::Timeline(id) => {
            // (seen at a glance: a card in sight is no reason to read a timeline)
            let q = s.f.p.sequences.glance(id)?;
            let h = card::px(ui, r.w * 9.0 / 16.0);
            let tex = timeline_picture(ui, s, &q, h);
            // an album is its photos
            if q.album {
                return card::plain(ui, r, "gallery", &name, &crate::photo_parts::photos(photos_of(s, *id)), tex.as_ref(), it, rename);
            }
            let frames = q.rate.to_frame_round(q.duration);
            let meta = format!("{} · {} · {}", q.rate.timecode(frames, q.drop_frame), q.rate, crate::bars::frame_text(q.stored(), q.pixels));
            card::plain(ui, r, if q.multicam { "multicam" } else { "timeline" }, &name, &meta, tex.as_ref(), it, rename)
        }
        Obj::Bin(id) => {
            let n = cat.count(&s.f.p, *id);
            card::plain(ui, r, if smart::is(*id) { "smart_bin" } else { "bin" }, &name, &trf("browser.n_items", &[("n", &n.to_string())]), None, it, rename)
        }
        Obj::Preset(_) => {
            let h = card::px(ui, r.w * 9.0 / 16.0);
            let tex = generator_picture(s, o, h);
            looked_at(ui, s, o, it);
            card::plain(ui, r, "generator", &name, &length_of_generator(s), tex.as_ref(), it, rename)
        }
        _ => None,
    }
}
fn bin_or_name(s: &Session, cat: &Catalog, o: &Obj) -> String {
    match o {
        Obj::Bin(id) => bin_name(&s.f.p, Some(cat), *id),
        o => s.name(o),
    }
}
/// What a generator makes, as the library shows it. (An adjustment makes nothing of its own.)
fn generator_picture(s: &Session, o: &Obj, h: u32) -> Option<pn_gpu::Tex> {
    super::previews::Previews::default().picture(s, o, h, 0.0, Prio::Visible)
}
/// The choice under the pointer is seen in the viewer (G-81), as in the library.
fn looked_at(ui: &mut Ui, s: &mut Session, o: &Obj, it: &ItemOut) {
    if it.resp.hovered {
        s.hover_preset(ui, None, o, crate::moving::By::Pointer);
    }
}
fn length_of_generator(s: &Session) -> String {
    let r = s.seq().map_or(s.f.p.default_rate, |q| q.rate);
    r.timecode(r.to_frame_round(super::library::LENGTH), false)
}
/// A timeline as its picture shows it, and as it is now.
struct Rest {
    shown: SequenceRef,
    next: SequenceRef,
    since: f64,
}
/// The photos of an album.
fn photos_of(s: &Session, album: Id) -> usize {
    let still = |m: Id| s.f.p.media.get(&m).is_some_and(|m| m.info.is_still());
    match s.f.p.sequences.is_read(&album) {
        true => s.f.p.seq(album).map_or(0, |q| q.video.iter().flat_map(|t| &t.clips).filter(|c| still(c.media)).count()),
        false => s.f.p.sequences.clip_uses(&album).iter().filter(|u| u.picture && still(u.media)).count(),
    }
}
/// What the files are that one shows, also within what it shows (`reached::used`), of one that is as its file has it.
fn files_of(p: &Project, id: Id, seen: &mut Vec<Id>, files: &mut u64) {
    if seen.contains(&id) {
        return;
    }
    seen.push(id);
    let mut one = |m: Id| if let Some(m) = p.media.get(&m) { *files = hash64(&m.info.stamp().to_le_bytes(), *files) };
    let uses = p.sequences.clip_uses(&id);
    let mut inside = vec![];
    for u in uses.iter().filter(|u| u.picture) {
        u.all.iter().for_each(|m| one(*m));
        for g in u.comps.iter().filter_map(|i| p.comp(*i)) {
            let (media, timelines) = g.sources();
            media.into_iter().collect::<std::collections::BTreeSet<_>>().into_iter().for_each(&mut one);
            inside.extend(timelines);
        }
        inside.extend((u.nests != 0).then_some(u.nests));
    }
    inside.sort_unstable();
    inside.into_iter().for_each(|i| files_of(p, i, seen, files))
}
/// A frame of a timeline: the one a third in. One that is as its file has it is read apart for it, where the picture is made, and stays unread here.
fn timeline_picture(ui: &mut Ui, s: &Session, g: &pn_model::timelines::Glance, h: u32) -> Option<pn_gpu::Tex> {
    if g.duration <= Time::ZERO {
        return None;
    }
    if let Some(mark) = s.f.p.sequences.mark(&g.id) {
        let mut files = 0;
        files_of(&s.f.p, g.id, &mut vec![], &mut files);
        let mut k = StableHasher::default();
        std::hash::Hash::hash(&("as its file has it", g.id, mark, files), &mut k);
        let (p, id, t) = (s.f.p.clone(), g.id, g.duration / 3);
        return s.app.engine.thumbs.draft(std::hash::Hasher::finish(&k), h, Prio::Ahead, move || {
            let p = Arc::new(Project { sequences: p.sequences.detached(), ..(*p).clone() });
            let q = p.seq(id).cloned().context("the timeline is gone")?;
            Ok((p, q, t, None))
        });
    }
    let q = &s.f.p.seq(g.id)?.clone();
    // made again when the timeline has been left alone for a moment, not with every step of a drag
    let now = ui.time();
    let wait = s.dragging() || s.f.playing;
    let (q, again) = {
        let r = ui.state::<HashMap<Id, Rest>>(WidgetId::new("timeline-pictures")).entry(q.id).or_insert_with(|| Rest { shown: q.clone(), next: q.clone(), since: now });
        if !Arc::ptr_eq(&r.next, q) {
            r.next = q.clone();
            r.since = now;
        }
        let pending = !Arc::ptr_eq(&r.next, &r.shown);
        if pending && !wait && now - r.since > 0.8 {
            r.shown = r.next.clone();
        }
        (r.shown.clone(), pending)
    };
    if again && !wait {
        ui.repaint_after(0.85);
    }
    let q = &q;
    let mut k = StableHasher::default();
    // (and of which recordings: a timeline whose media are replaced is the same object)
    let mut files = 0u64;
    pn_engine::reached::used(&s.f.p, q, Time::ZERO, q.duration(), &mut |u| {
        if u.video && let Some(m) = s.f.p.media.get(&u.clip.media) {
            files = hash64(&m.info.stamp().to_le_bytes(), files)
        }
    });
    std::hash::Hash::hash(&(q.id, crate::number::number(q), files), &mut k);
    let key = std::hash::Hasher::finish(&k);
    s.app.engine.thumbs.timeline(key, &s.f.p, q, q.duration() / 3, None, h, Prio::Ahead)
}
fn name_cell(ui: &mut Ui, s: &mut Session, cat: &Catalog, r: Rect, o: &Obj, it: &ItemOut, rename: Option<&mut String>) -> Option<Response> {
    let t = ui.theme;
    let mut c = r;
    let pic = c.cut_l(36.0);
    let pic = rect(pic.x - 4.0, pic.cy() - 10.0, 36.0, 20.0);
    c.cut_l(4.0);
    let mut ink = t.promote_if(t.text_1, it.lit);
    let name = bin_or_name(s, cat, o);
    match o {
        Obj::Media(id) => {
            let m = s.f.p.media.get(id)?.clone();
            card::face(ui, s, pic, &m, cat.is_offline(&m));
            if let Some(k) = card::label_color(ui.theme, m.label) {
                ui.draw.rect(rect(pic.x - 4.0, r.y, 3.0, r.h), k);
            }
            if !m.flags.is_empty() {
                c.cut_l(crate::timeline::flag::draw(ui, c.x, c.cy(), &m.flags, t.bg_panel, t.text_1) + 2.0);
            }
            if m.rating < 0 {
                ink = t.text_4;
            }
            if s.source.media == *id {
                let w = ui.draw.text.width(tr("browser.source").text, T10.weight(500)).ceil() + 8.0;
                let b = c.cut_r(w);
                ui.badge(b.x, b.cy(), tr("browser.source").text, None);
                c.cut_r(4.0);
            }
            for (on, icon, ink) in [(cat.is_offline(&m), "offline", t.err), (crate::replaced::marked(&m) || crate::replaced::grew(&m), "warning", t.warn), (m.proxy_gone || !m.proxy().is_empty(), "proxy", if m.proxy_gone { t.warn } else if s.toggles.proxy { t.accent } else { t.text_3 })] {
                if on {
                    let b = c.cut_r(14.0);
                    ui.draw.icon(b, icon, 12.0, ink);
                }
            }
        }
        Obj::Timeline(id) => {
            let q = s.f.p.sequences.glance(id)?;
            let h = card::px(ui, 20.0);
            let tex = timeline_picture(ui, s, &q, h);
            match &tex {
                Some(x) => {
                    card::picture(ui, pic, Some(x));
                }
                None => ui.draw.icon(pic, if q.album { "gallery" } else { "timeline" }, 14.0, t.text_2),
            }
        }
        Obj::Preset(_) => {
            let tex = generator_picture(s, o, card::px(ui, 20.0));
            looked_at(ui, s, o, it);
            match &tex {
                Some(x) => {
                    card::picture(ui, pic, Some(x));
                }
                None => ui.draw.icon(pic, "generator", 14.0, t.text_2),
            }
        }
        _ => ui.draw.icon(pic, "bin", 14.0, t.text_2),
    }
    card::name_line(ui, c, &name, rename, ink, T11)
}
/// One cell; returns the rect of the colour mark when it was pressed.
fn cell(ui: &mut Ui, s: &mut Session, cat: &Catalog, r: Rect, o: &Obj, col: &str, it: &ItemOut) -> Option<Rect> {
    let t = ui.theme;
    let (one, two) = (t.promote_if(t.text_2, it.lit), t.promote_if(t.text_3, it.lit));
    let num = |ui: &mut Ui, x: &str| {
        ui.draw.text_elided(r, x, N11, one, Align::Right, Elide::End);
    };
    let text = |ui: &mut Ui, x: &str| {
        ui.draw.text_elided(r, x, T11, one, Align::Left, Elide::End);
    };
    let m = match o {
        Obj::Media(id) => s.f.p.media.get(id)?.clone(),
        Obj::Timeline(id) => {
            let q = s.f.p.sequences.glance(id)?;
            match col {
                "dur" if q.album => num(ui, &crate::photo_parts::photos(photos_of(s, *id))),
                "rate" | "res" if q.album => {}
                "kind" if q.album => text(ui, pn_ui::i18n::tr("gallery.album").text),
                "dur" => num(ui, &q.rate.timecode(q.rate.to_frame_round(q.duration), q.drop_frame)),
                "rate" => num(ui, &q.rate.to_string()),
                "res" => num(ui, &crate::bars::frame_text(q.stored(), q.pixels)),
                "kind" => text(ui, Kind::Timeline.name()),
                _ => {}
            }
            return None;
        }
        Obj::Preset(_) => {
            match col {
                "dur" => num(ui, &length_of_generator(s)),
                "kind" => text(ui, tr("browser.generator").text),
                _ => {}
            }
            return None;
        }
        Obj::Bin(id) => {
            if col == "kind" {
                text(ui, Kind::Bin.name());
            } else if col == "dur" {
                let n = cat.count(&s.f.p, *id);
                num(ui, &trf("browser.n_items", &[("n", &n.to_string())]));
            }
            return None;
        }
        _ => return None,
    };
    let meta = |k: &str| m.info.meta.get(k).map(String::as_str).unwrap_or("");
    match col {
        "dur" => num(ui, &card::length(&m)),
        "rate" => num(ui, &card::rate_text(&m)),
        "res" => {
            if let Some(v) = m.info.video.first() {
                num(ui, &format!("{} × {}", v.width, v.height))
            }
        }
        "codec" => text(ui, &codec_of(&m)),
        "camera" => text(ui, m.info.camera()),
        "space" => {
            let v = m.info.video.first()?;
            if v.codec == "image" {
                text(ui, &short_space(m.color_space()));
                return None;
            }
            let st = card::State { text: short_space(m.color_space()), icon: "", unsure: super::catalog::unsure(&m), of: m.name.to_string() };
            let mut l = r;
            let o = card::state_mark(ui, &mut l, &st, it, one, T11, true);
            if o.clicked {
                return Some(o.rect);
            }
        }
        "transform" => {
            if !m.info.has_video() || m.info.is_still() {
                return None;
            }
            let pl = s.f.p.resolve_pipeline(None, Some(&m));
            let mut x = match pl.mode {
                PipelineMode::Lut => colour::lut_name(&pl.lut),
                PipelineMode::Bypass => tr("colour.bypass").text.to_string(),
                _ => tr("colour.managed").text.to_string(),
            };
            if !pl.look.is_empty() {
                x = format!("{x} + {}", colour::lut_name(&pl.look));
            }
            let l = colour::level_of(&s.f.p, &m);
            let id = it.resp.id.child("transform");
            let o = ui.interact(r, id, if it.lit { Sense::PART } else { Sense::CLICK });
            let ink = if o.hovered { t.text_1 } else if l == colour::Level::Project { two } else { one };
            ui.draw.text_elided(r, &x, T11, ink, Align::Left, Elide::End);
            ui.tooltip(&o, colour::level_text(l), None, None);
            ui.node(id, "transform", r, Role::Button, &x, |_| {});
            if o.clicked {
                return Some(r);
            }
        }
        "used" => {
            let n = cat.used(m.id);
            if n > 0 {
                num(ui, &format!("×{n}"))
            }
        }
        "rating" => {
            if m.rating < 0 {
                ui.draw.icon(rect(r.x, r.y, 12.0, r.h), "reject", 12.0, t.warn);
            }
            for i in 0..m.rating.max(0) {
                ui.draw.icon(rect(r.x + i as f32 * 12.0, r.y, 12.0, r.h), "star_filled", 10.0, one);
            }
        }
        "label" => {
            if let Some(c) = card::label_color(ui.theme, m.label) {
                ui.draw.rrect(rect(r.x, r.cy() - 4.0, 8.0, 8.0), R2, c);
                ui.draw.text_elided(rect(r.x + 12.0, r.y, r.w - 12.0, r.h), card::label_name(m.label), T11, one, Align::Left, Elide::End);
            }
        }
        "date" => num(ui, &date_of(&m)),
        "reel" => text(ui, &m.info.reel),
        "tc" => {
            if let (Some(tc), Some(rate)) = (m.info.start_tc, m.info.tc_rate) {
                num(ui, &rate.timecode(tc, m.info.drop_frame))
            }
        }
        "iso" => num(ui, meta("iso")),
        "shutter" => num(ui, meta("shutter")),
        "aperture" => num(ui, meta("aperture")),
        "lens" => text(ui, meta("lens")),
        "audio" => {
            let n: u32 = m.info.audio.iter().map(|a| a.channels).sum();
            if n > 0 {
                let rate = m.info.audio[0].sample_rate as f32 / 1000.0;
                num(ui, &format!("{n} × {rate} kHz"))
            }
        }
        "size" => num(ui, &pn_engine::ingest::size(m.info.file_size)),
        "notes" => text(ui, &m.notes),
        "keys" => text(ui, &m.keywords.join(", ")),
        "path" => {
            ui.draw.text_elided(r, &m.path, T11, two, Align::Left, Elide::Middle);
        }
        "bin" => text(ui, &bin_name(&s.f.p, Some(cat), m.bin)),
        "kind" => text(ui, tr(if m.info.is_still() { "browser.kind_image" } else if m.info.has_video() { "browser.kind_video" } else { "browser.kind_audio" }).text),
        _ => {}
    }
    None
}
pub fn col_title(k: &str) -> &'static str {
    tr(match k {
        "name" => "browser.col.name",
        "dur" => "browser.col.dur",
        "rate" => "browser.col.rate",
        "res" => "browser.col.res",
        "codec" => "browser.col.codec",
        "camera" => "browser.col.camera",
        "space" => "browser.col.space",
        "transform" => "browser.col.transform",
        "used" => "browser.col.used",
        "rating" => "browser.col.rating",
        "label" => "browser.col.label",
        "date" => "browser.col.date",
        "reel" => "browser.col.reel",
        "tc" => "browser.col.tc",
        "iso" => "browser.col.iso",
        "shutter" => "browser.col.shutter",
        "aperture" => "browser.col.aperture",
        "lens" => "browser.col.lens",
        "audio" => "browser.col.audio",
        "size" => "browser.col.size",
        "notes" => "browser.col.notes",
        "keys" => "browser.col.keys",
        "path" => "browser.col.path",
        "bin" => "browser.col.bin",
        "scene" => "browser.col.scene",
        "shot" => "browser.col.shot",
        "take" => "browser.col.take",
        "flags" => "browser.col.flags",
        "manual" => "browser.col.manual",
        _ => "browser.col.kind",
    })
    .text
}
fn columns() -> Vec<Col<'static>> {
    let c = |k: &'static str, w: f32| Col::new(k, col_title(k), w);
    vec![
        c("name", 240.0),
        c("dur", 92.0).numeric(),
        c("rate", 64.0).numeric(),
        c("res", 100.0).numeric(),
        c("codec", 84.0),
        c("camera", 120.0),
        c("space", 124.0),
        c("transform", 140.0),
        c("used", 56.0).numeric(),
        c("rating", 76.0),
        c("label", 84.0),
        c("flags", 64.0),
        c("date", 120.0).numeric(),
        c("iso", 56.0).numeric(),
        c("audio", 84.0).numeric(),
        c("size", 72.0).numeric(),
        c("notes", 160.0),
        c("bin", 110.0).hidden(),
        c("kind", 84.0).hidden(),
        c("tc", 92.0).numeric().hidden(),
        c("reel", 80.0).hidden(),
        c("scene", 64.0).hidden(),
        c("shot", 64.0).hidden(),
        c("take", 64.0).hidden(),
        c("shutter", 72.0).numeric().fixed_order().hidden(),
        c("aperture", 64.0).numeric().fixed_order().hidden(),
        c("lens", 180.0).hidden(),
        c("keys", 140.0).hidden(),
        c("path", 320.0).hidden(),
    ]
}
/// Drag of the selection that contains `o`.
pub fn start_drag(ui: &mut Ui, s: &mut Session, resp: &Response, o: &Obj) {
    let v: Vec<Obj> = if s.sel.contains(o) { s.sel.to_vec() } else { vec![o.clone()] };
    let pics: Vec<pn_gpu::Tex> = v
        .iter()
        .filter(|o| matches!(o, Obj::Media(_) | Obj::Preset(_)))
        .take(3)
        .filter_map(|o| match o {
            Obj::Media(i) => {
                let m = s.f.p.media.get(i)?;
                s.app.engine.thumbs.media(&s.f.p, m, None, card::poster(m), card::px(ui, 63.0), Prio::Pointer)
            }
            o => generator_picture(s, o, card::px(ui, 63.0)),
        })
        .collect();
    let icon = match o.kind() {
        Kind::Bin => "bin",
        Kind::Timeline => "timeline",
        Kind::Preset => super::library::icon_of(o),
        Kind::Media => match o {
            Obj::Media(i) if s.f.p.media.get(i).is_some_and(|m| !m.info.has_video()) => "waveform",
            _ => "film",
        },
        _ => "folder",
    };
    let files: Vec<std::path::PathBuf> = v.iter().filter_map(|o| if let Obj::Media(i) = o { s.f.p.media.get(i).map(|m| m.path.clone().into()) } else { None }).collect();
    let (name, n) = (s.name(o), v.len());
    ui.drag_source(resp, || ObjDrag(v), card::drag_stack(pics, icon, name, n));
    if !files.is_empty() {
        ui.drag_source_files(resp, || files);
    }
}
/// Names of the objects of a list, for automation paths and people who listen.
fn namer(s: &Session, list: &Arc<Vec<Obj>>) -> impl Fn(usize) -> String + 'static {
    let (p, list) = (s.f.p.clone(), list.clone());
    move |i| match &list[i] {
        Obj::Bin(b) => bin_name(&p, None, *b),
        o => o.name(&p, None),
    }
}
/// While media is dragged over a card in manual order: the line where it would go. Some = dropped (what, beside which item, after it).
fn place_mark(ui: &mut Ui, s: &Session, o: &Obj, r: Rect, across: bool) -> Option<(Vec<Id>, Id, bool)> {
    let Obj::Media(to) = o else { return None };
    let d = ui.dragged::<ObjDrag>()?;
    let ids = d.media();
    let bin = s.f.p.media.get(to)?.bin;
    if ids.is_empty() || ids.contains(to) || !ids.iter().all(|i| s.f.p.media.get(i).is_some_and(|m| m.bin == bin)) {
        return None;
    }
    let after = if across { ui.input.mouse.x > r.cx() } else { ui.input.mouse.y > r.cy() };
    let x = ui.drop_target::<ObjDrag>(r.inset2(-4.0, -4.0), |_| true)?;
    if !x.over {
        return None;
    }
    let c = ui.theme.accent;
    let at = if after { r.r() + 4.0 } else { r.x - 4.0 };
    ui.overlay(move |ui| {
        ui.draw.rect(rect(at - 1.0, r.y, 2.0, r.h), c);
        ui.draw.circle(vec2(at, r.y), 2.5, c);
    });
    x.dropped.then_some((ids, *to, after))
}
fn reorder(s: &mut Session, ui: &mut Ui, ids: &[Id], to: Id, after: bool) {
    let a: Vec<String> = ids.iter().map(|i| format!("media:{i}")).collect();
    let key = if after { "after" } else { "before" };
    let label = tr("browser.order").text;
    s.run(ui, "media_set", json!({"op": "order", "ids": a, key: format!("media:{to}"), "label": label}));
}
/// Media, timelines and bins go into a bin.
pub fn move_to(s: &mut Session, ui: &mut Ui, v: &[Obj], bin: Id) {
    let label = format!("{} · {}", tr("browser.move"), bin_name(&s.f.p, None, bin));
    let trash = s.f.p.bins.iter().any(|b| b.id == bin && b.trash);
    let to = if bin == 0 { json!(0) } else { json!(format!("bin:{bin}")) };
    let bins: Vec<Id> = v.iter().filter_map(|o| if let Obj::Bin(b) = o { Some(*b) } else { None }).collect();
    if !bins.is_empty() {
        for b in bins {
            s.run(ui, "media_set", json!({"op": "bin_set", "bin": format!("bin:{b}"), "parent": to, "label": label}));
        }
        return;
    }
    let ids: Vec<String> = v
        .iter()
        .filter_map(|o| match o {
            Obj::Media(i) => Some(format!("media:{i}")),
            Obj::Timeline(i) => Some(format!("timeline:{i}")),
            _ => None,
        })
        .collect();
    if ids.is_empty() {
        return;
    }
    let op = if trash { "trash" } else { "bin_move" };
    s.run(ui, "media_set", json!({"op": op, "ids": ids, "bin": to, "label": label}));
}
/// New name for anything in the browser.
pub fn rename(s: &mut Session, ui: &mut Ui, o: &Obj, name: &str) {
    if let Obj::Preset(_) = o {
        return crate::verbs::media::name_item(s, ui, o, name);
    }
    let label = format!("{} · {name}", ui.cmds.label("object.edit"));
    let (tool, a) = match o {
        Obj::Media(i) => ("media_set", json!({"op": "set", "ids": [format!("media:{i}")], "values": {"name": name}, "label": label})),
        Obj::Bin(i) => ("media_set", json!({"op": "bin_set", "bin": format!("bin:{i}"), "name": name, "label": label})),
        Obj::Timeline(i) => ("timeline", json!({"op": "rename", "timeline": format!("timeline:{i}"), "name": name, "label": label})),
        Obj::Still(i) => ("still", json!({"op": "set", "id": format!("still:{i}"), "name": name, "label": label})),
        _ => return,
    };
    s.run(ui, tool, a);
}
/// Pinch and ⌘-scroll change the card size (G-23, 7.3).
pub fn zoomable(ui: &mut Ui, r: Rect, size: &mut f32) {
    let id = ui.make_id("zoom");
    let o = ui.interact(r, id, Sense(Sense::SCROLL.0 | Sense::ZOOM.0 | Sense::THROUGH.0));
    let mut k = 1.0;
    if o.zoom != 0.0 {
        k *= 1.0 + o.zoom;
    }
    let m = ui.scroll_mods();
    if o.scroll.y != 0.0 && (m.cmd() || m.alt()) {
        k *= (o.scroll.y * 0.004).exp();
    }
    // the same commands zoom whatever panel the pointer is over (G-15)
    if ui.over(r) {
        if ui.command("view.zoomIn") {
            k *= 1.2;
        }
        if ui.command("view.zoomOut") {
            k /= 1.2;
        }
        if ui.command("view.fit") {
            k = card::SIZES[1] / *size;
        }
    }
    if k != 1.0 {
        let was = std::mem::replace(size, (*size * k).clamp(card::SIZES[0], card::SIZES[2]));
        if *size != was {
            ui.moved();
        }
        ui.relayout();
    }
}
/// Slider without label and number, for headers.
pub fn card_slider(ui: &mut Ui, r: Rect, d: &ParamDesc, v: &mut f32) {
    let t = ui.theme;
    let id = ui.make_id(d.id);
    let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG | Sense::VALUE);
    ui.put_back(&o, v);
    let k = ui.nudged(id);
    if k != 0.0 {
        *v = (*v + k * 4.0).clamp(d.smin, d.smax);
        ui.relayout();
    }
    if o.double_clicked {
        *v = d.def[0];
        ui.relayout();
    }
    let track = rect(r.x + 4.0, r.cy() - 1.5, r.w - 8.0, 3.0);
    let f = |v: f32| (v - d.smin) / (d.smax - d.smin);
    if o.dragging {
        let mut n = *v + o.delta.x / track.w * (d.smax - d.smin) * if ui.input.mods.shift() { 0.1 } else { 1.0 };
        if ui.input.mods.cmd() {
            n = card::SIZES.into_iter().min_by(|a, b| (a - n).abs().total_cmp(&(b - n).abs())).unwrap_or(n);
        }
        *v = n.clamp(d.smin, d.smax);
        ui.relayout();
    }
    let line = ui.surface().line;
    ui.draw.rrect(track, 1.5, line);
    let x = track.x + track.w * f(*v);
    let c = if o.held { t.accent } else if o.hovered { t.text_2 } else { t.fill_rest };
    ui.draw.rrect(rect(track.x, track.y, x - track.x, 3.0), 1.5, c);
    let (w, h) = if o.held { (3.0, 15.0) } else if o.hovered { (6.0, 14.0) } else { (5.0, 13.0) };
    ui.draw.slit(vec2(x, r.cy()), w, h, if o.held { t.accent } else { t.text_1 }, None);
    ui.tooltip(&o, d.name, None, None);
    let val = format!("{v:.0}");
    ui.node(id, d.id, r, Role::Slider, d.name, |n| {
        n.value(val);
    });
}
