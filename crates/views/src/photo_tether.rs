//! A camera on a cable, on the Photo page (photo-tether): connected by the person's own press, its settings, its focus, what it sees in the viewer, and its button. What it takes comes into
//! the album that is open. Everything is `capture op=tether`.
use crate::outside::ask;
use crate::session::{Page, Session};
use pn_base::{plain, rect, sys, with_tilde};
use pn_commands::doors::Door;
use pn_commands::tools::TetherGoes;
use pn_engine::tether::{Setting, Status};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("tether.title", "Camera", "相机"),
    ("tether.off", "Switch on Screen and camera recording first", "请先开启“录屏与摄像头录制”"),
    ("tether.person", "only the person at this Mac uses a camera, in the window", "相机只能由本机用户在窗口中使用"),
    ("tether.name", "Names", "文件名"),
    ("tether.as_camera", "As the camera names them", "使用相机的文件名"),
    ("tether.preset", "Look", "外观"),
    ("tether.before", "As the photo before", "与上一张相同"),
    ("tether.connect", "Connect", "连接"),
    ("tether.close", "Close", "关闭"),
    ("tether.end", "Disconnect", "断开"),
    ("tether.battery", "{name} · {n} %", "{name} · {n}%"),
    ("tether.live", "Live view", "实时取景"),
    ("tether.no_live", "This camera does not show what it sees", "该相机不提供实时取景"),
    ("tether.near", "Focus nearer", "对焦近移"),
    ("tether.far", "Focus farther", "对焦远移"),
    ("tether.auto", "Autofocus", "自动对焦"),
    ("tether.no_steps", "This camera does not focus by steps from here", "该相机不支持从此处逐步对焦"),
    ("tether.shoot", "Take photo", "拍摄"),
    ("tether.held", "The camera has it in its own hands now", "目前由相机自行控制"),
    ("tether.shutter", "Shutter", "快门"),
    ("tether.aperture", "Aperture", "光圈"),
    ("tether.iso", "ISO", "ISO"),
    ("tether.compensation", "Exposure", "曝光补偿"),
    ("tether.white_balance", "White", "白平衡"),
    ("tether.focus", "Focus", "对焦"),
    ("tether.program", "Mode", "模式"),
    ("tether.v.auto", "Auto", "自动"),
    ("tether.v.manual", "Manual", "手动"),
    ("tether.v.one_push", "Measured", "取样"),
    ("tether.v.daylight", "Daylight", "日光"),
    ("tether.v.fluorescent", "Fluorescent", "荧光灯"),
    ("tether.v.tungsten", "Tungsten", "钨丝灯"),
    ("tether.v.flash", "Flash", "闪光灯"),
    ("tether.v.macro", "Macro", "微距"),
    ("tether.v.aperture", "Aperture priority", "光圈优先"),
    ("tether.v.shutter", "Shutter priority", "快门优先"),
    ("tether.v.creative", "Creative", "创意"),
    ("tether.v.action", "Action", "运动"),
    ("tether.v.portrait", "Portrait", "人像"),
    ("tether.v.bulb", "Bulb", "B 门"),
    ("tether.v.continuous", "Continuous", "连续"),
    ("tether.v.manual_reverse", "Manual, reversed", "手动（反向）"),
    ("tether.v.preset", "Preset", "预设"),
    ("tether.own", "Camera's own {n}", "相机专有 {n}"),
    ("tether.which", "Camera", "相机"),
    ("tether.aside", "Not in their folder yet: {n}", "尚未写入文件夹：{n} 张"),
    ("tether.aside_why", "They could not be written into {folder}. They are kept on this Mac and come into the folder as soon as it can be written.", "无法写入 {folder}。照片已保存在本机，文件夹可写入后会自动移入。"),
    ("tether.left", "{n} photos of the camera could not be written into {folder}. They are kept on this Mac, and come there when it can be written and Pounce is opened or the camera is connected.", "有 {n} 张相机照片无法写入 {folder}。照片已保存在本机，文件夹可写入后，在打开 Pounce 或连接相机时会移入。"),
    ("tether.nowhere", "The camera was connected for “{film}”. While another project is open, its photos lie in their folder and come into no album", "相机是为“{film}”连接的。打开其他项目期间，照片只存入文件夹，不会进入相册"),
];
/// Connects a camera, or lets it go.
pub const ID: &str = "photo.tether";

