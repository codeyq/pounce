//! New versions (plat-update): the switch, what was found and what is new in it, and the way back. Pounce downloads and installs nothing: the page of a release is
//! opened in the browser. (`pn_commands::updates` asks, once a week at most.)
use crate::session::Session;
use pn_commands::updates::{self, own};
use pn_base::rect;
use pn_ui::color::Color;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub const STRINGS: &[Entry] = &[
    ("updates.title", "New versions", "新版本"),
    ("updates.off", "Pounce does not look for new versions", "Pounce 不检查新版本"),
    ("updates.newer", "Pounce {v} is there", "Pounce {v} 已发布"),
    ("updates.what", "What is new", "新增内容"),
    ("updates.none", "{v} is the newest version", "{v} 是最新版本"),
    ("updates.waits", "Looks for the first time when Pounce starts", "下次启动 Pounce 时首次检查"),
    ("updates.looked", "Looked on {date}. At most once a week", "检查于 {date}。每周最多一次"),
    ("updates.failed", "There was no answer on {date}", "{date} 没有得到回应"),
    ("updates.sent", "When this is on, the public list of releases is read. Nothing about you or this Mac is sent.", "开启后只读取公开的发布列表，不发送任何关于你或这台 Mac 的信息。"),
    ("updates.back", "Projects open in older versions too. Settings and presets as they were before {v}:", "项目也能用旧版本打开。{v} 之前的设置和预设："),
    ("updates.show", "Show in Finder", "在访达中显示"),
    ("updates.no_newer", "There is no newer version that is known", "没有已知的更新版本"),
    ("updates.not_kept", "Settings and presets as they were before {v} could not be kept", "未能保留 {v} 之前的设置和预设"),
    ("updates.not_kept_why", "Settings and presets as they were before {v} could not be kept: {why}", "未能保留 {v} 之前的设置和预设：{why}"),
    ("updates.not_asked", "Pounce does not look: it cannot write down when it looked ({why})", "Pounce 未检查：无法记下检查的时间（{why}）"),
];
/// Seconds of the interface between two thoughts of it.
const THINK: f64 = 600.0;
#[derive(Default)]
pub struct Updates {
    thought: Option<f64>,
    told: String,
    reveal: bool,
    newer: bool,
    /// What could not be kept at this start was said.
    said_not_kept: bool,
    /// An answer is there.
    came: Arc<AtomicBool>,
}
/// Once at the start and now and then: is it allowed, and has a week gone by?
pub fn frame(s: &mut Session, ui: &mut Ui) {
    ui.cmds.enable("app.skipRelease", if s.win.updates.newer { Ok(()) } else { Err(tr("updates.no_newer").text) });
    let now = ui.time();
    let came = s.win.updates.came.load(Ordering::Acquire);
    if !s.real || !came && s.win.updates.thought.is_some_and(|t| now - t < THINK) {
        return;
    }
    s.win.updates.thought = Some(now);
    s.win.updates.came.store(false, Ordering::Release);
    if !std::mem::replace(&mut s.win.updates.said_not_kept, true) && updates::missed_now().is_some() {
        let t = Toast::new(ToastKind::Warn, trf("updates.not_kept", &[("v", own())])).action(ui.cmds.label("app.updates"), "app.updates");
        s.toast(ui, t);
    }
    let (w, came) = (ui.waker(), s.win.updates.came.clone());
    let app = s.app.clone();
    let told = move || {
        came.store(true, Ordering::Release);
        w.wake()
    };
    if app.updates.look(pn_commands::versions::unix_now(), told) {
        return;
    }
    let newer = app.updates.newer();
    s.win.updates.newer = newer.is_some();
    if let Some(r) = newer.filter(|r| app.updates.allowed() && r.version != s.win.updates.told) {
        s.win.updates.told = r.version.clone();
        s.toast(ui, Toast::new(ToastKind::Info, trf("updates.newer", &[("v", &r.version)])).action(tr("updates.what").text, "app.updates"));
    }
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    let r = s.app.updates.newer();
    match id {
        "app.updates" => {
            s.click(crate::Obj::App, None);
            crate::layout::show(ui, s.page, crate::layout::PanelId::Inspector);
            ui.persist.set_bool("section/app/updates", true);
            s.win.updates.reveal = true;
            ui.relayout()
        }
        "app.releasePage" => ui.plat.open_url(&r.map_or_else(|| updates::page_of_all().to_string(), |r| r.page())),
        "app.skipRelease" => {
            s.app.updates.pass();
            s.win.updates.newer = false;
            ui.relayout()
        }
        _ => return false,
    }
    true
}
pub fn section(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    let o = Section::new(tr("updates.title")).addr("app/updates").persist("app/updates").closed(true).show(ui);
    if std::mem::take(&mut s.win.updates.reveal) {
        let r = o.resp.rect;
        ui.reveal(rect(r.x, r.y, r.w, 160.0))
    }
    if !o.open {
        return;
    }
    let up = s.app.updates.clone();
    let (k, new) = (up.known(), up.newer());
    let date = |at: u64| pn_base::sys::local_time(at as i64)[..10].to_string();
    let line = |ui: &mut Ui, key: &'static str, text: &str, c: Color| {
        let w = ui.avail().w - 20.0;
        let h = ui.draw.text.wrap(text, T11, w).height;
        let r = ui.alloc_fill(h + 6.0);
        let r = rect(r.x + 10.0, r.y + 3.0, w, h);
        Label::new(text).wrap(0).color(c).at(r).show(ui);
        ui.node(Id::NONE, key, r, Role::Text, text, |_| {});
    };
    // buttons stand where the lines do
    let buttons = |ui: &mut Ui, f: &mut dyn FnMut(&mut Ui)| {
        let r = ui.alloc_fill(28.0).inset2(10.0, 3.0);
        ui.row_in(r, |ui| f(ui));
    };
    ui.scope("updates", |ui| {
        let mut on = s.prefs.updates;
        buttons(ui, &mut |ui| {
            if Toggle::new(Caption::keyed("look", crate::prefs::find("updates").map_or("", |d| d.name()))).show(ui, &mut on).changed {
                let p = crate::prefs::Prefs { updates: on, ..s.prefs.clone() };
                s.set_prefs(p);
                s.win.updates.thought = None
            }
        });
        match &new {
            Some(r) => {
                line(ui, "newer", &trf("updates.newer", &[("v", &r.version)]), t.text_1);
                // (what its makers have written, as it is)
                for l in r.notes.lines().map(|l| l.trim_start_matches('#').trim()).filter(|l| !l.is_empty()).take(60) {
                    line(ui, "note", l, t.text_2)
                }
                buttons(ui, &mut |ui| {
                    Button::cmd("app.releasePage").show(ui);
                    Button::cmd("app.skipRelease").ghost().show(ui);
                })
            }
            None if !up.allowed() => line(ui, "off", tr("updates.off").text, t.text_2),
            None if !k.not_asked.is_empty() => line(ui, "not_asked", &trf("updates.not_asked", &[("why", &k.not_asked)]), t.warn),
            None if k.looked == 0 => line(ui, "waits", tr("updates.waits").text, t.text_2),
            None if !k.failed.is_empty() => line(ui, "failed", &trf("updates.failed", &[("date", &date(k.looked))]), t.warn),
            None => line(ui, "none", &trf("updates.none", &[("v", own())]), t.text_2),
        }
        if up.allowed() && k.looked > 0 && k.failed.is_empty() {
            line(ui, "looked", &trf("updates.looked", &[("date", &date(k.looked))]), t.text_3)
        }
        line(ui, "sent", tr("updates.sent").text, t.text_3);
        if new.is_none() {
            buttons(ui, &mut |ui| _ = Button::cmd("app.releasePage").show(ui));
        }
        if let Some(b) = updates::before() {
            line(ui, "back", &trf("updates.back", &[("v", own())]), t.text_3);
            buttons(ui, &mut |ui| {
                if Button::new(tr("updates.show")).ghost().show(ui).clicked {
                    ui.plat.reveal(&b)
                }
            });
        } else if let Some(why) = updates::not_kept() {
            line(ui, "not_kept", &trf("updates.not_kept_why", &[("v", own()), ("why", &why)]), t.warn);
        }
        ui.space(6.0)
    });
}
