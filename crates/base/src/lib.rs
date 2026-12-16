//! Pounce base: exact time, frame rates, timecode, logging, perf stats, files. Safe Rust except `sys`.
#![deny(unsafe_code)]

pub mod bounded;
pub mod cache;
pub mod diag;
pub mod fader;
pub mod fault;
pub mod ground;
pub mod life;
pub mod numbered;
pub mod output;
pub mod pace;
pub mod perf;
pub mod person;
pub mod plain;
pub mod skips;
pub mod sys;
pub mod time;
pub mod zip;

pub use anyhow::{Context, Error as AnyError, Result, anyhow, bail, ensure};
pub use cache::{cache_dir, set_cache_dir};
pub use output::{Output, Seen, Taken, write_output, write_own, write_own_together};
pub use time::*;

/// Unique inside a project, 0 = none.
pub type Id = u64;

// ------------------------------------------------------------------ geometry
#[derive(Copy, Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}
pub const fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}
impl Vec2 {
    pub fn len(self) -> f32 {
        self.x.hypot(self.y)
    }
    pub fn dist(self, o: Vec2) -> f32 {
        (self - o).len()
    }
}
impl std::ops::Add for Vec2 {
    type Output = Vec2;
    fn add(self, o: Vec2) -> Vec2 {
        vec2(self.x + o.x, self.y + o.y)
    }
}
impl std::ops::Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, o: Vec2) -> Vec2 {
        vec2(self.x - o.x, self.y - o.y)
    }
}
impl std::ops::Mul<f32> for Vec2 {
    type Output = Vec2;
    fn mul(self, s: f32) -> Vec2 {
        vec2(self.x * s, self.y * s)
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}
impl Rect {
    pub fn r(&self) -> f32 {
        self.x + self.w
    }
    pub fn b(&self) -> f32 {
        self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w * 0.5
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h * 0.5
    }
    pub fn center(&self) -> Vec2 {
        vec2(self.cx(), self.cy())
    }
    pub fn contains(&self, p: Vec2) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.r() && p.y < self.b()
    }
    pub fn inset(&self, d: f32) -> Rect {
        self.inset2(d, d)
    }
    pub fn inset2(&self, dx: f32, dy: f32) -> Rect {
        rect(self.x + dx, self.y + dy, (self.w - 2.0 * dx).max(0.0), (self.h - 2.0 * dy).max(0.0))
    }
    pub fn offset(&self, dx: f32, dy: f32) -> Rect {
        rect(self.x + dx, self.y + dy, self.w, self.h)
    }
    pub fn intersect(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        rect(x, y, (self.r().min(o.r()) - x).max(0.0), (self.b().min(o.b()) - y).max(0.0))
    }
    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.r() && o.x < self.r() && self.y < o.b() && o.y < self.b()
    }
    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }
    /// Layout cutters: remove a strip from self and return it.
    pub fn cut_l(&mut self, d: f32) -> Rect {
        let d = d.clamp(0.0, self.w);
        let o = rect(self.x, self.y, d, self.h);
        self.x += d;
        self.w -= d;
        o
    }
    pub fn cut_r(&mut self, d: f32) -> Rect {
        let d = d.clamp(0.0, self.w);
        self.w -= d;
        rect(self.x + self.w, self.y, d, self.h)
    }
    pub fn cut_t(&mut self, d: f32) -> Rect {
        let d = d.clamp(0.0, self.h);
        let o = rect(self.x, self.y, self.w, d);
        self.y += d;
        self.h -= d;
        o
    }
    pub fn cut_b(&mut self, d: f32) -> Rect {
        let d = d.clamp(0.0, self.h);
        self.h -= d;
        rect(self.x, self.y + self.h, self.w, d)
    }
}
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

