//! Effects that go by what is found in a recording: the sky (fx-sky), faces (fx-face-retouch), the form of things (fx-relight), a surface (fx-surface-track). What
//! was found is made here: what the finding is worth is for crates/vision/tests.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use pn_vision::landmarks;
use pn_vision::mask::{self, Mask, MaskTrack, Subject};
use pn_vision::points;
use pn_vision::surface::{CELLS, MAP};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const W: u32 = 960;
const H: u32 = 540;
/// A recording, and what was found in it.
struct Found {
    media: u64,
    files: Vec<PathBuf>,
}
impl Found {
    fn new(name: &str) -> Found {
        set_cache_dir(Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/vision/b_found")));
        Found { media: hash64(name.as_bytes(), std::process::id() as u64) | 1, files: vec![] }
    }
    fn keep(&mut self, o: &Outline, subject: Subject, frames: impl Fn(i64) -> Mask) {
        let p = mask::piece(o, 0);
        let n = p.last.min(mask::PIECE - 1);
        let first = frames(0);
        let mut t = MaskTrack::new(self.media, 0, subject, 1, 0, first.w, first.h);
        (0..=n).for_each(|i| t.push(&frames(i)));
        t.keep(&p).unwrap();
        self.files.push(mask::file(self.media, 0, &p))
    }
    /// A mask over the picture (0..1 of it).
    fn mask(&mut self, o: &Outline, subject: Subject, f: impl Fn(f64, f64) -> f64) {
        let (w, h) = (480u32, 270u32);
        let v: Vec<u8> = (0..w * h).map(|i| (f(((i % w) as f64 + 0.5) / w as f64, ((i / w) as f64 + 0.5) / h as f64).clamp(0.0, 1.0) * 255.0).round() as u8).collect();
        self.keep(o, subject, |_| Mask { w, h, v: v.clone() })
    }
    fn shot(&self, pic: &Pic, fx: Vec<Effect>, at: i64, set: impl FnOnce(&mut Project, &mut Clip)) -> (Pic, RenderInfo) {
        let mut s = Setup::new(W, H);
        let m = s.clip.media;
        Arc::make_mut(s.p.media.get_mut(&m).unwrap()).info.fingerprint = self.media;
        s.clip.fx = fx;
        s.p.color.defaults.mode = PipelineMode::Bypass;
        set(&mut s.p, &mut s.clip);
        let (p, q) = s.build();
        let rate = q.rate;
        let pic = pic.clone();
        render_info(&Plan::build(&p, &q, rate.from_frame(at), &RenderOpts { quality: Quality::High, ..opts(W, H) }), &move |n: &Need| Some(frame_idx(&pic, rate.to_frame(n.about()).max(0))))
    }
    fn run(&self, pic: &Pic, kind: &str, v: Value) -> Pic {
        let (p, i) = self.shot(pic, vec![effect(kind, v)], 0, |_, _| {});
        assert!(i.warnings.is_empty(), "{:?}", i.warnings);
        p
    }
}
impl Drop for Found {
    fn drop(&mut self) {
        self.files.iter().for_each(|f| drop(std::fs::remove_file(f)))
    }
}
fn lin(v: f32) -> f64 {
    (v.max(0.0) as f64).powf(2.4)
}
fn diff(a: V4, b: V4) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)
}

