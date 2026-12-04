//! Macros: commands that are recorded as they run, kept as a script that people can read and change, and run again with other values. Objects
//! that a step made are named by the step ("$2.video.0"), not by the number they happened to get.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "macro", title: "Macros", zh: "宏", core: false, ro: false, destr: false, idem: false, ops: &["record", "stop", "cancel", "state", "list", "get", "set", "run", "rename", "remove", "export", "import"],
            desc: "Commands recorded as a script. op=record starts (what people, agents and scripts do from now on is recorded, but not what only looks) ; stop(name, note?) keeps it ; cancel forgets it ; state ; list ; get(name) the script: steps [{tool, args}], params [{name, default, about}] ; set(name, steps?, params?, note?) changes or makes one; \"{name}\" in an argument is a parameter, \"$1.video.0\" the result of step 1 (from 0) ; run(name, values?) as one undoable step where every command can be taken back, else step by step (dry_run=true rehearses) ; rename(name, to), remove(name), export(name, path), import(path, name?).",
            schema: || obj(json!({"name": st("Macro."), "to": st("New name."), "note": st("What it is for."), "values": free("Values of parameters."), "steps": objs("[{tool, args}]"), "params": objs("[{name, default, about}]"), "path": st("File."), "overwrite": boolean("Replace an existing file.")})), run }.into(),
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
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<Param>,
    pub steps: Vec<Step>,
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
const MAX_STEPS: usize = 500;
// ------------------------------------------------------------------ recording
struct Seen {
    tool: &'static str,
    args: Value,
    result: Value,
    /// Step of the history that a drag is making; it is gone when the drag was taken back.
    drag: Option<u64>,
}
/// One recording per application (there may be several in one process: tests, scripts).
static RECORDING: Mutex<Vec<(usize, Vec<Seen>)>> = Mutex::new(vec![]);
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
pub(crate) fn ran(app: &App, t: &'static ToolDef, a: &Args, result: &Value) {
    // what a drag does is told by `dragged`, when it is in the history
    if !recording() || a.bool("dry_run") == Some(true) || app.engine.doc.gesture_base().is_some() {
        return;
    }
    note(app, t, a.raw().clone(), a.op(), result, None);
}
/// A command ran as a part of a drag.
pub(crate) fn dragged(app: &App, tool: &str, args: Value, result: &Value) {
    let Some(t) = find(tool) else { return };
    let op = args["op"].as_str().unwrap_or("").to_string();
    note(app, t, args, &op, result, Some(app.engine.doc.position().1));
}
fn note(app: &App, t: &'static ToolDef, mut args: Value, op: &str, result: &Value, drag: Option<u64>) {
    if passive(t, op) {
        return;
    }
    let mut all = RECORDING.lock();
    let Some((_, v)) = all.iter_mut().find(|r| r.0 == key(app)) else { return };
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
    v.push(Seen { tool: t.name, args, result: result.clone(), drag });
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
fn file(name: &str) -> PathBuf {
    folder().join(format!("{}.json", pn_engine::carry::clean(name)))
}
fn load(name: &str) -> Result<Macro> {
    let f = file(name);
    let b = std::fs::read(&f).map_err(|_| anyhow!("there is no macro '{name}'; macro(op=list) shows them"))?;
    parse(&b).with_context(|| format!("the macro '{name}' is damaged"))
}
fn parse(b: &[u8]) -> Result<Macro> {
    let m: Macro = serde_json::from_slice(b)?;
    ensure!(m.format == FORMAT, "it is no macro");
    ensure!(m.version <= 1, "it was made by a newer Pounce");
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
    let m = Macro { format: FORMAT.into(), version: 1, ..m.clone() };
    write_output(&file(&m.name), serde_json::to_string_pretty(&m)?.as_bytes(), if new { Taken::Fail } else { Taken::Replace })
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
    let steps = filled(m, &given);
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
    let set_any = |v: &Vec<(usize, Vec<Seen>)>| ANY.store(!v.is_empty(), std::sync::atomic::Ordering::Release);
    Ok(match a.op() {
        "record" => {
            let mut all = RECORDING.lock();
            ensure!(!all.iter().any(|r| r.0 == key(app)), "a macro is being recorded already; stop or cancel it first");
            all.push((key(app), vec![]));
            set_any(&all);
            json!({"recording": true})
        }
        "stop" => {
            let n = name()?;
            ensure!(!file(&n).exists(), "there is a macro '{n}' already; give another name (the recording goes on)");
            let mut all = RECORDING.lock();
            let i = all.iter().position(|r| r.0 == key(app)).context("no macro is being recorded")?;
            let seen = all.remove(i).1;
            set_any(&all);
            drop(all);
            ensure!(!seen.is_empty(), "nothing was recorded");
            let m = checked(Macro { name: n.clone(), note: a.str("note").unwrap_or("").into(), steps: recorded(app, seen), ..Default::default() })?;
            save(&m, true)?;
            json!({"name": n, "steps": m.steps})
        }
        "cancel" => {
            let mut all = RECORDING.lock();
            let n = all.iter().position(|r| r.0 == key(app)).map(|i| all.remove(i).1.len());
            set_any(&all);
            json!({"forgotten_steps": n.context("no macro is being recorded")?})
        }
        "state" => {
            let all = RECORDING.lock();
            let n = all.iter().find(|r| r.0 == key(app)).map(|r| r.1.len());
            json!({"recording": n.is_some(), "steps": n.unwrap_or(0)})
        }
        "list" => {
            let mut v = vec![];
            for f in std::fs::read_dir(folder()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")) {
                match std::fs::read(&f).map_err(AnyError::from).and_then(|b| parse(&b)) {
                    Ok(m) => v.push(json!({"name": m.name, "note": m.note, "steps": m.steps.len(), "params": m.params})),
                    Err(e) => v.push(json!({"name": file_stem(&f.to_string_lossy()), "problem": format!("{e:#}")})),
                }
            }
            v.sort_by_key(|x| x["name"].as_str().unwrap_or("").to_lowercase());
            json!({"macros": v})
        }
        "get" => json!(load(&name()?)?),
        "set" => {
            let n = name()?;
            let new = !file(&n).exists();
            let mut m = if new { Macro { name: n.clone(), ..Default::default() } } else { load(&n)? };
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
            }
            if let Some(v) = a.get("params") {
                m.params = serde_json::from_value(v.clone()).context("params must be [{name, default, about}]")?;
            }
            if let Some(t) = a.str("note") {
                m.note = t.into();
            }
            let m = checked(m)?;
            save(&m, new)?;
            json!({"name": n, "steps": m.steps.len()})
        }
        "run" => return run_one(app, c, a, &load(&name()?)?),
        "rename" => {
            let (n, to) = (name()?, a.need("to")?.trim().to_string());
            ensure!(!to.is_empty(), "'to' is empty");
            let mut m = load(&n)?;
            m.name = to.clone();
            if file(&n) == file(&to) {
                save(&m, false)?;
            } else {
                save(&m, true)?;
                std::fs::remove_file(file(&n))?;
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
            save(&m, true)?;
            json!({"imported": m.name, "steps": m.steps.len()})
        }
    }
    .into())
}
