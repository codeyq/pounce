//! Start panel (7.8): fills the window while no project is open. Nothing to fill in: ⌘N makes a project at once, its settings follow the first
//! clip (G-96). The first run asks four things with live effect, then shows the first steps one after the other (`guide::tour`), and never again.
use crate::files;
use crate::prefs::{SCALES, max_scale, wordmark};
use crate::session::Session;
use crate::verbs::document;
use pn_model::unsaved::Work;
use parking_lot::Mutex;
use pn_base::{Rect, Result, file_stem, rect};
use pn_engine::thumbs::Prio;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

/// Every language of the interface, each by its own name.
fn languages() -> Vec<Choice<'static>> {
    Lang::ALL.iter().map(|l| Choice::new(l.code(), l.own_name())).collect()
}

pub const STRINGS: &[Entry] = &[
    ("start.recent", "Recent", "最近"),
    ("start.none", "No recent projects · drop a project or media here", "还没有项目 · 拖入项目或素材"),
    ("start.missing", "File not found", "找不到文件"),
    ("start.untitled", "Not saved yet", "尚未存储"),
    ("start.unsaved", "Unsaved work", "未存储的改动"),
    ("start.open", "Open", "打开"),
    ("start.show", "Show in Finder", "在访达中显示"),
    ("start.remove", "Remove from the list", "从列表移除"),
    ("start.demo", "Demo project", "演示项目"),
    ("start.drop_project", "Open the project", "打开项目"),
    ("start.drop_media", "New project with {n} files", "用 {n} 个文件新建项目"),
    ("start.begin", "Start", "开始"),
    ("start.language", "Language", "语言"),
    ("start.size", "Interface size", "界面大小"),
    ("start.surround", "Viewer surround", "查看器底色"),
    ("start.version", "Version {v}", "版本 {v}"),
    ("start.demo_title", "Pounce", "扑 Pounce"),
    ("start.demo_lower", "Demo", "演示"),
    ("start.demo_name", "Demo", "演示"),
];
/// A row that can be opened.
#[derive(Clone)]
struct Row {
    key: String,
    icon: &'static str,
    name: String,
    sub: String,
    when: String,
    what: What,
    shortcut: Option<Shortcut>,
    missing: bool,
    big: bool,
    /// A frame of it.
    poster: Option<PathBuf>,
}
#[derive(Clone)]
enum What {
    Cmd(&'static str),
    Demo,
    Projects,
    Open(PathBuf),
    Journal(PathBuf),
}
/// What the disk says, read on another thread (a recent project may be on a volume that sleeps).
#[derive(Default)]
struct Found {
    /// Unsaved work that nobody has open.
    journals: Vec<Work>,
}
/// So many of them are shown.
const LEFT: usize = 4;
#[derive(Default)]
pub struct Start {
    hi: Option<usize>,
    rows: Vec<Row>,
    read: Option<Instant>,
    found: Arc<Mutex<Found>>,
    projects: crate::projects::Projects,
}
impl Start {
    pub fn ui(&mut self, s: &mut Session, ui: &mut Ui, full: Rect) {
        let t = ui.theme;
        ui.draw.rect(full, t.bg_app);
        ui.push_scope_id(Id::new("start"), "start");
        let mut top = full;
        ui.title_bar(top.cut_t(dim::TOP));
        let panel = rect(((full.w - 720.0) * 0.5).round(), ((full.h - 520.0) * 0.5).round().max(dim::TOP), 720.0, 520.0);
        ui.draw.boxed(panel, &BoxStyle::new(t.bg_lane).radius(R10));
        let mut r = panel;
        let left = r.cut_l(240.0);
        let first = s.real && !s.prefs.started;
        self.brand(s, ui, left, first);
        if first {
            self.first_run(s, ui, r.inset(32.0))
        } else if s.win.tour.on() {
            if crate::guide::tour(s, ui, r.inset(32.0)) {
                self.demo(s, ui)
            }
        } else if self.projects.on {
            if let Some(p) = self.projects.ui(s, ui, r) {
                document::open(s, ui, p);
            }
        } else {
            self.list(s, ui, r)
        }
        // files from the Finder
        if let Some(f) = ui.files_over(full) {
            let projects: Vec<&PathBuf> = f.paths.iter().filter(|p| p.extension().is_some_and(|e| e == "pounce")).collect();
            let words = if projects.is_empty() {
                trf("start.drop_media", &[("n", &f.paths.len().to_string())])
            } else {
                tr("start.drop_project").text.to_string()
            };
            ui.overlay(|ui| ui.drop_mark(panel.inset(2.0)));
            ui.drag_plate(&words, false);
            if f.dropped {
                document::open_files(s, ui, f.paths.clone());
            }
        }
        ui.node(Id::new("start"), "", panel, Role::Dialog, "Pounce", |_| {});
        ui.pop_scope();
    }
    fn brand(&mut self, s: &mut Session, ui: &mut Ui, r: Rect, first: bool) {
        let t = ui.theme;
        ui.draw.rrect(r, Radii::left(R10), t.bg_panel);
        ui.draw.icon(rect(r.x + 32.0, r.y + 32.0, 48.0, 48.0), "pounce", 48.0, t.text_1);
        wordmark(ui, rect(r.x + 32.0, r.y + 96.0, 80.0, 24.0), t.text_1);
        let v = trf("start.version", &[("v", env!("CARGO_PKG_VERSION"))]);
        ui.draw.text_in(rect(r.x + 32.0, r.y + 132.0, r.w - 64.0, 14.0), &v, T10, t.text_3, Align::Left);
        if first {
            return;
        }
        let items = languages();
        let mut i = Lang::ALL.iter().position(|l| *l == pn_ui::i18n::lang()).unwrap_or(0);
        let b = rect(r.x + 32.0, r.b() - 54.0, 160.0, 22.0);
        if Dropdown::new(Caption::keyed("language", tr("start.language").text), &items).at(b).show(ui, &mut i).changed {
            let mut p = s.prefs.clone();
            p.language = crate::prefs::language_value(Lang::ALL[i]);
            s.set_prefs(p);
            ui.relayout();
        }
    }
    fn demo(&mut self, s: &mut Session, ui: &mut Ui) {
        document::begin(s, ui);
        match demo(s) {
            // what to try it with stands beside it
            Ok(()) => s.win.tour.list(),
            Err(e) => s.toast(ui, Toast::new(ToastKind::Error, format!("{e:#}"))),
        }
    }
    /// Four choices with live effect (first run only).
    fn first_run(&mut self, s: &mut Session, ui: &mut Ui, r: Rect) {
        let mut p = s.prefs.clone();
        let max = max_scale(ui);
        ui.column(r, |ui| {
            ui.gap(8.0);
            let t = ui.theme;
            Label::new(tr("start.language").text).color(t.text_2).show(ui);
            let items = languages();
            let mut i = Lang::ALL.iter().position(|l| *l == pn_ui::i18n::lang()).unwrap_or(0);
            ui.row(22.0, |ui| {
                if Dropdown::new(Caption::keyed("first.language", tr("start.language").text), &items).show(ui, &mut i).changed {
                    p.language = crate::prefs::language_value(Lang::ALL[i]);
                }
            });
            ui.space(16.0);
            Label::new(tr("start.size").text).color(t.text_2).show(ui);
            let names: Vec<String> = SCALES.iter().map(|k| format!("{:.0} %", k * 100.0)).collect();
            let items: Vec<Choice> =
                names.iter().zip(SCALES).map(|(n, k)| Choice::new(n, n).reason((k > max).then(|| tr("prefs.scale_small").text))).collect();
            let mut i = SCALES.iter().position(|k| (k - p.ui_scale).abs() < 0.01).unwrap_or(1);
            ui.row(22.0, |ui| {
                if Segmented::new(tr("start.size"), &items).key("first.size").show(ui, &mut i).changed {
                    p.ui_scale = SCALES[i];
                }
            });
            ui.space(12.0);
            let d = crate::prefs::find("theme");
            Label::new(d.map_or("", |d| d.name())).color(t.text_2).show(ui);
            let items: Vec<Choice> = d.map_or(vec![], |d| d.choices.iter().map(|c| Choice::new(c.0, pn_ui::i18n::pick(c.1, c.2))).collect());
            let mut i = p.theme as usize;
            ui.row(22.0, |ui| {
                if Segmented::new(Caption::keyed("first.theme", d.map_or("", |d| d.name())), &items).show(ui, &mut i).changed {
                    p.theme = i as u8;
                }
            });
            ui.space(12.0);
            Label::new(tr("start.surround").text).color(t.text_2).show(ui);
            let d = crate::prefs::find("surround");
            let items: Vec<Choice> =
                d.map_or(vec![], |d| d.choices.iter().map(|c| Choice::new(c.0, pn_ui::i18n::pick(c.1, c.2))).collect());
            let mut i = p.surround as usize;
            ui.row(22.0, |ui| {
                if Segmented::new(tr("start.surround"), &items).key("first.surround").show(ui, &mut i).changed {
                    p.surround = i as u8;
                }
            });
            // what the choice looks like around a picture
            let box_ = ui.alloc(256.0, 144.0);
            ui.draw.rect(box_, p.surround(t));
            ui.draw.gradient(box_.inset(24.0), 0.0, false, &pn_ui::theme::GREYS);
            ui.space(16.0);
            ui.row(28.0, |ui| {
                let go = Button::new(tr("start.begin")).primary().large().show(ui);
                if go.clicked || (!ui.any_popup() && ui.key(Key::Enter)) {
                    p.started = true;
                    // (this once)
                    s.win.tour.begin(ui.time())
                }
            });
        });
        if p != s.prefs {
            s.set_prefs(p);
            ui.relayout();
        }
    }
    /// Everything that can be opened, newest first; the disk is looked at no more than every two seconds.
    fn refresh(&mut self, s: &Session, ui: &Ui) {
        if self.read.is_none_or(|r| r.elapsed().as_secs() >= 2) {
            self.read = Some(Instant::now());
            let (found, wake, real) = (self.found.clone(), ui.waker(), s.real);
            let app = s.app.clone();
            pn_base::sys::spawn("pounce.start", pn_base::sys::Qos::UserInitiated, move || {
                let journals = if real { files::left_behind() } else { vec![] };
                let new = app.recent.refresh();
                let mut f = found.lock();
                if f.journals != journals || new {
                    *f = Found { journals };
                    drop(f);
                    wake.wake();
                }
            });
        }
        let found = self.found.lock();
        let cmd = |id: &'static str, icon| Row {
            key: id.into(),
            icon,
            name: ui.cmds.label(id),
            sub: String::new(),
            when: String::new(),
            what: What::Cmd(id),
            shortcut: ui.cmds.shortcut(id),
            missing: false,
            big: false,
            poster: None,
        };
        let mut v = vec![cmd("project.new", "project"), cmd("project.open", "folder_open")];
        v.push(Row {
            key: "projects".into(),
            name: tr("projects.title").text.into(),
            icon: "list_view",
            what: What::Projects,
            shortcut: None,
            ..cmd("project.new", "list_view")
        });
        v.push(Row {
            key: "demo".into(),
            name: tr("start.demo").text.into(),
            icon: "film",
            what: What::Demo,
            shortcut: None,
            ..cmd("project.new", "film")
        });
        let mut recent: Vec<(u64, Row)> = vec![];
        for w in found.journals.iter().take(LEFT) {
            let (p, name, at) = (&w.file, &w.name, &w.at);
            let key = format!("journal.{}", p.parent().zip(p.file_stem()).map_or(String::new(), |(d, n)| format!("{}.{}", file_stem(&d.to_string_lossy()), n.to_string_lossy())));
            let r = Row {
                key,
                icon: "history",
                name: name.clone(),
                sub: match &w.of {
                    None => [Some(tr("start.untitled").text.to_string()), crate::unsaved::made(w)].into_iter().flatten().collect::<Vec<_>>().join(" · "),
                    Some(f) => [Some(tr("start.unsaved").text.to_string()), crate::unsaved::made(w), Some(f.to_string_lossy().into_owned())].into_iter().flatten().collect::<Vec<_>>().join(" · "),
                },
                when: files::clock(*at),
                what: What::Journal(p.clone()),
                shortcut: None,
                missing: false,
                big: true,
                poster: None,
            };
            recent.push((*at, r));
        }
        for x in s.app.recent.list().iter().take(8) {
            let missing = s.app.recent.gone(&x.path);
            let r = Row {
                key: format!("recent.{}", x.path),
                icon: if missing { "warning" } else { "project" },
                name: x.name.clone(),
                sub: if missing { format!("{} · {}", tr("start.missing").text, x.path) } else { x.path.clone() },
                when: files::clock(x.at),
                what: What::Open(x.path.clone().into()),
                shortcut: None,
                missing,
                big: true,
                poster: x.poster(),
            };
            recent.push((x.at, r));
        }
        recent.sort_by_key(|r| std::cmp::Reverse(r.0));
        v.extend(recent.into_iter().take(8).map(|r| r.1));
        drop(found);
        self.rows = v;
    }
    fn list(&mut self, s: &mut Session, ui: &mut Ui, r: Rect) {
        let t = ui.theme;
        self.refresh(s, ui);
        let rows = self.rows.clone();
        let n = rows.len();
        // arrows and Tab move, Return opens (7.1)
        // (with full keyboard access Tab goes through everything that is here, and what has the keyboard is the one)
        let walks = ui.tab_walks();
        if walks && !ui.focus().is_none() {
            self.hi = None;
        } else if !ui.editing_text() && !ui.any_popup() && n > 0 {
            let step = if ui.key(Key::Down) || !walks && ui.key(Key::Tab) {
                1
            } else if ui.key(Key::Up) || !walks && ui.input.take(Mods::SHIFT, Key::Tab) {
                n - 1
            } else {
                0
            };
            if step > 0 {
                self.hi = Some(self.hi.map_or(if step == 1 { 0 } else { n - 1 }, |i| (i + step) % n));
                ui.repaint();
            }
        }
        let enter = self.hi.filter(|_| !ui.any_popup() && ui.key(Key::Enter));
        let mut go = enter;
        let mut y = r.y + 24.0;
        for (i, w) in rows.iter().enumerate() {
            if w.big && (i == 0 || !rows[i - 1].big) {
                y += 16.0;
                ui.draw.text_in(rect(r.x + 24.0, y, r.w - 48.0, 16.0), tr("start.recent").text, T11.weight(600), t.text_3, Align::Left);
                y += 22.0;
            }
            let h = if w.big { 40.0 } else { 32.0 };
            let b = rect(r.x + 16.0, y, r.w - 32.0, h);
            y += h;
            let id = ui.make_id(w.key.as_str());
            let o = ui.press_row("start", b, id);
            if o.hovered {
                ui.draw.rrect(b, R3, t.bg_hover);
            }
            if self.hi == Some(i) {
                ui.ring(b, R3);
            }
            let ink = if w.missing { t.text_4 } else { t.text_1 };
            let ic = if w.missing { 12.0 } else { 16.0 };
            let left = if w.big {
                // names of projects stand under each other, with and without a picture
                let f = rect(b.x + 8.0, b.y + 2.0, 64.0, 36.0);
                let px = ((f.h * ui.draw.scale) as u32).next_multiple_of(18);
                let pic = w.poster.as_ref().and_then(|p| s.app.engine.thumbs.file(&p.to_string_lossy(), px, Prio::Visible));
                ui.draw.push_clip_rounded(f, R2);
                ui.draw.rect(f, t.bg_well);
                match &pic {
                    Some(x) => ui.draw.image(crate::desk::fit_picture(f, x), x, &ImageOpts { opaque: true, ..Default::default() }),
                    None if !w.missing => ui.draw.icon(f, w.icon, ic, t.text_3),
                    None => {}
                }
                if w.missing {
                    // what was there is seen faintly under the mark
                    ui.draw.rect(f, t.bg_well.fade(0.75));
                    ui.draw.icon(f, w.icon, ic, t.warn);
                }
                ui.draw.pop_clip();
                if pic.is_some() {
                    ui.node(Id::NONE, ("poster", i), f, Role::Image, &w.name, |_| {});
                }
                82.0
            } else {
                ui.draw.icon(rect(b.x + 8.0, b.y, 16.0, b.h), w.icon, ic, t.text_2);
                34.0
            };
            let mut c = rect(b.x + left, b.y, b.w - left - 8.0, b.h);
            if let Some(k) = &w.shortcut {
                let kw = ui.draw_shortcut(c, k);
                c.cut_r(kw + 8.0);
            }
            if !w.when.is_empty() {
                let ww = ui.draw.text.width(&w.when, N10).ceil();
                let wr = c.cut_r(ww);
                ui.draw.text_in(wr, &w.when, N10, t.promote_if(t.text_3, o.hovered), Align::Right);
                c.cut_r(12.0);
            }
            if w.big {
                let l = rect(c.x, c.y + 3.0, c.w, 18.0);
                ui.draw.text_elided(l, &w.name, T13, ink, Align::Left, Elide::Middle);
                let l = rect(c.x, c.y + 21.0, c.w, 16.0);
                ui.draw.text_elided(
                    l,
                    &w.sub,
                    T11,
                    t.promote_if(if w.missing { t.text_4 } else { t.text_3 }, o.hovered),
                    Align::Left,
                    Elide::Middle,
                );
            } else {
                ui.draw.text_in(c, &w.name, T11.weight(500), ink, Align::Left);
            }
            let sub = w.sub.clone();
            ui.node(id, w.key.as_str(), b, Role::Button, &w.name, |nd| {
                nd.value(sub).flag(Flags::UNAVAILABLE, w.missing);
                if let What::Cmd(c) = w.what {
                    nd.command = c.into();
                }
            });
            if o.clicked {
                go = Some(i);
            }
            if w.big {
                let id = o.id.child("menu");
                if o.right_clicked {
                    ui.open_context_menu(id);
                }
                let pick = ui.context_menu_at(id, || {
                    Menu::new()
                        .item("open", tr("start.open").text)
                        .item("show", tr("start.show").text)
                        .sep()
                        .item("remove", tr("start.remove").text)
                });
                let path = match &w.what {
                    What::Open(p) | What::Journal(p) => p.clone(),
                    _ => PathBuf::new(),
                };
                match pick.as_deref() {
                    Some("open") => go = Some(i),
                    Some("show") => ui.plat.reveal(&path),
                    Some("remove") => {
                        match &w.what {
                            // (somebody has opened it meanwhile: it stays)
                            What::Journal(p) if !files::remove(p) => continue,
                            What::Journal(_) => {}
                            _ => {
                                s.run(ui, "project", json!({"op": "recent_remove", "path": path}));
                            }
                        }
                        self.found.lock().journals.retain(|j| j.file != path);
                        ui.relayout();
                    }
                    _ => {}
                }
            }
        }
        if !rows.iter().any(|w| w.big) {
            ui.draw.text_in(rect(r.x + 24.0, y + 16.0, r.w - 48.0, 16.0), tr("start.none").text, T11, t.text_3, Align::Left);
        }
        if let Some(w) = go.and_then(|i| rows.get(i)) {
            match &w.what {
                What::Cmd(c) => ui.run(c),
                What::Projects => {
                    self.projects.on = true;
                    ui.relayout();
                }
                What::Demo => self.demo(s, ui),
                What::Open(p) => document::open(s, ui, p.clone()),
                What::Journal(p) => document::open_journal(s, ui, p.clone()),
            }
        }
    }
}
/// A short programme made of generators and titles: every page has something to try, no file is needed. Built with the same commands an agent
/// would use.
pub fn demo(s: &mut Session) -> Result<()> {
    let app = s.app.clone();
    let ctx = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
    let run = |tool: &str, args: Value| app.call(&ctx, tool, args);
    run("project", json!({"op": "new", "name": tr("start.demo_name").text, "rate": "24", "size": [1920, 1080]}))?;
    run("timeline", json!({"op": "create", "name": tr("start.demo_name").text, "rate": "24", "size": [1920, 1080]}))?;
    // what the generators are called is the model's business: take what there is
    let gens: Vec<&str> = pn_model::schemas::GENERATORS.iter().map(|g| g.id).collect();
    let wanted = ["gradient", "noise", "bars", "checkerboard", "solid"];
    let mut list: Vec<&str> = wanted.iter().copied().filter(|w| gens.contains(w)).collect();
    list.extend(gens.iter().copied().filter(|g| !wanted.contains(g)));
    for g in list.into_iter().take(4) {
        run("place", json!({"source": {"kind": "generator", "generator": g, "duration": "4"}, "mode": "append"}))?;
    }
    // the rest is decoration: a missing preset must not stop the demo
    let _ = run("title", json!({"op": "add", "text": tr("start.demo_title").text, "at": "1", "dur": "3"}));
    let _ = run("title", json!({"op": "add", "text": tr("start.demo_lower").text, "at": "6", "dur": "4"}));
    let _ = run("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": "1"}));
    let _ = run("marker", json!({"op": "add", "at": "2", "name": tr("start.demo_title").text}));
    // what was built is where the history begins
    app.engine.doc.reset((*app.engine.doc.snapshot()).clone());
    Ok(())
}
