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
/// A run of it by an agent: what it is given is a part of what is read. (It begins as the mark of the text: what is known of the text is known of every run of it.)
fn given(lang: Lang, code: &str, args: &Value) -> String {
    let args = if args.is_null() { json!({}) } else { args.clone() };
    format!("{}{RUN}{}", hash(lang, code), plain::mark(args.to_string().as_bytes()))
}
const RUN: char = '.';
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
            c.args(["-I", "-c"]).arg(format!("{}\n{}", clients::python_body(), include_str!("boot.py")));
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
    /// Of those, the ones that were asked to end and go on.
    deaf: Mutex<Vec<u64>>,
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
    /// Those that were asked to end and go on.
    pub fn go_on(&self) -> Vec<(u64, String)> {
        let deaf = self.deaf.lock().clone();
        self.list().into_iter().filter(|r| deaf.contains(&r.0)).collect()
    }
    /// All of them, or one, of those that `may` be ended; how many were asked to. (One that was asked already and goes on is ended for good.)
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
/// A run in the list of those that run, as long as its process goes on.
struct Listed {
    app: Arc<App>,
    n: u64,
}
impl Drop for Listed {
    fn drop(&mut self) {
        let mut r = self.app.scripts.running.lock();
        r.retain(|x| x.0 != self.n);
        let left = r.last().map_or(String::new(), |x| plain::line(&x.1));
        drop(r);
        self.app.doors.tell(Door::Scripts, &left)
    }
}
/// Runs a script to its end; its calls are those of `c`, with the rights of whoever that is and of whoever wrote it (`by`, empty: whoever runs it). `said`: what it prints, as it comes.
pub fn run(app: &App, c: &Ctx, by: &str, j: &Job, said: &(dyn Fn(&str) + Sync)) -> Result<Ran> {
    app.through(Door::Scripts)?;
    ensure!(j.code.len() <= MOST, "a script has up to {} kB", MOST >> 10);
    ensure!(DEPTH.get() < DEEP, "scripts call each other more than {DEEP} deep");
    let t = Instant::now();
    let stop = Arc::new(AtomicBool::new(false));
    let n = app.scripts.next.fetch_add(1, Ordering::AcqRel) as u64 + 1;
    let me = app.me.get().and_then(std::sync::Weak::upgrade).context("Pounce is ending")?;
    app.scripts.running.lock().push((n, j.name.into(), stop.clone(), [c.actor.into(), by.into()]));
    app.doors.tell(Door::Scripts, &plain::line(j.name));
    let listed = Listed { app: me, n };
    struct Deeper;
    impl Drop for Deeper {
        fn drop(&mut self) {
            DEPTH.set(DEPTH.get() - 1)
        }
    }
    DEPTH.set(DEPTH.get() + 1);
    let _deeper = Deeper;
    use std::os::unix::process::CommandExt;
    let mut cmd = command(j.lang)?;
    cmd.process_group(0).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    // Python: what it prints, and what the programs print that it starts (boot.py). JavaScript starts none, and says what it prints
    let said_on = if j.lang == Lang::Python { Some(std::io::pipe().context("the script cannot be started")?) } else { None };
    if let Some((_, to)) = &said_on {
        cmd.stderr(to.try_clone().context("the script cannot be started")?);
    }
    let mut child = cmd.spawn().context("the script cannot be started")?;
    // (with its end of that pipe)
    drop(cmd);
    let to = child.stdin.take().context("the script cannot be started")?;
    let from = child.stdout.take().context("the script cannot be started")?;
    // (one line waits for its turn, and what comes behind it stays with the script: it fills its own memory, and not that of Pounce)
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<String, ()>>(1);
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
    let printed = Printed { said, lines: Mutex::default() };
    let until = t + j.timeout;
    let go_on = || -> Result<()> {
        ensure!(!stop.load(Ordering::Acquire), "stopped");
        ensure!(!(c.cancelled)(), "cancelled");
        // it was switched off meanwhile
        app.through(Door::Scripts)?;
        ensure!(Instant::now() < until, "the script did not end within {} s and was stopped", j.timeout.as_secs_f64());
        Ok(())
    };
    // (a command that it waits for ends with it)
    let ends = || stop.load(Ordering::Acquire) || (c.cancelled)() || !app.doors.open(Door::Scripts) || Instant::now() >= until;
    let c = &Ctx { progress: c.progress, cancelled: &ends, actor: c.actor };
    let key = sys::unguessable::<16>().map(|b| format!("{b:02x}")).concat();
    let (ended, over) = std::thread::scope(|s| {
        // (what is printed is read whatever else goes on: nothing that prints waits for a command)
        let _last = said_on.map(|(from, to)| {
            let (printed, key) = (&printed, key.as_bytes());
            s.spawn(move || printed.read(from, key));
            Last { to, key }
        });
        let mut ended = serve(app, c, by, j, &key, Told::new(to), &rx, &mut out, &printed, &go_on);
        drop(rx);
        // it calls nothing any more and goes on: it has become another program (exec), which has the same time
        while matches!(ended, Ok(false)) && matches!(child.try_wait(), Ok(None)) {
            if let Err(e) = go_on() {
                ended = Err(e)
            }
            std::thread::sleep(Duration::from_millis(10))
        }
        let over = end(&mut child, &ended);
        (ended, over)
    });
    out.printed = printed.lines.into_inner().0;
    out.ms = t.elapsed().as_millis() as u64;
    let goes_on = over.is_none().then(|| if matches!(child.try_wait(), Ok(None)) { format!("it does not listen and goes on (process {})", child.id()) } else { format!("what it has started does not listen and goes on (process group {})", child.id()) });
    if over.is_none() {
        // it was asked once: once more, and it is ended
        stop.store(false, Ordering::Release);
        app.scripts.deaf.lock().push(n);
        std::thread::spawn(move || stays(child, &stop, listed));
    }
    match (ended, goes_on) {
        (Err(e), None) => out.error = format!("{e:#}"),
        (Err(e), Some(what)) => out.error = format!("{}, but {what}. Stop it once more to end it for good", format!("{e:#}").trim_end_matches(STOPPED)),
        // (a program of Python that ends with 0 has ended well, whatever way)
        (Ok(false), _) if over.as_deref() == Some("") && j.lang == Lang::Python => {}
        (Ok(false), _) if out.error.is_empty() => out.error = over.filter(|o| !o.is_empty()).map_or("the script ended without saying so".into(), |o| format!("the script ended: {o}")),
        _ => {}
    }
    Ok(out)
}
/// What a script prints, and what the programs print that it has started.
struct Printed<'a> {
    said: &'a (dyn Fn(&str) + Sync),
    /// The lines, and what they count for.
    lines: Mutex<(Vec<String>, usize)>,
}
/// Letters of one line that are kept.
const LETTERS: usize = 20_000;
impl Printed<'_> {
    fn line(&self, p: &str) {
        let mut l = self.lines.lock();
        // (a line takes its place, also without words)
        l.1 = l.1.saturating_add(p.len() + LINE);
        if l.1 < MOST {
            l.0.push(p.into());
            drop(l);
            (self.said)(p)
        } else if l.0.last().is_none_or(|x| x != "…") {
            l.0.push("…".into())
        }
    }
    /// The pipe, up to the line that Pounce itself says last (`Last`), or until nobody has it any more. What comes after that is read by nobody and holds up nobody.
    fn read(&self, mut from: std::io::PipeReader, key: &[u8]) {
        use std::io::Read;
        let mut b = vec![0u8; 64 << 10];
        // of the line that comes: its beginning, and in any case its last bytes
        let (mut l, most) = (Vec::<u8>::new(), 4 * LETTERS);
        let put = |l: &mut Vec<u8>, b: &[u8]| {
            l.extend_from_slice(b);
            // (what is written over what stood there before, as programs do that say how far they are)
            if let Some(i) = l[..l.len().saturating_sub(1)].iter().rposition(|b| *b == b'\r') {
                l.drain(..=i);
            }
            if l.len() > most + key.len() {
                l.drain(most..l.len() - key.len());
            }
        };
        let say = |l: &[u8]| {
            if self.lines.lock().1 >= MOST {
                return self.line("");
            }
            let l = l.strip_suffix(b"\r").unwrap_or(l);
            self.line(&String::from_utf8_lossy(&l[..l.len().min(most)]).chars().take(LETTERS).collect::<String>())
        };
        while let Ok(n @ 1..) = from.read(&mut b) {
            let mut rest = &b[..n];
            while let Some(i) = rest.iter().position(|b| *b == b'\n') {
                put(&mut l, &rest[..i]);
                rest = &rest[i + 1..];
                if let Some(text) = l.strip_suffix(key) {
                    if !text.is_empty() {
                        say(text)
                    }
                    std::thread::spawn(move || std::io::copy(&mut from, &mut std::io::sink()));
                    return;
                }
                say(&l);
                l.clear()
            }
            put(&mut l, rest)
        }
        if !l.is_empty() {
            say(&l)
        }
    }
}
/// The end of what is printed, said by Pounce when the script is over: what it has started may have the pipe for as long as it likes. (Known by the mark that nobody has but Pounce and its script.)
struct Last<'a> {
    to: std::io::PipeWriter,
    key: &'a [u8],
}
impl Drop for Last<'_> {
    fn drop(&mut self) {
        let _ = self.to.write_all(&[self.key, b"\n"].concat());
    }
}
/// What is said of one that took too long, and is not so of one that goes on.
const STOPPED: &str = " and was stopped";
/// What a script is told, line by line, from a thread of its own: one that does not read holds up nobody but itself.
struct Told {
    to: std::sync::mpsc::Sender<String>,
    done: std::sync::mpsc::Receiver<bool>,
}
impl Told {
    fn new(mut pipe: ChildStdin) -> Told {
        let (to, lines) = std::sync::mpsc::channel::<String>();
        let (tx, done) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for l in lines {
                let ok = pipe.write_all(l.as_bytes()).and_then(|()| pipe.flush()).is_ok();
                if tx.send(ok).is_err() || !ok {
                    return;
                }
            }
        });
        Told { to, done }
    }
    /// One line, until it was taken (true), or the script is gone (false), or `go_on` says no.
    fn put(&self, v: Value, go_on: &dyn Fn() -> Result<()>) -> Result<bool> {
        if self.to.send(format!("{v}\n")).is_err() {
            return Ok(false);
        }
        loop {
            match self.done.recv_timeout(Duration::from_millis(50)) {
                Ok(ok) => return Ok(ok),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(false),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => go_on()?,
            }
        }
    }
}
/// Ok(true): it said that it is done. `key`: the mark of what the script itself says; a line without it is something that was printed.
#[allow(clippy::too_many_arguments)]
fn serve(app: &App, c: &Ctx, by: &str, j: &Job, key: &str, to: Told, rx: &std::sync::mpsc::Receiver<Result<String, ()>>, out: &mut Ran, printed: &Printed, go_on: &dyn Fn() -> Result<()>) -> Result<bool> {
    if !to.put(json!({"code": j.code, "args": j.args, "name": j.name, "key": key}), go_on)? {
        return Ok(false);
    }
    loop {
        go_on()?;
        let l = match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(l)) => l,
            Ok(Err(())) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(false),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
        };
        let Some(v) = serde_json::from_str::<Value>(&l).ok().filter(|v| v["key"] == key) else {
            // (the script itself said it, and it cannot be read: whoever waits for an answer has one. Its mark is shown to nobody)
            if l.contains(key) {
                if !to.put(json!({"error": "Pounce cannot read this call: it is no JSON, or longer than 16 MB", "unread": true, "n": null}), go_on)? {
                    return Ok(false);
                }
                continue;
            }
            printed.line(&l.trim_end_matches(['\r', '\n']).chars().take(LETTERS).collect::<String>());
            continue;
        };
        if let Some(p) = v["print"].as_str() {
            printed.line(p);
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
                Ok(o) => json!({"ok": o.json, "n": v["n"]}),
                Err(e) => json!({"error": format!("{e:#}"), "n": v["n"]}),
            };
            if !to.put(a, go_on)? {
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
/// What a line that is printed counts for, besides its letters.
const LINE: usize = 64;
/// How long one that was asked to end has for it.
const LISTENS: Duration = Duration::from_secs(3);
fn signal(pid: u32, which: &str) {
    let _ = Command::new("/bin/kill").args([which, &format!("-{pid}")]).stderr(Stdio::null()).stdout(Stdio::null()).status();
}
/// Its process: one that has said that it is done ends by itself; one that is to end (it was stopped, its time is over) is asked to, with all that it has started. How it ended; None:
/// it, or something that it has started, does not listen and goes on.
fn end(c: &mut Child, ended: &Result<bool>) -> Option<String> {
    let words = |s: std::process::ExitStatus| {
        use std::os::unix::process::ExitStatusExt;
        match (s.code(), s.signal()) {
            (Some(0), _) => String::new(),
            (Some(n), _) => format!("code {n}"),
            (_, Some(n)) => format!("signal {n}"),
            _ => String::new(),
        }
    };
    let over = |c: &mut Child| match c.try_wait() {
        Ok(Some(s)) => Some(words(s)),
        Err(_) => Some(String::new()),
        Ok(None) => None,
    };
    let rest = || std::thread::sleep(Duration::from_millis(10));
    if ended.is_ok() {
        let give = Instant::now() + Duration::from_secs(2);
        while Instant::now() < give {
            if let Some(w) = over(c) {
                return Some(w);
            }
            rest()
        }
    } else {
        // (one that waits for what Pounce says has a moment to end in order. It is not looked at meanwhile: as long as nobody has, its number is its own, and that of its group)
        std::thread::sleep(Duration::from_millis(100))
    }
    signal(c.id(), "-TERM");
    let asked = Instant::now();
    while asked.elapsed() < LISTENS {
        if let Some(w) = over(c)
            && !sys::group_alive(c.id())
        {
            return Some(w);
        }
        rest()
    }
    None
}
/// One that was asked to end and goes on, or has left something that does: it stays in the list until that is over. Whoever stops it once more has seen that it does not listen, and ends it for good.
fn stays(mut c: Child, stop: &AtomicBool, listed: Listed) {
    logw!("scripts", "a script was asked to end and goes on (process {})", c.id());
    while matches!(c.try_wait(), Ok(None)) || sys::group_alive(c.id()) {
        if stop.swap(false, Ordering::AcqRel) {
            signal(c.id(), "-KILL")
        }
        std::thread::sleep(Duration::from_millis(50))
    }
    listed.app.scripts.deaf.lock().retain(|n| *n != listed.n)
}
const MEMORY: u64 = 2 << 30;
/// The other side of JavaScript: this process runs one script and ends (`pounce js-host`).
pub fn js_host() -> Result<()> {
    let mut first = String::new();
    std::io::stdin().lock().read_line(&mut first)?;
    let v: Value = serde_json::from_str(&first)?;
    let key = v["key"].clone();
    let send = move |mut v: Value| {
        v["key"] = key.clone();
        let mut o = std::io::stdout().lock();
        let _ = writeln!(o, "{v}").and_then(|_| o.flush());
    };
    let (send, watch) = (&send, send.clone());
    let mut host = |q: &str| -> Result<String, String> {
        let v: Value = serde_json::from_str(q).ok().filter(Value::is_object).ok_or("this is no call")?;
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
    // it has no more of the Mac's memory than a script needs: this process is the script's alone, and ends with it; and with Pounce, which has started it
    let (me, parent) = (std::process::id() as i32, sys::process_parent(std::process::id() as i32));
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(50));
            if sys::process_parent(me) != parent {
                std::process::exit(0)
            }
            if sys::process_use(std::process::id() as i32).is_some_and(|u| u.memory > MEMORY) {
                watch(json!({"error": format!("the script used more than {} GB of memory and was stopped", MEMORY >> 30)}));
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
/// What was found good of this text, whatever it was given.
fn unreview(lang: Lang, code: &str) -> Result<()> {
    let mut all = all_reviewed();
    let n = all.len();
    let its = hash(lang, code);
    all.retain(|h| h.split(RUN).next() != Some(&*its));
    if all.len() == n { Ok(()) } else { keep_reviewed(all) }
}
/// Examples that come with Pounce.
pub const EXAMPLES: [(&str, Lang, &str); 4] = [
    ("markers_to_text", Lang::Python, include_str!("examples/markers_to_text.py")),
    ("rename_by_camera", Lang::Python, include_str!("examples/rename_by_camera.py")),
    ("level_dialogue", Lang::JavaScript, include_str!("examples/level_dialogue.js")),
    ("queue_versions", Lang::JavaScript, include_str!("examples/queue_versions.js")),
];
