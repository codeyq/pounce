//! What Pounce tells about itself when something went wrong: reports of faults and a bundle that the person reads and saves. Nothing is sent
//! anywhere. What may be in the bundle is listed (`ALLOWED`) and everything else is left out when it is made: no names, no words of a person, no
//! media, no paths of a disk (`ui-diagnostics`).
use crate::App;
use parking_lot::Mutex;
use pn_base::diag::{self, Fault};
use pn_base::*;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::sync::Arc;

/// What a value has to look like.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Kind {
    Flag,
    Number,
    /// One of these.
    One(&'static [&'static str]),
    /// "27.0.1", "0.1.0-beta"
    Version,
    /// "Mac16,5"
    Model,
    /// "Apple M4 Max": letters, digits, spaces.
    Chip,
    /// "2026-11-26 08:30:00"
    When,
    /// A setting: a switch, a number, or a word of its choices (which are checked where it is read).
    Setting,
    /// "EXC_BAD_ACCESS", "SIGSEGV"
    Code,
    /// "0x0000000000000001, 0x0000000000000000"
    Codes,
    /// "pounce.files"
    Thread,
    /// What a fault says: masked when it was recorded (`diag`).
    Said,
    /// "crates/views/src/files.rs:12"
    Place,
    /// A name in a program, with a place or an offset.
    Frame,
    /// A masked line of the log.
    Line,
}
use Kind::*;
const CODECS: &[&str] = &[
    "h264",
    "hevc",
    "prores",
    "prores_422",
    "prores_422_hq",
    "prores_422_lt",
    "prores_422_proxy",
    "prores_4444",
    "prores_4444_xq",
    "prores_raw",
    "prores_raw_hq",
    "cinemadng",
    "av1",
    "vp9",
    "mjpeg",
    "dnxhd",
    "dnxhr",
    "image",
    "nraw",
    "braw",
    "arriraw",
    "canon_raw",
    "xocn",
    "varicam_raw",
    "phantom_cine",
    "r3d",
    "mpeg2",
    "mpeg4",
    "aac",
    "pcm",
    "alac",
    "flac",
    "mp3",
    "opus",
    "ac3",
    "eac3",
    "usac",
    "vorbis",
    "other",
];
/// Everything that may be in a bundle. `*`: any one key that is a word of the program; `[]`: the elements of a list.
pub const ALLOWED: &[(&str, Kind)] = &[
    ("app.version", Version),
    ("app.build", One(&["debug", "release"])),
    ("app.arch", One(&["aarch64", "x86_64"])),
    ("app.window", Flag),
    ("app.uptime_s", Number),
    ("system.macos", Version),
    ("system.build", Version),
    ("system.model", Model),
    ("system.gpu", Chip),
    ("system.memory_bytes", Number),
    ("system.cores", Number),
    ("system.low_power", Flag),
    ("system.on_battery", Flag),
    ("system.thermal_pressure", Number),
    ("settings.*", Setting),
    ("project.timelines", Number),
    ("project.tracks", Number),
    ("project.clips", Number),
    ("project.effects", Number),
    ("project.nodes", Number),
    ("project.media", Number),
    ("project.offline", Number),
    ("project.jobs", Number),
    ("project.longest_s", Number),
    ("project.repairs", Number),
    ("project.codecs.*", Number),
    ("performance.resident_bytes", Number),
    ("performance.gpu_bytes", Number),
    ("performance.dropped", Number),
    ("performance.timings_ms.*.count", Number),
    ("performance.timings_ms.*.mean", Number),
    ("performance.timings_ms.*.p95", Number),
    ("performance.timings_ms.*.max", Number),
    ("reports[].kind", One(&["fault", "crash"])),
    ("reports[].when", When),
    ("reports[].version", Version),
    ("reports[].macos", Version),
    ("reports[].model", Model),
    ("reports[].thread", Thread),
    ("reports[].what", Said),
    ("reports[].at", Place),
    ("reports[].exception", Code),
    ("reports[].signal", Code),
    ("reports[].codes", Codes),
    ("reports[].termination", Code),
    ("reports[].frames[]", Frame),
    ("log[]", Line),
];
pub const SECTIONS: [&str; 7] = ["app", "system", "settings", "project", "performance", "reports", "log"];
const LINES: usize = 1000;
const REPORTS: usize = 20;

