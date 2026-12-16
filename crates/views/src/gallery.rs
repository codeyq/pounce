//! Gallery (C-50): stills of the project with their grades, saved grades that serve every project, versions of the target clip. Cards preview
//! in the viewer while the pointer is on them (G-81); they are library items: applied, dragged and never used up (G-38). A body without a frame:
//! the Browser's Looks view shows it.
use crate::bg::Bg;
use crate::favourites;
use crate::objects::*;
use crate::session::Session;
use crate::stamp;
use crate::verbs::grade as verbs;
use crate::viewer::state::Reference;
use pn_base::*;
use crate::desk::target::owner_address;
use pn_commands::tools::color::{SavedGrade, group_state, saved_grades, version_args, version_grade, versions_of};
use pn_engine::thumbs::Prio;
use pn_gpu::Tex;
use pn_model::*;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;

type Id = pn_base::Id;

pub const STRINGS: &[Entry] = &[
    ("gallery.view", "Gallery", "画廊"),
    ("gallery.stills", "Stills", "静帧"),
    ("gallery.saved", "Saved grades", "已存调色"),
    ("gallery.versions", "Versions", "版本"),
    ("gallery.shared", "Shared", "共享"),
    ("gallery.no_stills", "Press G to grab a still", "按 G 抓取静帧"),
    ("gallery.no_saved", "No saved grades", "没有已存调色"),
    ("gallery.no_versions", "The clip has one version", "片段只有一个版本"),
    ("gallery.all", "All", "全部"),
    ("gallery.loose", "No album", "未分相册"),
    ("gallery.album", "Album", "相册"),
    ("gallery.new_album", "New album", "新建相册"),
    ("gallery.album_n", "Album {n}", "相册 {n}"),
    ("gallery.reference", "Use as reference", "设为参考"),
    ("gallery.apply", "Apply to target", "应用到目标"),
    ("gallery.favourite", "Favourite", "收藏"),
    ("gallery.no_number", "None", "无"),
    ("gallery.name", "Name", "名称"),
    ("gallery.version_n", "Version {n}", "版本 {n}"),
    ("gallery.move", "Move to album", "移到相册"),
];
const CARD: f32 = 112.0;
const FOOT: f32 = 20.0;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Stills,
    Saved,
    Versions,
}
#[derive(Clone, Debug, PartialEq)]
enum Album {
    All,
    Loose,
    Named(String),
}
/// One card.
struct Item {
    key: Obj,
    name: String,
    /// "1.04.2": timeline, track, number.
    place: String,
}
/// Show the stills (posted to the panel that can).
pub struct ShowStills;
/// The frame in which stills were drawn last: a new one is seen there.
#[derive(Default)]
struct Drawn(u64);
fn drawn_id() -> pn_ui::prelude::Id {
    pn_ui::prelude::Id::new("gallery stills drawn")
}
/// Stills are on screen.
pub fn stills_on_screen(ui: &mut Ui) -> bool {
    let now = ui.frame_no();
    let d = ui.state::<Drawn>(drawn_id()).0;
    d > 0 && d + 2 >= now
}
pub struct Gallery {
    /// The newest still: another one is brought into view.
    newest: Option<(usize, Id)>,
    tab: Tab,
    album: Album,
    rename: Option<(Obj, String, bool)>,
    saved: Bg<(), Arc<Vec<SavedGrade>>>,
    list: Arc<Vec<SavedGrade>>,
    /// What is previewed because it is selected, until something changes.
    kept: Option<(Obj, u64)>,
    pics: HashMap<Obj, (u64, Tex)>,
    /// Where the pointer rested when the keys moved on.
    still: Option<Vec2>,
}
impl Default for Gallery {
    fn default() -> Self {
        Gallery { newest: None, tab: Tab::Stills, album: Album::All, rename: None, saved: Bg::new("pounce.grades", 1, 2), list: Arc::default(), kept: None, pics: HashMap::new(), still: None }
    }
}
/// Versions are named by number until they are given a name.
pub fn version_name(name: &str, index: usize) -> String {
    if name.is_empty() || name.parse::<u32>().is_ok() { trf("gallery.version_n", &[("n", if name.is_empty() { (index + 1).to_string() } else { name.to_string() }.as_str())]) } else { name.to_string() }
}
/// Timeline, track and number of the clip a still came from.
fn place(s: &Session, clip: Id) -> String {
    // (of timelines that are not read, only one whose text has the clip is read for it)
    let near: Vec<Id> = s.f.p.sequences.having_id(clip).map(|q| q.id).collect();
    for (i, q) in s.f.p.sequences.all_keys().enumerate().filter(|x| near.contains(x.1)).filter_map(|(i, k)| Some((i, s.f.p.sequences.get(k)?))) {
        for (k, t) in q.video.iter().enumerate() {
            if let Some(n) = t.index_of(clip) {
                return format!("{}.{:02}.{}", i + 1, k + 1, n + 1);
            }
        }
    }
    String::new()
}
impl Gallery {
    pub fn open(&mut self, t: Tab) {
        (self.tab, self.album, self.newest) = (t, Album::All, None);
    }
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let _p = perf::scope("ui.gallery");
        let mut r = area;
        let mut head = r.cut_t(dim::HEADER).inset2(6.0, 0.0);
        let tabs = [Choice::new("stills", tr("gallery.stills").text), Choice::new("saved", tr("gallery.saved").text), Choice::new("versions", tr("gallery.versions").text)];
        let mut tab = self.tab as usize;
        let cmd = ["still.grab", "grade.save", "version.new"][tab];
        let names = head.w > 420.0;
        let bw = if names { (ui.draw.text.width(&ui.cmds.label(cmd), T11.weight(500)) + 40.0).min(140.0) } else { 24.0 };
        let b = head.cut_r(bw);
        head.cut_r(6.0);
        if names {
            Button::cmd(cmd).small().at(b.mid_strip(dim::CTL_S)).show(ui);
        } else {
            IconButton::cmd(cmd).at(b.centered(22.0, 22.0)).show(ui);
        }
        let w = Segmented::width(ui, &tabs);
        if w <= head.w {
            Segmented::new(crate::desk::cap("gallery.view"), &tabs).at(head.cut_l(w).mid_strip(dim::CTL_S)).show(ui, &mut tab);
        } else {
            Dropdown::new(crate::desk::cap("gallery.view"), &tabs).at(head.cut_l(head.w.min(140.0)).mid_strip(dim::CTL_S)).show(ui, &mut tab);
        }
        self.tab = [Tab::Stills, Tab::Saved, Tab::Versions][tab.min(2)];
        if self.tab == Tab::Saved {
            let now = (ui.time() / 2.0) as u64;
            if let (Some(v), _) = self.saved.get(&(), now, &ui.waker(), || Ok(Arc::new(saved_grades()))) {
                self.list = v;
            }
        }
        let albums = self.albums(s);
        if self.tab != Tab::Versions && area.w > 360.0 {
            let side = r.cut_l(128.0);
            let t = ui.theme;
            ui.draw.rect(r.cut_l(dim::GUTTER), t.line_gap);
            self.tree(ui, s, side, &albums);
        } else {
            self.album = Album::All;
        }
        ui.scope(tab, |ui| self.grid(ui, s, r, &albums));
    }
    fn albums(&self, s: &Session) -> Vec<(String, usize)> {
        let mut v: Vec<(String, usize)> = vec![];
        let mut add = |a: &str| {
            if !a.is_empty() {
                match v.iter_mut().find(|x| x.0 == a) {
                    Some(x) => x.1 += 1,
                    None => v.push((a.to_string(), 1)),
                }
            }
        };
        match self.tab {
            Tab::Stills => s.f.p.stills.iter().for_each(|x| add(&x.album)),
            Tab::Saved => self.list.iter().for_each(|x| add(&x.album)),
            Tab::Versions => {}
        }
        v.sort();
        v
    }
    fn tree(&mut self, ui: &mut Ui, s: &mut Session, r: Rect, albums: &[(String, usize)]) {
        let t = ui.theme;
        let total = if self.tab == Tab::Stills { s.f.p.stills.len() } else { self.list.len() };
        let loose = total - albums.iter().map(|a| a.1).sum::<usize>();
        let mut rows: Vec<(Album, String, usize)> = vec![(Album::All, tr("gallery.all").text.into(), total)];
        if loose != total {
            rows.push((Album::Loose, tr("gallery.loose").text.into(), loose));
        }
        rows.extend(albums.iter().map(|a| (Album::Named(a.0.clone()), a.0.clone(), a.1)));
        if !rows.iter().any(|x| x.0 == self.album) {
            self.album = Album::All;
        }
        let stills = self.tab == Tab::Stills;
        ScrollArea::vertical("albums").gap(0.0).show(ui, r, |ui| {
            for (i, (a, name, n)) in rows.iter().enumerate() {
                let c = ui.alloc_fill(dim::ROW);
                let id = ui.make_id(("album", i));
                let o = ui.press_row("albums", c, id);
                let on = *a == self.album;
                ui.row_fill(c, on, o.hovered, false);
                let mut b = c.inset2(8.0, 0.0);
                let ink = |x: Color| t.promote_if(x, on || o.hovered);
                let w = ui.draw.text.width(&n.to_string(), N10) + 2.0;
                ui.draw.text_in(b.cut_r(w), &n.to_string(), N10, ink(t.text_3), Align::Right);
                ui.draw.text_elided(b, name, T11, ink(t.text_1), Align::Left, Elide::End);
                ui.node(id, ("album", i), c, Role::Row, name, |x| {
                    x.flag(Flags::SELECTED, on);
                });
                if o.clicked {
                    self.album = a.clone();
                }
                if stills && *a != Album::All {
                    if let Some(d) = ui.drop_target::<ObjDrag>(c, |d| d.kind() == Some(Kind::Still)) {
                        if d.over {
                            let k = ui.theme.accent;
                            ui.draw.stroke(c.inset(0.5), 0.0, 1.5, k);
                        }
                        if d.dropped {
                            let to = if let Album::Named(n) = a { n.as_str() } else { "" };
                            to_album(ui, s, &d.payload.0, to);
                        }
                    }
                }
            }
        });
    }
    fn items(&self, s: &Session) -> Vec<Item> {
        let inside = |a: &str| match &self.album {
            Album::All => true,
            Album::Loose => a.is_empty(),
            Album::Named(n) => n == a,
        };
        match self.tab {
            Tab::Stills => s.f.p.stills.iter().filter(|x| inside(&x.album)).map(|x| Item { key: Obj::Still(x.id), name: x.name.clone(), place: place(s, x.source_clip) }).collect(),
            Tab::Saved => self
                .list
                .iter()
                .filter(|x| inside(&x.album))
                .map(|x| Item { key: Obj::Preset(format!("{}{}", favourites::GRADE, x.path.display()).into()), name: x.name.clone(), place: String::new() })
                .collect(),
            // of the group, when its graph is the one that is shown
            Tab::Versions if s.group_shown().is_some() => {
                let Some(g) = s.group_shown() else { return vec![] };
                let (_, v) = group_state(g);
                if v.len() < 2 {
                    return vec![];
                }
                v.iter().enumerate().map(|(i, v)| Item { key: Obj::Version(g.id, i as u32), name: version_name(&v.name, i), place: String::new() }).collect()
            }
            Tab::Versions => {
                let Some(c) = s.target_clip().filter(|c| s.is_video(c.id)) else { return vec![] };
                // those of its own, then those that its recording shares
                let v = versions_of(&s.f.p, &c);
                if v.len() < 2 && !v.iter().any(|v| v.shared) {
                    return vec![];
                }
                let shared = tr("gallery.shared").text;
                v.iter().enumerate().map(|(i, v)| Item { key: Obj::Version(c.id, i as u32), name: version_name(&v.name, i), place: if v.shared { shared.into() } else { String::new() } }).collect()
            }
        }
    }
    fn grid(&mut self, ui: &mut Ui, s: &mut Session, r: Rect, albums: &[(String, usize)]) {
        let mut fresh = None;
        if self.tab == Tab::Stills {
            let now = ui.frame_no();
            ui.state::<Drawn>(drawn_id()).0 = now;
            let newest = s.f.p.stills.last().map(|x| (s.f.p.stills.len(), x.id));
            if newest != self.newest {
                let added = newest.map_or(0, |n| n.0) > self.newest.map_or(0, |n| n.0);
                if let (true, Some((_, id))) = (added, newest) {
                    if !self.items(s).iter().any(|x| x.key == Obj::Still(id)) {
                        self.album = Album::All;
                    }
                    fresh = Some(Obj::Still(id));
                }
                self.newest = newest;
            }
        }
        let items = self.items(s);
        if items.is_empty() {
            let (icon, text, cmds): (&str, &str, &[&str]) = match self.tab {
                Tab::Stills => ("still_grab", tr("gallery.no_stills").text, &["still.grab"]),
                Tab::Saved => ("gallery", tr("gallery.no_saved").text, &["grade.save"]),
                Tab::Versions => ("versions", tr("gallery.no_versions").text, &["version.new"]),
            };
            EmptyState { icon, text, hint: "", cmds }.show(ui, r);
            return;
        }
        let keys: Vec<Obj> = items.iter().map(|x| x.key.clone()).collect();
        let parts = self.tab == Tab::Versions;
        let mut sel = if parts { s.sub.clone() } else { s.sel.clone() };
        let mut hovered: Option<usize> = None;
        // after a step by keys the pointer that rests on some card does not count until it moves (G-81)
        let arrow = ui.peek_command().is_some_and(|c| c.0.starts_with("selection."));
        let mouse = ui.input.mouse;
        if self.still.is_some_and(|p| (p - mouse).len() > 2.0) {
            self.still = None;
        }
        let still = self.still.is_some();
        let mut named: Option<(Obj, String)> = None;
        let names = |i: usize| items[i].name.clone();
        let reveal = fresh.and_then(|o| keys.iter().position(|k| *k == o));
        let events = ThumbGrid::new("cards", CARD, CARD * 9.0 / 16.0 + FOOT).verbs().names(&names).reveal(reveal).show(ui, r, &keys, &mut sel, |ui, i, c, it| {
            if it.resp.hovered && !still {
                hovered = Some(i);
            }
            if let Some(n) = self.card(ui, s, &items[i], c, it) {
                named = Some((items[i].key.clone(), n));
            }
        });
        if let Some((o, n)) = named {
            rename(ui, s, &o, &n);
        }
        let mid = ui.id_of("menu");
        for e in events {
            match e {
                ItemEvent::Selected(_) => {
                    if arrow {
                        (self.still, hovered) = (Some(mouse), None);
                    }
                    if parts {
                        s.sub = sel.clone();
                    } else {
                        s.sel = sel.clone();
                        s.held = true;
                        s.sub.clear();
                    }
                    self.kept = sel.lead.clone().filter(|o| keys.contains(o)).map(|o| (o, s.f.rev));
                }
                ItemEvent::Open(o) => open(ui, s, &o),
                ItemEvent::Rename(o) => {
                    let n = items.iter().find(|x| x.key == o).map(|x| x.name.clone()).unwrap_or_default();
                    self.rename = Some((o, n, true));
                }
                ItemEvent::Menu(Some(_), _) => ui.open_context_menu(mid),
                ItemEvent::Verb(c) => self.verb(ui, s, &c),
                _ => {}
            }
        }
        // the choice under the pointer, or the selected one until something is changed
        let shown = match hovered {
            Some(i) => Some(keys[i].clone()),
            None => self.kept.as_ref().filter(|k| k.1 == s.f.rev && !s.dragging() && (s.sel.contains(&k.0) || s.sub.contains(&k.0))).map(|k| k.0.clone()),
        };
        if let Some(o) = shown.filter(|_| !s.dragging() && !ui.dragging_any()) {
            let name = items.iter().find(|x| x.key == o).map(|x| x.name.clone()).unwrap_or_default();
            if let Some((tool, a)) = preview(s, &o) {
                s.hover_preview(ui, &name, "gallery", tool, a);
            }
        }
        if ui.popup_open(mid) {
            self.menu(ui, s, mid, albums);
        }
    }
    /// A card; the new name when it was typed.
    fn card(&mut self, ui: &mut Ui, s: &mut Session, x: &Item, r: Rect, it: &ItemOut) -> Option<String> {
        let t = ui.theme;
        let mut b = r;
        let f = b.cut_b(FOOT);
        ui.draw.push_clip_rounded(r, R4);
        ui.draw.rect(r, t.bg_raised);
        ui.draw.rect(b, t.bg_black);
        if let Some(p) = self.picture(ui, s, &x.key, b.h) {
            ui.draw.image(crate::desk::fit_picture(b, &p), &p, &ImageOpts { opaque: true, ..Default::default() });
        }
        let plate = |ui: &mut Ui, p: Rect, text: &str, font: Font| {
            ui.draw.rrect(p, R2, veil(0.6));
            ui.draw.text_in(p, text, font, t.text_1, Align::Center);
        };
        if let Some(n) = favourites::number(ui, s, &x.key) {
            plate(ui, rect(b.x + 4.0, b.y + 4.0, 22.0, 16.0), &format!("⇧{n}"), N10);
        }
        let reference = match x.key {
            Obj::Still(i) => s.viewer.reference == Reference::Still(i),
            Obj::Version(_, v) => s.viewer.reference == Reference::Version(v),
            _ => false,
        };
        if reference {
            plate(ui, rect(b.r() - 20.0, b.y + 4.0, 16.0, 16.0), "B", T10.weight(600));
        }
        if let Obj::Version(c, v) = x.key {
            let own = s.seq().and_then(|q| q.clip(c)).and_then(|c| versions_of(&s.f.p, c).iter().position(|v| v.current));
            let cur = own.or_else(|| s.f.p.groups.iter().find(|g| g.id == c).map(|g| group_state(g).0));
            if cur == Some(v as usize) {
                let p = rect(b.x + 4.0, b.b() - 20.0, 16.0, 16.0);
                ui.draw.rrect(p, R2, veil(0.6));
                ui.draw.icon(p, "check", 12.0, t.text_1);
            }
        }
        let mut c = f.inset2(6.0, 0.0);
        let lit = it.lit || ui.over_free(r);
        let mut out = None;
        match &mut self.rename {
            Some((o, text, fresh)) if *o == x.key => {
                let field = TextField::new(tr("gallery.name")).at(f.inset2(2.0, 1.0)).show(ui, text);
                if std::mem::take(fresh) {
                    ui.set_focus(field.id, false);
                } else if field.ended || field.cancelled || field.focus_lost {
                    let kept = !field.cancelled && crate::said::needs_name(s, ui, text, &x.name);
                    out = (!field.cancelled && !kept && *text != x.name).then(|| text.clone());
                    self.rename = None;
                }
            }
            _ => {
                if !x.place.is_empty() {
                    let w = ui.draw.text.width(&x.place, N10).ceil();
                    if w < c.w * 0.5 {
                        ui.draw.text_in(c.cut_r(w), &x.place, N10, t.promote_if(t.text_3, lit), Align::Right);
                        c.cut_r(4.0);
                    }
                }
                ui.draw.text_elided(c, &x.name, T11, t.promote_if(t.text_1, lit), Align::Left, Elide::Middle);
            }
        }
        ui.draw.pop_clip();
        ui.tooltip(&it.resp, &x.name, None, None);
        let v: Vec<Obj> = if it.lit && s.sel.contains(&x.key) { s.sel.to_vec() } else { vec![x.key.clone()] };
        let (name, n) = (x.name.clone(), v.len());
        ui.drag_source(&it.resp, || ObjDrag(v), move |ui, p| ui.drag_ghost(p, "gallery", &name, n));
        out
    }
    fn picture(&mut self, ui: &mut Ui, s: &Session, o: &Obj, h: f32) -> Option<Tex> {
        let px = ((h * ui.draw.scale) as u32).next_multiple_of(18);
        let th = &s.app.engine.thumbs;
        match o {
            Obj::Still(i) => {
                let x = s.f.p.stills.iter().find(|x| x.id == *i)?;
                th.file(&x.image_path, px, Prio::Visible)
            }
            Obj::Preset(p) => {
                let f = std::path::Path::new(p.strip_prefix(favourites::GRADE)?);
                let img = self.list.iter().find(|x| x.path == f)?.image.clone()?;
                th.file(&img.to_string_lossy(), px, Prio::Visible)
            }
            Obj::Version(c, v) if s.f.p.groups.iter().any(|g| g.id == *c) => {
                // what the clip would look like
                let g = s.f.p.groups.iter().find(|g| g.id == *c)?;
                let w = group_state(g).1.get(*v as usize)?.clone();
                let clip = s.target_clip().filter(|x| x.group == *c)?;
                let i = s.f.p.groups.iter().position(|g| g.id == *c)?;
                let t = stamp::time(ui, s, clip.id);
                let part = |g: &Option<Arc<Grade>>| g.as_ref().map_or(7, |g| stamp::nodes(g).get(&g.output).copied().unwrap_or(3));
                let own = part(&clip.own_grade().cloned());
                let st = stamp::mix(stamp::mix(stamp::source(s, clip.id, t), own), stamp::mix(part(&w.pre), part(&w.post).rotate_left(1)));
                if let Some((k, x)) = self.pics.get(o) {
                    if *k == st {
                        return Some(x.clone());
                    }
                }
                let (p, seq, id) = (s.f.p.clone(), s.seq()?.id, clip.id);
                let made = th.draft(st, px, Prio::Visible, move || {
                    let mut q = Project::clone(&p);
                    (q.groups[i].pre, q.groups[i].post) = (w.pre, w.post);
                    let q = Arc::new(q);
                    let sq = q.seq(seq).cloned().context("no timeline")?;
                    Ok((q, sq, t, Some(id)))
                });
                if let Some(x) = made {
                    self.pics.insert(o.clone(), (st, x));
                }
                self.pics.get(o).map(|x| x.1.clone())
            }
            Obj::Version(c, v) => {
                let clip = s.seq()?.clip(*c)?.clone();
                let g = version_grade(&s.f.p, &clip, *v as usize)?;
                let t = stamp::time(ui, s, *c);
                let st = stamp::mix(stamp::source(s, *c, t), stamp::nodes(&g).get(&g.output).copied().unwrap_or(3));
                if let Some((k, x)) = self.pics.get(o) {
                    if *k == st {
                        return Some(x.clone());
                    }
                }
                let (p, seq, id) = (s.f.p.clone(), s.seq()?.id, *c);
                let made = th.draft(st, px, Prio::Visible, move || {
                    let mut q = Project::clone(&p);
                    q.clip_mut(seq, id)?.grade = Some(g);
                    let q = Arc::new(q);
                    let sq = q.seq(seq).cloned().context("no timeline")?;
                    Ok((q, sq, t, Some(id)))
                });
                if let Some(x) = made {
                    self.pics.insert(o.clone(), (st, x));
                }
                self.pics.get(o).map(|x| x.1.clone())
            }
            _ => None,
        }
    }
    fn verb(&mut self, ui: &mut Ui, s: &mut Session, c: &str) {
        let saved: Vec<Obj> = s.sel.iter().filter(|o| matches!(o, Obj::Preset(p) if p.starts_with(favourites::GRADE))).cloned().collect();
        if !saved.is_empty() && matches!(c, "object.remove" | "object.removeClose") {
            for o in &saved {
                if let Obj::Preset(p) = o {
                    s.run(ui, "grade", json!({"op": "saved_remove", "path": &p[favourites::GRADE.len()..]}));
                }
            }
            s.sel.clear();
            return;
        }
        verbs::part_verb(s, ui, c);
    }
    fn menu(&mut self, ui: &mut Ui, s: &mut Session, mid: pn_ui::prelude::Id, albums: &[(String, usize)]) {
        let Some(o) = s.sub.iter().last().filter(|o| matches!(o, Obj::Version(..))).or(s.sel.iter().last()).cloned() else { return };
        let (name, addr) = (favourites::name(s, &o), s.addr(&o));
        let mut m = Menu::new().item("apply", tr("gallery.apply").text);
        if matches!(o, Obj::Still(_) | Obj::Version(..)) {
            m = m.item("reference", tr("gallery.reference").text);
        }
        if !matches!(o, Obj::Version(..)) {
            let cur = favourites::number(ui, s, &o);
            let mut f = Menu::new().item("fav.0", tr("gallery.no_number").text).checked(cur.is_none()).sep();
            for n in 1..=9 {
                let held = favourites::get(ui, s, n).map(|o| favourites::name(s, &o)).unwrap_or_default();
                f = f.item(&format!("fav.{n}"), format!("⇧{n} {held}")).checked(cur == Some(n));
            }
            m = m.sub(tr("gallery.favourite").text, f);
        }
        if matches!(o, Obj::Still(_)) {
            let mut a = Menu::new().item("album.", tr("gallery.loose").text);
            for x in albums {
                a = a.item(&format!("album.{}", x.0), x.0.clone());
            }
            m = m.sub(tr("gallery.album").text, a.sep().item("album_new", tr("gallery.new_album").text)).sep().cmds(&["still.show", "grade.match"]);
        }
        let full = crate::kinds::menu(ui, s, &o, &name, &addr, &verbs::part_available, m);
        let Some(c) = ui.context_menu_at(mid, move || full) else { return };
        if let Some(n) = c.strip_prefix("fav.").and_then(|n| n.parse::<usize>().ok()) {
            match n {
                0 => {
                    if let Some(k) = favourites::number(ui, s, &o) {
                        favourites::set(ui, s, k, None);
                    }
                }
                n => favourites::set(ui, s, n, Some(&o)),
            }
        } else if let Some(a) = c.strip_prefix("album.") {
            let v: Vec<Obj> = s.sel.to_vec();
            to_album(ui, s, &v, a);
        } else {
            match c.as_str() {
                "apply" => apply(ui, s, &o),
                "reference" => open(ui, s, &o),
                "album_new" => {
                    let n = (1..).map(|i| trf("gallery.album_n", &[("n", &i.to_string())])).find(|n| !albums.iter().any(|a| a.0 == *n)).unwrap_or_default();
                    let v: Vec<Obj> = s.sel.to_vec();
                    to_album(ui, s, &v, &n);
                }
                c => self.verb(ui, s, c),
            }
        }
    }
}
/// A call of `grade_version` with the version that is meant: one of the owner's own by its number, one that its recording shares by its name.
pub fn version_call(s: &Session, owner: Id, i: u32, mut a: serde_json::Value) -> serde_json::Value {
    let of_group = s.f.p.groups.iter().any(|g| g.id == owner);
    let x = match s.seq().and_then(|q| q.clip(owner)).filter(|_| !of_group) {
        Some(c) => version_args(&versions_of(&s.f.p, c), i as usize),
        None => json!({"index": i}),
    };
    if let (Some(a), Some(x)) = (a.as_object_mut(), x.as_object()) {
        a.extend(x.clone())
    }
    a
}
/// What hovering shows: the look on the target.
pub(crate) fn preview(s: &Session, o: &Obj) -> Option<(&'static str, serde_json::Value)> {
    match o {
        Obj::Version(c, v) => Some(("grade_version", version_call(s, *c, *v, json!({"op": "select", "clips": [owner_address(s, *c)]})))),
        o => favourites::apply(s, o, &s.target_clips().iter().map(|c| c.id).collect::<Vec<_>>()).ok(),
    }
}
fn apply(ui: &mut Ui, s: &mut Session, o: &Obj) {
    match o {
        Obj::Version(c, v) => {
            let label = format!("{} · {}", Kind::Version.name(), s.name(&Obj::Clip(*c)));
            let a = version_call(s, *c, *v, json!({"op": "select", "clips": [owner_address(s, *c)], "label": label}));
            s.run(ui, "grade_version", a);
        }
        o => verbs::apply_look(s, ui, o),
    }
}
/// Double-click (GT-2): a still becomes the reference, a saved grade goes onto the target, a version becomes the grade in use.
fn open(ui: &mut Ui, s: &mut Session, o: &Obj) {
    match o {
        Obj::Still(i) => {
            s.viewer.reference = Reference::Still(*i);
            s.toggles.compare = true;
            ui.repaint();
        }
        o => apply(ui, s, o),
    }
}
/// A double click on a tile of the viewer: a version comes into use, a still becomes the reference, a clip is gone to.
pub fn put(ui: &mut Ui, s: &mut Session, o: &Obj) {
    match o {
        // (chosen, it is gone to)
        Obj::Clip(_) => s.click(o.clone(), None),
        Obj::Still(_) => {
            s.viewer.tiles = Default::default();
            open(ui, s, o)
        }
        o => open(ui, s, o),
    }
}
fn rename(ui: &mut Ui, s: &mut Session, o: &Obj, name: &str) {
    let label = format!("{} · {name}", ui.cmds.label("object.edit"));
    match o {
        Obj::Still(i) => {
            s.run(ui, "still", json!({"op": "set", "id": format!("still:{i}"), "name": name, "label": label}));
        }
        Obj::Version(c, v) => {
            let a = version_call(s, *c, *v, json!({"op": "rename", "clip": owner_address(s, *c), "name": name, "label": label}));
            s.run(ui, "grade_version", a);
        }
        _ => {}
    }
}
fn to_album(ui: &mut Ui, s: &mut Session, v: &[Obj], album: &str) {
    let ops: Vec<serde_json::Value> =
        v.iter().filter_map(|o| if let Obj::Still(i) = o { Some(json!({"tool": "still", "args": {"op": "set", "id": format!("still:{i}"), "album": album}})) } else { None }).collect();
    if !ops.is_empty() {
        s.run(ui, "batch", json!({"ops": ops, "label": format!("{} · {album}", tr("gallery.move"))}));
    }
}
