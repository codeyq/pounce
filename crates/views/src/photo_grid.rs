//! Photos of an album beside each other: the strip below the photo and the grid of the viewer are one list in one order, with one filter. What lies where, how a
//! photo is drawn, stars, the fold of a set, and which photo comes next.
use crate::objects::Kind;
use crate::session::Session;
use crate::shots::{Shot, Shots};
use pn_base::Id as Num;
use pn_commands::tools::photo_cull::{self as cull, Ask, Found};
use pn_gpu::Tex;
use pn_model::*;
use pn_model::LabelColor as Colour;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::json;
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("grid.rejected", "Rejected", "已弃用"),
    ("grid.fold", "Group of {n}", "分组 {n} 张"),
    ("grid.order", "Order", "排序"),
    ("grid.o.album", "As in the album", "相册顺序"),
    ("grid.o.taken", "By time", "按时间"),
    ("grid.o.name", "By name", "按名称"),
    ("grid.o.rating", "By rating", "按评分"),
    ("grid.o.camera", "By camera", "按相机"),
    ("grid.o.lens", "By lens", "按镜头"),
    ("grid.o.iso", "By ISO", "按 ISO"),
    ("grid.o.size", "By size", "按尺寸"),
    ("grid.reverse", "The other way round", "倒序"),
    ("grid.fold_all", "Fold groups", "折叠分组"),
    ("grid.unfold_all", "Unfold groups", "展开分组"),
    ("grid.stars", "At least {n} stars", "{n} 星以上"),
    ("grid.star", "At least 1 star", "1 星以上"),
    ("grid.filter", "Filter and order", "筛选和排序"),
    ("grid.kept", "Not rejected", "未弃用"),
    ("grid.edited", "Edited", "已调整"),
    ("grid.unedited", "Not edited", "未调整"),
    ("grid.in_set", "In a group", "在分组里"),
    ("grid.no_set", "In no group", "不在分组里"),
    ("grid.none_left", "No photo matches the search", "没有符合搜索的照片"),
    ("grid.none", "No photos in this album", "相册里没有照片"),
    ("grid.photos", "{n} photos", "{n} 张照片"),
    ("grid.photo", "1 photo", "1 张照片"),
    ("grid.size", "Photo size", "照片大小"),
    ("grid.all", "In all albums", "在所有相册中查找"),
    ("grid.rate", "Rating", "评分"),
    ("grid.unfilter", "Remove this filter", "移除此筛选"),
    ("grid.colour", "Label colour", "标签颜色"),
];
/// Label colours of the number keys 6 to 9.
pub const COLOURS: [&str; 4] = ["orange", "yellow", "green", "blue"];

