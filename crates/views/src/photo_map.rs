//! Photos where they were taken, on a map of the world: those that lie near each other on the screen are one mark with their number. A mark is clicked to choose
//! its photos (⇧ adds them), twice to come nearer; the map is dragged or scrolled, pinched or ⌥-scrolled to come nearer, and fits all of them by the key of
//! Fit. Its menu puts the chosen photos where it was opened, forgets what was told of their places, or places them by tracks of where one was (GPX). The map is
//! the system's (Apple Maps, drawn on this Mac of what comes over the network); without it, lines of latitude and longitude.
use crate::objects::{Obj, ObjDrag};
use crate::session::Session;
use pn_base::Id as Num;
use pn_gpu::Tex;
use pn_model::*;
use pn_ui::core::{MapAsk, MapPicture, OpenPanel, Ticket};
use pn_ui::i18n::{Entry, tr, trf};
use pn_ui::prelude::*;
use serde_json::json;
use std::f64::consts::PI;
use std::path::PathBuf;

pub const STRINGS: &[Entry] = &[
    ("map.badge", "Map", "地图"),
    ("map.here", "Put the chosen photos here", "把选中的照片放到这里"),
    ("map.forget", "Forget where the chosen photos are", "清除选中照片的位置"),
    ("map.track", "Places from a track…", "按轨迹设定位置…"),
    ("map.all", "Show all of them", "显示全部"),
    ("map.placed", "{n} of {of} photos have a place", "{of} 张照片里 {n} 张有位置"),
    ("map.none", "None of these photos has a place. Choose photos and put them on the map with its menu, or give a track of where you were", "这些照片都没有位置。选中照片后用地图的菜单放上去，或者用你走过的轨迹设定"),
    ("map.no_map", "No map: {why}", "没有地图：{why}"),
    ("map.mark", "{n} photos", "{n} 张照片"),
    ("map.apple", "Map: Apple", "地图：Apple"),
    ("map.put", "On the map", "放到地图上"),
    ("map.drop", "Put here", "放到这里"),
    ("map.choose", "Choose photos first", "请先选中照片"),
    ("map.only", "Only for photos: the map of an album", "只用于照片：相册的地图"),
];
/// The world is at least so many points wide, and at most as wide as a street is seen at.
const LEAST: f64 = 256.0;
const MOST: f64 = 256.0 * 524_288.0;
/// Photos that are closer than this on the screen are one mark.
const NEAR: f32 = 30.0;
/// What is moved is asked of the system again when it has rested so long.
const REST: f64 = 0.3;
/// Latitude beyond which the square of the world ends.
const EDGE: f64 = 85.051_128_78;

