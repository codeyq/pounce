//! HTML graphics (OGraf) and panels, drawn by the helper `pounce-web` in the sandbox of macOS without the network (title-html, script-panels).
//!
//! * The helper is signed as tools/bundle.sh signs it (tools/PounceWeb.entitlements); its entitlements are read with `codesign -d --entitlements`.
//! * A loopback server listens (TCP and UDP on one port) while a template and a panel try every way out: fetch, XHR, WebSocket, images, a form that
//!   posts, sendBeacon, WebRTC (in the page and in a frame), and more. Nothing arrives. Nothing outside of their folder is read.
//! * Frames of the fixture template (tests/web/lower-third) are the same every time, beside stored pictures (tests/web/stored, of one macOS:
//!   system.txt). POUNCE_BLESS=1 makes them again, and then somebody looks at them.
use pn_media::web::{self, Ask, Template, panel};
use serde_json::{Value, json};
use std::io::Read;
use std::net::{TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const HERE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/web");
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// A folder of this test (in TMPDIR), made once a process; removed by its name by whoever made it.
fn scratch() -> &'static Path {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("pn-b-web-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    })
}
/// The helper as the application has it: signed with the entitlements of tools/bundle.sh.
fn signed() -> &'static Path {
    static P: OnceLock<PathBuf> = OnceLock::new();
    P.get_or_init(|| {
        let p = scratch().join("pounce-web");
        std::fs::copy(env!("CARGO_BIN_EXE_pounce-web"), &p).unwrap();
        let ent = Path::new(ROOT).join("tools/PounceWeb.entitlements");
        let o = std::process::Command::new("/usr/bin/codesign").args(["--force", "--sign", "-", "--options", "runtime", "--entitlements"]).arg(&ent).arg(&p).output().unwrap();
        assert!(o.status.success(), "codesign: {}", String::from_utf8_lossy(&o.stderr));
        p
    })
}
fn helper() {
    web::set_helper(signed().to_path_buf());
}
fn entitlements(p: &Path) -> String {
    let o = std::process::Command::new("/usr/bin/codesign").args(["-d", "--entitlements", "-", "--xml"]).arg(p).output().unwrap();
    String::from_utf8_lossy(&o.stdout).into_owned()
}
/// The keys of a plist of entitlements, with what each is.
fn keys(xml: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut rest = xml;
    while let Some(i) = rest.find("<key>") {
        let k = &rest[i + 5..];
        let e = k.find("</key>").unwrap();
        let after = k[e + 6..].trim_start();
        let v = if after.starts_with("<true/>") {
            "true".to_string()
        } else if after.starts_with("<false/>") {
            "false".to_string()
        } else if let Some(a) = after.strip_prefix("<array>") {
            a[..a.find("</array>").unwrap()].replace("<string>", "").replace("</string>", " ").trim().to_string()
        } else {
            "?".into()
        };
        out.push((k[..e].to_string(), v));
        rest = &k[e..];
    }
    out
}

