//! Sections of multicam clips (angles, sound, grade, cuts by voice), of clips with takes, and of media with external sound.
use super::grid::{Grid, Head, labelled};
use crate::objects::Obj;
use crate::session::Session;
use crate::verbs::multicam as verb;
use pn_base::Time;
use pn_model::edit as ed;
use pn_model::*;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("mcs.title", "Multicam", "多机位"),
    ("mcs.sound", "Sound", "声音"),
    ("mcs.locked", "One", "固定"),
    ("mcs.follow", "Follow", "跟随"),
    ("mcs.mix", "Mix", "混合"),
    ("mcs.tracks", "Every track", "每条音轨"),
    ("mcs.adaptive", "All channels", "全部声道"),
    ("mcs.heard", "Heard", "监听机位"),
    ("mcs.grade", "Grade", "调色"),
    ("mcs.per_angle", "Angle", "机位"),
    ("mcs.per_over", "Over", "叠加"),
    ("mcs.per_replace", "Replace", "替换"),
    ("mcs.open", "Open angles", "打开机位"),
    ("mcs.drift", "clock {ppm} ppm", "时钟 {ppm} ppm"),
    ("mcs.angle_off", "Off", "停用"),
    ("mcs.voice", "Cuts by voice", "按声音切换"),
    ("mcs.no_cuts", "Nobody else speaks: there is nothing to cut", "没有别人说话，无需切换"),
    ("mcs.wide", "Wide shot", "全景机位"),
    ("mcs.wide_auto", "Automatic", "自动"),
    ("mcs.wide_none", "None", "无"),
    ("mcs.min_shot", "Shortest shot", "最短镜头"),
    ("mcs.reaction", "Reactions", "反应镜头"),
    ("mcs.seconds", "{n} s", "{n} 秒"),
    ("mcs.never", "Never", "不用"),
    ("mcs.listening", "Listening…", "正在分析声音…"),
    ("mcs.n_cuts", "{n} cuts, not made yet", "{n} 个切点，尚未执行"),
    ("mcs.apply", "Make cuts", "执行切换"),
    ("mcs.discard", "Discard", "放弃"),
    ("mcs.why.opening", "opening", "开场"),
    ("mcs.why.speaks", "speaks", "说话"),
    ("mcs.why.several", "several", "多人"),
    ("mcs.why.silence", "silence", "静默"),
    ("mcs.why.reaction", "reaction", "反应"),
    ("takes.title", "Takes", "备选条次"),
    ("takes.n_of", "{i} of {n}", "第 {i} / {n} 条"),
    ("ext.title", "External sound", "外录声音"),
    ("ext.at", "Begins at", "起点"),
    ("ext.way", "Found by", "同步方式"),
    ("ext.sure", "{way} · {n} % certain", "{way} · {n} % 可信"),
    ("ext.instead", "Instead of its own sound", "替换原声"),
    ("ext.beside", "Beside its own sound", "与原声并存"),
    ("ext.removed", "Removed from the project", "已从项目移除"),
    ("ext.earlier", "Earlier by 1 ms", "提前 1 毫秒"),
    ("ext.later", "Later by 1 ms", "推后 1 毫秒"),
    ("ext.way.timecode", "timecode", "时间码"),
    ("ext.way.waveform", "waveform", "波形"),
    ("ext.way.in", "in points", "入点"),
    ("ext.way.out", "out points", "出点"),
    ("ext.way.marker", "markers", "标记"),
    ("ext.way.start", "start", "起点"),
    ("ext.way.offset", "hand", "手动"),
];
const ROW: f32 = 24.0;

