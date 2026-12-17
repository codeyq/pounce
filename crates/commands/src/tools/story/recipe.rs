//! `recipe`: workflows as data. They are kept with the project, in the library, or come with Pounce; they run as one undoable step or step by
//! step, and what runs is nothing but the commands everybody has.
use super::*;
use super::reviews;
use pn_story::recipe::{self, Check, Recipe};
use serde_json::Map;
use std::path::PathBuf;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "recipe", title: "Recipes", zh: "工作流", core: false, ro: false, destr: false, idem: false, ops: &["list", "get", "check", "run", "start", "next", "stop", "save", "from_log", "review", "import", "export", "remove", "tasks", "eval", "setup", "score"],
            desc: "Named workflows with parameters, steps that are commands, and checks. op=list ; get(id) everything it does ; check(recipe) what is wrong with one before saving ; run(id, params) all steps as one undoable step: when a step or a check fails nothing is left; with dry_run it runs on a draft and tells the diff ; start(id, params) then next(run) does one step per call, each undoable by itself, with its checks and what comes next; stop(run) ; save(recipe, to: project|library) ; from_log(from, to, id) makes one of what agents did here (history op=log numbers) ; with the hash of get only as it was read (run, start) ; review(id, note): a person has read it and finds it good, on this Mac, as it is now (kept in the library of this Mac; what a recipe says of itself counts for nothing, and one that comes with a project or was written by an agent is new here). Only a person reviews: when an agent runs one that nobody has reviewed, the window asks the person by its name and with what it does, and without a window it is refused (dry_run always works) ; import(path, to) and export(id, path) as a .json file ; remove(id). Format: {\"recipe\": 2, \"id\", \"version\", \"name\": {en, zh}, \"about\": {en, zh}, \"params\": [{id, kind: text|number|integer|boolean|media|media_list|clips|choice|data, about, default, required, min, max, choices}], \"steps\": [{id, about, tool, args with ${param} and ${step.path}, when: \"${x}\" or \"!${x}\", each: \"${list}\" with ${item}, look, expect: [checks]}], \"checks\": [{about, tool, args, path, is: == != < <= > >= contains exists missing, to, soft}]}; format 2 says contrast and saturation of a node as shown (20 = a fifth more), format 1 (of 0.4) as the factor (1.2) and runs so. Evaluation without network: tasks ; eval(suite?, task?) runs the scripted agent of every task in a project of its own and scores it by what the project is afterwards (score; without_work), whether the texts say all that its calls need (told) and whether the words of the request find its tools (found: the share of them among the first 12); worse_than_before names what has sunk ; setup(task) puts the task's starting project in place of the open one (which is autosaved) for you to solve ; score(task) measures your result.",
            schema: || obj(json!({"id": st("Recipe."), "params": free("Values of its parameters."), "recipe": free("A recipe (check, save)."), "run": st("run:<n> of start."), "to": en(&["project", "library"], "Where it is kept (default project)."), "from": int("from_log: first call."), "until": int("from_log: last call."), "name": st("from_log: name."), "note": st("review: what you looked at."), "hash": st("Of what was read (get); another text is not reviewed, and not run."), "path": st("File."), "overwrite": boolean("Replace one that is there."), "suite": st("eval: only this suite."), "task": st("Task of the evaluation.")})), run }.into(),
    ]
}
/// What comes with Pounce.
const BUILTIN: &[&str] = &[
    include_str!("../../../../story/recipes/beat_montage.json"),
    include_str!("../../../../story/recipes/narrated_film.json"),
    include_str!("../../../../story/recipes/talking_head.json"),
    include_str!("../../../../story/recipes/short_video.json"),
    include_str!("../../../../story/recipes/highlight_reel.json"),
    include_str!("../../../../story/recipes/social_versions.json"),
    include_str!("../../../../story/recipes/balance_and_match.json"),
    include_str!("../../../../story/recipes/organise_footage.json"),
    include_str!("../../../../story/recipes/check_before_delivery.json"),
    include_str!("../../../../story/recipes/rough_cut.json"),
    include_str!("../../../../story/recipes/privacy.json"),
];
/// Commands that do more than change the project; a recipe cannot hold them.
fn outside(tool: &str, a: &Value) -> Option<String> {
    let op = a["op"].as_str().unwrap_or("");
    let no = match (tool, op) {
        ("project", "validate") | ("history", "list" | "log") | ("library", "list") => false,
        ("project" | "history" | "media_ingest" | "media_release" | "media_transcode" | "library" | "recipe" | "collab" | "ui_control" | "ui_snapshot" | "command_run" | "batch", _) => true,
        ("media_set", "trash_empty" | "remove") => true,
        ("render", "start" | "clear" | "remove" | "cancel" | "pause" | "resume") => true,
        ("lut", "import" | "export" | "remove" | "restore") | ("grade", "saved_remove" | "save") => true,
        _ => Args::new(a.clone()).is_ok_and(|a| !crate::reach(tool, &a).1),
    };
    no.then(|| format!("{tool}{} works outside of the project's history; a recipe holds only what one undo takes back", if op.is_empty() { String::new() } else { format!("(op={op})") }))
}
/// Ops that only look, of commands that can also change.
fn looks(tool: &str, op: &str) -> bool {
    matches!((tool, op), ("assemble", "judge" | "music" | "shots" | "plan") | ("project", "validate" | "versions") | ("media_analyze", "quality" | "shot_type" | "faces" | "objects" | "ocr" | "scene_cuts" | "shots") | ("stabilize", "get") | ("privacy", "find" | "check"))
        || matches!(op, "list" | "get" | "saved" | "presets" | "cameras" | "spaces" | "log" | "check" | "tasks")
}
/// A check only looks, whatever it is called and whatever its parameters say: what changes something is a step, which is shown, and what is run later is not run
/// by one at all.
fn only_looks(tool: &str, a: &Value) -> bool {
    let op = a["op"].as_str().unwrap_or("");
    let runs = matches!((tool, op), ("macro" | "script" | "recipe" | "batch" | "command_run", _)) && !matches!(op, "list" | "get" | "check");
    !runs && find(tool).is_some_and(|t| t.read_only || looks(tool, op))
}
/// Everything that can be seen to be wrong before it runs: the text, the commands, the ops.
fn problems(r: &Recipe) -> Vec<String> {
    let mut v = r.problems();
    let tool = |v: &mut Vec<String>, at: String, name: &str, args: &Value| {
        let Some(t) = find(name) else {
            let near = nearest(name, super::super::all().iter().map(|t| t.name));
            v.push(format!("{at}: there is no command '{name}'. Similar: {}", near.join(", ")));
            return;
        };
        let op = args["op"].as_str();
        if let Some(op) = op.filter(|o| !o.contains("${") && !t.ops.contains(o)) {
            v.push(format!("{at}: {name} has no op '{op}'. It has {}", t.ops.join(", ")));
        }
        if op.is_none() && !t.ops.is_empty() {
            v.push(format!("{at}: {name} needs op: {}", t.ops.join(", ")));
        }
        let schema = t.input_schema();
        for k in args.as_object().into_iter().flat_map(|o| o.keys()) {
            if schema["properties"].get(k).is_none() {
                let near = nearest(k, schema["properties"].as_object().into_iter().flat_map(|o| o.keys().map(|s| s.as_str())));
                v.push(format!("{at}: {name} has no argument '{k}'. Similar: {}", near.join(", ")));
            }
        }
    };
    for (i, s) in r.steps.iter().enumerate() {
        tool(&mut v, format!("steps[{i}] ({})", s.id), &s.tool, &s.args);
        if let Some(why) = outside(&s.tool, &s.args) {
            v.push(format!("steps[{i}] ({}): {why}", s.id));
        }
        for c in s.expect.iter().filter(|c| !c.tool.is_empty()) {
            tool(&mut v, format!("steps[{i}].expect"), &c.tool, &c.args);
            if find(&c.tool).is_some() && !only_looks(&c.tool, &c.args) {
                v.push(format!("steps[{i}].expect: {} changes the project; a check only looks", c.tool));
            }
        }
    }
    for (i, c) in r.checks.iter().enumerate().filter(|c| !c.1.tool.is_empty()) {
        tool(&mut v, format!("checks[{i}]"), &c.tool, &c.args);
        if find(&c.tool).is_some() && !only_looks(&c.tool, &c.args) {
            v.push(format!("checks[{i}]: {} changes the project; a check only looks", c.tool));
        }
    }
    v
}
// ------------------------------------------------------------------ where they are
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Home {
    Builtin,
    Library,
    Project,
}
impl Home {
    fn name(self) -> &'static str {
        match self {
            Home::Builtin => "pounce",
            Home::Library => "library",
            Home::Project => "project",
        }
    }
}
fn folder() -> PathBuf {
    support_dir().join("Recipes")
}
fn file(id: &str) -> Result<PathBuf> {
    ensure!(!id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-')), "'{id}' is no recipe id: lower-case letters, digits, _ and -");
    Ok(folder().join(format!("{id}.json")))
}
pub(super) fn builtin() -> &'static [Recipe] {
    static R: std::sync::OnceLock<Vec<Recipe>> = std::sync::OnceLock::new();
    R.get_or_init(|| BUILTIN.iter().filter_map(|t| Recipe::parse(t).map_err(|e| loge!("recipe", "{e:#}")).ok()).collect())
}
/// The mark of a workflow in a project: who has put it there is another question than who has written it.
fn put_mark(p: &Project, id: &str, r: &Recipe) -> String {
    crate::makers::at(&format!("workflow {id} of {}", p.uuid), &reviews::mark(r))
}
/// What the person has put into the library under a name, or what came with Pounce, is what that name means to them: to their controls, links and macros.
fn meant(id: &str) -> Option<&'static str> {
    if of_the_person(id, None) {
        return Some("the library has one of this id that the person has put there");
    }
    builtin().iter().any(|r| r.id == id).then_some("one of this id came with Pounce")
}
/// Every recipe: what a project says wins over the library, the library over what came with Pounce; but nobody puts one before that of the person by putting it into the
/// project.
fn all(p: &Project) -> Vec<(Home, Result<Recipe>, String)> {
    let mut v: Vec<(Home, Result<Recipe>, String)> = vec![];
    let mut behind = vec![];
    for (k, x) in &p.story.recipes {
        let r = Recipe::from_value(x.clone());
        let own = || r.as_ref().is_ok_and(|r| crate::makers::of(&put_mark(p, k, r)).is_some_and(|b| crate::makers::own(&b)));
        match meant(k).filter(|_| !own()) {
            Some(why) => behind.push((Home::Project, Err(anyhow!("{why}, which is the one that runs; the person saves this one into the project, or it gets another id")), k.clone())),
            None => v.push((Home::Project, r, k.clone())),
        }
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder()).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|e| e == "json")).collect();
    files.sort();
    for f in files {
        let id = file_stem(&f.to_string_lossy()).to_string();
        if v.iter().any(|x| x.2 == id) {
            continue;
        }
        let r = std::fs::read_to_string(&f).map_err(AnyError::from).and_then(|t| Recipe::parse(&t));
        v.push((Home::Library, r, id));
    }
    for r in builtin() {
        if !v.iter().any(|x| x.2 == r.id) {
            v.push((Home::Builtin, Ok(r.clone()), r.id.clone()));
        }
    }
    v.extend(behind);
    v
}
pub(super) fn own(p: &Project) -> Vec<Recipe> {
    all(p).into_iter().filter(|x| x.0 != Home::Builtin).filter_map(|x| x.1.ok()).filter(|r| reviews::of(r).is_some() && problems(r).is_empty()).collect()
}
impl App {
    /// `f` is called when a recipe came, went or was reviewed (those of projects also come and go with what is done to the project: `events`).
    pub fn on_recipes(&self, f: impl Fn() + Send + Sync + 'static) {
        self.recipes_told.write().push(Box::new(f))
    }
    fn recipes_changed(&self) {
        self.recipes_told.read().iter().for_each(|f| f())
    }
}
/// It comes with Pounce, or a person has read it on this Mac.
fn known(home: Home, r: &Recipe) -> bool {
    home == Home::Builtin || reviews::of(r).is_some() || super::eval::ours(r)
}
/// The person at this Mac, in the window or at the terminal, has read it.
fn person(app: &App, c: &Ctx, token: &str) -> bool {
    super::super::hook::reviewer(app, c, token)
}
pub(super) fn unread(app: &App, tool: &str, args: &Value) -> Vec<reviews::Unread> {
    let within = |tool: &str, args: &Value| unread(app, tool, args);
    match (tool, args["op"].as_str().unwrap_or("")) {
        ("command_run", _) => within(args["id"].as_str().unwrap_or(""), &args["args"]),
        ("batch", _) => args["ops"].as_array().into_iter().flatten().flat_map(|o| within(o["tool"].as_str().unwrap_or(""), &o["args"])).collect(),
        ("macro", "run") => super::super::macro_steps(args).iter().flat_map(|(t, a)| within(t, a)).collect(),
        ("recipe", "run" | "start") if args["dry_run"] != true => {
            let Ok((home, r)) = named(&app.project(), args["id"].as_str().unwrap_or("")) else { return vec![] };
            if known(home, &r) || !problems(&r).is_empty() { vec![] } else { vec![reviews::Unread::of(&r, home == Home::Project, args["params"].as_object())] }
        }
        _ => vec![],
    }
}
pub(super) fn shown(p: &Project, id: &str) -> Option<(String, String)> {
    named(p, id).ok().map(|(_, r)| (reviews::Unread::of(&r, false, None).steps.join("\n"), r.hash()))
}
pub(super) fn mark(p: &Project, id: &str) -> Option<String> {
    named(p, id).ok().map(|x| x.1.hash())
}
pub(super) fn of_the_person(id: &str, from: Option<&str>) -> bool {
    let id = from.filter(|_| id.is_empty()).and_then(|f| Recipe::parse(&pn_base::bounded::text(&abs_path(f), 1 << 20).ok()?).ok()).map_or(id.to_string(), |r| r.id);
    let r = file(&id).ok().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| Recipe::parse(&t).ok());
    r.is_some_and(|r| matches!(crate::makers::of(&reviews::mark(&r)).as_deref(), Some("person" | "cli")))
}
/// In whose name a workflow runs: what came with Pounce in that of whoever runs it; else whoever wrote it here, known by what it is. What nobody wrote here came
/// with a project or in a file.
fn maker(app: &App, home: Home, r: &Recipe) -> String {
    if home == Home::Builtin || super::eval::ours(r) {
        return String::new();
    }
    let m = reviews::mark(r);
    // (reviews of before do not say it: what the person has read and found good they have taken in)
    let kept = || reviews::of(r).map(|e| if !e.maker.is_empty() { e.maker } else if e.note == WRITTEN { "person".into() } else { crate::makers::of_file(&r.id, &m, "person") });
    let by = crate::makers::of(&m).or_else(kept).unwrap_or_else(|| crate::makers::unknown(&r.id, &m));
    crate::doors::in_name(app, &by, &r.id)
}
/// What a review says of a workflow that the person wrote.
const WRITTEN: &str = "written here";
fn same_as_read(r: &Recipe, a: &Args) -> Result<()> {
    crate::activity::Activity::was_read(&format!("recipe '{}'", r.id), &r.hash())?;
    ensure!(a.str("hash").is_none_or(|h| h == r.hash()), "recipe '{}' is another one than the one that was read: read it again. Nothing was done", r.id);
    Ok(())
}
fn named(p: &Project, id: &str) -> Result<(Home, Recipe)> {
    let l = all(p);
    let have: Vec<String> = l.iter().map(|x| x.2.clone()).collect();
    let x = l.into_iter().find(|x| x.2 == id).with_context(|| format!("there is no recipe '{id}'. There are: {}", have.join(", ")))?;
    Ok((x.0, x.1.with_context(|| format!("recipe '{id}' ({})", x.0.name()))?))
}
fn text(t: &recipe::Text) -> String {
    if t.zh.is_empty() || t.en.is_empty() { format!("{}{}", t.en, t.zh) } else { format!("{} / {}", t.en, t.zh) }
}
// ------------------------------------------------------------------ running
/// A run that goes on step by step.
struct Run {
    n: u64,
    project: String,
    actor: String,
    /// Who made it.
    by: String,
    r: Recipe,
    env: Map<String, Value>,
    at: usize,
    each: usize,
    results: Vec<Value>,
}
static RUNS: Mutex<(u64, Vec<Run>)> = Mutex::new((0, vec![]));
/// What an agent that is gone has begun is over, and what the person found good of its workflows is asked about again.
pub(super) fn forgotten(its: &dyn Fn(&str) -> bool) -> Result<()> {
    RUNS.lock().1.retain(|r| !its(&r.actor) && !its(&r.by));
    reviews::drop_by(its)
}

