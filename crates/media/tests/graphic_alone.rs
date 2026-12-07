//! b-mend62 , title-html: a frame of a graphic is made of its fields, its actions and its time, and of nothing else: not of the Mac's clock,
//! its time zone or language, of chance, or of what the page kept of the frames before. The helper is signed as the application has it; nothing reaches the network.
use pn_media::web::{self, Ask, Template};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
fn scratch() -> &'static Path {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("pn-graphic-alone-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    })
}
fn helper() {
    static P: OnceLock<PathBuf> = OnceLock::new();
    let p = P.get_or_init(|| {
        let p = scratch().join("pounce-web");
        std::fs::copy(env!("CARGO_BIN_EXE_pounce-web"), &p).unwrap();
        let o = std::process::Command::new("/usr/bin/codesign").args(["--force", "--sign", "-", "--options", "runtime", "--entitlements"]).arg(Path::new(ROOT).join("tools/PounceWeb.entitlements")).arg(&p).output().unwrap();
        assert!(o.status.success(), "codesign: {}", String::from_utf8_lossy(&o.stderr));
        p
    });
    web::set_helper(p.clone());
}
/// One at a time: they share the helper.
static ONE: Mutex<()> = Mutex::new(());
/// A template of these files, of which `graphic.mjs` is its module.
fn template(name: &str, files: &[(&str, &[u8])]) -> Template {
    let d = scratch().join(name);
    std::fs::create_dir_all(&d).unwrap();
    for (f, b) in files {
        std::fs::write(d.join(f), b).unwrap();
    }
    std::fs::write(d.join("g.ograf.json"), json!({"id": name, "name": name, "main": "graphic.mjs", "supportsRealTime": false, "supportsNonRealTime": true}).to_string()).unwrap();
    Template::read(&d).unwrap()
}
/// A module whose element fills itself in `goToTime`, the last thing before its picture is taken.
fn late(go: &str) -> String {
    module("", "").replace("async goToTime() {", &format!("async goToTime() {{ {go};"))
}
/// A module whose element fills itself in `load` as `load` says (`this` is the element, which covers the page).
fn module(head: &str, load: &str) -> String {
    format!("{head}\nexport default class C extends HTMLElement {{\n async load() {{ this.style.cssText = 'position:absolute;inset:0;display:block'; {load}; return {{ statusCode: 200 }}; }}\n async dispose() {{}}\n async setActionsSchedule() {{}}\n async goToTime() {{ return {{ statusCode: 200 }}; }}\n}}\n")
}
/// A graphic whose colour is a hash of the text that `say` gives.
fn says(name: &str, head: &str, say: &str) -> Template {
    let head = format!("{head}\nconst hash = (s) => {{ let h = 2166136261; for (const c of String(s)) h = Math.imul(h ^ c.charCodeAt(0), 16777619); return h >>> 0; }};");
    let load = format!("const h = hash(await (async () => {{ {say} }})()); this.style.background = `rgb(${{h & 255}},${{(h >> 8) & 255}},${{(h >> 16) & 255}})`");
    template(name, &[("graphic.mjs", module(&head, &load).as_bytes())])
}
fn draw(t: &Template, ms: f64, size: [u32; 2]) -> Vec<u8> {
    web::frame(t, &Ask { data: json!({}), schedule: json!([]), t: ms, size, zoom: 1.0, rate: 25.0 }).unwrap_or_else(|e| panic!("{}: {e:#}", t.name))
}
fn first(t: &Template, ms: f64) -> [u8; 4] {
    draw(t, ms, [16, 16])[..4].try_into().unwrap()
}
/// Frame 0 of each, again after another one, and in a new helper: what each gave.
fn again(all: &[&Template]) -> Vec<Vec<[u8; 4]>> {
    let mut out: Vec<Vec<[u8; 4]>> = all.iter().map(|t| vec![first(t, 0.0), first(t, 0.0)]).collect();
    all.iter().for_each(|t| drop(first(t, 400.0)));
    all.iter().zip(&mut out).for_each(|(t, o)| o.push(first(t, 0.0)));
    web::leave();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    all.iter().zip(&mut out).for_each(|(t, o)| o.push(first(t, 0.0)));
    web::leave();
    out
}

