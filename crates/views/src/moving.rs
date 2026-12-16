//! What changes over time is seen changing; nothing else moves (G-81). A choice that does something in time, a preset of the library, an animation of
//! a title, a transition, is seen doing it: the pointer or the keys rest on it, then the picture of its row and the viewer play what it does at its
//! real speed, hold, and begin again. The project is not touched: the viewer shows a draft with the clip put so far along that the playhead is at that
//! moment of it, and what lies under it stands still; a transition is looked at on its cut. There is one clock: one thing moves at a time.
use crate::browser::apply;
use crate::browser::previews::{self, Make, Previews};
use crate::objects::*;
use crate::session::Session;
use pn_base::*;
use pn_engine::playback::Program;
use pn_model::*;
use pn_model::graphics;
use pn_ui::prelude::{Ui, Vec2};
use serde_json::{Value, json};
use std::sync::Arc;

type Id = pn_base::Id;
/// How long the pointer or the keys have to rest on it.
pub const REST: f64 = 0.25;
/// Pictures a second, those of a row and those of the viewer together: where there is a row, two of three are the viewer's.
pub const RATE: f64 = 30.0;
/// How long something stands between its entrance and its exit, and how long it holds at the end.
const STAND: f64 = 1.0;
const PAUSE: f64 = 0.8;
/// How long it stands before its exit, when only that is looked at.
const BEFORE: f64 = 0.4;
/// How long something is seen that runs all the time, on a clip that is there.
const RUN: f64 = 3.0;
/// A clip as it is placed.
pub const PLACED: Time = Time(FLICKS * 5);