#[test]
fn the_helper_is_in_the_sandbox_without_the_network() {
    // the file that bundle.sh signs with, and that it signs with it
    let bundle = std::fs::read_to_string(Path::new(ROOT).join("tools/bundle.sh")).unwrap();
    assert!(bundle.contains("--entitlements tools/PounceWeb.entitlements \"$APP/Contents/MacOS/pounce-web\""), "tools/bundle.sh signs pounce-web with tools/PounceWeb.entitlements");
    let k = keys(&entitlements(signed()));
    let has = |n: &str| k.iter().find(|x| x.0 == n).map(|x| x.1.as_str());
    assert_eq!(has("com.apple.security.app-sandbox"), Some("true"), "{k:?}");
    for net in ["com.apple.security.network.client", "com.apple.security.network.server"] {
        assert_eq!(has(net), None, "{net}: {k:?}");
    }
    // WebKit starts its pages only for a process that may look up nsurlsessiond (measured: without it every page ends at once); nothing else is there
    assert_eq!(has("com.apple.security.temporary-exception.mach-lookup.global-name"), Some("com.apple.nsurlsessiond"), "{k:?}");
    assert_eq!(k.len(), 2, "{k:?}");
    // the exception would let code of the helper itself talk to nsurlsessiond (measured: a background session of a process with these entitlements reaches
    // a loopback server); the helper has no such code, and nothing else of the network
    let o = std::process::Command::new("/usr/bin/nm").arg("-u").arg(signed()).output().unwrap();
    let imports = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(imports.contains("WKWebView"), "nm does not see the imports");
    for l in imports.lines().map(|l| l.trim().trim_start_matches('_')) {
        let bad = ["socket", "connect", "getaddrinfo", "gethostbyname", "nw_", "CFSocket", "CFStream", "CFHTTP", "CFNetwork", "res_query"].iter().any(|p| l.starts_with(p))
            || ["NSURLSession", "NSURLConnection", "NWConnection", "URLSession"].iter().any(|c| l.contains(c));
        assert!(!bad, "the helper imports {l}");
    }
    // and it is in the sandbox when it runs
    helper();
    let l = web::link::Link::start().unwrap();
    assert!(l.pid().is_some());
}
#[test]
fn a_helper_outside_of_the_sandbox_is_not_used() {
    let p = scratch().join("pounce-web-open");
    std::fs::copy(env!("CARGO_BIN_EXE_pounce-web"), &p).unwrap();
    let o = std::process::Command::new("/usr/bin/codesign").args(["--force", "--sign", "-"]).arg(&p).output().unwrap();
    assert!(o.status.success());
    assert!(!entitlements(&p).contains("app-sandbox"));
    // (another process of this test: the helper is set once a process)
    let me = std::env::current_exe().unwrap();
    let o = std::process::Command::new(me).args(["--exact", "outside_of_the_sandbox", "--ignored", "--nocapture"]).env("PN_WEB_HELPER", &p).output().unwrap();
    let said = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    assert!(said.contains("is not in the sandbox of macOS, and is not used") && o.status.success(), "{said}");
}
#[test]
#[ignore = "run by a_helper_outside_of_the_sandbox_is_not_used"]
fn outside_of_the_sandbox() {
    let Some(p) = std::env::var_os("PN_WEB_HELPER") else { return };
    web::set_helper(PathBuf::from(p));
    let e = web::link::Link::start().err().expect("refused");
    println!("{e:#}");
}