// ------------------------------------------------------------------ hashing
/// Content id of a file that survives renames and moves: its size, its first and its last 64 KB. `read(at, n)`: up to n bytes.
pub fn content_id(len: u64, read: impl Fn(u64, usize) -> Vec<u8>) -> u64 {
    let n = len.min(65536) as usize;
    hash64(&read(len - n as u64, n), hash64(&read(0, n), len))
}
/// Fast stable 64-bit content hash (same value on every run and platform).
pub fn hash64(data: &[u8], seed: u64) -> u64 {
    const S0: u64 = 0xa0761d6478bd642f;
    const S1: u64 = 0xe7037ed1a0b428db;
    const S2: u64 = 0x8ebc6af09c88c6e3;
    fn mix(a: u64, b: u64) -> u64 {
        let r = (a as u128) * (b as u128);
        (r as u64) ^ ((r >> 64) as u64)
    }
    fn r64(b: &[u8]) -> u64 {
        u64::from_le_bytes(b[..8].try_into().unwrap())
    }
    fn r32(b: &[u8]) -> u64 {
        u32::from_le_bytes(b[..4].try_into().unwrap()) as u64
    }
    let n = data.len();
    let mut seed = seed ^ mix(seed ^ S0, S1);
    let (a, b);
    if n <= 16 {
        if n >= 4 {
            let k = (n >> 3) << 2;
            a = (r32(data) << 32) | r32(&data[k..]);
            b = (r32(&data[n - 4..]) << 32) | r32(&data[n - 4 - k..]);
        } else if n > 0 {
            a = ((data[0] as u64) << 16) | ((data[n >> 1] as u64) << 8) | data[n - 1] as u64;
            b = 0;
        } else {
            a = 0;
            b = 0;
        }
    } else {
        let mut p = data;
        while p.len() > 32 {
            seed = mix(r64(p) ^ S1, r64(&p[8..]) ^ seed) ^ mix(r64(&p[16..]) ^ S2, r64(&p[24..]) ^ seed);
            p = &p[32..];
        }
        if p.len() > 16 {
            seed = mix(r64(p) ^ S1, r64(&p[8..]) ^ seed);
        }
        a = r64(&data[n - 16..]);
        b = r64(&data[n - 8..]);
    }
    mix(S1 ^ n as u64, mix(a ^ S1, b ^ seed))
}
/// std Hasher over hash64-style mixing, for deriving stable structure hashes.
#[derive(Default, Clone)]
pub struct StableHasher(u64);
impl std::hash::Hasher for StableHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, b: &[u8]) {
        self.0 = hash64(b, self.0)
    }
}

// ------------------------------------------------------------------ logging
static STDERR_LEVEL: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(2);
/// Minimum level echoed to stderr: 0 debug, 1 info, 2 warn, 3 error. Nothing in Pounce may ever print to stdout except the MCP stdio transport and CLI results.
pub fn log_stderr_level(l: i32) {
    STDERR_LEVEL.store(l, std::sync::atomic::Ordering::Relaxed)
}
pub fn log_write(level: i32, tag: &str, msg: std::fmt::Arguments) {
    log_line(level, tag, "{}", msg)
}
/// `template`: the format string that `msg` was made with; `diag` keeps what may be told of it.
pub fn log_line(level: i32, tag: &str, template: &'static str, msg: std::fmt::Arguments) {
    use std::io::Write;
    static FILE: std::sync::OnceLock<std::sync::Mutex<Option<std::fs::File>>> = std::sync::OnceLock::new();
    let names = ["DBG", "INF", "WRN", "ERR"];
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let when = format!("{}.{:03}", sys::local_time(now.as_secs() as i64), now.subsec_millis());
    let msg = msg.to_string();
    let line = format!("{when} {} [{tag}] {msg}\n", names[level.clamp(0, 3) as usize]);
    let f = FILE.get_or_init(|| {
        let dir = diag::log_dir();
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("pounce.log");
        if std::fs::metadata(&p).map(|m| m.len() > 16 << 20).unwrap_or(false) {
            let _ = std::fs::rename(&p, dir.join("pounce.log.1"));
        }
        std::sync::Mutex::new(std::fs::OpenOptions::new().create(true).append(true).open(p).ok())
    });
    if let Ok(mut g) = f.lock() {
        if let Some(f) = g.as_mut() {
            let _ = f.write_all(line.as_bytes());
        }
    }
    diag::note(level, &when, tag, template, &msg);
    if level >= STDERR_LEVEL.load(std::sync::atomic::Ordering::Relaxed) {
        let _ = std::io::stderr().write_all(line.as_bytes());
    }
}
#[macro_export]
macro_rules! logd {
    ($tag:expr, $f:literal $($a:tt)*) => { $crate::log_line(0, $tag, $f, format_args!($f $($a)*)) };
    ($tag:expr, $($a:tt)*) => { $crate::log_write(0, $tag, format_args!($($a)*)) };
}
#[macro_export]
macro_rules! logi {
    ($tag:expr, $f:literal $($a:tt)*) => { $crate::log_line(1, $tag, $f, format_args!($f $($a)*)) };
    ($tag:expr, $($a:tt)*) => { $crate::log_write(1, $tag, format_args!($($a)*)) };
}
#[macro_export]
macro_rules! logw {
    ($tag:expr, $f:literal $($a:tt)*) => { $crate::log_line(2, $tag, $f, format_args!($f $($a)*)) };
    ($tag:expr, $($a:tt)*) => { $crate::log_write(2, $tag, format_args!($($a)*)) };
}
#[macro_export]
macro_rules! loge {
    ($tag:expr, $f:literal $($a:tt)*) => { $crate::log_line(3, $tag, $f, format_args!($f $($a)*)) };
    ($tag:expr, $($a:tt)*) => { $crate::log_write(3, $tag, format_args!($($a)*)) };
}

