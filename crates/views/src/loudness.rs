//! Loudness panel (C-38): numbers of the programme, their history on the programme's time, measuring and normalising.
use crate::audio::{self, db_text, loud};
use crate::objects::Obj;
use crate::params::Params;
use crate::session::Session;
use pn_base::Time;
use pn_engine::loudness::STEP;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("loud.standard", "Target", "目标"),
    ("loud.ebu", "EBU R128 −23", "EBU R128 −23"),
    ("loud.atsc", "ATSC A/85 −24", "ATSC A/85 −24"),
    ("loud.streaming14", "Streaming −14", "流媒体 −14"),
    ("loud.streaming16", "Streaming −16", "流媒体 −16"),
    ("loud.dialogue", "Dialogue −27", "影院对白 −27"),
    ("loud.custom", "Custom", "自定义"),
    ("loud.integrated", "Integrated", "综合"),
    ("loud.short", "Short-term", "短时"),
    ("loud.momentary", "Momentary", "瞬时"),
    ("loud.range", "Loudness range", "响度范围"),
    ("loud.peak", "True peak", "真峰值"),
    ("loud.max", "max {v}", "最大 {v}"),
    ("loud.measured", "Whole programme, measured", "整条时间线，已测量"),
    ("loud.heard", "What was played", "已播放的部分"),
    ("loud.old", "The timeline has changed since the measurement", "测量之后时间线已改动"),
    ("loud.measuring", "Measuring {n} %", "测量中 {n} %"),
    ("loud.none", "Play, or analyse the whole programme", "播放，或分析整条时间线"),
    ("loud.scale9", "EBU +9 scale", "EBU +9 刻度"),
    ("loud.scale18", "EBU +18 scale", "EBU +18 刻度"),
    ("loud.overs", "{n} true-peak overs", "{n} 处真峰值超标"),
    ("loud.main", "Main to the target", "主输出到目标"),
    ("loud.clips", "Selected clips to the target", "所选片段到目标"),
    ("loud.no_clips", "Select clips with sound first", "先选中有声音的片段"),
    ("loud.history", "Loudness history", "响度历史"),
];
#[derive(Default)]
pub struct Loudness {}
impl Loudness {
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        audio::frame(s, ui);
        let nine = ui.persist.bool("loudness.scale9").unwrap_or(false);
        let field = ui.persist.bool("loudness.field").unwrap_or(false);
        let (mut flip, mut turn) = (false, false);
        let (f, g) = (&mut flip, &mut turn);
        let out = Panel::new("loudness", tr("panel.loudness")).tools(move |ui| {
            IconButton::cmd("audio.loudnessReset").small().show(ui);
            let o = IconButton::new("more", Caption::keyed("options", tr("ui.more").text)).small().show(ui);
            let items = || Menu::new().item("s18", tr("loud.scale18").text).checked(!nine).item("s9", tr("loud.scale9").text).checked(nine).sep().item("field", tr("field.title").text).checked(field);
            match ui.menu_button(&o, items).as_deref() {
                Some("field") => *g = true,
                Some(x) if (x == "s9") != nine => *f = true,
                _ => {}
            }
        });
        out.show(ui, area, |ui| {
            let r = ui.avail();
            if s.seq().is_none() {
                EmptyState { icon: "loudness", text: tr("audio.no_timeline").text, hint: "", cmds: &[] }.show(ui, r);
                return;
            }
            ScrollArea::vertical("scroll").show(ui, r, |ui| body(ui, s, r, nine, field));
        });
        if turn {
            ui.persist.set_bool("loudness.field", !field);
            ui.relayout();
        }
        if flip {
            ui.persist.set_bool("loudness.scale9", !nine);
            ui.repaint();
        }
    }
}
/// What the numbers are about.
enum Source {
    Measured,
    Old,
    Heard,
    Nothing,
}
fn body(ui: &mut Ui, s: &mut Session, view: Rect, nine: bool, field: bool) {
    let t = ui.theme;
    ui.gap(0.0);
    ui.space(4.0);
    target_row(ui, s);
    let (target, limit) = loud::target(s);
    let seq = s.seq().cloned();
    let done = s.audio.loud.done.clone();
    let src = match (&done, &seq) {
        (Some(d), Some(q)) if d.stamp == loud::stamp(&s.f.p, q) => Source::Measured,
        (Some(_), _) => Source::Old,
        _ if !s.audio.loud.heard.is_empty() => Source::Heard,
        _ => Source::Nothing,
    };
    let live = s.audio.loudness;
    let max = s.audio.loud.max;
    let playing = s.f.playing;
    let (i, lra, tp, mm, ms) = match &done {
        Some(d) => {
            let m = &d.report.measure;
            (m.loudness.integrated, m.loudness.range, m.true_peak, m.loudness.max_momentary, m.loudness.max_short_term)
        }
        None => (live.integrated, live.range, max[2], max[0], max[1]),
    };
    let idle = matches!(src, Source::Nothing) && !s.audio.loud.running();
    // nothing to read yet: what measures comes first
    if idle {
        buttons(ui, s, target, limit);
    }
    // integrated: one label, one baseline
    let r = ui.alloc_fill(44.0);
    let b = r.inset2(10.0, 0.0);
    let base = ui.draw.baseline(b.cy(), N28);
    let dash = |v: f32| if v <= -70.0 { "—".to_string() } else { db_text(v, 1) };
    let ink = |v: f32, c: Color| if v <= -70.0 { t.text_3 } else { c };
    ui.draw.text(b.x, base, tr("loud.integrated").text, T11, t.text_2);
    let unit = ui.draw.text.width("LUFS", T11);
    ui.draw.text(b.r() - unit, base, "LUFS", T11, t.text_3);
    let txt = dash(i);
    // the dash of a large font floats above the line
    let f = if i <= -70.0 { N13 } else { N28 };
    let w = ui.draw.text.width(&txt, f);
    ui.draw.text(b.r() - unit - 6.0 - w, base, &txt, f, ink(i, loud::color(t, i, target)));
    ui.node(Id::NONE, "integrated", r, Role::Text, tr("loud.integrated").text, |n| {
        n.value(format!("{txt} LUFS"));
    });
    let cells = [
        ("loud.short", live.short_term, "LUFS", Some(ms), t.text_1),
        ("loud.momentary", live.momentary, "LUFS", Some(mm), t.text_1),
        ("loud.range", if lra > 0.0 { lra } else { -120.0 }, "LU", None, t.text_1),
        ("loud.peak", tp, "dBTP", None, if tp > limit { t.err } else { t.ok }),
    ];
    for pair in cells.chunks(2) {
        let r = ui.alloc_fill(28.0).inset2(10.0, 0.0);
        let w = (r.w - 12.0) * 0.5;
        let base = ui.draw.baseline(r.cy(), N13);
        for (k, (name, v, unit, m, c)) in pair.iter().enumerate() {
            let b = rect(r.x + k as f32 * (w + 12.0), r.y, w, r.h);
            let shown = if matches!(*name, "loud.short" | "loud.momentary") && !playing && *v <= -70.0 { -120.0 } else { *v };
            let txt = dash(shown);
            let uw = ui.draw.text.width(unit, T10);
            let nw = ui.draw.text.width(&txt, N13);
            ui.draw.text(b.r() - uw, base, unit, T10, t.text_3);
            ui.draw.text(b.r() - uw - 4.0 - nw, base, &txt, N13, ink(shown, *c));
            // the word where it fits, else the letter that everybody knows
            let room = b.w - uw - nw - 12.0;
            let word = tr(name).text;
            let short = match *name {
                "loud.short" => "S",
                "loud.momentary" => "M",
                "loud.range" => "LRA",
                _ => "TP",
            };
            let label = if ui.draw.text.width(word, T11) <= room { word } else { short };
            let lw = ui.draw.text(b.x, base, label, T11, t.text_2);
            let sub = m.filter(|m| *m > -70.0).map(|m| trf("loud.max", &[("v", &db_text(m, 1))]));
            if let Some(x) = &sub {
                let xw = ui.draw.text.width(x, N10);
                if lw + xw + 14.0 < room {
                    ui.draw.text(b.x + lw + 8.0, base, x, N10, t.text_3);
                }
            }
            let id = ui.make_id(*name);
            let o = ui.interact(b, id, Sense::HOVER);
            ui.tooltip(&o, word, None, sub.as_deref());
            ui.node(id, *name, b, Role::Text, word, |n| {
                n.value(format!("{txt} {unit}"));
            });
        }
    }
    surround(ui, s, done.as_ref());
    // what they are about
    let r = ui.alloc_fill(18.0).inset2(10.0, 0.0);
    let (text, c) = match (&src, &s.audio.loud.task) {
        (_, Some(k)) if s.audio.loud.running() => (trf("loud.measuring", &[("n", &format!("{:.0}", k.fraction().unwrap_or(0.0) * 100.0))]), t.text_2),
        (Source::Measured, _) => (tr("loud.measured").to_string(), t.text_3),
        (Source::Old, _) => (tr("loud.old").to_string(), t.warn),
        (Source::Heard, _) => (tr("loud.heard").to_string(), t.text_3),
        _ => (tr("loud.none").to_string(), t.text_3),
    };
    let overs = done.as_ref().map_or(0, |d| d.report.history.overs(limit).len());
    let more = if overs > 0 { trf("loud.overs", &[("n", &overs.to_string())]) } else { String::new() };
    let w = ui.draw.text.width(&more, T10);
    ui.draw.text_elided(rect(r.x, r.y, r.w - w - 8.0, r.h), &text, T10, c, Align::Left, Elide::End);
    ui.draw.text_in(r, &more, T10, t.err, Align::Right);
    if field {
        let r = ui.alloc_fill(126.0).inset2(10.0, 3.0);
        audio::field::draw(ui, s, r);
    }
    // history takes what is left
    let h = (view.b() - ui.avail().y - if idle { 6.0 } else { 40.0 }).max(102.0);
    let r = ui.alloc_fill(h).inset2(10.0, 3.0);
    history(ui, s, r, nine, target, limit, i);
    if !idle {
        buttons(ui, s, target, limit);
    }
}
/// Of a main output of more than two channels: its scope, and what was measured of the stereo and the mono that are made of it.
fn surround(ui: &mut Ui, s: &Session, done: Option<&loud::Done>) {
    if s.audio.bed.count() == 0 {
        return;
    }
    let t = ui.theme;
    let side = (ui.avail().w - 20.0).clamp(100.0, 170.0);
    let r = ui.alloc_fill(side + 6.0);
    audio::surround::scope(ui, s, rect(r.x + ((r.w - side) * 0.5).floor(), r.y + 3.0, side, side));
    let Some((d, b)) = done.and_then(|d| Some((d, d.bed.clone()?))) else { return };
    let Some(f) = s.seq().filter(|q| q.id == d.seq).map(|q| q.main_format) else { return };
    for (key, m, mono) in [("surround.stereo", &b.stereo, false), ("surround.mono", &b.mono, true)] {
        let r = ui.alloc_fill(18.0).inset2(10.0, 0.0);
        let lost = b.lost(f, mono).join(" ");
        let num = format!("{} LUFS  {} dBTP", db_text(m.loudness.integrated, 1), db_text(m.true_peak, 1));
        let w = ui.draw.text.width(&num, N10);
        ui.draw.text_in(r, &num, N10, t.text_1, Align::Right);
        let name = tr(key).text;
        let say = if lost.is_empty() { name.to_string() } else { format!("{name} · {}", trf("surround.lost", &[("n", &lost)])) };
        ui.draw.text_elided(rect(r.x, r.y, r.w - w - 8.0, r.h), &say, T11, if lost.is_empty() { t.text_2 } else { t.err }, Align::Left, Elide::End);
        ui.node(Id::NONE, key, r, Role::Text, name, |n| {
            n.value(format!("{num}{}", if lost.is_empty() { String::new() } else { format!(" ({})", trf("surround.lost", &[("n", &lost)])) }));
        });
    }
}
fn buttons(ui: &mut Ui, s: &mut Session, target: f32, limit: f32) {
    let r = ui.alloc_fill(34.0).inset2(10.0, 6.0);
    let w = ((r.w - 6.0) / 2.0).min(130.0);
    Button::cmd("audio.analyse").at(rect(r.x, r.y, w, 22.0)).show(ui);
    let o = Button::new(Caption::keyed("normalise", tr("sound.normalise").text)).icon("normalize").at(rect(r.x + w + 6.0, r.y, w, 22.0)).show(ui);
    let clips: Vec<String> = s.target_clips().iter().filter(|c| audio::section::audible(&s.f.p, c)).map(|c| format!("clip:{}", c.id)).collect();
    let why = clips.is_empty().then(|| tr("loud.no_clips").text);
    if let Some(x) = ui.menu_button(&o, || Menu::new().item("main", tr("loud.main").text).item("clips", tr("loud.clips").text).unavailable(why)) {
        if x == "main" {
            ui.run("audio.normalize");
        } else {
            let v = json!({"op": "normalize", "clips": clips, "mode": "lufs", "level": target, "max_true_peak": limit});
            audio::section::normalise(s, ui, v);
        }
    }
}
/// The standard, and its numbers as parameters of the next render job.
fn target_row(ui: &mut Ui, s: &mut Session) {
    let (target, limit) = loud::target(s);
    let r = ui.alloc_fill(28.0).inset2(10.0, 3.0);
    let names: [&'static str; 5] = ["loud.ebu", "loud.atsc", "loud.streaming14", "loud.streaming16", "loud.dialogue"];
    let mut items: Vec<Choice> = loud::TARGETS.iter().zip(names).map(|(t, n)| Choice::new(t.0, tr(n).text)).collect();
    let cur = loud::standard(target, limit);
    if cur.is_none() {
        // says what is there; nothing to choose
        items.push(Choice::new("custom", tr("loud.custom").text));
    }
    let mut i = cur.unwrap_or(items.len() - 1);
    let nw = 72.0;
    let o = Dropdown::new(Caption::keyed("target", tr("loud.standard").text), &items).at(rect(r.x, r.y, (r.w - 2.0 * nw - 8.0).max(80.0), 22.0)).show(ui, &mut i);
    if o.changed {
        if let Some(t) = loud::TARGETS.get(i) {
            // what is the timeline's own stays its own
            let of = loud::own(s).map_or("job:0".to_string(), |q| format!("timeline:{q}"));
            s.run(ui, "param_set", json!({"target": of, "values": {"loudness_lufs": t.1, "true_peak": t.2}, "label": tr("loud.standard").text}));
        }
    }
    let aim = |d: &pn_model::ParamDef| matches!(d.id, "loudness_lufs" | "true_peak");
    let own = loud::own(s).and_then(|q| Params::own(s, &[Obj::Timeline(q)], aim));
    let Some(mut p) = own.or_else(|| Params::of(s, &[Obj::Job(0)], false, aim)) else { return };
    for (k, id) in ["loudness_lufs", "true_peak"].into_iter().enumerate() {
        let Some(n) = p.index(id) else { continue };
        let c = rect(r.r() - nw * (2 - k) as f32 - if k == 0 { 4.0 } else { 0.0 }, r.y, nw, 22.0);
        let acts = {
            let mut d = p.desc(n);
            d.decimals = Some(1);
            let v = p.value(n);
            ui.param_frame(c, &d, &v, |ui, x| {
                let t = ui.theme;
                ui.draw.rrect(c, R3, if x.subject { t.bg_sel } else { t.bg_well });
                let mut b = c.inset2(4.0, 0.0);
                let u = b.cut_r(28.0);
                ui.param_number(b, &d, &v, x, N11, Align::Right);
                ui.draw.text_in(u, d.unit, T10, t.text_3, Align::Right);
            })
        };
        for a in acts {
            p.push(id, a);
        }
    }
    p.apply(ui, s);
}
/// History on the programme's time: it is an axis (G-25), a press places the playhead.
fn history(ui: &mut Ui, s: &mut Session, r: Rect, nine: bool, target: f32, limit: f32, integrated: f32) {
    // (signals are judged here)
    ui.picture_well(r, |ui| history_drawn(ui, s, r, nine, target, limit, integrated))
}
fn history_drawn(ui: &mut Ui, s: &mut Session, r: Rect, nine: bool, target: f32, limit: f32, integrated: f32) {
    let t = ui.theme;
    let hair = ui.draw.hair();
    let (lo, hi) = if nine { (-41.0f32, -14.0f32) } else { (-59.0, -5.0) };
    let Some(q) = s.seq().cloned() else { return };
    let len = q.duration().secs().max(1.0);
    let g = rect(r.x + 26.0, r.y, r.w - 26.0, r.h);
    let y = |v: f32| g.b() - ((v - lo) / (hi - lo)).clamp(0.0, 1.0) * g.h;
    let x = |sec: f64| g.x + (sec / len) as f32 * g.w;
    ui.draw.rect(g, t.bg_scope);
    ui.draw.push_clip(g);
    if target > lo && target < hi {
        ui.draw.rect(rect(g.x, y(target + 0.5), g.w, (y(target - 0.5) - y(target + 0.5)).max(1.0)), t.wash(t.ok).alpha(0.5));
    }
    ui.draw.pop_clip();
    let step = if nine { 6.0 } else { 12.0 };
    let mut v = (lo / step).ceil() * step;
    while v <= hi {
        ui.draw.hline(g.x, y(v), g.w, t.grat_2);
        ui.draw.text_in(rect(r.x - 4.0, y(v) - 7.0, 26.0, 14.0), &db_text(v, 0), N10, t.grat_text, Align::Right);
        v += step;
    }
    // momentary and short-term per column: the measurement, over it what was heard
    let n = g.w.max(1.0) as usize;
    let mut col = vec![[-120.0f32; 2]; n];
    let mut overs = vec![false; n];
    let at = |sec: f64| ((sec / len * n as f64) as usize).min(n - 1);
    if let Some(d) = &s.audio.loud.done {
        let h = &d.report.history;
        for i in 0..h.len() {
            let k = at(h.time(i) - STEP * 0.5);
            col[k] = [col[k][0].max(h.momentary[i]), col[k][1].max(h.short_term[i])];
            overs[k] |= h.true_peak[i] > limit;
        }
    }
    for (i, v) in &s.audio.loud.heard {
        let sec = (*i as f64 + 0.5) * STEP;
        if sec <= len {
            let k = at(sec);
            col[k] = [col[k][0].max(v[0]), col[k][1].max(v[1])];
            overs[k] |= v[2] > limit;
        }
    }
    // few values over many columns: hold each until the next
    let per = STEP / len * n as f64;
    if per > 1.0 {
        let hold = per.ceil() as usize;
        let src = col.clone();
        for k in 0..n {
            if src[k][0] <= -119.0 {
                if let Some(j) = (1..=hold).find(|j| k >= *j && src[k - j][0] > -119.0) {
                    col[k] = src[k - j];
                }
            }
        }
    }
    ui.draw.push_clip(g);
    let fill: Vec<(f32, f32)> = col.iter().map(|c| (y(c[0]), g.b())).collect();
    ui.draw.area(g.x + 0.5, 1.0, &fill, t.grat_2);
    let mut run: Vec<Vec2> = vec![];
    for (k, c) in col.iter().enumerate() {
        if c[1] > lo {
            run.push(vec2(g.x + k as f32 + 0.5, y(c[1])));
        } else if run.len() > 1 {
            ui.draw.polyline(&std::mem::take(&mut run), 1.0, t.text_1, false);
        } else {
            run.clear();
        }
    }
    if run.len() > 1 {
        ui.draw.polyline(&run, 1.0, t.text_1, false);
    }
    if integrated > lo {
        ui.draw.hline(g.x, y(integrated), g.w, t.accent);
    }
    if target > lo && target < hi {
        ui.draw.dashed(vec2(g.x, y(target)), vec2(g.r(), y(target)), hair, t.ok, 4.0, 3.0, 0.0);
    }
    for (k, o) in overs.iter().enumerate() {
        if *o {
            ui.draw.rect(rect(g.x + k as f32, g.y, 1.0, 3.0), t.err);
        }
    }
    let px = x(s.f.t.secs());
    ui.draw.rect(rect(ui.draw.snap(px), g.y, 1.0, g.h), t.accent);
    ui.draw.pop_clip();
    let id = ui.make_id("history");
    let o = ui.interact(g, id, Sense::CLICK | Sense::DRAG);
    if o.held && (o.pressed || o.dragging) {
        if o.pressed {
            s.push_back();
        }
        let f = ((ui.input.mouse.x - g.x) / g.w).clamp(0.0, 1.0) as f64;
        let time = q.rate.snap(Time::from_secs(f * len));
        s.place_playhead(time, true);
    }
    if o.hovered {
        let f = ((ui.input.mouse.x - g.x) / g.w).clamp(0.0, 1.0);
        let c = col[((f * n as f32) as usize).min(n - 1)];
        let sec = f as f64 * len;
        let tc = q.rate.timecode(q.rate.to_frame_round(Time::from_secs(sec) + q.start_tc), q.drop_frame);
        let sub = format!("M {}  S {}", db_text(c[0], 1), db_text(c[1], 1));
        ui.tooltip(&o, &tc, None, Some(&sub));
    }
    ui.node(id, "history", g, Role::Canvas, tr("loud.history").text, |n| {
        n.value(num!("{:.1} s", len));
    });
}
