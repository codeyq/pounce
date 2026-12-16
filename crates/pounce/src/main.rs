//! Pounce: GUI application, command line and MCP server in one binary.
#![forbid(unsafe_code)]
#[cfg(test)]
#[path = "tests/chat.rs"]
mod chat_tests;
mod deliver;
mod gui;
mod mcp;
#[cfg(test)]
mod replay_test;
#[cfg(test)]
#[path = "tests/replay_wishes.rs"]
mod replay_wishes_test;
#[cfg(test)]
#[path = "tests/unread_running.rs"]
mod unread_running;

use pn_base::*;
use pn_commands::{App, Ctx};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::PathBuf;

const HELP: &str = "pounce — professional editing and grading

  pounce [files]                  open the application (and projects or media in it)
  pounce shot <out> [-p project]  pictures of the interface without a window: --page --size WxH --scale --lang en|zh|ja|ko|es|fr|de --theme dark|light --script file --overwrite
  pounce mcp                      MCP server on stdio. Without a window nobody can be asked: what an agent does only with a person's word is
                                  refused, unless the session is started with --allow replace,move,take_over,eject,unlock,place (or all), record: replace
                                  files that the session did not make (other projects and recordings never), move, rename or remove files of
                                  the person, take a project away from another process, eject disks, take off the lock of a project, write into
                                  folders that are neither the project's nor temporary nor among --folders; record
                                  the microphone, which has to be named beside all. The setting agent_rights (Settings > Agent) holds here
                                  too: allow gives the six that all gives, refuse none; agent_record refuses the microphone.
                                  With ask among them the person is asked through the program, where it can show a question.
                                  --scopes read,edit,render,files,delete: what its calls may do at all; --folders /a:/b: the only
                                  folders that they may name (both also in the settings, for each program by its name)
  pounce call <tool> ['{json}']   run one tool. What only a person says (a recipe is good, another program may be connected) is asked for at the
                                  terminal; without one: --allow review,assistants,connections
  pounce run < ops                run newline-delimited {\"tool\",\"args\"} objects in one session
      -p film.pounce [--new]      opens the film before, and saves it after when something was changed, as project(op=save) does. Nothing else is written:
                                  another project that was edited and what cannot be saved are kept (project op=recover) and are an error. Without -p
                                  nothing is saved but by the calls; what was edited is kept, and where is said. A film that is not there is made with
                                  --new, or by project(op=new, path)
                                  What is called here counts as done by the person at this Mac; agents use pounce mcp
  pounce tools [name]             list tools / show one
  pounce probe <file>             media information
";
fn help() -> String {
    let (first, last) = HELP.trim_end().split_at(HELP.find("  pounce tools").unwrap_or(0));
    format!("{first}{}{last}", deliver::HELP)
}
/// A line of the answer. A reader that has gone (`pounce tools | head`) is no error: nothing more is shown, and what was asked for is done to
/// its end, saved work included. The process is not ended by the closed pipe: it may be rendering.
fn say(line: impl std::fmt::Display) -> Result<()> {
    let mut o = std::io::stdout().lock();
    match writeln!(o, "{line}").and_then(|_| o.flush()) {
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        r => Ok(r?),
    }
}
/// A line of the report beside it. Nobody is told when it cannot be written.
fn note(line: impl std::fmt::Display) {
    let _ = writeln!(std::io::stderr(), "{line}");
}
/// Whatever way `main` is left, renders have let go of the encoder.
struct Closing;
impl Drop for Closing {
    fn drop(&mut self) {
        sys::yield_to_end();
        pn_commands::chat::end_all();
        mcp::leave(|| pn_engine::shutdown_all(false));
    }
}
fn main() {
    pn_media::sparing();
    sys::on_terminate(|sig| {
        pn_commands::chat::end_all();
        mcp::leave(|| pn_engine::shutdown_all(true));
        std::process::exit(128 + sig)
    });
    let _closing = Closing;
    // a helper process with one Audio Unit in it: nothing of the application runs there
    if std::env::args().nth(1).is_some_and(|x| x == "au-host") {
        std::process::exit(pn_audio::au::host::run().is_err() as i32);
    }
    // and one with one VST3 plug-in in it
    if std::env::args().nth(1).is_some_and(|x| x == "vst3-host") {
        std::process::exit(pn_audio::vst3::host::run().is_err() as i32);
    }
    // a helper process with one OpenFX plug-in in it
    if std::env::args().nth(1).is_some_and(|x| x == "ofx-host") {
        std::process::exit(pn_media::ofx::host::run().is_err() as i32);
    }
    // a helper process in which what a stranger has written is compiled
    if std::env::args().nth(1).is_some_and(|x| x == "shader-host") {
        pn_gpu::apart::host()
    }
    // one script in JavaScript, which is ended from outside when it takes too long
    if std::env::args().nth(1).is_some_and(|x| x == "js-host") {
        std::process::exit(pn_commands::scripts::js_host().is_err() as i32);
    }
    // the translation of macOS wants a main thread of its own
    if std::env::args().nth(1).is_some_and(|x| x == "translate-host") {
        pn_speech::apple::translate::host();
        std::process::exit(1)
    }
    // so do the voices of macOS, which give what they say to the main queue alone
    if std::env::args().nth(1).is_some_and(|x| x == "speak-host") {
        pn_speech::apple::voices::host();
    }
    if let Ok(me) = std::env::current_exe() {
        pn_commands::scripts::set_helper(me.clone(), &["js-host"]);
        pn_speech::apple::translate::set_helper(me.clone(), &["translate-host"]);
        pn_speech::apple::voices::set_helper(me.clone(), &["speak-host"]);
        pn_gpu::apart::set_helper(me.clone(), &["shader-host"]);
        // in the application a program of its own hosts plug-ins (it alone may load code of other makers)
        let own = me.with_file_name("pounce-au-host");
        if own.exists() { pn_audio::au::set_helper(own, &[]) } else { pn_audio::au::set_helper(me.clone(), &["au-host"]) }
        let own = me.with_file_name("pounce-vst3-host");
        if own.exists() { pn_audio::vst3::set_helper(own, &[]) } else { pn_audio::vst3::set_helper(me.clone(), &["vst3-host"]) }
        // HTML graphics and panels: only a program of its own draws them, in the sandbox without the network (it alone names a web view)
        pn_media::web::set_helper(me.with_file_name("pounce-web"));
        let own = me.with_file_name("pounce-ofx-host");
        if own.exists() { pn_media::ofx::set_helper(own, &[], &[]) } else { pn_media::ofx::set_helper(me, &["ofx-host"], &[]) }
    }
    pn_views::app::mark_start();
    if let Err(e) = start(std::env::args().skip(1).collect()) {
        sys::yield_to_end();
        note(format_args!("error: {e:#}"));
        pn_engine::shutdown_all(false);
        std::process::exit(e.downcast_ref::<deliver::Exit>().map_or(1, |x| x.0))
    }
}
fn start(mut a: Vec<String>) -> Result<()> {
    // a build that is no application has a home of its own, or ends here
    sandbox();
    let named = |x: &String| x == "-p" || x == "--project";
    let film = match opt(&mut a, "-p").context("-p takes a film")? {
        None => opt(&mut a, "--project").context("--project takes a film")?,
        p => p,
    };
    ensure!(!a.iter().any(named), "-p is given twice: one film at a time");
    ensure!(!film.iter().any(|f| f.trim().is_empty()), "-p names no film: it is empty");
    if flag(&mut a, "-v") | flag(&mut a, "--verbose") {
        log_stderr_level(0)
    }
    // opened by the Finder: macOS adds a process number
    a.retain(|x| !x.starts_with("-psn_"));
    if a.iter().any(|x| x == "--help" || x == "-h") {
        return say(help());
    }
    let mut which = Which { film, new: false };
    if matches!(a.first().map(String::as_str), Some("call" | "run" | "mcp")) && flag(&mut a, "--new") {
        ensure!(which.film.is_some(), "--new makes the film that -p names, and none is named");
        which.new = true
    }
    pn_model::lock::role(match a.first().map(String::as_str) {
        Some("mcp") => "pounce mcp",
        Some("call" | "run" | "shot" | "render") => "pounce on the command line",
        _ => "the Pounce window",
    });
    pn_base::diag::install(env!("CARGO_PKG_VERSION"));
    let cmd = a.first().cloned().unwrap_or("open".into());
    let after = a.get(1..).unwrap_or(&[]).to_vec();
    // before anything of the library is written, whoever writes it
    if !matches!(cmd.as_str(), "tools" | "probe" | "help")
        && let Err(e) = pn_commands::updates::keep_before()
    {
        pn_base::logw!("updates", "the library of before this version was not kept: {e:#}")
    }
    match cmd.as_str() {
        "open" => gui(after, which.film),
        "shot" => shot(after, &which),
        "call" => {
            let mut after = after;
            let allow = opt(&mut after, "--allow").context("what a person at the command line allows is review (of recipes, scripts, hooks), assistants (their settings) and connections (what is switched on)")?;
            let mut r = rest("call", after, "a tool and its arguments", 2, "--allow review,assistants,connections, --new")?.into_iter();
            call(&which, &r.next().context("give the tool to run: pounce tools lists them")?, r.next(), allow)
        }
        "run" => rest("run", after, "no arguments: its operations come on stdin", 0, "--new").and_then(|_| run(&which)),
        "tools" => rest("tools", after, "one name", 1, "").and_then(|r| tools(r.into_iter().next())),
        "mcp" => mcp(after, &which),
        "probe" => rest("probe", after, "one file", 1, "").and_then(|r| probe(r.into_iter().next().context("give the file to look at")?)),
        "render" => deliver::render(after, &which),
        "help" => say(help()),
        x if x.starts_with('-') || std::path::Path::new(x).exists() => gui(a, which.film),
        x => Err(anyhow!("'{x}' is neither a command nor a file\n\n{HELP}")),
    }
}
/// Takes `--name value` out of the arguments.
fn opt(a: &mut Vec<String>, name: &str) -> Result<Option<String>> {
    let Some(i) = a.iter().position(|x| x == name) else { return Ok(None) };
    a.remove(i);
    ensure!(i < a.len() && !a[i].starts_with("--"), "{name} needs a value");
    Ok(Some(a.remove(i)))
}
/// Takes `--name` out of the arguments.
fn flag(a: &mut Vec<String>, name: &str) -> bool {
    let n = a.len();
    a.retain(|x| x != name);
    a.len() < n
}
/// What is left when a command has taken its options: no option that it does not know, and not more than it uses.
fn rest(cmd: &str, a: Vec<String>, takes: &str, most: usize, options: &str) -> Result<Vec<String>> {
    if let Some(x) = a.iter().find(|x| x.len() > 1 && x.starts_with('-')) {
        bail!("{cmd} has no option '{x}'. Options: {options}{}-p PROJECT, -v, --help. A file of that name is ./{x}", if options.is_empty() { "" } else { ", " })
    }
    ensure!(a.len() <= most, "{cmd} takes {takes}, not '{}'", a[most]);
    Ok(a)
}
fn size(s: &str) -> Result<(f32, f32)> {
    let (w, h) = s.split_once('x').context("a size is WIDTHxHEIGHT, e.g. 1728x1117")?;
    Ok((w.parse()?, h.parse()?))
}
fn mcp(mut a: Vec<String>, which: &Which) -> Result<()> {
    let rights = opt(&mut a, "--allow").context("rights are replace, move, take_over, eject, unlock, place, record, or all")?;
    let scopes = opt(&mut a, "--scopes").context("scopes are read, edit, render, files and delete")?;
    let folders = opt(&mut a, "--folders").context("folders are given as /one:/two")?;
    rest("mcp", a, "no arguments", 0, "--allow RIGHTS, --scopes SCOPES, --folders /ONE:/TWO, --new")?;
    let s = Session::new(which)?;
    let app = s.app.clone();
    if let Some(r) = rights {
        app.allow(&r)?
    }
    app.limit_session(scopes.as_deref().unwrap_or(""), &folders.unwrap_or_default().replace(':', "\n"))?;
    mcp::stdio(app)
}
fn gui(mut a: Vec<String>, project: Option<String>) -> Result<()> {
    let mut o = pn_ui::shell::RunOpts { app_id: "app.pounce.editor".into(), ..Default::default() };
    if let Some(s) = opt(&mut a, "--size")? {
        o.size = Some(size(&s)?);
    }
    if let Some(t) = opt(&mut a, "--auto-close")? {
        o.auto_close = Some(t.parse().context("--auto-close takes seconds")?);
    }
    if flag(&mut a, "--background") {
        o.activate = false;
    }
    let files = rest("open", a, "files", usize::MAX, "--size WxH, --auto-close SECONDS, --background")?;
    o.files = project.into_iter().chain(files).map(|f| abs_path(&f)).collect();
    // (benchmarks: `system.launch.window`, `system.launch.project`)
    if std::env::var_os("POUNCE_BENCH").is_some_and(|x| x == "launch") {
        return gui::first_picture(o.files.first());
    }
    gui::run(o)
}
fn shot(mut a: Vec<String>, which: &Which) -> Result<()> {
    let overwrite = flag(&mut a, "--overwrite");
    let o = gui::Shot {
        overwrite,
        size: opt(&mut a, "--size")?.map_or(Ok((1728.0, 1117.0)), |s| size(&s))?,
        scale: opt(&mut a, "--scale")?.map_or(Ok(1.0), |s| s.parse()).context("--scale")?,
        lang: opt(&mut a, "--lang")?.map(|l| pn_ui::i18n::Lang::parse(&l).context("--lang en, zh, ja, ko, es, fr or de")).transpose()?,
        theme: opt(&mut a, "--theme")?,
        page: opt(&mut a, "--page")?,
        script: opt(&mut a, "--script")?.map(|s| abs_path(&s)),
        out: abs_path(
            rest("shot", a, "one picture or directory", 1, "--page NAME, --size WxH, --scale N, --lang en|zh|ja|ko|es|fr|de, --theme dark|light, --script FILE, --overwrite")?
                .first()
                .context("give the picture to write, or a directory for all pages")?,
        ),
    };
    let s = Session::new(which)?;
    gui::shot(s.app.clone(), o)
}
/// The film of `-p`, and whether it is to be made.
struct Which {
    film: Option<String>,
    new: bool,
}
/// The film of `-p`: where its file is now, its identity, and the opening.
struct Film {
    path: PathBuf,
    uuid: String,
    opening: String,
}
/// A session on the command line. Whatever way it is left, the film is let go of.
struct Session {
    app: std::sync::Arc<App>,
    film: Option<Film>,
    /// What was opened in it.
    openings: Vec<String>,
    /// What is open, as it was opened or saved last.
    clean: pn_model::ProjectRef,
}
impl Drop for Session {
    fn drop(&mut self) {
        sys::yield_to_end();
        self.app.engine.shutdown(false)
    }
}
impl Session {
    fn new(which: &Which) -> Result<Session> {
        let app = App::new(pn_engine::Engine::new());
        let _ = app.commit.set(env!("PN_COMMIT"));
        pn_views::prefs::install(&app);
        let clean = app.project();
        let mut s = Session { app, film: None, openings: vec![], clean };
        if let Some(f) = &which.film {
            s.open(abs_path(f), which.new)?
        }
        Ok(s)
    }
    /// As `project(op=open)` opens a film, and `project(op=new)` makes one.
    fn open(&mut self, path: PathBuf, new: bool) -> Result<()> {
        let o = self.call("project", json!({"op": if new { "new" } else { "open" }, "path": path}));
        aside(&o.map_err(|e| if new { e } else { missing(&path, e) })?.json);
        let doc = &self.app.engine.doc;
        self.film = Some(Film { path: doc.path().unwrap_or(path), uuid: doc.uuid(), opening: doc.opening() });
        Ok(())
    }
    fn call(&mut self, tool: &str, args: Value) -> Result<pn_commands::Out> {
        let r = pn_gpu::autorelease(|| self.app.call(&Ctx::none(), tool, args));
        let doc = &self.app.engine.doc;
        let now = doc.opening();
        let other = self.openings.last() != Some(&now);
        if other || !doc.dirty() {
            self.clean = doc.snapshot()
        }
        // (a film that is renamed while it is open goes on as itself; another file than before is another project)
        if let (Some(f), Some(at)) = (self.film.as_mut().filter(|f| f.opening == now && f.uuid == doc.uuid()), doc.path()) {
            f.path = at
        }
        if other {
            self.openings.push(now)
        }
        r
    }
    fn project(&self, a: Value) -> Result<Value> {
        self.app.call(&Ctx::none(), "project", a).map(|o| o.json)
    }
    /// Somebody changed what is open since it was opened or saved. What was only repaired, or is an older state, is as it was.
    fn changed(&self) -> bool {
        let doc = &self.app.engine.doc;
        doc.dirty() && doc.untouched().is_none()
    }
    /// All that was done is that jobs were queued and rendered: that is in the files that they made.
    fn only_rendered(&self) -> bool {
        let mut p = (*self.app.project()).clone();
        // (in this session: numbers that were never saved are given again)
        let all = self.app.engine.exporter.list();
        let done = |id| all.iter().any(|s| s.id == id && s.project == p.uuid && s.state == pn_model::JobState::Done);
        let queue: Vec<_> = p.queue.iter().filter(|j| self.clean.queue.iter().any(|x| x.id == j.id) || !done(j.id)).cloned().collect();
        p.queue = queue;
        // (the numbers that the jobs had)
        p.next_id = self.clean.next_id;
        p == *self.clean
    }
    /// The film of `-p` is written when it is what is open at the end, as `project(op=save)` writes it, and nothing else is. What cannot be written, what
    /// was edited besides and what was left for something else is kept: where, and how it is had back. Where the film is saved.
    fn save(&self) -> (Option<PathBuf>, Vec<String>) {
        let doc = &self.app.engine.doc;
        let opens = |k: &std::path::Path| format!("kept in {}: project(op=recover, path) opens it", k.display());
        let kept = || match self.project(json!({"op": "autosave"})).map(|o| o["autosaved"].as_str().map(PathBuf::from)) {
            Ok(k) => k.map(|k| format!("what was done is {}", opens(&k))),
            Err(e) => Some(format!("{LOST}: {e:#}")),
        };
        let mine = |at: &PathBuf| self.film.as_ref().is_some_and(|f| pn_model::guard::same(at, &f.path));
        let (mut saved, mut told) = (None, vec![]);
        match doc.path().filter(|_| self.changed()) {
            Some(at) if mine(&at) => match self.project(json!({"op": "save"})) {
                Ok(o) => {
                    aside(&o);
                    saved = o["saved"].as_str().map(PathBuf::from)
                }
                Err(e) => told.push(format!("{e:#}; {}", kept().unwrap_or_default())),
            },
            _ if !self.changed() => {}
            // (work that was taken up may lie nowhere else by now)
            Some(_) if doc.taken_up().is_none() && self.only_rendered() => {
                // (of a session that took its time)
                if pn_model::unsaved::all().iter().any(|w| w.session == doc.opening()) {
                    let _ = self.project(json!({"op": "close", "discard": true}));
                }
            }
            // (a thing that is kept and was only looked at stays where it is)
            at => {
                if let Some(k) = kept() {
                    let what = at.as_ref().map_or("what is open at the end has no file of its own and was not saved".into(), |a| format!("{} was edited and not saved", a.display()));
                    let alone = self.film.as_ref().map_or(String::new(), |f| format!(" (-p writes {} alone)", f.path.display()));
                    let how = if at.is_some() { "project(op=save) saves it" } else { "project(op=save_as, path) makes a film of it" };
                    told.push(format!("{what}{alone}; {k}; {how} when the session says so"))
                }
            }
        }
        let now = doc.opening();
        for w in pn_model::unsaved::all().into_iter().filter(|w| w.session != now && !w.copy && self.openings.contains(&w.session)) {
            let of = w.of.as_ref().map_or_else(|| format!("'{}'", w.name), |o| o.display().to_string());
            told.push(format!("{of} was left for another project before it was saved; what was done in it is {}", opens(&w.file)))
        }
        (saved, told)
    }
}
const LOST: &str = "what was done could not be kept";
/// A film that is not there is made by saying so, not because its name was mistyped.
fn missing(path: &std::path::Path, e: AnyError) -> AnyError {
    if !std::fs::symlink_metadata(path).is_err_and(|e| matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory)) {
        return e;
    }
    let name = file_name(&path.to_string_lossy()).to_string();
    let there = std::fs::read_dir(path.parent().unwrap_or(path)).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok());
    let films: Vec<String> = there.filter(|n| !n.starts_with('.') && file_ext(n) == "pounce").collect();
    let near = pn_commands::nearest(&name, films.iter().map(String::as_str));
    let near = if near.is_empty() { String::new() } else { format!(" (there is {})", near.join(", ")) };
    // (one that was there has older states)
    let e = format!("{e:#}");
    let what = if e.contains(" is not there") { e } else { format!("{} is not there", path.display()) };
    anyhow!("{what}{near}; nothing was done. --new makes a film of that name")
}
/// What is told beside an answer that is not shown.
fn aside(o: &Value) {
    let more = [&o["note"], &o["replaced"]["note"]];
    for w in o["warnings"].as_array().into_iter().chain(o["notes"].as_array()).flatten().chain(more).filter_map(Value::as_str) {
        note(w)
    }
}
/// The answers, for as long as somebody reads them.
#[derive(Default)]
struct Answers(Option<std::io::Error>);
impl Answers {
    fn put(&mut self, f: impl FnOnce() -> std::io::Result<()>) {
        if self.0.is_none() {
            // (a reader that has gone is no error: see `say`)
            self.0 = f().err().filter(|e| e.kind() != std::io::ErrorKind::BrokenPipe)
        }
    }
    fn line(&mut self, v: &Value) {
        self.put(|| writeln!(std::io::stdout(), "{v}"))
    }
}
/// The end of `call` and `run`: the renders, the film, and everything that went wrong. Without a film it is no error that something was not saved, as
/// long as it is kept.
fn end(s: &Session, bad: usize, answers: Answers) -> Result<()> {
    let failed = wait_jobs(&s.app);
    let (saved, told) = s.save();
    let mut wrong = vec![];
    if bad > 0 {
        let rest = saved.map_or(String::new(), |f| format!("; what the others did is saved in {}", f.display()));
        wrong.push(format!("{bad} operation(s) failed{rest}"))
    }
    if failed > 0 {
        wrong.push(format!("{failed} render(s) failed"))
    }
    if let Some(e) = answers.0 {
        wrong.push(format!("the answers could not be written ({e}); everything that was asked for was done"))
    }
    let (errors, notes): (Vec<String>, Vec<String>) = told.into_iter().partition(|t| s.film.is_some() || t.contains(LOST));
    notes.iter().for_each(note);
    wrong.extend(errors);
    ensure!(wrong.is_empty(), "{}", wrong.join("\n"));
    Ok(())
}
fn show(out: pn_commands::Out, i: usize) -> std::io::Result<()> {
    let mut o = std::io::stdout().lock();
    writeln!(o, "{}", serde_json::to_string_pretty(&out.json)?)?;
    for (k, im) in out.images.iter().enumerate() {
        let p = std::env::temp_dir().join(format!(
            "pounce-{}-{i}-{k}.{}",
            std::process::id(),
            if im.mime.ends_with("png") { "png" } else { "jpg" }
        ));
        std::fs::write(&p, &im.bytes)?;
        writeln!(o, "image: {}", p.display())?
    }
    Ok(())
}
/// A person at the terminal is asked; None: there is none.
fn asked(question: &str) -> Option<bool> {
    use std::io::IsTerminal;
    if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
        return None;
    }
    let mut e = std::io::stderr();
    let _ = write!(e, "{question} [y/N] ").and_then(|()| e.flush());
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).ok()?;
    Some(matches!(line.trim().to_lowercase().as_str(), "y" | "yes" | "是"))
}
/// What only a person says: asked for at the terminal, for this one call.
fn at_the_terminal(app: &App, tool: &str, v: &Value) {
    let (op, id) = (v["op"].as_str().unwrap_or(""), v["id"].as_str().unwrap_or(""));
    // (what this version does not have is refused, and nobody is asked about it)
    if pn_commands::doors::held_call(tool, op).is_some() {
        return;
    }
    if tool == "assistants" && matches!(op, "connect" | "disconnect") && v["agreed"] == true && v["dry_run"] != true {
        let shown = app.call(&Ctx::none(), "assistants", json!({"op": "show", "id": id})).map(|o| o.json).unwrap_or_default();
        let q = format!("Pounce writes into {} ({op} {id}). Go on?", shown["config"].as_str().unwrap_or("the settings of another program"));
        if asked(&q) == Some(true) {
            app.activity.grant("cli", &pn_commands::assistants::consent(op, id))
        }
    }
    if tool == "prefs" && op == "set" {
        for (k, x) in v["values"].as_object().into_iter().flatten() {
            if let Some(what) = pn_commands::doors::lets_in(k, x).filter(|_| !pn_commands::doors::held_setting(k))
                && asked(&format!("This says who may come in, or what agents may do: {what}. {}Change it?", if k.trim().trim_start_matches("app.").replace('.', "_") == "osc_hosts" { format!("{} ", pn_commands::doors::NETWORK_LETS.0) } else { String::new() })) == Some(true)
            {
                app.activity.grant("cli", &what)
            }
            let Some(d) = pn_commands::doors::Door::of(k).filter(|d| !matches!(x, Value::Bool(false) | Value::Null) && !app.doors.open(*d) && !pn_commands::doors::held(*d)) else { continue };
            if asked(&format!("{} is off on this Mac. {} Switch it on?", d.name(), d.lets().0)) == Some(true) {
                app.activity.grant("cli", &pn_commands::doors::consent(d))
            }
        }
    }
    if tool == "script" {
        for u in pn_commands::tools::script::unread_by("cli", tool, v) {
            if asked(&format!("The {} script {} has not been reviewed on this Mac:\n{}\nRun it?", u.lang.id(), pn_base::plain::line(&u.name), pn_base::plain::shown(&u.code))) == Some(true) {
                app.activity.grant("cli", &u.token)
            }
        }
    }
    if tool == "script" && op == "panel_install" && v["dry_run"] != true {
        if let Ok(f) = pn_media::web::panel::Folder::read(&pn_base::abs_path(v["path"].as_str().unwrap_or(""))) {
            let m = &f.manifest;
            let list = |l: &[String]| if l.is_empty() { "none".to_string() } else { l.iter().map(|x| pn_base::plain::line(x)).collect::<Vec<_>>().join(", ") };
            // (one that takes the place of another: what it may do that the installed one may not, of scopes and commands)
            let r = pn_commands::panels::rehearsed(&f);
            let more = |k: &str| -> Vec<String> { r["more"][k].as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(str::to_string).collect() };
            let (scopes, tools) = (more("scopes"), more("tools"));
            let replaces = match (r["replaces"] == true, scopes.is_empty(), tools.is_empty()) {
                (false, ..) => String::new(),
                (true, true, true) => " It replaces the installed one.".into(),
                (true, false, true) => format!(" It replaces the installed one, which may not {}.", list(&scopes)),
                (true, true, false) => format!(" It replaces the installed one, which cannot call {}.", list(&tools)),
                (true, false, false) => format!(" It replaces the installed one, which may not {} and cannot call {}.", list(&scopes), list(&tools)),
            };
            if asked(&format!("The panel {} was made by somebody else. It may {} with the commands {}.{replaces} Install it?", m.name, list(&m.scopes), list(&m.tools))) == Some(true) {
                app.activity.grant("cli", &pn_commands::panels::token(&f))
            }
        }
    }
    if tool == "hook" && op == "review" {
        let name = v["name"].as_str().unwrap_or("");
        for h in pn_commands::hooks::all().unwrap_or_default().into_iter().filter(|h| h.name == name) {
            let text = if h.kind == "script" { format!("\n{}\n", pn_base::plain::shown(&h.text(h.read().1))) } else { String::new() };
            if asked(&format!("The hook {} {} ({}).{text} Do you find it good?", pn_base::plain::line(&h.name), h.what(), h.when())) == Some(true) {
                app.activity.grant("cli", &pn_commands::tools::hook::token(&h))
            }
        }
    }
    if tool == "fx" && op == "review" {
        for u in pn_commands::tools::plug::unread_one(v["type"].as_str().unwrap_or("")) {
            let q = format!("The plug-in {} ({}) has not been reviewed on this Mac. It is: {}. Do you find it good?", u.name[0], u.key, u.what.join("; "));
            if asked(&q) == Some(true) {
                app.activity.grant("cli", &u.token)
            }
        }
    }
    if tool == "recipe" && matches!(op, "run" | "start" | "review") {
        let look = if op == "review" { json!({"op": "run", "id": id}) } else { v.clone() };
        for r in pn_commands::tools::unread_recipes(app, "recipe", &look) {
            let q = format!("The recipe {} ({}, {}) has not been reviewed on this Mac. It does: {}. Do you find it good?", r.name, r.id, if r.of_project { "of this project" } else { "of the library" }, r.steps.join("; "));
            if asked(&q) == Some(true) {
                app.activity.grant("cli", &r.token)
            }
        }
    }
}
fn call(which: &Which, tool: &str, args: Option<String>, allow: Option<String>) -> Result<()> {
    let v: Value = match args {
        Some(s) => serde_json::from_str(&s).context("arguments must be JSON")?,
        None => json!({}),
    };
    let mut s = Session::new(which)?;
    if let Some(words) = allow {
        let one = |w: &str| matches!(w, "review" | "assistants" | "connections");
        ensure!(words.split(',').all(|w| one(w.trim())), "--allow of pounce call takes review, assistants and connections; what else is called here counts as done by the person");
        s.app.allow(&words)?
    }
    at_the_terminal(&s.app, tool, &v);
    let out = s.call(tool, v)?;
    let mut answers = Answers::default();
    answers.put(|| show(out, 0));
    end(&s, 0, answers)
}
/// Waits for the renders of this session, also of projects that were left meanwhile; how many failed.
fn wait_jobs(app: &App) -> usize {
    let mut failed = 0;
    let x = &app.engine.exporter;
    for key in x.list().iter().map(|j| j.key()) {
        let now = || x.list().into_iter().find(|j| j.key() == key);
        let mut s = now();
        while s.as_ref().is_some_and(|s| s.live()) {
            std::thread::sleep(std::time::Duration::from_millis(20));
            s = now()
        }
        if let Some(s) = s {
            note(format_args!("job:{} {:?} {:.1} fps {}", s.id, s.state, s.fps, s.error));
            failed += usize::from(s.state == pn_model::JobState::Failed);
        }
    }
    // asked to end while waiting: what was cancelled is not saved as if it were the result
    sys::yield_to_end();
    // what the person has set up to be done after a render
    if !app.hooks_settle(std::time::Duration::from_secs(610)) {
        note("a hook did not end")
    }
    failed
}
fn run(which: &Which) -> Result<()> {
    let mut s = Session::new(which)?;
    // a session that dies leaves its work behind, as over MCP
    s.app.engine.doc.keep_safe();
    let (mut bad, mut answers) = (0, Answers::default());
    let mut ops = std::io::stdin().lock();
    for i in 0.. {
        let mut line = vec![];
        // a line that cannot be read costs that line, not the session; input that ends with an error ends it like one that ends
        let read = match ops.read_until(b'\n', &mut line) {
            Ok(0) => break,
            Ok(_) => Ok(()),
            Err(e) => Err(anyhow!("the operations could not be read: {e}")),
        };
        let gone = read.is_err();
        let read = read.and_then(|()| Ok(std::str::from_utf8(&line)?.trim()));
        if read.as_ref().is_ok_and(|l| l.is_empty() || l.starts_with('#')) {
            continue;
        }
        let read = read.and_then(|l| Ok(serde_json::from_str::<Value>(l)?)).and_then(|v| Ok((v["tool"].as_str().context("missing tool")?.to_string(), v)));
        let (t, v) = match read {
            Ok(x) => x,
            Err(e) => {
                bad += 1;
                answers.line(&json!({"error": format!("line {}: {e:#}", i + 1), "tool": ""}));
                if gone { break } else { continue }
            }
        };
        let t0 = std::time::Instant::now();
        match s.call(&t, v["args"].clone()) {
            Ok(o) => {
                note(format_args!("[{i}] {t} ok {:.1} ms", t0.elapsed().as_secs_f64() * 1e3));
                answers.put(|| show(o, i))
            }
            Err(e) => {
                bad += 1;
                answers.line(&json!({"error": format!("{e:#}"), "tool": t}))
            }
        }
    }
    end(&s, bad, answers)
}
fn tools(name: Option<String>) -> Result<()> {
    match name {
        Some(n) => {
            let t = pn_commands::tools::there().find(|t| t.name == n).context("no such tool")?;
            say(format_args!("{} — {} / {}\n\n{}\n\n{}", t.name, t.title, t.title_zh, t.desc, serde_json::to_string_pretty(&t.input_schema())?))
        }
        None => {
            let line = |t: &pn_commands::ToolDef| format!("{:<18}{} {:<28} {}", t.name, if t.core { "*" } else { " " }, t.title_zh, t.ops.join(" "));
            say(pn_commands::tools::there().map(line).collect::<Vec<_>>().join("\n"))
        }
    }
}
fn probe(p: String) -> Result<()> {
    say(serde_json::to_string_pretty(&pn_media::probe(&abs_path(&p))?)?)
}
