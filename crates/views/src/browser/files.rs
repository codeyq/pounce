//! Files on disks (4.5 ME2): path, grid, strip and list, sort, filter, search, what is imported already; looked at in the viewer without importing.
//! Below it the ingest bar: checksum, destination, copy and import.
use super::card;
use super::catalog::Catalog;
use super::{find, library, menus, pool};
use crate::objects::*;
use crate::session::Session;
use crate::tasks::TaskState;
use crate::verbs::media;
use pn_base::{StableHasher, Time};
use pn_engine::files::{Entry, EntryKind, Listing, natural_cmp};
use pn_engine::hash::Verify;
use pn_engine::looks::short_space;
use pn_engine::thumbs::Prio;
use pn_model::MediaItem;
use pn_ui::prelude::*;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

type Id = pn_base::Id;
type WidgetId = pn_ui::prelude::Id;
/// Ask the file view for its path field.
pub struct EditPath;
/// Ask the file view to open a file or folder.
pub struct OpenFile(pub String);
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Grid,
    Strip,
    List,
}
#[derive(Clone, Debug, PartialEq)]
struct Tools {
    view: View,
    size: f32,
    search: String,
    sort: Sort,
    /// "", "video", "audio", "image"
    kind: &'static str,
    /// Without what is imported already.
    fresh: bool,
    /// Everything below, without folders.
    deep: bool,
}
impl Default for Tools {
    fn default() -> Self {
        Tools { view: View::Grid, size: card::SIZES[1], search: String::new(), sort: vec![("name".into(), false)], kind: "", fresh: false, deep: false }
    }
}
struct Cached {
    key: u64,
    entries: Arc<Vec<Entry>>,
    keys: Arc<Vec<Obj>>,
    at: Arc<HashMap<Arc<str>, usize>>,
    bytes: u64,
}
#[derive(Default)]
pub struct Files {
    tools: Tools,
    loaded: bool,
    list: Option<Cached>,
    /// The folder before the search or the last one opened, for the way back.
    menu: Option<Obj>,
    field: Option<WidgetId>,
    /// The path while it is typed.
    typing: Option<String>,
}
/// Media item made from a file, if it is in the project.
pub fn imported(s: &Session, path: &str) -> Option<Id> {
    s.f.p.media.values().find(|m| m.path == path).map(|m| m.id)
}
impl Files {
    fn load(&mut self, ui: &mut Ui, s: &mut Session) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        let p = &ui.persist;
        self.tools.view = match p.get("browser/files/view") {
            Some("strip") => View::Strip,
            Some("list") => View::List,
            _ => View::Grid,
        };
        self.tools.size = p.f32("browser/files/size").unwrap_or(card::SIZES[1]).clamp(card::SIZES[0], card::SIZES[2]);
        if s.media.folder.as_os_str().is_empty() {
            s.media.folder = match p.get("browser/files/dir") {
                Some(d) => PathBuf::from(d),
                // where the newest media came from
                None => s.f.p.media.values().next_back().and_then(|m| Path::new(&m.path).parent()).map(Path::to_path_buf).unwrap_or_default(),
            };
        }
    }
    fn save(&self, ui: &mut Ui, s: &Session) {
        let v = match self.tools.view {
            View::Grid => "grid",
            View::Strip => "strip",
            View::List => "list",
        };
        ui.persist.set("browser/files/view", v);
        ui.persist.set_f32("browser/files/size", self.tools.size);
        ui.persist.set("browser/files/dir", s.media.folder.to_string_lossy().into_owned());
    }
    fn go(&mut self, ui: &mut Ui, s: &mut Session, dir: PathBuf) {
        if s.media.folder != dir {
            s.media.folder = dir;
            self.tools.search.clear();
            ui.relayout();
        }
    }
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, cat: &Catalog, area: Rect, go: Option<PathBuf>) {
        self.load(ui, s);
        if let Some(d) = go {
            self.go(ui, s, d);
        }
        for f in ui.drain::<OpenFile>() {
            self.open(ui, s, &f.0);
        }
        if !ui.drain::<EditPath>().is_empty() {
            self.typing = Some(s.media.folder.to_string_lossy().into_owned());
            ui.relayout();
        }
        let cell = RefCell::new(std::mem::take(&mut self.tools));
        let field = RefCell::new(self.field);
        let narrow = area.w < 560.0;
        let out = Panel::new("files", tr("panel.files")).tools(|ui| tools(ui, &cell, &field, narrow)).show(ui, area, |ui| ui.area());
        self.tools = cell.into_inner();
        self.field = field.into_inner();
        library::find_command(ui, area, self.field);
        let mut r = out.inner;
        let bar = r.cut_b(36.0);
        self.path(ui, s, r.cut_t(24.0));
        self.body(ui, s, cat, r);
        self.ingest(ui, s, bar);
        self.save(ui, s);
    }
    /// Every part of the path opens what it names.
    fn path(&mut self, ui: &mut Ui, s: &mut Session, r: Rect) {
        let t = ui.theme;
        let hair = ui.draw.hair();
        ui.draw.rect(rect(r.x, r.b() - hair, r.w, hair), t.line_soft);
        if let Some(mut text) = self.typing.take() {
            let f = TextField::new("path").at(r.inset2(6.0, 1.0)).placeholder(tr("browser.path").text).show(ui, &mut text);
            if !ui.has_focus(f.id) && !f.ended && !f.cancelled {
                ui.set_focus(f.id, true);
            }
            if f.ended && !f.cancelled {
                self.typed(ui, s, text.trim());
            } else if !f.cancelled {
                self.typing = Some(text);
            }
            return ui.relayout();
        }
        let dir = s.media.folder.clone();
        let mut parts: Vec<(PathBuf, String)> = vec![];
        let mut p = Some(dir.as_path());
        while let Some(d) = p.filter(|d| !d.as_os_str().is_empty()) {
            let text = d.to_string_lossy();
            parts.push((d.to_path_buf(), super::locations::place_name(&text)));
            // a volume is the root of its path
            let volume = d.parent().is_some_and(|x| x == Path::new("/Volumes"));
            p = if volume { None } else { d.parent() };
        }
        parts.reverse();
        let mut c = r.inset2(8.0, 2.0);
        let e = c.cut_r(20.0);
        let (id, name) = (ui.make_id("edit-path"), ui.cmds.label("media.folder"));
        let o = ui.interact(e, id, Sense::PART);
        ui.draw.icon(e, "rename", 12.0, if o.hovered { t.text_1 } else { t.text_3 });
        ui.tooltip(&o, &name, None, None);
        ui.node(id, "edit-path", e, Role::Button, &name, |_| {});
        if o.clicked {
            ui.run("media.folder");
        }
        c.cut_r(4.0);
        let deep = self.tools.deep;
        if deep {
            let text = tr("browser.deep").text;
            let w = ui.draw.text.width(text, T10).ceil() + 10.0;
            let b = c.cut_r(w);
            ui.badge(b.x, b.cy(), text, None);
        }
        let widths: Vec<f32> = parts.iter().map(|x| ui.draw.text.width(&x.1, T11).ceil().min(160.0) + 18.0).collect();
        // what does not fit is left out at the front
        let mut first = 0;
        while first + 1 < parts.len() && widths[first..].iter().sum::<f32>() > c.w {
            first += 1;
        }
        let mut opened = None;
        ui.push_scope("path");
        for i in first..parts.len() {
            let last = i + 1 == parts.len();
            // the first one has no arrow before it
            let w = if i == 0 { widths[i] - 10.0 } else { widths[i] };
            let b = c.cut_l(w.min(c.w));
            let id = ui.make_id(("part", i));
            let o = ui.interact(b, id, Sense::PART);
            let mut x = b;
            if i > first {
                let a = x.cut_l(12.0);
                ui.draw.icon(a, "chevron_right", 10.0, t.text_4);
            } else if first > 0 {
                let a = x.cut_l(12.0);
                x.cut_l(4.0);
                ui.draw.icon(a, "more", 10.0, t.text_4);
            } else {
                x.cut_l(2.0);
            }
            let ink = if o.hovered { t.text_1 } else if last { t.text_2 } else { t.text_3 };
            ui.draw.text_elided(x, &parts[i].1, if last { T11.weight(500) } else { T11 }, ink, Align::Left, Elide::Middle);
            let full = parts[i].0.to_string_lossy().into_owned();
            ui.tooltip(&o, &full, None, None);
            ui.node(id, &parts[i].1, b, Role::Link, &parts[i].1, |_| {});
            if o.clicked && !last {
                opened = Some(parts[i].0.clone());
            }
        }
        ui.pop_scope();
        if let Some(d) = opened {
            self.go(ui, s, d);
        }
    }
    /// A path that was typed or pasted: a folder is shown, a file is selected in its folder.
    fn typed(&mut self, ui: &mut Ui, s: &mut Session, text: &str) {
        if text.is_empty() {
            return;
        }
        let p = pn_base::abs_path(text.trim_start_matches("file://"));
        match std::fs::metadata(&p) {
            Ok(m) if m.is_dir() => {
                media::been(ui, &p);
                self.go(ui, s, p);
            }
            Ok(_) => {
                let dir = p.parent().unwrap_or(&p).to_path_buf();
                media::been(ui, &dir);
                self.go(ui, s, dir);
                s.sel.replace(Obj::File(p.to_string_lossy().as_ref().into()));
                s.hold();
            }
            Err(e) => {
                let why = pn_engine::walk::why(&e);
                s.toast(ui, Toast::new(ToastKind::Error, format!("{}: {why}", p.display())));
            }
        }
    }
    fn open(&mut self, ui: &mut Ui, s: &mut Session, path: &str) {
        let folder = self.list.as_ref().and_then(|l| l.at.get(path).map(|i| l.entries[*i].kind == EntryKind::Folder));
        if folder.unwrap_or(false) || (folder.is_none() && pn_base::file_ext(path).is_empty()) {
            return self.go(ui, s, path.into());
        }
        s.sel.replace(Obj::File(path.into()));
        s.hold();
    }
    fn entries(&mut self, s: &Session, cat: &Catalog, l: &Arc<Listing>) -> (Arc<Vec<Entry>>, Arc<Vec<Obj>>) {
        let t = &self.tools;
        let mut h = StableHasher::default();
        (crate::number::number(l), &t.search, &t.sort, t.kind, t.fresh).hash(&mut h);
        if t.fresh {
            (crate::number::number(&cat.by_path)).hash(&mut h);
        }
        let key = h.finish();
        if let Some(c) = self.list.as_ref().filter(|c| c.key == key) {
            return (c.entries.clone(), c.keys.clone());
        }
        let kind = |e: &Entry| match t.kind {
            "" => true,
            "video" => e.kind == EntryKind::Video,
            "audio" => e.kind == EntryKind::Audio,
            _ => e.kind == EntryKind::Image,
        };
        let mut v: Vec<Entry> = l
            .entries
            .iter()
            .filter(|e| e.kind == EntryKind::Folder || (e.is_media() && kind(e) && !(t.fresh && cat.by_path.contains_key(&*e.path))))
            .filter(|e| t.search.is_empty() || find::matches(&t.search, &find::words_of(&[&e.name])))
            .cloned()
            .collect();
        let info = |e: &Entry| s.app.engine.files.known_info(&e.path, e.mark).and_then(|i| i.0.clone().ok());
        v.sort_by(|a, b| {
            let folders = (a.kind != EntryKind::Folder).cmp(&(b.kind != EntryKind::Folder));
            if folders != Ordering::Equal {
                return folders;
            }
            for (k, desc) in &t.sort {
                let o = match k.as_str() {
                    "size" => a.size.cmp(&b.size),
                    "date" => a.modified.cmp(&b.modified),
                    "kind" => pn_base::file_ext(&a.name).cmp(&pn_base::file_ext(&b.name)),
                    "dur" => info(a).map(|m| m.info.duration).cmp(&info(b).map(|m| m.info.duration)),
                    "camera" => info(a).map(|m| m.info.camera().to_string()).cmp(&info(b).map(|m| m.info.camera().to_string())),
                    "space" => info(a).map(|m| m.color_space().to_string()).cmp(&info(b).map(|m| m.color_space().to_string())),
                    _ => natural_cmp(&a.name, &b.name),
                };
                let o = if *desc { o.reverse() } else { o };
                if o != Ordering::Equal {
                    return o;
                }
            }
            natural_cmp(&a.name, &b.name)
        });
        let keys = Arc::new(v.iter().map(|e| Obj::File(e.path.clone())).collect::<Vec<_>>());
        let at = Arc::new(v.iter().enumerate().map(|(i, e)| (e.path.clone(), i)).collect::<HashMap<_, _>>());
        let bytes = v.iter().map(|e| e.size).sum();
        let entries = Arc::new(v);
        self.list = Some(Cached { key, entries: entries.clone(), keys: keys.clone(), at, bytes });
        (entries, keys)
    }
    fn body(&mut self, ui: &mut Ui, s: &mut Session, cat: &Catalog, r: Rect) {
        if s.media.folder.as_os_str().is_empty() {
            return EmptyState { icon: "drive", text: tr("browser.choose_place").text, hint: "", cmds: &["media.folder"] }.show(ui, r);
        }
        let dir = s.media.folder.clone();
        media::watch_folder(s, &dir.to_string_lossy(), self.tools.deep);
        let Some(l) = s.app.engine.files.list(&dir.to_string_lossy(), self.tools.deep) else {
            // a disk that takes long
            return EmptyState { icon: "drive", text: tr("browser.reading").text, hint: "", cmds: &[] }.show(ui, r);
        };
        let mut r = r;
        if !l.error.is_empty() {
            let hint = format!("{} · {}", dir.to_string_lossy(), l.error);
            return EmptyState { icon: "warning", text: tr("browser.unreadable").text, hint: &hint, cmds: &["media.refresh"] }.show(ui, r);
        }
        if let Some(c) = &l.card {
            // a card shows its clips without their folders
            let b = r.cut_t(24.0);
            let n = l.entries.iter().filter(|e| e.is_media()).count();
            let text = trf("browser.card", &[("system", c.system), ("n", &n.to_string())]);
            let t = ui.theme;
            ui.draw.rect(b, t.bg_header);
            let mut x = b.inset2(10.0, 0.0);
            let ic = x.cut_l(20.0);
            ui.draw.icon(ic, "memory_card", 14.0, t.text_2);
            ui.draw.text_elided(x, &text, T11, t.text_2, Align::Left, Elide::End);
            ui.node(WidgetId::NONE, "camera-card", b, Role::Text, &text, |_| {});
        }
        if !l.missed.is_empty() {
            // what is not shown is said: a card is not erased because it looks empty
            let b = r.cut_t(28.0);
            let first = &l.missed[0];
            let text = trf("browser.n_unreadable", &[("n", &l.missed.len().to_string()), ("name", &super::locations::place_name(&first.0)), ("why", &first.1)]);
            Banner { kind: ToastKind::Error, text: &text, actions: &[], dismiss: false }.show(ui, b);
        }
        let (entries, keys) = self.entries(s, cat, &l);
        if entries.is_empty() {
            let text = if self.tools.search.is_empty() && self.tools.kind.is_empty() { "browser.no_files" } else { "browser.no_match" };
            let id = ui.make_id("empty");
            if ui.interact(r, id, Sense::CLICK).clicked {
                s.sel.clear();
            }
            if text == "browser.no_files" {
                return EmptyState { icon: "folder", text: tr(text).text, hint: "", cmds: &[] }.show(ui, r);
            }
            let before = self.tools.search.clone();
            let mut q = if before.is_empty() { "-".to_string() } else { before };
            super::no_match(ui, r, &mut q);
            if q.is_empty() {
                self.tools.search.clear();
                self.tools.kind = "";
            }
            return;
        }
        let mut sel = std::mem::replace(&mut s.sel, Selection::with_kind(Obj::kind_key));
        let mut drag: Option<(Response, Obj)> = None;
        let grab = |it: &ItemOut, o: &Obj, drag: &mut Option<(Response, Obj)>| {
            if it.resp.drag_started && it.resp.button == MouseButton::Left {
                *drag = Some((it.resp, o.clone()));
            }
        };
        let shown = entries.clone();
        let names = move |i: usize| shown[i].name.to_string();
        let events = match self.tools.view {
            View::Grid => {
                let w = self.tools.size.round().min(r.w - 20.0);
                pool::zoomable(ui, r, &mut self.tools.size);
                ThumbGrid::new("grid", w, w * 9.0 / 16.0 + card::footer_h(w)).names(&names).verbs().clears().show(ui, r, &*keys, &mut sel, |ui, i, c, it| {
                    file_card(ui, s, cat, &entries[i], c, it);
                    grab(it, &keys[i], &mut drag);
                })
            }
            View::Strip => ListView::new("strip").names(&names).row_h(60.0).stripes().verbs().clears().show(ui, r, &*keys, &mut sel, |ui, i, c, it| {
                strip(ui, s, cat, &entries[i], c, it);
                grab(it, &keys[i], &mut drag);
            }),
            View::List => {
                let cols = columns();
                let mut sort = self.tools.sort.clone();
                let out = Table::new("list", &cols).row_h(24.0).names(&names).verbs().clears().show(ui, r, &*keys, &mut sel, &mut sort, |ui, i, col, c, it| {
                    cell(ui, s, cat, &entries[i], col, c, it);
                    if col == "name" {
                        grab(it, &keys[i], &mut drag);
                    }
                });
                self.tools.sort = sort;
                out.events
            }
        };
        s.sel = sel;
        self.after(ui, s, &entries, events, drag);
        self.look_at(s, &entries);
    }
    fn after(&mut self, ui: &mut Ui, s: &mut Session, entries: &Arc<Vec<Entry>>, events: Vec<ItemEvent<Obj>>, drag: Option<(Response, Obj)>) {
        let mid = ui.id_of("menu");
        for e in events {
            match e {
                ItemEvent::Selected(_) => s.hold(),
                ItemEvent::Open(Obj::File(f)) => self.open(ui, s, &f),
                ItemEvent::Menu(o, _) => {
                    self.menu = o;
                    ui.open_context_menu(mid);
                }
                ItemEvent::Verb(v) => media::object(s, ui, &v),
                ItemEvent::Rename(_) => ui.set_hint(tr("reason.files_stay").text),
                _ => {}
            }
        }
        if ui.popup_open(mid) {
            let m = self.menu.clone();
            let menu = match &m {
                Some(o) => menus::menu(ui, s, Some(o)),
                None => Menu::new().cmd("media.import").cmd("selection.all").item("here", tr("browser.place_add").text).cmd("media.refresh"),
            };
            match ui.context_menu_at(mid, || menu).as_deref() {
                Some("here") => media::add_favourite(ui, &s.media.folder.to_string_lossy()),
                Some(v) => menus::run(ui, s, m.as_ref(), v),
                None => {}
            }
        }
        let Some((resp, o)) = drag else { return };
        let v: Vec<Obj> = if s.sel.contains(&o) { s.sel.to_vec() } else { vec![o] };
        let find = |f: &str| entries.iter().find(|e| *e.path == *f);
        let mut pics = vec![];
        for o in v.iter().take(3) {
            if let Obj::File(f) = o {
                if let Some(x) = find(f).and_then(|e| picture(s, e, card::px(ui, 63.0), None, Prio::Pointer)) {
                    pics.push(x);
                }
            }
        }
        let files: Vec<PathBuf> = v.iter().filter_map(|o| if let Obj::File(f) = o { Some(PathBuf::from(&**f)) } else { None }).collect();
        let (name, n) = (s.name(&v[0]), v.len());
        ui.drag_source(&resp, || ObjDrag(v), card::drag_stack(pics, "folder", name, n));
        ui.drag_source_files(&resp, || files);
    }
    /// The viewer shows the selected file (G-09): looked at, not imported.
    fn look_at(&mut self, s: &mut Session, entries: &Arc<Vec<Entry>>) {
        let Some(Obj::File(f)) = s.sel.lead.clone() else { return };
        if s.source.file.as_ref().is_some_and(|m| *m.path == *f) {
            return;
        }
        let Some(e) = entries.iter().find(|e| *e.path == *f).filter(|e| e.is_media()) else { return };
        if let Some(m) = item(s, e) {
            s.show_file(&m);
        }
    }
    // ---------------------------------------------------------------- ingest bar
    fn ingest(&mut self, ui: &mut Ui, s: &mut Session, r: Rect) {
        let t = ui.theme;
        ui.draw.rect(r, t.bg_header);
        let hair = ui.draw.hair();
        ui.draw.rect(rect(r.x, r.y, r.w, hair), t.bg_app);
        let mut c = r.inset2(10.0, 7.0);
        ui.push_scope("ingest");
        if let Some(k) = s.media.copying.clone() {
            match k.state() {
                TaskState::Running => {
                    let text = tr("ui.cancel").text;
                    let w = (ui.draw.text.width(text, T11.weight(500)) + 24.0).ceil().max(64.0);
                    let b = c.cut_r(w);
                    if Button::new(text).key("cancel-copy").at(b).show(ui).clicked {
                        k.cancel();
                    }
                    c.cut_r(8.0);
                    let p = c.cut_l((c.w * 0.4).min(220.0));
                    Progress::new(Caption::keyed("copying", k.name()), k.fraction().unwrap_or(-1.0)).at(p.mid_strip(6.0)).show(ui);
                    c.cut_l(8.0);
                    ui.draw.text_elided(c, &copy_note(&k.note()), N11, t.text_2, Align::Left, Elide::End);
                    ui.pop_scope();
                    return;
                }
                _ => s.media.copying = None,
            }
        }
        let picked: Vec<&Entry> = match &self.list {
            Some(l) => s.sel.iter().filter_map(|o| if let Obj::File(f) = o { l.at.get(&**f).map(|i| &l.entries[*i]) } else { None }).collect(),
            None => vec![],
        };
        let (n, bytes) = match &self.list {
            Some(l) if picked.is_empty() => (l.entries.iter().filter(|e| e.is_media()).count(), l.bytes),
            _ => (picked.len(), picked.iter().map(|e| e.size).sum()),
        };
        let text = if bytes > 0 { format!("{n} · {}", crate::status::bytes(bytes)) } else { n.to_string() };
        let one = picked.len();
        // from the right: the primary action last
        let bw = |ui: &mut Ui, id: &str| (ui.draw.text.width(&ui.cmds.label(id), T11.weight(500)) + 40.0).ceil();
        let (wi, wc) = (bw(ui, "media.import"), bw(ui, "media.ingest"));
        let tight = c.w < wi + wc + 250.0;
        let b = c.cut_r(wi.min(c.w));
        Button::cmd("media.import").primary().at(b).show(ui);
        c.cut_r(6.0);
        if tight {
            let b = c.cut_r(24.0);
            IconButton::cmd("media.ingest").at(b).show(ui);
        } else {
            let b = c.cut_r(wc);
            Button::cmd("media.ingest").at(b).show(ui);
        }
        c.cut_r(8.0);
        // where to and how it is checked
        let to = s.media.copy_to.to_string_lossy().into_owned();
        let name = if to.is_empty() { tr("browser.copy_to").text.to_string() } else { super::locations::place_name(&to) };
        let also = &s.media.copy_also;
        let name = if to.is_empty() || also.is_empty() { name } else { format!("{name} +{}", also.len()) };
        let w = (ui.draw.text.width(&name, T11.weight(500)) + 32.0).ceil().min(140.0);
        if c.w > w + 60.0 {
            let b = c.cut_r(w);
            let tip = std::iter::once(format!("{} {to}", tr("browser.copy_to"))).chain(also.iter().map(|p| p.display().to_string())).collect::<Vec<_>>().join("\n");
            if Button::new(name.as_str()).key("copy-to").icon("folder").tip(&tip).at(b).show(ui).clicked {
                media::ask_copy_to(s, ui);
            }
            c.cut_r(6.0);
        }
        // the preset says where to and how it is checked
        let kept = pn_engine::ingest_presets::shelf();
        if !kept.is_empty() && c.w > 120.0 {
            let mut names = vec![Choice::new("", tr("ingest.none").text)];
            names.extend(kept.iter().map(|p| Choice::new(&p.name, &p.name)));
            let now = crate::ingest_presets::chosen(ui).map_or(String::new(), |p| p.name);
            let mut i = kept.iter().position(|p| p.name == now).map_or(0, |i| i + 1);
            let b = c.cut_r(112.0);
            if Dropdown::new(Caption::keyed("ingest-preset", tr("ingest.preset").text), &names).at(b).show(ui, &mut i).changed {
                crate::ingest_presets::choose(ui, names[i].key)
            }
            c.cut_r(6.0);
        }
        let hashes: Vec<Choice> = Verify::ALL.iter().map(|v| Choice::new(v.id(), v.name())).collect();
        if c.w > 150.0 {
            let b = c.cut_r(92.0);
            let mut i = Verify::ALL.iter().position(|v| *v == s.media.verify).unwrap_or(0);
            let was = i;
            Dropdown::new(Caption::keyed("verify", tr("browser.verify").text), &hashes).at(b).show(ui, &mut i);
            if i != was {
                s.media.verify = Verify::ALL[i];
                ui.persist.set("browser/verify", s.media.verify.id());
            }
            let w = ui.draw.text.width(tr("browser.verify").text, T11).ceil() + 6.0;
            if c.w > w + 60.0 {
                let l = c.cut_r(w);
                ui.draw.text_in(l, tr("browser.verify").text, T11, t.text_2, Align::Left);
            }
        }
        ui.draw.text_elided(c, &text, N11, if one > 0 { t.text_1 } else { t.text_3 }, Align::Left, Elide::End);
        ui.pop_scope();
    }
}
/// What the copying command says ("copying A.MP4 (1 of 3), 2.4 GB/s, 5 s left") in the language of the interface.
fn copy_note(n: &str) -> String {
    let parts = || -> Option<String> {
        let (verb, rest) = n.split_once(' ')?;
        let (name, rest) = rest.rsplit_once(" (")?;
        let (count, rest) = rest.split_once(')')?;
        let (i, all) = count.split_once(" of ")?;
        let key = if verb == "verifying" { "browser.verifying" } else { "browser.copying" };
        let mut out = format!("{} {name} · {i} / {all}", tr(key));
        for x in rest.split(", ").map(str::trim).filter(|x| !x.is_empty()) {
            out.push_str(" · ");
            match x.strip_suffix(" left") {
                Some(t) => out.push_str(&trf("browser.left", &[("t", t)])),
                None => out.push_str(x),
            }
        }
        Some(out)
    };
    if n.starts_with("waiting ") {
        return tr("browser.waiting").text.into();
    }
    parts().unwrap_or_else(|| n.to_string())
}
/// Header: view, sort, filter, search.
fn tools(ui: &mut Ui, t: &RefCell<Tools>, field: &RefCell<Option<WidgetId>>, narrow: bool) {
    let mut t = t.borrow_mut();
    // laid out from the right
    let w = if narrow { 96.0 } else { 160.0 };
    let a = ui.alloc(w, 22.0);
    let mut q = std::mem::take(&mut t.search);
    let o = SearchField::new("search").at(a).placeholder(tr("ui.search").text).show(ui, &mut q);
    t.search = q;
    *field.borrow_mut() = Some(o.id);
    let cur = t.sort.first().cloned().unwrap_or(("name".into(), false));
    let r = IconButton::new("sort", tr("browser.sort")).menu().show(ui);
    let chosen = ui.menu_button(&r, || {
        let mut m = Menu::new();
        for k in ["name", "date", "size", "kind", "dur", "camera", "space"] {
            m = m.item(k, pool::col_title(k)).checked(cur.0 == k);
        }
        m.sep().item("desc", tr("browser.descending").text).checked(cur.1)
    });
    match chosen.as_deref() {
        Some("desc") => t.sort = vec![(cur.0, !cur.1)],
        Some(k) => t.sort = vec![(k.to_string(), cur.1 && cur.0 == k)],
        None => {}
    }
    let on = !t.kind.is_empty() || t.fresh || t.deep;
    let r = IconButton::new("filter", tr("browser.filter")).menu().on(on).show(ui);
    let chosen = ui.menu_button(&r, || {
        let k = |id: &'static str| t.kind == id;
        Menu::new()
            .item("", tr("browser.kind_all").text)
            .checked(k(""))
            .item("video", tr("browser.kind_video").text)
            .checked(k("video"))
            .item("audio", tr("browser.kind_audio").text)
            .checked(k("audio"))
            .item("image", tr("browser.kind_image").text)
            .checked(k("image"))
            .sep()
            .item("fresh", tr("browser.fresh").text)
            .checked(t.fresh)
            .item("deep", tr("browser.deep").text)
            .checked(t.deep)
    });
    match chosen.as_deref() {
        Some("fresh") => t.fresh = !t.fresh,
        Some("deep") => t.deep = !t.deep,
        Some(k) => t.kind = ["", "video", "audio", "image"].into_iter().find(|x| *x == k).unwrap_or(""),
        None => {}
    }
    for (icon, view, name) in [("list_view", View::List, "browser.table"), ("strip_view", View::Strip, "browser.strip"), ("grid_view", View::Grid, "browser.grid")] {
        if IconButton::new(icon, tr(name)).on(t.view == view).show(ui).clicked {
            t.view = view;
        }
    }
    if t.view == View::Grid && !narrow {
        const D: ParamDesc = ParamDesc::float("size", "").range(card::SIZES[0], card::SIZES[2]).def(card::SIZES[1]);
        let d = ParamDesc { name: tr("browser.card_size").text, ..D };
        let a = ui.alloc(64.0, 22.0);
        pool::card_slider(ui, a, &d, &mut t.size);
    }
}
/// The file as a media item when its facts are known.
fn item(s: &Session, e: &Entry) -> Option<Arc<MediaItem>> {
    s.app.engine.files.info(&e.path, e.mark)?.0.clone().ok()
}
fn picture(s: &Session, e: &Entry, h: u32, skim: Option<Time>, prio: Prio) -> Option<pn_gpu::Tex> {
    let m = item(s, e)?;
    if !m.info.has_video() {
        return None;
    }
    s.app.engine.thumbs.media(&s.f.p, &m, None, skim.unwrap_or(card::poster(&m)), h, prio)
}
fn icon_of(e: &Entry) -> &'static str {
    match e.kind {
        EntryKind::Folder => "folder",
        EntryKind::Video => "film",
        EntryKind::Audio => "waveform",
        EntryKind::Image => "image",
        EntryKind::Other => "file",
    }
}
fn face(ui: &mut Ui, s: &mut Session, e: &Entry, r: Rect) {
    let t = ui.theme;
    if e.kind == EntryKind::Folder {
        ui.draw.rect(r, t.bg_well);
        ui.draw.icon(r, "folder", if r.h > 70.0 { 48.0 } else { 20.0_f32.min(r.h) }, t.text_4);
        return;
    }
    match s.app.engine.files.info(&e.path, e.mark) {
        None => {
            ui.draw.rect(r, t.bg_surround);
        }
        Some(i) => match &i.0 {
            Ok(m) => {
                let m = m.clone();
                card::face(ui, s, r, &m, false)
            }
            // the card says why: nothing lies over it that would take its presses
            Err(_) => {
                ui.draw.rect(r, t.bg_stripe);
                ui.draw.icon(r, "warning", 20.0_f32.min(r.h), t.warn);
            }
        },
    }
}
fn file_card(ui: &mut Ui, s: &mut Session, cat: &Catalog, e: &Entry, r: Rect, it: &ItemOut) {
    let t = ui.theme;
    let foot = card::footer_h(r.w);
    let mut b = r;
    let f = b.cut_b(foot);
    ui.draw.push_clip_rounded(r, R4);
    ui.draw.rect(r, t.bg_raised);
    face(ui, s, e, b);
    if let Some(Err(why)) = s.app.engine.files.known_info(&e.path, e.mark).as_ref().map(|i| i.0.as_ref()) {
        ui.tooltip(&it.resp, &e.name, None, Some(why));
    }
    if cat.by_path.contains_key(&*e.path) {
        card::mark(ui, b.r() - 20.0, b.y + 4.0, "check", "", t.picture().ok);
    }
    let pro = it.lit || ui.over_free(r);
    let mut c = f.inset2(6.0, 0.0);
    if foot >= 30.0 {
        c.cut_t(1.0);
    }
    let line = if foot >= 30.0 { c.cut_t(17.0) } else { c };
    ui.draw.text_elided(line, &e.name, T11, t.promote_if(t.text_1, pro), Align::Left, Elide::Middle);
    if foot >= 30.0 {
        let mut l = c.cut_t(14.0);
        let m = if e.is_media() { item(s, e) } else { None };
        if let Some(m) = m.as_ref().filter(|m| m.info.has_video()) {
            if let Some(st) = card::state_of(&s.f.p, m) {
                let w = ui.draw.text.width(&st.text, T10).ceil();
                let x = l.cut_r(w + 4.0);
                ui.draw.text_in(x, &st.text, T10, t.promote_if(t.text_2, pro), Align::Right);
            }
        }
        let meta = match &m {
            Some(m) => card::meta_line(m),
            None if e.size > 0 => crate::status::bytes(e.size),
            None => String::new(),
        };
        ui.draw.text_elided(l, &meta, N10, t.promote_if(t.text_3, pro), Align::Left, Elide::End);
    }
    ui.draw.pop_clip();
}
/// A row with the facts and the whole length of the clip in pictures; skimming runs over it.
fn strip(ui: &mut Ui, s: &mut Session, cat: &Catalog, e: &Entry, r: Rect, it: &ItemOut) {
    let t = ui.theme;
    let mut c = r.inset2(10.0, 3.0);
    let mut l = c.cut_l((c.w * 0.3).clamp(120.0, 220.0));
    c.cut_l(8.0);
    let m = if e.is_media() { item(s, e) } else { None };
    let mut top = l.cut_t(18.0);
    if cat.by_path.contains_key(&*e.path) {
        let b = top.cut_r(16.0);
        ui.draw.icon(b, "check", 12.0, t.ok);
    }
    let ic = top.cut_l(18.0);
    ui.draw.icon(ic, icon_of(e), 14.0, t.promote_if(t.text_2, it.lit));
    ui.draw.text_elided(top, &e.name, T11, t.promote_if(t.text_1, it.lit), Align::Left, Elide::Middle);
    if let Some(m) = &m {
        ui.draw.text_elided(l.cut_t(16.0), &card::meta_line(m), N10, t.promote_if(t.text_3, it.lit), Align::Left, Elide::End);
        let facts = [m.info.camera().to_string(), if m.info.has_video() { short_space(m.color_space()) } else { String::new() }];
        let facts = facts.into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
        ui.draw.text_elided(l.cut_t(16.0), &facts, T10, t.promote_if(t.text_3, it.lit), Align::Left, Elide::End);
    }
    let Some(m) = m else {
        if e.kind == EntryKind::Folder {
            return;
        }
        ui.draw.rect(c, t.bg_surround);
        return;
    };
    if !m.info.has_video() || m.info.is_still() {
        let w = if m.info.is_still() { c.h * 16.0 / 9.0 } else { c.w };
        return card::face(ui, s, c.cut_l(w), &m, false);
    }
    let w = c.h * 16.0 / 9.0;
    let n = (c.w / w).ceil().max(1.0) as usize;
    let h = card::px(ui, c.h);
    let x0 = c.x;
    ui.draw.push_clip(c);
    for i in 0..n {
        let at = m.info.duration.mul_f64(((i as f64 + 0.5) * w as f64 / c.w as f64).min(0.99));
        let f = rect(x0 + i as f32 * w, c.y, w, c.h);
        let tex = s.app.engine.thumbs.media(&s.f.p, &m, None, at, h, Prio::Visible);
        card::picture(ui, f, tex.as_ref());
    }
    ui.draw.pop_clip();
    let whole = c;
    if let Some(at) = card::skim_time(ui, s, whole, &m) {
        s.skim_media(&m, at);
        let x = ui.draw.snap(ui.input.mouse.x);
        ui.draw.vline(x, whole.y, whole.h, t.text_1);
    }
}
fn columns() -> Vec<Col<'static>> {
    let c = |k: &'static str, w: f32| Col::new(k, pool::col_title(k), w);
    vec![
        c("name", 240.0),
        c("dur", 92.0).numeric(),
        c("rate", 64.0).numeric().fixed_order(),
        c("res", 100.0).numeric().fixed_order(),
        c("codec", 84.0).fixed_order(),
        c("camera", 120.0),
        c("space", 110.0),
        c("size", 72.0).numeric(),
        c("date", 120.0).numeric(),
        c("kind", 72.0),
        c("lens", 160.0).fixed_order().hidden(),
        c("iso", 56.0).numeric().fixed_order().hidden(),
        c("audio", 84.0).numeric().fixed_order().hidden(),
    ]
}
fn cell(ui: &mut Ui, s: &mut Session, cat: &Catalog, e: &Entry, col: &str, r: Rect, it: &ItemOut) {
    let t = ui.theme;
    let two = t.promote_if(t.text_2, it.lit);
    let num = |ui: &mut Ui, x: &str| {
        ui.draw.text_elided(r, x, N11, two, Align::Right, Elide::End);
    };
    let text = |ui: &mut Ui, x: &str| {
        ui.draw.text_elided(r, x, T11, two, Align::Left, Elide::End);
    };
    match col {
        "name" => {
            let mut c = r;
            let pic = c.cut_l(36.0);
            let pic = rect(pic.x - 4.0, pic.cy() - 10.0, 36.0, 20.0);
            c.cut_l(4.0);
            face(ui, s, e, pic);
            if cat.by_path.contains_key(&*e.path) {
                let b = c.cut_r(14.0);
                ui.draw.icon(b, "check", 12.0, t.ok);
            }
            ui.draw.text_elided(c, &e.name, T11, t.promote_if(t.text_1, it.lit), Align::Left, Elide::Middle);
            return;
        }
        "size" if e.kind != EntryKind::Folder => return num(ui, &crate::status::bytes(e.size)),
        "date" => return num(ui, &date(e.modified)),
        "kind" => return text(ui, &if e.kind == EntryKind::Folder { tr("browser.folder").text.to_string() } else { pn_base::file_ext(&e.name).to_uppercase() }),
        _ => {}
    }
    if !e.is_media() {
        return;
    }
    let Some(m) = item(s, e) else { return };
    let meta = |k: &str| m.info.meta.get(k).map(String::as_str).unwrap_or("");
    match col {
        "dur" => num(ui, &card::length(&m)),
        "rate" => num(ui, &card::rate_text(&m)),
        "res" => {
            if let Some(v) = m.info.video.first() {
                num(ui, &format!("{} × {}", v.width, v.height));
            }
        }
        "codec" => text(ui, &super::catalog::codec_of(&m)),
        "camera" => text(ui, m.info.camera()),
        "space" if m.info.has_video() && !m.info.is_still() => {
            let mut c = r;
            if super::catalog::unsure(&m) {
                let b = c.cut_l(14.0);
                ui.draw.icon(b, "warning", 10.0, t.warn);
            }
            ui.draw.text_elided(c, &short_space(m.color_space()), T11, two, Align::Left, Elide::End);
        }
        "lens" => text(ui, meta("lens")),
        "iso" => num(ui, meta("iso")),
        "audio" => {
            let n: u32 = m.info.audio.iter().map(|a| a.channels).sum();
            if n > 0 {
                num(ui, &format!("{n} × {} kHz", m.info.audio[0].sample_rate as f32 / 1000.0));
            }
        }
        _ => {}
    }
}
/// "2026-09-03 06:00" of a file's modification time.
fn date(secs: i64) -> String {
    if secs <= 0 {
        return String::new();
    }
    pn_ui::i18n::local_time(secs)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn progress_in_words() {
        crate::strings::register();
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        assert_eq!(copy_note("copying A (2).MP4 (1 of 3), 2.44 GB/s, 5 s left"), "Copying A (2).MP4 · 1 / 3 · 2.44 GB/s · 5 s left");
        assert_eq!(copy_note("verifying B.MOV (3 of 3), 900 MB/s"), "Verifying B.MOV · 3 / 3 · 900 MB/s");
        assert_eq!(copy_note("probing"), "probing");
    }
}
