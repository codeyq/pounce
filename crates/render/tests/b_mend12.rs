//! The cost table of plug-ins : what is counted of a kernel is what it takes on the graphics processor, whatever it is made of; what one command
//! takes has a bound.
mod common;
use common::*;
use pn_media::FrameRef;
use pn_model::plug::kernel::{FUNS, Form, Ty};
use pn_model::plug::{self, Package};
use pn_model::*;
use pn_render::*;
use serde_json::json;
use std::collections::BTreeMap;
use std::time::Instant;

const W: u32 = 640;
const H: u32 = 360;
fn package(id: &str, kernels: &str) -> std::result::Result<Package, Vec<String>> {
    let v = json!({"pounce_plugin": 1, "id": format!("b12.{id}"), "version": "1.0.0", "kind": "effect", "name": {"en": id, "zh": id}});
    Package::parse(&v.to_string(), Some(BTreeMap::from([("kernels.metal".into(), kernels.into())])), String::new())
}
fn drawn(f: &FrameRef, fx: Vec<Effect>, w: u32, h: u32) -> (Pic, Vec<String>) {
    let mut s = Setup::new(w, h);
    s.clip.fx = fx;
    let (p, q) = s.build();
    let f = f.clone();
    let (pic, i) = render_info(&Plan::build(&p, &q, q.rate.snap_down(pn_base::Time::from_secs(1.0)), &RenderOpts { transparent: true, ..opts(w, h) }), &move |_: &Need| Some(f.clone()));
    (pic, i.warnings)
}
fn grey(w: u32, h: u32) -> FrameRef {
    frame_rgba(&Pic::flat(w as usize, h as usize, [0.25, 0.5, 0.75, 1.0]))
}
/// A statement that is repeated, what stands before it, and what of that is shown.
struct Case {
    name: String,
    stmt: String,
    before: String,
    shown: String,
}
fn c(name: &str, stmt: &str) -> Case {
    Case { name: name.into(), stmt: stmt.into(), before: String::new(), shown: String::new() }
}
fn kernel(x: &Case, n: u32) -> String {
    format!(
        "{}float4 shade(Pixel at, Params p, Picture source) {{ float a = at.uv.x * 0.9 + 0.05; float2 d = at.uv; float3 t = float3(at.uv, 0.4); float4 v = float4(at.uv, 0.3, 0.7); int i1 = int(at.position.x) + 12345; int4 i = int4(int(at.position.x) + 12345, 777, 99991, 3); uint u1 = uint(at.position.x) + 12345u; uint4 u = uint4(uint(at.position.x) + 12345u, 777u, 99991u, 3u); bool4 b = v > 0.5; int k = int(at.position.x) & 63; {}\nfor (int x = 0; x < {n}; x++) {{ for (int y = 0; y < 4; y++) {{ {} }} }}\n float s = a + d.x + d.y + t.x + t.y + t.z + v.x + v.y + v.z + v.w + float(i1 + i.x + i.y + i.z + i.w) * 1e-9 + float(u1 + u.x + u.y + u.z + u.w) * 1e-9 + float(k) * 1e-9 + float(any(b)){}; return float4(fract(abs(s)), 0.5, 0.5, 1.0); }}",
        if x.name.starts_with("called") {
            "float4 g(int k, float4 v) { float4 q[64]; for (int j = 0; j < 8; j++) { q[(k * 5 + j * 11) & 63] = v * float(j); } return q[(k * 7) & 63] + q[(k * 3 + 1) & 63]; }\n".to_string()
        } else if x.name.starts_with("konst") { format!("constant float4 K[256] = {{{}}}; constant float L[64] = {{{}}};\n", (0..256).map(|i| format!("float4({i}.5, 0.1, 0.2, 0.3)")).collect::<Vec<_>>().join(", "), (0..64).map(|i| format!("{i}.5")).collect::<Vec<_>>().join(", ")) } else { String::new() },
        x.before,
        x.stmt,
        x.shown
    )
}
/// Everything that a kernel can be made of.
fn cases() -> Vec<Case> {
    let mut v: Vec<Case> = vec![];
    for f in &FUNS {
        let arg = |t: Ty, i: usize| match t {
            Ty::S(_) => ["a", "v.y"][i.min(1)].to_string(),
            Ty::V(_, 2) => "float2(a, v.y) * 13.7".into(),
            Ty::V(_, 3) => ["float3(a, v.y, t.z) * 13.7", "t"][i.min(1)].to_string(),
            _ => "v".into(),
        };
        let (args, gives): (Vec<String>, Ty) = match f.2 {
            Form::Exact(a, r) => (a.iter().enumerate().map(|(i, t)| arg(*t, i)).collect(), r),
            Form::Truth => (vec!["b".into()], Ty::S(plug::kernel::Bool)),
            Form::One => ((0..f.1).map(|i| ["saturate(v * 0.8 + 0.1)", "v.wzyx"][i].to_string()).collect(), Ty::S(plug::kernel::Float)),
            _ => ((0..f.1).map(|i| ["saturate(v * 0.8 + 0.1)", "(v.wzyx * 0.7 + 0.2)", "v.zxwy"][i].to_string()).collect(), Ty::V(plug::kernel::Float, 4)),
        };
        let call = format!("{}({})", f.0, args.join(", "));
        let stmt = match gives {
            Ty::S(plug::kernel::Bool) => format!("b.x = {call}; b.y = v.x > 0.3; v = v * 1.01 + 0.01;"),
            Ty::S(_) => format!("a = fract({call}); v.y = v.y * 1.01 + a;"),
            Ty::V(plug::kernel::Int, 2) => format!("d = float2({call}) * 0.5;").replace("float2(a, v.y) * 13.7", "d"),
            Ty::V(_, 2) => format!("d = {call}; a = a * 1.01 + d.x;"),
            Ty::V(_, 3) => format!("t = {call} * 0.5 + 0.1; a = t.x;"),
            _ => format!("v = {call} * 0.7 + 0.1;"),
        };
        v.push(c(f.0, &stmt))
    }
    for (n, s) in [
        ("add", "a = a * 1.0001 + v.x;"),
        ("mul4", "v = v * v.wzyx + 0.0001;"),
        ("div1", "a = 1.3 / (a + 0.3);"),
        ("div4", "v = v / (v.wzyx + 1.3);"),
        ("compare", "b = v > v.wzyx; v = v * 1.01 + float4(b);"),
        ("cond", "a = a > 0.5 ? a * 0.7 : a * 1.3 + 0.1;"),
        ("select", "v = select(v, v.wzyx, v > 0.4) * 0.99;"),
        ("if", "if (a > 0.5) { a = a * 0.7; v = v + a; } else { a = a * 1.3 + 0.1; v = v * a; }"),
        ("loop", "for (int z = 0; z < 8; z++) { a = a * 1.001 + v.x; }"),
        ("int add", "i = i + i.wzyx; i1 = i1 + k; k = k + i1;"),
        ("int mul", "i = i * i.wzyx + 1;"),
        ("int mul1", "i1 = i1 * k + 1; k = k + i1;"),
        ("int neg", "i = -i + i.wzyx;"),
        ("int div1", "i1 = i1 / (k | 3) + 77777; k = k + 1;"),
        ("int div", "i = i / (i.wzyx + 3) + 77777;"),
        ("int mod1", "i1 = i1 % (k | 3) + 77777; k = k + 1;"),
        ("int mod", "i = i % (i.wzyx + 3) + 77777;"),
        ("int div by 7", "i = i / 7 + i.wzyx;"),
        ("int mod by 7", "i = i % 7 + i.wzyx;"),
        ("uint div", "u = u / (u.wzyx | 1u) + 777777u;"),
        ("uint mod", "u = u % (u.wzyx | 1u) + 777777u;"),
        ("uint div1", "u1 = u1 / (u.x | 1u) + 777777u; u.x = u.x + 3u;"),
        ("uint div by 16", "u = u / 16u + u.wzyx;"),
        ("shifts", "i = (i << (i.wzyx & 7)) + 77777; u = (u >> (u.wzyx & 7u)) + 77777u;"),
        ("bits", "i = (i ^ i.wzyx) + (i & i.zwxy) + (i | 3) + ~i.yxwz;"),
        ("to int", "i = int4(v * 100.0) + i; v = v * 1.01 + 0.1;"),
        ("to uint", "u = uint4(v * 100.0) + u; v = v * 1.01 + 0.1;"),
        ("to float", "v = float4(i) * 0.1 + v; i = i + 3;"),
        ("to float1", "a = float(i1) * 0.1 + a; i1 = i1 * 3 + 1;"),
        ("component", "a += v[k & 3]; k = (k * 5 + 1) & 255;"),
        ("component set", "v[k & 3] += 0.3; k = (k * 5 + 1) & 255;"),
        ("size", "a += float(source.width() + source.height()) * 1e-5;"),
    ] {
        v.push(c(n, s))
    }
    for (n, s) in [
        ("matrices", "m = m * m4 * 0.2; m4[k & 3] = m[0]; k++;"),
        ("matrix and vector", "v = m * v.wzyx * 0.3 + 0.1;"),
        ("vector and matrix", "v = v.wzyx * m * 0.3 + 0.1;"),
        ("determinant", "a = determinant(m) * 0.01 + a; m[0].x = a;"),
        ("transpose", "m = transpose(m) * 0.9; m[0].y += a;"),
        ("matrix sum", "m = m + m4 * 0.1; m4[0].x = m[1].y;"),
        ("column", "v += m[k & 3]; k = (k * 5 + 1) & 255;"),
        ("column set", "m[k & 3] = v; v = v * 0.9 + 0.1; k = (k * 5 + 1) & 255;"),
        ("element of a matrix set", "m[k & 3][(k >> 2) & 3] = a; k++; a = a * 1.01 + 0.1;"),
    ] {
        v.push(Case { before: "float4x4 m = float4x4(0.3); float4x4 m4 = float4x4(0.11); m[0] = v; m4[1] = v.wzyx;".into(), shown: " + m[0].x + m[1].y + m[2].z + m4[3].w".into(), ..c(n, s) })
    }
    for (ty, set, acc) in [("float", "float(q) + a", "a"), ("float2", "float2(float(q) + a)", "d"), ("float4", "float4(float(q) + a)", "v"), ("int", "q + k", "i1")] {
        for n in [4, 16, 32, 64, 128, 256] {
            let part = if ty.len() == 6 { ".x" } else { "" };
            let make = |name: &str, stmt: String| Case { before: format!("{ty} r[{n}]; for (int q = 0; q < {n}; q++) {{ r[q] = {set}; }}"), shown: format!(" + float(r[k & {}]{part})", n - 1), ..c(name, &stmt) };
            let m = n - 1;
            v.push(make(&format!("read {ty}[{n}]"), format!("k = (k * 5 + 1) & 255; {acc} += r[k & {m}];")));
            v.push(make(&format!("move {ty}[{n}]"), format!("k = (k * 5 + 1) & 255; r[k & {m}] = r[(k + 97) & {m}] * {};", if ty == "int" { "3" } else { "0.9" })));
            v.push(make(&format!("even {ty}[{n}]"), format!("r[(x * 5 + y) & {m}] = r[(x * 5 + y + 97) & {m}] * {};", if ty == "int" { "3" } else { "0.9" })));
        }
    }
    // two arrays, that one kernel and one that it calls hold
    v.push(Case { before: "float4 r[128]; float4 q[128]; for (int j = 0; j < 128; j++) { r[j] = float4(float(j) + a); q[j] = r[j]; }".into(), shown: " + r[k & 127].x + q[k & 127].y".into(), ..c("two arrays", "k = (k * 5 + 1) & 127; r[(k + 7) & 127] = q[(k + 97) & 127] * 0.9; q[(k + 31) & 127] = r[(k + 11) & 127] * 0.9;") });
    v.push(Case { before: "float4 r[128]; for (int j = 0; j < 128; j++) { r[j] = float4(float(j) + a); }".into(), shown: " + r[k & 127].x".into(), ..c("called with arrays", "k = (k * 5 + 1) & 127; r[(k + 7) & 127] = g(k, v) * 0.9; v = v * 0.5 + r[(k + 97) & 127] * 0.01;") });
    for n in [4, 16, 64] {
        v.push(Case { before: String::new(), shown: String::new(), ..c(&format!("new float4[{n}]"), &format!("float4 r[{n}]; r[k & {}] = v; k = (k * 5 + 1) & 255; v = v * 0.5 + r[(k + 3) & {}];", n - 1, n - 1)) })
    }
    v.push(c("konst float4", "k = (k * 5 + 1) & 255; v += K[k];"));
    v.push(c("konst float", "k = (k * 5 + 1) & 255; a += L[k & 63];"));
    for n in [16usize, 32, 48, 64, 96, 128] {
        let before: String = (0..n).map(|i| format!("float4 l{i} = v * {i}.5; ")).collect();
        let stmt: String = (0..n).map(|i| format!("l{i} = l{i} * l{}.wzyx + 0.01; ", (i + 1) % n)).collect();
        let shown: String = (0..n).map(|i| format!(" + l{i}.x")).collect();
        v.push(Case { before, shown, ..c(&format!("{n} float4 at a time"), &stmt) })
    }
    for n in [128usize, 256] {
        let before: String = (0..n).map(|i| format!("float l{i} = a * {i}.5; ")).collect();
        let stmt: String = (0..n).map(|i| format!("l{i} = l{i} * l{} + 0.01; ", (i + 1) % n)).collect();
        let shown: String = (0..n).map(|i| format!(" + l{i}")).collect();
        v.push(Case { before, shown, ..c(&format!("{n} floats at a time"), &stmt) })
    }
    for r in ["sample", "sample_zero", "sample_repeat", "sample_mirror"] {
        v.push(c(&format!("{r} far"), &format!("v += source.{r}(fract(v.xy * 37.7 + float2(float(k) * 0.618, float(k) * 0.414))); k++;")))
    }
    v.push(c("read far", "v += source.read(int2(fract(v.xy * 37.7 + float2(float(k) * 0.618, float(k) * 0.414)) * at.size)); k++;"));
    v.push(c("read near", "v += source.read(int2(at.position) + int2(k & 7, k >> 3)); k++;"));
    v
}
/// How long what is counted takes: no operation takes more than twice what it is counted as (the graphics processor and the memory have others to serve as well).
const MOST: f64 = 2.0;
#[test]
fn what_is_counted_is_what_it_takes() {
    let f = grey(W, H);
    let fits = |x: &Case| {
        let mut best = None;
        for n in [1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1000] {
            match package("cost", &kernel(x, n)) {
                Ok(p) => best = Some((n, p)),
                Err(e) => {
                    assert!(n > 1 || x.name.contains("[256]") || x.name.contains("at a time"), "{}: {e:?}", x.name);
                    break;
                }
            }
        }
        best
    };
    let took = |id: &str, x: &Case, n: u32, times: usize| {
        let key = plug::register(package(id, &kernel(x, n)).unwrap(), true, String::new()).unwrap().key.clone();
        drawn(&f, vec![effect(&key, json!({"mix": 99}))], W, H);
        (0..times)
            .map(|j| {
                let t = Instant::now();
                let (_, w) = drawn(&f, vec![effect(&key, json!({"mix": 100 - j}))], W, H);
                assert!(w.is_empty(), "{}: {w:?}", x.name);
                t.elapsed().as_secs_f64()
            })
            .fold(f64::MAX, f64::min)
    };
    // what a picture takes of which nothing is asked, and one operation, of those that are one: a multiplication and an addition of four floats (so many that it takes
    // some hundredths of a second). Others use the graphics processor as well: both are looked at again and again; of either the least is kept, and one operation is never more than a third above its least.
    let nothing = std::cell::Cell::new(f64::MAX);
    let least = std::cell::Cell::new(f64::MAX);
    let unit = || {
        for _ in 0..20 {
            nothing.set(nothing.get().min(took("cost-nothing", &c("nothing", "a = a * 1.0001 + v.x;"), 1, 4)));
            let u = (took("cost-unit", &c("unit", "for (int z = 0; z < 24; z++) { v = v * v.wzyx + 0.0001; }"), 800, 4) - nothing.get()) / (3200.0 * 24.0 * 4.0 * (W * H) as f64);
            // (a thousand times as fast as the fastest there is: it was not measured)
            if u > 1e-15 {
                least.set(least.get().min(u));
                return u.min(least.get() * 1.3);
            }
        }
        panic!("the graphics processor is too busy to be measured")
    };
    for _ in 0..4 {
        unit();
    }
    let only = std::env::var("B12_ONLY").ok();
    let (mut bad, mut rows) = (vec![], vec![]);
    let mut one = unit();
    for (i, x) in cases().iter().enumerate().filter(|x| only.as_ref().is_none_or(|o| x.1.name.contains(o.as_str()))) {
        let Some((n, p)) = fits(x) else {
            println!("{}: nothing of it fits", x.name);
            continue;
        };
        if i % 8 == 0 {
            one = unit()
        }
        let each = fx::plug::heavy(p.cost, (W * H) as f64);
        let id = format!("cost-{i}");
        let ratio = |times, one: f64| ((took(&id, x, n, times) - nothing.get()).max(0.0) / (each * (W * H) as f64)) / one;
        let mut r = ratio(3, one);
        // (whoever else draws meanwhile makes it longer)
        for _ in 0..4 {
            if r > MOST {
                one = unit();
                r = r.min(ratio(6, one))
            }
        }
        println!("{:<28} {n:>5} x 4, {:>8} operations, {:>5} readings: {r:.2} of what is counted ({:.3} ps)", x.name, p.cost.work, p.cost.reads, r * one * 1e12);
        rows.push((x.name.clone(), r));
        if r > MOST {
            bad.push(format!("{}: {r:.2} times what is counted", x.name))
        }
    }
    println!("one operation: {:.3} ps", one * 1e12);
    // (what it takes is seen, not what it does not: the kinds that the table is made of take as long as they are counted, to a factor of ten)
    let near = rows.iter().filter(|r| (0.1..=MOST).contains(&r.1)).count();
    assert!(bad.is_empty() && (rows.len() > 150 || only.is_some()) && near * 2 > rows.len(), "{near} of {} {bad:#?}", rows.len());
}
/// What is too much for one command goes on in the next one, and is one picture; what fails in one of them has failed.
#[test]
fn commands_have_a_bound() {
    let (w, h) = (3840u32, 2160u32);
    let f = frame_rgba(&Pic::flat(64, 36, [0.25, 0.5, 0.75, 1.0]));
    // (it looks long, and is short: 900,000 operations are 7e12 for a picture, four commands)
    let body = "float v = 0; for (int i = 0; i < 1000; i++) { if (i > 0) break; for (int j = 0; j < 12; j++) { v += sin(v) + cos(v) + tan(v); } } return float4(at.position.y / at.size.y, at.uv.y, at.position.x / 4096.0 + v * 0.0, 1);";
    let p = package("bound", &format!("float4 shade(Pixel at, Params p, Picture source) {{ {body} }}")).unwrap();
    let all = fx::plug::heavy(p.cost, (w * h) as f64) * (w * h) as f64;
    assert!(all > 3.0 * 2e12, "{:?} {all:e}", p.cost);
    let key = plug::register(p, true, String::new()).unwrap().key.clone();
    let before = pn_gpu::count::work().buffers;
    let (a, warn) = drawn(&f, vec![effect(&key, json!({}))], w, h);
    let buffers = pn_gpu::count::work().buffers - before;
    assert!(warn.is_empty() && buffers as f64 >= (all / 2e12).floor() && buffers < 200, "{warn:?} {buffers} {:.1}", all / 2e12);
    let small = package("bound-small", "float4 shade(Pixel at, Params p, Picture source) { return float4(at.position.y / at.size.y, at.uv.y, at.position.x / 4096.0, 1); }").unwrap();
    let key = plug::register(small, true, String::new()).unwrap().key.clone();
    let (b, _) = drawn(&f, vec![effect(&key, json!({}))], w, h);
    assert!(max_diff(&a, &b) < 1e-3);
    // what is behind it is drawn as ever
    let (b, warn) = drawn(&f, vec![], 64, 36);
    assert!(warn.is_empty() && (b.at(9, 9)[1] - 0.5).abs() < 0.01);
}
/// While a LUT is exchanged on the disk, again and again, a picture is always what its name says: one name is never two pictures.
#[test]
fn a_lut_that_is_exchanged_is_the_one_a_picture_is_named_by() {
    let d = std::env::temp_dir().join(format!("pn-b12-lut-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let file = d.join("l.cube");
    let write = |i: usize| std::fs::write(&file, format!("LUT_3D_SIZE 2\n0 0 0\n{0} 0 0\n0 {0} 0\n{0} {0} 0\n0 0 {0}\n{0} 0 {0}\n0 {0} {0}\n{0} {0} {0}\n", ["1", "0.5", "0.7"][i % 3])).unwrap();
    write(0);
    let f = grey(64, 36);
    let mut s = Setup::new(64, 36);
    s.clip.grade = Some(std::sync::Arc::new(Grade { nodes: vec![Node { id: 1, lut: file.to_string_lossy().into_owned(), ..Default::default() }], output: 1, ..Default::default() }));
    let (p, q) = s.build();
    let plan = Plan::build(&p, &q, pn_base::Time::SECOND, &opts(64, 36));
    let mut of: BTreeMap<[u64; 2], f32> = BTreeMap::new();
    let (mut bad, mut seen) = (vec![], std::collections::BTreeSet::new());
    for i in 1..12 {
        let t = Instant::now();
        while t.elapsed().as_millis() < 400 + 130 * (i as u128 % 4) {
            let name = || plan.identity().unwrap().key.0;
            let a = name();
            let f = f.clone();
            let (pic, _) = render_info(&plan, &move |_: &Need| Some(f.clone()));
            if a != name() {
                // (it was noticed meanwhile)
                continue;
            }
            let v = pic.at(30, 18)[1];
            seen.insert((v * 1000.0) as i32);
            let was = *of.entry(a).or_insert(v);
            if (was - v).abs() > 1e-3 {
                bad.push(format!("exchange {i}, {:?} later: {was} and {v} are one picture by its name", t.elapsed()))
            }
        }
        write(i)
    }
    std::fs::remove_dir_all(&d).unwrap();
    assert!(bad.is_empty() && seen.len() >= 3 && of.len() > 6, "{seen:?} {} {bad:#?}", of.len());
}
