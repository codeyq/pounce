//! What Pounce may tell about itself when somebody asks why it failed: its own words and numbers, never those of the person.
//!
//! The log (`logi!`, `logw!`, `loge!`) holds file names and messages of the system; it stays on this Mac. Beside it the same lines are written
//! with what varies left out: the text that stands in the source, and of the values only numbers and words that Pounce declared (`allow`). What
//! is in `diagnostics.log` and in the reports of faults was made that way, so it can go into a diagnostics bundle as it is.
use crate::sys;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, RwLock};

const MASK: &str = "…";
const MAX_LOG: u64 = 1 << 20;
const MAX_REPORTS: usize = 20;
const MAX_FRAMES: usize = 64;

/// ~/Library/Logs/Pounce; a sandbox has its own.
pub fn log_dir() -> PathBuf {
    crate::set_home().map_or_else(|| crate::home_dir().join("Library/Logs/Pounce"), |h| h.join("logs"))
}
/// Where the reports of faults are kept.
pub fn report_dir() -> PathBuf {
    crate::own_home().map_or_else(log_dir, |h| h.join("logs")).join("faults")
}
/// Where the system keeps its crash reports.
pub fn system_report_dir() -> PathBuf {
    crate::sandbox().unwrap_or_else(|| crate::home_dir().join("Library/Logs")).join("DiagnosticReports")
}

