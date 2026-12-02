//! Custom nodes against their reference, pictures of nodes kept on disk, parts of compositions (comp-custom, comp-organize, comp-viewers).
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::edit::*;
use pn_model::pixel_code as code;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: usize = 128;
const H: usize = 72;
fn project(graph: impl FnOnce(&mut Project, Id, Id)) -> (ProjectRef, SequenceRef) {
    let (p, s) = Setup::space(W as u32, H as u32, "rec709").build();
    let mut p = Project::clone(&p);
    let sid = s.id;
    let clip = s.video[0].clips[0].id;
    let (_, comp) = comp_of_clips(&mut p, sid, &[clip], "").unwrap();
    let loader = p.comp(comp).unwrap().nodes[0].id;
    graph(&mut p, comp, loader);
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let p = Arc::new(p);
    let s = p.seq(sid).unwrap().clone();
    (p, s)
}
fn add(p: &mut Project, comp: Id, kind: &str, v: Value) -> Id {
    let mut params = ParamSet::default();
    let k = comp_kinds::kind(kind).unwrap_or_else(|| panic!("{kind}"));
    for (id, x) in v.as_object().into_iter().flatten() {
        params.set_json(k.schema, id, x, None).unwrap_or_else(|e| panic!("{kind}.{id}: {e}"))
    }
    add_comp_node(p, comp, &NewNode { kind: kind.into(), params, ..Default::default() }).unwrap()
}
fn custom(p: &mut Project, g: Id, text: &str, v: Value) -> Id {
    let mut params = ParamSet::default();
    params.set_text("code", text);
    for (id, x) in v.as_object().into_iter().flatten() {
        params.set_json(code::schema(text), id, x, None).unwrap_or_else(|e| panic!("{id}: {e}"))
    }
    add_comp_node(p, g, &NewNode { kind: "custom".into(), params, ..Default::default() }).unwrap()
}
fn wire(p: &mut Project, comp: Id, from: Id, to: Id, port: &str) {
    let i = p.comp(comp).unwrap().find(to).unwrap().info().unwrap().port_named(port).unwrap();
    connect_comp_nodes(p, comp, from, to, i).unwrap()
}
fn then(p: &mut Project, g: Id, from: Id, kind: &str, v: Value) -> Id {
    let n = add(p, g, kind, v);
    connect_comp_nodes(p, g, from, n, 0).unwrap();
    n
}
fn out(p: &mut Project, comp: Id, node: Id) {
    connect_comp_nodes(p, comp, node, 0, 0).unwrap()
}
fn clear() -> RenderOpts {
    RenderOpts { transparent: true, ..opts(W as u32, H as u32) }
}
fn source() -> FrameRef {
    static F: std::sync::OnceLock<FrameRef> = std::sync::OnceLock::new();
    F.get_or_init(|| {
        frame(&Pic::from_fn(W, H, |x, y, i, j| {
            let r = |s: u32| code::rand([i as f64, j as f64, s as f64]) as f32 * 0.2;
            [0.1 + 0.7 * x + r(1), 0.1 + 0.6 * y + r(2), 0.4 + r(3), 1.0]
        }))
    })
    .clone()
}
fn light(c: f32) -> f64 {
    let c = c as f64;
    c.signum() * c.abs().powf(2.4)
}
fn shown(p: &ProjectRef, s: &SequenceRef, t: Time) -> Vec<[f64; 4]> {
    let f = source();
    // (a picture with alpha holds codes times alpha: straight light)
    let of = |c: f32, a: f32| if a > 1e-3 { light(c / a) } else { 0.0 };
    render_at(p, s, t, &clear(), &move |_: &Need| Some(f.clone())).px.iter().map(|c| [of(c[0], c[3]), of(c[1], c[3]), of(c[2], c[3]), c[3] as f64]).collect()
}

