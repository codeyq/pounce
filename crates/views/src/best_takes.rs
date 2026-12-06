//! The takes of a line beside each other (ai-best-take): `media.takes` compares what is said more than once in the chosen recordings, and the Inspector lists the readings of
//! every line, the best first, each with its reasons and with what could not be judged. A press shows one in the source viewer; nothing is chosen for anybody.
use crate::inspector::grid::{Grid, Head};
use crate::session::Session;
use crate::tasks::{Task, TaskState};
use parking_lot::Mutex;
use pn_base::{Id, Time};
use pn_commands::Ctx;
use pn_commands::bound::Here;
use pn_model::*;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("besttakes.title", "Takes of a line", "同一句的各条"),
    ("besttakes.looking", "Comparing…", "正在比对…"),
    ("besttakes.none", "Nothing is said twice in them", "其中没有重复说过的话"),
    ("besttakes.as_written", "said as the line is", "与台词一致"),
    ("besttakes.words", "{x} words differ", "有 {x} 个词不同"),
    ("besttakes.unfinished", "stops before the end", "没有说完"),
    ("besttakes.again", "begins again: {x}", "重新开始：{x}"),
    ("besttakes.filler", "says {x}", "夹杂“{x}”"),
    ("besttakes.pause", "stops for {x} s", "中途停顿 {x} 秒"),
    ("besttakes.eyes", "eyes closed, {x} %", "闭眼 {x} %"),
    ("besttakes.soft", "less sharp, {x} %", "清晰度较低，{x} %"),
    ("besttakes.away", "looks elsewhere, {x} %", "视线移开 {x} %"),
    ("besttakes.noise", "room {x} dB below the voice", "环境声仅比人声低 {x} dB"),
    ("besttakes.clipped", "recorded too loud", "录音过载"),
    ("besttakes.no_picture", "not judged: no picture", "未评估：没有画面"),
    ("besttakes.no_focus", "not judged: focus", "未评估：焦点"),
    ("besttakes.no_eyes", "not judged: eye line", "未评估：视线"),
    ("besttakes.no_sound", "not judged: sound", "未评估：声音"),
];
pub struct Row {
    /// The line, before the first of its takes.
    line: Option<String>,
    place: u64,
    media: Id,
    name: String,
    from: f64,
    why: Vec<(String, String)>,
}
type Answer = (Here, std::result::Result<Value, String>);
#[derive(Default)]
pub struct Takes {
    media: Vec<Id>,
    here: Option<Here>,
    rows: Vec<Row>,
    task: Option<Task>,
    done: Arc<Mutex<Vec<Answer>>>,
    looked: bool,
}
/// Compares what is said again in these recordings.
pub fn look(s: &mut Session, ui: &mut Ui, media: Vec<Id>) {
    if let Some(t) = s.win.takes.task.take() {
        t.cancel()
    }
    let (app, here, done, wake) = (s.app.clone(), s.app.here(), s.win.takes.done.clone(), ui.waker());
    let ids: Vec<String> = media.iter().map(|i| format!("media:{i}")).collect();
    let x = &mut s.win.takes;
    (x.media, x.here, x.looked) = (media, Some(here.clone()), false);
    x.rows.clear();
    let name = ui.cmds.label("media.takes").to_string();
    let task = s.tasks.spawn(&name, "star", ui.waker(), move |t| {
        let c = Ctx { actor: "person", progress: &|p, n| t.progress(p as f32, n), cancelled: &|| t.cancelled() };
        let r = app.for_project(&here, || app.call(&c, "media_analyze", json!({"op": "takes", "ids": ids})));
        if !t.cancelled() {
            done.lock().push((here.clone(), r.as_ref().map(|o| o.json.clone()).map_err(|e| format!("{e:#}"))));
            wake.wake()
        }
        r.map(drop)
    });
    s.win.takes.task = Some(task)
}
/// Once per pass.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    let v = std::mem::take(&mut *s.win.takes.done.lock());
    for (here, r) in v {
        if !here.is(&s.app.engine.doc) {
            continue;
        }
        let o = match r {
            Ok(o) => o,
            Err(e) if e.contains("nothing is said twice") => json!({}),
            Err(e) => {
                s.toast(ui, Toast::new(ToastKind::Error, crate::said::why(&e)));
                continue;
            }
        };
        let mut rows = vec![];
        for l in o["lines"].as_array().into_iter().flatten() {
            let mut line = l["line"].as_str().map(str::to_string);
            for t in l["takes"].as_array().into_iter().flatten() {
                let told = |k: &str| t[k].as_array().into_iter().flatten().map(|w| (w["what"].as_str().unwrap_or("").to_string(), w["of"].as_str().unwrap_or("").to_string())).collect::<Vec<_>>();
                let mut why = told("why");
                why.extend(told("not_judged").into_iter().map(|w| (format!("no {}", w.0), w.1)));
                rows.push(Row { line: line.take(), place: t["place"].as_u64().unwrap_or(0), media: t["media"].as_str().and_then(pn_commands::parse_id).unwrap_or(0), name: t["name"].as_str().unwrap_or("").into(), from: t["from"].as_f64().unwrap_or(0.0), why })
            }
        }
        (s.win.takes.rows, s.win.takes.looked) = (rows, true);
        ui.relayout()
    }
}
fn reason(what: &str, of: &str) -> String {
    let k = match what {
        "as_written" => "besttakes.as_written",
        "words" => "besttakes.words",
        "unfinished" => "besttakes.unfinished",
        "again" => "besttakes.again",
        "filler" => "besttakes.filler",
        "pause" => "besttakes.pause",
        "eyes" => "besttakes.eyes",
        "soft" => "besttakes.soft",
        "away" => "besttakes.away",
        "noise" => "besttakes.noise",
        "clipped" => "besttakes.clipped",
        "no picture" => "besttakes.no_picture",
        "no focus" => "besttakes.no_focus",
        "no eye_line" => "besttakes.no_eyes",
        _ => "besttakes.no_sound",
    };
    trf(k, &[("x", of)])
}
/// The section of the Inspector of a recording that was compared.
pub fn section(g: &mut Grid, ui: &mut Ui, s: &mut Session, m: &MediaItem) {
    let x = &s.win.takes;
    let running = x.task.as_ref().is_some_and(|t| t.state() == TaskState::Running);
    if !x.media.contains(&m.id) || !(x.looked || running) || !x.here.as_ref().is_some_and(|h| h.is(&s.app.engine.doc)) {
        return;
    }
    if !g.head(ui, &Head { title: tr("besttakes.title").text, ..Head::new("media/takes") }, false).open {
        return;
    }
    let t = ui.theme;
    if running {
        return g.hint(ui, tr("besttakes.looking").text, t.text_2);
    }
    if x.rows.is_empty() {
        return g.hint(ui, tr("besttakes.none").text, t.text_2);
    }
    let mut go = None;
    for (i, k) in s.win.takes.rows.iter().enumerate() {
        if let Some(l) = &k.line {
            g.hint(ui, l, t.text_1);
        }
        let r = ui.alloc_fill(36.0);
        if !ui.builds(r) {
            continue;
        }
        let why = k.why.iter().map(|w| reason(&w.0, &w.1)).collect::<Vec<_>>().join(" · ");
        let id = ui.make_id(("take", i));
        let o = ui.press_row("takes", r, id);
        let lit = ui.row_fill(r, k.media == m.id, o.hovered, false);
        let mut b = r.inset2(10.0, 2.0);
        ui.draw.text_in(b.cut_l(22.0).cut_t(16.0), &k.place.to_string(), N11, t.promote_if(t.text_1, lit), Align::Left);
        ui.draw.text_elided(b.cut_t(16.0), &k.name, T11, t.promote_if(t.text_1, lit), Align::Left, Elide::Middle);
        ui.draw.text_elided(b, &why, T11, t.promote_if(t.text_2, lit), Align::Left, Elide::End);
        ui.tooltip(&o, &why, None, None);
        ui.node(id, ("take", i), r, Role::Row, &k.name, |n| {
            n.value(&why).flag(Flags::SELECTED, k.media == m.id);
        });
        if o.clicked {
            go = Some((k.media, k.from))
        }
    }
    if let Some((media, from)) = go {
        s.click(crate::objects::Obj::Media(media), None);
        s.show_source(media);
        s.app.engine.source.seek(Time::from_secs(from), false)
    }
}
