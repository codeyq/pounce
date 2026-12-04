//! Mends of what judge thirteen found on 233840f3 : what the compiler takes of a stranger's kernels.
mod common;
use common::*;
use pn_gpu::apart::{self, Limits, Refused};
use pn_model::plug::{self, Package, kernel};
use pn_model::*;
use pn_render::*;
use serde_json::json;
use std::collections::BTreeMap;
use std::time::Duration;

pn_gpu::shader_host!();

fn package(id: &str, kernels: &str) -> Result<Package, Vec<String>> {
    let v = json!({"pounce_plugin": 1, "id": format!("m14.{id}"), "version": "1.0.0", "kind": "effect", "name": {"en": id, "zh": id}});
    Package::parse(&v.to_string(), Some(BTreeMap::from([("kernels.metal".into(), kernels.into())])), String::new())
}
fn shade(b: &str) -> String {
    format!("float4 shade(Pixel at, Params p, Picture source) {{ {b} }}")
}
fn load() -> String {
    std::process::Command::new("sysctl").args(["-n", "vm.loadavg"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}
const WIDE: Limits = Limits { time: Duration::from_secs(40), clock: Duration::from_secs(400), memory: 4 << 30 };
/// One of everything, so often: what it declares, what it repeats.
fn kinds() -> Vec<(String, String, String)> {
    let mut v: Vec<(String, String, String)> = vec![];
    let f4 = "float4 v = float4(at.uv, 0.3, 0.7);";
    let mut add = |n: &str, d: &str, r: &str| v.push((n.into(), d.into(), r.into()));
    for f in kernel::FUNS.iter() {
        use kernel::Form::*;
        let arg = |i: usize| ["v", "v.wzyx", "(v.zwxy + 0.5)"][i];
        let args = |n: usize| (0..n).map(arg).collect::<Vec<_>>().join(", ");
        let r = match f.2 {
            Each | Any | Whole => format!("v = {}({}) + 0.013;", f.0, args(f.1)),
            One => format!("v.x = {}({}) + 0.013;", f.0, args(f.1)),
            Truth => format!("v.x = {}(v > 0.4) ? v.y : v.z + 0.1;", f.0),
            Exact(a, out) => {
                let of = |t: &kernel::Ty| match t.n() { 1 => "v.x", 2 => "v.xy", 3 => "v.xyz", _ => "v" };
                let l: Vec<&str> = a.iter().map(of).collect();
                match (out.scalar(), out.n()) {
                    (Some(kernel::Int), _) => format!("v.xy = float2({}({})) + 0.5;", f.0, l.join(", ")),
                    (_, 1) => format!("v.x += {}({});", f.0, l.join(", ")),
                    (_, 2) => format!("v.xy = {}({}) + 0.1;", f.0, l.join(", ")),
                    (_, 3) => format!("v.xyz = {}({}) + 0.1;", f.0, l.join(", ")),
                    _ => format!("v = {}({}) + 0.1;", f.0, l.join(", ")),
                }
            }
        };
        add(f.0, f4, &r)
    }
    for (n, r) in [("plus", "v = v + v.wzyx;"), ("times", "v = v * v.wzyx;"), ("by", "v = v / v.wzyx;"), ("by a number", "v = v / 1.7;"), ("question", "v = v.x > 0.5 ? v.wzyx : v * 1.1;"), ("choose", "v = select(v, v.wzyx, v > 0.5);"), ("if", "if (v.x > 0.4) { v = v.wzyx * 1.1; } else { v.y += 0.1; }"), ("component", "v.x += v[int(v.y * 4.0)];"), ("set component", "v[int(v.y * 4.0)] += 0.1;"), ("sample", "v += source.sample(v.xy);"), ("sample_zero", "v += source.sample_zero(v.xy);"), ("sample_mirror", "v += source.sample_mirror(v.xy);"), ("read", "v += source.read(int2(v.xy * 99.0));"), ("width", "v.x += float(source.width());"), ("loop", "for (int i# = 0; i# < 8; i#++) { v = v * v.wzyx + 0.1; }"), ("loop in loop", "for (int i# = 0; i# < 8; i#++) { for (int j# = 0; j# < 8; j#++) { v = v * v.wzyx + 0.1; } }"), ("loop with break", "for (int i# = 0; i# < 16; i#++) { if (v.x > v.y) { break; } v = fract(v * v.wzyx + 0.1); }"), ("local", "float4 w# = v * v.wzyx; v = w#.yzwx + w#;")] {
        add(n, f4, r)
    }
    let i4 = "int4 k = int4(at.position.x); float4 v = float4(at.uv, 0.3, 0.7);";
    for (n, r) in [("whole plus", "k = k + k.wzyx;"), ("whole times", "k = k * k.wzyx;"), ("whole by", "k = k / k.wzyx;"), ("whole rest", "k = k % k.wzyx;"), ("whole by a number", "k = k / 7;"), ("shift", "k = k << k.wzyx;"), ("whole of float", "k = int4(v); v = float4(k) + 0.1;"), ("uint of float", "k = int4(uint4(v)); v = float4(k) + 0.1;"), ("whole clamp", "k = clamp(k, k.wzyx, k.zwxy);"), ("whole abs", "k = abs(k) - k.wzyx;"), ("whole minus", "k = -k * 3;")] {
        add(n, &format!("{i4} float4 z = 0;"), r)
    }
    for (c, r) in [(2, 2), (3, 3), (4, 4), (2, 4), (4, 2)] {
        let d = format!("float{c}x{r} m = float{c}x{r}(at.uv.x); float4 v = float4(at.uv, 0.3, 0.7);");
        if c == r {
            add(&format!("{c}x{r} times"), &d, "m = m * m;");
            add(&format!("{c}x{r} determinant"), &d, "m = m * determinant(m);");
            add(&format!("{c}x{r} transpose"), &d, "m = transpose(m) * 1.1;");
            add(&format!("{c}x{r} all"), &d, &format!("m = transpose(m) * determinant(m) + float{c}x{r}(at.uv.y);"));
        }
        add(&format!("{c}x{r} plus"), &d, &format!("m = m + float{c}x{r}(v.x); v.x += m[0].x;"));
        add(&format!("{c}x{r} vector"), &d, &format!("m[0] = m * v.{};", &"xyzw"[..c]).replace("m[0] = m * v.xyzw", "m[0] = (m * v)").replace("#", ""));
        add(&format!("{c}x{r} column"), &d, "m[int(v.y * 3.0)] = m[int(v.x * 3.0)];");
    }
    for n in [4usize, 16, 64, 256] {
        add(&format!("array of {n}"), &format!("{f4} float4 a[{n}]; for (int q = 0; q < {n}; q++) {{ a[q] = v * float(q); }}"), "v += a[int(v.x * 99.0)];");
        add(&format!("array of {n} set"), &format!("{f4} float4 a[{n}]; for (int q = 0; q < {n}; q++) {{ a[q] = v * float(q); }}"), "a[int(v.x * 99.0)] = v; v += a[int(v.y * 99.0)];");
    }
    add("arrays of their own", f4, "float4 a#[16]; a#[int(v.x * 9.0)] = v; v += a#[int(v.y * 9.0)];");
    v
}
fn text(d: &str, r: &str, n: usize) -> String {
    // (nobody has ever compiled it: what the system knows already is compiled in no time)
    let d = &d.replace("0.3", &format!("{}.{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_micros() % 1_000_000));
    let back = if d.contains(" k = ") { "v + z + float4(k)" } else if d.contains(" m = ") { "v + float4(m[0].x)" } else { "v" };
    shade(&format!("{d} {} return {back};", (0..n).map(|i| r.replace('#', &i.to_string())).collect::<String>()))
}
#[test]
#[ignore = "measures"]
fn measured() {
    let only = std::env::var("M14_ONLY").unwrap_or_default();
    let counts: Vec<usize> = std::env::var("M14_N").ok().map(|s| s.split(',').map(|x| x.parse().unwrap()).collect()).unwrap_or(vec![50, 100, 200, 400]);
    for (n, d, r) in kinds().iter().filter(|k| only.is_empty() || only.split(',').any(|o| k.0 == o)) {
        let mut line = format!("{n:>22}");
        let mut last = 0.0;
        for k in &counts {
            match package("x", &text(d, r, *k)) {
                Err(e) => {
                    line += &format!(" | {k}: {}", e.join(" ").chars().take(90).collect::<String>());
                    break;
                }
                Ok(p) if std::env::var_os("M14_DUMP").is_some() => std::fs::write(std::env::var_os("M14_DUMP").unwrap(), pn_render::fx::plug::source(&p)).unwrap(),
                Ok(p) => match pn_render::fx::plug::check(&p, WIDE) {
                    Ok(t) => {
                        let s = t.time.as_secs_f64();
                        line += &format!(" | {k} ({}): {s:.2} s {} MB, {:.2} ms each", p.cost.out, t.memory >> 20, s * 1e3 / *k as f64);
                        last = s
                    }
                    Err(e) => {
                        line += &format!(" | {k} ({}): {e}", p.cost.out);
                        break;
                    }
                },
            }
            if last > 12.0 {
                break;
            }
        }
        println!("{line}");
    }
    println!("load {}", load());
}
/// As much of something as is allowed.
fn most(make: &dyn Fn(usize) -> String) -> Option<(usize, Package)> {
    let (mut lo, mut hi) = (0usize, 1usize);
    while hi < 1 << 15 && package("m", &make(hi)).is_ok() {
        lo = hi;
        hi *= 2
    }
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if package("m", &make(mid)).is_ok() { lo = mid } else { hi = mid }
    }
    (lo > 0).then(|| (lo, package("m", &make(lo)).unwrap()))
}
/// As much of everything as the limits let through, one kind at a time, takes the compiler some seconds of a processor at most and little memory: every function, every
/// operation, matrices of all sizes. (A matrix whose columns are exchanged by numbers that are not known is gone through again and again by the compiler: that is ended.)
#[test]
fn what_is_counted_is_what_the_compiler_takes() {
    let (mut bad, mut n) = (vec![], 0);
    let quick = ["fabs", "floor", "ceil", "rint", "trunc", "fract", "sign", "saturate", "fmin", "fmax", "min", "max", "step", "mix", "fma", "abs", "exp2", "log2", "log10", "white", "grey", "luma", "any", "all"];
    for (name, d, r) in kinds().iter().filter(|k| !quick.contains(&&*k.0) && !k.0.ends_with(" column")) {
        let Some((k, p)) = most(&|n| text(d, r, n)) else { bad.push(format!("{name}: not possible")); continue };
        match pn_render::fx::plug::check(&p, WIDE) {
            Ok(t) => {
                n += 1;
                println!("{name}: {k}, {} parts: {:.1} s, {} MB", p.cost.out, t.time.as_secs_f64(), t.memory >> 20);
                // (a processor that others use as well is slower: twice is allowed)
                if t.time > Duration::from_secs(9) || t.memory > 700 << 20 {
                    bad.push(format!("{name}: {k}: {:.1} s, {} MB; load {}", t.time.as_secs_f64(), t.memory >> 20, load()))
                }
            }
            Err(e) => bad.push(format!("{name}: {k}: {e}")),
        }
    }
    println!("{n} kinds, load {}", load());
    assert!(bad.is_empty() && n > 60, "{n} {bad:#?}");
}
#[test]
fn what_takes_the_compiler_too_long_is_ended() {
    let p = package("slow", &text("float4x4 m = float4x4(at.uv.x); float4 v = float4(at.uv, 0.3, 0.7);", "m = transpose(m) * determinant(m) + float4x4(at.uv.y);", 60)).unwrap();
    let r = pn_render::fx::plug::check(&p, Limits { time: Duration::from_millis(300), ..apart::LIMITS });
    assert!(matches!(r, Err(Refused::Time(_))), "{r:?}");
    // so is what takes too much memory; what is sound is taken, what the compiler does not read is told with its words
    let r = pn_render::fx::plug::check(&p, Limits { memory: 40 << 20, ..apart::LIMITS });
    assert!(matches!(r, Err(Refused::Memory(_))), "{r:?}");
    let good = package("good", &shade("return source.sample(at.uv) * 0.5;")).unwrap();
    let t = pn_render::fx::plug::check(&good, apart::LIMITS).unwrap();
    assert!(t.time > Duration::ZERO && t.time < Duration::from_secs(5) && t.memory > 1 << 20, "{t:?}");
    let mut bad = good;
    bad.msl = "this is no kernel".into();
    let r = pn_render::fx::plug::check(&bad, apart::LIMITS);
    assert!(matches!(&r, Err(Refused::Compiler(e)) if e.contains("error")), "{r:?}");
}
/// The compiler that works for a kernel ends when that is given up: nothing of a stranger is compiled on in the background.
#[test]
fn what_is_given_up_is_not_compiled_on() {
    let d = "float3x3 m = float3x3(at.uv.x); float4 v = float4(at.uv, 0.3, 0.7);";
    let p = package("endless", &text(d, "m[int(v.y * 3.0)] = m[int(v.x * 3.0)];", 36)).unwrap();
    let t = std::time::Instant::now();
    let before = pn_base::sys::absolute_time();
    let r = pn_render::fx::plug::check(&p, Limits { time: Duration::from_secs(2), ..apart::LIMITS });
    assert!(matches!(r, Err(Refused::Time(_))) && t.elapsed() < Duration::from_secs(60), "{r:?} {:?}", t.elapsed());
    // (the system ends it when nobody waits for it: five seconds)
    std::thread::sleep(Duration::from_secs(12));
    let left: Vec<_> = pn_base::sys::processes_of("MTLCompilerService").into_iter().filter_map(|x| Some((x, pn_base::sys::process_use(x)?))).filter(|u| u.1.began >= before && u.1.time > Duration::from_secs(5)).collect();
    assert!(left.is_empty(), "{left:?}");
}
/// When the program that asked is gone, the one that compiles for it goes as well, in the middle of a compilation.
#[test]
fn who_compiles_for_nobody_ends() {
    let d = "float3x3 m = float3x3(at.uv.x); float4 v = float4(at.uv, 0.3, 0.7);";
    if std::env::var_os("M14_ASKS").is_some() {
        let p = package("orphan", &text(d, "m[int(v.y * 3.0)] = m[int(v.x * 3.0)];", 36)).unwrap();
        let _ = pn_render::fx::plug::check(&p, WIDE);
        return;
    }
    // (a program of a name of its own, so that what it starts is known by it)
    let name = format!("b14orphan{}", std::process::id());
    let exe = std::env::current_exe().unwrap().with_file_name(&name);
    std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    let mut c = std::process::Command::new(&exe).args(["--exact", "who_compiles_for_nobody_ends"]).env("M14_ASKS", "1").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
    let until = |n: usize| {
        let t = std::time::Instant::now();
        while pn_base::sys::processes_of(&name).len() != n && t.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(100))
        }
        pn_base::sys::processes_of(&name).len()
    };
    let there = until(2);
    std::thread::sleep(Duration::from_secs(2));
    let _ = std::process::Command::new("kill").args(["-TERM", &c.id().to_string()]).status();
    let _ = c.wait();
    let left = until(0);
    std::fs::remove_file(&exe).unwrap();
    assert!((there, left) == (2, 0), "{there} {left}");
}
/// What is very heavy is drawn in as many bands as it takes: every one of them is short (6 ms of an M4 Pro), whatever the kernel is.
#[test]
fn bands_are_as_many_as_it_takes() {
    let f = frame_rgba(&Pic::flat(64, 36, [0.25, 0.5, 0.75, 1.0]));
    // (looks long, and is short)
    let body = "float v = 0; for (int i = 0; i < 1000; i++) { if (i > 0) break; for (int j = 0; j < 100; j++) { v += sin(v) * 0.1; } } return float4(v, 0.5, 0.5, 1);".replace("j < 100", "j < 40");
    let p = package("heavy", &shade(&body)).unwrap();
    let work = p.cost.work as f64;
    let key = plug::register(p, true, String::new()).unwrap().key.clone();
    let (w, h) = (3840u32, 2160u32);
    let mut s = Setup::new(w, h);
    s.clip.fx = vec![effect(&key, json!({}))];
    let (p, q) = s.build();
    let plan = Plan::build(&p, &q, pn_base::Time::SECOND, &opts(w, h));
    let ((_, i), steps) = pn_gpu::count::steps(|| render_info(&plan, &move |_: &Need| Some(f.clone())));
    let bands = steps.iter().filter(|s| s.label == "plug").count() as f64;
    let need = work * w as f64 * h as f64 / 4e10;
    println!("{work} a pixel: {bands} bands, {need:.1} needed");
    assert!(i.warnings.is_empty() && bands >= need * 0.9 && bands <= need * 1.2 + 2.0 && bands > 100.0, "{bands} {need} {:?}", i.warnings);
}
/// Whoever has just made a picture looks at the LUTs that it names as they are now, not as they were a moment ago.
#[test]
fn a_look_at_every_file_is_one_of_now() {
    let d = std::env::temp_dir().join(format!("pn-b14-lut-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let file = d.join("l.cube");
    let write = |v: &str| std::fs::write(&file, format!("LUT_3D_SIZE 2\n0 0 0\n{v} 0 0\n0 {v} 0\n{v} {v} 0\n0 0 {v}\n{v} 0 {v}\n0 {v} {v}\n{v} {v} {v}\n")).unwrap();
    write("1");
    let mut seen = 0;
    for (n, in_node) in [true, false].into_iter().cycle().take(12).enumerate() {
        let mut s = Setup::new(64, 36);
        let path = file.to_string_lossy().into_owned();
        if in_node {
            s.clip.grade = Some(std::sync::Arc::new(Grade { nodes: vec![Node { id: 1, lut: path, ..Default::default() }], output: 1, ..Default::default() }));
        } else {
            s.clip.fx = vec![effect("lut", json!({"path": path}))];
        }
        let (p, q) = s.build();
        let plan = Plan::build(&p, &q, pn_base::Time::SECOND, &opts(64, 36));
        let a = plan.identity().unwrap().key;
        let now = plan.identity_now().unwrap().key;
        write(["0.5", "0.7", "0.3"][n % 3]);
        // (another length or time of the file says it: within a tick of the clock nothing does)
        let (b, later) = (plan.identity().unwrap().key, plan.identity_now().unwrap().key);
        assert!(later != now, "{n}: the LUT is another one, and is called the same");
        seen += (b == a) as u32;
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("{seen} of 12 times the quick look had not seen it");
    std::fs::remove_dir_all(&d).unwrap();
    assert!(seen > 0, "the test tests nothing: every look is one of now");
}