// ------------------------------------------------------------------ comp-custom
/// The table: every function, every operator, statements, pictures elsewhere, values of the node: what the kernel makes is what the reference makes.
#[test]
fn a_table_of_programs_is_its_reference() {
    let table: Vec<(&str, Value)> = vec![
        ("a", json!({})),
        ("a * 0.5 + b * 0.25", json!({})),
        ("1 - a.rgb", json!({})),
        ("vec4(a.g, a.b, a.r, a.a)", json!({})),
        ("luma(a) > 0.2 ? a.rgb : vec3(0.1, 0.2, 0.3)", json!({})),
        ("mix(a, b, x)", json!({})),
        ("clamp(a.rgb * 3 - 0.5, 0, 1)", json!({})),
        ("smoothstep(0.1, 0.6, a.rgb)", json!({})),
        ("step(0.3, a.rgb) * 0.8 + 0.1", json!({})),
        ("sin(px * 0.02) * 0.4 + 0.5", json!({})),
        ("cos(py * 0.03) * cos(px * 0.01) * 0.4 + 0.5", json!({})),
        ("tan(x * 0.7) * 0.5", json!({})),
        ("vec3(asin(x * 2 - 1), acos(y), atan(x * 4 - 2)) * 0.2 + 0.4", json!({})),
        ("atan2(y - 0.5, x - 0.5) * 0.1 + 0.5", json!({})),
        ("exp(-a.rgb * 2)", json!({})),
        ("vec3(log(a.r + 1), log2(a.g + 1), sqrt(a.b))", json!({})),
        ("abs(a.rgb - 0.4) + sign(x - 0.5) * 0.1 + 0.2", json!({})),
        ("vec3(floor(x * 8) / 8, ceil(y * 5) / 8, round(x * 6) / 8)", json!({})),
        ("vec3(fract(x * 5.3), mod(y * 7, 2) * 0.4, (px % 37) * 0.02)", json!({})),
        ("vec3(fract(x - 0.7), fract(-y * 2.3), abs(round(x * 128 - 20)) / 32)", json!({})),
        ("vec3(min(a.r, a.g), max(a.g, a.b), pow(a.b, 0.6))", json!({})),
        ("vec3(x ^ 2, a.r ^ 0.5, (x - 0.5) ^ 3 + 0.3)", json!({})),
        ("vec3(length(vec2(x - 0.5, y - 0.5)), distance(a.rgb, b.rgb), dot(a.rg, vec2(0.3, 0.6)))", json!({})),
        ("abs(normalize(vec3(x - 0.3, y - 0.2, 0.5)))", json!({})),
        ("noise(px * 0.02, py * 0.02, time) * 0.5 + 0.5", json!({})),
        ("vec3(rand(px / 16, py / 16, 1), rand(floor(x * 9), 2, frame), 0.5)", json!({})),
        ("straight(a * 0.5).rgb * 0.7", json!({})),
        ("at(a, 1 - x, y)", json!({})),
        ("(near(a, 30, 0) + near(a, -30, 0) + near(a, 0, 30) + near(a, 0, -30)) / 4", json!({})),
        ("vec3(time * 0.2, frame * 0.01, width / height * 0.2)", json!({})),
        ("x < 0.3 && y > 0.5 || !(x < 0.8) ? 0.9 : x == 0.5 ? 0.1 : y != 2 ? 0.4 : 0", json!({})),
        ("x / (floor(x * 4) - 1)", json!({})),
        ("let s = vec4(0, 0, 0, 0); for i in -3..3 { for j in -2..2 { s += near(a, i * 15, j * 15); } } out = s / 35;", json!({})),
        ("param gain = 1 in 0..4 \"Gain\"; param tint = #ff8040; param where = (0.5, 0.5); param flip = false; let d = length(vec2(x, y) - where); out = flip ? a * gain * (1 - d) : b * vec4(tint.rgb, 1);", json!({"gain": 1.5, "where": [0.25, 0.75], "flip": true})),
        ("param gain = 1 in 0..4; param tint = #ff8040; out = vec4(b.rgb * tint.rgb * gain, 1);", json!({"gain": 0.5, "tint": "#4080c0"})),
        ("fn curve(v) = v * v * (3 - 2 * v); fn both(v, k) = mix(v, curve(v), k); let q = both(clamp(a.rgb, 0, 1), 0.7); if q.r > q.g { q = q * 0.8; } else if q.b > 0.3 { q += 0.1; } out = vec4(q, a.a);", json!({})),
        ("vec4(a.rgb * x, x)", json!({})),
    ];
    assert!(table.len() >= 30);
    // the pictures as they come into the program
    let of = |which: usize| -> Vec<[f64; 4]> {
        let (p, s) = project(|p, g, l| {
            let b = then(p, g, l, "transform", json!({"scale": 1.4, "rotation": 20, "edge": "clamp"}));
            out(p, g, if which == 0 { l } else { b })
        });
        shown(&p, &s, Time::SECOND * 2)
    };
    let pics = [of(0), of(1)];
    let read = |i: usize, x: f64, y: f64| -> [f64; 4] {
        if i > 1 {
            return [0.0; 4];
        }
        let (fx, fy) = (x * W as f64 - 0.5, y * H as f64 - 0.5);
        let (bx, by) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - bx, fy - by);
        let g = |dx: i64, dy: i64| {
            let (a, b) = (bx as i64 + dx, by as i64 + dy);
            if a < 0 || b < 0 || a >= W as i64 || b >= H as i64 { [0.0; 4] } else { pics[i][b as usize * W + a as usize] }
        };
        std::array::from_fn(|c| (g(0, 0)[c] * (1.0 - tx) + g(1, 0)[c] * tx) * (1.0 - ty) + (g(0, 1)[c] * (1.0 - tx) + g(1, 1)[c] * tx) * ty)
    };
    for (text, v) in &table {
        let (p, s) = project(|p, g, l| {
            let b = then(p, g, l, "transform", json!({"scale": 1.4, "rotation": 20, "edge": "clamp"}));
            let n = custom(p, g, text, v.clone());
            wire(p, g, l, n, "a");
            wire(p, g, b, n, "b");
            out(p, g, n)
        });
        let got = shown(&p, &s, Time::SECOND * 2);
        let prog = code::parse(text).unwrap();
        // values of the node: as its set has them, colours as the light they look like
        let schema = code::schema(text);
        let set = {
            let c = p.comps.values().next().unwrap();
            c.all_nodes().into_iter().find(|n| n.kind == "custom").unwrap().params.clone()
        };
        let params: Vec<[f64; 4]> = prog
            .params
            .iter()
            .map(|d| {
                let x = set.value(schema, &d.id, Time::ZERO).map(|v| v as f64);
                if d.ty != ParamType::Color {
                    return if d.n() == 1 { [x[0]; 4] } else { x };
                }
                let hex = format!("#{:02x}{:02x}{:02x}", (x[0] * 255.0).round() as u8, (x[1] * 255.0).round() as u8, (x[2] * 255.0).round() as u8);
                let (p, s) = project(|p, g, _| { let c = add(p, g, "color", json!({"color": hex})); out(p, g, c) });
                shown(&p, &s, Time::ZERO)[0]
            })
            .collect();
        let mut worst = (0.0f64, 0, [0.0; 4], [0.0; 4]);
        for y in 0..H {
            for x in 0..W {
                let env = code::Env { x: (x as f64 + 0.5) / W as f64, y: (y as f64 + 0.5) / H as f64, size: [1920.0, 1080.0], time: 2.0, frame: 48.0, luma: [0.2126, 0.7152, 0.0722], params: &params, read: &read };
                let w = prog.eval(&env);
                let a = w[3].clamp(0.0, 1.0);
                // (a picture says straight colour and alpha; the display takes light up to white)
                let want = if a > 0.02 { [w[0] / a, w[1] / a, w[2] / a, a] } else { continue };
                let g = got[y * W + x];
                let e = (0..4).map(|c| (g[c] - want[c]).abs()).fold(0.0, f64::max);
                if e > worst.0 {
                    worst = (e, y * W + x, g, want)
                }
            }
        }
        // (a step may fall on the other side of a pixel by the last bit: one in a thousand)
        let jumps = ["floor", "fract", "noise", "?", "if ", "%", "mod(", "round", "step"].iter().any(|w| text.contains(w));
        assert!(worst.0 < 0.01 || jumps, "{text}: off by {} at {} {}: {:?}, not {:?}", worst.0, worst.1 % W, worst.1 / W, worst.2, worst.3);
        if worst.0 >= 0.01 {
            let far = (0..W * H).filter(|i| {
                let env = code::Env { x: ((i % W) as f64 + 0.5) / W as f64, y: ((i / W) as f64 + 0.5) / H as f64, size: [1920.0, 1080.0], time: 2.0, frame: 48.0, luma: [0.2126, 0.7152, 0.0722], params: &params, read: &read };
                let w = prog.eval(&env);
                (0..3).any(|c| (got[*i][c] - w[c]).abs() > 0.01)
            }).count();
            assert!(far < W * H / 200, "{text}: {far} pixels are others, the worst by {}: {:?}, not {:?}", worst.0, worst.2, worst.3)
        }
    }
}
/// A program that is not sound is refused when it is set, with its kind and its place; one that stands in a file hands its picture on and says so.
#[test]
fn a_faulty_program_is_told_where_it_is_wrong() {
    let (p, s) = Setup::space(W as u32, H as u32, "rec709").build();
    let mut q = Project::clone(&p);
    let (_, g) = comp_of_clips(&mut q, s.id, &[s.video[0].clips[0].id], "").unwrap();
    let l = q.comp(g).unwrap().nodes[0].id;
    let n = then(&mut q, g, l, "custom", json!({}));
    for (bad, word) in [("a *", "syntax error at line 1, column 4"), ("a * zz", "name error at line 1, column 5"), ("vec2(1, 2) + a", "type error"), ("sin(1, 2)", "arguments error"), ("for i in 0..9999 { out = a; }", "limit error")] {
        let e = mutate_comp(&mut q, g, |_, c| { c.find_mut(n).unwrap().params.set_text("code", bad); Ok(()) }).unwrap_err().to_string();
        assert!(e.contains(word), "{bad}: {e}");
        assert_eq!(q.comp(g).unwrap().find(n).unwrap().params.text("code"), "");
    }
    // into the project past the edit, as a file may have it
    Arc::make_mut(q.comps.get_mut(&g).unwrap()).find_mut(n).unwrap().params.set_text("code", "kernel void x() { discard_fragment(); }");
    out(&mut q, g, n);
    let q = Arc::new(q);
    let f = source();
    let plan = Plan::build(&q, q.seq(s.id).unwrap(), Time::SECOND, &clear());
    let (pic, info) = render_info(&plan, &move |_: &Need| Some(f.clone()));
    assert!(info.warnings.iter().any(|w| w.contains("name error") || w.contains("syntax error")), "{:?}", info.warnings);
    let f = source();
    let (p2, s2) = project(|p, g, l| out(p, g, l));
    let plain = render_at(&p2, &s2, Time::SECOND, &clear(), &move |_: &Need| Some(f.clone()));
    assert_eq!(pic.px, plain.px, "its picture is handed on");
}