// ------------------------------------------------------------------ what may be said
fn words() -> &'static RwLock<HashSet<&'static str>> {
    static WORDS: OnceLock<RwLock<HashSet<&'static str>>> = OnceLock::new();
    WORDS.get_or_init(|| RwLock::new(["true", "false", "none", "None", "Some", "ok"].into_iter().collect()))
}
/// Words of the program that may stand as values in diagnostics: names of commands, codecs, effects. Nothing that a person wrote.
pub fn allow(w: impl IntoIterator<Item = &'static str>) {
    words().write().unwrap_or_else(|e| e.into_inner()).extend(w);
}
/// A number, with a unit perhaps, a size, a rate, a duration.
pub fn number(s: &str) -> bool {
    let digits = s.bytes().filter(u8::is_ascii_digit).count();
    if digits == 0 || digits > 9 || s.len() > 20 {
        return false;
    }
    let body = s.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
    let unit = &s[body.len()..];
    let hex = s.strip_prefix("0x").is_some_and(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
    // one number, or several of a duration or a rate; no address of a network
    let one =
        |b: &str| !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit() || c == b'.') && b.matches('.').count() <= 1 && !b.starts_with('.');
    let plain = |b: &str| b.trim_start_matches(['+', '-']).split([':', '/']).all(one);
    let size = body.split_once('x').is_some_and(|(a, b)| plain(a) && plain(b));
    const UNITS: [&str; 14] = ["", "%", "ms", "s", "us", "fps", "Hz", "kHz", "x", "B", "KB", "MB", "GB", "bit"];
    hex || UNITS.contains(&unit) && (plain(body) || size)
}
fn word(s: &str) -> bool {
    let t = s.trim_matches(|c: char| ",;()[]".contains(c));
    t.is_empty() || number(t) || words().read().unwrap_or_else(|e| e.into_inner()).contains(t)
}
/// A value of a message as it may be told: itself when every word of it may, else the codes that the system gave.
fn keep(arg: &str) -> String {
    if arg.len() <= 120 && arg.split_whitespace().all(word) {
        return arg.to_string();
    }
    let mut codes: Vec<&str> = vec![];
    for at in ["os error ", "OSStatus ", "error ", "status "] {
        for (i, _) in arg.match_indices(at) {
            let t = &arg[i + at.len()..];
            let n = t.strip_prefix('-').unwrap_or(t).bytes().take_while(u8::is_ascii_digit).count();
            if (1..=6).contains(&n) {
                let all = &arg[i + at.len()..i + at.len() + n + t.starts_with('-') as usize];
                if !codes.contains(&all) {
                    codes.push(all)
                }
            }
        }
    }
    match codes.is_empty() {
        true => MASK.into(),
        false => format!("{MASK} (error {})", codes.join(", ")),
    }
}
/// The pieces of a format string between what is filled in.
fn pieces(template: &str) -> Vec<String> {
    let (mut out, mut cur) = (vec![], String::new());
    let mut c = template.chars().peekable();
    while let Some(x) = c.next() {
        match x {
            '{' if c.peek() == Some(&'{') => cur.push(c.next().unwrap_or('{')),
            '}' if c.peek() == Some(&'}') => cur.push(c.next().unwrap_or('}')),
            '{' => {
                while c.next().is_some_and(|x| x != '}') {}
                out.push(std::mem::take(&mut cur));
            }
            x => cur.push(x),
        }
    }
    out.push(cur);
    out
}
/// A message with what varies left out. Made of the template's own pieces and of values that may be told: a value that cannot be found again in
/// the message is left out, never guessed.
pub fn mask(template: &str, message: &str) -> String {
    let p = pieces(template);
    let mut out = p[0].clone();
    let mut rest = message.strip_prefix(p[0].as_str());
    for (i, piece) in p.iter().enumerate().skip(1) {
        let last = i + 1 == p.len();
        let end = match rest {
            Some(r) if last => r.len().checked_sub(piece.len()).filter(|_| r.ends_with(piece.as_str())),
            // two values without anything between them: which is which is not known
            Some(_) if piece.is_empty() => None,
            Some(r) => r.find(piece.as_str()),
            None => None,
        };
        match (rest, end) {
            (Some(r), Some(e)) => {
                out += &keep(&r[..e]);
                rest = Some(&r[e + piece.len()..]);
            }
            _ => {
                out += MASK;
                rest = None;
            }
        }
        out += piece;
    }
    out.replace(['\n', '\r'], " ")
}
fn tag_ok(t: &str) -> bool {
    !t.is_empty() && t.len() <= 24 && t.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
}
/// A line of the log as it may be told (`log_line`).
pub(crate) fn note(level: i32, when: &str, tag: &str, template: &str, message: &str) {
    if level < 1 {
        return;
    }
    use std::io::Write as _;
    static FILE: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();
    let f = FILE.get_or_init(|| {
        let dir = log_dir();
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join(NAME);
        if std::fs::metadata(&p).is_ok_and(|m| m.len() > MAX_LOG) {
            let _ = std::fs::rename(&p, dir.join(OLD));
        }
        Mutex::new(std::fs::OpenOptions::new().create(true).append(true).open(p).ok())
    });
    let names = ["DBG", "INF", "WRN", "ERR"];
    let tag = if tag_ok(tag) { tag } else { MASK };
    let line = format!("{when} {} [{tag}] {}\n", names[level.clamp(0, 3) as usize], mask(template, message));
    if let Ok(mut g) = f.lock()
        && let Some(f) = g.as_mut()
    {
        let _ = f.write_all(line.as_bytes());
    }
}
const NAME: &str = "diagnostics.log";
const OLD: &str = "diagnostics.log.1";
/// The last lines that may be told, oldest first.
pub fn recent(n: usize) -> Vec<String> {
    let read = |f: &str| std::fs::read_to_string(log_dir().join(f)).unwrap_or_default();
    let mut v: Vec<String> = read(OLD).lines().chain(read(NAME).lines()).filter(|l| line_ok(l)).map(str::to_string).collect();
    v.drain(..v.len().saturating_sub(n));
    v
}
/// "2026-11-26 08:30:00.123 WRN [files] …": nothing else comes out of the file, whoever wrote it.
pub fn line_ok(l: &str) -> bool {
    let b = l.as_bytes();
    let shape = b"dddd-dd-dd dd:dd:dd.ddd ";
    let time = b.len() > shape.len() && shape.iter().zip(b).all(|(s, c)| if *s == b'd' { c.is_ascii_digit() } else { s == c });
    let Some(rest) = time.then(|| &l[shape.len()..]) else { return false };
    let Some((level, rest)) = rest.split_once(" [") else { return false };
    let Some((tag, text)) = rest.split_once("] ") else { return false };
    ["INF", "WRN", "ERR"].contains(&level)
        && (tag == MASK || tag_ok(tag))
        && text.len() < 2000
        && !["/Users/", "/Volumes/", "/private/", "/var/", "/home/", "~/"].iter().any(|p| text.contains(p))
}

