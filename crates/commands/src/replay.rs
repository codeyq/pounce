//! What an agent did, as steps that a person can watch (the replay): the calls of the log made into runs, a run into as few steps as tell it, each with the states of the
//! project before and after it, as far as the history has them. Nothing is guessed: a state that is not there any more is said, and not shown.
//!
//! A replay is the person's: only they open one, go through it and close it (`doors::person`). It plays on a copy (`App::copy_of`), which is written nowhere.
use crate::*;
use std::sync::atomic::{AtomicU64, Ordering};

/// Calls of one program with no longer pause between them are one run, seconds.
const PAUSE: f64 = 60.0;
/// As many steps can be watched; what is more is gathered further.
pub const MOST: usize = 60;
/// Equal ones in a row from here on are told as one and the rest.
const ALIKE: usize = 3;
/// As many that got other values each are told one by one; more of them are told as the first and the rest.
const OTHERS: usize = 6;
/// A batch is opened into at most so many steps as it is; from there on those that come in turn are gathered, as calls are.
const OPENED: usize = 12;
/// Parts of a batch that name what others made are done from its beginning each time: so many at the most.
const NAMING: usize = 24;

/// A call as the log has it.
#[derive(Clone, Debug)]
pub struct Call {
    /// Its number in its session (`activity::Op::id`).
    pub n: u64,
    /// When it was over, seconds since 1970.
    pub at: f64,
    pub ms: f64,
    pub actor: String,
    pub tool: String,
    pub op: String,
    pub args: Value,
    /// It made a step of the project.
    pub changed: bool,
    pub error: Option<String>,
    pub diff: Value,
}
impl Call {
    fn of(v: &Value) -> Option<Call> {
        let (tool, args) = (v["tool"].as_str()?.to_string(), v["args"].clone());
        let (tool, args) = unwrapped(tool, args);
        Some(Call {
            n: v["n"].as_u64()?,
            at: v["at"].as_f64()?,
            ms: v["ms"].as_f64().unwrap_or(0.0),
            actor: v["actor"].as_str()?.into(),
            op: args["op"].as_str().unwrap_or("").into(),
            // (a log of an earlier version may hold what is masked now)
            args: secrets::masked(&tool, &args),
            tool,
            changed: !v["serial"].is_null(),
            error: v["error"].as_str().map(str::to_string),
            diff: v["diff"].clone(),
        })
    }
    /// It only looked.
    pub fn reads(&self) -> bool {
        !self.changed && self.error.is_none() && find(&self.tool).is_none_or(|t| t.read_only)
    }
    /// It operated the window: it pressed and typed there itself.
    pub fn pressed(&self) -> bool {
        self.tool == "ui_control" && matches!(self.op.as_str(), "act" | "script" | "gesture" | "command")
    }
}
/// What is called by another call is that: `command_run(id, args)`.
fn unwrapped(tool: String, args: Value) -> (String, Value) {
    match (tool.as_str(), args["id"].as_str()) {
        ("command_run", Some(id)) if id.contains('.') => ("ui_control".into(), json!({"op": "command", "id": id, "value": args["value"]})),
        ("command_run", Some(id)) if find(id).is_some() => (id.to_string(), if args["args"].is_object() { args["args"].clone() } else { json!({}) }),
        _ => (tool, args),
    }
}
#[derive(Clone, Debug)]
pub struct Run {
    /// What it is called by in `history op=steps`.
    pub id: String,
    /// "agent:<client>"
    pub actor: String,
    /// Oldest first.
    pub calls: Vec<Call>,
}
impl Run {
    pub fn client(&self) -> &str {
        self.actor.strip_prefix("agent:").unwrap_or(&self.actor)
    }
    pub fn at(&self) -> f64 {
        self.calls.last().map_or(0.0, |c| c.at)
    }
    /// The call of this session that has this number is in it.
    pub fn holds(&self, call: u64, since: f64) -> bool {
        self.calls.iter().any(|c| c.n == call && c.at >= since)
    }
}
/// The runs of a log, newest first.
pub fn of_log(log: &[Value]) -> Vec<Run> {
    let mut v: Vec<Run> = vec![];
    for c in log.iter().filter_map(Call::of).filter(|c| c.actor.starts_with("agent:")) {
        match v.iter_mut().rev().find(|r| r.actor == c.actor) {
            Some(r) if c.at - r.at() < PAUSE + c.ms / 1000.0 => r.calls.push(c),
            _ => v.push(Run { id: format!("run-{:x}", (c.at * 1000.0) as u64 ^ hash64(c.actor.as_bytes(), 0) >> 40), actor: c.actor.clone(), calls: vec![c] }),
        }
    }
    v.sort_by(|a, b| b.at().total_cmp(&a.at()));
    v
}
/// Those of the project that is open.
pub fn runs(app: &App) -> Vec<Run> {
    of_log(&audit::read(&app.engine.doc.snapshot()))
}
/// When this session began: numbers of calls begin anew with each.
pub fn since(app: &App) -> f64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    now - app.started.elapsed().as_secs_f64() - 1.0
}

