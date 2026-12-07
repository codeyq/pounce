//! Panels of others (script-panels): a folder with `pounce-panel.json` (name, permissions: tools and scopes, an HTML entry), installed by the person
//! (`script op=panel_install path`), drawn by the helper `pounce-web` in the sandbox without the network (pn_media::web::panel), shown in the window
//! as a panel of its own. Its page calls commands (`pounce.call(tool, args)`); each call is checked here against the manifest (the tool by name, the
//! scopes that the call needs) and then made as the call of an agent of its own, `panel NAME`: the person's scopes for that name hold, what it changes
//! is its in the history and in the credentials (I-11), and what the person is asked about is asked of the person. A panel is never the person.
use crate::doors::Door;
use crate::*;
use pn_media::web::panel::{self, Folder, Manifest, Session};
use std::path::{Path, PathBuf};

/// The agent that a panel is: what it does is done under this name.
pub fn agent(name: &str) -> String {
    format!("{}{name}", crate::doors::PANEL)
}
/// Tools that hold other calls or the hand of the person: a panel calls tools one by one, by their names.
const WRAPPERS: [&str; 7] = ["batch", "command_run", "macro", "script", "recipe", "ui_control", "agent_ask"];
fn dir_of(name: &str) -> PathBuf {
    panel::library().join(name)
}
/// The panels that are installed, with their manifests (those that cannot be read are said as they are).
pub fn installed() -> Vec<(String, Result<Folder>)> {
    let Ok(d) = std::fs::read_dir(panel::library()) else { return vec![] };
    let mut all: Vec<_> = d.filter_map(|e| e.ok()).filter(|e| e.path().is_dir() && !e.file_name().to_string_lossy().starts_with('.')).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    all.sort();
    all.into_iter().map(|n| (n.clone(), Folder::read(&dir_of(&n)))).collect()
}
pub fn find(name: &str) -> Result<Folder> {
    let all = installed();
    let f = all.iter().find(|x| x.0 == name).with_context(|| {
        let names: Vec<&str> = all.iter().map(|x| x.0.as_str()).collect();
        format!("no panel '{name}' is installed{}", if names.is_empty() { String::new() } else { format!("; there are {}", names.join(", ")) })
    })?;
    match &f.1 {
        Ok(f) => Ok(f.clone()),
        Err(e) => bail!("the panel '{name}' cannot be read: {e:#}"),
    }
}
fn said(f: &Folder) -> Value {
    let m = &f.manifest;
    json!({"name": m.name, "version": m.version, "entry": m.entry, "tools": m.tools, "scopes": m.scopes, "agent": agent(&m.name), "files": f.files.len(), "mark": f.mark})
}
/// The person at this Mac: in the window, or at its terminal (not a script or a macro in their name).
fn by_the_person(app: &App, c: &Ctx) -> bool {
    crate::doors::person(app, c) || c.actor == "cli" && app.activity.way().is_none()
}
/// Only the person installs a panel; a rehearsal of somebody else's is refused as the call is.
pub fn may_install(app: &App, c: &Ctx) -> Result<()> {
    ensure!(by_the_person(app, c), "only the person at this Mac installs a panel (in the window, or at its terminal): an agent or a panel cannot. Nothing was done");
    Ok(())
}
/// Only the person removes a panel; a rehearsal of somebody else's is refused as the call is.
pub fn may_remove(app: &App, c: &Ctx) -> Result<()> {
    ensure!(by_the_person(app, c), "only the person at this Mac removes a panel. Nothing was done");
    Ok(())
}
/// Installs the panel of a folder (a copy of it, in the library of panels): only the person at this Mac.
pub fn install(app: &App, c: &Ctx, path: &Path, overwrite: bool) -> Result<Value> {
    may_install(app, c)?;
    let f = Folder::read(path)?;
    let name = f.manifest.name.clone();
    let dir = dir_of(&name);
    ensure!(overwrite || !dir.exists(), "a panel '{name}' is installed; overwrite=true replaces it");
    let part = panel::library().join(format!(".{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&part);
    for (p, b) in &f.files {
        let to = part.join(p);
        std::fs::create_dir_all(to.parent().context("a file without a folder")?)?;
        std::fs::write(&to, b)?;
    }
    if dir.exists() {
        std::fs::remove_dir_all(&dir).with_context(|| format!("{} cannot be replaced", dir.display()))?;
    }
    std::fs::rename(&part, &dir).with_context(|| format!("the library of panels cannot be written: {}", dir.display()))?;
    app.panels.lock().retain(|s| s.name != name);
    Ok(json!({"installed": said(&f)}))
}
pub fn remove(app: &App, c: &Ctx, name: &str) -> Result<Value> {
    may_remove(app, c)?;
    find(name)?;
    app.panels.lock().retain(|s| s.name != name);
    std::fs::remove_dir_all(dir_of(name)).with_context(|| format!("the panel '{name}' cannot be removed"))?;
    Ok(json!({"removed": name}))
}
pub fn list() -> Value {
    let all: Vec<Value> = installed().into_iter().map(|(n, f)| f.map_or_else(|e| json!({"name": n, "error": format!("{e:#}")}), |f| said(&f))).collect();
    json!({"panels": all})
}
/// A call of a panel's page: allowed by its manifest and the person's scopes, made in its own name. The answer is what the page gets.
pub fn call(app: &App, m: &Manifest, tool: &str, args: Value) -> Result<Value> {
    app.through(Door::Scripts)?;
    let who = agent(&m.name);
    ensure!(!WRAPPERS.contains(&tool), "not allowed: the panel {} calls tools one by one, and {tool} would call others or take the hand of the person", m.name);
    ensure!(
        m.tools.iter().any(|t| t == tool),
        "not allowed: the panel {} may call {} (its manifest), not {tool}",
        m.name,
        if m.tools.is_empty() { "no tool".to_string() } else { m.tools.join(", ") }
    );
    ensure!(args.is_object(), "{tool}: the arguments are an object");
    for (s, w) in crate::scopes::needed(app, tool, &args) {
        ensure!(m.scopes.iter().any(|x| x == s.id()), "not allowed: {w} needs the scope {}, the panel {} has {} (its manifest)", s.id(), m.name, if m.scopes.is_empty() { "none".to_string() } else { m.scopes.join(", ") });
    }
    let actor = format!("agent:{who}");
    let ctx = Ctx { progress: &|_, _| {}, cancelled: &|| false, actor: &actor };
    Ok(app.call(&ctx, tool, args)?.json)
}
/// What the page of a panel gets for a call: the answer, or the words of a refusal.
pub fn answer(app: &App, m: &Manifest, c: &Value) -> Value {
    let tool = c["tool"].as_str().unwrap_or("");
    match call(app, m, tool, c["args"].clone()) {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": format!("{e:#}")}),
    }
}
/// The page of a panel that is open in the window.
pub struct Open {
    pub name: String,
    pub manifest: Manifest,
    session: Session,
}
impl Open {
    pub fn pid(&self) -> Option<u32> {
        self.session.pid()
    }
}
/// Opens the page of a panel (once: it stays while it is shown), at `size` points, drawn at `scale` pixels a point (the window's display).
pub fn open(app: &App, name: &str, size: [u32; 2], scale: f64) -> Result<()> {
    app.through(Door::Scripts)?;
    if app.panels.lock().iter().any(|s| s.name == name && s.session.dead().is_none()) {
        return Ok(());
    }
    let f = find(name)?;
    // (what its page asks while it loads is answered as everything later: in its name, held to its manifest)
    let m = f.manifest.clone();
    let session = Session::open(&f, size, scale, &mut |c: &Value| answer(app, &m, c))?;
    let mut all = app.panels.lock();
    all.retain(|s| s.name != name);
    all.push(Open { name: name.into(), manifest: f.manifest, session });
    Ok(())
}
pub fn close(app: &App, name: &str) {
    app.panels.lock().retain(|s| s.name != name)
}
/// Does something with the open page of a panel while its calls are answered.
fn with<R>(app: &App, name: &str, f: impl FnOnce(&mut Session, &mut dyn FnMut(&Value) -> Value) -> Result<R>) -> Result<R> {
    // (its session is taken out while it works: its calls may call what looks at the panels)
    let mut s = {
        let mut all = app.panels.lock();
        let i = all.iter().position(|s| s.name == name).with_context(|| format!("the panel '{name}' is not open"))?;
        all.remove(i)
    };
    let m = s.manifest.clone();
    let r = f(&mut s.session, &mut |c: &Value| answer(app, &m, c));
    if s.session.dead().is_none() {
        app.panels.lock().push(s)
    }
    r
}
/// Its picture now (RGBA, 8 bits, premultiplied), at `size` points on a display of `scale`: `pn_media::web::panel::pixels(size, scale)`.
pub fn picture(app: &App, name: &str, size: [u32; 2], scale: f64) -> Result<Vec<u8>> {
    with(app, name, |s, on| {
        s.resize(size, scale)?;
        s.snap(on)
    })
}
pub fn click(app: &App, name: &str, x: f64, y: f64) -> Result<Value> {
    with(app, name, |s, on| s.click(x, y, on))
}
pub fn type_text(app: &App, name: &str, text: &str) -> Result<Value> {
    with(app, name, |s, on| s.type_text(text, on))
}
pub fn scroll(app: &App, name: &str, dx: f64, dy: f64) -> Result<Value> {
    with(app, name, |s, on| s.scroll(dx, dy, on))
}
/// Runs a script in its page (tests, and what the window asks of it).
pub fn eval(app: &App, name: &str, js: &str, args: Value) -> Result<Value> {
    with(app, name, |s, on| s.eval(js, args, on))
}
/// Calls that its page made by itself (timers, what it was waiting for): answered now. How many.
pub fn pump(app: &App, name: &str) -> Result<usize> {
    with(app, name, |s, on| s.pump(on))
}
/// The names of the panels that are open.
pub fn open_ones(app: &App) -> Vec<String> {
    app.panels.lock().iter().map(|s| s.name.clone()).collect()
}
