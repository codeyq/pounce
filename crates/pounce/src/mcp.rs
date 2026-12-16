//! The MCP face of the command registry: every `ToolDef` is a tool, the project is a resource, common work is a prompt (I-11, E-1).
use pn_base::*;
use pn_commands::{App, Ctx, Out, ToolDef, tools};
use pn_mcp::{CallCtx, Client, Config, Content, Prompt, PromptOutput, Registry, Resource, ResourceBody, Server, ServerInfo, Template, Tool, ToolOutput};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// The most that tools/list may have, in bytes of the line that a client gets.
#[cfg(test)]
const TOOLS_ON_THE_WIRE: usize = 30_000;

/// Server with the whole registry for `app`.
pub fn server(app: &Arc<App>) -> Server {
    let _ = app.commit.set(env!("PN_COMMIT"));
    let reg = Registry::new();
    let mut info = ServerInfo::new("pounce", env!("CARGO_PKG_VERSION"));
    info.title = "Pounce".into();
    info.description = "Professional video editing, colour grading and audio post".into();
    info.instructions = tools::INSTRUCTIONS.into();
    let cfg = Config { job_wait_tool: "job".into(), elsewhere, refusal: |tool, text| Some(json!({"error": pn_commands::errors::told(tool, text)})), job_hint: Some("Call job with op=wait and job={id} (render with op=cancel and job={id} stops it)".into()), prepare: |name, a| if let Some(t) = pn_commands::find(name) { pn_commands::rename(t, a) }, build: env!("CARGO_PKG_VERSION").into(), ..Config::default() };
    let srv = Server::new(info, &reg, cfg);
    let untold = Arc::default();
    reg.tools(tools::all().iter().filter(|t| t.core || t.name == "command_run").map(|t| tool(app, &untold, t)));
    resources(app, &reg);
    prompts(&reg);
    let (of, to, have) = (reg.clone(), Arc::downgrade(app), Mutex::default());
    reg.refresh(move || {
        if let Some(app) = to.upgrade() {
            own_prompts(&app, &of, &have)
        }
    });
    reg.refreshed();
    // who is subscribed is told when there is something
    let (told, weak) = (reg.clone(), Arc::downgrade(app));
    let seen: Mutex<Told> = Mutex::default();
    let recipes = std::sync::atomic::AtomicUsize::new(0);
    // (one of the library, or a review, by whoever it is)
    let of = reg.clone();
    app.on_recipes(move || {
        of.refreshed();
    });
    app.events.listen(move |e| {
        told.resource_updated("pounce://events");
        if let Some(app) = weak.upgrade().filter(|_| e.kind == "edits") {
            told.resource_updated("pounce://project");
            let (opened, p) = app.engine.doc.here();
            // (recipes of the project, of another project)
            let story = Arc::as_ptr(&p.story) as usize;
            if recipes.swap(story, std::sync::atomic::Ordering::AcqRel) != story {
                told.refreshed();
            }
            let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
            seen.others(&app.engine.doc, opened, &p).for_each(|id| told.resource_updated(format!("pounce://timeline/{id}")));
        }
    });
    srv
}
/// The timelines that subscribers were told of, as they were then, by the opening of their film (`Document::opened`): an id is of one film at a time, the last
/// one that was told of. Those that are not read stay so.
#[derive(Default)]
struct Told(HashMap<u64, pn_model::timelines::Timelines>);
impl Told {
    /// Which of the film that is open are others than when they were told of last; they count as told.
    fn others(&mut self, doc: &pn_model::Document, opened: u64, p: &pn_model::Project) -> std::vec::IntoIter<Id> {
        // (a film that is closed comes back as another one)
        self.0.retain(|o, _| *o == opened || doc.is_open(*o));
        let mut mine = self.0.remove(&opened).unwrap_or_default();
        let others: Vec<Id> = p.sequences.others(&mine).copied().collect();
        mine.put_all(&p.sequences);
        self.0.values_mut().for_each(|s| s.retain_ids(|i| !p.sequences.contains_key(i)));
        self.0.insert(opened, mine);
        others.into_iter()
    }
}
/// The tools that tools/list leaves out are commands all the same.
fn elsewhere(name: &str) -> Option<(bool, String)> {
    if pn_commands::find(name).is_some() {
        return Some((true, format!("{name} is not in the list of tools: call command_run with id=\"{name}\" and its arguments in args; schema_get(kind=tool, id={name}) describes them. Nothing was done.")));
    }
    let near = pn_commands::nearest(name, tools::all().iter().map(|t| t.name));
    Some((false, format!("Similar: {}. schema_get(kind=tools, text=...) searches all commands; those that are not listed run through command_run", near.join(", "))))
}
/// MCP on stdio. Talks to the running application when there is one, otherwise edits in this process without a window.
pub fn stdio(app: Arc<App>) -> Result<()> {
    let srv = server(&app);
    // started for the assistant of a window: it works there, or not at all
    if let (Some(at), Ok(key)) = (std::env::var_os(assistant::SOCKET), std::env::var(assistant::KEY)) {
        return pn_mcp::Shim::new(at).key(key).serve(&srv);
    }
    let socket = pn_mcp::socket_path();
    if std::os::unix::net::UnixStream::connect(&socket).is_ok() {
        return pn_mcp::Shim::new(socket).serve(&srv);
    }
    app.engine.doc.keep_safe();
    app.engine.doc.watch_media();
    let r = pn_mcp::serve_stdio(&srv);
    leave(|| app.engine.shutdown(true));
    r
}
/// The end of the process: what runs for somebody changes nothing any more, and takes back what is half done. A client that stops its server kills
/// it after half a second: what is kept of the project does not wait for the rest.
pub fn leave(shutdown: impl FnOnce()) {
    life::end_all();
    life::settle(Duration::from_millis(150));
    shutdown();
    life::settle(Duration::from_secs(3));
}
/// What was done for calls that were cancelled, for the next answer to the same client: nobody was told of it.
#[derive(Default)]
struct Untold(Mutex<HashMap<u64, Vec<Cancelled>>>);
struct Cancelled {
    /// The tool, and its job.
    what: Value,
    life: Arc<life::Life>,
    told: usize,
}
impl Untold {
    /// When that life ends before the call was answered.
    fn watch(self: &Arc<Self>, session: u64, what: Value, l: &Arc<life::Life>) {
        let (me, of) = (self.clone(), Arc::downgrade(l));
        l.owns(move || {
            let Some(life) = of.upgrade() else { return };
            let mut g = me.0.lock().unwrap_or_else(PoisonError::into_inner);
            // (of clients that never came back)
            if g.len() > 200 {
                g.clear()
            }
            let v = g.entry(session).or_default();
            if v.len() >= 20 {
                v.remove(0);
            }
            v.push(Cancelled { what, life, told: 0 });
        });
    }
    fn tell(self: &Arc<Self>, c: &CallCtx, mut o: ToolOutput) -> ToolOutput {
        let session = c.session();
        let mut g = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(m) = o.structured.as_mut().and_then(Value::as_object_mut).filter(|_| !c.is_cancelled()) else { return o };
        let (mut news, mut were) = (vec![], vec![]);
        for x in g.get_mut(&session).into_iter().flatten() {
            let did = x.life.did();
            if did.len() > x.told {
                were.push((x.life.clone(), x.told));
                x.told = did.len();
                let mut w = x.what.clone();
                w["done_before"] = json!(did);
                news.push(w)
            }
        }
        drop(g);
        if !news.is_empty() {
            m.insert("cancelled_calls".into(), json!(news));
            // unless this answer does not go out either
            let me = self.clone();
            c.life().owns(move || {
                let mut g = me.0.lock().unwrap_or_else(PoisonError::into_inner);
                for x in g.get_mut(&session).into_iter().flatten() {
                    if let Some(w) = were.iter().find(|w| Arc::ptr_eq(&w.0, &x.life)) {
                        x.told = w.1
                    }
                }
            });
        }
        o
    }
}

