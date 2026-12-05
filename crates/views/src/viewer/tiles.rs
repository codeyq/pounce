//! Tiles (color-split-compare) and the lightbox (color-lightbox): the viewer shows several pictures beside each other: the versions of the target, stills, the
//! chosen clips, the clips before and behind, the reference; or a picture of every clip that the filter of Shots keeps. What is seen now is the live picture;
//! every other tile is the single frame of what it stands for.
use super::compare;
use super::picture::{Painter, shot_of};
use super::renders::{Renders, Want};
use super::state::{Reference, Tiles};
use crate::objects::Obj;
use crate::session::Session;
use pn_base::{Id, Result};
use pn_commands::strip::{self, Filter, Order};
use pn_commands::tiles::{self, Of, What, With};
use pn_engine::playback::ViewerFrame;
use pn_model::{ProjectRef, Sequence, SequenceRef};
use pn_render::viewer::ViewerParams;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::{Id as Wid, *};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("tiles.on", "Tiles", "多画面"),
    ("tiles.lightbox", "Lightbox", "灯箱"),
    ("tiles.with", "Compare with", "比较对象"),
    ("tiles.versions", "Versions", "版本"),
    ("tiles.stills", "Stills", "静帧"),
    ("tiles.clips", "Chosen clips", "所选片段"),
    ("tiles.neighbours", "Clips before and behind", "前后片段"),
    ("tiles.reference", "Reference", "参考"),
    ("tiles.layout", "Layout", "排列"),
    ("tiles.grid", "Grid", "网格"),
    ("tiles.parts", "Parts of one picture", "同一画面分区"),
    ("tiles.frame", "Frame of each clip", "每个片段的画面"),
    ("tiles.first", "First", "首帧"),
    ("tiles.middle", "Middle", "中间"),
    ("tiles.last", "Last", "末帧"),
    ("tiles.page", "{a} to {b} of {n}", "{a}–{b}，共 {n}"),
    ("tiles.choose", "Choose more clips to compare", "请选择更多要比较的片段"),
    ("tiles.alone", "No clip before or behind it", "前后没有片段"),
    ("tiles.next", "Next page", "下一页"),
];
/// Where a clip of the lightbox is looked at.
pub const FRAMES: [&str; 3] = ["first", "middle", "last"];
pub const WITH: [&str; 5] = ["tiles.versions", "tiles.stills", "tiles.clips", "tiles.neighbours", "tiles.reference"];
const SLOT: u32 = 100;
const PAGE: usize = 25;