// ------------------------------------------------------------------ paths & files
pub fn home_dir() -> std::path::PathBuf {
    std::env::var_os("HOME").map(Into::into).unwrap_or_else(|| "/tmp".into())
}
thread_local!(static HOME: std::cell::RefCell<Option<std::sync::Arc<std::path::Path>>> = const { std::cell::RefCell::new(None) });
/// The home that the calling thread has for itself (`Home`).
pub fn own_home() -> Option<std::sync::Arc<std::path::Path>> {
    HOME.with_borrow(|h| h.clone())
}
pub(crate) fn set_own_home(h: Option<std::sync::Arc<std::path::Path>>) {
    HOME.set(h)
}
/// POUNCE_HOME. None: the person's own folders, which a build or a test does not get (`person::check`).
pub fn set_home() -> Option<std::path::PathBuf> {
    let h = std::env::var_os("POUNCE_HOME").filter(|h| !h.is_empty()).map(Into::into);
    if h.is_none() {
        person::check()
    }
    h
}
/// The folder of a sandbox (tests, headless sessions): the calling thread's own, else POUNCE_HOME. None: the person's own folders.
pub fn sandbox() -> Option<std::path::PathBuf> {
    own_home().map(|h| h.to_path_buf()).or_else(set_home)
}
/// A home for the calling thread and for the threads that it starts (`sys::spawn`): settings, library, favourites and projects of tests that run
/// at the same time in one process stay apart. Caches are shared. The folder goes with it.
pub struct Home {
    at: std::sync::Arc<std::path::Path>,
    before: Option<std::sync::Arc<std::path::Path>>,
}
impl Home {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Home {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::var_os("POUNCE_HOME").filter(|h| !h.is_empty()).map_or_else(std::env::temp_dir, std::path::PathBuf::from);
        let at: std::sync::Arc<std::path::Path> = root.join("own").join(format!("{}-{n}", std::process::id())).into();
        let _ = std::fs::create_dir_all(&at);
        let before = own_home();
        set_own_home(Some(at.clone()));
        Home { at, before }
    }
    pub fn path(&self) -> &std::path::Path {
        &self.at
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        if own_home().is_some_and(|h| h == self.at) {
            set_own_home(self.before.take())
        }
        let _ = std::fs::remove_dir_all(&self.at);
    }
}
/// ~/Library/Application Support/Pounce (created). A sandbox overrides it.
pub fn support_dir() -> std::path::PathBuf {
    let d = support_path();
    let _ = std::fs::create_dir_all(&d);
    d
}
/// The same for whoever only looks whether something lies there: nothing is made.
pub fn support_path() -> std::path::PathBuf {
    sandbox().unwrap_or_else(|| home_dir().join("Library/Application Support/Pounce"))
}
/// A path with "~" for the home folder, as people read it; another folder whose name only begins like it stays as it is.
pub fn with_tilde(p: &str) -> String {
    tilde_for(&home_dir().to_string_lossy(), p)
}
/// A path that begins with "~" from the home folder on; any other as it is written (it may be one of another computer).
pub fn without_tilde(p: &str) -> String {
    if p == "~" || p.starts_with("~/") { abs_path(p).to_string_lossy().into_owned() } else { p.to_string() }
}
fn tilde_for(home: &str, p: &str) -> String {
    match p.strip_prefix(home) {
        Some(r) if home.len() > 1 && (r.is_empty() || r.starts_with('/')) => format!("~{r}"),
        _ => p.to_string(),
    }
}
/// A path that is there by its one name (`sys::full_path`): whatever is compared with a folder is compared by that.
pub fn real_path(p: &std::path::Path) -> Option<std::path::PathBuf> {
    sys::full_path(p).or_else(|| std::fs::canonicalize(p).ok())
}
/// Expands ~, makes absolute, normalizes . and .. without touching the filesystem.
pub fn abs_path(p: &str) -> std::path::PathBuf {
    let p = if p == "~" {
        home_dir()
    } else if let Some(r) = p.strip_prefix("~/") {
        home_dir().join(r)
    } else {
        std::path::PathBuf::from(p)
    };
    let p = if p.is_absolute() { p } else { std::env::current_dir().unwrap_or_default().join(p) };
    let mut o = std::path::PathBuf::from("/");
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                o.pop();
            }
            std::path::Component::Normal(s) => o.push(s),
            _ => {}
        }
    }
    o
}
/// Bytes that the name of a folder may have: what is made beside it and inside of it (lists, unfinished copies) is named after it.
pub const MAX_PART: usize = 180;
/// A name that becomes one part of a path: refused when it would lead anywhere else, or could not be seen. `what` it is the name of.
pub fn one_part(what: &str, name: &str) -> Result<()> {
    let shown = || name.chars().take(60).flat_map(char::escape_default).collect::<String>();
    let why = match name {
        n if n.trim().is_empty() => "it is empty".to_string(),
        "." | ".." => "it is the folder itself or the one above".into(),
        n if n.starts_with('/') || n.starts_with('~') => "it is a path of its own".into(),
        n if n.contains(['/', '\\', ':']) => "it has a separator (/ \\ :) in it".into(),
        n if n.starts_with('.') => "it begins with a dot, so it would be hidden".into(),
        n if n.chars().any(char::is_control) => "it has characters in it that cannot be seen".into(),
        n if n.len() > MAX_PART => format!("it has {} bytes, {MAX_PART} are possible", n.len()),
        _ => return Ok(()),
    };
    bail!("{what} '{}' is not the name of one folder or file: {why}. Nothing was done", shown())
}
/// The same made of any text: what cannot be in it is "_". `or` when nothing is left.
pub fn part_of(text: &str, or: &str) -> String {
    let t: String = text.trim().chars().map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':') { '_' } else { c }).collect();
    let mut t = t.trim_start_matches('.').trim().to_string();
    while t.len() > MAX_PART {
        t.pop();
    }
    if t.is_empty() { or.into() } else { t }
}
/// Temp file in the same directory + fsync + rename.
pub fn write_atomic(path: &std::path::Path, data: &[u8]) -> Result<()> {
    write_own(path, data, Taken::Replace).map(drop)
}
/// File name and extension helpers on &str paths.
pub fn file_name(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}
pub fn file_ext(p: &str) -> String {
    let n = file_name(p);
    match n.rfind('.') {
        Some(i) if i > 0 => n[i + 1..].to_ascii_lowercase(),
        _ => String::new(),
    }
}
pub fn file_stem(p: &str) -> &str {
    let n = file_name(p);
    match n.rfind('.') {
        Some(i) if i > 0 => &n[..i],
        _ => n,
    }
}

