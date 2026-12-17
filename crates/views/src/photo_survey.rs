//! Photos beside each other, to choose among many of one thing: those that are chosen, or the set of the one that is, as large as they fit. They are zoomed and moved
//! together, so that each shows the same place; a star or a rejection goes on to the next one; of a set the sharpest has a mark, which says why and decides nothing.
use crate::bg::Bg;
use crate::objects::Obj;
use crate::photo_desk::on;
use crate::photo_grid;
use crate::session::Session;
use crate::viewer::picture::{Painter, shot_of};
use crate::viewer::renders::{Renders, Want};
use crate::viewer::state::Tiles;
use pn_base::Id as Num;
use pn_ui::core::grammar::{self, SelMode};
use pn_engine::playback::ViewerFrame;
use pn_model::{ClipRef, MediaItem, ProjectRef, Sequence, SequenceRef};
use pn_render::viewer::ViewerParams;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("survey.choose", "Choose several photos, or one of a group", "请选择多张照片，或分组里的一张"),
    ("survey.sharpest", "Sharpest", "最清晰"),
    ("survey.eyes", "Of these {of} the sharpest: at the eyes {n} % sharper than the middle one", "这 {of} 张里最清晰：眼睛处比居中的一张清晰 {n}%"),
    ("survey.closed", "Eyes closed", "闭眼"),
    ("survey.closed_n", "Eyes closed: {n}", "{n} 人闭眼"),
    ("survey.photo", "Of these {of} the sharpest: {n} % sharper than the middle one", "这 {of} 张里最清晰：比居中的一张清晰 {n}%"),
];
/// No more are beside each other.
const MOST: usize = 25;
const GAP: f32 = 6.0;
/// Slots of `Renders`: photos as they fit, and the part of each that is seen larger.
const WHOLE: u32 = 100;
const PART: u32 = 200;
/// What is moved is drawn anew when it has rested so long.
const REST: f64 = 0.12;