/// What the server of the assistant (`pn_commands::chat`) is started with.
pub mod assistant {
    pub const SOCKET: &str = "POUNCE_ASSISTANT";
    pub const KEY: &str = "POUNCE_ASSISTANT_KEY";
}
fn actor(c: &Client) -> String {
    // the assistant of this window has its name by the key that it was started with (`pn_mcp::Known`)
    if c.given && c.transport == pn_mcp::Transport::Unix && c.name == pn_commands::chat::NAME {
        return pn_commands::chat::ACTOR.into();
    }
    format!("agent:{}", if c.name.trim().is_empty() { "mcp".into() } else { pn_commands::doors::agent_name(&c.name) })
}
fn output(o: Out) -> ToolOutput {
    let mut r = if o.json.is_null() { ToolOutput::default() } else { ToolOutput::json(o.json) };
    for i in o.images {
        if !i.label.is_empty() {
            r = r.and_text(i.label)
        }
        // a small movie (frame_get op=clip) is a resource: no picture, and only some clients take it
        r = if i.mime.starts_with("video/") {
            r.and(Content::resource(ResourceBody::blob("pounce://preview", i.mime, i.bytes)))
        } else if i.mime.starts_with("audio/") {
            r.and(Content::audio(i.bytes, i.mime))
        } else {
            r.and(Content::image(i.bytes, i.mime))
        };
    }
    r
}
/// Operations that only read, whatever tool they are of. (Not `status`: that of media_transcode, media_manage and render_in_place takes in what is
/// finished.)
const READS: &[&str] = &["get", "list", "info", "presets", "spaces", "saved"];
fn call(app: &App, name: &str, args: Value, actor: &str, progress: &(dyn Fn(f64, &str) + Sync), cancelled: &(dyn Fn() -> bool + Sync)) -> Result<ToolOutput> {
    let op = if name == "command_run" { args["args"]["op"].as_str() } else { args["op"].as_str() };
    let reads = op.is_some_and(|o| READS.contains(&o));
    // agents cannot read error chains, so the whole chain is the message
    let r = pn_gpu::autorelease(|| app.call(&Ctx { progress, cancelled, actor }, name, args)).map(output).map_err(|e| anyhow!("{e:#}"));
    r.map(|mut o| {
        o.reads = reads;
        o
    })
}
fn tool(app: &Arc<App>, untold: &Arc<Untold>, d: &'static ToolDef) -> Tool {
    let (about, schema) = d.listed();
    // (a title that says no more than the name costs every client and tells nobody anything)
    let title = if tools::says_the_name(d) { "" } else { d.title };
    let mut t = Tool::new(d.name, about).title(title).input_raw(d.input_schema()).shown(schema).timeout_hint(Duration::from_secs(28));
    if d.read_only {
        t = t.read_only()
    }
    if d.destructive {
        t = t.destructive()
    }
    if d.idempotent {
        t = t.idempotent()
    }
    if ["app_info", "project_get", "timeline_get", "frame_get", "schema_get"].contains(&d.name) {
        t = t.always_load()
    }
    let (app, untold) = (app.clone(), untold.clone());
    t.handler(move |c, a| {
        let of = if d.name == "command_run" { a["id"].as_str().unwrap_or(d.name) } else { d.name };
        untold.watch(c.session(), json!({"tool": of}), c.life());
        run(&app, &untold, d, c, a).map(|o| untold.tell(c, o))
    })
}
fn run(app: &Arc<App>, untold: &Arc<Untold>, d: &'static ToolDef, c: &CallCtx, a: Value) -> Result<ToolOutput> {
    let who = actor(c.client());
    // these two know jobs that their commands do not, however they are called
    if d.name == "command_run"
        && let Some(t) = a["id"].as_str().and_then(pn_commands::find).filter(|t| matches!(t.name, "job" | "render"))
        && a["args"]["job"].as_str().is_none_or(|s| s.starts_with("job_"))
        && (t.name == "job" || a["args"]["op"] == "cancel")
    {
        // (a wait holds up nobody)
        return c.waiting(|| run(app, untold, t, c, a["args"].clone()));
    }
    // a job of the protocol layer (analysis and the like); render jobs belong to the engine and are handled by the command itself
    if let (true, Some(id)) = (d.name == "job" || d.name == "render" && a["op"] == "cancel", a["job"].as_str().filter(|s| c.jobs().get(s).is_some())) {
        pn_commands::scopes::allowed(app, &who, d.name, &a)?;
        let o = match a["op"].as_str() {
            Some("cancel") => {
                // (the work of somebody else: what it takes to stop a render)
                if c.jobs().get(id).is_none_or(|i| i.by != c.client().name) {
                    pn_commands::scopes::allowed(app, &who, "render", &json!({"op": "cancel", "job": id}))?
                }
                c.job_cancel(id)
            }
            Some("wait") => {
                let asked = a["timeout"].as_f64().unwrap_or(20.0);
                let most = pn_commands::value::WAIT;
                c.job_wait(id, (asked.clamp(0.0, most) * 1e3) as u64).map(|mut o| {
                    // like that of a render
                    if let Some(m) = o.structured.as_mut().and_then(Value::as_object_mut).filter(|_| asked > most) {
                        m.insert("clamped".into(), json!([pn_commands::value::cut("timeout", asked, most)]));
                    }
                    o
                })
            }
            Some("log") => bail!("a log is kept of renders (job:<id>); job(op=get, job={id}) says what this one came to"),
            _ => c.job_wait(id, 0),
        }?;
        return Ok(like_renders(o));
    }
    if d.name == "job" && a["op"] == "list" {
        let mut o = call(app, d.name, a, &who, &|_, _| {}, &|| false)?;
        if let Some(l) = o.structured.as_mut().and_then(|v| v["jobs"].as_array_mut()) {
            // what runs, and what ended last
            let all = c.jobs().list();
            let ended = all.iter().filter(|i| i.state.done()).take(20);
            l.extend(all.iter().filter(|i| !i.state.done()).chain(ended).map(|i| words(i.to_json())));
        }
        return Ok(o);
    }
    if matches!(d.name, "job" | "render") && a["job"].as_str().is_some_and(|s| s.starts_with("job_")) {
        bail!("no job {}: long tools are forgotten 24 hours after they ended, or when the app restarts. job(op=list) shows those there are", a["job"])
    }
    // it is about what is open when it comes, however long it takes until it begins
    let here = app.here();
    // (the assistant works in the film in which the person spoke to it: nobody is asked about anything in another)
    if who == pn_commands::chat::ACTOR {
        app.chat.enters(app, d.name, &a)?;
    }
    // nobody at this Mac can be asked: the person is, through the program that calls, where the session was started so (--allow ask)
    let agreed = match pn_commands::rights::question(app, &who, d.name, &a) {
        Some((needs, q)) => {
            let mut ids: Vec<&str> = needs.iter().map(|n| n.0.id()).collect();
            ids.dedup();
            // (an answer that comes with the next round of the call is for what was asked about, and not for what the same call would do by then)
            let key = format!("right_{}", pn_commands::question::Question::of(app, who.strip_prefix("agent:").unwrap_or(&who), d.name, &a).mark());
            c.confirm(&key, &q, &format!("This program cannot show the question. A session that may is started with pounce mcp --allow {}. Nothing was done.", ids.join(",")))?;
            needs
        }
        None => vec![],
    };
    // a person may have to answer: others go on meanwhile
    let ctx = Ctx { progress: &|_, _| {}, cancelled: &|| c.is_cancelled(), actor: &who };
    c.waiting(|| pn_commands::rights::agreed(agreed.clone(), || app.admit(&ctx, d.name, &a))).map_err(|e| anyhow!("{e:#}"))?;
    let target = if d.name == "command_run" { a["id"].as_str().and_then(pn_commands::find) } else { Some(d) };
    let of_it = if d.name == "command_run" { &a["args"] } else { &a };
    if target.is_some_and(|t| t.slow_with(of_it)) {
        let (app, untold, session) = (app.clone(), untold.clone(), c.session());
        let name = target.unwrap().name;
        return c.job(target.unwrap().title, move |j| {
            let sink: pn_commands::partial::Sink = Arc::new(j.partial());
            // when no answer has named it (who stops it with render(op=cancel) is answered)
            untold.watch(session, json!({"tool": name, "job": j.id()}), j.life());
            app.for_project(&here, || pn_commands::rights::agreed(agreed.clone(), || pn_commands::partial::telling(sink, || call(&app, d.name, a, &who, &|f, m| j.progress(f, 1.0, m), &|| j.is_cancelled()))))
        });
    }
    app.for_project(&here, || pn_commands::rights::agreed(agreed, || call(app, d.name, a, &who, &|f, m| c.progress(f, 1.0, m), &|| c.is_cancelled())))
}