fn made_of(s: &str, max: usize, extra: &str) -> bool {
    !s.is_empty() && s.len() <= max && s.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
}
fn digit_first(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_digit())
}
impl Kind {
    pub fn fits(self, v: &Value) -> bool {
        match (self, v) {
            (Flag, Value::Bool(_)) | (Number, Value::Number(_)) | (Setting, Value::Bool(_) | Value::Number(_)) => true,
            (_, Value::String(s)) => match self {
                One(l) => l.contains(&s.as_str()),
                Version => made_of(s, 24, ".-+") && digit_first(s),
                Model => made_of(s, 24, ",") && s.contains(',') && s.ends_with(|c: char| c.is_ascii_digit()),
                Chip => made_of(s, 40, " ()") && s.split(' ').count() <= 6,
                When => s.len() == 19 && s.bytes().all(|b| b.is_ascii_digit() || b"-: ".contains(&b)),
                Setting => made_of(s, 24, "_.-"),
                Code => made_of(s, 40, "_") && s.bytes().all(|b| !b.is_ascii_lowercase()),
                Codes => {
                    made_of(s, 120, "x, ") && s.split(", ").all(|c| c.starts_with("0x") && c[2..].bytes().all(|b| b.is_ascii_hexdigit()))
                }
                Thread => s == "main" || s == "…" || s.starts_with("pounce") && made_of(s, 40, "._-"),
                Said => s.len() < 1000 && !s.contains('/'),
                Place => place(s),
                Frame => s.split_once(" @ ").map_or_else(|| frame(s), |(a, b)| frame(a) && place(b)),
                Line => diag::line_ok(s),
                _ => false,
            },
            _ => false,
        }
    }
}
fn place(s: &str) -> bool {
    diag::source(s).as_deref() == Some(s) && s.rsplit_once(':').is_some_and(|x| x.1.parse::<u32>().is_ok()) && !s.starts_with('/')
}
fn frame(s: &str) -> bool {
    s == "…" || !s.contains('/') && diag::symbol(s).is_some()
}
/// A key that the program made: timings, settings, codecs.
fn key_ok(k: &str) -> bool {
    made_of(k, 40, "_.-") && k.bytes().all(|b| !b.is_ascii_uppercase())
}
/// What of a value may stay; what else there was is counted.
fn gate(path: &str, v: Value, dropped: &mut usize) -> Option<Value> {
    match v {
        Value::Object(o) => {
            let m: Map<String, Value> = o
                .into_iter()
                .filter_map(|(k, v)| {
                    let named = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
                    let begins =
                        |p: &str| ALLOWED.iter().any(|a| a.0 == p || a.0.strip_prefix(p).is_some_and(|r| r.starts_with(['.', '['])));
                    let at = if begins(&named) {
                        named
                    } else if begins(&format!("{path}.*")) && key_ok(&k) {
                        format!("{path}.*")
                    } else {
                        *dropped += 1;
                        return None;
                    };
                    Some((k, gate(&at, v, dropped)?))
                })
                .collect();
            Some(Value::Object(m))
        }
        Value::Array(l) => Some(Value::Array(l.into_iter().filter_map(|v| gate(&format!("{path}[]"), v, dropped)).collect())),
        v => {
            let ok = ALLOWED.iter().any(|a| a.0 == path && a.1.fits(&v));
            *dropped += !ok as usize;
            ok.then_some(v)
        }
    }
}
/// A part of a bundle, as the person reads it and as it is saved.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub id: &'static str,
    pub value: Value,
    /// Entries in it.
    pub items: usize,
}
impl Section {
    pub fn text(&self) -> String {
        serde_json::to_string_pretty(&self.value).unwrap_or_default()
    }
}
/// What would be saved: made once, read, saved as it was read.
#[derive(Clone, Debug, PartialEq)]
pub struct Bundle {
    pub id: String,
    pub made: String,
    pub sections: Vec<Section>,
}
impl Bundle {
    /// The file. `only`: the sections that are wanted; empty: all.
    pub fn file(&self, only: &[String]) -> Result<String> {
        for o in only {
            ensure!(SECTIONS.contains(&o.as_str()), "no section '{o}'. Sections: {}", SECTIONS.join(", "));
        }
        let mut m = Map::new();
        m.insert("pounce_diagnostics".into(), json!(1));
        m.insert("made".into(), json!(self.made));
        for s in self.sections.iter().filter(|s| only.is_empty() || only.iter().any(|o| o == s.id)) {
            m.insert(s.id.into(), s.value.clone());
        }
        Ok(serde_json::to_string_pretty(&Value::Object(m))? + "\n")
    }
}
fn now() -> String {
    sys::local_time(crate::versions::unix_now() as i64)
}
/// Words of the program that the masked log may hold as values.
pub(crate) fn declare() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        diag::allow(crate::tools::all().iter().flat_map(|t| std::iter::once(t.name).chain(t.ops.iter().copied())));
        diag::allow(CODECS.iter().copied());
    });
}
/// Everything that may be told now.
pub fn bundle(app: &App) -> Arc<Bundle> {
    let mut raw = Map::new();
    let e = &app.engine;
    raw.insert(
        "app".into(),
        json!({"version": env!("CARGO_PKG_VERSION"), "build": if cfg!(debug_assertions) { "debug" } else { "release" }, "arch": std::env::consts::ARCH,
            "window": app.ui.read().is_some(), "uptime_s": app.started.elapsed().as_secs()}),
    );
    raw.insert(
        "system".into(),
        json!({"macos": sys::about(c"kern.osproductversion"), "build": sys::about(c"kern.osversion"), "model": sys::about(c"hw.model"), "gpu": pn_gpu::gpu().name(),
            "memory_bytes": sys::physical_memory(), "cores": std::thread::available_parallelism().map_or(0, |n| n.get()), "low_power": sys::low_power(), "on_battery": sys::on_battery(),
            "thermal_pressure": sys::thermal_pressure()}),
    );
    raw.insert("settings".into(), settings(app));
    raw.insert("project".into(), project(app));
    let timings: Map<String, Value> = perf::all()
        .into_iter()
        .map(|(k, s)| (k.to_string(), json!({"count": s.count, "mean": round(s.mean), "p95": round(s.p95), "max": round(s.max)})))
        .collect();
    raw.insert(
        "performance".into(),
        json!({"resident_bytes": sys::resident_memory(), "gpu_bytes": pn_gpu::gpu().allocated(), "dropped": e.playback.stats().dropped, "timings_ms": timings}),
    );
    raw.insert("reports".into(), Value::Array(reports().into_iter().map(|r| r.value).collect()));
    raw.insert("log".into(), json!(diag::recent(LINES)));
    let mut dropped = 0;
    let sections: Vec<Section> = SECTIONS
        .iter()
        .map(|id| {
            let value = raw.remove(*id).and_then(|v| gate(id, v, &mut dropped)).unwrap_or(Value::Null);
            let items = value.as_object().map_or(0, Map::len).max(value.as_array().map_or(0, Vec::len));
            Section { id, value, items }
        })
        .collect();
    if dropped > 0 {
        logi!("diagnostics", "{dropped} values were left out");
    }
    let made = now();
    let id = format!(
        "{:08x}",
        hash64(serde_json::to_string(&sections.iter().map(|s| &s.value).collect::<Vec<_>>()).unwrap_or_default().as_bytes(), 0) as u32
    );
    let b = Arc::new(Bundle { id, made, sections });
    let mut last = LAST.lock();
    last.retain(|x| x.id != b.id);
    last.push_back(b.clone());
    if last.len() > 8 {
        last.pop_front();
    }
    b
}
/// Those that were read last, so that what is saved is what was read.
static LAST: Mutex<VecDeque<Arc<Bundle>>> = Mutex::new(VecDeque::new());
pub fn made(id: &str) -> Option<Arc<Bundle>> {
    LAST.lock().iter().find(|b| b.id == id).cloned()
}
fn round(x: f32) -> f64 {
    (x as f64 * 1000.0).round() / 1000.0
}
/// Switches, numbers and choices. Texts (folders, names) are none of them.
fn settings(app: &App) -> Value {
    let Some(h) = app.prefs.read().clone() else { return json!({}) };
    let all = h.list().unwrap_or_default();
    let mut m = Map::new();
    for s in &all {
        let (Some(id), v) = (s["id"].as_str(), &s["value"]) else { continue };
        let choice = |t: &str| s["choices"].as_array().is_some_and(|c| c.iter().any(|x| x == t || x["id"] == t));
        if v.is_boolean() || v.is_number() || v.as_str().is_some_and(choice) {
            m.insert(id.into(), v.clone());
        }
    }
    Value::Object(m)
}
/// Counts, and the kinds of media by codec.
fn project(app: &App) -> Value {
    let p = app.project();
    // (a timeline that is not read is counted in its text and seen at a glance: the window asks for this with its first frame)
    let of: Vec<pn_model::timelines::Counts> = p.sequences.counts().collect();
    let mut codecs: BTreeMap<&str, u64> = BTreeMap::new();
    for m in p.media.values() {
        let c = m.info.video.first().map(|v| v.codec.as_str()).or(m.info.audio.first().map(|a| a.codec.as_str())).unwrap_or("other");
        *codecs.entry(CODECS.iter().find(|k| **k == c).copied().unwrap_or("other")).or_default() += 1;
    }
    json!({
        "timelines": p.sequences.len(), "tracks": of.iter().map(|n| n.tracks).sum::<usize>(), "clips": of.iter().map(|n| n.clips).sum::<usize>(),
        "effects": of.iter().map(|n| n.effects).sum::<usize>(),
        "nodes": of.iter().map(|n| n.nodes).sum::<usize>(),
        "media": p.media.len(), "offline": p.media.values().filter(|m| m.offline).count(), "jobs": p.queue.len(),
        "longest_s": p.sequences.glances().map(|s| s.duration.secs().round() as i64).max().unwrap_or(0),
        "repairs": p.foreign.repaired(), "codecs": codecs,
    })
}

