//! Keyframes as a table (comp-curves): a row for every moment that has a keyframe, a column for every parameter. A value that is typed is that of the
//! keyframe; typed where there is none it makes one. The same keyframes and the same commands as in the lanes.
use crate::session::Session;
use pn_base::Time;
use pn_model::{Around, Keyframe};
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("sheet.time", "Time", "时间"),
    ("sheet.value", "Value", "数值"),
    ("sheet.set", "Set value", "设定数值"),
    ("sheet.bad", "A number is needed", "需要一个数"),
    ("sheet.count", "{n} numbers are needed, parted by commas", "需要 {n} 个数，用逗号分开"),
    ("sheet.cell", "{name} at {time}", "{time} 的{name}"),
];
/// A parameter, or one number of it.
#[derive(Clone)]
pub struct Column {
    pub addr: String,
    pub target: String,
    pub param: String,
    pub comp: Option<usize>,
    pub comps: usize,
    pub name: String,
    pub off: Time,
    pub keys: Vec<Keyframe>,
    pub around: Around,
    /// Shown value of a kept one (G-52a).
    pub k: crate::params::Factor,
    pub limits: (f32, f32),
    /// What it goes back to, shown (G-31). None: it has none (a speed ramp).
    pub def: Option<[f32; 4]>,
    /// Its unit, which may be typed with a number.
    pub unit: String,
}
impl Column {
    fn value(&self, t: Time, c: usize) -> f32 {
        self.k.show(pn_model::eval_around(&self.keys, self.around, t - self.off, false)[c])
    }
    fn key(&self, t: Time) -> Option<&Keyframe> {
        self.keys.iter().find(|k| k.t + self.off == t)
    }
    /// What is seen of it at a moment.
    pub fn text(&self, t: Time) -> String {
        let one = |c: usize| {
            let v = (self.value(t, c) * 1000.0).round() / 1000.0;
            format!("{}", if v == 0.0 { 0.0 } else { v })
        };
        match self.comp {
            Some(c) => one(c),
            None => (0..self.comps.max(1)).map(one).collect::<Vec<_>>().join(", "),
        }
    }
    /// The command that gives it numbers at a moment. They are typed as every number is (G-43): with or without the unit, as sums, relative to what
    /// it is there (`+=5`); several numbers are parted by commas (a comma between digits is a decimal one), or by spaces. What is no number, or not as
    /// many as it has, or out of its range is refused with what does (E-3), never brought into the range.
    pub fn set(&self, t: Time, text: &str) -> Result<Value, String> {
        let n = self.comps.max(1);
        let want = if self.comp.is_some() { 1 } else { n };
        let d = ParamDesc::float("v", "").range(self.limits.0, self.limits.1).unit(&self.unit);
        // what does, beside why
        let refuse = |why: &str| [Some(why.to_string()).filter(|w| !w.is_empty()), d.range_text().map(|r| allowed(&r))].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let mut parts: Vec<&str> = text.split([';', '；', '，']).flat_map(|x| x.split(", ")).map(str::trim).filter(|x| !x.is_empty()).collect();
        if parts.len() < want {
            parts = text.split_whitespace().collect();
        }
        if parts.len() != want {
            return Err(if want == 1 { tr("sheet.bad").text.to_string() } else { trf("sheet.count", &[("n", &want.to_string())]) });
        }
        let mut x = vec![];
        for (i, p) in parts.iter().enumerate() {
            let now = self.value(t, self.comp.unwrap_or(i));
            let Some(v) = pn_ui::core::value::parse_number(p, now as f64, &self.unit).map(|v| v as f32).filter(|v| v.is_finite()) else {
                return Err(refuse(tr("ui.not_a_number").text));
            };
            if v < self.limits.0 || v > self.limits.1 {
                return Err(refuse(""));
            }
            x.push(self.k.spoken(v));
        }
        let all: Vec<f32> = match self.comp {
            Some(c) if n > 1 => (0..n).map(|i| if i == c { x[0] } else { self.k.spoken(self.value(t, i)) }).collect(),
            _ => x,
        };
        let value = if n == 1 { pn_model::params::num(all[0]) } else { Value::Array(all.iter().map(|v| pn_model::params::num(*v)).collect()) };
        Ok(match self.key(t) {
            Some(_) => json!({"op": "edit", "edits": [{"target": self.target, "param": self.param, "at": t.secs(), "v": value}]}),
            None => json!({"op": "add", "target": self.target, "param": self.param, "at": t.secs(), "value": value}),
        })
    }
    /// The command that puts it back at a moment, as a double-click does (G-31); of a whole parameter its other numbers too. None: it has no default.
    pub fn back(&self, t: Time) -> Option<Value> {
        let d = self.def?;
        let text = match self.comp {
            Some(c) => d[c.min(3)].to_string(),
            None => d[..self.comps.clamp(1, 4)].iter().map(f32::to_string).collect::<Vec<_>>().join(", "),
        };
        self.set(t, &text).ok()
    }
}
#[derive(Default)]
pub struct Sheet {
    /// The cell that is typed into: its moment, its column, the text, whether it is to have the keyboard yet, and whether a click opened it and nothing was
    /// done in it since (a second click of that double-click puts it back).
    edit: Option<(Time, String, String, bool, bool)>,
    sort: Sort,
}
impl Sheet {
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, r: Rect, cols: Vec<Column>) {
        let Some(q) = s.seq().cloned() else { return };
        let mut rows: Vec<Time> = cols.iter().flat_map(|c| c.keys.iter().map(|k| k.t + c.off)).collect();
        rows.sort();
        rows.dedup();
        if self.sort.iter().any(|x| x.0 == "time" && x.1) {
            rows.reverse()
        }
        let base = crate::viewer::transport::base(&q);
        let stamp = |t: Time| base.timecode(q.rate.to_frame_round(t));
        let mut heads = vec![Col::new("time", tr("sheet.time").text, 92.0)];
        heads.extend(cols.iter().map(|c| Col::new(&c.addr, &c.name, 96.0).numeric().fixed_order()));
        let t = ui.theme;
        let mut sel: Selection<Time> = Selection::default();
        let now = rows.iter().copied().find(|x| q.rate.to_frame_round(*x) == q.rate.to_frame_round(s.f.t));
        if let Some(n) = now {
            sel.replace(n)
        }
        let names = |i: usize| rows.get(i).map_or(String::new(), |x| stamp(*x));
        let mut asked: Option<(Time, String, String)> = None;
        let mut typed: Option<(Time, String, String, bool)> = None;
        let mut back: Option<(Time, String)> = None;
        let edit = &mut self.edit;
        let out = Table::new("sheet", &heads).names(&names).show(ui, r, &rows, &mut sel, &mut self.sort, |ui, i, col, c, it| {
            let at = rows[i];
            if col == "time" {
                ui.draw.text_elided(c, &stamp(at), N11, t.promote_if(t.text_2, it.lit), Align::Left, Elide::End);
                return;
            }
            let Some(x) = cols.iter().find(|x| x.addr == col) else { return };
            let text = x.text(at);
            if let Some((_, _, v, fresh, clicked)) = edit.as_mut().filter(|e| e.0 == at && e.1 == col) {
                let was = v.clone();
                // (a value that is refused comes back into it, with why below it)
                let f = TextField::new(tr("sheet.value")).held().at(c.mid_strip(dim::CTL_S)).show(ui, v);
                // what is done in it before a second click makes that one a double-click in an open field, which selects all of it
                if *v != was || f.pressed && f.clicks != 2 || f.released && !f.double_clicked {
                    *clicked = false;
                }
                if *clicked && f.double_clicked && x.def.is_some() {
                    // its first click opened it: the value goes back (G-31)
                    ui.close_field(f.id);
                    back = Some((at, col.to_string()));
                } else if std::mem::take(fresh) {
                    ui.set_focus(f.id, false);
                } else if f.ended || f.cancelled || f.focus_lost {
                    typed = Some((at, col.to_string(), v.clone(), f.cancelled));
                }
                return;
            }
            let keyed = x.key(at).is_some();
            let id = ui.make_id(("cell", (col, i)));
            let o = ui.interact(c, id, Sense::CLICK);
            // a value is a field: a click types it (G-43)
            if o.clicked {
                asked = Some((at, col.to_string(), text.clone()));
            }
            if keyed {
                ui.draw.rect(rect(c.x - 4.0, c.y + 2.0, 2.0, c.h - 4.0), t.accent);
            }
            ui.draw.text_elided(c, &text, N11, t.promote_if(if keyed { t.text_1 } else { t.text_3 }, it.lit), Align::Right, Elide::End);
            let name = pn_ui::i18n::trf("sheet.cell", &[("name", &x.name), ("time", &stamp(at))]);
            ui.node(id, ("cell", (col, i)), c, Role::Text, &name, |n| {
                n.value(text.clone());
                n.flag(Flags::CHECKED, keyed);
            });
        });
        for e in out.events {
            // a row is a moment: it is gone to
            if let ItemEvent::Selected(_) = e
                && let Some(t) = sel.lead.or_else(|| sel.iter().last().copied())
            {
                crate::viewer::transport::place(s, crate::session::Axis::Timeline, t, true)
            }
        }
        if let Some((at, col, text)) = asked {
            self.edit = Some((at, col, text, true, true));
            // (drawn at once, so that the second click of a double-click comes into it)
            ui.relayout();
            ui.repaint();
        }
        if let Some((at, col)) = back {
            self.edit = None;
            if let Some((x, mut a)) = cols.iter().find(|x| x.addr == col).and_then(|x| Some((x, x.back(at)?))) {
                a["label"] = json!(format!("{} · {}", ui.cmds.label("object.reset"), x.name));
                s.run(ui, "keyframe", a);
            }
            ui.repaint();
        }
        if let Some((at, col, text, cancelled)) = typed {
            self.edit = None;
            let Some(x) = cols.iter().find(|x| x.addr == col).filter(|x| !cancelled && text != x.text(at)) else { return };
            match x.set(at, &text) {
                Ok(mut a) => {
                    a["label"] = json!(format!("{} · {}", tr("sheet.set").text, x.name));
                    s.run(ui, "keyframe", a);
                }
                // as every number: the field keeps what was typed and says why below itself; Esc gives the old value back (G-43)
                Err(why) => {
                    if ui.typed_refused(&why) {
                        self.edit = Some((at, col, text, false, false));
                        ui.relayout();
                    } else {
                        s.toast(ui, Toast::new(ToastKind::Error, &why));
                    }
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_cell_is_what_the_keyframes_make() {
        let key = |t: i64, v: f32| Keyframe { ..Keyframe::vec(Time::SECOND * t, [v, v * 2.0, 0.0, 0.0]) };
        let c = Column { addr: "comp:1/2.center[1]".into(), target: "comp:1/2".into(), param: "center".into(), comp: Some(1), comps: 2, name: "y".into(), off: Time::SECOND, keys: vec![key(0, 1.0), key(2, 3.0)], around: Around::default(), k: crate::params::Factor::ONE, limits: (-10.0, 10.0), def: Some([0.0, 0.5, 0.0, 0.0]), unit: String::new() };
        assert_eq!(c.text(Time::SECOND), "2");
        assert_eq!(c.text(Time::SECOND * 2), "4");
        // a keyframe is edited, with its other number; where there is none one is made; typed as every number is (G-43): sums, relative to what is
        // there, a comma between digits a decimal one
        let a = c.set(Time::SECOND, "5").unwrap();
        assert_eq!((a["op"].as_str(), &a["edits"][0]["v"]), (Some("edit"), &json!([1, 5])));
        let a = c.set(Time::SECOND * 2, "20/2").unwrap();
        assert_eq!((a["op"].as_str(), &a["value"]), (Some("add"), &json!([2, 10])));
        assert_eq!(c.set(Time::SECOND, "+=1,5").unwrap()["edits"][0]["v"], json!([1, 3.5]));
        // what is out of range is refused with its range, never brought into it (E-3); what is no number, or two where one is, is refused
        let why = c.set(Time::SECOND * 2, "50").unwrap_err();
        assert!(why.contains("10"), "{why}");
        assert!(c.set(Time::SECOND, "x").is_err() && c.set(Time::SECOND, "1, 2").is_err() && c.set(Time::SECOND, "").is_err());
        // put back: its number, beside the other one as it is; of a whole parameter all of them; what has no default is not put back
        assert_eq!(c.back(Time::SECOND).unwrap()["edits"][0]["v"], json!([1, 0.5]));
        let whole = Column { comp: None, ..c.clone() };
        assert_eq!(whole.text(Time::SECOND), "1, 2");
        assert_eq!(whole.set(Time::SECOND, "3, 4").unwrap()["edits"][0]["v"], json!([3, 4]));
        assert_eq!(whole.back(Time::SECOND * 2).unwrap()["value"], json!([0, 0.5]));
        assert!(Column { def: None, ..c }.back(Time::SECOND).is_none());
    }
}
