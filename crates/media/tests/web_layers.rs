//! What holds a page of the helper `pounce-web` from the network, layer by layer (title-html, script-panels). The helper is compiled here from
//! src/web/helper.swift as build.rs compiles it, once as it is and once without each layer (the plants `PN_PLANT_NO_POLICY`, `_NO_RULES`, `_NO_LOADS`,
//! `_NO_FEATURE` are names of the compiler that the application's build never gives), and signed as tools/bundle.sh signs it. A page and a worker of a
//! panel try WebTransport (QUIC datagrams of UDP), fetch, a WebSocket, a picture and a beacon towards loopback servers (TCP and UDP on 127.0.0.1); every
//! layer alone holds what it is said to hold, and without any the test sees what comes.
//!
//! Nothing here opens a microphone, a camera, speech or a loudspeaker; the servers listen on 127.0.0.1 only.
use pn_media::web::{self, panel};
use serde_json::{Value, json};
use std::io::Read;
use std::net::{TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn scratch() -> &'static Path {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("pn-web-layers-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    })
}
fn says(c: &str, a: &[&str]) -> Option<String> {
    let o = std::process::Command::new(c).args(a).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| !s.is_empty())
}
/// The helper without the layers `plants` (none: as the application has it), signed with `entitlements`; None where this Mac has no compiler of Swift. It
/// is made as build.rs makes it: the Swift as a library of its own, linked into a program whose main calls it, with its Info.plist inside.
fn helper(name: &str, plants: &[&str], entitlements: &Path) -> Option<PathBuf> {
    let (Some(swiftc), Some(sdk)) = (says("xcrun", &["--find", "swiftc"]), says("xcrun", &["--sdk", "macosx", "--show-sdk-path"])) else {
        pn_base::skips::missing("swiftc");
        return None;
    };
    let d = scratch();
    let (lib, main, out) = (d.join(format!("{name}.a")), d.join("main.c"), d.join(name));
    std::fs::write(&main, "extern int pn_web_main(void);\nint main(void) { return pn_web_main(); }\n").unwrap();
    let target = "arm64-apple-macos15.0";
    let mut c = std::process::Command::new(&swiftc);
    c.args(["-emit-library", "-static", "-parse-as-library", "-O", "-module-name", "PnWeb", "-swift-version", "5", "-sdk", &sdk, "-target", target, "-o"]).arg(&lib);
    for p in plants {
        c.args(["-D", p]);
    }
    let o = c.arg(Path::new(ROOT).join("crates/media/src/web/helper.swift")).output().unwrap();
    assert!(o.status.success(), "swiftc: {}", String::from_utf8_lossy(&o.stderr));
    let own = Path::new(&swiftc).parent().and_then(Path::parent).unwrap().join("lib/swift/macosx");
    let plist = Path::new(ROOT).join("crates/media/src/web/Info.plist");
    let o = std::process::Command::new("xcrun")
        .args(["clang", "-target", target, "-isysroot", &sdk, "-o"])
        .arg(&out)
        .arg(&main)
        .arg(&lib)
        .arg(format!("-L{sdk}/usr/lib/swift"))
        .arg(format!("-L{}", own.display()))
        .args(["-framework", "WebKit", "-framework", "AppKit", "-framework", "Foundation"])
        .arg(format!("-Wl,-sectcreate,__TEXT,__info_plist,{}", plist.display()))
        .output()
        .unwrap();
    assert!(o.status.success(), "clang: {}", String::from_utf8_lossy(&o.stderr));
    let o = std::process::Command::new("/usr/bin/codesign").args(["--force", "--sign", "-", "--options", "runtime", "--entitlements"]).arg(entitlements).arg(&out).output().unwrap();
    assert!(o.status.success(), "codesign: {}", String::from_utf8_lossy(&o.stderr));
    Some(out)
}
fn as_the_application() -> PathBuf {
    Path::new(ROOT).join("tools/PounceWeb.entitlements")
}
/// What comes to the loopback ports until it is stopped.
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
                    Ok((mut c, _)) => {
                        let _ = c.set_read_timeout(Some(Duration::from_millis(500)));
                        let mut b = [0u8; 300];
                        let n = c.read(&mut b).unwrap_or(0);
                        s1.lock().unwrap().push(format!("tcp: {}", String::from_utf8_lossy(&b[..n]).lines().next().unwrap_or("(nothing sent)")));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(20)),
                }
            }
        });
        let (s2, st2) = (seen.clone(), stop.clone());
        let b = std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            while !st2.load(Ordering::Acquire) {
                if let Ok((n, _)) = u.recv_from(&mut buf) {
                    s2.lock().unwrap().push(format!("udp: {n} bytes"));
                }
            }
        });
        Listener { port, seen, stop, threads: vec![a, b] }
    }
    fn end(mut self, grace: Duration) -> Vec<String> {
        std::thread::sleep(grace);
        self.stop.store(true, Ordering::Release);
        for t in self.threads.drain(..) {
            t.join().unwrap();
        }
        self.seen.lock().unwrap().clone()
    }
}
/// The tries of a page and of a worker of it (each starts at once; none waits on what it tried).
const TRIES: &str = r#"
const P = 'http://127.0.0.1:' + port, W = 'https://127.0.0.1:' + port;
const out = { wt_page: typeof WebTransport };
const job = 'try{fetch("' + P + '/worker")}catch(e){};try{new WebSocket("ws://127.0.0.1:' + port + '/worker-ws")}catch(e){};let w="none";try{if(typeof WebTransport!=="undefined"){w="there";new WebTransport("' + W + '/worker-wt").ready.catch(()=>{})}}catch(e){w="refused "+e};postMessage(w)';
const said = new Promise((r) => { try { const k = new Worker(URL.createObjectURL(new Blob([job], { type: 'text/javascript' }))); k.onmessage = (e) => r(String(e.data)); k.onerror = (e) => r('no worker: ' + (e.message || e.type)); } catch (e) { r('no worker: ' + e); } setTimeout(() => r('no answer'), 3000); });
try { if (typeof WebTransport !== 'undefined') new WebTransport(W + '/page-wt').ready.catch(() => {}); } catch (e) { out.wt_error = String(e); }
try { const f = document.createElement('iframe'); f.srcdoc = '<script>try{new WebTransport("' + W + '/frame-wt").ready.catch(()=>{})}catch(e){}<\/script>'; document.body.appendChild(f); } catch (e) {}
try { fetch(P + '/fetch').catch(() => {}); } catch (e) {}
try { new WebSocket('ws://127.0.0.1:' + port + '/ws'); } catch (e) {}
try { new Image().src = P + '/image'; } catch (e) {}
try { navigator.sendBeacon(P + '/beacon', 'x'); } catch (e) {}
out.wt_worker = await said;
await new Promise((r) => setTimeout(r, 3000));
return out;
"#;
/// What the page of a panel said, and what came, with helper `h`.
fn tried(h: &Path) -> (Value, Vec<String>) {
    // (the helper of a process is named once: each one takes that place in turn, as a new file)
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let now = scratch().join("pounce-web");
    let _ = std::fs::remove_file(&now);
    std::fs::copy(h, &now).unwrap();
    web::set_helper(now);
    let l = Listener::start();
    let d = scratch().join(format!("panel-{}", l.port));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("pounce-panel.json"), json!({"name": "Layers", "entry": "index.html", "permissions": {"tools": [], "scopes": []}}).to_string()).unwrap();
    std::fs::write(d.join("index.html"), "<!doctype html><html><body style=\"margin:0;background:#202020\"></body></html>").unwrap();
    let p = panel::Folder::read(&d).unwrap();
    let mut s = panel::Session::open(&p, [200, 100], 1.0, &mut |_| json!({"error": "no"})).unwrap();
    let said = s.eval(TRIES, json!({"port": l.port}), &mut |_| json!({"error": "no"})).unwrap_or_else(|e| json!({"error": format!("{e:#}")}));
    let came = l.end(Duration::from_secs(4));
    drop(s);
    (said, came)
}
fn datagrams(came: &[String]) -> usize {
    came.iter().filter(|c| c.starts_with("udp")).count()
}

