//! Comments of the timeline (Index, last tab): written at the playhead, answered, resolved; a press goes to their moment. Every change is the
//! command an agent uses (`review`).
use crate::session::Session;
use pn_base::{Rect, Time, rect};
use pn_model::*;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("comments.title", "Comments", "批注"),
    ("comments.all", "All", "全部"),
    ("comments.open", "Open", "未解决"),
    ("comments.resolved", "Resolved", "已解决"),
    ("comments.show", "Show comments", "显示批注"),
    ("comments.none", "No comments · write one below", "没有批注 · 在下方填写"),
    ("comments.write", "Comment at the playhead", "在播放头处写批注"),
    ("comments.answer", "Answer {who}", "回复{who}"),
    ("comments.resolve", "Resolve", "解决"),
    ("comments.reopen", "Open again", "重新打开"),
    ("comments.remove", "Remove", "移除"),
    ("comments.reply", "Answer", "回复"),
    ("comments.somebody", "Somebody", "无名"),
];
const LINE: f32 = 15.0;
#[derive(Clone, Debug, PartialEq)]
struct Row {
    uid: String,
    at: Time,
    who: String,
    lines: Vec<String>,
    resolved: bool,
    drawn: bool,
}
#[derive(Default)]
pub struct Comments {
    /// 0 all, 1 open, 2 resolved.
    state: usize,
    note: String,
    /// The comment that is being answered, else a new one is written.
    answer: Option<(String, String)>,
    /// The comment that was pressed last.
    here: String,
}
impl Comments {
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect, q: &SequenceRef, search: &str) {
        let mut r = area;
        let foot = r.cut_b(34.0);
        let bar = r.cut_t(28.0);
        let names = ["comments.all", "comments.open", "comments.resolved"].map(|k| Choice::new(k, tr(k).text));
        Segmented::new(Caption::keyed("state", tr("comments.show").text), &names).at(bar.inset2(6.0, 3.0)).show(ui, &mut self.state);
        let rows = self.rows(ui, q, search, r.w);
        if rows.is_empty() {
            EmptyState { icon: "comment", text: tr(if q.comments.is_empty() { "comments.none" } else { "browser.no_match" }).text, hint: "", cmds: &[] }.show(ui, r);
        } else {
            self.list(ui, s, r, q, &rows);
        }
        self.write(ui, s, foot, q);
    }
    fn rows(&self, ui: &Ui, q: &Sequence, search: &str, w: f32) -> Vec<Row> {
        let _ = (ui, w);
        let t = search.trim().to_lowercase();
        let has = |x: &str| t.is_empty() || x.to_lowercase().contains(&t);
        let mut v: Vec<&Comment> = q.comments.iter().collect();
        v.sort_by_key(|c| (c.t, c.at));
        v.into_iter()
            .filter(|c| has(&c.text) || has(&c.author) || c.replies.iter().any(|r| has(&r.text)))
            .filter(|c| self.state == 0 || (self.state == 2) == c.resolved)
            .map(|c| {
                let mut lines: Vec<String> = c.text.lines().map(str::to_string).collect();
                for r in &c.replies {
                    let who = if r.author.is_empty() { tr("comments.somebody").text } else { &r.author };
                    lines.push(format!("↳ {who}: {}", r.text.replace('\n', " ")));
                }
                Row { uid: c.uid.clone(), at: c.t, who: if c.author.is_empty() { tr("comments.somebody").text.into() } else { c.author.clone() }, lines, resolved: c.resolved, drawn: !c.shapes.is_empty() }
            })
            .collect()
    }
    fn list(&mut self, ui: &mut Ui, s: &mut Session, area: Rect, q: &SequenceRef, rows: &[Row]) {
        let t = ui.theme;
        // rows of one height: the longest comment that is worth reading in a list
        let most = rows.iter().map(|r| r.lines.len()).max().unwrap_or(1).clamp(1, 4);
        let h = 8.0 + LINE * (most + 1) as f32;
        enum Act {
            Go,
            State,
            Answer,
            Remove,
        }
        let mut act: Option<(usize, Act)> = None;
        let here = self.here.clone();
        VirtualList::new("comments", rows.len(), h).show(ui, area, |ui, i, r| {
            let e = &rows[i];
            let id = ui.make_id(("row", i));
            let o = ui.interact(r, id, Sense::CLICK);
            let on = e.uid == here;
            let lit = ui.row_fill(r, on, o.hovered, false);
            let ink = t.promote_if(if e.resolved { t.text_4 } else { t.text_1 }, lit);
            let dim2 = t.promote_if(t.text_3, lit);
            let f = q.rate.to_frame(e.at) + q.rate.to_frame_round(q.start_tc);
            let tc = q.rate.timecode(f, q.drop_frame);
            let mut body = r.inset2(8.0, 4.0);
            let mark = body.cut_l(22.0);
            let button = |ui: &mut Ui, key: &'static str, at: Rect, icon: &str, name: &str, on: bool| {
                let bid = ui.make_id((key, i));
                let bo = ui.interact(at, bid, Sense::CLICK);
                ui.draw.icon(at, icon, 14.0, if on { t.ok } else if bo.hovered { t.text_1 } else { dim2 });
                ui.tooltip(&bo, name, None, None);
                ui.node(bid, (key, i), at, Role::Button, name, |nd| {
                    nd.flag(Flags::CHECKED, on);
                });
                bo.clicked
            };
            let name = tr(if e.resolved { "comments.reopen" } else { "comments.resolve" }).text;
            if button(ui, "state", rect(mark.x - 2.0, mark.y, 18.0, LINE + 2.0), if e.resolved { "check" } else { "comment" }, name, e.resolved) {
                act = Some((i, Act::State));
            }
            let mut top = body.cut_t(LINE);
            let b = top.cut_r(18.0);
            if button(ui, "remove", b, "trash", tr("comments.remove").text, false) {
                act = Some((i, Act::Remove));
            }
            let b = top.cut_r(20.0);
            if button(ui, "reply", b, "replace", tr("comments.reply").text, false) {
                act = Some((i, Act::Answer));
            }
            let w = ui.draw.text.width(&tc, N10).ceil();
            ui.draw.text_in(rect(top.x, top.y, w, top.h), &tc, N10, dim2, Align::Left);
            let who = if e.drawn { format!("{} · ✎", e.who) } else { e.who.clone() };
            ui.draw.text_elided(rect(top.x + w + 8.0, top.y, (top.w - w - 8.0).max(0.0), top.h), &who, T10, dim2, Align::Left, Elide::End);
            for (k, l) in e.lines.iter().take(most).enumerate() {
                let line = rect(body.x, body.y + LINE * k as f32, body.w, LINE);
                ui.draw.text_elided(line, l, T11, if l.starts_with('↳') { dim2 } else { ink }, Align::Left, Elide::End);
            }
            let all = e.lines.join("\n");
            ui.tooltip(&o, &all, None, Some(&tc));
            ui.node(id, ("row", i), r, Role::Row, e.lines.first().map_or("", String::as_str), |nd| {
                nd.value(format!("{tc} {}", e.who)).flag(Flags::SELECTED, on).flag(Flags::OFF, e.resolved).addr = format!("comment:{}", e.uid);
            });
            if o.clicked && act.is_none() {
                act = Some((i, Act::Go));
            }
        });
        let Some((i, a)) = act else { return };
        let e = rows[i].clone();
        match a {
            Act::Go => {
                self.here = e.uid;
                s.place_playhead(e.at, false);
                ui.repaint();
            }
            Act::State => drop(s.run(ui, "review", json!({"op": "resolve", "id": e.uid, "on": !e.resolved}))),
            Act::Answer => {
                self.answer = Some((e.uid, e.who));
                ui.relayout();
            }
            Act::Remove => drop(s.run(ui, "review", json!({"op": "remove", "id": e.uid}))),
        }
    }
    fn write(&mut self, ui: &mut Ui, s: &mut Session, r: Rect, q: &SequenceRef) {
        let hair = ui.draw.hair();
        ui.draw.rect(rect(r.x, r.y, r.w, hair), ui.theme.line_soft);
        // what is answered may be gone
        if self.answer.as_ref().is_some_and(|a| !q.comments.iter().any(|c| c.uid == a.0)) {
            self.answer = None;
        }
        let hint = match &self.answer {
            Some((_, who)) => trf("comments.answer", &[("who", who)]),
            None => tr("comments.write").text.to_string(),
        };
        // only Return writes it: leaving the field to look at the picture keeps what was typed
        let enter = ui.input.peek_key().is_some_and(|k| k.key == Key::Enter);
        let f = TextField::new(Caption::keyed("note", &hint)).placeholder(&hint).at(r.inset2(6.0, 6.0)).show(ui, &mut self.note);
        if f.cancelled {
            self.answer = None;
        }
        if f.ended && enter && !self.note.trim().is_empty() {
            let text = std::mem::take(&mut self.note);
            let args = match &self.answer {
                Some((id, _)) => json!({"op": "reply", "id": id, "text": text}),
                None => json!({"op": "add", "at": format!("{}f", q.rate.to_frame(s.f.t)), "text": text}),
            };
            match s.run(ui, "review", args) {
                Some(_) => self.answer = None,
                // refused with words: what was written is not lost
                None => self.note = text,
            }
        }
    }
}
