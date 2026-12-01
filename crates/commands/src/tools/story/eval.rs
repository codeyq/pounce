//! The evaluation set: tasks with a starting project, a request in words, and checks of the result. They score an agent that drives the program, a
//! recipe, or the scripted agent that comes with each task; nothing of it needs a network.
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
    checks: Vec<Check>,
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
    let params = t.given.keys().map(|k| pn_story::recipe::Param { id: k.clone(), kind: pn_story::recipe::Kind::Data, ..Default::default() }).collect();
    Recipe { recipe: 1, id: t.task.clone(), version: "1".into(), name: Text { en: t.task.clone(), zh: String::new() }, params, steps: steps.to_vec(), ..Default::default() }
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
    let v = super::recipe::run_text(app, c, &recipe_of(t, &t.setup), &t.given).with_context(|| format!("task {}: setup", t.task))?;
    Ok(v.as_object().cloned().unwrap_or_default())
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
        for x in &t.calls {
            app.call(&agent, x["tool"].as_str().unwrap_or(""), x["args"].clone()).with_context(|| format!("task {}", t.task))?;
        }
        if !t.solution.is_empty() {
            // the results of the setup are values for the solution
            let mut given = t.given.clone();
            given.extend(env);
            let r = Recipe { params: given.keys().map(|k| pn_story::recipe::Param { id: k.clone(), kind: pn_story::recipe::Kind::Data, ..Default::default() }).collect(), ..recipe_of(t, &t.solution) };
            super::recipe::run_text(&app, &agent, &r, &given).with_context(|| format!("task {}: solution", t.task))?;
        }
    }
    let s = measure(&app, &sub, t);
    app.engine.shutdown(false);
    Ok(s)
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
                let s = rehearse(c, t, true)?;
                sum += s.share;
                scripted += 1.0;
                out.push(json!({"task": t.task, "suite": t.suite, "score": r3(s.share), "without_work": r3(idle.share), "checks": s.lines}));
            }
            json!({"tasks": out, "scripted_score": r3(sum / f64::max(scripted, 1.0)), "score_without_work": r3(none / f64::max(n, 1.0))})
        }
        "setup" => {
            let t = named(a.need("task")?)?;
            // what is open is replaced only when it is kept
            let kept = app.engine.doc.autosave().context("the open project cannot be kept (save it or make room); nothing was done")?;
            app.engine.playback.pause();
            app.engine.frames.close_all();
            app.engine.doc.reset(Project { name: format!("Task {}", t.task), ..Default::default() });
            crate::bound::moved_on(&app.engine.doc);
            // the start is nobody's work
            let sub = Ctx { progress: c.progress, cancelled: c.cancelled, actor: "cli" };
            prepare(app, &sub, &t)?;
            json!({"task": t.task, "prompt": t.prompt, "rev": app.engine.doc.revision(), "previous_autosaved_to": kept})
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