/// The photos of the open album are shown beside each other.
pub fn shown(s: &Session) -> bool {
    s.viewer.tiles == Tiles::Compare && s.page == crate::session::Page::Photo && !s.toggles.compare && s.seq().is_some_and(|q| q.album)
}
/// What is beside each other now: those that are chosen; one that is chosen of them leaves the others there; else the set of the one that is.
fn gather(s: &mut Session, q: &Sequence) {
    let chosen = s.target_video();
    let Some(c) = s.target_clip() else { return s.viewer.beside.clear() };
    let there = |id: &Num| q.clip(*id).is_some_and(|x| x.enabled || *id == c.id);
    let mut v = std::mem::take(&mut s.viewer.beside);
    if chosen.len() > 1 {
        v = chosen.iter().map(|c| c.id).collect();
        v.sort_by_key(|i| q.clip(*i).map(|c| c.start))
    } else if !v.contains(&c.id) {
        let set = |x: &&ClipRef| x.id == c.id || c.group != 0 && x.group == c.group;
        v = q.video.iter().flat_map(|t| &t.clips).filter(set).map(|x| x.id).collect();
        if v.len() < 2 {
            v.clear()
        }
    }
    v.retain(there);
    v.truncate(MOST);
    s.viewer.beside = v
}
/// The one that is looked at by itself.
pub fn one(s: &mut Session) {
    s.viewer.tiles = Tiles::Off;
    if let Some(c) = s.target_clip() {
        s.look_at(c.id)
    }
}
/// The next photo of those beside each other. False: none are.
pub fn go(s: &mut Session, ui: &mut Ui, dir: i32) -> bool {
    if !shown(s) || s.viewer.beside.is_empty() {
        return false;
    }
    let v = s.viewer.beside.clone();
    // (from the one that is looked at, also where all of them are chosen: what comes next is the next one, never the one that is seen already)
    let at = s.target_clip().and_then(|c| v.iter().position(|i| *i == c.id));
    let to = match at {
        Some(i) => (i as i32 + dir).clamp(0, v.len() as i32 - 1) as usize,
        None if dir > 0 => 0,
        None => v.len() - 1,
    };
    s.push_back();
    s.reach(v[to]);
    ui.relayout();
    true
}
/// One photo got its stars or was rejected: the next one is looked at. (`out`: it is none of them any more, so that of the last one it is the one before.)
pub fn decided(s: &mut Session, ui: &mut Ui, out: bool) {
    let Some(c) = s.target_clip().filter(|_| shown(s) && s.target_video().len() == 1) else { return };
    let last = s.viewer.beside.last() == Some(&c.id);
    if !last || out && s.viewer.beside.len() > 1 {
        go(s, ui, if last { -1 } else { 1 });
    }
}
/// How they are looked at: each as it fits, or so many pixels of the screen to one of the photo, with this place of it (in shares) in the middle.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Look {
    pub zoom: Option<f32>,
    pub at: Vec2,
}
/// Cells of one size that fill an area, as many in a row as makes them largest.
fn cells(area: Rect, n: usize, aspect: f32, line: f32) -> Vec<Rect> {
    let fit = |cols: usize| {
        let rows = n.div_ceil(cols);
        let (w, h) = ((area.w - GAP * (cols + 1) as f32) / cols as f32, (area.h - GAP * (rows + 1) as f32) / rows as f32 - line);
        let w = w.min(h * aspect).max(8.0);
        (w.floor(), (w / aspect).floor(), cols)
    };
    let Some((w, h, cols)) = (1..=n).map(fit).max_by(|a, b| a.0.total_cmp(&b.0)) else { return vec![] };
    let rows = n.div_ceil(cols);
    let y0 = area.cy() - (rows as f32 * (h + line) + GAP * (rows as f32 - 1.0)) * 0.5;
    (0..n)
        .map(|i| {
            let here = if i / cols + 1 == rows { n - i / cols * cols } else { cols };
            let x0 = area.cx() - (here as f32 * w + GAP * (here as f32 - 1.0)) * 0.5;
            rect((x0 + (i % cols) as f32 * (w + GAP)).round(), (y0 + (i / cols) as f32 * (h + line + GAP)).round(), w, h)
        })
        .collect()
}
/// Where the frame of the album lies so that a photo is looked at in its cell, and what of the cell it covers. `part`: where in the frame it is; `size`: the frame in its
/// pixels; `k`: pixels of the screen to a point.
fn frame(cell: Rect, part: [f32; 4], size: Vec2, look: &Look, k: f32) -> (Rect, Rect) {
    let (pw, ph) = (part[2] * size.x, part[3] * size.y);
    let z = look.zoom.map_or((cell.w / pw.max(1.0)).min(cell.h / ph.max(1.0)), |z| z / k);
    let (w, h) = (pw * z, ph * z);
    // (what is smaller than its cell lies in its middle, and nothing is seen beside what is larger)
    let place = |at: f32, long: f32, from: f32, room: f32| {
        let x = from + room * 0.5 - at * long;
        if look.zoom.is_none() || long <= room { from + (room - long) * 0.5 } else { x.clamp(from + room - long, from) }
    };
    let p = rect(place(look.at.x, w, cell.x, cell.w), place(look.at.y, h, cell.y, cell.h), w, h);
    (rect(p.x - part[0] * size.x * z, p.y - part[1] * size.y * z, size.x * z, size.y * z), p.intersect(&cell))
}
/// The part of a frame that is made for a cell that shows some of it, in pixels: with room around it, in steps, so that it stays while one moves a little.
fn needed(frame: Rect, cell: Rect, w: u32, h: u32) -> [u32; 4] {
    let axis = |f0: f32, fl: f32, c0: f32, cl: f32, n: u32| {
        let px = |x: f32| (x - f0) / fl * n as f32;
        let a = (px(c0 - cl * 0.5) / 128.0).floor().max(0.0) as u32 * 128;
        let b = ((px(c0 + cl * 1.5) / 128.0).ceil().max(0.0) as u32 * 128).min(n);
        let a = a.min(n.saturating_sub(16));
        (a, b.max(a + 16).min(n) - a)
    };
    let ((x, pw), (y, ph)) = (axis(frame.x, frame.w, cell.x, cell.w, w), axis(frame.y, frame.h, cell.y, cell.h, h));
    [x, y, pw, ph]
}
#[derive(Default)]
pub struct Survey {
    /// The photo in each slot; 0 = free.
    slots: Vec<Num>,
    painters: Vec<[Painter; 2]>,
    /// Where they lay: photos and their cells.
    lay: Vec<(Num, Rect)>,
    parts: HashMap<Num, Want>,
    /// The project that each was made of: it is made anew when something is done to its picture, not with every step.
    of: HashMap<Num, (u64, ProjectRef)>,
    moved: Option<(Look, Vec<Rect>, f64)>,
    sharp: Option<Bg<Vec<Num>, Arc<Value>>>,
    /// The place under the pointer is wanted at 100 %, or all of them whole again.
    pub zoom: bool,
}
impl Survey {
    /// Which photos there are and where; the cell that the pointer is in, else that of the one that is looked at: zoom and moves are about it.
    pub fn lay(&mut self, ui: &Ui, s: &mut Session, q: &Sequence, area: Rect) -> Option<Rect> {
        gather(s, q);
        let aspect = |c: &ClipRef| {
            let part = pn_commands::tools::photo_part(q, c, s.f.p.media.get(&c.media)?);
            Some((part[2] * q.width as f32 / (part[3] * q.height as f32).max(1.0)).clamp(0.4, 2.5))
        };
        let v: Vec<(Num, f32)> = s.viewer.beside.iter().filter_map(|i| Some((*i, aspect(q.clip(*i)?)?))).collect();
        // (they share one shape: the mean of them)
        let a = (v.iter().map(|x| x.1.ln()).sum::<f32>() / v.len().max(1) as f32).exp();
        let r = cells(area, v.len(), a, photo_grid::LINE);
        self.lay = v.into_iter().map(|x| x.0).zip(r).collect();
        let now = s.target_clip().map_or(0, |c| c.id);
        self.lay.iter().find(|x| ui.over(x.1)).or_else(|| self.lay.iter().find(|x| x.0 == now)).or(self.lay.first()).map(|x| x.1)
    }
    fn slot(&mut self, id: Num) -> usize {
        self.slots.iter().position(|x| *x == id).unwrap_or_else(|| {
            let i = self.slots.iter().position(|x| *x == 0).unwrap_or(self.slots.len());
            if i == self.slots.len() {
                self.slots.push(0);
                self.painters.push(Default::default())
            }
            self.slots[i] = id;
            i
        })
    }
    /// The project in which a photo is seen.
    fn project(&mut self, s: &Session, c: &ClipRef) -> ProjectRef {
        let key = crate::stamp::clip(s, c.id).unwrap_or(0);
        let of = self.of.entry(c.id).or_insert_with(|| (key, s.f.p.clone()));
        if of.0 != key {
            *of = (key, s.f.p.clone())
        }
        of.1.clone()
    }
    /// `live`: what the player shows of the photo that is looked at.
    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, r: &Renders, q: &SequenceRef, live: Option<&Arc<ViewerFrame>>, area: Rect, base: &ViewerParams, look: Look) {
        let (t, k) = (ui.theme, ui.draw.scale);
        if self.lay.is_empty() {
            let text = tr("survey.choose").text;
            ui.draw.text_wrapped(area.centered((area.w - 32.0).max(40.0), 40.0), text, T11, t.text_3, Align::Center, 3);
            ui.node(Id::NONE, "tiles.none", area, Role::Text, text, |_| {});
            return;
        }
        let lay = self.lay.clone();
        for i in 0..self.slots.len() {
            if !lay.iter().any(|x| x.0 == self.slots[i]) {
                let gone = std::mem::take(&mut self.slots[i]);
                self.parts.remove(&gone);
                self.of.remove(&gone);
                r.clear(WHOLE + i as u32);
                r.clear(PART + i as u32)
            }
        }
        // while it is moved nothing new is made
        let (places, now) = (lay.iter().map(|x| x.1).collect::<Vec<_>>(), ui.time());
        if !self.moved.as_ref().is_some_and(|m| m.0 == look && m.1 == places) {
            self.moved = Some((look, places, now))
        }
        let since = self.moved.as_ref().map_or(0.0, |m| now - m.2);
        let rests = since >= REST && !s.dragging();
        if !rests {
            ui.repaint_after((REST - since) as f32 + 0.004)
        }
        let one = s.target_clip().map_or(0, |c| c.id);
        let (told, alone) = (self.told(ui, s, q).unwrap_or_default(), s.target_video().len() == 1);
        let mut number = None;
        // (what was asked for last is made first: the one that is looked at)
        for (id, cell) in lay.iter().filter(|x| x.0 != one).chain(lay.iter().filter(|x| x.0 == one)) {
            let Some(c) = q.clip(*id).cloned() else { continue };
            let Some(m) = s.f.p.media.get(&c.media).cloned() else { continue };
            let i = self.slot(*id);
            let (part, (fw, fh)) = (pn_commands::tools::photo_part(q, &c, &m), pn_commands::tools::photo_whole(q, &c, &m));
            let size = vec2(fw as f32, fh as f32);
            let (at, seen) = frame(*cell, part, size, &look, k);
            ui.draw.rect(seen, t.bg_black);
            let mine = live.filter(|f| *id == one && f.t >= c.start && f.t < c.end());
            if m.offline {
                ui.draw.rect(seen, t.bg_lane);
                ui.draw.icon(seen, "offline", 16.0, t.err)
            } else if let Some(f) = mine {
                self.painters[i][0].draw(ui, &shot_of(f, &s.f.p.color), None, base, at, seen)
            } else {
                let (moment, project) = (pn_commands::tiles::middle(q, &c), self.project(s, &c));
                let (fit, _) = frame(*cell, part, size, &Look { zoom: None, ..look }, k);
                let want = Want::Frame { project: project.clone(), seq: q.id, t: moment, w: (fit.w * k).round() as u32, h: (fit.h * k).round() as u32, only: None, ungraded: s.toggles.bypass, key: None, draft: false };
                match r.get(WHOLE + i as u32, want).0.and_then(|d| d.shot.clone()) {
                    // (what is seen of it larger is on its way)
                    Some(shot) => self.painters[i][0].draw(ui, &shot, None, &ViewerParams { soft: true, ..base.clone() }, at, seen),
                    None => small(ui, s, q, &c, &m, on(at, part), seen),
                }
                if look.zoom.is_some() && at.w > fit.w * 1.02 {
                    // never more pixels than the file has
                    let (w, h) = (((at.w * k).round() as u32).min(fw), ((at.h * k).round() as u32).min(fh));
                    let want = Want::Part { project, seq: q.id, t: moment, w, h, at: needed(at, *cell, w, h) };
                    if rests || !self.parts.contains_key(id) {
                        self.parts.insert(*id, want.clone());
                    }
                    let want = self.parts.get(id).cloned().unwrap_or(want);
                    if let Some(d) = r.get(PART + i as u32, want).0
                        && let (Some(shot), Want::Part { w, h, at: p, .. }) = (&d.shot, &d.want)
                    {
                        let share = [p[0] as f32 / *w as f32, p[1] as f32 / *h as f32, p[2] as f32 / *w as f32, p[3] as f32 / *h as f32];
                        self.painters[i][1].draw(ui, shot, None, base, on(at, share), seen)
                    }
                }
            }
            let tile = ui.make_id(("photo", *id));
            let o = ui.press_row("tiles", *cell, tile);
            let chosen = s.sel.contains(&Obj::Clip(*id));
            let lit = chosen || s.sel.is_empty() && *id == one;
            if lit {
                // as in every grid of tiles: what is chosen 2 pt `accent`, what is in use 1; a dark hair between it and the photo makes it seen on white too
                let w = if chosen { 2.0 } else { 1.0 };
                ui.draw.stroke(seen.inset(-1.0), 0.0, 1.0, t.bg_black);
                ui.draw.stroke(seen.inset(-1.0 - w), 0.0, w, t.accent)
            } else if o.hovered {
                ui.draw.stroke(seen, 0.0, ui.draw.hair(), t.line_strong)
            }
            if !c.enabled {
                ui.plate(seen.x + 6.0, seen.b() - 24.0, tr("grid.rejected").text, T10);
            }
            let says = if ui.recording() { photo_grid::says(s, &c, true) } else { String::new() };
            ui.node(tile, ("photo", *id), *cell, Role::GridItem, &c.name, |n| {
                n.value(says);
                n.addr = format!("clip:{id}");
                n.flag(Flags::SELECTED, lit);
            });
            let mut y = seen.y + 6.0;
            if let Some((_, text)) = told.closed.iter().find(|x| x.0 == *id) {
                let p = ui.plate(seen.x + 6.0, y, text, T10);
                y = p.b() + 4.0;
                let mark = ui.make_id(("closed", *id));
                ui.node(mark, ("closed", *id), p, Role::Text, text, |_| {})
            }
            if let Some((_, why)) = told.sharpest.as_ref().filter(|x| x.0 == *id) {
                let p = ui.plate(seen.x + 6.0, y, tr("survey.sharpest").text, T10);
                let mark = ui.make_id("sharpest");
                let h = ui.interact(p, mark, Sense::HOVER);
                ui.tooltip(&h, why, None, None);
                ui.node(mark, "sharpest", p, Role::Text, why, |_| {})
            }
            // right below the photo, which may be smaller than its cell
            let line = rect(seen.x, seen.b() + 4.0, seen.w.max(150.0).min(cell.r() - seen.x), photo_grid::LINE - 4.0);
            ui.push_scope(("said", *id));
            let free = ui.over_free(rect(cell.x, cell.y, cell.w, cell.h + photo_grid::LINE));
            if let Some(photo_grid::Press::Number(n)) = photo_grid::said(ui, &m, line, free, lit) {
                number = Some((n, if lit && !alone { photo_grid::meant(s) } else { vec![c.clone()] }))
            }
            ui.pop_scope();
            if o.double_clicked {
                // a photo is looked at by itself, as from the grid
                s.viewer.tiles = Tiles::Off;
                s.reach(*id);
                ui.relayout()
            } else if o.clicked && o.dragging {
                // (all of them were moved)
            } else if o.clicked && grammar::select_mode(ui.input.mods) != SelMode::Replace {
                // (one more, one less, or all up to it, as in the strip: G-21, G-22)
                let order: Vec<Num> = lay.iter().map(|x| x.0).collect();
                let at = |x: &Obj| order.iter().position(|i| *x == Obj::Clip(*i)).unwrap_or(0);
                let range = |a: &Obj, b: &Obj| order[at(a).min(at(b))..=at(a).max(at(b))].iter().map(|i| Obj::Clip(*i)).collect();
                s.sel.click(Obj::Clip(*id), grammar::select_mode(ui.input.mods), &range);
                s.hold();
                ui.relayout()
            } else if o.clicked && *id == one && alone {
                self.zoom = true;
                ui.relayout()
            } else if o.clicked {
                s.reach(*id);
                ui.relayout()
            } else if o.right_clicked {
                if !lit {
                    s.reach(*id)
                }
                ui.open_context_menu(Id::new("photo.survey.menu"))
            }
        }
        let menu = Id::new("photo.survey.menu");
        if ui.popup_open(menu) {
            crate::shots::menu(ui, s, menu)
        }
        if let Some((n, v)) = number {
            photo_grid::number_on(s, ui, v, n);
        }
    }
    /// Of a set that is beside each other the sharpest, and why, and where somebody has closed eyes: found in the background, and said only where it is clear.
    fn told(&mut self, ui: &Ui, s: &Session, q: &Sequence) -> Option<Told> {
        let v: Vec<&ClipRef> = self.lay.iter().filter_map(|x| q.clip(x.0)).collect();
        let g = v.first()?.group;
        if g == 0 || v.len() < 2 || v.iter().any(|c| c.group != g || s.f.p.media.get(&c.media).is_none_or(|m| m.offline)) {
            return None;
        }
        // (what was rejected is compared no more, and needs no new look)
        let key: Vec<Num> = v.iter().map(|c| c.id).collect();
        let (app, ids) = (s.app.clone(), key.iter().map(|i| format!("clip:{i}")).collect::<Vec<_>>());
        let bg = self.sharp.get_or_insert_with(|| Bg::new("pounce.sharpest", 1, 16));
        let found = bg.get(&key, 0, &ui.waker(), move || Ok(Arc::new(app.call(&pn_commands::Ctx::none(), "photo", json!({"op": "sharpest", "ids": ids}))?.json))).0?;
        Some(Told { sharpest: told(&found, v.len()), closed: closed(&found) })
    }
    pub fn forget(&mut self, r: &Renders) {
        for i in 0..std::mem::take(&mut self.slots).len() {
            r.clear(WHOLE + i as u32);
            r.clear(PART + i as u32)
        }
        (self.lay, self.parts, self.of, self.moved, self.zoom) = (vec![], HashMap::new(), HashMap::new(), None, false)
    }
}
/// Until it is made: what the strip shows of it. `at`: where all of the photo lies.
fn small(ui: &mut Ui, s: &Session, q: &SequenceRef, c: &ClipRef, m: &Arc<MediaItem>, at: Rect, seen: Rect) {
    let h = *ui.state::<f32>(Id::new(photo_grid::STRIP));
    let Some((tex, whole)) = crate::shots::Shots::small(ui, s, q, c, m, if h > 0.0 { h } else { 96.0 }) else {
        return ui.draw.rect(seen, ui.theme.bg_well);
    };
    let [x, y, w, h] = if whole { [0.0, 0.0, 1.0, 1.0] } else { pn_commands::tools::photo_part(q, c, m) };
    ui.draw.push_clip(seen);
    ui.draw.image(at, &tex, &ImageOpts { uv: [x, y, x + w, y + h], opaque: true, ..Default::default() });
    ui.draw.pop_clip()
}
/// What is said of photos beside each other.
#[derive(Default)]
struct Told {
    sharpest: Option<(Num, String)>,
    closed: Vec<(Num, String)>,
}
/// Photos in which somebody has closed eyes, in words.
fn closed(found: &Value) -> Vec<(Num, String)> {
    let one = |x: &Value| {
        let (n, of) = (x["closed"].as_u64().filter(|n| *n > 0)?, x["people"].as_u64()?);
        Some((pn_commands::id_of(&x["clip"])?, if of == 1 { tr("survey.closed").text.to_string() } else { trf("survey.closed_n", &[("n", &n.to_string())]) }))
    };
    found["sets"][0]["photos"].as_array().into_iter().flatten().filter_map(one).collect()
}
/// The photo that was found to be the sharpest, with its reason in words.
fn told(found: &Value, of: usize) -> Option<(Num, String)> {
    let x = found["sets"].as_array()?.first()?;
    let id = pn_commands::id_of(&x["sharpest"])?;
    let n = x["sharper_percent"].as_f64()?.round().to_string();
    let why = if x["seen_at"] == "eyes" { "survey.eyes" } else { "survey.photo" };
    Some((id, trf(why, &[("n", &n), ("of", &of.to_string())])))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cells_are_as_large_as_they_fit() {
        let area = rect(0.0, 0.0, 1200.0, 800.0);
        // two lying photos below each other, two upright ones side by side
        let lying = cells(area, 2, 2.0, 18.0);
        assert!(lying[0].x == lying[1].x && lying[1].y > lying[0].b() + 17.0, "{lying:?}");
        let upright = cells(area, 2, 0.7, 18.0);
        assert!(upright[0].y == upright[1].y && upright[1].x >= upright[0].r() + GAP);
        for n in 1..=MOST {
            let v = cells(area, n, 1.5, 18.0);
            assert!(v.len() == n && v.iter().all(|r| r.x >= 0.0 && r.r() <= 1200.0 && r.y >= 0.0 && r.b() + 18.0 <= 800.5), "{n}: {v:?}");
        }
    }
    #[test]
    fn each_shows_the_same_place() {
        let (a, b) = (rect(0.0, 0.0, 400.0, 300.0), rect(500.0, 0.0, 400.0, 300.0));
        // a photo of 3000 x 2000 in a square frame, and one with twice the pixels
        let part = [0.0, 1.0 / 6.0, 1.0, 2.0 / 3.0];
        let look = Look { zoom: Some(1.0), at: vec2(0.3, 0.6) };
        for (cell, n) in [(a, 3000.0f32), (b, 6000.0)] {
            let (f, seen) = frame(cell, part, vec2(n, n), &look, 2.0);
            assert_eq!((f.w, seen), (n / 2.0, cell), "a pixel of the photo is one of the screen");
            let p = on(f, part);
            assert!(((cell.cx() - p.x) / p.w - 0.3).abs() < 1e-4 && ((cell.cy() - p.y) / p.h - 0.6).abs() < 1e-4);
        }
        // at its border no more of it is there
        let (f, _) = frame(a, part, vec2(3000.0, 3000.0), &Look { at: vec2(0.0, 1.0), ..look }, 2.0);
        let p = on(f, part);
        assert!(p.x.abs() < 1e-3 && (p.b() - a.b()).abs() < 0.01);
        // whole: as it fits
        let (f, seen) = frame(a, part, vec2(3000.0, 3000.0), &Look { zoom: None, ..look }, 2.0);
        assert!((seen.w - 400.0).abs() < 0.01 && (seen.h - 266.67).abs() < 0.01 && (f.h - 400.0).abs() < 0.01);
    }
    /// What is made of a photo holds all that is seen of it, and stays while one moves a little.
    #[test]
    fn a_part_has_room_around_it() {
        let (cell, w) = (rect(0.0, 0.0, 400.0, 300.0), 6000u32);
        let at = |x: f32| needed(rect(-x, -800.0, 3000.0, 3000.0), cell, w, w);
        let p = at(900.0);
        assert!(p[0] <= 1800 && p[0] + p[2] >= 2600 && p[1] <= 1600 && p[1] + p[3] >= 2200, "{p:?}");
        assert!((p[2] as u64 * p[3] as u64) < 36_000_000 / 8, "only a part: {p:?}");
        let p = at(2600.0);
        assert_eq!(p[0] + p[2], w, "no further than the photo");
        assert_eq!(at(910.0), at(930.0));
    }
    #[test]
    fn what_was_found_has_a_reason() {
        crate::strings::register();
        let v = json!({"sets": [{"sharpest": "clip:7", "sharper_percent": 22.0, "seen_at": "eyes"}]});
        let (id, why) = told(&v, 5).unwrap();
        assert!(id == 7 && why.contains("22") && why.contains('5'));
        assert!(told(&json!({"sets": [{"note": "none of them is sharper than the others"}]}), 5).is_none());
        let v = json!({"sets": [{"photos": [{"clip": "clip:3"}, {"clip": "clip:4", "closed": 1, "people": 1}, {"clip": "clip:5", "closed": 2, "people": 6}]}]});
        let said = closed(&v);
        assert!(said.len() == 2 && said[0].0 == 4 && said[1].0 == 5 && said[1].1.contains('2') && !said[0].1.contains('1'), "{said:?}")
    }
}
