//! Assemble panel: a cut proposed by rule, read shot by shot with its reasons, and made as ordinary clips in one step. The rules, the plans and the
//! judging are the command `assemble`; here is what is asked of it and what it answers.
use crate::objects::Obj;
use crate::session::Session;
use crate::tasks::{Task, TaskState};
use parking_lot::Mutex;
use pn_base::{Time, rect};
use pn_commands::Ctx;
use pn_engine::thumbs::Prio;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("assemble.kind", "What", "类型"),
    ("assemble.montage", "Montage to music", "音乐混剪"),
    ("assemble.rough", "Rough cut from speech", "口播粗剪"),
    ("assemble.highlights", "Highlights", "精华"),
    ("assemble.music", "Music", "音乐"),
    ("assemble.no_music", "Even pulse", "均匀节拍"),
    ("assemble.length", "Length", "时长"),
    ("assemble.pace", "Pace", "节奏"),
    ("assemble.calm", "Calm", "舒缓"),
    ("assemble.even", "As the music", "随音乐"),
    ("assemble.quick", "Quick", "紧凑"),
    ("assemble.preview", "Propose", "生成方案"),
    ("assemble.again", "Another one", "换一版"),
    ("assemble.make", "Make timeline", "生成时间线"),
    ("assemble.judge", "Judge timeline", "评判时间线"),
    ("assemble.selected", "{n} selected", "已选 {n} 项"),
    ("assemble.all", "All footage", "全部素材"),
    ("assemble.footage", "Footage", "素材"),
    ("assemble.photos", "Photos", "照片"),
    ("assemble.empty", "A proposed cut shows here, with the reason for every shot", "方案会显示在这里，每个镜头附理由"),
    ("assemble.hint", "Hover a shot for its reasons · press to see another choice in its place", "悬停查看理由 · 按下换成备选镜头"),
    ("assemble.score", "{n} of 100", "{n} 分"),
    ("assemble.made", "Timeline made · every shot has its reasons in its note", "已生成时间线 · 每个镜头的备注中有理由"),
    ("assemble.cuts", "{n} shots, {s} s", "{n} 个镜头，{s} 秒"),
    ("assemble.other", "Alternative {i} of {n}", "备选 {i} / {n}"),
    ("assemble.faces", "Who is covered", "打码对象"),
    ("assemble.faces_hint", "Press a row to leave it visible", "按下某行，让它保持可见"),
    ("assemble.faces_all_hint", "Press to leave every picture below visible that you have looked at; scroll to the others", "按下让下方已看过的画面都保持可见；其余请滚动查看"),
    ("assemble.entry_time", "{name}, {i} of {n}", "{name}，第 {i} 次，共 {n} 次"),
    ("assemble.some_visible", "{i} of {n} stay visible", "{i} / {n} 保持可见"),
    ("assemble.may_be", "Perhaps {who} too: press it as well if its picture shows the same person", "可能也是{who}：若画面中是同一人，请一并按下"),
    ("assemble.no_picture", "It has no picture here, so it is covered: choose fewer clips to see it", "此处没有它的画面，因此会打码：少选一些片段即可看到"),
    ("assemble.faces_none", "Nothing was found. Detectors miss some: look at the footage yourself", "没有找到。检测会有遗漏：请自行查看素材"),
    ("assemble.kind_faces", "Faces", "人脸"),
    ("assemble.kind_plates", "Plates", "车牌"),
    ("assemble.kind_screens", "Screens", "屏幕"),
    ("assemble.entry_person", "Person {n}", "人物 {n}"),
    ("assemble.entry_plate", "Plate {n}", "车牌 {n}"),
    ("assemble.entry_screen", "Screen {n}", "屏幕 {n}"),
    ("assemble.entry_maybe", "Perhaps a screen {n}", "可能是屏幕 {n}"),
    ("assemble.maybe_hint", "Flat, and shows something: a screen without a dark frame, paper, a poster or a sign. It stays visible unless you click it", "平面且有内容：无深色边框的屏幕、纸张、海报或招牌。点按前保持可见"),
    ("assemble.one_kind", "One kind at least is looked for", "至少查找一种"),
    ("assemble.cover", "Cover {n}", "打码 {n} 项"),
    ("assemble.covered", "Covered · look at every picture before you deliver", "已打码 · 交付前请逐一查看"),
    ("assemble.covered_some", "Covered · nobody looked at {names}", "已打码 · 未查看 {names}"),
    ("assemble.checking", "Covered. Every finished picture is looked at now", "已打码，正在逐帧检查成片"),
    ("assemble.not_looked", "Not looked at: {name} · {why}", "未查看：{name} · {why}"),
    ("assemble.why_sound", "sound", "声音"),
    ("assemble.why_title", "a title", "字幕标题"),
    ("assemble.why_made", "a generated picture", "生成的画面"),
    ("assemble.why_below", "an adjustment clip changes what is below it", "调整片段只改变其下方画面"),
    ("assemble.why_away", "its media is offline", "媒体离线"),
    ("assemble.why_broken", "its pictures cannot be read", "画面无法读取"),
    ("assemble.why_second", "an effect draws another picture over it", "有效果叠加了另一画面"),
    ("assemble.no_face", "Somebody whose face was not found: {name}", "有人但未找到面部：{name}"),
    ("assemble.too_small", "Faces below {n} % of the height of the picture may be missed: look at wide shots yourself", "小于画面高度 {n}% 的人脸可能漏检：请自行查看远景"),
    ("assemble.too_small_others", "Plates narrower than {n} % of the picture and screens below {m} % may be missed too", "窄于画面宽度 {n}% 的车牌和小于 {m}% 的屏幕也可能漏检"),
    ("assemble.more_lines", "{n} more", "另有 {n} 条"),
    ("assemble.once", "Perhaps a face: it was seen in one picture", "可能是人脸：仅在一帧中出现"),
    ("assemble.still", "Still seen in the finished pictures: {n}", "成片中仍可见 {n} 人"),
    ("assemble.still_none", "Nobody else is seen in the finished pictures", "成片中未见其他人"),
    ("assemble.still_one", "Still seen", "仍可见"),
    ("assemble.still_hint", "Press to go there. Find looks again, also at who is seen here", "按下前往该处。重新查找可再次检测"),
    ("assemble.find_again", "Find again", "重新查找"),
    ("assemble.check_again", "Check again", "重新检查"),
    ("assemble.changed_since", "Changed since it was looked at", "检查之后有改动"),
    ("assemble.changed_meanwhile", "Changed while it was looked at: it is looked at again", "检查期间有改动，将重新检查"),
    ("assemble.still_open", "Nobody else is seen, but not all could be judged", "未见其他人，但有画面无法判断"),
    ("assemble.check_stopped", "The finished pictures were not all looked at", "成片未检查完"),
    ("assemble.part_seen", "Part of a face is seen", "可见部分人脸"),
    ("assemble.plate_seen", "A number plate can be read: {text}", "仍可读出车牌：{text}"),
    ("assemble.screen_seen", "A screen is seen", "仍可见屏幕"),
    ("assemble.open_no_face", "Somebody, and no face was found", "有人，但未找到面部"),
    ("assemble.open_writing", "Writing is seen", "可见文字"),
    ("assemble.open_screen", "Something flat shows something", "有平面显示内容"),
    ("assemble.open_plate", "Perhaps a number plate", "可能是车牌"),
    ("assemble.open_lost", "Something was not recognised here and may not be covered", "此处未能辨认，可能未遮住"),
    ("assemble.visible", "stays visible", "保持可见"),
    ("assemble.covers", "is covered", "将打码"),
    ("assemble.back", "Back", "返回"),
];
const SECS: [f64; 7] = [15.0, 30.0, 45.0, 60.0, 90.0, 120.0, 180.0];
const PACE: [f64; 3] = [0.6, 1.0, 1.6];

