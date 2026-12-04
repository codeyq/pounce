//! Templates of compositions (comp-template) and transitions that are compositions, templates or plug-ins (trans-custom): stored pictures on a timeline, drop zones,
//! what is not stretched, ends that stay, whoever uses a composition, saving and opening.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::{links, validate};
use pn_render::RenderOpts;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pn_gpu::shader_host!();

const W: u32 = 320;
const H: u32 = 180;
type Pic = Vec<[f32; 4]>;

struct Rig(Arc<App>);
impl Rig {
    fn new() -> Rig {
        let app = App::new(Engine::new());
        let r = Rig(app);
        r.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
        r
    }
    fn by(&self, tool: &str, a: Value) -> Result<Value> {
        self.0.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a).map(|o| o.json)
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.by(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    #[track_caller]
    fn no(&self, tool: &str, a: Value, why: &str) {
        match self.by(tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} was accepted: {o}"),
            Err(e) => assert!(format!("{e:#}").contains(why), "{tool} {a}: {e:#}"),
        }
    }
    fn seq(&self) -> pn_model::SequenceRef {
        self.0.project().active().unwrap().clone()
    }
    fn picture(&self, t: f64) -> Pic {
        let s = self.seq();
        let (i, info) = self.0.engine.render_frame_info(&s, Time::from_secs(t), &RenderOpts { exact: true, ..RenderOpts::new(W, H) }).unwrap();
        assert!(info.warnings.is_empty(), "{:?}", info.warnings);
        i.px.iter().map(|c| [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), 1.0]).collect()
    }
    /// Two generators that touch, two seconds each.
    fn pair(&self) -> [String; 2] {
        let one = |g: &str, p: Value| self.ok("place", json!({"source": {"kind": "generator", "generator": g, "duration": 2, "params": p}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
        [one("gradient", json!({"color_a": "#802020", "color_b": "#ffc080", "angle": 30})), one("checkerboard", json!({"size": 200, "a": "#103060", "b": "#40a0e0"}))]
    }
    fn comp(&self, name: &str) -> String {
        self.ok("comp", json!({"op": "create", "name": name}))["comp"].as_str().unwrap().to_string()
    }
    fn node(&self, comp: &str, kind: &str, values: Value) -> String {
        self.ok("comp", json!({"op": "add", "comp": comp, "kind": kind, "values": values}))["node"].as_str().unwrap().to_string()
    }
    fn wire(&self, comp: &str, from: &str, to: &str, port: &str) {
        self.ok("comp", json!({"op": "connect", "comp": comp, "from": from, "to": to, "port": port}));
    }
    fn out(&self, comp: &str, from: &str) {
        self.ok("comp", json!({"op": "connect", "comp": comp, "from": from, "to": "output"}));
    }
    fn get(&self, comp: &str) -> Arc<pn_model::comp::Comp> {
        self.0.project().comp(comp[5..].parse().unwrap()).unwrap().clone()
    }
}
fn far(a: &Pic, b: &Pic) -> f32 {
    a.iter().zip(b).flat_map(|(x, y)| (0..3).map(move |k| (x[k] - y[k]).abs())).fold(0.0, f32::max)
}
/// How far they are from one another on the whole (what turns a little is another colour along its edge).
fn mean(a: &Pic, b: &Pic) -> f32 {
    a.iter().zip(b).flat_map(|(x, y)| (0..3).map(move |k| (x[k] - y[k]).abs())).sum::<f32>() / (a.len() * 3) as f32
}
fn scratch(n: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/comp_template");
    std::fs::create_dir_all(&d).unwrap();
    d.join(format!("{}-{n}", std::process::id()))
}
#[track_caller]
fn stored(name: &str, p: &Pic) {
    let f = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stored").join(format!("template-{name}.png"));
    let eight = pn_media::Image { w: W, h: H, px: p.iter().map(|c| c.map(|v| (v * 255.0).round() / 255.0)).collect(), color_space: "srgb".into() };
    if std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1") {
        pn_media::save_image(&f, &eight, pn_media::ImageFormat::Png8, 1.0).unwrap();
    }
    let want = pn_media::load_image(&f).unwrap_or_else(|e| panic!("{}: {e:#}", f.display()));
    let d = far(&want.px, &eight.px);
    assert!((want.w, want.h) == (W, H) && d <= 1.01 / 255.0, "{name}: {:.2} codes off", d * 255.0);
}
/// A transition: the picture before turns away and shrinks while the next one comes in, with a band of a colour that is offered.
fn spin(r: &Rig) -> String {
    let c = r.comp("Spin");
    let a = r.node(&c, "input", json!({}));
    let b = r.node(&c, "input", json!({}));
    r.ok("comp", json!({"op": "set", "comp": c, "node": b, "values": {"stream": 1}}));
    let t = r.node(&c, "transform", json!({}));
    let band = r.node(&c, "color", json!({"color": "#ffe000"}));
    let m = r.node(&c, "merge", json!({}));
    let over = r.node(&c, "merge", json!({}));
    r.wire(&c, &a, &t, "image");
    r.wire(&c, &b, &m, "bg");
    r.wire(&c, &t, &m, "fg");
    r.wire(&c, &m, &over, "bg");
    r.wire(&c, &band, &over, "fg");
    r.out(&c, &over);
    // over one second: nothing at both ends
    for (at, rot, size) in [(0.0, 0.0, 1.0), (1.0, 180.0, 0.0)] {
        r.ok("keyframe", json!({"op": "add", "target": t, "param": "rotation", "at": at, "value": rot}));
        r.ok("keyframe", json!({"op": "add", "target": t, "param": "scale", "at": at, "value": [size, size]}));
    }
    for (at, v) in [(0.0, 0.0), (0.5, 40.0), (1.0, 0.0)] {
        r.ok("keyframe", json!({"op": "add", "target": over, "param": "opacity", "at": at, "value": v}));
    }
    r.ok("comp", json!({"op": "publish", "comp": c, "node": band, "param": "color", "name": "Band"}));
    c
}
/// trans-custom: a template is put on an edit; its pictures at a quarter, half and three quarters; another length keeps its ends and its course; values are its
/// published parameters; a composition of the project and a plug-in are transitions too.
#[test]
fn a_template_is_a_transition() {
    let _home = Home::new();
    let r = Rig::new();
    let [_, b] = r.pair();
    let c = spin(&r);
    let o = r.ok("comp", json!({"op": "template_save", "comp": c, "kind": "transition", "name": "Spin", "dur": 1}));
    assert!(o["kind"] == "transition" && o["version"] == 1 && o["published"] == json!(["band"]), "{o}");
    let l = r.ok("title", json!({"op": "template_list"}));
    assert!(l["templates"].as_array().unwrap().iter().any(|t| t["name"] == "Spin" && t["kind"] == "transition"), "{l}");
    let before = [r.picture(1.0), r.picture(3.0)];
    let set = |a: Value| {
        let mut x = json!({"op": "set", "edits": [format!("{b}.head")], "type": "custom", "template": "Spin"});
        a.as_object().unwrap().iter().for_each(|(k, v)| x[k] = v.clone());
        r.ok("transition", x)
    };
    let steps = r.0.engine.doc.history().len();
    set(json!({"dur": "25f"}));
    assert_eq!(r.0.engine.doc.history().len(), steps + 1, "one step");
    assert!(validate::validate(&r.0.project()).is_empty(), "{:?}", validate::validate(&r.0.project()));
    let tr = r.seq().video[0].clips[1].head.clone().unwrap();
    assert!(tr.kind == "comp" && tr.comp != 0 && tr.dur == Time::SECOND, "{tr:?}");
    // 1.5 to 2.5 s: frames 6, 12, 18 of 25 are 26, 50 and 74 % of it
    for (name, f) in [("spin-25", 6), ("spin-50", 12), ("spin-75", 18)] {
        stored(name, &r.picture(1.5 + 0.0 + (f as f64 + 0.5) / 25.0 - 0.02));
    }
    // its ends are its pictures
    assert!(far(&r.picture(1.2), &before[0]) < 1e-3 && far(&r.picture(2.8), &before[1]) < 1e-3);
    // the same course at another length: half way through is half way through, and the frames at both ends are nearly the pictures
    let one = r.picture(2.0);
    let ends = |r: &Rig, n: i64| {
        let from = 2.0 - pn_model::edit::frames_before(n, 0.5) as f64 * 0.04;
        [mean(&r.picture(from), &before[0]), mean(&r.picture(from + (n - 1) as f64 * 0.04), &before[1])]
    };
    for (n, most) in [(25i64, 0.07), (51, 0.04), (75, 0.03)] {
        set(json!({"dur": format!("{n}f")}));
        let (half, e) = (r.picture(2.0), ends(&r, n));
        assert!(far(&one, &half) < 0.12, "{n}: {}", far(&one, &half));
        assert!(e[0] < most && e[1] < most && e[0] > 0.0 && e[1] > 0.0, "{n}: the first frame is nearly the picture before, the last one nearly the one after: {e:?}");
        assert!(mean(&half, &before[0]) > 0.1);
    }
    set(json!({"dur": "51f"}));
    let two = r.picture(2.0);
    // a value of it, keyed nowhere, taken back in one step
    r.ok("param_set", json!({"target": format!("transition:{}.head", &b[5..]), "values": {"band": "#0000ff"}}));
    let blue = r.picture(2.0);
    assert!(far(&blue, &two) > 0.2);
    r.ok("history", json!({"op": "undo"}));
    assert!(far(&r.picture(2.0), &two) < 1e-6);
    set(json!({"dur": "51f", "values": {"band": "#0000ff"}}));
    assert!(far(&r.picture(2.0), &blue) < 1e-3);
    // a composition of the project itself; what is none is refused in words
    r.ok("transition", json!({"op": "set", "edits": [format!("{b}.head")], "type": "custom", "template": c, "dur": "25f"}));
    let used = r.seq().video[0].clips[1].head.clone().unwrap();
    assert_eq!(format!("comp:{}", used.comp), c);
    assert_eq!(r.0.project().comp_users(used.comp).len(), 1, "its edit uses it");
    let flat = r.comp("Flat");
    r.no("transition", json!({"op": "set", "edits": [format!("{b}.head")], "type": "custom", "template": flat}), "no second input");
    r.no("transition", json!({"op": "set", "edits": [format!("{b}.head")], "type": "custom"}), "type=custom takes template");
    r.no("transition", json!({"op": "set", "edits": [format!("{b}.head")], "type": "custom", "template": "Nobody"}), "no template 'Nobody'");
    r.no("transition", json!({"op": "set", "edits": [format!("{b}.head")], "type": "custom", "template": "Spin", "media": {"Nobody": "media:1"}}), "no loader 'Nobody'");
    r.no("transition", json!({"op": "set", "edits": [format!("{b}.head")], "type": "custom", "template": c, "media": {"Nobody": "media:1"}}), "media fills the loaders of a template");
    r.no("comp", json!({"op": "template_save", "comp": flat, "kind": "transition", "name": "x"}), "");
    // saved, opened, copied: it is the same
    let f = scratch("a.pounce");
    r.ok("project", json!({"op": "save_as", "path": f}));
    let shown = r.picture(2.0);
    let o = Rig(App::new(Engine::new()));
    o.ok("project", json!({"op": "open", "path": f}));
    assert!(far(&o.picture(2.0), &shown) < 1e-4);
    let clips: Vec<String> = r.seq().video[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect();
    r.ok("edit", json!({"op": "copy", "clips": clips}));
    r.ok("edit", json!({"op": "paste", "at": "8"}));
    assert!(far(&r.picture(10.0), &shown) < 1e-3, "{}", far(&r.picture(10.0), &shown));
    assert!(validate::validate(&r.0.project()).is_empty());
    // a plug-in by the same call
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../render/tests/plugs/ripple.pounceplug");
    r.ok("fx", json!({"op": "install", "path": dir}));
    r.ok("fx", json!({"op": "review", "type": "plug:sample.ripple@1"}));
    r.ok("transition", json!({"op": "set", "edits": [format!("{b}.head")], "type": "custom", "template": "plug:sample.ripple", "dur": "25f", "values": {"waves": 3, "ease": "smooth"}}));
    let t = r.seq().video[0].clips[1].head.clone().unwrap();
    assert!(t.kind == "plug:sample.ripple@1" && t.comp == 0);
    assert!(far(&r.picture(2.0), &shown) > 0.1);
    r.ok("transition", json!({"op": "replace", "edits": [format!("{b}.head")], "type": "plug:sample.ripple@1", "values": {"amount": 0}}));
    r.ok("fx", json!({"op": "uninstall", "type": "plug:sample.ripple@1"}));
    let _ = std::fs::remove_file(f);
}
/// comp-template: as an effect on the edit page: its picture, its published value, its drop zone, its length fitted into the clip with a beginning and an end that stay.
#[test]
fn a_template_is_an_effect() {
    let _home = Home::new();
    let r = Rig::new();
    let [a, b] = r.pair();
    let logo = scratch("logo.png");
    let img = pn_media::Image { w: 80, h: 80, px: (0..6400).map(|i| if (i % 80 + i / 80) % 20 < 10 { [1.0, 1.0, 1.0, 1.0] } else { [0.0, 0.5, 0.0, 1.0] }).collect(), color_space: "srgb".into() };
    pn_media::save_image(&logo, &img, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let m = r.ok("media_import", json!({"paths": [logo]}))["imported"][0]["id"].clone();
    let c = r.comp("Bug");
    let i = r.node(&c, "input", json!({}));
    let g = r.node(&c, "gain", json!({}));
    let l = r.ok("comp", json!({"op": "add", "comp": c, "kind": "media", "media": m, "label": "Logo"}))["node"].as_str().unwrap().to_string();
    r.ok("comp", json!({"op": "set", "comp": c, "node": l, "values": {"drop_zone": true}}));
    let t = r.node(&c, "transform", json!({"scale": [0.25, 0.25], "center": [0.3, 0.3]}));
    let o = r.node(&c, "merge", json!({}));
    r.wire(&c, &i, &g, "image");
    r.wire(&c, &l, &t, "image");
    r.wire(&c, &g, &o, "bg");
    r.wire(&c, &t, &o, "fg");
    r.out(&c, &o);
    // it comes in and goes out in half a second each
    for (at, v) in [(0.0, 0.0), (0.5, 100.0), (2.5, 100.0), (3.0, 0.0)] {
        r.ok("keyframe", json!({"op": "add", "target": o, "param": "opacity", "at": at, "value": v}));
    }
    r.ok("comp", json!({"op": "publish", "comp": c, "node": g, "param": "gain", "name": "Gain"}));
    let gain = r.get(&c).published[0].id.clone();
    r.no("comp", json!({"op": "template_save", "comp": c, "kind": "transition", "name": "x"}), "two inputs");
    r.no("comp", json!({"op": "template_save", "comp": c, "kind": "generator", "name": "x"}), "has no input");
    r.no("comp", json!({"op": "template_save", "comp": c, "kind": "effect", "name": "x", "dur": 1, "intro": 0.6, "outro": 0.6}), "longer than the template");
    let file = scratch("bug.pouncetemplate");
    r.ok("comp", json!({"op": "template_save", "comp": c, "kind": "effect", "name": "Bug", "dur": 3, "intro": 0.5, "outro": 0.5}));
    r.ok("comp", json!({"op": "template_save", "comp": c, "kind": "effect", "path": file, "dur": 3, "intro": 0.5, "outro": 0.5}));
    let plain = r.picture(1.0);
    // a drop zone is not filled by itself
    r.ok("fx", json!({"op": "add", "target": a, "type": "template:Bug"}));
    assert!(far(&r.picture(1.0), &plain) < 1e-3, "an empty zone shows nothing");
    r.ok("history", json!({"op": "undo"}));
    let o = r.ok("fx", json!({"op": "add", "target": a, "type": "template:Bug", "media": {"Logo": m}}));
    let fx = o["fx"][0].as_str().unwrap().to_string();
    stored("bug", &r.picture(1.0));
    assert!(validate::validate(&r.0.project()).is_empty(), "{:?}", validate::validate(&r.0.project()));
    r.ok("param_set", json!({"target": fx, "values": {gain.as_str(): [0.4, 0.4, 0.4, 1.0]}}));
    stored("bug-dark", &r.picture(1.0));
    // a loader that it has not, media that are not there, what is no name of media: refused, and nothing is changed
    let steps = r.0.engine.doc.history().len();
    for (media, words) in [(json!({"Nobody": m}), "no loader 'Nobody'"), (json!({"Logo": "media:999"}), "no media:999"), (json!({"Logo": true}), "media"), (json!({"Logo": [1]}), "media")] {
        r.no("fx", json!({"op": "add", "target": a, "type": "template:Bug", "media": media}), words);
    }
    r.no("fx", json!({"op": "add", "target": a, "type": "gaussian_blur", "media": {"Logo": m}}), "media goes with a template");
    assert_eq!(r.0.engine.doc.history().len(), steps);
    // two seconds: half of one at each end as it was, what lies between is stretched
    let clip = r.seq().video[0].clips[0].clone();
    let p = r.0.project();
    let e = clip.fx[0].clone();
    let at = |c: &pn_model::Clip, s: f64| links::User::new(&p, c, Some(e.id), e.comp, Time::from_secs(s)).ct.secs();
    assert!((at(&clip, 0.3) - 0.3).abs() < 1e-6 && (at(&clip, 1.8) - 2.8).abs() < 1e-6 && (at(&clip, 1.0) - 1.5).abs() < 1e-6, "{} {} {}", at(&clip, 0.3), at(&clip, 1.8), at(&clip, 1.0));
    // a longer clip: the ends stay
    let long = pn_model::Clip { dur: Time::from_secs(10.0), ..(*clip).clone() };
    assert!((at(&long, 0.3) - 0.3).abs() < 1e-6 && (at(&long, 9.8) - 2.8).abs() < 1e-6);
    // an effect is not a picture and not a transition; a file does as well as a name
    r.no("title", json!({"op": "template_apply", "name": "Bug", "at": 0}), "fx(op=add");
    r.no("transition", json!({"op": "set", "edits": [format!("{b}.head")], "type": "custom", "template": "Bug"}), "is an effect");
    r.ok("fx", json!({"op": "add", "target": b, "type": "template", "path": file, "media": {"Logo": m}}));
    // out of the library and back
    r.ok("library", json!({"op": "remove", "keys": ["fx:template:Bug"]}));
    r.no("fx", json!({"op": "add", "target": b, "type": "template:Bug"}), "no template 'Bug'");
    r.ok("library", json!({"op": "restore", "keys": ["fx:template:Bug"]}));
    for f in [logo, file] {
        let _ = std::fs::remove_file(f);
    }
}
/// comp-template: as a title and as a generator: what is saved of a composition is what was saved of its clip, and is placed as one.
#[test]
fn a_template_is_a_title_or_a_generator() {
    let _home = Home::new();
    let r = Rig::new();
    let c = r.comp("Card");
    let t = r.node(&c, "text", json!({"text": "Ada", "size": 120, "color": "#ffffff"}));
    r.out(&c, &t);
    r.ok("comp", json!({"op": "publish", "comp": c, "node": t, "param": "text", "name": "Words"}));
    let words = r.get(&c).published[0].id.clone();
    r.ok("comp", json!({"op": "template_save", "comp": c, "kind": "title", "name": "Card", "dur": 4, "intro": 1, "outro": 1}));
    let plain = r.comp("Plain");
    let g = r.node(&plain, "gradient", json!({"color_a": "#204060", "color_b": "#c0e0ff"}));
    r.out(&plain, &g);
    r.no("comp", json!({"op": "template_save", "comp": plain, "kind": "title", "name": "x"}), "has a text node");
    r.ok("comp", json!({"op": "template_save", "comp": plain, "kind": "generator", "name": "Plain"}));
    let o = r.ok("title", json!({"op": "template_apply", "name": "Plain", "at": 0}));
    let clip = o["clip"].as_str().unwrap().to_string();
    stored("plain", &r.picture(0.5));
    assert_eq!(r.seq().clip(clip[5..].parse().unwrap()).unwrap().dur, Time::SECOND * 5, "five seconds where nothing is said");
    r.ok("title", json!({"op": "template_apply", "name": "Card", "at": 6, "values": {words.as_str(): "Grace"}}));
    stored("card", &r.picture(7.0));
    // its beginning and its end stay in a clip of another length
    let p = r.0.project();
    let placed = r.seq().video.iter().flat_map(|t| t.clips.clone()).find(|c| c.start == Time::SECOND * 6).unwrap();
    let g = p.comp(placed.comp).unwrap();
    assert_eq!((g.duration, g.intro, g.outro), (Time::SECOND * 4, Time::SECOND, Time::SECOND));
    let long = pn_model::Clip { dur: Time::SECOND * 10, ..(*placed).clone() };
    let at = |s: f64| links::User::new(&p, &long, None, placed.comp, long.start + Time::from_secs(s)).ct.secs();
    assert!((at(0.5) - 0.5).abs() < 1e-6 && (at(9.5) - 3.5).abs() < 1e-6 && (at(5.0) - 2.0).abs() < 1e-6, "{} {} {}", at(0.5), at(9.5), at(5.0));
    assert!(validate::validate(&r.0.project()).is_empty());
}
/// The next version of a template reaches its effects and its transitions as it reaches its clips: on the clips that are named or on all of the timeline, what the list calls
/// newer; its values stay, what is not offered any more is said, and it is one step.
#[test]
fn newer_versions_reach_effects_and_transitions() {
    let r = Rig::new();
    let [a, b] = r.pair();
    // an effect that lays a colour over the picture, and a transition; both with their next version
    let name = |what: &str| format!("{what} {}", std::process::id());
    let effect = |color: &str, offered: bool| {
        let c = r.comp("Tint");
        let i = r.node(&c, "input", json!({}));
        let k = r.node(&c, "color", json!({"color": color}));
        let m = r.node(&c, "merge", json!({"opacity": 50}));
        r.wire(&c, &i, &m, "bg");
        r.wire(&c, &k, &m, "fg");
        r.out(&c, &m);
        r.ok("comp", json!({"op": "publish", "comp": c, "node": m, "param": "opacity", "name": "Amount"}));
        if offered {
            r.ok("comp", json!({"op": "publish", "comp": c, "node": k, "param": "color", "name": "Ink"}));
        }
        c
    };
    let save = |c: &str, kind: &str, n: &str, over: bool| r.ok("comp", json!({"op": "template_save", "comp": c, "kind": kind, "name": n, "dur": 1, "overwrite": over}));
    let (tint, turn) = (name("Tint"), name("Turn"));
    save(&effect("#ff0000", true), "effect", &tint, false);
    let t = spin(&r);
    save(&t, "transition", &turn, false);
    let f = r.ok("fx", json!({"op": "add", "target": a, "type": format!("template:{tint}")}))["fx"][0].as_str().unwrap().to_string();
    r.ok("transition", json!({"op": "set", "clips": [b], "edge": "head", "type": "custom", "template": turn, "dur": "1"}));
    r.ok("param_set", json!({"target": f, "values": {"amount": 80}}));
    let red = r.picture(0.5);
    let made = |r: &Rig| -> Vec<(String, u32)> {
        let s = r.seq();
        let p = r.0.project();
        let of = |i: pn_base::Id| p.comp(i).and_then(|g| g.template.clone()).map(|t| (t.name.clone(), t.version));
        s.video.iter().flat_map(|t| &t.clips).flat_map(|c| c.fx.iter().map(|f| f.comp).chain(c.transition_comps()).filter_map(of).collect::<Vec<_>>()).collect()
    };
    assert_eq!(made(&r), [(tint.clone(), 1), (turn.clone(), 1)]);
    assert!(r.ok("title", json!({"op": "template_update"}))["updated"].as_array().unwrap().is_empty());
    // the next versions: blue, and its colour is not offered; a turn the other way round
    save(&effect("#0000ff", false), "effect", &tint, true);
    let n = r.get(&t).nodes.iter().find(|n| n.kind == "color").unwrap().id;
    r.ok("param_set", json!({"target": format!("{t}/{n}"), "values": {"color": "#00ffe0"}}));
    save(&t, "transition", &turn, true);
    let listed = |r: &Rig| -> Vec<Value> { r.ok("title", json!({"op": "template_list"}))["templates"].as_array().unwrap().iter().filter(|t| t["name"] == json!(tint) || t["name"] == json!(turn)).flat_map(|t| t["used"].as_array().cloned().unwrap_or_default()).collect() };
    assert_eq!(listed(&r).iter().map(|u| u["newer"] == true).collect::<Vec<_>>(), [true, true]);
    // of one clip: its effect alone
    let was = serde_json::to_value(&*r.0.project()).unwrap();
    let o = r.ok("title", json!({"op": "template_update", "clips": [a]}));
    assert_eq!((o["updated"].as_array().unwrap().len(), &o["updated"][0]["to"]), (1, &json!(2)));
    assert_eq!(made(&r), [(tint.clone(), 2), (turn.clone(), 1)]);
    let blue = r.picture(0.5);
    assert!(far(&red, &blue) > 0.5, "{}", far(&red, &blue));
    assert_eq!(r.seq().video[0].clips[0].fx[0].params.find("amount").map(|v| v.v[0]), Some(80.0), "its values stay");
    assert!(o["updated"][0]["lost"].as_array().unwrap().is_empty(), "{o}");
    r.ok("history", json!({"op": "undo"}));
    assert_eq!(serde_json::to_value(&*r.0.project()).unwrap()["comps"], was["comps"]);
    assert!(far(&red, &r.picture(0.5)) < 1e-6);
    // all of the timeline
    let o = r.ok("title", json!({"op": "template_update"}));
    assert_eq!(o["updated"].as_array().unwrap().len(), 2, "{o}");
    assert_eq!(made(&r), [(tint.clone(), 2), (turn.clone(), 2)]);
    assert!(listed(&r).iter().all(|u| u["newer"] == false));
    assert!(far(&blue, &r.picture(0.5)) < 1e-3);
    assert!(validate::validate(&r.0.project()).is_empty(), "{:?}", validate::validate(&r.0.project()));
    // a clip that has none of it says so
    r.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 1}, "mode": "append"}));
    let c = r.seq().video[0].clips.last().unwrap().id;
    r.no("title", json!({"op": "template_update", "clips": [format!("clip:{c}")]}), "has no effect or transition that was");
}