// ------------------------------------------------------------------ comp-organize
/// (what is kept on disk is one: the tests of it take turns)
static DISK: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// A node whose picture is on disk is not made again, whatever is done behind it; another file, time or size is another picture.
#[test]
fn a_kept_node_is_not_made_again() {
    let _one = DISK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = pn_render::comp::clear_disk();
    // a file that is there: what is kept names when it was written
    let dir = cache_dir().join("test-kept");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("f{}.bin", std::process::id()));
    std::fs::write(&path, b"one").unwrap();
    let make = |gain: f64, radius: f64| {
        let (p, s) = project(|p, g, l| {
            let b = then(p, g, l, "filter.defocus", json!({"radius": radius}));
            let n = then(p, g, b, "gain", json!({"exposure": gain}));
            mutate_comp(p, g, |_, c| { c.find_mut(b).unwrap().keep = true; Ok(()) }).unwrap();
            out(p, g, n)
        });
        let mut q = Project::clone(&p);
        let m = *q.media.keys().next().unwrap();
        Arc::make_mut(q.media.get_mut(&m).unwrap()).path = path.to_string_lossy().into();
        (Arc::new(q), s)
    };
    let run = |gain: f64, radius: f64, t: i64| {
        pn_render::comp::purge();
        let (p, s) = make(gain, radius);
        let s = p.seq(s.id).unwrap().clone();
        let f = source();
        let plan = Plan::build(&p, &s, s.rate.from_frame(t), &clear());
        let (pic, info) = render_info(&plan, &move |_: &Need| Some(f.clone()));
        pn_render::comp::finish_disk();
        (pic, info.from_disk, info.nodes_made)
    };
    let (a, d, m) = run(0.0, 60.0, 24);
    assert_eq!((d, m), (0, 1), "the first time it is made");
    assert_eq!(pn_render::comp::kept_on_disk().0, 1);
    let (b, d, m) = run(0.0, 60.0, 24);
    assert_eq!((d, m), (1, 0), "then it is there");
    assert_eq!(a.px, b.px, "the same bytes");
    let (c, d, m) = run(-1.0, 60.0, 24);
    assert_eq!((d, m), (1, 0), "what is behind it changes nothing");
    assert_ne!(a.px, c.px);
    assert_eq!(run(0.0, 61.0, 24).2, 1, "another radius is another picture");
    assert_eq!(run(0.0, 60.0, 30).2, 1, "another moment too");
    std::fs::write(&path, b"another file").unwrap();
    assert_eq!(run(0.0, 60.0, 24).2, 1, "another file too");
    // what is damaged is made again
    let n = std::fs::read_dir(cache_dir().join("nodes")).unwrap().flatten().map(|f| f.path()).collect::<Vec<_>>();
    for f in &n {
        let mut d = std::fs::read(f).unwrap();
        let i = d.len() / 2;
        d[i] ^= 0x55;
        std::fs::write(f, d).unwrap();
    }
    let (e, d, m) = run(0.0, 60.0, 24);
    assert_eq!((d, m), (0, 1), "a damaged one is made again");
    assert_eq!(e.px, a.px);
    let _ = std::fs::remove_file(&path);
    assert!(pn_render::comp::clear_disk() > 0);
}
/// A kept node over a numbered sequence: the picture is of the files of the sequence as they are, not of a pattern that is no file. One that is written again, and
/// another moment, are other pictures; a file that is not of the moment asked for changes nothing.
#[test]
fn a_kept_node_over_a_sequence_is_of_its_files() {
    let _one = DISK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = pn_render::comp::clear_disk();
    let dir = cache_dir().join(format!("test-kept-seq-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |i: i32| dir.join(format!("shot.{i:04}.exr"));
    (1..=40).for_each(|i| std::fs::write(file(i), b"one").unwrap());
    // named by a pattern, and by its first file (as an import names it)
    for path in [dir.join("shot.%04d.exr"), file(1)] {
        (1..=40).for_each(|i| std::fs::write(file(i), b"one").unwrap());
        let _ = pn_render::comp::clear_disk();
        let run = |index: i64| {
            pn_render::comp::purge();
            let (p, s) = project(|p, g, l| {
                let b = then(p, g, l, "filter.defocus", json!({"radius": 60}));
                mutate_comp(p, g, |_, c| { c.find_mut(b).unwrap().keep = true; Ok(()) }).unwrap();
                out(p, g, b)
            });
            let mut q = Project::clone(&p);
            let m = *q.media.keys().next().unwrap();
            let m = Arc::make_mut(q.media.get_mut(&m).unwrap());
            (m.path, m.info.container) = (path.to_string_lossy().into(), "image_sequence".into());
        // (as an import of the run says it: from 1 on, forty)
        m.info.meta.insert("sequence.first".into(), "1".into());
        m.info.video[0].frames = 40;
            let q = Arc::new(q);
            let s = q.seq(s.id).unwrap().clone();
            let mut f = frame(&Pic::from_fn(W, H, |x, y, _, _| [0.1 + 0.7 * x, 0.1 + 0.6 * y, 0.4, 1.0]));
            Arc::get_mut(&mut f).unwrap().index = index;
            let plan = Plan::build(&q, &s, s.rate.from_frame(24), &clear());
            let (_, info) = render_info(&plan, &move |_: &Need| Some(f.clone()));
            pn_render::comp::finish_disk();
            (info.from_disk, info.nodes_made)
        };
        assert_eq!(run(7), (0, 1));
        assert_eq!(run(7), (1, 0), "then it is there");
        std::fs::write(file(30), b"not of this moment").unwrap();
        assert_eq!(run(7), (1, 0), "a file of another moment changes nothing");
        std::fs::write(file(8), b"rendered again").unwrap();
        assert_eq!(run(7), (0, 1), "the picture of this moment was written again: what is kept is an old one");
        assert_eq!(run(7), (1, 0));
        // one that is gone and is not of this moment changes nothing; its own file that is gone is the one before
        std::fs::remove_file(file(3)).unwrap();
        assert_eq!(run(7), (1, 0), "a picture that is not of this moment is missing");
        std::fs::remove_file(file(8)).unwrap();
        assert_eq!(run(7), (0, 1), "a picture is missing: what stands in its place is another file");
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(pn_render::comp::clear_disk() > 0);
}
// ------------------------------------------------------------------ comp-viewers
/// A part of the frame is the part of the whole, to the bit, and no more than it needs is made.
#[test]
fn a_part_is_the_crop_of_the_whole() {
    let graphs: Vec<(&str, Box<dyn Fn(&mut Project, Id, Id)>)> = vec![
        ("blur", Box::new(|p, g, l| { let n = then(p, g, l, "filter.defocus", json!({"radius": 90})); out(p, g, n) })),
        ("chain", Box::new(|p, g, l| {
            let t = then(p, g, l, "transform", json!({"scale": 0.8, "rotation": 10}));
            let b = then(p, g, t, "fx.gaussian_blur", json!({"radius": 40}));
            let d = then(p, g, b, "filter.convolve", json!({"matrix": "1 2 1; 2 4 2; 1 2 1", "step": 30}));
            let c = then(p, g, d, "gain", json!({"exposure": 0.5}));
            out(p, g, c)
        })),
        ("warp", Box::new(|p, g, l| { let n = then(p, g, l, "warp.lens", json!({"k1": 0.2})); out(p, g, n) })),
        ("shape", Box::new(|p, g, l| {
            let s = add(p, g, "shape.star", json!({"size": [900, 900]}));
            let r = then(p, g, s, "shape.render", json!({"softness": 60}));
            wire(p, g, l, r, "below");
            out(p, g, r)
        })),
        ("custom", Box::new(|p, g, l| { let n = custom(p, g, "near(a, 40, 20) * x", json!({})); wire(p, g, l, n, "a"); out(p, g, n) })),
    ];
    for (name, graph) in &graphs {
        let (p, s) = project(|p, g, l| graph(p, g, l));
        let f = source();
        let frames = move |_: &Need| Some(f.clone());
        let whole = render_at(&p, &s, Time::SECOND, &clear(), &frames);
        for roi in [[0.25, 0.25, 0.5, 0.5], [0.0, 0.5, 0.375, 0.5], [0.5, 0.125, 0.25, 0.25]] {
            pn_render::comp::purge();
            let o = RenderOpts { roi: Some(roi), ..clear() };
            let part = render_at(&p, &s, Time::SECOND, &o, &frames);
            let (x0, y0) = ((roi[0] * W as f32) as usize, (roi[1] * H as f32) as usize);
            let (x1, y1) = (x0 + (roi[2] * W as f32) as usize, y0 + (roi[3] * H as f32) as usize);
            for y in 0..H {
                for x in 0..W {
                    let inside = x >= x0 && x < x1 && y >= y0 && y < y1;
                    let (g, w) = (part.at(x, y), whole.at(x, y));
                    if inside {
                        assert!((0..4).all(|c| (g[c] - w[c]).abs() < 2e-3), "{name} {roi:?} at {x} {y}: {g:?}, not {w:?}")
                    } else {
                        assert_eq!(g[3], 0.0, "{name} {roi:?} at {x} {y}")
                    }
                }
            }
        }
    }
}
