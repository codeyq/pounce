//! Panels of others (script-panels): a folder with `pounce-panel.json` (name, permissions: tools and scopes, an HTML entry), installed by the person
//! (`script op=panel_install path`), drawn by the helper `pounce-web` in the sandbox without the network (pn_media::web::panel), shown in the window
//! as a panel of its own. They have a switch of their own (`doors::Door::Panels`).
//!
//! **What a panel may do is what the person has agreed to**, for exactly that folder (its mark): the commands and the scopes of its manifest. Its page calls commands
//! (`pounce.call(tool, args)`), each as the call of an agent of its own, `panel NAME`; and whatever is done in that name, also later by something that it has set up, is held
//! to what was agreed to (`scopes::admit` asks `permit`), beside the person's scopes for that name. One that was not given files is a guest: it sees what belongs to the project.
//! What it changes is its in the history and in the credentials (I-11), and what the person is asked about is asked of the person. A panel is never the person.
use crate::doors::Door;
use crate::scopes::Scope;
use crate::*;
use pn_media::web::panel::{self, Folder, Manifest, Session};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The agent that a panel is: what it does is done under this name.
pub fn agent(name: &str) -> String {
    format!("{}{}", crate::doors::PANEL, plain::name(name, 60))
}
/// Tools that hold other calls or the hand of the person: a panel calls tools one by one, by their names.
const WRAPPERS: [&str; 7] = ["batch", "command_run", "macro", "script", "recipe", "ui_control", "agent_ask"];
fn dir_of(name: &str) -> PathBuf {
    panel::library().join(name)
}
/// A folder of the library has exactly this name.
fn named_so(name: &str) -> bool {
    std::fs::read_dir(panel::library()).into_iter().flatten().flatten().any(|e| e.file_name().to_str() == Some(name))
}
/// The disk takes both names for one folder of the library: a Mac's does not tell "Marks" from "marks", nor letters that are written in two ways.
fn one_folder(a: &str, b: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    let id = |n: &str| std::fs::metadata(dir_of(n)).ok().filter(|m| m.is_dir()).map(|m| (m.dev(), m.ino()));
    a == b || id(a).is_some() && id(a) == id(b)
}
/// The name of the folder in the library that the disk opens by this name: this one, or one that is written otherwise.
fn installed_as(name: &str) -> Option<String> {
    if named_so(name) {
        return Some(name.into());
    }
    let d = std::fs::read_dir(panel::library()).ok()?;
    d.flatten().filter_map(|e| e.file_name().to_str().map(str::to_string)).find(|n| !n.starts_with('.') && one_folder(n, name))
}
/// Every name under which something was agreed to, or a page is open, that is the folder of `name` (`one_folder`): what is agreed to for it is over, and its page goes.
fn forget(app: &App, name: &str) -> Result<()> {
    let was = installed_as(name);
    let all: BTreeSet<String> = agreed().keys().cloned().chain(open_ones(app)).chain([name.to_string()]).collect();
    for n in all.iter().filter(|n| *n == name || was.as_deref() == Some(n.as_str()) || one_folder(n, name)) {
        if agreed().contains_key(n) || n == name {
            agree(n, None)?;
        }
        close(app, n);
    }
    Ok(())
}
// ------------------------------------------------------------------ what was agreed to
/// What the person has agreed to for a panel: this folder, with these commands and scopes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Agreed {
    mark: String,
    tools: Vec<String>,
    scopes: Vec<String>,
}
fn agreed_file() -> PathBuf {
    support_dir().join("Agreed panels.json")
}
/// By the names of panels; read again when the file is another one.
fn agreed() -> Arc<BTreeMap<String, Agreed>> {
    static KEPT: Mutex<Option<(PathBuf, Seen, Arc<BTreeMap<String, Agreed>>)>> = Mutex::new(None);
    let f = agreed_file();
    let Some(now) = Seen::of(&f) else { return Default::default() };
    if let Some(k) = KEPT.lock().as_ref().filter(|k| k.0 == f && k.1 == now) {
        return k.2.clone();
    }
    let m: BTreeMap<String, Agreed> = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice(&b).map_err(|e| logw!("panels", "{}: {e}", f.display())).ok()).unwrap_or_default();
    let m = Arc::new(m);
    *KEPT.lock() = Some((f, now, m.clone()));
    m
}
fn agree(name: &str, to: Option<Agreed>) -> Result<()> {
    let mut m = (*agreed()).clone();
    match to {
        Some(a) => _ = m.insert(name.into(), a),
        None => _ = m.remove(name),
    }
    std::fs::create_dir_all(support_dir())?;
    write_atomic(&agreed_file(), &serde_json::to_vec_pretty(&m)?)
}
thread_local! {
    /// The panels whose pages call at this moment, as they were opened.
    static CALLS: RefCell<Vec<Manifest>> = const { RefCell::new(vec![]) };
}
/// What a panel may do, by the name of its agent.
#[derive(Clone, Debug, Default)]
pub(crate) struct Permit {
    tools: Vec<String>,
    pub scopes: BTreeSet<Scope>,
}
impl Permit {
    /// It sees what belongs to the project, and nothing else of this Mac.
    pub fn guest(&self) -> bool {
        !self.scopes.contains(&Scope::Files)
    }
    /// The command is one of those that were agreed to.
    pub fn admits(&self, client: &str, tool: &str) -> Result<()> {
        ensure!(!WRAPPERS.contains(&tool), "not allowed: the {client} calls tools one by one, and {tool} would call others or take the hand of the person");
        ensure!(self.tools.iter().any(|t| t == tool), "not allowed: the {client} may call {} (its manifest), not {tool}", if self.tools.is_empty() { "no tool".to_string() } else { self.tools.join(", ") });
        Ok(())
    }
}
/// None: it is no panel. One that nobody has agreed to, or that was removed since, may do nothing; nor one whose folder is called otherwise by now (the disk
/// of a Mac opens "marks" by "Marks" as well: what was agreed to for one name is not for the other).
pub(crate) fn permit(client: &str) -> Option<Permit> {
    let name = client.strip_prefix(crate::doors::PANEL)?;
    let its = CALLS.with_borrow(|c| c.iter().rev().find(|m| m.name == name).map(|m| (m.tools.clone(), m.scopes.clone())));
    let kept = || agreed().get(name).filter(|_| installed_as(name).is_none_or(|n| n == name)).map(|a| (a.tools.clone(), a.scopes.clone()));
    let (tools, scopes) = its.or_else(kept).unwrap_or_default();
    Some(Permit { tools, scopes: crate::scopes::ALL.into_iter().filter(|s| scopes.iter().any(|x| x == s.id())).collect() })
}
// ------------------------------------------------------------------ the library
/// The panels that are installed, with their manifests (those that cannot be read are said as they are).
pub fn installed() -> Vec<(String, Result<Folder>)> {
    let Ok(d) = std::fs::read_dir(panel::library()) else { return vec![] };
    let mut all: Vec<_> = d.filter_map(|e| e.ok()).filter(|e| e.path().is_dir() && !e.file_name().to_string_lossy().starts_with('.')).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    all.sort();
    all.into_iter().map(|n| (n.clone(), Folder::read(&dir_of(&n)))).collect()
}
pub fn find(name: &str) -> Result<Folder> {
    let all = installed();
    let real = installed_as(name);
    let f = all.iter().find(|x| Some(&x.0) == real.as_ref()).with_context(|| {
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
/// What the person at the terminal agrees to.
pub fn token(f: &Folder) -> String {
    format!("panel {} {}", f.manifest.name, f.mark)
}
/// The person at this Mac: in the window, or at its terminal (not a script or a macro in their name).
fn by_the_person(app: &App, c: &Ctx) -> bool {
    crate::doors::person(app, c) || c.actor == "cli" && app.activity.way().is_none()
}
/// Only the person installs a panel; a rehearsal of somebody else's is refused as the call is. The folder that they have agreed to: at the terminal with their word for
/// it (`token`, or --allow review).
pub fn may_install(app: &App, c: &Ctx, path: &Path) -> Result<Folder> {
    const ONLY: &str = "only the person at this Mac installs a panel (in the window; or at a terminal, where they are asked, without one pounce call --allow review): an agent or a panel cannot. Nothing was done";
    ensure!(by_the_person(app, c), "{ONLY}");
    let f = Folder::read(path)?;
    ensure!(crate::doors::person(app, c) || crate::doors::typed(app, c, &app.may_review, &token(&f)), "{ONLY}");
    Ok(f)
}
/// Only the person removes a panel; a rehearsal of somebody else's is refused as the call is.
pub fn may_remove(app: &App, c: &Ctx) -> Result<()> {
    ensure!(by_the_person(app, c), "only the person at this Mac removes a panel. Nothing was done");
    Ok(())
}
/// What installing it would come to: what it may do, and what of that the one that it takes the place of may not.
pub fn rehearsed(f: &Folder) -> Value {
    let name = &f.manifest.name;
    // (the one that the disk takes for it, also where its name is written otherwise)
    let was = installed_as(name).map(|n| agreed().get(&n).cloned().unwrap_or_default());
    let mut o = json!({"dry_run": true, "done": false, "would": format!("the panel '{name}' is installed"), "panel": said(f), "replaces": was.is_some()});
    if let Some(was) = was {
        let new = |now: &[String], was: &[String]| now.iter().filter(|x| !was.contains(x)).cloned().collect::<Vec<_>>();
        o["more"] = json!({"tools": new(&f.manifest.tools, &was.tools), "scopes": new(&f.manifest.scopes, &was.scopes)});
    }
    o
}
/// Installs the panel of a folder (a copy of it, in the library of panels): only the person at this Mac. `mark`: of the folder that they have read about.
pub fn install(app: &App, c: &Ctx, path: &Path, overwrite: bool, mark: Option<&str>) -> Result<Value> {
    let f = may_install(app, c, path)?;
    let name = f.manifest.name.clone();
    ensure!(mark.is_none_or(|m| m == f.mark), "the folder of the panel '{name}' is another one than the one that was read: choose it again. Nothing was done");
    let dir = dir_of(&name);
    if let Some(n) = installed_as(&name).filter(|_| !overwrite) {
        bail!("a panel '{n}' is installed; overwrite=true replaces it")
    }
    let part = panel::library().join(format!(".{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&part);
    for (p, b) in &f.files {
        let to = part.join(p);
        std::fs::create_dir_all(to.parent().context("a file without a folder")?)?;
        std::fs::write(&to, b)?;
    }
    // (what was agreed to for the one before it is over, and its page goes: also where its name is written otherwise)
    forget(app, &name)?;
    if dir.exists() {
        std::fs::remove_dir_all(&dir).with_context(|| format!("{} cannot be replaced", dir.display()))?;
    }
    std::fs::rename(&part, &dir).with_context(|| format!("the library of panels cannot be written: {}", dir.display()))?;
    agree(&name, Some(Agreed { mark: f.mark.clone(), tools: f.manifest.tools.clone(), scopes: f.manifest.scopes.clone() }))?;
    Ok(json!({"installed": said(&f)}))
}
pub fn remove(app: &App, c: &Ctx, name: &str) -> Result<Value> {
    may_remove(app, c)?;
    find(name)?;
    // (the folder that the disk takes for that name)
    let name = &installed_as(name).unwrap_or_else(|| name.into());
    forget(app, name)?;
    std::fs::remove_dir_all(dir_of(name)).with_context(|| format!("the panel '{name}' cannot be removed"))?;
    Ok(json!({"removed": name}))
}
pub fn list() -> Value {
    let agreed = agreed();
    let one = |n: String, f: Result<Folder>| match f {
        Ok(f) => {
            let mut o = said(&f);
            o["agreed"] = json!(agreed.get(&n).is_some_and(|a| a.mark == f.mark));
            o
        }
        Err(e) => json!({"name": n, "error": format!("{e:#}")}),
    };
    json!({"panels": installed().into_iter().map(|(n, f)| one(n, f)).collect::<Vec<_>>()})
}
// ------------------------------------------------------------------ calls
/// A call of a panel's page: allowed by its manifest and the person's scopes, made in its own name. The answer is what the page gets.
pub fn call(app: &App, m: &Manifest, tool: &str, args: Value) -> Result<Value> {
    call_of(app, m, tool, args, &|| false)
}
/// `gone`: the page is not there any more.
fn call_of(app: &App, m: &Manifest, tool: &str, args: Value, gone: &(dyn Fn() -> bool + Sync)) -> Result<Value> {
    app.through(Door::Panels)?;
    let who = agent(&m.name);
    struct Over;
    impl Drop for Over {
        fn drop(&mut self) {
            CALLS.with_borrow_mut(|c| _ = c.pop())
        }
    }
    CALLS.with_borrow_mut(|c| c.push(Manifest { name: who[crate::doors::PANEL.len()..].into(), ..m.clone() }));
    let _over = Over;
    // (before anything else is asked: what its manifest does not say it may not)
    let may = permit(&who).unwrap_or_default();
    may.admits(&who, tool)?;
    ensure!(args.is_object(), "{tool}: the arguments are an object");
    for (s, w) in crate::scopes::needed(app, tool, &args) {
        ensure!(may.scopes.contains(&s), "not allowed: {w} needs the scope {}, the {who} has {} (its manifest)", s.id(), if m.scopes.is_empty() { "none".to_string() } else { m.scopes.join(", ") });
    }
    let actor = format!("agent:{who}");
    let ctx = Ctx { progress: &|_, _| {}, cancelled: gone, actor: &actor };
    Ok(app.call(&ctx, tool, args)?.json)
}
/// What the page of a panel gets for a call: the answer, or the words of a refusal.
fn answer(app: &App, n: u64, m: &Manifest, c: &Value) -> Value {
    let tool = c["tool"].as_str().unwrap_or("");
    let gone = || !app.doors.open(Door::Panels) || n != OPENING && !app.panels.lock().iter().any(|s| s.n == n);
    match call_of(app, m, tool, c["args"].clone(), &gone) {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": format!("{e:#}")}),
    }
}
// ------------------------------------------------------------------ pages
/// The page of a panel that is open in the window.
pub struct Open {
    pub name: String,
    pub manifest: Manifest,
    /// Which one: another page of the same name is another one.
    n: u64,
    /// None while it works: then whoever works with it has it, and gives it back as long as this place is there.
    session: Option<Session>,
}
/// The number of a page that is not open yet.
const OPENING: u64 = 0;
impl Open {
    pub fn pid(&self) -> Option<u32> {
        self.session.as_ref()?.pid()
    }
}
/// What goes through the switch: the pages that are open, by their names.
fn tell(app: &App) {
    app.doors.tell(Door::Panels, &open_ones(app).join(", "))
}
/// Opens the page of a panel (once: it stays while it is shown), at `size` points, drawn at `scale` pixels a point (the window's display).
pub fn open(app: &App, name: &str, size: [u32; 2], scale: f64) -> Result<()> {
    app.through(Door::Panels)?;
    if app.panels.lock().iter().any(|s| s.name == name && s.session.as_ref().is_none_or(|x| x.dead().is_none())) {
        return Ok(());
    }
    let f = find(name)?;
    ensure!(agreed().get(name).is_some_and(|a| a.mark == f.mark), "the panel '{name}' is another one than the one that you have agreed to: install it again");
    // (what its page asks while it loads is answered as everything later: in its name, held to its manifest)
    let m = f.manifest.clone();
    let session = Session::open(&f, size, scale, &mut |c: &Value| answer(app, OPENING, &m, c))?;
    // (it may have been switched off, taken away or replaced while it loaded)
    app.through(Door::Panels)?;
    ensure!(agreed().get(name).is_some_and(|a| a.mark == f.mark), "the panel '{name}' is another one by now");
    static N: AtomicU64 = AtomicU64::new(OPENING + 1);
    let old: Vec<Open> = {
        let mut all = app.panels.lock();
        let old = all.extract_if(.., |s| s.name == name).collect();
        all.push(Open { name: name.into(), manifest: f.manifest, n: N.fetch_add(1, Ordering::AcqRel), session: Some(session) });
        old
    };
    drop(old);
    tell(app);
    Ok(())
}
pub fn close(app: &App, name: &str) {
    let gone: Vec<Open> = app.panels.lock().extract_if(.., |s| s.name == name).collect();
    // (the helper of each ends with it)
    drop(gone);
    tell(app)
}
impl App {
    /// The pages go with their switch, whatever the window shows.
    pub(crate) fn panels_follow(self: &Arc<App>) {
        let weak = Arc::downgrade(self);
        self.doors.listen(move || {
            if let Some(app) = weak.upgrade().filter(|a| !a.doors.open(Door::Panels) && a.panels.try_lock().is_none_or(|p| !p.is_empty())) {
                sys::spawn("pounce.panels.end", sys::Qos::UserInitiated, move || if !app.doors.open(Door::Panels) { open_ones(&app).iter().for_each(|n| close(&app, n)) });
            }
        })
    }
}
/// Does something with the open page of a panel while its calls are answered.
fn with<R>(app: &App, name: &str, f: impl FnOnce(&mut Session, &mut dyn FnMut(&Value) -> Value) -> Result<R>) -> Result<R> {
    // (its session is taken out while it works: its calls may call what looks at the panels)
    let (n, m, mut session) = {
        let mut all = app.panels.lock();
        let s = all.iter_mut().find(|s| s.name == name).with_context(|| format!("the panel '{name}' is not open"))?;
        (s.n, s.manifest.clone(), s.session.take().with_context(|| format!("the panel '{name}' is busy"))?)
    };
    let r = f(&mut session, &mut |c: &Value| answer(app, n, &m, c));
    let dead = session.dead().is_some();
    let mut all = app.panels.lock();
    // what was closed or replaced meanwhile is gone, with its page
    let place = all.iter().position(|s| s.n == n);
    match place {
        Some(i) if dead => _ = all.remove(i),
        Some(i) => all[i].session = Some(session),
        None => {
            drop(all);
            drop(session);
            return r;
        }
    }
    drop(all);
    if dead {
        tell(app)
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
