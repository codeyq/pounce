//! The translation of macOS: languages that lie on this Mac, nothing is downloaded and nothing leaves it. What is not there is said, with what to do. The
//! interface of the system is Swift's alone and wants a main thread of its own (translate.swift, which build.rs makes where there is a Swift compiler that
//! knows it): it runs in a process of its own, `pounce translate-host`.
use pn_base::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// What this Mac has of a pair of languages.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Installed,
    /// macOS can, once its language is loaded in System Settings.
    NotInstalled,
    /// macOS does not translate this.
    Unsupported,
    /// This macOS, or this Pounce, has no translator.
    Unavailable,
    NoAnswer,
}
/// Instead of the system's (tests).
type Pretend = Box<dyn Fn(&str, &str, Option<&[String]>) -> std::result::Result<Vec<String>, Status> + Send>;
static PRETEND: Mutex<Option<Pretend>> = Mutex::new(None);
#[doc(hidden)]
pub fn pretend(f: Option<Pretend>) {
    *PRETEND.lock().unwrap_or_else(|e| e.into_inner()) = f
}
fn pretended(from: &str, to: &str, texts: Option<&[String]>) -> Option<std::result::Result<Vec<String>, Status>> {
    PRETEND.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|f| f(from, to, texts))
}
static HELPER: Mutex<Option<(PathBuf, Vec<String>)>> = Mutex::new(None);
/// The program that answers for the system (`host`).
pub fn set_helper(program: PathBuf, args: &[&str]) {
    *HELPER.lock().unwrap_or_else(|e| e.into_inner()) = Some((program, args.iter().map(|a| a.to_string()).collect()))
}
/// What that program does; it does not come back.
pub fn host() {
    system::host()
}
/// A language as the system names it.
fn named(l: &str) -> &str {
    match l {
        "zh" | "cmn" => "zh-Hans",
        x => x,
    }
}
/// The process that is asked; it goes with this.
struct Asked {
    child: Child,
    to: ChildStdin,
    from: std::sync::mpsc::Receiver<String>,
}
impl Drop for Asked {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Asked {
    fn start() -> Option<Asked> {
        if !system::THERE {
            return None;
        }
        let (program, args) = HELPER.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
        let mut child = Command::new(program).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let (to, out) = (child.stdin.take()?, child.stdout.take()?);
        let (tx, from) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("pounce.translate".into())
            .spawn(move || {
                for l in BufReader::new(out).lines().map_while(|l| l.ok()) {
                    if tx.send(l).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Asked { child, to, from })
    }
    fn ask(&mut self, q: &Value, longest: Duration, cancelled: &dyn Fn() -> bool) -> Option<Value> {
        writeln!(self.to, "{q}").ok()?;
        self.to.flush().ok()?;
        let t = Instant::now();
        while t.elapsed() < longest && !cancelled() {
            match self.from.recv_timeout(Duration::from_millis(50)) {
                Ok(l) => return serde_json::from_str(&l).ok(),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return None,
            }
        }
        None
    }
}
pub fn status(from: &str, to: &str) -> Status {
    match pretended(from, to, None) {
        Some(Ok(_)) => return Status::Installed,
        Some(Err(s)) => return s,
        None => {}
    }
    let Some(mut a) = Asked::start() else { return Status::Unavailable };
    match a.ask(&json!({"from": named(from), "to": named(to)}), Duration::from_secs(20), &|| false) {
        None => Status::NoAnswer,
        Some(v) => match v["status"].as_str() {
            Some("installed") => Status::Installed,
            Some("supported") => Status::NotInstalled,
            Some("unsupported") => Status::Unsupported,
            _ => Status::Unavailable,
        },
    }
}
/// Why a pair cannot be translated here, and what to do.
pub fn refusal(s: Status, from: &str, to: &str) -> Option<String> {
    Some(match s {
        Status::Installed => return None,
        Status::NotInstalled => format!("the translation from {from} to {to} is not installed. System Settings › General › Language & Region › Translation Languages loads it (Pounce downloads nothing by itself)"),
        Status::Unsupported => format!("macOS does not translate from {from} to {to}"),
        Status::Unavailable => "there is no translation here (it needs macOS 26 and the application)".into(),
        Status::NoAnswer => "the translation of macOS does not answer".into(),
    })
}
/// Texts of one language in another, as many as there were, in their order.
pub fn translate(from: &str, to: &str, texts: &[String], progress: &dyn Fn(f64), cancelled: &dyn Fn() -> bool) -> Result<Vec<String>> {
    if let Some(r) = pretended(from, to, Some(texts)) {
        return r.map_err(|s| anyhow!("{}", refusal(s, from, to).unwrap_or_default()));
    }
    let mut a = Asked::start().ok_or_else(|| anyhow!("{}", refusal(Status::Unavailable, from, to).unwrap_or_default()))?;
    let mut out = Vec::with_capacity(texts.len());
    for (n, some) in texts.chunks(40).enumerate() {
        progress((n * 40) as f64 / texts.len() as f64);
        let v = a.ask(&json!({"from": named(from), "to": named(to), "texts": some}), Duration::from_secs(120), cancelled);
        ensure!(!cancelled(), "cancelled; nothing was translated");
        let v = v.context("the translation of macOS does not answer")?;
        if let Some(e) = v["error"].as_str() {
            bail!("macOS does not translate this: {e}")
        }
        let v: Vec<String> = v["texts"].as_array().into_iter().flatten().map(|x| x.as_str().unwrap_or("").to_string()).collect();
        ensure!(v.len() == some.len(), "the translation of macOS gave {} texts for {}", v.len(), some.len());
        out.extend(v)
    }
    Ok(out)
}
#[cfg(pn_translate)]
mod system {
    pub const THERE: bool = true;
    unsafe extern "C" {
        fn pn_translate_host();
    }
    pub fn host() {
        // SAFETY: it takes nothing and gives nothing back
        unsafe { pn_translate_host() }
    }
}
#[cfg(not(pn_translate))]
mod system {
    pub const THERE: bool = false;
    pub fn host() {}
}
