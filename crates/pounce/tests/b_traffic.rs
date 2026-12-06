//! plat-privacy: a day at the defaults sends nothing and asks for nothing. The program is watched from outside by what the system has for that, without an
//! administrator: how many bytes each of its processes has sent and received over an interface that leaves this Mac (`nettop`), and which sockets of the internet they
//! have open (`lsof`, ten times a second). A socket that would reach further than this Mac is a fault, also when nothing went through it.
mod client;
use client::{Session, ms};
use serde_json::json;
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What was seen of a process and of those that it started.
#[derive(Default)]
struct Seen {
    tree: BTreeSet<u32>,
    /// Bytes in and out, as they stood last, of each.
    bytes: std::collections::BTreeMap<u32, (u64, u64)>,
    sockets: BTreeSet<String>,
    looks: u32,
    /// How often the counts of the system came: it says a head line every time.
    counts: u32,
}
struct Watch {
    nettop: Child,
    over: Arc<AtomicBool>,
    seen: Arc<Mutex<Seen>>,
    threads: Vec<std::thread::JoinHandle<()>>,
}
fn says(cmd: &str, args: &[&str]) -> String {
    let o = Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().unwrap_or_else(|e| panic!("{cmd}: {e}"));
    String::from_utf8_lossy(&o.stdout).into_owned()
}
/// A process and everything that it started, and that started.
fn tree(root: u32, t: &mut BTreeSet<u32>) {
    t.insert(root);
    let all: Vec<(u32, u32)> = says("/bin/ps", &["-Ao", "pid=,ppid="]).lines().filter_map(|l| { let mut w = l.split_whitespace().map(|x| x.parse().ok()); Some((w.next()??, w.next()??)) }).collect();
    loop {
        let n = t.len();
        t.extend(all.iter().filter(|(_, up)| t.contains(up)).map(|p| p.0).collect::<Vec<_>>());
        if t.len() == n {
            return;
        }
    }
}
/// The end of a socket that is not on this Mac; None: it has none, or it is.
fn far(name: &str) -> Option<String> {
    let to = name.split("->").nth(1)?.split_whitespace().next()?;
    let host = to.rsplit_once(':').map_or(to, |x| x.0).trim_matches(['[', ']']);
    let here = host.starts_with("127.") || host == "::1" || host.starts_with("::ffff:127.") || host == "localhost";
    (!here).then(|| name.to_string())
}
impl Watch {
    /// `kind`: which interfaces are counted ("external", "loopback").
    fn of(root: u32, kind: &str) -> Watch {
        let seen: Arc<Mutex<Seen>> = Arc::default();
        tree(root, &mut seen.lock().unwrap().tree);
        // (to a pipe it says nothing before it ends by itself: it has a terminal)
        let mut nettop = Command::new("/usr/bin/script").args(["-q", "/dev/null", "/usr/bin/nettop", "-P", "-x", "-s", "1", "-L", "0", "-t", kind]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let (r, s) = (BufReader::new(nettop.stdout.take().unwrap()), seen.clone());
        let count = std::thread::spawn(move || {
            for l in r.lines().map_while(Result::ok) {
                if l.trim_start_matches(|c: char| !c.is_ascii_alphanumeric()).contains("bytes_in,bytes_out") {
                    s.lock().unwrap().counts += 1
                }
                let c: Vec<&str> = l.split(',').collect();
                let Some(pid) = c.get(1).and_then(|n| n.rsplit_once('.')).and_then(|n| n.1.parse().ok()) else { continue };
                let n = |i: usize| c.get(i).and_then(|x: &&str| x.parse::<u64>().ok()).unwrap_or(0);
                s.lock().unwrap().bytes.insert(pid, (n(4), n(5)));
            }
        });
        let (over, s) = (Arc::new(AtomicBool::new(false)), seen.clone());
        let o = over.clone();
        let look = std::thread::spawn(move || {
            while !o.load(SeqCst) {
                let mut t = s.lock().unwrap().tree.clone();
                tree(root, &mut t);
                let pids = t.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
                let all: Vec<String> = says("/usr/sbin/lsof", &["-nP", "-a", "-i", "-p", &pids]).lines().filter_map(far).collect();
                let mut g = s.lock().unwrap();
                g.tree.extend(t);
                g.sockets.extend(all);
                g.looks += 1;
                drop(g);
                std::thread::sleep(ms(60));
            }
        });
        Watch { nettop, over, seen, threads: vec![count, look] }
    }
    /// Bytes that went in and out of all of them, and sockets that reach beyond this Mac.
    fn end(mut self) -> (u64, BTreeSet<String>, u32) {
        // (it says what it has counted once a second)
        std::thread::sleep(ms(2200));
        self.over.store(true, SeqCst);
        let _ = Command::new("/bin/kill").arg("-TERM").arg(self.nettop.id().to_string()).status();
        let _ = self.nettop.wait();
        self.threads.drain(..).for_each(|t| t.join().unwrap());
        let g = self.seen.lock().unwrap();
        assert!(g.counts >= 2, "the system counted nothing: {} times", g.counts);
        (g.bytes.iter().filter(|b| g.tree.contains(b.0)).map(|b| b.1.0 + b.1.1).sum(), g.sockets.clone(), g.looks)
    }
}
fn home(n: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/traffic").join(format!("{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("home")).unwrap();
    dir.canonicalize().unwrap()
}
fn movie(dir: &Path) -> Option<PathBuf> {
    let f = dir.join("A001.mov");
    let a = ["-v", "error", "-y", "-timelimit", "60", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25,trim=end_frame=100", "-f", "lavfi", "-i", "sine=440:d=4:r=48000", "-c:v", "prores_ks", "-profile:v", "1", "-c:a", "pcm_s16le", "-shortest", "-threads", "4"];
    let ok = Command::new("ffmpeg").args(a).arg(&f).status().is_ok_and(|s| s.success());
    if !ok {
        pn_base::skips::missing("ffmpeg");
    }
    ok.then_some(f)
}
/// The watch sees what there is to see: a process that talks to itself over this Mac's own interface, and one with a socket that points elsewhere (nothing is sent to
/// anybody for it).
#[test]
fn the_watch_sees_traffic() {
    let w = Watch::of(std::process::id(), "loopback");
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut a = std::net::TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let mut b = l.accept().unwrap().0;
    std::thread::scope(|s| {
        s.spawn(|| a.write_all(&[7; 100_000]).unwrap());
        b.read_exact(&mut vec![0; 100_000]).unwrap();
    });
    // (an address of the documentation, RFC 5737: a datagram socket that is connected sends nothing)
    let u = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    let elsewhere = u.connect("192.0.2.1:9").is_ok();
    std::thread::sleep(ms(700));
    let (bytes, sockets, looks) = w.end();
    assert!(bytes >= 100_000 && looks > 2, "{bytes} bytes, {looks} looks");
    assert!(!elsewhere || sockets.iter().any(|s| s.contains("192.0.2.1")), "{sockets:?}");
    assert!(sockets.iter().all(|s| !s.contains("->127.")), "{sockets:?}");
}
/// Import, play, analyse, grade, measure, render, save, quit; and the window's way to its first picture, with everything that starts beside it.
#[test]
fn a_day_at_the_defaults_is_silent() {
    let d = home("day");
    let Some(f) = movie(&d) else { return };
    let mut s = Session::with(&d.join("home"), "traffic", &["--allow", "place,replace"]);
    let w = Watch::of(s.p.id(), "external");
    let net = s.call("prefs", json!({"op": "get", "keys": ["network"]}));
    assert!(net.to_string().contains("network"), "{net}");
    s.call("project", json!({"op": "new", "name": "Day", "rate": "25", "size": [320, 180], "path": d.join("day.pounce")}));
    let m = s.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    s.call("timeline", json!({"op": "from_media", "name": "Cut", "media": [m]}));
    s.call("ui_control", json!({"op": "play"}));
    std::thread::sleep(ms(1500));
    s.call("ui_control", json!({"op": "pause"}));
    for (tool, a) in [
        ("media_analyze", json!({"op": "scene_cuts", "ids": [m]})),
        ("media_analyze", json!({"op": "palette", "at": "20f"})),
        ("media_analyze", json!({"op": "faces", "ids": [m]})),
        ("media_analyze", json!({"op": "ocr", "ids": [m]})),
        ("media_search", json!({"query": "a colour test"})),
        ("grade", json!({"op": "auto", "clips": ["track:V1"]})),
        ("title", json!({"op": "add", "text": "Film", "at": "10f", "dur": "20f"})),
        ("audio_measure", json!({"op": "loudness"})),
        ("scope_read", json!({})),
        ("frame_get", json!({"op": "frame", "at": "20f"})),
        ("help", json!({"op": "search", "text": "grade"})),
        ("assistants", json!({"op": "list"})),
        ("app_info", json!({"topic": "health"})),
    ] {
        s.call(tool, a);
    }
    // a movie by an encoder of Pounce's own, and pictures: nothing of the hardware
    for (set, name) in [(json!({"codec": "vp9", "audio": "opus"}), "a.webm"), (json!({"kind": "image_sequence", "image_format": "png8"}), "b.png")] {
        let j = s.call("render", json!({"op": "add", "start": true, "path": d.join(name), "settings": set}))["job"].clone();
        let t = Instant::now();
        loop {
            let o = s.call("job", json!({"op": "get", "job": j}));
            let said = o.to_string();
            assert!(!said.contains("\"failed\""), "{name}: {o}");
            if said.contains("\"done\"") {
                break;
            }
            assert!(t.elapsed().as_secs() < 90, "{name}: {o}");
            std::thread::sleep(ms(100));
        }
    }
    assert!(std::fs::metadata(d.join("a.webm")).unwrap().len() > 10_000);
    s.call("project", json!({"op": "save"}));
    std::thread::sleep(ms(500));
    let tree = w.seen.lock().unwrap().tree.len();
    s.end("client gone");
    let (bytes, sockets, looks) = w.end();
    assert_eq!((bytes, &sockets), (0, &BTreeSet::new()), "{looks} looks at {tree} processes");
    assert!(looks > 10, "{looks}");
    // the interface with all that it starts (no window)
    let mut p = Command::new(env!("CARGO_BIN_EXE_pounce")).env("POUNCE_BENCH", "launch").env("POUNCE_AUDIO", "null").env("POUNCE_HOME", d.join("home")).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let w = Watch::of(p.id(), "external");
    let mut line = String::new();
    BufReader::new(p.stdout.take().unwrap()).read_line(&mut line).unwrap();
    std::thread::sleep(Duration::from_secs(3));
    drop(p.stdin.take());
    let t = Instant::now();
    while p.try_wait().unwrap().is_none() {
        assert!(t.elapsed().as_secs() < 60, "the interface does not end");
        std::thread::sleep(ms(20));
    }
    let (bytes, sockets, _) = w.end();
    assert!(line.contains("picture"), "{line}");
    assert_eq!((bytes, sockets), (0, BTreeSet::new()));
    std::fs::remove_dir_all(&d).unwrap();
}
