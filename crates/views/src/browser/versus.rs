//! Index, versions: what is different between this timeline and another one of the project, row by row (`timeline_compare`). A row is gone to.
use crate::objects::*;
use crate::session::Session;
use pn_base::{Id as ObjId, Time};
use pn_model::*;
use pn_ui::i18n::trf;
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[pn_ui::i18n::Entry] = &[
    ("versus.title", "Compare", "比较"),
    ("versus.with", "Compare with", "与之比较"),
    ("versus.none", "No other timeline in this project", "此项目中没有其他时间线"),
    ("versus.same", "No differences", "没有不同"),
    ("versus.added", "added", "新增"),
    ("versus.removed", "removed", "移除"),
    ("versus.moved", "moved", "移动"),
    ("versus.trimmed", "trimmed", "修剪"),
    ("versus.track", "other track", "换轨"),
    ("versus.look", "changed", "更改"),
    ("versus.only", "Only in {name}", "只在 {name} 中"),
    ("versus.more", "{n} more", "另有 {n} 条"),
];
const CHANGES: [&str; 6] = ["added", "removed", "moved", "trimmed", "track", "look"];
/// Rows that are asked for.
const MOST: usize = 2000;

struct Row {
    /// Clip of the shown timeline; None: it is only in the other.
    clip: Option<ObjId>,
    at: Time,
    what: String,
    name: String,
    place: String,
    words: String,
}
#[derive(Default)]
pub struct Versus {
    other: ObjId,
    /// Made for: timelines as they were, search.
    key: Option<(usize, usize, String)>,
    rows: Vec<Row>,
    summary: String,
    left: usize,
    error: Option<String>,
}
fn changes(v: &Value) -> Vec<&str> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str).collect()
}
fn said(k: &str) -> &'static str {
    CHANGES.iter().find(|c| **c == k).map_or("", |c| tr(match *c { "added" => "versus.added", "removed" => "versus.removed", "moved" => "versus.moved", "trimmed" => "versus.trimmed", "track" => "versus.track", _ => "versus.look" }).text)
}
fn row(q: &Sequence, x: &Value) -> Row {
    let place = |p: &Value| format!("{} {}", p["track"].as_str().unwrap_or(""), p["tc"].as_str().unwrap_or(""));
    let (a, b) = (&x["a"], &x["b"]);
    let what = changes(&x["change"]);
    let words: Vec<&str> = x["words"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let clip = pn_commands::id_of(&b["clip"]).filter(|_| !b.is_null());
    Row {
        clip,
        at: q.rate.from_frame(b["from_f"].as_i64().or(a["from_f"].as_i64()).unwrap_or(0)),
        what: what.iter().map(|w| said(w)).collect::<Vec<_>>().join(" · "),
        name: x["name"].as_str().unwrap_or("").into(),
        place: match (a.is_null(), b.is_null()) {
            (false, false) if a["track"] == b["track"] && a["tc"] == b["tc"] => place(b),
            (false, false) => format!("{} → {}", place(a), place(b)),
            (false, true) => place(a),
            _ => place(b),
        },
        words: words.join(" · "),
    }
}
impl Versus {
    /// What the list shows is remembered until one of the two timelines is another one.
    fn refresh(&mut self, s: &Session, q: &SequenceRef, search: &str) {
        let other = s.f.p.sequences.get(&self.other);
        let key = (other.map_or(0, |o| std::sync::Arc::as_ptr(o) as usize), std::sync::Arc::as_ptr(q) as usize, search.to_string());
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.key = Some(key);
        (self.rows, self.left, self.error) = (vec![], 0, None);
        self.summary.clear();
        if other.is_none() {
            return;
        }
        let a = json!({"a": format!("timeline:{}", self.other), "b": format!("timeline:{}", q.id), "limit": MOST});
        match s.app.call(&pn_commands::Ctx::none(), "timeline_compare", a) {
            Ok(o) => {
                let n = &o.json["summary"];
                let t = search.trim().to_lowercase();
                let all: Vec<Row> = o.json["rows"].as_array().into_iter().flatten().map(|x| row(q, x)).collect();
                self.summary = CHANGES.iter().filter_map(|k| n[*k].as_u64().filter(|c| *c > 0).map(|c| format!("{c} {}", said(k)))).collect::<Vec<_>>().join(" · ");
                let total = o.json["truncated"].as_str().and_then(|x| x.split(" of ").nth(1)?.split(' ').next()?.parse::<usize>().ok()).unwrap_or(all.len());
                self.left = total.saturating_sub(all.len());
                let has = |r: &Row| t.is_empty() || [&r.name, &r.what, &r.place, &r.words].iter().any(|x| x.to_lowercase().contains(&t));
                self.rows = all.into_iter().filter(has).collect();
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect, q: &SequenceRef, search: &str) {
        let t = ui.theme;
        let mut r = area;
        let others: Vec<(ObjId, String)> = s.f.p.sequences.values().filter(|o| o.id != q.id).map(|o| (o.id, o.name.clone())).collect();
        if others.is_empty() {
            return EmptyState { icon: "timeline", text: tr("versus.none").text, hint: "", cmds: &[] }.show(ui, r);
        }
        let mut at = others.iter().position(|o| o.0 == self.other).unwrap_or(0);
        let keys: Vec<String> = others.iter().map(|o| format!("timeline:{}", o.0)).collect();
        let names: Vec<Choice> = others.iter().zip(&keys).map(|(o, k)| Choice::new(k.as_str(), o.1.as_str())).collect();
        let bar = r.cut_t(28.0);
        Dropdown::new(Caption::keyed("with", tr("versus.with").text), &names).at(bar.inset2(6.0, 3.0)).show(ui, &mut at);
        let other = others[at.min(others.len() - 1)].0;
        // a drag is compared when it ends
        if other != self.other || self.key.is_none() || !ui.pointer_busy() {
            self.other = other;
            self.refresh(s, q, search);
        }
        let line = r.cut_t(20.0);
        let sum = if self.left > 0 { format!("{} · {}", self.summary, trf("versus.more", &[("n", &self.left.to_string())])) } else { self.summary.clone() };
        ui.draw.text_elided(line.inset2(8.0, 0.0), &sum, T11, t.text_3, Align::Left, Elide::End);
        if let Some(e) = &self.error {
            return EmptyState { icon: "timeline", text: e, hint: "", cmds: &[] }.show(ui, r);
        }
        if self.rows.is_empty() {
            return EmptyState { icon: "check", text: tr(if self.summary.is_empty() { "versus.same" } else { "browser.no_match" }).text, hint: "", cmds: &[] }.show(ui, r);
        }
        let other = others.iter().find(|o| o.0 == self.other).map(|o| o.1.clone()).unwrap_or_default();
        let (rows, mut go) = (&self.rows, None);
        VirtualList::new("versus", rows.len(), 38.0).show(ui, r, |ui, i, r| {
            let e = &rows[i];
            let id = ui.make_id(("row", i));
            let o = ui.interact(r, id, Sense::CLICK);
            let on = e.clip.is_some_and(|c| s.sel.contains(&Obj::Clip(c)));
            let lit = ui.row_fill(r, on, o.hovered, false);
            let mut b = r.inset2(8.0, 3.0);
            let (one, two) = (b.cut_t(16.0), b);
            let w = (ui.draw.text.width(&e.what, T11).ceil() + 8.0).min(one.w * 0.5);
            let mut one = one;
            let tag = one.cut_r(w);
            ui.draw.text_elided(one, &e.name, T11, t.promote_if(if e.clip.is_some() { t.text_1 } else { t.text_4 }, lit), Align::Left, Elide::Middle);
            ui.draw.text_elided(tag, &e.what, T11, t.promote_if(t.text_2, lit), Align::Right, Elide::End);
            let more = if e.words.is_empty() { e.place.clone() } else { format!("{}   {}", e.place, e.words) };
            ui.draw.text_elided(two, &more, N10, t.promote_if(t.text_3, lit), Align::Left, Elide::End);
            ui.tooltip(&o, &e.name, None, Some(&format!("{}\n{more}", e.what)));
            ui.node(id, ("row", i), r, Role::Row, &e.name, |nd| {
                nd.value(format!("{} {more}", e.what)).flag(Flags::SELECTED, on);
            });
            if o.clicked {
                go = Some(i);
            }
        });
        if let Some(e) = go.and_then(|i| self.rows.get(i)) {
            match e.clip {
                Some(c) => s.click(Obj::Clip(c), Some(e.at)),
                None => {
                    s.place_playhead(e.at.min(q.duration()), false);
                    ui.set_hint(&trf("versus.only", &[("name", &other)]));
                }
            }
            ui.relayout();
        }
    }
}