// ------------------------------------------------------------------ steps
/// What became of a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// It stands.
    Done,
    /// It was refused, or went wrong: nothing was changed by it.
    Failed,
    /// It was taken back later.
    Undone,
    /// It did something outside of the project (a file, a render, a setting): it is told, nothing of it is done again.
    Outside,
}
impl Fate {
    pub fn id(self) -> &'static str {
        ["done", "failed", "undone", "outside"][self as usize]
    }
}
/// Why a step cannot be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gone {
    /// The history does not go back so far any more.
    Old,
    /// It was undone and something else done in its place.
    Replaced,
    /// What the history has there is not what the log says.
    Other,
}
impl Gone {
    pub fn id(self) -> &'static str {
        ["older than the history", "undone and replaced", "the history says otherwise"][self as usize]
    }
}
#[derive(Clone, Debug)]
pub struct Step {
    /// The numbers of its calls.
    pub calls: Vec<u64>,
    pub tool: String,
    pub op: String,
    /// Of its first call; secrets are masked.
    pub args: Value,
    pub fate: Fate,
    pub error: Option<String>,
    /// The name of the step in the history.
    pub label: String,
    /// It stands for so many more that are like those before it; `alike`: with the same values.
    pub more: usize,
    pub alike: bool,
    /// How many different ones they are (2: in turn).
    pub turns: usize,
    /// It is a part of one call that did several things: which, and of how many.
    pub part: Option<(usize, usize)>,
    /// The project before and after it.
    pub states: std::result::Result<(ProjectRef, ProjectRef), Gone>,
    /// The window was operated: what was pressed.
    pub pressed: bool,
}
impl Step {
    pub fn can_show(&self) -> bool {
        self.states.is_ok()
    }
}
/// What two steps have in common when they are told as one: the command, and which of its arguments are given.
fn form(tool: &str, a: &Value) -> String {
    fn names(v: &Value, out: &mut Vec<String>, deep: usize) {
        for (k, x) in v.as_object().into_iter().flatten().filter(|(k, _)| !matches!(k.as_str(), "label" | "expect_rev" | "timeline")) {
            out.push(format!("{deep}{k}"));
            if deep < 2 {
                names(x, out, deep + 1)
            }
        }
    }
    let mut v = vec![];
    names(a, &mut v, 0);
    v.sort();
    format!("{tool} {} {}", a["op"].as_str().unwrap_or(""), v.join(" "))
}
/// The same without what it is done to and where: equal ones have the same values.
fn values(v: &Value) -> Value {
    const WHERE: [&str; 22] = ["clip", "clips", "target", "targets", "ids", "id", "at", "from", "to", "start", "in", "out", "dt", "delta", "track", "tracks", "name", "label", "expect_rev", "timeline", "source", "media"];
    match v {
        Value::Object(o) => Value::Object(o.iter().filter(|(k, _)| !WHERE.contains(&k.as_str())).map(|(k, x)| (k.clone(), values(x))).collect()),
        v => v.clone(),
    }
}
/// What a call says by itself. (A mark is what it is called.)
fn worth(tool: &str, a: &Value) -> Value {
    let mut v = values(a);
    if tool == "marker" && a["name"].is_string() {
        v["name"] = a["name"].clone()
    }
    v
}
/// Before they are gathered.
struct One {
    step: Step,
    form: String,
    worth: Value,
}
/// The same value of the same thing that was set several times in a row is one step: to what it came to. (Who looks at what they did, and does it again.)
fn corrected(v: Vec<One>) -> Vec<One> {
    let sets = |o: &One| o.step.tool == "param_set" || matches!(o.step.op.as_str(), "set" | "edit" | "set_curve");
    let bare = |a: &Value| match a {
        Value::Object(o) => Value::Object(o.iter().filter(|(k, _)| !matches!(k.as_str(), "values" | "value" | "points" | "label" | "expect_rev")).map(|(k, x)| (k.clone(), x.clone())).collect()),
        x => x.clone(),
    };
    let mut out: Vec<One> = vec![];
    for o in v {
        let again = out.last().is_some_and(|l| sets(l) && l.form == o.form && l.step.fate == Fate::Done && o.step.fate == Fate::Done && l.step.part.is_none() && o.step.part.is_none() && (l.step.args.get("values"), o.step.args.get("values")) != (None, None) && bare(&l.step.args) == bare(&o.step.args));
        match (out.last_mut().filter(|_| again), &o.step.states) {
            (Some(l), Ok((_, after))) if l.step.states.is_ok() => {
                let before = l.step.states.as_ref().map(|s| s.0.clone()).map_err(|g| *g);
                let calls = [l.step.calls.clone(), o.step.calls.clone()].concat();
                let states = before.map(|b| (b, after.clone()));
                *l = One { step: Step { calls, states, ..o.step.clone() }, ..o }
            }
            _ => out.push(o),
        }
    }
    out
}
/// Equal ones are gathered: those that come in turn (a, b, a, b …) as well. `form`: what makes them equal.
fn gathered(v: Vec<One>, form: impl Fn(&One) -> String) -> Vec<One> {
    let forms: Vec<String> = v.iter().map(form).collect();
    let mut v: Vec<Option<One>> = v.into_iter().map(Some).collect();
    let (mut out, mut i) = (vec![], 0);
    while i < v.len() {
        // how many times the next 1 to 4 come again: the most of them are told at once
        let times = |p: usize| (1..).take_while(|k| i + (k + 1) * p <= forms.len() && forms[i..i + p] == forms[i + k * p..i + (k + 1) * p]).count() + 1;
        // (what is the same for all of them; what each has its own value of only where there are many)
        let same = |p: usize, t: usize| (p..t * p).all(|k| v[i + k].as_ref().zip(v[i + k % p].as_ref()).is_some_and(|(a, b)| a.worth == b.worth));
        let best = (1..=4).filter(|p| i + p <= v.len()).map(|p| (p, times(p))).filter(|(p, t)| *t >= ALIKE && (t * p > OTHERS || same(*p, *t))).max_by_key(|(p, t)| ((t - 1) * p, usize::MAX - p));
        let Some((p, t)) = best else {
            out.extend(v[i].take());
            i += 1;
            continue;
        };
        let first: Vec<One> = v[i..i + p].iter_mut().filter_map(Option::take).collect();
        let rest: Vec<One> = v[i + p..i + t * p].iter_mut().filter_map(Option::take).collect();
        i += t * p;
        // what could be shown of the rest is shown as one: from the first state to the last
        let before = rest.iter().find_map(|o| o.step.states.as_ref().ok().map(|s| s.0.clone()));
        let after = rest.iter().rev().find_map(|o| o.step.states.as_ref().ok().map(|s| s.1.clone()));
        let lead = &first[0].step;
        let why = rest.iter().find_map(|o| o.step.states.as_ref().err().copied()).unwrap_or(Gone::Old);
        let step = Step {
            calls: rest.iter().flat_map(|o| o.step.calls.clone()).collect(),
            more: rest.iter().map(|o| o.step.more.max(1)).sum::<usize>() / p,
            alike: rest.iter().enumerate().all(|(k, o)| o.worth == first[k % p].worth),
            turns: p,
            states: before.zip(after).ok_or(why),
            fate: if rest.iter().all(|o| o.step.fate == lead.fate) { lead.fate } else { Fate::Done },
            part: None,
            ..rest.last().map_or(lead, |o| &o.step).clone()
        };
        out.extend(first);
        // (nothing joins what is gathered already but the same of it)
        let form = format!("rest {}", forms[i - 1]);
        out.push(One { step, form, worth: Value::Null });
    }
    out
}
/// What somebody finds where the history and the log are laid beside each other.
struct Shelf {
    /// Serial, who, when, the name of the step.
    items: Vec<HistoryItem>,
    now: usize,
    /// The calls of this session: their number, who, and the states around them.
    ops: std::collections::HashMap<u64, (String, f64, u64, u64)>,
    /// The entries that calls of earlier sessions are matched with.
    next: usize,
}
impl Shelf {
    fn new(app: &App) -> Shelf {
        let items = app.engine.doc.history();
        let now = items.iter().position(|e| e.current).unwrap_or(0);
        let ops = app.activity.log().into_iter().map(|o| (o.id, (format!("agent:{}", o.client), o.at as f64, o.before, o.after))).collect();
        Shelf { items, now, ops, next: 0 }
    }
    /// Where in the history a call began and ended.
    fn find(&mut self, c: &Call) -> std::result::Result<(usize, usize, bool), Gone> {
        let at = |serial: u64| self.items.iter().position(|e| e.serial == serial);
        // of this session: by the states that it noted itself
        if let Some((_, _, before, after)) = self.ops.get(&c.n).filter(|o| o.0 == c.actor && (c.at - o.1 - c.ms / 1000.0).abs() < 3.0) {
            return match (at(*before), at(*after)) {
                (Some(b), Some(a)) => Ok((b, a, true)),
                _ if self.old(c) => Err(Gone::Old),
                _ => Err(Gone::Replaced),
            };
        }
        // of an earlier one: the next step of the same hand at that moment
        let fits = |e: &HistoryItem| e.actor == c.actor && e.at as f64 >= c.at - c.ms / 1000.0 - 2.0 && e.at as f64 <= c.at + 1.0;
        match (self.next.max(1)..self.items.len()).find(|i| fits(&self.items[*i])) {
            Some(i) => {
                self.next = i + 1;
                Ok((i - 1, i, false))
            }
            None if self.old(c) => Err(Gone::Old),
            None => Err(Gone::Replaced),
        }
    }
    fn old(&self, c: &Call) -> bool {
        self.items.get(1).is_none_or(|e| c.at < e.at as f64)
    }
}
/// Two states are the same work.
pub fn same(a: &Project, b: &Project) -> bool {
    let bare = |p: &Project| Project { uuid: String::new(), path: String::new(), origins: Default::default(), next_id: 0, lane: Default::default(), sealed: None, ui: Default::default(), ..p.clone() };
    std::ptr::eq(a, b) || bare(a) == bare(b)
}
/// A run as steps that can be watched. Not for the thread of the window: states may have to be read back, and batches are opened.
pub fn steps(app: &App, run: &Run) -> Vec<Step> {
    let mut shelf = Shelf::new(app);
    let doc = &app.engine.doc;
    let mut all: Vec<One> = vec![];
    for c in &run.calls {
        // what only reads is left out; what was rehearsed as well
        let inert = !c.changed && c.error.is_none();
        // (and what is asked about the log itself)
        let of_the_log = c.tool == "history" && matches!(c.op.as_str(), "list" | "log" | "export_log" | "runs" | "steps" | "replay");
        if c.reads() || of_the_log || inert && (c.args["dry_run"] == true || !outside(c)) {
            continue;
        }
        let mut step = Step { calls: vec![c.n], tool: c.tool.clone(), op: c.op.clone(), args: c.args.clone(), fate: Fate::Done, error: c.error.clone(), label: String::new(), more: 0, alike: false, turns: 1, part: None, states: Err(Gone::Old), pressed: c.pressed() };
        if c.error.is_some() || inert {
            step.fate = if inert { Fate::Outside } else { Fate::Failed };
            // (shown where the run stands at that moment)
            if let Some(s) = all.iter().rev().find_map(|o| o.step.states.as_ref().ok()) {
                step.states = Ok((s.1.clone(), s.1.clone()))
            }
        } else {
            match shelf.find(c) {
                Ok((b, a, sure)) => {
                    step.label = shelf.items[a.max(b)].label.clone();
                    step.states = match (doc.state(b), doc.state(a)) {
                        // (who made the step and when is not enough to be shown as it)
                        (Some(x), Some(y)) if !sure && c.diff.is_object() && audit::shortened(&diff::project(&x, &y)) != c.diff => Err(Gone::Other),
                        (Some(x), Some(y)) => Ok((x, y)),
                        _ => Err(Gone::Old),
                    };
                    if a > shelf.now {
                        step.fate = Fate::Undone
                    }
                }
                Err(why) => {
                    step.states = Err(why);
                    if why == Gone::Replaced {
                        step.fate = Fate::Undone
                    }
                }
            }
        }
        if c.tool == "batch" && step.fate != Fate::Failed {
            all.extend(opened(run, step))
        } else {
            all.push(one(step))
        }
    }
    // what failed or was not shown before the first state that there is stands there
    let first = all.iter().find_map(|o| o.step.states.as_ref().ok().filter(|s| !Arc::ptr_eq(&s.0, &s.1) || o.step.fate == Fate::Done).map(|s| s.0.clone())).unwrap_or_else(|| doc.snapshot());
    for o in all.iter_mut().filter(|o| matches!(o.step.fate, Fate::Failed | Fate::Outside) && o.step.states.is_err()) {
        o.step.states = Ok((first.clone(), first.clone()))
    }
    let mut all = gathered(corrected(all), |o| o.form.clone());
    // still too long to be watched: by the operation, then by the command, then neighbours
    let by: [fn(&One) -> String; 2] = [|o| format!("{} {} {}", o.step.tool, o.step.op, o.step.fate.id()), |o| format!("{} {}", o.step.tool, o.step.fate.id())];
    for f in by {
        if all.len() > MOST {
            all = gathered(all, f)
        }
    }
    let mut v: Vec<Step> = all.into_iter().map(|o| o.step).collect();
    while v.len() > MOST {
        v = halved(v)
    }
    v
}
/// The two neighbours that are least missed become one, and so on, to half as many at the most.
fn halved(v: Vec<Step>) -> Vec<Step> {
    let mut out: Vec<Step> = vec![];
    for (i, s) in v.into_iter().enumerate() {
        match out.last_mut() {
            Some(l) if i % 2 == 1 && l.fate == s.fate && s.fate == Fate::Done => {
                let states = match (&l.states, &s.states) {
                    (Ok(a), Ok(b)) => Ok((a.0.clone(), b.1.clone())),
                    (a, Err(_)) => a.clone(),
                    (Err(_), b) => b.clone(),
                };
                let calls = [l.calls.clone(), s.calls.clone()].concat();
                let more = l.more + s.more + 1;
                *l = Step { states, calls, more, alike: false, turns: 0, part: None, ..l.clone() };
            }
            _ => out.push(s),
        }
    }
    out
}
fn one(step: Step) -> One {
    // (what failed is told once for all that failed alike)
    let form = format!("{} {}", form(&step.tool, &step.args), step.fate.id());
    One { form, worth: worth(&step.tool, &step.args), step }
}
/// It did something though the project is as it was: files, renders, settings, the library.
fn outside(c: &Call) -> bool {
    let Some(t) = find(&c.tool) else { return false };
    let Ok(a) = Args::new(c.args.clone()) else { return false };
    !t.read_only && reach(t.name, &a) != (true, true) && !matches!(c.op.as_str(), "list" | "get" | "state" | "status" | "log" | "check")
}
/// A batch is opened where its parts are different things: each is a step, with the state that it left. Where running them again does not come to what the agent left,
/// and where they are all alike, it stays one step (and the rest).
fn opened(run: &Run, whole: Step) -> Vec<One> {
    let ops: Vec<(String, Value)> = whole.args["ops"].as_array().into_iter().flatten().filter_map(|o| Some(unwrapped(o["tool"].as_str()?.to_string(), o["args"].clone()))).collect();
    let Ok((before, after)) = whole.states.clone() else { return vec![one(whole)] };
    let forms: Vec<String> = ops.iter().map(|(t, a)| form(t, a)).collect();
    // (each with a value of its own is another thing, unless there are too many of them)
    let own: Vec<String> = ops.iter().zip(&forms).map(|((t, a), f)| format!("{f} {}", worth(t, a))).collect();
    let others = |f: &String| forms.iter().zip(&own).filter(|x| x.0 == f).map(|x| x.1).collect::<std::collections::BTreeSet<_>>().len();
    let forms: Vec<String> = forms.iter().zip(&own).map(|(f, o)| if others(f) <= OTHERS { o.clone() } else { f.clone() }).collect();
    // (where the next group of equal ones begins)
    let mut ends: Vec<usize> = vec![];
    for i in 1..=ops.len() {
        let alike = i < ops.len() && forms[i] == forms[i - 1];
        // of equal ones the first stands alone, and the rest is one; of two, both
        let first = i == 1 || forms[i - 1] != forms[i - 2].as_str();
        if !alike || first {
            ends.push(i)
        }
    }
    // (several things of which each is named by what others before it made: "$0.video.0")
    let naming = whole.args["ops"].to_string().contains("\"$");
    // (two that get the same are chosen together)
    let pair = ops.len() == 2 && forms[0] == forms[1] && matches!(ops[0].0.as_str(), "param_set" | "fade" | "speed" | "edit" | "track");
    if ops.len() < 2 || pair || ends.len() < 2 || ends.len() > if naming { NAMING } else { MOST } || whole.args.to_string().len() > 200_000 {
        return vec![one(whole)];
    }
    // the first part, the next one … on a copy of what was there before it; the last is compared with what is there
    let copy = App::copy_of(&before);
    let mut states: Vec<ProjectRef> = vec![];
    for (k, n) in ends.iter().enumerate() {
        let (from, at) = match k.checked_sub(1).filter(|_| !naming) {
            Some(j) => (ends[j], states[j].clone()),
            None => (0, before.clone()),
        };
        let mut a = whole.args.clone();
        a["ops"] = json!(whole.args["ops"].as_array().map(|v| &v[from..*n]));
        match again(&copy, run, &at, "batch", a) {
            Some(p) => states.push(p),
            None => return vec![one(whole)],
        }
    }
    // (in parts an agent leaves other marks of whose work it is)
    let bare = pn_model::by_ai::without;
    match states.last_mut() {
        Some(l) if same(&bare(l), &bare(&after)) => *l = after,
        _ => return vec![one(whole)],
    }
    let total = ends.len();
    let mut from = 0;
    let mut at = before;
    let mut v = vec![];
    for (k, (n, state)) in ends.into_iter().zip(states).enumerate() {
        let (tool, args) = ops[from].clone();
        let many = n - from;
        // (the first of equal ones stands before it; the second of two is told like the first)
        let rest = from > 0 && forms[from] == forms[from - 1] && many > 1;
        let alike = rest && ops[from..n].iter().all(|o| worth(&o.0, &o.1) == worth(&ops[from - 1].0, &ops[from - 1].1));
        let step = Step { op: args["op"].as_str().unwrap_or("").into(), tool, args, more: if rest || many > 1 { many } else { 0 }, alike, part: Some((k + 1, total)), states: Ok((at.clone(), state.clone())), label: String::new(), ..whole.clone() };
        // (of a few each is told; what is gathered already is joined by nothing)
        v.push(if total > OPENED && step.more == 0 { one(step) } else { One { form: format!("part {} {k} {}", whole.calls[0], step.tool), worth: Value::Null, step } });
        (from, at) = (n, state);
    }
    v
}
/// The state that a call comes to from another, on a copy.
fn again(app: &App, run: &Run, from: &Project, tool: &str, args: Value) -> Option<ProjectRef> {
    app.engine.doc.show(from);
    app.call(&Ctx { actor: &run.actor, ..Ctx::none() }, tool, args).ok()?;
    Some(app.engine.doc.snapshot())
}

