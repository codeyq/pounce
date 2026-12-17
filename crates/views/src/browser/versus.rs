//! Index, versions: what is different between this timeline and another one of the project, or an older state of it, row by row (`timeline_compare`). A row
//! is gone to; what the other one has is taken over, row by row or all of it (`timeline op=merge`).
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
    ("versus.linked", "linked otherwise", "链接不同"),
    ("versus.take", "Take over", "采用"),
    ("versus.take_all", "Take all over", "全部采用"),
    ("versus.take_tip", "Make it here as it is in {name}", "把这里改成 {name} 中的样子"),
    ("versus.state", "{timeline} · {name}", "{timeline} 的{name}"),
    ("versus.autosaved", "Restore point {time}", "还原点 {time}"),
    ("versus.of_track", "Track", "轨道"),
    ("versus.of_marker", "Marker", "标记"),
    ("versus.of_order", "Order of tracks", "轨道顺序"),
    ("versus.of_mix", "Mix", "混音"),
    ("versus.of_settings", "Timeline settings", "时间线设置"),
];
const CHANGES: [&str; 7] = ["added", "removed", "moved", "trimmed", "track", "look", "linked"];
/// Restore points of the project (path, when), the newest first.
fn restore_points(s: &Session) -> Vec<(String, String)> {
    pn_commands::versions::points(&s.f.p).into_iter().map(|p| (p.path.to_string_lossy().into_owned(), crate::files::clock(p.at))).collect()
}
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
    /// What is taken over (`timeline op=merge`).
    take: String,
}
#[derive(Default)]
pub struct Versus {
    /// The address of what it is compared with: a timeline, or a state of this one.
    other: String,
    /// Made for: timelines as they were, search.
    key: Option<(String, usize, usize, String)>,
    /// Restore points (path, when), for the project file and the time they were looked for.
    points: (String, f64, Vec<(String, String)>),
    rows: Vec<Row>,
    summary: String,
    left: usize,
    error: Option<String>,
}
fn changes(v: &Value) -> Vec<&str> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str).collect()
}
fn said(k: &str) -> &'static str {
    CHANGES.iter().find(|c| **c == k).map_or("", |c| tr(match *c { "added" => "versus.added", "removed" => "versus.removed", "moved" => "versus.moved", "trimmed" => "versus.trimmed", "track" => "versus.track", "linked" => "versus.linked", _ => "versus.look" }).text)
}
/// A row of the comparison of this timeline (a) with the other one (b): what is only here was added, what is only there removed.
fn row(q: &Sequence, x: &Value) -> Row {
    let place = |p: &Value| format!("{} {}", p["track"].as_str().unwrap_or(""), p["tc"].as_str().unwrap_or(""));
    let (b, a) = (&x["a"], &x["b"]);
    let what: Vec<&str> = changes(&x["change"]).into_iter().map(|w| match w { "added" => "removed", "removed" => "added", w => w }).collect();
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
        take: x["key"].as_str().unwrap_or("").into(),
    }
}
/// Tracks, markers, mix and settings.
fn other_row(x: &Value) -> Row {
    let of = match x["of"].as_str() {
        Some("track") => "versus.of_track",
        Some("marker") => "versus.of_marker",
        Some("order") => "versus.of_order",
        Some("mix") => "versus.of_mix",
        _ => "versus.of_settings",
    };
    let what = match x["change"].as_str() { Some("added") => said("removed"), Some("removed") => said("added"), _ => said("look") };
    Row { clip: None, at: Time::ZERO, what: what.into(), name: tr(of).text.into(), place: x["name"].as_str().unwrap_or("").into(), words: String::new(), take: x["key"].as_str().unwrap_or("").into() }
}
impl Versus {
    /// What this timeline is compared with: other ones, and states of itself.
    fn choices(&mut self, ui: &Ui, s: &Session, q: &Sequence) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = s.f.p.sequences.glances().filter(|o| o.id != q.id).map(|o| (format!("timeline:{}", o.id), o.name)).collect();
        let state = |name: &str| trf("versus.state", &[("timeline", &q.name), ("name", name)]);
        // (one that was named a moment ago is this film: nobody waits for what it holds while this is drawn)
        let has = |x: &pn_model::Snapshot| !x.state.is_made() || x.state.get("sequences").is_some_and(|l| l.as_object().is_some_and(|m| m.contains_key(&q.id.to_string())) || l.as_array().is_some_and(|l| l.iter().any(|x| x["id"] == q.id)));
        v.extend(s.f.p.snapshots.iter().rev().filter(|x| has(x)).map(|x| (format!("timeline:{}@snapshot:{}", q.id, x.uid), state(&x.name))));
        // (looked for every ten seconds while the list is open)
        if self.points.0 != s.f.p.path || ui.time() - self.points.1 > 10.0 {
            let list = if s.f.p.path.is_empty() { vec![] } else { restore_points(s) };
            self.points = (s.f.p.path.clone(), ui.time(), list);
        }
        v.extend(self.points.2.iter().take(12).map(|(path, when)| (format!("timeline:{}@{path}", q.id), state(&trf("versus.autosaved", &[("time", when)])))));
        v
    }
    /// What the list shows is remembered until one of the two timelines is another one.
    fn refresh(&mut self, s: &Session, q: &SequenceRef, search: &str) {
        let of = self.other.strip_prefix("timeline:").and_then(|t| t.parse::<ObjId>().ok());
        let there = of.and_then(|i| s.f.p.sequences.get(&i));
        let key = (self.other.clone(), there.map_or(0, |o| crate::number::number(o)), crate::number::number(q), search.to_string());
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.key = Some(key);
        (self.rows, self.left, self.error) = (vec![], 0, None);
        self.summary.clear();
        if self.other.is_empty() {
            return;
        }
        let a = json!({"a": format!("timeline:{}", q.id), "b": self.other, "limit": MOST});
        match s.app.call(&pn_commands::Ctx::none(), "timeline_compare", a) {
            Ok(o) => {
                let n = &o.json["summary"];
                let t = search.trim().to_lowercase();
                let list = |k: &str| o.json[k].as_array().cloned().unwrap_or_default();
                let all: Vec<Row> = list("rows").iter().map(|x| row(q, x)).chain(list("others").iter().map(other_row)).collect();
                let count = |k: &str| n[match k { "added" => "removed", "removed" => "added", k => k }].as_u64().filter(|c| *c > 0);
                self.summary = CHANGES.iter().filter_map(|k| count(k).map(|c| format!("{c} {}", said(k)))).collect::<Vec<_>>().join(" · ");
                let total = o.json["truncated"].as_str().and_then(|x| x.split(" of ").nth(1)?.split(' ').next()?.parse::<usize>().ok()).unwrap_or(0);
                self.left = total.saturating_sub(MOST);
                let has = |r: &Row| t.is_empty() || [&r.name, &r.what, &r.place, &r.words].iter().any(|x| x.to_lowercase().contains(&t));
                self.rows = all.into_iter().filter(has).collect();
            }
            Err(e) => self.error = Some(crate::said::why(&e.to_string())),
        }
    }
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect, q: &SequenceRef, search: &str) {
        let t = ui.theme;
        let mut r = area;
        let others = self.choices(ui, s, q);
        if others.is_empty() {
            return EmptyState { icon: "timeline", text: tr("versus.none").text, hint: "", cmds: &[] }.show(ui, r);
        }
        let mut at = others.iter().position(|o| o.0 == self.other).unwrap_or(0);
        let names: Vec<Choice> = others.iter().map(|o| Choice::new(o.0.as_str(), o.1.as_str())).collect();
        let mut bar = r.cut_t(28.0);
        let some = self.rows.iter().any(|r| !r.take.is_empty());
        let label = tr("versus.take_all").text;
        let all = bar.cut_r((ui.draw.text.width(label, T11) + 26.0).ceil());
        let tip = trf("versus.take_tip", &[("name", &others[at].1)]);
        let all = Button::new(Caption::keyed("take_all", label)).small().tip(&tip).unavailable(if some { None } else { Some(tr("versus.same").text) }).at(all.inset2(2.0, 4.0)).show(ui).clicked;
        Dropdown::new(Caption::keyed("with", tr("versus.with").text), &names).at(bar.inset2(6.0, 3.0)).show(ui, &mut at);
        let other = others[at.min(others.len() - 1)].0.clone();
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
        let (rows, mut go, mut take) = (&self.rows, None, all.then(Vec::<String>::new));
        let say = tr("versus.take").text;
        let wide = (ui.draw.text.width(say, T11) + 20.0).ceil();
        VirtualList::new("versus", rows.len(), 38.0).show(ui, r, |ui, i, r| {
            let e = &rows[i];
            let id = ui.make_id(("row", i));
            let o = ui.press_row("versus", r, id);
            let on = e.clip.is_some_and(|c| s.sel.contains(&Obj::Clip(c)));
            let lit = ui.row_fill(r, on, o.hovered, false);
            let mut b = r.inset2(8.0, 3.0);
            let (one, mut two) = (b.cut_t(16.0), b);
            let w = (ui.draw.text.width(&e.what, T11).ceil() + 8.0).min(one.w * 0.5);
            let mut one = one;
            let tag = one.cut_r(w);
            ui.draw.text_elided(one, &e.name, T11, t.promote_if(if e.clip.is_some() { t.text_1 } else { t.text_4 }, lit), Align::Left, Elide::Middle);
            ui.draw.text_elided(tag, &e.what, T11, t.promote_if(t.text_2, lit), Align::Right, Elide::End);
            // what can be done with it, where the hand is
            if (ui.over(r) || on) && !e.take.is_empty() && two.w > wide + 60.0 {
                let place = two.cut_r(wide);
                if Button::new(Caption::keyed(&format!("take.{i}"), say)).small().tip(&tip).at(place).show(ui).clicked {
                    take = Some(vec![e.take.clone()]);
                }
            }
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
        if let Some(keys) = take {
            let mut a = json!({"op": "merge", "timeline": format!("timeline:{}", q.id), "from": self.other, "label": format!("{} · {other}", tr(if keys.is_empty() { "versus.take_all" } else { "versus.take" }).text)});
            if !keys.is_empty() {
                a["changes"] = json!(keys);
            }
            s.run(ui, "timeline", a);
            self.key = None;
            ui.relayout();
            return;
        }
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