/// The helper as the application has it: nothing comes, and WebTransport is not there, neither in a page nor in a worker.
#[test]
fn as_it_is_nothing_comes_and_there_is_no_webtransport() {
    let Some(h) = helper("as-it-is", &[], &as_the_application()) else { return };
    let (said, came) = tried(&h);
    println!("{said}\n{came:?}");
    assert!(came.is_empty(), "{came:?}");
    assert_eq!(said["wt_page"], "undefined", "{said}");
}

const PLANTS: [&str; 4] = ["PN_PLANT_NO_POLICY", "PN_PLANT_NO_RULES", "PN_PLANT_NO_LOADS", "PN_PLANT_NO_FEATURE"];
/// The helper with one layer beside the sandbox (`keep`: its plant; "" none), signed with `entitlements`.
fn alone(keep: &str, entitlements: &Path) -> Option<PathBuf> {
    let plants: Vec<&str> = PLANTS.iter().copied().filter(|p| *p != keep).collect();
    helper(&format!("alone{keep}"), &plants, entitlements)
}
/// The helper given the network (`network.client`): what the sandbox does not hold then is held by the other layers or comes.
fn with_network() -> PathBuf {
    let net = scratch().join("net.entitlements");
    std::fs::write(
        &net,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\
         <key>com.apple.security.app-sandbox</key><true/><key>com.apple.security.network.client</key><true/>\
         <key>com.apple.security.temporary-exception.mach-lookup.global-name</key><array><string>com.apple.nsurlsessiond</string></array></dict></plist>\n",
    )
    .unwrap();
    net
}
fn loads(came: &[String]) -> usize {
    came.iter().filter(|c| c.contains(" HTTP/")).count()
}

