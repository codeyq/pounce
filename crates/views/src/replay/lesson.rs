//! A run as a lesson: each call of an agent as the things that a hand does one after the other, with what the window and the copy are like at each of them. One command makes a
//! mask; a hand turns to the Colour page, clicks the clip, opens the tab, presses, drags, sets. What leads to a control (page, clip, node, tab) is found by itself; what is done in
//! several goes is in `lessons.tsv`, one line for a kind of call.
use super::changes::{self, Change, What};
use super::hands;
use super::plan::{self, Plan, To};
use crate::desk;
use crate::layout::PanelId;
use crate::objects::*;
use crate::params::Table;
use crate::session::Page;
use pn_base::{Id, Time};
use pn_commands::replay::{Fate, Step};
use pn_model::{Grade, Project, ProjectRef, Window, WindowType};
use serde_json::Value;
use std::sync::{Arc, OnceLock};

/// One thing that a hand does.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Page(Page),
    Choose(Obj),
    /// A tab of the colour desk.
    Tab(usize),
    /// A tab of the column of the Photo page.
    PhotoTab(&'static str),
    /// A look is put on, by its address.
    Look(String),
    /// The keyframe button of a parameter.
    Key(Change),
    /// The playhead is put there.
    Playhead(Time),
    /// A button that opens a menu, by the end of its path.
    Open(&'static str),
    /// An item of the menu that is open: a command, or the word that the menu has for it.
    Item(&'static str),
    /// What runs the command: its button, its key, the menu.
    Press(Option<&'static str>),
    /// Something that has no command, by the end of its path.
    At(&'static str),
    /// Words are typed there.
    Type(&'static str, String, Option<Change>),
    Set(Change),
    /// A shape in the viewer is dragged to its place, or to its size.
    Drag(Change),
    /// A clip is dragged to its place, or by its edge.
    Carry(Id),
    Edge(Id),
    /// By its edge, at the strip with its name: what comes later follows.
    Ripple(Id),
    /// A place in the picture is pressed (0..1 of it).
    Spot([f32; 2]),
    /// A brush goes along there.
    Stroke(Vec<[f32; 2]>),
    /// A shape is drawn from here to there.
    Draw(Vec<[f32; 2]>),
    /// The points of a shape are dragged until it is like this.
    Outline(Vec<[f32; 2]>),
    /// What the call did is shown at once, or said.
    Whole,
}
/// What the window is like.
#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub page: Page,
    pub panel: Option<PanelId>,
    pub select: Vec<Obj>,
    pub at: Option<Time>,
    /// The tabs of the colour desk, of its left and of its right bay.
    pub tabs: (usize, usize),
    /// The tab of the column of the Photo page.
    pub photo: &'static str,
    /// The button whose menu is open.
    pub menu: Option<&'static str>,
}
#[derive(Clone, Debug)]
pub struct Move {
    /// The step of the run that it is a part of.
    pub step: usize,
    pub act: Act,
    /// It only leads somewhere: nothing of the project changes.
    pub leads: bool,
    /// By hand it would come out otherwise: nobody is told to do it.
    pub told: bool,
    /// It could not be tried out: it can come out a little different.
    pub rough: bool,
    /// Where it is done, the best first.
    pub to: Vec<To>,
    pub scene: Scene,
    pub states: Option<(ProjectRef, ProjectRef)>,
    /// With it the step is done.
    pub last: bool,
}

// ------------------------------------------------------------------ the table
/// tool, operation, when (arguments that it has, "shape=linear point"), what is done, " > " between them. The first line that fits is taken.
pub const TABLE: &str = include_str!("lessons.tsv");
/// One thing in a line of the table.
#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Page(Page),
    Clip,
    Node,
    /// The shape that is meant, in the list of the tab Windows.
    Shape,
    Tab(usize),
    PhotoTab(&'static str),
    Look,
    Key,
    Playhead,
    Open(&'static str),
    Item(&'static str),
    Press(&'static str),
    At(&'static str),
    /// Types what the argument says, or the value has.
    Type(&'static str, &'static str),
    /// Values, by their names; none: all that are left.
    Set(Vec<&'static str>),
    Drag(&'static str),
    Carry,
    Edge,
    Ripple,
    Spot(&'static str),
    Stroke(&'static str),
    Draw(&'static str),
    Outline,
}
impl Tok {
    fn parse(s: &'static str) -> Option<Tok> {
        let (word, rest) = s.trim().split_once(' ').unwrap_or((s.trim(), ""));
        let rest = rest.trim();
        let must = |t: Tok| (!rest.is_empty()).then_some(t);
        match word {
            "page" => Page::parse(rest).map(Tok::Page),
            "clip" => Some(Tok::Clip),
            "node" => Some(Tok::Node),
            "shape" => Some(Tok::Shape),
            "tab" => desk::tab_named(rest).map(Tok::Tab),
            "column" => PHOTO_TABS.into_iter().find(|t| t.strip_prefix("photo.") == Some(rest)).map(Tok::PhotoTab),
            "look" => Some(Tok::Look),
            "keyframe" => Some(Tok::Key),
            "playhead" => Some(Tok::Playhead),
            "open" => must(Tok::Open(rest)),
            "item" => must(Tok::Item(rest)),
            "press" => must(Tok::Press(rest)),
            "at" => must(Tok::At(rest)),
            "type" => rest.split_once(' ').map(|(p, a)| Tok::Type(p, a)),
            "set" => Some(Tok::Set(rest.split(',').map(str::trim).filter(|s| !s.is_empty()).collect())),
            "drag" => must(Tok::Drag(rest)),
            "carry" => Some(Tok::Carry),
            "edge" => Some(Tok::Edge),
            "ripple" => Some(Tok::Ripple),
            "spot" => must(Tok::Spot(rest)),
            "stroke" => must(Tok::Stroke(rest)),
            "draw" => must(Tok::Draw(rest)),
            "outline" => Some(Tok::Outline),
            _ => None,
        }
    }
    /// A hand does something with it.
    fn does(&self) -> bool {
        !matches!(self, Tok::Page(_) | Tok::Clip | Tok::Node | Tok::Shape | Tok::Tab(_) | Tok::PhotoTab(_) | Tok::Playhead | Tok::Open(_))
    }
    /// It is about values that it names.
    fn values(&self) -> bool {
        matches!(self, Tok::Set(_) | Tok::Drag(_) | Tok::Type(..) | Tok::Outline)
    }
}
#[derive(Debug)]
pub struct Row {
    pub tool: &'static str,
    pub op: &'static str,
    /// `album`, `film`, "key=value", "key" (given), "!key" (not given).
    pub when: Vec<&'static str>,
    pub toks: Vec<Tok>,
    pub line: &'static str,
}
impl Row {
    fn parse(l: &'static str) -> Option<Row> {
        let mut c = l.split('\t');
        let (tool, op, when, what) = (c.next()?, c.next()?, c.next()?, c.next()?);
        let toks: Option<Vec<Tok>> = what.split(" > ").map(Tok::parse).collect();
        Some(Row { tool, op, when: when.split_whitespace().collect(), toks: toks?, line: l })
    }
    fn fits(&self, tool: &str, op: &str, a: &Value, album: bool) -> bool {
        self.tool == tool
            && self.op == op
            && self.when.iter().all(|w| match (*w, w.split_once('=')) {
                ("album", _) => album,
                ("film", _) => !album,
                (_, Some((k, v))) => a[k].as_str() == Some(v) || a[k].to_string() == v,
                (w, _) => match w.strip_prefix('!') {
                    Some(k) => a[k].is_null(),
                    None => !a[w].is_null(),
                },
            })
    }
}
/// The lines of the table; those that are no line are told by the guard (`bad_lines`).
pub fn rows() -> &'static [Row] {
    static ROWS: OnceLock<Vec<Row>> = OnceLock::new();
    ROWS.get_or_init(|| lines().filter_map(Row::parse).collect())
}
fn lines() -> impl Iterator<Item = &'static str> {
    TABLE.lines().filter(|l| !l.is_empty() && !l.starts_with('#'))
}
pub fn bad_lines() -> Vec<&'static str> {
    lines().filter(|l| Row::parse(l).is_none()).collect()
}

// ------------------------------------------------------------------ states between two states
fn grade_mut(p: &mut Project, owner: Id) -> Option<&mut Grade> {
    let sid = p.active()?.id;
    let g = if sid == owner { &mut p.seq_mut(sid).ok()?.grade } else { &mut p.clip_mut(sid, owner).ok()?.grade };
    g.as_mut().map(Arc::make_mut)
}
pub(super) fn grade_of(p: &Project, owner: Id) -> Option<&Arc<Grade>> {
    let q = p.active()?;
    if q.id == owner { q.grade.as_ref() } else { q.clip(owner)?.grade.as_ref() }
}
pub(super) fn window_of<'a>(p: &'a Project, o: &Obj) -> Option<&'a Window> {
    let Obj::Window(owner, n, w) = o else { return None };
    grade_of(p, *owner)?.nodes.iter().find(|x| x.id == *n)?.windows.iter().find(|x| x.id == *w)
}
/// A change is taken back, to what it was before or to what something new begins with. None: it cannot be taken back alone.
fn take_back(p: &mut Project, before: &Project, c: &Change) -> Option<()> {
    let sid = p.active()?.id;
    match (&c.obj, &c.what) {
        (Obj::Node(owner, n), What::Value(id)) => {
            let old = grade_of(before, *owner).and_then(|g| g.nodes.iter().find(|x| x.id == *n)).cloned();
            let x = grade_mut(p, *owner)?.nodes.iter_mut().find(|x| x.id == *n)?;
            match (id.as_str(), old) {
                ("lut", o) => x.lut = o.map(|o| o.lut).unwrap_or_default(),
                (id, o) if id.starts_with("curves.") => x.curves = o.map(|o| o.curves).unwrap_or_default(),
                (id, Some(o)) if o.params.find(id).is_some() => x.params.take(id, &o.params),
                (id, _) => x.params.reset(id),
            }
        }
        (Obj::Window(owner, n, w), What::Value(id)) => {
            let old = window_of(before, &c.obj).cloned();
            let x = grade_mut(p, *owner)?.nodes.iter_mut().find(|x| x.id == *n)?.windows.iter_mut().find(|x| x.id == *w)?;
            match (id.as_str(), old) {
                ("points", Some(o)) => x.points = o.points,
                ("points", None) => x.points = pn_commands::tools::color::window_points(x.kind),
                (id, Some(o)) if o.params.find(id).is_some() => x.params.take(id, &o.params),
                (id, _) => x.params.reset(id),
            }
        }
        (Obj::Window(owner, n, w), What::Added) => {
            grade_mut(p, *owner)?.nodes.iter_mut().find(|x| x.id == *n)?.windows.retain(|x| x.id != *w);
            p.next_id = before.next_id
        }
        // (how nodes are connected is of the graph as a whole)
        (Obj::Node(owner, _), What::Added) => {
            let g = grade_of(before, *owner).cloned();
            if sid == *owner { p.seq_mut(sid).ok()?.grade = g } else { p.clip_mut(sid, *owner).ok()?.grade = g }
            p.next_id = before.next_id
        }
        (Obj::Clip(i), What::Value(id)) => {
            let old = before.active()?.clip(*i).map(|c| (**c).clone());
            let x = p.clip_mut(sid, *i).ok()?;
            let from = old.as_ref().map(|o| match c.table {
                Table::Audio => &o.audio,
                Table::Content => &o.gen_params,
                _ => &o.video,
            });
            let to = match c.table {
                Table::Main => &mut x.video,
                Table::Audio => &mut x.audio,
                Table::Content => &mut x.gen_params,
                _ => return None,
            };
            match from {
                Some(f) if f.find(id).is_some() => to.take(id, f),
                _ => to.reset(id),
            }
        }
        _ => return None,
    }
    Some(())
}
/// `after` without these changes.
fn without(before: &ProjectRef, after: &ProjectRef, left: &[Change]) -> Option<ProjectRef> {
    if left.is_empty() {
        return Some(after.clone());
    }
    let mut p = (**after).clone();
    for c in left {
        take_back(&mut p, before, c)?
    }
    Some(Arc::new(p))
}

// ------------------------------------------------------------------ what a hand would come to
/// What came of doing it, on the copy.
pub enum Tried {
    Came(ProjectRef),
    /// It does nothing there.
    Nothing,
    /// It cannot be done there: it finds something in the picture, asks, or a hand draws it.
    Cannot,
}
pub type Hand<'a> = &'a mut dyn FnMut(&Move) -> Tried;
/// **A lesson never tells somebody to do what would spoil their film.** Two classes (`hands.tsv`). What removes, cuts, moves, trims, replaces, overwrites or reaches more than one thing is
/// taught only where all of it was done on the copy before and came to what the agent left. What only adds or sets something of one thing is tried out where that is possible, and not
/// taught where it comes out otherwise; where it is not possible it is taught by its place, and the card says that it can come out a little different.
///
/// These commands can be tried out: they ask nothing, open nothing, find nothing and leave the clipboard alone.
pub fn can_be_tried(id: &str) -> bool {
    const ALL: [&str; 8] = ["cut.", "gap.", "channels.", "crop.r", "flag.", "node.add", "object.nudge", "object.remove"];
    const ONE: [&str; 20] = [
        "trim.head", "trim.tail", "object.duplicate", "object.enable", "clip.reverse", "clip.freeze", "clip.link", "clip.swap", "clip.swapPrevious", "clip.flipH", "clip.flipV", "node.extract", "node.swap", "window.circle",
        "window.rectangle", "window.polygon", "window.curve", "window.gradient", "window.convert", "track.add",
    ];
    ALL.iter().any(|p| id.starts_with(p)) || ONE.contains(&id)
}
/// These reach further than one thing, or take the place of something: nobody is told to press one that was not tried out, whatever the operation was.
pub fn reaches_far(id: &str) -> bool {
    const ALL: [&str; 22] = [
        "place.", "macro.", "object.", "transcript.", "gap.", "cut.", "range.", "trim.", "tracks.", "project.", "timeline.", "subtitle.p", "subtitle.s", "subtitle.m", "subtitle.f", "media.", "job.", "grade.ripple", "grade.from", "photo.", "cache.", "clip.remove",
    ];
    const WORD: [&str; 8] = ["All", "all", "eplace", "emove", "elete", "lear", "pasteOnto", "reset"];
    (ALL.iter().any(|p| id.starts_with(p)) || WORD.iter().any(|w| id.contains(w))) && id != "subtitle.fromSpeech"
}
fn plain_grade(g: &Arc<Grade>) -> Arc<Grade> {
    let mut g = (**g).clone();
    let at: std::collections::HashMap<Id, Id> = g.nodes.iter().enumerate().map(|(i, n)| (n.id, i as Id + 1)).collect();
    let to = |id: &mut Id| *id = at.get(id).copied().unwrap_or(*id);
    to(&mut g.output);
    for n in &mut g.nodes {
        to(&mut n.id);
        n.inputs.iter_mut().for_each(|i| to(i));
        // (what it is called and where it stands in the graph)
        n.label = String::new();
        n.pos = Default::default();
        n.windows.iter_mut().for_each(|w| {
            w.id = 0;
            w.name = String::new()
        })
    }
    Arc::new(g)
}
/// A timeline without the numbers of its parts.
fn plain(q: &pn_model::Sequence) -> pn_model::Sequence {
    let mut q = q.clone();
    let mut links: std::collections::HashMap<Id, Id> = [(0, 0)].into();
    for t in q.video.iter_mut().chain(&mut q.audio).chain(&mut q.subs) {
        let mut x = (**t).clone();
        x.clips = x
            .clips
            .iter()
            .map(|c| {
                let mut c = (**c).clone();
                let n = links.len() as Id;
                c.link = *links.entry(c.link).or_insert(n);
                (c.id, c.off_with) = (0, 0);
                c.fx.iter_mut().chain(&mut c.afx).for_each(|f| f.id = 0);
                c.grade = c.grade.as_ref().map(plain_grade);
                Arc::new(c)
            })
            .collect();
        x.afx.iter_mut().for_each(|f| f.id = 0);
        *t = Arc::new(x)
    }
    q.markers.iter_mut().for_each(|m| m.id = 0);
    q.fx.iter_mut().chain(&mut q.master_fx).for_each(|f| f.id = 0);
    q.grade = q.grade.as_ref().map(plain_grade);
    q
}
/// Two projects that look and sound the same: whatever numbers their parts have, what nodes and masks are called, and who it was (an agent's work is marked as such).
pub fn alike(a: &Project, b: &Project) -> bool {
    let strip = |p: &Project| {
        let mut p = pn_model::by_ai::without(p);
        p.next_id = 0;
        p.sequences.values_mut().for_each(|q| *q = Arc::new(plain(q)));
        p
    };
    strip(a) == strip(b)
}
/// It was done, and came to what it says, or to something else. None: it cannot be tried out.
fn tried(m: &Move, hand: Hand) -> Option<bool> {
    let after = &m.states.as_ref()?.1;
    match m.act {
        _ if m.leads => Some(true),
        Act::Whole | Act::Press(None) => None,
        _ => match hand(m) {
            Tried::Came(p) => Some(alike(&p, after)),
            Tried::Nothing => Some(false),
            Tried::Cannot => None,
        },
    }
}
fn works(m: &Move, hand: Hand) -> bool {
    tried(m, hand) == Some(true)
}
/// The step only added or set something of one thing: nothing was removed or moved, and nothing else has changed.
fn only_adds(step: &Step, l: &[Change], before: &Project) -> bool {
    let q = before.active();
    let of = |c: &Change| match (&c.obj, &c.what) {
        // (both sides of one cut)
        (Obj::Transition(i, e), _) => format!("cut {:?}", q.and_then(|q| q.clip(*i)).map(|c| if *e == Edge::Head { c.start } else { c.end() })),
        // (what is new is one thing with what else is)
        (_, What::Added) if !matches!(c.obj, Obj::Node(..) | Obj::Window(..) | Obj::Fx(..)) => "new".to_string(),
        (Obj::Clip(i) | Obj::Node(i, _) | Obj::Window(i, ..) | Obj::Fx(i, _), _) if *i != 0 => match q.and_then(|q| q.clip(*i)).map(|c| c.link) {
            Some(n) if n != 0 => format!("link {n}"),
            _ => format!("clip {i}"),
        },
        (o, _) => format!("{o:?}"),
    };
    let about: std::collections::BTreeSet<String> = l.iter().map(of).collect();
    hands::adds(&step.tool, &step.op) && about.len() <= 1 && !l.iter().any(|c| matches!(c.what, What::Removed | What::Moved))
}
// ------------------------------------------------------------------ making it
struct Maker<'a> {
    out: Vec<Move>,
    now: Scene,
    step: usize,
    before: &'a ProjectRef,
    after: &'a ProjectRef,
}
impl Maker<'_> {
    /// Something that is done, and comes to this.
    fn comes_to(&mut self, act: Act, to: Vec<To>, then: ProjectRef) {
        let p = self.stands();
        self.out.push(Move { step: self.step, act, leads: false, told: false, rough: false, to, scene: self.now.clone(), states: Some((p, then)), last: false })
    }
    fn stands(&self) -> ProjectRef {
        self.out.last().filter(|m| m.step == self.step).and_then(|m| m.states.as_ref()).map_or(self.before, |s| &s.1).clone()
    }
    /// Something that only leads somewhere.
    fn lead(&mut self, act: Act, to: Vec<To>) {
        let p = self.stands();
        self.out.push(Move { step: self.step, act, leads: true, told: false, rough: false, to, scene: self.now.clone(), states: Some((p.clone(), p)), last: false })
    }
    /// Something that is done: afterwards all is there but `left`.
    fn done(&mut self, act: Act, to: Vec<To>, left: &[Change]) {
        let p = self.stands();
        let then = without(self.before, self.after, left).unwrap_or_else(|| self.after.clone());
        self.out.push(Move { step: self.step, act, leads: false, told: false, rough: false, to, scene: self.now.clone(), states: Some((p, then)), last: false })
    }
    fn page(&mut self, page: Page) {
        if self.now.page != page {
            self.now.panel = None;
            self.lead(Act::Page(page), vec![To::Command(PAGES[page as usize])]);
            self.now.page = page
        }
    }
    /// The clip, the node and what else is worked on.
    fn choose(&mut self, want: &[Obj]) {
        let q = self.before.active().cloned();
        for o in want.iter().filter(|o| matches!(o, Obj::Clip(_) | Obj::Node(..) | Obj::Track(_))) {
            // (what is chosen of a node is in the node)
            let inside = |x: &Obj| matches!((x, o), (Obj::Window(a, b, _), Obj::Node(c, d)) if (a, b) == (c, d)) || matches!((x, o), (Obj::Node(a, _) | Obj::Window(a, ..) | Obj::Fx(a, _), Obj::Clip(c)) if a == c);
            if self.now.select.iter().any(|x| x == o || inside(x)) || !plan::there(self.before, o) {
                continue;
            }
            // (of a grade with one node that is the one; of a photo the mask is chosen with it)
            let alone = match o {
                Obj::Node(c, n) if self.now.page == Page::Photo => grade_of(self.before, *c).and_then(|g| g.nodes.iter().find(|x| x.id == *n)).is_none_or(|n| !pn_commands::tools::photo_parts::is_mask(n)),
                Obj::Node(c, _) => grade_of(self.before, *c).is_none_or(|g| g.nodes.len() < 2),
                _ => false,
            };
            self.now.panel = Some(match (o, self.now.page) {
                (Obj::Node(..), Page::Photo) => PanelId::Inspector,
                (Obj::Node(..), _) => PanelId::Nodes,
                (_, Page::Color | Page::Photo) => PanelId::Shots,
                _ => PanelId::Timeline,
            });
            if !alone {
                let chip = match o {
                    Obj::Node(_, n) if self.now.page == Page::Photo => Some(To::Path(format!("parts/part.{n}"))),
                    _ => None,
                };
                self.lead(Act::Choose(o.clone()), vec![chip.unwrap_or_else(|| To::Addr(changes::object(q.as_deref(), o)))])
            }
            match o {
                Obj::Node(..) => self.now.select.push(o.clone()),
                o => self.now.select = vec![o.clone()],
            }
        }
        self.now.select = want.to_vec()
    }
    fn tab(&mut self, n: Option<usize>) {
        let Some(n) = n.filter(|_| self.now.page == Page::Color) else { return };
        let left = n < desk::LEFT;
        if (if left { self.now.tabs.0 } else { self.now.tabs.1 }) == n {
            return;
        }
        self.now.panel = Some(PanelId::Inspector);
        self.lead(Act::Tab(n), vec![To::Path(format!("{}/tabs/{}", if left { "inspector" } else { "secondary" }, desk::tab_key(n)))]);
        if left { self.now.tabs.0 = n } else { self.now.tabs.1 = n }
    }
    fn photo_tab(&mut self, t: Option<&'static str>) {
        if let Some(t) = t.filter(|t| self.now.page == Page::Photo && self.now.photo != *t) {
            self.now.panel = Some(PanelId::Inspector);
            self.lead(Act::PhotoTab(t), vec![To::Path(format!("photo.tabs/{t}"))]);
            self.now.photo = t
        }
    }
    fn set(&mut self, c: &Change, left: &[Change]) {
        let q = self.after.active().cloned();
        let (page, panel) = plan::home(c, q.as_deref());
        self.page(page);
        self.choose(&plan::shown_by(&c.obj));
        self.tab(tab_of(c));
        self.photo_tab(photo_tab(c));
        self.now.panel = Some(panel);
        self.done(Act::Set(c.clone()), vec![To::Addr(c.addr(q.as_deref())), To::Addr(changes::object(q.as_deref(), &c.obj))], left)
    }
}
pub const PHOTO_TABS: [&str; 6] = ["photo.light", "photo.colour", "photo.detail", "photo.frame", "photo.repair", "photo.info"];
/// The parts of a photo that a mask can be of, as the menu has them.
const PARTS: [&str; 19] = ["sky", "subject", "background", "people", "person", "near", "face_skin", "skin", "eyes", "brows", "lips", "teeth", "hair", "clothes", "brush", "linear", "radial", "color", "light"];
/// The tab of the Photo page that has the control.
fn photo_tab(c: &Change) -> Option<&'static str> {
    let What::Value(id) = &c.what else { return None };
    Some(match &c.obj {
        Obj::Clip(_) => "photo.frame",
        Obj::Fx(..) => "photo.detail",
        Obj::Window(..) => return None,
        _ if crate::photo_light::LIGHT.contains(&id.as_str()) || id.starts_with("curves.") || id.starts_with("softclip") => "photo.light",
        _ if crate::photo_detail::NOISE.contains(&id.as_str()) || crate::photo_detail::PART.contains(&id.as_str()) || crate::photo_detail::PART_FX.contains(&id.as_str()) => "photo.detail",
        _ => "photo.colour",
    })
}
const PAGES: [&str; 6] = ["page.media", "page.edit", "page.color", "page.audio", "page.deliver", "page.photo"];
fn tab_of(c: &Change) -> Option<usize> {
    match (&c.obj, &c.what) {
        (Obj::Window(..), _) => desk::tab_named("windows"),
        (Obj::Node(..), What::Value(id)) => match id.strip_prefix("curves.") {
            Some("y" | "r" | "g" | "b") => desk::tab_named("curves"),
            Some(_) => desk::tab_named("hue"),
            None => desk::tab_for(id),
        },
        _ => None,
    }
}
/// So many values are set one after the other; the rest comes with the last.
const VALUES: usize = 5;
/// What the values of something new are, each as a change: they are set one after the other as well.
fn of_new(p: &Project, l: &[Change]) -> Vec<Change> {
    let mut v = vec![];
    for c in l.iter().filter(|c| c.what == What::Added) {
        if let Some(w) = window_of(p, &c.obj) {
            let mut ids: Vec<String> = w.params.iter().map(|x| x.id.to_string()).filter(|id| !w.params.is_default(id)).collect();
            if !w.points.is_empty() && w.points != pn_commands::tools::color::window_points(w.kind) {
                ids.push("points".into())
            }
            let order = ["points", "center", "size", "rotation", "softness", "opacity"];
            ids.sort_by_key(|id| order.iter().position(|o| o == id).unwrap_or(9));
            v.extend(ids.into_iter().map(|id| Change { obj: c.obj.clone(), table: Table::Main, what: What::Value(id), sound: false }))
        }
        if let (Obj::Clip(i), Some(q)) = (&c.obj, p.active())
            && let Some(k) = q.clip(*i).filter(|k| k.kind == pn_model::ClipKind::Title)
        {
            let ids = k.gen_params.iter().map(|x| x.id.to_string()).filter(|id| !k.gen_params.is_default(id));
            v.extend(ids.map(|id| Change { obj: c.obj.clone(), table: Table::Content, what: What::Value(id), sound: false }))
        }
    }
    v
}
fn named(c: &Change, id: &str) -> bool {
    matches!(&c.what, What::Value(x) if x == id)
}
fn point(v: &Value) -> Option<[f32; 2]> {
    let p = v.as_array()?;
    match p.first()? {
        Value::Array(_) => point(&p[0]),
        _ => Some([p[0].as_f64()? as f32, p.get(1)?.as_f64()? as f32]),
    }
}
fn points(v: &Value) -> Vec<[f32; 2]> {
    v.as_array().into_iter().flatten().filter_map(|p| point(p).or_else(|| point(&p["p"]))).collect()
}
/// What is meant: the clip, and the node of its grade.
fn meant(m: &Maker, step: &Step, l: &[Change]) -> (Option<Id>, Option<(Id, Id)>) {
    let node = l.iter().find_map(|c| match &c.obj {
        Obj::Node(a, b) | Obj::Window(a, b, _) => Some((*a, *b)),
        _ => None,
    });
    let of = |v: &Value| v.as_str().and_then(|s| owner_of(s.split('.').next().unwrap_or(s)));
    let said = ["clip", "target", "node"].iter().find_map(|k| of(&step.args[*k])).or_else(|| ["clips", "targets", "ids"].iter().find_map(|k| of(&step.args[*k][0])));
    let node = node.or(match said {
        Some(Obj::Node(a, b)) => Some((a, b)),
        _ => None,
    });
    // (what was removed, before what only moved up)
    let clip = l.iter().filter(|c| c.what == What::Removed).chain(l).find_map(|c| match &c.obj {
        Obj::Clip(a) | Obj::Transition(a, _) | Obj::Fx(a, _) if m.before.active().is_some_and(|q| q.clip(*a).is_some()) => Some(*a),
        _ => None,
    });
    let clip = node.map(|n| n.0).or(clip).or(match said {
        Some(Obj::Clip(a)) => Some(a),
        _ => None,
    });
    (clip.filter(|c| m.before.active().is_some_and(|q| q.clip(*c).is_some())), node)
}
/// A line of the table as what a hand does. None: it does not fit what happened.
fn follow(m: &mut Maker, step: &Step, plan: &Plan, row: &Row) -> Option<()> {
    let l = &plan.changes;
    let (clip, node) = meant(m, step, l);
    // the values, and who sets which of them
    let mut free: Vec<Change> = of_new(m.after, l);
    free.extend(l.iter().filter(|c| matches!(c.what, What::Value(_))).cloned());
    let mut takes: Vec<Vec<Change>> = vec![vec![]; row.toks.len()];
    for (i, t) in row.toks.iter().enumerate() {
        let mut take = |f: &dyn Fn(&Change) -> bool| {
            let (a, b): (Vec<_>, Vec<_>) = std::mem::take(&mut free).into_iter().partition(|c| f(c));
            free = b;
            a
        };
        takes[i] = match t {
            Tok::Drag(id) => take(&|c| named(c, id)),
            Tok::Outline => take(&|c| named(c, "points")),
            Tok::Type(_, id) => take(&|c| named(c, id)),
            Tok::Set(ids) if !ids.is_empty() => take(&|c| ids.iter().any(|id| named(c, id))),
            _ => vec![],
        }
    }
    // (what was asked for by name is set by hand; what else something new has, it has by itself)
    if let Some(i) = row.toks.iter().rposition(|t| matches!(t, Tok::Set(v) if v.is_empty())) {
        let said = step.args["values"].as_object();
        let new = |c: &Change| l.iter().any(|x| x.what == What::Added && x.obj == c.obj);
        takes[i] = std::mem::take(&mut free)
            .into_iter()
            .filter(|c| match (&c.what, said) {
                (What::Value(id), Some(v)) => v.contains_key(id.as_str()),
                _ => !new(c),
            })
            .collect()
    }
    // what it came to is there with the last that is pressed; what is set behind that is not yet
    // (words that are no value are what is done)
    let makes = row.toks.iter().zip(&takes).rposition(|(t, v)| t.does() && (!t.values() || matches!(t, Tok::Type(_, k) if v.is_empty() && step.args[*k].is_string())));
    let values = takes.iter().flatten().count();
    let later = |i: usize, k: usize| -> Vec<Change> { takes[i].iter().skip(k).chain(takes[i + 1..].iter().flatten()).cloned().collect() };
    // (where something cannot be taken back alone, all of it comes at once)
    let splits = values == 0 || without(m.before, m.after, &takes.concat()).is_some();
    let left = |i: usize, k: usize| if splits { later(i, k) } else { vec![] };
    if makes.is_none() && values == 0 {
        return None;
    }
    let q = m.after.active().cloned();
    let pic = |m: &mut Maker| m.now.panel = Some(PanelId::Viewer);
    for (i, t) in row.toks.iter().enumerate() {
        let one = |m: &mut Maker, act: Act, to: Vec<To>| {
            if makes == Some(i) {
                let l = left(i, 0);
                m.done(act, to, &l)
            } else {
                m.lead(act, to)
            }
        };
        match t {
            Tok::Page(p) => m.page(*p),
            Tok::Clip => m.choose(&[Obj::Clip(clip?)]),
            Tok::Node => {
                let (a, b) = node?;
                let o = [Obj::Clip(a), Obj::Node(a, b)];
                // (one that the call made itself is not there to be chosen)
                let has = m.now.select.iter().any(|x| matches!(x, Obj::Window(c, d, _) if (*c, *d) == (a, b)));
                if has {
                    // (what is chosen in it stays chosen)
                } else if plan::there(m.before, &o[1]) {
                    m.choose(&o)
                } else {
                    m.choose(&o[..1])
                }
            }
            Tok::Shape => {
                let said = step.args["target"].as_str().and_then(owner_of);
                let id = match (l.iter().find_map(|c| if let Obj::Window(_, _, w) = c.obj { Some(w) } else { None }), said) {
                    (Some(w), _) | (None, Some(Obj::Window(_, _, w))) => w,
                    _ => return None,
                };
                let (a, b) = node?;
                let o = Obj::Window(a, b, id);
                if !m.now.select.contains(&o) {
                    m.tab(desk::tab_named("windows"));
                    m.now.panel = Some(PanelId::Inspector);
                    let at = grade_of(m.before, a).and_then(|g| g.nodes.iter().find(|x| x.id == b)).and_then(|x| x.windows.iter().position(|w| w.id == id))?;
                    m.lead(Act::Choose(o.clone()), vec![To::Path(format!("windows/list/rows/{at}/row.{at}")), To::Addr(o.addr(None))]);
                    m.now.select = vec![Obj::Clip(a), o]
                }
            }
            Tok::Tab(n) => m.tab(Some(*n)),
            Tok::PhotoTab(t) => m.photo_tab(Some(t)),
            Tok::Look => {
                let lut = l.iter().find_map(|c| match &c.obj {
                    Obj::Node(a, b) => grade_of(m.after, *a)?.nodes.iter().find(|x| x.id == *b).map(|x| x.lut.clone()).filter(|x| !x.is_empty()),
                    _ => None,
                })?;
                m.now.panel = Some(PanelId::Inspector);
                let a = format!("lut:{lut}");
                one(m, Act::Look(a.clone()), vec![To::Addr(a), To::Path("looks/looks/list".into())])
            }
            Tok::Playhead => {
                if let Some(t) = m.now.at.take() {
                    m.now.panel = Some(PanelId::Timeline);
                    m.lead(Act::Playhead(t), vec![To::Time(t)]);
                    m.now.at = Some(t)
                }
            }
            Tok::Key => {
                let c = l.iter().find(|c| matches!(c.what, What::Value(_)))?;
                let What::Value(id) = &c.what else { return None };
                m.now.panel = Some(PanelId::Inspector);
                one(m, Act::Key(c.clone()), vec![To::Path(format!("{id}/key"))])
            }
            Tok::Open(b) => {
                m.now.panel = None;
                m.lead(Act::Open(b), vec![To::Path((*b).into())]);
                m.now.menu = Some(b)
            }
            Tok::Item(id) => {
                let b = m.now.menu?;
                let id = match id.strip_prefix('@') {
                    Some(k) => PARTS.iter().find(|p| step.args[k].as_str() == Some(**p))?,
                    None => id,
                };
                one(m, Act::Item(id), vec![To::Item(id), To::Path(b.into())]);
                m.now.menu = None
            }
            Tok::Press(id) => {
                let cmd = crate::registry::CMDS.iter().find(|c| c.id == *id)?.id;
                let mut to = vec![To::Command(cmd)];
                to.extend(clip.filter(|_| m.now.page != Page::Deliver).map(|c| To::Addr(changes::object(q.as_deref(), &Obj::Clip(c)))));
                one(m, Act::Press(Some(cmd)), to)
            }
            Tok::At(p) => one(m, Act::At(p), vec![To::Path((*p).into())]),
            Tok::Spot(k) => {
                let p = point(&step.args[*k])?;
                pic(m);
                one(m, Act::Spot(p), vec![To::Spot(p)])
            }
            Tok::Stroke(k) | Tok::Draw(k) => {
                let v = points(&step.args[*k]);
                let first = *v.first()?;
                pic(m);
                one(m, if matches!(t, Tok::Stroke(_)) { Act::Stroke(v) } else { Act::Draw(v) }, vec![To::Spot(first)])
            }
            Tok::Carry | Tok::Edge | Tok::Ripple => {
                let c = clip?;
                m.now.panel = Some(PanelId::Timeline);
                let act = match t {
                    Tok::Carry => Act::Carry(c),
                    Tok::Edge => Act::Edge(c),
                    _ => Act::Ripple(c),
                };
                one(m, act, vec![To::Addr(changes::object(q.as_deref(), &Obj::Clip(c)))])
            }
            Tok::Type(path, id) => {
                if let Some(c) = takes[i].first() {
                    let text = match &c.obj {
                        Obj::Clip(k) => q.as_ref()?.clip(*k)?.gen_params.text(id).to_string(),
                        _ => String::new(),
                    };
                    let l = left(i, 1);
                    m.now.panel = Some(PanelId::Inspector);
                    m.done(Act::Type(path, text, Some(c.clone())), vec![To::Path((*path).into()), To::Addr(c.addr(q.as_deref()))], &l)
                } else if let Some(s) = step.args[*id].as_str() {
                    one(m, Act::Type(path, s.into(), None), vec![To::Path((*path).into())])
                }
            }
            Tok::Outline => {
                if let Some(c) = takes[i].first() {
                    let v = outline(window_of(m.after, &c.obj)?);
                    pic(m);
                    let l = left(i, 1);
                    m.done(Act::Outline(v), vec![To::Path("viewer/program".into())], &l)
                }
            }
            Tok::Drag(_) => {
                if let Some(c) = takes[i].first() {
                    let l = left(i, 1);
                    // (a shape that is a circle or a box is dragged as a whole)
                    if window_of(m.after, &c.obj).is_some_and(|w| matches!(w.kind, WindowType::Circle | WindowType::Linear)) {
                        pic(m);
                        m.done(Act::Drag(c.clone()), vec![To::Addr(c.obj.addr(None))], &l)
                    } else {
                        m.set(c, &l)
                    }
                }
            }
            Tok::Set(_) => {
                for (k, c) in takes[i].iter().take(VALUES).enumerate() {
                    let end = k + 1 == takes[i].len().min(VALUES);
                    let l = if end { left(i, takes[i].len()) } else { left(i, k + 1) };
                    m.set(c, &l)
                }
            }
        }
        if makes == Some(i) {
            chosen(m, l)
        }
    }
    m.out.iter().any(|x| x.step == m.step).then_some(())
}
/// What was made is what is chosen then.
fn chosen(m: &mut Maker, l: &[Change]) {
    let made = l.iter().rev().filter(|c| c.what == What::Added).find_map(|c| match &c.obj {
        o @ Obj::Window(a, ..) => Some(vec![Obj::Clip(*a), o.clone()]),
        o @ Obj::Node(a, _) => Some(vec![Obj::Clip(*a), o.clone()]),
        o @ Obj::Clip(i) if m.after.active().and_then(|q| q.clip(*i)).is_some_and(|k| k.kind == pn_model::ClipKind::Title) => Some(vec![o.clone()]),
        _ => None,
    });
    // (of a photo the mask that its part is in)
    let made = match made {
        Some(v) if m.now.page == Page::Photo => Some(v.into_iter().map(|o| if let Obj::Window(a, b, _) = o { Obj::Node(a, b) } else { o }).collect()),
        v => v,
    };
    if let Some(v) = made {
        m.now.select = v
    }
}
/// The points of a shape that a line goes through.
fn outline(w: &Window) -> Vec<[f32; 2]> {
    match w.kind {
        WindowType::Bezier => w.points.chunks(3).filter_map(|c| c.get(1).copied()).collect(),
        _ => w.points.clone(),
    }
}
/// The calls that a hand does in several goes. None: it is done in one.
fn recipe(m: &mut Maker, step: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let (n, now) = (m.out.len(), m.now.clone());
    if !step.pressed && matches!((step.tool.as_str(), step.op.as_str()), ("edit", "delete" | "ripple_delete" | "lift" | "extract")) {
        if cut_out(m, hand).is_some() {
            return Some(());
        }
        m.out.truncate(n);
        m.now = now
    }
    let adds = only_adds(step, &plan.changes, m.before);
    let album = m.before.active().is_some_and(|q| q.album);
    let (n, now) = (m.out.len(), m.now.clone());
    for row in rows().iter().filter(|r| !step.pressed && r.fits(&step.tool, &step.op, &step.args, album)) {
        if follow(m, step, plan, row).is_some() && all_work(&mut m.out[n..], hand, adds) {
            return Some(());
        }
        m.out.truncate(n);
        m.now = now.clone()
    }
    // values that have their controls, wherever they were set
    let own: Vec<Change> = plan.aims.iter().filter_map(|a| a.value.clone()).collect();
    if !step.pressed && !own.is_empty() && own.len() == plan.aims.len() {
        let fine = without(m.before, m.after, &own).is_some();
        for (i, c) in own.iter().enumerate() {
            let left: Vec<Change> = if fine && i + 1 < own.len() { own[i + 1..].to_vec() } else { vec![] };
            m.set(c, &left)
        }
        if all_work(&mut m.out[n..], hand, adds) {
            return Some(());
        }
        m.out.truncate(n);
        m.now = now.clone()
    }
    if by_command(m, step, plan, hand).is_some() {
        return Some(());
    }
    m.out.truncate(n);
    m.now = now;
    if adds { by_place(m, step, plan) } else { None }
}
/// What only adds something is taught by its place: what leads there, and the button, the control or the panel.
fn by_place(m: &mut Maker, step: &Step, plan: &Plan) -> Option<()> {
    let q = m.before.active().cloned();
    let (clip, _) = meant(m, step, &plan.changes);
    let at = hands::of(&step.tool, &step.op).iter().find_map(|h| match h {
        hands::Hand::At(p, d, path) => Some((*p, *d, Some(*path))),
        hands::Hand::In(p, d) => Some((*p, *d, None)),
        _ => None,
    });
    let object = clip.map(|c| To::Addr(changes::object(q.as_deref(), &Obj::Clip(c))));
    let (page, panel, act, to) = match (plan.cmd, at) {
        // (one that was tried out, and came out otherwise, is not told)
        (Some(id), _) if can_be_tried(id) || reaches_far(id) => return None,
        (Some(id), _) => (plan.page, plan.panel, Act::Press(Some(id)), vec![Some(To::Command(id)), object]),
        (None, Some((p, d, Some(path)))) => (p, Some(d), Act::At(path), vec![Some(To::Path(path.into()))]),
        (None, Some((p, d, None))) => (p, Some(d), Act::Press(None), vec![object, Some(To::Panel(d))]),
        _ => return None,
    };
    m.page(page);
    if let Some(c) = clip {
        m.choose(&[Obj::Clip(c)])
    }
    m.now.panel = panel;
    m.done(act, to.into_iter().flatten().collect(), &[]);
    m.out.last_mut()?.rough = true;
    Some(())
}
/// The line of the table that a step goes by.
pub fn row_of(step: &Step) -> Option<&'static Row> {
    let album = step.states.as_ref().is_ok_and(|s| s.0.active().is_some_and(|q| q.album));
    rows().iter().find(|r| r.fits(&step.tool, &step.op, &step.args, album))
}
/// Each of them was done and came to what it says; and wherever the playhead is, unless it is said where to put it. `adds`: what cannot be tried out is taught all the same, and marked.
fn all_work(l: &mut [Move], hand: Hand, adds: bool) -> bool {
    let mut placed = false;
    l.iter_mut().all(|m| {
        placed |= matches!(m.act, Act::Playhead(_));
        match tried(m, hand) {
            Some(true) => placed || m.leads || anywhere(m, hand),
            Some(false) => false,
            None => {
                m.rough = true;
                adds && !matches!(m.act, Act::Press(Some(id)) | Act::Item(id) if reaches_far(id))
            }
        }
    })
}
fn anywhere(m: &Move, hand: Hand) -> bool {
    let end = m.states.as_ref().and_then(|s| s.0.active()).and_then(|q| q.tracks().flat_map(|t| &t.clips).map(|c| c.end()).max()).unwrap_or(Time::ZERO);
    [Time::ZERO, Time(end.0 / 3), Time(end.0 * 9 / 10)].into_iter().all(|t| works(&Move { scene: Scene { at: Some(t), ..m.scene.clone() }, ..m.clone() }, hand))
}
/// A command of the interface does it, with one thing chosen and the playhead at its place: which of those that could do it, with what, and where, is tried out.
fn by_command(m: &mut Maker, step: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let (clip, node) = meant(m, step, &plan.changes);
    let (p, q) = (m.before.active()?.clone(), m.after.active()?.clone());
    // (of what goes together the picture)
    let gone = p.video.iter().chain(&p.audio).flat_map(|t| &t.clips).find(|c| q.clip(c.id).is_none()).map(|c| c.id);
    let mut chosen: Vec<Vec<Obj>> = vec![];
    chosen.extend(gone.map(|c| vec![Obj::Clip(c)]));
    chosen.extend(clip.filter(|c| gone != Some(*c)).map(|c| vec![Obj::Clip(c)]));
    chosen.extend(node.filter(|n| plan::there(m.before, &Obj::Node(n.0, n.1))).map(|(a, b)| vec![Obj::Clip(a), Obj::Node(a, b)]));
    // (or with what is chosen anyway)
    chosen.push(m.now.select.clone());
    let mut times = vec![m.now.at];
    if let Some((x, y)) = clip.and_then(|c| p.clip(c).zip(q.clip(c))) {
        times.extend([y.end(), y.start, x.start + (x.dur - y.dur)].map(Some))
    }
    times.dedup();
    for id in hands::of(&step.tool, &step.op).iter().filter_map(|h| if let hands::Hand::Cmd(id) = h { Some(*id) } else { None }).filter(|id| can_be_tried(id)) {
        for sel in &chosen {
            for at in &times {
                let scene = Scene { page: plan.page, panel: plan.panel, select: sel.clone(), at: *at, menu: None, ..m.now.clone() };
                let one = Move { step: m.step, act: Act::Press(Some(id)), leads: false, told: false, rough: false, to: vec![], scene, states: Some((m.before.clone(), m.after.clone())), last: false };
                if !works(&one, hand) {
                    continue;
                }
                // what leads there, and it
                let place = !anywhere(&one, hand);
                if place && at.is_none() {
                    continue;
                }
                m.page(plan.page);
                if *sel != m.now.select {
                    m.choose(sel)
                }
                if let Some(t) = at.filter(|_| place) {
                    m.now.panel = Some(PanelId::Timeline);
                    m.lead(Act::Playhead(t), vec![To::Time(t)])
                }
                m.now.at = *at;
                m.now.panel = plan.panel;
                let mut to = vec![To::Command(id)];
                to.extend(sel.last().map(|o| To::Addr(changes::object(Some(&p), o))));
                m.comes_to(Act::Press(Some(id)), to, m.after.clone());
                m.now.select = vec![];
                return Some(());
            }
        }
    }
    None
}
/// A part of a clip was taken out: it is cut free at both ends, chosen and removed. (To remove the clip would take all of it.)
fn cut_out(m: &mut Maker, hand: Hand) -> Option<()> {
    let (p, q) = (m.before.active()?.clone(), m.after.active()?.clone());
    // the clip that is shorter now, or of which only what comes behind the part is left (as a clip with another number)
    let of = |t: Id, c: &pn_model::Clip| q.track(t).and_then(|k| k.clips.iter().find(|y| p.clip(y.id).is_none() && (y.media, y.kind) == (c.media, c.kind) && y.start >= c.start && y.dur < c.dur).cloned());
    let (track, x, rest) = p.video.iter().chain(&p.audio).find_map(|t| {
        t.clips.iter().find_map(|c| {
            let rest = of(t.id, c);
            match q.clip(c.id) {
                Some(y) if y.dur < c.dur => Some((t.id, c.clone(), rest)),
                None if rest.is_some() => Some((t.id, c.clone(), rest)),
                _ => None,
            }
        })
    })?;
    if (x.speed - 1.0).abs() > 1e-9 || x.reverse || x.freeze {
        return None;
    }
    let there = |q: &pn_model::Sequence, t: Time| q.track(track).and_then(|k| k.clips.iter().find(|c| c.start <= t && t < c.end()).cloned());
    let (a, b) = match (q.clip(x.id), &rest) {
        (Some(y), Some(r)) => (y.end(), x.end() - r.dur),
        (Some(y), None) if y.src_in == x.src_in && y.start == x.start => (y.end(), x.end()),
        (Some(y), None) => (x.start, x.start + (x.dur - y.dur)),
        (None, Some(r)) => (x.start, x.end() - r.dur),
        _ => return None,
    };
    let ends = |q: &pn_model::Sequence| q.tracks().flat_map(|t| &t.clips).map(|c| c.end()).max().unwrap_or(Time::ZERO);
    let cmd = if ends(&q) < ends(&p) { "object.removeClose" } else { "object.remove" };
    m.page(Page::Edit);
    m.choose(&[Obj::Clip(x.id)]);
    let mut state = m.before.clone();
    for t in [a, b].into_iter().filter(|t| *t > x.start && *t < x.end()) {
        let c = there(state.active()?, t)?;
        m.now.panel = Some(PanelId::Timeline);
        m.lead(Act::Playhead(t), vec![To::Time(t)]);
        m.now.at = Some(t);
        m.now.select = vec![Obj::Clip(c.id)];
        let press = |id: &'static str, p: &ProjectRef, scene: &Scene, step: usize| Move { step, act: Act::Press(Some(id)), leads: false, told: false, rough: false, to: vec![], scene: scene.clone(), states: Some((p.clone(), p.clone())), last: false };
        let Tried::Came(then) = hand(&press("cut.split", &state, &m.now, m.step)) else { return None };
        m.comes_to(Act::Press(Some("cut.split")), vec![To::Command("cut.split")], then.clone());
        state = then
    }
    let piece = there(state.active()?, a).filter(|c| (c.start, c.end()) == (a, b))?;
    m.now.panel = Some(PanelId::Timeline);
    m.now.select = vec![];
    let to = vec![To::Addr(changes::object(Some(state.active()?), &Obj::Clip(piece.id)))];
    m.lead(Act::Choose(Obj::Clip(piece.id)), to.clone());
    m.now.select = vec![Obj::Clip(piece.id)];
    let Tried::Came(then) = hand(&Move { step: m.step, act: Act::Press(Some(cmd)), leads: false, told: false, rough: false, to: vec![], scene: m.now.clone(), states: Some((state.clone(), state.clone())), last: false }) else { return None };
    if !alike(&then, m.after) {
        return None;
    }
    m.comes_to(Act::Press(Some(cmd)), [vec![To::Command(cmd)], to].concat(), m.after.clone());
    m.now.select = vec![];
    Some(())
}
/// The lesson of a run. It begins on the page `from`.
pub fn of(steps: &[Step], plans: &[Plan], from: Page, hand: Hand) -> Vec<Move> {
    let mut now = Scene { page: from, panel: None, select: vec![], at: None, tabs: (0, desk::LEFT), photo: PHOTO_TABS[0], menu: None };
    let mut out: Vec<Move> = vec![];
    for (i, (step, plan)) in steps.iter().zip(plans).enumerate() {
        let n = out.len();
        let shown = step.states.as_ref().ok().filter(|_| step.more == 0 && plan.only.is_none() && matches!(step.fate, Fate::Done | Fate::Undone));
        if let Some((before, after)) = shown {
            if let Some(t) = plan.at {
                now.at = Some(t)
            }
            let was = now.clone();
            let mut m = Maker { out: std::mem::take(&mut out), now: now.clone(), step: i, before, after };
            let ok = recipe(&mut m, step, plan, hand).is_some();
            (out, now) = (m.out, m.now);
            if !ok {
                out.truncate(n);
                now = was
            }
        }
        if out.len() == n {
            // in one, as before: what leads there, and the call
            let states = step.states.as_ref().ok().cloned();
            if let Some(panel) = plan.panel {
                if let Some((before, after)) = shown {
                    let mut m = Maker { out: std::mem::take(&mut out), now: now.clone(), step: i, before, after };
                    m.page(plan.page);
                    (out, now) = (m.out, m.now)
                }
                (now.page, now.panel, now.select) = (plan.page, Some(panel), plan.select.clone());
                // (what is removed is chosen, and not what only moves up)
                let gone: Vec<Obj> = plan.changes.iter().filter(|c| c.what == What::Removed && matches!(c.obj, Obj::Clip(_))).map(|c| c.obj.clone()).take(60).collect();
                if !gone.is_empty() {
                    now.select = gone
                }
            }
            let to = plan.aims.first().map(|a| a.to.clone()).unwrap_or_default();
            let act = match plan.aims.first().and_then(|a| a.value.clone()) {
                Some(c) if shown.is_some() => Act::Set(c),
                _ if plan.cmd.is_some() && shown.is_some() => Act::Press(plan.cmd),
                _ => Act::Whole,
            };
            let one = Move { step: i, act, leads: false, told: false, rough: false, to, scene: now.clone(), states, last: true };
            // (what would come out otherwise by hand is shown, and nobody is told to do it)
            // (a command with what it needs chosen is in `by_command`)
            let told = shown.is_some() && (matches!(one.act, Act::Press(_)) || !works(&one, hand) || !anywhere(&one, hand));
            out.push(if told { Move { act: Act::Whole, told, ..one } } else { one })
        }
        if let Some(m) = out.last_mut() {
            m.last = true;
            m.leads = false;
            // to the last bit what the agent left
            if let (Some(s), Ok((_, after))) = (&mut m.states, &step.states) {
                s.1 = after.clone()
            }
        }
    }
    out
}