#[derive(Clone)]
struct Tile {
    /// None: the live picture.
    want: Option<Want>,
    /// Want has the time and the size of the frame that is shown.
    follows: bool,
    name: String,
    obj: Option<Obj>,
    current: bool,
}
#[derive(Clone)]
struct Key {
    p: ProjectRef,
    seq: Id,
    clip: Id,
    inside: bool,
    with: With,
    others: Vec<Id>,
    reference: Reference,
}
impl PartialEq for Key {
    fn eq(&self, o: &Key) -> bool {
        Arc::ptr_eq(&self.p, &o.p) && (self.seq, self.clip, self.inside, self.with, &self.others, self.reference) == (o.seq, o.clip, o.inside, o.with, &o.others, o.reference)
    }
}
#[derive(Default)]
pub struct Grid {
    painters: Vec<Painter>,
    used: usize,
    page: usize,
    kept: Option<(Key, Vec<Tile>)>,
    shots: Option<((ProjectRef, Id, Filter, Order, &'static str), Vec<Tile>)>,
    /// Of an album.
    photos: crate::shots::Shots,
    /// The project in which a rejected photo is seen: what it was made from, the photo, the result.
    off: Option<(ProjectRef, Id, ProjectRef)>,
}
impl Grid {
    /// What is compared with the target, at the moment that is shown.
    fn compared(&mut self, s: &Session, q: &Sequence, f: &ViewerFrame, side: &mut compare::Compare) -> Result<Vec<Tile>, &'static str> {
        let c = s.target_clip().filter(|c| s.is_video(c.id)).ok_or("reason.no_clip")?;
        let inside = c.start <= f.t && f.t < c.end();
        // photos: those that are chosen, else the set of the one that is
        let with = if q.album { With::Clips } else { s.viewer.with };
        let mut others: Vec<Id> = if with == With::Clips { s.target_clips().iter().map(|c| c.id).collect() } else { vec![] };
        if q.album && others.len() < 2 && c.group != 0 {
            others = q.video.iter().flat_map(|t| &t.clips).filter(|x| x.group == c.group && (x.enabled || x.id == c.id)).map(|x| x.id).take(PAGE).collect()
        }
        let key = Key { p: s.f.p.clone(), seq: q.id, clip: c.id, inside, with, others, reference: s.viewer.reference };
        if let Some((k, v)) = &self.kept
            && *k == key
        {
            return Ok(v.clone());
        }
        let p = &s.f.p;
        let t = if inside { f.t } else { tiles::middle(q, &c) };
        let list = match with {
            With::Versions => tiles::versions(p, q, &c, t).map_err(|_| "viewer.no_version")?,
            With::Stills => tiles::stills(p, &c, t, &[]).map_err(|_| "reason.no_stills")?,
            With::Clips => tiles::clips(q, &c, t, &key.others).ok().filter(|v| v.len() > 1).ok_or("tiles.choose")?,
            With::Neighbours => tiles::neighbours(q, &c, t).map_err(|_| "tiles.alone")?,
            With::Reference => tiles::reference(p, q, &c, t, None).map_err(|_| "reason.no_clip")?,
        };
        let out = list
            .into_iter()
            .map(|x| {
                let frame = |project: ProjectRef, ungraded: bool| Want::Frame { project, seq: q.id, t: x.t, w: 16, h: 9, only: None, ungraded, key: None, draft: false };
                let space = p.color_shown();
                let want = match &x.of {
                    // (the live picture, when the playhead is in the clip)
                    Of::Now if x.current && inside => None,
                    Of::Now => Some(frame(p.clone(), false)),
                    Of::Plain => Some(frame(p.clone(), true)),
                    Of::State(q) => Some(frame(q.clone(), false)),
                    // (as it is: beside each other nothing lies on anything)
                    Of::File(path) => Some(Want::File { path: path.clone(), space: space.output.clone(), peak: space.peak_nits, sizing: Default::default(), frame: (q.width, q.height) }),
                };
                let (name, obj) = match x.what {
                    What::Version { index, .. } => (crate::gallery::version_name(&x.name, index), Some(Obj::Version(c.id, index as u32))),
                    What::Still(i) => (x.name, Some(Obj::Still(i))),
                    What::Clip(i) => (x.name, Some(Obj::Clip(i))),
                    What::Plain => (tr("viewer.ungraded").text.to_string(), None),
                };
                Tile { want, follows: inside && !matches!(x.what, What::Clip(i) if i != c.id), name, obj, current: x.current }
            })
            .collect::<Vec<_>>();
        let mut out = out;
        if q.album {
            // as they lie in the album
            let at = |x: &Tile| if let Some(Obj::Clip(c)) = &x.obj { q.clip(*c).map(|c| c.start) } else { None };
            out.sort_by_key(at)
        }
        // the reference is the one that the viewer is compared with
        if with == With::Reference && s.viewer.reference != Reference::Ungraded {
            out[1] = Tile { want: Some(side.want(s, q.id, f)?), follows: false, name: compare::names(s).1.trim_start_matches("B ").to_string(), obj: None, current: false };
            return Ok(out);
        }
        self.kept = Some((key, out.clone()));
        Ok(out)
    }
    /// A photo that was rejected, while it is chosen: an album has nothing else to show there.
    fn rejected(&mut self, s: &Session, q: &Sequence, c: &pn_model::Clip) -> Vec<Tile> {
        let known = self.off.as_ref().filter(|o| Arc::ptr_eq(&o.0, &s.f.p) && o.1 == c.id).map(|o| o.2.clone());
        let project = known.unwrap_or_else(|| {
            let mut p = (*s.f.p).clone();
            if let Ok(c) = p.clip_mut(q.id, c.id) {
                c.enabled = true
            }
            let p = Arc::new(p);
            self.off = Some((s.f.p.clone(), c.id, p.clone()));
            p
        });
        let want = Want::Frame { project, seq: q.id, t: tiles::middle(q, c), w: 16, h: 9, only: None, ungraded: false, key: None, draft: false };
        vec![Tile { want: Some(want), follows: false, name: format!("{} · {}", tr("grid.rejected").text, c.name), obj: Some(Obj::Clip(c.id)), current: false }]
    }
    /// A picture of every clip that is kept.
    fn lightbox(&mut self, s: &Session, q: &SequenceRef, order: Order) -> Result<Vec<Tile>, &'static str> {
        let key = (s.f.p.clone(), q.id, s.strip.clone(), order, FRAMES[s.viewer.lightbox_at.min(2) as usize]);
        if let Some((k, v)) = &self.shots
            && Arc::ptr_eq(&k.0, &key.0)
            && (k.1, &k.2, k.3, k.4) == (key.1, &key.2, key.3, key.4)
        {
            return Ok(v.clone());
        }
        let (kept, total) = strip::shots(&s.f.p, q, &s.strip, order);
        if kept.is_empty() {
            return Err(if total > 0 { "shots.none_left" } else { "shots.none" });
        }
        let v: Vec<Tile> = kept
            .iter()
            .map(|x| {
                let t = tiles::frame_of(q, &x.clip, key.4).unwrap_or(x.clip.start);
                let want = Want::Frame { project: s.f.p.clone(), seq: q.id, t, w: 16, h: 9, only: None, ungraded: false, key: None, draft: false };
                Tile { want: Some(want), follows: false, name: format!("{}  {}", x.number, crate::objects::clip_name(&x.clip)), obj: Some(Obj::Clip(x.clip.id)), current: false }
            })
            .collect();
        self.shots = Some((key, v.clone()));
        Ok(v)
    }
    /// All photos of an album: cells like those of the strip, so there is nothing to wait for in the viewer.
    pub fn album(&mut self, ui: &mut Ui, s: &mut Session, q: &SequenceRef, area: Rect) {
        crate::photo_grid::grid(&mut self.photos, ui, s, q, area)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, r: &Renders, q: &SequenceRef, f: &Arc<ViewerFrame>, area: Rect, base: &ViewerParams, side: &mut compare::Compare, order: Order) {
        let th = ui.theme;
        let lightbox = s.viewer.tiles == Tiles::Lightbox;
        let off = crate::photo_grid::rejected(s).filter(|_| s.viewer.tiles == Tiles::Off);
        let list = match off {
            Some(c) => Ok(self.rejected(s, q, &c)),
            None if lightbox => self.lightbox(s, q, order),
            None => self.compared(s, q, f, side),
        };
        let all = match list {
            Ok(v) => v,
            Err(why) => {
                let text = tr(why).text;
                ui.draw.text_wrapped(area.centered((area.w - 32.0).max(40.0), 40.0), text, T11, th.text_3, Align::Center, 3);
                ui.node(Wid::NONE, "tiles.none", area, Role::Text, text, |_| {});
                return;
            }
        };
        let k = ui.draw.scale;
        let pages = all.len().div_ceil(PAGE).max(1);
        self.page = self.page.min(pages - 1);
        let first = self.page * PAGE;
        let n = (all.len() - first).min(PAGE);
        self.painters.resize_with(n.max(self.painters.len()), Painter::default);
        for i in n..self.used {
            r.clear(SLOT + i as u32)
        }
        self.used = n;
        let mut area = area;
        if pages > 1 {
            let mut row = area.cut_b(22.0);
            let m = (self.page + 1) % pages;
            if IconButton::new("chevron_right", tr("tiles.next")).small().at(row.cut_r(22.0)).show(ui).clicked {
                self.page = m;
                ui.relayout();
            }
            let text = trf("tiles.page", &[("a", &(first + 1).to_string()), ("b", &(first + n).to_string()), ("n", &all.len().to_string())]);
            ui.draw.text_in(row.inset2(8.0, 0.0), &text, T10, th.text_3, Align::Right);
        }
        let parts = s.viewer.parts && !lightbox && n > 1;
        let (cols, rows) = if parts { (1, 1) } else { tiles::grid(n) };
        let a = if q.album { 1.5 } else { q.width.max(1) as f32 / q.height.max(1) as f32 };
        let (gx, gy) = (cols as f32 - 1.0, rows as f32 - 1.0);
        let w = ((area.w - 16.0 - gx) / cols as f32).min((area.h - 16.0 - gy) / rows as f32 * a).max(8.0).floor();
        let h = (w / a).floor();
        let (x0, y0) = ((area.cx() - (w * cols as f32 + gx) * 0.5).round(), (area.cy() - (h * rows as f32 + gy) * 0.5).round());
        for (i, x) in all[first..first + n].iter().enumerate() {
            let (cell, b) = if parts {
                let whole = rect(x0, y0, w, h);
                let (l, r) = ((w * i as f32 / n as f32).round(), (w * (i + 1) as f32 / n as f32).round());
                (whole, rect(x0 + l, y0, r - l, h))
            } else {
                let b = rect(x0 + (i % cols) as f32 * (w + 1.0), y0 + (i / cols) as f32 * (h + 1.0), w, h);
                // a photo fills its place, without what lies beside it in the frame of its album
                photo_in(s, q, x, b).unwrap_or((b, b))
            };
            ui.draw.rect(b, th.bg_black);
            match &x.want {
                None => self.painters[i].draw(ui, &shot_of(f, &s.f.p.color), None, base, cell, b),
                Some(want) => {
                    let mut want = want.clone();
                    if let Want::Frame { t, w: tw, h: thh, .. } = &mut want {
                        (*tw, *thh) = ((cell.w * k) as u32, (cell.h * k) as u32);
                        if x.follows {
                            *t = f.t
                        }
                    }
                    if let Some(shot) = r.get(SLOT + i as u32, want).0.and_then(|d| d.shot.clone()) {
                        // a still may have another shape
                        let (sw, sh) = (shot.tex.width().max(1) as f32, shot.tex.height().max(1) as f32);
                        let z = (cell.w / sw).min(cell.h / sh);
                        let at = if matches!(x.want, Some(Want::File { .. })) { cell.centered((sw * z).round(), (sh * z).round()) } else { cell };
                        self.painters[i].draw(ui, &shot, None, base, at, b)
                    }
                }
            }
            let id = ui.make_id(("tile", first + i));
            let o = ui.press_row("tiles", b, id);
            let chosen = x.obj.as_ref().is_some_and(|o| s.sel.contains(o) || s.sub.contains(o));
            if q.album && (chosen || x.current) {
                // as in the strip: the one that is looked at
                if x.obj.as_ref().is_some_and(|o| s.target_clip().is_some_and(|c| *o == Obj::Clip(c.id))) {
                    ui.draw.stroke(b, 0.0, 1.5, th.sel_edge)
                }
            } else if chosen || x.current {
                ui.draw.stroke(b, 0.0, if chosen { 2.0 } else { 1.0 }, th.accent);
            } else if o.hovered {
                ui.draw.stroke(b, 0.0, 1.0, th.sel_edge);
            }
            let pw = (ui.draw.text.width(&x.name, T10) + 12.0).ceil().min(b.w - 8.0).max(8.0);
            let plate = rect(b.x + 4.0, b.b() - 22.0, pw, 18.0);
            ui.draw.rrect(plate, R2, th.plate);
            ui.draw.text_elided(plate.inset2(6.0, 0.0), &x.name, T10, th.text_1, Align::Left, Elide::Middle);
            ui.tooltip(&o, &x.name, None, None);
            ui.node(id, ("tile", first + i), b, Role::Button, &x.name, |m| {
                m.flag(Flags::SELECTED, chosen);
                m.flag(Flags::CHECKED, x.current);
            });
            if let Some(obj) = x.obj.clone() {
                if o.double_clicked {
                    crate::gallery::put(ui, s, &obj);
                } else if o.clicked {
                    match &obj {
                        Obj::Version(..) => s.set_sub(obj),
                        _ => s.click(obj, None),
                    }
                }
            }
        }
    }
    pub fn forget(&mut self, r: &Renders) {
        for i in 0..std::mem::take(&mut self.used) {
            r.clear(SLOT + i as u32);
        }
        (self.kept, self.shots, self.page) = (None, None, 0);
    }
}
/// Where the frame of an album lies so that the photo of a tile fills it, and the photo.
fn photo_in(s: &Session, q: &Sequence, x: &Tile, b: Rect) -> Option<(Rect, Rect)> {
    let Some(Obj::Clip(c)) = x.obj.as_ref().filter(|_| q.album) else { return None };
    let c = q.clip(*c)?;
    let part = pn_commands::tools::photo_part(q, c, s.f.p.media.get(&c.media)?);
    let (fw, fh) = (q.width as f32, q.height as f32);
    let k = (b.w / (part[2] * fw).max(1.0)).min(b.h / (part[3] * fh).max(1.0));
    let frame = rect(b.cx() - (part[0] + part[2] * 0.5) * fw * k, b.cy() - (part[1] + part[3] * 0.5) * fh * k, fw * k, fh * k);
    Some((frame, crate::photo_desk::on(frame, part)))
}
/// What the badge of the tiles offers.
pub fn menu(s: &Session) -> Menu {
    let v = &s.viewer;
    let mut m = Menu::new();
    if v.tiles == Tiles::Lightbox {
        m = m.section(tr("tiles.frame").text);
        for (i, n) in FRAMES.iter().enumerate() {
            m = m.item(&format!("at.{i}"), tr(["tiles.first", "tiles.middle", "tiles.last"][i]).text).checked(FRAMES[v.lightbox_at.min(2) as usize] == *n);
        }
        return m.sep().cmds(&["frame.saveSheet", "viewer.tiles", "viewer.lightbox"]);
    }
    m = m.section(tr("tiles.with").text);
    for w in With::ALL {
        m = m.item(&format!("with.{}", w.name()), tr(WITH[w as usize]).text).checked(v.with == w);
    }
    m = m.sep().section(tr("tiles.layout").text);
    m = m.item("layout.grid", tr("tiles.grid").text).icon("grid_view").checked(!v.parts).item("layout.parts", tr("tiles.parts").text).icon("split_screen").checked(v.parts);
    m.sep().cmds(&["viewer.tiles", "viewer.lightbox"])
}
pub fn choose(s: &mut Session, id: &str) {
    let v = &mut s.viewer;
    if let Some(w) = id.strip_prefix("with.").and_then(With::of) {
        v.with = w
    } else if let Some(i) = id.strip_prefix("at.").and_then(|i| i.parse().ok()) {
        v.lightbox_at = i
    } else if id == "layout.grid" {
        v.parts = false
    } else if id == "layout.parts" {
        v.parts = true
    }
}