/// The clip of a selection that shows a multicam timeline (its picture, or its sound), and that timeline.
fn of(s: &Session, objs: &[Obj]) -> Option<(ClipRef, SequenceRef)> {
    let [Obj::Clip(i)] = objs else { return None };
    let c = s.clip_ref(*i).filter(|c| c.is_nested())?.clone();
    let q = s.f.p.seq(c.sequence).filter(|q| q.multicam)?.clone();
    Some((c, q))
}
pub fn clip(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    if let Some((c, q)) = of(s, objs) {
        angles(g, ui, s, &c, &q);
        if c.kind == ClipKind::Multicam && s.track_of(c.id).is_some_and(|t| t.0.kind == TrackKind::Video) {
            voice(g, ui, s, &c, &q);
        }
    }
    takes(g, ui, s, objs);
}
fn name_of(q: &Sequence, i: usize) -> String {
    let n = ed::angle_name(q, i);
    if n.is_empty() { format!("{} {}", tr("viewer.angle").text, i + 1) } else { n.to_string() }
}
fn angles(g: &mut Grid, ui: &mut Ui, s: &mut Session, c: &ClipRef, q: &SequenceRef) {
    let title = tr("mcs.title").text;
    if !g.plain(title) {
        return;
    }
    g.shown += 1;
    let h = Head { title, icon: "multicam", ..Head::new("clip/multicam") };
    if !g.head(ui, &h, false).open {
        return;
    }
    let t = ui.theme;
    let n = ed::angles(q);
    let source = q.rate.snap_down(c.source_time(s.f.t.max(c.start).min(c.end() - Time(1))).max(Time::ZERO));
    for i in 0..n {
        let r = ui.alloc_fill(ROW);
        if !ui.builds(r) {
            continue;
        }
        let id = ui.make_id(("mc.angle", i));
        let o = ui.press_row("mc.angles", r, id);
        let on = c.angle as usize == i && c.kind == ClipKind::Multicam;
        let off = q.video.get(i).or(q.audio.get(i)).is_some_and(|k| k.muted);
        if on {
            ui.draw.rect(rect(r.x, r.y, 2.0, r.h), t.accent);
        } else if o.hovered {
            ui.draw.rect(r, t.bg_hover);
        }
        let mut x = r.inset2(dim::PAD, 0.0);
        let num = x.cut_l(18.0);
        ui.draw.text_in(num, &(i + 1).to_string(), N11, if on { t.text_1 } else { t.text_3 }, Align::Left);
        let rec = ed::recording_at(q, TrackKind::Video, i, source).or(ed::recording_at(q, TrackKind::Audio, i, source));
        let ppm = rec.map_or(0.0, |r| (1.0 / r.speed - 1.0) * 1e6);
        let note = match () {
            _ if off => tr("mcs.angle_off").text.to_string(),
            _ if rec.is_none() => tr("angles.nothing").text.to_string(),
            _ if ppm.abs() > 0.05 => trf("mcs.drift", &[("ppm", &format!("{ppm:+.1}"))]),
            _ => String::new(),
        };
        let w = if note.is_empty() { 0.0 } else { ui.draw.text.width(&note, T10).ceil() + 8.0 };
        let eye = x.cut_r(22.0).centered(18.0, 18.0);
        ui.draw.text_in(x.cut_r(w), &note, T10, t.text_3, Align::Right);
        if q.video.get(i).is_none_or(|k| k.clips.is_empty()) {
            ui.draw.icon(x.cut_l(18.0).centered(12.0, 12.0), "waveform", 12.0, t.text_3);
        }
        let name = name_of(q, i);
        ui.draw.text_elided(x, &name, T11, if off { t.text_3 } else { t.text_2 }, Align::Left, Elide::End);
        let e = IconButton::new(if off { "eye_off" } else { "eye" }, tr("mcs.angle_off")).small().at(eye).show(ui);
        if e.clicked {
            s.run(ui, "multicam", json!({"op": "set", "multicam": format!("timeline:{}", q.id), "angle": i, "enabled": off, "label": format!("{} · {name}", ui.cmds.label("object.enable"))}));
        } else if o.double_clicked && !on && q.video.get(i).is_some_and(|k| !k.clips.is_empty()) {
            verb::cut_to(s, ui, c, i, &name);
        }
        ui.node(id, ("mc.angle", i), r, Role::Button, &name, |x| {
            x.flag(Flags::SELECTED, on);
        });
    }
    // what is heard
    let r = ui.alloc_fill(28.0);
    let r = labelled(ui, r, tr("mcs.sound").text);
    const MODES: [&str; 5] = ["locked", "follow", "mix", "tracks", "adaptive"];
    let items = MODES.map(|m| Choice::new(m, tr(match m { "locked" => "mcs.locked", "follow" => "mcs.follow", "mix" => "mcs.mix", "tracks" => "mcs.tracks", _ => "mcs.adaptive" }).text));
    let mut i = q.angle_sound as usize;
    if Dropdown::new(Caption::keyed("mc.sound", tr("mcs.sound").text), &items).at(r.mid_strip(dim::CTL)).show(ui, &mut i).changed {
        verb::sound(s, ui, c, MODES[i.min(4)], None);
    }
    if matches!(q.angle_sound, AngleSound::Locked | AngleSound::Tracks | AngleSound::Adaptive) {
        let r = ui.alloc_fill(28.0);
        let r = labelled(ui, r, tr("mcs.heard").text);
        let names: Vec<String> = (0..q.audio.len()).map(|i| name_of(q, i)).collect();
        let empty = |i: usize| q.audio[i].clips.is_empty().then(|| tr("angles.nothing").text);
        let items: Vec<Choice> = names.iter().enumerate().map(|(i, n)| Choice::new("", n).reason(empty(i))).collect();
        let mut i = (q.sound_angle as usize).min(items.len().saturating_sub(1));
        if Dropdown::new(Caption::keyed("mc.heard", tr("mcs.heard").text), &items).at(r.mid_strip(dim::CTL)).show(ui, &mut i).changed {
            verb::sound(s, ui, c, MODES[(q.angle_sound as usize).min(4)], Some(i));
        }
    }
    if c.kind == ClipKind::Multicam && s.track_of(c.id).is_some_and(|t| t.0.kind == TrackKind::Video) {
        let r = ui.alloc_fill(28.0);
        let r = labelled(ui, r, tr("mcs.grade").text);
        let items = [Choice::new("angle", tr("mcs.per_angle").text), Choice::new("over", tr("mcs.per_over").text), Choice::new("replace", tr("mcs.per_replace").text)];
        let mut i = ed::Graded::of(c) as usize;
        if Segmented::new(tr("mcs.grade"), &items).key("mc.grade").at(r.mid_strip(dim::CTL)).show(ui, &mut i).changed {
            verb::grade(s, ui, c, [ed::Graded::Angle, ed::Graded::Over, ed::Graded::Replace][i.min(2)]);
        }
    }
    let mut r = ui.alloc_fill(28.0).inset2(dim::PAD, 3.0);
    if Button::new(tr("mcs.open")).icon("multicam").at(r.cut_l(116.0)).show(ui).clicked {
        s.run(ui, "timeline", json!({"op": "activate", "timeline": format!("timeline:{}", q.id)}));
    }
    g.buttons(ui, &["multicam.resync"]);
    g.buttons(ui, &["multicam.flatten"]);
}
/// Rules of the cuts by voice, as they were left.
#[derive(Clone)]
struct Rules {
    wide: usize,
    min: usize,
    reaction: usize,
}
const SHOTS: [f64; 5] = [1.0, 1.5, 2.0, 3.0, 4.0];
const REACT: [f64; 4] = [0.0, 1.5, 2.5, 4.0];
impl Default for Rules {
    fn default() -> Rules {
        Rules { wide: 0, min: 2, reaction: 2 }
    }
}
fn voice(g: &mut Grid, ui: &mut Ui, s: &mut Session, c: &ClipRef, q: &SequenceRef) {
    let title = tr("mcs.voice").text;
    if !g.plain(title) {
        return;
    }
    g.shown += 1;
    let h = Head { title, icon: "waveform", ..Head::new("clip/multicam.voice") }.closed();
    let found = verb::voice(ui).filter(|v| s.f.p.seq(v.seq).is_some_and(|x| x.clip(v.clip).is_some_and(|x| x.sequence == q.id)));
    if !g.head(ui, &h, found.is_some()).open {
        return;
    }
    let t = ui.theme;
    let key = pn_ui::core::Id::new("mc.rules");
    let mut rules = ui.state::<Rules>(key).clone();
    let secs = |v: f64| trf("mcs.seconds", &[("n", &format!("{v}"))]);
    let mut wide: Vec<Choice> = vec![Choice::new("auto", tr("mcs.wide_auto").text), Choice::new("none", tr("mcs.wide_none").text)];
    let names: Vec<String> = (0..q.video.len()).map(|i| name_of(q, i)).collect();
    wide.extend(names.iter().map(|n| Choice::new("", n)));
    let shots: Vec<String> = SHOTS.iter().map(|v| secs(*v)).collect();
    let react: Vec<String> = REACT.iter().map(|v| if *v == 0.0 { tr("mcs.never").text.to_string() } else { secs(*v) }).collect();
    let shots: Vec<Choice> = shots.iter().map(|n| Choice::new("", n)).collect();
    let react: Vec<Choice> = react.iter().map(|n| Choice::new("", n)).collect();
    for (name, items, value) in [("mcs.wide", &wide, &mut rules.wide), ("mcs.min_shot", &shots, &mut rules.min), ("mcs.reaction", &react, &mut rules.reaction)] {
        let r = ui.alloc_fill(28.0);
        let r = labelled(ui, r, tr(name).text);
        *value = (*value).min(items.len() - 1);
        Dropdown::new(Caption::keyed(name, tr(name).text), items).at(r.mid_strip(dim::CTL)).show(ui, value);
    }
    *ui.state::<Rules>(key) = rules.clone();
    let mut args = json!({"min_shot": SHOTS[rules.min], "reaction": REACT[rules.reaction]});
    match rules.wide {
        0 => {}
        1 => args["wide"] = json!([]),
        k => args["wide"] = json!([k - 2]),
    }
    let mut r = ui.alloc_fill(28.0).inset2(dim::PAD, 3.0);
    if let Some(task) = verb::listening(ui) {
        let text = format!("{} {:.0} %", tr("mcs.listening").text, task.fraction().unwrap_or(0.0) * 100.0);
        ui.draw.text_in(r, &text, T11, t.text_3, Align::Left);
        ui.repaint();
        return;
    }
    let Some(v) = found else {
        let label = ui.cmds.label("multicam.voice");
        let w = (ui.draw.text.width(&label, T11.weight(500)).ceil() + 40.0).min(r.w);
        if Button::new(Caption::keyed("mc.listen", &label)).icon("waveform").at(r.cut_l(w)).show(ui).clicked {
            verb::listen(s, ui, c, &args);
        }
        return;
    };
    let label = format!("{} · {}", ui.cmds.label("multicam.voice"), c.name);
    let nothing = v.cuts.is_empty().then(|| tr("mcs.no_cuts").text);
    let make = Button::new(tr("mcs.apply")).primary().unavailable(nothing).at(r.cut_l(88.0)).show(ui);
    r.cut_l(8.0);
    let discard = Button::new(tr("mcs.discard")).at(r.cut_l(72.0)).show(ui);
    r.cut_l(8.0);
    ui.draw.text_elided(r, &trf("mcs.n_cuts", &[("n", &v.cuts.len().to_string())]), T11, t.text_3, Align::Left, Elide::End);
    if make.clicked {
        if s.run(ui, "multicam", v.call(&label)).is_some() {
            verb::drop_voice(ui);
        }
        return;
    }
    if discard.clicked {
        verb::drop_voice(ui);
        ui.relayout();
        return;
    }
    if make.hovered && nothing.is_none() && !s.f.playing {
        let name = label.clone();
        s.hover_preview(ui, &name, "mc.voice", "multicam", v.call(&label));
    }
    for (k, x) in v.cuts.iter().enumerate() {
        let r = ui.alloc_fill(20.0);
        if !ui.builds(r) {
            continue;
        }
        let id = ui.make_id(("mc.cut", k));
        let o = ui.press_row("mc.cuts", r, id);
        if o.hovered {
            ui.draw.rect(r, t.bg_hover);
            if !s.f.playing {
                let name = label.clone();
                s.hover_preview(ui, &name, "mc.voice", "multicam", v.call(&label));
            }
        }
        let mut row = r.inset2(dim::PAD, 0.0);
        let rate = s.rate();
        let at = rate.from_frame(x.frame);
        let tc = rate.timecode(x.frame, false);
        let w = ui.draw.text.width(&tc, N10).ceil() + 10.0;
        ui.draw.text_in(row.cut_l(w), &tc, N10, t.text_3, Align::Left);
        let why = match x.why.as_str() {
            "opening" => tr("mcs.why.opening"),
            "reaction" => tr("mcs.why.reaction"),
            "several" => tr("mcs.why.several"),
            "silence" => tr("mcs.why.silence"),
            _ => tr("mcs.why.speaks"),
        }
        .text;
        let note = format!("{why} · {:.1}", x.seconds);
        let w = ui.draw.text.width(&note, T10).ceil() + 6.0;
        ui.draw.text_in(row.cut_r(w), &note, T10, t.text_3, Align::Right);
        ui.draw.text_elided(row, &x.name, T11, t.text_2, Align::Left, Elide::End);
        if o.clicked {
            s.place_playhead(at, false);
        }
        ui.node(id, ("mc.cut", k), r, Role::Button, &x.name, |n| {
            n.value(&tc);
        });
    }
}
fn takes(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let [Obj::Clip(i)] = objs else { return };
    let Some(c) = s.clip_ref(*i).filter(|c| c.takes.len() > 1).cloned() else { return };
    let title = tr("takes.title").text;
    if !g.plain(title) {
        return;
    }
    g.shown += 1;
    let note = trf("takes.n_of", &[("i", &(c.take + 1).to_string()), ("n", &c.takes.len().to_string())]);
    let h = Head { title, icon: "film", note: &note, ..Head::new("clip/takes") };
    if !g.head(ui, &h, false).open {
        return;
    }
    let t = ui.theme;
    for (k, x) in c.takes.iter().enumerate() {
        let r = ui.alloc_fill(ROW);
        if !ui.builds(r) {
            continue;
        }
        let on = k == c.take as usize;
        let name = if on { &c.name } else { &x.name };
        let id = ui.make_id(("take", k));
        let o = ui.press_row("takes", r, id);
        if on {
            ui.draw.rect(rect(r.x, r.y, 2.0, r.h), t.accent);
        } else if o.hovered {
            ui.draw.rect(r, t.bg_hover);
        }
        let label = format!("{} {} · {}", tr("takes.title").text, k + 1, c.name);
        let args = json!({"op": "select", "clip": format!("clip:{}", c.id), "take": k, "label": label});
        let mut row = r.inset2(dim::PAD, 0.0);
        ui.draw.text_in(row.cut_l(18.0), &(k + 1).to_string(), N11, if on { t.text_1 } else { t.text_3 }, Align::Left);
        let stars = match x.rating {
            -1 => "×".to_string(),
            n => "★".repeat(n.max(0) as usize),
        };
        let w = ui.draw.text.width(&stars, T11).ceil() + 4.0;
        ui.draw.text_in(row.cut_r(w), &stars, T11, if x.rating < 0 { t.err } else { t.text_2 }, Align::Right);
        ui.draw.text_elided(row, name, T11, t.text_2, Align::Left, Elide::Middle);
        if !x.note.is_empty() {
            ui.tooltip(&o, &x.note, None, None);
        }
        if o.clicked && !on {
            s.run(ui, "take", args);
        } else if o.hovered && !on && !s.f.playing {
            s.hover_preview(ui, &label, &format!("take.{k}"), "take", args);
        }
        ui.node(id, ("take", k), r, Role::Button, name, |n| {
            n.flag(Flags::SELECTED, on);
        });
    }
    g.buttons(ui, &["take.prev", "take.next", "take.finalise"]);
}
/// External sound of media items.
pub fn media(g: &mut Grid, ui: &mut Ui, s: &mut Session, m: &MediaItem) {
    if m.synced.is_empty() || !g.plain(tr("ext.title").text) {
        return;
    }
    g.shown += 1;
    let h = Head { title: tr("ext.title").text, icon: "waveform", ..Head::new("media/external") };
    if !g.head(ui, &h, false).open {
        return;
    }
    for x in &m.synced {
        let name = s.f.p.media_item(x.media).map_or(tr("ext.removed").text.to_string(), |o| o.name.clone());
        g.fact(ui, &format!("ext.{}", x.media), tr(if x.replace { "ext.instead" } else { "ext.beside" }).text, &name);
        g.fact(ui, &format!("ext.at.{}", x.media), tr("ext.at").text, &format!("{:+.4} s", x.at.secs()));
        let way = match x.method.as_str() {
            "timecode" => tr("ext.way.timecode"),
            "waveform" => tr("ext.way.waveform"),
            "in" => tr("ext.way.in"),
            "out" => tr("ext.way.out"),
            "marker" => tr("ext.way.marker"),
            "start" => tr("ext.way.start"),
            _ => tr("ext.way.offset"),
        }
        .text;
        let sure = if x.confidence > 0.0 { trf("ext.sure", &[("way", way), ("n", &format!("{:.0}", x.confidence * 100.0))]) } else { way.to_string() };
        g.fact(ui, &format!("ext.way.{}", x.media), tr("ext.way").text, &sure);
        let mut r = ui.alloc_fill(28.0).inset2(dim::PAD, 3.0);
        for (key, by) in [("ext.earlier", "-1ms"), ("ext.later", "1ms")] {
            let w = (ui.draw.text.width(tr(key).text, T11.weight(500)).ceil() + 20.0).min(r.w);
            if w < 40.0 {
                break;
            }
            if Button::new(tr(key)).at(r.cut_l(w)).show(ui).clicked {
                s.run(ui, "media_sync", json!({"op": "nudge", "ids": [format!("media:{}", m.id)], "sounds": [format!("media:{}", x.media)], "by": by, "label": format!("{} · {}", tr("ext.title").text, m.name)}));
            }
            r.cut_l(8.0);
        }
    }
    g.buttons(ui, &["media.detachSound"]);
}
