//! Transitions: exact ends, continuous, correct with transparency, resolution independent, repeatable.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::schemas;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};

/// Two clips and the transition between them.
struct Pair {
    p: ProjectRef,
    s: SequenceRef,
    tr: Transition,
    a: FrameRef,
    b: FrameRef,
    /// What drives an image wipe.
    matte: FrameRef,
}
/// Brightness that rises in rings and to the right, with detail in it.
fn rings(w: u32, h: u32) -> Pic {
    Pic::from_fn(w as usize, h as usize, |x, y, _, _| {
        let r = (x - 0.6).hypot(y - 0.4);
        let v = (0.35 * x + 0.25 + 0.2 * (r * 14.0).sin() + 0.1 * (fbm(x * 9.0, y * 9.0, 3, 5) - 0.5)).clamp(0.0, 1.0);
        [v, v, v, 1.0]
    })
}
impl Pair {
    fn new(kind: &str, v: Value, w: u32, h: u32) -> Pair {
        let (a, b) = (scene_frame(Scene::Portrait, w as usize, h as usize), scene_frame(Scene::Vista, w as usize, h as usize));
        Pair::of(kind, v, w, h, a, b)
    }
    fn of(kind: &str, v: Value, w: u32, h: u32, a: FrameRef, b: FrameRef) -> Pair {
        let (p, s) = Setup::new(w, h).build();
        let schema = schemas::transition(kind).unwrap_or_else(|| panic!("no transition '{kind}'"));
        let mut tr = Transition { kind: kind.into(), dur: Time::SECOND, ..Default::default() };
        for (k, x) in v.as_object().unwrap() {
            tr.params.set_json(schema, k, x, None).unwrap()
        }
        let matte = frame_rgba(&rings(w, h));
        Pair { p, s, tr, a, b, matte }
    }
    /// What the engine renders at a progress. `sides`: which of the two clips exist.
    fn plan(&self, progress: f32, o: &RenderOpts, sides: (bool, bool)) -> Plan {
        let t = self.s.rate.snap_down(Time::from_secs(1.5 + progress as f64));
        let mut plan = Plan::build(&self.p, &self.s, t, o);
        let Some(Item::Layer(a)) = plan.items.pop() else { panic!("one layer expected") };
        let mut b = a.clone();
        let mut need = plan.needs[0].clone();
        need.media = 4242;
        plan.needs.push(need);
        b.content = Content::Frame { need: 1, blend: None };
        // as `Plan::matte` makes it
        let matte = (self.tr.kind == "matte_wipe").then(|| {
            let need = Need { media: 4343, ..plan.needs[0].clone() };
            plan.needs.push(need);
            let pipeline = ColorPipeline { mode: PipelineMode::Bypass, ..Default::default() };
            Box::new(Layer { content: Content::Frame { need: 2, blend: None }, pipeline, grade: None, ..a.clone() })
        });
        plan.items.push(Item::Transition { tr: self.tr.clone(), progress, seed: b.clip.id, a: sides.0.then_some(a), b: sides.1.then_some(b), matte });
        plan
    }
    fn frames(&self) -> impl Fn(&Need) -> Option<FrameRef> + Sync {
        let (a, b, m) = (self.a.clone(), self.b.clone(), self.matte.clone());
        move |n: &Need| {
            Some(match n.media {
                4242 => b.clone(),
                4343 => m.clone(),
                _ => a.clone(),
            })
        }
    }
    fn at(&self, progress: f32, o: &RenderOpts) -> Pic {
        render_plan(&self.plan(progress, o, (true, true)), &self.frames())
    }
}
fn video() -> impl Iterator<Item = &'static str> {
    schemas::TRANSITIONS.iter().map(|s| s.id).filter(|id| *id != "audio_fade")
}

const W: u32 = 480;
const H: u32 = 270;
fn solid(c: [f32; 4]) -> FrameRef {
    frame_rgba(&Pic::from_fn(W as usize, H as usize, |_, _, _, _| c))
}
fn clear(o: RenderOpts) -> RenderOpts {
    RenderOpts { transparent: true, ..o }
}
fn lin(v: f32) -> f32 {
    v.max(0.0).powf(2.4)
}
const SHAPES: [&str; 12] =
    ["rectangle", "diamond", "triangle", "star", "heart", "oval", "square", "pentagon", "hexagon", "cross", "arrow", "eye"];
