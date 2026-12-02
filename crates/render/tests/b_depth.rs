//! Depth of a picture as a matte and as what an effect goes by (fx-depth-map), focus (fx-synthetic-focus), background defocus (fx-lens-blur), haze (fx-haze).
//! The depth is made here: what the guess is worth is for crates/vision/tests/depth.rs.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use pn_vision::mask::{self, Mask, MaskTrack, Subject};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const W: u32 = 640;
const H: u32 = 360;
/// Output px per px@1080.
const K: f64 = H as f64 / 1080.0;

/// A recording of which this is the depth (0..1, 1 nearest) over the picture.
struct Deep {
    media: u64,
}
impl Deep {
    fn new(name: &str, n: impl Fn(f64, f64) -> f64) -> Deep {
        let d = Deep::none(name);
        d.write(n);
        d
    }
    fn write(&self, n: impl Fn(f64, f64) -> f64) {
        let (d, w, h) = (self, 256u32, 144u32);
        let mut t = MaskTrack::new(d.media, 0, Subject::GuessedDepth, 1, 0, w, h);
        let v: Vec<u8> = (0..w * h).map(|i| (n(((i % w) as f64 + 0.5) / w as f64, ((i / w) as f64 + 0.5) / h as f64).clamp(0.0, 1.0) * 255.0).round() as u8).collect();
        (0..mask::PIECE).for_each(|_| t.push(&Mask { w, h, v: v.clone() }));
        t.keep(&mask::piece(&mask::depth(), 0)).unwrap()
    }
    /// Nothing was guessed.
    fn none(name: &str) -> Deep {
        set_cache_dir(Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/vision/b_depth")));
        Deep { media: hash64(name.as_bytes(), std::process::id() as u64) | 1 }
    }
    fn shot(&self, pic: &Pic, fx: Vec<Effect>, grade: Option<Grade>, t: f64, (w, h): (u32, u32)) -> (Pic, RenderInfo) {
        let mut s = Setup::new(w, h);
        let m = s.clip.media;
        Arc::make_mut(s.p.media.get_mut(&m).unwrap()).info.fingerprint = self.media;
        s.clip.fx = fx;
        s.clip.grade = grade.map(Arc::new);
        s.p.color.defaults.mode = PipelineMode::Bypass;
        let (p, q) = s.build();
        let f = frame_rgba(pic);
        render_info(&Plan::build(&p, &q, Time::from_secs(t), &RenderOpts { transparent: true, ..opts(w, h) }), &move |_: &Need| Some(f.clone()))
    }
    fn run(&self, pic: &Pic, kind: &str, v: Value) -> Pic {
        let (p, i) = self.shot(pic, vec![effect(kind, v)], None, 1.0, (W, H));
        assert!(i.warnings.is_empty(), "{:?}", i.warnings);
        p
    }
}
impl Drop for Deep {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(mask::file(self.media, 0, &mask::piece(&mask::depth(), 0)));
    }
}
fn paint(f: impl Fn(f64, f64) -> f64 + Sync) -> Pic {
    Pic::from_fn(W as usize, H as usize, |_, _, i, j| {
        let v = f(i as f64 + 0.5, j as f64 + 0.5) as f32;
        [v, v, v, 1.0]
    })
}
fn lin(v: f32) -> f64 {
    (v.max(0.0) as f64).powf(2.4)
}
fn code(l: f64) -> f64 {
    l.max(0.0).powf(1.0 / 2.4)
}
fn ss(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// Away from the borders, where the map is enlarged from its own border.
fn inner() -> impl Iterator<Item = (usize, usize)> {
    (8..H as usize - 8).step_by(7).flat_map(|y| (12..W as usize - 12).step_by(5).map(move |x| (x, y)))
}

// ------------------------------------------------------------------ fx-depth-map
/// The map is grey, white what is near, between the two distances that are asked for; the matte keeps what lies between them.
#[test]
fn the_map_and_its_matte_are_what_is_asked_for() {
    let d = Deep::new("map", |x, _| 1.0 - x);
    let flat = paint(|_, _| 0.5);
    for (near, far, soft, invert) in [(0.0, 1.0, 0.0, false), (0.2, 0.7, 0.0, false), (0.1, 0.9, 1.0, true)] {
        let p = d.run(&flat, "depth", json!({"near": near, "far": far, "soft": soft, "invert": invert, "edges": 0}));
        for (x, y) in inner() {
            let z = (x as f64 + 0.5) / W as f64;
            let m = 1.0 - ((z - near) / (far - near)).clamp(0.0, 1.0);
            let m = m + (m * m * (3.0 - 2.0 * m) - m) * soft;
            let want = if invert { 1.0 - m } else { m };
            assert!((p.at(x, y)[1] as f64 - want).abs() < 0.012 && p.at(x, y)[3] == 1.0, "map {near} {far} at {x}: {:?} instead of {want}", p.at(x, y));
        }
        let p = d.run(&flat, "depth", json!({"view": "matte", "near": near, "far": far, "soft": soft * 0.2, "invert": invert, "edges": 0}));
        for (x, y) in inner() {
            let z = (x as f64 + 0.5) / W as f64;
            let w = (soft * 0.2).max(1e-3);
            let m = if near <= 0.0 { 1.0 } else { ss(near - w, near, z) } * if far >= 1.0 { 1.0 } else { ss(far + w, far, z) };
            let want = if invert { 1.0 - m } else { m };
            // (a hard end lies within a step of eight bits of the map)
            let ends = [near - w, near, far, far + w].iter().any(|e| (z - e).abs() < 0.008);
            assert!(ends || (p.at(x, y)[3] as f64 - want).abs() < 0.05, "matte {near} {far} at {x}: {:?} instead of {want}", p.at(x, y));
        }
    }
}
/// As a window of a grade: every effect that is a node is limited by it.
#[test]
fn depth_limits_a_node() {
    let d = Deep::new("window", |x, _| x);
    let flat = paint(|_, _| 0.25);
    let shot = |limited: Option<bool>| {
        let mut n = Node { id: 902, kind: NodeType::Fx, inputs: vec![0], fx: "invert".into(), ..Default::default() };
        if let Some(invert) = limited {
            let mut w = Window { id: 700, kind: WindowType::Matte, outline: Some(mask::depth()), invert, ..Default::default() };
            w.params.set(schemas::window(), "softness", [0.0; 4], None).unwrap();
            n.windows.push(w)
        }
        let (p, i) = d.shot(&flat, vec![], Some(Grade { nodes: vec![n], output: 902, ..Default::default() }), 1.0, (W, H));
        assert!(i.warnings.is_empty(), "{:?}", i.warnings);
        p
    };
    let full = shot(None).at(320, 180)[1] as f64;
    assert!((full - 0.75).abs() < 0.01, "{full}");
    for invert in [false, true] {
        let p = shot(Some(invert));
        for (x, y) in inner() {
            let n = (x as f64 + 0.5) / W as f64;
            let n = if invert { 1.0 - n } else { n };
            let want = 0.25 + (full - 0.25) * n;
            assert!((p.at(x, y)[1] as f64 - want).abs() < 0.012, "{invert} at {x}: {} instead of {want}", p.at(x, y)[1]);
        }
    }
}
/// Without a guess nothing changes and it is said; a picture of its own has none to be guessed of.
#[test]
fn what_is_missing_is_said() {
    let d = Deep::none("none");
    let pic = scene(Scene::Vista, W as usize, H as usize);
    let (bare, _) = d.shot(&pic, vec![], None, 1.0, (W, H));
    for (kind, v) in [("depth", json!({})), ("focus", json!({})), ("haze", json!({})), ("lens_blur", json!({"focus": "depth"}))] {
        let (p, i) = d.shot(&pic, vec![effect(kind, v)], None, 1.0, (W, H));
        assert!(max_diff(&p, &bare) < 1e-3, "{kind} {}", max_diff(&p, &bare));
        assert!(i.warnings.iter().any(|w| w.contains("guessed yet") && w.contains("mask op=make")), "{kind}: {:?}", i.warnings);
    }
    // and nothing is asked for where nothing goes by it
    let (_, i) = d.shot(&pic, vec![effect("lens_blur", json!({"focus": "linear"}))], None, 1.0, (W, H));
    assert!(i.warnings.is_empty(), "{:?}", i.warnings);
}
/// A picture that was kept is another one when the map is there, and when it is another map: for what goes by it, and for nothing else.
#[test]
fn a_map_that_is_made_makes_another_picture() {
    let d = Deep::none("another");
    let key = |kind: &str, v: Value, node: bool| {
        let mut s = Setup::new(W, H);
        let m = s.clip.media;
        Arc::make_mut(s.p.media.get_mut(&m).unwrap()).info.fingerprint = d.media;
        let e = effect(kind, v);
        if node {
            let n = Node { id: 902, kind: NodeType::Fx, inputs: vec![0], fx: kind.into(), params: e.params, ..Default::default() };
            s.clip.grade = Some(Arc::new(Grade { nodes: vec![n], output: 902, ..Default::default() }))
        } else {
            s.clip.fx = vec![e]
        }
        let (p, q) = s.build();
        Plan::build(&p, &q, Time::SECOND, &opts(W, H)).identity().unwrap().key
    };
    let all = [("focus", json!({}), true), ("haze", json!({}), true), ("depth", json!({}), true), ("lens_blur", json!({"focus": "depth"}), true), ("lens_blur", json!({"focus": "linear"}), false), ("glow", json!({}), false)];
    let keys = || all.iter().flat_map(|(k, v, by)| [false, true].map(|n| (*k, *by, n, key(k, v.clone(), n)))).collect::<Vec<_>>();
    // (a file is asked about twice a second)
    let wait = || std::thread::sleep(std::time::Duration::from_millis(1200));
    let none = keys();
    d.write(|x, _| x);
    wait();
    let first = keys();
    d.write(|x, _| 1.0 - x);
    wait();
    for ((a, b), c) in none.iter().zip(&first).zip(&keys()) {
        assert_eq!((a.3 != b.3, b.3 != c.3), (a.1, a.1), "{} as a node {}", a.0, a.2);
    }
}
/// A coarse map follows the edges of the picture: where it lies beside them it is brought there.
#[test]
fn a_map_follows_the_edges_of_the_picture() {
    // near to the left of a third; the picture has its edge there, the map as if it had been found 2 px of 256 further
    let edge = 0.34;
    let d = Deep::new("edges", |x, _| ss(edge + 0.012, edge - 0.004, x));
    let pic = paint(|x, _| if x < edge * W as f64 { 0.25 } else { 0.7 });
    let far = |share: f64| {
        let p = d.run(&pic, "depth", json!({"edges": share}));
        let e = (edge * W as f64).round() as i64;
        // how wrong it is in the six pixels on either side of the edge
        (-6..6i64).map(|k| { let x = (e + k) as usize; (p.at(x, 180)[1] as f64 - if k < 0 { 1.0 } else { 0.0 }).abs() }).sum::<f64>() / 12.0
    };
    let (off, on) = (far(0.0), far(100.0));
    println!("EDGE {off:.3} {on:.3}");
    assert!(on < 0.65 * off, "{off} {on}");
}

// ------------------------------------------------------------------ fx-lens-blur by depth, fx-synthetic-focus
/// A field of small lamps on black.
fn lamps() -> Pic {
    paint(|x, y| if (x - 320.5).abs() < 1.0 && (y - 180.5).abs() < 1.0 { 1.0 } else { 0.0 })
}
/// How much of the light of a disc lies in a polygon of this radius (px of the output), and its light in all.
fn within(p: &Pic, r: f64, blades: usize, turn: f64) -> (f64, f64) {
    let (mut inside, mut all) = (0.0, 0.0);
    for y in 0..p.h {
        for x in 0..p.w {
            let l = lin(p.at(x, y)[1]);
            let (dx, dy) = (x as f64 + 0.5 - 320.5, y as f64 + 0.5 - 180.5);
            let seg = std::f64::consts::TAU / blades.max(3) as f64;
            let rim = if blades < 3 { r } else { let t = ((-dy).atan2(-dx) - turn).rem_euclid(seg) - seg * 0.5; r * (seg * 0.5).cos() / t.cos() };
            all += l;
            if dx.hypot(dy) <= rim + 1.5 {
                inside += l
            }
        }
    }
    (inside, all)
}
/// What is not in focus is spread over the aperture: a lens of f/N spreads a difference in nearness of 1 over 170/N px of a 1080-line frame.
#[test]
fn a_lens_spreads_by_its_aperture() {
    let d = Deep::new("lens", |_, _| 0.2);
    let own = within(&lamps(), 1e3, 0, 0.0).1;
    for (stop, blades) in [(1.4, 0usize), (2.8, 6), (2.8, 5), (5.6, 0)] {
        let p = d.run(&lamps(), "focus", json!({"by": "distance", "distance": 0.0, "aperture": stop, "deep": 0, "edges": 0, "blades": blades, "curvature": 0, "boost": 0}));
        let r = (170.0f64 / stop * 0.8).min(120.0) * K;
        // (the light is of a map with eight bits: 0.2 is 51 of 255)
        let (inside, all) = within(&p, r, blades, 0.0);
        let (less, _) = within(&p, r * 0.82 - 1.0, blades, 0.0);
        println!("f/{stop} {blades}: {r:.1} px, {:.3} within, {:.3} in less, light {:.3}", inside / all, less / all, all / own);
        assert!(inside / all > 0.97 && less / all < 0.82, "f/{stop}, {blades} blades: {} {}", inside / all, less / all);
        assert!((all / own - 1.0).abs() < 0.12, "light is kept: {}", all / own);
    }
    // in focus nothing changes
    let pic = scene(Scene::Portrait, W as usize, H as usize);
    let (bare, _) = d.shot(&pic, vec![], None, 1.0, (W, H));
    let sharp = d.run(&pic, "focus", json!({"by": "distance", "distance": 0.8, "aperture": 1.4}));
    assert!(max_diff(&sharp, &bare) < 1.0 / 1023.0, "{}", max_diff(&sharp, &bare));
}
/// The lens blur by depth: sharp at a distance over a range, whole beyond its feather.
#[test]
fn a_background_is_out_of_focus_by_its_depth() {
    for (n, open) in [(0.75, 0.0), (0.5, 0.5), (0.05, 1.0)] {
        let d = Deep::new(&format!("blur{n}"), |_, _| n);
        // sharp at 0.25 +- 0.05, whole from 0.25 + 0.05 + 0.4: at 0.5 the aperture is half open
        let p = d.run(&lamps(), "lens_blur", json!({"focus": "depth", "distance": 0.25, "width": 0.1, "feather": 0.4, "radius": 60, "blades": 6, "curvature": 0, "boost": 0}));
        let r = 60.0 * K * ss(0.05, 0.45, (1.0 - n) - 0.25);
        let (inside, all) = within(&p, r, 6, 0.0);
        let (less, _) = within(&p, r * 0.78 - 1.5, 6, 0.0);
        println!("at {n}: {r:.1} px, {:.3} within, {:.3} in less", inside / all, less / all);
        assert!(inside / all > 0.96, "{n}: {}", inside / all);
        assert!(open == 0.0 || less / all < 0.8, "{n}: {}", less / all);
    }
}
/// A person in front of a light ground, the ground out of focus: the person keeps their edge and nothing of the ground comes over them. In front and out of
/// focus they come over the ground.
#[test]
fn what_is_sharp_keeps_its_edge() {
    let near = |x: f64, y: f64| if (x - 320.0).hypot(y - 180.0) < 100.0 { 1.0 } else { 0.0 };
    let d = Deep::new("edge", |x, y| near(x * W as f64, y * H as f64));
    let pic = paint(|x, y| if near(x, y) > 0.5 { 0.2 } else { 0.8 });
    let v = |at: f64| json!({"by": "distance", "distance": at, "aperture": 2.0, "deep": 0, "boost": 0});
    let p = d.run(&pic, "focus", v(0.0));
    let (mut over, mut ground) = (0f32, 0f32);
    for (x, y) in inner() {
        let r = (x as f64 + 0.5 - 320.0).hypot(y as f64 + 0.5 - 180.0);
        if r < 94.0 {
            over = over.max((p.at(x, y)[1] - 0.2).abs())
        }
        if r > 150.0 {
            ground = ground.max((p.at(x, y)[1] - 0.8).abs())
        }
    }
    println!("SHARP {over:.4} {ground:.4}");
    assert!(over < 0.03 && ground < 0.01, "{over} {ground}");
    // focus on the ground: what is in front is spread over it (the rim of 28 px is grey)
    let p = d.run(&pic, "focus", v(1.0));
    let at = |r: f64| p.at((320.0 + r) as usize, 180)[1];
    println!("FRONT {:?}", [60.0, 80.0, 90.0, 98.0, 104.0, 112.0, 124.0, 150.0].map(at));
    // darker the nearer to the thing, all the way
    assert!([60.0, 80.0, 90.0, 98.0, 104.0, 112.0, 124.0, 150.0].windows(2).all(|r| at(r[1]) > at(r[0]) - 0.012), "{:?}", [60.0, 80.0, 90.0, 98.0, 104.0, 112.0, 124.0, 150.0].map(at));
    assert!((at(150.0) - 0.8).abs() < 0.01 && at(108.0) < 0.78 && at(60.0) < 0.35 && at(90.0) > 0.22, "{:?}", [60.0, 90.0, 108.0, 150.0].map(at));
    // as much as is asked for
    let mut none = v(1.0);
    none["front"] = json!(0);
    let (p, (bare, _)) = (d.run(&pic, "focus", none), d.shot(&pic, vec![], None, 1.0, (W, H)));
    assert!(max_diff(&p, &bare) < 1.0 / 1023.0, "{}", max_diff(&p, &bare));
}
/// The focus follows what is under its point; keyframes of a point rack from thing to thing, not over what lies between them; a distance has keyframes too.
#[test]
fn the_focus_is_racked() {
    // near on the left, far on the right, something very near in between
    let n = |x: f64| if x < 0.4 { 0.8 } else if x < 0.6 { 1.0 } else { 0.2 };
    let d = Deep::new("rack", |x, _| n(x));
    // how far a lamp at a place is spread, px
    let spread = |at: [f64; 2], e: Effect, t: f64| {
        let pic = paint(|x, y| if (x - at[0]).abs() < 1.0 && (y - at[1]).abs() < 1.0 { 1.0 } else { 0.0 });
        let (p, i) = d.shot(&pic, vec![e], None, t, (W, H));
        assert!(i.warnings.is_empty(), "{:?}", i.warnings);
        let (mut s, mut k) = (0.0, 0.0);
        for (i, c) in p.px.iter().enumerate() {
            let l = lin(c[1]);
            s += l * ((i % p.w) as f64 + 0.5 - at[0]).powi(2).max(0.0);
            k += l
        }
        // of a disc: its second moment across is a quarter of the square of its radius
        (4.0 * s / k).sqrt()
    };
    let base = json!({"aperture": 2.0, "deep": 0, "edges": 0, "boost": 0});
    let with = |v: Value| {
        let mut b = base.clone();
        v.as_object().unwrap().iter().for_each(|(k, x)| b[k] = x.clone());
        effect("focus", b)
    };
    let (left, right) = ([120.5, 100.5], [560.5, 260.5]);
    let lens = |dn: f64| 85.0 * K * dn;
    // on the left thing: the right one is 0.6 away, and the other way round
    for (point, l, r) in [([0.19, 0.28], 0.0, 0.6), ([0.88, 0.72], 0.6, 0.0)] {
        let e = with(json!({"point": point}));
        let (a, b) = (spread(left, e.clone(), 1.0), spread(right, e, 1.0));
        assert!((a - lens(l)).abs() < 2.2 && (b - lens(r)).abs() < 2.2, "{point:?}: {a} {b} instead of {} {}", lens(l), lens(r));
    }
    let keyed = |id: &str, a: [f32; 4], b: [f32; 4]| {
        let mut e = with(json!({"by": if id == "point" { "point" } else { "distance" }}));
        e.params.set_keys(schemas::video_fx("focus").unwrap(), id, vec![Keyframe::vec(Time::ZERO, a), Keyframe::vec(Time::SECOND * 2, b)]).unwrap();
        e
    };
    let point = keyed("point", [0.19, 0.28, 0.0, 0.0], [0.88, 0.72, 0.0, 0.0]);
    let distance = keyed("distance", [0.2, 0.0, 0.0, 0.0], [0.8, 0.0, 0.0, 0.0]);
    for (t, f) in [(0.0, 0.0), (0.5, 0.25), (1.0, 0.5), (1.5, 0.75)] {
        // nearness in focus goes evenly from 0.8 to 0.2
        let n = 0.8 - 0.6 * f;
        for (what, e) in [("point", &point), ("distance", &distance)] {
            let (a, b) = (spread(left, e.clone(), t), spread(right, e.clone(), t));
            let want = (lens(0.8 - n), lens(n - 0.2));
            println!("RACK {what} {t}: {a:.1} {b:.1}, {want:.1?}");
            assert!((a - want.0).abs() < 2.4 && (b - want.1).abs() < 2.4, "{what} at {t}: {a} {b} instead of {want:?}");
        }
    }
}

// ------------------------------------------------------------------ fx-haze
/// What is left of the light of a point is exp(-density x way), the rest is the light of the air.
#[test]
fn haze_follows_the_exponential_law() {
    let d = Deep::new("haze", |x, _| 1.0 - x);
    let air = lin(0.8);
    let dark = paint(|_, _| 0.35);
    let (bare, _) = d.shot(&dark, vec![], None, 1.0, (W, H));
    let of = bare.at(320, 180)[1];
    for (density, start) in [(60.0, 0.0), (150.0, 0.0), (40.0, 0.3), (300.0, 0.5)] {
        // (the air is a swatch: sRGB, painted in light)
        let swatch = |l: f64| if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
        let c = swatch(air);
        let p = d.run(&dark, "haze", json!({"density": density, "start": start, "color": [c, c, c, 1.0], "scatter": 0, "halo": 0, "rays": 0, "turbulence": 0}));
        for (x, y) in inner() {
            let z = (x as f64 + 0.5) / W as f64;
            let t = (-density / 100.0 * 2.5 * (z - start).max(0.0)).exp();
            let want = code(lin(of) * t + air * (1.0 - t));
            assert!((p.at(x, y)[1] as f64 - want).abs() < 0.012, "{density} from {start} at {z:.3}: {} instead of {want}", p.at(x, y)[1]);
        }
    }
    assert!(max_diff(&d.run(&dark, "haze", json!({"density": 0})), &bare) == 0.0);
}
/// It lies on the ground when it is told to, its light comes from a side, lights have halos and rays in it, it moves when it is turbulent, always the same way.
#[test]
fn haze_has_a_height_a_light_and_turbulence() {
    let d = Deep::new("haze2", |_, _| 0.3);
    let dark = paint(|_, _| 0.2);
    let one = |v: Value| {
        let mut b = json!({"density": 60, "scatter": 0, "halo": 0, "rays": 0, "turbulence": 0, "color": [0.8, 0.8, 0.8, 1.0]});
        v.as_object().unwrap().iter().for_each(|(k, x)| b[k] = x.clone());
        d.run(&dark, "haze", b)
    };
    let even = one(json!({}));
    let low = one(json!({"height": 0.4, "falloff": 50}));
    // up to the height as it is everywhere, above it less and less
    let at = |p: &Pic, y: usize| p.at(320, y)[1];
    assert!((at(&low, 300) - at(&even, 300)).abs() < 2e-3, "{} {}", at(&low, 300), at(&even, 300));
    let l: Vec<f32> = [200, 150, 100, 50].iter().map(|y| at(&low, *y)).collect();
    assert!(l.windows(2).all(|w| w[1] < w[0] - 1e-3) && l[3] < 0.25, "{l:?}");
    // above it the way is shorter by exp(-(height above) x (1 + 24 x falloff)); the law holds for what is left
    let way = |v: f32| -(((lin(v) - lin(0.8)) / (lin(0.2) - lin(0.8))).max(1e-9)).ln();
    for y in [200usize, 180, 160, 140] {
        let (w0, w1) = (way(at(&even, y)), way(at(&low, y)));
        let up = 1.0 - (y as f64 + 0.5) / H as f64;
        let want = (-(up - 0.4) * 13.0f64).exp();
        assert!((w1 / w0 - want).abs() < 0.012, "at {y}: {} instead of {want}", w1 / w0);
    }
    let lit = one(json!({"scatter": 100, "light": [0.25, 0.5]}));
    assert!(lit.at(160, 180)[1] > lit.at(560, 180)[1] + 0.05 && lit.at(560, 180)[1] >= even.at(560, 180)[1] - 1e-3);
    // a lamp: its halo is where there is haze
    let lamp = |v: Value, deep: &Deep| {
        let pic = paint(|x, y| if (x - 320.0).hypot(y - 180.0) < 10.0 { 1.0 } else { 0.05 });
        let mut b = json!({"density": 60, "scatter": 0, "halo": 0, "rays": 0, "color": [0.1, 0.1, 0.1, 1.0]});
        v.as_object().unwrap().iter().for_each(|(k, x)| b[k] = x.clone());
        deep.run(&pic, "haze", b)
    };
    let near = Deep::new("haze3", |_, _| 1.0);
    for v in [json!({"halo": 100}), json!({"rays": 100, "light": [0.45, 0.5]})] {
        let (a, b) = (lamp(json!({}), &d), lamp(v.clone(), &d));
        assert!(max_diff(&a, &b) > 0.02, "{v}");
        assert!(max_diff(&lamp(json!({}), &near), &lamp(v.clone(), &near)) < 2e-3, "{v}: no haze, no halo");
    }
    let turb = |t: f64, seed: i32| {
        let (p, _) = d.shot(&dark, vec![effect("haze", json!({"density": 60, "scatter": 0, "halo": 0, "turbulence": 80, "speed": 1, "seed": seed}))], None, t, (W, H));
        p
    };
    let (a, b) = (turb(1.0, 3), turb(1.0, 3));
    assert!(a.px == b.px && max_diff(&a, &turb(2.0, 3)) > 0.01 && max_diff(&a, &turb(1.0, 4)) > 0.01);
    // (it makes the haze thicker and thinner, not more of it)
    let mean = |p: &Pic| p.px.iter().map(|c| way(c[1])).sum::<f64>() / p.px.len() as f64;
    let (m, e) = (mean(&a), mean(&one(json!({}))));
    assert!((m / e - 1.0).abs() < 0.25, "{m} {e}");
}
const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stored");
/// On a ramp of depth from left to right and a ball in front: what goes by it is the stored picture, twice the same, and each is another one.
#[test]
fn what_goes_by_depth_is_the_stored_picture() {
    let bless = std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1");
    let d = Deep::new("golden", |x, y| if (x - 0.3).hypot((y - 0.55) * 0.5625) < 0.14 { 0.95 } else { 0.1 + 0.7 * x });
    let scene = Pic::from_fn(W as usize, H as usize, |_, _, i, j| {
        let (u, v) = ((i as f32 + 0.5) / W as f32, (j as f32 + 0.5) / H as f32);
        let ball = (u - 0.3).hypot((v - 0.55) * 0.5625) < 0.14;
        let lamp = [(0.12, 0.2), (0.5, 0.18), (0.66, 0.3), (0.82, 0.2), (0.93, 0.42)].iter().any(|(x, y)| ((u - x) * W as f32).hypot((v - y) * H as f32) < 4.0);
        let check = if ((i / 20) + (j / 20)) % 2 == 0 { 0.34 } else { 0.22 };
        match (ball, lamp) {
            (true, _) => [0.75, 0.25 + 0.3 * v, 0.2, 1.0],
            (_, true) => [1.0, 0.95, 0.8, 1.0],
            _ => [check * 0.8, check, check * (0.8 + 0.6 * u), 1.0],
        }
    });
    let shots = [
        ("map", "depth", json!({"near": 0.1, "far": 0.9})),
        ("matte", "depth", json!({"view": "matte", "near": 0.0, "far": 0.45, "soft": 0.15})),
        ("focus-near", "focus", json!({"by": "point", "point": [0.3, 0.55], "aperture": 1.8})),
        ("focus-far", "focus", json!({"by": "distance", "distance": 0.85, "aperture": 1.4, "blades": 6, "curvature": 0, "boost": 60, "threshold": 0.6})),
        ("lens", "lens_blur", json!({"focus": "depth", "distance": 0.05, "radius": 30})),
        ("haze", "haze", json!({"density": 120, "color": [0.7, 0.75, 0.85, 1.0]})),
        ("haze-height", "haze", json!({"density": 160, "height": 0.4, "falloff": 50, "turbulence": 70, "seed": 3})),
        ("haze-light", "haze", json!({"density": 90, "light": [0.8, 0.15], "scatter": 80, "halo": 60, "rays": 70})),
    ];
    let mut seen: Vec<(&str, Pic)> = vec![];
    let mut sheet = Sheet::new(4, 320, 180);
    for (name, kind, v) in shots {
        let shot = || d.shot(&scene, vec![effect(kind, v.clone())], None, 1.0, (W, H));
        let (pic, i) = shot();
        assert!(i.warnings.is_empty(), "{name}: {:?}", i.warnings);
        // over black, as it is seen
        let over = |p: &Pic| Pic { px: p.px.iter().map(|c| [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), 1.0]).collect(), ..*p };
        let (pic, again) = (over(&pic), over(&shot().0));
        assert!(pic.finite() && pic.px == again.px, "{name}");
        let file = std::path::Path::new(DIR).join(format!("deep-{name}.png"));
        if bless {
            std::fs::write(&file, png(W as usize, H as usize, &pic.px.iter().map(|c| [0, 1, 2].map(|k| (c[k] * 255.0).round() as u8)).collect::<Vec<_>>())).unwrap();
        }
        let want = Pic::from_image(&pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display())));
        let off = max_diff(&pic, &want);
        assert!((want.w, want.h) == (pic.w, pic.h) && off <= 1.0 / 255.0, "{name}: {:.2} codes off", off * 255.0);
        for (other, o) in &seen {
            assert!(psnr(&pic, o) < 40.0, "{name} looks like {other}");
        }
        assert!(psnr(&pic, &scene) < 40.0, "{name} does nothing");
        sheet.add(name, &pic);
        seen.push((name, pic));
    }
    if std::env::var_os("POUNCE_SHEETS").is_some() {
        println!("{}", sheet.save("deep_golden").display());
    }
}