#[derive(Default)]
struct State {
    /// What is asked before it is connected.
    open: bool,
    name: String,
    look: usize,
    hears: bool,
    /// How often something that went wrong was said.
    told: u64,
    goes: Option<TetherGoes>,
    /// Of several cameras, the one that is meant.
    which: usize,
    /// Pictures that could not be written the last time, and are kept: for which folder, how many.
    left: std::sync::Arc<parking_lot::Mutex<Vec<(std::path::PathBuf, usize)>>>,
}
fn id() -> Id {
    Id::new(ID)
}
/// Once per frame.
pub fn enable(s: &mut Session, ui: &mut Ui) {
    if !std::mem::replace(&mut ui.state::<State>(id()).hears, true) {
        let w = ui.waker();
        s.app.engine.tether.listen(move || w.wake());
        // what could not be written before Pounce was quit comes into its folder, or is said
        let (app, w, left) = (s.app.clone(), ui.waker(), ui.state::<State>(id()).left.clone());
        sys::spawn("pounce.tether.left", sys::Qos::Utility, move || {
            *left.lock() = app.engine.tether.bring_in();
            w.wake()
        });
    }
    let left = std::mem::take(&mut *ui.state::<State>(id()).left.lock());
    for (folder, n) in left {
        let folder = with_tilde(&folder.to_string_lossy());
        s.toast(ui, Toast::new(ToastKind::Warn, trf("tether.left", &[("n", &n.to_string()), ("folder", &plain::shown(&folder))])))
    }
    // a camera that was pulled out, a picture that did not come: said once
    let (why, n) = (s.app.engine.tether.error(), s.app.engine.tether.errors());
    if std::mem::replace(&mut ui.state::<State>(id()).told, n) != n && !why.is_empty() {
        s.refused(ui, "capture", None, &why)
    }
    // another film was opened, or the one that it was connected for is open again
    let goes = pn_commands::tools::tether_goes(&s.app);
    if std::mem::replace(&mut ui.state::<State>(id()).goes, Some(goes.clone())) != Some(goes.clone()) {
        match goes {
            TetherGoes::Well => {}
            TetherGoes::Nowhere(film) => s.toast(ui, Toast::new(ToastKind::Warn, trf("tether.nowhere", &[("film", &film)]))),
            TetherGoes::Back => ask(s, ui, "capture", json!({"op": "tether", "action": "state"})),
        }
    }
    ui.cmds.enable(ID, if s.open { Ok(()) } else { Err(tr("view.no_project").text) });
    ui.cmds.set_on(ID, s.app.engine.tether.status().is_some());
}
pub fn run(s: &mut Session, ui: &mut Ui) {
    if s.driven {
        return ui.held_back(tr("tether.person").text);
    }
    if s.app.engine.tether.status().is_some() {
        return ask(s, ui, "capture", json!({"op": "tether", "action": "stop"}));
    }
    if !s.app.doors.open(Door::Capture) {
        ui.persist.set_bool("section/app/capture", true);
        crate::bars::show_setting(s, ui, "capture");
        return s.toast(ui, Toast::new(ToastKind::Info, tr("tether.off").text));
    }
    ui.state::<State>(id()).open = true;
    ui.run("page.photo");
    ui.relayout()
}
/// A value as people read it.
fn word(v: &str) -> String {
    if let Some(n) = v.strip_prefix("own ") {
        return trf("tether.own", &[("n", n)]);
    }
    let k = format!("tether.v.{v}");
    STRINGS.iter().find(|e| e.0 == k).map_or_else(|| v.to_string(), |e| tr(e.0).text.to_string())
}
fn name_of(id: &str) -> &'static str {
    let k = format!("tether.{id}");
    STRINGS.iter().find(|e| e.0 == k).map_or("", |e| tr(e.0).text)
}
/// At the top of the column of what changes a photo, while a camera is connected or about to be.
pub fn ui(ui: &mut Ui, s: &mut Session, r: &mut Rect) {
    match s.app.engine.tether.status() {
        Some(st) => {
            ui.state::<State>(id()).open = false;
            ui.scope("tether", |ui| on(ui, s, &st, r))
        }
        None if ui.state::<State>(id()).open => ui.scope("tether", |ui| off(ui, s, r)),
        None => {}
    }
}
fn row(ui: &mut Ui, r: &mut Rect, h: f32) -> Rect {
    let x = r.cut_t(h).inset2(dim::PAD, 2.0);
    let _ = ui;
    x
}
fn named(ui: &mut Ui, at: Rect, name: &str, w: f32) -> Rect {
    let mut at = at;
    let l = at.cut_l(w);
    ui.draw.text_elided(l, name, T11, ui.theme.text_2, Align::Left, Elide::End);
    at
}
fn end(ui: &mut Ui, r: &mut Rect) {
    let l = r.cut_t(6.0);
    ui.draw.rect(rect(l.x, l.b() - 1.0, l.w, 1.0), ui.theme.line_soft);
}
fn off(ui: &mut Ui, s: &mut Session, r: &mut Rect) {
    let mut st = std::mem::take(ui.state::<State>(id()));
    let at = row(ui, r, 30.0);
    let at = named(ui, at, tr("tether.name").text, 84.0);
    TextField::new(Caption::keyed("name", tr("tether.name").text)).placeholder(tr("tether.as_camera").text).at(at.mid_strip(22.0)).show(ui, &mut st.name);
    // (which of them is known when one was looked for)
    let all = s.app.engine.tether.several();
    if all.len() > 1 {
        st.which = st.which.min(all.len() - 1);
        let names: Vec<Choice> = all.iter().map(|n| Choice::new(n, n)).collect();
        let at = row(ui, r, 30.0);
        let at = named(ui, at, tr("tether.which").text, 84.0);
        Dropdown::new(Caption::keyed("which", tr("tether.which").text), &names).at(at.mid_strip(22.0)).show(ui, &mut st.which);
    }
    let zh = pn_ui::i18n::lang() == Lang::Zh;
    let mut items = vec![Choice::new("", tr("tether.before").text)];
    items.extend(pn_color::looks::LOOKS.iter().map(|l| Choice::new(l.id, if zh { l.zh } else { l.en })));
    let at = row(ui, r, 30.0);
    let at = named(ui, at, tr("tether.preset").text, 84.0);
    Dropdown::new(Caption::keyed("preset", tr("tether.preset").text), &items).at(at.mid_strip(22.0)).show(ui, &mut st.look);
    let mut at = row(ui, r, 32.0);
    let close = at.cut_r(80.0);
    at.cut_r(8.0);
    if Button::new(tr("tether.connect")).primary().at(at.mid_strip(24.0)).show(ui).clicked {
        if s.driven {
            ui.held_back(tr("tether.person").text)
        } else {
            let mut a = json!({"op": "tether", "action": "start", "name": st.name.trim()});
            if let Some(q) = s.seq().filter(|q| q.album) {
                a["album"] = json!(format!("timeline:{}", q.id))
            }
            if let Some(n) = all.get(st.which).filter(|_| all.len() > 1) {
                a["source"] = json!(n)
            }
            if st.look > 0 {
                a["preset"] = json!({"look": items[st.look].key})
            }
            ask(s, ui, "capture", a)
        }
    }
    if Button::new(tr("tether.close")).ghost().at(close.mid_strip(24.0)).show(ui).clicked {
        st.open = false;
        ui.relayout()
    }
    end(ui, r);
    *ui.state::<State>(id()) = st
}
fn on(ui: &mut Ui, s: &mut Session, st: &Status, r: &mut Rect) {
    let t = ui.theme;
    let mut at = row(ui, r, 30.0);
    let b = at.cut_r(84.0);
    let name = st.battery.map_or_else(|| st.camera.clone(), |n| trf("tether.battery", &[("name", &st.camera), ("n", &n.to_string())]));
    ui.draw.text_elided(at, &name, T11, t.text_1, Align::Left, Elide::Middle);
    ui.node(Id::NONE, "camera", at, Role::Text, &name, |_| {});
    if Button::new(tr("tether.end")).ghost().at(b.mid_strip(22.0)).show(ui).clicked {
        run(s, ui)
    }
    if st.aside > 0 {
        let at = row(ui, r, 24.0);
        let (text, folder) = (trf("tether.aside", &[("n", &st.aside.to_string())]), plain::shown(&with_tilde(&st.folder.to_string_lossy())));
        ui.draw.text_elided(at, &text, T11, t.warn, Align::Left, Elide::End);
        let id = ui.make_id("aside");
        ui.node(id, "aside", at, Role::Text, &text, |_| {});
        ui.interact(at, id, Sense::HOVER).tip(ui, &trf("tether.aside_why", &[("folder", &folder)]));
    }
    // two beside each other
    for two in st.settings.chunks(2) {
        let mut at = row(ui, r, 28.0);
        let half = (at.w - 8.0) * 0.5;
        for x in two {
            let mine = at.cut_l(half);
            at.cut_l(8.0);
            setting(ui, s, x, mine)
        }
    }
    let mut at = row(ui, r, 30.0);
    let mut live = st.live;
    let why = (!st.sees).then(|| tr("tether.no_live").text);
    let c = at.cut_l((at.w * 0.5).floor());
    if Checkbox::new(tr("tether.live")).unavailable(why).at(c.mid_strip(22.0)).show(ui, &mut live).clicked {
        if s.driven {
            ui.held_back(tr("tether.person").text)
        } else {
            ask(s, ui, "capture", json!({"op": "tether", "action": "live", "on": live}))
        }
    }
    let no = (!st.steps).then(|| tr("tether.no_steps").text);
    let w = at.w / 3.0;
    for (key, icon, n, why) in [("tether.near", "minus", Some(-1), no), ("tether.auto", "focus_peaking", None, None), ("tether.far", "plus", Some(1), no)] {
        let mine = at.cut_l(w);
        if IconButton::new(icon, tr(key)).unavailable(why).at(mine.centered(24.0, 22.0)).show(ui).clicked {
            let mut a = json!({"op": "tether", "action": "focus"});
            if let Some(n) = n {
                a["steps"] = json!(n)
            }
            ask(s, ui, "capture", a)
        }
    }
    let at = row(ui, r, 34.0);
    if Button::new(tr("tether.shoot")).primary().icon("camera").at(at.mid_strip(26.0)).show(ui).clicked {
        if s.driven {
            ui.held_back(tr("tether.person").text)
        } else {
            ask(s, ui, "capture", json!({"op": "tether", "action": "shoot"}))
        }
    }
    end(ui, r)
}
fn setting(ui: &mut Ui, s: &mut Session, x: &Setting, at: Rect) {
    let name = name_of(x.id);
    let at = named(ui, at, name, 56.0);
    let words: Vec<String> = x.choices.iter().map(|c| word(c)).collect();
    let now = word(&x.value);
    let mut items: Vec<Choice> = x.choices.iter().zip(&words).map(|(k, w)| Choice::new(k, w)).collect();
    // (what it has and cannot be set to)
    let mut i = x.choices.iter().position(|c| *c == x.value).unwrap_or_else(|| {
        items.push(Choice::new(&x.value, &now));
        items.len() - 1
    });
    let was = i;
    let why = (!x.set).then(|| tr("tether.held").text);
    Dropdown::new(Caption::keyed(x.id, name), &items).unavailable(why).at(at.mid_strip(22.0)).show(ui, &mut i);
    if i != was && i < x.choices.len() {
        ask(s, ui, "capture", json!({"op": "tether", "action": "set", "setting": x.id, "value": x.choices[i]}))
    }
}
/// What a camera sees is in the viewer.
pub fn shown(s: &Session) -> Option<pn_engine::tether::Seen> {
    if s.page == Page::Photo { s.app.engine.tether.seen() } else { None }
}
