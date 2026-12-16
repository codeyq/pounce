//! Kept pictures in the interface: the line on the ruler (6.2), the part of the cache list that is about them, and background work of the engine in the
//! list of jobs. What is cached is visible where it is felt (G-86, I-5), and everything is done by the commands that agents use.
use crate::Obj;
use crate::bars::{note, pair};
use crate::session::Session;
use crate::status::{bytes, percent, span};
use pn_base::pace::Class;
use pn_base::{Rect, rect};
use pn_engine::background::{Item, State, Why};
use pn_engine::cache::{Format, Mode, What};
use pn_render::parts::PartOf;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("kept.title", "Render cache", "渲染缓存"),
    ("kept.off", "Off", "关"),
    ("kept.smart", "Smart", "智能"),
    ("kept.manual", "Marked ranges", "选定范围"),
    ("kept.off_note", "Nothing is rendered ahead", "不预先渲染"),
    ("kept.smart_note", "What cannot be drawn as fast as it plays, and marked ranges", "无法实时播放的部分和选定范围"),
    ("kept.manual_note", "Only marked ranges", "仅渲染选定范围"),
    ("kept.frames", "Frames", "帧"),
    ("kept.frames_of", "{n} of {of}", "共 {of}，已有 {n}"),
    ("kept.size", "Picture size", "画面大小"),
    ("kept.pictures", "Pictures", "画面"),
    ("kept.in_memory", "In memory", "内存"),
    ("kept.full", "The cache has no room for more", "缓存空间已满"),
    ("kept.volume", "The volume has to keep some room", "磁盘剩余空间不足"),
    ("kept.measuring", "Measuring {n} frames", "正在测量 {n} 帧"),
    ("kept.off_reason", "The render cache is off", "渲染缓存已关闭"),
    ("kept.not_rendered", "Was not rendered in place", "不是原位渲染的片段"),
    ("kept.format", "Written as", "保存格式"),
    ("kept.half", "Half float", "半浮点"),
    ("kept.ten", "10 bit", "10 位"),
    ("kept.eight", "8 bit", "8 位"),
    ("kept.half_note", "Bit for bit what rendering gives", "与渲染结果逐位相同"),
    ("kept.ten_note", "Smaller; at most half a step of 10 bits off", "更小；误差不超过 10 位的半级"),
    ("kept.eight_note", "Smallest; at most half a step of 8 bits off", "最小；误差不超过 8 位的半级"),
    ("kept.parts", "Parts", "局部"),
    ("kept.none_alone", "Is not cached alone", "没有单独缓存"),
    ("kept.behind", "Effects come behind this node: cache the effect or the clip alone", "此节点之后还有效果，请单独缓存该效果或片段"),
    ("kept.no_part", "Select a clip, an effect, a node or a track", "请选择片段、效果、节点或轨道"),
    ("kept.clear", "Clear pictures", "清除画面"),
    ("kept.cleared", "{n} pictures removed, {b}", "已清除 {n} 帧画面，{b}"),
    ("kept.reached", "At full size {n} of {of} frames per second", "全尺寸时每秒 {n} / {of} 帧"),
    ("kept.decode", "Decode while playing (ProRes, CineForm, JPEG 2000, RAW)", "播放时解码（ProRes、CineForm、JPEG 2000、RAW）"),
    ("kept.decode_badge", "Decoded at 1/{n}", "解码 1/{n}"),
    ("kept.line", "Cached frames", "已缓存的帧"),
    ("kept.badge", "Cache", "缓存"),
    ("work.paused", "Paused", "已暂停"),
    ("work.playing", "Waits: playing", "等待：正在播放"),
    ("work.recording", "Waits: recording", "等待：正在录制"),
    ("work.rendering", "Waits: rendering", "等待：正在渲染"),
    ("work.other", "Waits for other work", "等待其他任务"),
    ("work.hot", "Waits: the Mac is hot", "等待：设备过热"),
    ("work.battery", "Waits: on battery", "等待：正在使用电池"),
    ("work.low_power", "Waits: Low Power Mode", "等待：低电量模式"),
    ("work.asleep", "Waits: the Mac sleeps", "等待：Mac 正在睡眠"),
    ("work.pause", "Pause", "暂停"),
    ("work.resume", "Resume", "继续"),
    ("work.sound", "Sound is being conformed", "正在处理声音"),
];
// ------------------------------------------------------------------ the ruler
/// The line of kept frames on the ruler: `x` gives the place of a frame. Frames that are narrower than a pixel share one.
pub fn line(ui: &mut Ui, s: &Session, r: Rect, seq: pn_base::Id, x: &dyn Fn(i64) -> f32) {
    let c = &s.app.engine.cache;
    let Some(st) = c.status().filter(|x| x.timeline == seq) else { return };
    let t = ui.theme;
    let (y, h) = (r.b() - 1.0, 1.0);
    let hair = ui.draw.hair();
    let first = st.spans.partition_point(|p| x(p.to) < r.x);
    let (mut drawn, mut last) = (0, f32::MIN);
    for p in &st.spans[first..] {
        let (a, b) = (x(p.from).max(r.x), x(p.to).min(r.r()));
        if x(p.from) > r.r() {
            break;
        }
        let ink = match p.what {
            What::Kept => t.info,
            What::Memory => t.info.alpha(0.55).over(t.bg_lane),
            What::Missing => t.warn,
            What::Never => continue,
        };
        // many short ones that lie in one pixel: the first is enough
        if b <= last + hair * 0.5 {
            continue;
        }
        ui.draw.rect(rect(a, y, (b - a).max(hair), h), ink);
        last = b.max(a + hair);
        drawn += 1;
    }
    if drawn > 0 {
        let id = ui.id_of("kept");
        let v = trf("kept.frames_of", &[("n", &st.kept.to_string()), ("of", &st.wanted.to_string())]);
        ui.node(id, "kept", rect(r.x, y - 1.0, r.w, 2.0), Role::Progress, tr("kept.line").text, |n| {
            n.value(v);
        });
    }
}
// ------------------------------------------------------------------ the list of the status cluster
const MODES: [(Mode, &str, &str, &str); 3] = [
    (Mode::Off, "off", "kept.off", "kept.off_note"),
    (Mode::Smart, "smart", "kept.smart", "kept.smart_note"),
    (Mode::Manual, "manual", "kept.manual", "kept.manual_note"),
];
const FORMATS: [(Format, &str, &str, &str); 3] = [
    (Format::HalfFloat, "half_float", "kept.half", "kept.half_note"),
    (Format::Ten, "10_bit", "kept.ten", "kept.ten_note"),
    (Format::Eight, "8_bit", "kept.eight", "kept.eight_note"),
];
/// A part by its address and by the name that a person knows it by.
fn named(s: &Session, of: PartOf) -> (String, String) {
    let q = s.seq();
    let clip = |c: pn_base::Id| q.as_ref().and_then(|q| q.clip(c).map(|c| crate::objects::clip_name(c).to_string())).unwrap_or_default();
    match of {
        PartOf::Track(t) => {
            let l = q.as_ref().map_or_else(String::new, |q| q.track_label(t));
            (format!("track:{l}"), l)
        }
        PartOf::Clip(c) => (format!("clip:{c}"), clip(c)),
        PartOf::Fx(f) => {
            let of = q.as_ref().and_then(|q| q.video.iter().flat_map(|t| &t.clips).find_map(|c| Some((crate::objects::clip_name(c).to_string(), c.fx.iter().find(|x| x.id == f)?.kind.clone()))));
            let (name, kind) = of.unwrap_or_default();
            let kind = pn_model::schemas::video_fx(&kind).map_or(kind.as_str(), |s| pn_ui::i18n::pick(s.en, s.zh));
            (format!("fx:{f}"), format!("{name} · {kind}"))
        }
        PartOf::Node(c, n) => {
            let i = q.as_ref().and_then(|q| q.clip(c)?.grade.as_ref()?.nodes.iter().position(|x| x.id == n)).map_or(0, |i| i + 1);
            (format!("node:{c}/{n}"), format!("{} · {} {i}", clip(c), pn_ui::i18n::pick("Node", "节点")))
        }
    }
}
/// The part of the cache list about kept pictures.
pub fn popover(s: &mut Session, ui: &mut Ui) {
    let c = s.app.engine.cache.clone();
    let (set, st) = (c.settings(), c.stats());
    let t = ui.theme;
    ui.space(6.0);
    let r = ui.alloc_fill(20.0);
    ui.draw.text_elided(r, tr("kept.title").text, T11.weight(600), t.text_1, Align::Left, Elide::End);
    let items: Vec<Choice> = MODES.iter().map(|m| Choice::new(m.1, tr(m.2).text)).collect();
    let mut i = MODES.iter().position(|m| m.0 == set.mode).unwrap_or(0);
    if Segmented::new(tr("kept.title"), &items).show(ui, &mut i).changed {
        s.run(ui, "cache", json!({"op": "set", "mode": MODES[i].1}));
    }
    note(ui, tr(MODES[i].3).text);
    let items: Vec<Choice> = FORMATS.iter().map(|m| Choice::new(m.1, tr(m.2).text)).collect();
    let mut i = FORMATS.iter().position(|m| m.0 == set.format).unwrap_or(0);
    if Segmented::new(tr("kept.format").text, &items).show(ui, &mut i).changed {
        s.run(ui, "cache", json!({"op": "set", "format": FORMATS[i].1}));
    }
    note(ui, tr(FORMATS[i].3).text);
    pair(ui, tr("kept.in_memory").text, &format!("{} / {}", bytes(st.memory_bytes), bytes(st.memory_budget)));
    pair(ui, tr("kept.pictures").text, &format!("{} / {}", bytes(st.disk.bytes), bytes(st.disk_limit)));
    let seq = s.f.seq.as_ref().map(|q| q.id);
    if let Some(x) = c.status().filter(|x| Some(x.timeline) == seq) {
        pair(ui, tr("kept.frames").text, &trf("kept.frames_of", &[("n", &x.kept.to_string()), ("of", &x.wanted.to_string())]));
        pair(ui, tr("kept.size").text, &format!("{} × {}", x.size.0, x.size.1));
        if x.unmeasured > 0 {
            note(ui, &trf("kept.measuring", &[("n", &x.unmeasured.to_string())]));
        }
        if let Some(f) = &x.full {
            note(ui, tr(if *f == pn_engine::cache::store::Full::Limit { "kept.full" } else { "kept.volume" }).text);
        }
        if !x.parts.is_empty() {
            ui.space(4.0);
            let r = ui.alloc_fill(20.0);
            ui.draw.text_elided(r, tr("kept.parts").text, T11.weight(600), t.text_1, Align::Left, Elide::End);
        }
        for p in &x.parts {
            let Some(of) = p.of else { continue };
            let (addr, name) = named(s, of);
            let r = ui.alloc_fill(20.0);
            let cross = rect(r.r() - 20.0, r.y, 20.0, 20.0);
            let count = rect(r.r() - 120.0, r.y, 96.0, r.h);
            let text = rect(r.x, r.y, r.w - 124.0, r.h);
            ui.draw.text_elided(text, &name, T11, t.text_1, Align::Left, Elide::Middle);
            let said = p.why.clone().unwrap_or_else(|| trf("kept.frames_of", &[("n", &p.kept.to_string()), ("of", &p.frames.to_string())]));
            ui.draw.text_elided(count, &said, T11, t.text_2, Align::Right, Elide::End);
            let label = format!("{} · {name}", ui.cmds.label("cache.letGo"));
            let key = format!("part-{addr}");
            if IconButton::new("close", Caption::keyed(&key, &label)).small().at(cross).show(ui).clicked {
                s.run(ui, "cache", json!({"op": "let_go", "of": [addr]}));
            }
        }
        ui.repaint_after(0.5);
    }
    ui.space(4.0);
    ui.row(22.0, |ui| {
        Button::cmd("cache.mark").show(ui);
        Button::cmd("cache.unmark").show(ui);
    });
    ui.row(22.0, |ui| {
        Button::cmd("cache.keep").show(ui);
        Button::cmd("cache.letGo").show(ui);
    });
    ui.row(22.0, |ui| {
        if Button::new(tr("kept.clear")).ghost().show(ui).clicked {
            let (app, here) = (s.app.clone(), s.app.here());
            s.tasks.spawn(tr("kept.clear").text, "cache", ui.waker(), move |t| {
                let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
                let o = app.for_project(&here, || app.call(&c, "cache", json!({"op": "clear", "what": "all"})))?;
                let (n, b) = (o.json["removed"].as_u64().unwrap_or(0), o.json["bytes"].as_u64().unwrap_or(0));
                t.progress(1.0, &trf("kept.cleared", &[("n", &n.to_string()), ("b", &bytes(b))]));
                Ok(())
            });
        }
    });
}
const DECODE: [(u8, &str, &str); 3] = [(1, "full", "1/1"), (2, "half", "1/2"), (4, "quarter", "1/4")];
/// It can be decoded smaller than it is (`playback`, media_that_can).
pub fn smaller(m: &pn_model::MediaItem) -> bool {
    m.decodes_smaller()
}
/// How large playback decodes, when there is media that can be decoded smaller.
pub fn decode(s: &mut Session, ui: &mut Ui) {
    if !s.f.p.media.values().any(|m| smaller(m)) {
        return;
    }
    ui.space(6.0);
    let t = ui.theme;
    let r = ui.alloc_fill(20.0);
    ui.draw.text_elided(r, tr("kept.decode").text, T11.weight(600), t.text_1, Align::Left, Elide::End);
    let now = s.app.engine.cache.settings().decode.get(&s.f.p.uuid).copied().unwrap_or(1);
    let items: Vec<Choice> = DECODE.iter().map(|d| Choice::new(d.1, d.2)).collect();
    let mut i = DECODE.iter().position(|d| d.0 == now).unwrap_or(0);
    if Segmented::new(tr("kept.decode"), &items).show(ui, &mut i).changed {
        s.run(ui, "playback", json!({"op": "set", "decode": DECODE[i].1}));
    }
}
// ------------------------------------------------------------------ commands
/// Selected clips, as addresses; none: the marks count.
fn clips(s: &Session) -> Vec<String> {
    if s.sel.is_empty() { vec![] } else { s.target_clips().iter().map(|c| format!("clip:{}", c.id)).collect() }
}
/// Effects, nodes and tracks that are the subject, as addresses: where they are.
fn parts(s: &Session) -> Vec<String> {
    let of = |o: &Obj| match s.settle(o.clone()) {
        Obj::Fx(_, f) => Some(format!("fx:{f}")),
        Obj::Node(k, n) => Some(format!("node:{k}/{n}")),
        Obj::Track(t) => s.seq().filter(|q| q.track(t).is_some_and(|t| t.kind != pn_model::TrackKind::Audio)).map(|q| format!("track:{}", q.track_label(t))),
        _ => None,
    };
    let sub: Vec<String> = s.sub.iter().filter_map(of).collect();
    if sub.is_empty() { s.sel.iter().filter_map(of).collect() } else { sub }
}
/// What of the subject can be kept by itself: effects, nodes and tracks, else the clips.
fn kept_by_itself(s: &Session) -> Vec<String> {
    let of = parts(s);
    if of.is_empty() { clips(s) } else { of }
}
/// A node among them cannot be kept by itself.
fn behind(s: &Session, of: &[String]) -> bool {
    let Some(q) = s.seq() else { return false };
    let clip = |a: &String| a.strip_prefix("node:")?.split('/').next()?.parse::<pn_base::Id>().ok();
    // (asked for of clips that have an effect alone: a plan is built for it)
    let mut clips: Vec<pn_base::Id> = of.iter().filter_map(clip).filter(|c| q.clip(*c).is_some_and(|c| c.fx.iter().any(|f| f.enabled))).collect();
    clips.dedup();
    clips.iter().any(|c| !s.app.engine.cache.keeps_nodes(&s.f.p, &q, *c))
}
/// Was this clip rendered in place?
fn rendered(s: &Session, c: &pn_model::Clip) -> bool {
    s.f.p.media.get(&c.media).is_some_and(|m| m.original.is_some())
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    let empty = s.seq().is_none_or(|q| q.frame_count() == 0);
    let seq = if empty { Err(tr("reason.empty_timeline").text) } else { Ok(()) };
    let off = s.app.engine.cache.mode() == Mode::Off;
    ui.cmds.enable("cache.mark", if off { Err(tr("kept.off_reason").text) } else { seq });
    ui.cmds.enable("cache.unmark", seq);
    // (in every frame, and thousands of clips may be chosen: their names are made only where some are kept)
    let (of, video) = (parts(s), s.target_clips());
    let some = match () {
        _ if of.is_empty() && (s.sel.is_empty() || video.is_empty()) => Err(tr("kept.no_part").text),
        _ if behind(s, &of) => Err(tr("kept.behind").text),
        _ => Ok(()),
    };
    ui.cmds.enable("cache.keep", if off { Err(tr("kept.off_reason").text) } else { some });
    // (only what is kept by itself can be let go)
    let kept = s.seq().and_then(|q| s.app.engine.cache.parts_of(&s.f.p.uuid, q.id));
    let held = kept.filter(|k| !k.is_empty()).is_some_and(|k| {
        let of = kept_by_itself(s);
        k.iter().any(|x| of.contains(&named(s, *x).0))
    });
    ui.cmds.enable("cache.letGo", if held { Ok(()) } else { some.and(Err(tr("kept.none_alone").text)) });
    let none = if video.is_empty() { Err(tr("reason.no_clip").text) } else { Ok(()) };
    ui.cmds.enable("clip.renderInPlace", none);
    let was = video.iter().any(|c| rendered(s, c));
    ui.cmds.enable("clip.revertInPlace", if was { Ok(()) } else { none.and(Err(tr("kept.not_rendered").text)) });
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) {
    let label = ui.cmds.label(id);
    let sel = clips(s);
    match id {
        "cache.mark" | "cache.unmark" => {
            let mut a = json!({"op": if id == "cache.mark" { "mark" } else { "unmark" }});
            let of = parts(s);
            if !of.is_empty() {
                a["of"] = json!(of)
            } else if !sel.is_empty() {
                a["clips"] = json!(sel)
            }
            let marks = |s: &Session| format!("{:?}", s.app.engine.cache.settings());
            let before = marks(s);
            // the bar over the ruler shows what is marked; where nothing is different that is said
            if s.run(ui, "cache", a).is_some() && marks(s) == before {
                s.say(ui, trf("said.nothing", &[("what", &label)]));
            }
        }
        "cache.keep" | "cache.letGo" => {
            let op = if id == "cache.keep" { "keep" } else { "let_go" };
            s.run(ui, "cache", json!({"op": op, "of": kept_by_itself(s)}));
        }
        "clip.revertInPlace" => {
            let v: Vec<String> = s.target_clips().iter().filter(|c| rendered(s, c)).map(|c| format!("clip:{}", c.id)).collect();
            s.run(ui, "render_in_place", json!({"op": "revert", "clips": v, "label": label}));
        }
        _ => {
            let v: Vec<String> = s.target_clips().iter().map(|c| format!("clip:{}", c.id)).collect();
            let (app, here) = (s.app.clone(), s.app.here());
            let codec = crate::prefs::INPLACE_CODECS.get(s.prefs.inplace_codec as usize).map_or("prores422_hq", |c| c.0);
            let handles = s.prefs.inplace_handles;
            s.tasks.spawn(label.clone(), "render", ui.waker(), move |t| {
                let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
                let call = |a| app.for_project(&here, || app.call(&c, "render_in_place", a));
                let o = call(json!({"op": "start", "clips": v, "codec": codec, "handles": handles}))?;
                let jobs: Vec<pn_base::Id> = o.json["jobs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|j| j["job"].as_str()?.strip_prefix("job:")?.parse().ok())
                    .collect();
                let n = jobs.len().max(1) as f32;
                for (i, j) in jobs.iter().enumerate() {
                    while let Some(st) = app.engine.exporter.wait(*j, std::time::Duration::from_millis(300)).filter(|x| x.live()) {
                        t.progress((i as f32 + st.progress) / n, &st.name);
                        if t.cancelled() {
                            for j in &jobs {
                                let _ = app.engine.exporter.cancel(*j);
                            }
                        }
                    }
                }
                let o = call(json!({"op": "status", "label": label}))?;
                match o.json["failed"][0]["error"].as_str() {
                    Some(e) if !t.cancelled() => pn_base::bail!("{e}"),
                    _ => Ok(()),
                }
            });
        }
    }
}
// ------------------------------------------------------------------ background work
/// Work of the engine that has no line of its own among tasks and renders.
pub fn work(s: &Session) -> Vec<Item> {
    s.app.engine.background.glance().iter().filter(|i| !i.id.starts_with("job:")).cloned().collect()
}
pub fn icon(i: &Item) -> &'static str {
    match i.class {
        Some(Class::Sound) => "audio",
        Some(Class::Analysis) => "agent",
        Some(Class::Proxies) => "proxy",
        _ => "cache",
    }
}
pub fn why(w: Why) -> &'static str {
    tr(match w {
        Why::Paused => "work.paused",
        Why::Playing => "work.playing",
        Why::Recording => "work.recording",
        Why::Rendering => "work.rendering",
        Why::Other => "work.other",
        Why::Hot => "work.hot",
        Why::Battery => "work.battery",
        Why::LowPower => "work.low_power",
        Why::Asleep => "work.asleep",
    })
    .text
}
/// (title, word at the right, second line)
pub fn texts(i: &Item) -> (String, String, String) {
    let title = match i.class {
        Some(Class::Cache) => tr("kept.title").text.to_string(),
        _ => i.title.clone(),
    };
    let word = match i.state {
        State::Done => tr("bar.done").text.to_string(),
        State::Failed => tr("bar.failed").text.to_string(),
        State::Cancelled => tr("bar.cancelled").text.to_string(),
        _ => i.progress.map_or_else(|| span(i.elapsed), percent),
    };
    let sub = match (i.why, i.class) {
        (Some(w), _) => why(w).to_string(),
        (None, Some(Class::Sound)) => tr("work.sound").text.to_string(),
        _ => i.note.clone(),
    };
    (title, word, sub)
}
