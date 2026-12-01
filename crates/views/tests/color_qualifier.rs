//! The qualifier by hand on a chart: what is swept in the viewer becomes a key that covers the patch, and nothing but the patch: intersection over
//! union of at least 0.97 for every colour of a ColorChecker, in three ways of keying, with grain and shading, and after adding and removing.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use pn_ui::prelude::Headless;
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};

/// ColorChecker Classic, sRGB (after X-Rite).
const CHECKER: [[u8; 3]; 24] = [
    [115, 82, 68],
    [194, 150, 130],
    [98, 122, 157],
    [87, 108, 67],
    [133, 128, 177],
    [103, 189, 170],
    [214, 126, 44],
    [80, 91, 166],
    [193, 90, 99],
    [94, 60, 108],
    [157, 188, 64],
    [224, 163, 46],
    [56, 61, 150],
    [70, 148, 73],
    [175, 54, 60],
    [231, 199, 31],
    [187, 86, 149],
    [8, 133, 161],
    [243, 243, 242],
    [200, 200, 200],
    [160, 160, 160],
    [122, 122, 121],
    [85, 85, 85],
    [52, 52, 52],
];
const W: usize = 960;
const H: usize = 640;
/// Patches of 130 px in cells of 160; what lies between is a dark grey card.
fn patch(x: usize, y: usize) -> Option<usize> {
    let (cx, cy) = (x / 160, y / 160);
    ((15..145).contains(&(x % 160)) && (15..145).contains(&(y % 160))).then_some(cy * 6 + cx)
}
fn chart() -> Image {
    let mut s = 7u32;
    let mut noise = || {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        (s >> 16) as f32 / 65535.0 - 0.5
    };
    let px = (0..W * H)
        .map(|i| {
            let (x, y) = (i % W, i / W);
            let base = patch(x, y).map_or([0.09f32, 0.09, 0.09], |k| CHECKER[k].map(|v| v as f32 / 255.0));
            // grain of 0.8 % peak to peak, shading of 4 % from left to right of every cell
            let shade = 1.0 + 0.04 * ((x % 160) as f32 / 160.0 - 0.5);
            let c = base.map(|v| (v * shade + 0.008 * noise()).clamp(0.0, 1.0));
            [c[0], c[1], c[2], 1.0]
        })
        .collect();
    Image { w: W as u32, h: H as u32, px, color_space: "srgb".into() }
}
struct Rig {
    sh: Shell,
    h: Headless,
    clip: Id,
    /// The picture on the screen: place and size.
    pic: Rect,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
        let _home = pn_base::Home::new();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/qualifier");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("chart.png");
        pn_media::save_image(&path, &chart(), ImageFormat::Png16, 1.0).unwrap();
        let app = App::new(Engine::new());
        let ok = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        ok("media_import", json!({"paths": [path]}));
        let media = *app.engine.doc.snapshot().media.keys().next().unwrap();
        ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
        ok("place", json!({"source": {"media": format!("media:{media}"), "in": "0", "out": "2"}}));
        let clip = app.engine.doc.snapshot().active().unwrap().video[0].clips[0].id;
        let mut sh = Shell::new(app.clone());
        sh.s.page = Page::Color;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0), clip, pic: rect(0.0, 0.0, 1.0, 1.0), _home };
        r.step(6);
        r.sh.s.click(Obj::Clip(clip), None);
        r.wait(2.0);
        // where the picture is: two places of the pointer and what the viewer says of them
        let v = r.h.tree().find("viewer/panel").unwrap_or_else(|| panic!("{}", r.h.dump())).rect;
        let mut probe = |r: &mut Rig, x: f32, y: f32| {
            r.run(&format!("mouse {x} {y}"));
            r.sh.s.pick.hover.unwrap_or_else(|| panic!("{x} {y} is not in the picture {v:?}"))
        };
        let (c, d) = (vec2(v.cx(), v.cy()), vec2(40.0, 30.0));
        let (a, b) = (probe(&mut r, c.x - d.x, c.y - d.y), probe(&mut r, c.x + d.x, c.y + d.y));
        let (w, h) = (2.0 * d.x / (b.x - a.x), 2.0 * d.y / (b.y - a.y));
        r.pic = rect(c.x - d.x - a.x * w, c.y - d.y - a.y * h, w, h);
        r.run("click secondary/tabs/qualifier");
        r
    }
    fn step(&mut self, n: usize) {
        for _ in 0..n {
            let sh = &mut self.sh;
            self.h.step(1.0 / 60.0, &mut |ui| sh.ui(ui));
        }
    }
    fn run(&mut self, script: &str) {
        let sh = &mut self.sh;
        if let Err(e) = self.h.run(script, &mut |ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.step(3);
    }
    fn wait(&mut self, secs: f64) {
        let t = std::time::Instant::now();
        while t.elapsed().as_secs_f64() < secs {
            self.step(1);
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
    }
    fn set(&mut self, values: Value) {
        let target = format!("node:{}/1", self.clip);
        self.sh.s.app.call(&Ctx::none(), "param_set", json!({"target": target, "values": values})).unwrap();
        self.wait(0.4);
    }
    /// Sweeps over the middle of a patch, corner to corner and back, with a button of the qualifier armed.
    fn sweep(&mut self, how: &str, k: usize) {
        self.run(&format!("click secondary/qualifier/{how}"));
        let (cx, cy) = ((k % 6 * 160) as f32, (k / 6 * 160) as f32);
        let at = |x: f32, y: f32, p: &Rect| (p.x + (cx + x) / W as f32 * p.w, p.y + (cy + y) / H as f32 * p.h);
        let way: Vec<(f32, f32)> =
            [(25.0, 30.0), (135.0, 130.0), (135.0, 30.0), (25.0, 130.0)].iter().map(|(x, y)| at(*x, *y, &self.pic)).collect();
        let mut s = format!("down {} {}", way[0].0, way[0].1);
        for w in way.windows(2) {
            for i in 1..=12 {
                let t = i as f32 / 12.0;
                s += &format!("\nmouse {} {}", w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t)
            }
        }
        s += &format!("\nup {} {}", way[3].0, way[3].1);
        self.run(&s);
        self.wait(0.1);
    }
    /// Share of each patch that the key (more than half) covers, and of what lies between them (last), and the intersection over union with patch
    /// `want`, in the rows of patches `rows`. Pixels at the edges of patches are nobody's: a picture that is shown at another size is mixed there.
    fn covered(&self, want: usize, rows: std::ops::Range<usize>) -> (Vec<f64>, f64) {
        let p = self.sh.s.app.engine.doc.snapshot();
        let q = p.active().unwrap().clone();
        let node = q.clip(self.clip).unwrap().grade.as_ref().unwrap().nodes[0].id;
        let o = RenderOpts { key: Some((self.clip, node)), quality: Quality::High, ..RenderOpts::new(W as u32, H as u32) };
        let img = self.sh.s.app.engine.render_frame(&q, Time::ZERO, &o).unwrap();
        let (mut on, mut all, mut both, mut any) = ([0u32; 25], [0u32; 25], 0u32, 0u32);
        for y in (rows.start * 160).max(2)..(rows.end * 160).min(H - 2) {
            for x in 2..W - 2 {
                let of = patch(x, y);
                if patch(x - 2, y) != of || patch(x + 2, y) != of || patch(x, y - 2) != of || patch(x, y + 2) != of {
                    continue;
                }
                let (a, b) = (img.px[y * W + x][0] > 0.5, of == Some(want));
                on[of.unwrap_or(24)] += a as u32;
                all[of.unwrap_or(24)] += 1;
                both += (a && b) as u32;
                any += (a || b) as u32;
            }
        }
        (on.iter().zip(all).map(|(a, b)| *a as f64 / b.max(1) as f64).collect(), both as f64 / any.max(1) as f64)
    }
}
/// As a person does it: a sweep over the patch; while something else is in the key, a sweep over that with the minus, while something of the patch is
/// missing, another over the patch with the plus. Four more sweeps at most, and most colours need none.
#[test]
fn a_swept_patch_is_the_key() {
    let mut r = Rig::new();
    let (mut bad, mut first, mut n) = (vec![], 0, 0);
    // a luma key knows no colours: the row of greys
    for (mode, patches, rows) in [("hsl", 0..24usize, 0..4usize), ("rgb", 0..24, 0..4), ("luma", 18..24, 3..4)] {
        for k in patches {
            r.set(json!({"qual_on": false, "qual_mode": mode}));
            r.sweep("desk.pick", k);
            let (mut c, mut o) = r.covered(k, rows.clone());
            let mut sweeps = vec![o];
            while o < 0.97 && sweeps.len() < 5 {
                let other = (0..24).filter(|i| *i != k).max_by(|a, b| c[*a].total_cmp(&c[*b])).unwrap();
                if c[other] > 0.02 {
                    r.sweep("desk.pick_sub", other)
                } else {
                    r.sweep("desk.pick_add", k)
                }
                (c, o) = r.covered(k, rows.clone());
                sweeps.push(o)
            }
            println!("{mode} {k:>2} {:?}: {}", CHECKER[k], sweeps.iter().map(|o| format!("{o:.3}")).collect::<Vec<_>>().join(" "));
            first += (sweeps.len() == 1) as usize;
            n += 1;
            if o < 0.97 {
                bad.push(format!(
                    "{mode} {k} {:?}: {sweeps:.4?}, covers {:?}",
                    CHECKER[k],
                    c.iter().enumerate().filter(|x| *x.1 > 0.02).collect::<Vec<_>>()
                ))
            }
        }
    }
    println!("{first} of {n} with one sweep");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    assert!(first * 10 >= n * 6, "{first} of {n} with one sweep");
}

/// A hand and the command make the same key of the same places: replaced, added and subtracted; each sweep is one step, which undo takes back.
#[test]
fn a_sweep_is_the_command() {
    let mut r = Rig::new();
    let node = format!("node:{}/1", r.clip);
    let key = |r: &Rig| {
        let p = r.sh.s.app.engine.doc.snapshot();
        let n = p.active().unwrap().clip(r.clip).unwrap().grade.as_ref().unwrap().nodes[0].clone();
        ["qual_on", "qual_hue", "qual_sat", "qual_lum"].map(|k| n.params.value(schemas::node(), k, Time::ZERO))
    };
    r.set(json!({"qual_on": false, "qual_mode": "hsl"}));
    for (how, mode, k) in [("desk.pick", "replace", 13), ("desk.pick_add", "add", 14), ("desk.pick_sub", "subtract", 14), ("desk.pick", "replace", 16)] {
        let (before, n) = (key(&r), r.sh.s.app.engine.doc.position().0);
        r.sweep(how, k);
        let hand = key(&r);
        assert!(hand != before && r.sh.s.app.engine.doc.position().0 == n + 1, "{mode}: {hand:?}");
        let way: Vec<Value> = r.sh.s.pick.swept.iter().map(|u| json!([u.x, u.y])).collect();
        assert!(way.len() > 20, "{}", way.len());
        assert!(r.sh.s.app.engine.doc.undo());
        assert_eq!(key(&r), before);
        let app = r.sh.s.app.clone();
        let o = app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "grade", json!({"op": "pick", "node": node, "points": way, "mode": mode, "at": "playhead"})).unwrap().json;
        assert!(key(&r) == hand, "{mode}: {:?} by the command, {hand:?} by hand: {o}", key(&r));
        r.wait(0.3);
    }
    // a key that moves gets a keyframe where the playhead is
    r.sh.s.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": node, "param": "qual_hue", "at": 0, "value": [0.1, 0.2, 0.05]})).unwrap();
    r.sh.s.place_playhead(Time::from_secs(0.6), false);
    r.wait(0.4);
    r.sweep("desk.pick", 13);
    let p = r.sh.s.app.engine.doc.snapshot();
    let g = p.active().unwrap().clip(r.clip).unwrap().grade.clone().unwrap();
    assert_eq!(g.nodes[0].params.keys("qual_hue").unwrap().iter().map(|k| k.t).collect::<Vec<_>>(), [Time::ZERO, Time::from_secs(0.6)]);
    r.sh.s.app.call(&Ctx::none(), "param_set", json!({"target": node, "values": {"qual_hue": null}})).unwrap();
    r.wait(0.4);
    // what is off is switched on with it, as with every value
    r.sh.s.app.call(&Ctx::none(), "param_set", json!({"target": node, "values": {"enabled": false}})).unwrap();
    r.wait(0.4);
    r.sweep("desk.pick", 13);
    let p = r.sh.s.app.engine.doc.snapshot();
    assert!(p.active().unwrap().clip(r.clip).unwrap().grade.as_ref().unwrap().nodes[0].enabled);
    // several clips are chosen: what is swept in the first is the key of all of them
    let p = r.sh.s.app.engine.doc.snapshot();
    let media = *p.media.keys().next().unwrap();
    let o = r.sh.s.app.call(&Ctx::none(), "place", json!({"source": {"media": format!("media:{media}"), "in": "0", "out": "2"}})).unwrap().json;
    let other = r.sh.s.app.engine.doc.snapshot().active().unwrap().video[0].clips.iter().map(|c| c.id).find(|c| *c != r.clip).unwrap_or_else(|| panic!("{o}"));
    r.sh.s.app.call(&Ctx::none(), "grade", json!({"op": "apply", "from": format!("clip:{}", r.clip), "clips": [format!("clip:{other}")]})).unwrap();
    r.sh.s.sel = pn_ui::prelude::Selection::of([Obj::Clip(r.clip), Obj::Clip(other)]);
    r.wait(0.4);
    let n = r.sh.s.app.engine.doc.position().0;
    r.sweep("desk.pick", 14);
    let p = r.sh.s.app.engine.doc.snapshot();
    let of = |c: Id| {
        let n = p.active().unwrap().clip(c).unwrap().grade.as_ref().unwrap().nodes[0].clone();
        ["qual_hue", "qual_sat", "qual_lum"].map(|k| n.params.value(schemas::node(), k, Time::ZERO))
    };
    assert_eq!(of(other), of(r.clip));
    assert_eq!(of(r.clip)[..], key(&r)[1..]);
    assert_eq!(r.sh.s.app.engine.doc.position().0, n + 1);
    r.sh.s.sel = pn_ui::prelude::Selection::of([Obj::Clip(r.clip)]);
    r.wait(0.4);
    // let go of by Esc: nothing of it stays
    let (before, n) = (key(&r), r.sh.s.app.engine.doc.position().0);
    r.run("click secondary/qualifier/desk.pick");
    let (x, y) = (r.pic.x + 0.4 * r.pic.w, r.pic.y + 0.1 * r.pic.h);
    r.run(&format!("down {x} {y}\nmouse {} {}", x + 20.0, y + 4.0));
    assert!(key(&r) != before, "it is seen while the hand moves");
    r.run(&format!("key esc\nup {} {}", x + 20.0, y + 4.0));
    r.step(3);
    assert!(key(&r) == before && r.sh.s.app.engine.doc.position().0 == n);
}