// ------------------------------------------------------------------ fx-relight
const BALL: ([f64; 2], f64) = ([0.5, 0.5], 0.3);
/// A ball of one colour before a wall: what is of the ball (shares of the picture), its normal (y down, z to the viewer).
fn ball(u: f64, v: f64) -> Option<[f64; 3]> {
    let (x, y) = ((u - BALL.0[0]) * W as f64 / H as f64 / BALL.1, (v - BALL.0[1]) / BALL.1);
    let r = x * x + y * y;
    (r < 1.0).then(|| [x, y, (1.0 - r).sqrt()])
}
fn lit() -> Found {
    let mut f = Found::new(&format!("ball{:?}", std::thread::current().id()));
    f.mask(&mask::depth(), Subject::GuessedDepth, |u, v| if ball(u, v).is_some() { 0.8 } else { 0.1 });
    f.mask(&mask::open(OutlineOf::Objects, 960), Subject::Objects, |u, v| {
        let (x, y) = ((u - BALL.0[0]) * W as f64 / H as f64, v - BALL.0[1]);
        (BALL.1 - x.hypot(y)) * 270.0 + 0.5
    });
    f
}
/// fx-relight: the shading of a ball is within 10 % of what it would be.
#[test]
fn a_ball_is_lit_as_a_ball() {
    let f = lit();
    let flat = Pic::flat(W as usize, H as usize, [0.5, 0.5, 0.5, 1.0]);
    let dir = |a: [f64; 3]| { let n = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt(); a.map(|v| v / n) };
    for (name, at, height) in [("from the left above", [0.2, 0.2], 0.5), ("from the right", [0.9, 0.5], 0.4), ("from the front", [0.5, 0.45], 1.0)] {
        let v = json!({"ambient": 0, "detail": 0, "smooth": 0, "type1": "directional", "at1": at, "to1": [0.5, 0.5], "height1": height, "power1": 100});
        let got = f.run(&flat, "relight", v);
        let l = dir([(at[0] - 0.5) * W as f64 / H as f64, at[1] - 0.5, height]);
        let (mut sum, mut n, mut worst) = (0.0, 0.0, 0.0f64);
        for y in (0..H as usize).step_by(5) {
            for x in (0..W as usize).step_by(5) {
                let Some(nm) = ball((x as f64 + 0.5) / W as f64, (y as f64 + 0.5) / H as f64) else { continue };
                // (the very rim is half the wall)
                if nm[2] < 0.3 {
                    continue;
                }
                let want = (nm[0] * l[0] + nm[1] * l[1] + nm[2] * l[2]).max(0.0);
                let g = lin(got.at(x, y)[1]) / lin(0.5);
                sum += (g - want).abs();
                worst = worst.max((g - want).abs());
                n += 1.0
            }
        }
        println!("{name}: mean {:.3}, worst {worst:.3} of full light", sum / n);
        assert!(sum / n < 0.04 && worst < 0.1, "{name}: {} {worst}", sum / n);
    }
}
/// A point light falls off with the square of the distance over its reach, a spot ends at its cone; colours, the light that was there, what is lit.
#[test]
fn lights_are_what_they_are_called() {
    let f = lit();
    let flat = Pic::flat(W as usize, H as usize, [0.5, 0.5, 0.5, 1.0]);
    let base = json!({"detail": 0, "smooth": 0, "relief": 0, "ambient": 0, "type1": "off"});
    let with = |v: Value| { let mut b = base.clone(); v.as_object().unwrap().iter().for_each(|(k, x)| b[k] = x.clone()); b };
    let at = |p: &Pic, x: f32, y: f32| { let c = p.at((x * W as f32) as usize, (y * H as f32) as usize); [lin(c[0]), lin(c[1]), lin(c[2])].map(|v| v / lin(0.5)) };
    // a wall without relief, 0.1 away in front of it on the side: cos / (1 + (d / reach)^2)
    let p = f.run(&flat, "relight", with(json!({"type1": "point", "at1": [0.12, 0.5], "height1": 0.5, "power1": 100, "reach1": 0.4})));
    for x in [0.12f64, 0.2, 0.28] {
        let z = 0.5 - 0.1 * 0.35;
        let (dx, d) = ((x - 0.12) * W as f64 / H as f64, 0.0f64);
        let far = (dx * dx + z * z + d * d).sqrt();
        let want = z / far / (1.0 + (far / 0.4).powi(2));
        let got = at(&p, x as f32, 0.5)[1];
        println!("point at {x}: {got:.3}, {want:.3}");
        assert!((got - want).abs() < 0.04 * want.max(0.1), "{got} {want}");
    }
    let spot = f.run(&flat, "relight", with(json!({"type1": "spot", "at1": [0.5, 0.5], "to1": [0.5, 0.5], "height1": 1.0, "power1": 100, "reach1": 8.0, "cone1": 30, "soft1": 0})));
    // half of 30 degrees from a height of 1: 0.268 of the frame's height
    assert!(at(&spot, 0.5, 0.3)[1] > 0.6 && at(&spot, 0.5, 0.14)[1] < 0.02, "{:?} {:?}", at(&spot, 0.5, 0.3), at(&spot, 0.5, 0.14));
    let red = f.run(&flat, "relight", with(json!({"type1": "directional", "at1": [0.5, 0.5], "height1": 1.0, "power1": 100, "color1": [1, 0, 0, 1]})));
    let c = at(&red, 0.1, 0.1);
    assert!((c[0] - 1.0).abs() < 0.03 && c[1] < 0.01 && c[2] < 0.01, "{c:?}");
    // nothing on: the picture, at the light that was there
    let same = f.run(&flat, "relight", with(json!({"ambient": 100})));
    assert!(max_diff(&same, &f.shot(&flat, vec![], 0, |_, _| {}).0) < 2e-3);
    let half = f.run(&flat, "relight", with(json!({"ambient": 50})));
    assert!((at(&half, 0.3, 0.3)[1] - 0.5).abs() < 0.01);
    // things alone are lit
    let things = f.run(&flat, "relight", with(json!({"what": "objects", "ambient": 0})));
    assert!(at(&things, 0.5, 0.5)[1] < 0.02 && (at(&things, 0.1, 0.1)[1] - 1.0).abs() < 0.01);
    // as a matte: how much light there is
    let m = f.run(&flat, "relight", with(json!({"view": "matte", "type1": "directional", "at1": [0.5, 0.5], "height1": 1.0, "power1": 50})));
    assert!((m.at(50, 50)[0] - 0.25).abs() < 0.02, "half of the picture is there, over black: {:?}", m.at(50, 50));
    let n = f.run(&flat, "relight", json!({"view": "normals", "detail": 0, "smooth": 0}));
    let mid = n.at(W as usize / 2, H as usize / 2);
    assert!((mid[0] - 0.5).abs() < 0.02 && (mid[2] - 1.0).abs() < 0.02, "{mid:?}");
    // to the right red, up green
    let of = |dx: f64, dy: f64| n.at(((BALL.0[0] * W as f64) + dx * BALL.1 * H as f64) as usize, ((BALL.0[1] + dy * BALL.1) * H as f64) as usize);
    assert!(of(0.6, 0.0)[0] > 0.7 && of(-0.6, 0.0)[0] < 0.3 && of(0.0, -0.6)[1] > 0.7 && of(0.0, 0.6)[1] < 0.3, "{:?} {:?}", of(0.6, 0.0), of(0.0, -0.6));
    // shine: where the ball reflects the light, not beside it
    let shine = |k: u32| f.run(&flat, "relight", json!({"ambient": 100, "detail": 0, "smooth": 0, "type1": "directional", "at1": [0.5, 0.5], "height1": 1.0, "power1": 20, "shine": k}));
    let (dull, shiny) = (shine(0), shine(100));
    let side = (0.5 + 0.21 * H as f32 / W as f32, 0.5);
    println!("shine in the middle {:.3}, beside it {:.3}", at(&shiny, 0.5, 0.5)[1] - at(&dull, 0.5, 0.5)[1], at(&shiny, side.0, side.1)[1] - at(&dull, side.0, side.1)[1]);
    assert!(at(&shiny, 0.5, 0.5)[1] > at(&dull, 0.5, 0.5)[1] + 0.2 && (at(&shiny, side.0, side.1)[1] - at(&dull, side.0, side.1)[1]).abs() < 0.02);
}

