//! Moving, slipping, sizing and trimming by what is typed: "+12", "−1:00", "2s", a timecode (C-52). Without a sign it is the place, the length or the
//! source timecode itself.
use crate::objects::{Edge, Obj};
use crate::session::Session;
use pn_base::{FrameRate, Id, Time};
use pn_model::*;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("number.how", "What it does", "作用"),
    ("number.move", "Move", "移动"),
    ("number.slip", "Slip", "滑移"),
    ("number.length", "Length", "时长"),
    ("number.roll", "Roll", "卷动"),
    ("number.ripple", "Ripple", "波纹"),
    ("number.trim", "Trim", "修剪"),
    ("number.value", "Frames, seconds or timecode", "帧、秒或时间码"),
    ("number.now", "Now {t}", "当前 {t}"),
    ("number.bad", "Frames (+12), seconds (2s) or a timecode (1:00)", "帧（+12）、秒（2s）或时间码（1:00）"),
    ("number.need", "Select clips or edit points", "先选择片段或剪辑点"),
    ("number.same", "It is there already", "已在该处"),
    ("number.before", "The timeline begins at {t}", "时间线从 {t} 开始"),
    ("number.part", "{n} of {m} frames", "{m} 帧中的 {n} 帧"),
];
/// What a number is done with, and what is being typed.
pub struct Number {
    pub objs: Vec<Obj>,
    how: usize,
    text: String,
    why: Option<String>,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum How {
    Move,
    Slip,
    Length,
    Roll,
    Ripple,
    Trim,
}
impl How {
    const CLIPS: [How; 3] = [How::Move, How::Slip, How::Length];
    const CUTS: [How; 3] = [How::Roll, How::Ripple, How::Trim];
    fn key(self) -> &'static str {
        match self {
            How::Move => "move",
            How::Slip => "slip",
            How::Length => "length",
            How::Roll => "roll",
            How::Ripple => "ripple",
            How::Trim => "trim",
        }
    }
}
/// Clips, or cuts, alone: what a number can be typed for.
pub fn mine(objs: &[Obj]) -> bool {
    !objs.is_empty() && (objs.iter().all(|o| matches!(o, Obj::Clip(_))) || objs.iter().all(|o| matches!(o, Obj::Cut(..))))
}
/// What is typed: so many frames of the timeline further, or a place in the frames of `base`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    By(i64),
    At(i64),
}
/// `line`: the rate of the timeline; `base`: what a place counts in.
pub fn read(line: FrameRate, base: &TimeBase, text: &str) -> Option<Typed> {
    let t = text.trim();
    if t.starts_with(['+', '-', '−', '＋', '－']) {
        let zero = TimeBase { rate: line, drop: false, start: 0 };
        return read_time(&zero, TimeFormat::Timecode, t, 0).map(Typed::By);
    }
    read_time(base, TimeFormat::Timecode, t, 0).map(Typed::At)
}
impl Number {
    pub fn of(objs: Vec<Obj>) -> Number {
        Number { objs, how: 0, text: String::new(), why: None }
    }
    fn ways(&self) -> [How; 3] {
        if matches!(self.objs.first(), Some(Obj::Cut(..))) { How::CUTS } else { How::CLIPS }
    }
    fn way(&self) -> How {
        self.ways()[self.how.min(2)]
    }
    fn clips(&self, q: &Sequence) -> Vec<ClipRef> {
        self.objs.iter().filter_map(|o| if let Obj::Clip(i) = o { q.clip(*i).cloned() } else { None }).collect()
    }
    fn cuts(&self) -> Vec<(Id, Edge)> {
        self.objs.iter().filter_map(|o| if let Obj::Cut(c, e) = o { Some((*c, *e)) } else { None }).collect()
    }
    /// What a place counts in, and where it is now.
    fn base(&self, p: &Project, q: &Sequence) -> Option<(TimeBase, i64)> {
        let line = TimeBase { rate: q.rate, drop: q.drop_frame, start: q.rate.to_frame_round(q.start_tc) };
        let f = |t: Time| q.rate.to_frame_round(t);
        Some(match self.way() {
            How::Move => (line, f(self.clips(q).iter().map(|c| c.start).min()?)),
            How::Slip => {
                let c = self.clips(q).into_iter().next()?;
                let m = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media);
                let rate = m.and_then(|m| m.info.video.first()).map(|v| v.rate).filter(|r| r.num > 0 && r.den > 0).unwrap_or(q.rate);
                let start = m.and_then(|m| m.info.start_tc).unwrap_or(0);
                (TimeBase { rate, drop: m.is_some_and(|m| m.info.drop_frame), start }, rate.to_frame(c.source_range().0))
            }
            How::Length => (TimeBase { rate: q.rate, drop: false, start: 0 }, f(self.clips(q).first()?.dur)),
            _ => {
                let (c, e) = *self.cuts().first()?;
                let c = q.clip(c)?;
                (line, f(if e == Edge::Head { c.start } else { c.end() }))
            }
        })
    }
    /// Where the first of what moves begins.
    fn begins(&self, q: &Sequence, linked: bool) -> i64 {
        let ids: Vec<Id> = self.clips(q).iter().map(|c| c.id).collect();
        let ids = if linked { pn_model::edit::expand_linked(q, &ids).into_iter().collect() } else { ids };
        ids.iter().filter_map(|i| q.clip(*i)).map(|c| q.rate.to_frame_round(c.start)).min().unwrap_or(0)
    }
    /// The calls that do it. Err: why not.
    fn calls(&self, s: &Session, q: &Sequence) -> Result<Vec<(&'static str, Value)>, String> {
        let bad = || tr("number.bad").text.to_string();
        let (base, now) = self.base(&s.f.p, q).ok_or_else(bad)?;
        let typed = read(q.rate, &base, &self.text).ok_or_else(bad)?;
        let way = self.way();
        let clips = self.clips(q);
        let addr = |c: &ClipRef| format!("clip:{}", c.id);
        let frames = |n: i64| format!("{n}f");
        let linked = s.toggles.linked;
        let by = match typed {
            Typed::By(n) => n,
            Typed::At(n) => n - now,
        };
        if by == 0 {
            return Err(tr("number.same").text.into());
        }
        Ok(match way {
            How::Move if self.begins(q, linked) + by < 0 => {
                let line = TimeBase { rate: q.rate, drop: q.drop_frame, start: q.rate.to_frame_round(q.start_tc) };
                return Err(trf("number.before", &[("t", &TimeFormat::Timecode.show(&line, 0))]));
            }
            How::Move => vec![("edit", json!({"op": "move", "clips": clips.iter().map(addr).collect::<Vec<_>>(), "dt": frames(by), "linked": linked}))],
            How::Slip => {
                let lead = clips.first().ok_or_else(bad)?;
                // a place in the source is that of the first clip; the others show as much more or less of theirs
                let d = match typed {
                    Typed::By(n) => n,
                    Typed::At(_) => q.rate.to_frame_round(base.rate.from_frame(by).mul_f64(if lead.reverse { -1.0 } else { 1.0 } / lead.speed.max(1e-6))),
                };
                // linked partners go with the first one of theirs
                let mut done: Vec<Id> = vec![];
                let mut v = vec![];
                for c in &clips {
                    if linked && c.link != 0 && done.contains(&c.link) {
                        continue;
                    }
                    done.push(c.link);
                    v.push(("trim", json!({"op": "slip", "clip": addr(c), "delta": frames(d), "linked": linked})))
                }
                v
            }
            // (what follows stays where it is; without room the clip that has none says so)
            How::Length => {
                let mut a = json!({"op": "set", "clips": clips.iter().map(addr).collect::<Vec<_>>(), "keep": "speed", "ripple": false});
                match typed {
                    Typed::At(n) => a["length"] = json!(frames(n)),
                    Typed::By(n) => a["by"] = json!(frames(n)),
                }
                vec![("duration", a)]
            }
            How::Roll | How::Ripple | How::Trim => {
                let edits: Vec<Value> = self.cuts().iter().map(|(c, e)| json!({"clip": format!("clip:{c}"), "edge": e.id()})).collect();
                let op = match way {
                    How::Roll => "roll",
                    How::Ripple => "ripple",
                    _ => "resize",
                };
                let a = json!({"op": op, "edits": edits, "delta": frames(by), "linked": linked});
                vec![("trim", crate::timeline::in_sync(s, a, way == How::Ripple))]
            }
        })
    }
    /// The popover. True: it is done.
    pub fn show(&mut self, s: &mut Session, ui: &mut Ui, label: String, fresh: bool) -> bool {
        let Some(q) = s.seq().cloned() else { return true };
        let t = ui.theme;
        let r = ui.alloc_fill(16.0);
        ui.draw.text_elided(r, &label, T11.weight(600), t.text_2, Align::Left, Elide::Middle);
        ui.space(6.0);
        let keys = self.ways().map(|w| (w.key(), format!("number.{}", w.key())));
        let items: Vec<Choice> = self.ways().iter().zip(&keys).map(|(_, k)| Choice::new(k.0, word(k.0))).collect();
        let r = ui.alloc_fill(22.0);
        if Segmented::new(Caption::keyed("how", tr("number.how").text), &items).at(r).show(ui, &mut self.how).changed {
            self.why = None;
        }
        ui.space(6.0);
        let Some((base, now)) = self.base(&s.f.p, &q) else { return true };
        let fid = ui.id_of("value");
        if fresh {
            ui.set_focus(fid, false);
        }
        let o = TextField::new(Caption::keyed("value", tr("number.value").text)).placeholder("+12  −1:00  2s  01:00:04:00").fill().held().show(ui, &mut self.text);
        if o.cancelled {
            return true;
        }
        let shown = TimeFormat::Timecode.show(&base, now);
        let line = match &self.why {
            Some(w) => w.clone(),
            None => trf("number.now", &[("t", &shown)]),
        };
        let r = ui.alloc_fill(18.0);
        ui.draw.text_elided(r, &line, T11, if self.why.is_some() { t.err } else { t.text_3 }, Align::Left, Elide::End);
        ui.node(WId::NONE, "now", r, Role::Text, &line, |n| {
            n.value(line.clone());
        });
        if !o.ended || self.text.trim().is_empty() {
            return false;
        }
        let calls = match self.calls(s, &q) {
            Ok(v) => v,
            Err(e) => {
                self.why = Some(e);
                ui.set_focus(fid, false);
                return false;
            }
        };
        let own: Vec<Id> = self.objs.iter().filter_map(|o| if let Obj::Clip(c) | Obj::Cut(c, _) = o { Some(*c) } else { None }).collect();
        let name = ui.cmds.label("clip.byNumber");
        match crate::verbs::cut::rippling(s, ui, &name, &own, |s, ui| crate::verbs::object::many(s, ui, label.clone(), calls)) {
            Some(out) => {
                // stopped before that: said, as a drag shows it
                let list: Vec<&Value> = match out["results"].as_array() {
                    Some(v) => v.iter().collect(),
                    None => vec![&out],
                };
                let short = list.iter().map(|x| x.get("result").unwrap_or(x)).find(|x| x["clamped"] == true);
                if let Some(x) = short {
                    let part = trf("number.part", &[("n", &x["applied_f"].to_string()), ("m", &x["requested_f"].to_string())]);
                    s.toast(ui, Toast::new(ToastKind::Info, format!("{label} · {part}")));
                }
                true
            }
            None => {
                ui.set_focus(fid, false);
                false
            }
        }
    }
}
type WId = pn_ui::prelude::Id;
fn word(key: &str) -> &'static str {
    match key {
        "move" => tr("number.move").text,
        "slip" => tr("number.slip").text,
        "length" => tr("number.length").text,
        "roll" => tr("number.roll").text,
        "ripple" => tr("number.ripple").text,
        _ => tr("number.trim").text,
    }
}
