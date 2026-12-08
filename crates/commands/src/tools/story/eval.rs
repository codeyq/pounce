//! The evaluation set: tasks with a starting project, a request in words, and checks of the result. They score an agent that drives the program, a
//! recipe, or the scripted agent that comes with each task; nothing of it needs a network. Beside the result it is measured whether what a client is told
//! (descriptions, schemas, examples) is enough to find the commands of a task and to call them: a text that loses what it said scores less than before.
use super::*;
use pn_story::recipe::{Check, Recipe, Step, Text};
use serde::Deserialize;
use serde_json::Map;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Task {
    task: String,
    suite: String,
    prompt: Text,
    setup: Vec<Step>,
    /// What a good agent would do, with the results of the setup at hand.
    solution: Vec<Step>,
    /// The same as plain calls, for what a recipe may not hold.
    calls: Vec<Value>,
    given: Map<String, Value>,
    /// false: there is no scripted solution (the task needs looking).
    scripted: Value,
    /// Recordings that are made for it and imported before it begins: their addresses are values of the steps.
    files: Vec<File>,
    checks: Vec<Check>,
}
/// A narration: a tone like a voice in the stretches that are named, silence between them.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct File {
    id: String,
    secs: f64,
    spoken: Vec<[f64; 2]>,
}
impl File {
    /// One channel, 16 bits: the same bytes every time.
    fn bytes(&self) -> Vec<u8> {
        const RATE: u32 = 16_000;
        let n = (self.secs.clamp(0.1, 600.0) * RATE as f64) as usize;
        let mut v = Vec::with_capacity(44 + 2 * n);
        let size = 2 * n as u32;
        v.extend(b"RIFF");
        v.extend((36 + size).to_le_bytes());
        v.extend(b"WAVEfmt ");
        v.extend(16u32.to_le_bytes());
        for x in [1u16, 1] {
            v.extend(x.to_le_bytes());
        }
        v.extend(RATE.to_le_bytes());
        v.extend((RATE * 2).to_le_bytes());
        for x in [2u16, 16] {
            v.extend(x.to_le_bytes());
        }
        v.extend(b"data");
        v.extend(size.to_le_bytes());
        for i in 0..n {
            let t = i as f64 / RATE as f64;
            let on = self.spoken.iter().any(|s| t >= s[0] && t < s[1]);
            let w = std::f64::consts::TAU * t;
            let voice = (w * 130.0).sin() + 0.5 * (w * 260.0).sin() + 0.3 * (w * 720.0).sin() + 0.2 * (w * 1300.0).sin();
            let syllable = 0.55 + 0.45 * (w * 4.0).sin();
            let x = if on { 0.16 * voice * syllable } else { 0.0 };
            v.extend(((x * 32767.0) as i16).to_le_bytes());
        }
        v
    }
}
fn all() -> Result<Vec<Task>> {
    serde_json::from_str(include_str!("../../../../story/tasks.json")).context("the tasks cannot be read")
}
fn named(id: &str) -> Result<Task> {
    let l = all()?;
    let have: Vec<String> = l.iter().map(|t| t.task.clone()).collect();
    l.into_iter().find(|t| t.task == id).with_context(|| format!("there is no task '{id}'. Tasks: {}", have.join(", ")))
}
/// Recipes that the scripted agents of the tasks write come with Pounce: exactly these are known, whoever writes them down.
pub(super) fn ours(r: &Recipe) -> bool {
    let plain = |r: &Recipe| Recipe { review: None, author: String::new(), ..r.clone() };
    let r = plain(r);
    all().into_iter().flatten().flat_map(|t| t.calls).filter_map(|c| serde_json::from_value::<Recipe>(c["args"]["recipe"].clone()).ok()).any(|x| plain(&x) == r)
}
fn recipe_of(t: &Task, steps: &[Step]) -> Recipe {
    Recipe { recipe: 1, id: t.task.clone(), version: "1".into(), name: Text { en: t.task.clone(), zh: String::new() }, params: values(&t.given), steps: steps.to_vec(), ..Default::default() }
}
struct Score {
    share: f64,
    lines: Vec<String>,
}
fn measure(app: &App, c: &Ctx, t: &Task) -> Score {
    let mut ok = 0;
    let lines = t
        .checks
        .iter()
        .map(|k| match super::recipe::held_check(app, c, k, &Map::new()) {
            Ok((h, l)) => {
                ok += h as usize;
                l
            }
            Err(e) => format!("FAIL {}: {e:#}", k.about),
        })
        .collect();
    Score { share: ok as f64 / t.checks.len().max(1) as f64, lines }
}
fn prepare(app: &App, c: &Ctx, t: &Task) -> Result<Map<String, Value>> {
    let mut given = t.given.clone();
    for f in &t.files {
        let to = cache_dir().join("Evaluation").join(format!("{}-{}.wav", t.task, f.id));
        std::fs::create_dir_all(to.parent().unwrap_or(&to)).with_context(|| format!("task {}: {}", t.task, f.id))?;
        // (the same bytes every time: whoever reads it goes on)
        let b = f.bytes();
        if std::fs::read(&to).ok().as_ref() != Some(&b) {
            write_atomic(&to, &b).with_context(|| format!("task {}: {}", t.task, f.id))?;
        }
        let o = app.call(c, "media_import", json!({"paths": [to]})).with_context(|| format!("task {}: {}", t.task, f.id))?;
        given.insert(f.id.clone(), o.json["imported"][0]["id"].clone());
    }
    if t.setup.is_empty() {
        return Ok(given);
    }
    let r = Recipe { params: values(&given), ..recipe_of(t, &t.setup) };
    let v = super::recipe::run_text(app, c, &r, &given).with_context(|| format!("task {}: setup", t.task))?;
    let mut v = v.as_object().cloned().unwrap_or_default();
    v.extend(given);
    Ok(v)
}
fn values(m: &Map<String, Value>) -> Vec<pn_story::recipe::Param> {
    m.keys().map(|k| pn_story::recipe::Param { id: k.clone(), kind: pn_story::recipe::Kind::Data, ..Default::default() }).collect()
}
/// A project of its own, the scripted agent, the score. `work` false: nobody does anything (what a score without work is).
fn rehearse(c: &Ctx, t: &Task, work: bool) -> Result<Score> {
    let app = App::new(pn_engine::Engine::new());
    let doc = app.engine.doc.clone();
    crate::bound::apart(&doc, || rehearse_in(app, c, t, work))
}
fn rehearse_in(app: Arc<App>, c: &Ctx, t: &Task, work: bool) -> Result<Score> {
    let sub = Ctx { progress: &|_, _| {}, cancelled: c.cancelled, actor: "cli" };
    let env = prepare(&app, &sub, t)?;
    if work {
        let agent = Ctx { progress: &|_, _| {}, cancelled: c.cancelled, actor: "cli" };
        for (tool, args) in plain_calls(t, &env)? {
            crate::bound::moved_on(&app.engine.doc);
            app.call(&agent, &tool, args).with_context(|| format!("task {}", t.task))?;
        }
        if !t.solution.is_empty() {
            // the results of the setup are values for the solution
            let mut given = t.given.clone();
            given.extend(env);
            for s in &t.solution {
                // every step is a call of its own, for the project as it is by then
                crate::bound::moved_on(&app.engine.doc);
                let r = Recipe { params: values(&given), ..recipe_of(t, std::slice::from_ref(s)) };
                let v = super::recipe::run_text(&app, &agent, &r, &given).with_context(|| format!("task {}: solution", t.task))?;
                given.extend(v.as_object().cloned().unwrap_or_default());
            }
        }
    }
    let s = measure(&app, &sub, t);
    app.engine.shutdown(false);
    Ok(s)
}
/// The plain calls, with what the setup made in place of its names. (What a recipe holds for itself, `${name}`, stays as it is.)
fn plain_calls(t: &Task, env: &Map<String, Value>) -> Result<Vec<(String, Value)>> {
    let mut out = vec![];
    for x in &t.calls {
        let tool = x["tool"].as_str().unwrap_or("").to_string();
        let args = if x["args"].get("recipe").is_some() { x["args"].clone() } else { pn_story::recipe::fill(&x["args"], env).with_context(|| format!("task {}", t.task))? };
        out.push((tool, args));
    }
    Ok(out)
}
// ------------------------------------------------------------------ what a client is told
/// Every call of the scripted agent: (tool, args).
fn scripted(t: &Task) -> Vec<(String, Value)> {
    let calls = t.calls.iter().map(|x| (x["tool"].as_str().unwrap_or("").to_string(), x["args"].clone()));
    t.solution.iter().map(|s| (s.tool.clone(), s.args.clone())).chain(calls).collect()
}
fn words_of(s: &str) -> Vec<String> {
    let stop = ["the", "and", "for", "that", "this", "with", "from", "its", "are", "was", "not", "into", "what", "which", "one", "two", "has", "have", "them", "they", "then", "all", "your", "you", "does", "can", "will", "there", "any", "more", "than", "only", "also", "over", "as", "is", "it", "of", "to", "in", "on", "by", "at", "or", "be", "an", "a"];
    let plain = |w: &str| {
        let w = w.to_lowercase();
        let cut = |w: &str, e: &str| w.strip_suffix(e).filter(|x| x.len() >= 3).map(str::to_string);
        cut(&w, "ing").or_else(|| cut(&w, "ies")).or_else(|| cut(&w, "es")).or_else(|| cut(&w, "ed")).or_else(|| cut(&w, "s")).unwrap_or(w)
    };
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() >= 2 && !stop.contains(&w.to_lowercase().as_str())).map(plain).collect()
}
/// Tools by how well their texts answer a request in words: the place of each, 1 the best. (Counting words is all it does; who reads well finds more.)
fn places(prompt: &str) -> std::collections::BTreeMap<&'static str, usize> {
    let all = super::super::all();
    let texts: Vec<(Vec<String>, Vec<String>)> = all.iter().map(|t| (words_of(&format!("{} {} {}", t.name.replace('_', " "), t.title, t.ops.join(" ").replace('_', " "))), words_of(t.desc))).collect();
    let mut asked = words_of(prompt);
    asked.sort();
    asked.dedup();
    let n = all.len() as f64;
    let weight = |w: &String| (n / (1.0 + texts.iter().filter(|t| t.0.contains(w) || t.1.contains(w)).count() as f64)).ln().max(0.0);
    let weights: Vec<f64> = asked.iter().map(weight).collect();
    let mut v: Vec<(f64, &'static str)> = all
        .iter()
        .zip(&texts)
        .map(|(t, (head, body))| {
            let s: f64 = asked
                .iter()
                .zip(&weights)
                .map(|(w, k)| {
                    let times = body.iter().filter(|x| *x == w).count() as f64;
                    k * (2.0 * head.contains(w) as u8 as f64 + times / (times + 1.5))
                })
                .sum();
            // (a long text holds more words of everything)
            (s / (1.0 + (body.len() as f64 / 400.0)).sqrt(), t.name)
        })
        .collect();
    v.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
    v.into_iter().enumerate().map(|(i, x)| (x.1, i + 1)).collect()
}
/// What a call needs to be known, and what of it nothing says: the tool and its op in the description, every argument with what it means, its choices.
fn told(t: &Task) -> (usize, Vec<String>) {
    let (mut facts, mut missing) = (0, vec![]);
    for (tool, args) in scripted(t) {
        let mut fact = |ok: bool, what: String| {
            facts += 1;
            if !ok {
                missing.push(what)
            }
        };
        let Some(x) = find(&tool) else {
            fact(false, format!("{tool}: there is no such tool"));
            continue;
        };
        let mut said: std::collections::HashSet<&str> = x.desc.split(|c: char| !c.is_alphanumeric() && c != '_').collect();
        let (schema, listed) = (x.input_schema(), x.listed());
        fact(x.desc.len() > 40 && !listed.0.is_empty(), format!("{tool}: no description"));
        let op = args["op"].as_str();
        if let Some(op) = op {
            fact(x.ops.contains(&op) && said.contains(op), format!("{tool}: op={op} is not described"));
        }
        // an argument is explained in the schema, or by name in the description
        let examples = json!(crate::examples::of(&tool)).to_string();
        for (k, v) in args.as_object().into_iter().flatten().filter(|x| x.0 != "op") {
            let p = &schema["properties"][k];
            let own = p["description"].as_str().is_some_and(|d| d.len() > 2);
            if examples.contains(&format!("\"{k}\"")) {
                said.insert(k);
            }
            fact(!p.is_null() && (own || said.contains(k.as_str())), format!("{tool}: {k} is not described"));
            fact(op.is_none_or(|op| crate::uses::takes(&tool, op, k) || crate::uses::unread(&tool, op)) || p.is_null(), format!("{tool}: op={} does not take {k}", op.unwrap_or("")));
            if let (Some(l), Some(v)) = (p["enum"].as_array(), v.as_str().filter(|v| !v.contains("${"))) {
                fact(l.iter().any(|x| x == v), format!("{tool}: {k}={v} is no choice"));
            }
        }
    }
    (facts, missing)
}
/// As the last one was: what is worse now is named. (`crates/story/eval.json`.)
fn before() -> Map<String, Value> {
    serde_json::from_str(include_str!("../../../../story/eval.json")).unwrap_or_default()
}
/// What of a task scores less than it did.
fn less(task: &str, was: &Value, is: &Value) -> Vec<Value> {
    let fell = |k: &str| was[k].as_f64().zip(is[k].as_f64()).is_some_and(|(x, y)| y < x - 1e-6);
    ["score", "told", "found"].iter().filter(|k| fell(k)).map(|k| json!({"task": task, "what": k, "was": was[*k], "is": is[*k]})).collect()
}
/// The tools of a task that are found among the first ones by the words of its request.
const FIRST: usize = 12;
fn reading(t: &Task) -> Value {
    let (facts, missing) = told(t);
    let of = places(&t.prompt.en);
    let mut tools: Vec<String> = scripted(t).into_iter().map(|x| x.0).collect();
    tools.sort();
    tools.dedup();
    let found: Map<String, Value> = tools.iter().map(|x| (x.clone(), json!(of.get(x.as_str())))).collect();
    let first = tools.iter().filter(|x| of.get(x.as_str()).is_some_and(|p| *p <= FIRST)).count();
    json!({
        "told": r3((facts - missing.len()) as f64 / facts.max(1) as f64), "not_told": missing,
        "found": r3(first as f64 / tools.len().max(1) as f64), "places": found,
    })
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let suite = a.str("suite");
    let wanted = |t: &Task| suite.is_none_or(|s| t.suite == s) && a.str("task").is_none_or(|x| t.task == x);
    Ok(match a.op() {
        "tasks" => {
            ensure!(suite.is_none_or(|s| all().is_ok_and(|l| l.iter().any(|t| t.suite == s))), "there is no suite '{}'", suite.unwrap_or(""));
            if let Some(t) = a.str("task") {
                named(t)?;
            }
            let l: Vec<Value> = all()?.iter().filter(|t| wanted(t)).map(|t| json!({"task": t.task, "suite": t.suite, "prompt": t.prompt, "checks": t.checks.len(), "scripted": t.scripted != json!(false)})).collect();
            json!({"tasks": l, "how": "recipe(op=setup, task) opens its starting project, solve it with the other tools, recipe(op=score, task) measures the result"})
        }
        "eval" => {
            let l: Vec<Task> = all()?.into_iter().filter(|t| wanted(t)).collect();
            ensure!(!l.is_empty(), "no task fits{}; recipe(op=tasks) lists them", ["suite", "task"].iter().filter_map(|k| a.str(k).map(|v| format!(" {k} '{v}'"))).collect::<String>());
            let mut out = vec![];
            let (mut sum, mut none, mut n, mut scripted) = (0.0, 0.0, 0.0, 0.0);
            let (was, mut worse, mut texts) = (before(), vec![], [0.0, 0.0]);
            for (i, t) in l.iter().enumerate() {
                ensure!(!(c.cancelled)(), "cancelled");
                (c.progress)(i as f64 / l.len() as f64, &t.task);
                let idle = rehearse(c, t, false)?;
                none += idle.share;
                n += 1.0;
                if t.scripted == json!(false) {
                    out.push(json!({"task": t.task, "suite": t.suite, "score": null, "without_work": r3(idle.share), "note": "no scripted agent: it needs looking"}));
                    continue;
                }
                // (a task whose commands fail scores what is there then, and says why)
                let (share, lines) = match rehearse(c, t, true) {
                    Ok(s) => (s.share, s.lines),
                    Err(e) => (0.0, vec![format!("FAIL {e:#}")]),
                };
                sum += share;
                scripted += 1.0;
                let mut o = with(json!({"task": t.task, "suite": t.suite, "score": r3(share), "without_work": r3(idle.share), "checks": lines}), reading(t));
                worse.extend(less(&t.task, was.get(&t.task).unwrap_or(&Value::Null), &o));
                (texts[0], texts[1]) = (texts[0] + o["told"].as_f64().unwrap_or(0.0), texts[1] + o["found"].as_f64().unwrap_or(0.0));
                if o["not_told"].as_array().is_some_and(Vec::is_empty) {
                    o.as_object_mut().map(|o| o.remove("not_told"));
                }
                out.push(o);
            }
            let mean = |x: f64| r3(x / f64::max(scripted, 1.0));
            json!({"tasks": out, "scripted_score": mean(sum), "score_without_work": r3(none / f64::max(n, 1.0)), "told": mean(texts[0]), "found": mean(texts[1]), "worse_than_before": worse})
        }
        "setup" => {
            let t = named(a.need("task")?)?;
            // what is open is replaced only when it is kept
            let kept = app.engine.doc.autosave().context("the open project cannot be kept (save it or make room); nothing was done")?;
            app.engine.playback.pause();
            app.engine.frames.close_all();
            app.engine.doc.reset(Project { name: format!("Task {}", t.task), ..Project::for_new() });
            crate::bound::moved_on(&app.engine.doc);
            // the start is nobody's work
            let sub = Ctx { progress: c.progress, cancelled: c.cancelled, actor: "cli" };
            let made = prepare(app, &sub, &t)?;
            json!({"task": t.task, "prompt": t.prompt, "made": made.keys().filter(|k| t.files.iter().any(|f| f.id == **k) || t.given.contains_key(*k)).map(|k| (k.clone(), made[k].clone())).collect::<Map<_, _>>(), "rev": app.engine.doc.revision(), "previous_autosaved_to": kept})
        }
        _ => {
            let t = named(a.need("task")?)?;
            let s = measure(app, c, &t);
            let calls = crate::audit::read(&app.engine.doc.snapshot());
            json!({"task": t.task, "score": r3(s.share), "checks": s.lines, "calls": calls.len(), "failed_calls": calls.iter().filter(|c| c.get("error").is_some()).count()})
        }
    }
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn task(v: Value) -> Task {
        serde_json::from_value(v).unwrap()
    }
    /// What a client is told is enough for a call, or it is named what is not: an op, an argument, a choice, a tool.
    #[test]
    fn what_is_not_told_is_named() {
        let t = |tool: &str, args: Value| task(json!({"task": "t", "suite": "s", "prompt": {"en": "x"}, "scripted": "calls", "calls": [{"tool": tool, "args": args}]}));
        let none: [&str; 0] = [];
        assert_eq!(told(&t("edit", json!({"op": "close_all_gaps", "track": "V1"}))).1, none);
        for (tool, args, want) in [
            ("edit", json!({"op": "mend_gaps"}), "op=mend_gaps"),
            ("edit", json!({"op": "close_all_gaps", "colour": "red"}), "colour is not described"),
            ("edit", json!({"op": "close_all_gaps", "dtrack": 1}), "does not take dtrack"),
            ("edit", json!({"op": "move", "clips": ["clip:1"], "dt": "1", "mode": "sideways"}), "mode=sideways is no choice"),
            ("mend", json!({}), "no such tool"),
        ] {
            let (facts, missing) = told(&t(tool, args));
            assert!(facts > 0 && missing.iter().any(|m| m.contains(want)), "{want}: {missing:?}");
        }
    }
    /// Where the words of a request lead: to the tool whose text has them.
    #[test]
    fn words_find_their_tool() {
        for (words, tool) in [("close every gap on the track of the timeline and delete clips", "edit"), ("add a marker with a name and a colour at a time", "marker"), ("loudness of the mix in LUFS", "audio_measure")] {
            let at = places(words)[tool];
            assert!(at <= FIRST, "'{words}': {tool} is number {at}");
        }
        assert!(places("close every gap on the track")["edit"] < places("close every gap on the track")["audio_measure"]);
    }
    #[test]
    fn what_fell_is_told() {
        let was = json!({"score": 1.0, "told": 1.0, "found": 0.5});
        assert!(less("t", &was, &was).is_empty() && less("t", &Value::Null, &was).is_empty());
        let l = less("t", &was, &json!({"score": 1.0, "told": 0.9, "found": 0.0}));
        assert_eq!(l, [json!({"task": "t", "what": "told", "was": 1.0, "is": 0.9}), json!({"task": "t", "what": "found", "was": 0.5, "is": 0.0})]);
        // and what got better is no news
        assert!(less("t", &was, &json!({"score": 1.0, "told": 1.0, "found": 1.0})).is_empty());
    }
    /// The recording of a task is the same bytes every time, and voice where the task says, silence elsewhere.
    #[test]
    fn the_recording_is_made() {
        let f = File { id: "v".into(), secs: 3.0, spoken: vec![[1.0, 2.0]] };
        let b = f.bytes();
        assert_eq!((b.len(), &b[..4], b == f.bytes()), (44 + 2 * 48_000, &b"RIFF"[..], true));
        let loud = |a: usize, z: usize| b[44 + 2 * a..44 + 2 * z].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs()).max().unwrap();
        assert!(loud(0, 16_000) == 0 && loud(16_000, 32_000) > 3_000 && loud(32_000, 48_000) == 0);
    }
}
