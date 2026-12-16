//! Transcript (4.6 ED1): what the timeline, or a recording, says. A click on a word brings the playhead there; chosen words are a part of the clip
//! that says them and are taken out, corrected or placed with the same commands as everything else. All changes are commands of `pn-commands`.
use super::library;
use crate::objects::*;
use crate::session::Session;
use crate::verbs::speech;
use pn_base::{Id, StableHasher, Time};
use pn_model::*;
use pn_speech::timeline::{self, Said};
use pn_speech::{filler, search};
use pn_ui::i18n::trf;
use pn_ui::prelude::*;
use serde_json::json;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

type WidgetId = pn_ui::core::Id;
pub const STRINGS: &[pn_ui::i18n::Entry] = &[
    ("transcript.timeline", "Timeline", "时间线"),
    ("transcript.media", "Recording", "素材"),
    ("transcript.show", "Show", "显示"),
    ("transcript.none", "Nobody says anything here yet · transcribe the sound", "这里还没有文字 · 请先转写声音"),
    ("transcript.no_media", "Select a recording", "请选择一个带声音的素材"),
    ("transcript.no_sound", "This has no sound", "此素材没有声音"),
    ("transcript.words", "{n} words", "{n} 个词"),
    ("transcript.chosen", "{n} words · {t} s", "{n} 个词 · {t} 秒"),
    ("transcript.hits", "{n} found", "找到 {n} 处"),
    ("transcript.about", "{n} that sound alike", "相近 {n} 处"),
    ("transcript.fillers", "{n} fillers · {t} s", "{n} 处口头禅 · {t} 秒"),
    ("transcript.no_fillers", "No fillers", "没有口头禅"),
    ("transcript.phrases", "Also phrases", "含惯用语"),
    ("transcript.mark", "Mark", "标记"),
    ("transcript.lift", "Leave gaps", "留空"),
    ("transcript.take_out", "Remove and close", "移除并闭合"),
    ("transcript.correct", "Correct", "更正"),
    ("transcript.unsure", "{p} % sure", "把握 {p} %"),
    ("transcript.speaker", "Speaker {n}", "说话人 {n}"),
    ("transcript.who", "Whose words", "谁的话"),
    ("transcript.paragraph", "Paragraph", "段落"),
    ("transcript.move", "Move paragraph", "移动段落"),
    ("transcript.hint_move", "drag moves what is said here with picture and sound", "拖动移动这一段话及其画面和声音"),
    ("transcript.everybody", "Everybody", "所有人"),
    ("transcript.person", "Speaker", "说话人"),
    ("transcript.rename", "Rename…", "重命名…"),
    ("transcript.merge", "Merge into {n}", "合并到 {n}"),
    ("transcript.name_of", "Name of the speaker", "说话人名称"),
    ("transcript.taken", "There is somebody called that: merge into them instead", "已有同名说话人:请改用“合并到”"),
    ("transcript.language", "Language", "语言"),
    ("transcript.auto", "Language: automatic", "语言:自动"),
    ("transcript.found", "{l} (automatic)", "{l}（自动）"),
    ("transcript.use", "Use {l}", "改用{l}"),
    ("transcript.about_s", "{n} words · about {t} s", "{n} 个词 · 约 {t} 秒"),
    ("transcript.estimated", "Its time is estimated", "时间为估算"),
    ("transcript.listen", "The times of these words are estimated · listen to the cut", "这些词的时间是估算的 · 请听一下剪切处"),
    ("transcript.no_panel", "No words are chosen in the transcript", "文本中没有选中的词"),
];
/// Show the fillers of the timeline before they are removed.
pub struct ShowFillers;
/// Height of a line of words; words are 13 pt.
const LINE: f32 = 22.0;
const PAD: f32 = 10.0;
const WORD: Font = T13.weight(400);