pub fn base64_encode(d: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(d.len().div_ceil(3) * 4);
    for c in d.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        o.push(A[(v >> 18) as usize] as char);
        o.push(A[(v >> 12 & 63) as usize] as char);
        o.push(if c.len() > 1 { A[(v >> 6 & 63) as usize] as char } else { '=' });
        o.push(if c.len() > 2 { A[(v & 63) as usize] as char } else { '=' });
    }
    o
}
pub fn base64_decode(s: &str) -> Result<Vec<u8>> {
    let (mut o, mut acc, mut bits, mut pad) = (Vec::with_capacity(s.len() * 3 / 4), 0u32, 0, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => {
                pad += 1;
                continue;
            }
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => bail!("invalid base64"),
        };
        ensure!(pad == 0, "invalid base64 padding");
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            o.push((acc >> bits) as u8);
        }
    }
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_home_folder_is_a_tilde() {
        let t = |p: &str| tilde_for("/Volumes/h", p);
        assert_eq!((t("/Volumes/h"), t("/Volumes/h/a/b.mov"), t("/Volumes/home/a"), t("/Volumes")), ("~".into(), "~/a/b.mov".into(), "/Volumes/home/a".into(), "/Volumes".into()));
        assert_eq!((tilde_for("", "/a"), tilde_for("/", "/a")), ("/a".into(), "/a".into()));
    }
    /// Two tests of one process have two homes, and so have the threads that they start; afterwards it is as before, and nothing is left.
    #[test]
    fn a_home_belongs_to_a_thread_and_to_those_it_starts() {
        let was = own_home();
        let h = Home::new();
        let at = h.path().to_path_buf();
        assert!(support_dir() == at && sandbox() == Some(at.clone()) && at.is_dir());
        let (tx, rx) = std::sync::mpsc::channel();
        let mine = tx.clone();
        sys::spawn("child", sys::Qos::Utility, move || mine.send(support_dir()).unwrap()).join().unwrap();
        assert_eq!(rx.recv().unwrap(), at);
        // somebody else
        std::thread::spawn(move || {
            let o = Home::new();
            tx.send(support_dir()).unwrap();
            assert_eq!(support_dir(), o.path());
        })
        .join()
        .unwrap();
        assert_ne!(rx.recv().unwrap(), at);
        // a second one in the same test, and back
        let second = Home::new();
        assert_ne!(support_dir(), at);
        drop(second);
        assert_eq!(support_dir(), at);
        drop(h);
        assert!(own_home() == was && !at.exists());
    }
    #[test]
    fn paths_and_b64() {
        assert_eq!(abs_path("/a/b/../c/./d").to_str().unwrap(), "/a/c/d");
        assert_eq!((file_ext("/x/A.B.MOV").as_str(), file_stem("/x/A.B.MOV")), ("mov", "A.B"));
        let d: Vec<u8> = (0..1000u32).map(|i| (i * 7) as u8).collect();
        for n in [0, 1, 2, 3, 1000] {
            assert_eq!(base64_decode(&base64_encode(&d[..n])).unwrap(), &d[..n]);
        }
        assert_ne!(hash64(b"abc", 0), hash64(b"abd", 0));
        for n in 0..100 {
            assert_eq!(hash64(&d[..n], 1), hash64(&d[..n], 1));
        }
    }
    #[test]
    fn rect_cut() {
        let mut r = rect(0., 0., 100., 50.);
        assert_eq!(r.cut_l(30.), rect(0., 0., 30., 50.));
        assert_eq!(r.cut_b(10.), rect(30., 40., 70., 10.));
        assert_eq!(r, rect(30., 0., 70., 40.));
    }
}
