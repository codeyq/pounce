//! Command palette (C-14, G-71): every command, object, parameter, setting, look, effect, transition, title and generator by 中文, pinyin,
//! English or address; values inline ("亮部 1.2", "speed 50%", "marker green \"fix flare\""); previews while moving through the list.
use crate::files;
use crate::layout::PanelId;
use crate::moving::{About, By};
use crate::objects::*;
use crate::params::{choice_name, group_name, param_name};
use crate::prefs;
use crate::session::{Page, Session};
use crate::win::Pop;
use pn_base::{Rect, Time, rect};
use pn_model::{NodeType, ParamDef, ParamSchema, ParamType, schemas};
use pn_ui::core::value::parse_number;
use pn_ui::i18n::{Entry, pick, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;

pub mod known;
mod offer;

pub const STRINGS: &[Entry] = &[
    ("pal.all", "All", "全部"),
    ("pal.effects", "Effects", "特效"),
    ("pal.placeholder", "Command, object, parameter, value", "命令、对象、参数、数值"),
    ("pal.recent", "Recent", "最近使用"),
    ("pal.commands", "Commands", "命令"),
    ("pal.parameters", "Parameters", "参数"),
    ("pal.timelines", "Timelines", "时间线"),
    ("pal.clips", "Clips", "片段"),
    ("pal.media", "Media", "媒体"),
    ("pal.markers", "Markers", "标记"),
    ("pal.fx", "Effects", "特效"),
    ("pal.transitions", "Transitions", "转场"),
    ("pal.titles", "Titles", "标题"),
    ("pal.generators", "Generators", "生成器"),
    ("pal.looks", "Looks", "风格"),
    ("pal.settings", "Settings", "设置"),
    ("pal.objects", "Objects", "对象"),
    ("pal.time", "Go to {t}", "转到 {t}"),
    ("pal.calc", "Copy the result", "拷贝结果"),
    ("pal.none", "Nothing found for “{q}”", "没有找到“{q}”"),
    ("pal.value_for", "{name} to {v}", "{name} 设为 {v}"),
    ("pal.open_item", "Open", "打开"),
    ("pal.bad_value", "{name}: allowed {range}", "{name}：允许 {range}"),
    ("pal.no_value", "{name} takes no value", "{name} 不接受数值"),
];
/// What the palette offers.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    All,
    /// Effects only, with preview (`fx.add`).
    Effects,
    /// Timelines only (`timeline.open` from the keyboard).
    Timelines,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Sec {
    Recent,
    Commands,
    Parameters,
    Timelines,
    Clips,
    Media,
    Markers,
    Objects,
    Fx,
    Transitions,
    Titles,
    Generators,
    Looks,
    Settings,
}
impl Sec {
    fn name(self) -> &'static str {
        tr(match self {
            Sec::Recent => "pal.recent",
            Sec::Commands => "pal.commands",
            Sec::Parameters => "pal.parameters",
            Sec::Timelines => "pal.timelines",
            Sec::Clips => "pal.clips",
            Sec::Media => "pal.media",
            Sec::Markers => "pal.markers",
            Sec::Objects => "pal.objects",
            Sec::Fx => "pal.fx",
            Sec::Transitions => "pal.transitions",
            Sec::Titles => "pal.titles",
            Sec::Generators => "pal.generators",
            Sec::Looks => "pal.looks",
            Sec::Settings => "pal.settings",
        })
        .text
    }
    /// Shown for a prefix: ">" commands, "@" markers and times, "#" media and clips, "/" settings.
    fn prefix(self) -> Option<char> {
        Some(match self {
            Sec::Commands => '>',
            Sec::Markers => '@',
            Sec::Clips | Sec::Media | Sec::Timelines => '#',
            Sec::Settings => '/',
            _ => return None,
        })
    }
}
#[derive(Clone, Debug, PartialEq)]
enum What {
    Cmd(&'static str),
    Obj(Obj),
    /// (address, parameter id)
    Param(String, &'static str),
    Setting(&'static str),
    Fx(&'static str),
    Transition(&'static str),
    Title(String),
    Generator(&'static str),
    Look(String),
    Time(i64),
    Calc(f64),
}
#[derive(Clone, Debug)]
struct Item {
    key: String,
    text: String,
    /// Group or place.
    path: String,
    icon: &'static str,
    sec: Sec,
    /// Everything it can be found by, lower case.
    words: String,
    what: What,
}
#[derive(Default)]
struct Cache {
    stamp: (u64, usize, Option<u64>, pn_ui::i18n::Lang, Page),
    items: Vec<Item>,
    /// Clips and media, thousands of them, are known by their pinyin too: worked out when somebody types Latin letters.
    latin: bool,
}
struct Row {
    score: i32,
    class: Class,
    item: usize,
    reason: Option<String>,
    /// The value that was typed behind the name.
    val: String,
    /// Section title stands above it.
    head: bool,
}
impl Row {
    /// Nothing was typed, and it was used not long ago.
    fn recent(&self) -> bool {
        self.score >= 300 && self.reason.is_none()
    }
}
#[derive(Default)]
pub struct Palette {
    query: String,
    hi: usize,
    scroll: f32,
    was: Option<Scope>,
    cache: Cache,
    rows: Vec<Row>,
    extra: Vec<Item>,
    asked: Option<String>,
    looks: Vec<(String, String, String)>,
}
const ROW: f32 = 32.0;
const HEAD: f32 = 20.0;
/// Characters with two readings in this trade, and one that sounds like the other reading: 曝光 is found by bg and pg.
const OTHER: [(char, char); 16] = [
    ('曝', '抱'),
    ('重', '虫'),
    ('调', '条'),
    ('长', '常'),
    ('乐', '月'),
    ('率', '虑'),
    ('行', '杭'),
    ('传', '船'),
    ('弹', '谈'),
    ('校', '叫'),
    ('藏', '仓'),
    ('单', '善'),
    ('还', '孩'),
    ('参', '深'),
    ('解', '谢'),
    ('折', '舌'),
];
/// "fenge fg" for 分割: whole and initials, and the same of another reading.
fn latin(s: &str) -> String {
    if s.is_ascii() {
        return String::new();
    }
    let one = |s: &str| {
        let l = pn_ui::text::latin::to_latin(s).to_lowercase();
        format!("{} {}", l.split_whitespace().collect::<String>(), latin_initials(s))
    };
    let other = s.chars().any(|c| OTHER.iter().any(|o| o.0 == c));
    let (a, b) = (one(s), if other { one(&other_reading(s)) } else { String::new() });
    if !other || a == b { a } else { format!("{a} {b}") }
}
fn other_reading(s: &str) -> String {
    s.chars().map(|c| OTHER.iter().find(|o| o.0 == c).map_or(c, |o| o.1)).collect()
}
/// Names that the palette knows in every project: asked for before somebody opens it.
pub(crate) fn names_ahead() {
    let cmds = crate::registry::CMDS.iter().flat_map(|d| [d.zh, d.words]);
    let schemas = [schemas::node(), schemas::clip_video(), schemas::clip_audio(), schemas::title(), schemas::track_audio()];
    let kinds = || schemas::VIDEO_FX.iter().chain(schemas::AUDIO_FX).chain(schemas::TRANSITIONS).chain(schemas::GENERATORS);
    let params = schemas.into_iter().flat_map(|s| s.defs.iter().flat_map(|d| [d.zh, d.group]));
    let known = known::KNOWN.iter().flat_map(|k| k.1.split(',').map(str::trim));
    let all: Vec<&str> = cmds.chain(known).chain(params).chain(kinds().map(|x| x.zh)).chain(schemas::TITLE_PRESETS.iter().map(|x| x.zh)).chain(prefs::DEFS.iter().map(|d| d.zh)).collect();
    let others: Vec<String> = all.iter().filter(|t| t.chars().any(|c| OTHER.iter().any(|o| o.0 == c))).map(|t| other_reading(t)).collect();
    pn_ui::text::latin::ahead(all.into_iter().chain(others.iter().map(String::as_str)));
}
/// Everything something is found by. What is a whole name, or its pinyin, stands on a line of its own.
fn find_words(names: &[&str]) -> String {
    known_by(names, &[])
}
/// A name as it is spoken: whole, and by initials, which are no name.
fn spelled(name: &str, o: &mut String) {
    for (i, l) in latin(name).split(' ').filter(|l| !l.is_empty()).enumerate() {
        o.push_str(l);
        o.push_str(if i % 2 == 0 { "\n" } else { " \n" });
    }
}
/// The same with words that are no name: ids, groups.
fn known_by(names: &[&str], others: &[&str]) -> String {
    let mut o = String::from("\n");
    // (English and Chinese, and the word of the language that is shown)
    let own = (names.len() == 2).then(|| pn_ui::i18n::pick(names[0], names[1])).filter(|w| !names.contains(w));
    for p in names.iter().chain(own.iter()).filter(|p| !p.is_empty()) {
        o.push_str(&p.to_lowercase());
        o.push('\n');
        spelled(p, &mut o);
    }
    for p in others.iter().filter(|p| !p.is_empty()) {
        o.push(' ');
        o.push_str(&p.to_lowercase());
        o.push(' ');
        o.push_str(&latin(p));
        o.push(' ');
    }
    o
}
/// The whole name, in any language.
const WHOLE: i32 = 300;
/// One direction of a name that has two: "Disable" of "Enable / disable".
const DIRECTION: i32 = 240;
/// All of its initials: "fg" for 分割. Not a name, and more than a word somewhere behind one (a group, an id).
const INITIALS: i32 = 90;
/// The beginning of a word of it.
const WORD: i32 = 52;
/// What contains what was typed, and what has only its letters somewhere.
const SAID: i32 = 50;
/// A name with its value comes before a longer name with that name in it.
const VALUED: i32 = 4;
/// How what was typed is found.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Class {
    /// Its letters are there, scattered.
    Letters,
    Said,
    /// All of its initials.
    Initials,
    Direction,
    Name,
}
/// Do the words behind a thing contain the query as it is? At the start of a word: better.
fn named(q: &str, words: &str) -> Option<i32> {
    let apart = |b: Option<&u8>| b.is_none_or(|b| matches!(b, b' ' | b'\n'));
    let line = |b: Option<&u8>| b.is_some_and(|b| *b == b'\n');
    let hit = words
        .match_indices(q)
        .map(|(i, _)| {
            let (head, tail) = (&words[..i], &words[i + q.len()..]);
            let (before, behind) = (head.as_bytes().last(), tail.as_bytes().first());
            // (a line of initials ends with a blank: `spelled`)
            let initials = tail.split('\n').next().is_some_and(|l| l.ends_with(' ')) && !head.ends_with(' ');
            let (left, right) = (line(before) || head.ends_with("/ ") || head.ends_with('/'), line(behind) || tail.starts_with(" /") || tail.starts_with('/'));
            match (apart(before), apart(behind)) {
                // nothing is above it
                _ if line(before) && line(behind) => WHOLE,
                _ if left && initials && (right || tail.starts_with(" \n")) => INITIALS,
                _ if left && right => DIRECTION,
                (true, true) => 64,
                (true, false) => WORD,
                _ => 20,
            }
        })
        .max();
    // several words, in any order: "color page" is the page
    let each: Vec<&str> = q.split_whitespace().collect();
    let all = each.len() > 1 && each.iter().all(|w| words.match_indices(w).any(|(i, _)| i == 0 || matches!(words.as_bytes()[i - 1], b' ' | b'.' | b'\n')));
    hit.max(all.then_some(60))
}
/// How well a query matches a name and the words behind it; None = not at all.
fn found(q: &str, text: &str, words: &str) -> Option<(Class, i32)> {
    if q.is_empty() {
        return Some((Class::Said, 0));
    }
    let (hit, same) = (named(q, words), text.to_lowercase() == q);
    let score = match (hit, fuzzy(q, text)) {
        (Some(a), Some(b)) => a.max(b) + same as i32 * 40,
        (a, b) => a.or(b).or_else(|| fuzzy(q, words).filter(|s| *s > q.len() as i32 * 6).map(|s| s.min(18)))?,
    };
    let class = match hit {
        _ if same => Class::Name,
        Some(WHOLE) => Class::Name,
        Some(DIRECTION) => Class::Direction,
        Some(INITIALS) => Class::Initials,
        _ if score >= SAID => Class::Said,
        _ => Class::Letters,
    };
    Some((class, score))
}
/// The query without its value: ("增益", "1.2"), ("marker", "green \"fix flare\"").
fn split_value(q: &str) -> Vec<(&str, &str)> {
    let mut out = vec![(q, "")];
    for (i, _) in q.match_indices(' ') {
        let (a, b) = (q[..i].trim(), q[i..].trim());
        if !a.is_empty() && !b.is_empty() {
            out.push((a, b));
        }
    }
    // "增益1.2"
    if let Some(i) = q.find(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '−')) {
        let (a, b) = q.split_at(i);
        if i > 0 && !a.ends_with(' ') && !a.is_ascii() {
            out.push((a.trim(), b.trim()));
        }
    }
    out
}
/// "clip:52.opacity", "node:…", "track:A1": an address and not a time or a name.
fn is_address(q: &str) -> bool {
    q.split_once(':').is_some_and(|(k, rest)| k.len() > 1 && k.bytes().all(|b| b.is_ascii_lowercase()) && !rest.is_empty())
}
fn exists(s: &Session, owner: &str) -> bool {
    let Some(q) = s.seq() else { return false };
    let Some((kind, rest)) = owner.split_once(':') else { return false };
    match kind {
        "clip" | "title" => rest.parse().is_ok_and(|i| q.clip(i).is_some()),
        "track" => q.tracks().any(|t| q.track_label(t.id).eq_ignore_ascii_case(rest)),
        _ => true,
    }
}
/// Commands that belong to the target: what they begin with.
fn target_groups(s: &Session) -> &'static [&'static str] {
    match s.sel.lead.as_ref().or(s.sel.iter().last()).map(Obj::kind) {
        Some(Kind::Track | Kind::Bus) => &["track.", "audio.", "bus."],
        Some(Kind::Media | Kind::Bin | Kind::File) => &["media.", "place.", "bin."],
        Some(Kind::Job) => &["job.", "queue."],
        Some(Kind::Marker) => &["marker."],
        Some(Kind::Gap) => &["gap."],
        Some(Kind::Cut | Kind::Transition) => &["trim.", "transition.", "cut.join"],
        _ if s.target_clip().is_some() => match s.page {
            crate::session::Page::Color => &["node.", "window.", "grade.", "version.", "still.", "track."],
            _ => &["cut.", "trim.", "clip.", "transition.", "fade.", "place."],
        },
        _ => &["media.import", "timeline.", "project."],
    }
}
/// "Add effect · Mosaic · C003".
fn put(kind: &str, text: &str, on: &str) -> String {
    let verb = crate::verbs::object::put(&crate::objects::Obj::Preset(kind.into()));
    if on.is_empty() { format!("{verb} · {text}") } else { format!("{verb} · {text} · {on}") }
}
/// Runs a registry command with a value written behind its name. Err says what is allowed.
pub fn run_with(s: &mut Session, ui: &mut Ui, id: &str, v: &str) -> Result<(), String> {
    let name = ui.cmds.label(id);
    let v = v.trim();
    if let Some(r) = ui.cmds.reason(id) {
        return Err(format!("{name}: {r}"));
    }
    if v.is_empty() {
        ui.run(id);
        return Ok(());
    }
    let clips = json!(s.target_clips().iter().map(|c| format!("clip:{}", c.id)).collect::<Vec<_>>());
    let label = |s: &Session| format!("{name} · {}", s.target_clips().first().map(|c| crate::objects::clip_name(c).to_string()).unwrap_or_default());
    let call = |s: &mut Session, ui: &mut Ui, tool: &str, args: Value| -> Result<(), String> {
        // the error is the answer, not a toast
        s.try_run(ui, tool, args).map(drop).map_err(|e| format!("{e:#}"))
    };
    match id {
        "clip.speed" => {
            let x = offer::alone(v, "%").ok_or_else(|| trf("pal.bad_value", &[("name", &name), ("range", "1 – 10000 %")]))?;
            let k = if v.ends_with('%') || x.abs() > 10.0 { x / 100.0 } else { x };
            let l = label(s);
            let (own, base): (Vec<pn_base::Id>, _) = (s.target_clips().iter().map(|c| c.id).collect(), s.seq().cloned());
            let args = json!({"op": "set", "clips": clips, "speed": k.abs(), "reverse": k < 0.0, "label": l});
            let o = s.try_run(ui, "speed", args).map_err(|e| format!("{e:#}"))?;
            let text = crate::verbs::cut::rippled(s, base.as_ref(), &own, &o.json);
            if !text.is_empty() {
                s.toast(ui, Toast::new(ToastKind::Info, format!("{l} · {text}")));
            }
            Ok(())
        }
        "marker.add" => {
            let (color, text) = words_of_marker(v);
            let mut a = json!({"op": "add", "at": crate::verbs::cut::place_at(s), "name": text, "label": format!("{name} · {text}")});
            if let Some(c) = color {
                a["color"] = json!(c);
            }
            call(s, ui, "marker", a)
        }
        "go.timecode" => {
            let t = time_of(s, v).ok_or_else(|| trf("pal.bad_value", &[("name", &name), ("range", "01:00:12:08, 250f, 12.5")]))?;
            s.push_back();
            s.place_playhead(t, false);
            Ok(())
        }
        "go.timecodePlus" | "go.timecodeMinus" => {
            let r = s.rate();
            let d = pn_commands::parse_dur(&json!(v), r)
                .ok_or_else(|| trf("pal.bad_value", &[("name", &name), ("range", "250f, 12.5, 00:00:02:00")]))?;
            let t = if id.ends_with("Plus") { s.f.t + d } else { s.f.t - d };
            s.push_back();
            s.place_playhead(t.max(Time::ZERO), false);
            Ok(())
        }
        "object.label" => {
            let names = || LABELS.iter().map(|l| pick(l.en, l.zh)).collect::<Vec<_>>().join(", ");
            let c = offer::label_of(v).ok_or_else(|| trf("pal.bad_value", &[("name", &name), ("range", &names())]))?.map_or("none", |l| l.id);
            let l = label(s);
            call(s, ui, "edit", json!({"op": "label", "clips": clips, "value": c, "label": l}))
        }
        "object.edit" if !clips.as_array().is_none_or(Vec::is_empty) => {
            let l = label(s);
            call(s, ui, "edit", json!({"op": "rename", "clips": clips, "name": v, "label": l}))
        }
        "gap.insert" => {
            let at = crate::verbs::cut::place_at(s);
            call(s, ui, "edit", json!({"op": "insert_gap", "at": at, "dur": v, "label": name}))
        }
        "title.add" => crate::verbs::title::add(s, ui, Some(&unquote(v))),
        "subtitle.add" => {
            let at = crate::verbs::cut::place_at(s);
            call(s, ui, "subtitle", json!({"op": "add", "text": unquote(v), "at": at, "label": name}))
        }
        "bin.new" => {
            let mut a = json!({"op": "bin_create", "name": unquote(v), "label": format!("{name} · {}", unquote(v))});
            if s.media.bin != 0 {
                a["parent"] = json!(format!("bin:{}", s.media.bin));
            }
            call(s, ui, "media_set", a)
        }
        "media.rate" => {
            let n = offer::stars(v).ok_or_else(|| trf("pal.bad_value", &[("name", &name), ("range", "0 – 5")]))?;
            crate::verbs::media::rate(s, ui, n);
            Ok(())
        }
        "timeline.new" => call(s, ui, "timeline", json!({"op": "create", "name": unquote(v), "label": format!("{name} · {v}")})),
        "app.language" => {
            let mut p = s.prefs.clone();
            p.set("language", &json!(v))?;
            s.set_prefs(p);
            Ok(())
        }
        "play.resolution" => {
            let mut p = s.prefs.clone();
            let k = offer::resolution(v).ok_or_else(|| trf("pal.bad_value", &[("name", &name), ("range", "auto, 1/1, 1/2, 1/4")]))?;
            p.set("resolution", &json!(k))?;
            s.set_prefs(p);
            Ok(())
        }
        _ => Err(trf("pal.no_value", &[("name", &name)])),
    }
}
fn unquote(s: &str) -> &str {
    s.trim().trim_matches(['"', '“', '”', '\''])
}
/// "green "fix flare"" → (green, fix flare).
fn words_of_marker(v: &str) -> (Option<&'static str>, String) {
    let (a, b) = v.split_once(' ').unwrap_or((v, ""));
    match LABELS.iter().find(|l| l.id == a.to_lowercase() || l.zh == a) {
        Some(l) => (Some(l.id), unquote(b).to_string()),
        None => (None, unquote(v).to_string()),
    }
}
/// A time on the timeline as people and agents write it.
fn time_of(s: &Session, v: &str) -> Option<Time> {
    let q = s.seq()?.clone();
    pn_commands::parse_time(&json!(v), &s.app, &q).ok()
}
impl Palette {
    /// True when they are others than before.
    fn items(&mut self, s: &Session, ui: &Ui, scope: Scope) -> bool {
        let node = s.target_node().map(|n| n.0 << 24 ^ n.1);
        let stamp = (s.f.rev, ui.cmds.len(), node, pn_ui::i18n::lang(), s.page);
        if !self.cache.items.is_empty() && self.cache.stamp == stamp {
            return false;
        }
        self.cache.stamp = stamp;
        let v = pn_ui::text::latin::together(|| self.made(s, ui, scope));
        self.cache.items = v;
        self.cache.latin = false;
        true
    }
    fn made(&self, s: &Session, ui: &Ui, scope: Scope) -> Vec<Item> {
        let mut v: Vec<Item> = vec![];
        let push = |v: &mut Vec<Item>, key: String, text: String, path: String, icon, sec, words: String, what| {
            v.push(Item { key, text, path, icon, sec, words, what })
        };
        // commands; those of a menu group show the group (G-69)
        for d in ui.cmds.iter().filter(|d| !d.hidden) {
            let group = command_group(d.id);
            // (a command may have a word of its own in the language that is shown)
            let names = [d.en, d.zh, d.name()];
            let words = known_by(&names[..if names[..2].contains(&names[2]) { 2 } else { 3 }], &[d.id, d.words, group]);
            push(&mut v, d.id.into(), ui.cmds.label(d.id), group.into(), d.icon, Sec::Commands, words, What::Cmd(d.id));
        }
        let p = s.f.p.clone();
        let quiet = p.quiet_bins();
        // (at a glance: timelines that are not read stay so)
        for q in p.sequences.glances().filter(|q| !q.off && !quiet.contains(&q.bin)) {
            let a = format!("timeline:{}", q.id);
            push(
                &mut v,
                a.clone(),
                q.name.clone(),
                String::new(),
                "timeline",
                Sec::Timelines,
                known_by(&[&q.name], &[&a]),
                What::Obj(Obj::Timeline(q.id)),
            );
        }
        if let Some(q) = s.seq() {
            for t in q.tracks() {
                let tl = q.track_label(t.id);
                push(
                    &mut v,
                    format!("track:{tl}"),
                    if t.name.is_empty() { tl.clone() } else { format!("{tl} {}", t.name) },
                    Kind::Track.name().into(),
                    "track_height",
                    Sec::Objects,
                    find_words(&[&t.name, &tl, &format!("track:{tl}")]),
                    What::Obj(Obj::Track(t.id)),
                );
                for c in &t.clips {
                    let a = format!("clip:{}", c.id);
                    let tc = q.rate.timecode(q.rate.to_frame(c.start + q.start_tc), q.drop_frame);
                    push(
                        &mut v,
                        a.clone(),
                        crate::objects::clip_name(c).to_string(),
                        format!("{tl} · {tc}"),
                        "film",
                        Sec::Clips,
                        format!("\n{}\n{}\n {a} \n", c.name.to_lowercase(), crate::objects::clip_name(c).to_lowercase()),
                        What::Obj(Obj::Clip(c.id)),
                    );
                }
            }
            for m in &crate::marks::all(q) {
                let name = s.name(&Obj::Marker(m.id));
                let tc = q.rate.timecode(q.rate.to_frame(m.t + q.start_tc), q.drop_frame);
                push(
                    &mut v,
                    format!("marker:{}", m.id),
                    name.clone(),
                    tc.clone(),
                    "marker",
                    Sec::Markers,
                    known_by(&[&name], &[&m.note, &m.keywords.join(" "), &tc]),
                    What::Obj(Obj::Marker(m.id)),
                );
            }
        }
        for m in p.media.values() {
            let a = format!("media:{}", m.id);
            push(
                &mut v,
                a.clone(),
                m.name.clone(),
                short_meta(m),
                "film",
                Sec::Media,
                format!("\n{}\n {a} {} \n", m.name.to_lowercase(), m.info.camera().to_lowercase()),
                What::Obj(Obj::Media(m.id)),
            );
        }
        for b in &p.bins {
            let a = format!("bin:{}", b.id);
            push(
                &mut v,
                a.clone(),
                b.name.clone(),
                Kind::Bin.name().into(),
                "bin",
                Sec::Objects,
                known_by(&[&b.name], &[&a]),
                What::Obj(Obj::Bin(b.id)),
            );
        }
        for x in &p.stills {
            push(
                &mut v,
                format!("still:{}", x.id),
                x.name.clone(),
                Kind::Still.name().into(),
                "gallery",
                Sec::Looks,
                find_words(&[&x.name]),
                What::Obj(Obj::Still(x.id)),
            );
        }
        for (o, icon) in [(Obj::Project, "project"), (Obj::App, "pounce")] {
            let n = s.name(&o);
            push(&mut v, s.addr(&o), n.clone(), o.kind().name().into(), icon, Sec::Objects, find_words(&[&n, &s.addr(&o)]), What::Obj(o));
        }
        self.parameters(s, &mut v);
        for x in schemas::all_video_fx().chain(schemas::AUDIO_FX) {
            push(
                &mut v,
                format!("fx:{}", x.id),
                schema_name(x).into(),
                group_name(x.category).into(),
                "fx",
                Sec::Fx,
                known_by(&[x.en, x.zh], &[x.id, x.category]),
                What::Fx(x.id),
            );
        }
        let graphic = |x: &'static pn_model::graphics::Graphic| (pick(x.en, x.zh).to_string(), known_by(&[x.en, x.zh], &[x.id, x.cat]));
        for x in pn_model::graphics::GRAPHICS.iter().filter(|x| x.id == pn_model::graphics::MAGNIFIER) {
            let (name, words) = graphic(x);
            push(&mut v, format!("fx:{}", x.id), name, tr("cat.callout").text.into(), "fx", Sec::Fx, words, What::Fx(x.id));
        }
        if scope == Scope::All {
            for x in pn_model::graphics::GRAPHICS.iter().filter(|x| x.id != pn_model::graphics::MAGNIFIER) {
                let (name, words) = graphic(x);
                push(&mut v, format!("generator:{}", x.id), name, tr(crate::browser::library::cat_key(x.cat)).text.into(), "generator", Sec::Generators, words, What::Generator(x.id));
            }
            for x in schemas::all_transitions() {
                push(
                    &mut v,
                    format!("transition:{}", x.id),
                    schema_name(x).into(),
                    group_name(x.category).into(),
                    "transition",
                    Sec::Transitions,
                    known_by(&[x.en, x.zh], &[x.id]),
                    What::Transition(x.id),
                );
            }
            for x in schemas::all_generators() {
                push(
                    &mut v,
                    format!("generator:{}", x.id),
                    schema_name(x).into(),
                    group_name(x.category).into(),
                    "generator",
                    Sec::Generators,
                    known_by(&[x.en, x.zh], &[x.id]),
                    What::Generator(x.id),
                );
            }
            // the adjustment clip, which the library has beside the generators
            let name = tr("browser.adjustment").text;
            push(&mut v, "generator:adjustment".into(), name.into(), tr(crate::browser::library::cat_key("utility")).text.into(), "generator", Sec::Generators, known_by(&["Adjustment clip", "调整片段", name], &["adjustment"]), What::Generator("adjustment"));
            for x in schemas::TITLE_PRESETS {
                push(
                    &mut v,
                    format!("title:{}", x.id),
                    pick(x.en, x.zh).into(),
                    String::new(),
                    "title",
                    Sec::Titles,
                    known_by(&[x.en, x.zh], &[x.id]),
                    What::Title(x.id.into()),
                );
            }
            for (id, name, words) in &self.looks {
                push(&mut v, format!("look:{id}"), name.clone(), String::new(), "lut", Sec::Looks, words.clone(), What::Look(id.clone()));
            }
            for d in prefs::DEFS.iter().filter(|d| d.there()) {
                push(
                    &mut v,
                    format!("app.{}", d.id),
                    d.name().into(),
                    d.show(&s.prefs),
                    "settings",
                    Sec::Settings,
                    known_by(&[d.en, d.zh], &[d.id, &format!("app.{}", d.id)]),
                    What::Setting(d.id),
                );
            }
        }
        // what people call it elsewhere finds it too
        for it in v.iter_mut() {
            if let Some(w) = known::words(&it.key) {
                it.words.push_str(&w)
            }
        }
        v
    }
    /// Parameters of the target: clip, its node, its sound, the track or timeline that is selected.
    fn parameters(&self, s: &Session, v: &mut Vec<Item>) {
        let mut add = |addr: String, sc: &'static ParamSchema, place: &str| {
            for d in sc.defs.iter().filter(|d| (d.ty != ParamType::Str || d.id == "text" && !addr.starts_with("track:")) && d.group != pn_model::plugins::SECRET) {
                let n = param_name(d);
                let full = format!("{addr}.{}", d.id);
                let g = if d.group.is_empty() { place.to_string() } else { format!("{place} · {}", group_name(d.group)) };
                v.push(Item {
                    key: full.clone(),
                    text: n.into(),
                    path: g,
                    icon: "sliders",
                    sec: Sec::Parameters,
                    words: known_by(&[d.en, d.zh], &[d.id, &full]),
                    what: What::Param(addr.clone(), d.id),
                });
            }
        };
        match s.sel.lead.as_ref().or(s.sel.iter().last()) {
            Some(Obj::Track(i)) => {
                let a = s.addr(&Obj::Track(*i));
                let n = s.name(&Obj::Track(*i));
                let words = s.seq().and_then(|q| q.track(*i)).is_some_and(|t| t.kind == pn_model::TrackKind::Subtitle);
                add(a, if words { schemas::title() } else { schemas::track_audio() }, &n);
            }
            _ => {
                let Some(c) = s.target_clip() else { return };
                let visual = s.seq().and_then(|q| q.find(c.id).map(|f| f.0.kind == pn_model::TrackKind::Video)).unwrap_or(true);
                if visual {
                    if let Some((k, n)) = s.target_node() {
                        let name = s.name(&Obj::Node(k, n));
                        let kind = c.grade.as_ref().and_then(|g| g.node(n)).map_or(NodeType::Corrector, |n| n.kind);
                        if matches!(kind, NodeType::Corrector | NodeType::Splitter | NodeType::Combiner) {
                            add(if n == 0 { format!("node:{k}/1") } else { format!("node:{k}/{n}") }, schemas::node(), &name);
                        }
                    }
                    // (where a photo lies in the frame of its album is nothing that is seen)
                    if s.page != Page::Photo {
                        add(format!("clip:{}", c.id), schemas::clip_video(), crate::objects::clip_name(&c));
                    }
                }
                if s.page != Page::Photo {
                    add(format!("clip:{}", c.id), schemas::clip_audio(), crate::objects::clip_name(&c));
                }
                if c.kind == pn_model::ClipKind::Title {
                    add(format!("title:{}", c.id), schemas::title(), crate::objects::clip_name(&c));
                }
            }
        }
    }
    /// Looks come from a command that reads folders: once per opening.
    fn read_looks(&mut self, s: &Session) {
        let Ok(o) = s.app.call(&pn_commands::Ctx::none(), "lut", json!({"op": "list"})) else { return };
        let t = |x: &Value, k: &str| x[k].as_str().unwrap_or("").to_string();
        self.looks = pn_ui::text::latin::together(|| {
            let mut v = vec![];
            for x in o.json["looks"].as_array().into_iter().flatten() {
                let (en, zh) = (t(x, "name"), t(x, "name_zh"));
                v.push((t(x, "lut"), pick(&en, &zh).to_string(), find_words(&[&en, &zh, &t(x, "lut")])));
            }
            for x in o.json["files"].as_array().into_iter().flatten() {
                let n = t(x, "name");
                v.push((t(x, "lut"), n.clone(), find_words(&[&n])));
            }
            v
        });
        self.cache.items.clear();
    }
    fn search(&mut self, s: &Session, ui: &Ui, scope: Scope, recent: &[String]) {
        self.extra.clear();
        let raw = self.query.trim().to_string();
        let prefix = raw.chars().next().filter(|c| ">@#/".contains(*c));
        let q = if prefix.is_some() { raw[1..].trim() } else { raw.as_str() };
        let low = q.to_lowercase();
        if !self.cache.latin && low.len() > 1 && low.is_ascii() {
            self.cache.latin = true;
            let named = |i: &&Item| matches!(i.sec, Sec::Clips | Sec::Media) && !i.text.is_ascii();
            let others: Vec<String> = self.cache.items.iter().filter(named).map(|i| other_reading(&i.text)).collect();
            pn_ui::text::latin::ahead(self.cache.items.iter().filter(named).map(|i| i.text.as_str()).chain(others.iter().map(String::as_str)));
            for it in self.cache.items.iter_mut().filter(|i| named(&&**i)) {
                spelled(&it.text, &mut it.words);
            }
        }
        let splits: Vec<(String, String)> = split_value(q).into_iter().map(|(a, b)| (a.to_lowercase(), b.to_string())).collect();
        let address = is_address(&low);
        let target = target_groups(s);
        let mut rows: Vec<Row> = vec![];
        for (i, it) in self.cache.items.iter().enumerate() {
            match (scope, it.sec) {
                (Scope::Effects, Sec::Fx) | (Scope::All, _) => {}
                (Scope::Timelines, Sec::Timelines) => {}
                _ => continue,
            }
            if prefix.is_some() && it.sec.prefix() != prefix {
                continue;
            }
            // long lists only when asked for
            if prefix.is_none() && low.chars().count() < 2 && matches!(it.sec, Sec::Clips | Sec::Media) {
                continue;
            }
            let (mut best, mut val) = (found(&low, &it.text, &it.words), String::new());
            // a name with a value behind it, unless it is all a name
            if best.is_none_or(|b| b.0 == Class::Letters)
                && let Some((n, v)) = splits.iter().skip(1).filter_map(|(a, b)| offer::of(s, it, a, b)).max_by_key(|o| o.0)
            {
                (best, val) = (Some((Class::Said, n.min(200) + VALUED)), v);
            }
            // an address is the thing itself
            if address && it.key.to_lowercase() == low {
                best = Some((Class::Name, 900));
            } else if address && it.key.to_lowercase().starts_with(&low) {
                best = Some((Class::Said, best.map_or(0, |b| b.1).max(120)));
            }
            let Some((class, mut sc)) = best else { continue };
            // a word by which a command is known comes before longer names that begin with it
            if sc == 64 && matches!(it.what, What::Cmd(_)) {
                sc += 16
            }
            if low.is_empty() && !matches!(it.sec, Sec::Commands | Sec::Fx) && scope == Scope::All && prefix.is_none() {
                continue;
            }
            if let Some(k) = recent.iter().position(|x| *x == it.key) {
                sc += if low.is_empty() { 400 - 10 * k as i32 } else { 30 - 3 * k as i32 };
            }
            let reason = unavailable(s, ui, &it.what);
            // nothing typed: the commands of the target come first
            match &it.what {
                // (of photos, and none of film)
                what if low.is_empty() && s.page == Page::Photo => match if let What::Cmd(id) = what { crate::photo_keys::offered(ui, id) } else { None } {
                    Some(n) => sc += if reason.is_none() { n } else { 0 },
                    None => continue,
                },
                What::Cmd(id) if low.is_empty() && reason.is_none() && target.iter().any(|g| id.starts_with(g)) => sc += 100,
                _ => {}
            }
            rows.push(Row { score: sc, class, item: i, reason, head: false, val });
        }
        // what cannot be used now stands behind what is found as well, so what is called as it was typed is always first (C-14)
        let place = |r: &Row| (if low.is_empty() { Class::Said } else { r.class }, r.reason.is_none(), r.score);
        rows.sort_by(|a, b| {
            place(b).cmp(&place(a)).then(self.cache.items[a.item].sec.cmp(&self.cache.items[b.item].sec)).then(a.item.cmp(&b.item))
        });
        // what something is called is not taken apart ("Go to start" is no place of "Go to timecode")
        if rows.iter().any(|r| r.class == Class::Name && !matches!(self.cache.items[r.item].what, What::Obj(_))) {
            rows.retain(|r| r.val.is_empty());
        }
        // scattered letters only help when nothing contains what was typed
        if rows.iter().any(|r| r.class > Class::Letters) && !low.is_empty() {
            rows.retain(|r| r.class > Class::Letters || r.score > 18);
        }
        rows.truncate(300);
        // sections keep their order while nothing is typed
        if low.is_empty() {
            let mut last = None;
            for r in &mut rows {
                let it = &self.cache.items[r.item];
                let sec = if r.recent() { Sec::Recent } else { it.sec };
                r.head = last != Some(sec);
                last = Some(sec);
            }
        }
        self.rows = rows;
        // a time or a calculation is a row of its own
        if let (Some('@') | None, Some(q2)) = (prefix, s.seq().filter(|q| !q.album)) {
            if (q.contains(':') && !address) || (prefix == Some('@') && !q.is_empty()) {
                if let Some(t) = time_of(s, q) {
                    let f = q2.rate.to_frame(t);
                    let tc = q2.rate.timecode(q2.rate.to_frame(t + q2.start_tc), q2.drop_frame);
                    self.extra.push(Item {
                        key: "time".into(),
                        text: trf("pal.time", &[("t", &tc)]),
                        path: String::new(),
                        icon: "clock",
                        sec: Sec::Markers,
                        words: String::new(),
                        what: What::Time(f),
                    });
                }
            }
        }
        // a parameter of something that is not the target
        if address && prefix.is_none() && !self.rows.iter().any(|r| self.cache.items[r.item].key.to_lowercase() == low) {
            if let Some((owner, id)) = low.rsplit_once('.') {
                if let Some(d) = def_of(owner, id).filter(|_| exists(s, owner)) {
                    self.extra.push(Item {
                        key: low.clone(),
                        text: param_name(d).into(),
                        path: owner.to_string(),
                        icon: "sliders",
                        sec: Sec::Parameters,
                        words: String::new(),
                        what: What::Param(owner.to_string(), d.id),
                    });
                }
            }
        }
        if let Some(c) = raw.strip_prefix('=') {
            self.rows.clear();
            if let Some(v) = parse_number(c, 0.0, "") {
                self.extra.push(Item {
                    key: "calc".into(),
                    text: format!("= {}", trim_num(v)),
                    path: tr("pal.calc").text.into(),
                    icon: "copy",
                    sec: Sec::Commands,
                    words: String::new(),
                    what: What::Calc(v),
                });
            }
        }
    }
    pub fn ui(&mut self, s: &mut Session, ui: &mut Ui) {
        let id = Id::new("palette");
        let Some(scope) = s.win.palette else {
            if self.was.take().is_some() {
                ui.close_popup(id);
            }
            return;
        };
        let pkey = "palette/recent";
        let recent: Vec<String> = ui.persist.get(pkey).unwrap_or("").split('\n').filter(|x| !x.is_empty()).map(str::to_string).collect();
        let field = Id::new("palette-input");
        if self.was != Some(scope) {
            self.was = Some(scope);
            self.query.clear();
            (self.hi, self.scroll, self.asked) = (0, 0.0, None);
            ui.close_popups();
            ui.open_popup_ex(id, Id::NONE, true);
            ui.set_focus(field, false);
            self.read_looks(s);
        } else if !ui.popup_open(id) {
            // pressed outside, or Esc
            s.win.palette = None;
            self.was = None;
            ui.set_focus(Id::NONE, false);
            return;
        }
        let lit = self.asked.as_ref().and_then(|_| self.at(self.hi)).map(|x| x.0.key.clone());
        let others = self.items(s, ui, scope);
        // keys that act on the list while the input has focus
        let keep = ui.input.peek_key().is_some_and(|k| k.key == Key::Enter && k.mods == Mods::CMD);
        let enter = ui.input.take(Mods::NONE, Key::Enter) || (keep && ui.input.take(Mods::CMD, Key::Enter));
        let (down, up) = (ui.input.take(Mods::NONE, Key::Down), ui.input.take(Mods::NONE, Key::Up));
        let esc = ui.input.take(Mods::NONE, Key::Escape);
        let asked = self.asked.as_ref() != Some(&self.query);
        if asked || others {
            self.search(s, ui, scope, &recent);
            self.asked = Some(self.query.clone());
        }
        let n = self.extra.len() + self.rows.len();
        // the project became another one behind the list: what was lit stays lit
        if others && !asked {
            self.hi = (0..n).find(|i| self.at(*i).map(|x| &x.0.key) == lit.as_ref()).unwrap_or(0);
        }
        if down && n > 0 {
            self.hi = (self.hi + 1) % n;
        }
        if up && n > 0 {
            self.hi = (self.hi + n - 1) % n;
        }
        self.hi = self.hi.min(n.saturating_sub(1));
        let screen = ui.screen();
        let w = 640f32.min(screen.w - 24.0);
        let heads = self.rows.iter().filter(|r| r.head).count();
        let content = n as f32 * ROW + heads as f32 * HEAD;
        // ten whole rows with the section heads among them (C-14)
        let first = self.rows.iter().take(10 - self.extra.len().min(10)).filter(|r| r.head).count();
        let list_h = if n == 0 { ROW } else { content.min(10.0 * ROW + first as f32 * HEAD) };
        let h = 44.0 + list_h + 8.0;
        let mut y = (screen.h * 0.18).round();
        if s.page == Page::Color {
            // the upper part of the picture stays visible (C-14)
            if let Some(d) = s.win.rect_of(PanelId::Inspector) {
                if d.y > h + 60.0 {
                    y = d.y - 12.0 - h;
                }
            }
        }
        let o = PopupOpts {
            anchor: rect(((screen.w - w) * 0.5).round(), y, 0.0, 0.0),
            side: Side::Over,
            align: 0.0,
            gap: 0.0,
            width: w,
            height: Some(h),
            pad: 0.0,
            radius: R10,
            still: false,
        };
        let mut chosen = enter.then_some(self.hi);
        ui.popup(id, &o, |ui| {
            let r = ui.area();
            let t = ui.theme;
            ui.push_scope_id(Id::new("palette-scope"), "palette");
            let mut b = r;
            let head = b.cut_t(44.0);
            ui.draw.icon(rect(head.x + 16.0, head.y, 16.0, head.h), "search", 16.0, t.text_3);
            let chip = match scope {
                Scope::Effects => tr("pal.effects").text,
                Scope::Timelines => tr("pal.timelines").text,
                Scope::All => tr("pal.all").text,
            };
            let cw = ui.draw.text.width(chip, T10.weight(500)).ceil() + 8.0;
            ui.badge(head.r() - 16.0 - cw, head.cy(), chip, None);
            let ir = rect(head.x + 44.0, head.y, head.w - 44.0 - 28.0 - cw, head.h);
            let opts = EditOpts {
                font: T15.weight(400),
                color: t.text_1,
                placeholder: tr("pal.placeholder").text,
                select_all: false,
                ..Default::default()
            };
            let before = self.query.clone();
            let (_, e) = ui.edit_box(field, ir, ir, &mut self.query, &opts);
            let q = self.query.clone();
            ui.node(field, "query", ir, Role::Field, tr("pal.placeholder").text, |nd| {
                nd.value(q);
            });
            if e.changed && before != self.query {
                (self.hi, self.scroll) = (0, 0.0);
                ui.relayout();
            }
            ui.draw.hline(head.x, head.b(), head.w, t.line_soft);
            let list = b.pad(4.0, 4.0, 4.0, 4.0);
            if n == 0 {
                let none = trf("pal.none", &[("q", self.query.trim())]);
                ui.draw.text_elided(list.top_strip(ROW), &none, T11, t.text_3, Align::Center, Elide::Middle);
                ui.node(Id::new("palette-none"), "none", list.top_strip(ROW), Role::Text, &none, |_| {});
            }
            if let Some(i) = self.list(s, ui, list, content, down || up) {
                chosen = Some(i);
            }
            ui.node(Id::new("palette-scope"), "", r, Role::Dialog, &ui.cmds.label("app.palette"), |nd| {
                nd.flag(Flags::MODAL, true);
            });
            ui.pop_scope();
        });
        self.preview(s, ui);
        let mut close = esc;
        if let Some(i) = chosen.filter(|i| *i < n) {
            match self.run(s, ui, i) {
                Ok(key) => {
                    if !key.is_empty() {
                        let mut r = recent;
                        r.retain(|x| *x != key);
                        r.insert(0, key);
                        r.truncate(8);
                        ui.persist.set(pkey, r.join("\n"));
                    }
                    if keep {
                        self.asked = None;
                    } else {
                        close = true;
                    }
                }
                Err(e) => {
                    ui.set_hint(&e);
                    s.toast(ui, Toast::new(ToastKind::Warn, e));
                }
            }
        }
        if close {
            s.win.palette = None;
            self.was = None;
            ui.close_popup(id);
            ui.set_focus(Id::NONE, false);
            ui.relayout();
        }
    }
    fn at(&self, i: usize) -> Option<(&Item, Option<&Row>)> {
        match self.extra.get(i) {
            Some(e) => Some((e, None)),
            None => self.rows.get(i - self.extra.len()).map(|r| (&self.cache.items[r.item], Some(r))),
        }
    }
    fn list(&mut self, s: &Session, ui: &mut Ui, list: Rect, content: f32, keyed: bool) -> Option<usize> {
        let t = ui.theme;
        let n = self.extra.len() + self.rows.len();
        let max = (content - list.h).max(0.0);
        let was = self.scroll;
        if ui.over(list) {
            if let Some(x) = ui.input.scroll {
                self.scroll -= x.delta.y;
            }
        }
        // positions, section titles included
        let mut ys = Vec::with_capacity(n);
        let mut y = 0.0;
        for i in 0..n {
            if self.at(i).and_then(|x| x.1).is_some_and(|r| r.head) {
                y += HEAD;
            }
            ys.push(y);
            y += ROW;
        }
        if keyed && n > 0 {
            let y = ys[self.hi];
            self.scroll = self.scroll.clamp((y + ROW - list.h).min(y), y);
        }
        self.scroll = self.scroll.clamp(0.0, max);
        if self.scroll != was {
            ui.moved();
        }
        // the list is never cut inside a row: the first row stands at the top, the last one only when it fits
        let top = |i: usize| ys[i] - if self.at(i).and_then(|x| x.1).is_some_and(|r| r.head) { HEAD } else { 0.0 };
        let from = (0..n).take_while(|i| top(*i) <= self.scroll + 0.5).last().unwrap_or(0);
        let shift = if n == 0 { 0.0 } else { top(from) };
        let mut out = None;
        let mut hi = self.hi;
        ui.draw.push_scroll_clip(list);
        for i in 0..n {
            let rr = rect(list.x, list.y + ys[i] - shift, list.w, ROW);
            if i < from || rr.b() > list.b() + 0.5 {
                continue;
            }
            let Some((it, row)) = self.at(i) else { continue };
            if row.is_some_and(|r| r.head) {
                let sec = if row.is_some_and(Row::recent) { Sec::Recent } else { it.sec };
                ui.draw.text_in(rect(rr.x + 12.0, rr.y - HEAD, rr.w - 24.0, HEAD), sec.name(), T10, t.text_3, Align::Left);
            }
            let rid = Id::new(("palette-row", i));
            let ro = ui.interact(rr, rid, Sense::CLICK);
            if ui.over(rr) && ui.input.delta != vec2(0.0, 0.0) {
                hi = i;
            }
            let on = self.hi == i;
            if on {
                ui.draw.rrect(rr, R3, t.bg_sel);
            }
            let reason = unavailable(s, ui, &it.what);
            let ink = |c| if reason.is_some() { t.promote_if(t.text_4, on) } else { t.promote_if(c, on) };
            if !it.icon.is_empty() {
                ui.draw.icon(rect(rr.x + 12.0, rr.y, 16.0, rr.h), it.icon, 16.0, ink(t.text_2));
            }
            let mut x = rect(rr.x + 40.0, rr.y, rr.w - 52.0, rr.h);
            let sc = if let What::Cmd(c) = it.what { ui.cmds.shortcut(c) } else { None };
            if let Some(k) = &sc {
                let w = ui.draw_shortcut(x, k);
                x.cut_r(w + 8.0);
            }
            // what it does over time
            if let What::Cmd(c) = it.what
                && let Some(v) = ui.cmds.curve(c)
            {
                let g = rect(x.r() - CURVE.0, x.cy() - CURVE.1 * 0.5, CURVE.0, CURVE.1);
                ui.draw_curve(g, &v, t.promote_if(t.text_3, on), on);
                x.cut_r(CURVE.0 + 8.0);
            }
            // the effect in words before Return
            let val = row.map_or("", |r| r.val.as_str());
            let text = match (val, offer::made(&it.what, val)) {
                ("", _) => it.text.clone(),
                (_, Some(words)) => format!("{} · {words}", it.text),
                (v, None) => trf("pal.value_for", &[("name", &it.text), ("v", v)]),
            };
            let tw = highlight(ui, x, &text, &self.query, ink(t.text_1));
            let note = match (&reason, &it.what) {
                (Some(r), _) => r.clone(),
                (_, What::Param(..)) if val.is_empty() => it.path.clone(),
                _ => it.path.clone(),
            };
            if !note.is_empty() {
                let mut p = x;
                p.cut_l((tw + 8.0).min(x.w));
                ui.draw.text_elided(p, &note, T11, ink(t.text_3), Align::Left, Elide::End);
            }
            let cmd = matches!(it.what, What::Cmd(_));
            let (key, addr) = (
                it.key.clone(),
                if matches!(it.what, What::Param(..) | What::Obj(_) | What::Setting(_)) { it.key.clone() } else { String::new() },
            );
            ui.node(rid, key.as_str(), rr, Role::MenuItem, &text, |nd| {
                nd.flag(Flags::SELECTED, on).flag(Flags::UNAVAILABLE, reason.is_some());
                nd.reason = reason.clone().unwrap_or_default();
                nd.shortcut = sc.map_or(String::new(), |s| s.label());
                nd.addr = addr;
                if cmd {
                    nd.command = key.clone();
                }
            });
            if ro.clicked {
                out = Some(i);
            }
        }
        ui.draw.pop_clip();
        if hi != self.hi {
            self.hi = hi;
            ui.relayout();
        }
        out
    }
    /// Looks, effects, transitions, titles and generators show on the target while they are lit, and move when they do something in time (G-81).
    fn preview(&self, s: &mut Session, ui: &mut Ui) {
        let Some((it, row)) = self.at(self.hi) else { return };
        if self.query.trim().is_empty() && s.win.palette == Some(Scope::All) || row.is_some() && unavailable(s, ui, &it.what).is_some() {
            return;
        }
        let (text, key, what) = (it.text.clone(), it.key.clone(), it.what.clone());
        let target = s.target_clips();
        let clips = Session::clip_args(&target);
        match what {
            What::Cmd(id) => s.hover_verb(ui, id),
            What::Title(p) => s.hover_preset(ui, None, &Obj::Preset(format!("title:{p}").into()), By::List),
            What::Generator(g) => s.hover_preset(ui, None, &Obj::Preset(format!("generator:{g}").into()), By::List),
            _ if target.is_empty() => {}
            What::Transition(id) => {
                let about = target.first().map(|c| About::Cut(c.id, crate::objects::Edge::Head));
                s.hover_choice(ui, &text, &key, "transition", transition(&clips, id), about)
            }
            What::Fx(id) if crate::objects::picture_fx(id) => s.hover_preset(ui, None, &Obj::Preset(format!("fx:{id}").into()), By::List),
            What::Look(id) => {
                let (tool, a) = crate::browser::apply::look(s, &id, &target.iter().map(|c| c.id).collect::<Vec<_>>());
                s.hover_preview(ui, &text, &key, tool, a)
            }
            _ => {}
        }
    }
    /// Runs an entry on the target; the key is remembered as recent.
    fn run(&mut self, s: &mut Session, ui: &mut Ui, i: usize) -> Result<String, String> {
        let Some((it, row)) = self.at(i) else { return Ok(String::new()) };
        let (text, what, key) = (it.text.clone(), it.what.clone(), it.key.clone());
        let val = row.map_or(String::new(), |r| r.val.clone());
        if let Some(r) = unavailable(s, ui, &what) {
            return Err(format!("{text} · {r}"));
        }
        let clips = Session::clip_args(&s.target_clips());
        let on = s.target_clips().first().map(|c| crate::objects::clip_name(c).to_string()).unwrap_or_default();
        match what {
            What::Cmd(id) => {
                if val.is_empty() {
                    // the palette must be gone before the command opens something itself
                    s.win.palette = None;
                    ui.close_popups();
                    ui.run(id);
                } else {
                    run_with(s, ui, id, &val)?;
                }
            }
            What::Param(addr, id) => set_param(s, ui, &addr, id, &val)?,
            What::Setting(id) => {
                if val.is_empty() {
                    crate::bars::show_setting(s, ui, id);
                } else {
                    let mut p = s.prefs.clone();
                    p.set(id, &json!(val))?;
                    s.set_prefs(p);
                }
            }
            What::Obj(o) => go_object(s, ui, &o),
            What::Fx(id) => {
                s.run(ui, "fx", json!({"op": "add", "clips": clips, "type": id, "label": put("fx:", &text, &on)}));
            }
            What::Transition(id) => {
                // the kind was chosen; length and place are the preferred ones
                let mut a = transition(&clips, id);
                a["label"] = json!(put("transition:", &text, &on));
                s.run(ui, "transition", a);
            }
            What::Title(p) => {
                s.run(ui, "title", json!({"op": "add", "text": text, "preset": p, "at": crate::verbs::cut::place_at(s), "label": put("title:", &text, "")}));
            }
            What::Generator(g) => {
                let source = if g == "adjustment" { json!({"kind": "adjustment", "name": text}) } else { json!({"kind": "generator", "generator": g, "name": text}) };
                s.run(ui, "place", json!({"source": source, "mode": "on_top", "at": crate::verbs::cut::place_at(s), "label": put("generator:", &text, "")}));
            }
            What::Look(l) => {
                let verb = crate::verbs::object::put(&crate::objects::Obj::Lut(l.as_str().into()));
                let (tool, mut a) = crate::browser::apply::look(s, &l, &s.target_clips().iter().map(|c| c.id).collect::<Vec<_>>());
                a["label"] = json!(format!("{verb} · {text} · {on}"));
                s.run(ui, tool, a);
            }
            What::Time(f) => {
                let r = s.rate();
                s.push_back();
                s.place_playhead(r.from_frame(f), false);
            }
            What::Calc(v) => ui.plat.set_clipboard_text(&trim_num(v)),
        }
        Ok(key)
    }
}
/// Why it cannot be used now.
fn unavailable(s: &Session, ui: &Ui, what: &What) -> Option<String> {
    match what {
        What::Fx(_) | What::Transition(_) | What::Generator(_) | What::Title(_) | What::Time(_) if s.page == Page::Photo => crate::photo_keys::why_not(s),
        What::Fx(k) | What::Transition(k) | What::Generator(k) if crate::plugs::why_not(k).is_some() => crate::plugs::why_not(k),
        What::Cmd(id) => ui.cmds.reason(id).map(str::to_string),
        What::Fx(_) | What::Look(_) | What::Transition(_) if s.target_clip().is_none() => Some(s.no_target().into()),
        _ => None,
    }
}
/// A transition of this kind at the beginning of clips.
fn transition(clips: &Value, id: &str) -> Value {
    let mut a = crate::browser::apply::preferred(false);
    for (k, v) in [("op", json!("set")), ("clips", clips.clone()), ("edge", json!("head")), ("type", json!(id))] {
        a[k] = v;
    }
    if let Some(m) = a.as_object_mut() {
        // the values belong to the preferred kind
        m.remove("values");
    }
    a
}
/// Sets a parameter of the target from text, or makes it the subject when there is none.
fn set_param(s: &mut Session, ui: &mut Ui, addr: &str, id: &'static str, val: &str) -> Result<(), String> {
    let d = def_of(addr, id).ok_or("no such parameter")?;
    if val.is_empty() {
        s.set_sub(Obj::Param(format!("{addr}.{id}").into()));
        crate::layout::show(ui, s.page, PanelId::Inspector);
        return Ok(());
    }
    let name = param_name(d);
    // (the number that the Inspector shows and commands take, G-52a)
    let said = pn_model::spoken::of_def(d);
    let (least, most) = (said.show32(d.min), said.show32(d.max));
    let range = || format!("{least} – {most} {}", d.unit);
    let bad = || trf("pal.bad_value", &[("name", name), ("range", &range())]);
    let v = val.trim().trim_end_matches(d.unit).trim().replace('−', "-");
    let x: Value = match d.ty {
        ParamType::Choice => {
            let c = d.choices.iter().find(|c| **c == v.to_lowercase() || choice_name(c).eq_ignore_ascii_case(&v));
            json!(c.ok_or_else(|| trf(
                "pal.bad_value",
                &[("name", name), ("range", &d.choices.iter().map(|c| choice_name(c)).collect::<Vec<_>>().join(", "))]
            ))?)
        }
        ParamType::Bool => json!(matches!(v.to_lowercase().as_str(), "on" | "true" | "1" | "开" | "yes")),
        ParamType::Str | ParamType::Color => json!(v),
        _ => {
            // "+=0.5" and "*=1.2" are relative
            let number = |x: &str| parse_number(x, 0.0, d.unit);
            let rel = [("+=", "add", 1.0), ("-=", "add", -1.0), ("*=", "mul", 1.0)]
                .iter()
                .find_map(|(p, k, m)| v.strip_prefix(p).and_then(number).map(|n| json!({*k: n * m})))
                .or_else(|| v.strip_prefix("/=").and_then(number).filter(|n| *n != 0.0).map(|n| json!({"mul": 1.0 / n})));
            match rel {
                Some(r) => r,
                None => {
                    let n: Vec<f64> =
                        v.split([',', ' ']).filter(|x| !x.is_empty()).map(number).collect::<Option<_>>().ok_or_else(bad)?;
                    if n.iter().any(|x| *x < least as f64 || *x > most as f64) {
                        return Err(bad());
                    }
                    if n.len() == 1 && d.ty.comps() > 1 {
                        // one number for a vector: all components, or the master of a wheel
                        let mut w = vec![n[0]; d.ty.comps()];
                        if d.ty == ParamType::Vec4 && ["lift", "gamma", "gain", "offset"].contains(&d.id) {
                            w = vec![d.def[0] as f64, d.def[1] as f64, d.def[2] as f64, n[0]];
                        }
                        json!(w)
                    } else if n.len() == 1 {
                        json!(n[0])
                    } else {
                        json!(n)
                    }
                }
            }
        }
    };
    // the same parameter of every target clip
    let targets: Vec<String> = match addr.strip_prefix("clip:") {
        Some(_) if s.target_clips().len() > 1 => s.target_clips().iter().map(|c| format!("clip:{}", c.id)).collect(),
        _ => vec![addr.to_string()],
    };
    let owner = owner_of(addr).map(|o| s.name(&o)).unwrap_or_default();
    s.try_run(ui, "param_set", json!({"targets": targets, "values": {id: x}, "at": "playhead", "label": format!("{name} · {owner}")}))
        .map_err(|e| format!("{e:#}"))?;
    s.set_sub(Obj::Param(format!("{addr}.{id}").into()));
    Ok(())
}
fn def_of(addr: &str, id: &str) -> Option<&'static ParamDef> {
    let t = match addr.split(':').next()? {
        "clip" => [schemas::clip_video(), schemas::clip_audio()],
        "node" => [schemas::node(), schemas::node()],
        "title" => [schemas::title(), schemas::title()],
        "track" => [schemas::track_audio(), schemas::title()],
        _ => return None,
    };
    t.into_iter().find_map(|s| s.defs.iter().find(|d| d.id == id))
}
/// Selects an object and brings it into view.
pub fn go_object(s: &mut Session, ui: &mut Ui, o: &Obj) {
    match o {
        Obj::Timeline(i) => {
            // an album is seen on the Photo page alone, and a film everywhere else (G-13)
            let album = s.f.p.seq(*i).is_some_and(|q| q.album);
            if album != (s.page == Page::Photo) {
                crate::verbs::view::go_page(s, ui, if album { Page::Photo } else { Page::Edit })
            }
            s.run(ui, "timeline", json!({"op": "activate", "timeline": format!("timeline:{i}")}));
        }
        Obj::Media(_) | Obj::Bin(_) | Obj::Still(_) => {
            s.click(o.clone(), None);
            crate::layout::show(ui, s.page, PanelId::Browser);
        }
        Obj::App | Obj::Project => {
            s.click(o.clone(), None);
            crate::layout::show(ui, s.page, PanelId::Inspector);
        }
        _ => s.click(o.clone(), None),
    }
}
fn short_meta(m: &pn_model::MediaItem) -> String {
    match m.info.video.first() {
        Some(v) if !m.info.is_still() => {
            pn_ui::i18n::digits(format!("{} × {} · {:.3}", v.width, v.height, v.rate.fps()).trim_end_matches('0').trim_end_matches('.').to_string())
        }
        Some(v) => format!("{} × {}", v.width, v.height),
        None => String::new(),
    }
}
/// Menu group of commands that only make sense with it (G-69).
fn command_group(id: &str) -> &'static str {
    let g = match id.split('.').next().unwrap_or("") {
        "window" if !["window.add", "window.fullscreen", "window.second"].contains(&id) => ("Add window", "添加窗口"),
        "keyframe"
            if matches!(
                id,
                "keyframe.linear" | "keyframe.hold" | "keyframe.easeIn" | "keyframe.easeOut" | "keyframe.easeBoth" | "keyframe.bezier" | "keyframe.spline" | "keyframe.path" | "keyframe.back"
                    | "keyframe.bounce" | "keyframe.elastic" | "keyframe.spring"
            ) =>
        {
            ("Interpolation", "插值")
        }
        _ => return "",
    };
    pick(g.0, g.1)
}
fn trim_num(v: f64) -> String {
    let s = format!("{v:.6}");
    pn_ui::i18n::digits(s.trim_end_matches('0').trim_end_matches('.').replace('-', "−"))
}
/// Text with the matching characters in semibold; returns its width.
fn highlight(ui: &mut Ui, r: Rect, s: &str, q: &str, c: Color) -> f32 {
    let q: Vec<char> = q.trim().trim_start_matches(['>', '@', '#', '/']).to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    if q.is_empty() || fuzzy(&q.iter().collect::<String>(), s).is_none() {
        return ui.draw.text_elided(r, s, T11, c, Align::Left, Elide::Middle).w;
    }
    let mut runs: Vec<(String, bool)> = vec![];
    let mut i = 0;
    for ch in s.chars() {
        let hit = i < q.len() && ch.to_lowercase().next() == Some(q[i]);
        i += hit as usize;
        match runs.last_mut() {
            Some((t, h)) if *h == hit => t.push(ch),
            _ => runs.push((ch.to_string(), hit)),
        }
    }
    let y = ui.draw.baseline(r.cy(), T11);
    let mut x = r.x;
    for (t, hit) in &runs {
        x += ui.draw.text(x, y, t, if *hit { T11.weight(600) } else { T11 }, c);
    }
    x - r.x
}
/// Opens the palette.
pub fn open(s: &mut Session, scope: Scope) {
    s.win.palette = Some(scope);
    s.win.pop = None;
}
#[allow(unused)]
fn _keep(_: Pop, _: Arc<()>) -> u64 {
    files::clock(0).len() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    fn score(q: &str, text: &str, words: &str) -> Option<i32> {
        found(q, text, words).map(|f| f.1)
    }
    #[test]
    fn names_are_found_in_every_way() {
        let w = known_by(&["Split", "分割"], &["cut.split"]);
        for q in ["split", "spl", "分割", "fenge", "fg", "cut.split"] {
            assert!(score(q, "分割", &w).is_some(), "{q}");
        }
        assert!(score("xyz", "分割", &w).is_none());
        // both readings of a character
        let e = find_words(&["Exposure", "曝光"]);
        for (q, n) in [("bg", INITIALS), ("pg", INITIALS), ("baoguang", 300)] {
            assert_eq!(score(q, "曝光", &e), Some(n), "{q}");
        }
        // one of two directions is no whole name, and more than a word of it
        let e = known_by(&["Enable / disable", "启用 / 停用"], &[]);
        for (q, c) in [("enable", Class::Direction), ("停用", Class::Direction), ("qiyong", Class::Direction), ("enable / disable", Class::Name), ("able", Class::Letters), ("dis", Class::Said), ("qy", Class::Initials), ("qy/ty", Class::Initials)] {
            assert_eq!(found(q, "启用 / 停用", &e).map(|f| f.0), Some(c), "{q}");
        }
        assert!(score("cz", "重置", &find_words(&["Reset", "重置"])) == Some(INITIALS));
        // the initials of its group are not its own
        assert!(score("bj", "分割", &known_by(&["Split", "分割"], &["编辑"])) == Some(64));
        // the exact name wins
        let o = find_words(&["Split all tracks", "全部轨道分割", "cut.splitAll"]);
        assert!(score("split", "Split", &w) > score("split", "Split all tracks", &o));
    }
    #[test]
    fn words_in_any_order_and_addresses() {
        let page = find_words(&["Color page", "调色页", "page.color"]);
        let boost = find_words(&["Color boost", "色彩增强", "color_boost"]);
        assert!(score("color page", "Color", &page) > score("color page", "Color boost", &boost));
        assert!(score("page color", "Color", &page).is_some());
        assert!(is_address("clip:52.opacity") && is_address("track:a1.volume") && !is_address("00:00:01:00") && !is_address("1:2"));
        assert_eq!(def_of("clip:52", "opacity").map(|d| d.id), Some("opacity"));
        assert!(def_of("clip:52", "nonsense").is_none());
    }
    #[test]
    fn values_behind_names() {
        assert!(split_value("增益 1.2").contains(&("增益", "1.2")));
        assert!(split_value("增益1.2").contains(&("增益", "1.2")));
        assert!(split_value("speed 50%").contains(&("speed", "50%")));
        assert!(split_value("marker green \"fix flare\"").contains(&("marker", "green \"fix flare\"")));
        assert_eq!(words_of_marker("green \"fix flare\""), (Some("green"), "fix flare".into()));
        assert_eq!(words_of_marker("fix flare"), (None, "fix flare".into()));
    }
}