/// What is shown, made anew when the project changes.
struct Text {
    key: u64,
    words: Arc<Vec<Said>>,
    /// Media that is shown, 0 = the timeline.
    media: Id,
    names: Vec<(Range<usize>, String)>,
    /// The recordings that say it, with their streams.
    of: Vec<(Id, u32)>,
}
enum Line {
    /// Paragraph: first word.
    Head(usize),
    /// Words with their left edges.
    Words(Range<usize>, Vec<(f32, f32)>),
}
#[derive(Default)]
pub struct Transcripts {
    what: usize,
    search: String,
    field: Option<WidgetId>,
    text: Option<Text>,
    lines: Option<(u64, Arc<Vec<Line>>)>,
    /// Chosen words in the order in which they were chosen, and where the choice began.
    chosen: Vec<Range<usize>>,
    anchor: Option<usize>,
    /// What they belong to: the words change, the choice goes.
    chosen_of: u64,
    /// The speaker whose words are shown; "" = everybody's.
    who: String,
    /// The name of the chosen speaker, while it is written.
    named: Option<(String, bool)>,
    /// The paragraph that is carried, and the word in front of which it would be put down.
    carried: Option<(Range<usize>, Option<usize>)>,
    /// Where the words lie that were carried by keys: they are chosen when the words are read anew.
    moved: Option<Range<usize>>,
    edit: Option<(Range<usize>, String, bool)>,
    fillers: Option<(u64, bool, Arc<Vec<Range<usize>>>)>,
    /// What is found; whether the words are only about those that were asked for.
    hits: Option<(u64, Arc<Vec<Range<usize>>>, bool)>,
    hit: usize,
    /// The playhead went to that one.
    went: bool,
    /// Word that was shown to be under the playhead.
    followed: Option<usize>,
    /// The word that a key has gone to: it comes into view.
    gone_to: Option<usize>,
}
/// The language that recordings are listened to in: found out, or one of those on this Mac.
fn language(ui: &mut Ui, r: Rect) {
    let all = speech::languages(ui);
    if all.is_empty() {
        return;
    }
    let mut items = vec![Choice::new("auto", tr("transcript.auto").text)];
    items.extend(all.iter().map(|l| Choice::new(&l.0, &l.1)));
    let kept = ui.persist.get(speech::LANGUAGE).unwrap_or("").to_string();
    let mut i = all.iter().position(|l| l.0 == kept).map_or(0, |i| i + 1);
    if Dropdown::new(Caption::keyed("language", tr("transcript.language").text), &items).at(r).show(ui, &mut i).changed {
        ui.persist.set(speech::LANGUAGE, i.checked_sub(1).map_or("", |i| all[i].0.as_str()));
    }
}
fn hash(f: impl FnOnce(&mut StableHasher)) -> u64 {
    let mut h = StableHasher::default();
    f(&mut h);
    h.finish()
}
impl Transcripts {
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let mut r = area;
        let t = ui.theme;
        speech::look(ui, s);
        if !ui.drain::<ShowFillers>().is_empty() {
            (self.what, self.fillers) = (0, Some((0, false, Arc::default())));
        }
        let bar = r.cut_t(dim::HEADER);
        let hair = ui.draw.hair();
        ui.draw.rect(rect(bar.x, bar.b() - hair, bar.w, hair), t.line_soft);
        let mut b = bar.inset2(6.0, 3.0);
        let names = [Choice::new("timeline", tr("transcript.timeline").text), Choice::new("media", tr("transcript.media").text)];
        let w = Segmented::width(ui, &names);
        let mut what = self.what;
        if w + 66.0 <= b.w {
            Segmented::new(Caption::keyed("show", tr("index.show").text), &names).at(b.cut_l(w)).show(ui, &mut what);
        } else {
            Dropdown::new(Caption::keyed("show", tr("transcript.show").text), &names)
                .at(b.cut_l((b.w * 0.5).min(120.0)))
                .show(ui, &mut what);
        }
        if what != self.what {
            self.what = what;
            self.clear();
        }
        b.cut_l(6.0);
        library::find_command(ui, area, self.field);
        // Return; a press somewhere else ends it as well and goes nowhere
        let back = ui.input.peek_key().is_some_and(|k| k.key == Key::Enter);
        let o = SearchField::new("search").at(b).placeholder(tr("ui.search").text).show(ui, &mut self.search);
        self.field = Some(o.id);
        let next = o.ended && !o.cancelled && back;
        // what a recording in progress says is not shown yet
        self.banner(ui, s, &mut r);
        if !self.read(s) {
            let (icon, text, cmds): (_, _, &[&str]) = match (self.what, s.seq().is_some()) {
                (0, false) => ("timeline", "shell.no_timeline", &["timeline.new"]),
                (1, _) if self.media(s).is_none() => ("music", "transcript.no_media", &[]),
                _ => ("subtitle", "transcript.none", &["transcript.create"]),
            };
            if !cmds.is_empty() && icon == "subtitle" {
                let row = r.cut_b(30.0).inset2(8.0, 4.0);
                language(ui, row)
            }
            return EmptyState { icon, text: tr(text).text, hint: "", cmds }.show(ui, r);
        }
        let Some(x) = &self.text else { return };
        let (words, key, media) = (x.words.clone(), x.key, x.media);
        if self.chosen_of != key {
            self.clear();
            self.chosen_of = key;
            if let Some(r) = self.moved.take().filter(|r| r.end <= words.len()) {
                self.anchor = Some(r.start);
                self.go(ui, s, &words, media, r.start);
                self.chosen = vec![r]
            }
        }
        let here = matches!(s.sel.lead, Some(Obj::Clip(c)) if self.chosen.iter().any(|r| words[r.start].clip == c));
        if media == 0 && !self.chosen.is_empty() && (!here || s.chosen_by_hand()) {
            // something else was selected
            self.clear()
        }
        self.tongue(ui, s, &mut r);
        self.filler_bar(ui, s, &words, &mut r);
        self.whose(ui, s, &mut r);
        let mut hits = self.found(&words);
        if !self.who.is_empty() {
            let shown = self.shown();
            hits = Arc::new(hits.iter().filter(|h| shown.iter().any(|r| r.start <= h.start && h.end <= r.end)).cloned().collect())
        }
        if next && !hits.is_empty() {
            self.hit = if self.went { (self.hit + 1) % hits.len() } else { 0 };
            self.went = true;
            // the next Return goes on
            ui.set_focus(o.id, false);
            self.go(ui, s, &words, media, hits[self.hit].start);
        }
        let mut foot = r.cut_b(26.0);
        self.body(ui, s, &words, media, &hits, r);
        ui.draw.rect(rect(foot.x, foot.y, foot.w, hair), t.line_soft);
        self.foot(ui, s, &words, media, &hits, &mut foot);
        self.commands(ui, s, &words, media);
    }
    fn clear(&mut self) {
        self.chosen.clear();
        self.anchor = None;
        self.edit = None
    }
    /// The recording that is shown: the selected one, else the one the target plays.
    fn media(&self, s: &Session) -> Option<Id> {
        let one = s.ids(Kind::Media).first().copied().or_else(|| s.target_clip().filter(|c| c.kind == ClipKind::Media).map(|c| c.media));
        one.filter(|m| s.f.p.media.get(m).is_some_and(|m| m.info.has_audio()))
    }
    /// Reads the words when they may have changed; false when there are none.
    fn read(&mut self, s: &Session) -> bool {
        let p = &s.f.p;
        let media = if self.what == 1 { self.media(s).unwrap_or(0) } else { 0 };
        if self.what == 1 && media == 0 {
            self.text = None;
            return false;
        }
        let key = hash(|h| {
            (self.what, media, p.active_sequence).hash(h);
            if media == 0 {
                s.seq().map(|q| crate::number::number(q)).hash(h);
                // transcripts and the timelines inside
                p.media.values().flat_map(|m| m.heard()).for_each(|t| (crate::number::number(t)).hash(h));
                // (one that is not read is as its file has it: what changes is read)
                p.sequences.len().hash(h);
                p.sequences.loaded().for_each(|(_, q)| (crate::number::number(q)).hash(h));
            } else {
                p.media.get(&media).into_iter().flat_map(|m| m.heard()).for_each(|t| (crate::number::number(t)).hash(h));
            }
        });
        if self.text.as_ref().is_none_or(|t| t.key != key) {
            let words = if media == 0 {
                s.seq().map(|q| timeline::said(p, q, true)).unwrap_or_default()
            } else {
                p.media.get(&media).and_then(|m| m.heard().next()).map(|t| timeline::of_transcript(media, t)).unwrap_or_default()
            };
            let name = |w: &Said| match p.media.get(&w.media).and_then(|m| m.transcript(w.stream)).and_then(|t| t.speaker(w.speaker)) {
                Some(k) if !k.name.is_empty() => k.name.clone(),
                Some(k) => trf("transcript.speaker", &[("n", &k.id.to_string())]),
                None => String::new(),
            };
            let names = timeline::paragraphs(&words).into_iter().map(|r| (r.clone(), name(&words[r.start]))).collect();
            // the same words at other times keep what is chosen
            let same = self.text.as_ref().is_some_and(|t| {
                t.media == media
                    && t.words.len() == words.len()
                    && t.words.iter().zip(&words).all(|(a, b)| (a.media, a.word, &a.text) == (b.media, b.word, &b.text))
            });
            if same && self.chosen_of == self.text.as_ref().map_or(0, |t| t.key) {
                self.chosen_of = key
            }
            let mut of: Vec<(Id, u32)> = words.iter().map(|w| (w.media, w.stream)).collect();
            of.sort_unstable();
            of.dedup();
            self.text = Some(Text { key, words: Arc::new(words), media, names, of });
            self.lines = None
        }
        self.text.as_ref().is_some_and(|t| !t.words.is_empty())
    }
    /// The language that is written here: of recordings for which it was found out (`language=auto`), or of the one that is shown. Another one is one press, and listens
    /// again.
    fn tongue(&mut self, ui: &mut Ui, s: &mut Session, r: &mut Rect) {
        let Some(x) = self.text.as_ref().filter(|_| speech::listening(ui).is_none()) else { return };
        let opened = s.app.engine.doc.opened();
        let now = |m: Id, st: u32| s.f.p.media.get(&m).and_then(|m| m.transcript(st)).map(|t| t.language.clone());
        let mut found: Vec<pn_commands::tools::As> = x.of.iter().filter_map(|(m, st)| s.app.heard_as.of(opened, *m, *st)).filter(|a| now(a.media, a.stream).as_ref() == Some(&a.language)).collect();
        // (those that were listened to last, and are in one language)
        found.sort_by_key(|a| std::cmp::Reverse(a.call));
        if let Some(f) = found.first().cloned() {
            found.retain(|a| (a.call, a.stream, &a.language) == (f.call, f.stream, &f.language))
        }
        let auto = !found.is_empty();
        let (of, stream, language, next) = match (found.first(), x.of.first()) {
            (Some(f), _) => (found.iter().map(|a| a.media).collect::<Vec<_>>(), f.stream, f.language.clone(), f.next.clone()),
            (None, Some((m, st))) if x.media != 0 => (vec![*m], *st, now(*m, *st).unwrap_or_default(), None),
            _ => return,
        };
        let name = |l: &pn_speech::Language| pn_ui::i18n::pick(&l.en, &l.zh).to_string();
        // (in the language of the interface as it is now)
        let others: Vec<(String, String)> = speech::languages(ui).into_iter().filter(|l| l.0 != language).map(|(id, n)| { let n = pn_speech::Language::find(&id).map_or(n, |l| name(&l)); (id, n) }).collect();
        let Some(l) = pn_speech::Language::find(&language).filter(|_| !others.is_empty()) else { return };
        let mut row = r.cut_t(28.0).inset2(6.0, 3.0);
        ui.push_scope("tongue");
        let mut take = None;
        if auto {
            if IconButton::new("close", tr("ui.close")).at(row.cut_r(21.0)).show(ui).clicked {
                found.iter().for_each(|a| s.app.heard_as.forget(opened, a.media, a.stream));
                ui.repaint()
            }
            row.cut_r(4.0);
            let other = others.iter().find(|o| Some(&o.0) == next.as_ref()).unwrap_or(&others[0]);
            let text = trf("transcript.use", &[("l", &other.1)]);
            let w = (ui.draw.text.width(&text, T11.weight(500)) + 20.0).ceil().min(row.w * 0.6);
            if Button::new(Caption::keyed("use", &text)).at(row.cut_r(w)).show(ui).clicked {
                take = Some(other.0.clone())
            }
            row.cut_r(4.0);
        }
        let name = name(&l);
        let name = if auto { trf("transcript.found", &[("l", &name)]) } else { name };
        let mut items = vec![Choice::new(&language, &name)];
        items.extend(others.iter().map(|o| Choice::new(&o.0, &o.1)));
        let mut i = 0;
        if Dropdown::new(Caption::keyed("language", tr("transcript.language").text), &items).at(row).show(ui, &mut i).changed && i > 0 {
            take = Some(others[i - 1].0.clone())
        }
        ui.pop_scope();
        if let Some(l) = take {
            speech::again(s, ui, &of, stream, &l, &language)
        }
    }
    /// Whose words are shown, where several people speak.
    fn whose(&mut self, ui: &mut Ui, s: &mut Session, r: &mut Rect) {
        let Some(x) = &self.text else { return };
        let mut all: Vec<String> = vec![];
        for (_, n) in x.names.iter().filter(|n| !n.1.is_empty()) {
            if !all.contains(n) {
                all.push(n.clone())
            }
        }
        // (somebody who has gone, or has another name now)
        if !self.who.is_empty() && !all.contains(&self.who) {
            self.who.clear();
            self.lines = None
        }
        if all.is_empty() || all.len() < 2 && self.who.is_empty() {
            return;
        }
        let mut row = r.cut_t(28.0).inset2(6.0, 3.0);
        if let Some((text, fresh)) = &mut self.named {
            let f = TextField::new(tr("transcript.name_of")).at(row).show(ui, text);
            if std::mem::take(fresh) {
                ui.set_focus(f.id, false);
            } else if f.ended || f.cancelled || f.focus_lost {
                let name = text.trim().to_string();
                self.named = None;
                if !f.cancelled && !name.is_empty() && name != self.who {
                    if all.contains(&name) {
                        ui.say(tr("transcript.taken").text);
                    } else {
                        self.name_them(ui, s, &name);
                    }
                }
            }
            return;
        }
        let more = (!self.who.is_empty()).then(|| row.cut_r(24.0));
        let mut items = vec![Choice::new("", tr("transcript.everybody").text)];
        items.extend(all.iter().map(|n| Choice::new(n, n)));
        let mut i = all.iter().position(|n| *n == self.who).map_or(0, |i| i + 1);
        if Dropdown::new(Caption::keyed("speaker", tr("transcript.who").text), &items).at(row).show(ui, &mut i).changed {
            self.who = i.checked_sub(1).map_or(String::new(), |i| all[i].clone());
            self.lines = None;
            self.clear();
            ui.repaint()
        }
        let Some(b) = more else { return };
        let o = IconButton::new("more", Caption::keyed("person", tr("transcript.person").text)).at(b).show(ui);
        let others: Vec<String> = all.iter().filter(|n| **n != self.who).cloned().collect();
        let menu = || {
            let mut m = Menu::new().item("rename", tr("transcript.rename").text);
            for (i, n) in others.iter().enumerate() {
                m = if i == 0 { m.sep() } else { m }.item(&format!("into{i}"), &trf("transcript.merge", &[("n", n)]));
            }
            m
        };
        match ui.menu_button(&o, menu) {
            Some(x) if x == "rename" => self.named = Some((self.who.clone(), true)),
            Some(x) => {
                if let Some(n) = x.strip_prefix("into").and_then(|i| i.parse::<usize>().ok()).and_then(|i| others.get(i)) {
                    self.merge_into(ui, s, n)
                }
            }
            None => {}
        }
    }
    /// The chosen speaker as transcripts know them: media, stream, number. (People of one name in several recordings are one here.)
    fn them(&self, s: &Session, name: &str) -> Vec<(Id, u32, u32)> {
        let Some(x) = &self.text else { return vec![] };
        let mut v: Vec<(Id, u32, u32)> = x.names.iter().filter(|n| n.1 == name).map(|n| &x.words[n.0.start]).map(|w| (w.media, w.stream, w.speaker)).collect();
        v.sort_unstable();
        v.dedup();
        v.retain(|k| s.f.p.media.get(&k.0).and_then(|m| m.transcript(k.1)).is_some_and(|t| t.speaker(k.2).is_some()));
        v
    }
    fn name_them(&mut self, ui: &mut Ui, s: &mut Session, name: &str) {
        let ops = self.them(s, &self.who.clone()).into_iter().map(|(m, stream, k)| json!({"op": "speaker", "id": format!("media:{m}"), "stream": stream, "speaker": k, "name": name})).collect();
        if self.say(ui, s, tr("transcript.rename").text.trim_end_matches('…'), ops) {
            self.who = name.to_string();
            self.lines = None
        }
    }
    fn merge_into(&mut self, ui: &mut Ui, s: &mut Session, name: &str) {
        // in a recording of both the words go to the other; where the other is not, they get the name
        let (from, to) = (self.them(s, &self.who.clone()), self.them(s, name));
        let label = trf("transcript.merge", &[("n", name)]);
        let ops = from
            .into_iter()
            .map(|(m, stream, k)| {
                let into = to.iter().find(|t| (t.0, t.1) == (m, stream) && t.2 != k).map(|t| t.2);
                let mut o = json!({"op": "speaker", "id": format!("media:{m}"), "stream": stream, "speaker": k});
                match into {
                    Some(i) => o["into"] = json!(i),
                    None => o["name"] = json!(name),
                }
                o
            })
            .collect();
        if self.say(ui, s, &label, ops) {
            self.who = name.to_string();
            self.lines = None
        }
    }
    /// One step of it, whatever there are.
    fn say(&mut self, ui: &mut Ui, s: &mut Session, label: &str, ops: Vec<serde_json::Value>) -> bool {
        match ops.len() {
            0 => false,
            1 => {
                let mut a = ops.into_iter().next().unwrap_or_default();
                a["label"] = json!(label);
                s.run(ui, "transcript", a).is_some()
            }
            _ => s.run(ui, "batch", json!({"ops": ops.into_iter().map(|a| json!({"tool": "transcript", "args": a})).collect::<Vec<_>>(), "label": label})).is_some(),
        }
    }
    /// The words that are shown.
    fn shown(&self) -> Vec<Range<usize>> {
        self.text.iter().flat_map(|x| &x.names).filter(|n| self.who.is_empty() || n.1 == self.who).map(|n| n.0.clone()).collect()
    }
    /// The chosen words, in the order in which they were chosen, without those in between that are not shown.
    fn picked(&self) -> Vec<Range<usize>> {
        if self.who.is_empty() {
            return self.chosen.clone();
        }
        let shown = self.shown();
        self.chosen.iter().flat_map(|c| shown.iter().map(|s| s.start.max(c.start)..s.end.min(c.end)).filter(|r| r.end > r.start).collect::<Vec<_>>()).collect()
    }
    /// Permission, missing languages, work in progress.
    fn banner(&mut self, ui: &mut Ui, s: &mut Session, r: &mut Rect) {
        if let Some(task) = speech::listening(ui) {
            let row = r.cut_t(28.0).inset2(8.0, 3.0);
            return crate::verbs::vision::progress(ui, &task, row);
        }
        let Some((text, cmd)) = speech::missing(ui, s) else { return };
        let t = ui.theme;
        let row = r.cut_t(30.0);
        ui.draw.rect(row, t.bg_raised);
        let mut row = row.inset2(8.0, 4.0);
        if let Some(c) = cmd {
            let w = (ui.draw.text.width(&ui.cmds.label(c), T11.weight(500)) + 24.0).ceil();
            Button::cmd(c).at(row.cut_r(w)).show(ui);
            row.cut_r(8.0);
        }
        let i = row.cut_l(16.0);
        ui.draw.icon(i, "info", 14.0, t.text_2);
        row.cut_l(6.0);
        ui.draw.text_elided(row, &text, T11, t.text_2, Align::Left, Elide::End);
        let o = ui.interact(row, ui.id_of("missing"), Sense::HOVER);
        ui.tooltip(&o, &text, None, None);
        ui.node(pn_ui::prelude::Id::NONE, "missing", row, Role::Text, &text, |_| {});
    }
    fn found(&mut self, words: &Arc<Vec<Said>>) -> Arc<Vec<Range<usize>>> {
        let key = hash(|h| (crate::number::number(words), &self.search).hash(h));
        if let Some((_, v, _)) = self.hits.as_ref().filter(|h| h.0 == key) {
            return v.clone();
        }
        let find = |fuzzy: bool| -> Vec<Range<usize>> { search::Index::of(words).find(&self.search, fuzzy).into_iter().map(|h| h.words).collect() };
        let exact = if self.search.trim().is_empty() { vec![] } else { find(false) };
        // nothing is said so: what is about the same
        let about = exact.is_empty() && !self.search.trim().is_empty();
        let v = Arc::new(if about { find(true) } else { exact });
        self.hits = Some((key, v.clone(), about && !v.is_empty()));
        (self.hit, self.went) = (usize::MAX, false);
        v
    }
    fn filler_bar(&mut self, ui: &mut Ui, s: &mut Session, words: &Arc<Vec<Said>>, r: &mut Rect) {
        let Some((key, phrases, found)) = &mut self.fillers else { return };
        let now = hash(|h| (crate::number::number(words), *phrases).hash(h));
        if *key != now {
            *key = now;
            *found = Arc::new(filler::find(words, &filler::tongues(&s.f.p), *phrases, false, &[]).into_iter().map(|f| f.from..f.to).collect())
        }
        let (mut close, mut act) = (false, None);
        let secs: f64 = found.iter().map(|r| (words[r.end - 1].end - words[r.start].start).secs()).sum();
        let n = found.len();
        let t = ui.theme;
        let mut two = r.cut_t(54.0);
        ui.draw.rect(two, t.bg_raised);
        let mut row = two.cut_t(27.0).inset2(8.0, 3.0);
        if IconButton::new("close", tr("ui.close")).at(row.cut_r(21.0)).show(ui).clicked {
            close = true
        }
        let text = if n == 0 {
            tr("transcript.no_fillers").text.to_string()
        } else {
            trf("transcript.fillers", &[("n", &n.to_string()), ("t", &num!("{secs:.1}"))])
        };
        ui.draw.text_elided(row, &text, T11, t.text_1, Align::Left, Elide::End);
        let mut row = two.inset2(8.0, 2.0);
        let mut on = *phrases;
        let w = ui.draw.text.width(tr("transcript.phrases").text, T11).ceil() + 40.0;
        Toggle::new(tr("transcript.phrases")).at(row.cut_l(w)).show(ui, &mut on);
        *phrases = on;
        for (k, name) in [("delete", "transcript.take_out"), ("lift", "transcript.lift"), ("mark", "transcript.mark")] {
            let w = (ui.draw.text.width(tr(name).text, T11.weight(500)) + 20.0).ceil();
            if n == 0 || w > row.w {
                continue;
            }
            if Button::new(tr(name)).at(row.cut_r(w)).show(ui).clicked {
                act = Some(k)
            }
            row.cut_r(4.0);
        }
        let with = *phrases;
        if let Some(k) = act {
            let label = ui.cmds.label("transcript.fillers");
            s.run(ui, "transcript", json!({"op": "fillers", "phrases": with, "action": k, "label": label}));
            close = true
        }
        if close {
            self.fillers = None
        }
    }
    /// Words in lines of the width, each paragraph with a head.
    fn layout(&mut self, ui: &mut Ui, w: f32) -> Arc<Vec<Line>> {
        let Some(x) = &self.text else { return Arc::default() };
        let key = hash(|h| (x.key, w.to_bits(), &self.who).hash(h));
        if let Some((_, v)) = self.lines.as_ref().filter(|l| l.0 == key) {
            return v.clone();
        }
        let space = ui.draw.text.width(" ", WORD).max(3.0);
        let mut out = vec![];
        for (r, _) in x.names.iter().filter(|n| self.who.is_empty() || n.1 == self.who) {
            out.push(Line::Head(r.start));
            let (mut from, mut at, mut row) = (r.start, 0.0f32, vec![]);
            for i in r.clone() {
                let ww = ui.draw.text.width(&x.words[i].text, WORD);
                let gap = if i > from && pn_model::transcript::spaced(&x.words[i - 1].text, &x.words[i].text) { space } else { 0.0 };
                if i > from && at + gap + ww > w {
                    out.push(Line::Words(from..i, std::mem::take(&mut row)));
                    (from, at) = (i, 0.0);
                } else {
                    at += gap
                }
                row.push((at, ww));
                at += ww
            }
            out.push(Line::Words(from..r.end, row))
        }
        let v = Arc::new(out);
        self.lines = Some((key, v.clone()));
        v
    }
    fn body(&mut self, ui: &mut Ui, s: &mut Session, words: &Arc<Vec<Said>>, media: Id, hits: &[Range<usize>], r: Rect) {
        let t = ui.theme;
        let lines = self.layout(ui, (r.w - 2.0 * PAD - 8.0).max(40.0));
        let names = self.text.as_ref().map(|t| t.names.clone()).unwrap_or_default();
        let here =
            (media == 0).then(|| words.partition_point(|w| w.end <= s.f.t)).filter(|i| words.get(*i).is_some_and(|w| w.start <= s.f.t));
        // the list follows the playhead, and what was found
        let wanted = match here {
            Some(i) if s.f.playing && self.followed != Some(i) => Some(i),
            _ => std::mem::take(&mut self.hit_to_show(hits)),
        };
        self.followed = here;
        let line_of = |i: usize| lines.iter().position(|l| matches!(l, Line::Words(r, _) if r.contains(&i)));
        let reveal = std::mem::take(&mut self.gone_to).or(wanted).and_then(line_of);
        let in_hit: HashSet<usize> = hits.iter().flat_map(|r| r.clone()).collect();
        let off: HashSet<usize> = self.fillers.iter().flat_map(|f| f.2.iter().cloned()).flatten().collect();
        let chosen: HashSet<usize> = self.picked().into_iter().flatten().collect();
        let (mut press, mut reach, mut open, mut menu) = (None, None, None, None);
        let rate = s.rate();
        let start_tc = if media == 0 { s.seq().map_or(Time::ZERO, |q| q.start_tc) } else { Time::ZERO };
        let mouse = ui.input.mouse;
        let down = ui.input.down[0];
        let editing = self.edit.as_ref().map(|e| e.0.clone());
        let view = r;
        // paragraphs of the timeline are carried by their heads
        let carries = media == 0 && editing.is_none();
        let (mut heads, mut last): (Vec<(usize, f32)>, f32) = (vec![], r.y);
        let mut carried = self.carried.take();
        let mut dropped = None;
        VirtualList::new("words", lines.len(), LINE).pad(4.0).reveal(reveal).show(ui, r, |ui, row, r| match &lines[row] {
            Line::Head(i) => {
                heads.push((*i, r.y));
                last = r.b();
                let mut c = rect(r.x + PAD, r.y + 4.0, r.w - 2.0 * PAD, r.h - 4.0);
                let par = names.iter().find(|n| n.0.start == *i).map(|n| n.0.clone());
                if let (true, Some(par)) = (carries, par) {
                    let id = ui.make_id(("head", *i));
                    let o = ui.interact(c, id, Sense::DRAG);
                    let mine = carried.as_ref().is_some_and(|k| k.0 == par);
                    if o.hovered || mine {
                        ui.draw.rrect(c.inset2(-4.0, 0.0), R2, if mine { t.accent_24 } else { t.bg_hover });
                        ui.set_hint(&format!("{} · {}", tr("transcript.paragraph").text, tr("transcript.hint_move").text));
                    }
                    if o.drag_started && o.button == MouseButton::Left {
                        carried = Some((par.clone(), None));
                    }
                    if mine && o.drag_ended {
                        dropped = carried.take();
                    }
                    ui.node(id, format!("paragraph.{i}"), c, Role::Button, tr("transcript.paragraph").text, |_| {});
                }
                let tc = rate.timecode(rate.to_frame_round(start_tc + words[*i].start), false);
                let w = ui.draw.text.width(&tc, N10).ceil();
                ui.draw.text_in(c.cut_l(w), &tc, N10, t.text_3, Align::Left);
                c.cut_l(8.0);
                if let Some((_, n)) = names.iter().find(|n| n.0.start == *i) {
                    ui.draw.text_elided(c, n, T11.weight(500), t.text_2, Align::Left, Elide::End);
                }
            }
            Line::Words(range, at) => {
                last = last.max(r.b());
                for (k, i) in range.clone().enumerate() {
                    let (x, w) = at[k];
                    let b = rect(r.x + PAD + x, r.y, w, r.h);
                    let word = &words[i];
                    let id = ui.make_id(("word", i));
                    let o = ui.interact(b.inset2(-1.5, 0.0), id, Sense::CLICK | Sense::DRAG);
                    if chosen.contains(&i) {
                        // one field through neighbouring words
                        let next = chosen.contains(&(i + 1)) && i + 1 < range.end;
                        let right = if next { r.x + PAD + at[k + 1].0 } else { b.r() };
                        ui.draw.rect(rect(b.x - 1.0, b.y + 1.0, right - b.x + 1.0, b.h - 2.0), t.accent_24);
                    } else if in_hit.contains(&i) {
                        ui.draw.rrect(rect(b.x - 1.0, b.y + 2.0, b.w + 2.0, b.h - 4.0), R2, t.accent.fade(0.22));
                    } else if o.hovered {
                        ui.draw.rrect(rect(b.x - 1.0, b.y + 2.0, b.w + 2.0, b.h - 4.0), R2, t.bg_hover);
                    }
                    let gone = off.contains(&i);
                    let sure = word.confidence == 0.0 || word.confidence >= 0.5;
                    let ink = if gone {
                        t.text_4
                    } else if sure {
                        t.text_1
                    } else {
                        t.text_2
                    };
                    ui.draw.text_in(rect(b.x, b.y, b.w + 4.0, b.h), &word.text, WORD, ink, Align::Left);
                    let hair = ui.draw.hair();
                    if gone {
                        ui.draw.rect(rect(b.x, (b.cy() + 1.0).round(), b.w, hair), t.text_2);
                    } else if !sure {
                        // unsure: dotted below
                        let mut x = b.x;
                        while x < b.r() - 1.0 {
                            ui.draw.rect(rect(x, b.b() - 3.0, 1.5, hair), t.text_3);
                            x += 4.0
                        }
                        let p = (word.confidence * 100.0).round();
                        ui.tooltip(&o, &trf("transcript.unsure", &[("p", &p.to_string())]), None, None);
                    } else if word.estimated {
                        ui.tooltip(&o, tr("transcript.estimated").text, None, None);
                    }
                    if here == Some(i) {
                        ui.draw.rect(rect(b.x, b.b() - 2.0, b.w, 2.0), t.accent);
                    }
                    if o.pressed && !o.double_clicked {
                        press = Some(i)
                    }
                    if o.double_clicked {
                        open = Some(i)
                    }
                    if o.right_clicked {
                        menu = Some(i)
                    }
                    if down && b.inset2(-3.0, 0.0).contains(mouse) {
                        reach = Some(i)
                    }
                    ui.node(id, format!("w{i}"), b, Role::Button, &word.text, |_| {});
                }
            }
        });
        if let Some((par, to)) = &mut carried {
            if ui.input.take(Mods::NONE, Key::Escape) {
                ui.release();
                carried = None
            } else {
                // the boundary between paragraphs that is nearest: of those that are shown, and the end
                let end = heads.last().map_or(0, |h| names.iter().find(|n| n.0.start == h.0).map_or(words.len(), |n| n.0.end));
                let near = heads.iter().map(|h| (h.0, h.1 + 2.0)).chain([(end, last)]).min_by(|a, b| (a.1 - mouse.y).abs().total_cmp(&(b.1 - mouse.y).abs()));
                *to = near.map(|n| n.0).filter(|n| *n != par.start && *n != par.end);
                if let (Some((_, y)), true) = (near, to.is_some()) {
                    ui.draw.rect(rect(view.x + PAD, y.clamp(view.y, view.b() - 2.0), view.w - 2.0 * PAD, 2.0), t.accent);
                }
                ui.repaint()
            }
        }
        self.carried = carried;
        if let Some((par, Some(to))) = dropped {
            let label = tr("transcript.move").text;
            let before = if to >= words.len() { json!("end") } else { json!(to) };
            if s.run(ui, "transcript", json!({"op": "move", "words": [par.start, par.end - 1], "before": before, "label": label})).is_some() {
                self.clear()
            }
        }
        let mut mods = ui.input.mods;
        // by keys: the words are one stop, the arrows go from word to word
        let stop = ui.id_of("text");
        if !words.is_empty() {
            ui.list_stop(stop, view);
        }
        if ui.list_with_keys() == Some(stop) && editing.is_none() {
            const KEYS: [(&str, i64, bool); 6] = [("selection.prev", -1, false), ("selection.next", 1, false), ("selection.first", i64::MIN, false), ("selection.last", i64::MAX, false), ("selection.extendPrev", -1, true), ("selection.extendNext", 1, true)];
            for (id, by, more) in KEYS {
                if !ui.command(id) {
                    continue;
                }
                let last = words.len() as i64 - 1;
                // from where it stands: the end that is not the anchor
                let from = self.chosen.last().map(|r| if self.anchor == Some(r.start) { r.end as i64 - 1 } else { r.start as i64 });
                let to = match (by, from) {
                    (i64::MIN, _) => 0,
                    (i64::MAX, _) => last,
                    (_, Some(f)) => (f + by).clamp(0, last),
                    // nothing is chosen: the word at the playhead, else the first
                    (_, None) => here.map_or(0, |h| h as i64),
                };
                press = Some(to as usize);
                self.gone_to = press;
                mods = if more { Mods::SHIFT } else { Mods::NONE };
            }
            // `[` and `]` carry what is chosen (one word: its paragraph, as its head carries it) to the next boundary of a paragraph before and behind it
            let unit = self.chosen.last().filter(|_| media == 0).and_then(|r| if r.len() > 1 { Some(r.clone()) } else { names.iter().map(|n| &n.0).find(|n| n.contains(&r.start)).cloned() });
            if let Some(unit) = unit {
                let by = ui.list_nudged(stop);
                let back = names.iter().map(|n| n.0.start).filter(|x| *x < unit.start).max();
                let to = if by < 0.0 { back } else { names.iter().map(|n| n.0.end).filter(|x| *x > unit.end).min() };
                if let (true, Some(to)) = (by != 0.0, to) {
                    let before = if to >= words.len() { json!("end") } else { json!(to) };
                    let start = if by < 0.0 { to } else { to - unit.len() };
                    self.moved = Some(start..start + unit.len());
                    if s.run(ui, "transcript", json!({"op": "move", "words": [unit.start, unit.end - 1], "before": before, "label": tr("transcript.move").text})).is_none() {
                        self.moved = None
                    }
                }
            }
        }
        if let Some(i) = press {
            let new = match self.anchor.filter(|_| mods.shift()) {
                Some(a) => a.min(i)..a.max(i) + 1,
                None => {
                    self.anchor = Some(i);
                    i..i + 1
                }
            };
            if mods.shift() {
                self.chosen.pop();
                self.chosen.push(new)
            } else if mods.cmd() {
                // several in the order in which they are pressed; again takes one away
                match self.chosen.iter().position(|r| r.contains(&i)) {
                    Some(k) => drop(self.chosen.remove(k)),
                    None => self.chosen.push(new),
                }
            } else {
                self.chosen = vec![new];
                self.go(ui, s, words, media, i);
            }
            self.edit = None;
            ui.repaint()
        } else if let (Some(i), Some(a)) = (reach, self.anchor) {
            // dragging over words
            if let Some(l) = self.chosen.last_mut().filter(|_| editing.is_none()) {
                let n = a.min(i)..a.max(i) + 1;
                if *l != n && (l.contains(&a) || l.end == a + 1) {
                    *l = n;
                    ui.repaint()
                }
            }
        }
        if let Some(i) = open {
            self.begin_edit(words, i..i + 1)
        }
        let mid = ui.id_of("menu");
        if let Some(i) = menu {
            if !chosen.contains(&i) {
                self.chosen.splice(.., [i..i + 1]);
                self.anchor = Some(i);
                self.go(ui, s, words, media, i)
            }
            ui.open_context_menu(mid)
        }
        if ui.popup_open(mid) {
            let timeline = media == 0;
            let m = move || {
                let m = Menu::new().cmd("object.edit");
                let m = if timeline {
                    m.cmd("object.remove").cmd("object.removeClose")
                } else {
                    m.cmd("place.insert").cmd("place.overwrite").cmd("place.append")
                };
                m.sep().cmd("transcript.assemble").cmd("transcript.speakers")
            };
            ui.context_menu_at(mid, m);
        }
    }
    fn hit_to_show(&mut self, hits: &[Range<usize>]) -> Option<usize> {
        // the first one as soon as something is found
        if self.hit == usize::MAX && !hits.is_empty() {
            self.hit = 0;
            return Some(hits[0].start);
        }
        None
    }
    /// To a word: the playhead stands on it. Its clip is the selection as far as it follows the playhead: a key that removes takes the words,
    /// and never the whole clip when they are gone (G-26).
    fn go(&mut self, ui: &mut Ui, s: &mut Session, words: &[Said], media: Id, i: usize) {
        let w = &words[i];
        let t = s.rate().from_frame(s.rate().to_frame(w.start - Time(1)) + 1);
        if media == 0 {
            if !s.f.playing {
                s.place_playhead(t, false)
            }
            s.follow_clip(w.clip)
        } else {
            if s.ids(Kind::Media) != [media] {
                s.click(Obj::Media(media), None)
            }
            s.show_source(media);
            s.app.engine.source.seek(w.start, false)
        }
        ui.repaint()
    }
    fn begin_edit(&mut self, words: &[Said], r: Range<usize>) {
        let text = timeline::text(&words[r.clone()]);
        self.edit = Some((r, text, true))
    }
    fn foot(&mut self, ui: &mut Ui, s: &mut Session, words: &[Said], media: Id, hits: &[Range<usize>], r: &mut Rect) {
        let t = ui.theme;
        let mut row = r.inset2(8.0, 2.0);
        if let Some((range, text, fresh)) = &mut self.edit {
            let f = TextField::new(tr("transcript.correct")).at(row).show(ui, text);
            if std::mem::take(fresh) {
                ui.set_focus(f.id, false);
            } else if f.ended || f.cancelled || f.focus_lost {
                let (range, text) = (range.clone(), text.clone());
                self.edit = None;
                if !f.cancelled && text != timeline::text(&words[range.clone()]) {
                    let (a, b) = (&words[range.start], &words[range.end - 1]);
                    if a.media == b.media && a.stream == b.stream {
                        let label = tr("transcript.correct").text;
                        s.run(ui, "transcript", json!({"op": "set", "id": a.media, "stream": a.stream, "words": [a.word, b.word], "text": text, "label": label}));
                    }
                }
            }
            return;
        }
        let picked = self.picked();
        let n: usize = picked.iter().map(|r| r.len()).sum();
        let info = if n > 0 {
            let secs: f64 = picked.iter().map(|r| (words[r.end - 1].end - words[r.start].start).secs()).sum();
            // (an end of it lies where nobody knows for sure)
            let about = timeline::guessed(words, &picked.iter().cloned().flatten().collect::<Vec<_>>()) > 0;
            trf(if about { "transcript.about_s" } else { "transcript.chosen" }, &[("n", &n.to_string()), ("t", &num!("{secs:.1}"))])
        } else if !self.search.trim().is_empty() {
            let about = self.hits.as_ref().is_some_and(|h| h.2);
            trf(if about { "transcript.about" } else { "transcript.hits" }, &[("n", &hits.len().to_string())])
        } else {
            let n: usize = self.shown().iter().map(|r| r.len()).sum();
            trf("transcript.words", &[("n", &n.to_string())])
        };
        let cmds: &[&str] = match (media, n > 0) {
            (0, true) => &["object.removeClose", "object.remove"],
            (0, false) if !hits.is_empty() => &["transcript.mark"],
            (0, false) => &["subtitle.fromSpeech", "transcript.fillers", "transcript.pauses", "transcript.save"],
            (_, true) => &["place.insert", "place.append", "transcript.assemble"],
            _ => &["transcript.create", "transcript.speakers", "transcript.save", "transcript.load"],
        };
        for c in cmds.iter().rev() {
            if row.w < 90.0 {
                break;
            }
            IconButton::cmd(c).at(row.cut_r(22.0)).show(ui);
            row.cut_r(2.0);
        }
        ui.draw.text_elided(row, &info, T11, t.text_2, Align::Left, Elide::End);
        let id = ui.id_of("info");
        ui.node(id, "info", row, Role::Text, &info, |_| {});
    }
    /// Verbs for the chosen words, before anybody else takes them.
    fn commands(&mut self, ui: &mut Ui, s: &mut Session, words: &[Said], media: Id) {
        if let Some((_, hits, about)) = self.hits.as_ref().filter(|h| media == 0 && !h.1.is_empty() && !self.search.trim().is_empty()) {
            ui.cmds.enable("transcript.mark", Ok(()));
            if ui.command("transcript.mark") {
                let label = format!("{} · {}", ui.cmds.label("transcript.mark"), self.search.trim());
                let n = hits.len();
                if s.run(ui, "transcript", json!({"op": "search", "query": self.search, "fuzzy": about, "in": "timeline", "mark": true, "label": label})).is_some() {
                    s.say(ui, trf("transcript.hits", &[("n", &n.to_string())]))
                }
            }
        }
        // the recording whose words are shown is the one that is meant
        if media != 0 && !words.is_empty() {
            for id in ["transcript.save", "transcript.load"] {
                ui.cmds.enable(id, Ok(()));
            }
            if ui.command("transcript.save") {
                crate::verbs::media::save_transcript(s, ui, media)
            }
            if ui.command("transcript.load") {
                crate::verbs::media::load_transcript(s, ui, media)
            }
        }
        if self.chosen.is_empty() || self.edit.is_some() {
            return;
        }
        let picked = self.picked();
        let ranges: Vec<[usize; 2]> = picked.iter().map(|r| [r.start, r.end - 1]).collect();
        let n: usize = picked.iter().map(|r| r.len()).sum();
        // the words are what they act on, whatever the clip allows
        let mine: &[&str] = if media == 0 {
            &["object.edit", "object.remove", "object.removeClose"]
        } else {
            &["object.edit", "place.insert", "place.overwrite", "place.append"]
        };
        for id in mine.iter().chain(&["transcript.assemble"]) {
            ui.cmds.enable(id, Ok(()))
        }
        let of = |name: String| format!("{name} · {}", trf("transcript.words", &[("n", &n.to_string())]));
        if ui.command("object.edit") {
            if let Some(r) = picked.last().cloned() {
                self.begin_edit(words, r)
            }
        }
        if ui.command("selection.up") {
            return self.clear();
        }
        if media == 0 {
            for (id, close) in [("object.remove", false), ("object.removeClose", true)] {
                if ui.command(id) {
                    let label = of(ui.cmds.label(id));
                    if let Some(o) = s.run(ui, "transcript", json!({"op": "delete", "words": ranges, "close": close, "label": label})) {
                        if o.json["estimated_cuts"].as_u64().is_some() {
                            s.say(ui, tr("transcript.listen").text)
                        }
                        self.clear();
                        return;
                    }
                }
            }
        } else {
            for (id, mode) in [("place.insert", "insert"), ("place.overwrite", "overwrite"), ("place.append", "append")] {
                if ui.command(id) {
                    let label = of(ui.cmds.label(id));
                    // in the order in which they were chosen, one step of history
                    let call = |(i, r): (usize, &[usize; 2])| {
                        let mut a = json!({"op": "place", "id": media, "words": [r], "mode": mode});
                        // each behind the one before
                        if i > 0 && mode != "append" {
                            a["at"] = json!(format!("${}.end.s", i - 1))
                        }
                        json!({"tool": "transcript", "args": a})
                    };
                    let calls: Vec<serde_json::Value> = ranges.iter().enumerate().map(call).collect();
                    match &calls[..] {
                        [one] => {
                            let mut a = one["args"].clone();
                            a["label"] = json!(label);
                            s.run(ui, "transcript", a);
                        }
                        _ => {
                            s.run(ui, "batch", json!({"ops": calls, "label": label}));
                        }
                    }
                }
            }
        }
        if ui.command("transcript.assemble") {
            let spans: Vec<serde_json::Value> = picked
                .iter()
                .flat_map(|r| {
                    // a run that goes over several recordings is one part of each
                    let mut parts: Vec<(Id, u32, usize, usize)> = vec![];
                    for w in &words[r.clone()] {
                        match parts.last_mut() {
                            Some(p) if p.0 == w.media && p.1 == w.stream && p.3 + 1 == w.word => p.3 = w.word,
                            _ => parts.push((w.media, w.stream, w.word, w.word)),
                        }
                    }
                    parts.into_iter().map(|(m, st, a, b)| json!({"id": m, "stream": st, "words": [a, b]}))
                })
                .collect();
            let label = of(ui.cmds.label("transcript.assemble"));
            s.run(ui, "transcript", json!({"op": "assemble", "spans": spans, "label": label}));
        }
    }
}