// ------------------------------------------------------------------ the copy
/// Why something is not done on a copy.
pub const ON_A_COPY: &str = "this is a copy of the project to look at and to practise on: nothing leaves it (no files, renders, devices or settings). Leave the replay to do it";
impl App {
    /// The program around a copy of a project: it edits the copy and nothing else. No sound, no jobs, no files, no network, no devices, no log; nothing of it is saved. It ends with the last
    /// who has it.
    pub fn copy_of(p: &Project) -> Arc<App> {
        let engine = Engine::with(Document::copy(p));
        engine.sound.set_silent();
        // (no encoder is ever reached from it)
        engine.exporter.close();
        App::new(engine)
    }
    pub fn is_copy(&self) -> bool {
        self.engine.doc.is_copy()
    }
}
/// On a copy a call changes the copy, or it is not made.
pub(crate) fn admit(app: &App, t: &ToolDef, a: &Args) -> Result<()> {
    if t.read_only || !app.is_copy() {
        return Ok(());
    }
    let only_the_project = reach(t.name, a) == (true, true) || matches!((t.name, a.op()), ("history", "undo" | "redo" | "jump"));
    // (what looks through whole recordings takes long, and keeps what it found in files)
    let looks = t.slow_with(a.raw()) && !matches!(t.name, "photo" | "multicam");
    ensure!(only_the_project && !looks, "{ON_A_COPY}");
    Ok(())
}