/// Settings worth testing besides the defaults.
fn variants(id: &str) -> Vec<Value> {
    let mut v = vec![json!({})];
    match id {
        "wipe" => v.extend([json!({"angle": 30, "softness": 40, "border": 20}), json!({"angle": -90})]),
        "iris" => {
            v.extend(SHAPES.map(|s| json!({"shape": s, "center": [0.3, 0.6], "softness": 30, "rotation": 20})));
            v.push(json!({"shape": "eye", "reverse": true, "border": 12}));
        }
        "clock_wipe" => {
            v.extend([json!({"softness": 50, "clockwise": false}), json!({"blades": 4, "angle": 45, "border": 8, "center": [0.2, 0.7]})])
        }
        "barn_door" => v.extend([json!({"angle": 90, "softness": 50}), json!({"reverse": true, "border": 10})]),
        "bands" => v.extend([
            json!({"pattern": "bands", "angle": 30, "border": 6}),
            json!({"pattern": "checkers", "softness": 30}),
            json!({"angle": 90}),
        ]),
        "x_wipe" => v.push(json!({"softness": 20, "reverse": true, "border": 10})),
        "spiral_wipe" => v.push(json!({"turns": 2.5, "clockwise": false, "softness": 40, "center": [0.6, 0.4], "border": 4})),
        "gradient_wipe" => {
            v.extend(["ink", "diagonal", "radial", "stripes", "grain"].map(|p| json!({"pattern": p, "invert": true, "border": 4})))
        }
        "matte_wipe" => v.extend([
            json!({"softness": 0, "border": 8}),
            json!({"softness": 60, "invert": true}),
            json!({"low": 30, "high": 70}),
            json!({"low": 80, "high": 20, "softness": 0}),
        ]),
        "shake" => v.extend([json!({"amount": 100, "frequency": 30}), json!({"motion_blur": 0})]),
        "film_strip" => v.extend([json!({"direction": "up", "frames": 5}), json!({"direction": "right", "frames": 1, "motion_blur": 0})]),
        "push" | "slide" | "cover" | "whip_pan" | "cube" | "flip" => v.extend(["right", "up", "down"].map(|d| json!({"direction": d}))),
        "split" => v.extend(["vertical", "both"].map(|d| json!({"axis": d, "motion_blur": 0}))),
        "page_turn" => v.extend([json!({"angle": 160}), json!({"angle": 90, "radius": 30, "shadow": 100})]),
        "pixelate" => v.push(json!({"size": 300})),
        "flash" => v.push(json!({"amount": 100, "color": [1.0, 0.6, 0.2, 1.0]})),
        "dip_to_color" => v.extend([json!({"out": 20, "hold": 6, "color": [0.2, 0.5, 0.7, 1.0]}), json!({"out": 100}), json!({"out": 0})]),
        "cross_dissolve" => {
            v.extend([json!({"light": "linear"}), json!({"ease": "custom", "ease_from": [0.9, 0.0], "ease_to": [0.1, 1.0]})])
        }
        "luma_fade" => v.extend([json!({"softness": 0}), json!({"softness": 100, "invert": true})]),
        "zoom_blur" | "spin" | "blur_dissolve" | "glitch" | "light_leak" | "film_burn" => v.push(json!({"amount": 100})),
        _ => {}
    }
    v
}

