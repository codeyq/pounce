//! Capture cards in the settings: the section Capture cards has their plug-ins, which the person allows and looks for; their inputs are then sources like cameras in Screen and camera recording,
//! where the deck behind the one that is ticked is driven, and a list of places of its tape is recorded. Everything is `capture op=cards|deck|batch`, by the person's hand alone.
use crate::allowed;
use crate::number_field::Number;
use crate::outside::{ask, line};
use crate::session::Session;
use pn_media::card;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Instant;

pub const STRINGS: &[Entry] = &[
    ("cards.look", "Look for capture cards", "查找采集卡"),
    ("cards.title", "Capture cards", "采集卡"),
    ("cards.none", "A capture card needs a plug-in for it in the folder Capture Cards", "采集卡需要在“Capture Cards”文件夹中放入对应的插件"),
    ("cards.rewind", "Rewind", "倒带"),
    ("cards.play", "Play", "播放"),
    ("cards.stop", "Stop", "停止"),
    ("cards.forward", "Forward", "快进"),
    ("cards.go", "Go to", "转到"),
    ("cards.batch", "Batch capture…", "批量采集…"),
    ("cards.lists", "Places of the tape (table, ALE, EDL)", "磁带位置列表（表格、ALE、EDL）"),
    ("cards.on", "Batch capture: {n} of {of}", "批量采集：{n}/{of}"),
    ("cards.end", "End", "结束"),
    ("cards.record", "Record", "录制"),
    ("cards.tape", "Put in tape {reel}", "请放入磁带 {reel}"),
    ("cards.tape_in", "Tape is in", "磁带已放入"),
    ("cards.preroll", "Pre-roll, seconds", "预卷（秒）"),
    ("cards.handles", "Handles, frames", "余量（帧）"),
    ("cards.codec", "Codec", "编码"),
    ("cards.done", "Batch capture: {n} of {of} recorded", "批量采集：已录制 {n}/{of}"),
    ("cards.failed", "{name}: {why}", "{name}：{why}"),
    ("cards.person", "only the person at this Mac drives a deck, in the window", "录机只能由本机用户在窗口中控制"),
];
#[derive(Default)]
pub struct Cards {
    pub deck: Value,
    pub batch: Value,
    seen: Option<Instant>,
    cue: String,
    /// What a batch is begun with: seconds before every place, frames more on each side, and what it is written in.
    preroll: Option<f64>,
    handles: Option<f64>,
    codec: usize,
    list: Option<Ticket<Vec<PathBuf>>>,
    /// The batch that was said to be done.
    told: bool,
    /// What was said of the plug-ins, and whether that was asked.
    pub said: Value,
    asked: bool,
}
const OF: allowed::Of = allowed::Of { tool: "capture", op: "cards", kind: &pn_media::allowed::INPUTS, none: "cards.none", look: "cards.look" };
/// The plug-ins.
pub fn section(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if !Section::new(tr("cards.title")).addr("app/cards").persist("app/cards").closed(true).show(ui).open {
        s.win.outside.cards.asked = false;
        return;
    }
    if !std::mem::replace(&mut s.win.outside.cards.asked, true) {
        ask(s, ui, "capture", json!({"op": "cards"}))
    }
    let o = s.win.outside.cards.said.clone();
    if allowed::rows(ui, s, &OF, &o) {
        tell(s, ui, json!({"op": "cards", "action": "look"}))
    }
    for x in o["inputs"].as_array().into_iter().flatten() {
        let (id, name) = (x["id"].as_str().unwrap_or(""), x["name"].as_str().unwrap_or(""));
        line(ui, &format!("cards.input.{id}"), name, t.text_2)
    }
    ui.space(6.0)
}
/// What a command answered.
pub fn answered(s: &mut Session, ui: &mut Ui, op: &str, a: &Value, o: &Value) {
    match op {
        "deck" => s.win.outside.cards.deck = o.clone(),
        "batch" => {
            let (was, now) = (s.win.outside.cards.batch["on"] == true || a["action"] == "start", o["on"] == true);
            if a["action"] == "start" {
                s.win.outside.cards.told = false
            }
            s.win.outside.cards.batch = o.clone();
            if was && !now && !std::mem::replace(&mut s.win.outside.cards.told, true) {
                let done = o["done"].as_array().cloned().unwrap_or_default();
                let good = done.iter().filter(|d| d["error"].is_null()).count();
                let text = trf("cards.done", &[("n", &good.to_string()), ("of", &o["of"].to_string())]);
                s.toast(ui, Toast::new(if good == done.len() { ToastKind::Ok } else { ToastKind::Warn }, text));
                for d in done.iter().filter(|d| !d["error"].is_null()) {
                    let why = d["error"].as_str().unwrap_or("");
                    let text = trf("cards.failed", &[("name", d["name"].as_str().unwrap_or("")), ("why", &crate::said::told(why))]);
                    s.toast(ui, Toast::new(ToastKind::Warn, text))
                }
            }
        }
        _ => {
            s.win.outside.cards.said = o.clone();
            // (allowed, to be used: what it has is looked for)
            if a["action"] == "allow" {
                tell(s, ui, json!({"op": "cards", "action": "look"}))
            }
        }
    }
    ui.relayout()
}
/// What a batch can be written in.
const CODECS: [(&str, &str); 3] = [("hevc", "HEVC"), ("h264", "H.264"), ("av1", "AV1")];
/// A batch that is under way: how far it is, the tape that it waits for, and how it is ended. True: there is one.
pub fn batch(ui: &mut Ui, s: &mut Session) -> bool {
    let (t, b) = (ui.theme, s.app.engine.decks.batch());
    if !b.on && s.win.outside.cards.batch["on"] != true {
        return false;
    }
    // (it is asked while it is looked at: what became of it is said when it ends)
    if s.win.outside.cards.seen.is_none_or(|t| t.elapsed().as_secs_f32() > 0.25) {
        s.win.outside.cards.seen = Some(Instant::now());
        ask(s, ui, "capture", json!({"op": "batch"}))
    }
    ui.repaint_after(0.25);
    if !b.on {
        return false;
    }
    line(ui, "cards.on", &trf("cards.on", &[("n", &b.n.to_string()), ("of", &b.of.to_string())]), t.err);
    let waits = b.does == pn_engine::deck::TAPE;
    if waits {
        line(ui, "cards.tape", &trf("cards.tape", &[("reel", &b.reel)]), t.warn)
    }
    ui.row(28.0, |ui| {
        ui.space(10.0);
        if waits && Button::new(tr("cards.tape_in")).primary().show(ui).clicked {
            tell(s, ui, json!({"op": "batch", "action": "tape"}))
        }
        if Button::new(tr("cards.end")).show(ui).clicked {
            tell(s, ui, json!({"op": "batch", "action": "stop"}))
        }
    });
    true
}
/// Below the sources. `one`: the camera or input that is ticked, when it is one.
pub fn ui(ui: &mut Ui, s: &mut Session, one: Option<&str>) {
    let Some(x) = one.and_then(|o| card::known().into_iter().find(|i| i.id == o && i.deck)) else { return };
    let t = ui.theme;
    let open = s.win.outside.cards.deck["source"] == x.id.as_str();
    // (it is asked while it is looked at)
    if open && s.win.outside.cards.seen.is_none_or(|t| t.elapsed().as_secs_f32() > 0.25) {
        s.win.outside.cards.seen = Some(Instant::now());
        ask(s, ui, "capture", json!({"op": "deck"}))
    }
    if open {
        ui.repaint_after(0.25)
    }
    let at = s.win.outside.cards.deck["timecode"].as_str().filter(|_| open).unwrap_or("--:--:--:--").to_string();
    line(ui, "cards.at", &format!("{} · {at}", x.name), t.text_2);
    ui.row(28.0, |ui| {
        ui.space(10.0);
        // (a camera behind a card is told to record on its own card or tape)
        for (key, a) in [("cards.rewind", "rewind"), ("cards.play", "play"), ("cards.stop", "stop"), ("cards.forward", "forward"), ("cards.record", "record")] {
            if Button::new(tr(key)).ghost().show(ui).clicked {
                tell(s, ui, json!({"op": "deck", "action": a, "source": x.id}))
            }
        }
    });
    let mut cue = std::mem::take(&mut s.win.outside.cards.cue);
    let r = ui.alloc_fill(28.0);
    let field = pn_base::rect(r.x + 10.0, r.y + 3.0, 110.0, 22.0);
    let f = TextField::new(Caption::keyed("cue", tr("cards.go").text)).placeholder("01:00:00:00").at(field).show(ui, &mut cue);
    let go = Button::new(tr("cards.go")).at(pn_base::rect(field.r() + 6.0, field.y, 70.0, 22.0)).show(ui).clicked;
    if (go || f.ended && !f.cancelled) && !cue.trim().is_empty() {
        tell(s, ui, json!({"op": "deck", "action": "cue", "source": x.id, "timecode": cue.trim()}))
    }
    s.win.outside.cards.cue = cue;
    let (mut before, mut more, mut codec) = (s.win.outside.cards.preroll, s.win.outside.cards.handles, s.win.outside.cards.codec);
    // (with what a batch has that says nothing else, as the command has it)
    for (key, arg, now, usual, decimals) in [("cards.preroll", "preroll", &mut before, 5.0, 1), ("cards.handles", "handles", &mut more, 0.0, 0)] {
        let name = tr(STRINGS.iter().find(|x| x.0 == key).map_or("", |x| x.0)).text;
        let at = crate::outside::beside(ui, name);
        let n = Number::of(key, name, "capture", arg).usual(usual).decimals(decimals);
        if let Some(x) = n.show(ui, at, Some(now.unwrap_or(usual))) {
            *now = x.v
        }
    }
    let at = crate::outside::beside(ui, tr("cards.codec").text);
    let items = CODECS.map(|c| Choice::new(c.0, c.1));
    Dropdown::new(Caption::keyed("cards.codec", tr("cards.codec").text), &items).at(at).show(ui, &mut codec);
    let mut begin = json!({"op": "batch", "action": "start", "source": x.id, "codec": CODECS[codec.min(CODECS.len() - 1)].0});
    if let Some(n) = before {
        begin["preroll"] = json!(n)
    }
    if let Some(n) = more {
        begin["handles"] = json!(n as i64)
    }
    (s.win.outside.cards.preroll, s.win.outside.cards.handles, s.win.outside.cards.codec) = (before, more, codec.min(CODECS.len() - 1));
    ui.row(28.0, |ui| {
        ui.space(10.0);
        if Button::new(tr("cards.batch")).show(ui).clicked {
            if s.driven {
                return ui.held_back(tr("cards.person").text);
            }
            let p = OpenPanel::file().types(&["csv", "tsv", "txt", "ale", "edl"]).title(tr("cards.lists").text);
            s.win.outside.cards.list = Some(ui.plat.open_panel(p));
            ui.repaint_after(0.1)
        }
    });
    if let Some(t) = s.win.outside.cards.list.take() {
        match t.poll() {
            Some(v) => if let Some(f) = v.into_iter().next() {
                begin["path"] = json!(f);
                tell(s, ui, begin)
            },
            None => {
                s.win.outside.cards.list = Some(t);
                ui.repaint_after(0.1)
            }
        }
    }
}
fn tell(s: &mut Session, ui: &mut Ui, a: Value) {
    if s.driven {
        return ui.held_back(tr("cards.person").text);
    }
    if a["op"] == "cards" {
        s.win.outside.look_again()
    }
    ask(s, ui, "capture", a)
}