// ------------------------------------------------------------------ what the person asks for
/// A call, by what somebody knows of it.
#[derive(Clone, Debug, PartialEq)]
pub enum Which {
    /// Its number in this session (`activity::Op::id`).
    Number(u64),
    /// The command and what it was given: the last one like it.
    Like(String, Value),
    /// The same as a number, and of its run only the calls from one number to another (what came of one message to the assistant).
    Within { call: u64, from: u64, to: u64 },
}
impl Which {
    /// The part of the run that is meant.
    pub fn only(&self, run: &mut Run, since: f64) {
        if let Which::Within { from, to, .. } = self {
            run.calls.retain(|c| c.at >= since && (*from..=*to).contains(&c.n))
        }
    }
    /// The run that it is in, and its number there.
    pub fn find(&self, runs: &[Run], since: f64) -> Option<(usize, u64)> {
        match self {
            Which::Number(n) | Which::Within { call: n, .. } => runs.iter().position(|r| r.holds(*n, since)).map(|i| (i, *n)),
            Which::Like(tool, args) => {
                let (tool, args) = unwrapped(tool.clone(), args.clone());
                let args = audit::short_args(&secrets::masked(&tool, &args));
                let about = activity::addresses(&args);
                // the very same; else the same operation on the same things
                let same = |c: &Call| c.tool == tool && c.args == args;
                let like = |c: &Call| c.tool == tool && c.op == args["op"].as_str().unwrap_or("") && activity::addresses(&c.args) == about;
                let last = |f: &dyn Fn(&Call) -> bool| runs.iter().enumerate().find_map(|(i, r)| r.calls.iter().rev().find(|c| f(c)).map(|c| (i, c.n)));
                last(&same).or_else(|| last(&like))
            }
        }
    }
}
/// What a replay is asked to do (by the person alone).
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    /// The run (empty: the last one), and the call or the step that it begins with.
    /// `asked`: what somebody asked for, in their own words (the conversation has them).
    Open { run: String, call: Option<Which>, step: usize, asked: String },
    /// How a command of the interface is used, or a parameter is set (its address), shown on a copy without an agent having done it.
    How { command: String, addr: String },
    Step(usize),
    Play(bool),
    Next,
    Back,
    Close,
}
/// Where the window takes it from.
#[derive(Default)]
pub struct Wishes {
    wish: Mutex<Option<Wish>>,
    /// A replay is open: which run, where it stands, of how many.
    pub now: Mutex<Option<(String, usize, usize)>>,
    count: AtomicU64,
}
impl Wishes {
    pub fn put(&self, w: Wish) {
        *self.wish.lock() = Some(w);
        self.count.fetch_add(1, Ordering::AcqRel);
    }
    pub fn take(&self) -> Option<Wish> {
        // (asked in every frame)
        if self.count.swap(0, Ordering::AcqRel) == 0 {
            return None;
        }
        self.wish.lock().take()
    }
}
/// `history op=runs`.
pub(crate) fn list(app: &App, a: &Args) -> Result<Out> {
    let all = runs(app);
    let n = a.i64("limit").unwrap_or(20) as usize;
    let one = |r: &Run| {
        let count = |f: &dyn Fn(&Call) -> bool| r.calls.iter().filter(|c| f(c)).count();
        let mut titles: Vec<(&str, usize)> = vec![];
        for c in r.calls.iter().filter(|c| c.changed) {
            let t = find(&c.tool).map_or(c.tool.as_str(), |t| t.title);
            match titles.iter_mut().find(|x| x.0 == t) {
                Some(x) => x.1 += 1,
                None => titles.push((t, 1)),
            }
        }
        json!({"run": r.id, "actor": r.actor, "at_unix": r.at().round(), "calls": r.calls.len(), "changes": count(&|c| c.changed), "failed": count(&|c| c.error.is_some()), "what": titles.iter().map(|(t, n)| if *n > 1 { format!("{t} {n}") } else { t.to_string() }).collect::<Vec<_>>()})
    };
    Ok(json!({"runs": all.len(), "shown": all.len().min(n), "entries": all.iter().take(n).map(one).collect::<Vec<_>>()}).into())
}
/// The run of this name; none is named: the last one that changed something.
pub fn named(app: &App, id: &str) -> Result<Run> {
    let all = runs(app);
    let found = if id.is_empty() { all.iter().find(|r| r.calls.iter().any(|c| c.changed)).or(all.first()) } else { all.iter().find(|r| r.id == id) };
    found.cloned().with_context(|| match id {
        "" => "no agent has done anything in this project".to_string(),
        id => format!("no run '{id}': history(op=runs) lists them"),
    })
}
/// `history op=steps`.
pub(crate) fn told(app: &App, a: &Args) -> Result<Out> {
    let run = named(app, a.str("run").unwrap_or(""))?;
    let v = steps(app, &run);
    let list: Vec<Value> = v
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let mut o = json!({"step": i + 1, "tool": s.tool, "fate": s.fate.id(), "calls": s.calls.len()});
            for (k, x) in [("op", &s.op), ("label", &s.label)] {
                if !x.is_empty() {
                    o[k] = json!(x)
                }
            }
            if s.more > 0 {
                o["like_the_one_before"] = json!(s.more)
            }
            if let Some((k, n)) = s.part {
                o["part"] = json!([k, n])
            }
            if let Some(e) = &s.error {
                o["error"] = json!(e.chars().take(200).collect::<String>())
            }
            if let Err(g) = s.states {
                o["not_shown"] = json!(g.id())
            }
            o
        })
        .collect();
    Ok(json!({"run": run.id, "actor": run.actor, "calls": run.calls.len(), "steps": list}).into())
}
/// `history op=replay`: opens, moves in and closes the replay of the window. The person's alone.
pub(crate) fn ask(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let step = a.i64("step").map(|n| n.saturating_sub(1) as usize);
    let w = match a.str("move").unwrap_or("open") {
        "open" => Wish::Open { run: a.str("run").unwrap_or("").into(), call: None, step: step.unwrap_or(0), asked: String::new() },
        "step" => Wish::Step(step.context("step is required: which one, from 1")?),
        "play" => Wish::Play(true),
        "pause" => Wish::Play(false),
        "next" => Wish::Next,
        "back" => Wish::Back,
        _ => Wish::Close,
    };
    ensure!(doors::person(app, c), "a replay is opened, moved in and closed by the person at this Mac: it stands over their work. history(op=steps, run) says what it would show");
    if let Wish::Open { run, .. } = &w {
        named(app, run)?;
    } else {
        ensure!(app.replay.now.lock().is_some(), "no replay is open: history(op=replay, run)");
    }
    app.replay.put(w);
    Ok(json!({"asked": a.str("move").unwrap_or("open")}).into())
}
