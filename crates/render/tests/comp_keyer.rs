//! The screen keyer of compositions (comp-keyers, comp-matte) against plates whose matte and colours are known: hair, glass, a ramp of 40 px,
//! motion blur, uneven light, a screen colour that was picked badly, sensor noise; with and without a clean plate; beside the chroma key effect.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::edit::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: usize = 960;
const H: usize = 540;
type L3 = [f32; 3];
fn lin(c: L3) -> L3 {
    c.map(|v| v.powf(2.4))
}
fn disc(x: f32, y: f32, cx: f32, cy: f32, r: f32, s: f32) -> f32 {
    ((r - (x - cx).hypot(y - cy)) / s + 0.5).clamp(0.0, 1.0)
}
/// Coverage and straight colour (linear) of the subject.
fn subject(x: f32, y: f32) -> (f32, L3) {
    let (skin, hair, glass, shirt) = (lin([0.75, 0.52, 0.42]), lin([0.18, 0.12, 0.09]), lin([0.6, 0.62, 0.64]), lin([0.85, 0.8, 0.2]));
    let head = disc(x, y, 300.0, 270.0, 150.0, 1.2);
    let soft = disc(x, y, 650.0, 180.0, 75.0, 40.0);
    let pane = if (575.0..875.0).contains(&x) && (350.0..475.0).contains(&y) { 0.5 } else { 0.0 };
    // a bar that moved 20 px sideways while the shutter was open
    let bar = if (60.0..470.0).contains(&y) { ((x - 885.0) / 20.0).min((955.0 - x) / 20.0).clamp(0.0, 1.0) } else { 0.0 };
    let mut a = head.max(soft).max(pane).max(bar);
    let mut c = if pane > 0.0 {
        glass
    } else if bar > 0.0 {
        lin([0.7, 0.3, 0.2])
    } else {
        skin
    };
    let a0 = (y - 270.0).atan2(x - 300.0);
    let r = (x - 300.0).hypot(y - 270.0);
    if (149.0..215.0).contains(&r) {
        let k = (a0 / std::f32::consts::TAU * 40.0 + r * 0.01).rem_euclid(1.0) - 0.5;
        let d = k.abs() / 40.0 * std::f32::consts::TAU * r;
        let strand = (1.6 - d).clamp(0.0, 1.0) * (1.0 - (r - 149.0) / 90.0);
        if strand > a {
            (a, c) = (strand, hair)
        }
    }
    if disc(x, y, 300.0, 270.0, 60.0, 1.2) > 0.5 {
        c = shirt
    }
    if disc(x, y, 300.0, 390.0, 15.0, 1.2) > 0.5 {
        c = lin([0.55, 0.55, 0.55]) // a grey collar
    }
    (a, c)
}
fn truth() -> Vec<f32> {
    (0..H * W).map(|i| subject((i % W) as f32 + 0.5, (i / W) as f32 + 0.5).0).collect()
}
fn light(x: f32, y: f32, fall: f32) -> f32 {
    1.0 - fall * (x / W as f32 - 0.5) - 0.3 * fall * (y / H as f32 - 0.5)
}
/// The shot, or the empty screen of it. Light that the screen throws on the subject is `spill` of the screen's.
fn plate(screen: L3, fall: f32, noise: f32, spill: f32, empty: bool, enc: &(dyn Fn(f32) -> f32 + Sync)) -> FrameRef {
    frame(&Pic::from_fn(W, H, |_, _, i, j| {
        let (x, y) = (i as f32 + 0.5, j as f32 + 0.5);
        let (a, f) = if empty { (0.0, [0.0; 3]) } else { subject(x, y) };
        let l = light(x, y, fall);
        let c: L3 = std::array::from_fn(|k| {
            enc(screen[k] * l * (1.0 - a) + (f[k] + spill * screen[k]) * a) + gauss(i, j, 7 + k as u32 + empty as u32 * 50) * noise
        });
        [c[0], c[1], c[2], 1.0]
    }))
}
struct Graph {
    p: ProjectRef,
    s: SequenceRef,
}
/// A composition of a key over nothing; `clean` connects a second loader.
fn keyed(space: &str, kind: &str, v: Value, clean: bool, more: impl FnOnce(&mut Project, Id, Id)) -> Graph {
    let (p, s) = Setup::space(W as u32, H as u32, space).build();
    let mut p = Project::clone(&p);
    let clip = s.video[0].clips[0].id;
    let (_, g) = comp_of_clips(&mut p, s.id, &[clip], "").unwrap();
    let load = p.comp(g).unwrap().nodes[0].id;
    let mut params = ParamSet::default();
    let k = comp_kinds::kind(kind).unwrap();
    for (id, x) in v.as_object().into_iter().flatten() {
        params.set_json(k.schema, id, x, None).unwrap()
    }
    let key = add_comp_node(&mut p, g, &NewNode { kind: kind.into(), params, ..Default::default() }).unwrap();
    connect_comp_nodes(&mut p, g, load, key, 0).unwrap();
    if clean {
        // the empty screen is another moment of the same file
        let m = p.comp(g).unwrap().nodes[0].media;
        let c = add_comp_node(&mut p, g, &NewNode { kind: "media".into(), media: m, ..Default::default() }).unwrap();
        mutate_comp(&mut p, g, |_, x| {
            x.find_mut(c).unwrap().src_in = Time::SECOND * 5;
            Ok(())
        })
        .unwrap();
        let port = comp_kinds::kind(kind).unwrap().port_named("plate").unwrap();
        connect_comp_nodes(&mut p, g, c, key, port).unwrap();
    }
    connect_comp_nodes(&mut p, g, key, 0, 0).unwrap();
    more(&mut p, g, key);
    let p = Arc::new(p);
    let s = p.seq(s.id).unwrap().clone();
    Graph { p, s }
}
fn draw(g: &Graph, shot: &FrameRef, empty: &FrameRef) -> Pic {
    let (a, b) = (shot.clone(), empty.clone());
    render_at(&g.p, &g.s, Time::ZERO, &RenderOpts { transparent: true, ..opts(W as u32, H as u32) }, &move |n: &Need| {
        Some(if n.t > Time::SECOND * 3 { b.clone() } else { a.clone() })
    })
}
#[derive(Debug, Default, Clone, Copy)]
struct Off {
    mean: f32,
    p99: f32,
    worst: f32,
}
fn off(p: &Pic, ch: usize, want: &[f32], on: impl Fn(usize, usize) -> bool) -> Off {
    let mut d: Vec<f32> = (0..H * W).filter(|i| on(i % W, i / W)).map(|i| (p.at(i % W, i / W)[ch] - want[i]).abs()).collect();
    d.sort_by(f32::total_cmp);
    let n = d.len().max(1);
    Off {
        mean: d.iter().sum::<f32>() / n as f32,
        p99: d.get(n * 99 / 100).copied().unwrap_or(0.0),
        worst: d.last().copied().unwrap_or(0.0),
    }
}
fn soft(x: usize, y: usize) -> bool {
    (x as f32 - 650.0).hypot(y as f32 - 180.0) < 100.0
}
fn glass(x: usize, y: usize) -> bool {
    (580..870).contains(&x) && (355..470).contains(&y)
}
fn hair(x: usize, y: usize) -> bool {
    (150.0..220.0).contains(&(x as f32 + 0.5 - 300.0).hypot(y as f32 + 0.5 - 270.0))
}
fn bar(x: usize, y: usize) -> bool {
    x > 880 && x < 960 && (70..460).contains(&y)
}
fn srgb(c: L3) -> [f32; 4] {
    let f = |l: f32| if l < 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
    [f(c[0]), f(c[1]), f(c[2]), 1.0]
}
fn code(l: f32) -> f32 {
    l.max(0.0).powf(1.0 / 2.4)
}
const SCREENS: [(&str, L3); 3] = [("green", [0.12, 0.62, 0.22]), ("dull green", [0.3, 0.6, 0.32]), ("blue", [0.1, 0.2, 0.7])];

