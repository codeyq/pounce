//! Scripts in Python and JavaScript over the commands everybody has (script-lang). A script runs in a process of its own, which is ended when it takes too long or
//! somebody stops it. JavaScript has the language and the commands, nothing else (`sys::js`); Python is a program of this Mac and can do whatever its person
//! can. Scripts are off until the person has switched them on (`doors`), and one that a person has neither written nor reviewed, as it is, is not run.
use crate::doors::Door;
use crate::*;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

pub mod clients;
pub mod intents;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Lang {
    Python,
    JavaScript,
}
impl Lang {
    pub fn parse(s: &str) -> Result<Lang> {
        Ok(match s {
            "python" | "py" => Lang::Python,
            "javascript" | "js" => Lang::JavaScript,
            _ => bail!("lang: python or javascript, not '{s}'"),
        })
    }
    pub fn id(self) -> &'static str {
        ["python", "javascript"][self as usize]
    }
}
pub const MOST: usize = 1 << 20;
pub fn hash(lang: Lang, code: &str) -> String {
    plain::mark(format!("{}\n{code}", lang.id()).as_bytes())
}
/// A run of it by an agent: what it is given is a part of what is read.
fn given(lang: Lang, code: &str, args: &Value) -> String {
    let args = if args.is_null() { json!({}) } else { args.clone() };
    plain::mark(json!(["run", lang.id(), code, args]).to_string().as_bytes())
}
/// What the person's answer is for: exactly this text, with exactly what it is given.
pub fn token_with(lang: Lang, code: &str, args: &Value) -> String {
    format!("script {}", given(lang, code, args))
}
/// The same with nothing given to it.
pub fn token(lang: Lang, code: &str) -> String {
    token_with(lang, code, &Value::Null)
}
/// The mark of the script that is kept under this name, as it is now.
pub(crate) fn read_now(name: &str) -> Option<String> {
    let k = load(name.trim()).ok()?;
    Some(hash(Lang::parse(&k.lang).ok()?, &k.code))
}
/// Who has written a text that the library has under some name.
pub(crate) fn kept_by(lang: Lang, code: &str) -> Option<String> {
    list().into_iter().flatten().find(|k| k.code == code && Lang::parse(&k.lang).is_ok_and(|l| l == lang)).map(|k| k.by)
}
/// The scripts of an agent that is gone (`gone`: who made something, without it): they came from elsewhere, and what the person found good of them is asked about again.
pub(crate) fn orphaned(gone: &dyn Fn(&str, &str, &str) -> Option<String>) -> Result<()> {
    for mut k in list().into_iter().flatten() {
        let Ok(lang) = Lang::parse(&k.lang) else { continue };
        let h = hash(lang, &k.code);
        if let Some(by) = gone(&k.by, &k.name, &h) {
            unreview(lang, &k.code)?;
            k.by = by;
            store(&k, true)?
        }
    }
    Ok(())
}
// ------------------------------------------------------------------ what runs them
/// The program and arguments that run JavaScript: this one (`pounce js-host`).
static JS: std::sync::OnceLock<(PathBuf, Vec<String>)> = std::sync::OnceLock::new();
pub fn set_helper(program: PathBuf, args: &[&str]) {
    let _ = JS.set((program, args.iter().map(|a| a.to_string()).collect()));
}
/// The Python of this Mac. (That of the system is there only with the developer tools; asking for it without them would open a window.)
pub fn python() -> Option<PathBuf> {
    let there = ["/opt/homebrew/bin/python3", "/usr/local/bin/python3", "/Library/Frameworks/Python.framework/Versions/Current/bin/python3"].into_iter().map(PathBuf::from).find(|p| p.exists());
    there.or_else(|| {
        let tools = Command::new("/usr/bin/xcode-select").arg("-p").stdin(Stdio::null()).stderr(Stdio::null()).output().ok().filter(|o| o.status.success())?;
        std::path::Path::new(String::from_utf8_lossy(&tools.stdout).trim()).exists().then(|| PathBuf::from("/usr/bin/python3")).filter(|p| p.exists())
    })
}
fn command(lang: Lang) -> Result<Command> {
    Ok(match lang {
        Lang::Python => {
            let mut c = Command::new(python().context("there is no Python on this Mac (python3 of python.org, or the developer tools of Apple)")?);
            // isolated: nothing of the folder it is started in, no settings of the environment
            c.args(["-I", "-u", "-c"]).arg(format!("{}\n{}", clients::python_body(), include_str!("boot.py")));
            c
        }
        Lang::JavaScript => {
            let (p, a) = JS.get().context("JavaScript runs in the application (pounce), which this program is not")?;
            let mut c = Command::new(p);
            c.args(a);
            c
        }
    })
}
// ------------------------------------------------------------------ one run
#[derive(Clone, Debug, Default, Serialize)]
pub struct Ran {
    pub result: Value,
    pub printed: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    /// Commands that it called.
    pub calls: usize,
    pub ms: u64,
}
/// What runs at this moment.
#[derive(Default)]
pub struct Scripts {
    running: Mutex<Vec<Running>>,
    next: AtomicUsize,
    /// Texts that a link has shown, with who made them: known also when the library has nothing of that name any more.
    shown: Mutex<std::collections::BTreeMap<String, String>>,
}
/// Number, name, what ends it, in whose name its commands are called and who wrote it.
type Running = (u64, String, Arc<AtomicBool>, [String; 2]);
impl Scripts {
    /// Those that run: number and name.
    pub fn list(&self) -> Vec<(u64, String)> {
        self.running.lock().iter().map(|r| (r.0, r.1.clone())).collect()
    }
    /// All of them, or one, of those that `may` be ended; how many were asked to.
    pub fn stop(&self, n: Option<u64>, may: &dyn Fn(&str) -> bool) -> usize {
        let r = self.running.lock();
        r.iter().filter(|x| n.is_none_or(|n| n == x.0) && may(&x.3[0])).map(|x| x.2.store(true, Ordering::Release)).count()
    }
    /// Those of somebody who is not here any more.
    pub(crate) fn stop_by(&self, its: &dyn Fn(&str) -> bool) {
        self.running.lock().iter().filter(|x| x.3.iter().any(|w| its(w))).for_each(|x| x.2.store(true, Ordering::Release))
    }
    pub(crate) fn was_shown(&self, lang: Lang, code: &str, by: String) {
        self.shown.lock().insert(hash(lang, code), by);
    }
    pub(crate) fn shown_by(&self, lang: Lang, code: &str) -> Option<String> {
        self.shown.lock().get(&hash(lang, code)).cloned()
    }
}
/// How deep scripts call scripts.
const DEEP: u32 = 4;
thread_local! {
    static DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}