// ------------------------------------------------------------------ fx-sky
fn horizon(u: f64) -> f64 {
    0.45 + 0.08 * (u * 7.0).sin()
}
fn land() -> Pic {
    Pic::from_fn(W as usize, H as usize, |x, y, _, _| {
        let u = x * H as f32 / W as f32;
        let px = 1.0 / H as f32;
        let k = ((horizon(u as f64) as f32 - y) / px + 0.5).clamp(0.0, 1.0);
        let g = 0.15 + 0.35 * fbm(x * 20.0, y * 20.0, 4, 3);
        let c = mix3([g * 0.8, g, g * 0.5], [0.55, 0.7, 0.9], k);
        [c[0], c[1], c[2], 1.0]
    })
}
fn under_sky(name: &str) -> Found {
    let mut f = Found::new(name);
    f.mask(&mask::sky(), Subject::Sky, |u, v| (horizon(u) - v) * 270.0 + 0.5);
    f
}
/// Where the sky was is the new one, what stands before it is not touched but by its light; the sky is drawn from the colours that are set.
#[test]
fn another_sky_stands_where_it_was() {
    let f = under_sky("sky");
    let p = land();
    let of = |v: Value| f.run(&p, "sky", v);
    let got = of(json!({"top": [1, 0, 0, 1], "horizon": [0, 0, 1, 1], "clouds": 0, "relight": 0, "haze": 0}));
    save_png("sky-plain", &got);
    let top = got.at(480, 4);
    assert!(top[0] > 0.85 && top[2] < 0.45 && top[1] < 0.05, "{top:?}");
    let (mut off, mut n) = (0.0f32, 0);
    for y in (0..H as usize).step_by(7) {
        for x in (0..W as usize).step_by(7) {
            let d = (y as f64 + 0.5) / H as f64 - horizon((x as f64 + 0.5) / W as f64);
            if d > 8.0 / H as f64 {
                off = off.max(diff(got.at(x, y), p.at(x, y)));
                n += 1
            } else if d < -8.0 / H as f64 {
                assert!(got.at(x, y)[1] < 0.06, "({x}, {y}) {:?}", got.at(x, y))
            }
        }
    }
    println!("{n} places of the ground: {off:.4} off");
    assert!(off < 0.02, "{off}");
    // a warm evening lights the ground, brighter things stay brighter
    let warm = of(json!({"top": [1, 0.35, 0.1, 1], "horizon": [1, 0.5, 0.2, 1], "clouds": 0, "relight": 100, "haze": 0}));
    let (a, b) = (p.crop(0, 400, W as usize, 130).mean(), warm.crop(0, 400, W as usize, 130).mean());
    assert!(b[0] / b[2] > 1.25 * a[0] / a[2], "{a:?} {b:?}");
    // its brightness is kept, or not
    let bright = |k: u32| { let g = of(json!({"top": [1, 0.9, 0.8, 1], "horizon": [1, 0.9, 0.8, 1], "clouds": 0, "relight": 100, "haze": 0, "brightness": k})); let m = g.crop(0, 400, W as usize, 130).mean(); lin(m[1]) / lin(p.crop(0, 400, W as usize, 130).mean()[1]) };
    println!("brightness {:.3} kept, {:.3} not", bright(100), bright(0));
    assert!((bright(100) - 1.0).abs() < 0.1 && bright(0) > 1.3);
    // haze: over the ground the sky is more of its colour at the horizon, high up it is not
    let haze = |k: u32| of(json!({"top": [1, 0, 0, 1], "horizon": [0, 0, 1, 1], "clouds": 0, "relight": 0, "haze": k}));
    let (clear, thick) = (haze(0), haze(100));
    let x = 224; // (where the ground is highest)
    let y = ((horizon((x as f64 + 0.5) / W as f64)) * H as f64) as usize - 10;
    println!("10 px over the ground {:?}, with haze {:?}", clear.at(x, y), thick.at(x, y));
    assert!(thick.at(x, y)[0] < clear.at(x, y)[0] - 0.1 && diff(thick.at(x, 4), clear.at(x, 4)) < 0.01);
    // clouds are something, and move
    let cl = |t: i64| f.shot(&p, vec![effect("sky", json!({"clouds": 70, "relight": 0, "speed": 0.5}))], t, |_, _| {}).0;
    let (c0, c1) = (cl(0), cl(24));
    save_png("sky-clouds", &c0);
    let top = |p: &Pic| p.crop(0, 0, W as usize, 160);
    assert!(max_diff(&top(&c0), &top(&of(json!({"clouds": 0, "relight": 0})))) > 0.1 && max_diff(&top(&c0), &top(&c1)) > 0.05);
    // its mask
    let m = of(json!({"show_mask": true}));
    assert!(m.at(480, 10)[0] > 0.98 && m.at(480, 500)[0] < 0.02);
}
/// It lies on the picture of the clip, however that lies, and goes along with the track.
#[test]
fn the_sky_goes_along() {
    let f = under_sky("sky2");
    let p = land();
    let v = json!({"clouds": 80, "relight": 0, "haze": 0, "speed": 0});
    let place = |c: &mut Clip| {
        let s = schemas::clip_video();
        c.video.set_json(s, "zoom", &json!([1.4, 1.4]), None).unwrap();
        c.video.set_f(s, "rotation", 12.0).unwrap()
    };
    // the same picture, zoomed and turned: the sky with it
    let (flat, _) = f.shot(&p, vec![effect("sky", v.clone())], 0, |_, _| {});
    let (turned, _) = f.shot(&p, vec![effect("sky", v.clone())], 0, |_, c| place(c));
    let (want, _) = Found::new("no").shot(&flat, vec![], 0, |_, c| place(c));
    let d = psnr(&turned.crop(100, 40, 760, 460), &want.crop(100, 40, 760, 460));
    println!("turned with its clip: {d:.1} dB");
    assert!(d > 30.0, "{d}");
    // a track of the effect takes the sky along by what it says
    let mut e = effect("sky", v);
    e.masks = vec![Arc::new(pn_model::vector::VShape::new(901, pn_model::vector::ellipse([0.5, 0.2], [0.2, 0.1])))];
    let (a, _) = f.shot(&p, vec![e.clone()], 0, |_, _| {});
    e.mask_params.set_json(schemas::window(), "track_pos", &json!([0.05, 0.0]), None).unwrap();
    let (b, _) = f.shot(&p, vec![e], 0, |_, _| {});
    let there = b.crop(200, 10, 600, 150);
    let d = |k: usize| psnr(&a.crop(200 - k, 10, 600, 150), &there);
    println!("with a track of 48 px: {:.1} dB there, {:.1} where it was", d(48), d(0));
    assert!(d(48) > 40.0 && d(48) > d(0) + 10.0);
}