/// What is done in the course of a clip, in seconds.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Course {
    /// Where in the clip it begins; entrance, what is shown of it standing, exit; `whole`: the length of the clip.
    pub from: f64,
    pub entry: f64,
    pub stand: f64,
    pub exit: f64,
    pub whole: f64,
    /// The state at rest: where in the clip all of it is there.
    pub rest: f64,
}
impl Course {
    /// Entrance, standing, exit; at rest it stands.
    fn new(from: f64, entry: f64, stand: f64, exit: f64, whole: f64) -> Course {
        Course { from, entry, stand, exit, whole, rest: from + entry + stand * 0.5 }
    }
    /// It moves all the time; at rest its middle is seen.
    pub fn through(whole: f64) -> Course {
        Course::new(0.0, 0.0, whole, 0.0, whole)
    }
    /// A part of a clip that is this long.
    fn part(from: f64, len: f64, whole: f64) -> Course {
        Course::new(from, 0.0, len.max(0.001), 0.0, whole)
    }
    /// It stands, at this place of the clip.
    fn still(at: f64, whole: f64) -> Course {
        Course::new(at, 0.0, 0.0, 0.0, whole)
    }
    /// The state at rest is here: a share of all of it.
    pub fn resting(self, share: f64) -> Course {
        Course { rest: self.from + self.whole * share, ..self }
    }
    /// What moves.
    fn plays(&self) -> f64 {
        self.entry + self.stand + self.exit
    }
    /// One turn: what moves, and the pause at its end.
    pub fn turn(&self) -> f64 {
        self.plays() + PAUSE
    }
    /// Where in the clip it is so long after it began, over and over.
    pub fn at(&self, u: f64) -> f64 {
        let u = u.rem_euclid(self.turn());
        let t = if u < self.entry + self.stand { self.from + u } else { self.whole - self.exit + (u - self.entry - self.stand) };
        // (the last moment, held)
        t.min(if self.exit > 0.0 { self.whole } else { self.from + self.entry + self.stand }).clamp(0.0, (self.whole - 0.001).max(0.0))
    }
    /// Where the dot on its curve is so long after it began, 0..1: along the entrance and along the exit, else along all of it.
    pub fn along(&self, u: f64) -> f64 {
        let u = u.rem_euclid(self.turn());
        let x = if self.entry + self.exit <= 0.0 {
            u / self.stand.max(1e-6)
        } else if u < self.entry {
            u / self.entry
        } else if u < self.entry + self.stand || self.exit <= 0.0 {
            1.0
        } else {
            (u - self.entry - self.stand) / self.exit
        };
        x.min(1.0)
    }
}
/// What of a title is looked at.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// All of it, as a preset.
    All,
    /// Its ways in and out; both, for what belongs to both.
    In,
    Out,
    Both,
    /// What it does while it stands.
    Hold,
    /// What it does all the time: words one by one, a roll.
    Through,
}
/// What a parameter of titles is about in time; None = nothing: it looks the same at all times.
pub fn part(d: &ParamDef) -> Option<Part> {
    Some(match (d.group, d.id) {
        ("hold", _) => Part::Hold,
        ("roll" | "words", _) => Part::Through,
        ("animation", id) if id.starts_with("anim_in") => Part::In,
        ("animation", id) if id.starts_with("anim_out") => Part::Out,
        ("animation", _) => Part::Both,
        _ => return None,
    })
}
/// What a title of this length does, of what is looked at. `words`: it is known when its words are said; without that they are not told from each other.
pub fn title(p: &ParamSet, whole: f64, words: bool, part: Part) -> Option<Course> {
    use schemas::tt;
    let sc = schemas::title();
    let (f, i) = (|k| p.f(sc, k, Time::ZERO) as f64, |k| p.i(sc, k, Time::ZERO) != 0);
    if matches!(part, Part::Through | Part::All) && (i(tt::ROLL) || words && i(tt::WORD_ANIM)) {
        return Some(Course::through(whole));
    }
    let (entry, exit) = ways(p, whole);
    let (between, hold) = ((whole - entry - exit).max(0.0), if i(tt::ANIM_HOLD) { 2.0 * f(tt::HOLD_PERIOD) } else { 0.0 });
    let c = match part {
        Part::Through => return None,
        Part::In => Course::new(0.0, entry, STAND.min(between), 0.0, whole),
        Part::Out => {
            let stand = BEFORE.min(between);
            return (exit > 0.0).then_some(Course::new(whole - exit - stand, 0.0, stand, exit, whole));
        }
        Part::Hold => return (hold > 0.0).then_some(Course::part(entry, hold.min(between), whole)),
        Part::Both => Course::new(0.0, entry, STAND.min(between), exit, whole),
        Part::All => Course::new(0.0, entry, hold.max(STAND).min(between), exit, whole),
    };
    (c.entry + c.exit > 0.0 || part == Part::All && hold > 0.0).then_some(c)
}
/// How long a title of this length comes and goes, as it is drawn: too long ones are shortened together.
fn ways(p: &ParamSet, whole: f64) -> (f64, f64) {
    use schemas::tt;
    let sc = schemas::title();
    let len = |on, d| if p.i(sc, on, Time::ZERO) != 0 { (p.f(sc, d, Time::ZERO) as f64).max(0.0) } else { 0.0 };
    let (entry, exit) = (len(tt::ANIM_IN, tt::ANIM_IN_DUR), len(tt::ANIM_OUT, tt::ANIM_OUT_DUR));
    let k = if entry + exit > whole { whole / (entry + exit) } else { 1.0 };
    (entry * k, exit * k)
}
/// Does the picture depend on the time? By the schema: it says so, and the speed at which it does, where it has one, is not nought.
fn runs(sc: &ParamSchema, speed: impl Fn(usize) -> f64) -> bool {
    // (what is nought makes it stand: a speed, grain that is matched to nothing, beams that do not shimmer, a haze without turbulence)
    sc.flags & schemas::fx_flags::ANIMATES != 0 && ["speed", "match_grain", "shimmer", "turbulence"].iter().all(|n| sc.find(n).is_none_or(|i| speed(i) != 0.0))
}
/// The same with the values that it comes with.
pub fn runs_by_itself(sc: &ParamSchema) -> bool {
    runs(sc, |i| sc.defs[i].def[0] as f64)
}
/// The same for a preset with values of its own.
fn runs_with(sc: &ParamSchema, own: &serde_json::Map<String, Value>) -> bool {
    runs(sc, |i| own.get(sc.defs[i].id).and_then(Value::as_f64).unwrap_or(sc.defs[i].def[0] as f64))
}
/// The same for something that is there.
fn runs_set(sc: &ParamSchema, p: &ParamSet, t: Time) -> bool {
    runs(sc, |i| p.f(sc, i, t) as f64)
}
/// Where a transition is seen at rest: in its middle, or at a quarter when its middle is one colour.
pub fn resting(kind: &str) -> f64 {
    if schemas::transition(kind).is_some_and(|s| s.flags & schemas::fx_flags::THROUGH_COLOR != 0) { 0.25 } else { 0.5 }
}
/// What a preset does; None = it stands still.
pub fn course(s: &Session, o: &Obj) -> Option<Course> {
    let Obj::Preset(key) = o else { return None };
    let (base, own) = apply::resolve(key);
    let (kind, id) = base.split_once(':')?;
    match kind {
        "title" => {
            let (w, h) = s.seq().map_or((16, 9), |q| (q.width, q.height));
            let mut p = pn_render::titles::preset_for(id, w, h)?;
            for (k, v) in &own {
                p.set_json(schemas::title(), k, v, None).ok()?;
            }
            title(&p, PLACED.secs(), false, Part::All)
        }
        "generator" if id.starts_with(TEMPLATE) => Some(Course::through(previews::template_length(id).secs())),
        // a graphic that comes and goes by itself; its length is fitted into its clip
        "generator" if graphics::graphic(id).is_some() => graphics::graphic(id).filter(|g| g.moves()).map(|_| Course::new(0.0, 1.0, STAND, 0.6, PLACED.secs())),
        "generator" => runs_with(schemas::generator(id)?, &own).then(|| Course::through(PLACED.secs())),
        "fx" if id.starts_with(TEMPLATE) => Some(Course::through(RUN)),
        "fx" if id == graphics::MAGNIFIER => Some(Course::new(0.0, 0.6, STAND, 0.6, s.target_clips().first().map_or(PLACED, |c| c.dur).secs())),
        "fx" => runs_with(schemas::video_fx(id)?, &own).then(|| Course::through(RUN)),
        "transition" => Some(Course::through(apply::cut(s).map_or(1.0, |c| apply::transition_length(s, c).secs())).resting(resting(id))),
        _ => None,
    }
}
/// What becomes of the picture of a clip that is looked at in time.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Under {
    /// It runs with it, from the beginning of the clip.
    Runs,
    /// The frame of the playhead stands; what is done begins where the playhead is. (One that is not there is seen from its beginning.)
    Here,
    /// The frame of the playhead stands; what is done begins at the beginning of the clip.
    Stands,
}
/// How a clip stands while an effect of it is looked at: what comes with the clip is seen from its beginning.
pub fn under(fx: &str) -> Under {
    if fx == graphics::MAGNIFIER { Under::Stands } else { Under::Here }
}
/// The clips stand alone on their tracks, so far along that the playhead (`t`) is at `tau` of them.
pub fn along(p: &ProjectRef, seq: Id, ids: &[Id], t: Time, tau: f64, under: Under) -> Option<ProjectRef> {
    let q = p.seq(seq)?;
    let tau = q.rate.snap(Time::from_secs(tau));
    let mut x = (**p).clone();
    let sq = Arc::make_mut(x.sequences.get_mut(&seq)?);
    for k in sq.video.iter_mut().chain(&mut sq.subs) {
        let Some(c) = k.clips.iter().find(|c| ids.contains(&c.id)).cloned() else { continue };
        let mut c = (*c).clone();
        if under != Under::Runs && c.has_source() {
            (c.src_in, c.freeze) = (c.source_time(t.clamp(c.start, c.end() - Time(1))), true);
        }
        match under {
            Under::Here if c.contains(t) => (c.start, c.dur) = (c.start - tau, c.dur + tau),
            _ => c.start = q.rate.snap_down(t) - tau,
        }
        (c.head, c.tail) = (None, None);
        Arc::make_mut(k).clips = vec![Arc::new(c)];
    }
    Some(Arc::new(x))
}
/// What moves in a draft.
enum What {
    /// Clips, looked at where the playhead is.
    Clips { ids: Vec<Id>, under: Under },
    /// A transition, looked at on its cut.
    Cut { from: Time, to: Time },
    /// Nothing of the picture: it is seen in its row alone.
    Row,
}
/// A draft in which the choice is made: for the viewer.
struct Draft {
    p: ProjectRef,
    seq: Id,
    what: What,
}
impl Draft {
    /// With how long the transition lasts and where it is seen at rest.
    fn cut(p: ProjectRef, at: (Id, Edge)) -> Option<(Draft, Course)> {
        let seq = p.active_sequence;
        let q = p.seq(seq)?;
        // (the end of a clip that touches the next one is the beginning of that)
        let (c, head) = pn_model::edit::home_of(q, at.0, at.1 == Edge::Head);
        let e = if head { Edge::Head } else { Edge::Tail };
        let (k, i, _) = q.find(c).filter(|x| x.0.kind == TrackKind::Video)?;
        let x = crate::timeline::transition_at(&p, k, i, e)?;
        let course = Course::through((x.to - x.from).secs()).resting(resting(&x.kind));
        Some((Draft { seq, what: What::Cut { from: x.from, to: x.to }, p }, course))
    }
    /// Of a preset: the clips of a title, a generator or an effect, or the cut that a transition goes to.
    fn preset(s: &Session, o: &Obj) -> Option<(Draft, Option<Course>)> {
        let q = s.seq()?;
        let clips: Vec<Id> = s.target_clips().iter().map(|c| c.id).take(8).collect();
        let (tool, mut a) = apply::command(s, o, &clips).ok()?;
        let fx_under = under(a["type"].as_str().unwrap_or(""));
        if tool == "place" {
            // where it is looked at, not where it would be put behind the clip that was placed last
            a["at"] = json!(format!("{}f", q.rate.to_frame_round(q.rate.snap_down(s.f.t))));
        }
        let (out, p) = s.app.draft_call(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, tool, a).ok()?;
        let (ids, under) = match tool {
            "transition" => return Draft::cut(p, apply::cut(s)?).map(|(d, c)| (d, Some(c))),
            "place" => (crate::verbs::cut::placed(&out.json), Under::Runs),
            "fx" => (s.target_clips().iter().filter(|c| c.contains(s.f.t)).map(|c| c.id).collect(), fx_under),
            _ => return None,
        };
        (!ids.is_empty()).then(|| (Draft { seq: p.active_sequence, p, what: What::Clips { ids, under } }, None))
    }
}
/// What a choice is about: what it does in time.
#[derive(Clone, Debug, PartialEq)]
pub enum About {
    /// Titles, and what of them.
    Titles(Vec<Id>, Part),
    /// Titles that the command makes.
    Made,
    /// The transition on a cut.
    Cut(Id, Edge),
    /// An effect of a clip, by its id.
    Fx(Id, Id),
    /// Something is done to clips that depends on the time, or does not (`runs`).
    Runs(Vec<Id>, bool),
    /// What a generator shows.
    Generator(Vec<Id>),
    /// How pictures come and go.
    Fades(Vec<Id>),
    /// How fast clips run: all of them, or (`here`) how their frames are made, from the playhead on.
    Speed { ids: Vec<Id>, here: bool },
    /// Moves over the length of clips.
    Moves(Vec<Id>),
    /// The stretch between two keys of a clip, in its local time; `speed`: of its speed.
    Keys { clip: Id, from: Time, to: Time, speed: bool },
    /// A curve that is about no picture (a fade of sound): seen in its row alone.
    Curve,
}
impl About {
    /// A parameter that is set on objects; None = nothing that happens in time.
    pub fn param(s: &Session, args: &Value) -> Option<About> {
        let targets: Vec<&str> = args["targets"].as_array()?.iter().filter_map(Value::as_str).collect();
        let id = args["values"].as_object()?.keys().next()?.as_str();
        let first = targets.first()?;
        let ids = |kind: &str| targets.iter().filter_map(|t| t.strip_prefix(kind)?.parse().ok()).collect::<Vec<Id>>();
        match first.split_once(':')?.0 {
            // all that is chosen of it is seen while it runs; of a sound nothing is seen
            "transition" => match s.object_at(first)? {
                Obj::Transition(c, _) if !s.is_video(c) => Some(About::Curve),
                Obj::Transition(c, e) => Some(About::Cut(c, e)),
                _ => None,
            },
            "title" => {
                let sc = schemas::title();
                Some(About::Titles(ids("title:"), part(&sc.defs[sc.find(id)?])?))
            }
            // the style of subtitle tracks, on the subtitle that is nearest
            "track" => {
                let d = schemas::title().def(id)?;
                let of = |t: &&str| if let Some(Obj::Track(i)) = s.object_at(t) { crate::inspector::title::spoken(s, i) } else { None };
                let subs: Vec<Id> = targets.iter().filter_map(of).collect();
                Some(About::Titles(subs, part(d)?))
            }
            "generator" => Some(About::Generator(ids("generator:"))),
            "fx" => match s.object_at(first)? {
                Obj::Fx(c, f) if s.is_video(c) => Some(About::Fx(c, f)),
                _ => None,
            },
            "clip" => {
                let v = ids("clip:");
                match id {
                    "generator" => Some(About::Generator(v)),
                    "fade_curve" => Some(About::Fades(v)),
                    "fade_in_curve" | "fade_out_curve" => Some(About::Curve),
                    "retime" => Some(About::Speed { ids: v, here: true }),
                    _ => None,
                }
            }
            _ => None,
        }
    }
    /// What is looked at in the draft, and what it does; no course = it stands.
    fn of(&self, p: &ProjectRef, t: Time) -> Option<(What, Option<Course>)> {
        let q = p.seq(p.active_sequence)?;
        let first = |ids: &[Id], f: &dyn Fn(&ClipRef) -> Option<Course>| ids.iter().filter_map(|i| q.clip(*i)).find_map(f);
        let clips = |ids: &[Id], under| What::Clips { ids: ids.to_vec(), under };
        Some(match self {
            About::Cut(..) | About::Made => return None,
            About::Titles(ids, part) => {
                let of = |c: &ClipRef| title(&pn_render::titles::params(q, c), c.dur.secs(), !c.words.is_empty(), *part);
                // one that stands is seen standing, not in its way in
                let stands = |c: &ClipRef| {
                    let (whole, p) = (c.dur.secs(), pn_render::titles::params(q, c));
                    let (a, b) = ways(&p, whole);
                    Some(Course::still((a + whole - b) * 0.5, whole))
                };
                (clips(ids, Under::Runs), first(ids, &of).or_else(|| first(ids, &stands)))
            }
            About::Fx(clip, fx) => {
                let runs = q.clip(*clip).and_then(|c| c.fx.iter().find(|e| e.id == *fx).map(|e| (c, e))).is_some_and(|(c, e)| schemas::video_fx(&e.kind).is_some_and(|sc| runs_set(sc, &e.params, c.local_time(t))));
                (clips(&[*clip], Under::Here), runs.then(|| Course::through(RUN)))
            }
            About::Runs(ids, runs) => (clips(ids, Under::Here), runs.then(|| Course::through(RUN))),
            About::Generator(ids) => {
                let of = |c: &ClipRef| runs_set(schemas::generator(&c.generator)?, &c.gen_params, c.local_time(t)).then(|| Course::through(c.dur.secs().min(PLACED.secs())));
                (clips(ids, Under::Runs), first(ids, &of))
            }
            About::Fades(ids) => {
                let of = |c: &ClipRef| {
                    let (whole, entry, exit) = (c.dur.secs(), c.fade_in.secs(), c.fade_out.secs());
                    (entry + exit > 0.0).then(|| Course::new(0.0, entry.min(whole), STAND.min((whole - entry - exit).max(0.0)), exit.min(whole), whole))
                };
                (clips(ids, Under::Stands), first(ids, &of))
            }
            About::Speed { ids, here } => {
                let of = |c: &ClipRef| {
                    let whole = c.dur.secs();
                    if !here {
                        return Some(Course::through(whole));
                    }
                    // frames are made where the clip has not one for every frame of the timeline
                    let own = p.media.get(&c.media).and_then(|m| m.info.video.first()).map(|v| v.rate);
                    let between = c.remap.len() > 1 || c.speed != 1.0 || own.is_some_and(|r| r != q.rate);
                    let from = (t - c.start).secs().clamp(0.0, (whole - 0.5).max(0.0));
                    between.then(|| Course::part(from, RUN.min(whole - from), whole))
                };
                (clips(ids, Under::Runs), first(ids, &of))
            }
            About::Moves(ids) => (clips(ids, Under::Stands), first(ids, &|c| Some(Course::through(c.dur.secs())))),
            About::Keys { clip, from, to, speed } => {
                let of = |c: &ClipRef| {
                    let whole = c.dur.secs();
                    let (a, b) = ((*from - c.key_origin).secs().clamp(0.0, whole), (*to - c.key_origin).secs().clamp(0.0, whole));
                    (b > a).then(|| Course::part(a, b - a, whole))
                };
                let under = if *speed { Under::Runs } else { Under::Stands };
                (clips(&[*clip], under), first(&[*clip], &of))
            }
            About::Curve => (What::Row, Some(Course::through(1.0))),
        })
    }
}
/// Pictures that were asked for: what a preview costs.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Made {
    pub rows: u64,
    pub viewer: u64,
}
/// Why something is looked at. What is nearest to the hand comes last and goes first.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum By {
    /// It was pressed and the pointer is somewhere else: it stands.
    Choice,
    /// The keys came to it.
    Keys,
    Pointer,
    /// A choice of an open list, under the pointer or under the keys.
    List,
}
struct On {
    key: String,
    by: By,
    mouse: Vec2,
    /// Since when nothing has changed; when it began to play; which of the pictures was the last.
    since: f64,
    begun: Option<f64>,
    last: i64,
    /// Where in the clip the viewer is, and the dot on its curve.
    shown: f64,
    run: Option<f32>,
    run_at: f32,
    /// What it was made from: the playhead, the state of the project, what is chosen; the draft, once it was tried; what it does.
    at: String,
    tried: bool,
    draft: Option<Draft>,
    course: Option<Course>,
    /// Asked for in this pass.
    asked: bool,
    /// It only rests there: nothing moves.
    still: bool,
}
/// What comes next: the moment in the viewer, the moment of the picture of the row, and whether it plays.
struct Step {
    tau: f64,
    row: Option<f64>,
    begun: bool,
}
struct Hush {
    key: String,
    by: By,
    gone: bool,
}
#[derive(Default)]
pub struct Moving {
    on: Option<On>,
    /// Pressed, or ended by Esc (it is not seen at all): it does not play again until something else was looked at, or nothing.
    hushed: Option<Hush>,
    /// Something was asked for in this pass.
    asked: bool,
    /// Pictures of rows that do not move any more.
    over: Vec<u64>,
    peeked: bool,
    pub made: Made,
}
fn key_of(o: &Obj) -> Option<String> {
    if let Obj::Preset(p) = o { Some(p.to_string()) } else { None }
}
fn place(key: &str) -> u64 {
    hash64(key.as_bytes(), 0x6d6f_7665)
}
/// Nothing moves by itself while something else does, or where nothing shall move.
fn quiet(ui: &Ui, s: &Session) -> bool {
    let e = &s.app.engine;
    ui.reduced_motion() || s.f.playing || e.source.is_playing() || s.dragging() || ui.dragging_any() || e.exporter.list().iter().any(|j| j.live() && !j.paused)
}
impl Moving {
    /// The picture of a row while it moves: of the row under the pointer, or the one that was chosen.
    pub fn picture(&self, s: &Session, o: &Obj, hovered: bool) -> Option<pn_gpu::Tex> {
        let on = self.on.as_ref().filter(|x| x.begun.is_some() && (hovered || x.by != By::Pointer))?;
        let key = key_of(o).filter(|k| *k == on.key)?;
        s.app.engine.thumbs.moved(place(&key))
    }
    /// Something moves, or stands, in the viewer for the row that is looked at: Esc ends it (`stop`).
    pub fn shown(&self) -> bool {
        self.on.as_ref().is_some_and(|x| x.begun.is_some())
    }
    /// What moves now.
    pub fn playing(&self) -> Option<&str> {
        self.on.as_ref().filter(|x| x.begun.is_some() && !x.still).map(|x| x.key.as_str())
    }
    /// Where the dot on the curve of its row is.
    pub fn run(&self) -> Option<f32> {
        self.on.as_ref()?.run
    }
    /// What it does.
    pub fn course(&self) -> Option<Course> {
        self.on.as_ref()?.course
    }
    /// Is a picture of a row kept that does not move any more?
    pub fn left(&self) -> usize {
        self.over.len()
    }
    fn end(&mut self, s: &Session) {
        if let Some(x) = self.on.take() {
            self.over.push(place(&x.key));
        }
        if std::mem::take(&mut self.peeked) {
            s.playback().peek(None);
        }
    }
    /// Esc: it ends, and begins again when something else was looked at. False = nothing moved.
    pub fn stop(&mut self, s: &Session) -> bool {
        let Some((key, by)) = self.on.as_ref().filter(|x| x.begun.is_some()).map(|x| (x.key.clone(), x.by)) else { return false };
        self.end(s);
        self.hushed = Some(Hush { key, by, gone: true });
        true
    }
    /// After each pass of the interface: what was not asked for any more is over.
    pub fn after(&mut self, s: &Session) {
        // a picture that was being made when its row was left
        self.over.retain(|p| s.app.engine.thumbs.forget(*p));
        if !std::mem::take(&mut self.asked) {
            self.hushed = None;
        }
        match &mut self.on {
            Some(x) if x.asked => x.asked = false,
            _ => self.end(s),
        }
    }
    /// Takes it up in this pass: false when something nearer to the hand is looked at, or it was ended.
    fn take(&mut self, ui: &Ui, s: &Session, key: &str, by: By) -> bool {
        self.asked = true;
        if let Some(h) = &self.hushed {
            if h.key != key || h.by != by {
                self.hushed = None;
            } else if h.gone {
                return false;
            }
        }
        let (now, mouse) = (ui.time(), ui.input.mouse);
        if let Some(x) = &self.on {
            if x.key != key && x.by > by {
                return false;
            }
        }
        if self.on.as_ref().is_none_or(|x| x.key != key || x.by != by) {
            self.end(s);
            self.on = Some(On { key: key.into(), by, mouse, since: now, begun: None, last: -1, shown: f64::NAN, run: None, run_at: 0.0, at: String::new(), tried: false, draft: None, course: None, asked: false, still: false });
        }
        if ui.input.pressed.is_some() {
            self.hushed = Some(Hush { key: key.into(), by, gone: false });
        }
        true
    }
    /// The pointer rests on something that is shown after a rest, and stands: it has rested long enough.
    pub fn rests(&mut self, ui: &mut Ui, s: &Session, key: &str) -> bool {
        if !self.take(ui, s, key, By::Pointer) {
            return false;
        }
        let (now, mouse, hushed) = (ui.time(), ui.input.mouse, self.hushed.is_some());
        let Some(x) = &mut self.on else { return false };
        (x.asked, x.still) = (true, true);
        if hushed || s.f.playing || s.app.engine.source.is_playing() || s.dragging() || ui.dragging_any() {
            (x.since, x.begun) = (now, None);
        } else if x.begun.is_none() {
            if (x.mouse - mouse).len() > 2.0 {
                (x.mouse, x.since) = (mouse, now);
            }
            if now - x.since >= REST - 1e-6 {
                x.begun = Some(now);
            } else {
                ui.repaint_after((REST - (now - x.since)) as f32 + 0.001);
            }
        }
        x.begun.is_some()
    }
    /// A step of the clock; None = nothing is seen: something is played or dragged.
    fn step(&mut self, ui: &mut Ui, s: &Session, rows: bool) -> Option<Step> {
        let (now, mouse, still) = (ui.time(), ui.input.mouse, quiet(ui, s));
        let hushed = self.hushed.is_some();
        let x = self.on.as_mut()?;
        if s.f.playing || s.dragging() || ui.dragging_any() {
            (x.since, x.begun) = (now, None);
            return None;
        }
        let course = x.course.unwrap_or(Course::still(STAND * 0.5, PLACED.secs()));
        if still || hushed || course.plays() <= 0.0 || x.by == By::Choice {
            (x.since, x.begun) = (now, None);
        } else if x.begun.is_none() {
            if x.by >= By::Pointer && (x.mouse - mouse).len() > 2.0 {
                (x.mouse, x.since) = (mouse, now);
            }
            if now - x.since >= REST - 1e-6 {
                (x.begun, x.last) = (Some(now), -1);
            } else {
                ui.repaint_after((REST - (now - x.since)) as f32 + 0.001);
            }
        }
        // one picture for each thirtieth of a second, and one in a pass: of the viewer, of the viewer, of the row
        let (mut tau, mut row) = (course.rest, None);
        x.run = None;
        if let Some(begun) = x.begun {
            let k = ((now - begun) * RATE + 1e-6) as i64;
            let here = course.at(now - begun);
            tau = if x.shown.is_nan() || x.last < 0 { here } else { x.shown };
            if k != x.last {
                x.last = k;
                x.run_at = course.along(now - begun) as f32;
                if rows && k % 3 == 2 { row = Some(here) } else { tau = here }
            }
            x.run = Some(x.run_at);
            let next = begun + (k + 1) as f64 / RATE;
            ui.repaint_after((next - now).max(0.0) as f32 + 0.0005);
        }
        Some(Step { tau, row, begun: x.begun.is_some() })
    }
    /// A preset of a library, under the pointer or chosen by the keys; once per pass, after the rows. `pv`: where there is a picture of its row.
    pub fn preset(&mut self, ui: &mut Ui, s: &mut Session, pv: Option<&Previews>, o: &Obj, by: By) {
        if apply::off(ui, o) {
            return;
        }
        let key = key_of(o).unwrap_or_else(|| format!("{o:?}"));
        if !self.take(ui, s, &key, by) {
            return;
        }
        let at = at(s, o);
        let Some(x) = &mut self.on else { return };
        x.asked = true;
        if x.at != at {
            (x.at, x.tried, x.draft, x.shown, x.course) = (at, false, None, f64::NAN, course(s, o));
        }
        // what stands still is placed all the same: it is seen where it is looked at
        let placed = ["title:", "generator:"].iter().any(|k| base(&key).starts_with(k));
        if x.course.is_none() && !placed {
            // an effect that stands is seen with what was before
            s.split_asked |= base(&key).starts_with("fx:");
            return apply::preview(s, ui, o);
        }
        let Some(step) = self.step(ui, s, pv.is_some()) else { return };
        // until it moves, an effect is seen as it will be at the playhead
        if !step.begun && base(&key).starts_with("fx:") {
            s.split_asked = true;
            return apply::preview(s, ui, o);
        }
        let Some(x) = &mut self.on else { return };
        if !std::mem::replace(&mut x.tried, true) {
            if let Some((d, c)) = Draft::preset(s, o) {
                (x.draft, x.course) = (Some(d), c.or(x.course));
            }
        }
        if let (Some(u), Some(pv), Some(course)) = (step.row, pv, x.course) {
            let h = (crate::browser::library::PICTURE.1 * ui.draw.scale).ceil() as u32;
            if let Some((h, make)) = pv.moment(s, o, h, u, &course) {
                self.made.rows += self.ask(s, &key, h, make) as u64;
            }
        }
        if self.on.as_ref().is_some_and(|x| x.draft.is_none()) {
            // there is no cut between pictures: nothing is named that is not seen. Else a still of it, as it would be done.
            return if base(&key).starts_with("transition:") {} else { apply::preview(s, ui, o) };
        }
        let name = apply::name(s, o);
        self.show(ui, s, &name, step);
    }
    /// A choice of an open list that does something in time. False = it stands still, or cannot be made.
    pub fn choice(&mut self, ui: &mut Ui, s: &mut Session, name: &str, tool: &str, args: &Value, about: Option<&About>) -> bool {
        let key = format!("{tool}|{args}");
        if self.on.as_ref().is_some_and(|x| x.key == key && x.asked) {
            // (each table of the panel asks)
            return self.on.as_ref().is_some_and(|x| x.course.is_some());
        }
        if !self.take(ui, s, &key, By::List) {
            return true;
        }
        let at = format!("{}|{}", s.f.rev, s.f.t.0);
        let Some(x) = &mut self.on else { return true };
        x.asked = true;
        if x.at != at {
            (x.at, x.tried, x.draft, x.shown, x.course) = (at, true, None, f64::NAN, None);
            let Some(about) = about else { return false };
            let Ok((_, p)) = s.app.draft_call(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, tool, args.clone()) else { return false };
            let made;
            let about = match about {
                About::Made => {
                    let was = |id: Id| s.f.p.active().is_some_and(|q| q.clip(id).is_some());
                    let new = p.active().map_or(vec![], |q| q.video.iter().flat_map(|t| &t.clips).filter(|c| c.kind == pn_model::ClipKind::Title && !was(c.id)).map(|c| c.id).collect());
                    made = About::Titles(new, Part::All);
                    &made
                }
                a => a,
            };
            if let About::Cut(c, e) = about {
                if let Some((d, c)) = Draft::cut(p, (*c, *e)) {
                    (x.draft, x.course) = (Some(d), Some(c));
                }
            } else if let Some((what, c)) = about.of(&p, s.f.t) {
                (x.draft, x.course) = (Some(Draft { seq: p.active_sequence, what, p }), c);
            }
        }
        if x.course.is_none() || x.draft.is_none() {
            return false;
        }
        if let Some(step) = self.step(ui, s, false) {
            self.show(ui, s, name, step);
        }
        true
    }
    fn ask(&self, s: &Session, key: &str, h: u32, make: Make) -> bool {
        s.app.engine.thumbs.moving(place(key), h, make)
    }
    /// The viewer, at this moment.
    fn show(&mut self, ui: &mut Ui, s: &mut Session, name: &str, step: Step) {
        let Some(x) = &mut self.on else { return };
        if s.over(&x.key) {
            if std::mem::take(&mut self.peeked) {
                s.playback().peek(None);
            }
            return;
        }
        let Some(d) = &x.draft else { return };
        let here = format!("{}|{}", x.key, x.at);
        let same = x.shown == step.tau && s.previews(&x.key);
        x.shown = step.tau;
        match &d.what {
            What::Clips { .. } if same => return s.hover_shown(ui, name, &here, &x.key, None),
            What::Row => return,
            What::Clips { ids, under } => {
                let Some(p) = along(&d.p, d.seq, ids, s.f.t, step.tau, *under) else { return };
                s.hover_shown(ui, name, &here, &x.key, Some(Program { project: p, seq: d.seq }));
            }
            What::Cut { from, to } => {
                let program = (!s.previews(&x.key)).then(|| Program { project: d.p.clone(), seq: d.seq });
                s.hover_shown(ui, name, &here, &x.key, program);
                let last = (*to - s.rate().frame_dur()).max(*from);
                let t = s.rate().snap_down((*from + Time::from_secs(step.tau)).min(last)).max(Time::ZERO);
                if self.peeked && s.playback().peeked() == Some(t) {
                    return;
                }
                s.playback().peek(Some(t));
                self.peeked = true;
            }
        }
        self.made.viewer += step.begun as u64;
    }
}
/// What a draft of a preset depends on.
fn at(s: &Session, o: &Obj) -> String {
    let q = s.seq().map(|q| q.id);
    match o {
        Obj::Preset(k) if base(k).starts_with("transition:") => format!("{}|{:?}|{q:?}|{:?}", s.f.rev, s.f.t.0, apply::cut(s).map(|c| (c.0, c.1.id()))),
        Obj::Preset(k) if base(k).starts_with("fx:") => format!("{}|{}|{q:?}|{:?}", s.f.rev, s.f.t.0, s.target_clips().iter().map(|c| c.id).collect::<Vec<_>>()),
        _ => format!("{}|{}|{q:?}", s.f.rev, s.f.t.0),
    }
}
fn base(key: &str) -> String {
    apply::resolve(key).0
}
impl Session {
    /// The pointer on a node of a grade: after a rest the picture without it, by the viewer alone (G-81).
    pub fn hover_node(&mut self, ui: &mut Ui, name: &str, owner: Id, node: Id) {
        let key = format!("without/{owner}/{node}");
        let mut m = std::mem::take(&mut self.moving);
        let rests = m.rests(ui, self, &key);
        self.moving = m;
        if rests {
            self.lacks = Some((owner, node));
            if self.without != self.lacks {
                self.without = self.lacks;
                ui.repaint();
            }
            self.name_preview(name, &key);
        }
    }
    /// The pointer rests on what takes time to be read.
    pub fn rests_on(&mut self, ui: &mut Ui, key: &str) -> bool {
        let mut m = std::mem::take(&mut self.moving);
        let rests = m.rests(ui, self, key);
        self.moving = m;
        rests
    }
    /// A preset of a library that is looked at: seen in the viewer, and moving when it moves (G-81).
    pub fn hover_preset(&mut self, ui: &mut Ui, pv: Option<&Previews>, o: &Obj, by: By) {
        let mut m = std::mem::take(&mut self.moving);
        m.preset(ui, self, pv, o, by);
        self.moving = m;
    }
    /// A choice of an open list: seen in the viewer, and moving when it does something in time (G-81).
    pub fn hover_choice(&mut self, ui: &mut Ui, name: &str, key: &str, tool: &str, args: Value, about: Option<About>) {
        let mut m = std::mem::take(&mut self.moving);
        let moves = m.choice(ui, self, name, tool, &args, about.as_ref());
        self.moving = m;
        if !moves {
            self.split_asked |= matches!(about, Some(About::Fx(..)));
            self.hover_preview(ui, name, key, tool, args);
        }
    }
}
/// Commands that are one of several choices in a menu or in the palette: what they would do is looked at before they are chosen.
pub fn looked_at(id: &str) -> bool {
    let one_of = |p: &str| id.starts_with(p);
    (one_of("ramp.") || one_of("crop.r") && id != "crop.reset" || one_of("favourite.") || one_of("pip.") || one_of("collage.") || one_of("pan.") && !["pan.rects", "pan.clear"].contains(&id)) || crate::verbs::keyframe::INTERP.contains(&id) || again(id)
}
fn again(id: &str) -> bool {
    crate::verbs::keyframe::AGAIN.iter().any(|a| a.0 == id)
}
impl Session {
    /// What something that runs commands would run, and not a thing more: the calls in their order.
    pub fn dry(&mut self, f: impl FnOnce(&mut Session)) -> Vec<(String, Value)> {
        self.dry = Some(vec![]);
        f(self);
        self.dry.take().unwrap_or_default()
    }
    /// A command of a menu or of the palette under the pointer, or a choice of a menu that runs commands.
    pub fn hover_command(&mut self, ui: &mut Ui, name: &str, key: &str, f: impl FnOnce(&mut Session, &mut Ui), about: impl FnOnce(&Session, &str, &Value) -> Option<About>) {
        let at = format!("{key}|{}|{}|{:?}", self.f.rev, self.f.t.0, self.sel.to_vec());
        if self.looked.as_ref().is_none_or(|l| l.0 != at) {
            let calls = self.dry(|s| f(s, ui));
            let call = match calls.len() {
                0 => None,
                1 => calls.into_iter().next(),
                _ => Some(("batch".to_string(), json!({"ops": calls.iter().map(|(t, a)| json!({"tool": t, "args": a})).collect::<Vec<_>>()}))),
            };
            let call = call.map(|(t, a)| {
                let x = about(self, &t, &a);
                (t, a, x)
            });
            self.looked = Some((at, call));
        }
        if let Some((_, Some((tool, args, about)))) = self.looked.clone() {
            self.hover_choice(ui, name, key, &tool, args, about);
        }
    }
    /// What is lit in an open menu, or in the palette: a command that is a choice among others.
    pub fn hover_verb(&mut self, ui: &mut Ui, id: &str) {
        // choices of a clip that are no commands of their own: its versions and angles
        let numbered = |p: &str| id.strip_prefix(p).is_some_and(|n| n.parse::<u32>().is_ok());
        if numbered("version.") || numbered("tl.angle.") {
            let Some(Obj::Clip(c)) = self.sel.lead.clone().or_else(|| self.sel.iter().last().cloned()) else { return };
            let name = self.name(&Obj::Clip(c));
            let run = |s: &mut Session, ui: &mut Ui| {
                crate::menus::clip_choice(s, ui, c, id);
            };
            return self.hover_command(ui, &name, id, run, |_, _, _| None);
        }
        if !looked_at(id) || ui.cmds.reason(id).is_some() {
            return;
        }
        let name = ui.cmds.label(id);
        let run = |s: &mut Session, ui: &mut Ui| {
            crate::verbs::run(s, ui, id, pn_ui::prelude::CmdPhase::Press);
        };
        self.hover_command(ui, &name, id, run, |s, tool, args| about_command(s, id, tool, args));
    }
}
/// What a command does in time.
fn about_command(s: &Session, id: &str, tool: &str, args: &Value) -> Option<About> {
    let ids = || -> Vec<Id> {
        let one = pn_commands::id_of(&args["clip"]);
        args["clips"].as_array().into_iter().flatten().filter_map(pn_commands::id_of).chain(one).collect()
    };
    if crate::verbs::keyframe::INTERP.contains(&id) {
        return crate::verbs::keyframe::stretch(s).map(|(clip, from, to, speed)| About::Keys { clip, from, to, speed });
    }
    if again(id) {
        return crate::verbs::keyframe::whole(s).map(|(clip, from, to)| About::Keys { clip, from, to, speed: false });
    }
    match tool {
        "speed" => Some(About::Speed { ids: ids(), here: false }),
        "pan_zoom" => Some(About::Moves(ids())),
        _ => None,
    }
}
/// The clip alone, for the picture of a row: a title or a generator `tau` after its beginning.
pub fn alone(kind: &str, id: &str, own: &serde_json::Map<String, Value>) -> Option<Clip> {
    let mut c = match kind {
        "title" => previews::title(id)?,
        _ => previews::generator(id)?,
    };
    let sc = if kind == "title" { schemas::title() } else { schemas::generator(id)? };
    for (k, v) in own {
        c.gen_params.set_json(sc, k, v, None).ok()?;
    }
    c.dur = PLACED;
    Some(c)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_course_of_a_preset() {
        let c = Course::new(0.0, 1.2, 1.0, 0.6, 5.0);
        // in, standing, out, held, and again
        for (u, t) in [(0.0, 0.0), (0.6, 0.6), (1.2, 1.2), (2.1, 2.1), (2.2, 4.4), (2.5, 4.7), (2.9, 4.999), (3.5, 4.999), (3.61, 0.01), (4.2, 0.6)] {
            assert!((c.at(u) - t).abs() < 2e-3, "{u}: {} for {t}", c.at(u));
        }
        assert!((c.turn() - 3.6).abs() < 1e-9 && (c.rest - 1.7).abs() < 1e-9);
        // without an exit it stands while it holds
        let c = Course::new(0.0, 1.2, 1.0, 0.0, 5.0);
        assert!((c.at(2.6) - 2.2).abs() < 1e-9 && c.at(3.01) < 0.011);
        let c = Course::through(5.0);
        assert!((c.at(4.0) - 4.0).abs() < 1e-9 && c.at(5.5) > 4.99 && (c.at(6.3) - 0.5).abs() < 1e-9);
    }
    /// Ways that are too long for a clip are shortened together, as they are drawn.
    #[test]
    fn ways_that_are_too_long() {
        let sc = schemas::title();
        let mut p = ParamSet::default();
        for (k, v) in [("anim_in", json!("fade")), ("anim_in_dur", json!(3.0)), ("anim_out", json!("fade")), ("anim_out_dur", json!(1.0))] {
            p.set_json(sc, k, &v, None).unwrap();
        }
        let c = title(&p, 2.0, false, Part::All).unwrap();
        assert!((c.entry - 1.5).abs() < 1e-9 && (c.exit - 0.5).abs() < 1e-9 && c.stand < 1e-9, "{c:?}");
        let c = title(&p, 2.0, false, Part::Out).unwrap();
        assert!((c.from - 1.5).abs() < 1e-9 && (c.exit - 0.5).abs() < 1e-9, "{c:?}");
        let c = title(&p, 8.0, false, Part::All).unwrap();
        assert!((c.entry, c.stand, c.exit) == (3.0, 1.0, 1.0), "{c:?}");
    }
    /// An effect moves on a picture that stands: further along in the clip, with the frame of the playhead, whatever the clip's speed; a move over
    /// the clip begins at its beginning; what runs runs with its picture.
    #[test]
    fn the_picture_of_an_effect_stands() {
        for speed in [1.0, 0.25, 3.0] {
            let mut p = Project::default();
            let rate = FrameRate::new(25, 1);
            let c = Clip { id: p.new_id(), media: 7, start: Time::SECOND * 2, dur: Time::SECOND * 3, src_in: Time::SECOND * 10, speed, ..Default::default() };
            let (id, t) = (c.id, Time::SECOND * 4 + rate.frame_dur() * 20);
            let k = Track { id: p.new_id(), clips: vec![Arc::new(c.clone())], ..Default::default() };
            let seq = p.add_sequence(Sequence { rate, video: vec![Arc::new(k)], ..Default::default() });
            let p = Arc::new(p);
            let at = |under| along(&p, seq, &[id], t, 1.2, under).unwrap().seq(seq).unwrap().clip(id).unwrap().clone();
            let on = rate.snap(Time::from_secs(1.2));
            let d = at(Under::Here);
            assert!(d.contains(t), "it is still under the playhead");
            assert_eq!(d.local_time(t) - c.local_time(t), on, "so far along");
            assert_eq!(d.source_time(t), c.source_time(t), "the same frame");
            let d = at(Under::Stands);
            assert_eq!((d.local_time(t) - d.local_time(d.start), d.source_time(t)), (on, c.source_time(t)), "from its beginning, the same frame");
            let d = at(Under::Runs);
            assert_eq!((d.local_time(t) - d.local_time(d.start), d.source_time(t)), (on, c.source_time(c.start + on)), "its picture runs");
        }
    }
    #[test]
    fn what_moves_and_what_stands() {
        let of = |id: &str| title(&pn_render::titles::preset_for(id, 16, 9).unwrap(), 5.0, false, Part::All);
        assert_eq!(of("basic"), None);
        assert_eq!(of("subtitle"), None);
        let t = of("typewriter").unwrap();
        assert!((t.entry - 1.2).abs() < 1e-6 && t.exit == 0.0, "{t:?}");
        assert_eq!(of("credits"), Some(Course::through(5.0)), "a roll is the whole clip");
        for p in schemas::TITLE_PRESETS {
            if let Some(c) = of(p.id) {
                assert!(c.entry + c.stand + c.exit <= c.whole + 1e-9 && c.turn() > 1.0, "{}: {c:?}", p.id);
                // at rest all of it is there: behind the entrance, before the exit
                assert!(c.rest >= c.entry && c.rest <= c.whole - c.exit, "{}: {c:?}", p.id);
            }
        }
    }
}