enum Said {
    /// Answer of a dry run, and the whole plan.
    Plan(Value, Value),
    Made,
    Judged(Value),
    /// People found, nothing changed yet, and the pictures of them (`pn_commands::tools::review_tile`).
    Review(Value, Vec<Vec<u8>>),
    Covered(Value),
    /// The finished pictures were looked at: the answer of the check, pictures of everybody whose face is seen, and the film that it looked at.
    Checked(Value, Vec<Vec<u8>>, pn_model::ProjectRef),
    /// The check did not come to its end.
    Unchecked,
    Failed(String),
}
pub struct Assemble {
    kind: usize,
    /// Media id, 0 = none.
    music: u64,
    /// It was chosen by hand: until then it is the only one that there is.
    chosen: bool,
    /// The photos of the project as well, where nothing is selected.
    photos: bool,
    secs: usize,
    pace: usize,
    seed: i64,
    plan: Option<(Value, Value)>,
    /// Alternatives chosen by hand: cut (from 0) -> number (from 1).
    swaps: std::collections::BTreeMap<usize, usize>,
    judged: Option<Value>,
    /// Faces that were found, with their pictures as they came and as they are drawn; and each time that one is seen that stays visible, by its name ("person:1.2").
    review: Option<Arc<Value>>,
    pictures: Vec<Vec<u8>>,
    drawn: std::collections::BTreeMap<usize, pn_gpu::Tex>,
    visible: std::collections::BTreeSet<String>,
    /// Those whose picture was on the screen: nobody else is left visible.
    looked: std::collections::BTreeSet<String>,
    /// The clips that were looked at last.
    clips: Vec<Value>,
    /// Changes of the film that were seen when Cover was pressed.
    began: u64,
    /// After Cover: what the finished pictures show (None while they are looked at, or where they were not), beside what the review said that nobody looked at.
    after: Option<After>,
    /// What is looked for: faces, plates, screens.
    kinds: [bool; 3],
    task: Option<Task>,
    said: Arc<Mutex<Vec<Said>>>,
}
/// Looks at the finished pictures, and says how that ended.
fn checked(app: &pn_commands::App, c: &Ctx, look: Value, say: &dyn Fn(Said)) {
    // (it is told of the film with which it begins: that can be edited while it goes on)
    let of = app.project();
    match app.call(c, "privacy", look) {
        Ok(o) => say(Said::Checked(o.json, o.images.into_iter().map(|i| i.bytes).collect(), of)),
        Err(e) => {
            say(Said::Unchecked);
            if !(c.cancelled)() {
                say(Said::Failed(format!("{e:#}")))
            }
        }
    }
}
/// What is left to say after Cover.
struct After {
    /// The review that was covered by, for what nobody looked at.
    review: Arc<Value>,
    seen: Option<Arc<Value>>,
    stopped: bool,
    /// What was asked of the check.
    asked: Value,
    /// The timeline whose pictures it was told of.
    of: Option<pn_model::SequenceRef>,
    /// Changes of the film that were seen before the look began (`covers::Covers::changes`).
    began: u64,
    /// The film was changed while it was looked at: it is looked at once more, when it has been left alone for a moment.
    again: Option<(u64, std::time::Instant)>,
}
/// So long nothing is changed before the film is looked at again by itself.
const CALM: f32 = 1.5;
impl After {
    /// What it was told of is not what is there now: the clips that were looked at, or what lies with them in the picture.
    fn old(&self, now: Option<&pn_model::SequenceRef>) -> bool {
        let Some(was) = self.of.as_ref().filter(|_| self.seen.is_some()) else { return false };
        let Some(now) = now.filter(|n| n.id == was.id) else { return false };
        if Arc::ptr_eq(was, now) {
            return false;
        }
        let same = was.video.len() == now.video.len() && was.video.iter().zip(&now.video).all(|(a, b)| Arc::ptr_eq(a, b) || a == b);
        !same || (was.width, was.height, was.rate) != (now.width, now.height, now.rate) || was.sizing != now.sizing || was.grade != now.grade || was.fx != now.fx || was.scaling != now.scaling
    }
}
/// A place to look at, for a person: what it is, a picture of it where there is one, and where to go.
struct There {
    text: String,
    warn: bool,
    picture: Option<(usize, usize)>,
    clip: Option<u64>,
    at: Option<f64>,
    to: Option<f64>,
    time: String,
}
impl Default for Assemble {
    fn default() -> Self {
        Assemble { kind: 0, music: 0, chosen: false, photos: false, secs: 2, pace: 1, seed: 1, plan: None, swaps: Default::default(), judged: None, review: None, pictures: vec![], drawn: Default::default(), visible: Default::default(), clips: vec![], began: 0, after: None, looked: Default::default(), kinds: [true, false, false], task: None, said: Arc::default() }
    }
}
/// Kinds that can be covered, and what their entries are called.
const KINDS: [((&str, &str), (&str, &str)); 3] = [
    (("faces", "assemble.kind_faces"), ("person:", "assemble.entry_person")),
    (("plates", "assemble.kind_plates"), ("plate:", "assemble.entry_plate")),
    (("screens", "assemble.kind_screens"), ("screen:", "assemble.entry_screen")),
];
/// What may be a screen: it stays visible until it is clicked.
const MAYBE: (&str, &str) = ("maybe:", "assemble.entry_maybe");
/// Each time that an entry is seen, by its name.
fn times(e: &Value) -> Vec<String> {
    let entry = e["entry"].as_str().unwrap_or("");
    e["seen"].as_array().into_iter().flatten().map(|x| x["name"].as_str().unwrap_or(entry).to_string()).collect()
}
/// "person:1" as it is called.
fn called(entry: &str) -> String {
    let of = KINDS.iter().map(|k| k.1).chain([MAYBE]).find_map(|k| Some((entry.strip_prefix(k.0)?, k.1)));
    of.map_or_else(|| entry.to_string(), |(n, key)| trf(key, &[("n", n)]))
}
/// "clip:5", and the time of an answer.
fn clip_in(v: &Value) -> Option<u64> {
    v.as_str()?.strip_prefix("clip:")?.parse().ok()
}
fn span(x: &Value) -> String {
    let tc = |k: &str| x[k]["tc"].as_str().unwrap_or("").to_string();
    if x["at"].is_object() { tc("at") } else if tc("from") == tc("to") { tc("from") } else { format!("{}–{}", tc("from"), tc("to")) }
}
impl There {
    fn of(text: String, warn: bool, x: &Value) -> There {
        let at = [&x["from"]["s"], &x["at"]["s"]].into_iter().find_map(Value::as_f64);
        let picture = x["picture"][0].as_u64().zip(x["picture"][1].as_u64()).map(|p| (p.0 as usize - 1, p.1 as usize - 1));
        There { text, warn, picture, clip: clip_in(&x["clip"]), at, to: x["to"]["s"].as_f64().or(at), time: span(x) }
    }
    /// The playhead is there, and the clip is the one that is chosen.
    fn go(&self, s: &mut Session) {
        let Some(c) = self.clip.and_then(|c| s.seq()?.clip(c).cloned()) else { return };
        s.sel.set(vec![Obj::Clip(c.id)]);
        s.push_back();
        s.place_playhead(self.at.map_or(c.start, Time::from_secs), false)
    }
}
/// What a review says that nobody looked at: clips, and people of whom no face was found.
fn not_looked(r: &Value) -> Vec<There> {
    let list = |k: &str| r[k].as_array().cloned().unwrap_or_default();
    let clip = |x: &Value| {
        let why = tr(match x["is"].as_str().unwrap_or("") {
            "sound" => "assemble.why_sound",
            "title" => "assemble.why_title",
            "made" => "assemble.why_made",
            "below" => "assemble.why_below",
            "away" => "assemble.why_away",
            "second" => "assemble.why_second",
            _ => "assemble.why_broken",
        });
        There::of(trf("assemble.not_looked", &[("name", x["name"].as_str().unwrap_or("")), ("why", why.text)]), true, x)
    };
    let nobody = |x: &Value| There::of(trf("assemble.no_face", &[("name", x["name"].as_str().unwrap_or(""))]), true, x);
    list("not_looked_at").iter().map(clip).chain(list("no_face_found").iter().map(nobody)).collect()
}
/// What the finished pictures still show, and what nobody can say about them. `review`: what is told by that already.
fn still_there(o: &Value, review: &Value) -> Vec<There> {
    let list = |k: &str| o[k].as_array().cloned().unwrap_or_default();
    let mut v: Vec<There> = list("visible").iter().filter(|x| x["left_visible"].is_null()).map(|x| There::of(tr("assemble.still_one").text.into(), true, x)).collect();
    // (picture by picture: one row for each clip and second)
    let mut last: Option<(String, f64)> = None;
    let mut each = |x: &Value, text: String, v: &mut Vec<There>| {
        let here = (format!("{text}{}", x["clip"]), x["at"]["s"].as_f64().unwrap_or(0.0));
        if !last.as_ref().is_some_and(|l| l.0 == here.0 && (here.1 - l.1).abs() < 1.0) {
            v.push(There::of(text, true, x))
        }
        last = Some(here)
    };
    list("faces").iter().filter(|x| !x["part"].is_null()).for_each(|x| each(x, tr("assemble.part_seen").text.into(), &mut v));
    list("plates").iter().for_each(|x| each(x, trf("assemble.plate_seen", &[("text", x["text"].as_str().unwrap_or(""))]), &mut v));
    list("screens").iter().for_each(|x| each(x, tr("assemble.screen_seen").text.into(), &mut v));
    v.extend(list("not_judged").iter().map(|x| {
        let key = match x["is"].as_str().unwrap_or("") {
            "no_face" => "assemble.open_no_face",
            "writing" => "assemble.open_writing",
            "perhaps_a_screen" => "assemble.open_screen",
            "perhaps_a_plate" => "assemble.open_plate",
            _ => "assemble.open_lost",
        };
        There::of(tr(key).text.into(), false, x)
    }));
    // (a clip that could be looked at before and cannot any more)
    let known: Vec<Option<u64>> = not_looked(review).iter().map(|x| x.clip).collect();
    v.extend(not_looked(o).into_iter().filter(|x| !known.contains(&x.clip)));
    v
}
fn media_of(s: &Session) -> Vec<u64> {
    let sel = s.sel.iter().filter_map(|o| if let Obj::Media(i) = o { Some(*i) } else { None });
    sel.filter(|i| s.f.p.media.get(i).is_some_and(|m| m.info.has_video())).collect()
}
/// There are photos beside what moves.
fn photos_too(s: &Session) -> bool {
    let has = |still: bool| s.f.p.media.values().any(|m| m.info.has_video() && m.info.is_still() == still);
    has(true) && has(false)
}
/// The photos that are chosen, or all of the album where that is one, become a film, which is on the Edit page as soon as it is made.
pub fn of_photos(s: &mut Session, ui: &mut Ui) {
    let Some(q) = s.seq().filter(|q| q.album).cloned() else { return };
    let chosen = crate::photo_grid::meant(s);
    let v: Vec<pn_model::ClipRef> = if chosen.len() > 1 { chosen } else { q.video.iter().flat_map(|t| &t.clips).filter(|c| c.enabled).cloned().collect() };
    let mut seen = std::collections::HashSet::new();
    let ids: Vec<String> = v.iter().filter(|c| s.f.p.media.get(&c.media).is_some_and(|m| m.info.is_still()) && seen.insert(c.media)).map(|c| format!("media:{}", c.media)).collect();
    if ids.is_empty() {
        return;
    }
    let name = ui.cmds.label("photo.film").to_string();
    // (all of them: they were chosen)
    let secs = (ids.len() as f64 * 3.0).clamp(4.0, 1800.0);
    let a = json!({"op": "montage", "ids": ids, "secs": secs, "shortest": 1.2, "longest": 5.0, "order": "recorded", "flawed": true, "repeat": true, "dissolve": 0.6, "images": false, "name": q.name, "label": name});
    let (app, here) = (s.app.clone(), s.app.here());
    ui.run("page.edit");
    s.tasks.spawn_told(&name, "film", ui.waker(), move |t| {
        let told = |f: f64, what: &str| t.progress(f as f32, what);
        let ctx = Ctx { progress: &told, cancelled: &|| t.cancelled(), actor: "person" };
        let o = app.for_project(&here, || app.call(&ctx, "assemble", a))?.json;
        let n = o["cuts"].as_array().map_or(0, Vec::len);
        t.progress(1.0, &trf("assemble.cuts", &[("n", &n.to_string()), ("s", &num!("{:.1}", o["secs"].as_f64().unwrap_or(0.0)))]));
        Ok(())
    });
}
impl Assemble {
    /// What the buttons ask for.
    pub fn args(&self, s: &Session, dry: bool) -> Value {
        let op = ["montage", "rough_cut", "highlights"][self.kind.min(2)];
        let mut a = json!({"op": op, "seed": self.seed, "dry_run": dry, "images": false, "secs": SECS[self.secs.min(SECS.len() - 1)]});
        let ids = media_of(s);
        if !ids.is_empty() {
            a["ids"] = json!(ids.iter().map(|i| format!("media:{i}")).collect::<Vec<_>>());
        }
        if self.kind < 2 && self.music != 0 && s.f.p.media.contains_key(&self.music) {
            a["music"] = json!(format!("media:{}", self.music));
        } else if self.kind == 0 {
            a["music"] = json!("none")
        }
        if self.kind < 2 && ids.is_empty() && self.photos && photos_too(s) {
            a["photos"] = json!(true)
        }
        if self.kind == 0 {
            a["pace"] = json!(PACE[self.pace.min(2)]);
        }
        a
    }
    /// Shots of the proposal that is shown.
    pub fn cuts(&self) -> Vec<Value> {
        self.plan.as_ref().and_then(|p| p.1["cuts"].as_array().cloned()).unwrap_or_default()
    }
    pub fn judgement(&self) -> Option<Value> {
        self.judged.clone()
    }
    /// Alternative `k` (from 1; 0 = what was chosen by rule) in place of a shot (from 0).
    pub fn swap(&mut self, cut: usize, k: usize) {
        if k == 0 {
            self.swaps.remove(&cut);
        } else {
            self.swaps.insert(cut, k);
        }
    }
    fn busy(&self) -> bool {
        self.task.as_ref().is_some_and(|t| t.state() == TaskState::Running)
    }
    fn start(&mut self, ui: &mut Ui, s: &Session, name: &str, f: impl FnOnce(&pn_commands::App, &Ctx) -> pn_base::Result<Said> + Send + 'static) {
        if self.busy() {
            return;
        }
        let (app, said, here) = (s.app.clone(), self.said.clone(), s.app.here());
        self.task = Some(s.tasks.spawn(name, "film", ui.waker(), move |t| {
            let c = Ctx { actor: "person", progress: &|p, n| t.progress(p as f32, n), cancelled: &|| t.cancelled() };
            match app.for_project(&here, || f(&app, &c)) {
                Ok(x) => said.lock().push(x),
                Err(_) if t.cancelled() => {}
                Err(e) => said.lock().push(Said::Failed(format!("{e:#}"))),
            }
            Ok(())
        }));
    }
    pub fn propose(&mut self, ui: &mut Ui, s: &Session) {
        let a = self.args(s, true);
        self.start(ui, s, tr("assemble.preview").text, move |app, c| {
            let o = app.call(c, "assemble", a)?.json;
            let full = app.call(c, "assemble", json!({"op": "plan", "plan": o["plan"]}))?.json;
            Ok(Said::Plan(o, full["full"].clone()))
        });
    }
    pub fn make(&mut self, ui: &mut Ui, s: &Session) {
        let Some((o, _)) = &self.plan else { return };
        let swap: Vec<Value> = self.swaps.iter().map(|(c, t)| json!({"cut": c + 1, "to": t})).collect();
        let a = json!({"op": "apply", "plan": o["plan"], "swap": swap, "label": tr("assemble.make").text});
        self.start(ui, s, tr("assemble.make").text, move |app, c| app.call(c, "assemble", a).map(|_| Said::Made));
    }
    pub fn judge(&mut self, ui: &mut Ui, s: &Session) {
        self.start(ui, s, tr("assemble.judge").text, |app, c| app.call(c, "assemble", json!({"op": "judge"})).map(|o| Said::Judged(o.json)));
    }
    /// Looks for faces, plates and screens, as was chosen, in the target clips; what is covered is decided in the list.
    pub fn find_faces(&mut self, ui: &mut Ui, s: &Session) {
        let clips: Vec<Value> = s.target_clips().into_iter().filter(|c| s.is_video(c.id)).map(|c| json!(format!("clip:{}", c.id))).collect();
        self.find_in(ui, s, clips)
    }
    fn find_in(&mut self, ui: &mut Ui, s: &Session, clips: Vec<Value>) {
        let kinds: Vec<&str> = KINDS.iter().zip(self.kinds).filter(|k| k.1).map(|k| k.0.0.0).collect();
        if !clips.is_empty() && !kinds.is_empty() {
            // (the look at the finished pictures gives way: it takes long, and what is found now takes the place of what it would say)
            if self.busy()
                && let Some(a) = self.after.as_mut().filter(|a| a.seen.is_none() && !a.stopped)
                && let Some(t) = self.task.take()
            {
                t.cancel();
                (a.stopped, a.again) = (true, None);
            }
            if self.busy() {
                return;
            }
            self.clips = clips.clone();
            let a = json!({"op": "find", "clips": clips, "kinds": kinds});
            self.start(ui, s, tr("assemble.faces").text, move |app, c| app.call(c, "privacy", a).map(|o| Said::Review(o.json, o.images.into_iter().map(|i| i.bytes).collect())));
        }
    }
    /// Covers, and then looks at every finished picture: who is still seen there is shown, and where.
    pub fn cover(&mut self, ui: &mut Ui, s: &Session) {
        let Some(r) = self.review.clone().filter(|_| !self.busy()) else { return };
        // (by name: what may be a screen is covered when it is named; and what stays visible is said, so that a cover that was there goes)
        let all: Vec<String> = self.entries().iter().flat_map(times).collect();
        let (out, only): (Vec<String>, Vec<String>) = all.into_iter().partition(|e| self.visible.contains(e));
        let kinds: Vec<&str> = KINDS.iter().zip(self.kinds).filter(|k| k.1).map(|k| k.0.0.0).collect();
        let look = json!({"op": "check", "clips": self.clips, "kinds": kinds, "review": r["review"], "exclude": out});
        let a = json!({"op": "apply", "review": r["review"], "only": only, "exclude": out, "label": tr("assemble.faces").text});
        self.began = s.win.covers.changes;
        let (app, said, here) = (s.app.clone(), self.said.clone(), s.app.here());
        self.task = Some(s.tasks.spawn(tr("assemble.faces").text, "film", ui.waker(), move |t| {
            let c = Ctx { actor: "person", progress: &|p, n| t.progress(p as f32, n), cancelled: &|| t.cancelled() };
            let say = |x: Said| said.lock().push(x);
            if let Err(e) = app.for_project(&here, || app.call(&c, "privacy", a)) {
                if !t.cancelled() {
                    say(Said::Failed(format!("{e:#}")))
                }
                return Ok(());
            }
            say(Said::Covered(look.clone()));
            t.progress(0.0, "");
            app.for_project(&here, || checked(&app, &c, look, &say));
            Ok(())
        }));
    }
    /// The same look at the finished pictures once more.
    fn check_again(&mut self, ui: &mut Ui, s: &Session) {
        let Some(look) = self.after.as_mut().filter(|_| !self.task.as_ref().is_some_and(|t| t.state() == TaskState::Running)).map(|a| { (a.seen, a.stopped, a.again, a.began) = (None, false, None, s.win.covers.changes); a.asked.clone() }) else { return };
        let (app, said, here) = (s.app.clone(), self.said.clone(), s.app.here());
        self.task = Some(s.tasks.spawn(tr("assemble.faces").text, "film", ui.waker(), move |t| {
            let c = Ctx { actor: "person", progress: &|p, n| t.progress(p as f32, n), cancelled: &|| t.cancelled() };
            app.for_project(&here, || checked(&app, &c, look, &|x| said.lock().push(x)));
            Ok(())
        }));
    }
    /// Who is still seen after Cover, and what nobody could judge or looked at: what it says. None: nothing was covered, or the pictures are still looked at.
    pub fn left(&self) -> Option<Vec<String>> {
        let a = self.after.as_ref()?;
        let seen = a.seen.as_ref()?;
        Some(still_there(seen, &a.review).into_iter().chain(not_looked(&a.review)).map(|x| x.text).collect())
    }
    fn entries(&self) -> &[Value] {
        self.review.as_ref().and_then(|r| r["entries"].as_array()).map_or(&[], |v| v)
    }
    /// What was found.
    pub fn found(&self) -> Vec<String> {
        self.entries().iter().filter_map(|e| e["entry"].as_str().map(str::to_string)).collect()
    }
    /// What stays visible of it: each time that it is seen, by its name.
    pub fn visible(&self) -> &std::collections::BTreeSet<String> {
        &self.visible
    }
    /// What its work ended with: in every pass of the window, also where the panel is closed or another page is open.
    pub(crate) fn heard(&mut self, ui: &mut Ui, s: &mut Session) {
        // (as soon as nobody goes on changing it: a look takes long)
        if let Some((n, since)) = self.after.as_ref().and_then(|a| a.again)
            && !self.busy()
        {
            let now = s.win.covers.changes;
            let calm = since.elapsed().as_secs_f32();
            if now != n || ui.input.any_down() {
                if let Some(a) = &mut self.after {
                    a.again = Some((now, std::time::Instant::now()))
                }
                ui.repaint_after(CALM)
            } else if calm < CALM {
                ui.repaint_after(CALM - calm + 0.01)
            } else {
                self.check_again(ui, s)
            }
        }
        let said: Vec<Said> = std::mem::take(&mut *self.said.lock());
        for x in said {
            match x {
                Said::Plan(o, full) => {
                    self.plan = Some((o, full));
                    self.swaps.clear();
                    self.judged = None;
                }
                Said::Judged(o) => self.judged = Some(o),
                Said::Made => {
                    s.renew();
                    s.toast(ui, Toast::new(ToastKind::Ok, tr("assemble.made").text));
                }
                Said::Review(o, pictures) => {
                    self.after = None;
                    self.review = Some(Arc::new(o));
                    self.pictures = pictures;
                    self.drawn.clear();
                    self.looked.clear();
                    self.visible = self.found().into_iter().filter(|e| e.starts_with(MAYBE.0)).collect();
                }
                Said::Covered(asked) => {
                    s.renew();
                    (self.pictures, self.drawn) = Default::default();
                    let Some(review) = self.review.take() else { continue };
                    // (covered is what was looked at)
                    let mut names: Vec<&str> = review["not_looked_at"].as_array().into_iter().flatten().filter_map(|x| x["name"].as_str()).collect();
                    names.dedup();
                    // (that all is well is said when every picture was looked at)
                    match names.is_empty() {
                        true => s.toast(ui, Toast::new(ToastKind::Info, tr("assemble.checking").text)),
                        false => s.toast(ui, Toast::new(ToastKind::Info, trf("assemble.covered_some", &[("names", &names.join(", "))]))),
                    }
                    self.after = Some(After { review, seen: None, stopped: false, asked, of: None, began: self.began, again: None });
                }
                Said::Checked(o, pictures, of) => {
                    let Some(a) = &mut self.after else { continue };
                    self.pictures = pictures;
                    self.drawn.clear();
                    let rows = still_there(&o, &a.review);
                    let (n, open) = (rows.iter().filter(|x| x.warn).count(), rows.iter().filter(|x| !x.warn).count());
                    // each clip in which there is something to look at has a mark until somebody did
                    let mut marks: std::collections::BTreeMap<u64, Vec<(f64, f64)>> = Default::default();
                    rows.iter().filter_map(|x| Some((x.clip?, x.at?, x.to?))).for_each(|(c, a, b)| marks.entry(c).or_default().push((a, b)));
                    let clips: Vec<u64> = a.asked["clips"].as_array().into_iter().flatten().filter_map(clip_in).collect();
                    s.win.covers.looked_at(&clips, marks, a.began, &of);
                    let away = a.review["not_looked_at"].as_array().is_some_and(|l| !l.is_empty());
                    a.seen = Some(Arc::new(o));
                    a.of = of.active().cloned();
                    // (what was found is of the film as it was then: nothing is said of the one that is there now but that)
                    if a.old(s.app.engine.doc.snapshot().active()) {
                        a.again = Some((s.win.covers.changes, std::time::Instant::now()));
                        s.toast(ui, Toast::new(ToastKind::Warn, tr("assemble.changed_meanwhile").text).action(tr("covers.show").text, "covers.show"));
                        continue;
                    }
                    let t = match (n, open) {
                        (0, 0) if away => Toast::new(ToastKind::Info, tr("assemble.still_none").text),
                        (0, 0) => Toast::new(ToastKind::Ok, tr("assemble.covered").text),
                        (0, _) => Toast::new(ToastKind::Warn, tr("assemble.still_open").text).until_next(),
                        (n, _) => Toast::new(ToastKind::Warn, trf("assemble.still", &[("n", &n.to_string())])).until_next(),
                    };
                    s.toast(ui, if (n, open) == (0, 0) { t } else { t.action(tr("covers.show").text, "covers.show") });
                }
                Said::Unchecked => {
                    // (who looks for people anew has stopped it: nothing to tell them)
                    if self.after.as_ref().is_none_or(|a| a.stopped) {
                        continue;
                    }
                    if let Some(a) = &mut self.after {
                        a.stopped = true
                    }
                    s.toast(ui, Toast::new(ToastKind::Warn, tr("assemble.check_stopped").text).action(tr("covers.show").text, "covers.show"));
                }
                // (in words for people, in their language: what is written for agents stands in the log)
                Said::Failed(e) => s.refused(ui, "assemble", Some(tr("panel.assemble").text), &e),
            }
            ui.repaint();
        }
    }
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        match s.win.assemble.take() {
            Some("judge") if s.seq().is_some() => {
                (self.review, self.after) = (None, None);
                self.judge(ui, s);
            }
            Some("faces") => self.find_faces(ui, s),
            _ => {}
        }
        Panel::new("assemble", tr("panel.assemble")).show(ui, area, |ui| {
            let mut r = ui.area();
            if self.review.is_some() {
                self.faces(ui, s, r);
                return;
            }
            if self.after.is_some() {
                self.after_cover(ui, s, r);
                return;
            }
            let head = r.cut_t(152.0);
            self.controls(ui, s, head.inset2(10.0, 4.0));
            if let Some(j) = self.judged.clone() {
                self.report(ui, &j, r);
            } else {
                self.list(ui, s, r);
            }
        });
    }
    fn controls(&mut self, ui: &mut Ui, s: &mut Session, r: Rect) {
        let t = ui.theme;
        let mut r = r;
        let mut row = |h: f32| {
            let x = r.cut_t(h);
            r.cut_t(4.0);
            x
        };
        let kinds = [Choice::new("montage", tr("assemble.montage").text), Choice::new("rough", tr("assemble.rough").text), Choice::new("highlights", tr("assemble.highlights").text)];
        Dropdown::new(Caption::keyed("kind", tr("assemble.kind").text), &kinds).at(row(22.0)).show(ui, &mut self.kind);
        let pieces: Vec<(u64, String)> = s.f.p.media.values().filter(|m| m.info.has_audio() && !m.info.has_video()).map(|m| (m.id, m.name.clone())).collect();
        let keys: Vec<String> = pieces.iter().map(|x| x.0.to_string()).collect();
        let mut items = vec![Choice::new("none", tr("assemble.no_music").text)];
        items.extend(pieces.iter().zip(&keys).map(|(p, k)| Choice::new(k, &p.1)));
        if let ([one], false) = (&pieces[..], self.chosen) {
            self.music = one.0
        }
        let mut i = pieces.iter().position(|p| p.0 == self.music).map_or(0, |i| i + 1);
        let was = i;
        Dropdown::new(Caption::keyed("music", tr("assemble.music").text), &items).at(row(22.0)).show(ui, &mut i);
        self.chosen |= i != was;
        self.music = i.checked_sub(1).and_then(|k| pieces.get(k)).map_or(0, |p| p.0);
        let mut two = row(22.0);
        let w = (two.w - 4.0) * 0.5;
        let left = two.cut_l(w);
        two.cut_l(4.0);
        let names: Vec<String> = SECS.iter().map(|x| format!("{x:.0} s")).collect();
        let lens: Vec<Choice> = names.iter().map(|n| Choice::new(n, n)).collect();
        Dropdown::new(Caption::keyed("length", tr("assemble.length").text), &lens).at(left).show(ui, &mut self.secs);
        let paces = [Choice::new("calm", tr("assemble.calm").text), Choice::new("even", tr("assemble.even").text), Choice::new("quick", tr("assemble.quick").text)];
        Dropdown::new(Caption::keyed("pace", tr("assemble.pace").text), &paces).at(two).show(ui, &mut self.pace);
        let n = media_of(s).len();
        let text = if n > 0 { trf("assemble.selected", &[("n", &n.to_string())]) } else { tr("assemble.all").text.to_string() };
        let mut line = row(18.0);
        if n == 0 && self.kind < 2 && photos_too(s) {
            let name = tr("assemble.photos");
            let w = ui.draw.text.width(name.text, T11).ceil() + 34.0;
            let was = self.photos;
            let mut on = was;
            Toggle::new(Caption::keyed("photos", name.text)).at(line.cut_r(w)).show(ui, &mut on);
            if !self.busy() {
                self.photos = on
            }
        }
        ui.draw.text_in(line, &format!("{}: {text}", tr("assemble.footage").text), T11, t.text_2, Align::Left);
        let mut b = row(24.0);
        if self.busy() {
            if let Some(task) = self.task.clone() {
                crate::verbs::vision::progress(ui, &task, b);
            }
            return;
        }
        let w = (b.w - 8.0) / 3.0;
        let (p, _, a, _, m) = (b.cut_l(w), b.cut_l(4.0), b.cut_l(w), b.cut_l(4.0), b);
        let some = self.plan.is_some();
        if Button::new(tr("assemble.preview")).small().at(p).show(ui).clicked {
            self.propose(ui, s);
        }
        if Button::new(tr("assemble.again")).small().unavailable(if some { None } else { Some(tr("assemble.empty").text) }).at(a).show(ui).clicked {
            self.seed += 1;
            self.propose(ui, s);
        }
        if Button::new(tr("assemble.make")).small().unavailable(if some { None } else { Some(tr("assemble.empty").text) }).at(m).show(ui).clicked {
            self.make(ui, s);
        }
    }
    fn list(&mut self, ui: &mut Ui, s: &mut Session, r: Rect) {
        let t = ui.theme;
        let Some((o, full)) = self.plan.clone() else {
            EmptyState { icon: "film", text: tr("assemble.empty").text, hint: "", cmds: &[] }.show(ui, r);
            return;
        };
        let cuts = full["cuts"].as_array().cloned().unwrap_or_default();
        let mut r = r;
        let head = r.cut_t(20.0).inset2(10.0, 0.0);
        let n = trf("assemble.cuts", &[("n", &cuts.len().to_string()), ("s", &num!("{:.1}", o["secs"].as_f64().unwrap_or(0.0)))]);
        ui.draw.text_in(head, &n, T11, t.text_2, Align::Left);
        let score = trf("assemble.score", &[("n", &format!("{:.0}", o["score"].as_f64().unwrap_or(0.0)))]);
        ui.draw.text_in(head, &score, N11, t.text_1, Align::Right);
        let fps = full["rate"].as_str().and_then(pn_base::FrameRate::parse).map_or(25.0, |x| x.fps());
        let mut swap = None;
        VirtualList::new("cuts", cuts.len(), 40.0).show(ui, r, |ui, i, r| {
            let c = &cuts[i];
            let chosen = self.swaps.get(&i).copied().unwrap_or(0);
            let others = c["others"].as_array().cloned().unwrap_or_default();
            let x = if chosen > 0 { others.get(chosen - 1).unwrap_or(c) } else { c };
            let id = ui.make_id("cut");
            let o = ui.press_row("cuts", r, id);
            let lit = ui.row_fill(r, false, o.hovered, false);
            let pic = rect(r.x + 8.0, r.y + 3.0, 60.0, 34.0);
            let media = x["media"].as_u64().and_then(|m| s.f.p.media.get(&m).cloned());
            if let Some(m) = &media {
                let secs = c["frames"].as_f64().unwrap_or(0.0) / fps;
                let at = Time::from_secs(x["at"].as_f64().unwrap_or(0.0) + secs * 0.5);
                if let Some(tex) = s.app.engine.thumbs.media(&s.f.p, m, None, at, 68, Prio::Visible) {
                    ui.draw.image(crate::desk::fit_picture(pic, &tex), &tex, &ImageOpts { opaque: true, ..Default::default() });
                }
            }
            let name = x["name"].as_str().unwrap_or("").to_string();
            let time = num!("{:.1} s", c["start"].as_f64().unwrap_or(0.0) / fps);
            let len = num!("{:.2} s", c["frames"].as_f64().unwrap_or(0.0) / fps);
            let b = rect(r.x + 76.0, r.y + 4.0, r.w - 84.0, 16.0);
            let w = ui.draw.text.width(&len, N10).ceil();
            ui.draw.text_in(b, &len, N10, t.promote_if(t.text_3, lit), Align::Right);
            ui.draw.text_elided(rect(b.x, b.y, (b.w - w - 8.0).max(0.0), b.h), &format!("{} · {time} · {name}", i + 1), T11, t.promote_if(t.text_1, lit), Align::Left, Elide::Middle);
            let why: Vec<String> = c["why"].as_array().into_iter().flatten().filter_map(|w| w["text"].as_str().map(str::to_string)).collect();
            let line = if chosen > 0 {
                trf("assemble.other", &[("i", &chosen.to_string()), ("n", &others.len().to_string())])
            } else {
                why.get(1).or(why.first()).cloned().unwrap_or_default()
            };
            ui.draw.text_elided(rect(b.x, b.y + 16.0, b.w, 14.0), &line, T10, t.promote_if(t.text_3, lit), Align::Left, Elide::End);
            ui.tooltip(&o, &name, None, Some(&why.join("\n")));
            ui.node(id, "cut", r, Role::Row, &format!("{} {name}", i + 1), |nd| {
                nd.value(format!("{time}, {len}: {}", why.join("; ")));
            });
            if o.hovered {
                ui.set_hint(tr("assemble.hint").text);
            }
            if o.clicked && !others.is_empty() {
                swap = Some((i, (chosen + 1) % (others.len() + 1)));
            }
        });
        if let Some((i, k)) = swap {
            self.swap(i, k);
            ui.repaint();
        }
    }
    fn faces(&mut self, ui: &mut Ui, s: &mut Session, r: Rect) {
        let t = ui.theme;
        let review = self.review.clone().unwrap_or_default();
        let entries = review["entries"].as_array().map_or(&[][..], |v| v);
        let mut r = r;
        let mut foot = r.cut_b(34.0).inset2(10.0, 5.0);
        if self.busy() {
            if let Some(task) = self.task.clone() {
                crate::verbs::vision::progress(ui, &task, foot);
            }
        } else {
            let w = (foot.w - 4.0) * 0.5;
            let back = foot.cut_l(w);
            foot.cut_l(4.0);
            if Button::new(tr("assemble.back")).small().at(back).show(ui).clicked {
                self.review = None;
                return;
            }
            let n = entries.iter().filter(|e| times(e).iter().any(|t| !self.visible.contains(t))).count();
            let text = trf("assemble.cover", &[("n", &n.to_string())]);
            let why = if n == 0 { Some(tr("assemble.faces_hint").text) } else { None };
            if Button::new(Caption::keyed("cover", &text)).small().unavailable(why).at(foot).show(ui).clicked {
                self.cover(ui, s);
            }
        }
        self.notes(ui, s, &mut r, &review);
        // what is looked for; another choice looks again
        let busy = self.busy();
        let mut line = r.cut_t(30.0).inset2(10.0, 4.0);
        let was = self.kinds;
        for (i, k) in KINDS.iter().enumerate() {
            let name = tr(k.0.1);
            let w = ui.draw.text.width(name.text, T11).ceil() + 34.0;
            let last = self.kinds.iter().filter(|k| **k).count() == 1 && self.kinds[i];
            let why = if last { Some(tr("assemble.one_kind").text) } else { None };
            Toggle::new(Caption::keyed(k.0.0, name.text)).unavailable(why.filter(|_| !busy)).at(line.cut_l(w)).show(ui, &mut self.kinds[i]);
            line.cut_l(4.0);
        }
        if busy {
            self.kinds = was;
        } else if self.kinds != was {
            self.find_faces(ui, s);
            return;
        }
        if entries.is_empty() {
            EmptyState { icon: "blur", text: tr("assemble.faces_none").text, hint: "", cmds: &[] }.show(ui, r);
            return;
        }
        // every time that somebody is seen is a row with its picture; above those of who is seen more than once stands one for all of them
        let rows: Vec<(usize, Option<usize>)> = entries
            .iter()
            .enumerate()
            .flat_map(|(i, e)| {
                let n = times(e).len();
                (n > 1).then_some((i, None)).into_iter().chain((0..n).map(move |k| (i, Some(k))))
            })
            .collect();
        let mut flip: Option<(Vec<String>, bool)> = None;
        let list = r;
        VirtualList::new("faces", rows.len(), 56.0).show(ui, r, |ui, i, r| {
            let (e, nth) = (&entries[rows[i].0], rows[i].1);
            let entry = e["entry"].as_str().unwrap_or("");
            let all = times(e);
            let seen = e["seen"].as_array().map_or(&[][..], |v| &v[..]);
            let (of, seen) = nth.map_or((&all[..], seen), |k| (&all[k..k + 1], &seen[k..k + 1]));
            let open = of.iter().filter(|t| self.visible.contains(*t)).count();
            let picture = nth.and_then(|_| Some((seen[0]["picture"][0].as_u64()? as usize - 1, seen[0]["picture"][1].as_u64()? as usize - 1)));
            let missing = nth.is_some() && picture.is_none();
            let id = ui.make_id("face");
            let o = ui.press_row("faces", r, id);
            let lit = ui.row_fill(r, false, o.hovered, false);
            let pic = rect(r.x + if all.len() > 1 { 20.0 } else { 8.0 }, r.y + 4.0, 48.0, 48.0);
            if let Some((sheet, n)) = picture
                && let Some(x) = self.sheet(sheet)
            {
                let uv = pn_commands::tools::review_tile(n, (x.width(), x.height()));
                ui.draw.image(pic, &x, &ImageOpts { uv, opaque: true, ..Default::default() });
                ui.draw.stroke(pic, 1.0, 1.0, if open > 0 { t.text_3 } else { t.warn });
                // (half of it at least is on the screen)
                if list.contains(pn_base::vec2(pic.cx(), pic.cy())) {
                    self.looked.insert(of[0].clone());
                }
            }
            let left = if nth.is_some() { pic.r() + 8.0 } else { r.x + 8.0 };
            let b = rect(left, r.y + 8.0, r.r() - 8.0 - left, 18.0);
            let name = called(entry);
            let title = match nth {
                Some(k) if all.len() > 1 => trf("assemble.entry_time", &[("name", &name), ("i", &(k + 1).to_string()), ("n", &all.len().to_string())]),
                _ => name,
            };
            let whole = open == of.len();
            let state = match open {
                0 => tr("assemble.covers").text.to_string(),
                _ if whole => tr("assemble.visible").text.to_string(),
                n => trf("assemble.some_visible", &[("i", &n.to_string()), ("n", &of.len().to_string())]),
            };
            let w = ui.draw.text.width(&state, T10).ceil();
            ui.draw.text_elided(rect(b.x, b.y, (b.w - w - 8.0).max(0.0), b.h), &title, T11, t.promote_if(if whole { t.text_3 } else { t.text_1 }, lit), Align::Left, Elide::End);
            ui.draw.text_in(b, &state, T10, if whole { t.text_3 } else { t.warn }, Align::Right);
            let spans: Vec<String> = seen.iter().map(|x| format!("{} {}–{}", x["clip"].as_str().unwrap_or(""), x["from"]["tc"].as_str().unwrap_or(""), x["to"]["tc"].as_str().unwrap_or(""))).collect();
            // (who may be somebody else here too is told once, where they begin)
            let who: Vec<String> = e["may_be"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(called)).collect();
            let who = (!who.is_empty() && (nth.is_none() || all.len() == 1)).then(|| trf("assemble.may_be", &[("who", &who.join(", "))]));
            let once = (e["once"] == true && nth.is_some()).then(|| tr("assemble.once").text.to_string());
            let line = who.iter().chain(&once).chain(&spans).cloned().collect::<Vec<_>>().join(" · ");
            ui.draw.text_elided(rect(b.x, b.y + 18.0, b.w, 16.0), &line, T10, t.promote_if(t.text_3, lit), Align::Left, Elide::End);
            let hint = tr(match nth {
                _ if entry.starts_with(MAYBE.0) => "assemble.maybe_hint",
                _ if missing => "assemble.no_picture",
                None => "assemble.faces_all_hint",
                _ => "assemble.faces_hint",
            })
            .text;
            ui.tooltip(&o, &title, None, Some(&[hint.to_string()].iter().chain(&who).chain(&spans).cloned().collect::<Vec<_>>().join("\n")));
            ui.node(id, if nth.is_none() { "person" } else { "face" }, r, Role::Row, &title, |nd| {
                nd.value(format!("{state}: {line}"));
            });
            if o.hovered {
                ui.set_hint(hint);
            }
            if o.clicked && !missing {
                // (of a whole entry what was looked at; where that is visible already, all of it is covered again)
                let can: Vec<String> = of.iter().filter(|t| nth.is_some() || self.looked.contains(*t)).cloned().collect();
                let on = can.iter().any(|t| !self.visible.contains(t));
                flip = Some(if on { (can, true) } else { (of.to_vec(), false) });
            }
        });
        if let Some((l, on)) = flip {
            for e in l {
                if on { self.visible.insert(e) } else { self.visible.remove(&e) };
            }
            ui.repaint();
        }
    }
    /// Above the buttons, before and after Cover: the clips that nobody looked at and why, people of whom no face was found, and how small a face is that may be missed. A press goes there.
    fn notes(&mut self, ui: &mut Ui, s: &mut Session, r: &mut Rect, review: &Value) {
        const MOST: usize = 4;
        let t = ui.theme;
        let all = not_looked(review);
        let of = |k: &str, v: &str| review[k][v].as_f64().map(|x| num!("{:.1}", x * 100.0).trim_end_matches(".0").trim_end_matches(",0").to_string());
        let faces = of("faces_from", "share_of_the_height").map(|n| trf("assemble.too_small", &[("n", &n)]));
        let others = of("plates_from", "share_of_the_width").or(of("screens_from", "share")).map(|_| {
            let (n, m) = (of("plates_from", "share_of_the_width").unwrap_or("1.5".into()), of("screens_from", "share").unwrap_or("8".into()));
            trf("assemble.too_small_others", &[("n", &n), ("m", &m)])
        });
        let small = faces.iter().chain(&others).cloned().reduce(|a, b| format!("{a}. {b}"));
        let lines = if others.is_some() && faces.is_some() { 4.0 } else { 2.0 };
        let shown = if all.len() > MOST { MOST - 1 } else { all.len() };
        let n = shown + (all.len() > shown) as usize;
        let mut b = r.cut_b(n as f32 * 18.0 + if small.is_some() { lines * 14.0 + 4.0 } else { 0.0 } + 4.0).inset2(10.0, 2.0);
        for (i, x) in all.iter().take(shown).enumerate() {
            let line = b.cut_t(18.0);
            let id = ui.make_id(("unseen", i));
            let o = ui.press_row("unseen", line, id);
            let lit = ui.row_fill(line, false, o.hovered, false);
            let text = if x.time.is_empty() { x.text.clone() } else { format!("{} · {}", x.text, x.time) };
            ui.draw.text_elided(line, &text, T10, t.promote_if(t.warn, lit), Align::Left, Elide::End);
            ui.tooltip(&o, &text, None, Some(tr("assemble.still_hint").text));
            ui.node(id, ("unseen", i), line, Role::Row, &text, |_| {});
            if o.clicked {
                x.go(s)
            }
        }
        if all.len() > shown {
            let line = b.cut_t(18.0);
            let id = ui.make_id("unseen.more");
            let o = ui.interact(line, id, Sense::HOVER);
            let text = trf("assemble.more_lines", &[("n", &(all.len() - shown).to_string())]);
            ui.draw.text_in(line, &text, T10, t.warn, Align::Left);
            ui.tooltip(&o, &text, None, Some(&all.iter().skip(shown).take(30).map(|x| format!("{} {}", x.text, x.time)).collect::<Vec<_>>().join("\n")));
            ui.node(id, "unseen.more", line, Role::Text, &text, |_| {});
        }
        if let Some(text) = small {
            let id = ui.make_id("too_small");
            ui.draw.text_wrapped(b, &text, T10, t.text_3, Align::Left, lines as usize);
            ui.node(id, "too_small", b, Role::Text, &text, |_| {});
        }
    }
    /// After Cover: who is still seen in the finished pictures, what could not be judged, and what nobody looked at, each with a way there.
    fn after_cover(&mut self, ui: &mut Ui, s: &mut Session, r: Rect) {
        let t = ui.theme;
        let Some((review, seen, stopped, old)) = self.after.as_ref().map(|a| (a.review.clone(), a.seen.clone(), a.stopped, a.old(s.seq()))) else { return };
        let mut r = r;
        let mut foot = r.cut_b(34.0).inset2(10.0, 5.0);
        if self.busy() {
            if let Some(task) = self.task.clone() {
                crate::verbs::vision::progress(ui, &task, foot);
            }
        } else {
            let w = (foot.w - 4.0) * 0.5;
            let back = foot.cut_l(w);
            foot.cut_l(4.0);
            if Button::new(tr("assemble.back")).small().at(back).show(ui).clicked {
                self.after = None;
                return;
            }
            if (old || stopped) && Button::new(tr("assemble.check_again")).small().at(foot.cut_l((foot.w - 4.0) * 0.5)).show(ui).clicked {
                self.check_again(ui, s);
                return;
            }
            if old || stopped {
                foot.cut_l(4.0);
            }
            if Button::new(tr("assemble.find_again")).small().at(foot).show(ui).clicked {
                let clips = self.clips.clone();
                self.find_in(ui, s, clips);
                return;
            }
        }
        self.notes(ui, s, &mut r, &review);
        let rows = seen.as_ref().filter(|_| !old).map_or(vec![], |o| still_there(o, &review));
        let (there, open) = (rows.iter().filter(|x| x.warn).count(), rows.iter().filter(|x| !x.warn).count());
        let (head, warn) = match &seen {
            None if stopped => (tr("assemble.check_stopped").text.to_string(), true),
            None => (tr("assemble.checking").text.to_string(), false),
            // (what was said of those pictures is not said of these)
            Some(_) if old => (tr("assemble.changed_since").text.to_string(), true),
            Some(_) if there > 0 => (trf("assemble.still", &[("n", &there.to_string())]), true),
            Some(_) if open > 0 => (tr("assemble.still_open").text.to_string(), true),
            Some(_) => (tr("assemble.still_none").text.to_string(), false),
        };
        let line = r.cut_t(26.0).inset2(10.0, 2.0);
        let id = ui.make_id("outcome");
        ui.draw.text_elided(line, &head, T11, if warn { t.warn } else { t.text_1 }, Align::Left, Elide::End);
        ui.node(id, "outcome", line, Role::Text, &head, |_| {});
        let mut go = None;
        VirtualList::new("still", rows.len(), 48.0).show(ui, r, |ui, i, r| {
            let x = &rows[i];
            let id = ui.make_id("there");
            let o = ui.press_row("still", r, id);
            let lit = ui.row_fill(r, false, o.hovered, false);
            let pic = rect(r.x + 8.0, r.y + 4.0, 40.0, 40.0);
            if let Some((sheet, n)) = x.picture
                && let Some(p) = self.sheet(sheet)
            {
                let uv = pn_commands::tools::review_tile(n, (p.width(), p.height()));
                ui.draw.image(pic, &p, &ImageOpts { uv, opaque: true, ..Default::default() });
                ui.draw.stroke(pic, 1.0, 1.0, t.warn);
            }
            let left = if x.picture.is_some() { pic.r() + 8.0 } else { r.x + 10.0 };
            let b = rect(left, r.y + 6.0, r.r() - 8.0 - left, 18.0);
            let name = x.clip.map_or(String::new(), |c| s.name(&Obj::Clip(c)));
            let line = format!("{name} · {}", x.time);
            ui.draw.text_elided(b, &x.text, T11, t.promote_if(if x.warn { t.warn } else { t.text_1 }, lit), Align::Left, Elide::End);
            ui.draw.text_elided(rect(b.x, b.y + 18.0, b.w, 16.0), &line, T10, t.promote_if(t.text_3, lit), Align::Left, Elide::Middle);
            ui.tooltip(&o, &x.text, None, Some(&format!("{line}\n{}", tr("assemble.still_hint").text)));
            ui.node(id, "there", r, Role::Row, &x.text, |nd| {
                nd.value(line.clone());
            });
            if o.hovered {
                ui.set_hint(tr("assemble.still_hint").text);
            }
            if o.clicked {
                go = Some(i)
            }
        });
        if let Some(x) = go.and_then(|i| rows.get(i)) {
            x.go(s);
            ui.repaint();
        }
    }
    /// A picture of the review, made for the display when it is seen first.
    fn sheet(&mut self, i: usize) -> Option<pn_gpu::Tex> {
        if !self.drawn.contains_key(&i) {
            let m = pn_media::stored_image(self.pictures.get(i)?, 1 << 24).ok()?;
            let px: Vec<u8> = m.px.iter().flat_map(|p| [p[0], p[1], p[2], 1.0].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
            self.drawn.insert(i, pn_gpu::gpu().main.texture_from(m.w, m.h, pn_gpu::fmt::RGBA8, &px));
        }
        self.drawn.get(&i).cloned()
    }
    fn report(&mut self, ui: &mut Ui, j: &Value, r: Rect) {
        let t = ui.theme;
        let mut r = r;
        let head = r.cut_t(20.0).inset2(10.0, 0.0);
        let score = trf("assemble.score", &[("n", &format!("{:.0}", j["score"].as_f64().unwrap_or(0.0)))]);
        ui.draw.text_in(head, j["music"].as_str().unwrap_or(""), T11, t.text_3, Align::Left);
        ui.draw.text_in(head, &score, N11, t.text_1, Align::Right);
        let lines: Vec<String> = ["criteria", "findings", "not_measured"].iter().flat_map(|k| j[*k].as_array().cloned().unwrap_or_default()).filter_map(|v| v.as_str().map(str::to_string)).collect();
        VirtualList::new("criteria", lines.len(), 20.0).show(ui, r, |ui, i, r| {
            let id = ui.make_id("line");
            let o = ui.interact(r, id, Sense::HOVER);
            let lit = ui.row_fill(r, false, o.hovered, false);
            let bad = lines[i].starts_with("FAIL");
            ui.draw.text_elided(r.inset2(10.0, 0.0), &lines[i], T10, if bad { t.warn } else { t.promote_if(t.text_2, lit) }, Align::Left, Elide::End);
            ui.tooltip(&o, &lines[i], None, None);
            ui.node(id, "line", r, Role::Text, &lines[i], |_| {});
        });
    }
}
