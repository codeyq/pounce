//! Macros: commands that are recorded as they run, kept as a script that people can read and change, and run again with other values. Objects
//! that a step made are named by the step ("$2.video.0"), not by the number they happened to get.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "macro", title: "Macros", zh: "宏", core: false, ro: false, destr: false, idem: false, ops: &["record", "stop", "cancel", "state", "list", "get", "set", "run", "rename", "remove", "export", "import"],
            desc: "Commands recorded as a script. op=record starts (what people, agents and scripts do from now on is recorded, but not what only looks) ; stop(name, note?) keeps it ; cancel forgets it ; state ; list ; get(name) the script: steps [{tool, args}], params [{name, default, about}] ; set(name, steps?, params?, note?) changes or makes one; \"{name}\" in an argument is a parameter, \"$1.video.0\" the result of step 1 (from 0) ; run(name, values?, hash?) as one undoable step where every command can be taken back, else step by step (dry_run=true rehearses); with the hash of get only as it was read ; rename(name, to), remove(name), export(name, path), import(path, name?).",
            schema: || obj(json!({"name": st("Macro."), "to": st("New name."), "note": st("What it is for."), "values": free("Values of parameters."), "steps": objs("[{tool, args}]"), "params": objs("[{name, default, about}]"), "hash": st("run: of what was read (get); another one is not run."), "path": st("File."), "overwrite": boolean("Replace an existing file.")})), run }.into(),
    ]
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Macro {
    pub format: String,
    pub version: u32,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Who made it, or changed it last: what needs a right is done in that name ("": of before 0.4, nobody knows).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub by: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<Param>,
    pub steps: Vec<Step>,
    /// What the things were that its steps name, when it was made (`meant`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub means: crate::meant::Means,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Param {
    pub name: String,
    pub default: Value,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub about: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    pub tool: String,
    pub args: Value,
}
const FORMAT: &str = "pounce-macro";
/// The version since which a macro says contrast and saturation of a node as they are said now (G-52a). One of before says the factor that the
/// file keeps, and runs so (`pn_model::spoken::as_of_04`). Written only where the macro speaks of them (`speaks`): every other one is 1, which 0.4.x reads,
/// and does the same in both (as the controls of surfaces, `control::map`).
const NUMBERS: u32 = 2;
/// A macro whose steps or parameters name a contrast or a saturation (any of those names: which object an address means is known only when it runs), or
/// whose steps take a value that is given when it runs, or the result of a step before, where it may be one: a parameter (`"values": "{values}"`) or a
/// result (`"$0.values"`) anywhere but where an argument says which thing, where or what it is called (`WHICH`).
fn speaks(m: &Macro) -> bool {
    let text = json!([m.params, m.steps]).to_string();
    text.contains("contrast") || text.contains("saturation") || m.steps.iter().any(|s| given(m, &s.args, ""))
}
/// Arguments that say which thing, where or what it is called: what is given there when a macro runs is never a contrast or a saturation.
const WHICH: &[&str] = &["op", "clip", "clips", "node", "nodes", "timeline", "media", "ids", "id", "target", "track", "tracks", "group", "bin", "comp", "kind", "at", "name", "path", "folder"];
/// A value of `v` (under the key `key`) is given when the macro runs, where it may be a contrast or a saturation.
fn given(m: &Macro, v: &Value, key: &str) -> bool {
    match v {
        Value::String(s) if !WHICH.contains(&key) => {
            let result = s.starts_with('$') && s[1..].starts_with(|c: char| c.is_ascii_digit());
            result || m.params.iter().any(|p| s.contains(&format!("{{{}}}", p.name)))
        }
        Value::Array(l) => l.iter().any(|x| given(m, x, key)),
        Value::Object(o) => o.iter().any(|(k, x)| given(m, x, k)),
        _ => false,
    }
}
/// The version that it is written in: 1 where the numbers of 0.4 and of now are the same for it.
fn version_of(m: &Macro) -> u32 {
    if m.version >= NUMBERS && !speaks(m) { 1 } else { m.version.max(1) }
}
const MAX_STEPS: usize = 500;
// ------------------------------------------------------------------ recording
struct Seen {
    by: String,
    tool: &'static str,
    args: Value,
    result: Value,
    /// Step of the history that a drag is making; it is gone when the drag was taken back.
    drag: Option<u64>,
}
/// What is being recorded, and who has begun it: it is theirs to end.
struct Recording {
    app: usize,
    by: String,
    seen: Vec<Seen>,
}
/// One recording per application (there may be several in one process: tests, scripts).
static RECORDING: Mutex<Vec<Recording>> = Mutex::new(vec![]);
static ANY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn key(app: &App) -> usize {
    app as *const App as usize
}
/// Tools that only look, or steer what is shown.
fn passive(t: &ToolDef, op: &str) -> bool {
    t.read_only
        || matches!(t.name, "macro" | "help" | "ui_control" | "command_run" | "job" | "review" | "perf_stats")
        || matches!(op, "list" | "get" | "state" | "status" | "info" | "check" | "presets" | "fonts" | "formats" | "lists" | "plan" | "validate" | "versions")
}
/// Somebody records, perhaps in another application of this process.
pub(crate) fn recording() -> bool {
    ANY.load(std::sync::atomic::Ordering::Acquire)
}
/// A command ran (the outermost one, with success).
pub(crate) fn ran(app: &App, by: &str, t: &'static ToolDef, a: &Args, result: &Value) {
    // what a drag does is told by `dragged`, when it is in the history
    if !recording() || a.bool("dry_run") == Some(true) || app.engine.doc.gesture_base().is_some() {
        return;
    }
    note(app, by, t, a.raw().clone(), a.op(), result, None);
}
/// A command ran as a part of a drag.
pub(crate) fn dragged(app: &App, tool: &str, args: Value, result: &Value) {
    let Some(t) = find(tool) else { return };
    let op = args["op"].as_str().unwrap_or("").to_string();
    note(app, "person", t, args, &op, result, Some(app.engine.doc.position().1));
}
fn note(app: &App, by: &str, t: &'static ToolDef, args: Value, op: &str, result: &Value, drag: Option<u64>) {
    if passive(t, op) {
        return;
    }
    // (a secret is recorded nowhere: the step keeps its place, whoever runs it again gives it: `secrets`)
    let (mut args, result) = (crate::secrets::masked(t.name, &args), &crate::secrets::masked(t.name, result));
    let mut all = RECORDING.lock();
    let Some(v) = all.iter_mut().find(|r| r.app == key(app)).map(|r| &mut r.seen) else { return };
    if let Some(o) = args.as_object_mut() {
        o.remove("expect_rev");
    }
    // a drag is one step: its last value
    if let (Some(d), Some(l)) = (drag, v.last_mut()) {
        if l.drag == Some(d) && l.tool == t.name {
            (l.args, l.result) = (args, result.clone());
            return;
        }
    }
    let by = crate::doors::maker_of(app, by);
    v.push(Seen { by, tool: t.name, args, result: result.clone(), drag });
}
/// Where an object stands in a result: "video.0". Numbers are of one object in the whole project, "title:7" is of "clip:7".
fn place_of(v: &Value, id: &str, at: &str) -> Option<String> {
    let join = |k: &str| if at.is_empty() { k.to_string() } else { format!("{at}.{k}") };
    match v {
        Value::String(s) if is_id(s) && number(s) == number(id) => Some(at.to_string()),
        Value::Array(l) => l.iter().enumerate().find_map(|(i, x)| place_of(x, id, &join(&i.to_string()))),
        // what a diff says is not a result
        Value::Object(o) => o.iter().filter(|(k, _)| *k != "diff" && *k != "warnings").find_map(|(k, x)| place_of(x, id, &join(k))),
        _ => None,
    }
}
const KINDS: &[&str] = &["clip", "title", "gen", "mixer", "media", "timeline", "bin", "marker", "fx", "afx", "still", "job", "group", "window", "track"];
/// What stands at a place of a result.
fn at<'a>(v: &'a Value, place: &str) -> Option<&'a Value> {
    place.split('.').try_fold(v, |v, k| match k.parse::<usize>() {
        Ok(n) if v.is_array() => v.get(n),
        _ => v.get(k),
    })
}
fn is_id(s: &str) -> bool {
    s.split_once(':').is_some_and(|(k, n)| KINDS.contains(&k) && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}
fn number(s: &str) -> &str {
    s.split_once(':').map_or("", |x| x.1)
}
fn refer(v: &mut Value, earlier: &[Seen]) {
    match v {
        Value::String(s) if is_id(s) => {
            if let Some((i, p, same)) = earlier.iter().enumerate().find_map(|(i, e)| place_of(&e.result, s, "").map(|p| (i, p.clone(), at(&e.result, &p).and_then(Value::as_str) == Some(s.as_str())))) {
                // another view of the object that was made: "title:$0.clip"
                let kind = if same { "" } else { &s[..s.find(':').map_or(0, |n| n + 1)] };
                *s = format!("{kind}${i}.{p}");
            }
        }
        Value::Array(l) => l.iter_mut().for_each(|x| refer(x, earlier)),
        Value::Object(o) => o.values_mut().for_each(|x| refer(x, earlier)),
        _ => {}
    }
}
fn recorded(app: &App, mut seen: Vec<Seen>) -> Vec<Step> {
    let alive: Vec<u64> = app.engine.doc.history().iter().map(|h| h.serial).collect();
    seen.retain(|s| s.drag.is_none_or(|d| alive.contains(&d)));
    (0..seen.len())
        .map(|i| {
            let mut args = seen[i].args.clone();
            refer(&mut args, &seen[..i]);
            // what can be named by what is made, is; a result that nobody needs is not kept
            Step { tool: seen[i].tool.into(), args }
        })
        .collect()
}
// ------------------------------------------------------------------ files
fn folder() -> PathBuf {
    support_dir().join("Macros")
}
/// What `get` says of a macro of 0.4.x.
const OF_04: &str = "of 0.4: its steps say contrast and saturation of a node as the factor that the project file keeps (1 = as it is, 0 = none, 1.2 = a fifth more), and run so; steps that are set anew are read in the numbers of now (0 = as it is, -100 = none, 20 = a fifth more)";
fn file(name: &str) -> PathBuf {
    folder().join(format!("{}.json", pn_engine::carry::clean(name)))
}
impl Macro {
    /// The mark of what it does.
    pub fn hash(&self) -> String {
        // (the same steps in the numbers of 0.4.x do something else)
        if self.version < NUMBERS { crate::makers::hash(&json!([self.params, self.steps]).to_string()) } else { crate::makers::hash(&json!([self.params, self.steps, self.version]).to_string()) }
    }
    /// As it is made now: what its steps name is what that is now.
    fn meaning(self, app: &App) -> Macro {
        let means = filled(&self, &Default::default()).iter().flat_map(|(t, a)| crate::meant::of(app, t, a)).collect();
        Macro { means, ..self }
    }
    /// Who made it. Of before 0.4 nobody knows: agents could make them as well.
    fn by_known(&self) -> String {
        if self.by.is_empty() { crate::makers::unknown(&self.name, &self.hash()) } else { self.by.clone() }
    }
}
/// Who made the macro of this name; None: there is none.
pub(crate) fn kept_by(name: &str) -> Option<String> {
    load(name.trim()).ok().map(|m| m.by)
}
/// Who has made the macros that are there.
pub(crate) fn makers() -> Vec<String> {
    let all = std::fs::read_dir(folder()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json"));
    all.filter_map(|f| Some(parse(&std::fs::read(f).ok()?).ok()?.by)).collect()
}
/// What stands under this name at the moment, in lines, and its mark: read once, so that the two are of one text.
pub(crate) fn shown(name: &str) -> Option<(String, String)> {
    let m = load(name.trim()).ok()?;
    let steps = filled(&m, &Default::default());
    Some((steps.into_iter().map(|(t, v)| format!("{t} {v}")).collect::<Vec<_>>().join("\n"), m.hash()))
}
/// The mark of what stands under this name at the moment.
pub(crate) fn read_now(name: &str) -> Option<String> {
    load(name.trim()).ok().map(|m| m.hash())
}
/// The macros of an agent that is gone (`gone`: who made something, without it).
pub(crate) fn orphaned(gone: &dyn Fn(&str, &str, &str) -> Option<String>) -> Result<()> {
    for f in std::fs::read_dir(folder()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")) {
        let Some(mut m) = std::fs::read(&f).ok().and_then(|b| parse(&b).ok()) else { continue };
        if let Some(by) = gone(&m.by, &m.name, &m.hash()) {
            m.by = by;
            save(&m, false)?
        }
    }
    // (and what it has put into a recording)
    for s in RECORDING.lock().iter_mut().flat_map(|r| &mut r.seen) {
        if let Some(by) = gone(&s.by, "a recording", "") {
            s.by = by
        }
    }
    Ok(())
}
fn load(name: &str) -> Result<Macro> {
    let f = file(name);
    let b = std::fs::read(&f).map_err(|_| anyhow!("there is no macro '{name}'; macro(op=list) shows them"))?;
    parse(&b).with_context(|| format!("the macro '{name}' is damaged"))
}
fn parse(b: &[u8]) -> Result<Macro> {
    let mut m: Macro = serde_json::from_slice(b)?;
    m.by = crate::activity::apart(m.by);
    ensure!(m.format == FORMAT, "it is no macro");
    ensure!(m.version <= NUMBERS, "it was made by a newer Pounce");
    checked(m)
}
/// The commands that a call of `macro op=run` consists of, with the values that it gives; nothing when there is no such macro. What a step takes
/// from the result of another one ("$1.path") is not known yet: what it needs is seen when it runs (`Activity::within`).
pub fn steps_of(a: &Value) -> Vec<(String, Value)> {
    let Ok(m) = load(a["name"].as_str().unwrap_or("").trim()) else { return vec![] };
    let given = a["values"].as_object().cloned().unwrap_or_default();
    filled(&m, &given)
}
fn filled(m: &Macro, given: &serde_json::Map<String, Value>) -> Vec<(String, Value)> {
    let vals: BTreeMap<String, Value> = m.params.iter().map(|p| (p.name.clone(), given.get(&p.name).unwrap_or(&p.default).clone())).collect();
    m.steps.iter().map(|s| (s.tool.clone(), fill(&s.args, &vals))).collect()
}
fn checked(m: Macro) -> Result<Macro> {
    ensure!(!m.steps.is_empty(), "a macro needs steps");
    ensure!(m.steps.len() <= MAX_STEPS, "a macro has up to {MAX_STEPS} steps");
    for (i, s) in m.steps.iter().enumerate() {
        let t = find(&s.tool).with_context(|| format!("step {i}: there is no command '{}'", s.tool))?;
        ensure!(!matches!(t.name, "macro" | "batch" | "command_run"), "step {i}: '{}' cannot be a step", s.tool);
        ensure!(s.args.is_object(), "step {i}: 'args' must be an object");
    }
    for p in &m.params {
        ensure!(pn_engine::variables::is_word(&p.name), "'{}' cannot be the name of a parameter", p.name);
    }
    Ok(m)
}
fn save(m: &Macro, new: bool) -> Result<()> {
    std::fs::create_dir_all(folder())?;
    let m = Macro { format: FORMAT.into(), version: version_of(m), ..m.clone() };
    write_own(&file(&m.name), serde_json::to_string_pretty(&m)?.as_bytes(), if new { Taken::Fail } else { Taken::Replace })
        .map(drop)
        .map_err(|e| if new && file(&m.name).exists() { anyhow!("there is a macro '{}' already", m.name) } else { e })
}
// ------------------------------------------------------------------ running
/// Puts values into arguments: a text that is only "{name}" becomes the value itself.
fn fill(v: &Value, vals: &BTreeMap<String, Value>) -> Value {
    match v {
        Value::String(s) => {
            if let Some(x) = s.strip_prefix('{').and_then(|s| s.strip_suffix('}')).and_then(|n| vals.get(n)) {
                return x.clone();
            }
            let mut o = s.clone();
            for (k, x) in vals {
                let t = x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string());
                o = o.replace(&format!("{{{k}}}"), &t);
            }
            Value::String(o)
        }
        Value::Array(l) => l.iter().map(|x| fill(x, vals)).collect(),
        Value::Object(o) => o.iter().map(|(k, x)| (k.clone(), fill(x, vals))).collect::<serde_json::Map<_, _>>().into(),
        x => x.clone(),
    }
}
fn run_one(app: &App, c: &Ctx, a: &Args, m: &Macro) -> Result<Out> {
    let given = a.get("values").and_then(Value::as_object).cloned().unwrap_or_default();
    for k in given.keys() {
        ensure!(m.params.iter().any(|p| p.name == *k), "the macro has no parameter '{k}'. Parameters: {}", m.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", "));
    }
    let (steps, hash) = (filled(m, &given), m.hash());
    ensure!(a.str("hash").is_none_or(|h| h == hash), "macro '{}' is another one than the one that was read: read it again. Nothing was done", m.name);
    crate::activity::Activity::was_read(&format!("macro '{}'", a.str("name").unwrap_or("").trim()), &hash)?;
    // whoever runs it: what another one has made does no more than they may, and they are asked about for all of it at once
    let who = crate::doors::in_name(app, &m.by, &format!("{} ({hash})", m.name));
    steps.iter().try_for_each(|(t, a)| crate::meant::still(app, t, a, &m.means)).with_context(|| format!("the macro '{}' was not run", m.name))?;
    let run = || run_steps(app, c, a, m, &steps);
    let was = app.project();
    let mut o = app.activity.set_up("macro", &who, || match find("macro") {
        Some(t) => app.activity.for_all(app, c, t, a, run),
        None => run(),
    })?;
    // (its steps are for the things that they were recorded on, whatever is chosen: which those are is said)
    let changed = changed(&was, &app.project());
    if !changed.is_empty() && let Some(x) = o.json.as_object_mut() {
        x.insert("changed".into(), json!(changed));
    }
    Ok(o)
}
/// The clips that are other ones than before; not those that came or went.
fn changed(was: &Project, now: &Project) -> Vec<String> {
    const MOST: usize = 20;
    let mut v = vec![];
    for q in now.sequences.values() {
        let Some(old) = was.sequences.values().find(|x| x.id == q.id).filter(|x| !Arc::ptr_eq(x, q)) else { continue };
        let before: std::collections::HashMap<Id, &ClipRef> = old.tracks().flat_map(|t| &t.clips).map(|c| (c.id, c)).collect();
        v.extend(q.tracks().flat_map(|t| &t.clips).filter(|c| before.get(&c.id).is_some_and(|b| !Arc::ptr_eq(b, c) && b != c)).map(|c| format!("clip:{}", c.id)).take(MOST - v.len().min(MOST)))
    }
    v
}
fn run_steps(app: &App, c: &Ctx, a: &Args, m: &Macro, steps: &[(String, Value)]) -> Result<Out> {
    pn_model::spoken::as_of_04(m.version < NUMBERS, || run_in(app, c, a, m, steps))
}
fn run_in(app: &App, c: &Ctx, a: &Args, m: &Macro, steps: &[(String, Value)]) -> Result<Out> {
    let undoable = |t: &str, v: &Value| Args::new(v.clone()).is_ok_and(|a| reach(t, &a).1);
    if steps.iter().all(|(t, v)| undoable(t, v)) {
        let ops: Vec<Value> = steps.iter().map(|(t, v)| json!({"tool": t, "args": v})).collect();
        let mut args = json!({"ops": ops, "label": a.label(&m.name)});
        for k in ["dry_run", "expect_rev"] {
            if let Some(v) = a.get(k) {
                args[k] = v.clone();
            }
        }
        let mut o = app.call(c, "batch", args).with_context(|| format!("the macro '{}' was not run", m.name))?;
        o.json["undo_steps"] = json!(1);
        return Ok(o);
    }
    let dry = a.bool("dry_run") == Some(true);
    let mut results: Vec<Value> = vec![];
    for (i, (t, v)) in steps.iter().enumerate() {
        ensure!(!(c.cancelled)(), "cancelled before step {i} of {}; the steps before it are in the history", steps.len());
        (c.progress)(i as f64 / steps.len() as f64, t);
        let v = match meta::subst(v, &results).with_context(|| format!("step {i} ({t})")) {
            Err(e) if dry => {
                results.push(json!({"not_rehearsed": format!("{e:#}")}));
                continue;
            }
            v => v?,
        };
        // each step by itself, on the project as it is now: what builds on a step before it says so
        let mut v = v;
        if dry && let Some(o) = v.as_object_mut() && !find(t).is_some_and(|t| t.read_only) {
            o.insert("dry_run".into(), json!(true));
        }
        match app.call(c, t, v) {
            Ok(o) => results.push(o.json),
            Err(e) if dry => results.push(json!({"not_rehearsed": format!("{e:#}")})),
            Err(e) => return Err(e.context(format!("step {i} of {} ({t}) failed; the steps before it are in the history", steps.len()))),
        }
    }
    if dry {
        return Ok(json!({"dry_run": true, "done": false, "results": results, "steps": steps.len(), "note": "each step was rehearsed by itself, on the project as it is now"}).into());
    }
    Ok(json!({"results": results.into_iter().map(|mut r| {
        if let Some(o) = r.as_object_mut() { o.remove("diff"); }
        r
    }).collect::<Vec<_>>(), "steps": steps.len()}).into())
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let name = || -> Result<String> {
        let n = a.need("name")?.trim().to_string();
        ensure!(!n.is_empty(), "'name' is empty");
        Ok(n)
    };
    let set_any = |v: &Vec<Recording>| ANY.store(!v.is_empty(), std::sync::atomic::Ordering::Release);
    let mine = |r: &Recording| crate::doors::ends(app, c, "the recording of a macro", &r.by);
    Ok(match a.op() {
        "record" => {
            let mut all = RECORDING.lock();
            ensure!(!all.iter().any(|r| r.app == key(app)), "a macro is being recorded already; stop or cancel it first");
            all.push(Recording { app: key(app), by: crate::doors::maker(app, c), seen: vec![] });
            set_any(&all);
            json!({"recording": true})
        }
        "stop" => {
            let n = name()?;
            ensure!(!file(&n).exists(), "there is a macro '{n}' already; give another name (the recording goes on)");
            let mut all = RECORDING.lock();
            let i = all.iter().position(|r| r.app == key(app)).context("no macro is being recorded")?;
            mine(&all[i])?;
            let seen = all.remove(i).seen;
            set_any(&all);
            drop(all);
            ensure!(!seen.is_empty(), "nothing was recorded");
            // (an agent's step is in it: it is the agent's)
            let by = seen.iter().filter(|s| s.by.starts_with("agent:")).fold(crate::doors::maker(app, c), |by, s| crate::doors::both(&by, &s.by));
            let m = checked(Macro { name: n.clone(), version: NUMBERS, note: a.str("note").unwrap_or("").into(), by, steps: recorded(app, seen), ..Default::default() })?.meaning(app);
            save(&m, true)?;
            json!({"name": n, "steps": m.steps})
        }
        "cancel" => {
            let mut all = RECORDING.lock();
            let i = all.iter().position(|r| r.app == key(app)).context("no macro is being recorded")?;
            mine(&all[i])?;
            let n = all.remove(i).seen.len();
            set_any(&all);
            json!({"forgotten_steps": n})
        }
        "state" => {
            let all = RECORDING.lock();
            let n = all.iter().find(|r| r.app == key(app)).map(|r| r.seen.len());
            json!({"recording": n.is_some(), "steps": n.unwrap_or(0)})
        }
        "list" => {
            let mut v = vec![];
            for f in std::fs::read_dir(folder()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")) {
                match std::fs::read(&f).map_err(AnyError::from).and_then(|b| parse(&b)) {
                    Ok(m) => {
                        let mut o = json!({"name": m.name, "note": m.note, "steps": m.steps.len(), "params": m.params, "hash": m.hash()});
                        if !crate::makers::own(&m.by) {
                            o["by"] = json!(crate::activity::shown(&m.by_known()))
                        }
                        v.push(o)
                    }
                    Err(e) => v.push(json!({"name": file_stem(&f.to_string_lossy()), "problem": format!("{e:#}")})),
                }
            }
            v.sort_by_key(|x| x["name"].as_str().unwrap_or("").to_lowercase());
            json!({"macros": v})
        }
        "get" => {
            let m = load(&name()?)?;
            let mut o = json!(m);
            o["by"] = json!(crate::activity::shown(&m.by_known()));
            o["hash"] = json!(m.hash());
            if m.version < NUMBERS && speaks(&m) {
                o["numbers"] = json!(OF_04);
            }
            o.as_object_mut().map(|o| o.shift_remove("means"));
            o
        }
        "set" => {
            let n = name()?;
            let new = !file(&n).exists();
            let mut m = if new { Macro { name: n.clone(), version: NUMBERS, ..Default::default() } } else { load(&n)? };
            // (a file of a newer version may have more; what is said here may not)
            for (k, known) in [("steps", &["tool", "args"][..]), ("params", &["name", "default", "about"])] {
                for v in a.list(k) {
                    if let Some(x) = v.as_object().and_then(|o| o.keys().find(|x| !known.contains(&x.as_str()))) {
                        bail!("{k}: there is no '{x}'; they have {}", known.join(", "))
                    }
                }
            }
            if let Some(v) = a.get("steps") {
                m.steps = serde_json::from_value(v.clone()).context("steps must be [{tool, args}]")?;
                // (said now: in the numbers of now)
                m.version = NUMBERS;
            }
            if let Some(v) = a.get("params") {
                m.params = serde_json::from_value(v.clone()).context("params must be [{name, default, about}]")?;
            }
            if let Some(t) = a.str("note") {
                m.note = t.into();
            }
            // (who says what it does has made it; who says something else of it has not)
            let by = crate::doors::maker(app, c);
            m.by = if new || a.get("steps").is_some() { by } else { crate::doors::both(&m.by_known(), &by) };
            let mut m = checked(m)?;
            // (a note says nothing of what it acts on)
            if new || a.get("steps").is_some() || a.get("params").is_some() || m.means.is_empty() {
                m = m.meaning(app)
            }
            save(&m, new)?;
            json!({"name": n, "steps": m.steps.len()})
        }
        "run" => return run_one(app, c, a, &load(&name()?)?),
        "rename" => {
            let (n, to) = (name()?, a.need("to")?.trim().to_string());
            ensure!(!to.is_empty(), "'to' is empty");
            let there = pn_base::Seen::of(&file(&n));
            let mut m = load(&n)?;
            m.name = to.clone();
            // (what a name means is said by whoever gives it)
            m.by = crate::doors::both(&m.by_known(), &crate::doors::maker(app, c));
            if file(&n) == file(&to) {
                save(&m, false)?;
            } else {
                save(&m, true)?;
                // (one that somebody has changed since it was read stays)
                there.map_or(Ok(false), |t| t.remove_exactly(&file(&n)))?;
            }
            json!({"name": to})
        }
        "remove" => {
            let n = name()?;
            load(&n).or_else(|e| if file(&n).exists() { Ok(Macro::default()) } else { Err(e) })?;
            let kept = folder().join(".Removed");
            std::fs::create_dir_all(&kept)?;
            let to = kept.join(format!("{}-{}", crate::versions::unix_now(), file(&n).file_name().unwrap_or_default().to_string_lossy()));
            let to = pn_engine::job::free_path(&to);
            sys::rename_new(&file(&n), &to)?;
            json!({"removed": n, "kept": to})
        }
        "export" => {
            let m = load(&name()?)?;
            let m = Macro { by: String::new(), means: Default::default(), version: version_of(&m), ..m };
            let to = crate::files::target(a, crate::files::JSON)?;
            crate::files::put(app, a, &to, serde_json::to_string_pretty(&m)?.as_bytes())?;
            json!({"exported": to})
        }
        _ => {
            let from = abs_path(a.need("path")?);
            let mut m = parse(&pn_base::bounded::read(&from, pn_base::bounded::DOCUMENT).with_context(|| format!("cannot read {}", from.display()))?).with_context(|| format!("{} is no macro", from.display()))?;
            if let Some(n) = a.str("name") {
                m.name = n.into();
            }
            ensure!(!m.name.trim().is_empty(), "the macro has no name; give one");
            // (whatever the file says)
            m.by = crate::makers::of_file(&m.name, &m.hash(), &crate::doors::maker(app, c));
            m = m.meaning(app);
            save(&m, true)?;
            json!({"imported": m.name, "steps": m.steps.len()})
        }
    }
    .into())
}
