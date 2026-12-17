//! Shots (CO1): the programme down the left edge, one cell per clip of the visible video tracks in timeline order. The cells are the clips: same
//! selection, menu, keys and drops as in the timeline.
use crate::favourites;
use crate::objects::*;
use crate::photo_grid::{self, Lay, Photo, View};
use crate::session::Session;
use crate::stamp;
use crate::verbs::grade as verbs;
use pn_base::*;
use pn_commands::strip::{self, Filter, Order, graded};
use pn_commands::tools::color::version_state;
use pn_commands::tools::photo_cull as cull;
use pn_engine::thumbs::Prio;
use pn_gpu::Tex;
use pn_model::*;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

type Id = pn_base::Id;

pub const STRINGS: &[Entry] = &[
    ("shots.filter", "Show", "显示"),
    ("shots.all", "All", "全部"),
    ("shots.ungraded", "Ungraded", "未调色"),
    ("shots.graded", "Graded", "已调色"),
    ("shots.windows", "With windows", "有窗口"),
    ("shots.label", "By label", "标签"),
    ("shots.tracked", "Tracked", "有跟踪"),
    ("shots.lut", "With a LUT", "有 LUT"),
    ("shots.animated", "Animated", "有关键帧"),
    ("shots.flag", "By flag", "旗标"),
    ("shots.flag_any", "Any flag", "任意旗标"),
    ("shots.camera", "By camera", "摄影机"),
    ("shots.camera_unknown", "Unknown camera", "未知摄影机"),
    ("shots.space", "By colour space", "色彩空间"),
    ("shots.record", "Timeline order (A)", "时间线顺序（A）"),
    ("shots.source", "Source order (C)", "源顺序（C）"),
    ("shots.none", "No clips on the video tracks", "视频轨道上没有片段"),
    ("shots.own_grade", "This is the shot that is graded: the middle button takes the grade of another one", "这就是正在调色的镜头：中键取用其他镜头的调色"),
    ("shots.grade_of", "Grade of {name} · {who}", "取用 {name} 的调色 · {who}"),
    ("shots.none_left", "No clip matches the filter", "没有符合筛选的片段"),
    ("shots.offline", "Offline", "离线"),
    ("shots.apply_here", "Apply to {name}", "应用到{name}"),
];
/// Its media cannot be found.
fn offline(p: &Project, c: &Clip) -> bool {
    c.kind == ClipKind::Media && p.media.get(&c.media).is_none_or(|m| m.offline)
}
/// The lines of an offline picture, as in the viewer.
fn hatch(ui: &mut Ui, r: Rect, c: Color) {
    ui.draw.push_clip(r);
    let step = 8.0 * std::f32::consts::SQRT_2;
    let mut x = r.x - r.h;
    while x < r.r() {
        ui.draw.line_butt(vec2(x, r.b()), vec2(x + r.h, r.y), 2.0, c);
        x += step;
    }
    ui.draw.pop_clip();
}
/// Size of a thumbnail and height of a row of `n` cells of pictures `aspect` times as high as wide. Beside a scrollbar the thumbnails leave it
/// its room, so that nothing is cut by it.
fn measure(body: Rect, n: usize, aspect: f32) -> (f32, f32, f32) {
    let of = |tw: f32| {
        let th = (tw * aspect).clamp(tw * 0.3, tw * 1.8).round();
        (tw, th, th + 14.0 + 8.0)
    };
    let full = of((body.w - 16.0).max(40.0));
    if full.2 * n as f32 > body.h { of((body.w - 24.0).max(40.0)) } else { full }
}
/// `measure` of cells side by side: size of a thumbnail and width of a cell.
fn beside(body: Rect, aspect: f32) -> (f32, f32, f32) {
    let th = (body.h - 34.0).max(32.0).round();
    let tw = (th / aspect.max(0.1)).clamp(th * 0.55, th * 2.4).round();
    (tw, th, tw + 16.0)
}
/// What a grade contains, for the marks in a cell.
fn marks(c: &Clip) -> Vec<(&'static str, bool)> {
    let Some(g) = &c.grade else { return vec![] };
    let all: Vec<(&'static str, bool)> = g.nodes.iter().flat_map(crate::nodes::glyphs).collect();
    let has = |n: &str| all.iter().any(|x| x.0 == n);
    let mut v = vec![];
    if graded(c) {
        v.push(("wheel", false));
    }
    for n in ["window_circle", "tracker", "lut"] {
        if has(n) {
            v.push((n, false));
        }
    }
    if has("keyframe_filled") {
        v.push(("keyframe_filled", true));
    }
    v
}
pub struct Shot {
    pub clip: ClipRef,
    number: usize,
    track: String,
    marks: Vec<(&'static str, bool)>,
    version: (usize, usize),
    /// Of an album.
    pub photo: Option<Photo>,
}
impl Shot {
    pub fn photo(clip: ClipRef, photo: Photo) -> Shot {
        Shot { clip, number: 0, track: String::new(), marks: vec![], version: (0, 0), photo: Some(photo) }
    }
}
#[derive(Default)]
pub struct Shots {
    /// The timeline, the filter and the order that the cells were made for, with the project where that says more than the timeline.
    list: Option<((SequenceRef, Filter, Order, Option<ProjectRef>), Vec<Shot>, usize)>,
    /// The last picture of each clip, and where in it the photo lies.
    pics: HashMap<Id, (u64, Tex, [f32; 4])>,
    /// The clip that was brought into view last.
    shown: Id,
    /// One that is brought into view next, whatever is current (a lesson asks for it).
    pub sought: Option<Id>,
    /// The press in progress is on the cell that was the selection before it.
    on_current: bool,
    /// The state of an album that the cells were made for.
    album: Option<(ProjectRef, Id, View)>,
    /// Photos in rows, in the viewer; else one strip.
    pub grid: bool,
}
impl Shots {
    fn update(&mut self, p: &ProjectRef, q: &SequenceRef, filter: &Filter, order: Order) {
        let asks = (filter.asks_media() || order == Order::Source).then(|| p.clone());
        let same = |a: &Option<ProjectRef>, b: &Option<ProjectRef>| match (a, b) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if self.list.as_ref().is_some_and(|l| Arc::ptr_eq(&l.0.0, q) && l.0.1 == *filter && l.0.2 == order && same(&l.0.3, &asks)) {
            return;
        }
        let (kept, total) = strip::shots(p, q, filter, order);
        // clips that did not change keep what was found out about them
        let old: HashMap<Id, Shot> = self.list.take().map(|l| l.1.into_iter().map(|s| (s.clip.id, s)).collect()).unwrap_or_default();
        let shots = kept
            .into_iter()
            .map(|x| {
                let (c, track) = (x.clip, format!("V{}", x.track + 1));
                match old.get(&c.id).filter(|o| Arc::ptr_eq(&o.clip, &c)) {
                    Some(o) => Shot { number: x.number, track, marks: o.marks.clone(), version: o.version, clip: c, photo: None },
                    None => Shot { number: x.number, track, marks: marks(&c), version: version_state(&c), clip: c, photo: None },
                }
            })
            .collect();
        self.list = Some(((q.clone(), filter.clone(), order, asks), shots, total));
    }
    /// The cells of an album; what did not change is as it was found out.
    fn photos(&mut self, p: &ProjectRef, q: &SequenceRef, v: &View) {
        if self.album.as_ref().is_some_and(|a| Arc::ptr_eq(&a.0, p) && a.1 == q.id && a.2 == *v) {
            return;
        }
        let (kept, total) = photo_grid::list(p, q, v);
        let old: HashMap<Id, Shot> = self.list.take().map(|l| l.1.into_iter().map(|s| (s.clip.id, s)).collect()).unwrap_or_default();
        let frame = self.album.as_ref().and_then(|a| a.0.seq(a.1)).is_some_and(|a| (a.id, a.width, a.height) == (q.id, q.width, q.height));
        let mut sizes: HashMap<Id, usize> = HashMap::new();
        kept.iter().filter_map(|f| f.clip.as_ref()).filter(|c| c.group != 0).for_each(|c| *sizes.entry(c.group).or_default() += 1);
        let shots = kept.into_iter().filter_map(|f| {
            let c = f.clip?;
            let same = |o: &&Shot| frame && Arc::ptr_eq(&o.clip, &c) && o.photo.as_ref().is_some_and(|x| Arc::ptr_eq(&x.media, &f.media));
            let of = if f.album == q.id { Some(q) } else { p.seq(f.album) };
            let mut x = old.get(&c.id).filter(same).and_then(|o| o.photo.clone()).unwrap_or_else(|| Photo::of(of.unwrap_or(q), &c, &f.media));
            // the first one of a set tells how many there are
            x.folded = f.behind > 0;
            x.count = if x.folded { f.behind + 1 } else { sizes.remove(&c.group).unwrap_or(0) };
            Some(Shot::photo(c, x))
        });
        let mut shots: Vec<Shot> = shots.collect();
        crate::photo_merge::brackets(&mut shots);
        self.list = Some(((q.clone(), Filter::All, Order::Record, Some(p.clone())), shots, total));
        self.album = Some((p.clone(), q.id, v.clone()))
    }
    /// (It goes through all clips: made while it is open.)
    fn filter_menu(p: &Project, q: &Sequence, filter: &Filter, order: Order) -> Menu {
        let item = |m: Menu, id: &str, key: &'static str, f: Filter| m.item(id, tr(key).text).checked(*filter == f);
        let mut m = item(Menu::new(), "all", "shots.all", Filter::All);
        m = item(m, "ungraded", "shots.ungraded", Filter::Ungraded);
        m = item(m, "graded", "shots.graded", Filter::Graded);
        m = item(m, "windows", "shots.windows", Filter::Windows);
        let mut used: Vec<pn_model::LabelColor> = vec![];
        for c in q.video.iter().flat_map(|t| t.clips.iter()) {
            if c.label != pn_model::LabelColor::None && !used.contains(&c.label) {
                used.push(c.label);
            }
        }
        let mut l = Menu::new();
        for c in &used {
            let id = label_id(*c);
            let name = LABELS.iter().find(|x| x.id == id);
            l = l.item(&format!("label.{id}"), name.map_or("", |x| pick(x.en, x.zh))).checked(*filter == Filter::Label(*c));
            if let Some(x) = name {
                l = l.swatch(x);
            }
        }
        if !used.is_empty() {
            m = m.sub(tr("shots.label").text, l);
        }
        // what the clips of this timeline have, in an order that stays
        let clips = || q.video.iter().flat_map(|t| t.clips.iter());
        let flags = flags_of(clips().flat_map(|c| p.flags_seen(c)));
        if !flags.is_empty() {
            let mut l = Menu::new().item("flag.any", tr("shots.flag_any").text).checked(*filter == Filter::Flag(None));
            for c in flags {
                let id = label_id(c);
                let x = LABELS.iter().find(|x| x.id == id);
                l = l.item(&format!("flag.{id}"), x.map_or("", |x| pick(x.en, x.zh))).checked(*filter == Filter::Flag(Some(c)));
                if let Some(x) = x {
                    l = l.swatch(x);
                }
            }
            m = m.sub(tr("shots.flag").text, l);
        }
        let shown: std::collections::BTreeSet<&str> = clips().filter(|c| c.kind == ClipKind::Media).map(|c| strip::camera(p, c)).collect();
        if shown.iter().any(|c| !c.is_empty()) {
            let mut l = Menu::new();
            for c in &shown {
                let name = if c.is_empty() { tr("shots.camera_unknown").text } else { c };
                l = l.item(&format!("camera.{c}"), name).checked(*filter == Filter::Camera(c.to_string()));
            }
            m = m.sub(tr("shots.camera").text, l);
        }
        let spaces: std::collections::BTreeSet<&str> = clips().filter_map(|c| strip::space(p, c)).collect();
        if !spaces.is_empty() {
            let mut l = Menu::new();
            for id in spaces {
                let name = pn_color::find_space(id).map_or(id, |x| x.name);
                l = l.item(&format!("space.{id}"), name).checked(*filter == Filter::Space(id.into()));
            }
            m = m.sub(tr("shots.space").text, l);
        }
        m.sep()
            .item("order.record", tr("shots.record").text)
            .checked(order == Order::Record)
            .item("order.source", tr("shots.source").text)
            .checked(order == Order::Source)
    }
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let _p = perf::scope("ui.shots");
        let seq = s.seq().cloned();
        if let Some(q) = seq.clone().filter(|q| q.album) {
            return photo_grid::strip(self, ui, s, &q, area);
        }
        self.album = None;
        if s.page == crate::session::Page::Photo {
            Panel::new("shots", tr("menu.photos")).show(ui, area, |_| {});
            return;
        }
        let order = order(ui);
        if let Some(q) = &seq {
            self.update(&s.f.p, q, &s.strip, order);
        }
        let (n, total) = self.list.as_ref().map_or((0, 0), |l| (l.1.len(), l.2));
        let text = if n == total { total.to_string() } else { format!("{n}/{total}") };
        let (p, q, filter) = (s.f.p.clone(), seq.clone(), s.strip.clone());
        let menu = move || q.map(|q| Shots::filter_menu(&p, &q, &filter, order)).unwrap_or_default();
        let on = s.strip != Filter::All || order != Order::Record;
        let chosen: RefCell<Option<String>> = RefCell::default();
        let wide = area.w >= 100.0;
        Panel::new("shots", tr("panel.shots"))
            .tools(|ui| {
                let b = IconButton::new("filter", tr("shots.filter")).on(on).show(ui);
                if let Some(c) = ui.menu_button(&b, menu) {
                    *chosen.borrow_mut() = Some(c);
                }
                if wide {
                    let w = ui.draw.text.width(&text, N10).ceil() + 4.0;
                    let r = ui.alloc(w, dim::HEADER);
                    ui.draw.text_in(r, &text, N10, ui.theme.text_3, Align::Right);
                }
            })
            .show(ui, area, |ui| {
                let body = ui.avail();
                let Some(q) = seq.filter(|_| n > 0) else {
                    let key = if total > 0 { "shots.none_left" } else { "shots.none" };
                    let c = body.centered(body.w - 16.0, 56.0);
                    ui.draw.text_wrapped(c, tr(key).text, T10, ui.theme.text_3, Align::Center, 4);
                    return;
                };
                self.cells(ui, s, &q, body);
            });
        if let Some(c) = chosen.into_inner() {
            match c.strip_prefix("order.") {
                Some(o) => ui.persist.set(ORDER, o),
                None => s.strip = chosen_filter(&c),
            }
            ui.repaint();
        }
    }
    /// Photos of an album, as many as the search keeps; how many there are of them, and of them all.
    pub fn photo_cells(&mut self, ui: &mut Ui, s: &mut Session, q: &SequenceRef, body: Rect) {
        self.count(ui, s, q);
        if self.list.as_ref().is_some_and(|l| !l.1.is_empty()) {
            self.cells(ui, s, q, body)
        }
    }
    /// How high photos are in the grid.
    pub fn height(&self, ui: &mut Ui, body: Rect) -> f32 {
        let size = photo_grid::view(ui).size;
        if size > 0.0 { size } else { self.list.as_ref().map_or(0.0, |l| Lay::fitting(&l.1, body)) }
    }
    pub fn count(&mut self, ui: &mut Ui, s: &Session, q: &SequenceRef) -> (usize, usize) {
        let v = photo_grid::view(ui).clone();
        self.photos(&s.f.p, q, &v);
        self.list.as_ref().map_or((0, 0), |l| (l.1.len(), l.2))
    }
    fn cells(&mut self, ui: &mut Ui, s: &mut Session, q: &SequenceRef, body: Rect) {
        let Some(shots) = self.list.as_mut().map(|l| std::mem::take(&mut l.1)) else { return };
        let keys: Vec<Obj> = shots.iter().map(|x| Obj::Clip(x.clip.id)).collect();
        let shape = q.height as f32 / q.width.max(1) as f32;
        // a low, wide panel: side by side (4.10)
        let size = photo_grid::view(ui).size;
        let upright = !self.grid && body.h > body.w;
        let lay = q.album.then(|| if self.grid || upright { Lay::seen(&shots, body, if upright { body.w } else { size }) } else { Lay::strip(&shots, body.h) });
        if let Some(c) = lay.as_ref().filter(|_| !self.grid).and_then(|l| l.cells.first()) {
            *ui.state::<f32>(pn_ui::prelude::Id::new(photo_grid::STRIP)) = c.h - photo_grid::LINE
        }
        let across = lay.as_ref().map_or(body.w > 3.0 * body.h, |l| !l.grid);
        let (tw, th, row) = if across { beside(body, shape) } else { measure(body, shots.len(), shape) };
        let mut sel = s.sel.clone();
        // a look was pressed: it is for the photos that are chosen, and they are seen to be
        let before = s.photos_before();
        if !before.is_empty() {
            sel.set(before.iter().map(|c| Obj::Clip(*c)));
            (sel.lead, sel.anchor) = (None, sel.iter().next().cloned())
        }
        let find = |o: &Obj| keys.iter().position(|k| k == o);
        let range = |a: &Obj, b: &Obj| -> Vec<Obj> {
            match (find(a), find(b)) {
                (Some(a), Some(b)) => keys[a.min(b)..=a.max(b)].to_vec(),
                _ => vec![b.clone()],
            }
        };
        ui.push_scope("cells");
        let vid = ui.id_of("rows");
        let scroll = if across { vec2(ui.scroll_state(vid).x as f32, 0.0) } else { vec2(0.0, ui.scroll_state(vid).y as f32) };
        // the keys of a subject (a point of a curve, a parameter) are for what shows it
        let own = s.sub.is_empty();
        // a part with siblings of its own keeps the arrows; from a parameter they go on to the next shot
        let nav = s.sub.iter().all(|o| o.kind() == Kind::Param);
        let arrow = ui.peek_command().is_some_and(|c| matches!(c.0, "selection.prev" | "selection.next" | "selection.first" | "selection.last"));
        let mut items = Items::begin(ui, "items", body, &mut sel, &range, ItemsOpts { scroll, verbs: own, nav, ..Default::default() });
        // the current clip stays in view
        let lead = s.target_clip().map_or(0, |c| c.id);
        let reveal = self.sought.take().and_then(|c| find(&Obj::Clip(c))).or_else(|| (lead != self.shown && lead != 0).then(|| find(&Obj::Clip(lead))).flatten());
        if reveal.is_some() || lead == 0 {
            self.shown = lead;
        }
        let under = s.clip_under_playhead().map_or(0, |c| c.id);
        let mut dropped: Option<(Id, Obj)> = None;
        let mut pressed: Option<Id> = None;
        let mut again: Option<Id> = None;
        let mut folds: Option<Id> = None;
        let mut merges: Option<Id> = None;
        let mut number: Option<(usize, Vec<ClipRef>)> = None;
        // what a change of a slider is for
        let owners = match lay {
            Some(_) if crate::photo_desk::single(ui, s) => s.target_clips().iter().map(|c| c.id).collect(),
            Some(_) => crate::photo_parts::owners(s),
            None => vec![],
        };
        let this = RefCell::new(&mut *self);
        let mut cell = |ui: &mut Ui, i: usize, r: Rect| {
            let x = &shots[i];
            let key = &keys[i];
            let it = items.item(ui, i, key, r);
            let drop = match &x.photo {
                Some(p) => {
                    let gone = offline(&s.f.p, &x.clip);
                    let of = if p.album == q.id { q.clone() } else { s.f.p.seq(p.album).unwrap_or(q).clone() };
                    let pic = if gone { None } else { this.borrow_mut().photo(ui, s, &of, &x.clip, p, r.h - photo_grid::LINE) };
                    let changes = owners.contains(&x.clip.id) || x.clip.group != 0 && owners.contains(&x.clip.group);
                    match photo_grid::cell(ui, s, x, p, r, pic, gone, it.lit, changes) {
                        Some(photo_grid::Press::Fold) => folds = Some(x.clip.group),
                        Some(photo_grid::Press::Merge) => merges = Some(x.clip.group),
                        // one that is chosen stands for all that are
                        Some(photo_grid::Press::Number(n)) => number = Some((n, if it.lit { photo_grid::meant(s) } else { vec![x.clip.clone()] })),
                        None => {}
                    }
                    this.borrow_mut().around(ui, s, &x.clip, rect(r.x, r.y, r.w, r.h - photo_grid::LINE), r, &it, x.clip.id == under)
                }
                None => this.borrow_mut().cell(ui, s, q, x, r, vec2(tw, th), &it, x.clip.id == under),
            };
            if it.resp.middle_clicked {
                pressed = Some(x.clip.id);
            }
            if drop.is_some() {
                dropped = drop;
            }
            let (id, lit, addr) = (it.resp.id, it.lit, format!("clip:{}", x.clip.id));
            let says = if ui.recording() { photo_grid::says(s, &x.clip, q.album) } else { String::new() };
            // (of a film the same shot may be there several times: where it begins)
            let at = if ui.recording() && !q.album { q.rate.timecode(q.rate.to_frame(x.clip.start + q.start_tc), q.drop_frame) } else { String::new() };
            ui.node(id, ("shot", i), r, Role::GridItem, crate::objects::clip_name(&x.clip), |n| {
                n.value(says).desc(at);
                n.addr = addr.clone();
                n.flag(Flags::SELECTED, lit);
            });
            if it.resp.pressed {
                this.borrow_mut().on_current = x.clip.id == lead && s.sel.contains(key);
            }
            // the current cell again: the clip itself is the subject (G-07 a)
            if it.resp.clicked && ui.mods().is_empty() && this.borrow().on_current {
                s.sub.clear();
            }
            // (a photo that is only seen to be meant, as an album or a look is chosen: now it is the photo)
            if it.resp.clicked && ui.mods().is_empty() && q.album && q.clip(x.clip.id).is_some() && !s.sel.contains(key) {
                again = Some(x.clip.id)
            }
            if it.resp.hovered {
                s.hover = Some(key.clone());
            }
        };
        let mut placed: Vec<(usize, Rect)> = vec![];
        if let Some(l) = &lay {
            let area = if l.grid { ScrollArea::vertical("rows") } else { ScrollArea::horizontal("rows") };
            area.show(ui, body, |ui| {
                let all = ui.alloc(if l.grid { body.w } else { l.size.x }, if l.grid { l.size.y } else { body.h });
                let at = |r: &Rect| rect(all.x + r.x, all.y + r.y, r.w, r.h);
                let seen = |r: &Rect| r.r() > body.x && r.x < body.r() && r.b() > body.y && r.y < body.b();
                for g in l.grounds.iter().map(at).filter(|r| seen(r)) {
                    ui.draw.rrect(g, R4, ui.theme.bg_raised)
                }
                for i in (0..shots.len()).filter(|i| seen(&at(&l.cells[*i]))).collect::<Vec<_>>() {
                    ui.push_scope(i);
                    cell(ui, i, at(&l.cells[i]));
                    placed.push((i, at(&l.cells[i])));
                    ui.pop_scope();
                }
                if let Some(i) = reveal {
                    ui.reveal(at(&l.cells[i]).inset(-8.0))
                }
            });
        } else if across {
            ScrollArea::horizontal("rows").show(ui, body, |ui| {
                let all = ui.alloc(row * shots.len() as f32, body.h);
                let at = |i: usize| rect(all.x + i as f32 * row, all.y, row, body.h);
                for i in (0..shots.len()).filter(|i| at(*i).r() > body.x && at(*i).x < body.r()).collect::<Vec<_>>() {
                    ui.push_scope(i);
                    cell(ui, i, at(i));
                    ui.pop_scope();
                }
                if let Some(i) = reveal {
                    ui.reveal(at(i))
                }
            });
        } else {
            VirtualList::new("rows", shots.len(), row).reveal(reveal).show(ui, body, &mut cell);
        }
        if lay.is_some() {
            crate::photo_join::over(ui, s, &shots, &placed, body)
        }
        let step = |l: Option<&Obj>, dx: i32, dy: i32| -> Option<Obj> {
            if let (Some(lay), Some(i)) = (&lay, l.and_then(find)) {
                return keys.get(lay.step(i, dx, dy)).cloned();
            }
            let dy = if across && dy == 0 { dx } else { dy };
            let n = keys.len() as i32;
            // what is not in this list belongs to another one
            let i = match l {
                Some(l) => find(l)? as i32,
                None if dy == 0 => return None,
                None => return keys.first().cloned(),
            };
            let j = match dy {
                i32::MIN => 0,
                i32::MAX => n - 1,
                d => (i + d).clamp(0, n - 1),
            };
            keys.get(j as usize).cloned()
        };
        let (events, _) = items.end(ui, &|| keys.clone(), &step);
        let mid = ui.id_of("menu");
        ui.pop_scope();
        let mut open = false;
        for e in events {
            match e {
                ItemEvent::Selected(true) => {
                    if let Some(Obj::Clip(c)) = sel.iter().last().filter(|o| matches!(o, Obj::Clip(c) if q.album && q.clip(*c).is_none())) {
                        // a photo of another album, which a search of all of them found
                        photo_grid::come_to(s, *c);
                        ui.relayout()
                    } else if let Some(o) = sel.iter().last().cloned() {
                        // another cell: the parts in use come along; the current one: the clip itself
                        let (current, parts) = (o == Obj::Clip(lead), s.sub.clone());
                        s.click(o.clone(), None);
                        if current {
                            s.sub.clear();
                        } else {
                            s.follow_path(parts);
                        }
                        if let Obj::Clip(c) = o {
                            s.look_at(c);
                        }
                    } else {
                        s.sel.clear();
                        s.sub.clear();
                        s.held = false;
                    }
                }
                // ↑ ↓: the shot is gone to, as with a press (G-03); several: held
                ItemEvent::Selected(false) => match (arrow && sel.len() == 1, sel.lead.clone()) {
                    (true, Some(Obj::Clip(c))) => {
                        s.push_back();
                        if q.album { photo_grid::come_to(s, c) } else { s.reach(c) }
                        ui.relayout();
                    }
                    _ => {
                        s.sel = sel.clone();
                        s.hold();
                    }
                },
                ItemEvent::Verb(c) => verbs::part_verb(s, ui, &c),
                ItemEvent::Menu(Some(o), _) => {
                    open = true;
                    if q.album {
                        crate::photo_parts::up(s);
                        // (it is of the photos that are seen to be meant, whatever is chosen beside them)
                        if !s.sel.contains(&o) && sel.contains(&o) {
                            s.sel = sel.clone();
                            s.hold()
                        }
                    }
                }
                // a photo is looked at by itself
                ItemEvent::Open(Obj::Clip(c)) if q.album => {
                    s.viewer.tiles = Default::default();
                    photo_grid::come_to(s, c);
                    ui.relayout()
                }
                // (as in the timeline: a title its text, what has no source its first parameter)
                ItemEvent::Open(o) => crate::verbs::object::open_object(s, ui, &o),
                ItemEvent::Rename(o) => crate::verbs::object::rename(s, ui, &o),
                _ => {}
            }
        }
        if let Some(c) = again.filter(|c| !s.sel.contains(&Obj::Clip(*c))) {
            s.click(Obj::Clip(c), None);
            ui.relayout()
        }
        if open {
            ui.open_context_menu(mid);
        }
        if ui.popup_open(mid) {
            menu(ui, s, mid);
        }
        if let Some((clip, o)) = dropped {
            apply(ui, s, clip, &o);
        }
        if let Some(c) = pressed {
            match s.clip_ref(c).cloned().filter(|_| q.album) {
                Some(c) => crate::photo_copy::take(s, ui, &c),
                None => take_grade(ui, s, c),
            }
        }
        if let Some((n, v)) = number {
            photo_grid::number_on(s, ui, v, n);
        }
        if let Some(g) = merges {
            crate::photo_merge::merge_set(s, ui, g)
        }
        if let Some(g) = folds {
            let v = photo_grid::view(ui);
            if !v.folded.remove(&g) {
                v.folded.insert(g);
            }
            ui.relayout()
        }
        if let Some(l) = &mut self.list {
            l.1 = shots;
        }
    }
    /// One cell; what was dropped on it.
    #[allow(clippy::too_many_arguments)]
    fn cell(&mut self, ui: &mut Ui, s: &mut Session, q: &SequenceRef, x: &Shot, r: Rect, size: Vec2, it: &ItemOut, under: bool) -> Option<(Id, Obj)> {
        let t = ui.theme;
        let c = &x.clip;
        let tr_ = ui.draw.snap_rect(rect(r.x + 8.0, r.y + 4.0, size.x, size.y));
        let line = rect(tr_.x, tr_.b(), tr_.w, 14.0);
        let held = it.lit && s.held;
        let hot = ui.over_free(r);
        // picture
        let glyph = match c.kind {
            ClipKind::Adjustment => Some("adjustment"),
            ClipKind::Generator => Some("generator"),
            _ => None,
        };
        if let Some(i) = glyph {
            // no picture of its own
            ui.draw.rect(tr_, t.bg_lane);
            ui.draw.icon(tr_, i, 24.0, t.text_4);
        } else if offline(&s.f.p, c) {
            // as in the viewer
            ui.draw.rect(tr_, t.bg_lane);
            hatch(ui, tr_, t.hist_fill);
            ui.draw.icon(tr_, "offline", 16.0, t.err);
        } else if let Some((p, _)) = self.picture(ui, s, q, c, size.y) {
            let dim = !c.enabled;
            ui.draw.image(tr_, &p, &ImageOpts { opaque: true, grey: dim, tint: strength(if dim { 0.4 } else { 1.0 }), ..Default::default() });
        } else {
            // being made: black would read as a black shot
            ui.draw.rect(tr_, t.bg_well);
            ui.draw.icon(tr_, crate::inspector::header::icon_of(s, &Obj::Clip(c.id)), 24.0, t.text_4);
        }
        if let Some(l) = LABELS.iter().find(|l| l.id == label_id(c.label)) {
            ui.draw.rect(rect(tr_.x, tr_.y, 3.0, tr_.h), l.chip(ui.theme));
        }
        // marks
        if !x.marks.is_empty() {
            let w = x.marks.len() as f32 * 12.0 + 4.0;
            let p = rect(tr_.x + 3.0, tr_.b() - 17.0, w.min(tr_.w - 6.0), 14.0);
            ui.draw.rrect(p, R2, veil(0.6));
            for (i, (icon, accent)) in x.marks.iter().enumerate() {
                let ir = rect(p.x + 3.0 + i as f32 * 12.0, p.y + 2.0, 10.0, 10.0);
                if ir.r() <= p.r() {
                    ui.draw.icon(ir, icon, 10.0, if *accent { t.accent } else { t.text_1 });
                }
            }
            ui.node(pn_ui::core::Id::NONE, ("state", x.number), p, Role::Text, tr("shots.graded").text, |n| {
                let word = |icon: &str| match icon {
                    "wheel" => "shots.graded",
                    "window_circle" => "shots.windows",
                    "tracker" => "shots.tracked",
                    "lut" => "shots.lut",
                    _ => "shots.animated",
                };
                n.value(x.marks.iter().map(|m| tr(word(m.0)).text).collect::<Vec<_>>().join(", "));
            });
        }
        if c.group != 0 {
            let p = rect(tr_.r() - 17.0, tr_.b() - 17.0, 14.0, 14.0);
            ui.draw.rrect(p, R2, veil(0.6));
            ui.draw.icon(p, "group", 10.0, t.text_1);
        }
        // line
        if held {
            ui.draw.rect(line, t.sel_fill);
        }
        let ink = |c: Color| if held { t.text_inv } else if it.lit || hot { t.promote(c) } else { c };
        let mut b = line.inset2(2.0, 0.0);
        let num = x.number.to_string();
        let w = ui.draw.text.width(&num, N10).ceil();
        ui.draw.text_in(b.cut_l(w), &num, N10, ink(t.text_2), Align::Left);
        b.cut_l(5.0);
        if x.version.1 > 1 {
            let v = format!("{}/{}", x.version.0 + 1, x.version.1);
            let w = ui.draw.text.width(&v, N10).ceil();
            ui.draw.text_in(b.cut_r(w), &v, N10, ink(t.text_3), Align::Right);
        }
        ui.draw.text_in(b, &x.track, N10, ink(t.text_3), Align::Left);
        self.around(ui, s, c, tr_, r, it, under)
    }
    /// What is around a picture: that it is chosen, what is dragged out of it and what is dropped on it.
    #[allow(clippy::too_many_arguments)]
    fn around(&mut self, ui: &mut Ui, s: &mut Session, c: &ClipRef, tr_: Rect, r: Rect, it: &ItemOut, under: bool) -> Option<(Id, Obj)> {
        let t = ui.theme;
        let hot = ui.over_free(r);
        // states
        if it.lit {
            let (w, c) = if s.clip_follows() { (ui.draw.hair(), t.sel_edge.alpha(0.7)) } else { (1.5, t.sel_edge) };
            ui.draw.stroke(tr_.inset(-1.0), 0.0, w, c);
            // (photos have no playhead that could be at one)
            if !s.held && s.page != crate::session::Page::Photo {
                ui.draw.rrect(rect(tr_.x - 5.0, tr_.cy() - 12.0, 2.5, 24.0), 1.25, t.accent);
            }
        } else if under && s.sel.is_empty() {
            ui.draw.stroke(tr_.inset(-1.0), 0.0, ui.draw.hair(), t.sel_edge);
        } else if hot {
            ui.draw.stroke(tr_, 0.0, ui.draw.hair(), t.line_strong);
        }
        if it.lit {
            ui.mark_subject();
        }
        ui.tooltip(&it.resp, crate::objects::clip_name(c), None, None);
        // drag out
        let mut v: Vec<Obj> = if it.lit { s.sel.iter().filter(|o| o.kind() == Kind::Clip).cloned().collect() } else { vec![Obj::Clip(c.id)] };
        // (photos that are meant while something beside them is chosen)
        if v.is_empty() {
            v = s.photos_before().into_iter().map(Obj::Clip).collect();
            if !v.contains(&Obj::Clip(c.id)) {
                v = vec![Obj::Clip(c.id)]
            }
        }
        let (name, n) = (crate::objects::clip_name(c).to_string(), v.len());
        ui.drag_source(&it.resp, || ObjDrag(v), move |ui, p| ui.drag_ghost(p, "film", &name, n));
        // drop in
        let ok = |d: &ObjDrag| match d.0.first() {
            Some(Obj::Lut(_) | Obj::Still(_)) => true,
            Some(Obj::Preset(p)) => p.starts_with(favourites::GRADE),
            // (photos that are dragged together become a set)
            Some(Obj::Clip(i)) => *i != c.id && d.0.len() == 1 && s.photo_of(*i).is_none(),
            _ => false,
        };
        let d = ui.drop_target::<ObjDrag>(r, ok).filter(|d| d.over)?;
        ui.draw.stroke(tr_.inset(-2.0), 0.0, 2.0, t.accent);
        ui.drag_plate(&trf("shots.apply_here", &[("name", crate::objects::clip_name(c))]), false);
        d.dropped.then(|| (c.id, d.payload.0[0].clone()))
    }
    /// A photo as it is developed; as long as that is not made, or nobody changed anything, what its camera showed. With where it lies in that picture, which may be
    /// the frame of its album, as it was then: a crop that is turned just now lies elsewhere.
    fn photo(&mut self, ui: &Ui, s: &Session, q: &SequenceRef, c: &ClipRef, p: &Photo, h: f32) -> Option<(Tex, [f32; 4])> {
        const ALL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
        let m = &p.media;
        let px = ((h * ui.draw.scale) as u32).next_multiple_of(64);
        let camera = |prio| s.app.engine.thumbs.camera(m, px, prio);
        if m.decode.turn == 0 && !cull::edited(&s.f.p, c) {
            return camera(Prio::Visible).map(|t| (t, ALL));
        }
        // (the album is higher than a photo that lies in it)
        let lies = pn_commands::tools::photo_part(q, c, m);
        let part = lies[3].clamp(0.3, 1.0);
        if let Some(x) = self.picture(ui, s, q, c, h / part) {
            return Some(x);
        }
        // (with what was done to it, until it is developed)
        let (t, px2) = Self::middle(ui, q, c, h / part);
        let soon = Self::stamp(s, q, c.id).filter(|_| m.is_raw_photo()).and_then(|k| s.app.engine.thumbs.photo_soon(k, &s.f.p, q, t, (c.id, c.media), px2, Prio::Visible));
        soon.map(|t| (t, lies)).or_else(|| camera(Prio::Visible).filter(|_| m.decode.turn == 0).map(|t| (t, ALL)))
    }
    /// A small picture of a photo for the viewer, while the photo is developed: what its camera made of it, with the crop cut out of it, or, of one that is
    /// straightened, mirrored or turned, a small one with what was done to it; uv: where the photo is in it. The first is read from the file at once (the other
    /// waits for the file, which is being developed).
    pub fn small_of(ui: &Ui, s: &Session, q: &SequenceRef, c: &ClipRef, h: f32) -> Option<(Tex, [f32; 4])> {
        let m = s.f.p.media.get(&c.media)?;
        if let Some(uv) = pn_commands::tools::photo_kept(q, c, m) {
            let px = ((h / (uv[3] - uv[1]).max(0.3) * ui.draw.scale) as u32).next_multiple_of(64);
            return s.app.engine.thumbs.camera(m, px, Prio::Pointer).map(|t| (t, uv));
        }
        let lies = pn_commands::tools::photo_part(q, c, m);
        let (t, px) = Self::middle(ui, q, c, h / lies[3].clamp(0.3, 1.0));
        let k = Self::stamp(s, q, c.id)?;
        let made = if m.is_raw_photo() { s.app.engine.thumbs.photo_soon(k, &s.f.p, q, t, (c.id, c.media), px, Prio::Visible) } else { s.app.engine.thumbs.timeline(k, &s.f.p, q, t, Some(c.id), px, Prio::Visible) };
        made.map(|t| (t, [lies[0], lies[1], lies[0] + lies[2], lies[1] + lies[3]]))
    }
    /// The same of a photo that stands in no cell: on the page of a printer.
    pub fn small(ui: &Ui, s: &Session, q: &SequenceRef, c: &ClipRef, m: &Arc<MediaItem>, h: f32) -> Option<(Tex, bool)> {
        let camera = || s.app.engine.thumbs.camera(m, ((h * ui.draw.scale) as u32).next_multiple_of(64), Prio::Visible).map(|t| (t, true));
        if m.decode.turn == 0 && !cull::edited(&s.f.p, c) {
            return camera();
        }
        let (t, px) = Self::middle(ui, q, c, h / pn_commands::tools::photo_part(q, c, m)[3].clamp(0.3, 1.0));
        let made = s.app.engine.thumbs.timeline(Self::stamp(s, q, c.id)?, &s.f.p, q, t, Some(c.id), px, Prio::Visible);
        made.map(|t| (t, false)).or_else(|| camera().filter(|_| m.decode.turn == 0))
    }
    /// What the picture of a clip depends on; `q` may be an album that is not open.
    fn stamp(s: &Session, q: &SequenceRef, c: Id) -> Option<u64> {
        if s.seq().is_some_and(|o| o.id == q.id) { stamp::clip(s, c) } else { stamp::photo(s, q, c) }
    }
    /// The frame that stands for a clip, and how high it is made.
    fn middle(ui: &Ui, q: &Sequence, c: &Clip, h: f32) -> (Time, u32) {
        (q.rate.snap_down(c.start + c.dur / 2), ((h * ui.draw.scale) as u32).next_multiple_of(18))
    }
    /// The middle frame of a clip; while something is dragged the pictures stay.
    fn picture(&mut self, ui: &Ui, s: &Session, q: &SequenceRef, c: &ClipRef, h: f32) -> Option<(Tex, [f32; 4])> {
        let last = self.pics.get(&c.id);
        if s.dragging() {
            if let Some(x) = last {
                return Some((x.1.clone(), x.2));
            }
        }
        let key = Self::stamp(s, q, c.id)?;
        if let Some((k, x, part)) = last {
            if *k == key {
                return Some((x.clone(), *part));
            }
        }
        let (t, px) = Self::middle(ui, q, c, h);
        // (what is there at once of the photos of a page comes before the first of them is developed)
        let prio = if q.album && last.is_none() { Prio::Ahead } else { Prio::Visible };
        let made = s.app.engine.thumbs.timeline(key, &s.f.p, q, t, Some(c.id), px, prio);
        if let Some(x) = made {
            if self.pics.len() > 2000 {
                self.pics.clear();
            }
            let part = s.f.p.media.get(&c.media).filter(|_| q.album).map_or([0.0, 0.0, 1.0, 1.0], |m| pn_commands::tools::photo_part(q, c, m));
            self.pics.insert(c.id, (key, x, part));
        }
        self.pics.get(&c.id).map(|x| (x.1.clone(), x.2))
    }
}
/// A look or the grade of another clip dropped on a clip; on one of several selected clips it goes to all of them.
fn apply(ui: &mut Ui, s: &mut Session, clip: Id, o: &Obj) {
    let sel = s.ids(Kind::Clip);
    let ids = if sel.contains(&clip) { sel } else { vec![clip] };
    let ids: Vec<Id> = ids.into_iter().filter(|i| *o != Obj::Clip(*i)).collect();
    match favourites::apply(s, o, &ids) {
        Ok((tool, mut a)) => {
            let who = if ids.len() == 1 { s.name(&Obj::Clip(ids[0])) } else { s.clips_said(ids.len()) };
            a["label"] = serde_json::json!(format!("{} · {} · {who}", crate::verbs::object::put(o), favourites::name(s, o)));
            s.run(ui, tool, a);
        }
        Err(e) => {
            ui.held_back(e);
            ui.set_hint(e)
        }
    }
}
/// The middle button on a shot: its grade for the clips that are graded now (the held ones, else the current one).
fn take_grade(ui: &mut Ui, s: &mut Session, from: Id) {
    let ids: Vec<Id> = s.target_clips().iter().map(|c| c.id).filter(|c| *c != from && s.is_video(*c)).collect();
    if ids.is_empty() {
        ui.set_hint(tr("shots.own_grade").text);
        return;
    }
    let who = if ids.len() == 1 { s.name(&Obj::Clip(ids[0])) } else { format!("{} {}", ids.len(), Kind::Clip.name()) };
    let label = trf("shots.grade_of", &[("name", &s.name(&Obj::Clip(from))), ("who", &who)]);
    let clips: Vec<String> = ids.iter().map(|c| format!("clip:{c}")).collect();
    s.run(ui, "grade", serde_json::json!({"op": "apply", "from": format!("clip:{from}"), "clips": clips, "label": label}));
}
/// The menu of a clip with the commands of its grade.
pub(crate) fn menu(ui: &mut Ui, s: &mut Session, id: pn_ui::prelude::Id) {
    let Some(o) = s.sel.iter().last().cloned() else { return };
    let (name, addr) = (s.name(&o), s.addr(&o));
    let Obj::Clip(clip) = o else { return };
    let extra = crate::menus::clip_items(ui, s, clip);
    let avail = crate::menus::verb_reasons(ui);
    let m = crate::kinds::menu(ui, s, &Obj::Clip(clip), &name, &addr, &avail, extra);
    if let Some(c) = ui.context_menu_at(id, move || m) {
        if !crate::menus::clip_choice(s, ui, clip, &c) {
            verbs::part_verb(s, ui, &c);
        }
    }
}
/// Where the order is kept for the next start.
const ORDER: &str = "shots.order";
pub fn order(ui: &Ui) -> Order {
    if ui.persist.get(ORDER) == Some("source") { Order::Source } else { Order::Record }
}
fn chosen_filter(c: &str) -> Filter {
    match c.split_once('.') {
        Some(("label", l)) => label_of(l).map_or(Filter::All, Filter::Label),
        Some(("flag", l)) => Filter::Flag(label_of(l).filter(|_| l != "any")),
        Some(("camera", m)) => Filter::Camera(m.into()),
        Some(("space", id)) => Filter::Space(id.into()),
        _ => match c {
            "ungraded" => Filter::Ungraded,
            "graded" => Filter::Graded,
            "windows" => Filter::Windows,
            _ => Filter::All,
        },
    }
}
fn label_id(l: pn_model::LabelColor) -> &'static str {
    let t = serde_json::to_value(l).ok();
    let t = t.as_ref().and_then(|v| v.as_str()).unwrap_or("none");
    LABELS.iter().find(|x| x.id == t).map_or("none", |x| x.id)
}
fn label_of(id: &str) -> Option<pn_model::LabelColor> {
    serde_json::from_value(serde_json::json!(id)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thumbnails_leave_room_for_the_scrollbar() {
        let body = rect(0.0, 0.0, 114.0, 704.0);
        let (tw, th, row) = measure(body, 4, 9.0 / 16.0);
        assert_eq!((tw, th), (98.0, 55.0));
        assert!(row * 4.0 < body.h);
        // 8 left, the bar 8 wide with 2 at its right, 6 free between it and the selection outline
        let (tw, ..) = measure(body, 20, 9.0 / 16.0);
        assert_eq!(tw, 90.0);
        assert_eq!(measure(body, 20, 9.0 / 16.0), measure(body, 21, 9.0 / 16.0));
    }
    /// The marks in a cell and the filter say the same: what has a mark is graded.
    #[test]
    fn marks_and_filters_agree() {
        let mut c = Clip::default();
        let mut p = Project::default();
        assert!(!graded(&c) && marks(&c).is_empty());
        let s = schemas::node();
        let with = |f: &dyn Fn(&mut pn_model::Node)| {
            let mut n = pn_model::Node { id: 1, ..Default::default() };
            f(&mut n);
            Arc::new(Grade { nodes: vec![n], output: 1, ..Default::default() })
        };
        c.grade = Some(with(&|_| {}));
        assert!(!graded(&c) && marks(&c).is_empty(), "an empty first node is no grade");
        // every parameter of a node, off its default
        for d in s.defs.iter().filter(|d| d.ty.comps() > 0) {
            c.grade = Some(with(&|n| {
                let v = std::array::from_fn(|i| if d.def[i] == d.max { d.min } else { d.max });
                n.params.set(s, d.id, v, None).unwrap();
            }));
            let n = &c.grade.as_ref().unwrap().nodes[0];
            assert_eq!(graded(&c), !crate::nodes::glyphs(n).is_empty(), "{}", d.id);
        }
        c.grade = Some(with(&|n| n.windows.push(Window { id: 2, ..Default::default() })));
        assert!(graded(&c) && Filter::Windows.keeps(&p, &c));
        // what is chosen in the menu is the filter that is marked there
        c.label = pn_model::LabelColor::Teal;
        c.flags = vec![pn_model::LabelColor::Pink];
        c.kind = ClipKind::Media;
        let mut m = MediaItem { info: MediaInfo { color_space: "nlog".into(), ..Default::default() }, ..Default::default() };
        m.info.meta.insert("camera.model".into(), "NIKON Z f 2.0".into());
        c.media = p.add_media(m);
        for (id, yes) in [("label.teal", true), ("label.pink", false), ("flag.pink", true), ("flag.teal", false), ("flag.any", true), ("camera.NIKON Z f 2.0", true), ("camera.NIKON", false), ("space.nlog", true), ("space.rec709", false), ("all", true), ("graded", true), ("ungraded", false)] {
            assert_eq!(chosen_filter(id).keeps(&p, &c), yes, "{id}");
        }
        assert_eq!(label_of(label_id(pn_model::LabelColor::Teal)), Some(pn_model::LabelColor::Teal));
    }
}
