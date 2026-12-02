//! Typing a title in the picture (G-18): the caret is in the text where the renderer draws it, every keystroke is live, Escape, ⌘Return and a
//! press elsewhere keep it. One step of the history.
use crate::objects::*;
use crate::session::{Axis, Page, Session};
use crate::verbs::time::player;
use crate::viewer::controls::{Placed, measured, title_geom};
use crate::viewer::picture::Pic;
use pn_base::Id;
use pn_base::*;
use pn_model::*;
use pn_render::titles::TitleBounds;
use pn_ui::prelude::*;
use pn_ui::text::edit::{EditLayout, EditLine};
use serde_json::json;
use std::ops::Range;

#[derive(Clone, Debug)]
pub struct Typing {
    pub clip: Id,
    /// Pointer position that the caret goes to; None: the end.
    at: Option<Vec2>,
    /// Not shown yet.
    fresh: bool,
    /// Something has been typed.
    began: bool,
    asked: u64,
    /// The text as it was typed last and its looks, which follow from one key to the next.
    last: String,
    runs: Vec<TextRun>,
}
fn chars_to(s: &str, byte: usize) -> u32 {
    str::get(s, ..byte).map_or(0, |t| t.chars().count()) as u32
}
/// Part of a title's text, in characters.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Chars {
    pub clip: Id,
    pub from: u32,
    pub to: u32,
}
impl Chars {
    /// The part while it is one of a text of this title.
    pub fn of(s: &Session, clip: Id) -> Option<Chars> {
        let c = s.viewer.chars.filter(|c| c.clip == clip)?;
        let n = s.seq()?.clip(clip)?.gen_params.text("text").chars().count() as u32;
        (c.from < c.to && c.to <= n).then_some(c)
    }
}
/// Put the caret into a title. Without a viewer on the screen its field in the Inspector takes the text.
pub fn edit(ui: &mut Ui, s: &mut Session, clip: Id, at: Option<Vec2>) {
    let Some(c) = s.seq().and_then(|q| q.clip(clip)).cloned().filter(|c| c.kind == ClipKind::Title) else { return };
    if !s.is_video(clip) || s.page == Page::Deliver {
        ui.choose_text(&format!("title:{clip}.text"));
        return;
    }
    if let Some(why) = locked(s, clip) {
        ui.set_hint(why);
        return;
    }
    if let Some(w) = off(s, clip) {
        s.in_way(ui, w);
        return;
    }
    if s.ids(Kind::Clip).last() != Some(&clip) || s.axis() != Axis::Timeline {
        s.click(Obj::Clip(clip), None);
    }
    s.choose_clip();
    // the text is open over the clip: the verbs are the clip's when it is left (G-07)
    s.sub.clear();
    let pb = player(s, Axis::Timeline);
    pb.pause();
    if !(c.start <= s.f.t && s.f.t < c.end()) {
        s.push_back();
        let t = s.f.t.clamp(c.start, (c.end() - s.rate().frame_dur()).max(c.start));
        s.place_playhead(t, false);
    }
    s.viewer.text = Some(Typing { clip, at, fresh: true, began: false, asked: ui.frame_no(), last: String::new(), runs: vec![] });
    ui.relayout();
}
/// What is off is not typed into (G-98): the reason.
fn off(s: &Session, clip: Id) -> Option<crate::awake::Way> {
    crate::awake::switches(s, "param_set", &json!({"target": format!("title:{clip}"), "values": {"text": ""}})).err()
}
pub fn locked(s: &Session, clip: Id) -> Option<&'static str> {
    s.seq().and_then(|q| q.find(clip)).is_some_and(|f| f.0.locked).then(|| tr("viewer.locked").text)
}
/// Before the panels: what was asked for and no viewer took goes to the Inspector.
pub fn update(ui: &mut Ui, s: &mut Session) {
    let Some(t) = &s.viewer.text else { return };
    let clip = t.clip;
    if t.fresh && ui.frame_no() > t.asked + 2 {
        s.viewer.text = None;
        ui.choose_text(&format!("title:{clip}.text"));
    }
}
/// The renderer's own line boxes as a place to type.
struct Surface<'a> {
    b: &'a TitleBounds,
    place: Placed,
    map: PictureMap,
}
impl Surface<'_> {
    fn screen(&self, p: Vec2) -> Vec2 {
        self.map.to_screen(self.place.to_frame(p - self.place.frame * 0.5))
    }
    /// Both ends of the caret in front of a byte (frame pixels before the clip's transform).
    fn at(&self, byte: usize) -> (Vec2, Vec2) {
        let Some(l) = self.b.lines.iter().rfind(|l| byte >= l.start).or(self.b.lines.first()) else {
            let h = self.place.frame.y * 0.06;
            let a = self.b.anchor;
            return if self.b.vertical { (vec2(a.x - h * 0.5, a.y), vec2(a.x + h * 0.5, a.y)) } else { (vec2(a.x, a.y - h * 0.5), vec2(a.x, a.y + h * 0.5)) };
        };
        l.caret(byte, self.b.vertical)
    }
}
impl EditSurface for Surface<'_> {
    fn layout(&self) -> EditLayout {
        let mut lines: Vec<EditLine> = self
            .b
            .lines
            .iter()
            .map(|l| {
                let mut v: Vec<(usize, f32)> = l.carets.iter().map(|c| (c.0.saturating_sub(l.start), c.1)).collect();
                v.sort_by_key(|c| c.0);
                v.dedup_by_key(|c| c.0);
                EditLine { range: l.start..l.end.max(l.start), stops: v.into() }
            })
            .collect();
        if lines.is_empty() {
            lines.push(EditLine { range: 0..0, stops: vec![(0, 0.0)].into() });
        }
        let across = |l: &pn_render::titles::LineBounds| if self.b.vertical { l.rect.w } else { l.rect.h };
        EditLayout { lines, line_height: self.b.lines.first().map_or(1.0, |l| across(l).max(1.0)) }
    }
    fn hit(&self, p: Vec2) -> usize {
        let v = self.place.to_layer(self.map.to_picture(p)) + self.place.frame * 0.5;
        let down = self.b.vertical;
        let far = |l: &pn_render::titles::LineBounds| {
            let (a, b, v) = if down { (l.rect.x, l.rect.r(), v.x) } else { (l.rect.y, l.rect.b(), v.y) };
            (a - v).max(v - b).max(0.0)
        };
        let Some(l) = self.b.lines.iter().min_by(|a, b| far(a).total_cmp(&far(b))) else { return 0 };
        let along = if down { v.y } else { v.x };
        l.carets.iter().min_by(|a, b| (a.1 - along).abs().total_cmp(&(b.1 - along).abs())).map_or(l.start, |c| c.0)
    }
    fn caret(&self, byte: usize) -> (Vec2, Vec2) {
        let (a, b) = self.at(byte);
        (self.screen(a), self.screen(b))
    }
    fn mark(&self, ui: &mut Ui, r: Range<usize>, composed: bool) {
        let t = ui.theme;
        for l in self.b.lines.iter().filter(|l| l.start <= r.end && l.end >= r.start) {
            let x = |b: usize| l.carets.iter().min_by_key(|c| c.0.abs_diff(b)).map_or(if self.b.vertical { l.rect.y } else { l.rect.x }, |c| c.1);
            let (a, z) = (x(r.start.max(l.start)), x(r.end.min(l.end)));
            let (a, z) = (a.min(z), a.max(z));
            if z - a < 0.01 {
                continue;
            }
            let m = if self.b.vertical { rect(l.rect.x, a, l.rect.w, z - a) } else { rect(a, l.rect.y, z - a, l.rect.h) };
            if composed {
                // below the characters, at the right of columns
                let (p, q) = if self.b.vertical { (vec2(m.r(), m.y), vec2(m.r(), m.b())) } else { (vec2(m.x, m.b()), vec2(m.r(), m.b())) };
                ui.draw.line_butt(self.screen(p), self.screen(q), 1.5, t.osc_line);
            } else {
                // the letters are in the picture below: a wash over them would change their colour
                let q = [vec2(m.x, m.y), vec2(m.r(), m.y), vec2(m.r(), m.b()), vec2(m.x, m.b())].map(|p| self.screen(p));
                ui.cased_line(&q, true, 1.0, t.accent, None);
            }
        }
    }
}
/// Characters that the Inspector styles, marked in the picture while nobody types (nothing that is chosen is hidden).
pub fn marks(ui: &mut Ui, s: &Session, q: &Sequence, pic: &Pic) {
    let Some(k) = s.viewer.chars.filter(|_| s.viewer.text.is_none()).and_then(|k| Chars::of(s, k.clip)) else { return };
    if s.ids(Kind::Clip).last() != Some(&k.clip) {
        return;
    }
    let Some(c) = q.clip(k.clip).filter(|c| c.start <= s.f.t && s.f.t < c.end()) else { return };
    let text = c.gen_params.text("text");
    let byte = |n: u32| text.char_indices().nth(n as usize).map_or(text.len(), |x| x.0);
    let b = measured(q, c, s.f.t);
    Surface { b: &b, place: Placed::of(&s.f.p, q, c, s.f.t), map: pic.map_of(q, k.clip) }.mark(ui, byte(k.from)..byte(k.to), false);
}
/// The title being typed. True while there is one: the handles are away.
pub fn show(ui: &mut Ui, s: &mut Session, q: &Sequence, pic: &Pic) -> bool {
    let Some(mut t) = s.viewer.text.clone() else { return false };
    let Some(c) = q.clip(t.clip).cloned().filter(|c| c.kind == ClipKind::Title) else {
        s.viewer.text = None;
        return false;
    };
    let place = Placed::of(&s.f.p, q, &c, s.f.t);
    let b = measured(q, &c, s.f.t);
    let map = pic.map_of(q, c.id);
    let f = Surface { b: &b, place, map };
    let g = title_geom(&place, &b);
    let corners = [0u8, 1, 2, 3].map(|i| map.to_screen(g.corner(i)));
    let (x, y) = (corners.map(|p| p.x), corners.map(|p| p.y));
    let (x0, x1) = (x.into_iter().fold(f32::MAX, f32::min), x.into_iter().fold(f32::MIN, f32::max));
    let (y0, y1) = (y.into_iter().fold(f32::MAX, f32::min), y.into_iter().fold(f32::MIN, f32::max));
    let box_ = rect(x0, y0, (x1 - x0).max(24.0), (y1 - y0).max(16.0)).inset(-10.0);
    let id = ui.id_of("text");
    let mut text = c.gen_params.text("text").to_string();
    let caret = t.at.map(|p| f.hit(p));
    if std::mem::take(&mut t.fresh) {
        ui.set_focus(id, false);
    }
    // the words of a preset go with the first key, words of one's own stay (G-18)
    let untouched = schemas::TITLE_PRESETS.iter().any(|p| pn_render::titles::preset(p.id).is_some_and(|x| x.text("text") == text));
    let caret = if untouched { None } else { caret.or(Some(text.len())) };
    let o = EditOpts { multiline: true, keep: true, select_all: untouched, caret, vertical: b.vertical, ..Default::default() };
    let before = text.clone();
    let (_, e) = ui.edit_over(id, box_, &mut text, &f, &o);
    if e.editing {
        let at = |b: usize| chars_to(&text, b);
        let k = Chars { clip: t.clip, from: at(e.sel.start), to: at(e.sel.end) };
        s.viewer.chars = (k.from < k.to).then_some(k);
        let at = crate::verbs::title::Caret { clip: t.clip, from: k.from, to: k.to, text: text.clone() };
        if s.viewer.caret.as_ref() != Some(&at) {
            s.viewer.caret = Some(at);
        }
    }
    if let Some((r, copied)) = &e.copied {
        // looks travel with the characters inside the application; elsewhere they are plain text
        let at = |b: usize| chars_to(&before, b);
        s.viewer.copied = Some((copied.clone(), pn_model::rich::cut_out(&c.runs, at(r.start), at(r.end))));
    }
    let name = tr("viewer.title_text");
    let value = text.clone();
    ui.node(id, "text", box_, Role::TextArea, name.text, |n| {
        n.value(value);
        n.addr = format!("title:{}.text", c.id);
    });
    let label = format!("{} · {}", schemas::title().def("text").map_or("", crate::params::param_name), c.name);
    if !t.began {
        (t.last, t.runs) = (before.clone(), c.runs.clone())
    }
    if e.changed {
        let at = |b: usize| chars_to(&text, b);
        // what was pasted brings the looks it was copied with
        let pasted = e.pasted.as_ref().zip(s.viewer.copied.as_ref()).filter(|(r, (copied, runs))| !runs.is_empty() && str::get(&text, (*r).clone()) == Some(copied.as_str()));
        t.runs = match pasted {
            Some((r, (copied, runs))) => {
                let (p, n, len) = (at(r.start), copied.chars().count() as u32, text.chars().count() as u32);
                // the text around it, without the new characters
                let around: String = text.chars().enumerate().filter(|(i, _)| (*i as u32) < p || *i as u32 >= p + n).map(|x| x.1).collect();
                pn_model::rich::put_in(&pn_model::rich::follow(&t.runs, &t.last, &around), p, n, runs, len)
            }
            None => pn_model::rich::follow(&t.runs, &t.last, &text),
        };
        t.last = text.clone();
    }
    // a whole typing is one step: every key is a change of the title as it was before, so the looks go with the text
    let (tool, args) = if t.runs.is_empty() && c.runs.is_empty() {
        ("param_set", json!({"targets": [format!("title:{}", c.id)], "values": {"text": text}, "at": "playhead"}))
    } else {
        ("title", json!({"op": "set", "clips": [format!("clip:{}", c.id)], "text": text, "runs": t.runs}))
    };
    if e.changed && !e.commit {
        s.set(ui, if t.began { EditPhase::Change } else { EditPhase::Begin }, &label, tool, args);
        t.began = true;
        ui.relayout();
    } else if e.commit {
        match (t.began, e.changed) {
            (true, _) => s.set(ui, EditPhase::End, &label, tool, args),
            (false, true) => s.set(ui, EditPhase::Once, &label, tool, args),
            _ => {}
        }
        s.viewer.text = None;
        ui.relayout();
        return true;
    }
    if !e.editing && t.asked + 2 < ui.frame_no() {
        // the focus went elsewhere before anything was typed
        s.viewer.text = None;
        return false;
    }
    ui.set_hint(tr("ui.text_keeps").text);
    s.viewer.text = Some(t);
    true
}