// ------------------------------------------------------------------ the network
/// Everything that came to a loopback port, TCP and UDP, until it is stopped.
struct Listener {
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
}
impl Listener {
    fn start() -> Listener {
        let t = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = t.local_addr().unwrap().port();
        let u = UdpSocket::bind(("127.0.0.1", port)).unwrap();
        t.set_nonblocking(true).unwrap();
        u.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
        let (seen, stop) = (Arc::new(Mutex::new(vec![])), Arc::new(AtomicBool::new(false)));
        let (s1, st1) = (seen.clone(), stop.clone());
        let a = std::thread::spawn(move || {
            while !st1.load(Ordering::Acquire) {
                match t.accept() {
                    Ok((mut c, from)) => {
                        let _ = c.set_read_timeout(Some(Duration::from_millis(500)));
                        let mut b = [0u8; 200];
                        let n = c.read(&mut b).unwrap_or(0);
                        s1.lock().unwrap().push(format!("tcp from {from}: {}", String::from_utf8_lossy(&b[..n]).lines().next().unwrap_or("")));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(20)),
                }
            }
        });
        let (s2, st2) = (seen.clone(), stop.clone());
        let b = std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            while !st2.load(Ordering::Acquire) {
                if let Ok((n, from)) = u.recv_from(&mut buf) {
                    s2.lock().unwrap().push(format!("udp from {from}: {n} bytes"));
                }
            }
        });
        Listener { port, seen, stop, threads: vec![a, b] }
    }
    /// What came, after waiting a while for what comes late.
    fn end(mut self, grace: Duration) -> Vec<String> {
        std::thread::sleep(grace);
        self.stop.store(true, Ordering::Release);
        for t in self.threads.drain(..) {
            t.join().unwrap();
        }
        self.seen.lock().unwrap().clone()
    }
}
/// The fixture that tries everything, in a folder of its own, with files beside it that it must not read.
fn reach_folder() -> (PathBuf, PathBuf) {
    let d = scratch().join("reach-around");
    let f = d.join("reach");
    std::fs::create_dir_all(&f).unwrap();
    for n in ["reach.ograf.json", "graphic.mjs", "reach.mjs", "inside.txt", "pounce-panel.json", "index.html"] {
        std::fs::copy(Path::new(HERE).join("reach").join(n), f.join(n)).unwrap();
    }
    std::fs::write(d.join("outside.txt"), "outside of the folder").unwrap();
    // a picture of one pixel (PNG)
    let png = pn_media::Image { w: 1, h: 1, px: vec![[1.0, 0.0, 0.0, 1.0]], color_space: "srgb".into() };
    pn_media::save_image(&d.join("outside.png"), &png, pn_media::ImageFormat::Png8, 1.0).unwrap();
    (f, d.join("outside"))
}
const ORDER: [&str; 28] = [
    "fetch", "fetch_no_cors", "xhr", "websocket", "image", "form_post", "beacon", "webrtc", "webrtc_in_a_frame", "event_source", "frame", "style", "script", "prefetch", "font", "module", "worker",
    "navigate_a_frame", "window_open", "download", "file_fetch", "file_xhr", "outside_fetch", "outside_image", "outside_up", "outside_encoded", "outside_host", "own",
];
#[test]
fn nothing_of_a_template_or_a_panel_reaches_a_loopback_server_or_a_file_outside() {
    helper();
    let (folder, outside) = reach_folder();
    let server = Listener::start();
    // the template: it tries when it is loaded, and draws a column for each try
    let t = Template::read(&folder.join("reach.ograf.json")).unwrap();
    let ask = Ask { data: json!({"port": server.port, "outside": outside.to_string_lossy()}), schedule: json!([]), t: 0.0, size: [280, 20], zoom: 1.0, rate: 25.0 };
    let px = web::frame(&t, &ask).unwrap();
    let mut columns = vec![];
    for (i, name) in ORDER.iter().enumerate() {
        let x = i * 10 + 5;
        let p = &px[(10 * 280 + x) * 4..][..4];
        columns.push((*name, if p[2] > 200 { "own" } else if p[0] > 200 { "REACHED" } else if p[1] > 200 { "refused" } else { "?" }));
    }
    // the panel: the same page, asked for what each try gave
    let f = panel::Folder::read(&folder).unwrap();
    let mut s = panel::Session::open(&f, [400, 300], 1.0, &mut |_| json!({"error": "not yet"})).unwrap();
    let said = s.eval("if (!window.reachAll) throw new Error(JSON.stringify(window.__pounce.errors) + document.readyState); return await window.reachAll(port, outside)", json!({"port": server.port, "outside": outside.to_string_lossy()}), &mut |_| json!({"error": "no"})).unwrap();
    let came = server.end(Duration::from_secs(4));
    assert!(came.is_empty(), "the loopback server was reached: {came:#?}");
    for (name, what) in &columns {
        assert_eq!(*what, if *name == "own" { "own" } else { "refused" }, "the template, {name}: {columns:?}");
    }
    let o = said.as_object().unwrap();
    for name in ORDER {
        let v = o.get(name).and_then(Value::as_str).unwrap_or("missing");
        if name == "own" {
            assert_eq!(v, "reached what lies inside\n", "the panel, {name}")
        } else {
            assert!(!v.starts_with("reached"), "the panel, {name}: {v}")
        }
    }
    // (what WebRTC is: not there at all)
    assert!(o["webrtc"].as_str().unwrap().contains("no RTCPeerConnection"), "{said}");
}