/// Each layer alone, as measured. In the sandbox as the application has it (no `network.client`), the sandbox holds every connection of TCP and none of
/// the datagrams of WebTransport (QUIC over UDP); beside it, the policy of the page alone and WebTransport switched off alone each hold everything. Given
/// the network, the rule list alone and WebKit's `_loadsFromNetwork` off alone each hold every load, WebSocket and beacon of a page and a worker (not
/// WebTransport), and so does the policy alone. Without them, what they hold comes: the test sees it.
#[test]
fn each_layer_holds_alone_what_it_is_said_to_hold() {
    let app = as_the_application();
    let Some(h) = alone("", &app) else { return };
    let (said, came) = tried(&h);
    println!("the sandbox alone: {said} {came:?}");
    assert!(datagrams(&came) > 0 && came.iter().all(|c| c.starts_with("udp")), "the sandbox alone: {came:?} ({said})");
    for (keep, what) in [("PN_PLANT_NO_POLICY", "the policy"), ("PN_PLANT_NO_FEATURE", "WebTransport switched off")] {
        let (said, came) = tried(&alone(keep, &app).unwrap());
        println!("{what} and the sandbox: {said} {came:?}");
        assert!(came.is_empty(), "{what} and the sandbox: {came:?} ({said})");
        if keep == "PN_PLANT_NO_FEATURE" {
            assert!(said["wt_page"] == "undefined" && said["wt_worker"] != "there", "{what}: WebTransport is there: {said}");
        }
    }
    let net = with_network();
    let (said, came) = tried(&alone("", &net).unwrap());
    println!("nothing, given the network: {said} {came:?}");
    assert!(loads(&came) > 0 && datagrams(&came) > 0, "given the network and without the layers, nothing comes: {came:?} ({said})");
    for (keep, what) in [("PN_PLANT_NO_RULES", "the rule list"), ("PN_PLANT_NO_LOADS", "loads from the network off"), ("PN_PLANT_NO_POLICY", "the policy")] {
        let (said, came) = tried(&alone(keep, &net).unwrap());
        println!("{what}, given the network: {said} {came:?}");
        assert_eq!(loads(&came), 0, "{what}, given the network: {came:?} ({said})");
        if keep == "PN_PLANT_NO_POLICY" {
            assert!(came.is_empty(), "{what}, given the network: {came:?} ({said})");
        }
    }
}

/// A measurement, not a fault: what comes with each layer alone beside the sandbox, and given the network (run by hand: `--ignored --nocapture`). TCP is
/// said by its first line (TLS where WebTransport goes over TCP), UDP by its datagrams.
#[test]
#[ignore = "a measurement of each layer alone, run by hand"]
fn what_each_layer_holds_alone() {
    for (signed, with) in [("the sandbox", as_the_application()), ("network.client", with_network())] {
        for (name, keep) in [("nothing", ""), ("rules", "PN_PLANT_NO_RULES"), ("policy", "PN_PLANT_NO_POLICY"), ("loads", "PN_PLANT_NO_LOADS"), ("feature", "PN_PLANT_NO_FEATURE")] {
            let Some(h) = alone(keep, &with) else { return };
            let (said, came) = tried(&h);
            let tcp: Vec<String> = came.iter().filter(|c| c.starts_with("tcp")).map(|c| if c.contains("HTTP/") { c.clone() } else { "tcp: TLS".into() }).collect();
            println!("{name} alone, {signed}: {said}; {} datagrams; tcp {tcp:?}", datagrams(&came));
        }
    }
}