/// The words of render jobs for the jobs of long tools: one `job`, and the same end states.
fn words(mut v: Value) -> Value {
    if v["state"] == "completed" {
        v["state"] = json!("done");
    }
    if let Some(id) = v.as_object_mut().and_then(|m| m.shift_remove("job_id")) {
        v["job"] = id;
    }
    v
}
fn like_renders(mut o: ToolOutput) -> ToolOutput {
    o.structured = o.structured.map(words);
    o
}
/// What a resource says is what its command answers to whoever reads it: with their scopes and folders.
fn read(app: &Arc<App>, c: &CallCtx, uri: &str, tool: &str, args: Value) -> Result<Vec<ResourceBody>> {
    let o = pn_gpu::autorelease(|| app.call(&Ctx { actor: &actor(c.client()), ..Ctx::none() }, tool, args)).map_err(|e| anyhow!("{e:#}"))?;
    Ok(vec![ResourceBody::json(uri, &o.json)])
}
fn resources(app: &Arc<App>, reg: &Registry) {
    let (a, b, d) = (app.clone(), app.clone(), app.clone());
    reg.resource(
        Resource::new("pounce://project", "project", "application/json")
            .title("Project")
            .describe("Settings, media, bins and timelines of the open project.")
            .read(move |c| read(&a, c, "pounce://project", "project_get", json!({}))),
    );
    let ev = app.clone();
    reg.resource(
        Resource::new("pounce://events", "events", "application/json")
            .title("Events")
            .describe("What happened lately: edits, selection, playhead, renders, each with its number and who did it; the rest is read with collab op=follow.")
            .read(move |c| read(&ev, c, "pounce://events", "collab", json!({"op": "follow", "after": ev.events.last().saturating_sub(50)}))),
    );
    reg.resource(
        Resource::new("pounce://guide", "guide", "application/json")
            .title("How to work in Pounce")
            .describe("Workflow, times, selectors and performance hints.")
            .read(move |c| {
                let mut all = serde_json::Map::new();
                let who = actor(c.client());
                for t in ["overview", "workflow", "time", "selectors", "performance"] {
                    all.insert(t.into(), b.call(&Ctx { actor: &who, ..Ctx::none() }, "app_info", json!({"topic": t})).map_err(|e| anyhow!("{e:#}"))?.json);
                }
                Ok(vec![ResourceBody::json("pounce://guide", &Value::Object(all))])
            }),
    );
    let e = d.clone();
    reg.template(
        Template::new("pounce://timeline/{id}", "timeline", "application/json")
            .title("Timeline")
            .describe("Tracks, clips, transitions and markers of one timeline.")
            .read(move |c, uri, v| read(&d, c, uri, "timeline_get", json!({"timeline": format!("timeline:{}", v.get("id").map_or("", |s| s))})))
            .list(move |c| {
                // (their names are a part of the project)
                if pn_commands::scopes::allowed(&e, &actor(c.client()), "project_get", &json!({})).is_err() {
                    return Ok(vec![]);
                }
                let p = e.engine.doc.snapshot();
                Ok(p.sequences.glances().map(|s| Resource::new(format!("pounce://timeline/{}", s.id), s.name, "application/json")).collect())
            }),
    );
}
/// How a recipe is run.
fn recipe_prompt(r: &pn_commands::tools::Recipe, whose: &'static str) -> Prompt {
    let mut p = Prompt::new(&format!("recipe_{}", r.id), &r.about.en).title(&r.name.en);
    for x in &r.params {
        p = p.arg(&x.id, &x.about, x.required)
    }
    let id = r.id.clone();
    p.get(move |_, v| {
        let given: serde_json::Map<String, Value> = v.iter().filter(|x| !x.1.is_empty()).map(|(k, x)| (k.clone(), serde_json::from_str(x).unwrap_or(json!(x)))).collect();
        Ok(PromptOutput::user(format!(
            "Run the recipe {id} of {whose} with these parameters: {}.\n1. command_run(id=recipe, args={{op: get, id: {id}}}) and read what it does.\n2. Run it with dry_run=true and look at the result and its checks.\n\
             3. If it is what was asked for, run it without dry_run. It is one undo step.\n4. Look at the result (frame_get op=contact_sheet) and say what is weak.",
            Value::Object(given)
        )))
    })
}
/// The prompts of recipes are the recipes: those that come with Pounce, and those of the person and of the open project as soon as they were reviewed, until
/// they go, change, or another project is open. `have`: id and contents of those that stand here.
fn own_prompts(app: &App, reg: &Registry, have: &Mutex<HashMap<String, String>>) {
    let own = pn_commands::tools::own_recipes(&app.engine.doc.snapshot());
    let mut have = have.lock().unwrap_or_else(PoisonError::into_inner);
    let gone: Vec<String> = have.keys().filter(|k| !own.iter().any(|r| r.id == **k)).cloned().collect();
    for id in gone {
        have.remove(&id);
        match pn_commands::tools::bundled_recipes().iter().find(|r| r.id == id) {
            Some(r) => reg.prompt(recipe_prompt(r, "Pounce")),
            None => reg.remove_prompt(&format!("recipe_{id}")),
        };
    }
    for r in own {
        let now = r.hash();
        if have.insert(r.id.clone(), now.clone()) != Some(now) {
            reg.prompt(recipe_prompt(&r, "the person"));
        }
    }
}
fn prompts(reg: &Registry) {
    // workflows that come with Pounce (recipe)
    for r in pn_commands::tools::bundled_recipes() {
        reg.prompt(recipe_prompt(r, "Pounce"));
    }
    let p = |name: &str, title: &str, about: &str, args: &[(&str, &str, bool)], text: &'static str| {
        let mut p = Prompt::new(name, about).title(title);
        for (n, d, r) in args {
            p = p.arg(n, d, *r)
        }
        let names: Vec<String> = args.iter().map(|a| a.0.to_string()).collect();
        p.get(move |_, v| {
            let mut s = text.to_string();
            for n in &names {
                s = s.replace(&format!("{{{n}}}"), v.get(n).map_or("(not given)", |x| x))
            }
            Ok(PromptOutput::user(s))
        })
    };
    reg.prompt(p(
        "rough_cut",
        "Rough cut",
        "Import a folder and build a first cut.",
        &[("folder", "Folder with the footage", true), ("length", "Target length, e.g. 60 s", false), ("style", "Mood and pacing", false)],
        "Build a rough cut in Pounce from {folder}, target length {length}, style: {style}.\n1. media_import the folder, then color_manage(op=cameras) and frame_get(op=contact_sheet) to see what there is.\n\
         2. command_run media_analyze(op=shots) to find the usable parts; prefer sharp, well exposed, steady pieces.\n3. Create a timeline from the dominant footage format, place the chosen pieces with a beginning, \
         middle and end, and cut on motion or on the beat of the music.\n4. Check every edit with frame_get(op=grid) around the cuts; fix flash frames and jump cuts.\n5. Summarise the cut with timecodes and what is weak.",
    ));
    reg.prompt(p(
        "grade",
        "Grade a timeline",
        "Balance, match and look for the active timeline.",
        &[("look", "Wanted look in words", false), ("reference", "Still or frame to match", false)],
        "Grade the active timeline in Pounce. Wanted look: {look}. Reference: {reference}.\n1. color_manage(op=cameras): make sure every camera's colour space is right; explain anything uncertain.\n2. Per shot: scope_read and \
         frame_get; balance white point and exposure first (grade op=auto is a starting point, not an answer), then contrast, then colour separation, then local work with windows or qualifiers.\n3. Match shots of one scene to \
         the hero shot (grade op=match, then verify with frame_compare).\n4. Put the look in its own last node so it can be changed or switched off.\n5. Show before/after for three shots and list what you did per clip.",
    ));
    reg.prompt(p(
        "deliver",
        "Deliver",
        "Check and export the active timeline.",
        &[("target", "Where it goes: youtube, broadcast, prores master, vertical social", true), ("path", "Output file", true)],
        "Deliver the active timeline for {target} to {path}.\n1. timeline_get: look for gaps, offline media, unrendered or disabled clips, missing audio.\n2. render(op=presets) and choose one for {target}; render(op=validate, path={path}, preset=<the chosen one>).\n3. Check \
         levels: no clipping in scope_read, loudness for the target.\n4. render(op=add, path={path}, preset=<the chosen one>) (without a preset it is the timeline's own size and rate and the mix as it is); read size, rate, codec and loudness in delivery of its answer, then job(op=wait) until it is done.\n5. media_import the result into a separate bin and compare the first, a middle and the last frame with the timeline.",
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_mcp::TestClient;
    /// What a tool answers with is what it is for the client: a picture, a sound, a small movie as a resource.
    #[test]
    fn sounds_and_pictures_are_what_they_are() {
        let one = |mime: &'static str| pn_commands::Image { bytes: vec![1, 2, 3], mime, label: "what it shows".into() };
        let v = output(Out { json: json!({"a": 1}), images: vec![one("audio/wav"), one("image/png"), one("video/mp4")] });
        use pn_mcp::Body;
        let of = |mime: &str| v.content.iter().find(|c| match &c.body {
            Body::Audio { mime: m, data } => m == mime && data == &[1, 2, 3] && mime.starts_with("audio/"),
            Body::Image { mime: m, data } => m == mime && data == &[1, 2, 3] && mime.starts_with("image/"),
            Body::Resource(r) => r.mime == mime && mime.starts_with("video/"),
            _ => false,
        });
        assert!(["audio/wav", "image/png", "video/mp4"].iter().all(|m| of(m).is_some()), "{:?}", v.content);
    }
    /// An answer that is too long says how to ask for less when the call only read, and not to repeat it when it did something.
    #[test]
    fn what_only_reads_may_be_asked_again() {
        let app = App::new(pn_engine::Engine::new());
        let reads = |tool: &str, a: Value| call(&app, tool, a.clone(), "agent:a", &|_, _| {}, &|| false).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).reads;
        assert!(!reads("timeline", json!({"op": "create", "name": "t"})));
        for (tool, a) in [("grade_group", json!({"op": "list"})), ("project_settings", json!({"op": "get"})), ("command_run", json!({"id": "grade_group", "args": {"op": "list"}}))] {
            assert!(reads(tool, a.clone()), "{tool} {a}");
        }
        // (these take in what is finished)
        for tool in ["media_transcode", "render_in_place", "media_manage"] {
            assert!(call(&app, tool, json!({"op": "status"}), "agent:a", &|_, _| {}, &|| false).is_ok_and(|o| !o.reads), "{tool}");
        }
        assert!(!reads("command_run", json!({"id": "timeline", "args": {"op": "create", "name": "u"}})));
    }
    /// Every workflow that comes with Pounce is a prompt with its parameters as arguments; what it says to call works.
    #[test]
    fn recipes_are_prompts() {
        let app = App::new(pn_engine::Engine::new());
        let srv = server(&app);
        let c = TestClient::new(&srv);
        let list = c.request("prompts/list", json!({})).unwrap();
        let bundled = pn_commands::tools::bundled_recipes();
        assert!(bundled.len() >= 7);
        for r in bundled {
            let name = format!("recipe_{}", r.id);
            let p = list["prompts"].as_array().unwrap().iter().find(|p| p["name"] == json!(name)).unwrap_or_else(|| panic!("no prompt {name}: {list}"));
            let args: Vec<(String, bool)> = p["arguments"].as_array().into_iter().flatten().map(|a| (a["name"].as_str().unwrap().to_string(), a["required"] == true)).collect();
            assert_eq!(args, r.params.iter().map(|x| (x.id.clone(), x.required)).collect::<Vec<_>>(), "{name}");
            let given: serde_json::Map<String, Value> = r.params.iter().filter(|x| x.required).map(|x| (x.id.clone(), json!("media:77"))).collect();
            let o = c.request("prompts/get", json!({"name": name, "arguments": given})).unwrap();
            let text = o["messages"][0]["content"]["text"].as_str().unwrap_or_else(|| panic!("{o}")).to_string();
            assert!(text.contains(&format!("Run the recipe {} of Pounce", r.id)) && text.contains("dry_run=true") && text.contains("frame_get"), "{text}");
            assert!(given.keys().all(|k| text.contains(&format!("\"{k}\":\"media:77\""))), "{text}");
            // step 1 of it
            let o = c.call("command_run", json!({"id": "recipe", "args": {"op": "get", "id": r.id}})).unwrap_or_else(|e| panic!("{}", e.message));
            assert!(o.raw.to_string().contains(&r.version) && o.raw.to_string().contains("steps"), "{}", o.raw);
        }
        // one that needs a parameter is not given without it
        let need = bundled.iter().find(|r| r.params.iter().any(|p| p.required)).expect("one of them needs something");
        assert!(c.request("prompts/get", json!({"name": format!("recipe_{}", need.id), "arguments": {}})).is_err());
    }
    /// (mcp-recipes) A person's own recipes are prompts as well, with their parameters: when they were reviewed, as they are now, until they are removed or
    /// another project is open; clients that listen are told.
    #[test]
    fn a_persons_recipes_are_prompts() {
        // (in the home of the tests: the threads of the server have no other one)
        let id = |n: &str| format!("{n}_{}", std::process::id());
        let [mark_it, of_film, from_elsewhere, by_client] = ["mark_it", "of_film", "from_elsewhere", "by_client"].map(id);
        // (nothing of it stays there, also when something is wrong)
        struct Gone([String; 3]);
        impl Drop for Gone {
            fn drop(&mut self) {
                for id in &self.0 {
                    let _ = std::fs::remove_file(pn_base::support_dir().join(format!("Recipes/{id}.json")));
                }
            }
        }
        let _gone = Gone([mark_it.clone(), from_elsewhere.clone(), by_client.clone()]);
        let app = App::new(pn_engine::Engine::new());
        let srv = server(&app);
        let c = TestClient::new(&srv);
        // the person, in the window; and a client
        let recipe = |a: Value| app.call(&Ctx { actor: "person", ..Ctx::none() }, "recipe", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"));
        let client = |a: Value| {
            let o = c.call("command_run", json!({"id": "recipe", "args": a})).unwrap_or_else(|e| panic!("{}", e.message));
            if o.is_error { Err(o.text()) } else { Ok(o.text()) }
        };
        let listed = || -> Vec<(String, Vec<String>, String)> {
            let l = c.request("prompts/list", json!({})).unwrap();
            let one = |p: &Value| {
                let args = p["arguments"].as_array().into_iter().flatten().map(|a| a["name"].as_str().unwrap().to_string()).collect();
                (p["name"].as_str().unwrap().to_string(), args, p["title"].as_str().unwrap_or("").to_string())
            };
            l["prompts"].as_array().unwrap().iter().map(one).collect()
        };
        let mine = |id: &str| listed().into_iter().find(|p| p.0 == format!("recipe_{id}"));
        let make = |id: &str, name: &str, params: Value| {
            json!({"recipe": 1, "id": id, "version": "1", "name": {"en": name, "zh": ""}, "about": {"en": "Marks a place", "zh": ""}, "params": params,
                "steps": [{"id": "m", "about": "mark", "tool": "marker", "args": {"op": "add", "at": 0, "name": "x"}}]})
        };
        assert!(mine(&mark_it).is_none());
        // who listens is told
        let listen = |c: &TestClient| {
            let p = c.start_as("l".into(), "subscriptions/listen", json!({"notifications": {"promptsListChanged": true}}));
            c.notification("notifications/subscriptions/acknowledged", Duration::from_millis(5000)).unwrap();
            p
        };
        let _open = listen(&c);
        let told = || c.notification("notifications/prompts/list_changed", Duration::from_millis(5000)).is_some();
        let quiet = || while c.notification("notifications/prompts/list_changed", Duration::from_millis(1300)).is_some() {};
        quiet();
        // into the library, into the project
        recipe(json!({"op": "save", "recipe": make(&mark_it, "Mark it", json!([{"id": "what", "kind": "text", "about": "What it is called.", "required": true}])), "to": "library"}));
        recipe(json!({"op": "save", "recipe": make(&of_film, "Of the film", json!([])), "to": "project"}));
        assert!(told(), "one of the project came, and nobody asked for the list");
        assert_eq!(mine(&mark_it), Some((format!("recipe_{mark_it}"), vec!["what".into()], "Mark it".into())));
        assert!(mine(&of_film).is_some());
        let o = c.request("prompts/get", json!({"name": format!("recipe_{mark_it}"), "arguments": {"what": "the start"}})).unwrap();
        let text = o["messages"][0]["content"]["text"].as_str().unwrap().to_string();
        assert!(text.contains(&format!("Run the recipe {mark_it} of the person")) && text.contains("\"what\":\"the start\"") && text.contains("dry_run=true"), "{text}");
        assert!(c.request("prompts/get", json!({"name": format!("recipe_{mark_it}"), "arguments": {}})).is_err(), "it needs what");
        // a program that comes later has them from its beginning: nothing changes because it asks
        let late = TestClient::new(&server(&app));
        let _later = listen(&late);
        let l = late.request("prompts/list", json!({})).unwrap().to_string();
        assert!(l.contains(&format!("recipe_{mark_it}")) && l.contains(&format!("recipe_{of_film}")), "{l}");
        assert!(late.notification("notifications/prompts/list_changed", Duration::from_millis(1000)).is_none(), "asking changes nothing");
        drop(late);
        // changed: as it is now
        recipe(json!({"op": "save", "recipe": make(&mark_it, "Mark it well", json!([])), "to": "library", "overwrite": true}));
        assert_eq!(mine(&mark_it), Some((format!("recipe_{mark_it}"), vec![], "Mark it well".into())));
        // one that comes from elsewhere is none until somebody has read it
        let f = std::env::temp_dir().join(format!("pounce-prompt-{}.json", std::process::id()));
        std::fs::write(&f, make(&from_elsewhere, "From elsewhere", json!([])).to_string()).unwrap();
        recipe(json!({"op": "import", "path": f, "to": "library"}));
        assert!(mine(&from_elsewhere).is_none());
        assert!(c.request("prompts/get", json!({"name": format!("recipe_{from_elsewhere}"), "arguments": {}})).is_err());
        recipe(json!({"op": "review", "id": from_elsewhere, "note": "read"}));
        assert!(mine(&from_elsewhere).is_some());
        let _ = std::fs::remove_file(&f);
        // what a client writes is none, and it cannot say that it is good
        client(json!({"op": "save", "recipe": make(&by_client, "By a client", json!([])), "to": "library"})).unwrap();
        let e = client(json!({"op": "review", "id": by_client})).unwrap_err();
        assert!(e.contains("only the person at this Mac reviews recipes") && mine(&by_client).is_none(), "{e}");
        recipe(json!({"op": "remove", "id": by_client}));
        // one of the same id as one that comes with Pounce stands in its place, and the other comes back
        let with = pn_commands::tools::bundled_recipes()[0].clone();
        let was = mine(&with.id).unwrap();
        recipe(json!({"op": "save", "recipe": make(&with.id, "My own", json!([])), "to": "project"}));
        assert_eq!(mine(&with.id).unwrap().2, "My own");
        recipe(json!({"op": "remove", "id": with.id}));
        assert_eq!(mine(&with.id).unwrap(), was);
        // gone (a client may take one out of the library where the session lets it, and is told), and that of the film with the film
        assert!(mine(&mark_it).is_some());
        quiet();
        app.allow("move").unwrap();
        client(json!({"op": "remove", "id": mark_it})).unwrap();
        assert!(told(), "one of the library went, and nobody asked for the list");
        assert!(mine(&mark_it).is_none());
        quiet();
        c.call("project", json!({"op": "new", "name": "Other", "discard": true})).unwrap_or_else(|e| panic!("{}", e.message));
        assert!(told(), "another project is open, and nobody asked for the list");
        assert!(mine(&of_film).is_none() && mine(&from_elsewhere).is_some(), "{:?}", listed());
        recipe(json!({"op": "remove", "id": from_elsewhere}));
        app.engine.shutdown(false);
    }
    /// N10 of  a long tool that was handed over is in the list, tells what it found, and can be stopped, in the words of
    /// renders.
    #[test]
    fn long_tools_are_jobs_like_renders() {
        let app = App::new(pn_engine::Engine::new());
        let srv = server(&app);
        let c = TestClient::new(&srv);
        let call = |tool: &str, a: Value| c.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {}", e.message));
        let id = srv.jobs().start("media_analyze", "Analyse media", |j| {
            let tell = j.partial();
            tell(json!({"clip": "clip:7", "keeper": 0.8}));
            j.progress(0.5, 1.0, "quality of a.mov");
            loop {
                j.check()?;
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let until = |f: &dyn Fn() -> bool| {
            let t = std::time::Instant::now();
            while !f() {
                assert!(t.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        until(&|| srv.jobs().get(&id).is_some_and(|i| !i.partial.is_empty() && i.progress > 0.4));
        let l = call("job", json!({"op": "list"})).structured.unwrap();
        let mine = l["jobs"].as_array().unwrap().iter().find(|j| j["job"] == json!(id)).unwrap_or_else(|| panic!("{l}"));
        assert!(mine["state"] == "running" && mine["tool"] == "media_analyze" && mine["results_so_far"][0]["clip"] == "clip:7", "{mine}");
        let w = call("job", json!({"op": "wait", "job": id, "timeout": 0.1})).structured.unwrap();
        assert!(w["state"] == "running" && w["next"].as_str().unwrap().contains("op=cancel") && w["results_so_far"].is_array(), "{w}");
        let r = call("render", json!({"op": "cancel", "job": id})).structured.unwrap();
        assert!(r["job"] == json!(id), "{r}");
        until(&|| srv.jobs().get(&id).is_some_and(|i| i.state.done()));
        let g = call("job", json!({"op": "get", "job": id})).structured.unwrap();
        assert!(g["state"] == "cancelled" && g["results_so_far"][0]["keeper"] == 0.8, "what was found is not lost: {g}");
        // a wait that is longer than it can be is told, for both kinds of jobs the same
        let w = call("job", json!({"op": "wait", "job": id, "timeout": 60})).structured.unwrap();
        assert_eq!(w["clamped"], json!([{"param": "timeout", "asked": 60.0, "set": 25.0, "range": [0, 25.0], "unit": "s"}]), "{w}");
        assert!(call("job", json!({"op": "wait", "job": id, "timeout": 25})).structured.unwrap()["clamped"].is_null());
        let r = call("job", json!({"op": "wait", "job": id, "timeout": -1}));
        assert!(r.is_error && r.text().contains("from 0"), "{}", r.text());
        let done = srv.jobs().start("stabilize", "Stabilise", |_| Ok(json!({"clips": []}).into()));
        until(&|| srv.jobs().get(&done).is_some_and(|i| i.state.done()));
        let g = call("job", json!({"op": "wait", "job": done})).structured.unwrap();
        assert!(g["state"] == "done" && g["result"]["clips"].is_array(), "one word for the same end: {g}");
        // no such job, in both tools
        for (tool, op) in [("job", "wait"), ("render", "cancel")] {
            let r = call(tool, json!({"op": op, "job": "job_00"}));
            assert!(r.is_error && r.text().contains("job(op=list)"), "{}", r.text());
        }
    }
    /// A device of another machine that may look does not stop the work of somebody else.
    #[test]
    fn who_may_only_look_stops_no_job() {
        use pn_commands::remote::{Paired, RemoteHost, Waiting};
        struct Pad;
        impl RemoteHost for Pad {
            fn place(&self) -> Option<(String, String, String)> {
                None
            }
            fn devices(&self) -> Vec<Paired> {
                vec![Paired { id: "1".into(), name: "remote Pad".into(), scopes: vec!["read".into()], ..Default::default() }]
            }
            fn waiting(&self) -> Vec<Waiting> {
                vec![]
            }
            fn approve(&self, _: &str, _: &[String]) -> Result<String> {
                bail!("no")
            }
            fn refuse(&self, _: &str) -> bool {
                false
            }
            fn forget(&self, _: &str) -> bool {
                false
            }
        }
        let app = App::new(pn_engine::Engine::new());
        app.set_remote(Some(Arc::new(Pad)));
        app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "t", "rate": "25"})).unwrap();
        let srv = server(&app);
        let s = pn_mcp::testing::Setup { name: "remote Pad".into(), ..pn_mcp::testing::Setup::legacy() };
        let c = TestClient::with(&srv, s);
        let r = c.call("command_run", json!({"id": "marker", "args": {"op": "add", "at": 0}})).unwrap();
        assert!(r.is_error && r.text().contains("needs the scope"), "it may only look: {}", r.text());
        let id = srv.jobs().start("media_analyze", "Analyse media", |j| {
            loop {
                j.check()?;
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        for (tool, a) in [("job", json!({"op": "cancel", "job": id})), ("render", json!({"op": "cancel", "job": id})), ("command_run", json!({"id": "render", "args": {"op": "cancel", "job": id}}))] {
            let _ = c.call(tool, a);
            std::thread::sleep(Duration::from_millis(300));
            let there = srv.jobs().get(&id).is_some_and(|i| !i.state.done());
            if !there {
                panic!("{tool}: a device that may only look has stopped a job of somebody else")
            }
        }
        srv.jobs().cancel(&id);
    }
    /// V-6, Z1: a long tool is about the project that was open when it was asked for, also when it begins later (a person was asked, and opened a copy
    /// with the same ids meanwhile): the job fails with the reason, the copy stays as it is.
    #[test]
    fn a_job_belongs_to_the_project_it_was_asked_for() {
        use pn_commands::activity::{Gate, Op};
        struct Opens(Arc<App>, std::path::PathBuf);
        impl Gate for Opens {
            fn admit(&self, _: &Op, _: &Value, _: &(dyn Fn() -> bool + Sync)) -> Result<()> {
                self.0.engine.doc.recover(&self.1)
            }
        }
        let home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pn-mcp-job-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut wav = b"RIFF\x24\xee\x02\x00WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\0\xee\x02\0".to_vec();
        (0..96_000).for_each(|i| wav.extend((((i / 60 % 2) * 6000 - 3000) as i16).to_le_bytes()));
        std::fs::write(dir.join("tone.wav"), wav).unwrap();
        let app = App::new(pn_engine::Engine::new());
        let srv = server(&app);
        let c = TestClient::new(&srv);
        let call = |tool: &str, a: Value| c.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {}", e.message));
        call("timeline", json!({"op": "create", "name": "t", "rate": "25"}));
        let m = call("media_import", json!({"paths": [dir.join("tone.wav")]})).structured.unwrap()["imported"][0]["id"].clone();
        let v = call("place", json!({"source": {"media": m}, "mode": "append"})).structured.unwrap();
        let clip = v["audio"][0].clone();
        assert!(clip.is_string(), "{v}");
        call("project", json!({"op": "save_as", "path": dir.join("film.pounce")}));
        let copy = dir.join("copy.pounce");
        std::fs::copy(dir.join("film.pounce"), &copy).unwrap();
        let state = || serde_json::to_string(&*app.project()).unwrap();
        let asked = json!({"id": "audio_process", "args": {"op": "normalize", "clips": [clip], "mode": "lufs", "level": -20}});
        app.activity.set_gate(Some(Arc::new(Opens(app.clone(), copy.clone()))));
        let mut o = call("command_run", asked.clone());
        // a short one, which is no job
        let short = call("edit", json!({"op": "rename", "clips": "all", "name": "x"}));
        app.activity.set_gate(None);
        assert!(short.is_error && short.text().contains("not applied: "), "{}", short.text());
        let mut v = o.structured.clone().unwrap_or_default();
        // handed over as a job
        if let Some(id) = v["job"].as_str().or(v["job_id"].as_str()).map(str::to_string) {
            o = call("job", json!({"op": "wait", "job": id}));
            v = o.structured.clone().unwrap_or_default();
            assert_eq!(v["state"], "failed", "{v}");
        }
        assert!(format!("{} {v}", o.text()).contains("not applied: "), "{} {v}", o.text());
        assert_eq!(app.engine.doc.history().len(), 1, "a step in the copy");
        let then = state();
        // the same for what is open
        let mut v = call("command_run", asked).structured.unwrap_or_default();
        if let Some(id) = v["job"].as_str().or(v["job_id"].as_str()).map(str::to_string) {
            v = call("job", json!({"op": "wait", "job": id})).structured.unwrap_or_default();
            assert_eq!(v["state"], "done", "{v}");
        }
        assert!(state() != then && app.engine.doc.undo() && state() == then, "{v}");
        let _ = std::fs::remove_dir_all(dir);
        drop(home);
    }
    /// V-6, N1 of round 14: a call of one client that is cancelled ends with its job and leaves those of another client alone. A job that a client
    /// knows the number of goes on when the call that began it is cancelled too late; render(op=cancel) stops it, and what keeps its part keeps it.
    #[test]
    fn a_job_ends_with_its_call_until_it_is_known() {
        use pn_mcp::testing::Setup;
        let home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pn-mcp-life-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..120 {
            let (w, h, d) = (480u32, 270u32, 5.0 * (i as f32 * 0.9).sin());
            let px = (0..w * h).map(|k| ((k % w) as f32 + d, (k / w) as f32)).map(|(x, y)| [0.4 + 0.2 * (x * 0.31 + y * 0.17).sin(), 0.4 + 0.2 * (x * 0.13 - y * 0.29).cos(), 0.4, 1.0]).collect();
            pn_media::save_image(&dir.join(format!("s_{i:04}.jpg")), &pn_media::Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Jpeg, 0.9).unwrap();
        }
        let app = App::new(pn_engine::Engine::new());
        let srv = server(&app);
        let (a, b, t) = (TestClient::with(&srv, Setup::legacy()), TestClient::with(&srv, Setup::legacy()), TestClient::with(&srv, Setup::modern().tasks()));
        let call = |c: &TestClient, tool: &str, x: Value| c.call(tool, x.clone()).unwrap_or_else(|e| panic!("{tool} {x}: {}", e.message)).structured.unwrap();
        call(&a, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [480, 270]}));
        let m = call(&a, "media_import", json!({"paths": [dir.join("s_0000.jpg")], "as_sequence": true, "rate": "25"}))["imported"][0]["id"].clone();
        let clips: Vec<Value> = (0..3).map(|_| call(&a, "place", json!({"source": {"media": m}, "mode": "append"}))["video"][0].clone()).collect();
        let steady = |c: &Value| json!({"id": "stabilize", "args": {"op": "analyze", "clips": [c], "again": true}});
        let has = |c: &Value| {
            let p = app.project();
            p.active().unwrap().clip(c.as_str().unwrap().trim_start_matches("clip:").parse().unwrap()).unwrap().stabilization.is_some()
        };
        let until = |what: &str, f: &dyn Fn() -> bool| {
            let t = std::time::Instant::now();
            while !f() {
                assert!(t.elapsed() < Duration::from_secs(60), "{what}: {:?}", srv.jobs().list());
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        let live = || srv.jobs().list().iter().filter(|i| !i.state.done()).count();
        // two clients, each with a long call; one is cancelled
        let (p, q) = (a.call_start("command_run", steady(&clips[0])), b.call_start("command_run", steady(&clips[1])));
        until("1", &|| srv.jobs().list().len() == 2 && live() == 2);
        a.cancel(&p.id);
        let v = q.wait(Duration::from_secs(60)).unwrap().unwrap();
        assert!(v["isError"] != true, "{v}");
        until("2", &|| live() == 0);
        assert!(!has(&clips[0]) && has(&clips[1]), "that of the other client is untouched");
        let ended: Vec<_> = srv.jobs().list().into_iter().filter(|i| i.state == pn_mcp::JobState::Cancelled).collect();
        assert!(ended.len() == 1 && ended[0].message == "Cancelled by request; nothing was changed", "{ended:?}");
        // a client is gone
        let gone = TestClient::with(&srv, Setup::legacy());
        let p = gone.call_start("command_run", steady(&clips[0]));
        until("3", &|| live() == 1);
        drop((gone, p));
        until("4", &|| live() == 0);
        assert!(!has(&clips[0]));
        // a job that is known: the call that began it is over, whoever cancels it
        let p = t.call_start("command_run", steady(&clips[0]));
        let v = p.wait(Duration::from_secs(60)).unwrap().unwrap();
        let id = v["taskId"].as_str().unwrap_or_else(|| panic!("{v}")).to_string();
        t.cancel(&p.id);
        drop(t);
        until("5", &|| live() == 0);
        assert!(has(&clips[0]) && srv.jobs().get(&id).unwrap().state == pn_mcp::JobState::Completed, "it was to outlive its call");
        // and is stopped by its number, also through command_run
        for (tool, direct) in [("render", true), ("command_run", false)] {
            let t = TestClient::with(&srv, Setup::modern().tasks());
            let rev = app.engine.doc.revision();
            let v = t.call_start("command_run", steady(&clips[2])).wait(Duration::from_secs(60)).unwrap().unwrap();
            let id = v["taskId"].as_str().unwrap().to_string();
            let x = json!({"op": "cancel", "job": id});
            let r = call(&a, tool, if direct { x } else { json!({"id": "render", "args": x}) });
            assert_eq!(r["job"], json!(id), "{r}");
            until("6", &|| live() == 0);
            let g = call(&a, "command_run", json!({"id": "job", "args": {"op": "get", "job": id}}));
            assert!(g["state"] == "cancelled" && g["message"].as_str().unwrap().starts_with("Cancelled by request; nothing was changed"), "{g}");
            assert!(!has(&clips[2]) && app.engine.doc.revision() == rev);
            let l = call(&a, "command_run", json!({"id": "job", "args": {"op": "list"}})).to_string();
            assert!(l.contains(&id), "{l}");
        }
        // a track that was stopped keeps its part, one whose call was cancelled does not
        let w = call(&a, "command_run", json!({"id": "grade_node", "args": {"op": "window_add", "clip": clips[2], "shape": "circle"}}))["window"].clone();
        let follow = json!({"id": "motion_track", "args": {"op": "run", "target": w, "range": "clip", "at": "9.6s", "direction": "forward"}});
        let tracked = || serde_json::to_string(&*app.project()).unwrap().contains("track_pos");
        let p = a.call_start("command_run", follow.clone());
        until("7", &|| srv.jobs().list().iter().any(|i| !i.state.done() && i.progress > 0.1));
        a.cancel(&p.id);
        until("8", &|| live() == 0);
        assert!(!tracked(), "nobody waits for the part");
        let t = TestClient::with(&srv, Setup::modern().tasks());
        let v = t.call_start("command_run", follow).wait(Duration::from_secs(60)).unwrap().unwrap();
        let id = v["taskId"].as_str().unwrap().to_string();
        until("9", &|| srv.jobs().get(&id).is_some_and(|i| i.progress > 0.1));
        call(&a, "render", json!({"op": "cancel", "job": id}));
        until("10", &|| live() == 0);
        let g = call(&a, "job", json!({"op": "get", "job": id}));
        assert!(g["state"] == "done" && g["result"]["stopped"] == true && tracked(), "{g}");
        let _ = std::fs::remove_dir_all(dir);
        drop(home);
    }
    /// What a client gets when it asks for the tools: the bytes of the line, not of some of its parts. Every client pays for them at the start of
    /// every conversation. Detail goes into schema_get.
    #[test]
    fn the_list_of_tools_is_short_on_the_wire() {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixStream;
        let srv = server(&App::new(pn_engine::Engine::new()));
        let bytes = |version: &str| {
            let (mut a, b) = UnixStream::pair().unwrap();
            let (s, w) = (srv.clone(), b.try_clone().unwrap());
            std::thread::spawn(move || pn_mcp::serve_stream(&s, &b, w));
            let mut lines = BufReader::new(a.try_clone().unwrap()).lines();
            writeln!(a, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": version, "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}})).unwrap();
            lines.next().unwrap().unwrap();
            writeln!(a, "{}", json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).unwrap();
            writeln!(a, "{}", json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})).unwrap();
            let l = lines.map(Result::unwrap).find(|l| l.contains("\"id\":2")).unwrap();
            let v: Value = serde_json::from_str(&l).unwrap();
            assert!(v["result"]["nextCursor"].is_null());
            (l.len() + 1, v["result"]["tools"].as_array().unwrap().clone())
        };
        let mut most = 0;
        for version in ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"] {
            let (n, tools) = bytes(version);
            if std::env::var_os("SHOW").is_some() {
                let mut l: Vec<_> = tools.iter().map(|t| (t.to_string().len(), t["description"].to_string().len(), t["inputSchema"].to_string().len(), t["name"].clone())).collect();
                l.sort_by_key(|x| std::cmp::Reverse(x.0));
                println!("{version}: {n} bytes, {} tools", tools.len());
                l.iter().for_each(|x| println!("{x:?}"));
                println!("{}", serde_json::to_string(&tools).unwrap());
            }
            for t in &tools {
                let a = t["annotations"].as_object().unwrap();
                // what is destructive or idempotent means nothing for tools that only read
                let hints: &[&str] = if a["readOnlyHint"] == true { &["openWorldHint"] } else { &["destructiveHint", "idempotentHint", "openWorldHint"] };
                for h in ["readOnlyHint"].iter().chain(hints) {
                    assert!(a.get(*h).is_some_and(Value::is_boolean), "{} {h}", t["name"]);
                }
                assert_eq!(a.len(), hints.len() + 1 + usize::from(a.contains_key("title")), "{} {a:?}", t["name"]);
            }
            // two arguments may be left out of the list, and only because the instructions of the server name them; and what the text of a tool leaves
            // to schema_get
            let may = |k: &str| ["label", "dry_run"].contains(&k) && tools::instructed(k);
            let more = |t: &Value, k: &str| tools::more(t["name"].as_str().unwrap()).contains(&k) && t["description"].as_str().unwrap().contains("schema_get");
            for t in &tools {
                let name = t["name"].as_str().unwrap();
                let whole = pn_commands::find(name).unwrap().input_schema();
                for k in whole["properties"].as_object().unwrap().keys() {
                    assert!(t["inputSchema"]["properties"].get(k).is_some() || may(k) || more(t, k), "{name}.{k} is neither listed nor one that the instructions name");
                }
            }
            most = most.max(n);
        }
        assert!(most < TOOLS_ON_THE_WIRE, "tools/list has {most} bytes on the wire");
    }
    /// What the list does not show is taken as ever: no argument of a tool is refused as one that is not known, and one that there is not, is.
    #[test]
    fn what_is_not_shown_is_taken() {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixStream;
        let srv = server(&App::new(pn_engine::Engine::new()));
        let (mut a, b) = UnixStream::pair().unwrap();
        let (s, w) = (srv.clone(), b.try_clone().unwrap());
        std::thread::spawn(move || pn_mcp::serve_stream(&s, &b, w));
        let mut lines = BufReader::new(a.try_clone().unwrap()).lines();
        let mut id = 0;
        let mut ask = |method: &str, params: Value| -> Value {
            id += 1;
            writeln!(a, "{}", json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).unwrap();
            let mark = format!("\"id\":{id}");
            serde_json::from_str(&lines.by_ref().map(Result::unwrap).find(|l| l.contains(&mark) && !l.contains("\"method\"")).unwrap()).unwrap()
        };
        ask("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "x", "version": "1"}}));
        let tools = ask("tools/list", json!({}))["result"]["tools"].as_array().unwrap().clone();
        let mut n = 0;
        for t in &tools {
            let name = t["name"].as_str().unwrap();
            let full = pn_commands::find(name).unwrap().input_schema();
            let mut base = serde_json::Map::new();
            // (an operation that only looks, where there is one; what it says of the rest does not matter)
            if let Some(ops) = full["properties"]["op"]["enum"].as_array() {
                base.insert("op".into(), ops.iter().find(|o| ["list", "get", "state"].iter().any(|x| *o == x)).unwrap_or(&ops[0]).clone());
            }
            let mut refused = |k: &str, v: Value| -> String {
                let mut args = base.clone();
                args.insert(k.into(), v);
                ask("tools/call", json!({"name": name, "arguments": args})).to_string()
            };
            for (k, p) in full["properties"].as_object().unwrap().iter().filter(|(k, _)| t["inputSchema"]["properties"].get(k.as_str()).is_none()) {
                let v = match (p["enum"].get(0), p["type"].as_str()) {
                    (Some(e), _) => e.clone(),
                    (_, Some("boolean")) => json!(true),
                    (_, Some("integer" | "number")) => json!(1),
                    (_, Some("array")) => json!([]),
                    (_, Some("object")) => json!({}),
                    _ => json!("0"),
                };
                let o = refused(k, v);
                assert!(!o.contains("unknown argument"), "{name}.{k}: {o}");
                n += 1;
            }
            let o = refused("no_such_argument", json!(1));
            assert!(o.contains("unknown argument"), "{name}: {o}");
        }
        assert!(n > 30, "{n}");
    }
    /// `app_info topic=server`: what a client wants to know before it begins; the versions are those that the server speaks.
    #[test]
    fn the_server_says_what_it_is() {
        let app = App::new(pn_engine::Engine::new());
        let srv = server(&app);
        let c = TestClient::new(&srv);
        let v = c.call("app_info", json!({"topic": "server"})).unwrap().structured.unwrap();
        assert!(v["name"] == "Pounce" && v["version"] == env!("CARGO_PKG_VERSION") && v["commit"] == env!("PN_COMMIT") && v["window"] == false, "{v}");
        assert_eq!(v["protocols"], json!(pn_mcp::Rev::ALL.map(|r| r.0)));
        assert!(v["protocols"].to_string().contains("2025-11-25") && v["protocols"].to_string().contains("2026-07-28"));
        // a server of its own, without a window, started with nothing: what it may is what is done
        assert!(v["rights"]["allowed"] == json!([]) && v["rights"]["asked"] == json!([]), "{v}");
        assert!(["replace", "take_over", "eject", "settings"].iter().all(|r| v["rights"]["refused"].as_array().unwrap().contains(&json!(r))), "{v}");
        app.allow("replace").unwrap();
        let v = c.call("app_info", json!({"topic": "server"})).unwrap().structured.unwrap();
        assert!(v["rights"]["allowed"] == json!(["replace"]) && !v["rights"]["refused"].to_string().contains("replace"), "{v}");
        // the codecs of a render are among the capabilities
        assert!(v["capabilities"]["video_codecs"].to_string().contains("prores") && v["capabilities"]["tools"].as_u64().unwrap() > 50, "{v}");
        assert!(v.to_string().len() < 4000, "{} bytes", v.to_string().len());
    }
    /// (mcp-errors) Every refusal that goes over the wire has a code and the rest for a program, beside its words: of a command, of the arguments, of a
    /// tool that is not listed.
    #[test]
    fn a_refusal_is_for_programs_too() {
        let app = App::new(pn_engine::Engine::new());
        let srv = server(&app);
        let c = TestClient::new(&srv);
        for (tool, a, code) in [
            ("timeline_get", json!({}), "not_found"),
            ("edit", json!({"op": "explode"}), "invalid_value"),
            ("edit", json!({"op": "delete", "sharp": 1}), "unknown_argument"),
            ("edit", json!({"op": "delete", "clips": []}), "empty"),
            ("edit", json!({"clips": 5, "op": "delete"}), ""),
            ("schema_get", json!({}), "missing_argument"),
            ("keyframe", json!({"op": "list"}), ""),
            ("job", json!({"op": "wait", "job": "job_00"}), "not_found"),
        ] {
            let r = c.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {}", e.message));
            let o = r.structured.clone().unwrap_or_else(|| panic!("{tool} {a}: {}", r.text()))["error"].clone();
            assert!(r.is_error && o["message"] == json!(r.text()), "{tool} {a}: {o} {}", r.text());
            assert!(pn_commands::errors::CODES.iter().any(|x| o["code"] == x.id) && o["zh"].is_string() && o["hint"].is_string() && o["hint_zh"].is_string(), "{tool} {a}: {o}");
            assert!(code.is_empty() || o["code"] == code, "{tool} {a}: {o}");
        }
        // what worked has none
        assert!(c.call("app_info", json!({})).unwrap().structured.unwrap().get("error").is_none());
    }
    /// (mcp-events) Who is subscribed to what happens, to the project or to a timeline is told of it, by every editor; nobody is told of another timeline.
    #[test]
    fn who_is_subscribed_is_told() {
        use pn_mcp::testing::Setup;
        let app = App::new(pn_engine::Engine::new());
        let tl = |n: &str| app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": n, "rate": "25"})).unwrap().json["timeline"].as_str().unwrap().trim_start_matches("timeline:").to_string();
        let (other, mine) = (tl("other"), tl("mine"));
        let srv = server(&app);
        let c = TestClient::with(&srv, Setup::legacy());
        let uris = ["pounce://events".to_string(), "pounce://project".into(), format!("pounce://timeline/{mine}"), format!("pounce://timeline/{other}")];
        for u in &uris {
            c.request("resources/subscribe", json!({"uri": u})).unwrap_or_else(|e| panic!("{u}: {}", e.message));
        }
        // (what came before they were there)
        while c.notification("notifications/resources/updated", Duration::from_millis(700)).is_some() {}
        let told = || {
            let mut v = std::collections::BTreeSet::new();
            while let Some(n) = c.notification("notifications/resources/updated", Duration::from_millis(1200)) {
                v.insert(n["params"]["uri"].as_str().or(n["uri"].as_str()).unwrap_or("").to_string());
            }
            v
        };
        // by a person, by another agent, by this one
        for actor in ["person", "agent:other"] {
            app.call(&Ctx { actor, ..Ctx::none() }, "marker", json!({"op": "add", "at": 0})).unwrap();
            let v = told();
            assert!(uris[..3].iter().all(|u| v.contains(u)), "{actor}: {v:?}");
            assert!(actor == "person" || !v.contains(&uris[3]), "{actor}: another timeline: {v:?}");
        }
        c.call("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}})).unwrap();
        assert!(told().contains(&uris[0]));
        // what is read there are the events
        let r = c.request("resources/read", json!({"uri": "pounce://events"})).unwrap().to_string();
        assert!(r.contains("edits") && r.contains("agent:other") && r.contains("marker"), "{r}");
        // without a subscription nothing comes
        for u in &uris {
            c.request("resources/unsubscribe", json!({"uri": u})).unwrap();
        }
        app.call(&Ctx::none(), "marker", json!({"op": "add", "at": 0})).unwrap();
        assert!(told().is_empty());
    }
    /// Who is subscribed is told of the same timelines as ever, though none is read for it: the same steps on a film that is read later and on one that is
    /// read whole, where every timeline was compared as an object.
    #[test]
    fn subscribers_are_told_the_same_of_timelines_that_are_not_read() {
        use crate::unread_running::{Dir, film};
        let _home = Home::new();
        let d = Dir::new("told");
        // (each of the two has files of its own: the same films, with the same ids)
        let files = ["a", "b"].map(|x| {
            std::fs::create_dir_all(d.0.join(x)).unwrap();
            (film(&d.0.join(x), "Film", 12), film(&d.0.join(x), "Other", 5))
        });
        type Said = Arc<Mutex<Vec<Vec<Id>>>>;
        let made = |whole: bool| -> (Arc<App>, Said) {
            let app = App::new(pn_engine::Engine::new());
            let (said, weak) = (Said::default(), Arc::downgrade(&app));
            let (out, told, seen) = (said.clone(), Mutex::new(Told::default()), Mutex::new(HashMap::<Id, pn_model::SequenceRef>::new()));
            app.events.listen(move |e| {
                let Some(app) = weak.upgrade().filter(|_| e.kind == "edits") else { return };
                let (opened, p) = app.engine.doc.here();
                let now = match whole {
                    false => told.lock().unwrap().others(&app.engine.doc, opened, &p).collect(),
                    // (as it was told before: what every timeline is, read)
                    true => {
                        let mut seen = seen.lock().unwrap();
                        p.sequences.iter().filter(|(id, q)| seen.insert(**id, (*q).clone()).is_none_or(|was| !Arc::ptr_eq(&was, q))).map(|(id, _)| *id).collect()
                    }
                };
                out.lock().unwrap().push(now)
            });
            (app, said)
        };
        let (later, whole) = (made(false), made(true));
        let ids: Vec<Id> = pn_model::serialize::load_project(&files[0].0).unwrap().sequences.all_keys().copied().collect();
        let tl = |i: usize| format!("timeline:{}", ids[i]);
        let mut steps: Vec<(&str, Value)> = vec![
            ("project", json!({"op": "open", "path": "Film.pounce"})),
            ("marker", json!({"op": "add", "at": "1s", "name": "m"})),
            ("marker", json!({"op": "add", "at": "1s", "name": "there", "timeline": tl(3)})),
            ("timeline", json!({"op": "create", "name": "New", "rate": "25"})),
            ("timeline", json!({"op": "delete", "timeline": tl(5)})),
            ("history", json!({"op": "undo"})),
            ("history", json!({"op": "undo"})),
            ("history", json!({"op": "undo"})),
            ("history", json!({"op": "redo"})),
            ("timeline", json!({"op": "rename", "timeline": tl(7), "name": "Seven"})),
            ("timeline", json!({"op": "activate", "timeline": tl(2)})),
            ("project", json!({"op": "save"})),
            // another one beside it, this one again, the other one closed
            ("project", json!({"op": "open", "path": "Other.pounce", "beside": true})),
            ("marker", json!({"op": "add", "at": "2s", "name": "o"})),
            ("project", json!({"op": "activate", "id": "Film"})),
            ("marker", json!({"op": "add", "at": "2s", "name": "p"})),
            ("project", json!({"op": "activate", "id": "Other"})),
            ("project", json!({"op": "save"})),
            ("project", json!({"op": "activate", "id": "Film"})),
            ("project", json!({"op": "close", "id": "Other"})),
            ("project", json!({"op": "save"})),
        ];
        // (a snapshot has all of them)
        steps.extend([
            ("snapshot", json!({"op": "add", "name": "now"})),
            ("marker", json!({"op": "add", "at": "2s", "name": "n"})),
            ("snapshot", json!({"op": "restore", "id": "now"})),
        ]);
        // the same film opened again is another one
        steps.extend([("project", json!({"op": "open", "path": "Film.pounce", "discard": true})), ("marker", json!({"op": "add", "at": "3s", "name": "q"}))]);
        let mut read = vec![];
        for (tool, a) in &steps {
            for ((app, _), of) in [&later, &whole].into_iter().zip(["a", "b"]) {
                let mut a = a.clone();
                if let Some(f) = a["path"].as_str().map(|f| d.0.join(of).join(f)) {
                    a["path"] = json!(f)
                }
                app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
            }
            read.push(later.0.project().sequences.unread());
        }
        let (a, b) = (later.1.lock().unwrap().clone(), whole.1.lock().unwrap().clone());
        assert_eq!(a, b, "what was told of, change by change");
        assert!(a.len() >= steps.len() - 6 && a[0].len() == 12 && a.iter().any(|v| v.is_empty() || v.len() == 1), "{a:?}");
        let snap = steps.iter().position(|s| s.0 == "snapshot").unwrap();
        assert!(read[1] == 11 && read[..snap].iter().all(|n| *n >= 4) && *read.last().unwrap() == 11, "they stayed unread: {read:?}");
        later.0.engine.shutdown(false);
        whole.0.engine.shutdown(false);
    }
    /// (mcp-permissions) The confirmation goes through the program, in both ways that the protocol has: the question names what would be replaced; only a
    /// yes does it, and once. A program that cannot show it, and a session that was not started so, are refused as ever.
    #[test]
    fn the_person_is_asked_through_the_program() {
        use pn_mcp::testing::Setup;
        let dir = std::env::temp_dir().join(format!("pn-mcp-confirm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let there = dir.join("there.png");
        let a = json!({"op": "frame", "at": ["0s"], "path": there, "overwrite": true});
        for (way, modern) in [("input_required", true), ("elicitation", false)] {
            for (forms, asked, yes) in [(true, true, true), (true, true, false), (true, false, true), (false, true, true)] {
                std::fs::write(&there, b"somebody's").unwrap();
                let app = App::new(pn_engine::Engine::new());
                for (t, x) in [("timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [64, 36]})), ("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}}))] {
                    app.call(&Ctx::none(), t, x).unwrap();
                }
                if asked {
                    app.allow("ask").unwrap()
                }
                let srv = server(&app);
                let s = if modern { Setup::modern() } else { Setup::legacy() };
                let c = TestClient::with(&srv, if forms { s.forms() } else { s });
                let seen: Arc<std::sync::Mutex<Vec<String>>> = Default::default();
                let log = seen.clone();
                c.on_ask(move |m, p| {
                    log.lock().unwrap().push(format!("{m} {p}"));
                    Ok(if yes { json!({"action": "accept", "content": {"confirm": true}}) } else { json!({"action": "decline"}) })
                });
                let r = c.call("command_run", json!({"id": "frame_save", "args": a})).unwrap_or_else(|e| panic!("{way}: {}", e.message));
                let asks = seen.lock().unwrap().clone();
                let replaced = std::fs::read(&there).unwrap() != b"somebody's";
                let what = format!("{way}, forms {forms}, asked {asked}, yes {yes}: {} {asks:?}", r.text());
                assert_eq!(asks.len(), (forms && asked) as usize, "{what}");
                assert!(asks.iter().all(|q| q.contains("elicitation") && q.contains("there.png") && q.contains("replace")), "{what}");
                assert_eq!((replaced, r.is_error), (forms && asked && yes, !(forms && asked && yes)), "{what}");
                if replaced {
                    assert!(r.structured.unwrap()["allowed"].to_string().contains("asked by the program"), "{way}");
                } else {
                    assert_eq!(r.structured.unwrap()["error"]["code"], "not_allowed", "{what}");
                }
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }
    /// The answer is for what was asked about: a file that is another one by the time it comes is asked about again, and is not replaced by that answer.
    #[test]
    fn an_answer_through_the_program_is_for_what_was_asked() {
        pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
        use pn_mcp::testing::Setup;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let dir = std::env::temp_dir().join(format!("pn-mcp-answer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("notes.js");
        for modern in [true, false] {
            std::fs::write(&f, "somebody's").unwrap();
            let app = App::new(pn_engine::Engine::new());
            app.allow("ask").unwrap();
            let srv = server(&app);
            let c = TestClient::with(&srv, if modern { Setup::modern() } else { Setup::legacy() }.forms());
            let asked: Arc<AtomicUsize> = Default::default();
            let (n, f2) = (asked.clone(), f.clone());
            c.on_ask(move |_, _| {
                // (while the first question stands, the person goes on writing)
                let first = n.fetch_add(1, Ordering::AcqRel) == 0;
                if first {
                    std::fs::write(&f2, "somebody's, and more").unwrap()
                }
                Ok(if first { json!({"action": "accept", "content": {"confirm": true}}) } else { json!({"action": "decline"}) })
            });
            let r = c.call("command_run", json!({"id": "script", "args": {"op": "client", "lang": "javascript", "path": f, "overwrite": true}})).unwrap_or_else(|e| panic!("{}", e.message));
            assert!(r.is_error && std::fs::read_to_string(&f).unwrap() == "somebody's, and more", "{}", r.text());
            assert_eq!(asked.load(Ordering::Acquire), if modern { 2 } else { 1 });
        }
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn names_of_the_same_thing_are_read() {
        let app = App::new(pn_engine::Engine::new());
        let srv = server(&app);
        let c = TestClient::new(&srv);
        let call = |tool: &str, a: Value| c.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {}", e.message));
        assert!(!call("timeline", json!({"op": "create", "name": "t", "rate": "25"})).is_error);
        assert!(!call("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}})).is_error);
        let r = call("trim", json!({"op": "resize", "clips": ["last and video"], "edge": "tail", "offset": "-5f"}));
        assert!(!r.is_error, "{}", r.text());
        // a command that is not listed: a result the model reads
        let r = call("keyframe", json!({"op": "list"}));
        assert!(r.is_error && r.text().contains("command_run") && r.text().contains("schema_get"), "{}", r.text());
    }
}