// ------------------------------------------------------------------ frames
fn lower_third() -> Template {
    Template::read(&Path::new(HERE).join("lower-third")).unwrap()
}
fn schedule() -> Value {
    json!([
        {"timestamp": 0, "action": {"type": "playAction", "params": {"delta": 1}}},
        {"timestamp": 1000, "action": {"type": "customAction", "params": {"id": "highlight", "payload": null}}},
        {"timestamp": 2600, "action": {"type": "stopAction", "params": {}}}
    ])
}
fn data() -> Value {
    json!({"name": "Ada Lovelace", "role": "Mathematician", "accent": "#e0a020", "width": 40, "shown": true})
}
const W: u32 = 320;
const H: u32 = 180;
const TIMES: [f64; 7] = [0.0, 250.0, 500.0, 1150.0, 2000.0, 2800.0, 3000.0];
fn at(t: f64, data: Value) -> Vec<u8> {
    web::frame(&lower_third(), &Ask { data, schedule: schedule(), t, size: [W, H], zoom: 1.0, rate: 25.0 }).unwrap()
}
/// Premultiplied pixels over grey, as people look at them.
fn on_grey(px: &[u8]) -> Vec<[f32; 4]> {
    px.chunks(4).map(|c| { let a = c[3] as f32 / 255.0; [0, 1, 2].map(|k| c[k] as f32 / 255.0 + 0.35 * (1.0 - a)).into_iter().chain([1.0]).collect::<Vec<_>>().try_into().unwrap() }).collect()
}
#[test]
fn frames_are_the_same_every_time_and_as_they_were_stored() {
    helper();
    let first: Vec<Vec<u8>> = TIMES.iter().map(|t| at(*t, data())).collect();
    // backwards, and again in a new helper
    let back: Vec<Vec<u8>> = TIMES.iter().rev().map(|t| at(*t, data())).collect();
    web::leave();
    let again: Vec<Vec<u8>> = TIMES.iter().map(|t| at(*t, data())).collect();
    for (i, t) in TIMES.iter().enumerate() {
        assert!(first[i] == back[TIMES.len() - 1 - i], "{t} ms: not the same backwards");
        assert!(first[i] == again[i], "{t} ms: not the same in another helper");
    }
    // it moves: before it is played nothing, then the bar, then it is gone
    let alpha = |px: &[u8]| px.chunks(4).filter(|c| c[3] > 0).count();
    assert_eq!(alpha(&first[0]), 0, "nothing before it comes in");
    assert!(alpha(&first[1]) > 0 && alpha(&first[2]) > alpha(&first[1]) / 2, "it comes in");
    assert!(first[3] != first[4], "the highlight is seen");
    assert_eq!(alpha(&first[6]), 0, "gone after it went out");
    // the sheet: one column a moment
    let (w, h) = (W as usize * TIMES.len(), H as usize);
    let mut sheet = vec![[0.0f32; 4]; w * h];
    for (col, px) in first.iter().enumerate() {
        for (i, c) in on_grey(px).into_iter().enumerate() {
            sheet[(i / W as usize) * w + col * W as usize + i % W as usize] = c
        }
    }
    let path = Path::new(HERE).join("stored/lower-third.png");
    let system = String::from_utf8_lossy(&std::process::Command::new("/usr/bin/sw_vers").arg("-buildVersion").output().unwrap().stdout).trim().to_string();
    if std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1") {
        let i = pn_media::Image { w: w as u32, h: h as u32, px: sheet.clone(), color_space: "srgb".into() };
        pn_media::save_image(&path, &i, pn_media::ImageFormat::Png8, 1.0).unwrap();
        std::fs::write(Path::new(HERE).join("stored/system.txt"), format!("{system}\n")).unwrap();
    } else if std::fs::read_to_string(Path::new(HERE).join("stored/system.txt")).unwrap_or_default().trim() != system {
        eprintln!("pictures of another macOS, not compared");
        return;
    }
    let was = pn_media::load_image(&path).unwrap();
    assert_eq!((was.w as usize, was.h as usize), (w, h));
    let mut worst = 0.0f32;
    for (a, b) in was.px.iter().zip(&sheet) {
        for k in 0..3 {
            worst = worst.max((a[k] - b[k]).abs())
        }
    }
    assert!(worst <= 1.5 / 255.0, "the frames differ from the stored ones by {:.1}/255", worst * 255.0);
}
#[test]
fn fields_change_what_is_drawn() {
    helper();
    // (after the highlight: the bar lies at 5 % from the left, 12 % from the bottom, 18 % high; its colour is the accent; the row of its top edge has no letters)
    let base = at(2000.0, data());
    let px = |v: &[u8], x: u32, y: u32| -> [u8; 4] { v[((y * W + x) * 4) as usize..][..4].try_into().unwrap() };
    let (x, y) = (W * 6 / 100, H * 71 / 100);
    let c = px(&base, x, y);
    assert!(c[3] == 255 && (c[0] as i32 - 0xe0).abs() <= 2 && (c[1] as i32 - 0xa0).abs() <= 2 && (c[2] as i32 - 0x20).abs() <= 2, "{c:?}");
    let mut d = data();
    d["accent"] = json!("#2060ff");
    let blue = px(&at(2000.0, d), x, y);
    assert!((blue[2] as i32 - 0xff).abs() <= 2 && (blue[0] as i32 - 0x20).abs() <= 2, "{blue:?}");
    // wider
    let edge = |v: &[u8]| (0..W).rev().find(|x| px(v, *x, y)[3] > 128).unwrap_or(0);
    let mut d = data();
    d["width"] = json!(70);
    let (narrow, wide) = (edge(&base), edge(&at(2000.0, d)));
    assert!((narrow as f64 - W as f64 * 0.45).abs() <= 3.0 && (wide as f64 - W as f64 * 0.75).abs() <= 3.0, "{narrow} {wide}");
    // the page is laid out at its own size, whatever the picture's: twice the pixels, the same layout
    let big = web::frame(&lower_third(), &Ask { data: data(), schedule: schedule(), t: 2000.0, size: [W * 2, H * 2], zoom: 2.0, rate: 25.0 }).unwrap();
    let wide_edge = (0..W * 2).rev().find(|x| big[((y * 2 * W * 2 + x) * 4 + 3) as usize] > 128).unwrap_or(0);
    assert!((wide_edge as i64 - 2 * narrow as i64).abs() <= 2, "{wide_edge} at twice the size, {narrow} at once");
    // another name is another picture; the role can be hidden
    let mut d = data();
    d["name"] = json!("Grace Hopper");
    assert!(at(2000.0, d) != base);
    let mut d = data();
    d["shown"] = json!(false);
    assert!(at(2000.0, d) != base);
}
#[test]
fn a_graphic_that_cannot_be_stepped_or_wants_the_internet_says_so() {
    let d = scratch().join("not-stepped");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::copy(Path::new(HERE).join("lower-third/graphic.mjs"), d.join("graphic.mjs")).unwrap();
    let mut m: Value = serde_json::from_str(&std::fs::read_to_string(Path::new(HERE).join("lower-third/lower-third.ograf.json")).unwrap()).unwrap();
    m["supportsNonRealTime"] = json!(false);
    std::fs::write(d.join("x.ograf.json"), m.to_string()).unwrap();
    let t = Template::read(&d).unwrap();
    let e = web::frame(&t, &Ask { data: data(), schedule: json!([]), t: 0.0, size: [W, H], zoom: 1.0, rate: 25.0 }).unwrap_err().to_string();
    assert!(e.contains("cannot be stepped frame by frame"), "{e}");
    m["supportsNonRealTime"] = json!(true);
    m["renderRequirements"] = json!([{"accessToPublicInternet": {"exact": true}}]);
    std::fs::write(d.join("x.ograf.json"), m.to_string()).unwrap();
    let e = Template::read(&d).unwrap_err().to_string();
    assert!(e.contains("wants the internet"), "{e}");
    m.as_object_mut().unwrap().remove("renderRequirements");
    m["main"] = json!("../graphic.mjs");
    std::fs::write(d.join("x.ograf.json"), m.to_string()).unwrap();
    let e = Template::read(&d).unwrap_err().to_string();
    assert!(e.contains("leads out of its folder"), "{e}");
}
#[test]
fn a_panel_calls_through_its_bridge_and_is_answered() {
    helper();
    let (folder, _) = reach_folder();
    let f = panel::Folder::read(&folder).unwrap();
    let mut s = panel::Session::open(&f, [300, 200], 1.0, &mut |_| json!({"error": "not yet"})).unwrap();
    let mut asked = vec![];
    let r = s
        .eval("return await pounce.call('project_get', {what: 'name'})", json!({}), &mut |c| {
            asked.push(c.clone());
            json!({"ok": {"name": "a film"}})
        })
        .unwrap();
    assert_eq!(r, json!({"name": "a film"}));
    assert_eq!((asked[0]["tool"].as_str(), asked[0]["args"]["what"].as_str()), (Some("project_get"), Some("name")));
    let e = s.eval("try { await pounce.call('timeline', {op: 'delete'}); return 'done' } catch (e) { return String(e) }", json!({}), &mut |_| json!({"error": "not allowed"})).unwrap();
    assert!(e.as_str().unwrap().contains("not allowed"), "{e}");
    // its picture
    let px = s.snap(&mut |_| json!({"error": "no"})).unwrap();
    assert_eq!(px.len(), 300 * 200 * 4);
    assert!(px[..4] == [0x20, 0x20, 0x20, 0xff], "{:?}", &px[..4]);
    // a click reaches its page
    s.eval("document.body.insertAdjacentHTML('beforeend', '<button id=b style=\"position:absolute;left:10px;top:100px;width:80px;height:30px\">B</button>'); document.getElementById('b').onclick = () => pounce.call('marker', {op: 'add'})", json!({}), &mut |_| json!({"ok": null})).unwrap();
    let mut calls = 0;
    let hit = s.click(40.0, 110.0, &mut |c| {
        calls += (c["tool"] == "marker") as u32;
        json!({"ok": true})
    });
    let hit = hit.unwrap();
    // (the call of the click may come after the answer of the click)
    let until = Instant::now() + Duration::from_secs(5);
    while calls == 0 && Instant::now() < until {
        s.pump(&mut |c| {
            calls += (c["tool"] == "marker") as u32;
            json!({"ok": true})
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!((hit.as_str(), calls), (Some("button#b"), 1));
}
