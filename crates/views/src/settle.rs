//! Lists that are looked through before something is done with a timeline, in the Inspector of it: grades of another edit for its clips (color-trace), events
//! that several recordings fit (xchg-conform-tools), and where it differs from a movie of it. A press shows the place, the box decides whether a row is taken,
//! the chooser which of what fits. What is done is what is seen: every row is said with its choice.
use crate::inspector::grid::{Grid, Head, labelled};
use crate::objects::Obj;
use crate::session::Session;
use crate::tasks::{Task, TaskState};
use crate::verbs::acts;
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::bound::Here;
use pn_commands::{Ctx, id_of};
use pn_model::*;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use pn_ui::prelude::{OpenPanel, Ticket};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

type Id = pn_base::Id;
pub const STRINGS: &[Entry] = &[
    ("settle.trace", "Traced grades", "迁移的调色"),
    ("settle.conflicts", "Conform conflicts", "套底冲突"),
    ("settle.compare", "Differences from the movie", "与影片的差异"),
    ("settle.from", "Grades of", "调色来源"),
    ("settle.timecode", "Timecode", "时间码"),
    ("settle.name", "Name", "名称"),
    ("settle.similarity", "Similarity", "相似度"),
    ("settle.looking", "Looking for what fits", "正在查找匹配"),
    ("settle.none", "Nothing to look through", "没有要查看的内容"),
    ("settle.n", "{n} of {all} chosen", "已选 {n} / {all}"),
    ("settle.take", "Take this row", "采用此行"),
    ("settle.which", "From", "来自"),
    ("settle.left", "Left as it is", "保持原样"),
    ("settle.check", "look at it", "请查看"),
    ("settle.no_grade", "no grade", "无调色"),
    ("settle.same", "The movie shows the same", "影片内容一致"),
    ("settle.differs", "Other pictures, {n} frames", "画面不同，{n} 帧"),
    ("settle.later", "{n} frames later in the movie", "影片中晚 {n} 帧"),
    ("settle.earlier", "{n} frames earlier in the movie", "影片中早 {n} 帧"),
    ("settle.gone", "No picture, {n} frames", "没有画面，{n} 帧"),
    ("settle.linked", "{n} clips have another recording", "{n} 个片段换了素材"),
    ("reason.one_timeline", "There is no other timeline", "没有其他时间线"),
    ("reason.no_dolby", "The timeline has no Dolby Vision metadata", "时间线没有杜比视界元数据"),
    ("reason.no_sound_heard", "The timeline has no sound that is heard", "时间线没有可听到的声音"),
    ("reason.nothing_chosen", "Choose rows first", "请先选择行"),
];
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum List {
    Trace,
    Conflicts,
    Compare,
}
impl List {
    fn title(self) -> &'static str {
        match self {
            List::Trace => tr("settle.trace").text,
            List::Conflicts => tr("settle.conflicts").text,
            List::Compare => tr("settle.compare").text,
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub clip: Id,
    pub at: Time,
    pub text: String,
    /// What fits: a clip of the other edit, or a recording, with its name.
    pub fits: Vec<(Id, String)>,
    pub pick: Option<usize>,
    pub on: bool,
    /// Somebody has to look.
    pub check: bool,
}
type Answer = (List, Id, Here, std::result::Result<Value, String>);
#[derive(Default)]
pub struct Settle {
    pub list: Option<List>,
    /// The timeline that is looked at, and that its grades come from.
    pub seq: Id,
    pub from: Id,
    /// Timecode, name, similarity.
    pub by: Option<[bool; 3]>,
    pub rows: Vec<Row>,
    here: Option<Here>,
    task: Option<Task>,
    done: Arc<Mutex<Vec<Answer>>>,
    pub looked: bool,
    asks: Vec<(&'static str, Ticket<Vec<PathBuf>>, Here)>,
}
impl Settle {
    fn of(&self, s: &Session) -> bool {
        self.here.as_ref().is_some_and(|h| h.is(&s.app.engine.doc))
    }
    fn running(&self) -> bool {
        self.task.as_ref().is_some_and(|t| t.state() == TaskState::Running)
    }
    fn some(&self, list: List) -> bool {
        self.list == Some(list) && self.looked && self.rows.iter().any(|r| r.on && r.pick.is_some())
    }
}
const RULES: [&str; 3] = ["timecode", "name", "similarity"];
fn other(s: &Session, to: Id) -> Option<Id> {
    // the one that was open before, else the first of another number
    // (of timelines that are not read, those whose text has a grade)
    s.f.p.sequences.having(&["\"grade\": "]).filter(|q| q.id != to && q.video.iter().any(|t| t.clips.iter().any(|c| c.grade.is_some()))).map(|q| q.id).next().or(s.f.p.sequences.keys().copied().find(|i| *i != to))
}
/// Looks for what the list has; what was chosen of it before goes.
fn look(s: &mut Session, ui: &mut Ui, list: List, seq: Id, tool: &'static str, a: Value) {
    if let Some(t) = s.win.settle.task.take() {
        t.cancel()
    }
    let (app, here, done, wake) = (s.app.clone(), s.app.here(), s.win.settle.done.clone(), ui.waker());
    let x = &mut s.win.settle;
    (x.list, x.seq, x.here, x.looked) = (Some(list), seq, Some(here.clone()), false);
    x.rows.clear();
    let label = list.title().to_string();
    let task = s.tasks.spawn(&label, "search", ui.waker(), move |t| {
        let progress = |p: f64, note: &str| t.progress(p as f32, note);
        let cancelled = || t.cancelled();
        let r = app.for_project(&here, || app.call(&Ctx { progress: &progress, cancelled: &cancelled, actor: "person" }, tool, a));
        if !t.cancelled() {
            done.lock().push((list, seq, here.clone(), r.as_ref().map(|o| o.json.clone()).map_err(|e| format!("{e:#}"))));
            wake.wake()
        }
        r.map(drop)
    });
    s.win.settle.task = Some(task)
}
fn trace(s: &mut Session, ui: &mut Ui) {
    let (to, from) = (s.win.settle.seq, s.win.settle.from);
    let by = s.win.settle.by.unwrap_or([true, true, false]);
    let rules: Vec<&str> = RULES.iter().zip(by).filter(|x| x.1).map(|x| *x.0).collect();
    look(s, ui, List::Trace, to, "grade", json!({"op": "trace", "from_seq": format!("timeline:{from}"), "to_seq": format!("timeline:{to}"), "rules": rules, "dry_run": true}))
}
/// Shows the Inspector of the timeline with the list.
fn open(s: &mut Session, ui: &mut Ui, seq: Id) {
    s.click(Obj::Timeline(seq), None);
    crate::layout::show(ui, s.page, crate::layout::PanelId::Inspector);
    ui.persist.set_bool("section/timeline/settle", true);
}
fn at(s: &Session, seq: Id, clip: Id) -> Time {
    s.f.p.seq(seq).and_then(|q| q.clip(clip)).map_or(Time::ZERO, |c| c.start)
}
fn rows(s: &Session, list: List, seq: Id, o: &Value) -> Vec<Row> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let Some(q) = s.f.p.seq(seq).cloned() else { return vec![] };
    let all = |k: &str| o[k].as_array().cloned().unwrap_or_default();
    match list {
        List::Trace => all("rows")
            .iter()
            .filter_map(|r| {
                let clip = id_of(&r["clip"])?;
                let fits: Vec<(Id, String)> = r["candidates"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|c| {
                        let rule = RULES.iter().position(|x| *x == c["rule"]).map_or("", |i| tr(["settle.timecode", "settle.name", "settle.similarity"][i]).text);
                        let no = if c["graded"] == false { format!(" · {}", tr("settle.no_grade").text) } else { String::new() };
                        Some((id_of(&c["from"])?, format!("{} {} · {rule}{no}", text(&c["name"]), text(&c["at"]))))
                    })
                    .collect();
                let pick = id_of(&r["from"]).and_then(|f| fits.iter().position(|x| x.0 == f));
                let check = r["state"] == "choose" || r["state"] == "matched" && r["sure"] == false;
                Some(Row { clip, at: at(s, seq, clip), text: text(&r["name"]), on: pick.is_some() && r["graded"] == true && r["state"] != "locked", fits, pick, check })
            })
            .collect(),
        List::Conflicts => all("rows")
            .iter()
            .filter_map(|r| {
                let clip = id_of(&r["clip"])?;
                let fits: Vec<(Id, String)> = r["fit"].as_array().into_iter().flatten().filter_map(|c| Some((id_of(&c["media"])?, format!("{} · {}", text(&c["name"]), text(&c["media"]))))).collect();
                let pick = id_of(&r["decided"]["media"]).and_then(|f| fits.iter().position(|x| x.0 == f));
                Some(Row { clip, at: at(s, seq, clip), text: text(&r["name"]), on: pick.is_some(), fits, pick, check: pick.is_none() })
            })
            .collect(),
        List::Compare => {
            let mut v: Vec<Row> = all("rows")
                .iter()
                .map(|r| {
                    let k = r["slipped"].as_i64();
                    let n = |x: i64| x.abs().to_string();
                    let what = match k {
                        Some(k) if k > 0 => trf("settle.later", &[("n", &n(k))]),
                        Some(k) => trf("settle.earlier", &[("n", &n(k))]),
                        None => trf("settle.differs", &[("n", &n(r["frames"].as_i64().unwrap_or(0)))]),
                    };
                    Row { clip: r["clips"][0].as_str().and_then(|_| id_of(&r["clips"][0])).unwrap_or(0), at: q.rate.from_frame(r["frame"].as_i64().unwrap_or(0)), text: what, fits: vec![], pick: None, on: false, check: true }
                })
                .collect();
            v.extend(all("no_picture").iter().map(|r| Row { clip: 0, at: q.rate.from_frame(r["frame"].as_i64().unwrap_or(0)), text: trf("settle.gone", &[("n", &r["frames"].as_i64().unwrap_or(0).to_string())]), fits: vec![], pick: None, on: false, check: true }));
            v.sort_by_key(|r| r.at);
            v
        }
    }
}
/// Once per pass, before the panels.
pub fn update(s: &mut Session, ui: &mut Ui) {
    let v = std::mem::take(&mut *s.win.settle.done.lock());
    for (list, seq, here, r) in v {
        if s.win.settle.list != Some(list) || s.win.settle.seq != seq || !here.is(&s.app.engine.doc) {
            continue;
        }
        let Ok(o) = r else { continue };
        s.win.settle.rows = rows(s, list, seq, &o);
        s.win.settle.looked = true;
        ui.relayout()
    }
    let mut k = 0;
    while k < s.win.settle.asks.len() {
        let Some(v) = s.win.settle.asks[k].1.poll() else {
            k += 1;
            continue;
        };
        let (id, _, here) = s.win.settle.asks.remove(k);
        let Some(f) = v.into_iter().next() else { continue };
        if !s.meant(ui, &here) {
            continue;
        }
        let Some(seq) = s.seq().map(|q| q.id) else { continue };
        match id {
            "conform.folder" => reconform(s, ui, json!({"folder": f})),
            _ => {
                open(s, ui, seq);
                look(s, ui, List::Compare, seq, "conform", json!({"op": "compare", "path": f, "timeline": format!("timeline:{seq}")}))
            }
        }
    }
    let why = |on: bool, id: &'static str| if on { Ok(()) } else { Err(tr(id).text) };
    let seq = s.seq().is_some();
    let many = s.f.p.sequences.len() > 1;
    ui.cmds.enable("color.trace", if !seq { why(false, "reason.no_timeline") } else { why(many, "reason.one_timeline") });
    for id in ["conform.conflicts", "conform.folder", "conform.bin", "conform.compare"] {
        ui.cmds.enable(id, why(seq, "reason.no_timeline"))
    }
    if seq {
        let bin = s.media.bin;
        ui.cmds.enable("conform.bin", why(s.f.p.bins.iter().any(|b| b.id == bin), "reason.no_bin"));
    }
    ui.cmds.enable("color.traceApply", why(s.win.settle.some(List::Trace), "reason.nothing_chosen"));
    ui.cmds.enable("conform.resolve", why(s.win.settle.some(List::Conflicts), "reason.nothing_chosen"));
    let clips = recordings(s);
    ui.cmds.enable("conform.lock", why(!clips.is_empty(), "reason.no_source"));
    ui.cmds.set_on("conform.lock", !clips.is_empty() && clips.iter().all(|c| c.conform_lock));
}
fn recordings(s: &Session) -> Vec<ClipRef> {
    let mut v = s.target_clips();
    v.retain(|c| c.kind == ClipKind::Media);
    v
}
fn reconform(s: &mut Session, ui: &mut Ui, mut a: Value) {
    let Some(q) = s.seq() else { return };
    a["op"] = json!("reconform");
    a["timeline"] = json!(format!("timeline:{}", q.id));
    let name = ui.cmds.label(if a.get("folder").is_some() { "conform.folder" } else { "conform.bin" }).to_string();
    a["label"] = json!(format!("{name} · {}", q.name));
    crate::verbs::grade::background(s, ui, &name, "link", "conform", a, |o| Some(trf("settle.linked", &[("n", &o["linked"].as_i64().unwrap_or(0).to_string())])));
}
/// The section of the Inspector of a timeline.
pub fn section(g: &mut Grid, ui: &mut Ui, s: &mut Session, seq: Id) {
    let x = &s.win.settle;
    let Some(list) = x.list.filter(|_| x.seq == seq && x.of(s)) else { return };
    if !g.head(ui, &Head { title: list.title(), ..Head::new("timeline/settle") }, false).open {
        return;
    }
    let t = ui.theme;
    let (running, looked) = (x.running(), x.looked);
    if list == List::Trace {
        sources(ui, s, seq);
    }
    if running {
        return g.hint(ui, tr("settle.looking").text, t.text_2);
    }
    let rows = s.win.settle.rows.clone();
    if rows.is_empty() || !looked {
        return g.hint(ui, if list == List::Compare && looked { tr("settle.same").text } else { tr("settle.none").text }, t.text_2);
    }
    if list != List::Compare {
        let n = rows.iter().filter(|r| r.on && r.pick.is_some()).count();
        g.hint(ui, &trf("settle.n", &[("n", &n.to_string()), ("all", &rows.len().to_string())]), t.text_2);
    }
    let Some(q) = s.f.p.seq(seq).cloned() else { return };
    let h = if list == List::Compare { 22.0 } else { 44.0 };
    let area = ui.alloc_fill(h * rows.len() as f32);
    for (i, c) in rows.iter().enumerate() {
        let r = rect(area.x, area.y + h * i as f32, area.w, h);
        if !ui.builds(r) {
            continue;
        }
        let mut b = r.inset2(10.0, 0.0);
        let mut head = b.cut_t(22.0);
        let tc = q.rate.timecode(q.rate.to_frame_round(c.at + q.start_tc), q.drop_frame);
        if list != List::Compare {
            let mut on = c.on && c.pick.is_some();
            let why = (c.pick.is_none()).then(|| tr("settle.none").text);
            if Checkbox::new(Caption::keyed(&format!("take.{i}"), tr("settle.take").text)).unavailable(why).at(head.cut_l(22.0)).show(ui, &mut on).changed {
                s.win.settle.rows[i].on = on;
            }
        }
        let id = ui.make_id(("settle", i));
        let o = ui.press_row("settle", head, id);
        let lit = ui.row_fill(head, false, o.hovered, false);
        let mut line = head;
        ui.draw.text_in(line.cut_l(92.0), &tc, N11, t.promote_if(if c.on || list == List::Compare { t.text_1 } else { t.text_3 }, lit), Align::Left);
        if c.check && list != List::Compare {
            ui.draw.text_in(line.cut_r(64.0), tr("settle.check").text, T11, t.warn, Align::Right);
        }
        ui.draw.text_elided(line, &c.text, T11, t.promote_if(t.text_2, lit), Align::Left, Elide::End);
        let look = if c.check && list != List::Compare { format!(" ({})", tr("settle.check").text) } else { String::new() };
        ui.node(id, ("settle", i), head, Role::Row, &format!("{tc} {}{look}", c.text), |n| {
            n.flag(Flags::CHECKED, c.on);
        });
        if o.clicked {
            if s.seq().is_some_and(|x| x.id == seq) {
                s.place_playhead(c.at, false)
            }
            if c.clip != 0 {
                s.click(Obj::Clip(c.clip), None);
                // (the list stays in view: the clip is selected in the timeline)
                s.click(Obj::Timeline(seq), None)
            }
        }
        if list != List::Compare {
            let names: Vec<String> = c.fits.iter().map(|f| f.1.clone()).collect();
            let keys: Vec<String> = (0..names.len()).map(|k| format!("f{k}")).collect();
            let mut items = vec![Choice::new("left", tr("settle.left").text)];
            items.extend(names.iter().zip(&keys).map(|(n, k)| Choice::new(k.as_str(), n.as_str())));
            let mut k = c.pick.filter(|_| c.on).map_or(0, |p| p + 1);
            let mut lit = None;
            let o = Dropdown::new(Caption::keyed(&format!("which.{i}"), tr("settle.which").text), &items).at(b.inset2(0.0, 1.0).mid_strip(dim::CTL_S)).show_preview(ui, &mut k, &mut lit);
            // the one that is lit is seen on the clip (G-81)
            if let Some(n) = lit.filter(|_| s.seq().is_some_and(|x| x.id == seq)) {
                let of = n.checked_sub(1).and_then(|n| c.fits.get(n)).map(|f| f.0);
                let (key, name) = (format!("settle|{}|{}|{of:?}", s.f.rev, c.clip), items[n.min(items.len() - 1)].text.to_string());
                let (clip, to) = (format!("clip:{}", c.clip), format!("timeline:{seq}"));
                match (list, of) {
                    (List::Trace, of) => {
                        let a = json!({"op": "trace", "from_seq": format!("timeline:{}", s.win.settle.from), "to_seq": to, "clips": [&clip], "choose": [{"clip": &clip, "from": of.map(|f| format!("clip:{f}"))}]});
                        s.hover_preview(ui, &name, &key, "grade", a)
                    }
                    (List::Conflicts, Some(m)) => s.hover_preview(ui, &name, &key, "conform", json!({"op": "link", "clip": clip, "media": format!("media:{m}"), "timeline": to})),
                    _ => {}
                }
            }
            if o.changed {
                let x = &mut s.win.settle.rows[i];
                x.on = k > 0;
                if k > 0 {
                    x.pick = Some(k - 1);
                    x.check = false
                }
            }
        }
    }
    match list {
        List::Trace => g.buttons(ui, &["color.traceApply"]),
        List::Conflicts => g.buttons(ui, &["conform.resolve"]),
        List::Compare => {}
    }
}
/// Which edit the grades come from, and by what clips are found.
fn sources(ui: &mut Ui, s: &mut Session, seq: Id) {
    let r = ui.alloc_fill(dim::ROW);
    let v = labelled(ui, r, tr("settle.from").text);
    let mut all: Vec<(Id, String)> = s.f.p.sequences.glances().filter(|q| q.id != seq).map(|q| (q.id, q.name)).collect();
    all.sort_by(|a, b| a.1.cmp(&b.1));
    let keys: Vec<String> = all.iter().map(|x| format!("t{}", x.0)).collect();
    let items: Vec<Choice> = all.iter().zip(&keys).map(|(x, k)| Choice::new(k.as_str(), x.1.as_str())).collect();
    let mut i = all.iter().position(|x| x.0 == s.win.settle.from).unwrap_or(0);
    let w = Dropdown::new(Caption::keyed("trace_from", tr("settle.from").text), &items).at(v.mid_strip(dim::CTL));
    let w = if items.len() > 12 { w.searchable() } else { w };
    let mut again = false;
    if !items.is_empty() && w.show(ui, &mut i).changed {
        s.win.settle.from = all[i].0;
        again = true;
    }
    let mut r = ui.alloc_fill(dim::ROW).inset2(10.0, 0.0);
    let mut by = s.win.settle.by.unwrap_or([true, true, false]);
    let w = r.w / 3.0;
    for (k, id) in ["settle.timecode", "settle.name", "settle.similarity"].into_iter().enumerate() {
        let mut on = by[k];
        if Toggle::new(Caption::keyed(id, tr(id).text)).at(r.cut_l(w).mid_strip(dim::CTL_S)).show(ui, &mut on).changed && (on || by.iter().filter(|b| **b).count() > 1) {
            by[k] = on;
            s.win.settle.by = Some(by);
            again = true
        }
    }
    if again {
        trace(s, ui)
    }
}
/// The commands; false when it is none of them.
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if !matches!(id, "color.trace" | "color.traceApply") && !id.starts_with("conform.") {
        return false;
    }
    if !acts(phase) {
        return true;
    }
    let seq = match s.ids(crate::objects::Kind::Timeline).first() {
        Some(i) if matches!(id, "color.trace" | "conform.conflicts") => *i,
        _ => s.seq().map_or(0, |q| q.id),
    };
    let name = ui.cmds.label(id).to_string();
    match id {
        "color.trace" => {
            let Some(from) = other(s, seq) else { return true };
            open(s, ui, seq);
            (s.win.settle.seq, s.win.settle.from) = (seq, from);
            trace(s, ui)
        }
        "color.traceApply" => {
            let x = &s.win.settle;
            let pick = |r: &Row| r.pick.filter(|_| r.on).map(|k| r.fits[k].0);
            let choose: Vec<Value> = x.rows.iter().map(|r| json!({"clip": format!("clip:{}", r.clip), "from": pick(r).map(|f| format!("clip:{f}"))})).collect();
            let clips: Vec<String> = x.rows.iter().filter(|r| pick(r).is_some()).map(|r| format!("clip:{}", r.clip)).collect();
            let to = s.f.p.seq(x.seq).map_or(String::new(), |q| q.name.clone());
            let a = json!({"op": "trace", "from_seq": format!("timeline:{}", x.from), "to_seq": format!("timeline:{}", x.seq), "clips": clips, "choose": choose, "label": format!("{name} · {to}")});
            if s.run(ui, "grade", a).is_some() {
                s.win.settle.rows.clear();
                s.win.settle.list = None;
                ui.relayout()
            }
        }
        "conform.lock" => {
            let v = recordings(s);
            let on = !v.iter().all(|c| c.conform_lock);
            let clips: Vec<String> = v.iter().map(|c| format!("clip:{}", c.id)).collect();
            s.run(ui, "conform", json!({"op": "lock", "clips": clips, "on": on, "label": name}));
        }
        "conform.conflicts" => {
            open(s, ui, seq);
            look(s, ui, List::Conflicts, seq, "conform", json!({"op": "conflicts", "timeline": format!("timeline:{seq}")}))
        }
        "conform.resolve" => {
            let x = &s.win.settle;
            let q = x.seq;
            let calls: Vec<(&'static str, Value)> = x.rows.iter().filter(|r| r.on).filter_map(|r| Some(("conform", json!({"op": "link", "clip": format!("clip:{}", r.clip), "media": format!("media:{}", r.fits[r.pick?].0), "timeline": format!("timeline:{q}")})))).collect();
            if crate::verbs::cut::all(s, ui, name, calls).is_some() {
                s.win.settle.rows.clear();
                s.win.settle.list = None;
                ui.relayout()
            }
        }
        "conform.folder" | "conform.compare" => {
            let o = if id == "conform.folder" { OpenPanel::folder() } else { OpenPanel::file().types(&["mov", "mp4", "mxf", "m4v"]) };
            let t = ui.plat.open_panel(o.title(&name));
            let here = s.app.here();
            s.win.settle.asks.push((if id == "conform.folder" { "conform.folder" } else { "conform.compare" }, t, here));
        }
        "conform.bin" => {
            let b = s.media.bin;
            reconform(s, ui, json!({"bin": format!("bin:{b}")}))
        }
        _ => return false,
    }
    true
}