pub struct Job<'a> {
    pub lang: Lang,
    pub code: &'a str,
    pub name: &'a str,
    pub args: Value,
    pub timeout: Duration,
}
/// Runs a script to its end; its calls are those of `c`, with the rights of whoever that is and of whoever wrote it (`by`, empty: whoever runs it). `said`: what it prints, as it comes.
pub fn run(app: &App, c: &Ctx, by: &str, j: &Job, said: &(dyn Fn(&str) + Sync)) -> Result<Ran> {
    app.through(Door::Scripts)?;
    ensure!(j.code.len() <= MOST, "a script has up to {} kB", MOST >> 10);
    ensure!(DEPTH.get() < DEEP, "scripts call each other more than {DEEP} deep");
    let t = Instant::now();
    let stop = Arc::new(AtomicBool::new(false));
    let n = app.scripts.next.fetch_add(1, Ordering::AcqRel) as u64 + 1;
    app.scripts.running.lock().push((n, j.name.into(), stop.clone(), [c.actor.into(), by.into()]));
    app.doors.tell(Door::Scripts, j.name);
    struct End<'a>(&'a App, u64);
    impl Drop for End<'_> {
        fn drop(&mut self) {
            let mut r = self.0.scripts.running.lock();
            r.retain(|x| x.0 != self.1);
            let left = r.last().map_or(String::new(), |x| x.1.clone());
            drop(r);
            self.0.doors.tell(Door::Scripts, &left);
            DEPTH.set(DEPTH.get() - 1)
        }
    }
    DEPTH.set(DEPTH.get() + 1);
    let _end = End(app, n);
    use std::os::unix::process::CommandExt;
    let mut cmd = command(j.lang)?;
    cmd.process_group(0).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = cmd.spawn().context("the script cannot be started")?;
    let mut to = child.stdin.take().context("the script cannot be started")?;
    let from = child.stdout.take().context("the script cannot be started")?;
    let (tx, rx) = std::sync::mpsc::channel::<Result<String, ()>>();
    std::thread::spawn(move || {
        let mut r = BufReader::new(from);
        loop {
            let mut l = vec![];
            // (a line is not longer than a script may ask)
            match std::io::Read::take(&mut r, 16 << 20).read_until(b'\n', &mut l) {
                Ok(0) | Err(_) => return drop(tx.send(Err(()))),
                Ok(_) => {
                    if tx.send(Ok(String::from_utf8_lossy(&l).into_owned())).is_err() {
                        return;
                    }
                }
            }
        }
    });
    let mut out = Ran::default();
    let mut printed = 0usize;
    let ended = serve(app, c, by, j, &stop, &mut to, &rx, &mut out, &mut printed, said, t + j.timeout);
    drop(to);
    let over = end(&mut child, matches!(ended, Ok(true)));
    out.ms = t.elapsed().as_millis() as u64;
    if let Err(e) = ended {
        out.error = format!("{e:#}")
    } else if matches!(ended, Ok(false)) && out.error.is_empty() {
        out.error = if over.is_empty() { "the script ended without saying so".into() } else { format!("the script ended: {over}") }
    }
    Ok(out)
}
/// Ok(true): it said that it is done.
#[allow(clippy::too_many_arguments)]
fn serve(app: &App, c: &Ctx, by: &str, j: &Job, stop: &AtomicBool, to: &mut ChildStdin, rx: &std::sync::mpsc::Receiver<Result<String, ()>>, out: &mut Ran, printed: &mut usize, said: &(dyn Fn(&str) + Sync), until: Instant) -> Result<bool> {
    let put = |to: &mut ChildStdin, v: Value| -> std::io::Result<()> {
        to.write_all(format!("{v}\n").as_bytes())?;
        to.flush()
    };
    if put(to, json!({"code": j.code, "args": j.args, "name": j.name})).is_err() {
        return Ok(false);
    }
    loop {
        ensure!(!stop.load(Ordering::Acquire), "stopped");
        ensure!(!(c.cancelled)(), "cancelled");
        // it was switched off meanwhile
        app.through(Door::Scripts)?;
        ensure!(Instant::now() < until, "the script did not end within {} s and was stopped", j.timeout.as_secs_f64());
        let l = match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(l)) => l,
            Ok(Err(())) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(false),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
        };
        let Ok(v) = serde_json::from_str::<Value>(&l) else { continue };
        if let Some(p) = v["print"].as_str() {
            *printed += p.len();
            if *printed < MOST {
                said(p);
                out.printed.push(p.into())
            } else if out.printed.last().is_none_or(|l| l != "…") {
                out.printed.push("…".into())
            }
            continue;
        }
        if let Some(tool) = v["call"].as_str() {
            out.calls += 1;
            let args = if v["args"].is_null() { json!({}) } else { v["args"].clone() };
            let r = match tool {
                // (it would wait for itself)
                "script" if args["op"] == "stop" => Err(anyhow!("a script cannot stop scripts; it ends by itself")),
                _ => app.activity.set_up("script", by, || app.call(c, tool, args)),
            };
            let a = match r {
                Ok(o) => json!({"ok": o.json}),
                Err(e) => json!({"error": format!("{e:#}")}),
            };
            if put(to, a).is_err() {
                return Ok(false);
            }
            continue;
        }
        if let Some(e) = v["error"].as_str() {
            out.error = e.into();
            out.line = v["line"].as_u64();
            return Ok(true);
        }
        if v.get("done").is_some() {
            out.result = v["done"].clone();
            return Ok(true);
        }
    }
}
/// Its process: it ends by itself, or is asked to (with what it started).
fn end(c: &mut Child, well: bool) -> String {
    let words = |s: std::process::ExitStatus| {
        use std::os::unix::process::ExitStatusExt;
        match (s.code(), s.signal()) {
            (Some(0), _) => String::new(),
            (Some(n), _) => format!("code {n}"),
            (_, Some(n)) => format!("signal {n}"),
            _ => String::new(),
        }
    };
    let give = Instant::now() + if well { Duration::from_secs(2) } else { Duration::from_millis(100) };
    let mut asked = false;
    let last = Instant::now() + Duration::from_secs(10);
    loop {
        match c.try_wait() {
            Ok(Some(s)) => return words(s),
            Err(_) => return String::new(),
            Ok(None) => {}
        }
        if Instant::now() >= give && !asked {
            asked = true;
            let _ = Command::new("/bin/kill").args(["-TERM", &format!("-{}", c.id())]).stderr(Stdio::null()).stdout(Stdio::null()).status();
        }
        if Instant::now() >= last {
            return "it goes on".into();
        }
        std::thread::sleep(Duration::from_millis(10))
    }
}
const MEMORY: u64 = 2 << 30;
/// The other side of JavaScript: this process runs one script and ends (`pounce js-host`).
pub fn js_host() -> Result<()> {
    let mut first = String::new();
    std::io::stdin().lock().read_line(&mut first)?;
    let v: Value = serde_json::from_str(&first)?;
    let send = |v: Value| {
        let mut o = std::io::stdout().lock();
        let _ = writeln!(o, "{v}").and_then(|_| o.flush());
    };
    let mut host = |q: &str| -> Result<String, String> {
        let v: Value = serde_json::from_str(q).map_err(|e| e.to_string())?;
        if v.get("print").is_some() {
            send(v);
            return Ok("null".into());
        }
        send(v);
        let mut l = String::new();
        match std::io::stdin().lock().read_line(&mut l) {
            Ok(0) | Err(_) => Err("Pounce has ended".into()),
            Ok(_) => Ok(l),
        }
    };
    // it has no more of the Mac's memory than a script needs: this process is the script's alone, and ends with it
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(50));
            if sys::process_use(std::process::id() as i32).is_some_and(|u| u.memory > MEMORY) {
                send(json!({"error": format!("the script used more than {} GB of memory and was stopped", MEMORY >> 30)}));
                std::process::exit(0)
            }
        }
    });
    let before = format!("{}\nvar args = {};", clients::javascript_body(), v["args"]);
    match sys::js::run(&before, v["code"].as_str().unwrap_or(""), &mut host) {
        Ok(r) => send(json!({"done": serde_json::from_str::<Value>(&r).unwrap_or_default()})),
        Err(e) => {
            // (the line is in the words of the engine)
            let line = e.rsplit_once("(line ").and_then(|x| x.1.trim_end_matches(')').parse::<u64>().ok());
            send(json!({"error": e.rsplit_once(" (line ").map_or(e.as_str(), |x| x.0), "line": line}))
        }
    }
    Ok(())
}
// ------------------------------------------------------------------ the library
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub lang: String,
    pub code: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    pub by: String,
}
const FORMAT: &str = "pounce-script";
/// The version since which a script speaks contrast and saturation of a node as they are said now (G-52a); one of before runs in the numbers of 0.4.x.
pub const NUMBERS: u32 = 2;
pub fn folder() -> PathBuf {
    support_dir().join("Scripts")
}
fn file(name: &str) -> PathBuf {
    folder().join(format!("{}.json", pn_engine::carry::clean(name)))
}
pub fn load(name: &str) -> Result<Kept> {
    let b = std::fs::read(file(name)).map_err(|_| anyhow!("there is no script '{name}'; script(op=list) shows them"))?;
    let mut k: Kept = serde_json::from_slice(&b).with_context(|| format!("the script '{name}' is damaged"))?;
    k.by = crate::activity::apart(k.by);
    ensure!(k.format == FORMAT && k.version <= NUMBERS, "the script '{name}' was made by a newer Pounce");
    Lang::parse(&k.lang)?;
    Ok(k)
}
pub fn store(k: &Kept, overwrite: bool) -> Result<()> {
    ensure!(!k.name.trim().is_empty() && k.name.chars().count() <= 60, "name: up to 60 letters");
    ensure!(!k.code.trim().is_empty() && k.code.len() <= MOST, "code: a script of up to {} kB", MOST >> 10);
    std::fs::create_dir_all(folder())?;
    // (one that is kept again keeps its numbers; a new text is of now)
    let x = Kept { format: FORMAT.into(), version: if k.version == 0 { NUMBERS } else { k.version }, ..k.clone() };
    write_own(&file(&k.name), &serde_json::to_vec_pretty(&x)?, if overwrite { Taken::Replace } else { Taken::Fail })
        .map(drop)
        .map_err(|e| if !overwrite && file(&k.name).exists() { anyhow!("there is a script '{}' already (overwrite=true replaces it)", k.name) } else { e })
}
pub fn remove(name: &str) -> Result<Kept> {
    let k = load(name)?;
    std::fs::remove_file(file(name))?;
    Ok(k)
}
pub fn list() -> Vec<Result<Kept, String>> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(folder()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    v.sort();
    v.into_iter().map(|p| load(file_stem(&p.to_string_lossy())).map_err(|e| format!("{e:#}"))).collect()
}
/// Texts that a person found good on this Mac.
#[derive(Default, Serialize, Deserialize)]
struct Reviews {
    hashes: Vec<String>,
}
/// (Not among the scripts: none of them can have its name.)
fn reviews() -> PathBuf {
    support_dir().join("Reviewed scripts.json")
}
fn all_reviewed() -> Vec<String> {
    std::fs::read(reviews()).ok().and_then(|b| serde_json::from_slice::<Reviews>(&b).ok()).unwrap_or_default().hashes
}
fn keep_reviewed(hashes: Vec<String>) -> Result<()> {
    std::fs::create_dir_all(support_dir())?;
    write_atomic(&reviews(), &serde_json::to_vec_pretty(&Reviews { hashes })?)
}
/// The person has written this text, or found it good: they run it.
pub fn reviewed(lang: Lang, code: &str) -> bool {
    all_reviewed().contains(&hash(lang, code))
}
/// They found good that an agent runs it with this.
pub fn reviewed_run(lang: Lang, code: &str, args: &Value) -> bool {
    all_reviewed().contains(&given(lang, code, args))
}
fn add(new: Vec<String>) -> Result<()> {
    let mut all = all_reviewed();
    let n = all.len();
    for h in new {
        if !all.contains(&h) {
            all.push(h)
        }
    }
    if all.len() == n {
        return Ok(());
    }
    // (the oldest are asked about again)
    let more = all.len().saturating_sub(1000);
    all.drain(..more);
    keep_reviewed(all)
}
pub fn review(lang: Lang, code: &str) -> Result<()> {
    add(vec![hash(lang, code)])
}
/// The same for agents as well, with what they give to it.
pub fn review_run(lang: Lang, code: &str, args: &Value) -> Result<()> {
    add(vec![hash(lang, code), given(lang, code, args)])
}
fn unreview(lang: Lang, code: &str) -> Result<()> {
    let mut all = all_reviewed();
    let n = all.len();
    let its = [hash(lang, code), given(lang, code, &Value::Null)];
    all.retain(|h| !its.contains(h));
    if all.len() == n { Ok(()) } else { keep_reviewed(all) }
}
/// Examples that come with Pounce.
pub const EXAMPLES: [(&str, Lang, &str); 4] = [
    ("markers_to_text", Lang::Python, include_str!("examples/markers_to_text.py")),
    ("rename_by_camera", Lang::Python, include_str!("examples/rename_by_camera.py")),
    ("level_dialogue", Lang::JavaScript, include_str!("examples/level_dialogue.js")),
    ("queue_versions", Lang::JavaScript, include_str!("examples/queue_versions.js")),
];