/// How the photos of an album are looked at, in the strip and in the grid.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub ask: Ask,
    /// Photos of all albums, not only of the one that is open.
    pub all: bool,
    /// Sets that are one cell.
    pub folded: HashSet<Num>,
    /// Height of a photo in the grid; 0 = as large as all of them can be seen.
    pub size: f32,
}
impl Default for View {
    fn default() -> View {
        View { ask: Ask::default(), all: false, folded: HashSet::new(), size: 0.0 }
    }
}
pub fn view(ui: &mut Ui) -> &mut View {
    ui.state::<View>(Id::new("photo.view"))
}
/// The viewer shows the grid.
pub fn shown(s: &Session) -> bool {
    s.viewer.tiles == crate::viewer::state::Tiles::Lightbox && !s.toggles.compare && s.seq().is_some_and(|q| q.album)
}
/// All photos are shown in the viewer.
pub fn on(ui: &mut Ui) -> bool {
    *ui.state::<bool>(Id::new("photo.grid.on"))
}
/// The photos that are shown, in their order; and how many there are of them all.
pub fn list(p: &Project, q: &Sequence, v: &View) -> (Vec<Found>, usize) {
    let at = if v.all { cull::In::Albums(q.id) } else { cull::In::Album(q) };
    let (all, n) = cull::photos(p, at, &v.ask).unwrap_or_default();
    (cull::fold(all, &|g| v.folded.contains(&g)), n)
}
/// The name of what is shown: the album, the smart album whose search it is, or all albums.
pub fn shown_name(s: &Session, q: &Sequence, v: &View) -> String {
    let smart = s.f.p.bins.iter().find(|b| v.all && cull::smart(b).is_some_and(|t| t == v.ask.text.trim()));
    smart.map_or(if v.all { tr("grid.all").to_string() } else { q.name.clone() }, |b| b.name.clone())
}
/// "1 photo", "5 photos".
pub fn photos_of(n: usize) -> String {
    if n == 1 { tr("grid.photo").text.into() } else { trf("grid.photos", &[("n", &n.to_string())]) }
}
/// What is known of a photo that is drawn.
#[derive(Clone)]
pub struct Photo {
    pub media: Arc<MediaItem>,
    /// Where it lies.
    pub album: Num,
    /// As wide as it is high.
    pub aspect: f32,
    /// Photos of the set that it stands for or is the first of; 0 = none.
    pub count: usize,
    pub folded: bool,
    /// Light that the camera let in, of camera RAW that nothing was merged of.
    pub stops: Option<f64>,
    /// Photos of its set that are exposures of one picture, said on the first of them; 0 = none.
    pub bracket: usize,
}
impl Photo {
    pub fn of(q: &Sequence, c: &Clip, media: &Arc<MediaItem>) -> Photo {
        let [_, _, w, h] = pn_commands::tools::photo_part(q, c, media);
        let aspect = (w * q.width as f32 / (h * q.height as f32).max(1.0)).clamp(0.25, 4.0);
        Photo { media: media.clone(), album: q.id, aspect, count: 0, folded: false, stops: pn_commands::tools::photo_merge::stops(media), bracket: 0 }
    }
}
/// Where the cells lie, in points of what is scrolled.
pub struct Lay {
    pub cells: Vec<Rect>,
    /// Photos of a set lie on one ground.
    pub grounds: Vec<Rect>,
    pub size: Vec2,
    /// Rows below each other; else one row.
    pub grid: bool,
}
const GAP: f32 = 8.0;
/// As wide as one can hit it: a star, a colour.
const PLACE: f32 = 16.0;
/// The line below a photo: stars and colour.
pub const LINE: f32 = 18.0;
/// How high photos are in the strip.
pub const STRIP: &str = "photo.strip.height";
impl Lay {
    /// One row of photos of one height, each as wide as it is.
    pub fn strip(shots: &[Shot], h: f32) -> Lay {
        let ph = (h - 2.0 * GAP - LINE).max(24.0).floor();
        let mut x = GAP;
        let mut cells = vec![];
        for s in shots {
            let w = (ph * s.photo.as_ref().map_or(1.5, |p| p.aspect)).round().max(24.0);
            cells.push(rect(x, GAP, w, ph + LINE));
            x += w + GAP
        }
        let mut l = Lay { cells, grounds: vec![], size: vec2(x, h), grid: false };
        l.ground(shots);
        l
    }
    /// Rows that are filled, as high as they are asked to be or a little more.
    pub fn grid(shots: &[Shot], w: f32, size: f32) -> Lay {
        let aspect = |s: &Shot| s.photo.as_ref().map_or(1.5, |p| p.aspect);
        let room = (w - GAP).max(80.0);
        let (mut cells, mut y, mut i) = (vec![], GAP, 0);
        while i < shots.len() {
            let (mut n, mut sum) = (0, 0.0);
            while i + n < shots.len() && (n == 0 || (sum + aspect(&shots[i + n])) * size + GAP * (n + 1) as f32 <= room) {
                sum += aspect(&shots[i + n]);
                n += 1
            }
            // the last row is as high as it comes
            let full = (room - GAP * n as f32) / sum;
            let h = if i + n < shots.len() { full.min(size * 1.5) } else { full.min(size) }.floor();
            let mut x = GAP;
            for s in &shots[i..i + n] {
                let cw = (h * aspect(s)).floor();
                cells.push(rect(x, y, cw, h + LINE));
                x += cw + GAP
            }
            y += h + LINE + GAP;
            i += n
        }
        let mut l = Lay { cells, grounds: vec![], size: vec2(w, y), grid: true };
        l.ground(shots);
        l
    }
    /// The same, as it is seen: a size of 0 is the largest at which all photos are there at once, and beside a scrollbar there is room for it.
    pub fn seen(shots: &[Shot], body: Rect, size: f32) -> Lay {
        let size = if size > 0.0 { size } else { Lay::fitting(shots, body) };
        let l = Lay::grid(shots, body.w, size);
        if l.size.y > body.h { Lay::grid(shots, body.w - 4.0, size) } else { l }
    }
    pub fn fitting(shots: &[Shot], body: Rect) -> f32 {
        // (one row more or less: what is larger may fit where less does not)
        let fit = |h: &f32| Lay::grid(shots, body.w, *h).size.y <= body.h;
        if shots.len() > 400 { 124.0 } else { (0..25).map(|i| 320.0 - 8.0 * i as f32).find(fit).unwrap_or(124.0) }
    }
    fn ground(&mut self, shots: &[Shot]) {
        let mut i = 0;
        while i < shots.len() {
            let g = shots[i].clip.group;
            let n = shots[i..].iter().take_while(|x| x.clip.group == g).count();
            if g != 0 && (n > 1 || shots[i].photo.as_ref().is_some_and(|p| p.folded)) {
                // (a set that goes on in the next row has a ground in each)
                let mut k = i;
                while k < i + n {
                    let row = self.cells[k..i + n].iter().take_while(|c| c.y == self.cells[k].y).count();
                    let (a, b) = (self.cells[k], self.cells[k + row - 1]);
                    self.grounds.push(rect(a.x - 3.0, a.y - 4.0, b.r() - a.x + 6.0, a.h + 6.0));
                    k += row
                }
            }
            i += n
        }
    }
    /// The photo that lies beside, above or below another one.
    pub fn step(&self, i: usize, dx: i32, dy: i32) -> usize {
        let last = self.cells.len().saturating_sub(1);
        if dy == i32::MIN {
            return 0;
        }
        if dy == i32::MAX {
            return last;
        }
        if !self.grid || dy == 0 {
            return (i as i32 + if dx != 0 { dx } else { dy }).clamp(0, last as i32) as usize;
        }
        let (mut at, mid) = (i, self.cells[i].cx());
        for _ in 0..dy.unsigned_abs() {
            let y = self.cells[at].y;
            // the next row in that direction, and of it what lies nearest
            let row = if dy > 0 { (at..=last).find(|k| self.cells[*k].y > y) } else { (0..at).rev().find(|k| self.cells[*k].y < y) };
            let Some(row) = row.map(|k| self.cells[k].y) else { break };
            at = (0..=last).filter(|k| self.cells[*k].y == row).min_by(|a, b| (self.cells[*a].cx() - mid).abs().total_cmp(&(self.cells[*b].cx() - mid).abs())).unwrap_or(at)
        }
        at
    }
}
/// What was pressed on a photo.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Press {
    /// What its set is meant for.
    Merge,
    /// The count of its set.
    Fold,
    /// One of the nine places below it: stars and colours, as the number keys have them.
    Number(usize),
}
/// A photo in its cell, without what lies beside it in the frame of its album.
#[allow(clippy::too_many_arguments)]
pub fn cell(ui: &mut Ui, s: &Session, x: &Shot, p: &Photo, r: Rect, pic: Option<(Tex, [f32; 4])>, gone: bool, lit: bool, changes: bool) -> Option<Press> {
    let t = ui.theme;
    let c = &x.clip;
    let photo = ui.draw.snap_rect(rect(r.x, r.y, r.w, r.h - LINE));
    match pic {
        _ if gone => {
            ui.draw.rect(photo, t.bg_lane);
            ui.draw.icon(photo, "offline", 16.0, t.err)
        }
        Some((tex, part)) => {
            // (one that has another shape by now fills its cell)
            let [x, y, w, h] = part;
            let (shape, cell) = (w * tex.width() as f32 / (h * tex.height() as f32).max(1.0), photo.w / photo.h.max(1.0));
            let (kw, kh) = if (shape / cell - 1.0).abs() > 0.03 { ((cell / shape).min(1.0), (shape / cell).min(1.0)) } else { (1.0, 1.0) };
            let (x, y, w, h) = (x + w * (1.0 - kw) * 0.5, y + h * (1.0 - kh) * 0.5, w * kw, h * kh);
            let dim = !c.enabled;
            ui.draw.image(photo, &tex, &ImageOpts { uv: [x, y, x + w, y + h], opaque: true, grey: dim, tint: strength(if dim { 0.45 } else { 1.0 }), ..Default::default() })
        }
        None => {
            ui.draw.rect(photo, t.bg_well);
            ui.draw.icon(photo, "image", 20.0, t.text_4)
        }
    }
    // its flags, those of the photo in all of its albums: chips at the top left, as over every picture (C-24)
    let flags = s.f.p.flags_seen(c);
    if !flags.is_empty() && photo.w > 24.0 {
        let w = crate::timeline::flag::plated(ui, photo.x + 4.0, photo.y + 4.0, &flags);
        let names: Vec<&str> = flags.iter().filter_map(|f| LABELS.iter().find(|l| l.id == label_id(*f))).map(|l| pick(l.en, l.zh)).collect();
        ui.node(Id::NONE, ("flags", c.id), rect(photo.x + 4.0, photo.y + 4.0, w, 16.0), Role::Text, tr("menu.flags").text, |n| {
            n.value(names.join(", "));
        });
    }
    let mut badge = rect(photo.x + 4.0, photo.b() - 18.0, 14.0, 14.0);
    let mut mark = |ui: &mut Ui, icon: &str, ink: Color| {
        ui.draw.rrect(badge, R2, veil(0.6));
        ui.draw.icon(badge, icon, 10.0, ink);
        badge.x += 17.0
    };
    if !c.enabled {
        mark(ui, "reject", t.warn)
    }
    if cull::edited(&s.f.p, c) {
        mark(ui, "wheel", t.text_1)
    }
    if c.enabled && changes {
        ui.draw.rect(rect(photo.x, photo.b() + 1.0, photo.w, 2.0), t.accent_dim)
    }
    // how many photos stand behind this one, or that there are more beside it
    let mut pressed = None;
    if p.count > 1 {
        let n = p.count.to_string();
        let w = (ui.draw.text.width(&n, N10).ceil() + 20.0).min(photo.w);
        let b = rect(photo.r() - w - 4.0, photo.y + 4.0, w, 16.0);
        let id = ui.make_id("fold");
        // (of the photo that is chosen it is reached by keys, as what stands in a chosen row of a list)
        let place = b.inset2(-2.0, -2.0);
        let o = ui.interact(place, id, if lit { Sense::CLICK | Sense::CONTROL } else { Sense::CLICK });
        ui.draw.rrect(b, R2, veil(if o.hovered { 0.85 } else { 0.6 }));
        ui.draw.icon(rect(b.x + 3.0, b.y, 12.0, b.h), "group", 10.0, t.text_1);
        ui.draw.text_in(rect(b.x + 15.0, b.y, b.w - 18.0, b.h), &n, N10, t.text_1, Align::Right);
        if o.focused && ui.focus_ring(id) {
            ui.ring(b, R2)
        }
        let name = trf("grid.fold", &[("n", &n)]);
        ui.tooltip(&o, &name, None, None);
        ui.node(id, "fold", place, Role::Button, &name, |_| {});
        pressed = o.clicked.then_some(Press::Fold)
    }
    if p.bracket > 1 && crate::photo_merge::offer(ui, photo, p.bracket) {
        pressed = Some(Press::Merge)
    }
    said(ui, &p.media, rect(photo.x, photo.b() + 4.0, photo.w, LINE - 4.0), ui.over_free(r), lit).or(pressed)
}
/// What is drawn on a clip of the Shots or a photo beside its name, in words, for whoever hears the window: that it is offline, off or rejected, its stars, its colour.
pub fn says(s: &Session, c: &Clip, album: bool) -> String {
    let m = s.f.p.media.get(&c.media);
    let mut v = vec![];
    if m.is_some_and(|m| m.offline) {
        v.push(tr("shots.offline").to_string())
    }
    if !c.enabled {
        v.push(tr(if album { "grid.rejected" } else { "ui.off" }).to_string())
    }
    if let Some(m) = m.filter(|_| album) {
        // (a number is heard, a row of stars is not)
        if m.rating > 0 {
            v.push(format!("{} {}", tr("grid.rate").text, m.rating))
        }
        if let Some(l) = LABELS.iter().find(|l| m.label != Colour::None && l.id == label_id(m.label)) {
            v.push(pick(l.en, l.zh).to_string())
        }
    }
    v.join(", ")
}
/// The line below a photo: its name, stars and colour; all nine places while the pointer is at the photo.
pub fn said(ui: &mut Ui, m: &MediaItem, mut line: Rect, over: bool, lit: bool) -> Option<Press> {
    let t = ui.theme;
    // with less room than for nine places the stars alone
    let mut pressed = None;
    let places = if line.w >= 9.0 * PLACE + 6.0 { 9 } else { 5 };
    if line.w >= 5.0 * PLACE && over {
        let now = label_id(m.label);
        for n in 1..=places {
            let b = line.cut_l(if n == 5 { PLACE + 6.0 } else { PLACE }).left_strip(PLACE);
            let id = ui.make_id(("number", n));
            let o = ui.interact(b, id, Sense::CLICK);
            if n <= 5 {
                let on = n as i8 <= m.rating;
                ui.draw.icon(b, if on || o.hovered { "star_filled" } else { "star" }, 10.0, if on || o.hovered { t.text_1 } else { t.text_4 })
            } else if let Some(l) = LABELS.iter().find(|l| l.id == COLOURS[n - 6]) {
                let on = now == l.id;
                ui.draw.rrect(b.centered(8.0, 8.0), R2, if on || o.hovered { l.chip(ui.theme) } else { l.chip(ui.theme).fade(0.45) });
                if on {
                    ui.draw.stroke(b.centered(11.0, 11.0), 3.0, 1.0, t.sel_edge)
                }
            }
            let name = number_name(n);
            ui.tooltip(&o, &name, None, None);
            ui.node(id, ("number", n), b, Role::Button, &name, |_| {});
            if o.clicked {
                pressed = Some(Press::Number(n))
            }
        }
        return pressed;
    }
    if let Some(l) = LABELS.iter().find(|l| m.label != Colour::None && l.id == label_id(m.label)) {
        let d = line.cut_l(12.0);
        ui.draw.rrect(rect(d.x, d.cy() - 4.0, 8.0, 8.0), R2, l.chip(ui.theme))
    }
    // its name, and at the right its stars
    let ink = if lit { t.text_1 } else { t.text_3 };
    let n = m.rating.max(0);
    if stars_fit(line.w, n) {
        (0..n).for_each(|_| ui.draw.icon(line.cut_r(11.0), "star_filled", 10.0, ink))
    } else {
        // (with less room than for all of them how many there are)
        ui.draw.icon(line.cut_r(11.0), "star_filled", 10.0, ink);
        let text = n.to_string();
        let w = ui.draw.text.width(&text, N10).ceil();
        ui.draw.text_in(line.cut_r(w), &text, N10, ink, Align::Right);
    }
    if line.w > 40.0 {
        let (name, from) = short_name(&m.name, line.w, |x| ui.draw.text.width(x, T10).ceil());
        ui.draw.text_elided(line, name, T10, if lit { t.text_2 } else { t.text_4 }, Align::Left, from);
    }
    pressed
}
/// A name as it stands below a photo: what tells photos apart is its number, so where there is no room for all of it, it is without what kind of file it is, and then its end.
fn short_name(name: &str, room: f32, mut width: impl FnMut(&str) -> f32) -> (&str, Elide) {
    let stem = name.rsplit_once('.').map_or(name, |x| x.0);
    if width(name) <= room { (name, Elide::End) } else { (stem, Elide::Start) }
}
fn stars_fit(room: f32, n: i8) -> bool {
    n as f32 * 11.0 <= room
}
pub fn label_id(l: Colour) -> &'static str {
    let v = serde_json::to_value(l).ok();
    let v = v.as_ref().and_then(|v| v.as_str()).unwrap_or("none");
    LABELS.iter().find(|x| x.id == v).map_or("none", |x| x.id)
}
/// The panel below the photo: the photos of the album in one row, what is looked for, and what is done with all of them.
pub fn strip(shots: &mut Shots, ui: &mut Ui, s: &mut Session, q: &SequenceRef, area: Rect) {
    goes_on(ui, s, q);
    let (n, total) = shots.count(ui, s, q);
    let grid = shown(s) || crate::photo_card::on(ui, s);
    if on(ui) != grid {
        *ui.state::<bool>(Id::new("photo.grid.on")) = grid;
        ui.relayout()
    }
    let v = view(ui).clone();
    let on = !v.ask.text.trim().is_empty() || v.ask.order.len() > 5 || v.ask.reverse || v.all;
    let asking = Asking::of(ui, &v.ask.text);
    let (chosen, text) = (RefCell::<Option<String>>::default(), RefCell::new(asking.clone()));
    // (it goes through all photos: made while it is open)
    let (p, asked) = (s.f.p.clone(), v.clone());
    let offer = move || menu(&p, q, &asked);
    let s = RefCell::new(s);
    let body = Panel::new("shots", tr("menu.photos")).tools(|ui| {
        crate::photo_out::button(ui, &mut s.borrow_mut(), q.id);
        IconButton::cmd("photo.group").show(ui);
        let b = IconButton::new("filter", Caption::keyed("shots.filter", tr("grid.filter").text)).on(on).show(ui);
        if let Some(c) = ui.menu_button(&b, offer) {
            *chosen.borrow_mut() = Some(c)
        }
        if area.w > 700.0 {
            let mut t = text.take();
            // what the menu asks for stands beside the search, in its words: a press takes it away
            let (mut room, mut gone) = (area.w - 640.0, None);
            for (i, part) in t.parts.iter().enumerate() {
                let name = part_name(part).unwrap_or_else(|| part.clone());
                let w = (ui.draw.text.width(&name, T11.weight(500)).ceil() + 38.0).min(200.0);
                room -= w + 4.0;
                if room < 0.0 {
                    break;
                }
                let r = ui.alloc(w, 22.0);
                if Button::new(Caption::keyed(&format!("filter.{part}"), &name)).icon("close").small().on(true).tip(tr("grid.unfilter").text).at(r.mid_strip(dim::CTL_S)).show(ui).clicked {
                    gone = Some(i)
                }
            }
            if let Some(i) = gone {
                t.parts.remove(i);
            }
            let a = ui.alloc(200.0, 22.0);
            let o = SearchField::new("search").at(a).placeholder(tr("ui.search").text).once().show(ui, &mut t.typed);
            t.typing = ui.has_focus(o.id);
            text.replace(t);
        }
        let n = if n == total { total.to_string() } else { format!("{n}/{total}") };
        let w = ui.draw.text.width(&n, N10).ceil() + 8.0;
        let r = ui.alloc(w, dim::HEADER);
        ui.draw.text_in(r, &n, N10, ui.theme.text_3, Align::Right);
    });
    body.show(ui, area, |ui| {
        let r = ui.avail();
        photos(shots, ui, &mut s.borrow_mut(), q, n, total, r)
    });
    let s = s.into_inner();
    let (c, mut t) = (chosen.into_inner(), text.into_inner());
    if t.parts != asking.parts || t.typed != asking.typed {
        t.whole = t.said();
        view(ui).ask.text = t.whole.clone();
        ui.relayout()
    }
    *ui.state::<Asking>(Id::new("photo.asking")) = t;
    if let Some(c) = c {
        let p = s.f.p.clone();
        choose(&p, q, view(ui), &c);
        ui.relayout()
    }
}
/// What is looked for, as the header shows it: what the menu of the filter knows, and what else was typed.
#[derive(Clone, Debug, Default, PartialEq)]
struct Asking {
    parts: Vec<String>,
    typed: String,
    /// Somebody types: what they write stays where it is until they are done.
    typing: bool,
    /// All of it, as it is looked for.
    whole: String,
}
impl Asking {
    fn of(ui: &mut Ui, text: &str) -> Asking {
        let st = ui.state::<Asking>(Id::new("photo.asking"));
        if st.whole == text && (st.typing || !terms(&st.typed).iter().any(|t| part_name(t).is_some())) {
            return st.clone();
        }
        let (parts, rest): (Vec<String>, Vec<String>) = terms(text).into_iter().partition(|t| part_name(t).is_some());
        // (what was typed keeps its spaces where nothing of it became a part)
        let typed = if parts.is_empty() { text.to_string() } else { rest.join(" ") };
        Asking { parts, typed, typing: false, whole: text.to_string() }
    }
    fn said(&self) -> String {
        let parts = self.parts.join(" ");
        if parts.is_empty() || self.typed.is_empty() { format!("{parts}{}", self.typed) } else { format!("{parts} {}", self.typed) }
    }
}
/// The parts of what is looked for. What stands between quotation marks is one.
fn terms(text: &str) -> Vec<String> {
    let (mut out, mut quoted) = (vec![String::new()], false);
    for c in text.chars() {
        quoted ^= c == '"';
        match out.last_mut() {
            Some(w) if quoted || !c.is_whitespace() => w.push(c),
            _ => out.push(String::new()),
        }
    }
    out.retain(|w| !w.is_empty());
    out
}
/// What a part of the search is about: two of one kind would leave nothing.
fn about(term: &str) -> &str {
    match term {
        "rating:reject" | "-rating:reject" => "reject",
        t => t.trim_start_matches('-').split_once(':').map_or(t, |x| x.0),
    }
}
/// Parts of the search that are chosen by name.
const PARTS: [(&str, &str); 6] = [("-rating:reject", "grid.kept"), ("rating:reject", "grid.rejected"), ("edited:yes", "grid.edited"), ("edited:no", "grid.unedited"), ("group:yes", "grid.in_set"), ("group:no", "grid.no_set")];
fn stars(n: u32) -> String {
    if n == 1 { tr("grid.star").to_string() } else { trf("grid.stars", &[("n", &n.to_string())]) }
}
/// What a part of the search is called where it can be chosen. None: somebody wrote it.
fn part_name(term: &str) -> Option<String> {
    if let Some((_, name)) = PARTS.iter().find(|p| p.0 == term) {
        return Some(tr(name).to_string());
    }
    let (field, v) = term.split_once(':')?;
    let is = v.trim_start_matches('=').trim_matches('"');
    match field {
        "rating" => v.strip_prefix(">=")?.parse().ok().filter(|n| (1..=5).contains(n)).map(stars),
        "label" => LABELS.iter().find(|l| l.id == v).map(|l| pick(l.en, l.zh).to_string()),
        "iso" => is.parse::<u32>().ok().map(|n| format!("ISO {n}")),
        "cam" | "lens" if !is.is_empty() && (v.contains('"') || v.starts_with('=')) => Some(is.to_string()),
        _ => None,
    }
}
fn photos(shots: &mut Shots, ui: &mut Ui, s: &mut Session, q: &SequenceRef, n: usize, total: usize, body: Rect) {
    if n == 0 {
        let text = tr(if total > 0 { "grid.none_left" } else { "grid.none" }).text;
        let c = body.centered((body.w - 32.0).max(40.0), 40.0);
        ui.draw.text_wrapped(c, text, T11, ui.theme.text_3, Align::Center, 3);
        return;
    }
    shots.photo_cells(ui, s, q, body)
}
/// All photos of the album in the viewer. ⌥-scroll and a pinch make them larger and smaller.
pub fn grid(shots: &mut Shots, ui: &mut Ui, s: &mut Session, q: &SequenceRef, area: Rect) {
    shots.grid = true;
    let (n, total) = shots.count(ui, s, q);
    let by = if ui.over_free(area) { 1.0 + ui.input.magnify } else { 1.0 };
    let now = shots.height(ui, area);
    *ui.state::<f32>(Id::new("photo.grid.height")) = now;
    if std::mem::replace(ui.state::<usize>(Id::new("photo.grid.count")), n) != n {
        ui.repaint()
    }
    if by != 1.0 {
        view(ui).size = (now * by).clamp(LEAST, MOST);
        ui.relayout()
    }
    ui.scope("photo.grid", |ui| {
        ui.draw.rect(area, ui.theme.bg_panel);
        photos(shots, ui, s, q, n, total, area)
    });
}
const LEAST: f32 = 64.0;
const MOST: f32 = 640.0;
/// The header of the viewer while it shows the grid: which album, how many, and how large they are.
pub fn head(ui: &mut Ui, s: &mut Session, h: Rect) {
    let Some(q) = s.seq().cloned() else { return };
    let mut r = h.inset2(14.0, 0.0);
    let size = r.cut_r(220.0);
    let now = *ui.state::<f32>(Id::new("photo.grid.height"));
    // (as it is by itself it counts as not changed)
    let usual = if view(ui).size == 0.0 { now } else { 0.0 };
    let d = ParamDesc::float("size", tr("grid.size").text).range(LEAST, 400.0).hard(LEAST, MOST).def(usual).decimals(0);
    for a in ui.param_at(size.mid_strip(22.0), &d, &ParamVal::scalar(now), ParamLook::Inline) {
        view(ui).size = match a {
            ParamAct::Set { v, .. } => v[0].clamp(LEAST, MOST),
            ParamAct::Exact(x) => (x as f32).clamp(LEAST, MOST),
            ParamAct::Reset => 0.0,
            _ => continue,
        };
        ui.relayout()
    }
    let v = view(ui).clone();
    let n = if v.all { *ui.state::<usize>(Id::new("photo.grid.count")) } else { q.video.iter().map(|t| t.clips.len()).sum::<usize>() };
    let text = format!("{} · {}", shown_name(s, &q, &v), crate::photo_parts::photos(n));
    ui.draw.text_elided(r, &text, T11.weight(600), ui.theme.text_2, Align::Left, Elide::Middle);
    ui.node(pn_ui::core::Id::NONE, "title", r, Role::Text, &text, |_| {});
}
#[cfg(debug_assertions)]
thread_local! { static LISTED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) } }
/// How often this thread has listed the photos that a key means; counted in debug builds only, for tests of cost.
#[cfg(debug_assertions)]
pub fn meant_lists() -> u64 {
    LISTED.with(|n| n.get())
}
/// Photos of the open album that a key means: those that are chosen, else the one that is looked at.
pub fn meant(s: &Session) -> Vec<ClipRef> {
    #[cfg(debug_assertions)]
    LISTED.with(|n| n.set(n.get() + 1));
    let Some(q) = s.seq().filter(|q| q.album) else { return vec![] };
    let mut v = s.target_video();
    // (those of other albums that a search of all of them found)
    if v.len() < s.sel.len() {
        let here: HashSet<Num> = v.iter().map(|c| c.id).collect();
        let mut ids: HashSet<Num> = s.ids(Kind::Clip).into_iter().filter(|i| !here.contains(i)).collect();
        let others = s.f.p.sequences.albums().filter(|o| o.id != q.id).flat_map(|o| o.video.iter().flat_map(|t| &t.clips));
        v.extend(others.filter(|c| ids.remove(&c.id)).cloned())
    }
    // (what was chosen has gone under their hand: no other photo is meant)
    if v.is_empty() && !s.gone_from_hand() { s.clip_under_playhead().into_iter().collect() } else { v }
}
/// A photo is looked at, in whichever album it lies: that one is open then, and what is shown of photos stays.
pub fn come_to(s: &mut Session, id: Num) {
    let other = s.seq().is_some_and(|q| q.clip(id).is_none()).then(|| s.f.p.sequences.albums().find(|q| q.clip(id).is_some()).cloned()).flatten();
    if let Some(q) = other {
        let tiles = s.viewer.tiles;
        if s.take_up(q.id, None).is_err() {
            return;
        }
        s.viewer.tiles = tiles
    }
    s.reach(id)
}
/// The photo in the viewer was rejected in this album.
pub fn rejected(s: &Session) -> bool {
    s.seq().is_some_and(|q| q.album) && s.clip_under_playhead().is_some_and(|c| !c.enabled)
}
/// What a number does to a photo.
fn number_name(n: usize) -> String {
    match n {
        1..=5 => format!("{} {}", tr("grid.rate").text, "★".repeat(n)),
        _ => COLOURS.get(n.wrapping_sub(6)).and_then(|c| LABELS.iter().find(|l| l.id == *c)).map_or(String::new(), |l| format!("{} {}", tr("grid.colour").text, pick(l.en, l.zh))),
    }
}
/// A number on photos: 1 to 5 are stars, 6 to 9 colours; the same again takes it away.
pub fn number(s: &mut Session, ui: &mut Ui, n: usize) -> bool {
    if crate::photo_card::number(ui, s, n) {
        return true;
    }
    let v = meant(s);
    number_on(s, ui, v, n)
}
pub fn number_on(s: &mut Session, ui: &mut Ui, v: Vec<ClipRef>, n: usize) -> bool {
    let media: Vec<Arc<MediaItem>> = v.iter().filter_map(|c| s.f.p.media.get(&c.media).cloned()).collect();
    if media.is_empty() {
        return false;
    }
    match n {
        1..=5 => {
            let to = if media.iter().all(|m| m.rating == n as i8) { 0 } else { n };
            tag(s, ui, &v, json!({"rating": to}), &stars_name(to));
            // (taken away it was a mistake)
            if to > 0 && v.len() == 1 {
                crate::photo_survey::decided(s, ui, false)
            }
        }
        6..=9 => {
            let to = COLOURS[n - 6];
            let to = if media.iter().all(|m| label_id(m.label) == to) { "none" } else { to };
            tag(s, ui, &v, json!({"color": to}), &colour_name(to))
        }
        _ => return false,
    }
    true
}
pub fn stars_name(n: usize) -> String {
    format!("{} {}", tr("grid.rate").text, if n == 0 { "–".into() } else { "★".repeat(n) })
}
pub fn colour_name(id: &str) -> String {
    format!("{} {}", tr("grid.colour").text, LABELS.iter().find(|l| l.id == id && id != "none").map_or("–", |l| pick(l.en, l.zh)))
}
/// Stars or a colour on photos.
pub fn tag(s: &mut Session, ui: &mut Ui, v: &[ClipRef], values: serde_json::Value, what: &str) {
    let Some(first) = v.first() else { return };
    let who = if v.len() == 1 { first.name.clone() } else { crate::photo_parts::photos(v.len()) };
    let label = format!("{what} · {who}");
    let mut a = json!({"op": "tag", "ids": v.iter().map(|c| format!("clip:{}", c.id)).collect::<Vec<_>>(), "label": label});
    for (k, x) in values.as_object().into_iter().flatten() {
        a[k] = x.clone()
    }
    if s.run(ui, "photo", a).is_some() {
        ui.set_hint(&label)
    }
}
/// Which photos of an album are shown, where not all of them are.
#[derive(Default)]
struct Shown {
    /// The album, what is searched for, and which state of the project it was.
    of: (Num, String, u64),
    ids: Vec<Num>,
    /// The one that is looked at, where it is one of them.
    here: Num,
}
/// The photo that is looked at left those that are shown: it was rejected, or has other stars now. The next one is looked at, at the end the one before.
fn goes_on(ui: &mut Ui, s: &mut Session, q: &Sequence) {
    let v = view(ui).clone();
    let key = Id::new("photo.grid.shown");
    if v.ask.text.trim().is_empty() || s.dragging() {
        *ui.state::<Shown>(key) = Shown::default();
        return;
    }
    let here = s.target_clip().map_or(0, |c| c.id);
    let of = (q.id, format!("{} {}", v.all, v.ask.text), s.f.rev);
    let st = ui.state::<Shown>(key);
    if st.of == of {
        st.here = if st.ids.contains(&here) { here } else { 0 };
        return;
    }
    let was = std::mem::take(st);
    let ids: Vec<Num> = list(&s.f.p, q, &v).0.into_iter().filter_map(|f| f.clip).map(|c| c.id).collect();
    let left = was.here != 0 && was.here == here && (&was.of.0, &was.of.1) == (&of.0, &of.1) && !ids.contains(&here);
    let there: HashSet<Num> = ids.iter().copied().collect();
    let to = was.ids.iter().position(|c| *c == here).filter(|_| left).and_then(|i| {
        was.ids[i + 1..].iter().chain(was.ids[..i].iter().rev()).find(|c| there.contains(c)).copied()
    });
    *ui.state::<Shown>(key) = Shown { of, here: to.unwrap_or(if there.contains(&here) { here } else { 0 }), ids };
    if let Some(c) = to {
        come_to(s, c);
        // (the keys are the photo's)
        if s.sub.iter().all(|o| o.kind() == Kind::Param) {
            s.sub.clear()
        }
        ui.relayout()
    }
}
/// The next photo of the order that is shown, or the first one of the next set. False: what is open is no album.
pub fn go(s: &mut Session, ui: &mut Ui, dir: i32, sets: bool) -> bool {
    if crate::photo_card::go(ui, s, if sets { 10 * dir } else { dir }) {
        return true;
    }
    let Some(q) = s.seq().filter(|q| q.album).cloned() else { return false };
    // (a wheel comes without a key or a press: what is typed for this photo is taken over first, and a menu of it closes)
    match if ui.typing() { ui.settle_first() } else { Some(true) } {
        None => {
            s.after_text(dir, sets);
            return true;
        }
        Some(false) => ui.leave_refused(),
        Some(true) => {}
    }
    ui.close_menus();
    if !sets && crate::photo_survey::go(s, ui, dir) {
        return true;
    }
    let v = view(ui).clone();
    let all: Vec<ClipRef> = list(&s.f.p, &q, &v).0.into_iter().filter_map(|f| f.clip).collect();
    let here = s.target_clip().or_else(|| s.clip_under_playhead());
    let at = here.as_ref().and_then(|h| all.iter().position(|c| c.id == h.id).or_else(|| all.iter().position(|c| c.group != 0 && c.group == h.group)));
    let Some(at) = at else {
        // (it is none of those that are shown: from where it lies among all of them)
        let every: Vec<Num> = list(&s.f.p, &q, &View { ask: Ask { text: String::new(), ..v.ask.clone() }, ..v.clone() }).0.into_iter().filter_map(|f| f.clip).map(|c| c.id).collect();
        let i = here.as_ref().and_then(|h| every.iter().position(|c| *c == h.id));
        let mut near: Vec<Num> = i.map_or(vec![], |i| if dir > 0 { every[i + 1..].to_vec() } else { every[..i].iter().rev().copied().collect() });
        near.retain(|c| all.iter().any(|x| x.id == *c));
        if let Some(c) = near.first().copied().or(if dir > 0 { all.last() } else { all.first() }.map(|c| c.id)) {
            come_to(s, c)
        }
        return true;
    };
    let mut to = at as i32 + dir;
    if sets {
        let g = all[at].group;
        while g != 0 && all.get(to.max(0) as usize).is_some_and(|c| to >= 0 && c.group == g) {
            to += dir
        }
        // backwards to where that set begins
        if let Some(g) = all.get(to.max(0) as usize).map(|c| c.group).filter(|g| *g != 0 && dir < 0) {
            while to > 0 && all[to as usize - 1].group == g {
                to -= 1
            }
        }
    }
    if let Some(c) = all.get(to.max(0) as usize).filter(|_| to >= 0) {
        s.push_back();
        s.reach(c.id);
        // (the value that was in use goes along with the arrows up and down: here it is the photo that is gone to, and the keys are its)
        if s.sub.iter().all(|o| o.kind() == Kind::Param) {
            s.sub.clear()
        }
        ui.relayout()
    }
    true
}
/// What the menu of the filter offers, as parts of the search.
pub fn menu(p: &Project, q: &Sequence, v: &View) -> Menu {
    let now = terms(&v.ask.text);
    let has = |t: &str| now.iter().any(|w| w == t);
    let mut rates = Menu::new();
    for n in (1..=5).rev() {
        let t = format!("rating:>={n}");
        rates = rates.item(&t, stars(n)).checked(has(&t))
    }
    let mut labels = Menu::new();
    let photos = || q.video.iter().flat_map(|t| &t.clips).filter_map(|c| p.media.get(&c.media));
    let used: HashSet<&str> = photos().map(|m| label_id(m.label)).filter(|l| *l != "none").collect();
    for l in LABELS.iter().filter(|l| used.contains(l.id)) {
        let t = format!("label:{}", l.id);
        labels = labels.item(&t, pick(l.en, l.zh)).checked(has(&t)).swatch(l)
    }
    let of = |field: &str, says: &dyn Fn(&MediaItem) -> String| {
        let all: std::collections::BTreeSet<String> = photos().map(|m| says(m)).filter(|x| !x.is_empty()).collect();
        all.into_iter().take(40).fold(Menu::new(), |m, x| {
            let t = format!("{field}:={}", pn_engine::query::quoted(&x));
            let on = has(&t);
            m.item(&t, &x).checked(on)
        })
    };
    let mut m = Menu::new().sub(tr("grid.rate").text, rates);
    if !used.is_empty() {
        m = m.sub(tr("grid.colour").text, labels)
    }
    for (t, name) in PARTS {
        m = m.item(t, tr(name).text).checked(has(t))
    }
    m = m.sub(tr("info.model").text, of("cam", &|m| m.info.camera().to_string())).sub(tr("info.lens").text, of("lens", &|m| m.info.meta.get("lens").cloned().unwrap_or_default()));
    let mut o = Menu::new();
    for k in cull::ORDERS {
        let on = if v.ask.order.is_empty() { *k == "album" } else { v.ask.order == *k };
        o = o.item(&format!("order.{k}"), tr(order_name(k)).text).checked(on)
    }
    m.sep().sub(tr("grid.order").text, o.sep().item("reverse", tr("grid.reverse").text).checked(v.ask.reverse)).item("all", tr("grid.all").text).checked(v.all).item("fold", tr("grid.fold_all").text).item("unfold", tr("grid.unfold_all").text)
}
fn order_name(k: &str) -> &'static str {
    STRINGS.iter().map(|s| s.0).find(|s| s.strip_prefix("grid.o.") == Some(k)).unwrap_or("grid.o.album")
}
/// A choice of that menu: a part of the search comes or goes, and the one that says otherwise goes with it.
pub fn choose(p: &Project, q: &Sequence, v: &mut View, c: &str) {
    if let Some(o) = c.strip_prefix("order.") {
        v.ask.order = o.into()
    } else if c == "reverse" {
        v.ask.reverse = !v.ask.reverse
    } else if c == "all" {
        v.all = !v.all
    } else if c == "fold" {
        v.folded = q.video.iter().flat_map(|t| &t.clips).map(|c| c.group).filter(|g| *g != 0 && p.groups.iter().any(|x| x.id == *g)).collect()
    } else if c == "unfold" {
        v.folded.clear()
    } else {
        let mut words = terms(&v.ask.text);
        let on = words.iter().any(|w| w == c);
        words.retain(|w| about(w) != about(c));
        if !on {
            words.push(c.into())
        }
        v.ask.text = words.join(" ")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn shots(v: &[(f32, Num)]) -> Vec<Shot> {
        v.iter().enumerate().map(|(i, (a, g))| Shot::photo(Arc::new(Clip { id: i as Num + 1, group: *g, ..Default::default() }), Photo { media: Arc::default(), album: 0, aspect: *a, count: 0, folded: false, stops: None, bracket: 0 })).collect()
    }
    #[test]
    fn photos_lie_as_they_are() {
        let l = Lay::strip(&shots(&[(1.5, 0), (0.75, 7), (1.5, 7), (1.5, 0)]), 129.0);
        let w: Vec<f32> = l.cells.iter().map(|c| c.w).collect();
        assert_eq!(w, [143.0, 71.0, 143.0, 143.0]);
        assert!(l.cells.windows(2).all(|c| c[1].x - c[0].r() == 8.0 && c[0].h == c[1].h));
        assert_eq!(l.grounds.len(), 1);
        assert!(l.grounds[0].x < l.cells[1].x && l.grounds[0].r() > l.cells[2].r() && l.grounds[0].r() < l.cells[3].x);
        // a thousand photos in rows that fill the width, none over another
        let many: Vec<(f32, Num)> = (0..1000).map(|i| ([1.5, 0.67, 1.33][i % 3], (i / 5) as Num)).collect();
        let l = Lay::grid(&shots(&many), 1100.0, 168.0);
        for c in l.cells.windows(2) {
            assert!(if c[0].y == c[1].y { c[1].x >= c[0].r() + 7.9 } else { c[1].y >= c[0].b() && c[0].r() > 900.0 }, "{c:?}");
        }
        assert!(l.cells.iter().all(|c| c.r() <= 1100.0 - 8.0));
        assert!(l.size.y > l.cells[999].b());
        // below a photo lies one of the next row, and the way back leads near to it
        let d = l.step(10, 0, 1);
        assert!(l.cells[d].y > l.cells[10].y && (l.cells[d].cx() - l.cells[10].cx()).abs() < 200.0);
        assert_eq!((l.step(0, -1, 0), l.step(999, 0, 1), l.step(5, 1, 0), l.step(5, 0, i32::MAX)), (0, 999, 6, 999));
    }
    #[test]
    fn the_menu_writes_the_search() {
        let (p, q, mut v) = (Project::default(), Sequence::default(), View::default());
        for (c, want) in [("rating:>=3", "rating:>=3"), ("edited:yes", "rating:>=3 edited:yes"), ("rating:>=5", "edited:yes rating:>=5"), ("edited:yes", "rating:>=5"), ("rating:>=5", "")] {
            choose(&p, &q, &mut v, c);
            assert_eq!(v.ask.text, want, "{c}");
        }
        // stars and what was rejected are two things; two cameras are one, also where their names have spaces
        for (c, want) in [("rating:>=3", "rating:>=3"), ("-rating:reject", "rating:>=3 -rating:reject"), ("rating:reject", "rating:>=3 rating:reject"), ("cam:=\"NIKON Z f\"", "rating:>=3 rating:reject cam:=\"NIKON Z f\""), ("cam:=\"ILCE 7\"", "rating:>=3 rating:reject cam:=\"ILCE 7\""), ("rating:reject", "rating:>=3 cam:=\"ILCE 7\""), ("cam:=\"ILCE 7\"", "rating:>=3")] {
            choose(&p, &q, &mut v, c);
            assert_eq!(v.ask.text, want, "{c}");
        }
        // every choice has its name; what is typed has none
        for c in PARTS.iter().map(|p| p.0).chain(["rating:>=1", "rating:>=4", "label:blue", "iso:400", "cam:=\"NIKON Z f\""]) {
            assert!(part_name(c).is_some_and(|n| !n.is_empty() && !n.contains(':')), "{c}");
        }
        assert!(["dune", "rating:3", "date:2026-05", "label:none of these", "cam:z"].iter().all(|c| part_name(c).is_none()));
        choose(&p, &q, &mut v, "order.rating");
        assert_eq!(v.ask.order, "rating");
        assert!(cull::ORDERS.iter().all(|k| order_name(k).ends_with(k)));
    }
}