/// Where a place lies in the square of the world (Web Mercator): from the west and from the north, 0 to 1.
pub fn world([lat, lon]: [f64; 2]) -> [f64; 2] {
    let a = lat.clamp(-EDGE, EDGE).to_radians();
    [(lon + 180.0) / 360.0, (1.0 - (a.tan() + 1.0 / a.cos()).ln() / PI) / 2.0]
}
/// The place of a point of the square of the world.
pub fn place([x, y]: [f64; 2]) -> [f64; 2] {
    [(PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees(), x * 360.0 - 180.0]
}
/// A mark of photos that lie together.
struct Mark {
    at: Vec2,
    clips: Vec<Num>,
    names: Vec<String>,
    chosen: bool,
}
#[derive(Default)]
pub struct Map {
    /// The middle of what is seen in the square of the world, and how many points wide the world is; 0 until it was fitted.
    mid: [f64; 2],
    width: f64,
    /// What it was fitted to: the album and how many of its photos had a place.
    fitted: Option<(Num, usize)>,
    /// The map that is drawn, and of which part of the world.
    base: Option<(Tex, [f64; 4])>,
    asked: Option<(Ticket<Result<MapPicture, String>>, [f64; 4])>,
    why: Option<String>,
    /// When it was moved last.
    moved: f64,
    /// Where its menu was opened, in the world.
    menu_at: [f64; 2],
    track: Option<(Ticket<Vec<PathBuf>>, Vec<String>)>,
}
/// The map is shown in the viewer.
pub fn shown(s: &Session) -> bool {
    s.viewer.tiles == crate::viewer::state::Tiles::Map && !s.toggles.compare && s.seq().is_some_and(|q| q.album)
}
impl Map {
    fn seen(&self, area: Rect) -> [f64; 4] {
        let (hw, hh) = (area.w as f64 / 2.0 / self.width, area.h as f64 / 2.0 / self.width);
        [self.mid[0] - hw, self.mid[1] - hh, self.mid[0] + hw, self.mid[1] + hh]
    }
    fn on_screen(&self, area: Rect, w: [f64; 2]) -> Vec2 {
        vec2(area.cx() + ((w[0] - self.mid[0]) * self.width) as f32, area.cy() + ((w[1] - self.mid[1]) * self.width) as f32)
    }
    fn in_world(&self, area: Rect, p: Vec2) -> [f64; 2] {
        [self.mid[0] + (p.x - area.cx()) as f64 / self.width, self.mid[1] + (p.y - area.cy()) as f64 / self.width]
    }
    /// What is seen stays within the world.
    fn hold(&mut self, area: Rect) {
        self.width = self.width.clamp(LEAST.max(area.w.max(area.h) as f64 * 0.5), MOST);
        for k in 0..2 {
            let half = [area.w, area.h][k] as f64 / 2.0 / self.width;
            self.mid[k] = if half >= 0.5 { 0.5 } else { self.mid[k].clamp(half, 1.0 - half) }
        }
    }
    /// All of these places are seen, with room around them.
    fn fit(&mut self, area: Rect, all: &[[f64; 2]]) {
        let w: Vec<[f64; 2]> = all.iter().map(|p| world(*p)).collect();
        let (mut lo, mut hi) = ([1.0f64, 1.0], [0.0f64, 0.0]);
        for p in &w {
            (0..2).for_each(|k| { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]) })
        }
        if w.is_empty() {
            // (where people live most: the middle of the north, the world as high as what is seen and more)
            (self.mid, self.width) = ([0.5, 0.36], area.h as f64 * 1.6);
        } else {
            self.mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
            // (one place, or several in one street: as a town is seen)
            let span = (hi[0] - lo[0]).max((hi[1] - lo[1]) * (area.w / area.h.max(1.0)) as f64).max(area.w as f64 / (256.0 * 16_384.0));
            self.width = area.w as f64 * 0.7 / span;
        }
        self.hold(area);
        self.moved = f64::MIN;
    }
    fn zoom(&mut self, area: Rect, at: Vec2, by: f64) {
        let p = self.in_world(area, at);
        self.width *= by;
        self.hold(area);
        // (what is under the pointer stays there)
        let q = self.in_world(area, at);
        self.mid = [self.mid[0] + p[0] - q[0], self.mid[1] + p[1] - q[1]];
        self.hold(area)
    }
    /// The photos of the album that are shown, and the map of those that have a place, in the viewer.
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, q: &SequenceRef, area: Rect) {
        let t = ui.theme;
        let id = Id::new("photo.map");
        let (found, _) = crate::photo_grid::list(&s.f.p, q, crate::photo_grid::view(ui));
        let placed: Vec<(Num, [f64; 2], String)> =
            found.iter().filter_map(|f| Some((f.clip.as_ref()?.id, f.media.located()?, f.media.name.clone()))).collect();
        if self.fitted != Some((q.id, placed.len())) || self.width == 0.0 || ui.command("view.fit") {
            self.fit(area, &placed.iter().map(|x| x.1).collect::<Vec<_>>());
            self.fitted = Some((q.id, placed.len()));
        }
        self.hold(area);
        let now = ui.time();
        // ---- the pointer
        let o = ui.interact(area, id, Sense::CLICK | Sense::DRAG | Sense::SCROLL | Sense::ZOOM);
        let before = (self.mid, self.width);
        if o.dragging {
            self.mid = [self.mid[0] - o.delta.x as f64 / self.width, self.mid[1] - o.delta.y as f64 / self.width];
            self.hold(area)
        }
        if o.zoom != 0.0 {
            self.zoom(area, ui.input.mouse, (1.0 + o.zoom as f64).clamp(0.5, 2.0))
        }
        if o.scroll != vec2(0.0, 0.0) {
            if ui.input.mods.alt() {
                self.zoom(area, ui.input.mouse, (1.0 + o.scroll.y as f64 * if o.scroll_precise { 0.01 } else { 0.1 }).clamp(0.5, 2.0))
            } else {
                self.mid = [self.mid[0] - o.scroll.x as f64 / self.width, self.mid[1] - o.scroll.y as f64 / self.width];
                self.hold(area)
            }
        }
        if (self.mid, self.width) != before {
            self.moved = now;
            ui.repaint()
        }
        // ---- the map of the system, of what is seen once it rests
        if let Some((tk, of)) = &self.asked
            && let Some(r) = tk.poll()
        {
            match r {
                Ok(m) => {
                    self.base = Some((pn_gpu::gpu().main.texture_from(m.w, m.h, pn_gpu::fmt::RGBA8, &m.px), *of));
                    self.why = None
                }
                Err(e) => self.why = Some(e),
            }
            self.asked = None;
            ui.repaint()
        }
        let seen = self.seen(area);
        let k = ui.draw.scale as f64;
        let rests = now - self.moved >= REST && !o.dragging;
        let have = self.base.as_ref().map(|b| b.1).or(self.asked.as_ref().map(|a| a.1));
        if rests && self.asked.is_none() && have != Some(seen) && !placed.is_empty() {
            let (w, h) = ((area.w as f64 * k).round() as u32, (area.h as f64 * k).round() as u32);
            if w >= 16 && h >= 16 {
                self.asked = Some((ui.plat.map(MapAsk { of: seen, w, h, dark: !t.opts.light }), seen));
            }
        } else if !rests {
            ui.repaint_after((REST - (now - self.moved)) as f32 + 0.01)
        }
        // ---- drawn
        ui.draw.push_clip(area);
        ui.draw.rect(area, t.bg_panel);
        match &self.base {
            Some((tex, of)) => {
                let (a, b) = (self.on_screen(area, [of[0], of[1]]), self.on_screen(area, [of[2], of[3]]));
                ui.draw.image(rect(a.x, a.y, b.x - a.x, b.y - a.y), tex, &ImageOpts { opaque: true, ..Default::default() })
            }
            None => self.lines(ui, area, seen),
        }
        let marks = marks(self, area, &placed, s);
        let over = if o.hovered { marks.iter().position(|m| (m.at - ui.input.mouse).len() <= radius(m.clips.len()) + 2.0) } else { None };
        for (i, m) in marks.iter().enumerate() {
            let r = radius(m.clips.len());
            // (light on any map, dark around it; the chosen ones in the accent)
            let fill = if m.chosen { t.accent } else { t.text_2 };
            ui.draw.circle(m.at, r + 1.5, if over == Some(i) { t.text_1 } else { t.bg_app });
            ui.draw.circle(m.at, r, fill);
            if m.clips.len() > 1 {
                ui.draw.text_in(rect(m.at.x - r, m.at.y - r, 2.0 * r, 2.0 * r), &m.clips.len().to_string(), N10, t.text_inv, Align::Center);
            }
        }
        // what it says below
        let line = rect(area.x + 10.0, area.b() - 22.0, area.w - 20.0, 18.0);
        let n = found.iter().filter(|f| f.clip.is_some()).count();
        let mut said = if placed.is_empty() { String::new() } else { trf("map.placed", &[("n", &placed.len().to_string()), ("of", &n.to_string())]) };
        if let Some(w) = self.why.as_ref().filter(|w| !w.is_empty()) {
            said = format!("{said} · {}", trf("map.no_map", &[("why", w)]))
        } else if self.base.is_some() {
            said = format!("{said} · {}", tr("map.apple").text)
        }
        if !said.is_empty() {
            let w = (ui.draw.text.width(&said, T11) + 16.0).min(line.w);
            ui.draw.rrect(rect(line.x, line.y, w, line.h), R4, veil(0.6));
            ui.draw.text_elided(line.inset2(8.0, 0.0), &said, T11, t.text_2, Align::Left, Elide::End);
        }
        if placed.is_empty() {
            let text = tr("map.none").text;
            ui.draw.text_wrapped(area.centered((area.w - 64.0).clamp(40.0, 420.0), 60.0), text, T11, t.text_2, Align::Center, 3);
        }
        ui.draw.pop_clip();
        // ---- what the pointer did
        let name = over.map(|i| marks[i].names.iter().take(3).cloned().collect::<Vec<_>>().join(", ") + if marks[i].names.len() > 3 { " …" } else { "" });
        if let Some(n) = &name {
            ui.tooltip(&o, n, None, None)
        }
        ui.node(id, "map", area, Role::Image, &said, |_| {});
        if o.double_clicked {
            match over {
                Some(i) => {
                    let all: Vec<[f64; 2]> = placed.iter().filter(|x| marks[i].clips.contains(&x.0)).map(|x| x.1).collect();
                    let was = self.width;
                    self.fit(area, &all);
                    self.width = self.width.max(was * 2.0);
                    self.hold(area)
                }
                None => self.zoom(area, ui.input.mouse, 2.0),
            }
            ui.repaint()
        } else if o.clicked && !o.dragging
            && let Some(i) = over
        {
            choose(s, &marks[i].clips, ui.input.mods.shift());
            ui.relayout()
        }
        if o.right_clicked {
            self.menu_at = self.in_world(area, ui.input.mouse);
            ui.open_context_menu(id.child("menu"))
        }
        // photos that are dragged from the strip go where they are let go
        let ok = |d: &ObjDrag| !d.0.is_empty() && d.0.iter().all(|o| matches!(o, Obj::Clip(c) if q.clip(*c).is_some()));
        if let Some(d) = ui.drop_target::<ObjDrag>(area, ok).filter(|d| d.over) {
            ui.drag_plate(tr("map.drop").text, false);
            if d.dropped {
                let at = place(self.in_world(area, ui.input.mouse));
                let clips: Vec<ClipRef> = d.payload.0.iter().filter_map(|o| if let Obj::Clip(c) = o { q.clip(*c).cloned() } else { None }).collect();
                run(s, ui, &clips, json!({"at": [round(at[0]), round(at[1])]}), tr("map.put").text)
            }
        }
        let chosen = crate::photo_grid::meant(s);
        let menu = || {
            let ok = !chosen.is_empty();
            let no = (!ok).then(|| tr("map.choose").text);
            Menu::new().item("here", tr("map.here").text).unavailable(no).item("forget", tr("map.forget").text).unavailable(no).sep().item("track", tr("map.track").text).item("all", tr("map.all").text)
        };
        match ui.context_menu_at(id.child("menu"), menu).as_deref() {
            Some("here") => {
                let at = place(self.menu_at);
                run(s, ui, &chosen, json!({"at": [round(at[0]), round(at[1])]}), tr("map.put").text)
            }
            Some("forget") => run(s, ui, &chosen, json!({"off": true}), tr("map.forget").text),
            Some("track") => {
                let ids = if chosen.len() > 1 { chosen.iter().map(|c| format!("clip:{}", c.id)).collect() } else { vec![] };
                let p = OpenPanel::files().types(&["gpx"]).title(tr("map.track").text.trim_end_matches('…'));
                self.track = Some((ui.plat.open_panel(p), ids))
            }
            Some("all") => {
                self.fit(area, &placed.iter().map(|x| x.1).collect::<Vec<_>>());
                ui.repaint()
            }
            _ => {}
        }
        if let Some((tk, ids)) = &self.track
            && let Some(files) = tk.poll()
        {
            let ids = ids.clone();
            self.track = None;
            if !files.is_empty() {
                let mut a = json!({"op": "locate", "track": files, "label": tr("map.track").text.trim_end_matches('…')});
                if ids.is_empty() { a["album"] = json!(format!("timeline:{}", q.id)) } else { a["ids"] = json!(ids) }
                s.run(ui, "photo", a);
                self.fitted = None
            }
        }
    }
    /// Lines of latitude and longitude, where the system has no map.
    fn lines(&self, ui: &mut Ui, area: Rect, seen: [f64; 4]) {
        let ink = ui.theme.line_soft;
        let deg = 360.0 * 90.0 / self.width;
        let step = [0.001, 0.002, 0.005, 0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0].into_iter().find(|s| *s >= deg).unwrap_or(30.0);
        let (w, e) = (place([seen[0], 0.5])[1], place([seen[2], 0.5])[1]);
        let mut lon = (w / step).floor() * step;
        while lon <= e {
            let x = self.on_screen(area, world([0.0, lon])).x;
            ui.draw.vline(x, area.y, area.h, ink);
            lon += step
        }
        let (n, so) = (place([0.5, seen[1]])[0], place([0.5, seen[3]])[0]);
        let mut lat = (so / step).floor() * step;
        while lat <= n {
            let y = self.on_screen(area, world([lat, 0.0])).y;
            ui.draw.hline(area.x, y, area.w, ink);
            lat += step
        }
    }
}
fn radius(n: usize) -> f32 {
    6.0 + 2.5 * (n as f32).log2().min(8.0)
}
fn round(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}
/// Photos that lie close together on the screen are one mark, where the mean of them is.
fn marks(m: &Map, area: Rect, placed: &[(Num, [f64; 2], String)], s: &Session) -> Vec<Mark> {
    let mut cells: std::collections::HashMap<(i32, i32), usize> = Default::default();
    let mut out: Vec<Mark> = vec![];
    let mut sum: Vec<Vec2> = vec![];
    for (c, at, name) in placed {
        let p = m.on_screen(area, world(*at));
        if !area.inset(-NEAR).contains(p) {
            continue;
        }
        let key = ((p.x / NEAR).floor() as i32, (p.y / NEAR).floor() as i32);
        let i = *cells.entry(key).or_insert_with(|| {
            out.push(Mark { at: p, clips: vec![], names: vec![], chosen: false });
            sum.push(vec2(0.0, 0.0));
            out.len() - 1
        });
        out[i].clips.push(*c);
        out[i].names.push(name.clone());
        out[i].chosen |= s.sel.contains(&Obj::Clip(*c));
        sum[i] = sum[i] + p;
    }
    for (o, p) in out.iter_mut().zip(sum) {
        o.at = p * (1.0 / o.clips.len() as f32)
    }
    out
}
/// Its photos are chosen, the first of them looked at; with ⇧ they come to those that are.
fn choose(s: &mut Session, clips: &[Num], add: bool) {
    let Some(first) = clips.first() else { return };
    let was: Vec<Obj> = if add { s.sel.to_vec() } else { vec![] };
    s.reach(*first);
    for o in was.into_iter().chain(clips.iter().map(|c| Obj::Clip(*c))) {
        s.sel.add(o)
    }
}
fn run(s: &mut Session, ui: &mut Ui, chosen: &[ClipRef], v: serde_json::Value, what: &str) {
    let who = if chosen.len() == 1 { chosen[0].name.clone() } else { crate::photo_parts::photos(chosen.len()) };
    let mut a = json!({"op": "locate", "ids": chosen.iter().map(|c| format!("clip:{}", c.id)).collect::<Vec<_>>(), "label": format!("{what} · {who}")});
    for (k, x) in v.as_object().into_iter().flatten() {
        a[k] = x.clone()
    }
    s.run(ui, "photo", a);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn places_and_the_square_of_the_world() {
        for p in [[0.0, 0.0], [48.8584, 2.2945], [-33.856784, 151.215297], [64.1466, -21.9426]] {
            let q = place(world(p));
            assert!((q[0] - p[0]).abs() < 1e-9 && (q[1] - p[1]).abs() < 1e-9, "{p:?} {q:?}");
        }
        assert_eq!(world([0.0, 0.0]), [0.5, 0.5]);
        assert!(world([89.0, -180.0])[1].abs() < 1e-9 && world([-89.0, 180.0])[0] == 1.0);
    }
}