/// What a step sends: one call, or one per entry of its list.
fn calls(s: &recipe::Step, env: &Map<String, Value>) -> Result<Vec<Value>> {
    if !recipe::truth(&s.when, env).with_context(|| format!("step {}: when", s.id))? {
        return Ok(vec![]);
    }
    let one = |env: &Map<String, Value>| -> Result<Value> {
        let v = recipe::fill(&s.args, env).with_context(|| format!("step {}: args", s.id))?;
        Ok(if v.is_null() { json!({}) } else { v })
    };
    if s.each.is_empty() {
        return Ok(vec![one(env)?]);
    }
    let l = recipe::fill(&json!(s.each), env).with_context(|| format!("step {}: each", s.id))?;
    let l = match l {
        Value::Array(a) => a,
        Value::Null => vec![],
        x => vec![x],
    };
    ensure!(l.len() <= 500, "step {}: each has {} entries; 500 at most", s.id, l.len());
    l.into_iter()
        .enumerate()
        .map(|(i, x)| {
            let mut e = env.clone();
            e.insert("item".into(), x);
            e.insert("index".into(), json!(i));
            one(&e)
        })
        .collect()
}
/// (held, report line)
fn held(app: &App, c: &Ctx, k: &Check, env: &Map<String, Value>, own: &Value) -> Result<(bool, String)> {
    let v = if !k.tool.is_empty() {
        let a = recipe::fill(&k.args, env)?;
        ensure!(only_looks(&k.tool, &a), "check '{}': {} changes something; a check only looks", k.about, k.tool);
        app.call(c, &k.tool, if a.is_null() { json!({}) } else { a }).with_context(|| format!("check '{}'", k.about))?.json
    } else if !k.of.is_empty() {
        env.get(&k.of).cloned().unwrap_or(Value::Null)
    } else {
        own.clone()
    };
    let to = recipe::fill(&k.to, env)?;
    let (ok, found) = k.holds(&v, &to);
    let found = { let s = found.to_string(); if s.len() > 120 { format!("{}…", s.chars().take(120).collect::<String>()) } else { s } };
    Ok((ok, format!("{} {}: {} is {found}, wanted {} {}", if ok { "ok" } else if k.soft { "note" } else { "FAIL" }, k.about, if k.path.is_empty() { "it" } else { &k.path }, k.is, to)))
}
/// One call of a step and its checks; the checks that do not hold are an error unless they are soft.
fn step(app: &App, c: &Ctx, s: &recipe::Step, args: Value, env: &Map<String, Value>, told: &mut Vec<String>, images: &mut Vec<Image>) -> Result<Value> {
    let mut args = args;
    if let Some(why) = outside(&s.tool, &args) {
        bail!("step {}: {why}", s.id);
    }
    // the run as a whole is rehearsed, its steps do their work on the draft
    if let Some(o) = args.as_object_mut() {
        o.remove("dry_run");
    }
    let out = app.call(c, &s.tool, args).with_context(|| format!("step {} ({})", s.id, s.tool))?;
    images.extend(out.images);
    let mut bad = vec![];
    for k in &s.expect {
        let (ok, line) = held(app, c, k, env, &out.json)?;
        if !ok && !k.soft {
            bad.push(line.clone());
        }
        told.push(format!("{}: {line}", s.id));
    }
    ensure!(bad.is_empty(), "step {}: {}", s.id, bad.join("; "));
    Ok(out.json)
}
fn finish(app: &App, c: &Ctx, r: &Recipe, env: &Map<String, Value>, told: &mut Vec<String>) -> Result<()> {
    let mut bad = vec![];
    for k in &r.checks {
        let (ok, line) = held(app, c, k, env, &Value::Null)?;
        if !ok && !k.soft {
            bad.push(line.clone());
        }
        told.push(line);
    }
    ensure!(bad.is_empty(), "the result does not hold what the recipe promises: {}", bad.join("; "));
    Ok(())
}
fn may_run(app: &App, c: &Ctx, home: Home, r: &Recipe, dry: bool) -> Result<()> {
    let bad = problems(r);
    ensure!(bad.is_empty(), "recipe '{}' cannot run: {}", r.id, bad.join("; "));
    if dry || known(home, r) {
        return Ok(());
    }
    // the person was asked about exactly this text, by its name and with what it does (the window, the terminal)
    let client = c.actor.strip_prefix("agent:").or((c.actor == "cli").then_some("cli"));
    if let Some(client) = client.filter(|who| app.activity.granted(who, &reviews::token(r))) {
        // (an agent was allowed to run it this once; that it is good is said where recipes are reviewed)
        if c.actor.starts_with("agent:") {
            return Ok(());
        }
        reviews::keep(r, "person", &format!("asked when {client} ran it"))?;
        app.recipes_changed();
        return Ok(());
    }
    bail!(
        "recipe '{}' was not reviewed on this Mac as it is now: what a recipe says of itself counts for nothing. With the window open the person is asked when it is run, by its name and with what it does; \
         until then: recipe(op=get, id=\"{}\"), and run with dry_run=true. Nothing was done",
        r.id,
        r.id
    )
}
fn brief(v: &Value) -> Value {
    // what later steps and readers need, not the whole diff again
    let mut v = v.clone();
    if let Some(o) = v.as_object_mut() {
        o.remove("diff");
        o.remove("rev");
    }
    // (each part by itself: of what is long its beginning, and what is short beside it as it is)
    if v.to_string().len() > 3000
        && let Some(o) = v.as_object_mut()
    {
        for x in o.values_mut() {
            let t = x.to_string();
            if t.len() > 600 {
                *x = json!(format!("{}…", t.chars().take(300).collect::<String>()))
            }
        }
    }
    if v.to_string().len() > 3000 { json!(format!("{}…", v.to_string().chars().take(600).collect::<String>())) } else { v }
}
fn run_all(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let dry = a.bool("dry_run") == Some(true);
    let (home, r) = named(&app.project(), a.need("id")?)?;
    same_as_read(&r, a)?;
    may_run(app, c, home, &r, dry)?;
    app.activity.set_up("recipe", &maker(app, home, &r), || pn_model::spoken::as_of_04(of_04(&r), || run_steps(app, c, a, &r)))
}
/// A recipe of format 1 was written for 0.4.x: its steps and checks say contrast and saturation of a node as the factor that the file keeps
/// (G-52a), and run so.
fn of_04(r: &Recipe) -> bool {
    r.recipe < recipe::NUMBERS
}
/// What the answers about a recipe of format 1 say: it runs in the numbers of 0.4.
const OF_04: &str = "format 1, of 0.4: its steps say contrast and saturation of a node as the factor that the project file keeps (1 = as it is, 0 = none, 1.2 = a fifth more), and run so; format 2 says the numbers of now (0 = as it is, -100 = none, 20 = a fifth more)";
/// `o` with what it says of the numbers of `r`.
fn numbers_of(mut o: Value, r: &Recipe) -> Value {
    if of_04(r) {
        o["numbers"] = json!(OF_04)
    }
    o
}
fn run_steps(app: &App, c: &Ctx, a: &Args, r: &Recipe) -> Result<Out> {
    let given = a.get("params").and_then(Value::as_object).cloned().unwrap_or_default();
    let values = r.values(&given)?;
    let mut told = vec![];
    let mut images = vec![];
    let mut steps: Vec<Value> = vec![];
    let label = format!("Recipe: {}", if r.name.en.is_empty() { &r.name.zh } else { &r.name.en });
    let (env, info) = app.batch(a, &label, || {
        let mut env = values.clone();
        let n = r.steps.len();
        for (i, s) in r.steps.iter().enumerate() {
            ensure!(!(c.cancelled)(), "cancelled; nothing was applied");
            let part = |x: f64, what: &str| (c.progress)((i as f64 + x) / n as f64, if what.is_empty() { &s.about } else { what });
            let sub = Ctx { progress: &part, cancelled: c.cancelled, actor: c.actor };
            part(0.0, "");
            let calls = calls(s, &env)?;
            if calls.is_empty() {
                steps.push(json!({"step": s.id, "skipped": if s.when.is_empty() { "its list is empty" } else { "its condition is not met" }}));
                env.insert(s.id.clone(), Value::Null);
                continue;
            }
            let many = !s.each.is_empty();
            let mut res = vec![];
            for args in calls {
                res.push(step(app, &sub, s, args, &env, &mut told, &mut images)?);
            }
            let v = if many { json!(res) } else { res.remove(0) };
            steps.push(json!({"step": s.id, "tool": s.tool, "result": brief(&v)}));
            env.insert(s.id.clone(), v);
        }
        finish(app, c, r, &env, &mut told)?;
        Ok(env)
    })?;
    let _ = env;
    if a.bool("dry_run") != Some(true) {
        app.engine.playback.set_sequence(app.project().active_sequence);
    }
    Ok(Out { json: with(info, numbers_of(json!({"recipe": r.id, "version": r.version, "params": values, "steps": steps, "checks": told}), r)), images })
}
fn start(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let (home, r) = named(&app.project(), a.need("id")?)?;
    same_as_read(&r, a)?;
    may_run(app, c, home, &r, false)?;
    // (whoever begins it says what its parameters are: that is theirs also where another one goes on with it)
    let who = crate::doors::maker(app, c);
    let by = if who.starts_with("agent:") { crate::doors::both(&maker(app, home, &r), &who) } else { maker(app, home, &r) };
    let given = a.get("params").and_then(Value::as_object).cloned().unwrap_or_default();
    let env = r.values(&given)?;
    let mut l = RUNS.lock();
    l.0 += 1;
    let n = l.0;
    let first = preview(&r, 0);
    let steps = r.steps.len();
    let id = r.id.clone();
    l.1.push(Run { n, project: app.project().uuid.clone(), actor: c.actor.into(), by, r, env, at: 0, each: 0, results: vec![] });
    if l.1.len() > 50 {
        l.1.remove(0);
    }
    Ok(json!({"run": format!("run:{n}"), "recipe": id, "steps": steps, "next": first, "note": "recipe(op=next, run) does one step; every step is undoable by itself"}).into())
}
fn preview(r: &Recipe, i: usize) -> Value {
    match r.steps.get(i) {
        Some(s) => json!({"step": s.id, "number": i + 1, "of": r.steps.len(), "about": s.about, "tool": s.tool, "args": s.args}),
        None => json!("the checks"),
    }
}
fn take_run(app: &App, a: &Args) -> Result<Run> {
    let s = a.need("run")?;
    let n: u64 = s.strip_prefix("run:").unwrap_or(s).parse().ok().with_context(|| format!("'{s}' is no run; start gives one (run:1)"))?;
    let mut l = RUNS.lock();
    let uuid = app.project().uuid.clone();
    let i = l.1.iter().position(|r| r.n == n && r.project == uuid).with_context(|| format!("there is no {s} (finished, stopped, or of another project)"))?;
    Ok(l.1.remove(i))
}
fn next(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let run = take_run(app, a)?;
    let by = run.by.clone();
    let older = of_04(&run.r);
    app.activity.set_up("recipe", &by, || pn_model::spoken::as_of_04(older, || go_on(app, c, a, run)))
}
fn go_on(app: &App, c: &Ctx, a: &Args, mut run: Run) -> Result<Out> {
    let mut told = vec![];
    let mut images = vec![];
    let r = (|| -> Result<Value> {
        // steps that do not apply are passed over
        while run.at < run.r.steps.len() {
            let s = run.r.steps[run.at].clone();
            let calls = calls(&s, &run.env)?;
            if run.each >= calls.len() {
                let v = if s.each.is_empty() { run.results.pop().unwrap_or(Value::Null) } else { json!(std::mem::take(&mut run.results)) };
                run.env.insert(s.id.clone(), if calls.is_empty() { Value::Null } else { v });
                run.results.clear();
                (run.at, run.each) = (run.at + 1, 0);
                continue;
            }
            // with its checks or not at all
            let looking = find(&s.tool).is_some_and(|t| t.read_only) || looks(&s.tool, s.args["op"].as_str().unwrap_or(""));
            let mut one = || step(app, c, &s, calls[run.each].clone(), &run.env, &mut told, &mut images);
            let v = if looking { one()? } else { app.batch(a, if s.about.is_empty() { &s.tool } else { &s.about }, one)?.0 };
            let out = json!({"step": s.id, "number": run.at + 1, "of": run.r.steps.len(), "call": run.each + 1, "calls": calls.len(), "about": s.about, "result": brief(&v), "look": s.look});
            run.results.push(v);
            run.each += 1;
            return Ok(out);
        }
        finish(app, c, &run.r, &run.env, &mut told)?;
        Ok(json!({"done": true}))
    })();
    let n = run.n;
    match r {
        Ok(mut o) => {
            o["checks"] = json!(told);
            o["run"] = json!(format!("run:{n}"));
            if o["done"] != true {
                let more = !run.r.steps[run.at].each.is_empty() && o["call"].as_u64() < o["calls"].as_u64();
                o["next"] = if more { preview(&run.r, run.at) } else { preview(&run.r, run.at + 1) };
                RUNS.lock().1.push(run);
            }
            Ok(Out { json: o, images })
        }
        Err(e) => {
            // the step can be tried again after something was put right by hand
            let at = run.r.steps.get(run.at).map_or("the checks".into(), |s| format!("step {}", s.id));
            RUNS.lock().1.push(run);
            Err(e.context(format!("run:{n} stands at {at}; nothing of it was applied. Put it right and call next again, or stop")))
        }
    }
}
// ------------------------------------------------------------------ keeping
fn put(app: &App, c: &Ctx, a: &Args, r: &Recipe, to: &str) -> Result<Value> {
    let v = serde_json::to_value(r)?;
    let by = crate::doors::maker(app, c);
    if to == "library" {
        let f = file(&r.id)?;
        ensure!(a.bool("overwrite") == Some(true) || !f.exists(), "the library has a recipe '{}'; overwrite=true replaces it", r.id);
        if a.bool("dry_run") == Some(true) {
            return Ok(json!({"dry_run": true, "done": false, "undoable": false, "writes": [{"path": f, "there": f.exists()}], "would": format!("recipe {} is saved in the library", r.id)}));
        }
        std::fs::create_dir_all(folder())?;
        write_own(&f, serde_json::to_string_pretty(&v)?.as_bytes(), Taken::said(a.bool("overwrite") == Some(true)))?;
        return Ok(json!({"saved": r.id, "in": "library", "path": f}));
    }
    ensure!(a.bool("overwrite") == Some(true) || !app.project().story.recipes.contains_key(&r.id), "the project has a recipe '{}'; overwrite=true replaces it", r.id);
    if let Some(why) = meant(&r.id).filter(|_| !crate::makers::own(&by)) {
        bail!("'{}' is taken: {why}, and what they have on a control or in a link means that one. Choose another id; nothing was saved", r.id)
    }
    let (_, info) = app.mutate(a, &format!("Recipe {}", r.id), |p| {
        Arc::make_mut(&mut p.story).recipes.insert(r.id.clone(), v.clone());
        Ok(())
    })?;
    if a.bool("dry_run") != Some(true) {
        crate::makers::put(&put_mark(&app.project(), &r.id, r), &by)?
    }
    Ok(with(info, json!({"saved": r.id, "in": "project"})))
}
fn save(app: &App, c: &Ctx, a: &Args, r: Recipe, trusted: bool) -> Result<Out> {
    let bad = problems(&r);
    ensure!(bad.is_empty(), "the recipe is not sound: {}", bad.join("; "));
    let mut r = r;
    if r.author.is_empty() && trusted {
        r.author = c.actor.into();
    }
    // (what it says of itself is not kept)
    r.review = None;
    let o = put(app, c, a, &r, a.str("to").unwrap_or("project"))?;
    // a person who writes one knows it; what an agent writes, and what comes from a file, is read by a person first
    if a.bool("dry_run") != Some(true) {
        let m = reviews::mark(&r);
        crate::makers::made(&m, &if trusted { crate::doors::maker(app, c) } else { crate::makers::of_file(&r.id, &m, &crate::doors::maker(app, c)) })?;
        if trusted && person(app, c, "") {
            reviews::keep(&r, "person", WRITTEN)?;
        }
    }
    app.recipes_changed();
    Ok(with(o, numbers_of(json!({"reviewed": reviews::of(&r).is_some(), "hash": r.hash()}), &r)).into())
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    Ok(match a.op() {
        "list" => {
            let l: Vec<Value> = all(&p)
                .into_iter()
                .map(|(h, r, id)| match r {
                    Ok(r) => json!({"id": id, "name": text(&r.name), "about": text(&r.about), "in": h.name(), "version": r.version, "steps": r.steps.len(), "params": r.params.iter().map(|p| format!("{}{}", p.id, if p.required { " (required)" } else { "" })).collect::<Vec<_>>(), "reviewed": known(h, &r)}),
                    Err(e) => json!({"id": id, "in": h.name(), "damaged": format!("{e:#}")}),
                })
                .collect();
            json!({"recipes": l})
        }
        "get" => {
            let (h, r) = named(&p, a.need("id")?)?;
            numbers_of(json!({"in": h.name(), "reviewed": known(h, &r), "hash": r.hash(), "problems": problems(&r), "recipe": r}), &r)
        }
        "check" => {
            let v = a.get("recipe").cloned().context("'recipe' is required: the recipe as an object")?;
            match Recipe::from_value(v) {
                Ok(r) => numbers_of(json!({"problems": problems(&r), "hash": r.hash()}), &r),
                Err(e) => json!({"problems": [format!("{e:#}")]}),
            }
        }
        "run" => return run_all(app, c, a),
        "start" => return start(app, c, a),
        "next" => return next(app, c, a),
        "stop" => {
            let r = take_run(app, a)?;
            if let Err(e) = crate::doors::ends(app, c, "this run", if r.actor == "cli" { "" } else { &r.actor }) {
                RUNS.lock().1.push(r);
                return Err(e);
            }
            json!({"stopped": format!("run:{}", r.n), "recipe": r.r.id, "steps_done": r.at, "by": r.actor, "note": "what its steps did stays; history undoes it step by step"})
        }
        "save" => return save(app, c, a, Recipe::from_value(a.get("recipe").cloned().context("'recipe' is required")?)?, true),
        "from_log" => {
            let l = crate::audit::read(&app.engine.doc.snapshot());
            let n = |v: &Value| v["n"].as_i64().unwrap_or(-1);
            let (f, t) = (a.i64("from").unwrap_or(0), a.i64("until").unwrap_or(i64::MAX));
            let part: Vec<Value> = l.into_iter().filter(|c| n(c) >= f && n(c) <= t).collect();
            // what a recipe cannot hold (saving, opening, recipes themselves) is left out and named
            let (steps, out): (Vec<_>, Vec<_>) = crate::audit::steps(&part).into_iter().partition(|(t, a)| outside(t, a).is_none());
            let mut left: Vec<String> = out.into_iter().map(|x| x.0).collect();
            left.dedup();
            ensure!(!steps.is_empty(), "no call between {f} and {t} changed something (history op=log, changes=true lists them)");
            let id = a.need("id")?;
            let steps: Vec<Value> = steps.into_iter().enumerate().map(|(i, (tool, args))| {
                let mut args = args;
                if let Some(o) = args.as_object_mut() { for k in ["expect_rev", "label", "dry_run"] { o.remove(k); } }
                json!({"id": format!("step_{}", i + 1), "about": "", "tool": tool, "args": args})
            }).collect();
            let r = Recipe::from_value(json!({"recipe": recipe::FORMAT, "id": id, "version": "1.0", "name": {"en": a.str("name").unwrap_or(id), "zh": ""}, "about": {"en": "What was done here, step by step", "zh": ""}, "params": [], "steps": steps}))?;
            json!({"recipe": r, "problems": problems(&r), "left_out": left, "note": "Nothing was saved. Replace ids by ${parameters} and ${step.path}, then op=save"})
        }
        "review" => {
            let (h, r) = named(&p, a.need("id")?)?;
            ensure!(h != Home::Builtin, "'{}' came with Pounce and needs no review", r.id);
            let bad = problems(&r);
            ensure!(bad.is_empty(), "'{}' is not sound, there is nothing to approve: {}", r.id, bad.join("; "));
            ensure!(
                person(app, c, &reviews::token(&r)),
                "only the person at this Mac reviews recipes: with the window open they are asked when '{}' is run, by its name and with what it does. Nothing was done",
                r.id
            );
            // (what was read, and nothing that came in its place since)
            ensure!(a.str("hash").is_none_or(|h| h == r.hash()), "recipe '{}' is another one than the one that was read: read it again. Nothing was done", r.id);
            if a.bool("dry_run") == Some(true) {
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "would": format!("recipe {} is reviewed on this Mac, as it is now", r.id), "hash": r.hash()}).into());
            }
            let e = reviews::keep(&r, "person", a.str("note").unwrap_or(""))?;
            app.recipes_changed();
            json!({"reviewed": r.id, "by": e.by, "hash": e.hash, "on": "this Mac"})
        }
        "import" => {
            let path = abs_path(a.need("path")?);
            let t = pn_base::bounded::text(&path, 1 << 20).with_context(|| path.display().to_string())?;
            return save(app, c, a, Recipe::parse(&t)?, false);
        }
        "export" => {
            let (_, r) = named(&p, a.need("id")?)?;
            let path = crate::files::target(a, crate::files::JSON)?;
            let t = serde_json::to_string_pretty(&Recipe { review: None, ..r })?;
            crate::files::put(app, a, &path, t.as_bytes())?;
            json!({"path": path})
        }
        "remove" => {
            let id = a.need("id")?;
            let (h, _, _) = all(&p).into_iter().find(|x| x.2 == id).with_context(|| format!("there is no recipe '{id}'"))?;
            match h {
                Home::Builtin => bail!("'{id}' came with Pounce and stays"),
                Home::Project => {
                    let (_, info) = app.mutate(a, &format!("Remove recipe {id}"), |p| {
                        Arc::make_mut(&mut p.story).recipes.remove(id);
                        Ok(())
                    })?;
                    with(info, json!({"removed": id, "in": "project"}))
                }
                Home::Library => {
                    let f = file(id)?;
                    if a.bool("dry_run") == Some(true) {
                        return Ok(json!({"dry_run": true, "done": false, "undoable": false, "moves": [{"path": f, "there": f.exists()}], "would": format!("recipe {id} of the library is kept aside")}).into());
                    }
                    // kept aside, as everything that is removed from the library
                    let aside = folder().join(".Removed");
                    std::fs::create_dir_all(&aside)?;
                    sys::rename_new(&f, &pn_engine::job::free_path(&aside.join(format!("{id}.json"))))?;
                    app.recipes_changed();
                    json!({"removed": id, "in": "library", "kept_aside": aside})
                }
            }
        }
        _ => return super::eval::run(app, c, a),
    }
    .into())
}
/// Runs a recipe of which only the text is known, as `run` does (for the evaluation).
pub(super) fn run_text(app: &App, c: &Ctx, r: &Recipe, params: &Map<String, Value>) -> Result<Value> {
    pn_model::spoken::as_of_04(of_04(r), || run_text_in(app, c, r, params))
}
fn run_text_in(app: &App, c: &Ctx, r: &Recipe, params: &Map<String, Value>) -> Result<Value> {
    let bad = problems(r);
    ensure!(bad.is_empty(), "{}", bad.join("; "));
    let (mut env, mut told, mut images) = (r.values(params)?, vec![], vec![]);
    for s in &r.steps {
        let many = !s.each.is_empty();
        let mut res = vec![];
        for args in calls(s, &env)? {
            res.push(step(app, c, s, args, &env, &mut told, &mut images)?);
        }
        let v = if many { json!(res) } else { res.pop().unwrap_or(Value::Null) };
        env.insert(s.id.clone(), v);
    }
    finish(app, c, r, &env, &mut told)?;
    Ok(Value::Object(env))
}
pub(super) fn held_check(app: &App, c: &Ctx, k: &Check, env: &Map<String, Value>) -> Result<(bool, String)> {
    held(app, c, k, env, &Value::Null)
}
