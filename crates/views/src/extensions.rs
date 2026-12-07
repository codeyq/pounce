//! 扩展 / Extensions (script-panels): the panels of others that the person has installed, one tab each. The page of the chosen one is drawn
//! by a helper in the sandbox of macOS without the network; the window sees its pixels only. It shows them at the body's size, gives the page
//! the pointer, the keys and the wheel, and answers the calls that the page makes (`pn_commands::panels`: each made as the agent `panel NAME`,
//! held to its manifest and to the person's scopes). All of that goes on a thread of its own, because a call of a page may ask the person
//! something, which the window answers. While the panel is shown the thread asks for the picture a few times a second and after every input;
//! while it is not shown it asks nothing and waits for the next input. A window in which the panel was never shown has no thread at all.
//!
//! Scripts are held back in this version (`pn_commands::doors::HELD`): then the panel and its commands are not offered anywhere
//! (`PanelId::offered`). Where scripts are there but off on this Mac, the body says so with the place to switch them on (I-5).
use crate::layout::PanelId;
use crate::session::Session;
use parking_lot::Mutex;
use pn_commands::App;
use pn_commands::doors::{Door, held};
use pn_gpu::Tex;
use pn_ui::core::ImeState;
use pn_ui::core::input::KeyEvent;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

pub const STRINGS: &[Entry] = &[
    ("ext.none", "No panels installed", "还没有安装面板"),
    ("ext.none_hint", "A panel is a folder with pounce-panel.json", "面板是一个含有 pounce-panel.json 的文件夹"),
    ("ext.off", "Scripts are off on this Mac", "本机已关闭脚本"),
    ("ext.off_hint", "Panels of others run only while scripts are on", "脚本开启后才能运行其他人的面板"),
    ("ext.failed", "{name} cannot be shown", "无法显示 {name}"),
    ("ext.ended", "{name} has ended", "{name} 已结束"),
    ("ext.again", "Open again", "重新打开"),
    ("ext.replace", "Replace the panel {name}?", "替换面板 {name}？"),
    ("ext.replace_body", "The installed copy of {name} is replaced by the one of this folder.", "已安装的 {name} 将被此文件夹中的面板替换。"),
    ("ext.replace_do", "Replace", "替换"),
];
/// The commands of this panel: what scripts being held back takes away with them.
const CMDS: [&str; 2] = ["panel.extensions", "extensions.install"];
/// How often the picture of a page that is shown is asked for, and the list of what is installed looked at.
const TICK: Duration = Duration::from_millis(250);
const LIST: Duration = Duration::from_secs(3);

/// This version has the command (`pn_commands::doors::HELD`).
pub fn offered_cmd(id: &str) -> bool {
    !CMDS.contains(&id) || !held(Door::Scripts)
}
/// While scripts are held back, the commands of the panel are in no palette (menus ask `offered_cmd`).
pub fn register(ui: &mut Ui) {
    if held(Door::Scripts) {
        let hidden: Vec<CmdDef> = crate::registry::CMDS.iter().filter(|d| CMDS.contains(&d.id)).map(|d| d.hidden()).collect();
        ui.cmds.register(&hidden);
    }
}
/// What the commands of the panel can do now: once per frame, beside those of the other panels (verbs::view).
pub fn update(s: &Session, ui: &mut Ui) {
    let why = if held(Door::Scripts) {
        Some(tr("held.title").text)
    } else if !s.app.doors.open(Door::Scripts) {
        Some(tr("ext.off").text)
    } else if !s.open {
        Some(tr("view.no_project").text)
    } else {
        None
    };
    ui.cmds.enable("extensions.install", why.map_or(Ok(()), Err));
}
/// `extensions.install`: the person chooses a folder, which `script op=panel_install` installs in their name.
pub fn install(s: &mut Session, ui: &mut Ui) {
    let title = ui.cmds.label("extensions.install");
    let t = ui.plat.open_panel(OpenPanel::folder().title(title));
    s.win.panels.push(crate::win::Panel::Extension(t));
}
/// The folder that the person chose.
pub fn chosen(s: &mut Session, ui: &mut Ui, path: &std::path::Path, overwrite: bool) {
    let r = s.try_run(ui, "script", serde_json::json!({"op": "panel_install", "path": path, "overwrite": overwrite}));
    match r {
        Ok(o) => {
            let name = o.json["installed"]["name"].as_str().unwrap_or("").to_string();
            s.win.extension = Some(name);
            crate::layout::show(ui, s.page, PanelId::Extensions);
        }
        // one of this name is there: replacing it is asked, it cannot be undone (I-4)
        Err(e) if !overwrite && format!("{e:#}").contains("is installed; overwrite=true replaces it") => {
            let e = format!("{e:#}");
            let name = e.split_once("a panel '").and_then(|x| x.1.split_once("' is installed")).map_or("", |x| x.0).to_string();
            let path = path.to_path_buf();
            s.win.ask.push_back(crate::win::Ask {
                key: "extension",
                secret: String::new(),
                title: trf("ext.replace", &[("name", &name)]),
                body: trf("ext.replace_body", &[("name", &name)]),
                safe: tr("ui.cancel").text.into(),
                proceed: tr("ext.replace_do").text.into(),
                then: Box::new(move |s, ui| chosen(s, ui, &path, true)),
                otherwise: None,
                cancel: None,
            });
        }
        Err(e) => {
            let what = ui.cmds.label("extensions.install");
            s.refused(ui, "script", Some(&what), &format!("{e:#}"))
        }
    }
}