/// Whatever a page reads the clock with, whatever it takes chance from, and whatever it keeps: frame 0 is one picture.
#[test]
fn a_frame_is_one_picture_whatever_the_graphic_reads_and_keeps() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    helper();
    let all = [
        ("intl-parts", "", "return new Intl.DateTimeFormat('en', { timeStyle: 'medium', dateStyle: 'short' }).formatToParts().map((p) => p.value).join('')"),
        ("locale-time", "", "return new Date().toLocaleString() + new Date().toLocaleTimeString([], { fractionalSecondDigits: 3 })"),
        ("constructor", "", "return new (new Date().constructor)().getTime() + ' ' + new (class extends Date {})().getTime() + ' ' + Reflect.construct(Date, []).getTime()"),
        ("performance", "", "return Performance.prototype.now.call(performance) + ' ' + performance.mark('a').startTime + ' ' + performance.measure('b').duration + ' ' + performance.timeOrigin + ' ' + performance.timing.navigationStart + ' ' + JSON.stringify(performance.getEntries())"),
        ("event", "", "return await new Promise((r) => { this.addEventListener('x', (e) => r(e.timeStamp)); this.dispatchEvent(new Event('x')); })"),
        ("animation", "", "const a = this.animate([{ opacity: 1 }, { opacity: 1 }], 1000); return document.timeline.currentTime + ' ' + a.startTime + ' ' + a.currentTime"),
        ("modified", "", "return document.lastModified"),
        ("page", "", "globalThis.n = (globalThis.n || 0) + 1; return globalThis.n"),
        ("storage", "", "const n = (s) => { s.n = +(s.n || 0) + 1; return s.n; }; window.name += 'x'; return [n(localStorage), n(sessionStorage), window.name].join(' ')"),
        ("cookie", "", "document.cookie = 'n=' + (document.cookie.length + 1); return document.cookie"),
        ("history", "", "history.replaceState({ n: ((history.state || {}).n || 0) + 1 }, ''); return JSON.stringify(history.state)"),
        ("elements", "customElements.define('my-part', class extends HTMLElement {});", "return String(customElements.get('my-part') !== undefined)"),
        ("frame", "", "const f = document.createElement('iframe'); this.append(f); const w = f.contentWindow; return w.Date.now() + ' ' + w.Math.random() + ' ' + w.performance.now()"),
        ("display", "", "return [screen.width, screen.height, screen.availHeight, outerWidth, navigator.hardwareConcurrency, matchMedia('(prefers-color-scheme: dark)').matches].join(' ')"),
    ];
    let mut made: Vec<Template> = all.iter().map(|(n, h, s)| says(n, h, s)).collect();
    // a module of a module, with a seed of its own
    made.push(template("deep", &[("graphic.mjs", module("import { n } from './part.mjs';", "this.style.background = `rgb(${n() * 40},0,0)`").as_bytes()), ("part.mjs", b"let k = 0; export const n = () => ++k;")]));
    // chance in styles
    made.push(template("css-random", &[("graphic.mjs", module("", "const s = document.createElement('style'); s.textContent = 'c-c{background:rgb(random(0,255) random(0,255) 9)}'; document.head.append(s); this.append(Object.assign(document.createElement('c-c'), { style: 'position:absolute;inset:0;display:block' }))").as_bytes())]));
    let got = again(&made.iter().collect::<Vec<_>>());
    let bad: Vec<String> = made.iter().zip(&got).filter(|(_, v)| v.iter().any(|x| *x != v[0])).map(|(t, v)| format!("{}: {v:?}", t.name)).collect();
    assert!(bad.is_empty(), "frame 0, four times:\n{}", bad.join("\n"));
}
/// What a frame says of the time, the zone and the language is what it says on every Mac.
#[test]
fn the_time_the_zone_and_the_language_are_the_same_on_every_mac() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    helper();
    let mut bad = vec![];
    for (i, (say, want)) in [
        ("Date()", "Thu Jan 01 2026 00:00:00 GMT+0000 (Coordinated Universal Time)"),
        ("new Date().toISOString()", "2026-01-01T00:00:00.000Z"),
        ("new Date(2026, 5, 7, 8, 9).toISOString()", "2026-06-07T08:09:00.000Z"),
        ("new Date().getTimezoneOffset()", "0"),
        ("Intl.DateTimeFormat().resolvedOptions().timeZone", "UTC"),
        ("Intl.DateTimeFormat().resolvedOptions().locale", "en-US"),
        ("navigator.language", "en-US"),
        ("new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', second: '2-digit' }).format()", "00:00:00"),
        ("(1234567.5).toLocaleString()", "1,234,567.5"),
        ("new Date() instanceof Date && typeof Date() === 'string' && Date.length === 7 && new Date(0).getTime() === 0", "true"),
        ("performance.now() + ' ' + document.timeline.currentTime", "0 0"),
    ]
    .into_iter()
    .enumerate()
    {
        let (a, b) = (says(&format!("said-{i}"), "", &format!("return {say}")), says(&format!("want-{i}"), "", &format!("return {want:?}")));
        if first(&a, 0.0) != first(&b, 0.0) {
            bad.push(format!("{say} is not {want}"))
        }
    }
    web::leave();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// A page that has drawn nothing has its pictures and its animations at the first frame that it draws: pictures of styles (in a tree that nobody can look