// ------------------------------------------------------------------ fx-surface-track
/// A quarter of the frame, bent.
fn bent(u: f64, v: f64) -> [f64; 2] {
    [0.3 + 0.4 * u + 0.03 * (v * 5.0).sin(), 0.25 + 0.5 * v + 0.04 * (u * 4.0).sin()]
}
fn surface() -> (Found, Outline) {
    let o = Outline { of: OutlineOf::Surface, quad: Some([[0.3, 0.25], [0.7, 0.25], [0.7, 0.75], [0.3, 0.75]]), frame: 0, first: 0, last: 20, size: 12, ..Default::default() };
    let mut f = Found::new("surface");
    let n = CELLS + 1;
    f.keep(&o, Subject::Surface, |_| {
        let mut m = Mask::empty((n * n) as u32, points::ROWS + MAP as u32);
        for i in 0..n * n {
            let p = bent((i % n) as f64 / CELLS as f64, (i / n) as f64 / CELLS as f64);
            points::put(&mut m, i, [p[0] as f32, p[1] as f32], 1.0)
        }
        // something stands before the left third
        for y in 0..MAP {
            (0..MAP / 3).for_each(|x| m.v[(points::ROWS as usize + y) * n * n + x] = 255)
        }
        m
    });
    (f, o)
}
/// A composition that is a checker of two colours.
fn checker(p: &mut Project) -> Id {
    let g: Comp = serde_json::from_value(json!({"id": 700, "name": "Graphic", "nodes": [{"id": 1, "type": "gen.checkerboard", "params": {"size": 120, "a": [1, 1, 0, 1], "b": [0, 0, 1, 1]}}], "output": 1})).unwrap_or_else(|e| panic!("{e}"));
    p.comps.insert(700, Arc::new(g));
    p.next_id = p.next_id.max(1000);
    700
}
/// The graphic lies on the mesh, is hidden where something stands before it, and is nowhere else.
#[test]
fn a_graphic_lies_on_the_surface() {
    let (f, o) = surface();
    let p = Pic::from_fn(W as usize, H as usize, |x, y, _, _| { let g = 0.3 + 0.2 * fbm(x * 8.0, y * 8.0, 4, 3); [g, g, g, 1.0] });
    let track = serde_json::to_string(&o).unwrap();
    let shot = |v: Value| {
        f.shot(&p, vec![effect("surface", json!({"track": track}))], 0, |pr, c| {
            let g = checker(pr);
            c.fx[0].comp = g;
            let s = schemas::video_fx("surface").unwrap();
            v.as_object().unwrap().iter().for_each(|(k, x)| drop(c.fx[0].params.set_json(s, k, x, None)))
        })
    };
    let (got, info) = shot(json!({"occlude": 0}));
    assert!(info.warnings.is_empty(), "{:?}", info.warnings);
    save_png("surface-got", &got);
    // the graphic alone, as it is
    let plain = {
        let (a, _) = f.shot(&p, vec![Effect { comp: 700, ..Effect::new(9, "comp") }], 0, |pr, _| drop(checker(pr)));
        a
    };
    let (mut off, mut n) = (0, 0);
    for j in 1..24 {
        for i in 1..24 {
            let (u, v) = (i as f64 / 24.0 + 0.004, j as f64 / 24.0 + 0.004);
            let at = bent(u, v);
            let g = got.at((at[0] * W as f64) as usize, (at[1] * H as f64) as usize);
            let want = plain.at((u * W as f64) as usize, (v * H as f64) as usize);
            n += 1;
            off += (diff(g, want) > 0.25) as usize
        }
    }
    println!("{off} of {n} places are another colour");
    assert!(off * 12 <= n, "{off} of {n}");
    // beyond the surface nothing changed
    for (x, y) in [(100, 100), (900, 500), (480, 60), (200, 300)] {
        assert!(diff(got.at(x, y), p.at(x, y)) < 1e-3, "({x}, {y})")
    }
    let (hid, _) = shot(json!({"feather": 0, "edges": 0}));
    let (a, b) = (bent(0.15, 0.5), bent(0.7, 0.5));
    let px = |q: [f64; 2]| ((q[0] * W as f64) as usize, (q[1] * H as f64) as usize);
    assert!(diff(hid.at(px(a).0, px(a).1), p.at(px(a).0, px(a).1)) < 0.02, "what stands before it");
    assert!(diff(hid.at(px(b).0, px(b).1), got.at(px(b).0, px(b).1)) < 0.02);
    // its blend mode: multiplied, yellow takes the blue of what is under it and leaves the rest
    let (times, _) = shot(json!({"occlude": 0, "blend": "multiply"}));
    let at = bent(0.5 / 8.0 + 0.01, 0.5 / 4.5 + 0.01);
    let (x, y) = px(at);
    let (g, t, w) = (got.at(x, y), times.at(x, y), p.at(x, y));
    (0..3).for_each(|k| assert!((t[k] - g[k] * w[k]).abs() < 0.02, "{t:?} {g:?} {w:?}"));
    // the light of the surface on it: where the cloth is lighter than around, so is the graphic
    let folds = Pic::from_fn(W as usize, H as usize, |x, _, _, _| { let g = 0.4 + 0.25 * (x * 60.0).sin(); [g, g, g, 1.0] });
    let on = |shade: f64| {
        f.shot(&folds, vec![effect("surface", json!({"track": track, "occlude": 0, "shade": shade}))], 0, |pr, c| c.fx[0].comp = checker(pr)).0
    };
    let (flat, lit) = (on(0.0), on(100.0));
    // (two places of one field, on a light fold and on a dark one)
    let light = |p: &Pic| { let row: Vec<f64> = (0..60).map(|i| { let q = px(bent(0.515 + i as f64 * 0.0015, 0.47)); lin(p.at(q.0, q.1).iter().take(3).fold(0.0f32, |a, b| a.max(*b))) }).collect(); row.iter().copied().fold(0.0, f64::max) / row.iter().copied().fold(9.0, f64::min).max(1e-3) };
    println!("light over a fold: {:.2} without, {:.2} with it", light(&flat), light(&lit));
    assert!(light(&flat) < 1.4 && light(&lit) > 3.0);
    let (clear, _) = shot(json!({"opacity": 0}));
    assert!(max_diff(&clear, &f.shot(&p, vec![], 0, |_, _| {}).0) < 1e-3);
    // turned, zoomed: with the picture
    let place = |c: &mut Clip| {
        let s = schemas::clip_video();
        c.video.set_json(s, "zoom", &json!([1.3, 1.3]), None).unwrap();
        c.video.set_f(s, "rotation", -15.0).unwrap()
    };
    let (turned, _) = f.shot(&p, vec![effect("surface", json!({"track": track, "occlude": 0}))], 0, |pr, c| {
        c.fx[0].comp = checker(pr);
        place(c)
    });
    let (want, _) = Found::new("no").shot(&got, vec![], 0, |_, c| place(c));
    println!("turned with its clip: {:.1} dB", psnr(&turned, &want));
    assert!(psnr(&turned, &want) > 24.0);
}

