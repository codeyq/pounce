//! Scripts as a command: running one, the library, a person's review, the clients for programs outside, and intents by name.
use super::*;
use crate::doors::Door;
use crate::scripts::{self, EXAMPLES, Job, Kept, Lang, clients, intents};
use std::time::Duration;

macro_rules! scripts_do {
    () => {
        "Scripts in Python and JavaScript over the same commands: pounce.timeline.create(name=\"A\") in Python, pounce.timeline.create({name: \"A\"}) in JavaScript; a command without operations is called itself (pounce.project_get()); args holds what was given; the value of the last line is the result; print (console.log) is kept. Off until the person at this Mac has switched scripts on (Settings > Connections). JavaScript has the commands and nothing else: no files, no network. Python can do whatever its person can. op=run(lang, code or name, args?, timeout seconds=600): what an agent runs, and nobody has reviewed on this Mac as it is, the window asks the person about, with its text; without a window it is refused. Its commands are called in the name and with the rights of whoever runs it ; list ; get(name) ; save(name, lang, code, note?, overwrite?) ; remove(name) ; review(lang, code | name): the person finds it good ; stop(run?) ends what runs (one that was asked to end and goes on, for good) ; client(lang, path, overwrite?) writes pounce.py or pounce.js for programs outside of Pounce (over MCP; they are agents) ; examples ; intents what links, AppleScript and Shortcuts can ask for ; intent(name, args) does one. Links are pounce://intent/go_to?time=01:00:05:00 (setting links)."
    };
}
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "script", title: "Scripts", zh: "脚本", core: false, ro: false, destr: false, idem: false, ops: &["run", "list", "get", "save", "remove", "review", "stop", "client", "examples", "intents", "intent", "panel_install", "panels", "panel_remove"],
            desc: concat!(scripts_do!(), " panel_install(path, overwrite?, hash? the mark that dry_run says): a folder with pounce-panel.json {name, entry: an HTML page, permissions: {tools: [names], scopes: [read, edit, render, files, delete]}}, by the person alone, who agrees to that (setting panels); its page calls pounce.call(tool, args) as the agent 'panel NAME', held to its manifest and to the person's scopes, also in what it sets up for later; it has no network, and without the scope files it sees the files of the project and no others ; panels ; panel_remove(name)."),
            schema: || obj(json!({"lang": en(&["python", "javascript"], "Language."), "code": st("The script."), "name": st("Script of the library, intent, or panel (panel_remove)."), "args": free("What the script finds in args; of an intent."), "timeout": num("Seconds, up to 3600."), "note": st("What it is for."), "run": int("stop: which (list)."), "path": st("File of the client; panel_install: the panel's folder."), "overwrite": boolean("Replace what is there."), "hash": st("panel_install: of what was read (dry_run: mark).")})), run }.into(),
    ]
}
/// The command as a version tells of it that has scripts, and holds panels of others back (`doors::HELD`).
pub(super) fn without_panels() -> ToolDef {
    D { name: "script", title: "Scripts", zh: "脚本", core: false, ro: false, destr: false, idem: false, ops: &["run", "list", "get", "save", "remove", "review", "stop", "client", "examples", "intents", "intent"],
        desc: scripts_do!(),
        schema: || obj(json!({"lang": en(&["python", "javascript"], "Language."), "code": st("The script."), "name": st("Script of the library, or intent."), "args": free("What the script finds in args; of an intent."), "timeout": num("Seconds, up to 3600."), "note": st("What it is for."), "run": int("stop: which (list)."), "path": st("File of the client."), "overwrite": boolean("Replace what is there.")})), run }
    .into()
}
/// The text of a call: its own, or that of the library.
fn text(a: &Args) -> Result<(Lang, String, String)> {
    match (a.str("code"), a.str("name")) {
        (Some(c), None) => Ok((Lang::parse(a.need("lang")?)?, c.to_string(), "script".into())),
        (None, Some(n)) => {
            if let Some(e) = EXAMPLES.iter().find(|e| e.0 == n) {
                return Ok((e.1, e.2.to_string(), n.into()));
            }
            let k = scripts::load(n.trim())?;
            Ok((Lang::parse(&k.lang)?, k.code, k.name))
        }
        _ => bail!("give code (with lang), or the name of a script of the library"),
    }
}
/// A script of the library that was kept by 0.4.x: what it gives and is given says contrast and saturation of a node as the factor that the file
/// keeps (G-52a), and it runs so.
fn of_04(a: &Args) -> bool {
    a.str("code").is_none() && a.str("name").is_some_and(|n| !EXAMPLES.iter().any(|e| e.0 == n) && scripts::load(n.trim()).is_ok_and(|k| k.version < scripts::NUMBERS))
}
/// A script that a call runs and that nobody has found good on this Mac.
#[derive(Clone, Debug)]
pub struct Unread {
    pub token: String,
    pub lang: Lang,
    pub name: String,
    pub code: String,
    /// What it is given, where that matters (a program of Python in the hands of an agent).
    pub given: String,
    /// The person has written it.
    pub own: bool,
}
/// For an agent.
pub fn unread_scripts(tool: &str, args: &Value) -> Vec<Unread> {
    unread_by("agent:", tool, args)
}
/// `who`: in whose name the call is made.
pub fn unread_by(who: &str, tool: &str, args: &Value) -> Vec<Unread> {
    let within = |t: &str, a: &Value| unread_by(who, t, a);
    match (tool, args["op"].as_str().unwrap_or("")) {
        ("command_run", _) => within(args["id"].as_str().unwrap_or(""), &args["args"]),
        ("batch", _) => args["ops"].as_array().into_iter().flatten().flat_map(|o| within(o["tool"].as_str().unwrap_or(""), &o["args"])).collect(),
        ("macro", "run") => super::macro_steps(args).iter().flat_map(|(t, a)| within(t, a)).collect(),
        ("script", "intent") => {
            let m = args["args"].as_object().cloned().unwrap_or_default();
            intents::find(args["name"].as_str().unwrap_or("")).and_then(|i| i.call(&m)).map(|(t, a)| within(t, &a)).unwrap_or_default()
        }
        ("script", "run") if args["dry_run"] != true => {
            let Ok(a) = Args::new(args.clone()) else { return vec![] };
            match text(&a) {
                Ok((lang, code, name)) if !good_for(who, lang, &code, &args["args"]) => {
                    let given = if args["args"].as_object().is_some_and(|o| !o.is_empty()) { args["args"].to_string() } else { String::new() };
                    vec![Unread { token: scripts::token_with(lang, &code, &args["args"]), own: written(lang, &code).is_some_and(|b| crate::makers::own(&b)), lang, name, code, given }]
                }
                _ => vec![],
            }
        }
        _ => vec![],
    }
}
/// It has the commands and nothing else, as far as the call says: JavaScript.
pub(crate) fn commands_alone(args: &Value) -> bool {
    Args::new(args.clone()).and_then(|a| text(&a)).is_ok_and(|t| t.0 == Lang::JavaScript)
}
static NEVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn good(lang: Lang, code: &str) -> bool {
    EXAMPLES.iter().any(|e| e.1 == lang && e.2 == code) || scripts::reviewed(lang, code)
}
/// It is good for whoever runs it. An agent that runs a program of Python gives it what it works on, and Python can do whatever the person can: what it is given is read
/// with it, and what the person has written for themselves is not yet good for agents. (JavaScript has the commands alone, and each of them is the agent's own call.)
fn good_for(who: &str, lang: Lang, code: &str, args: &Value) -> bool {
    let nothing = args.as_object().is_none_or(|o| o.is_empty());
    let example = nothing && EXAMPLES.iter().any(|e| e.1 == lang && e.2 == code);
    if who.starts_with("agent:") && lang == Lang::Python { example || scripts::reviewed_run(lang, code, args) } else { good(lang, code) }
}
/// Who wrote a text here, known by what it is.
fn written(lang: Lang, code: &str) -> Option<String> {
    crate::makers::of(&scripts::hash(lang, code)).or_else(|| scripts::kept_by(lang, code))
}
/// In whose name a text runs besides that of whoever runs it: who wrote it. A text that comes with the call, and that nobody here is known to have written, was written by
/// whoever calls (empty); one that is kept under a name and that nobody is known to have written came from elsewhere.
fn written_by(app: &App, lang: Lang, code: &str, name: Option<&str>) -> String {
    if EXAMPLES.iter().any(|e| e.1 == lang && e.2 == code) {
        return String::new();
    }
    match (written(lang, code).or_else(|| app.scripts.shown_by(lang, code)), name) {
        (None, None) => String::new(),
        (by, name) => crate::doors::in_name(app, &by.unwrap_or_default(), &format!("{} ({})", name.unwrap_or("a script").trim(), scripts::hash(lang, code))),
    }
}
/// `typed`: the text came with the call. A name says nothing: another text may stand under it by now.
fn may(app: &App, c: &Ctx, lang: Lang, code: &str, args: &Value, typed: bool) -> Result<()> {
    // what a person types and runs is the person's
    if good_for(c.actor, lang, code, args) || typed && crate::doors::person(app, c) {
        return Ok(());
    }
    let token = scripts::token_with(lang, code, args);
    if let Some(who) = c.actor.strip_prefix("agent:") {
        // (this once: that it is good is said by script op=review, by the person)
        if app.activity.granted(who, &token) {
            return Ok(());
        }
    } else if crate::doors::typed(app, c, &NEVER, &token) {
        return scripts::review(lang, code);
    } else if crate::doors::typed(app, c, &app.may_review, "") {
        return Ok(());
    }
    // (the person has found its text good for themselves)
    ensure!(!(c.actor.starts_with("agent:") && good(lang, code)), "nobody has reviewed this script for agents, with what it is given. With the window open the person is asked when it is run, with its text and what it is given; script(op=review) is the person's. Nothing was done");
    bail!("nobody has reviewed this script on this Mac as it is. With the window open the person is asked when it is run, with its text; script(op=review) is the person's. Nothing was done")
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let dry = app.rehearsing(a);
    Ok(match a.op() {
        // panels of others (script-panels)
        "panel_install" => {
            app.through(Door::Panels)?;
            let path = abs_path(a.need("path")?);
            // (a rehearsal says what the call would do: of somebody else than the person, nothing)
            if dry {
                return Ok(crate::panels::rehearsed(&crate::panels::may_install(app, c, &path)?).into());
            }
            crate::panels::install(app, c, &path, a.bool("overwrite") == Some(true), a.str("hash"))?.into()
        }
        "panels" => crate::panels::list().into(),
        "panel_remove" => {
            let name = a.need("name")?;
            crate::panels::may_remove(app, c)?;
            if dry {
                crate::panels::find(name)?;
                return Ok(json!({"dry_run": true, "done": false, "would": format!("the panel '{name}' is removed")}).into());
            }
            crate::panels::remove(app, c, name)?.into()
        }
        "run" => {
            let (lang, code, name) = text(a)?;
            app.through(Door::Scripts)?;
            let t = a.f64("timeout").unwrap_or(600.0);
            ensure!((1.0..=3600.0).contains(&t), "timeout: 1 to 3600 seconds");
            let args = a.get("args").cloned().unwrap_or_else(|| json!({}));
            if dry {
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "would": format!("the {} script '{name}' is run ({} letters)", lang.id(), code.chars().count()), "reviewed": good(lang, &code)}).into());
            }
            if let Some(n) = a.str("name") {
                crate::activity::Activity::was_read(&format!("script '{}'", n.trim()), &scripts::hash(lang, &code))?
            }
            may(app, c, lang, &code, &args, a.str("code").is_some())?;
            // its calls are those of whoever runs it; a person's count like those at the terminal
            let actor = if c.actor == "person" { "cli" } else { c.actor };
            let sub = Ctx { progress: c.progress, cancelled: c.cancelled, actor };
            let by = written_by(app, lang, &code, a.str("name"));
            let mine = crate::doors::person(app, c) && (by.is_empty() || crate::makers::own(&by));
            let older = of_04(a);
            let go = || pn_model::spoken::as_of_04(older, || scripts::run(app, &sub, &by, &Job { lang, code: &code, name: &name, args, timeout: Duration::from_secs_f64(t) }, &|l| (c.progress)(0.0, l)));
            let r = if mine { crate::activity::Activity::mine(go) } else { go() }?;
            if !r.error.is_empty() {
                let at = r.line.map_or(String::new(), |l| format!(" (line {l})"));
                let mut said = r.printed.iter().rev().take(20).cloned().collect::<Vec<_>>();
                said.reverse();
                let more = if said.is_empty() { String::new() } else { format!(". It printed: {}", said.join(" / ")) };
                bail!("{}{at}. {} commands were called before; what they did is in the history{more}", r.error.trim_end_matches('.'), r.calls)
            }
            serde_json::to_value(r)?
        }
        "list" => {
            let l: Vec<Value> = scripts::list()
                .into_iter()
                .map(|k| match k {
                    Ok(k) => {
                        let lang = Lang::parse(&k.lang).unwrap_or(Lang::Python);
                        json!({"name": k.name, "lang": k.lang, "note": k.note, "by": crate::activity::shown(&k.by), "lines": k.code.lines().count(), "reviewed": good(lang, &k.code), "hash": scripts::hash(lang, &k.code)})
                    }
                    Err(e) => json!({"problem": e}),
                })
                .collect();
            json!({"on": app.doors.open(Door::Scripts), "scripts": l, "running": app.scripts.list().into_iter().map(|r| json!({"run": r.0, "name": r.1, "goes_on": app.scripts.go_on().contains(&r).then_some(true)})).collect::<Vec<_>>(), "python": scripts::python()})
        }
        "get" => {
            let asked = Args::new(json!({"name": a.need("name")?}))?;
            let (lang, code, name) = text(&asked)?;
            let mut o = json!({"name": name, "lang": lang.id(), "code": code, "reviewed": good(lang, &code), "hash": scripts::hash(lang, &code)});
            if of_04(&asked) {
                o["numbers"] = json!("of 0.4: what it gives and is given says contrast and saturation of a node as the factor that the project file keeps (1 = as it is, 0 = none), and it runs so; saved again, it is read in the numbers of now (0 = as it is, -100 = none)");
            }
            o
        }
        "save" => {
            let lang = Lang::parse(a.need("lang")?)?;
            let k = Kept { name: a.need("name")?.trim().into(), lang: lang.id().into(), code: a.need("code")?.into(), note: a.str("note").unwrap_or("").into(), by: crate::doors::maker(app, c), ..Default::default() };
            // (the person is asked by it, and reads it in the list: it is what it looks like)
            ensure!(plain::name(&k.name, 60) == k.name, "name: up to 60 letters in one line, with nothing in it that is not seen");
            ensure!(!EXAMPLES.iter().any(|e| e.0 == k.name), "'{}' comes with Pounce; give another name", k.name);
            if dry {
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "would": format!("the script '{}' is kept in the library", k.name)}).into());
            }
            scripts::store(&k, a.bool("overwrite") == Some(true))?;
            crate::makers::made(&scripts::hash(lang, &k.code), &k.by)?;
            if crate::doors::person(app, c) {
                scripts::review(lang, &k.code)?
            }
            json!({"saved": k.name, "lang": lang.id(), "reviewed": good(lang, &k.code), "hash": scripts::hash(lang, &k.code)})
        }
        "remove" => {
            let n = a.need("name")?.trim();
            if dry {
                scripts::load(n)?;
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "would": format!("the script '{n}' is removed")}).into());
            }
            let k = scripts::remove(n)?;
            json!({"removed": n, "back": {"op": "save", "name": k.name, "lang": k.lang, "code": k.code, "note": k.note}})
        }
        "review" => {
            let (lang, code, name) = text(a)?;
            ensure!(super::hook::reviewer(app, c, ""), "only the person at this Mac reviews scripts: with the window open they are asked when one is run. Nothing was done");
            if !dry {
                scripts::review_run(lang, &code, a.get("args").unwrap_or(&Value::Null))?
            }
            json!({"reviewed": name, "on": "this Mac", "hash": scripts::hash(lang, &code), "dry_run": dry})
        }
        "stop" => {
            let n = a.i64("run").map(|n| n as u64);
            json!({"stopped": app.scripts.stop(n, &|by| crate::doors::ends(app, c, "this script", by).is_ok())})
        }
        "client" => {
            let lang = Lang::parse(a.need("lang")?)?;
            let path = abs_path(a.need("path")?);
            let program = crate::assistants::exe();
            if dry {
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "would": format!("{} is written", path.display())}).into());
            }
            let text = if lang == Lang::Python { clients::python_file(&program) } else { clients::javascript_file(&program) };
            crate::files::put(app, a, &path, text.as_bytes())?;
            json!({"written": path, "lang": lang.id(), "commands": super::all().len()})
        }
        "examples" => json!({"examples": EXAMPLES.iter().map(|e| json!({"name": e.0, "lang": e.1.id(), "code": e.2})).collect::<Vec<_>>()}),
        "intents" => json!({"on": app.doors.open(Door::Links), "intents": intents::there().map(|i| json!({"name": i.name, "title": i.title, "title_zh": i.title_zh, "args": i.args.iter().map(|x| json!({"name": x.0, "required": x.1})).collect::<Vec<_>>(), "changes": i.reach == intents::Does::Changes, "link": format!("pounce://intent/{}{}", i.name, if i.args.is_empty() { String::new() } else { format!("?{}", i.args.iter().map(|x| format!("{}=", x.0)).collect::<Vec<_>>().join("&")) })})).collect::<Vec<_>>()}),
        _ => {
            let i = intents::find(a.need("name")?.trim())?;
            let m = a.get("args").and_then(Value::as_object).cloned().unwrap_or_default();
            let (tool, args) = i.call(&m)?;
            if dry {
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "would": i.words(&m), "tool": tool, "args": args}).into());
            }
            let o = app.activity.set_up("link", "", || app.call(c, tool, args))?;
            return Ok(Out { json: json!({"intent": i.name, "answer": o.json}), images: o.images });
        }
    }
    .into())
}
impl App {
    /// What an intent runs that is kept under a name, whole, and the call that runs exactly that: whoever is asked about it reads it. None: its arguments say it all.
    pub fn whole(&self, i: &intents::Intent, m: &serde_json::Map<String, Value>) -> Result<Option<(String, &'static str, Value)>> {
        let (tool, a) = i.call(m)?;
        Ok(match tool {
            "script" => {
                self.through(Door::Scripts)?;
                let (lang, code, name) = text(&Args::new(a)?)?;
                // (whose it is now it is when the answer comes)
                self.scripts.was_shown(lang, &code, written(lang, &code).or_else(|| scripts::load(&name).ok().map(|k| k.by)).unwrap_or_default());
                Some((code.clone(), tool, json!({"op": "run", "lang": lang.id(), "code": code})))
            }
            // (by what it is: another one that has its name when the answer comes is not run)
            "macro" | "recipe" => {
                let it = if tool == "macro" { super::macros::shown(a["name"].as_str().unwrap_or("")) } else { super::story::recipe_shown(self, a["id"].as_str().unwrap_or("")) };
                let (text, hash) = it.with_context(|| format!("there is no {tool} of that name"))?;
                let mut a = a;
                a["hash"] = json!(hash);
                Some((text, tool, a))
            }
            _ => None,
        })
    }
    /// A link that another program opened: what it asks for, or why not. (Nothing is done here: the window asks first.)
    pub fn link(&self, url: &str) -> Result<(&'static intents::Intent, serde_json::Map<String, Value>)> {
        self.through(Door::Links)?;
        intents::link(url)
    }
    /// AppleScript: an intent by its name, or any command with its arguments as JSON; answers as JSON. It is an agent to Pounce, whoever runs it.
    pub fn apple_event(&self, what: &str, name: &str, args: &str) -> Result<String> {
        self.apple_event_of("", what, name, args)
    }
    /// `program`: which one asks, as macOS says it; what one was allowed another one is not.
    pub fn apple_event_of(&self, program: &str, what: &str, name: &str, args: &str) -> Result<String> {
        self.through(Door::Links)?;
        let a: Value = if args.trim().is_empty() { json!({}) } else { serde_json::from_str(args).context("the arguments are no JSON")? };
        ensure!(a.is_object(), "the arguments are an object: {{\"time\": \"01:00:05:00\"}}");
        let actor = if program.is_empty() { "agent:AppleScript".to_string() } else { format!("agent:AppleScript of {}", crate::doors::name_of(program, 200)) };
        let c = Ctx { actor: &actor, ..Ctx::none() };
        let (tool, args) = match what {
            "intent" => intents::find(name.trim())?.call(a.as_object().context("arguments")?)?,
            _ => (name.trim(), a),
        };
        self.admit(&c, tool, &args)?;
        let o = self.call(&c, tool, args)?;
        Ok(o.json.to_string())
    }
}