/// into, too), animations of styles, of scripts and of SVG at the time of the frame.
#[test]
fn a_new_page_draws_its_pictures_and_animations_at_once() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    helper();
    let mut red = vec![];
    {
        let img = pn_media::Image { w: 1600, h: 1600, px: vec![[1.0, 0.0, 0.0, 1.0]; 1600 * 1600], color_space: "srgb".into() };
        red.extend(pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0).unwrap());
    }
    let picture = |name: &str, load: &str| template(name, &[("graphic.mjs", late(load).as_bytes()), ("red.png", &red)]);
    let pictures = [
        picture("style", "this.style.background = 'url(/red.png)'"),
        picture("shadow", "this.attachShadow({ mode: 'closed' }).innerHTML = `<style>div{position:absolute;inset:0;background:url(/red.png)}</style><div></div>`"),
        picture("shadow-img", "this.attachShadow({ mode: 'open' }).innerHTML = `<img src=\"/red.png\" style=\"position:absolute;inset:0\">`"),
        picture("before", "const s = document.createElement('style'); s.textContent = 'pounce-ograf-graphic::before{content:\"\";position:absolute;inset:0;background:url(/red.png)}'; document.head.append(s)"),
        picture("svg-image", "this.innerHTML = `<svg width=16 height=16 style=\"position:absolute;inset:0\"><image href=\"/red.png\" width=16 height=16 /></svg>`"),
    ];
    let mut bad = vec![];
    for t in &pictures {
        for n in 0..3 {
            let px = first(t, 40.0 * n as f64);
            if px[0] < 250 || px[1] > 5 || px[3] < 250 {
                bad.push(format!("{}, frame {n}: {px:?}", t.name))
            }
        }
    }
    // (from black to white in a second: half of it at half)
    let moving = [
        template("css-animation", &[("graphic.mjs", module("", "this.innerHTML = `<style>@keyframes k{from{background:rgb(0,0,0)}to{background:rgb(200,200,200)}}.d{position:absolute;inset:0;animation:k 1s linear both}</style><div class=d></div>`").as_bytes())]),
        template("script-animation", &[("graphic.mjs", module("", "this.animate([{ background: 'rgb(0,0,0)' }, { background: 'rgb(200,200,200)' }], { duration: 1000, fill: 'both' })").as_bytes())]),
        template("svg-animation", &[("graphic.mjs", module("", "this.innerHTML = `<svg width=16 height=16 style=\"position:absolute;inset:0\"><rect width=16 height=16 fill=\"rgb(0,0,0)\"><animate attributeName=fill from=\"rgb(0,0,0)\" to=\"rgb(200,200,200)\" dur=1s fill=freeze /></rect></svg>`").as_bytes())]),
    ];
    for t in &moving {
        let got: Vec<u8> = [0.0, 500.0, 900.0, 500.0].iter().map(|ms| first(t, *ms)[0]).collect();
        let want = [0u8, 100, 180, 100];
        if got.iter().zip(want).any(|(a, b)| a.abs_diff(b) > 4) {
            bad.push(format!("{}: {got:?} at 0, 500, 900 and 500 ms, not {want:?}", t.name))
        }
    }
    web::leave();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// How long a frame of the lower third takes (run by hand: `--ignored --nocapture`).
#[test]
#[ignore = "a measurement, run by hand"]
fn how_long_frames_take() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    helper();
    let t = Template::read(&Path::new(ROOT).join("crates/media/tests/web/lower-third")).unwrap();
    let ask = |ms: f64| Ask { data: json!({"name": "Ada"}), schedule: json!([{"timestamp": 0, "action": {"type": "playAction", "params": {}}}]), t: ms, size: [1920, 1080], zoom: 1.0, rate: 25.0 };
    web::frame(&t, &ask(0.0)).unwrap();
    let b = std::time::Instant::now();
    for i in 0..100 {
        web::frame(&t, &ask(40.0 * i as f64)).unwrap();
    }
    println!("{:.1} ms a frame of 1920×1080", b.elapsed().as_secs_f64() * 10.0);
    web::leave();
}
