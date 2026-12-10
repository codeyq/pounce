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
    /// People found, nothing changed yet.
    Review(Value),
    Covered,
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
    /// Faces that were found, and the entries that stay visible.
    review: Option<Value>,
    visible: std::collections::BTreeSet<String>,
    /// What is looked for: faces, plates, screens.
    kinds: [bool; 3],
    task: Option<Task>,
    said: Arc<Mutex<Vec<Said>>>,
}
impl Default for Assemble {
    fn default() -> Self {
        Assemble { kind: 0, music: 0, chosen: false, photos: false, secs: 2, pace: 1, seed: 1, plan: None, swaps: Default::default(), judged: None, review: None, visible: Default::default(), kinds: [true, false, false], task: None, said: Arc::default() }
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
/// "person:1" as it is called.
fn called(entry: &str) -> String {
    let of = KINDS.iter().map(|k| k.1).chain([MAYBE]).find_map(|k| Some((entry.strip_prefix(k.0)?, k.1)));
    of.map_or_else(|| entry.to_string(), |(n, key)| trf(key, &[("n", n)]))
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
        let (app, said) = (s.app.clone(), self.said.clone());
        self.task = Some(s.tasks.spawn(name, "film", ui.waker(), move |t| {
            let c = Ctx { actor: "person", progress: &|p, n| t.progress(p as f32, n), cancelled: &|| t.cancelled() };
            match f(&app, &c) {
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
        let kinds: Vec<&str> = KINDS.iter().zip(self.kinds).filter(|k| k.1).map(|k| k.0.0.0).collect();
        if !clips.is_empty() && !kinds.is_empty() {
            let a = json!({"op": "find", "clips": clips, "kinds": kinds});
            self.start(ui, s, tr("assemble.faces").text, move |app, c| app.call(c, "privacy", a).map(|o| Said::Review(o.json)));
        }
    }
    pub fn cover(&mut self, ui: &mut Ui, s: &Session) {
        let Some(r) = &self.review else { return };
        // (by name: what may be a screen is covered when it is named)
        let only: Vec<String> = self.found().into_iter().filter(|e| !self.visible.contains(e)).collect();
        let a = json!({"op": "apply", "review": r["review"], "only": only, "label": tr("assemble.faces").text});
        self.start(ui, s, tr("assemble.faces").text, move |app, c| app.call(c, "privacy", a).map(|_| Said::Covered));
    }
    /// What was found, and what stays visible of it.
    pub fn found(&self) -> Vec<String> {
        self.review.iter().flat_map(|r| r["entries"].as_array().cloned().unwrap_or_default()).filter_map(|e| e["entry"].as_str().map(str::to_string)).collect()
    }
    pub fn leave_visible(&mut self, entry: &str, on: bool) {
        if on {
            self.visible.insert(entry.into());
        } else {
            self.visible.remove(entry);
        }
    }
    fn heard(&mut self, ui: &mut Ui, s: &mut Session) {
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
                    let p = s.app.engine.doc.snapshot();
                    s.f.seq = p.active().cloned();
                    s.f.p = p;
                    s.toast(ui, Toast::new(ToastKind::Ok, tr("assemble.made").text));
                }
                Said::Review(o) => {
                    self.review = Some(o);
                    self.visible = self.found().into_iter().filter(|e| e.starts_with(MAYBE.0)).collect();
                }
                Said::Covered => {
                    let p = s.app.engine.doc.snapshot();
                    s.f.seq = p.active().cloned();
                    s.f.p = p;
                    self.review = None;
                    s.toast(ui, Toast::new(ToastKind::Ok, tr("assemble.covered").text));
                }
                Said::Failed(e) => s.toast(ui, Toast::new(ToastKind::Error, e)),
            }
            ui.repaint();
        }
    }
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        self.heard(ui, s);
        match s.win.assemble.take() {
            Some("judge") if s.seq().is_some() => {
                self.review = None;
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
        let entries = self.review.as_ref().and_then(|v| v["entries"].as_array().cloned()).unwrap_or_default();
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
            let n = entries.iter().filter(|e| !self.visible.contains(e["entry"].as_str().unwrap_or(""))).count();
            let text = trf("assemble.cover", &[("n", &n.to_string())]);
            let why = if n == 0 { Some(tr("assemble.faces_hint").text) } else { None };
            if Button::new(Caption::keyed("cover", &text)).small().unavailable(why).at(foot).show(ui).clicked {
                self.cover(ui, s);
            }
        }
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
        let mut flip = None;
        VirtualList::new("faces", entries.len(), 56.0).show(ui, r, |ui, i, r| {
            let e = &entries[i];
            let name = e["entry"].as_str().unwrap_or("").to_string();
            let seen = e["seen"].as_array().cloned().unwrap_or_default();
            let open = self.visible.contains(&name);
            let id = ui.make_id("face");
            let o = ui.press_row("faces", r, id);
            let lit = ui.row_fill(r, false, o.hovered, false);
            let pic = rect(r.x + 8.0, r.y + 4.0, 86.0, 48.0);
            let best = &seen.first().map_or(Value::Null, |x| x["best"].clone());
            // the very frame the box was measured on: a poster is a key frame somewhere near it
            let clip = seen.first().and_then(|x| x["clip"].as_str()).and_then(|c| c.strip_prefix("clip:")).and_then(|c| c.parse::<pn_base::Id>().ok());
            if let Some((q, c, key)) = s.seq().cloned().zip(clip).and_then(|(q, id)| Some((q.clone(), q.clip(id)?.clone(), crate::stamp::clip(s, id)?))) {
                let at = q.rate.from_frame(best["at"]["f"].as_i64().unwrap_or(0));
                if let Some(tex) = s.app.engine.thumbs.timeline(key, &s.f.p, &q, at, Some(c.id), 96, Prio::Visible) {
                    let p = crate::desk::fit_picture(pic, &tex);
                    ui.draw.image(p, &tex, &ImageOpts { opaque: true, ..Default::default() });
                    // places in the footage are places in the picture only where nothing moves it
                    let same = s.f.p.media.get(&c.media).and_then(|m| m.info.video.first()).is_some_and(|v| (v.width as f32 / v.height as f32 - q.width as f32 / q.height as f32).abs() < 0.01);
                    let b: Vec<f32> = best["box"].as_array().into_iter().flatten().filter_map(|v| v.as_f64().map(|x| x as f32)).collect();
                    if let ([x, y, w, h], true) = (&b[..], same && c.video.is_empty() && c.stabilization.is_none()) {
                        let q = rect(p.x + x * p.w, p.y + y * p.h, w * p.w, h * p.h);
                        ui.draw.stroke(q, 1.0, 1.0, if open { t.text_3 } else { t.warn });
                    }
                }
            }
            let b = rect(r.x + 104.0, r.y + 8.0, r.w - 112.0, 18.0);
            let title = called(&name);
            ui.draw.text_elided(b, &title, T11, t.promote_if(if open { t.text_3 } else { t.text_1 }, lit), Align::Left, Elide::End);
            let state = tr(if open { "assemble.visible" } else { "assemble.covers" }).text;
            ui.draw.text_in(b, state, T10, if open { t.text_3 } else { t.warn }, Align::Right);
            let spans: Vec<String> = seen.iter().map(|x| format!("{} {}–{}", x["clip"].as_str().unwrap_or(""), x["from"]["tc"].as_str().unwrap_or(""), x["to"]["tc"].as_str().unwrap_or(""))).collect();
            ui.draw.text_elided(rect(b.x, b.y + 18.0, b.w, 16.0), &spans.join(", "), T10, t.promote_if(t.text_3, lit), Align::Left, Elide::End);
            let hint = if name.starts_with(MAYBE.0) { tr("assemble.maybe_hint").text } else { tr("assemble.faces_hint").text };
            let more = if name.starts_with(MAYBE.0) { format!("{hint}\n{}", spans.join("\n")) } else { spans.join("\n") };
            ui.tooltip(&o, &title, None, Some(&more));
            ui.node(id, "face", r, Role::Row, &title, |nd| {
                nd.value(format!("{state}: {}", spans.join(", ")));
            });
            if o.hovered {
                ui.set_hint(hint);
            }
            if o.clicked {
                flip = Some((name, !open));
            }
        });
        if let Some((e, on)) = flip {
            self.leave_visible(&e, on);
            ui.repaint();
        }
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