// ------------------------------------------------------------------ faults
/// A fault of Pounce itself: where it was, not what it was working on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fault {
    /// Name of its file.
    pub id: String,
    pub when: String,
    pub version: String,
    pub thread: String,
    pub what: String,
    pub at: String,
    pub frames: Vec<String>,
}
/// A place in the source: of Pounce, of a library it is made from, of Rust. Not where somebody keeps it.
pub fn source(path: &str) -> Option<String> {
    let ok = |s: &str| {
        (!s.is_empty() && s.len() <= 120 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-:".contains(&b))).then(|| s.to_string())
    };
    if let Some(i) = path.rfind("/registry/src/") {
        // the folder after it is an index of the registry
        return ok(path[i + 14..].split_once('/')?.1);
    }
    if let Some(r) = path.strip_prefix("/rustc/") {
        return ok(&format!("rust/{}", r.split_once('/')?.1));
    }
    if let Some(i) = path.rfind("/lib/rustlib/src/rust/") {
        return ok(&format!("rust/{}", &path[i + 22..]));
    }
    match path.rfind("crates/") {
        Some(i) if i == 0 || path[..i].ends_with('/') => ok(&path[i..]),
        _ => None,
    }
}
/// A name in the program. Types and functions have no paths of a disk in them.
pub fn symbol(s: &str) -> Option<String> {
    let s = s.trim();
    let ok = !s.is_empty()
        && s.len() <= 400
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_:<>,&*()[] {}#$.';+=-@".contains(&b))
        && !s.contains("..");
    ok.then(|| s.to_string())
}
/// What a panic says when it is not a text of the source: the shapes that Rust has, with their numbers.
const SAID: &[&str] = &[
    "index out of bounds: the len is {} but the index is {}",
    "range end index {} out of range for slice of length {}",
    "range start index {} out of range for slice of length {}",
    "slice index starts at {} but ends at {}",
    "source slice length ({}) does not match destination slice length ({})",
    "byte index {} is out of bounds of {}",
    "byte index {} is not a char boundary; {}",
    "called `Result::unwrap()` on an `Err` value: {}",
    "assertion `left == right` failed{}",
    "assertion `left != right` failed{}",
    "internal error: entered unreachable code{}",
    "not implemented{}",
];
fn said(message: &str, literal: bool) -> String {
    if literal {
        return message.replace('\n', " ");
    }
    // of two shapes that fit, the one that says more
    let fits = SAID.iter().filter(|t| message.starts_with(pieces(t)[0].as_str())).max_by_key(|t| pieces(t)[0].len());
    fits.map_or_else(|| keep(message), |t| mask(t, message))
}
pub(crate) fn thread_ok(t: &str) -> String {
    let own = t == "main" || t.starts_with("pounce") && tag_ok(t);
    if own { t.into() } else { MASK.into() }
}
impl Fault {
    pub fn text(&self) -> String {
        let mut o = format!("pounce {}\nwhen {}\nthread {}\nwhat {}\nat {}\n", self.version, self.when, self.thread, self.what, self.at);
        self.frames.iter().for_each(|f| _ = writeln!(o, "frame {f}"));
        o
    }
    /// Reads one, checking again what may be told.
    pub fn parse(id: &str, text: &str) -> Option<Fault> {
        let mut f = Fault { id: id.into(), ..Default::default() };
        for l in text.lines() {
            let (k, v) = l.split_once(' ').unwrap_or((l, ""));
            match k {
                "pounce" => {
                    f.version = if v.bytes().all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b)) { v.into() } else { String::new() }
                }
                "when" => {
                    f.when =
                        if v.len() == 19 && v.bytes().all(|b| b.is_ascii_digit() || b"-: ".contains(&b)) { v.into() } else { String::new() }
                }
                "thread" => f.thread = thread_ok(v),
                "what" if !v.contains("/Users/") && v.len() < 1000 => f.what = v.into(),
                "at" => f.at = place(v).unwrap_or_default(),
                "frame" if f.frames.len() < MAX_FRAMES => f.frames.extend(frame(v)),
                _ => {}
            }
        }
        (!f.when.is_empty()).then_some(f)
    }
}
/// "crates/x/src/y.rs:12"
fn place(s: &str) -> Option<String> {
    source(s).filter(|_| s.rsplit_once(':').is_some_and(|x| x.1.parse::<u32>().is_ok()))
}
/// "symbol @ place", or either of them.
fn frame(s: &str) -> Option<String> {
    let (a, b) = s.split_once(" @ ").map_or((s, None), |(a, b)| (a, place(b)));
    let a = symbol(a)?;
    Some(b.map_or(a.clone(), |b| format!("{a} @ {b}")))
}
/// The frames of a backtrace, from where the fault was.
fn frames(backtrace: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for l in backtrace.lines() {
        let t = l.trim_start();
        if let Some(at) = t.strip_prefix("at ") {
            let (path, line) = at.rsplit_once(':').map_or((at, ""), |(p, _col)| p.rsplit_once(':').unwrap_or((p, "")));
            if let (Some(f), Some(p)) = (out.last_mut(), source(path).filter(|_| line.parse::<u32>().is_ok()))
                && !f.contains(" @ ")
            {
                *f += &format!(" @ {p}:{line}");
            }
        } else if let Some((n, name)) = t.split_once(": ").filter(|x| x.0.parse::<u32>().is_ok()) {
            let _ = n;
            out.push(symbol(name).unwrap_or_else(|| MASK.into()));
        }
    }
    // what panics is not where the fault is
    let first = out
        .iter()
        .rposition(|f| f.contains("rust_begin_unwind") || f.contains("panicking::panic_fmt") || f.contains("panic_hook"))
        .map_or(0, |i| i + 1);
    out.drain(..first);
    out.truncate(MAX_FRAMES);
    out
}
/// From now on every fault leaves a report in `report_dir` (also one that is caught and only ends what was being done).
pub fn install(version: &'static str) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            record(version, info);
            before(info);
        }));
    });
}
fn record(version: &str, info: &std::panic::PanicHookInfo) {
    // a fault while one is being recorded ends here
    thread_local!(static BUSY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    if BUSY.replace(true) {
        return;
    }
    let p = info.payload();
    let (message, literal) = match p.downcast_ref::<&'static str>() {
        Some(s) => (*s, true),
        None => (p.downcast_ref::<String>().map_or("", String::as_str), false),
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let f = Fault {
        id: String::new(),
        when: sys::local_time(now.as_secs() as i64),
        version: version.into(),
        thread: thread_ok(std::thread::current().name().unwrap_or("")),
        what: said(message, literal),
        at: info.location().and_then(|l| source(l.file()).map(|s| format!("{s}:{}", l.line()))).unwrap_or_default(),
        frames: frames(&std::backtrace::Backtrace::force_capture().to_string()),
    };
    let dir = report_dir();
    let _ = std::fs::create_dir_all(&dir);
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 1000;
    let _ = std::fs::write(dir.join(format!("{}-{:03}-{n:03}.fault", now.as_secs(), now.subsec_millis())), f.text());
    let mut all = names(&dir);
    while all.len() > MAX_REPORTS {
        let _ = std::fs::remove_file(dir.join(all.remove(0)));
    }
    BUSY.set(false);
}
fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".fault"))
        .collect();
    v.sort();
    v
}
/// The reports there are, newest first.
pub fn faults() -> Vec<Fault> {
    let dir = report_dir();
    names(&dir)
        .iter()
        .rev()
        .filter_map(|n| Fault::parse(n.trim_end_matches(".fault"), &std::fs::read_to_string(dir.join(n)).ok()?))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_programs_own_words_are_told() {
        allow(["place", "hevc"]);
        for (t, m, want) in [
            (
                "cannot save {}: {reason}",
                "cannot save /Users/anna/Hochzeit.pounce: Permission denied (os error 13)",
                "cannot save …: … (error 13)",
            ),
            ("{tool}: {e}", "place: no clip 'Anna' at 00:00:01:02", "place: …"),
            ("{} steps of earlier sessions", "12 steps of earlier sessions", "12 steps of earlier sessions"),
            ("{}x{} at {}", "3840x2160 at 59.94fps", "3840x2160 at 59.94fps"),
            ("codec {c:?} in {:.1} ms", "codec hevc in 3.5 ms", "codec hevc in 3.5 ms"),
            ("{a}{b} done", "anna7 done", "…… done"),
            ("{{x}} {n}", "{x} 5", "{x} 5"),
            ("plain", "plain", "plain"),
            ("{}", "IMG_20260903.MOV", "…"),
            ("VideoToolbox: {}", "VideoToolbox: OSStatus -12909 for Anna", "VideoToolbox: … (error -12909)"),
            ("two\nlines {}", "two\nlines 3", "two lines 3"),
            // a message that is not of its template
            ("saved {}", "Anna's", "saved …"),
        ] {
            assert_eq!(mask(t, m), want);
        }
        for n in ["1", "-3.5", "60000/1001", "00:00:01.250", "3840x2160", "12ms", "0xdeadbeef", "95%", "23.976"] {
            assert!(number(n), "{n}");
        }
        for n in ["", "x", "13800138000", "IMG_1234", "Anna2", "10.0.0.1x", "1234567890", "a1", "-", "12 Anna"] {
            assert!(!number(n), "{n}");
        }
    }
    #[test]
    fn whatever_the_values_are_they_do_not_come_out() {
        // templates of the program with values that a person made
        let secrets = [
            "Anna Müller",
            "/Users/anna/Movies/Hochzeit/DSC_0001.MOV",
            "Familie 2026",
            "anna@example.org",
            "{}",
            "a: b: c",
            "…",
            "os error x",
            "13 rue de la Paix",
        ];
        for t in ["{}: {}", "cannot open {}", "{a} of {b} at {c}", "x{}y{}z", "{}", "job {}: {:#} ({})", "{}{}"] {
            for a in secrets {
                for b in secrets {
                    let mut m = String::new();
                    for (i, p) in pieces(t).iter().enumerate() {
                        if i > 0 {
                            m += if i % 2 == 1 { a } else { b };
                        }
                        m += p;
                    }
                    let out = mask(t, &m);
                    for s in ["Anna", "Müller", "anna", "Hochzeit", "DSC", "Familie", "example", "Paix", "Users"] {
                        assert!(!out.contains(s), "{t} with {a} and {b}: {out}");
                    }
                }
            }
        }
    }
    #[test]
    fn places_of_the_source_not_of_a_disk() {
        for (p, want) in [
            ("crates/views/src/files.rs", Some("crates/views/src/files.rs")),
            ("/Users/anna/Repos/pounce/crates/base/src/lib.rs", Some("crates/base/src/lib.rs")),
            (
                "/Users/anna/.cargo/registry/src/index.crates.io-1949cf8c/parking_lot-0.12.3/src/mutex.rs",
                Some("parking_lot-0.12.3/src/mutex.rs"),
            ),
            ("/rustc/8d4c8e1/library/core/src/panicking.rs", Some("rust/library/core/src/panicking.rs")),
            ("/Users/anna/Documents/x.rs", None),
            ("/Users/anna/crates x/y.rs", None),
            ("", None),
        ] {
            assert_eq!(source(p).as_deref(), want, "{p}");
        }
        assert!(symbol("pn_views::files::run::{{closure}}").is_some() && symbol("/Users/anna/x").is_none() && symbol("").is_none());
    }
    #[test]
    fn lines_of_the_file_are_checked_again() {
        assert!(line_ok("2026-11-26 08:30:00.123 WRN [files] cannot save …"));
        for l in [
            "",
            "hello",
            "2026-11-26 08:30:00.123 DBG [files] x",
            "2026-11-26 08:30:00.123 WRN [Anna] x",
            "2026-11-26 08:30:00.123 WRN [files] /Users/anna/x",
            "2026-11-26 08:30:00 WRN [files] x",
        ] {
            assert!(!line_ok(l), "{l}");
        }
    }
    #[test]
    fn a_fault_leaves_a_report_without_what_it_worked_on() {
        let home = crate::Home::new();
        install("0.0.test");
        let secret = String::from("Anna");
        let r = std::thread::scope(|_| std::panic::catch_unwind(|| panic!("cannot place {secret} on /Users/anna")));
        assert!(r.is_err());
        let r = std::panic::catch_unwind(|| {
            let v: Vec<u8> = vec![];
            std::hint::black_box(v)[std::hint::black_box(5)]
        });
        assert!(r.is_err());
        let r = std::panic::catch_unwind(|| panic!("a text of the source"));
        assert!(r.is_err());
        let f = faults();
        assert_eq!(f.len(), 3, "{f:?}");
        let said: Vec<&str> = f.iter().rev().map(|f| f.what.as_str()).collect();
        assert_eq!(said, ["…", "index out of bounds: the len is 0 but the index is 5", "a text of the source"]);
        for x in &f {
            assert!(x.at.starts_with("crates/base/src/diag.rs:") && x.version == "0.0.test" && !x.when.is_empty(), "{x:?}");
            assert!(x.frames.iter().any(|f| f.contains("pn_base::diag")), "{x:?}");
            let t = x.text();
            assert!(!t.contains("Anna") && !t.contains("anna") && !t.contains("/Users"), "{t}");
            // read again it is the same, and what somebody puts in is left out
            assert_eq!(Fault::parse(&x.id, &t).as_ref(), Some(x));
            let bad = format!("{t}frame /Users/anna/x\nat /Users/anna/x:3\nthread Anna\nname Anna\n");
            let y = Fault::parse(&x.id, &bad).unwrap();
            assert!(!y.text().contains("anna") && !y.text().contains("Anna"), "{}", y.text());
        }
        // the newest ones stay
        for _ in 0..30 {
            let _ = std::panic::catch_unwind(|| panic!("again"));
        }
        assert!(faults().len() <= MAX_REPORTS && faults()[0].what == "again");
        assert!(report_dir().starts_with(home.path()));
    }
}