// ------------------------------------------------------------------ fx-face-retouch
/// A face of points: a drawn one, its eyes at a distance of 120 px.
fn face_points() -> Vec<[f32; 2]> {
    let mut v = vec![];
    let ring = |c: [f32; 2], a: f32, b: f32, n: usize| (0..n).map(move |i| { let t = std::f32::consts::PI + i as f32 / n as f32 * std::f32::consts::TAU; [c[0] + a * t.cos(), c[1] + b * t.sin()] }).collect::<Vec<_>>();
    let line = |a: [f32; 2], b: [f32; 2], n: usize| (0..n).map(move |i| { let t = i as f32 / (n - 1) as f32; [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t - 4.0 * (1.0 - (2.0 * t - 1.0).powi(2))] }).collect::<Vec<_>>();
    v.extend(ring([420.0, 230.0], 22.0, 10.0, 8));
    v.extend(ring([540.0, 230.0], 22.0, 10.0, 8));
    v.extend(line([395.0, 205.0], [445.0, 203.0], 5));
    v.extend(line([515.0, 203.0], [565.0, 205.0], 5));
    v.extend(line([462.0, 300.0], [498.0, 300.0], 6));
    v.extend(ring([480.0, 345.0], 42.0, 17.0, 12));
    v.extend(ring([480.0, 345.0], 30.0, 6.0, 8));
    v.extend((0..15).map(|i| { let t = std::f32::consts::PI * (1.0 - i as f32 / 14.0); [480.0 + 125.0 * t.cos(), 250.0 + 165.0 * t.sin()] }));
    v.extend([[420.0, 230.0], [540.0, 230.0]]);
    v.into_iter().map(|p: [f32; 2]| [p[0] / W as f32, p[1] / H as f32]).collect()
}
fn with_face() -> Found {
    let mut f = Found::new(&format!("face{:?}", std::thread::current().id()));
    let pts = face_points();
    f.keep(&mask::faces(), Subject::Faces, |_| {
        let mut m = Mask::empty((landmarks::FACES * landmarks::POINTS) as u32, points::ROWS);
        pts.iter().enumerate().for_each(|(i, p)| points::put(&mut m, i, *p, 1.0));
        m
    });
    f
}
/// A picture with skin that has spots, eyes, a mouth with teeth, where the points are.
fn head() -> Pic {
    Pic::from_fn(W as usize, H as usize, |_, _, i, j| {
        let (x, y) = (i as f32 + 0.5, j as f32 + 0.5);
        let mut c = [0.75, 0.55, 0.45];
        let n = 0.02 * gauss(i / 3, j / 3, 5) + 0.008 * gauss(i, j, 9);
        c = c.map(|v| v + n);
        let e = |cx: f32, cy: f32, a: f32, b: f32| (((x - cx) / a).powi(2) + ((y - cy) / b).powi(2)).sqrt();
        for cx in [420.0, 540.0] {
            if e(cx, 230.0, 22.0, 10.0) < 1.0 {
                c = if (x - cx).hypot(y - 230.0) < 8.0 { [0.25, 0.18, 0.12] } else { [0.7, 0.68, 0.66] }
            }
        }
        if e(480.0, 345.0, 42.0, 17.0) < 1.0 {
            c = [0.6 + n, 0.3 + n, 0.3 + n]
        }
        if e(480.0, 345.0, 30.0, 6.0) < 1.0 {
            c = [0.72, 0.66, 0.5]
        }
        [c[0], c[1], c[2], 1.0]
    })
}
/// Whether a place is of the face or its soft edge (what may change).
fn near_face(x: f32, y: f32) -> bool {
    ((x - 480.0) / 175.0).powi(2) + ((y - 250.0) / 215.0).powi(2) < 1.0
}
#[test]
fn what_is_not_of_a_face_does_not_change() {
    let f = with_face();
    let p = head();
    let (plain, _) = f.shot(&p, vec![], 0, |_, _| {});
    let every = json!({"smooth": 100, "shine": 100, "forehead": 100, "cheeks": -80, "blush_amount": 100, "eyes_bright": 100, "eyes_clear": 100, "eyes_size": 100, "eyes_circles": 100, "lips_amount": 100, "lips_size": 100, "teeth": 100, "slim": 100, "jaw": 100, "nose": 100});
    let got = f.run(&p, "face", every);
    save_png("face-was", &plain);
    save_png("face-got", &got);
    let mut far = 0.0f32;
    for y in 0..H as usize {
        for x in 0..W as usize {
            if !near_face(x as f32 + 0.5, y as f32 + 0.5) {
                far = far.max(diff(got.at(x, y), plain.at(x, y)))
            }
        }
    }
    println!("beside the face: {far:.6}");
    assert_eq!(far, 0.0);
    // nothing asked for: the picture itself
    assert_eq!(max_diff(&f.run(&p, "face", json!({})), &plain), 0.0);
}
/// Each does what it is called, where it is.
#[test]
fn features_are_what_is_changed() {
    let f = with_face();
    let p = head();
    let (plain, _) = f.shot(&p, vec![], 0, |_, _| {});
    let of = |v: Value| f.run(&p, "face", v);
    let mean = |p: &Pic, x: usize, y: usize, w: usize, h: usize| p.crop(x, y, w, h).mean();
    let spread = |p: &Pic, x: usize, y: usize, w: usize, h: usize| { let c = p.crop(x, y, w, h); let m = c.mean(); (c.px.iter().map(|q| (q[1] - m[1]).powi(2)).sum::<f32>() / c.px.len() as f32).sqrt() };
    // skin: the spots are weaker, the tone stays; eyes and lips are not skin
    let s = of(json!({"smooth": 100}));
    let (a, b) = (spread(&plain, 375, 275, 50, 40), spread(&s, 375, 275, 50, 40));
    println!("spots {a:.4} -> {b:.4}");
    assert!(b < 0.45 * a && diff(mean(&plain, 375, 275, 50, 40), mean(&s, 375, 275, 50, 40)) < 0.01);
    assert!(max_diff(&plain.crop(412, 226, 16, 8), &s.crop(412, 226, 16, 8)) < 0.02);
    assert!(max_diff(&plain.crop(465, 332, 30, 4), &s.crop(465, 332, 30, 4)) < 4e-3, "{}", max_diff(&plain.crop(465, 332, 30, 4), &s.crop(465, 332, 30, 4)));
    // what shines is weaker, and only that
    let lamp = |p: &Pic, x: f32, y: f32, r: f32, v: f32| Pic::from_fn(W as usize, H as usize, |_, _, i, j| { let c = p.at(i as usize, j as usize); let k = bump(((i as f32 + 0.5 - x).hypot(j as f32 + 0.5 - y) / r).min(1.0)) * v; [c[0] + k, c[1] + k, c[2] + k, 1.0] });
    let oily = lamp(&p, 480.0, 170.0, 22.0, 0.22);
    let dry = f.run(&oily, "face", json!({"shine": 100}));
    let (was, now, skin) = (mean(&oily, 474, 164, 12, 12)[1], mean(&dry, 474, 164, 12, 12)[1], mean(&p, 474, 164, 12, 12)[1]);
    println!("shine {was:.3} -> {now:.3}, the skin {skin:.3}");
    assert!(was - now > 0.5 * (was - skin) && diff(mean(&dry, 380, 290, 20, 20), mean(&oily, 380, 290, 20, 20)) < 0.012);
    // dark under the eyes, less dark
    let tired = lamp(&p, 420.0, 262.0, 20.0, -0.12);
    let awake = f.run(&tired, "face", json!({"eyes_circles": 100}));
    let (was, now) = (mean(&tired, 410, 258, 20, 10)[1], mean(&awake, 410, 258, 20, 10)[1]);
    println!("under the eye {was:.3} -> {now:.3}");
    assert!(now > was + 0.02);
    // what is in the eyes stands out more
    let k = of(json!({"eyes_clear": 100}));
    let (a, b) = (spread(&plain, 404, 224, 32, 12), spread(&k, 404, 224, 32, 12));
    println!("eyes {a:.4} -> {b:.4}");
    assert!(b > 1.1 * a && diff(mean(&k, 380, 290, 20, 20), mean(&plain, 380, 290, 20, 20)) < 1e-3);
    // the whites of the eyes are brighter, the cheek is not
    let e = of(json!({"eyes_bright": 100}));
    assert!(mean(&e, 402, 228, 6, 4)[1] > mean(&plain, 402, 228, 6, 4)[1] + 0.06 && diff(mean(&e, 380, 290, 20, 20), mean(&plain, 380, 290, 20, 20)) < 1e-3);
    // lips take the colour, what is between them does not
    let l = of(json!({"lips": [0.1, 0.1, 0.9, 1.0], "lips_amount": 100}));
    let (lip, was) = (mean(&l, 470, 331, 20, 5), mean(&plain, 470, 331, 20, 5));
    assert!(lip[2] > lip[0] + 0.1 && was[0] > was[2], "{lip:?}");
    assert!(diff(mean(&l, 470, 343, 20, 4), mean(&plain, 470, 343, 20, 4)) < 0.03);
    // teeth are whiter: less yellow, brighter
    let t = of(json!({"teeth": 100}));
    let (a, b) = (mean(&plain, 470, 343, 20, 4), mean(&t, 470, 343, 20, 4));
    assert!((b[0] - b[2]) < 0.6 * (a[0] - a[2]) && b[1] > a[1], "{a:?} {b:?}");
    // forehead and cheeks, up and down
    assert!(mean(&of(json!({"forehead": 100})), 460, 150, 40, 20)[1] > mean(&plain, 460, 150, 40, 20)[1] + 0.03);
    let c = of(json!({"cheeks": -100}));
    assert!(mean(&c, 390, 285, 14, 14)[1] < mean(&plain, 390, 285, 14, 14)[1] - 0.02 && diff(mean(&c, 460, 150, 40, 20), mean(&plain, 460, 150, 40, 20)) < 0.01);
    let r = of(json!({"blush": [1, 0.1, 0.1, 1], "blush_amount": 100}));
    assert!(mean(&r, 390, 285, 14, 14)[0] - mean(&r, 390, 285, 14, 14)[2] > mean(&plain, 390, 285, 14, 14)[0] - mean(&plain, 390, 285, 14, 14)[2] + 0.03);
    // shape: eyes larger and smaller (how many pixels are of the eye), lips fuller, the face slimmer
    let eye = |p: &Pic| p.crop(380, 205, 80, 50).px.iter().filter(|q| (q[0] - q[2]).abs() < 0.09 || q[0] < 0.5).count();
    let (n, big, small) = (eye(&plain), eye(&of(json!({"eyes_size": 100}))), eye(&of(json!({"eyes_size": -100}))));
    println!("eye {n} px, larger {big}, smaller {small}");
    assert!(big as f32 > 1.2 * n as f32 && (small as f32) < 0.85 * n as f32);
    let lips = |p: &Pic| p.crop(420, 310, 120, 70).px.iter().filter(|q| q[0] - q[1] > 0.24).count();
    let (n, full) = (lips(&plain), lips(&of(json!({"lips_size": 100}))));
    println!("lips {n} px, fuller {full}");
    assert!(full as f32 > 1.1 * n as f32);
    // the rest by a picture that says where each place came from, px
    let places = Pic::from_fn(W as usize, H as usize, |_, _, i, j| [(i as f32 + 0.5) / W as f32, (j as f32 + 0.5) / H as f32, 0.5, 1.0]);
    let (still, _) = f.shot(&places, vec![], 0, |_, _| {});
    let from = |v: Value, x: usize, y: usize| { let g = f.run(&places, "face", v); let (a, b) = (g.at(x, y), still.at(x, y)); [(a[0] - b[0]) * W as f32, (a[1] - b[1]) * H as f32] };
    // slimmer: the sides come from further out; the chin does not
    let (l, r, chin) = (from(json!({"slim": 100}), 380, 345), from(json!({"slim": 100}), 580, 345), from(json!({"slim": 100}), 480, 412));
    println!("slim {l:?} {r:?} {chin:?}");
    assert!(l[0] < -2.0 && r[0] > 2.0 && chin[0].abs() < 0.5 && chin[1].abs() < 0.5);
    let wide = from(json!({"slim": -100}), 380, 345);
    assert!(wide[0] > 2.0, "{wide:?}");
    // the jaw: the chin comes from below, the nose stays
    let (chin, nose) = (from(json!({"jaw": 100}), 480, 412), from(json!({"jaw": 100}), 480, 300));
    println!("jaw {chin:?} {nose:?}");
    assert!(chin[1] > 2.0 && nose[0].abs() < 0.3 && nose[1].abs() < 0.3);
    let (a, b, mouth) = (from(json!({"nose": 100}), 465, 300), from(json!({"nose": 100}), 495, 300), from(json!({"nose": 100}), 440, 400));
    println!("nose {a:?} {b:?} {mouth:?}");
    assert!(a[0] < -1.5 && b[0] > 1.5 && mouth[0].abs() < 0.3);
}
/// 1 in the middle, 0 at a radius of 1.
fn bump(r: f32) -> f32 {
    (1.0 - r * r).max(0.0).powi(2)
}