// ------------------------------------------------------------------ reports
/// A report of a fault of Pounce, or of a crash that the system wrote down.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub id: String,
    /// Written by the system when the process ended.
    pub crash: bool,
    pub when: String,
    /// What happened, in a line.
    pub what: String,
    pub value: Value,
    /// The file as the system or Pounce wrote it.
    pub file: std::path::PathBuf,
}
/// Newest first.
pub fn reports() -> Vec<Report> {
    let mut v: Vec<Report> = diag::faults().into_iter().map(of_fault).collect();
    v.extend(crashes(&diag::system_report_dir()));
    v.sort_by(|a, b| b.when.cmp(&a.when));
    v.truncate(REPORTS);
    v
}
fn of_fault(f: Fault) -> Report {
    let mut o =
        json!({"kind": "fault", "when": f.when, "version": f.version, "thread": f.thread, "what": f.what, "at": f.at, "frames": f.frames});
    if f.at.is_empty() {
        o.as_object_mut().map(|o| o.remove("at"));
    }
    let what = if f.at.is_empty() { f.what.clone() } else { format!("{} · {}", f.what, f.at) };
    Report { file: diag::report_dir().join(format!("{}.fault", f.id)), id: f.id, crash: false, when: f.when, what, value: gated(o) }
}
/// Read alone, too, a report holds nothing but what may be told.
fn gated(v: Value) -> Value {
    gate("reports", json!([v]), &mut 0).and_then(|v| v[0].as_object().cloned().map(Value::Object)).unwrap_or_default()
}
/// Reports of the system about this program ("pounce-2026-11-26-083000.ips").
fn crashes(dir: &Path) -> Vec<Report> {
    let mut v: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().to_lowercase().strip_prefix("pounce-").is_some_and(|n| n.ends_with(".ips")))
        .filter_map(|e| Some((e.metadata().ok().filter(|m| m.is_file() && m.len() < 16 << 20)?.modified().ok()?, e.path())))
        .collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    v.into_iter().take(REPORTS).filter_map(|(_, f)| of_system(&f)).collect()
}
fn of_system(file: &Path) -> Option<Report> {
    let text = std::fs::read_to_string(file).ok()?;
    let (head, body) = text.split_once('\n')?;
    let (head, body): (Value, Value) = (serde_json::from_str(head).ok()?, serde_json::from_str(body).ok()?);
    let when: String = head["timestamp"].as_str()?.chars().take(19).collect();
    let thread = &body["threads"][body["faultingThread"].as_u64().unwrap_or(0) as usize];
    let images = body["usedImages"].as_array().cloned().unwrap_or_default();
    let image = |i: u64| -> &'static str { images.get(i as usize).map_or("other", image_name) };
    let frames: Vec<String> = thread["frames"]
        .as_array()
        .into_iter()
        .flatten()
        .take(64)
        .map(|f| one_frame(f, image(f["imageIndex"].as_u64().unwrap_or(u64::MAX)), &images))
        .collect();
    // a file of the system has the version of the bundle; one of a build without a bundle has none
    let version = head["app_version"].as_str().filter(|v| !v.is_empty()).unwrap_or("0");
    let o = json!({
        "kind": "crash", "when": when, "version": version, "macos": body["osVersion"]["train"].as_str().unwrap_or("").trim_start_matches("macOS ").trim(),
        "model": body["modelCode"], "thread": thread["name"].as_str().unwrap_or("…"),
        "exception": body["exception"]["type"], "signal": body["exception"]["signal"], "codes": body["exception"]["codes"], "termination": body["termination"]["namespace"], "frames": frames,
    });
    let value = gated(o);
    let what = [&value["exception"], &value["signal"]].into_iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" · ");
    // "pounce-2026-11-26-083000"; a name that somebody gave it is not told
    let name = file.file_stem()?.to_string_lossy().to_lowercase();
    let own = name.strip_prefix("pounce").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit() || b"-.".contains(&b)));
    let id = if own { name } else { format!("crash-{:08x}", hash64(name.as_bytes(), 0) as u32) };
    Some(Report { id, crash: true, when: value["when"].as_str()?.into(), what, value, file: file.into() })
}
/// Whose code a frame is in. What else somebody has installed is not told.
fn image_name(i: &Value) -> &'static str {
    let (path, name) = (i["path"].as_str().unwrap_or(""), i["name"].as_str().unwrap_or(""));
    if path.starts_with("/System/") || path.starts_with("/usr/lib/") {
        "system"
    } else if name.eq_ignore_ascii_case("pounce") {
        "pounce"
    } else {
        "other"
    }
}
fn one_frame(f: &Value, image: &str, images: &[Value]) -> String {
    // libraries of the system by their name: everybody has the same
    let of = f["imageIndex"].as_u64().and_then(|i| images.get(i as usize)).filter(|_| image == "system");
    let name = of.and_then(|i| i["name"].as_str()).filter(|n| made_of(n, 60, "._-+")).unwrap_or(image);
    let symbol = f["symbol"].as_str().filter(|_| image != "other").and_then(diag::symbol);
    match symbol {
        Some(s) => format!("{name} {s} + {}", f["symbolLocation"].as_u64().unwrap_or(0)),
        None => format!("{name} + {}", f["imageOffset"].as_u64().unwrap_or(0)),
    }
}