enum Job {
    /// This page is shown, at this size in points, on a display of this many pixels a point.
    Show(String, [u32; 2], f32),
    Click(f64, f64),
    Type(String),
    Scroll(f64, f64),
    /// The page that ended or never came is tried once more.
    Again,
    /// Scripts were switched off: the pages go.
    Off,
    /// Look at what is installed now.
    List,
    /// The panel is shown again.
    Wake,
}
/// What the thread has for the window.
#[derive(Default)]
struct Out {
    /// The panels that are installed, by name, once they were looked at.
    names: Option<Vec<String>>,
    /// The picture of the page that is shown: its panel, its size in pixels, the pixels a point that it was drawn at, RGBA of 8 bits,
    /// premultiplied, rows from the top.
    picture: Option<(String, [u32; 2], f32, Arc<Vec<u8>>)>,
    /// Changes with every picture.
    serial: u64,
    /// Why the page of a panel is not there: its name, the words of the commands, and whether it was there before.
    failed: Option<(String, String, bool)>,
}
struct Shared {
    /// The panel was drawn in the last frame.
    visible: AtomicBool,
    out: Mutex<Out>,
}
struct Work {
    tx: mpsc::Sender<Job>,
    shared: Arc<Shared>,
}
/// The panel (one of each, 4.4).
#[derive(Default)]
pub struct Extensions {
    work: Option<Work>,
    /// The tab that is chosen.
    chosen: Option<String>,
    /// One that was just installed: chosen as soon as the list has it.
    next: Option<String>,
    /// What was last asked to be shown: the panel, its size in points, the display's pixels a point.
    asked: Option<(String, [u32; 2], f32)>,
    /// The picture as it is on the GPU, its serial, and the pixels a point that it was drawn at.
    tex: Option<(String, Tex, u64, f32)>,
    /// Drawn in this frame.
    drawn: bool,
    /// Scripts were open when the panel was drawn last.
    open: bool,
}
impl Extensions {
    fn work(&mut self, ui: &Ui, app: &Arc<App>) -> &Work {
        self.work.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let shared = Arc::new(Shared { visible: AtomicBool::new(true), out: Mutex::default() });
            let (sh, app, wake) = (shared.clone(), app.clone(), ui.waker());
            pn_base::sys::spawn("pounce.extensions", pn_base::sys::Qos::UserInitiated, move || run(&app, &rx, &sh, &wake));
            Work { tx, shared }
        })
    }
    fn send(&mut self, ui: &Ui, app: &Arc<App>, j: Job) {
        let _ = self.work(ui, app).tx.send(j);
    }
    /// After every frame: whether the panel was drawn in it. Nothing at all while it was never shown.
    pub fn after(&mut self) {
        let Some(w) = &self.work else { return };
        let seen = std::mem::take(&mut self.drawn);
        if w.shared.visible.swap(seen, Ordering::AcqRel) != seen && seen {
            let _ = w.tx.send(Job::Wake);
        }
    }
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        self.drawn = true;
        let app = s.app.clone();
        if let Some(n) = s.win.extension.take() {
            // (one that was just installed: it is looked for and shown)
            self.next = Some(n);
            self.send(ui, &app, Job::List);
        }
        let names = self.work(ui, &app).shared.out.lock().names.clone();
        let list = names.clone().unwrap_or_default();
        if let Some(n) = self.next.take_if(|n| list.contains(n)) {
            self.chosen = Some(n);
        }
        if self.chosen.as_ref().is_none_or(|c| !list.contains(c)) && names.is_some() {
            self.chosen = list.first().cloned();
        }
        let items: Vec<Choice> = list.iter().map(|n| Choice { key: n, text: n, icon: "plugin", reason: None, sub: "", curve: &[] }).collect();
        let mut i = self.chosen.as_ref().and_then(|c| list.iter().position(|n| n == c)).unwrap_or(0);
        let panel = Panel::new("extensions", tr("panel.extensions"));
        // (while none is installed the button stands in the body, once: C-57)
        let panel = if items.is_empty() {
            panel
        } else {
            panel.tabs(&items, &mut i).tools(|ui| {
                IconButton::cmd("extensions.install").show(ui);
            })
        };
        panel.show(ui, area, |ui| {
            let r = ui.area();
            self.body(ui, s, r, names.is_some())
        });
        if let Some(n) = list.get(i).filter(|n| self.chosen.as_ref() != Some(n)) {
            self.chosen = Some(n.clone());
            ui.repaint();
        }
    }
    fn body(&mut self, ui: &mut Ui, s: &mut Session, r: Rect, listed: bool) {
        let app = s.app.clone();
        let open = s.app.doors.open(Door::Scripts);
        if std::mem::replace(&mut self.open, open) && !open {
            self.send(ui, &app, Job::Off);
            (self.asked, self.tex) = (None, None);
        }
        if !open {
            EmptyState { icon: "plugin", text: tr("ext.off").text, hint: tr("ext.off_hint").text, cmds: &["connections.show"] }.show(ui, r);
            return;
        }
        let Some(name) = self.chosen.clone() else {
            // (while it is looked at for the first time, the body is the panel's: C-20)
            if listed {
                EmptyState { icon: "plugin", text: tr("ext.none").text, hint: tr("ext.none_hint").text, cmds: &["extensions.install"] }.show(ui, r);
            }
            return;
        };
        // laid out in points, drawn at the pixels of the display that the window is on: sharp at two pixels a point
        let size = [r.w.floor().max(1.0) as u32, r.h.floor().max(1.0) as u32];
        let k = ui.draw.scale;
        if self.asked.as_ref() != Some(&(name.clone(), size, k)) {
            self.asked = Some((name.clone(), size, k));
            self.send(ui, &app, Job::Show(name.clone(), size, k));
        }
        let (failed, picture) = {
            let shared = self.work(ui, &app).shared.clone();
            let out = shared.out.lock();
            let failed = out.failed.clone().filter(|f| f.0 == name);
            let fresh = out.picture.as_ref().filter(|p| p.0 == name && self.tex.as_ref().is_none_or(|t| t.0 != name || t.2 != out.serial)).map(|p| (p.1, p.2, p.3.clone(), out.serial));
            (failed, fresh)
        };
        if let Some(([w, h], k, px, serial)) = picture {
            let t = pn_gpu::gpu().main.texture_from(w, h, pn_gpu::fmt::RGBA8, &px);
            self.tex = Some((name.clone(), t, serial, k));
        }
        if let Some((_, why, ended)) = failed {
            self.failed(ui, s, r, &name, &why, ended);
            return;
        }
        let id = ui.make_id("page");
        let Some((tex, k)) = self.tex.as_ref().filter(|t| t.0 == name).map(|t| (t.1.clone(), t.3)) else {
            ui.node(id, "page", r, Role::Image, &name, |_| {});
            return;
        };
        // (at its size in points: one of another display, until the next comes, too)
        let at = rect(r.x, r.y, tex.width() as f32 / k, tex.height() as f32 / k);
        // a pixel of the page is one of the display: nothing is smeared
        let sampling = if k == ui.draw.scale { Sampling::Nearest } else { Sampling::Linear };
        ui.draw.image(at, &tex, &ImageOpts { sampling, ..Default::default() });
        self.input(ui, s, r, id);
        ui.node(id, "page", r, Role::Image, &name, |_| {});
    }
    /// The pointer, the keys and the wheel go to the page, in its points.
    fn input(&mut self, ui: &mut Ui, s: &Session, r: Rect, id: Id) {
        let app = s.app.clone();
        // (it takes the keys as a field does, and Tab comes to it as to one)
        let o = ui.interact(r, id, Sense::CLICK | Sense::FOCUS | Sense::FIELD | Sense::SCROLL);
        if o.clicked && r.contains(o.origin) {
            let p = o.origin - vec2(r.x, r.y);
            self.send(ui, &app, Job::Click(p.x as f64, p.y as f64));
        }
        if o.scroll.x != 0.0 || o.scroll.y != 0.0 {
            self.send(ui, &app, Job::Scroll(-o.scroll.x as f64, -o.scroll.y as f64));
        }
        if !ui.has_focus(id) {
            return;
        }
        // Esc gives the keys back, one level up (G-26), as it leaves a field
        if ui.input.take(Mods::NONE, Key::Escape) {
            ui.set_focus(Id::NONE, false);
            return;
        }
        // the keys are the page's while it has them, as a field's are (G-14); Esc gives them back
        let t = ui.theme;
        let h = ui.draw.hair();
        for e in [rect(r.x, r.y, r.w, h), rect(r.x, r.b() - h, r.w, h), rect(r.x, r.y, h, r.h), rect(r.r() - h, r.y, h, r.h)] {
            ui.draw.rect(e, t.accent);
        }
        // (what is typed comes through the input method of macOS, as into a field: every keyboard and its layout)
        ui.out.ime = Some(ImeState { caret: rect(r.x + 4.0, r.y + 4.0, 1.0, 14.0), text: String::new(), sel: 0..0, marked: None });
        ui.out.ime_window = ui.window_id();
        if let Some(text) = ui.input.take_text() {
            self.send(ui, &app, Job::Type(text));
        }
        if let Some(k) = ui.input.take_if(|k| typed(k).is_some()) {
            self.send(ui, &app, Job::Type(typed(&k).unwrap_or_default()));
        }
    }
    fn failed(&mut self, ui: &mut Ui, s: &Session, r: Rect, name: &str, why: &str, ended: bool) {
        let t = ui.theme;
        let said = crate::said::error(why).unwrap_or_else(|| why.to_string());
        let title = trf(if ended { "ext.ended" } else { "ext.failed" }, &[("name", name)]);
        let mut c = rect(r.x + 16.0, (r.cy() - 60.0).max(r.y + 8.0).round(), (r.w - 32.0).max(0.0), 120.0);
        ui.draw.icon_light(c.cut_t(32.0), "warning", 32.0, t.text_4);
        c.cut_t(12.0);
        let l = c.cut_t(16.0);
        ui.draw.text_in(l, &title, T11, t.text_2, Align::Center);
        ui.node(Id::NONE, "failed", l, Role::Text, &title, |_| {});
        let n = ui.draw.text_wrapped(rect(c.x, c.y, c.w, 48.0), &said, T11, t.text_3, Align::Center, 3);
        ui.node(Id::NONE, "why", rect(c.x, c.y, c.w, n), Role::Text, &said, |_| {});
        c.cut_t(n + 12.0);
        let b = Button::new(tr("ext.again"));
        let w = b.wide(ui);
        if b.at(rect((c.cx() - w * 0.5).round(), c.y, w, 22.0)).show(ui).clicked {
            let app = s.app.clone();
            self.tex = None;
            self.send(ui, &app, Job::Again);
        }
    }
}
/// What a key types into the page: Return, Delete and the letters of a keyboard without the input method (the window that has none).
fn typed(k: &KeyEvent) -> Option<String> {
    if k.mods.cmd() || k.mods.ctrl() || k.mods.alt() {
        return None;
    }
    Some(match k.key {
        Key::Enter => "\n".into(),
        Key::Backspace => "\u{8}".into(),
        Key::Space => " ".into(),
        Key::Char(c) if k.mods.shift() => c.to_uppercase().collect(),
        Key::Char(c) => c.into(),
        _ => return None,
    })
}
/// The thread of the panel: it opens the page that is shown, answers its calls, asks for its picture, and gives it what the person did.
fn run(app: &App, rx: &mpsc::Receiver<Job>, sh: &Shared, wake: &Waker) {
    use pn_commands::panels;
    let mut want: Option<(String, [u32; 2], f64)> = None;
    // pages that ended or never came: not started again by themselves (only by Open again)
    let mut broken: std::collections::BTreeMap<String, (String, bool)> = Default::default();
    let mut last: Vec<u8> = vec![];
    let mut listed: Option<Instant> = None;
    let say = |f: Option<(String, String, bool)>| {
        let mut o = sh.out.lock();
        if o.failed != f {
            o.failed = f;
            drop(o);
            wake.wake()
        }
    };
    loop {
        let job = if sh.visible.load(Ordering::Acquire) {
            match rx.recv_timeout(TICK) {
                Ok(j) => Some(j),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(j) => Some(j),
                Err(_) => break,
            }
        };
        let name = want.as_ref().map(|w| w.0.clone()).filter(|n| !broken.contains_key(n));
        let r = match (job, &name) {
            (Some(Job::Show(n, size, k)), _) => {
                want = Some((n.clone(), size, k as f64));
                say(broken.get(&n).map(|b| (n.clone(), b.0.clone(), b.1)));
                Ok(())
            }
            (Some(Job::Click(x, y)), Some(n)) => panels::click(app, n, x, y).map(drop),
            (Some(Job::Type(t)), Some(n)) => panels::type_text(app, n, &t).map(drop),
            (Some(Job::Scroll(x, y)), Some(n)) => panels::scroll(app, n, x, y).map(drop),
            (Some(Job::Again), _) => {
                if let Some((n, ..)) = &want {
                    broken.remove(n);
                    panels::close(app, n);
                    say(None);
                }
                Ok(())
            }
            (Some(Job::Off), _) => {
                for n in panels::open_ones(app) {
                    panels::close(app, &n)
                }
                (broken, last) = (Default::default(), vec![]);
                sh.out.lock().picture = None;
                continue;
            }
            (Some(Job::List), _) => {
                listed = None;
                Ok(())
            }
            _ => Ok(()),
        };
        if let (Err(e), Some(n)) = (r, &name) {
            broken.insert(n.clone(), (format!("{e:#}"), true));
            say(Some((n.clone(), format!("{e:#}"), true)));
        }
        // nothing more while the panel is not seen
        if !sh.visible.load(Ordering::Acquire) {
            continue;
        }
        if listed.is_none_or(|t| t.elapsed() >= LIST) {
            listed = Some(Instant::now());
            let names: Vec<String> = panels::installed().into_iter().map(|x| x.0).collect();
            let mut o = sh.out.lock();
            if o.names.as_ref() != Some(&names) {
                o.names = Some(names);
                drop(o);
                wake.wake()
            }
        }
        // the page that is shown: opened once, its calls answered, its picture asked for
        let Some((n, size, k)) = want.clone().filter(|w| !broken.contains_key(&w.0)) else { continue };
        if !app.doors.open(Door::Scripts) {
            continue;
        }
        let was = panels::open_ones(app).contains(&n);
        let r = panels::open(app, &n, size, k).and_then(|()| panels::pump(app, &n)).and_then(|_| panels::picture(app, &n, size, k));
        let size = pn_media::web::panel::pixels(size, k);
        match r {
            Ok(px) => {
                if px != last || sh.out.lock().picture.as_ref().is_none_or(|p| p.0 != n || p.1 != size || p.2 != k as f32) {
                    let mut o = sh.out.lock();
                    o.serial += 1;
                    o.picture = Some((n.clone(), size, k as f32, Arc::new(px.clone())));
                    drop(o);
                    last = px;
                    wake.wake()
                }
            }
            Err(e) => {
                let why = format!("{e:#}");
                broken.insert(n.clone(), (why.clone(), was));
                say(Some((n, why, was)));
            }
        }
    }
    // the window is gone: its pages too
    for n in panels::open_ones(app) {
        panels::close(app, &n)
    }
}
