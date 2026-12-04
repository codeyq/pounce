//! play-render-cache, per clip, node, effect and track: what each of them makes is kept by itself, what comes after it is changed and drawn on the kept one, and
//! what was made of something else is never shown. play-cache-manager: the formats in which kept pictures are written.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::cache::Mode;
use pn_engine::playback::ViewSettings;
use pn_model::*;
use pn_render::{Plan, Quality, RenderOpts};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
const W: u32 = 320;
const H: u32 = 180;
struct Kit {
    a: Arc<App>,
    dir: PathBuf,
    _home: pn_base::Home,
}
impl Drop for Kit {
    fn drop(&mut self) {
        self.a.engine.shutdown(false);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Kit {
    /// Two recordings on two tracks: clip on V1 with four nodes and four effects, one on V2 that is half of the frame. None: no ffmpeg.
    fn film(name: &str) -> Option<Kit> {
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pn-parts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("cache")).unwrap();
        let k = Kit { a: App::new(Engine::with(Document::new(Project { uuid: new_uuid(), ..Default::default() }))), dir: dir.canonicalize().unwrap(), _home };
        k.a.engine.cache.pretend(|s| {
            s.mode = Mode::Manual;
            s.scale = pn_engine::cache::Scale::Full;
            s.folder = k.dir.join("cache").to_string_lossy().into_owned();
        });
        for (f, src) in [("a.mov", "testsrc2"), ("b.mov", "mandelbrot")] {
            let src = format!("{src}=size={W}x{H}:rate=25,trim=end_frame=60,format=gbrp10le,scale=out_color_matrix=bt709:out_range=tv,format=yuv422p10le,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709");
            let ok = Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-c:v", "prores_ks", "-profile:v", "3", "-threads", "4"]).arg(k.dir.join(f)).status();
            if !ok.is_ok_and(|s| s.success()) {
                pn_base::skips::missing("ffmpeg");
                return None;
            }
        }
        k.ok("media_import", json!({"paths": [k.dir.join("a.mov"), k.dir.join("b.mov")]}));
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H], "video_tracks": 2}));
        k.ok("place", json!({"source": {"media": "a.mov", "in": 0.2, "out": 1.4}, "at": "0", "mode": "overwrite", "track": "V1"}));
        k.ok("place", json!({"source": {"media": "b.mov", "in": 0.2, "out": 1.0}, "at": "0.2", "mode": "overwrite", "track": "V2"}));
        // files that have rested
        std::thread::sleep(Duration::from_millis(2500));
        Some(k)
    }
    fn run(&self, tool: &str, v: Value) -> Result<Value> {
        pn_gpu::autorelease(|| self.a.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, v)).map(|o| o.json)
    }
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.run(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}"))
    }
    fn seq(&self) -> SequenceRef {
        self.a.project().active().unwrap().clone()
    }
    fn clip(&self, track: usize) -> ClipRef {
        self.seq().video[track].clips[0].clone()
    }
    fn node(&self, c: Id, values: Value) -> Id {
        let n = self.ok("grade_node", json!({"op": "add", "clip": format!("clip:{c}")}))["node"].as_u64().unwrap();
        self.ok("param_set", json!({"target": format!("node:{c}/{n}"), "values": values}));
        n
    }
    fn fx(&self, c: Id, kind: &str, values: Value) -> Id {
        self.ok("fx", json!({"op": "add", "target": format!("clip:{c}"), "type": kind, "values": values}));
        self.a.project().active().unwrap().clip(c).unwrap().fx.last().unwrap().id
    }
    fn opts(&self) -> RenderOpts {
        RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(W, H) }
    }
    fn plan(&self, f: i64) -> Plan {
        let p = self.a.project();
        let s = self.seq();
        Plan::build(&p, &s, R.from_frame(f), &self.opts())
    }
    /// What would be shown with what is kept of its parts; None: nothing is.
    fn on_parts(&self, f: i64) -> Option<Plan> {
        self.a.engine.cache.with_parts(&self.plan(f), &ViewSettings { w: W, h: H, quality: Quality::High, ..Default::default() })
    }
    fn draw(&self, p: &Plan) -> pn_engine::Picture {
        let mut q = p.clone();
        q.opts.exact = true;
        pn_gpu::autorelease(|| self.a.engine.picture(&q).unwrap())
    }
    fn files(&self) -> Vec<(PathBuf, u64)> {
        let sub = std::fs::read_dir(self.a.engine.cache.store().dir()).into_iter().flatten().flatten();
        sub.flat_map(|e| std::fs::read_dir(e.path()).into_iter().flatten().flatten()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "pnpic")).map(|p| (p.clone(), std::fs::metadata(&p).unwrap().len())).collect()
    }
    fn keep(&self, of: &str) -> Value {
        let o = self.ok("cache", json!({"op": "keep", "of": [of], "timeout": 25}));
        assert!(o["failed"] == 0 && o["rendered"].as_i64().unwrap() + o["were_there"].as_i64().unwrap() > 0, "{of}: {o}");
        o
    }
    fn let_go(&self, of: &str) -> Value {
        self.ok("cache", json!({"op": "let_go", "of": [of]}))
    }
}
/// The largest difference of two pictures, of all channels, as they are seen: between black and white. (Beyond white the steps of half floats are coarser than
/// those of 10 bits; and what is nearer to black than two steps of 8 bits is black: light there is a millionth, which is what a float of a colour beyond the gamut leaves of it.)
fn off(a: &pn_media::Image, b: &pn_media::Image) -> f32 {
    assert_eq!((a.w, a.h), (b.w, b.h));
    let of = |v: f32| (v - 2.0 / 255.0).clamp(0.0, 1.0 - 2.0 / 255.0);
    a.px.iter().zip(&b.px).flat_map(|(x, y)| (0..4).map(|i| (of(x[i]) - of(y[i])).abs())).fold(0.0, f32::max)
}
/// A step of 10 bits.
const LSB: f32 = 1.0 / 1023.0;
/// Every kind of part: the picture that is drawn on it is the picture that is drawn without, within half a step of 8 bits, also when what comes after it has been changed;
/// and the work behind it is not done. When what it was made of has been changed, it is not shown.
#[test]
fn a_part_is_kept_and_what_comes_after_it_is_changed() {
    let Some(k) = Kit::film("kinds") else { return };
    let (a, b) = (k.clip(0).id, k.clip(1).id);
    k.ok("param_set", json!({"target": format!("clip:{b}"), "values": {"zoom": [0.5, 0.5], "rotation": 12, "opacity": 80}}));
    k.ok("param_set", json!({"target": format!("clip:{a}"), "values": {"rotation": 5, "zoom": [1.2, 1.2]}}));
    let n1 = k.node(a, json!({"nr_luma": 30, "nr_chroma": 30}));
    let n2 = k.node(a, json!({"exposure": 0.3, "saturation": 1.3}));
    let f1 = k.fx(a, "gaussian_blur", json!({"radius": 4}));
    let f2 = k.fx(a, "vignette", json!({}));
    let f3 = k.fx(a, "film_grain", json!({}));
    let expo = |n: Id, v: f64| k.ok("param_set", json!({"target": format!("node:{a}/{n}"), "values": {"exposure": v}}));
    let blur = |v: f64| k.ok("param_set", json!({"target": format!("fx:{f1}"), "values": {"radius": v}}));
    let opacity = |c: Id, v: f64| k.ok("param_set", json!({"target": format!("clip:{c}"), "values": {"opacity": v}}));
    // (address, what is changed behind it, what is changed before it, whether a recording has to be decoded for it)
    type Do<'x> = Box<dyn Fn() + 'x>;
    let cases: Vec<(String, Vec<Do>, Vec<Do>, i64)> = vec![
        // (b-mend14: a node is kept by itself where no effect of its clip works behind it: they are off while it is)
        (format!("node:{a}/{n1}"), vec![Box::new(|| drop(expo(n2, 0.6))), Box::new(|| drop(opacity(a, 70.0)))], vec![Box::new(|| drop(expo(n1, 0.2)))], 10),
        (format!("node:{a}/{n2}"), vec![Box::new(|| drop(opacity(a, 85.0)))], vec![Box::new(|| drop(expo(n1, 0.1))), Box::new(|| drop(expo(n2, 0.25)))], 10),
        (format!("fx:{f1}"), vec![Box::new(|| drop(k.ok("param_set", json!({"target": format!("fx:{f2}"), "values": {"amount": 0.2}})))), Box::new(|| drop(opacity(a, 60.0)))], vec![Box::new(|| drop(blur(5.0))), Box::new(|| drop(expo(n2, 0.4)))], 10),
        (format!("fx:{f2}"), vec![Box::new(|| drop(k.ok("fx", json!({"op": "disable", "fx": format!("fx:{f3}")}))))], vec![Box::new(|| drop(blur(2.0)))], 10),
        (format!("clip:{b}"), vec![Box::new(|| drop(opacity(b, 50.0))), Box::new(|| drop(opacity(a, 90.0))), Box::new(|| drop(expo(n2, 0.1)))], vec![Box::new(|| drop(k.ok("param_set", json!({"target": format!("clip:{b}"), "values": {"rotation": 14}}))))], 10),
        (format!("clip:{a}"), vec![Box::new(|| drop(opacity(a, 45.0))), Box::new(|| drop(opacity(b, 30.0)))], vec![Box::new(|| drop(blur(6.0)))], 2),
        ("track:V2".into(), vec![Box::new(|| drop(expo(n2, 0.5))), Box::new(|| drop(opacity(a, 100.0)))], vec![Box::new(|| drop(opacity(b, 100.0)))], 10),
    ];
    let effects = |on: bool| for f in [f1, f2, f3] { k.ok("fx", json!({"op": if on { "enable" } else { "disable" }, "fx": format!("fx:{f}")})); };
    for (of, behind, before, f) in cases {
        let node = of.starts_with("node:");
        if node {
            let e = format!("{:#}", k.run("cache", json!({"op": "keep", "of": [of]})).unwrap_err());
            assert!(e.contains("cannot be kept by itself"), "{of}: {e}");
            effects(false)
        }
        assert!(k.on_parts(f).is_none(), "{of}: nothing is kept of it");
        let live = k.draw(&k.plan(f));
        k.keep(&of);
        let s = k.ok("cache", json!({"op": "status"}));
        let mine = s["parts"].as_array().unwrap().iter().find(|x| x["of"] == json!(of)).unwrap_or_else(|| panic!("{of}: {s}"));
        assert!(mine["frames"].as_i64().unwrap() >= 20 && mine["frames"] == mine["kept"] && mine["why"].is_null(), "{of}: {mine}");
        let check = |what: &str| {
            let p = k.on_parts(f).unwrap_or_else(|| panic!("{of}: {what}: it is not found"));
            let (x, y) = (k.draw(&k.plan(f)), k.draw(&p));
            let d = off(&x.image, &y.image);
            assert!(d <= 2.0 * LSB, "{of}: {what}: {} steps of 10 bits off", d / LSB);
            // and it is made of it: less is decoded, or less is drawn
            let less = p.all_needs().len() < k.plan(f).all_needs().len() || y.info.passes < x.info.passes;
            assert!(less, "{of}: {what}: {} and {} passes", y.info.passes, x.info.passes);
            x
        };
        let x = check("as it is");
        assert!(off(&x.image, &live.image) == 0.0);
        for (n, change) in behind.iter().enumerate() {
            change();
            let y = check(&format!("change {n} behind it"));
            assert!(off(&x.image, &y.image) > 4.0 * LSB, "{of}: change {n} is seen");
        }
        // what it was made of is another one now: never shown
        for (n, change) in before.iter().enumerate() {
            k.keep(&of);
            assert!(k.on_parts(f).is_some());
            change();
            assert!(k.on_parts(f).is_none(), "{of}: change {n} of what it is made of: the old one is found");
            assert!(k.a.engine.doc.undo());
            assert!(k.on_parts(f).is_some(), "{of}: an undo finds it again");
        }
        let r = k.let_go(&of);
        assert!(r["removed"].as_i64().unwrap() > 0 && r["parts"].as_array().unwrap().is_empty(), "{of}: {r}");
        assert!(k.on_parts(f).is_none(), "{of}");
        if node {
            effects(true)
        }
    }
    // what has no picture of its own, and why
    k.ok("track", json!({"op": "add", "kind": "video", "name": "over"}));
    k.ok("place", json!({"source": {"kind": "adjustment", "duration": "1"}, "at": "0", "mode": "overwrite", "track": "V3"}));
    let over = k.seq().video[2].clips[0].id;
    let seq = k.seq().id;
    for (of, says) in [(format!("clip:{over}"), "no picture of its own"), ("track:A1".into(), "A1"), (format!("node:{seq}/1"), "node"), ("fx:9999".into(), "9999"), ("media:1".into(), "media:1")] {
        let e = format!("{:#}", k.run("cache", json!({"op": "keep", "of": [of]})).unwrap_err());
        assert!(e.contains(says), "{of}: {e}");
    }
    let e = format!("{:#}", k.run("cache", json!({"op": "keep"})).unwrap_err());
    assert!(e.contains("of"), "{e}");
    // a track with an adjustment clip is kept as a whole picture alone
    let o = k.ok("cache", json!({"op": "keep", "of": ["track:V3"], "timeout": 5}));
    assert_eq!(o["rendered"], 0, "{o}");
    let s = k.ok("cache", json!({"op": "status"}));
    assert!(s["parts"][0]["why"].as_str().unwrap().contains("by itself"), "{s}");
}
/// In the background, in the modes that keep anything; what another process or a full disk does is seen; a render never looks at any of it.
#[test]
fn parts_are_kept_in_the_background_and_renders_do_not_look() {
    let Some(k) = Kit::film("background") else { return };
    let a = k.clip(0).id;
    k.node(a, json!({"nr_luma": 20}));
    let f1 = k.fx(a, "gaussian_blur", json!({"radius": 4}));
    let of = format!("fx:{f1}");
    let cache = &k.a.engine.cache;
    let still = |name: &str, kept: bool| -> Vec<u8> {
        let out = k.dir.join(name);
        let o = k.ok("render", json!({"op": "add", "path": out, "from": "10f", "to": "11f", "settings": {"kind": "still", "image_format": "png16", "use_kept": kept}}));
        let s = k.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 25}));
        assert_eq!(s["state"], "done", "{s}");
        std::fs::read(out).unwrap()
    };
    let was = still("before.png", false);
    // chosen while it is off: nothing happens
    cache.pretend(|s| s.mode = Mode::Off);
    let o = k.ok("cache", json!({"op": "keep", "of": [of]}));
    assert!(o["note"].as_str().unwrap().contains("off") && k.files().is_empty(), "{o}");
    // by itself, as soon as somebody looks at the timeline
    k.a.engine.background.pretend(Some((0, false, false)));
    let seq = k.seq().id;
    cache.run();
    cache.pretend(|s| s.mode = Mode::Manual);
    cache.see(seq, Some((W, H)), false, 0, true);
    let t = Instant::now();
    while k.files().len() < 30 && t.elapsed() < Duration::from_secs(90) {
        cache.see(seq, Some((W, H)), false, 0, true);
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(k.files().len(), 30, "its pictures, and no others");
    // what the list says is what the disk holds, and they are those of the project
    let l = k.ok("cache", json!({"op": "list"}));
    let bytes: u64 = k.files().iter().map(|f| f.1).sum();
    assert_eq!((l["pictures"]["pictures"].as_u64(), l["pictures"]["bytes"].as_u64(), l["projects"][0]["pictures"].as_u64()), (Some(30), Some(bytes), Some(30)), "{l}");
    assert!(k.on_parts(10).is_some());
    // in smart mode, too; off shows nothing that is kept
    cache.pretend(|s| s.mode = Mode::Smart);
    assert!(k.on_parts(10).is_some());
    cache.pretend(|s| s.mode = Mode::Off);
    assert!(k.on_parts(10).is_none());
    cache.pretend(|s| s.mode = Mode::Manual);
    // another process spoils one: it is drawn as ever
    let live = k.draw(&k.plan(10));
    for (f, _) in k.files() {
        let mut d = std::fs::read(&f).unwrap();
        let n = d.len();
        d[n / 2] ^= 0xff;
        std::fs::write(&f, d).unwrap();
    }
    cache.ram.clear();
    let p = k.on_parts(10).unwrap_or_else(|| k.plan(10));
    assert_eq!(off(&k.draw(&p).image, &live.image), 0.0, "what is damaged is not shown");
    // a render is the same to the byte, whether it takes kept pictures or not
    assert!(still("after.png", false) == was && still("kept.png", true) == was);
    // the folder of the project's pictures goes with them
    let o = k.ok("cache", json!({"op": "clear", "what": "all"}));
    assert!(o["removed"].as_i64().is_some() && k.files().is_empty());
    k.ok("cache", json!({"op": "let_go", "of": [of]}));
    assert!(cache.settings().parts.is_empty());
}
/// play-cache-manager: kept pictures are written as it is set, what is written in another format is another file, each is as near as it says and smaller than the
/// one before it, and what is not bit for bit is taken by no render.
#[test]
fn formats_of_kept_pictures() {
    let Some(k) = Kit::film("formats") else { return };
    k.ok("cache", json!({"op": "mark", "from": "0f", "to": "8f"}));
    let mut sizes = vec![];
    for (format, most) in [("half_float", 0.0f32), ("10_bit", 0.5 * LSB), ("8_bit", 0.5 / 255.0)] {
        k.a.engine.cache.pretend(|s| s.format = serde_json::from_value(json!(format)).unwrap());
        let s = k.ok("cache", json!({"op": "status"}));
        assert_eq!((s["format"].as_str(), s["frames"]["kept"].as_i64()), (Some(format), Some(0)), "{s}");
        let before: u64 = k.files().iter().map(|f| f.1).sum();
        let r = k.ok("cache", json!({"op": "render", "from": "0f", "to": "8f", "timeout": 25}));
        assert_eq!((r["rendered"].as_i64(), r["failed"].as_i64()), (Some(8), Some(0)), "{r}");
        sizes.push(k.files().iter().map(|f| f.1).sum::<u64>() - before);
        // it is what rendering gives, written so
        let v = k.ok("cache", json!({"op": "verify", "from": "0f", "to": "8f", "samples": 8}));
        assert_eq!((v["compared"].as_i64(), v["equal"].as_i64()), (Some(8), Some(8)), "{format}: {v}");
        // and what is shown of it
        k.a.engine.cache.ram.clear();
        let view = ViewSettings { w: W, h: H, quality: Quality::High, ..Default::default() };
        let q = &pn_gpu::gpu().background;
        let (found, cmd) = k.a.engine.cache.find(&k.plan(3), &view, q).unwrap_or_else(|| panic!("{format}: it is not shown"));
        cmd.commit().wait().unwrap();
        let shown = pn_render::read_image(q, &found.tex, "rec709").unwrap();
        // (what is brighter than white has coarser steps, as halves have)
        let live = k.draw(&k.plan(3)).image;
        let d = shown.px.iter().flatten().zip(live.px.iter().flatten()).map(|(a, b)| (a - b).abs() / b.abs().max(1.0).log2().floor().exp2() / if *b > 1.0 { 2.0 } else { 1.0 }).fold(0.0f32, f32::max);
        assert!(d <= most, "{format}: {d} is more than {most}");
        assert!(format == "half_float" || d > 0.0, "{format}: nothing was left out");
        // a render that may take kept pictures takes those that are bit for bit, and no others
        let out = k.dir.join(format!("{format}/f.png"));
        let o = k.ok("render", json!({"op": "add", "path": out, "from": "0f", "to": "8f", "settings": {"kind": "image_sequence", "image_format": "png16", "use_kept": true}}));
        let s = k.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 25}));
        assert_eq!(s["state"], "done", "{s}");
        let taken = |f: i64| {
            let mut cmd = q.cmd("taken");
            let mut d = pn_engine::cache::deliver::Deliver::new(k.a.engine.cache.clone());
            let t = d.picture(&k.plan(f), &k.a.engine.frames.reader(pn_media::Priority::Background), q, &mut cmd);
            cmd.commit().wait().unwrap();
            t.is_some()
        };
        assert!(taken(3), "{format}: half floats are there");
        k.ok("cache", json!({"op": "render", "from": "9f", "to": "10f", "timeout": 25}));
        assert_eq!(taken(9), format == "half_float", "{format}");
        k.ok("cache", json!({"op": "clear", "what": "range", "from": "9f", "to": "10f"}));
    }
    assert!(sizes[1] < sizes[0] * 95 / 100 && sizes[2] < sizes[1] * 85 / 100, "{sizes:?}");
    let pngs = |d: &str| -> Vec<Vec<u8>> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(k.dir.join(d)).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "png")).collect();
        v.sort();
        v.iter().map(|p: &PathBuf| std::fs::read(p).unwrap()).collect()
    };
    let (x, y, z) = (pngs("half_float"), pngs("10_bit"), pngs("8_bit"));
    assert!(x.len() == 8 && x == y && y == z, "a render is the same whatever the cache is written as");
    let e = format!("{:#}", k.run("cache", json!({"op": "set", "format": "prores"})).unwrap_err());
    assert!(e.contains("format"), "{e}");
}
/// The size and the blanking of the finished picture are of the timeline, once: not of a track that has effects, too.
#[test]
fn a_track_with_effects_is_sized_once() {
    let Some(k) = Kit::film("sized") else { return };
    // (a frame in which the one above is there, smaller than the frame)
    k.ok("param_set", json!({"target": format!("clip:{}", k.clip(1).id), "values": {"zoom": [0.5, 0.5]}}));
    let before = k.draw(&k.plan(8)).image;
    let t = k.a.project().active().unwrap().id;
    k.ok("param_set", json!({"target": format!("timeline:{t}"), "values": {"zoom": [0.5, 0.5], "blanking": [0, 0, 20, 20]}}));
    let sized = k.draw(&k.plan(8)).image;
    let mean = |a: &pn_media::Image, b: &pn_media::Image| a.px.iter().zip(&b.px).map(|(x, y)| (0..3).map(|i| (x[i] - y[i]).abs()).sum::<f32>()).sum::<f32>() / a.px.len() as f32 / 3.0;
    assert!(mean(&before, &sized) > 0.05, "{}", mean(&before, &sized));
    for track in ["V2", "V1"] {
        k.ok("fx", json!({"op": "add", "target": format!("track:{track}"), "type": "vignette", "values": {"amount": 0.02}}));
        let with = k.draw(&k.plan(8)).image;
        assert!(mean(&sized, &with) < 0.01, "{track}: {}", mean(&sized, &with));
    }
}
/// Two parts can have the same pictures (a track and the only clip of it): each is counted, they are made once, and stay until both are let go.
#[test]
fn two_parts_with_the_same_pictures() {
    let Some(k) = Kit::film("twins") else { return };
    let b = k.clip(1).id;
    let (clip, track) = (format!("clip:{b}"), "track:V2".to_string());
    let o = k.ok("cache", json!({"op": "keep", "of": [clip, track], "timeout": 25}));
    assert_eq!((&o["rendered"], &o["were_there"]), (&json!(20), &json!(20)), "{o}");
    let files = k.files();
    assert_eq!(files.len(), 20);
    let s = k.ok("cache", json!({"op": "status"}));
    let all: Vec<_> = s["parts"].as_array().unwrap().iter().map(|p| (p["of"].as_str().unwrap().to_string(), p["kept"].as_i64(), p["frames"].as_i64())).collect();
    assert_eq!(all, [(track.clone(), Some(20), Some(20)), (clip.clone(), Some(20), Some(20))], "{s}");
    let o = k.let_go(&clip);
    assert!(o["removed"] == 0 && k.files() == files && k.on_parts(10).is_some(), "{o}");
    let o = k.let_go(&track);
    assert!(o["removed"] == 20 && k.files().is_empty() && k.on_parts(10).is_none(), "{o}");
}
/// A recording in log, with effects before and after its light is mapped: every part is shown as the whole is, and so is what is drawn on it.
#[test]
fn parts_of_a_log_recording() {
    let Some(k) = Kit::film("log") else { return };
    let a = k.clip(0).id;
    let ids: Vec<String> = k.a.project().media.keys().map(|m| format!("media:{m}")).collect();
    k.ok("color_manage", json!({"op": "input", "ids": ids, "space": "slog3-sgamut3cine"}));
    let n = k.node(a, json!({"exposure": 0.3, "saturation": 1.2}));
    k.node(a, json!({"exposure": -0.2}));
    let fx: Vec<Id> = ["gaussian_blur", "tint", "vignette"].into_iter().map(|f| k.fx(a, f, json!({}))).collect();
    k.ok("param_set", json!({"target": format!("fx:{}", fx[1]), "values": {"amount": 50}}));
    let of: Vec<String> = [format!("node:{a}/{n}")].into_iter().chain(fx.iter().map(|f| format!("fx:{f}"))).chain([format!("clip:{a}"), "track:V1".into()]).collect();
    for of in of {
        // (b-mend14: a node with effects of its clip behind it is not kept by itself)
        if of.starts_with("node:") {
            assert!(k.run("cache", json!({"op": "keep", "of": [of]})).is_err_and(|e| format!("{e:#}").contains("cannot be kept by itself")));
            continue;
        }
        k.keep(&of);
        let seen = |i: &pn_media::Image| i.px.iter().map(|p| p[1].clamp(0.0, 1.0)).sum::<f32>() / i.px.len() as f32;
        assert!(seen(&k.draw(&k.plan(2)).image) > 0.05);
        for opacity in [100, 60] {
            k.ok("param_set", json!({"target": format!("clip:{a}"), "values": {"opacity": opacity}}));
            if of.starts_with("track") && opacity < 100 {
                assert!(k.on_parts(2).is_none(), "{of}: it is in it");
                continue;
            }
            let p = k.on_parts(2).unwrap_or_else(|| panic!("{of}: {opacity}: it is not found"));
            let d = off(&k.draw(&k.plan(2)).image, &k.draw(&p).image);
            assert!(d <= 2.0 * LSB, "{of}: {opacity}: {} steps of 10 bits off", d / LSB);
        }
        k.ok("param_set", json!({"target": format!("clip:{a}"), "values": {"opacity": 100}}));
        k.let_go(&of);
    }
}
