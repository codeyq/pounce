//! Index (4.6 ED1): edits, markers and audio events of the timeline as rows that are the objects themselves.
use super::library;
use super::{find, menus};
use crate::objects::*;
use crate::session::Session;
use pn_base::{StableHasher, Time};
use pn_model::*;
use pn_ui::prelude::*;
use serde_json::json;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

type WidgetId = pn_ui::prelude::Id;
pub const STRINGS: &[pn_ui::i18n::Entry] = &[
    ("index.edits", "Edits", "剪辑"),
    ("index.markers", "Markers", "标记"),
    ("index.audio", "Audio events", "音频事件"),
    ("index.subtitles", "Subtitles", "字幕"),
    ("index.no_subtitles", "No subtitles", "没有字幕"),
    ("index.subtitle_count", "{n} subtitles, {m} with remarks", "{n} 条字幕,{m} 条有备注"),
    ("index.text", "Text", "文字"),
    ("index.too_fast", "too fast", "过快"),
    ("index.too_wide", "line too long", "单行过长"),
    ("index.too_many", "too many lines", "行数过多"),
    ("index.too_short", "too short", "过短"),
    ("index.too_long", "too long", "过长"),
    ("index.cps", "Characters per second", "每秒字数"),
    ("index.spelling", "{w}: spelling", "{w}：拼写"),
    ("index.spell", "Check spelling", "拼写检查"),
    ("index.replace", "Find and replace", "查找替换"),
    ("index.with", "Replace with", "替换为"),
    ("index.case", "Upper and lower case differ", "区分大小写"),
    ("index.whole", "Whole words", "全词匹配"),
    ("index.regex", "Regular expression", "正则表达式"),
    ("index.replace_all", "Replace {n}", "替换 {n} 处"),
    ("index.replaced", "{n} replaced", "已替换 {n} 处"),
    ("index.no_markers", "No markers · press M to add one", "没有标记 · 按 M 添加"),
    ("index.no_clips", "Drag media here", "把素材拖到这里"),
    ("index.no", "#", "序号"),
    ("index.track", "Track", "轨道"),
    ("index.start", "Start", "开始"),
    ("index.end", "End", "结束"),
    ("index.source", "Source", "源时间码"),
    ("index.note", "Note", "备注"),
    ("index.show", "Show", "显示"),
    ("index.remarks", "Remarks", "备注项"),
    ("index.only", "Only", "只显示"),
    ("index.all", "All events", "全部镜头"),
    ("index.through", "Through edits", "可接合的剪切"),
    ("index.repeated", "Repeated frames", "重复画面"),
    ("index.offline", "Missing media", "缺失素材"),
    ("index.flagged", "Flagged", "有旗标"),
    ("index.gap", "Gaps", "空隙"),
    ("index.gap_frames", "Gap · {n} frames", "空隙 · {n} 帧"),
    ("index.disabled", "Disabled", "已停用"),
    ("index.speed", "Speed changes", "变速"),
    ("index.effects", "Effects", "效果"),
    ("index.ungraded", "Not graded", "未调色"),
    ("index.long", "Long shots", "长镜头"),
    ("index.short", "Short shots", "短镜头"),
    ("index.jump", "Jump cuts", "跳切"),
];
/// What the list can be narrowed to: the words of `timeline_index` with their names.
const ONLY: [(&str, &str); 13] = [("", "index.all"), ("through", "index.through"), ("repeated", "index.repeated"), ("offline", "index.offline"), ("flagged", "index.flagged"), ("gap", "index.gap"), ("disabled", "index.disabled"), ("speed", "index.speed"), ("effects", "index.effects"), ("ungraded", "index.ungraded"), ("long", "index.long"), ("short", "index.short"), ("jump_cut", "index.jump")];
/// Places of the lists that are not clips.
const MARKERS: usize = 1;
const COMMENTS: usize = 3;
const VERSIONS: usize = 4;
const SUBTITLES: usize = 5;
const TRACKS: usize = 6;
#[derive(Default)]
pub struct Index {
    what: usize,
    search: String,
    sort: Sort,
    field: Option<WidgetId>,
    list: Option<(u64, Arc<Vec<Obj>>)>,
    menu: Option<Obj>,
    only: usize,
    /// Markers of one colour; its name.
    hue: Option<&'static str>,
    typing: Option<super::marker_cells::Typing>,
    /// The markers that are listed.
    marks: std::collections::HashMap<pn_base::Id, Marker>,
    /// Remarks of the clips that are listed.
    remarks: std::collections::HashMap<pn_base::Id, String>,
    comments: super::comments::Comments,
    versus: super::versus::Versus,
    /// Find and replace in subtitles: open, the text in its place, and how it is looked for.
    replacing: bool,
    with: String,
    how: [bool; 3],
    /// How often it is there: for what was asked, and why not at all.
    count: Option<(u64, Result<u64, String>)>,
    /// Misspelled words of subtitles, found in the background.
    spelling: bool,
    spelled: Option<crate::bg::Bg<pn_base::Id, Arc<std::collections::HashMap<pn_base::Id, String>>>>,
    misses: Arc<std::collections::HashMap<pn_base::Id, String>>,
}
impl Index {
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let mut r = area;
        let t = ui.theme;
        let bar = r.cut_t(dim::HEADER);
        let hair = ui.draw.hair();
        ui.draw.rect(rect(bar.x, bar.b() - hair, bar.w, hair), t.line_soft);
        let mut b = bar.inset2(6.0, 3.0);
        let names = [Choice::new("edits", tr("index.edits").text), Choice::new("markers", tr("index.markers").text), Choice::new("audio", tr("index.audio").text), Choice::new("comments", tr("comments.title").text), Choice::new("versions", tr("versus.title").text), Choice::new("subtitles", tr("index.subtitles").text), Choice::new("tracks", tr("tracklist.title").text)];
        let w = Segmented::width(ui, &names);
        let mut what = self.what;
        // with room for what narrows the list and for the search behind it, whichever list it is
        if w + 160.0 <= b.w {
            Segmented::new(Caption::keyed("show", tr("index.show").text), &names).at(b.cut_l(w)).show(ui, &mut what);
        } else {
            Dropdown::new(Caption::keyed("show", tr("index.show").text), &names).at(b.cut_l((b.w * 0.5).min(120.0))).show(ui, &mut what);
        }
        self.what = what;
        b.cut_l(6.0);
        library::find_command(ui, area, self.field);
        if matches!(self.what, 0 | 2) && b.w > 150.0 {
            let names: Vec<Choice> = ONLY.iter().map(|o| Choice::new(o.1, tr(o.1).text)).collect();
            Dropdown::new(Caption::keyed("only", tr("index.only").text), &names).at(b.cut_r((b.w * 0.5).min(116.0))).show(ui, &mut self.only);
            b.cut_r(4.0);
        }
        if let Some(q) = s.seq().cloned().filter(|_| self.what == MARKERS && b.w > 150.0) {
            // the colours that there are
            let all = crate::marks::all(&q);
            let there = LABELS.iter().filter(|l| Some(l.id) == self.hue || all.iter().any(|m| super::card::label_id(m.color) == l.id));
            let list: Vec<(&'static str, &'static str)> = std::iter::once(("all", tr("index.all_colours").text)).chain(there.map(|l| (l.id, pick(l.en, l.zh)))).collect();
            let names: Vec<Choice> = list.iter().map(|x| Choice::new(x.0, x.1)).collect();
            let mut i = list.iter().position(|x| Some(x.0) == self.hue).unwrap_or(0);
            Dropdown::new(Caption::keyed("hue", tr("index.colour").text), &names).at(b.cut_r((b.w * 0.5).min(116.0))).show(ui, &mut i);
            self.hue = (i > 0).then(|| list[i].0);
            b.cut_r(4.0);
        }
        if self.what == SUBTITLES {
            if IconButton::new("replace", Caption::keyed("replace", tr("index.replace").text)).small().on(self.replacing).at(b.cut_r(22.0)).show(ui).clicked {
                (self.replacing, self.list) = (!self.replacing, None)
            }
            if IconButton::new("language", Caption::keyed("spell", tr("index.spell").text)).small().on(self.spelling).at(b.cut_r(22.0)).show(ui).clicked {
                self.spelling = !self.spelling;
                (self.misses, self.list) = (Arc::default(), None)
            }
            b.cut_r(4.0);
        }
        let o = SearchField::new("search").at(b).placeholder(tr("ui.search").text).show(ui, &mut self.search);
        self.field = Some(o.id);
        let Some(q) = s.seq().cloned() else {
            return EmptyState { icon: "timeline", text: tr("shell.no_timeline").text, hint: "", cmds: &["timeline.new"] }.show(ui, r);
        };
        if self.what == COMMENTS {
            return self.comments.ui(ui, s, r, &q, &self.search);
        }
        if self.what == TRACKS {
            return super::tracks::ui(ui, s, r, &q, &self.search);
        }
        if self.what == VERSIONS {
            return self.versus.ui(ui, s, r, &q, &self.search);
        }
        if self.sort.is_empty() {
            self.sort = vec![("start".into(), false)];
        }
        if self.what == SUBTITLES {
            self.look(ui, s, &q);
            if self.replacing {
                self.replace_row(ui, s, &q, &mut r)
            }
        }
        let list = self.rows(&q, &s.f.p, (s.prefs.timeline_pace_long, s.prefs.timeline_pace_short));
        if list.is_empty() {
            if !self.search.is_empty() {
                return super::no_match(ui, r, &mut self.search);
            }
            if self.only != 0 && self.what != MARKERS || self.hue.is_some() && self.what == MARKERS {
                return EmptyState { icon: "filter", text: tr("browser.no_match").text, hint: "", cmds: &[] }.show(ui, r);
            }
            let (icon, text, cmds): (_, _, &[&str]) = match self.what {
                MARKERS => ("marker", "index.no_markers", &[]),
                SUBTITLES => ("subtitle", "index.no_subtitles", &["subtitle.add", "subtitle.fromSpeech", "subtitle.import"]),
                _ => ("insert", "index.no_clips", &[]),
            };
            return EmptyState { icon, text: tr(text).text, hint: "", cmds }.show(ui, r);
        }
        let c = |k: &'static str, key: &'static str, w: f32| Col::new(k, tr(key).text, w);
        let lines = [
            c("start", "index.start", 88.0).numeric(),
            c("end", "index.end", 88.0).numeric().hidden(),
            c("name", "index.text", 164.0),
            c("remarks", "index.remarks", 100.0).fixed_order(),
            c("dur", "browser.col.dur", 88.0).numeric(),
            c("cps", "index.cps", 60.0).numeric(),
            c("track", "index.track", 48.0),
            c("note", "index.note", 100.0).hidden(),
            c("no", "index.no", 48.0).numeric().hidden(),
        ];
        let cols = [
            c("name", "browser.col.name", 150.0),
            c("track", "index.track", 56.0),
            c("start", "index.start", 88.0).numeric(),
            c("dur", "browser.col.dur", 76.0).numeric(),
            c("end", "index.end", 88.0).numeric(),
            c("source", "index.source", 88.0).numeric().fixed_order(),
            c("note", "index.note", 120.0),
            c("remarks", "index.remarks", 96.0).fixed_order(),
            c("no", "index.no", 48.0).numeric().hidden(),
        ];
        let marks = [
            c("name", "browser.col.name", 160.0),
            c("start", "index.start", 88.0).numeric(),
            c("dur", "browser.col.dur", 76.0).numeric(),
            c("note", "index.note", 140.0),
            c("keys", "index.keywords", 120.0),
            c("track", "index.belongs", 100.0),
            c("end", "index.end", 88.0).numeric().hidden(),
            c("no", "index.no", 48.0).numeric().hidden(),
        ];
        if self.what == SUBTITLES {
            // what subtitles need most, beside how many there are
            let mut row = r.cut_b(dim::HEADER).inset2(6.0, 3.0);
            for c in ["subtitle.fix", "subtitle.push", "subtitle.pull", "subtitle.snap", "subtitle.merge", "subtitle.split"] {
                IconButton::cmd(c).at(row.cut_r(22.0)).show(ui);
                row.cut_r(2.0);
            }
            let bad = self.remarks.len();
            let info = trf("index.subtitle_count", &[("n", &list.len().to_string()), ("m", &bad.to_string())]);
            ui.draw.text_elided(row, &info, T11, t.text_2, Align::Left, Elide::End);
        }
        let mut sel = std::mem::replace(&mut s.sel, Selection::with_kind(Obj::kind_key));
        let what = self.what;
        let arrow = ui.peek_command().is_some_and(|c| matches!(c.0, "selection.prev" | "selection.next" | "selection.first" | "selection.last"));
        let out = ui.scope(what, |ui| {
            let cols: &[Col] = match what {
                SUBTITLES => &lines,
                MARKERS => &marks,
                _ => &cols,
            };
            let (typing, marks_of) = (&mut self.typing, &self.marks);
            Table::new("rows", cols).verbs().show(ui, r, &*list, &mut sel, &mut self.sort, |ui, i, col, r, it| {
                let m = if let Obj::Marker(id) = &list[i] { marks_of.get(id) } else { None };
                if !m.is_some_and(|m| super::marker_cells::show(ui, s, &q, typing, m, col, r, it)) {
                    cell(ui, s, &q, &list[i], i, col, r, it, &self.remarks)
                }
            })
        });
        s.sel = sel;
        let mid = ui.id_of("menu");
        for e in out.events {
            match e {
                ItemEvent::Selected(plain) => match s.sel.lead.clone().filter(|_| (plain || arrow) && s.sel.len() == 1) {
                    Some(Obj::Clip(c)) if !plain => s.reach(c),
                    Some(o) => s.click(o, None),
                    None => s.hold(),
                },
                // (here and now: the list takes `object.open` and `object.edit` itself, and would be handed its own command in every pass)
                ItemEvent::Open(o) => crate::verbs::object::open_object(s, ui, &o),
                ItemEvent::Rename(o) => crate::verbs::object::rename(s, ui, &o),
                ItemEvent::Verb(v) => crate::verbs::media::object(s, ui, &v),
                ItemEvent::Menu(o, _) => {
                    self.menu = o;
                    ui.open_context_menu(mid);
                }
                ItemEvent::Create(_) => {}
            }
        }
        if ui.popup_open(mid) {
            let m = self.menu.clone();
            let menu = menus::menu(ui, s, m.as_ref());
            if let Some(v) = ui.context_menu_at(mid, || menu) {
                menus::run(ui, s, m.as_ref(), &v);
            }
        }
    }
    /// Words that are in no dictionary, looked up in the background.
    fn look(&mut self, ui: &mut Ui, s: &Session, q: &SequenceRef) {
        if !self.spelling {
            return;
        }
        let mut h = StableHasher::default();
        let all: Vec<(pn_base::Id, String, String)> = q.subs.iter().flat_map(|t| t.clips.iter().map(|c| (c.id, t.language.clone(), c.gen_params.text("text").to_string()))).collect();
        all.hash(&mut h);
        // (words that are right in this project)
        let words = s.f.p.writing.words.clone();
        words.hash(&mut h);
        let bg = self.spelled.get_or_insert_with(|| crate::bg::Bg::new("spelling", 1, 4));
        let (m, _) = bg.get(&q.id, h.finish(), &ui.waker(), move || {
            let mut out = std::collections::HashMap::new();
            for (id, language, text) in &all {
                let l = if language.is_empty() { if pn_speech::language::looks_wide(text) { "zh" } else { "en" } } else { language };
                let Some(d) = pn_speech::spell::dictionary(l) else { continue };
                let w: Vec<String> = pn_speech::spell::check(text, &d, &words).into_iter().map(|m| m.word).collect();
                if !w.is_empty() {
                    out.insert(*id, w.join(", "));
                }
            }
            Ok(Arc::new(out))
        });
        if let Some(m) = m.filter(|m| !Arc::ptr_eq(m, &self.misses)) {
            (self.misses, self.list) = (m, None)
        }
    }
    /// The text in its place, how it is looked for, how often it is there, and the button that does it: the command agents use, in all subtitle tracks.
    fn replace_row(&mut self, ui: &mut Ui, s: &mut Session, q: &SequenceRef, r: &mut Rect) {
        let mut b = r.cut_t(dim::HEADER).inset2(6.0, 3.0);
        let args = |how: &[bool; 3], find: &str, with: &str| json!({"op": "replace", "find": find, "with": with, "case": how[0], "whole": how[1], "regex": how[2]});
        let key = {
            let mut h = StableHasher::default();
            (&self.search, &self.with, self.how, crate::number::number(q)).hash(&mut h);
            h.finish()
        };
        if self.count.as_ref().is_none_or(|c| c.0 != key) {
            let n = if self.search.is_empty() {
                Ok(0)
            } else {
                let mut a = args(&self.how, &self.search, &self.with);
                a["dry_run"] = json!(true);
                s.app.call(&pn_commands::Ctx::none(), "subtitle", a).map(|o| o.json["count"].as_u64().unwrap_or(0)).map_err(|e| format!("{e:#}"))
            };
            self.count = Some((key, n))
        }
        let (n, why) = match &self.count {
            Some((_, Ok(n))) => (*n, None),
            Some((_, Err(e))) => (0, Some(e.clone())),
            None => (0, None),
        };
        let label = trf("index.replace_all", &[("n", &n.to_string())]);
        let w = 96.0f32.min(b.w * 0.34);
        let why = why.or_else(|| (n == 0).then(|| tr("browser.no_match").text.to_string()));
        if Button::new(Caption::keyed("replace_all", &label)).unavailable(why.as_deref()).at(b.cut_r(w)).show(ui).clicked {
            let mut a = args(&self.how, &self.search, &self.with);
            a["label"] = json!(tr("index.replace").text);
            if let Some(o) = s.run(ui, "subtitle", a) {
                s.say(ui, trf("index.replaced", &[("n", &o.json["count"].to_string())]))
            }
        }
        b.cut_r(4.0);
        for (i, (letter, key)) in [(".*", "index.regex"), ("W", "index.whole"), ("Aa", "index.case")].into_iter().enumerate() {
            let k = 2 - i;
            if IconButton::letter(letter, Caption::keyed(key, tr(key).text)).small().on(self.how[k]).at(b.cut_r(22.0)).show(ui).clicked {
                self.how[k] = !self.how[k]
            }
        }
        b.cut_r(4.0);
        TextField::new(tr("index.with")).at(b).show(ui, &mut self.with);
    }
    fn rows(&mut self, q: &SequenceRef, p: &ProjectRef, pace: (f32, f32)) -> Arc<Vec<Obj>> {
        let mut h = StableHasher::default();
        (crate::number::number(q), crate::number::number(p), q.id, self.what, self.only, self.hue, &self.search, &self.sort, self.replacing.then_some(self.how), pace.0.to_bits(), pace.1.to_bits()).hash(&mut h);
        let key = h.finish();
        if let Some((k, v)) = &self.list {
            if *k == key {
                return v.clone();
            }
        }
        let hit = |words: &[&str]| self.search.is_empty() || find::matches(&self.search, &find::words_of(words));
        if !self.search.is_empty() {
            // (thousands of them, and each is found by what it sounds like)
            let tracks: &[TrackRef] = if self.what == SUBTITLES { &q.subs } else if self.what == 0 { &q.video } else { &q.audio };
            let clips = || tracks.iter().flat_map(|t| t.clips.iter());
            if self.what == SUBTITLES {
                pn_ui::text::latin::ahead(clips().flat_map(|c| [c.gen_params.text("text"), c.note.as_str()]))
            } else if self.what != MARKERS {
                pn_ui::text::latin::ahead(clips().flat_map(|c| [crate::objects::clip_name(c), c.note.as_str()]))
            }
        }
        let mut v: Vec<(Obj, Row)> = vec![];
        self.marks.clear();
        if self.what == MARKERS {
            for m in crate::marks::all(q).iter().filter(|m| hit(&[&m.name, &m.note, &m.keywords.join(" ")])) {
                if self.hue.is_some_and(|h| h != super::card::label_id(m.color)) {
                    continue;
                }
                self.marks.insert(m.id, m.clone());
                v.push((Obj::Marker(m.id), Row { name: m.name.clone(), track: 0, start: m.t, dur: m.dur, note: m.note.clone(), words: m.keywords.join(", ") }));
            }
        } else if self.what == SUBTITLES {
            // what is said where, with what makes it hard to read; what is to be replaced is looked for as it will be
            self.remarks.clear();
            let pattern = (self.replacing && !self.search.is_empty()).then(|| pn_commands::pattern::Pattern::new(&self.search, self.how[2], self.how[0], self.how[1]));
            for (n, t) in q.subs.iter().enumerate() {
                for c in t.clips.iter() {
                    let text = c.gen_params.text("text");
                    let there = match &pattern {
                        Some(Ok(p)) => !p.find_all(text).is_empty(),
                        Some(Err(_)) => false,
                        None => hit(&[text, &c.note]),
                    };
                    if !there {
                        continue;
                    }
                    let mut words = remarks_of(q, t, c);
                    if let Some(w) = self.misses.get(&c.id).filter(|_| self.spelling) {
                        let w = trf("index.spelling", &[("w", w)]);
                        words = if words.is_empty() { w } else { format!("{words} · {w}") };
                    }
                    if !words.is_empty() {
                        self.remarks.insert(c.id, words);
                    }
                    v.push((Obj::Clip(c.id), Row { name: text.replace('\n', " / "), track: n, start: c.start, dur: c.dur, note: c.note.clone(), words: String::new() }));
                }
            }
        } else {
            let only = ONLY[self.only.min(ONLY.len() - 1)].0;
            // what the pace of the cut says of pictures
            let mut paced: std::collections::HashMap<pn_base::Id, Vec<&str>> = Default::default();
            if self.what == 0 {
                let l = pn_model::cut_pace::Limits { long: Time::from_secs(pace.0 as f64), short: q.rate.from_frame(pace.1.round() as i64) };
                let (shots, flagged) = pn_model::cut_pace::check(q, l);
                for x in &flagged {
                    shots[x.shot].clips.iter().for_each(|c| paced.entry(*c).or_default().push(x.what.id()))
                }
            }
            let is = |c: pn_base::Id, w: &str| paced.get(&c).is_some_and(|v| v.contains(&w));
            let events = pn_commands::lists::events(q, &Default::default());
            let mut keep = std::collections::HashSet::new();
            self.remarks.clear();
            for e in &events {
                let Some(c) = e.clip else { continue };
                let words: Vec<&str> = [("through", "index.through"), ("repeated", "index.repeated"), ("offline", "index.offline")].iter().filter(|w| pn_commands::event_is(p, q, e, w.0)).map(|w| tr(w.1).text).chain([("long", "index.long"), ("short", "index.short"), ("jump_cut", "index.jump")].iter().filter(|w| is(c.id, w.0)).map(|w| tr(w.1).text)).collect();
                if !words.is_empty() {
                    self.remarks.insert(c.id, words.join(" · "));
                }
                if only.is_empty() || is(c.id, only) || pn_commands::event_is(p, q, e, only) {
                    keep.insert(c.id);
                }
            }
            // the search of the media pool: cam:zf, rating:>=4, words of names, notes and titles
            let query = pn_commands::Search::parse(&self.search);
            let hit = |c: &Clip| query.is_empty() || hit(&[&c.name, crate::objects::clip_name(c), &c.note]) || pn_commands::clip_answers(p, c, &query);
            let tracks: &[TrackRef] = if self.what == 0 { &q.video } else { &q.audio };
            if only == "gap" {
                for (n, t) in tracks.iter().enumerate() {
                    for (at, dur) in gaps(t) {
                        v.push((Obj::Gap(t.id, at), Row { name: gap_name(q, dur), track: n, start: at, dur, note: String::new(), words: String::new() }));
                    }
                }
            }
            for (n, t) in tracks.iter().enumerate() {
                for c in t.clips.iter().filter(|c| keep.contains(&c.id) && hit(c)) {
                    v.push((Obj::Clip(c.id), Row { name: crate::objects::clip_name(c).to_string(), track: n, start: c.start, dur: c.dur, note: c.note.clone(), words: String::new() }));
                }
            }
        }
        v.sort_by(|a, b| {
            for (k, desc) in &self.sort {
                let o = match k.as_str() {
                    "name" => pn_engine::files::natural_cmp(&a.1.name, &b.1.name),
                    "track" => a.1.track.cmp(&b.1.track),
                    "dur" => a.1.dur.cmp(&b.1.dur),
                    "end" => (a.1.start + a.1.dur).cmp(&(b.1.start + b.1.dur)),
                    "note" => a.1.note.cmp(&b.1.note),
                    "keys" => a.1.words.cmp(&b.1.words),
                    "cps" => a.1.cps().total_cmp(&b.1.cps()),
                    _ => a.1.start.cmp(&b.1.start),
                };
                let o = if *desc { o.reverse() } else { o };
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            a.1.track.cmp(&b.1.track)
        });
        let v = Arc::new(v.into_iter().map(|x| x.0).collect::<Vec<_>>());
        self.list = Some((key, v.clone()));
        v
    }
}
struct Row {
    name: String,
    track: usize,
    start: Time,
    dur: Time,
    note: String,
    words: String,
}
impl Row {
    fn cps(&self) -> f64 {
        cps(&self.name, self.dur)
    }
}
/// What lies between the clips of a track: where it begins, how long it is.
fn gaps(t: &pn_model::Track) -> Vec<(Time, Time)> {
    let mut at = Time::ZERO;
    let mut v = vec![];
    for c in &t.clips {
        if c.start > at {
            v.push((at, c.start - at))
        }
        at = c.end();
    }
    v
}
fn gap_name(q: &Sequence, dur: Time) -> String {
    trf("index.gap_frames", &[("n", &q.rate.to_frame_round(dur).to_string())])
}
/// Characters per second, as captions count them: letters, not spaces and punctuation.
fn cps(text: &str, dur: Time) -> f64 {
    text.chars().filter(|c| c.is_alphanumeric()).count() as f64 / dur.secs().max(1e-3)
}
/// What makes a subtitle hard to read, in the rules of its language.
fn remarks_of(q: &Sequence, t: &pn_model::Track, c: &Clip) -> String {
    let text = c.gen_params.text("text");
    let r = pn_speech::captions::rules_for(&t.language, text);
    let cap = pn_speech::rules::Cap { id: c.id, start: c.start, end: c.end(), text: text.into() };
    let found = pn_speech::rules::check(&[cap], &[], q.rate, &|_| r.clone(), &[]);
    let mut v: Vec<&str> = found
        .iter()
        .filter_map(|f| {
            Some(match f.kind.id() {
                "cps" => tr("index.too_fast").text,
                "line_length" => tr("index.too_wide").text,
                "lines" => tr("index.too_many").text,
                "short" => tr("index.too_short").text,
                "long" => tr("index.too_long").text,
                _ => return None,
            })
        })
        .collect();
    v.dedup();
    v.join(" · ")
}
fn said_end(o: &Obj, q: &Sequence) -> bool {
    matches!(o, Obj::Clip(id) if q.find(*id).is_some_and(|f| f.0.kind == TrackKind::Subtitle))
}
fn cell(ui: &mut Ui, s: &Session, q: &SequenceRef, o: &Obj, i: usize, col: &str, r: Rect, it: &ItemOut, remarks: &std::collections::HashMap<pn_base::Id, String>) {
    let t = ui.theme;
    let (one, two) = (t.promote_if(t.text_1, it.lit), t.promote_if(t.text_2, it.lit));
    let tc = |t: Time| q.rate.timecode(q.rate.to_frame_round(t), q.drop_frame);
    let num = |ui: &mut Ui, x: &str| {
        ui.draw.text_elided(r, x, N11, two, Align::Right, Elide::End);
    };
    let (start, dur, label, off) = match o {
        Obj::Clip(id) => match q.clip(*id) {
            Some(c) => (c.start, c.dur, c.label, !c.enabled),
            None => return,
        },
        Obj::Marker(id) => match crate::marks::find(q, *id) {
            Some(m) => (m.t, m.dur, m.color, false),
            None => return,
        },
        Obj::Gap(k, at) => match q.track(*k).and_then(|t| gaps(t).into_iter().find(|g| g.0 == *at)) {
            Some((at, dur)) => (at, dur, pn_model::LabelColor::None, false),
            None => return,
        },
        _ => return,
    };
    match col {
        "name" => {
            let mut c = r;
            if let Some(k) = super::card::label_color(ui.theme, label) {
                let b = c.cut_l(6.0);
                ui.draw.rrect(rect(b.x, b.cy() - 3.0, 6.0, 6.0), 1.0, k);
                c.cut_l(4.0);
            }
            let said = match o {
                // the words of a subtitle, not the beginning that names it
                Obj::Clip(id) => q.find(*id).filter(|f| f.0.kind == TrackKind::Subtitle).map(|f| f.2.gen_params.text("text").replace('\n', " / ")),
                _ => None,
            };
            let name = said.unwrap_or_else(|| if matches!(o, Obj::Gap(..)) { gap_name(q, dur) } else { s.name(o) });
            ui.draw.text_elided(c, &name, T11, if off { t.text_4 } else { one }, Align::Left, if said_end(o, q) { Elide::End } else { Elide::Middle });
        }
        "track" => {
            if let Obj::Marker(id) = o {
                // of a clip, or of the timeline
                let name = crate::marks::owner(q, *id).and_then(|c| q.clip(c)).map(|c| crate::objects::clip_name(c).to_string());
                ui.draw.text_elided(r, name.as_deref().unwrap_or(&q.name), T11, two, Align::Left, Elide::Middle);
            }
            if let Obj::Gap(k, _) = o {
                ui.draw.text_in(r, &track_label(q, *k).unwrap_or_default(), T11, two, Align::Left);
            }
            if let Obj::Clip(id) = o {
                let l = q.find(*id).and_then(|(t, _, _)| track_label(q, t.id)).unwrap_or_default();
                ui.draw.text_in(r, &l, T11, two, Align::Left);
            }
        }
        "start" => num(ui, &tc(q.start_tc + start)),
        "end" => num(ui, &tc(q.start_tc + start + dur)),
        "dur" if dur > Time::ZERO => num(ui, &tc(dur)),
        "no" => num(ui, &(i + 1).to_string()),
        "cps" => {
            if let Obj::Clip(id) = o
                && let Some(c) = q.clip(*id)
            {
                num(ui, &num!("{:.1}", cps(c.gen_params.text("text"), c.dur)))
            }
        }
        "remarks" => {
            if let Obj::Clip(id) = o {
                ui.draw.text_elided(r, remarks.get(id).map_or("", String::as_str), T11, two, Align::Left, Elide::End);
            }
        }
        "source" => {
            if let Obj::Clip(id) = o {
                if let Some((c, m)) = q.clip(*id).and_then(|c| s.f.p.media.get(&c.media).map(|m| (c, m))) {
                    let rate = m.info.tc_rate.or(m.info.video.first().map(|v| v.rate)).filter(|r| r.num > 0).unwrap_or(q.rate);
                    let from = m.info.start_tc.unwrap_or(0) + rate.to_frame_round(c.src_in);
                    num(ui, &rate.timecode(from, m.info.drop_frame));
                }
            }
        }
        "note" => {
            let n = match o {
                Obj::Clip(id) => q.clip(*id).map(|c| c.note.clone()),
                Obj::Marker(id) => crate::marks::find(q, *id).map(|m| m.note),
                _ => None,
            };
            ui.draw.text_elided(r, &n.unwrap_or_default(), T11, two, Align::Left, Elide::End);
        }
        _ => {}
    }
}
