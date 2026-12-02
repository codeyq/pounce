//! Projects on disk (start panel, 7.8): the libraries' projects as a list with search, order and their trash. Everything that happens to a file is
//! the command an agent uses (`project_manager`) and is done off the interface's thread, a library may be on a volume that sleeps.
use crate::session::Session;
use crate::status::bytes;
use parking_lot::Mutex;
use pn_base::{Rect, file_stem, rect};
use pn_commands::Ctx;
use pn_engine::thumbs::Prio;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("projects.title", "Projects", "项目"),
    ("projects.back", "Back", "返回"),
    ("projects.search", "Search projects", "搜索项目"),
    ("projects.sort", "Order", "排序"),
    ("projects.by_modified", "Date", "日期"),
    ("projects.by_name", "Name", "名称"),
    ("projects.by_size", "Size", "大小"),
    ("projects.by_duration", "Length", "时长"),
    ("projects.removed", "Removed", "已移除"),
    ("projects.add", "Add folder…", "添加文件夹…"),
    ("projects.none", "Add the folder your projects are in", "添加存放项目的文件夹"),
    ("projects.empty", "No projects", "没有项目"),
    ("projects.reading", "Reading", "正在读取"),
    ("projects.open", "Open", "打开"),
    ("projects.duplicate", "Duplicate", "复制"),
    ("projects.rename", "Rename", "重命名"),
    ("projects.trash", "Move to the library's trash", "移到项目库废纸篓"),
    ("projects.restore", "Put back", "放回"),
    ("projects.timelines", "timelines", "条时间线"),
    ("projects.view", "View", "视图"),
    ("projects.list", "List", "列表"),
    ("projects.thumbnails", "Thumbnails", "缩略图"),
];
const SORT: [(&str, &str); 4] = [("modified", "projects.by_modified"), ("name", "projects.by_name"), ("size", "projects.by_size"), ("duration", "projects.by_duration")];
#[derive(Clone, Debug, Default)]
struct Item {
    path: PathBuf,
    name: String,
    line: String,
    when: u64,
    problem: String,
    bytes: u64,
}
/// Between the pictures of the thumbnails, and what stands below each.
const GAP: f32 = 8.0;
const BELOW: f32 = 38.0;
#[derive(Default)]
struct Shared {
    /// What the list was read for, what it is being read for.
    read: Option<u64>,
    /// What is wanted now.
    want: u64,
    /// Commands that ended: what was read while one ran may be what was there before.
    done: u64,
    reading: bool,
    items: Arc<Vec<Item>>,
    error: String,
    /// What a command said that failed.
    said: Vec<String>,
}
#[derive(Default)]
pub struct Projects {
    pub on: bool,
    search: String,
    sort: usize,
    removed: bool,
    /// Thumbnails instead of a list.
    pictures: bool,
    shared: Arc<Mutex<Shared>>,
    folder: Option<Ticket<Vec<PathBuf>>>,
    renaming: Option<(PathBuf, String)>,
}
fn item(v: &Value) -> Item {
    let path = PathBuf::from(v["path"].as_str().unwrap_or(""));
    let mut line = vec![];
    if let Some(l) = v["library"].as_str() {
        line.push(l.to_string());
    }
    line.push(format!("{} {}", v["timelines"].as_u64().unwrap_or(0), tr("projects.timelines").text));
    if let Some(d) = v["duration_s"].as_f64().filter(|d| *d > 0.0) {
        let d = d.round() as u64;
        line.push(format!("{}:{:02}:{:02}", d / 3600, d / 60 % 60, d % 60));
    }
    line.push(bytes(v["bytes"].as_u64().unwrap_or(0)));
    let name = v["name"].as_str().filter(|n| !n.is_empty() && *n != "Untitled").map(str::to_string).unwrap_or_else(|| file_stem(&path.to_string_lossy()).to_string());
    Item { name, line: line.join(" · "), when: v["modified_unix"].as_u64().unwrap_or(0), problem: v["problem"].as_str().unwrap_or("").into(), path, bytes: v["bytes"].as_u64().unwrap_or(0) }
}
/// What a project looks like, as `project_manager op=picture` shows it; made when it is seen, again when the file is another one.
fn picture(s: &Session, w: &Item, h: u32) -> Option<pn_gpu::Tex> {
    let key = pn_base::hash64(format!("project/{}/{}/{}", w.path.display(), w.when, w.bytes).as_bytes(), 0);
    let path = w.path.clone();
    s.app.engine.thumbs.draft(key, h.next_multiple_of(18), Prio::Ahead, move || pn_commands::recent::shown(&path).map(|(p, q, t)| (p, q, t, None)))
}
impl Projects {
    fn key(&self, done: u64) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = pn_base::StableHasher::default();
        (done, &self.search, self.sort, self.removed).hash(&mut h);
        h.finish()
    }
    /// The list as it was asked for; the last one until it is there.
    fn items(&self, s: &Session, ui: &Ui) -> Arc<Vec<Item>> {
        let mut now = self.shared.lock();
        let key = self.key(now.done);
        now.want = key;
        if now.read != Some(key) && !now.reading {
            now.reading = true;
            let mut args = json!({"op": "list", "sort": SORT[self.sort].0, "removed": self.removed, "limit": 2000});
            if !self.search.trim().is_empty() {
                args["text"] = json!(self.search)
            }
            let (app, here, shared, wake) = (s.app.clone(), s.app.here(), self.shared.clone(), ui.waker());
            pn_base::sys::spawn("pounce.projects", pn_base::sys::Qos::UserInitiated, move || {
                let r = app.for_project(&here, || app.call(&Ctx { actor: "person", ..Ctx::none() }, "project_manager", args));
                let mut x = shared.lock();
                x.reading = false;
                if x.want != key {
                    // asked for something else meanwhile: read again
                    drop(x);
                    wake.wake();
                    return;
                }
                x.read = Some(key);
                match r {
                    Ok(o) => (x.items, x.error) = (Arc::new(o.json["projects"].as_array().into_iter().flatten().map(item).collect()), String::new()),
                    Err(e) => (x.items, x.error) = (Default::default(), format!("{e:#}")),
                }
                drop(x);
                wake.wake();
            });
        }
        now.items.clone()
    }
    fn act(&self, s: &Session, ui: &Ui, args: Value) {
        let (app, here, shared, wake) = (s.app.clone(), s.app.here(), self.shared.clone(), ui.waker());
        // off this thread nobody knows any more whose click it was: an agent that operates the list asks like with its own command
        let who = app.activity.driver().map_or("person".to_string(), |c| format!("agent:{c}"));
        pn_base::sys::spawn("pounce.projects", pn_base::sys::Qos::UserInitiated, move || {
            let r = app.for_project(&here, || app.call(&Ctx { actor: &who, ..Ctx::none() }, "project_manager", args));
            let mut x = shared.lock();
            x.done += 1;
            if let Err(e) = r {
                x.said.push(format!("{e:#}"));
            }
            drop(x);
            wake.wake();
        });
    }
    /// The project to open.
    pub fn ui(&mut self, s: &mut Session, ui: &mut Ui, area: Rect) -> Option<PathBuf> {
        let t = ui.theme;
        ui.push_scope("projects");
        for e in std::mem::take(&mut self.shared.lock().said) {
            s.toast(ui, Toast::new(ToastKind::Error, e));
        }
        if let Some(v) = self.folder.as_ref().and_then(Ticket::poll) {
            self.folder = None;
            if let Some(d) = v.first() {
                self.act(s, ui, json!({"op": "library_add", "path": d}));
            }
        }
        let mut r = area.inset(16.0);
        let mut top = r.cut_t(24.0);
        let back = Button::new(tr("projects.back")).key("back").at(top.cut_l(64.0)).show(ui).clicked;
        top.cut_l(8.0);
        let add = ui.draw.text.width(tr("projects.add").text, T11.weight(500)).ceil() + 24.0;
        if Button::new(tr("projects.add")).key("add").at(top.cut_r(add)).show(ui).clicked {
            self.folder = Some(ui.plat.open_panel(OpenPanel { title: tr("projects.none").to_string(), prompt: tr("projects.open").to_string(), extensions: vec![], directories: true, files: false, multiple: false, dir: None, choice: None }));
        }
        top.cut_r(8.0);
        SearchField::new(Caption::keyed("search", tr("projects.search").text)).at(top).placeholder(tr("projects.search").text).show(ui, &mut self.search);
        r.cut_t(6.0);
        let mut bar = r.cut_t(24.0);
        let names = SORT.map(|x| Choice::new(x.0, tr(x.1).text));
        let w = Segmented::width(ui, &names);
        Segmented::new(Caption::keyed("sort", tr("projects.sort").text), &names).at(bar.cut_l(w.min(bar.w * 0.7))).show(ui, &mut self.sort);
        let rw = ui.draw.text.width(tr("projects.removed").text, T11.weight(500)).ceil() + 24.0;
        if Button::new(tr("projects.removed")).key("removed").on(self.removed).at(bar.cut_r(rw)).show(ui).clicked {
            self.removed = !self.removed;
            // what is shown until the list is read would be of the other kind
            self.shared.lock().items = Default::default();
        }
        bar.cut_r(8.0);
        let views = [("list", "projects.list"), ("thumbnails", "projects.thumbnails")].map(|x| Choice::new(x.0, tr(x.1).text));
        let vw = Segmented::width(ui, &views);
        let mut view = self.pictures as usize;
        Segmented::new(Caption::keyed("view", tr("projects.view").text), &views).at(bar.cut_r(vw.min(bar.w))).show(ui, &mut view);
        self.pictures = view == 1;
        r.cut_t(6.0);
        let items = self.items(s, ui);
        let (reading, error) = {
            let x = self.shared.lock();
            (x.read.is_none(), x.error.clone())
        };
        let mut go = None;
        if items.is_empty() {
            let words = if reading {
                tr("projects.reading").text
            } else if error.contains("no library") {
                tr("projects.none").text
            } else if error.is_empty() {
                tr("projects.empty").text
            } else {
                error.as_str()
            };
            ui.draw.text_wrapped(rect(r.x + 8.0, r.y + 24.0, r.w - 16.0, 64.0), words, T11, t.text_3, Align::Center, 3);
        }
        let mut act: Option<(usize, &'static str)> = None;
        let mut renaming = self.renaming.take();
        let mut renamed = None;
        // a picture is as wide as three of them have place
        let cols = if self.pictures { 3 } else { 1 };
        let cell = ((r.w - 8.0 + GAP) / cols as f32 - GAP).floor();
        let pic_h = (cell * 9.0 / 16.0).floor();
        let row_h = if self.pictures { pic_h + BELOW + GAP } else { 40.0 };
        let mut entry = |ui: &mut Ui, i: usize, b: Rect| {
            let w = &items[i];
            let id = ui.make_id(("project", i));
            let o = ui.press_row("projects", b, id);
            let lit = ui.row_fill(b, false, o.hovered, false);
            let bad = !w.problem.is_empty();
            let mut c = if cols == 1 {
                ui.draw.icon(rect(b.x + 8.0, b.y, 16.0, b.h), if bad { "warning" } else { "project" }, 16.0, if bad { t.warn } else { t.text_2 });
                let mut c = rect(b.x + 34.0, b.y, b.w - 42.0, b.h);
                let when = crate::files::clock(w.when);
                let ww = ui.draw.text.width(&when, N10).ceil();
                let wr = c.cut_r(ww);
                ui.draw.text_in(wr, &when, N10, t.promote_if(t.text_3, lit), Align::Right);
                c.cut_r(12.0);
                c
            } else {
                let f = rect(b.x, b.y, b.w, pic_h);
                ui.draw.push_clip_rounded(f, R2);
                ui.draw.rect(f, t.bg_well);
                let pic = if bad { None } else { picture(s, w, (pic_h * ui.draw.scale) as u32) };
                match &pic {
                    Some(x) => ui.draw.image(crate::desk::fit_picture(f, x), x, &ImageOpts { opaque: true, ..Default::default() }),
                    None => ui.draw.icon(f, if bad { "warning" } else { "project" }, 16.0, if bad { t.warn } else { t.text_3 }),
                }
                ui.draw.pop_clip();
                if pic.is_some() {
                    ui.node(Id::NONE, ("picture", i), f, Role::Image, &w.name, |_| {});
                }
                rect(b.x + 4.0, b.y + pic_h - 1.0, b.w - 8.0, 40.0)
            };
            match &mut renaming {
                Some((p, name)) if *p == w.path => {
                    let f = TextField::new(Caption::keyed("name", tr("projects.rename").text)).at(rect(c.x - 6.0, c.y + 2.0, c.w, 20.0)).show(ui, name);
                    if !ui.has_focus(f.id) && !f.ended && !f.cancelled {
                        ui.set_focus(f.id, false);
                    }
                    if f.ended || f.cancelled {
                        renamed = Some((p.clone(), name.clone(), f.cancelled));
                    }
                }
                _ => {
                    let st = if cols == 1 { T13 } else { T11.weight(500) };
                    ui.draw.text_elided(rect(c.x, c.y + 3.0, c.w, 18.0), &w.name, st, t.promote_if(t.text_1, lit), Align::Left, Elide::Middle);
                }
            }
            c.cut_t(21.0);
            let sub = if bad { &w.problem } else { &w.line };
            ui.draw.text_elided(rect(c.x, c.y, c.w, 16.0), sub, T11, t.promote_if(t.text_3, lit), Align::Left, Elide::End);
            ui.tooltip(&o, &w.path.to_string_lossy(), None, None);
            ui.node(id, ("project", i), b, Role::Row, &w.name, |n| {
                n.value(sub.clone());
            });
            if (o.double_clicked || ui.pressed_by_key(o.id)) && !self.removed {
                act = Some((i, "open"));
            }
            let menu = o.id.child("menu");
            if o.right_clicked {
                ui.open_context_menu(menu);
            }
            let removed = self.removed;
            let pick = ui.context_menu_at(menu, || {
                let m = Menu::new();
                if removed {
                    return m.item("restore", tr("projects.restore").text);
                }
                m.item("open", tr("projects.open").text).item("show", tr("start.show").text).sep().item("rename", tr("projects.rename").text).item("duplicate", tr("projects.duplicate").text).sep().item("trash", tr("projects.trash").text)
            });
            if let Some(k) = pick.as_deref().and_then(|p| ["open", "show", "rename", "duplicate", "trash", "restore"].into_iter().find(|k| *k == p)) {
                act = Some((i, k));
            }
        };
        VirtualList::new(if cols == 1 { "rows" } else { "pictures" }, items.len().div_ceil(cols), row_h).show(ui, r, |ui, n, b| {
            for (k, i) in (n * cols..items.len().min((n + 1) * cols)).enumerate() {
                let at = if cols == 1 { b } else { rect(b.x + k as f32 * (cell + GAP), b.y, cell, row_h - GAP) };
                entry(ui, i, at);
            }
        });
        self.renaming = renaming;
        if let Some((p, name, cancelled)) = renamed {
            self.renaming = None;
            if !cancelled && !name.trim().is_empty() {
                self.act(s, ui, json!({"op": "rename", "path": p, "name": name}));
            }
        }
        if let Some((i, k)) = act {
            let w = items[i].clone();
            match k {
                "open" => go = Some(w.path),
                "show" => ui.plat.reveal(&w.path),
                "rename" => self.renaming = Some((w.path, w.name)),
                op => self.act(s, ui, json!({"op": op, "path": w.path})),
            }
        }
        if back || (!ui.editing_text() && !ui.any_popup() && ui.key(Key::Escape)) {
            self.on = false;
            ui.relayout();
        }
        ui.node(Id::new("projects"), "", area, Role::Panel, tr("projects.title").text, |_| {});
        ui.pop_scope();
        go
    }
}