#[test]
fn ends_are_exact_and_everything_is_sane() {
    let o = clear(opts(W, H));
    let plain = Pair::new("cross_dissolve", json!({}), W, H);
    let (a, b) = (plain.at(0.0, &o), plain.at(1.0, &o));
    for id in video() {
        for v in variants(id) {
            let p = Pair::new(id, v.clone(), W, H);
            assert!(p.at(0.0, &o).px == a.px && p.at(1.0, &o).px == b.px, "{id} {v}: not exactly A and B at the ends");
            for k in [0.02, 0.25, 0.5, 0.75, 0.98] {
                let img = p.at(k, &o);
                for c in &img.px {
                    assert!(c.iter().all(|x| x.is_finite() && x.abs() < 100.0) && (0.0..=1.001).contains(&c[3]), "{id} {v} at {k}: {c:?}");
                }
                assert!(img.px == p.at(k, &o).px, "{id} {v} at {k} is not repeatable");
            }
        }
    }
}
/// The first and last of thirty frames are still close to the clip itself, and no step is much larger than its neighbours.
#[test]
fn nothing_pops() {
    let o = clear(opts(W / 2, H / 2));
    for id in video() {
        let p = Pair::new(id, json!({}), W, H);
        let frames: Vec<Pic> = (0..=30).map(|i| p.at(i as f32 / 30.0, &o)).collect();
        let step = |a: &Pic, b: &Pic| mse(a, b).sqrt();
        let total = step(&frames[0], &frames[30]);
        let steps: Vec<f64> = frames.windows(2).map(|w| step(&w[0], &w[1])).collect();
        let (first, last) = (steps[0], steps[29]);
        assert!(first < total * 0.35 && last < total * 0.35, "{id}: first step {first:.3}, last {last:.3} of {total:.3}");
        let worst = steps.iter().cloned().fold(0.0, f64::max);
        let limit = match id {
            "glitch" | "whip_pan" | "film_burn" | "spin" | "zoom_blur" | "light_leak" | "flash" | "pixelate" | "page_turn" | "shake"
            | "film_strip" => 1.1,
            _ => 0.6,
        };
        assert!(worst < total * limit, "{id}: largest step {worst:.3} of {total:.3}");
    }
}
/// Pictures that do not fill the frame (an upright clip, a title): nothing appears or disappears at the ends, whichever side is the narrow one.
#[test]
fn nothing_pops_where_a_side_is_empty() {
    let o = clear(opts(W / 2, H / 2));
    let full = |c: [f32; 4]| frame_rgba(&Pic::from_fn(W as usize, H as usize, move |_, _, _, _| c));
    let narrow = |c: [f32; 4]| {
        frame_rgba(&Pic::from_fn(
            W as usize,
            H as usize,
            move |x, _, _, _| if (x - W as f32 / H as f32 * 0.5).abs() < 0.3 { c } else { [0.0; 4] },
        ))
    };
    let (warm, cool) = ([0.8, 0.4, 0.2, 1.0], [0.1, 0.3, 0.8, 1.0]);
    let step = |a: &Pic, b: &Pic| mse(a, b).sqrt();
    for id in video() {
        for (name, a, b) in
            [("narrow first", narrow(warm), full(cool)), ("narrow last", full(warm), narrow(cool)), ("both", narrow(warm), narrow(cool))]
        {
            let p = Pair::of(id, json!({}), W, H, a, b);
            let v: Vec<Pic> = (0..=24).map(|i| p.at(i as f32 / 24.0, &o)).collect();
            let total = step(&v[0], &v[24]).max(1e-3);
            for (i, (x, y)) in [(0, (&v[0], &v[1])), (23, (&v[23], &v[24]))] {
                let d = step(x, y);
                assert!(d < total * 0.40, "{id}, {name}: the step at {i} is {d:.3} of {total:.3}");
            }
            if id == "flash" && name == "narrow last" {
                // in the middle it is white all over, not a white column on grey
                let m = p.at(0.5, &o);
                assert!(m.px.iter().all(|c| c[0] > 0.9 && c[3] > 0.9), "the flash fills the frame");
            }
        }
    }
}
#[test]
fn a_missing_side_is_transparent() {
    let o = clear(opts(W / 2, H / 2));
    for id in video() {
        let p = Pair::of(id, json!({}), W, H, solid([0.8, 0.5, 0.2, 1.0]), solid([0.1, 0.4, 0.9, 1.0]));
        for (sides, k) in [((true, false), 1.0), ((false, true), 0.0)] {
            let img = render_plan(&p.plan(k, &o, sides), &p.frames());
            assert!(img.px.iter().all(|c| *c == [0.0; 4]), "{id}: the empty end is not empty");
        }
        let img = render_plan(&p.plan(0.5, &o, (true, false)), &p.frames());
        for c in &img.px {
            assert!(c.iter().all(|x| x.is_finite()) && (0.0..=1.001).contains(&c[3]), "{id}: {c:?}");
        }
        if id == "cross_dissolve" {
            let c = img.at(50, 50);
            assert!((c[3] - 0.5).abs() < 2e-3 && (c[0] - 0.4).abs() < 2e-3, "{c:?}");
        }
    }
}
/// Half transparent pictures of one colour keep it, whatever the transition does with their shapes.
#[test]
fn coverage_stays_premultiplied() {
    let o = clear(opts(W / 2, H / 2));
    let c = [0.5, 0.5, 0.5, 0.5];
    for id in video().filter(|id| {
        !matches!(*id, "additive_dissolve" | "light_leak" | "film_burn" | "glitch" | "dip_to_color" | "flash" | "page_turn" | "film_strip")
    }) {
        let v = if matches!(id, "cube" | "flip") { json!({"shading": 0}) } else { json!({}) };
        let p = Pair::of(id, v, W, H, solid(c), solid(c));
        for k in [0.2, 0.5, 0.8] {
            for v in &p.at(k, &o).px {
                assert!(v[3] <= 0.76 && (v[3] < 0.02 || (v[0] / v[3] - 0.5).abs() < 0.02), "{id} at {k}: {v:?}");
            }
        }
    }
}
#[test]
fn dissolves_mix_as_documented() {
    let o = clear(opts(W / 2, H / 2));
    let (a, b) = ([0.9, 0.3, 0.1, 1.0], [0.2, 0.6, 0.8, 1.0]);
    let at = |id: &str, v: Value, k: f32| Pair::of(id, v, W, H, solid(a), solid(b)).at(k, &o).at(60, 60);
    let close = |got: V4, want: [f32; 3], what: &str| {
        assert!((0..3).all(|c| (got[c] - want[c]).abs() < 3e-3) && got[3] > 0.999, "{what}: {got:?} want {want:?}")
    };
    for k in [0.2f32, 0.5, 0.7] {
        close(at("cross_dissolve", json!({}), k), std::array::from_fn(|c| a[c] + (b[c] - a[c]) * k), "cross");
        close(at("film_dissolve", json!({}), k), std::array::from_fn(|c| (lin(a[c]) * (1.0 - k) + lin(b[c]) * k).powf(1.0 / 2.4)), "film");
    }
    close(at("additive_dissolve", json!({}), 0.5), std::array::from_fn(|c| (lin(a[c]) + lin(b[c])).powf(1.0 / 2.4)), "additive");
    close(
        at("cross_dissolve", json!({"light": "linear"}), 0.3),
        std::array::from_fn(|c| (lin(a[c]) * 0.7 + lin(b[c]) * 0.3).powf(1.0 / 2.4)),
        "linear",
    );
    for (k, fa, fb) in [(0.25f32, 1.0f32, 0.5f32), (0.5, 1.0, 1.0), (0.75, 0.5, 1.0)] {
        close(at("non_additive_dissolve", json!({}), k), std::array::from_fn(|c| (a[c] * fa).max(b[c] * fb)), "lighter one");
    }
    close(at("dip_to_color", json!({"color": [1.0, 1.0, 1.0, 1.0]}), 0.5), [1.0; 3], "dip to white");
    close(at("dip_to_color", json!({}), 0.5), [0.0; 3], "dip to black");
}
#[test]
fn wipes_and_moves_are_where_they_should_be() {
    let o = clear(opts(W, H));
    let (red, blue) = ([1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]);
    let share = |id: &str, v: Value, k: f32, box_: [usize; 4]| {
        let p = Pair::of(id, v, W, H, solid(red), solid(blue)).at(k, &o);
        let c = p.crop(box_[0], box_[1], box_[2], box_[3]).mean();
        c[2] / (c[0] + c[2])
    };
    let (w, h) = (W as usize, H as usize);
    let all = [0, 0, w, h];
    // area of B equals progress
    for k in [0.25f32, 0.5, 0.8] {
        assert!((share("wipe", json!({}), k, all) - k).abs() < 0.01);
        assert!((share("wipe", json!({"softness": 60}), 0.5, all) - 0.5).abs() < 0.01);
        assert!((share("barn_door", json!({}), k, all) - k).abs() < 0.01);
        assert!((share("push", json!({}), 0.5, all) - 0.5).abs() < 0.01);
    }
    // B comes from the left when wiping at 0 degrees, from the top at 90; clocks open from twelve; moves go where they point
    assert!(share("wipe", json!({}), 0.5, [0, 0, w / 2 - 4, h]) > 0.99);
    assert!(share("wipe", json!({"angle": 90}), 0.5, [0, 0, w, h / 2 - 4]) > 0.99);
    assert!(
        share("clock_wipe", json!({}), 0.25, [w / 2 + 4, 0, w / 2 - 8, h / 2 - 4]) > 0.99
            && share("clock_wipe", json!({}), 0.25, [0, 0, w / 2 - 4, h]) < 0.01
    );
    assert!(share("push", json!({"direction": "left"}), 0.5, [w / 2 + 40, 0, 100, h]) > 0.99);
    assert!(share("cover", json!({"direction": "down"}), 0.5, [0, 0, w, 60]) > 0.99);
    assert!(share("slide", json!({"direction": "up"}), 0.5, [0, h - 60, w, 60]) > 0.99);
    assert!(
        share("split", json!({"motion_blur": 0}), 0.5, [w / 4 + 4, 0, w / 2 - 8, h]) > 0.99
            && share("split", json!({"motion_blur": 0}), 0.5, [0, 0, w / 4 - 4, h]) < 0.01
    );
    for (id, v) in [
        ("bands", json!({})),
        ("bands", json!({"pattern": "bands"})),
        ("bands", json!({"pattern": "checkers"})),
        ("clock_wipe", json!({"blades": 3, "center": [0.5, 0.5]})),
        ("barn_door", json!({"reverse": true})),
    ] {
        assert!((share(id, v.clone(), 0.5, all) - 0.5).abs() < 0.02, "{id} {v}: {}", share(id, v.clone(), 0.5, all));
    }
    // a reversed iris closes: what is left of A is the shape
    let p = Pair::of("iris", json!({"reverse": true}), W, H, solid(red), solid(blue)).at(0.7, &o);
    assert!(p.at(w / 2, h / 2)[0] > 0.99 && p.at(4, 4)[2] > 0.99);
    // half of the checkers have changed sides, whole ones
    let p = Pair::of("bands", json!({"pattern": "checkers", "count": 8}), W, H, solid(red), solid(blue)).at(0.5, &o);
    assert!((0..8).filter(|i| p.at(i * w / 8 + w / 16, h / 2 + w / 32)[2] > 0.99).count() == 4);
    let p = Pair::of("iris", json!({}), W, H, solid(red), solid(blue)).at(0.3, &o);
    assert!(p.at(w / 2, h / 2)[2] > 0.99 && p.at(4, 4)[0] > 0.99);
}
/// Dark places of the picture change first; the levels, the softness and the direction are measured, and a still of eight bits makes no stairs.
#[test]
fn image_wipes_follow_the_picture() {
    let o = clear(opts(W, H));
    let (red, blue) = ([1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]);
    let (w, h) = (W as usize, H as usize);
    let ramp = |bits: f32| {
        Pic::from_fn(w, h, move |x, _, _, _| {
            let v = x * H as f32 / W as f32;
            let v = if bits > 0.0 { (v * bits).round() / bits } else { v };
            [v, v, v, 1.0]
        })
    };
    let at = |v: Value, k: f32, m: &Pic| {
        let mut p = Pair::of("matte_wipe", v, W, H, solid(red), solid(blue));
        p.matte = frame_rgba(m);
        p.at(k, &o)
    };
    // how far B has come, pixels from the left
    let reach = |p: &Pic| p.crop(0, h / 2, w, 1).px.iter().map(|c| c[2] as f64).sum::<f64>();
    let m = ramp(0.0);
    let hard = json!({"softness": 0});
    for k in [0.2f32, 0.5, 0.8] {
        let r = reach(&at(hard.clone(), k, &m));
        assert!((r - k as f64 * w as f64).abs() < 1.5, "{k}: {r}");
        let r = reach(&at(json!({"softness": 0, "low": 25, "high": 75}), k, &m));
        assert!((r - (0.25 + 0.5 * k as f64) * w as f64).abs() < 1.5, "levels {k}: {r}");
        let p = at(json!({"softness": 0, "invert": true}), k, &m);
        assert!(p.at(w - 2, h / 2)[2] > 0.99 && p.at(2, h / 2)[0] > 0.99, "inverted: bright places first");
        assert!((reach(&p) - k as f64 * w as f64).abs() < 1.5);
        let p = at(json!({"softness": 0, "low": 100, "high": 0}), k, &m);
        assert!((reach(&p) - k as f64 * w as f64).abs() < 1.5 && p.at(w - 2, h / 2)[2] > 0.99, "levels the wrong way round");
    }
    // softness is a share of the brightness: 40 % of the ramp in the middle
    let p = at(json!({"softness": 40}), 0.5, &m);
    let row = p.crop(0, h / 2, w, 1);
    let first = row.px.iter().position(|c| c[2] < 0.99).unwrap() as f64 / w as f64;
    let last = row.px.iter().rposition(|c| c[2] > 0.01).unwrap() as f64 / w as f64;
    assert!((first - 0.3).abs() < 0.04 && (last - 0.7).abs() < 0.04, "{first} {last}");
    // eight bits: a soft edge is still a ramp
    let coarse = at(json!({"softness": 8, "low": 40, "high": 60}), 0.5, &ramp(255.0));
    let fine = at(json!({"softness": 8, "low": 40, "high": 60}), 0.5, &m);
    let db = psnr(&coarse, &fine);
    println!("a soft edge from eight bits: {db:.1} dB against the exact one");
    assert!(db > 34.0, "{db}");
    // without a picture: a plain gradient, and it is said
    let p = Pair::of("matte_wipe", hard, W, H, solid(red), solid(blue));
    let mut plan = p.plan(0.5, &o, (true, true));
    if let Some(Item::Transition { matte, .. }) = plan.items.last_mut() {
        *matte = None
    }
    let (img, info) = render_info(&plan, &p.frames());
    assert!(info.warnings.iter().any(|w| w.contains("image wipe")), "{:?}", info.warnings);
    assert!((reach(&img) - 0.5 * w as f64).abs() < 1.5);
}
/// The picture that drives a wipe is worth the same in every output.
#[test]
fn image_wipes_do_not_depend_on_the_output() {
    let share = |output: &str| {
        let mut p = Pair::of("matte_wipe", json!({"softness": 0}), W, H, solid([1.0, 0.0, 0.0, 1.0]), solid([0.0, 0.0, 1.0, 1.0]));
        let mut q = (*p.p).clone();
        q.color.output = output.into();
        p.p = std::sync::Arc::new(q);
        let img = p.at(0.4, &clear(opts(W, H)));
        img.px.iter().map(|c| (c[2] > c[0]) as u32).sum::<u32>() as f64 / img.px.len() as f64
    };
    let a = share("rec709");
    for x in ["pq", "hlg"] {
        assert!((share(x) - a).abs() < 2e-3, "{x}: {} against {a}", share(x));
    }
}
/// A shake never shows an edge, comes to rest at both ends, and is the same every time.
#[test]
fn shakes_fill_the_frame() {
    let o = clear(opts(W, H));
    let p = Pair::new("shake", json!({"amount": 100}), W, H);
    for i in 1..24 {
        let img = p.at(i as f32 / 24.0, &o);
        assert!(img.px.iter().all(|c| c[3] > 0.999), "frame {i}: an edge shows");
    }
    // it moves: the first half is A somewhere else, not a dissolve
    let (a, mid) = (p.at(0.0, &o), p.at(0.4, &o));
    assert!(psnr(&a, &mid) < 30.0, "{}", psnr(&a, &mid));
    let dissolve = Pair::new("cross_dissolve", json!({}), W, H).at(0.4, &o);
    assert!((mid.mean()[0] - a.mean()[0]).abs() < (dissolve.mean()[0] - a.mean()[0]).abs() + 0.02);
}
/// The strip runs the way it is told to, whole frames long: after its run the last frame stands where the first one stood.
#[test]
fn film_strips_run_past() {
    let o = clear(opts(W, H));
    let (red, blue) = ([1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]);
    let (w, h) = (W as usize, H as usize);
    for (d, box_) in
        [("left", [w - 60, h / 2, 20, 20]), ("right", [40, h / 2, 20, 20]), ("up", [w / 2, h - 40, 20, 20]), ("down", [w / 2, 20, 20, 20])]
    {
        // just before the middle the new picture comes in from where it runs from
        let p = Pair::of("film_strip", json!({"direction": d, "frames": 1, "motion_blur": 0}), W, H, solid(red), solid(blue));
        let img = p.at(0.5, &o);
        let c = img.crop(box_[0], box_[1], box_[2], box_[3]).mean();
        assert!(c[2] > 0.9 && c[0] < 0.1, "{d}: {c:?}");
        // perforations: light squares on a dark rim, on both sides
        let light = img.px.iter().filter(|c| c[0] > 0.7 && c[1] > 0.7 && c[2] > 0.6).count();
        let dark = img.px.iter().filter(|c| c[..3].iter().all(|x| *x < 0.15) && c[3] > 0.99).count();
        assert!(light > 400 && dark > 4000, "{d}: {light} {dark}");
    }
}
#[test]
fn morph_cut_moves_instead_of_dissolving() {
    let (w, h) = (960u32, 540u32);
    let px = 1.0 / h as f32;
    let head = |dx: f32| {
        Pic::from_fn(w as usize, h as usize, |x, y, _, _| {
            let c = portrait(x + dx, y, px);
            [c[0], c[1], c[2], 1.0]
        })
    };
    let o = opts(w, h);
    let at = |id: &str| Pair::of(id, json!({}), w, h, frame(&head(-0.02)), frame(&head(0.02))).at(0.5, &o);
    let (m, d, mid) = (at("morph_cut"), at("cross_dissolve"), head(0.0));
    // away from the borders, where nothing can be known about what comes into view
    let inner = |p: &Pic| p.crop(120, 40, 720, 480);
    let (pm, pd) = (psnr(&inner(&m), &inner(&mid)), psnr(&inner(&d), &inner(&mid)));
    assert!(pm > 34.0 && pm > pd + 8.0, "morph {pm:.1} dB, dissolve {pd:.1} dB");
}
#[test]
fn previews_match() {
    let (w, h) = timeline();
    for id in video() {
        let p = Pair::new(id, json!({}), w, h);
        let db = psnr(&p.at(0.4, &opts(w, h)).box_down(2), &p.at(0.4, &opts(w / 2, h / 2)));
        println!("{id:20} {db:.1} dB");
        assert!(db > if h >= 2160 { 38.0 } else { 36.0 }, "{id}: {db:.1} dB");
    }
}
/// What is seen while editing is what is written: the drafts of a size show the same pictures.
#[test]
fn drafts_match() {
    for id in video() {
        let p = Pair::new(id, json!({}), W * 2, H * 2);
        let o = opts(W * 2, H * 2);
        for k in [0.3, 0.5] {
            let full = p.at(k, &o);
            for q in [Quality::Draft, Quality::Normal] {
                let db = psnr(&full, &p.at(k, &RenderOpts { quality: q, ..o.clone() }));
                assert!(db > 44.0, "{id} at {k}, {q:?}: {db:.1} dB");
            }
        }
    }
}
/// Light of the picture below a keyed clip wraps around its edges inside a transition too.
#[test]
fn light_wrap_works_inside_transitions() {
    let (w, h) = (640u32, 360u32);
    let green = scene_frame(Scene::Green, w as usize, h as usize);
    let shot = |wrap: f64| {
        let pair = Pair::of("cross_dissolve", json!({}), w, h, green.clone(), green.clone());
        let mut plan = pair.plan(0.5, &opts(w, h), (true, true));
        let Some(Item::Transition { a, b, .. }) = plan.items.last_mut() else { panic!() };
        for l in [a, b] {
            let l = l.as_mut().unwrap();
            let mut c = Clip::clone(&l.clip);
            c.fx = vec![effect("chroma_key", json!({"light_wrap": wrap}))];
            l.clip = std::sync::Arc::new(c);
        }
        // a bright picture below
        let mut base = match &plan.items[0] {
            Item::Transition { a: Some(l), .. } => l.clone(),
            _ => panic!(),
        };
        base.clip = std::sync::Arc::new(Clip { id: 555, ..Default::default() });
        let mut need = plan.needs[0].clone();
        need.media = 777;
        plan.needs.push(need);
        base.content = Content::Frame { need: plan.needs.len() - 1, blend: None };
        plan.items.insert(0, Item::Layer(base));
        let (below, green) = (frame(&Pic::from_fn(w as usize, h as usize, |_, _, _, _| [0.9, 0.9, 1.0, 1.0])), green.clone());
        render_plan(&plan, &move |n: &Need| Some(if n.media == 777 { below.clone() } else { green.clone() }))
    };
    let (plain, wrapped) = (shot(0.0), shot(100.0));
    let px = 1.0 / h as f32;
    let (mut edge, mut inside) = (0f32, 0f32);
    for y in 0..h as usize {
        for x in 0..w as usize {
            let a = green_truth((x as f32 + 0.5) * px, (y as f32 + 0.5) * px, px);
            let d = luma(wrapped.at(x, y)) - luma(plain.at(x, y));
            if a > 0.3 && a < 0.9 {
                edge = edge.max(d)
            }
            if a > 0.999 && (x as i32 - 320).abs() < 20 && (y as i32 - 160).abs() < 20 {
                inside = inside.max(d.abs())
            }
        }
    }
    assert!(edge > 0.03 && inside < 0.01, "edge {edge}, inside {inside}");
}
/// Light and fire are somewhere; the rest of the frame shows one of the pictures, not a tinted one.
#[test]
fn burns_and_leaks_leave_no_veil() {
    // (how bright it flickers goes by the seconds since it began: every length is another moment of it)
    for (kind, secs) in ["film_burn", "light_leak"].into_iter().flat_map(|k| [0.5, 1.0, 1.3, 1.9, 2.4, 3.0, 3.7, 4.6].map(|d| (k, d))) {
        let mut x = Pair::new(kind, json!({}), W, H);
        x.tr.dur = Time::from_secs(secs);
        let o = opts(W, H);
        let (a, b) = (x.at(0.0, &o), x.at(1.0, &o));
        for (p, share) in [(0.1, 0.5), (0.25, 0.2), (0.75, 0.25), (0.9, 0.5)] {
            let t = x.at(p, &o);
            let mut d: Vec<f32> =
                t.px.iter()
                    .zip(a.px.iter().zip(&b.px))
                    .map(|(t, (a, b))| {
                        let to = |q: &V4| (0..3).map(|k| (t[k] - q[k]).abs()).fold(0.0, f32::max);
                        to(a).min(to(b))
                    })
                    .collect();
            d.sort_by(f32::total_cmp);
            let (clean, most) = (d[(d.len() as f32 * share) as usize], d[d.len() * 98 / 100]);
            eprintln!("{kind} {secs} {p}: {clean:.4} {most:.3}");
            assert!(
                clean < 0.05 || std::env::var_os("SHOW").is_some(),
                "{kind} of {secs} s at {p}: {:.0} % of the frame is off by {clean}",
                (1.0 - share) * 100.0
            );
            assert!(most > 0.1 || !(0.2..0.8).contains(&p), "{kind} at {p}: nothing burns ({most})");
        }
    }
}
/// The course of a transition: every kind of easing as its formula says, at the quarters and the ends.
#[test]
fn easing_follows_its_formula() {
    let o = clear(opts(W / 2, H / 2));
    let at = |v: Value, k: f32| Pair::of("cross_dissolve", v, W, H, solid([0.0, 0.0, 0.0, 1.0]), solid([1.0; 4])).at(k, &o).at(60, 60)[0];
    type F = fn(f32) -> f32;
    let list: [(&str, F); 6] = [
        ("auto", |x| x),
        ("linear", |x| x),
        ("smooth", |x| x * x * (3.0 - 2.0 * x)),
        ("s_curve", |x| x * x * x * (x * (x * 6.0 - 15.0) + 10.0)),
        ("ease_in", |x| x * x),
        ("ease_out", |x| 1.0 - (1.0 - x) * (1.0 - x)),
    ];
    for (id, f) in list {
        for k in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
            assert!((at(json!({"ease": id}), k) - f(k)).abs() < 2e-3, "{id} at {k}: {}", at(json!({"ease": id}), k));
        }
    }
    let v = json!({"ease": "custom", "ease_from": [0.8, 0.1], "ease_to": [0.3, 0.9]});
    for k in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
        assert!((at(v.clone(), k) - bezier_ease(0.8, 0.1, 0.3, 0.9, k)).abs() < 2e-3, "custom at {k}");
    }
    // moves are where the course says
    let (red, blue) = (solid([1.0, 0.0, 0.0, 1.0]), solid([0.0, 0.0, 1.0, 1.0]));
    let edge = |v: Value, k: f32| {
        let p = Pair::of("push", v, W, H, red.clone(), blue.clone()).at(k, &o);
        p.mean()[2] / (p.mean()[0] + p.mean()[2])
    };
    for (id, f) in list.into_iter().skip(1) {
        let got = edge(json!({"ease": id, "motion_blur": 0}), 0.3);
        assert!((got - f(0.3)).abs() < 3e-3, "push {id}: {got}");
    }
}
/// Out, hold and in have the lengths they are given, and the way in mirrors the way out.
#[test]
fn a_dip_has_its_shares_and_its_hold() {
    let o = clear(opts(W / 2, H / 2));
    let frames = {
        let (_, s) = Setup::new(W, H).build();
        s.rate.to_frame_round(Time::SECOND) as f32
    };
    let at =
        |v: Value, k: f32| Pair::of("dip_to_color", v, W, H, solid([1.0, 0.0, 0.0, 1.0]), solid([0.0, 0.0, 1.0, 1.0])).at(k, &o).at(60, 60);
    let v = json!({"out": 25, "hold": 6, "ease": "linear"});
    let (hold, t) = (6.0 / frames, |x: f32| x);
    let (out, back) = ((1.0 - hold) * 0.25, (1.0 - hold) * 0.25 + hold);
    for k in [0.1f32, 0.5, 0.9] {
        let c = at(v.clone(), out * k);
        assert!((c[0] - (1.0 - t(k))).abs() < 4e-3 && c[2] == 0.0, "out {k}: {c:?}");
        let c = at(v.clone(), out + hold * k);
        assert!(c[0].max(c[2]) < 1e-4 && c[3] > 0.999, "hold {k}: {c:?}");
        let c = at(v.clone(), back + (1.0 - back) * k);
        assert!((c[2] - t(k)).abs() < 4e-3 && c[0] == 0.0, "in {k}: {c:?}");
    }
    let (x, y) = (at(json!({}), 0.2), at(json!({}), 0.8));
    assert!((x[0] - y[2]).abs() < 1e-3, "{x:?} {y:?}");
    // no share at all: straight into the colour
    assert!(at(json!({"out": 0}), 0.01)[0] < 0.01 && at(json!({"out": 100}), 0.99)[2] < 0.01);
}
/// A border is as wide as it says wherever the edge runs, and edges are ramps of one pixel, not steps.
#[test]
fn borders_and_edges_are_measured_in_pixels() {
    let o = clear(opts(W, H));
    let (red, blue) = (solid([1.0, 0.0, 0.0, 1.0]), solid([0.0, 0.0, 1.0, 1.0]));
    let px = H as f32 / 1080.0;
    let shot = |id: &str, v: Value, k: f32| Pair::of(id, v, W, H, red.clone(), blue.clone()).at(k, &o);
    let line = |p: &Pic, at: &dyn Fn(usize) -> (usize, usize), n: usize| (0..n).map(|i| p.at(at(i).0, at(i).1)[1]).sum::<f32>();
    for (id, v) in [
        ("wipe", json!({})),
        ("iris", json!({})),
        ("iris", json!({"shape": "oval"})),
        ("iris", json!({"shape": "rectangle"})),
        ("barn_door", json!({})),
    ] {
        let mut v = v;
        (v["border"], v["border_color"]) = (json!(40), json!([0.0, 1.0, 0.0, 1.0]));
        let p = shot(id, v.clone(), 0.4);
        // along the middle row, through one edge
        let got = line(&p, &|i| (i, H as usize / 2), if id == "wipe" { W as usize } else { W as usize / 2 });
        assert!((got - 40.0 * px).abs() < 0.8, "{id} {v}: {got} px of {}", 40.0 * px);
    }
    // along the top edge the hand of the clock at 45° crosses at that angle
    let p = shot("clock_wipe", json!({"border": 40, "border_color": [0.0, 1.0, 0.0, 1.0]}), 0.125);
    let got = line(&p, &|i| (W as usize / 2 + i, H as usize / 4), W as usize / 2);
    assert!((got - 40.0 * px * 2f32.sqrt()).abs() < 1.5, "clock: {got}");
    for (id, v) in [
        ("wipe", json!({"angle": 8})),
        ("iris", json!({})),
        ("clock_wipe", json!({})),
        ("spiral_wipe", json!({})),
        ("bands", json!({"angle": 8})),
        ("page_turn", json!({"shadow": 0})),
    ] {
        let p = shot(id, v, 0.4);
        // every column that an edge crosses has covered pixels in between somewhere
        let soft = p.px.iter().filter(|c| c[2] > 0.1 && c[2] < 0.9 && c[0] > 0.05).count();
        assert!(soft > 60, "{id}: {soft} pixels are covered in part");
    }
}
/// What fills a frame of one colour on both sides stays that colour wherever the pictures go: no seam, no rim, no hole.
#[test]
fn moves_have_no_seams() {
    let o = clear(opts(W, H));
    let c = [0.6, 0.4, 0.3, 1.0];
    for (id, v) in [
        ("push", json!({})),
        ("push", json!({"direction": "up", "motion_blur": 0})),
        ("slide", json!({})),
        ("cover", json!({"direction": "right"})),
        ("split", json!({"axis": "both"})),
        ("whip_pan", json!({})),
        ("spin", json!({})),
        ("zoom_blur", json!({})),
        ("cross_dissolve", json!({})),
        ("wipe", json!({"angle": 33})),
    ] {
        for k in [0.1f32, 0.37, 0.5, 0.71, 0.9] {
            let p = Pair::of(id, v.clone(), W, H, solid(c), solid(c)).at(k, &o);
            let worst = p.px.iter().map(|x| (0..4).map(|i| (x[i] - c[i]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
            assert!(worst < 4e-3, "{id} {v} at {k}: off by {worst}");
        }
    }
}
/// A shutter integrates what passes: the picture in the middle of a move is the average of sharp ones.
#[test]
fn motion_blur_is_the_average_of_what_passes() {
    let o = clear(opts(W, H));
    let fd = {
        let (_, s) = Setup::new(W, H).build();
        s.rate.frame_dur().secs() as f32
    };
    for (id, extra) in [
        ("push", json!({})),
        ("slide", json!({"direction": "up"})),
        ("cover", json!({})),
        ("split", json!({})),
        ("split", json!({"axis": "vertical"})),
        ("split", json!({"axis": "both"})),
        ("film_strip", json!({})),
        ("film_strip", json!({"direction": "down", "frames": 4})),
    ] {
        let pic = |blur: f32, k: f32| {
            let mut v = extra.clone();
            v["motion_blur"] = json!(blur);
            Pair::new(id, v, W, H).at(k, &o)
        };
        let k0 = 0.4;
        let blurred = pic(100.0, k0);
        let n = 64;
        let mut sum = vec![[0f32; 4]; blurred.px.len()];
        for i in 0..n {
            let p = pic(0.0, k0 + fd * ((i as f32 + 0.5) / n as f32 - 0.5));
            for (s, c) in sum.iter_mut().zip(&p.px) {
                (0..3).for_each(|k| s[k] += lin(c[k]) / n as f32)
            }
        }
        let truth = Pic {
            px: sum.iter().map(|c| [c[0].powf(1.0 / 2.4), c[1].powf(1.0 / 2.4), c[2].powf(1.0 / 2.4), 1.0]).collect(),
            ..blurred.clone()
        };
        let db = psnr(&blurred, &truth);
        println!("{id} {extra}: {db:.1} dB of the average");
        assert!(db > 40.0, "{id} {extra}: {db:.1} dB");
    }
}
/// HDR: nothing gets lighter than the pictures and white, but for a double exposure, which adds their light.
#[test]
fn no_transition_is_blinding() {
    let o = RenderOpts { output: Some("pq".into()), peak_nits: Some(1000.0), ..opts(W / 2, H / 2) };
    let nits = |v: f32| {
        10000.0
            * ((v.max(0.0).powf(1.0 / 78.84375) - 0.8359375).max(0.0) / (18.8515625 - 18.6875 * v.max(0.0).powf(1.0 / 78.84375)))
                .powf(1.0 / 0.1593017578125)
    };
    let most = |p: &Pic| p.px.iter().map(|c| nits(c[0].max(c[1]).max(c[2]))).fold(0.0, f32::max);
    for id in video() {
        let p = Pair::new(id, json!({}), W, H);
        let (a, b) = (most(&p.at(0.0, &o)), most(&p.at(1.0, &o)));
        for k in [0.2, 0.4, 0.5, 0.6, 0.8] {
            let m = most(&p.at(k, &o));
            let limit = match id {
                "additive_dissolve" => a + b,
                // light sources: up to four times white
                "light_leak" | "film_burn" => a.max(b).max(203.0 * 4.0),
                _ => a.max(b).max(203.0),
            };
            assert!(m <= limit * 1.02 + 1.0, "{id} at {k}: {m:.0} nits, pictures {a:.0} and {b:.0}");
        }
    }
    // a dip to white is as white as paper
    let p = Pair::new("dip_to_color", json!({"color": [1.0, 1.0, 1.0, 1.0]}), W, H).at(0.5, &o);
    assert!((most(&p) - 203.0).abs() < 3.0, "{}", most(&p));
}
#[test]
fn unknown_transitions_are_reported() {
    let mut p = Pair::new("cross_dissolve", json!({}), W, H);
    p.tr.kind = "from_the_future".into();
    let (img, info) = render_info(&p.plan(0.5, &opts(W, H), (true, true)), &p.frames());
    assert!(info.warnings.iter().any(|w| w.contains("from_the_future")), "{:?}", info.warnings);
    assert!(img.finite());
}
/// Twelve phases of every transition, as a timeline of twelve frames shows them.
#[test]
#[ignore = "contact sheets"]
fn sheet_transitions() {
    let (w, h) = (960, 540);
    let all: Vec<_> = video().collect();
    for (n, chunk) in all.chunks(8).enumerate() {
        let mut s = Sheet::new(6, 288, 162);
        for t in chunk {
            let p = Pair::new(t, json!({}), w, h);
            for k in 0..12 {
                s.add(format!("{t} {}", k + 1), &p.at((k as f32 + 0.5) / 12.0, &opts(w, h)));
            }
        }
        println!("{}", s.save(&format!("transitions_{n}")).display());
    }
}
#[test]
#[ignore = "contact sheets"]
fn sheet_transitions_detail() {
    let (w, h) = (1280, 720);
    let o = opts(w, h);
    let mut s = Sheet::new(3, 480, 270);
    for (id, v) in [
        ("light_leak", json!({})),
        ("film_burn", json!({})),
        ("wipe", json!({"angle": 30, "softness": 20, "border": 10, "border_color": [1.0, 0.8, 0.2, 1.0]})),
        ("iris", json!({"shape": "star", "softness": 5})),
        ("iris", json!({"shape": "heart"})),
    ] {
        for k in [0.25, 0.45, 0.65] {
            s.add(format!("{id} {k} {v}"), &Pair::new(id, v.clone(), w, h).at(k, &o));
        }
    }
    println!("{}", s.save("transitions_detail").display());
    let mut s = Sheet::new(3, 640, 360);
    for (id, v) in [
        ("matte_wipe", json!({"softness": 4})),
        ("matte_wipe", json!({"softness": 30, "invert": true, "border": 6, "border_color": [1.0, 0.7, 0.1, 1.0]})),
        ("shake", json!({"amount": 100})),
        ("film_strip", json!({})),
        ("film_strip", json!({"direction": "up", "motion_blur": 0})),
    ] {
        for k in [0.12, 0.35, 0.62] {
            s.add(format!("{id} {k} {v}"), &Pair::new(id, v.clone(), w, h).at(k, &o));
        }
    }
    println!("{}", s.save("transitions_new").display());
    // jump cut: the same person a little further on
    let px = 1.0 / h as f32;
    let head = |dx: f32, dy: f32, z: f32| {
        Pic::from_fn(w as usize, h as usize, |x, y, _, _| {
            let c = portrait((x - 0.89) / z + 0.89 + dx, (y - 0.5) / z + 0.5 + dy, px);
            [c[0], c[1], c[2], 1.0]
        })
    };
    let (a, b) = (frame(&head(0.0, 0.0, 1.0)), frame(&head(-0.035, 0.02, 1.06)));
    let mut s = Sheet::new(3, 480, 270);
    for k in [0.0, 0.25, 0.5, 0.75, 1.0] {
        s.add(format!("morph_cut {k}"), &Pair::of("morph_cut", json!({}), w, h, a.clone(), b.clone()).at(k, &o));
    }
    s.add("cross dissolve 0.5", &Pair::of("cross_dissolve", json!({}), w, h, a, b).at(0.5, &o));
    println!("{}", s.save("transitions_morph").display());
}
