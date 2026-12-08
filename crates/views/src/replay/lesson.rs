//! A run as a lesson: each call of an agent as the things that a hand does one after the other, with what the window and the copy are like at each of them. One command makes a
//! mask; a hand turns to the Colour page, clicks the clip, opens the tab, presses, drags, sets. What leads to a control (page, clip, node, tab) is found by itself; what is done in
//! several goes is in `lessons.tsv`, one line for a kind of call.
use super::changes::{self, Change, What};
use super::hands;
use super::plan::{self, Plan, To};
use super::ways;
use crate::desk;
use crate::layout::PanelId;
use crate::objects::*;
use crate::params::Table;
use crate::session::Page;
use crate::verbs::range::Range;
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
    /// A value of a photo that is no parameter of one thing: its slider, its switch, its button.
    Develop(super::photos::Develop),
    /// A side of the crop of a photo is dragged, until it is so (parts of the photo).
    Crop(super::Side, [f64; 4]),
    /// A shape in the viewer is dragged to its place, or to its size.
    Drag(Change),
    /// A mask is turned round: all but it changes then.
    Invert(Change),
    /// Something of a list that is no parameter: the end of its path, its name and that of what is chosen, and the call that the list makes.
    Pick { at: &'static str, name: &'static str, item: String, tool: &'static str, call: Value },
    /// A clip is dragged to its place, or by its edge.
    Carry(Id),
    Edge(Id),
    /// By its edge, at the strip with its name: what comes later follows.
    Ripple(Id),
    /// The cut at its edge: what one clip gets the other loses.
    Roll(Id),
    /// What it shows goes to and fro in it; it goes to and fro between the others.
    Slip(Id),
    Slide(Id),
    /// Dragged into the upper part of the track: the others make room.
    Insert(Id),
    /// Something of the pool or of another list of the browser is dragged to where this clip is then; true: the others make room.
    Drop(Obj, Id, bool),
    /// Attributes of what is on the clipboard are pasted onto what is chosen: which (none: those that are ticked anyway).
    Onto(Vec<String>),
    /// Other things are clicked with ⌘.
    Also(Vec<Obj>),
    /// The same is done to so many more: that is shown at once.
    Others(usize),
    /// A tab of the browser.
    Browse(&'static str),
    /// Something of the browser is double-clicked: its tab, its address.
    Take(&'static str, String),
    /// The playhead of a source.
    Source(Time),
    /// A stretch of time on tracks is drawn.
    Range(Range),
    /// A call, to see what it comes to: no hand does it.
    Call(&'static str, Value),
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
    /// The tab of the browser; None: the one that is open.
    pub browser: Option<&'static str>,
    /// Where the source that is in the viewer is.
    pub source: Option<Time>,
    /// The stretch of time that is chosen.
    pub range: Option<Range>,
    /// A photo is cropped by hand.
    pub crop: bool,
    /// Width and height are set each by itself.
    pub unlocked: bool,
    /// The sides of a soft mask are set each by itself.
    pub sides: bool,
    /// The curve of brightness that is edited.
    pub curve: &'static str,
    /// The colour of the mixer of the Photo page that is lit; empty: whichever.
    pub colour: &'static str,
    /// The wheel of the Photo page that is seen; empty: whichever.
    pub wheel: &'static str,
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
    /// It is only tried out, all of it or nothing (`ways`).
    pub tries: bool,
    /// The playhead there and this command come to the same.
    pub or: Option<(Time, &'static str)>,
    /// What a hand comes to, where that looks the same as what the agent left and is something else (captions that have a value, or their track).
    pub by_hand: Option<ProjectRef>,
}
impl Move {
    /// Before it, and what a hand comes to.
    pub fn goal(&self) -> Option<(ProjectRef, ProjectRef)> {
        let (before, after) = self.states.clone()?;
        Some((before, self.by_hand.clone().unwrap_or(after)))
    }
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
        (Obj::Window(owner, n, w), What::Value(_)) if c.inverts() => {
            let old = window_of(before, &c.obj).is_some_and(|o| o.invert);
            grade_mut(p, *owner)?.nodes.iter_mut().find(|x| x.id == *n)?.windows.iter_mut().find(|x| x.id == *w)?.invert = old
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
        (Obj::Fx(owner, f), What::Value(id)) => {
            let old = find_fx(before.active()?, *f)?.params.clone();
            let of = |l: &mut Vec<pn_model::Effect>| {
                let e = l.iter_mut().find(|e| e.id == *f)?;
                match old.find(id) {
                    Some(_) => e.params.take(id, &old),
                    None => e.params.reset(id),
                }
                Some(())
            };
            let x = p.clip_mut(sid, *owner).ok()?;
            of(&mut x.fx).or_else(|| of(&mut x.afx))?
        }
        (Obj::Clip(i), What::Value(id)) if c.table == Table::Own && matches!(id.as_str(), "fade_in" | "fade_out") => {
            let old = before.active()?.clip(*i)?.clone();
            let x = p.clip_mut(sid, *i).ok()?;
            if id == "fade_in" { x.fade_in = old.fade_in } else { x.fade_out = old.fade_out }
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
        (Obj::Track(i), What::Value(id)) if c.table == Table::Main && !c.sound => {
            let old = before.active()?.track(*i)?.style.clone();
            let x = &mut p.track_mut(sid, *i).ok()?.style;
            match old.find(id) {
                Some(_) => x.take(id, &old),
                None => x.reset(id),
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
    const ONE: [&str; 21] = [
        "clip.decompose", "trim.head", "trim.tail", "object.duplicate", "object.enable", "clip.reverse", "clip.freeze", "clip.link", "clip.swap", "clip.swapPrevious", "clip.flipH", "clip.flipV", "node.extract", "node.swap", "window.circle",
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
    // (a grade that does nothing is none)
    static NOTHING: OnceLock<Arc<Grade>> = OnceLock::new();
    let nothing = NOTHING.get_or_init(|| plain_grade(&Arc::new(pn_model::edit::default_grade(&mut Project::default()))));
    let mut q = q.clone();
    let mut links: std::collections::HashMap<Id, Id> = [(0, 0)].into();
    // (one that links nothing is none)
    let mut of: std::collections::HashMap<Id, usize> = Default::default();
    q.tracks().flat_map(|t| &t.clips).for_each(|c| *of.entry(c.link).or_default() += 1);
    links.extend(of.into_iter().filter(|x| x.1 == 1).map(|x| (x.0, 0)));
    let mut made: Id = 0;
    for t in q.video.iter_mut().chain(&mut q.audio).chain(&mut q.subs) {
        let mut x = (**t).clone();
        x.clips = x
            .clips
            .iter()
            .map(|c| {
                let mut c = (**c).clone();
                c.link = *links.entry(c.link).or_insert_with(|| {
                    made += 1;
                    made
                });
                (c.id, c.off_with) = (0, 0);
                c.fx.iter_mut().chain(&mut c.afx).for_each(|f| f.id = 0);
                c.grade = c.grade.as_ref().map(plain_grade).filter(|g| **g != **nothing);
                // (what a track gives all of its captions they have)
                if t.kind == pn_model::TrackKind::Subtitle {
                    let mut p = t.style.clone();
                    p.merge(&c.gen_params);
                    c.gen_params = p
                }
                // (words are called by what they say, and what is made by what it is)
                if c.kind != pn_model::ClipKind::Media || t.kind == pn_model::TrackKind::Subtitle {
                    c.name = String::new()
                }
                Arc::new(c)
            })
            .collect();
        x.afx.iter_mut().for_each(|f| f.id = 0);
        if t.kind == pn_model::TrackKind::Subtitle && !x.clips.is_empty() {
            x.style = Default::default()
        }
        x.id = 0;
        *t = Arc::new(x)
    }
    q.markers.iter_mut().for_each(|m| m.id = 0);
    q.fx.iter_mut().chain(&mut q.master_fx).for_each(|f| f.id = 0);
    q.grade = q.grade.as_ref().map(plain_grade);
    q
}
/// The grade of a clip that does something.
pub(super) fn graded(p: &Project, clip: Id) -> Option<Arc<Grade>> {
    let q = plain(p.active()?);
    let at = p.active()?.find(clip).map(|(t, i, _)| (t.id, i))?;
    let n = p.active()?.tracks().position(|t| t.id == at.0)?;
    q.tracks().nth(n)?.clips.get(at.1)?.grade.clone()
}
/// Two projects that look and sound the same: whatever numbers their parts have, what nodes, masks and words are called, which part of a source is marked, and who it was (an agent's work
/// is marked as such).
pub fn alike(a: &Project, b: &Project) -> bool {
    // (timelines that nobody touched are the same)
    let (mut a, mut b) = (a.clone(), b.clone());
    let same: Vec<Id> = a.sequences.iter().filter(|(i, q)| b.sequences.get(i).is_some_and(|x| Arc::ptr_eq(q, x))).map(|(i, _)| *i).collect();
    for i in same {
        a.sequences.remove(&i);
        b.sequences.remove(&i);
    }
    let (a, b) = (&a, &b);
    let strip = |p: &Project| {
        let mut p = pn_model::by_ai::without(p);
        p.next_id = 0;
        p.sequences.values_mut().for_each(|q| *q = Arc::new(plain(q)));
        let marked: Vec<Id> = p.media.iter().filter(|(_, m)| m.mark_in.is_some() || m.mark_out.is_some()).map(|(i, _)| *i).collect();
        for i in marked {
            if let Some(m) = p.media.get(&i).cloned() {
                p.media.insert(i, Arc::new(pn_model::MediaItem { mark_in: None, mark_out: None, ..(*m).clone() }));
            }
        }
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
pub(super) struct Maker<'a> {
    pub out: Vec<Move>,
    pub now: Scene,
    pub step: usize,
    pub before: &'a ProjectRef,
    pub after: &'a ProjectRef,
    /// It is the first of several like it.
    pub part: bool,
}
impl Maker<'_> {
    /// Something that is tried out from this state, towards what the agent left.
    pub fn trial(&self, act: Act, from: ProjectRef) -> Move {
        Move { step: self.step, act, leads: false, told: false, rough: false, to: vec![], scene: self.now.clone(), states: Some((from, self.after.clone())), last: false, tries: true, or: None, by_hand: None }
    }
    /// These and no others are chosen: the first is clicked, the others with ⌘.
    /// Where something is clicked.
    pub fn click_at(&self, o: &Obj) -> To {
        let q = self.stands().active().cloned();
        match o {
            Obj::Transition(i, e) => q.as_ref().and_then(|q| q.find(*i).map(|(t, _, c)| To::OnTrack(if *e == Edge::Head { c.start } else { c.end() }, t.id))).unwrap_or_else(|| To::Addr(o.addr(None))),
            o => To::Addr(changes::object(q.as_deref(), o)),
        }
    }
    pub fn choose_all(&mut self, v: &[Obj]) {
        self.now.range = None;
        let Some(first) = v.first() else {
            self.now.select = vec![];
            return;
        };
        if self.now.select != v {
            self.now.panel = Some(if matches!(self.now.page, Page::Color | Page::Photo) { PanelId::Shots } else { PanelId::Timeline });
            if self.now.select.first() != Some(first) || self.now.select.len() > 1 {
                self.now.select = vec![];
                let at = self.click_at(first);
                self.lead(Act::Choose(first.clone()), vec![at]);
                self.now.select = vec![first.clone()]
            }
            if v.len() > 1 {
                let at = self.click_at(&v[1]);
                self.lead(Act::Also(v[1..].to_vec()), vec![at])
            }
        }
        self.now.select = v.to_vec()
    }
    pub fn playhead(&mut self, t: Time) {
        self.now.panel = Some(PanelId::Timeline);
        self.lead(Act::Playhead(t), vec![To::Time(t)]);
        self.now.at = Some(t)
    }
    pub fn browse(&mut self, tab: &'static str) {
        if self.now.browser != Some(tab) {
            self.now.panel = Some(PanelId::Browser);
            self.lead(Act::Browse(tab), vec![To::Path(format!("browser/tabs/{tab}")), To::Path("browser/tabs/more".into())]);
            self.now.browser = Some(tab)
        }
    }
    /// Something that is done, and comes to this.
    pub fn comes_to(&mut self, act: Act, to: Vec<To>, then: ProjectRef) {
        let p = self.stands();
        self.out.push(Move { step: self.step, act, leads: false, told: false, rough: false, to, scene: self.now.clone(), states: Some((p, then)), last: false, tries: false, or: None, by_hand: None })
    }
    pub fn stands(&self) -> ProjectRef {
        self.out.last().filter(|m| m.step == self.step).and_then(|m| m.states.as_ref()).map_or(self.before, |s| &s.1).clone()
    }
    /// Something that only leads somewhere.
    pub fn lead(&mut self, act: Act, to: Vec<To>) {
        let p = self.stands();
        self.out.push(Move { step: self.step, act, leads: true, told: false, rough: false, to, scene: self.now.clone(), states: Some((p.clone(), p)), last: false, tries: false, or: None, by_hand: None })
    }
    /// Something that is done: afterwards all is there but `left`.
    fn done(&mut self, act: Act, to: Vec<To>, left: &[Change]) {
        let p = self.stands();
        let then = without(self.before, self.after, left).unwrap_or_else(|| self.after.clone());
        self.out.push(Move { step: self.step, act, leads: false, told: false, rough: false, to, scene: self.now.clone(), states: Some((p, then)), last: false, tries: false, or: None, by_hand: None })
    }
    pub fn page(&mut self, page: Page) {
        if self.now.page != page {
            self.now.panel = None;
            self.lead(Act::Page(page), vec![To::Command(PAGES[page as usize])]);
            self.now.page = page
        }
    }
    /// The clip, the node and what else is worked on.
    pub fn choose(&mut self, want: &[Obj]) {
        let q = self.before.active().cloned();
        for o in want.iter().filter(|o| matches!(o, Obj::Clip(_) | Obj::Node(..) | Obj::Track(_) | Obj::Transition(..))) {
            // (one that was made a moment ago is chosen)
            if let Obj::Transition(i, e) = o
                && !q.as_ref().and_then(|q| q.clip(*i)).is_some_and(|c| if *e == Edge::Head { c.head.is_some() } else { c.tail.is_some() })
            {
                continue;
            }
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
                    Obj::Transition(i, e) => q.as_ref().and_then(|q| q.find(*i).map(|(t, _, c)| To::OnTrack(if *e == Edge::Head { c.start } else { c.end() }, t.id))),
                    Obj::Node(_, n) if self.now.page == Page::Photo => Some(To::Path(format!("parts/part.{n}"))),
                    _ => None,
                };
                let mut at = vec![chip.unwrap_or_else(|| To::Addr(changes::object(q.as_deref(), o)))];
                // (masks of a photo for which there is no room are in a menu behind the others)
                if matches!((o, self.now.page), (Obj::Node(..), Page::Photo)) {
                    at.push(To::Path("parts/part.more".into()))
                }
                self.lead(Act::Choose(o.clone()), at)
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
        // (one for which there is no room is in a menu behind the others)
        let bay = if left { "inspector" } else { "secondary" };
        self.lead(Act::Tab(n), vec![To::Path(format!("{bay}/tabs/{}", desk::tab_key(n))), To::Path(format!("{bay}/tabs/more"))]);
        if left { self.now.tabs.0 = n } else { self.now.tabs.1 = n }
    }
    pub fn photo_tab(&mut self, t: Option<&'static str>) {
        if let Some(t) = t.filter(|t| self.now.page == Page::Photo && self.now.photo != *t) {
            self.now.panel = Some(PanelId::Inspector);
            self.lead(Act::PhotoTab(t), vec![To::Path(format!("photo.tabs/{t}"))]);
            self.now.photo = t
        }
    }
    /// What leads to the control of a value.
    pub fn leads_to(&mut self, c: &Change) {
        let q = self.after.active().cloned();
        let (page, panel) = plan::home(c, q.as_deref());
        self.page(page);
        if matches!(c.obj, Obj::Timeline(_)) && !self.now.select.contains(&c.obj) {
            self.now.panel = None;
            self.lead(Act::Press(Some("timeline.settings")), vec![To::Command("timeline.settings")])
        }
        // (one of several masks is clicked)
        if let (Obj::Window(k, n, _), Page::Color) = (&c.obj, page)
            && !self.now.select.contains(&c.obj)
            && grade_of(&self.stands(), *k).and_then(|g| g.node(*n)).is_some_and(|x| x.windows.len() > 1)
        {
            self.choose(&[Obj::Clip(*k), Obj::Node(*k, *n)]);
            let _ = self.shape(&c.obj);
        }
        self.choose(&plan::shown_by(&c.obj));
        self.tab(tab_of(c));
        self.photo_tab(photo_tab(c));
        self.unlock(c);
        self.take_apart(c);
        // (which of the four curves)
        if let What::Value(id) = &c.what
            && let Some(k) = id.strip_prefix("curves.").and_then(|k| ["channels/y", "channels/r", "channels/g", "channels/b"].into_iter().find(|x| x.strip_prefix("channels/") == Some(k)))
            && self.now.curve != k
        {
            self.now.panel = Some(PanelId::Inspector);
            self.lead(Act::At(k), vec![To::Path(k.into())]);
            self.now.curve = k
        }
        self.now.panel = Some(panel)
    }
    /// Width and height that are locked together, and become two: the lock is opened.
    fn unlock(&mut self, c: &Change) {
        let of = |p: &Project| changes::value(p, c, Time::ZERO);
        let (Obj::Clip(_), Table::Main, What::Value(id), Some(a), Some(b)) = (&c.obj, c.table, &c.what, of(&self.stands()), of(self.after)) else { return };
        if id == "zoom" && !self.now.unlocked && (b[0] * a[1] - b[1] * a[0]).abs() > 1e-4 {
            self.now.panel = Some(PanelId::Inspector);
            self.lead(Act::At("zoom/ratio"), vec![To::Path("zoom/ratio".into())]);
            self.now.unlocked = true
        }
    }
    /// The sides of a mask that are soft together, and become soft each by itself: they are taken apart.
    fn take_apart(&mut self, c: &Change) {
        let What::Value(id) = &c.what else { return };
        let ("softness", Some(_)) = changes::part_of(id) else { return };
        let now = changes::value(&self.stands(), &Change { what: What::Value("softness".into()), ..c.clone() }, Time::ZERO);
        // (where they differ each has its row anyway)
        if !self.now.sides && now.is_some_and(|v| v.iter().all(|x| (x - v[0]).abs() < 1e-4)) {
            const AT: &str = "windows/params/desk.link_soft";
            self.now.panel = Some(PanelId::Inspector);
            self.lead(Act::At(AT), vec![To::Path(AT.into())]);
            self.now.sides = true
        }
    }
    fn set(&mut self, c: &Change, left: &[Change]) {
        let q = self.after.active().cloned();
        let mut own = by_rows(&self.stands(), self.after, c);
        let last = own.pop().unwrap_or_else(|| c.clone());
        // (numbers in rows of their own: one after the other)
        for x in own {
            let Some(then) = with_part(&self.stands(), self.after, &x) else { continue };
            self.leads_to(&x);
            let at = vec![To::Addr(x.addr(q.as_deref()))];
            self.comes_to(Act::Set(x), at, then)
        }
        let c = &last;
        self.leads_to(c);
        if c.inverts() {
            let at = self.inverter(&c.obj);
            return self.done(Act::Invert(c.clone()), at, left);
        }
        self.done(Act::Set(c.clone()), vec![To::Addr(c.addr(q.as_deref())), To::Addr(changes::object(q.as_deref(), &c.obj))], left)
    }
}
/// Values of which every number has a row of its own.
const ROWS: [&str; 5] = ["softness", "matte_clean", "matte_clip", "qual_clean", "qual_clip"];
/// A value as it is set: each number of it that changes, where each has its own row; else as it is.
pub(super) fn by_rows(p: &Project, after: &Project, c: &Change) -> Vec<Change> {
    let one = || {
        let (Obj::Window(..) | Obj::Node(..), What::Value(id)) = (&c.obj, &c.what) else { return None };
        let params = |p: &Project| match &c.obj {
            Obj::Node(owner, n) => grade_of(p, *owner)?.node(*n).map(|n| n.params.clone()),
            o => window_of(p, o).map(|w| w.params.clone()),
        };
        // (what moves is set where it is at that moment)
        if !ROWS.contains(&id.as_str()) || params(p)?.animated(id) || params(after)?.animated(id) {
            return None;
        }
        let (a, b) = (changes::value(p, c, Time::ZERO)?, changes::value(after, c, Time::ZERO)?);
        let all = |v: &[f32; 4]| v.iter().all(|x| (x - v[0]).abs() < 1e-4);
        // (sides that are soft together have one row)
        if id == "softness" && all(&a) && all(&b) {
            return None;
        }
        let v: Vec<Change> = (0..4).filter(|k| (a[*k] - b[*k]).abs() > 1e-5).map(|k| Change { what: What::Value(format!("{id}[{k}]")), ..c.clone() }).collect();
        (!v.is_empty()).then_some(v)
    };
    one().unwrap_or_else(|| vec![c.clone()])
}
/// A state with one number of a value as it is in another.
fn with_part(p: &ProjectRef, after: &ProjectRef, c: &Change) -> Option<ProjectRef> {
    let What::Value(id) = &c.what else { return None };
    let (id, Some(k)) = changes::part_of(id) else { return None };
    let whole = Change { what: What::Value(id.into()), ..c.clone() };
    let mut v = changes::value(p, &whole, Time::ZERO)?;
    v[k] = changes::value(after, &whole, Time::ZERO)?[k];
    let mut q = (**p).clone();
    match &c.obj {
        Obj::Node(owner, n) => {
            let x = grade_mut(&mut q, *owner)?.nodes.iter_mut().find(|x| x.id == *n)?;
            let of = x.schema();
            x.params.set(of, id, v, None).ok()?
        }
        Obj::Window(owner, n, w) => grade_mut(&mut q, *owner)?.nodes.iter_mut().find(|x| x.id == *n)?.windows.iter_mut().find(|x| x.id == *w)?.params.set(pn_model::schemas::window(), id, v, None).ok()?,
        _ => return None,
    };
    Some(Arc::new(q))
}
impl Maker<'_> {
    /// The button that turns a mask round: in its line of the list of masks; of a photo below its name.
    pub fn inverter(&self, o: &Obj) -> Vec<To> {
        if self.now.page == Page::Photo {
            return vec![To::Path("parts/part.invert".into())];
        }
        let Obj::Window(owner, n, w) = o else { return vec![] };
        let at = [self.stands(), self.after.clone()].iter().find_map(|p| grade_of(p, *owner)?.nodes.iter().find(|x| x.id == *n)?.windows.iter().position(|x| x.id == *w)).unwrap_or(0);
        vec![To::Path(format!("windows/list/rows/{at}/{at}/desk.invert"))]
    }
    /// The shape that is meant, in the list of the tab Windows.
    pub fn shape(&mut self, o: &Obj) -> Option<()> {
        let Obj::Window(a, b, id) = o else { return None };
        if !self.now.select.contains(o) {
            self.tab(desk::tab_named("windows"));
            self.now.panel = Some(PanelId::Inspector);
            let at = grade_of(&self.stands(), *a)?.nodes.iter().find(|x| x.id == *b)?.windows.iter().position(|w| w.id == *id)?;
            self.lead(Act::Choose(o.clone()), vec![To::Path(format!("windows/list/rows/{at}/row.{at}")), To::Addr(o.addr(None))]);
            self.now.select = vec![Obj::Clip(*a), o.clone()]
        }
        Some(())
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
            None => desk::tab_for(changes::part_of(id).0),
        },
        _ => None,
    }
}
/// So many values are set one after the other; the rest comes with the last.
const VALUES: usize = 24;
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
            v.extend(ids.into_iter().map(|id| Change { obj: c.obj.clone(), table: Table::Main, what: What::Value(id), sound: false }));
            if w.invert {
                v.push(Change { obj: c.obj.clone(), table: Table::Own, what: What::Value(changes::INVERT.into()), sound: false })
            }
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
pub(super) fn points(v: &Value) -> Vec<[f32; 2]> {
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
                _ if c.inverts() => true,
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
                m.shape(&Obj::Window(a, b, id))?
            }
            Tok::Tab(n) => m.tab(Some(*n)),
            Tok::PhotoTab(t) => m.photo_tab(Some(t)),
            Tok::Look => {
                let lut = l.iter().find_map(|c| match &c.obj {
                    // (of the node, or of the clip)
                    Obj::Node(a, b) => grade_of(m.after, *a)?.nodes.iter().find(|x| x.id == *b).map(|x| x.lut.clone()).filter(|x| !x.is_empty()).or_else(|| Some(grade_of(m.after, *a)?.pipeline.look.clone()).filter(|x| !x.is_empty())),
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
                let c = l.iter().find(|c| matches!((&c.obj, &c.what), (Obj::Clip(_), What::Value(_))))?;
                m.now.panel = Some(PanelId::Inspector);
                one(m, Act::Key(c.clone()), vec![To::Diamond(c.addr(q.as_deref()))])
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
                        m.done(Act::Drag(c.clone()), vec![To::Addr(c.obj.addr(None))], &l);
                        by_sides(m, c)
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
/// A size that gets wider or narrower by more than it gets higher or lower is dragged twice: by its right side, then by its lower one.
fn by_sides(m: &mut Maker, c: &Change) {
    let Some(i) = m.out.len().checked_sub(1) else { return };
    let mid = || {
        let (p, then) = m.out[i].states.clone().filter(|_| named(c, "size"))?;
        let (Obj::Window(owner, n, w), a, b) = (&c.obj, changes::value(&p, c, Time::ZERO)?, changes::value(&then, c, Time::ZERO)?) else { return None };
        let (x, y) = (b[0] / a[0].max(1e-4), b[1] / a[1].max(1e-4));
        if (x - 1.0).abs() < 1e-3 || (y - 1.0).abs() < 1e-3 || (x / y.max(1e-4) - 1.0).abs() < 0.02 || window_of(&then, &c.obj)?.params.animated("size") {
            return None;
        }
        let mut q = (*then).clone();
        let k = grade_mut(&mut q, *owner)?.nodes.iter_mut().find(|x| x.id == *n)?.windows.iter_mut().find(|x| x.id == *w)?;
        k.params.set(pn_model::schemas::window(), "size", [b[0], a[1], 0.0, 0.0], None).ok()?;
        Some((p, Arc::new(q)))
    };
    if let Some((p, q)) = mid() {
        let first = Move { states: Some((p, q.clone())), ..m.out[i].clone() };
        if let Some(s) = &mut m.out[i].states {
            s.0 = q
        }
        m.out.insert(i, first)
    }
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
pub(super) fn recipe(m: &mut Maker, step: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let (n, now) = (m.out.len(), m.now.clone());
    if pressed_by(step).is_some() {
        if by_command(m, step, plan, hand).is_some() {
            return Some(());
        }
        m.out.truncate(n);
        m.now = now.clone()
    }
    if !step.pressed && matches!((step.tool.as_str(), step.op.as_str()), ("edit", "delete" | "ripple_delete" | "lift" | "extract")) {
        if cut_out(m, hand).is_some() {
            return Some(());
        }
        m.out.truncate(n);
        m.now = now.clone()
    }
    if super::photos::find(m, step, hand).is_some() {
        return Some(());
    }
    m.out.truncate(n);
    m.now = now;
    // (what no control of the Photo page does)
    if step.tool == "photo" && (matches!(step.op.as_str(), "edit" | "tag") || step.op == "mask" && step.args["invert"] == true) && !step.pressed {
        return None;
    }
    let adds = only_adds(step, &plan.changes, m.before);
    let album = m.before.active().is_some_and(|q| q.album);
    // (what adds something is proven where it can be; what stands in the table is taught all the same)
    if adds && !step.pressed && ways::find(m, step, plan, hand).is_some() {
        return Some(());
    }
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
    let all_aims = own.len() == plan.aims.len();
    let own = all_values(plan).filter(|_| all_aims && !own.is_empty()).unwrap_or(own);
    if !step.pressed && !own.is_empty() && all_aims {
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
    if !step.pressed && ways::find_or_begin(m, step, plan, hand).is_some() {
        return Some(());
    }
    if adds { by_place(m, step, plan) } else { None }
}
/// All that a call set, where it only set values: each object by itself, and on the Colour page tab by tab, so that nobody goes to and fro.
fn all_values(plan: &Plan) -> Option<Vec<Change>> {
    if plan.changes.len() > VALUES || plan.changes.iter().any(|c| !matches!(c.what, What::Value(_))) {
        return None;
    }
    let mut v = plan.changes.clone();
    let first = |c: &Change| plan.changes.iter().position(|x| x.obj == c.obj);
    // (bright and dark before colours: the order in which somebody does it)
    const ORDER: [&str; 12] = ["exposure", "contrast", "highlights", "shadows", "whites", "blacks", "lift", "gamma", "gain", "offset", "temp", "tint"];
    let order = |c: &Change| if let What::Value(id) = &c.what { ORDER.iter().position(|o| o == id).unwrap_or(ORDER.len()) } else { ORDER.len() };
    v.sort_by_key(|c| (first(c), tab_of(c), order(c)));
    Some(v)
}
/// What only adds something is taught by its place: what leads there, and the button, the control or the panel.
fn by_place(m: &mut Maker, step: &Step, plan: &Plan) -> Option<()> {
    let q = m.before.active().cloned();
    // (an effect of a track or of the output is not one of the clip that is chosen)
    if plan.changes.iter().any(|c| matches!(c.obj, Obj::Fx(0, _))) {
        return None;
    }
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
        // (somewhere in a panel, and nobody knows at what: that teaches nothing)
        (None, Some((p, d, None))) if object.is_some() => (p, Some(d), Act::Press(None), vec![object, Some(To::Panel(d))]),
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
/// The argument of a step that says which command of the interface was pressed (`how.rs`): that is how it is done, before any other way.
pub(super) const PRESSED: &str = "_pressed";
fn pressed_by(step: &Step) -> Option<&'static str> {
    let id = step.args[PRESSED].as_str()?;
    crate::registry::CMDS.iter().chain(pn_ui::core::grammar::CMDS).map(|c| c.id).find(|c| *c == id)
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
    let known = hands::of(&step.tool, &step.op).iter().filter_map(|h| if let hands::Hand::Cmd(id) = h { Some(*id) } else { None });
    for id in pressed_by(step).into_iter().chain(known).filter(|id| can_be_tried(id)) {
        // (what is about a clip says which)
        for sel in chosen.iter().filter(|s| !s.is_empty() || !id.starts_with("clip.")) {
            for at in &times {
                let scene = Scene { page: plan.page, panel: plan.panel, select: sel.clone(), at: *at, menu: None, ..m.now.clone() };
                let one = Move { step: m.step, act: Act::Press(Some(id)), leads: false, told: false, rough: false, to: vec![], scene, states: Some((m.before.clone(), m.after.clone())), last: false, tries: false, or: None, by_hand: None };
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
/// A clip got longer or shorter at its beginning.
pub(super) fn by_head(x: &pn_model::Clip, y: &pn_model::Clip) -> bool {
    y.src_in != x.src_in || y.start != x.start && y.end() == x.end()
}
/// A part of a clip was taken out: it is cut free at both ends, chosen and removed. (To remove the clip would take all of it.)
pub(super) fn cut_out(m: &mut Maker, hand: Hand) -> Option<()> {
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
        let press = |id: &'static str, p: &ProjectRef, scene: &Scene, step: usize| Move { step, act: Act::Press(Some(id)), leads: false, told: false, rough: false, to: vec![], scene: scene.clone(), states: Some((p.clone(), p.clone())), last: false, tries: false, or: None, by_hand: None };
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
    let Tried::Came(then) = hand(&Move { step: m.step, act: Act::Press(Some(cmd)), leads: false, told: false, rough: false, to: vec![], scene: m.now.clone(), states: Some((state.clone(), state.clone())), last: false, tries: false, or: None, by_hand: None }) else { return None };
    if !alike(&then, m.after) {
        return None;
    }
    m.comes_to(Act::Press(Some(cmd)), [vec![To::Command(cmd)], to].concat(), m.after.clone());
    m.now.select = vec![];
    Some(())
}
/// The lesson of a run. It begins on the page `from`. `unlocked`: width and height are set each by itself anyway.
pub fn of(steps: &[Step], plans: &[Plan], from: Page, unlocked: bool, hand: Hand) -> Vec<Move> {
    let mut now = Scene { page: from, panel: None, select: vec![], at: None, tabs: (0, desk::LEFT), photo: PHOTO_TABS[0], menu: None, browser: None, source: None, range: None, crop: false, unlocked, sides: false, curve: "channels/y", colour: "", wheel: "" };
    let mut out: Vec<Move> = vec![];
    for (i, (step, plan)) in steps.iter().zip(plans).enumerate() {
        let n = out.len();
        let done = step.states.as_ref().ok().filter(|_| step.more == 0 && matches!(step.fate, Fate::Done | Fate::Undone));
        let shown = done.filter(|_| plan.only.is_none());
        // what only a command does can come to something that a hand does as well
        if let Some((before, after)) = done.filter(|_| plan.only.is_some()) {
            let was = now.clone();
            let mut m = Maker { out: std::mem::take(&mut out), now: now.clone(), step: i, before, after, part: false };
            let ok = ways::find_or_begin(&mut m, step, plan, hand).is_some();
            (out, now) = (m.out, m.now);
            if !ok {
                out.truncate(n);
                now = was
            }
        }
        if let Some((before, after)) = shown {
            if let Some(t) = plan.at {
                now.at = Some(t)
            }
            let was = now.clone();
            let mut m = Maker { out: std::mem::take(&mut out), now: now.clone(), step: i, before, after, part: false };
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
                    let mut m = Maker { out: std::mem::take(&mut out), now: now.clone(), step: i, before, after, part: false };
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
            let one = Move { step: i, act, leads: false, told: false, rough: false, to, scene: now.clone(), states, last: true, tries: false, or: None, by_hand: None };
            // (what would come out otherwise by hand is shown, and nobody is told to do it)
            // (a command with what it needs chosen is in `by_command`)
            let told = done.is_some() && shown.is_none() || shown.is_some() && (matches!(one.act, Act::Press(_)) || step.tool == "photo" || !works(&one, hand) || !anywhere(&one, hand));
            out.push(if told { Move { act: Act::Whole, told, ..one } } else { one })
        }
        ways::freed(&mut out, n, hand);
        for x in &mut out[n..] {
            x.or = ways::by_key(x, hand)
        }
        if let Some(m) = out.last_mut() {
            m.last = true;
            m.leads = false;
            // to the last bit what the agent left
            if let (Some(s), Ok((_, after))) = (&mut m.states, &step.states) {
                let by_hand = matches!(&m.act, Act::Set(c) if changes::value(&s.1, c, Time::ZERO) != changes::value(after, c, Time::ZERO)) && !m.told && alike(&s.1, after);
                let was = std::mem::replace(&mut s.1, after.clone());
                m.by_hand = by_hand.then_some(was)
            }
        }
    }
    out
}