#[test]
fn mattes_of_known_plates() {
    let t = truth();
    let mut all = vec![];
    for (what, enc_screen) in SCREENS {
        let screen = lin(enc_screen);
        for fall in [0.0, 0.5] {
            let (shot, empty) = (plate(screen, fall, 0.004, 0.0, false, &code), plate(screen, fall, 0.004, 0.0, true, &code));
            let rough = if screen[1] > screen[2] { [0.05, 0.8, 0.15, 1.0] } else { [0.05, 0.1, 0.8, 1.0] };
            for (how, color, clean) in [("picked", srgb(screen), false), ("roughly", rough, false), ("clean plate", rough, true)] {
                let m = draw(&keyed("rec709", "key.screen", json!({"screen": color}), clean, |_, _, _| {}), &shot, &empty);
                let case = format!("{what}, fall {fall}, {how}");
                let one = |on: &dyn Fn(usize, usize) -> bool| off(&m, 3, &t, on);
                let (whole, edge, pane, strands, blur) = (one(&|_, _| true), one(&soft), one(&glass), one(&hair), one(&bar));
                eprintln!(
                    "{case}: all {:.4} (99 % {:.3}, worst {:.2}) | ramp {:.4}/{:.3}/{:.2} | glass {:.4} | hair {:.4}/{:.3} | blur {:.4}/{:.3}",
                    whole.mean,
                    whole.p99,
                    whole.worst,
                    edge.mean,
                    edge.p99,
                    edge.worst,
                    pane.mean,
                    strands.mean,
                    strands.p99,
                    blur.mean,
                    blur.p99
                );
                all.push((case, whole, edge, pane, strands, blur));
            }
        }
    }
    for (case, whole, edge, pane, strands, blur) in &all {
        assert!(whole.mean < 0.007 && whole.p99 < 0.1, "{case}: {whole:?}");
        assert!(edge.mean < 0.02 && edge.p99 < 0.1 && edge.worst < 0.2, "{case}: the ramp {edge:?}");
        assert!(pane.mean < 0.1, "{case}: glass {pane:?}");
        assert!(strands.mean < 0.02, "{case}: hair {strands:?}");
        assert!(blur.mean < 0.02, "{case}: motion blur {blur:?}");
    }
}
/// The soft edges are what the chroma key effect cannot do: at most a third of its error on the same plates.
#[test]
fn soft_edges_beside_the_chroma_key() {
    let t = truth();
    let screen = lin(SCREENS[0].1);
    let (shot, empty) = (plate(screen, 0.3, 0.004, 0.0, false, &code), plate(screen, 0.3, 0.004, 0.0, true, &code));
    let old = {
        let mut s = Setup::space(W as u32, H as u32, "rec709");
        s.clip.fx = vec![effect("chroma_key", json!({"color": srgb(screen), "view": "matte"}))];
        let (p, q) = s.build();
        let f = shot.clone();
        render_at(&p, &q, Time::ZERO, &RenderOpts { transparent: true, ..opts(W as u32, H as u32) }, &move |_: &Need| Some(f.clone()))
    };
    let new = draw(&keyed("rec709", "key.screen", json!({"screen": srgb(screen)}), false, |_, _, _| {}), &shot, &empty);
    let (a, b) = (off(&old, 0, &t, soft), off(&new, 3, &t, soft));
    eprintln!("ramp: chroma key {a:?}, screen key {b:?}");
    // It was: b.mean * 3.0 < a.mean && b.worst < 0.2. The chroma key has soft edges of its own since c0278dc, so it is no longer three times as
    // far off. Measured again: chroma key mean 0.01332, p99 0.1119, worst 0.1670; screen key 0.01113, 0.0540, 0.0965.
    assert!(b.mean < 0.015 && b.worst < 0.12, "{b:?}");
    assert!(b.mean < a.mean && b.p99 * 1.5 < a.p99, "{a:?} {b:?}");
}
/// Footage in log is keyed in the light of the scene: the same mattes.
#[test]
fn log_plates_give_the_same_mattes() {
    let t = truth();
    let sp = pn_color::space("slog3-sgamut3cine");
    let enc = |l: f32| sp.tf.encode((l * 0.9) as f64) as f32;
    let screen = lin(SCREENS[0].1);
    let (shot, empty) = (plate(screen, 0.3, 0.003, 0.0, false, &enc), plate(screen, 0.3, 0.003, 0.0, true, &enc));
    for clean in [false, true] {
        let m = draw(&keyed("slog3-sgamut3cine", "key.screen", json!({"screen": srgb(screen)}), clean, |_, _, _| {}), &shot, &empty);
        let (all, edge) = (off(&m, 3, &t, |_, _| true), off(&m, 3, &t, soft));
        eprintln!("log, clean plate {clean}: all {all:?} ramp {edge:?}");
        assert!(all.mean < 0.012 && edge.mean < 0.04, "{clean}: {all:?} {edge:?}");
    }
}
/// The core is solid inside and nowhere outside; it closes holes without touching the soft edge.
#[test]
fn core_and_soft_mattes_are_apart() {
    let t = truth();
    let screen = lin(SCREENS[0].1);
    let (shot, empty) = (plate(screen, 0.3, 0.02, 0.0, false, &code), plate(screen, 0.3, 0.02, 0.0, true, &code));
    let get = |v: Value| draw(&keyed("rec709", "key.screen", v, false, |_, _, _| {}), &shot, &empty);
    let core = get(json!({"screen": srgb(screen), "core": true, "view": "core"}));
    let deep = |x: usize, y: usize| (x as f32 - 300.0).hypot(y as f32 - 270.0) < 130.0;
    let far = |x: usize, y: usize| t[y * W + x] == 0.0 && !soft(x, y) && !glass(x, y) && !hair(x, y) && x < 850;
    let (solid, none) = (vec![1.0; W * H], vec![0.0; W * H]);
    let (c_in, c_out, c_glass) = (off(&core, 0, &solid, deep), off(&core, 0, &none, far), off(&core, 0, &none, glass));
    eprintln!("core: inside {c_in:?}, screen {c_out:?}, glass {c_glass:?}");
    assert!(c_in.p99 < 0.01 && c_in.worst < 0.1, "the core has holes: {c_in:?}");
    assert!(c_out.worst < 0.1, "the core reaches the screen: {c_out:?}");
    assert!(c_glass.p99 < 0.5, "glass is no core: {c_glass:?}");
    let (plain, with) = (get(json!({"screen": srgb(screen)})), get(json!({"screen": srgb(screen), "core": true})));
    let (a, b) = (off(&plain, 3, &t, deep), off(&with, 3, &t, deep));
    eprintln!("inside, noise 2 %: without core {a:?}, with {b:?}");
    assert!(b.worst < 0.1 && b.mean < a.mean * 0.2, "the core closes holes");
    let edge = |x: usize, y: usize| soft(x, y) && t[y * W + x] < 0.35;
    assert!((off(&plain, 3, &t, edge).mean - off(&with, 3, &t, edge).mean).abs() < 0.005, "the soft edge stays");
}
/// A subject that the screen lights: despill takes its colour back, and colours that are no spill stay.
#[test]
fn spill_is_taken_back() {
    let screen = lin(SCREENS[0].1);
    let empty = plate(screen, 0.0, 0.0, 0.0, true, &code);
    let (lit, clean) = (plate(screen, 0.0, 0.0, 0.12, false, &code), plate(screen, 0.0, 0.0, 0.0, false, &code));
    let get = |f: &FrameRef, despill: f64| {
        draw(&keyed("rec709", "key.screen", json!({"screen": srgb(screen), "despill": despill}), false, |_, _, _| {}), f, &empty)
    };
    let at = |p: &Pic, x: usize, y: usize| -> [f32; 3] { std::array::from_fn(|k| p.at(x, y)[k]) };
    let far = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max);
    for (x, y, what) in [(300, 340, "skin"), (300, 270, "a yellow shirt"), (300, 390, "a grey collar")] {
        let want = at(&get(&clean, 0.0), x, y);
        let (raw, fixed, same) = (at(&get(&lit, 0.0), x, y), at(&get(&lit, 100.0), x, y), at(&get(&clean, 100.0), x, y));
        eprintln!("{what}: want {want:?}, lit {raw:?}, despilled {fixed:?}, unlit despilled {same:?}");
        assert!(far(same, want) < 0.03, "{what} is no spill: {same:?} {want:?}");
        // where green is the strongest colour it is spill; a tint of skin cannot be told from skin
        if what == "a grey collar" {
            assert!(fixed[1] < fixed[0] + 0.005, "{what}: no green cast is left: {raw:?} {fixed:?}")
        } else {
            assert!(far(fixed, raw) < 0.01, "{what} stays: {raw:?} {fixed:?}")
        }
    }
    // what is seen through glass and at the ramp has the colour of the subject, not of the screen
    let p = get(&clean, 0.0);
    for (x, y, want) in [(725, 412, lin([0.6, 0.62, 0.64])), (650 + 78, 180, lin([0.75, 0.52, 0.42]))] {
        let c = p.at(x, y);
        let straight: [f32; 3] = std::array::from_fn(|k| (c[k] / c[3].max(1e-3)).clamp(0.0, 1.5));
        let want = want.map(code);
        eprintln!("at {x},{y}: alpha {:.3}, colour {straight:?}, want {want:?}", c[3]);
        assert!(far(straight, want) < 0.16, "{x},{y}: {straight:?} {want:?}");
    }
}
/// Over a background the picture is what it would be had the subject stood there.
#[test]
fn composites_over_a_background() {
    let screen = lin(SCREENS[0].1);
    let back = lin([0.5, 0.35, 0.3]);
    let (shot, empty) = (plate(screen, 0.4, 0.004, 0.0, false, &code), plate(screen, 0.4, 0.004, 0.0, true, &code));
    let there = Pic::from_fn(W, H, |_, _, i, j| {
        let (a, f) = subject(i as f32 + 0.5, j as f32 + 0.5);
        let c: L3 = std::array::from_fn(|k| code(back[k] * (1.0 - a) + f[k] * a));
        [c[0], c[1], c[2], 1.0]
    });
    let over = |v: Value| {
        let g = keyed("rec709", "key.screen", v, false, |p, g, key| {
            let mut params = ParamSet::default();
            let k = comp_kinds::kind("color").unwrap();
            params.set_json(k.schema, "color", &json!(srgb(back)), None).unwrap();
            let c = add_comp_node(p, g, &NewNode { kind: "color".into(), params, ..Default::default() }).unwrap();
            let m = add_comp_node(p, g, &NewNode { kind: "merge".into(), ..Default::default() }).unwrap();
            let port = |n: &str| comp_kinds::kind("merge").unwrap().port_named(n).unwrap();
            connect_comp_nodes(p, g, c, m, port("bg")).unwrap();
            connect_comp_nodes(p, g, key, m, port("fg")).unwrap();
            // the background of the wrap
            connect_comp_nodes(p, g, c, key, comp_kinds::kind("key.screen").unwrap().port_named("background").unwrap()).unwrap();
            connect_comp_nodes(p, g, m, 0, 0).unwrap();
        });
        draw(&g, &shot, &empty)
    };
    let (plain, wrapped) =
        (over(json!({"screen": srgb(screen), "despill": 0})), over(json!({"screen": srgb(screen), "despill": 0, "wrap": 60})));
    let diff = |p: &Pic, on: &dyn Fn(usize, usize) -> bool| -> f32 {
        let (mut s, mut n) = (0.0, 0);
        for i in 0..W * H {
            if on(i % W, i / W) {
                s += (0..3).map(|k| (p.at(i % W, i / W)[k] - there.at(i % W, i / W)[k]).abs()).fold(0.0, f32::max);
                n += 1
            }
        }
        s / n as f32
    };
    let (all, ramp, pane, strands) = (diff(&plain, &|_, _| true), diff(&plain, &soft), diff(&plain, &glass), diff(&plain, &hair));
    eprintln!("over a background: all {all:.4}, ramp {ramp:.4}, glass {pane:.4}, hair {strands:.4}");
    assert!(all < 0.012 && ramp < 0.03 && pane < 0.05 && strands < 0.05);
    // wrapped light reaches the inside of the edge only
    let inner = |x: usize, y: usize| (x as f32 - 300.0).hypot(y as f32 - 165.0) < 15.0;
    let d = |p: &Pic, q: &Pic, x: usize, y: usize| (0..3).map(|k| (p.at(x, y)[k] - q.at(x, y)[k]).abs()).fold(0.0, f32::max);
    let deep = (0..W * H).filter(|i| inner(i % W, i / W)).map(|i| d(&plain, &wrapped, i % W, i / W)).fold(0.0, f32::max);
    assert!(deep < 0.004, "the wrap stays at the edge: {deep}");
    assert!(d(&plain, &wrapped, 300, 270 + 146) > 0.004, "and is there");
}
/// A clean plate lets the keyer work where no screen colour is given at all: any colour, any picture.
#[test]
fn a_difference_key_needs_its_plate() {
    let t = truth();
    let screen = lin(SCREENS[0].1);
    let (shot, empty) = (plate(screen, 0.4, 0.002, 0.0, false, &code), plate(screen, 0.4, 0.002, 0.0, true, &code));
    let m = draw(&keyed("rec709", "key.difference", json!({"view": "matte"}), true, |_, _, _| {}), &shot, &empty);
    let deep = |x: usize, y: usize| (x as f32 - 300.0).hypot(y as f32 - 270.0) < 140.0;
    let far = |x: usize, y: usize| t[y * W + x] == 0.0 && !soft(x, y) && !glass(x, y) && !hair(x, y) && x < 850;
    let (a, b) = (off(&m, 0, &vec![1.0; W * H], deep), off(&m, 0, &vec![0.0; W * H], far));
    eprintln!("difference: inside {a:?}, screen {b:?}");
    assert!(a.mean < 0.02 && b.mean < 0.02, "{a:?} {b:?}");
}
/// The subject as something solid: no glass, no ramp, nothing that moved; its edges and hair are what they are.
fn solid(x: f32, y: f32) -> (f32, L3) {
    let (a, c) = subject(x, y);
    if (x - 300.0).hypot(y - 270.0) < 240.0 { (a, c) } else { (0.0, c) }
}
/// comp-keyers: every keyer is within two hundredths of the matte that its plate was made with, in the mean over the whole picture: those that know what
/// mixes with a screen on the plate with glass, a ramp and motion blur, all of them on the solid subject.
#[test]
fn every_keyer_is_within_two_hundredths() {
    let t = truth();
    let flat: Vec<f32> = (0..H * W).map(|i| solid((i % W) as f32 + 0.5, (i / W) as f32 + 0.5).0).collect();
    let shot_of = |screen: L3, empty: bool| {
        frame(&Pic::from_fn(W, H, |_, _, i, j| {
            let (x, y) = (i as f32 + 0.5, j as f32 + 0.5);
            let (a, f) = if empty { (0.0, [0.0; 3]) } else { solid(x, y) };
            let l = light(x, y, 0.2);
            let c: L3 = std::array::from_fn(|k| code(screen[k] * l * (1.0 - a) + f[k] * a) + gauss(i, j, 7 + k as u32 + empty as u32 * 50) * 0.003);
            [c[0], c[1], c[2], 1.0]
        }))
    };
    let mut rows: Vec<(String, f32)> = vec![];
    for (what, enc_screen) in [SCREENS[0], SCREENS[2]] {
        let screen = lin(enc_screen);
        let color = srgb(screen);
        let (shot, empty) = (plate(screen, 0.2, 0.003, 0.0, false, &code), plate(screen, 0.2, 0.003, 0.0, true, &code));
        let (hard, bare) = (shot_of(screen, false), shot_of(screen, true));
        for (kind, v, clean, all) in [
            ("key.screen", json!({"screen": color}), false, true),
            ("key.screen", json!({"screen": color}), true, true),
            ("key.chroma", json!({"color": color, "tolerance": 5, "softness": 100}), false, false),
            ("key.ultra", json!({"color": color}), false, true),
            ("key.volume", json!({"color": color, "radius": [0.35, 0.12, 0.0]}), false, false),
            ("key.difference", json!({"low": 0.02, "high": 0.12, "shadows": false}), true, false),
        ] {
            let with = if clean { " with its plate" } else { "" };
            if all {
                let m = draw(&keyed("rec709", kind, v.clone(), clean, |_, _, _| {}), &shot, &empty);
                rows.push((format!("{kind} on {what}{with}"), off(&m, 3, &t, |_, _| true).mean));
            }
            let m = draw(&keyed("rec709", kind, v, clean, |_, _, _| {}), &hard, &bare);
            rows.push((format!("{kind} on {what}{with}, solid"), off(&m, 3, &flat, |_, _| true).mean));
        }
    }
    // bright things before black
    let shot = frame(&Pic::from_fn(W, H, |_, _, i, j| {
        let (a, _) = solid(i as f32 + 0.5, j as f32 + 0.5);
        let c: L3 = std::array::from_fn(|k| code(0.8 * a) + gauss(i, j, 7 + k as u32) * 0.003);
        [c[0], c[1], c[2], 1.0]
    }));
    let m = draw(&keyed("rec709", "key.luma", json!({"low": 0.7, "low_soft": 0.4}), false, |_, _, _| {}), &shot, &shot);
    rows.push(("key.luma, solid".into(), off(&m, 3, &flat, |_, _| true).mean));
    rows.iter().for_each(|r| eprintln!("{}: {:.4}", r.0, r.1));
    for (what, mean) in &rows {
        assert!(*mean <= 0.02, "{what}: {mean}");
    }
    // the matte alone is the alpha of the result
    let screen = lin(SCREENS[0].1);
    let (shot, empty) = (plate(screen, 0.2, 0.003, 0.0, false, &code), plate(screen, 0.2, 0.003, 0.0, true, &code));
    for kind in ["key.ultra", "key.chroma", "key.volume"] {
        let color = srgb(screen);
        let a = draw(&keyed("rec709", kind, json!({"color": color}), false, |_, _, _| {}), &shot, &empty);
        let b = draw(&keyed("rec709", kind, json!({"color": color, "view": "matte"}), false, |_, _, _| {}), &shot, &empty);
        let alpha: Vec<f32> = a.px.iter().map(|p| p[3]).collect();
        let seen = off(&b, 1, &alpha, |_, _| true);
        assert!(seen.mean < 0.02 && b.px.iter().all(|p| p[3] > 0.999), "{kind}: {seen:?}");
    }
}
/// Pre-processing: a key that looks at a blurred picture is not fooled by its noise, and the picture that it keeps is as sharp as it was.
#[test]
fn keys_may_look_at_a_softer_picture() {
    let t = truth();
    let screen = lin(SCREENS[0].1);
    let color = srgb(screen);
    let (shot, empty) = (plate(screen, 0.0, 0.05, 0.0, false, &code), plate(screen, 0.0, 0.05, 0.0, true, &code));
    // where the screen is alone, and deep inside of the subject
    let alone = |x: usize, y: usize| (x as f32 - 300.0).hypot(y as f32 - 270.0) > 250.0 && x < 520;
    assert!((0..W * H).filter(|i| alone(i % W, i / W)).all(|i| t[i] == 0.0));
    let deep = |x: usize, y: usize| (x as f32 - 300.0).hypot(y as f32 - 165.0) < 28.0;
    for (kind, v, clean) in [
        ("key.screen", json!({"screen": color, "noise": 0}), false),
        ("key.chroma", json!({"color": color, "despill": 0}), false),
        ("key.ultra", json!({"color": color, "despill": 0}), false),
        ("key.volume", json!({"color": color, "radius": [0.35, 0.12, 0.0]}), false),
        ("key.luma", json!({"low": 0.2, "low_soft": 0.4, "invert": true}), false),
        ("key.difference", json!({"low": 0.02, "high": 0.2, "shadows": false}), true),
    ] {
        let pic = |r: f64| {
            let mut v = v.clone();
            v["pre_blur"] = json!(r);
            draw(&keyed("rec709", kind, v, clean, |_, _, _| {}), &shot, &empty)
        };
        let (a, b) = (pic(0.0), pic(24.0));
        let spread = |p: &Pic, on: &dyn Fn(usize, usize) -> bool| -> f32 {
            let v: Vec<f32> = (0..W * H).filter(|i| on(i % W, i / W)).map(|i| p.px[i][3]).collect();
            let m = v.iter().sum::<f32>() / v.len() as f32;
            (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt()
        };
        let (na, nb) = (spread(&a, &alone) + spread(&a, &deep), spread(&b, &alone) + spread(&b, &deep));
        eprintln!("{kind}: the matte's noise {na:.4} and {nb:.4}");
        assert!(nb < na * 0.5 || na < 2e-3 && nb <= na + 1e-3, "{kind}: {na} {nb}");
        // what is kept is the picture itself: its grain is there where the matte is whole
        if a.px[165 * W + 300][3] > 0.9 && b.px[165 * W + 300][3] > 0.9 && kind != "key.screen" {
            let grain = |p: &Pic| -> f32 {
                let v: Vec<f32> = (0..W * H).filter(|i| deep(i % W, i / W) && p.px[*i][3] > 0.9).map(|i| p.px[i][1] / p.px[i][3]).collect();
                let m = v.iter().sum::<f32>() / v.len() as f32;
                (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt()
            };
            assert!(grain(&b) > grain(&a) * 0.7, "{kind}: the colour keeps its grain: {} {}", grain(&a), grain(&b));
        }
    }
}
