//! Plug-ins of pictures (fx-plugin, color-shader-plugin, trans-custom): what their kernels compute, stored pictures of the samples, what is missing or not reviewed,
//! plug-ins that change while they are in use, how long the worst of them takes.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::plug::{self, Package};
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

const W: u32 = 320;
const H: u32 = 180;
const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stored");
const PLUGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/plugs");

fn package(name: &str) -> Package {
    let d = Path::new(PLUGS).join(format!("{name}.pounceplug"));
    let read = |f: &str| std::fs::read_to_string(d.join(f)).unwrap();
    Package::parse(&read("plugin.json"), Some(BTreeMap::from([("kernels.metal".into(), read("kernels.metal"))])), String::new()).unwrap_or_else(|e| panic!("{name}: {e:?}"))
}
fn samples() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| ["bloom", "bleach", "ripple", "stripes"].into_iter().for_each(|n| drop(plug::register(package(n), true, String::new()).unwrap())));
}
/// An effect whose kernels are these.
fn made(id: &str, kernels: &str, change: impl FnOnce(&mut Value)) -> Package {
    let mut v = json!({"pounce_plugin": 1, "id": format!("test.{id}"), "version": "1.0.0", "kind": "effect", "name": {"en": id, "zh": id}});
    change(&mut v);
    Package::parse(&v.to_string(), Some(BTreeMap::from([("kernels.metal".into(), kernels.into())])), String::new()).unwrap_or_else(|e| panic!("{id}: {e:?}"))
}
fn one(id: &str, body: &str) -> String {
    let p = made(id, &format!("float4 shade(Pixel at, Params p, Picture source) {{\n{body}\n}}"), |_| {});
    plug::register(p, true, String::new()).unwrap().key.clone()
}
fn plan_of(f: &FrameRef, fx: Vec<Effect>, size: (u32, u32)) -> (Pic, Vec<String>) {
    let mut s = Setup::new(size.0, size.1);
    s.clip.fx = fx;
    let (p, q) = s.build();
    let f = f.clone();
    let (pic, i) = render_info(&Plan::build(&p, &q, q.rate.snap_down(Time::from_secs(1.0)), &RenderOpts { transparent: true, ..opts(size.0, size.1) }), &move |_: &Need| Some(f.clone()));
    (pic, i.warnings)
}
fn run(f: &FrameRef, kind: &str, v: Value) -> Pic {
    let (p, w) = plan_of(f, vec![effect(kind, v)], (W, H));
    assert!(w.is_empty(), "{kind}: {w:?}");
    p
}
fn grey_frame() -> FrameRef {
    frame_rgba(&Pic::flat(W as usize, H as usize, [0.25, 0.5, 0.75, 1.0]))
}
fn shown(p: &Pic) -> Pic {
    Pic { px: p.px.iter().map(|c| [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), 1.0]).collect(), ..p.clone() }
}
/// What a kernel computes is what is written in it: every kind of expression against its number.
#[test]
fn expressions_are_what_metal_makes_of_them() {
    let table: &[(&str, f64)] = &[
        ("1.0 / 4.0", 0.25),
        ("float(7 / 2)", 3.0),
        ("float(-7 / 2)", -3.0),
        ("float(7 % 4)", 3.0),
        ("float(-7 % 4)", -3.0),
        ("float(5 / 0)", 0.0),
        ("float(5 % 0)", 0.0),
        ("float(int(-2147483647 - 1) / -1 == int(-2147483647 - 1))", 1.0),
        ("float(1 << 4)", 16.0),
        ("float(1 << 33)", 2.0),
        ("float(-16 >> 2)", -4.0),
        ("float((0xF0u & 0x3Cu) | 1u) - float(6 ^ 3)", 44.0),
        ("float(~5)", -6.0),
        ("float(int(3.99)) + float(int(-3.99))", 0.0),
        ("float(int(1e30) > 2000000000)", 1.0),
        ("float(int(sqrt(at.uv.x - 4.0)))", 0.0),
        ("float(uint(-3.0))", 0.0),
        ("float(abs(-5)) + abs(-0.5)", 5.5),
        ("float(clamp(9, 1, 4)) + clamp(-1.0, 0.0, 1.0)", 4.0),
        ("float(min(3, 5)) * float(max(3u, 5u))", 15.0),
        ("smoothstep(0.0, 1.0, 0.25)", 0.15625),
        ("smoothstep(0.5, 0.5, 0.75)", 1.0),
        ("mix(2.0, 4.0, 0.25) + step(0.5, 0.6) + saturate(2.0)", 4.5),
        ("pow(2.0, 3.0) + exp2(3.0) + log2(8.0) + sqrt(16.0)", 23.0),
        ("sin(M_PI_F / 6.0) + cos(0.0) + atan2(1.0, 1.0) * 4.0 / M_PI_F", 2.5),
        ("fract(1.25) + floor(1.75) + ceil(1.25) + trunc(-1.5) + sign(-3.0) + fmod(5.5, 2.0)", 2.75),
        ("dot(float3(1, 2, 3), float3(4, 5, 6))", 32.0),
        ("length(float2(3, 4)) + distance(float2(0), float2(3, 4))", 10.0),
        ("cross(float3(1, 0, 0), float3(0, 1, 0)).z + normalize(float3(0)).x + normalize(float2(3, 4)).y", 1.8),
        ("reflect(float2(1, -1), float2(0, 1)).y", 1.0),
        ("(float2x2(1, 2, 3, 4) * float2(1, 1)).y", 6.0),
        ("(float2(1, 1) * float2x2(1, 2, 3, 4)).y", 7.0),
        ("(float2x2(1, 2, 3, 4) * float2x2(0, 1, 1, 0))[0][1] + determinant(float2x2(1, 2, 3, 4)) + transpose(float2x2(1, 2, 3, 4))[0][1]", 5.0),
        ("float(any(float3(0, 1, 0) > 0.5)) + float(all(float3(0, 1, 0) > 0.5))", 1.0),
        ("select(1.0, 2.0, at.uv.x < 2.0) + (at.uv.x > 2.0 ? 5.0 : 7.0)", 9.0),
        ("float(true) + float(!true) + float(at.uv.x < 2.0 && at.uv.y > 2.0 || true)", 2.0),
        ("float4(1, 2, 3, 4).wzyx.x + float3(1, 2, 3)[2] + float2(float2(5, 6).yx).x", 13.0),
        ("1.0 - 2.0 - 3.0 + 4.0 * 2.0 * 0.5 - (1.0 - (2.0 - 3.0))", -2.0),
        ("2.0 * (3.0 + 4.0) * 0.5 / 7.0", 1.0),
        ("rotate2(float2(1, 0), M_PI_F / 2.0).y + at.progress", 1.0),
        ("at.size.x / 320.0 + at.size.y / 180.0 + at.px * 6.0", 3.0),
        ("float(source.width() * 1000 + source.get_height())", 320180.0),
        ("source.sample(float2(0.5)).y + source.read(int2(-5, 999)).x + source.sample_zero(float2(7.0)).y", 0.75),
        ("at.time + at.frame / 24.0", 2.0),
    ];
    let f = grey_frame();
    for (i, (x, want)) in table.iter().enumerate() {
        // (a number of a picture is between 0 and 1: the distance is what is drawn)
        let key = one(&format!("e{i}"), &format!("float v = {x}; float far = abs(v - ({want:?}));\nreturn float4(far < 0.0005 * max(1.0, abs({want:?})) ? 1.0 : 0.0, saturate(far), 0.0, 1.0);"));
        let p = run(&f, &key, json!({}));
        let c = p.at(160, 90);
        assert!(c[0] > 0.99, "{x}: not {want}: {c:?}");
    }
    // statements
    for (i, (body, want)) in [
        ("float a = 0; for (int i = 0; i < 10; i++) { if (i == 2) continue; if (i == 6) break; a += float(i); } v = a;", 13.0),
        ("float a = 0; for (int i = 10; i >= 1; i -= 3) { a += float(i); } v = a;", 22.0),
        ("float a[4] = {1, 2}; a[2] = 5; int k = 99; a[k] += 7; v = a[0] + a[1] + a[2] + a[3];", 15.0),
        ("float a[4]; float b; float3 c; int d; float3x3 m; v = a[1] + b + c.y + float(d) + m[1][1];", 0.0),
        ("float4 c = 1; c.xy = float2(2, 3); c[3] = 4; c.zw *= 2.0; v = c.x + c.y + c.z + c.w;", 15.0),
        ("int i = 3; i++; ++i; i--; i *= 4; i /= 3; i <<= 1; i |= 1; i ^= 2; v = float(i);", 9.0),
        ("v = 1; { float v2 = v + 1; v = v2; } if (v > 1.5) v += 1; else v += 100;", 3.0),
        ("float2x2 m = float2x2(1.0); m[1] = float2(3, 4); m[0][1] = 2; v = m[0].y + m[1].x + m[1][1];", 9.0),
        ("constexpr float k = 2; const float3 c = float3(k); auto q = c * k; v = q.x + q.y + q.z;", 12.0),
        ("float a = 1e38; a = a * a; v = 5;", 5.0),
    ]
    .iter()
    .enumerate()
    {
        let key = one(&format!("s{i}"), &format!("float v = 0;\n{body}\nfloat far = abs(v - {want:?});\nreturn float4(far < 0.001 ? 1.0 : 0.0, saturate(far), 0.0, 1.0);"));
        let c = run(&f, &key, json!({})).at(160, 90);
        assert!(c[0] > 0.99, "{body}: not {want}: {c:?}");
    }
    // functions, what they set, constants
    let p = made(
        "fns",
        "constant float W[3] = {1, 2, 3}; constant float3 C = float3(0.5, 1, 2); constant int N = 3;\nvoid both(thread float &a, float b) { a += b; return; }\nfloat sum(Picture t, float2 uv) { float s = 0; for (int i = 0; i < N; i++) { s += W[i] * t.sample(uv).y; } return s; }\n\
         float4 shade(Pixel at, constant Params &p, Picture source) { float a = 1; both(a, 2.0); float v = a + sum(source, at.uv) + C.z; return float4(abs(v - 8.0) < 0.01 ? 1.0 : 0.0, 0, 0, 1); }",
        |_| {},
    );
    let key = plug::register(p, true, String::new()).unwrap().key.clone();
    assert!(run(&f, &key, json!({})).at(1, 1)[0] > 0.99);
}
/// Every function of the list is one that the compiler knows, in every width.
#[test]
fn every_function_compiles() {
    use plug::kernel::{FUNS, Form, Fun};
    let mut body = String::from("float4 s = 0.0;\n");
    for Fun(name, n, form, ..) in FUNS {
        let widths: &[usize] = match form {
            Form::Each | Form::Any => &[1, 2, 3, 4],
            Form::One | Form::Whole | Form::Truth => &[2, 3, 4],
            Form::Exact(..) => &[0],
        };
        for w in widths {
            let arg = |k: usize| match form {
                Form::Exact(l, _) => format!("{}({:?})", l[k], 0.5 + k as f32),
                Form::Truth => format!("(float{w}(at.uv.x) > 0.5)"),
                _ if *w == 1 => format!("(at.uv.x + {:?})", 0.25 * k as f32),
                _ => format!("(float{w}(at.uv.x) + {:?})", 0.25 * k as f32),
            };
            let args: Vec<String> = (0..n).map(arg).collect();
            let call = format!("{name}({})", args.join(", "));
            let one = match form {
                Form::Each | Form::Any | Form::Whole if *w > 1 => format!("{call}.x"),
                Form::Exact(_, t) if t.n() > 1 => format!("float({call}.x)"),
                _ => format!("float({call})"),
            };
            body += &format!("s.x += {one};\n");
            if form == Form::Any {
                for t in ["int", "uint"] {
                    let args: Vec<String> = (0..n).map(|k| if *w == 1 { format!("{t}({k})") } else { format!("{t}{w}({k})") }).collect();
                    body += &format!("s.y += float({name}({}){});\n", args.join(", "), if *w > 1 { ".x" } else { "" });
                }
            }
        }
    }
    for t in ["int", "uint", "int2", "uint3", "int4"] {
        body += &format!("{{ {t} a = {t}(at.position.x), b = {t}(3); a = a + b - a * b / b % b; a = a << b >> b; a = (a & b | a ^ b); a = ~a; s.z += float({t}(a){}); }}\n", if t.len() > 4 || t.ends_with('2') || t.ends_with('4') { ".x" } else { "" });
    }
    body += "return s;";
    let key = one("all", &body);
    let p = run(&grey_frame(), &key, json!({}));
    assert!(p.finite());
}
/// Stored pictures of the samples: an effect of four passes, a colour shader, a transition at a quarter, half and three quarters, a generator.
#[test]
fn samples_are_the_stored_pictures() {
    samples();
    let bless = std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1");
    let mut shots: Vec<(String, Pic)> = vec![];
    let f = scene_frame(Scene::Portrait, W as usize, H as usize);
    for (name, kind, v) in [
        ("bloom", "plug:sample.bloom@1", json!({})),
        ("bloom-add", "plug:sample.bloom@1", json!({"blend": "add", "radius": 80, "threshold": 0.2, "tint": [0.3, 0.6, 1.0, 1.0]})),
        ("bleach", "plug:sample.bleach@1", json!({})),
        ("bleach-turned", "plug:sample.bleach@1", json!({"strength": 30, "turn": 60, "lift": [0.05, 0.0, -0.05], "keep": false})),
    ] {
        let a = shown(&run(&f, kind, v.clone()));
        assert!(a.finite() && a.px == shown(&run(&f, kind, v)).px, "{name}");
        shots.push((name.into(), a))
    }
    for (k, progress) in [(25, 0.25f32), (50, 0.5), (75, 0.75)] {
        shots.push((format!("ripple-{k}"), transition("plug:sample.ripple@1", json!({"amount": 60}), progress)))
    }
    for (k, t) in [("0", 0.0), ("1", 1.0)] {
        shots.push((format!("stripes-{k}"), generator("plug:sample.stripes@2", json!({"width": 60}), t)))
    }
    let mut sheet = Sheet::new(3, W as usize, H as usize);
    for (i, (name, pic)) in shots.iter().enumerate() {
        let file = Path::new(DIR).join(format!("plug-{name}.png"));
        if bless {
            std::fs::write(&file, png(pic.w, pic.h, &pic.px.iter().map(|c| [0, 1, 2].map(|k| (c[k] * 255.0).round() as u8)).collect::<Vec<_>>())).unwrap();
        }
        let want = Pic::from_image(&pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display())));
        let d = max_diff(pic, &want);
        assert!((want.w, want.h) == (pic.w, pic.h) && d <= 1.0 / 255.0, "{name}: {:.2} codes off", d * 255.0);
        for (other, o) in &shots[..i] {
            assert!(psnr(pic, o) < 45.0, "{name} looks like {other}");
        }
        sheet.add(name, pic)
    }
    let stored = std::fs::read_dir(DIR).unwrap().filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.starts_with("plug-")).count();
    assert_eq!(stored, shots.len());
    if std::env::var_os("POUNCE_SHEETS").is_some() {
        println!("{}", sheet.save("plug_golden").display());
    }
}
fn plan_of_transition(kind: &str, v: Value, progress: f32) -> Plan {
    let (p, s) = Setup::new(W, H).build();
    let mut tr = Transition { kind: kind.into(), dur: Time::SECOND, ..Default::default() };
    if let Some(schema) = schemas::transition(kind) {
        for (k, x) in v.as_object().unwrap() {
            tr.params.set_json(schema, k, x, None).unwrap()
        }
    }
    let mut plan = Plan::build(&p, &s, s.rate.snap_down(Time::from_secs(1.5 + progress as f64)), &opts(W, H));
    let Some(Item::Layer(a)) = plan.items.pop() else { panic!("one layer expected") };
    let mut b = a.clone();
    let need = Need { media: 4242, ..plan.needs[0].clone() };
    plan.needs.push(need);
    b.content = Content::Frame { need: 1, blend: None };
    plan.items.push(Item::Transition { tr, progress, a: Some(a), b: Some(b), matte: None, seed: 7 });
    plan
}
fn pair() -> impl Fn(&Need) -> Option<FrameRef> + Sync {
    let (a, b) = (scene_frame(Scene::Portrait, W as usize, H as usize), scene_frame(Scene::Vista, W as usize, H as usize));
    move |n: &Need| Some(if n.media == 4242 { b.clone() } else { a.clone() })
}
fn transition(kind: &str, v: Value, progress: f32) -> Pic {
    let (p, i) = render_info(&plan_of_transition(kind, v, progress), &pair());
    assert!(i.warnings.is_empty(), "{:?}", i.warnings);
    shown(&p)
}
fn plan_of_generator(kind: &str, v: Value, t: f64) -> Plan {
    let mut s = Setup::new(W, H);
    s.clip.kind = ClipKind::Generator;
    s.clip.media = 0;
    s.clip.generator = kind.into();
    if let Some(sc) = schemas::generator(kind) {
        for (k, x) in v.as_object().unwrap() {
            s.clip.gen_params.set_json(sc, k, x, None).unwrap()
        }
    }
    let (p, q) = s.build();
    Plan::build(&p, &q, q.rate.snap_down(Time::from_secs(t)), &opts(W, H))
}
fn generator(kind: &str, v: Value, t: f64) -> Pic {
    let (p, i) = render_info(&plan_of_generator(kind, v, t), &|_: &Need| None);
    assert!(i.warnings.is_empty(), "{:?}", i.warnings);
    shown(&p)
}
/// The ends of a transition are the pictures, whatever its kernel would make of them, and half of the mix is half of the effect.
#[test]
fn ends_and_mix_are_kept() {
    samples();
    let plain = |k: f32| transition("cross_dissolve", json!({}), k);
    assert!(max_diff(&transition("plug:sample.ripple@1", json!({"amount": 200}), 0.0), &plain(0.0)) < 1e-4);
    assert!(max_diff(&transition("plug:sample.ripple@1", json!({"amount": 200}), 1.0), &plain(1.0)) < 1e-4);
    let f = scene_frame(Scene::Portrait, W as usize, H as usize);
    let of = |v: Value| run(&f, "plug:sample.bleach@1", v);
    let (none, half, all) = (of(json!({"mix": 0})), of(json!({"mix": 50})), of(json!({})));
    assert!(max_diff(&none, &plan_of(&f, vec![], (W, H)).0) < 1e-4);
    let far = (0..half.px.len()).map(|i| (0..3).map(|c| (half.px[i][c] - 0.5 * (none.px[i][c] + all.px[i][c])).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
    assert!(far < 0.003, "{far}");
}
/// One that is missing, was not reviewed, is sealed or cannot be drawn leaves the picture as it is and says so; a transition is a dissolve then, a generator nothing.
#[test]
fn what_cannot_be_drawn_is_left_out_and_said() {
    let f = scene_frame(Scene::Portrait, W as usize, H as usize);
    let plain = plan_of(&f, vec![], (W, H)).0;
    let says = |kind: &str, words: &str| {
        let (p, w) = plan_of(&f, vec![Effect::new(9, kind)], (W, H));
        assert!(max_diff(&p, &plain) == 0.0, "{kind} changed the picture");
        assert!(w.iter().any(|w| w.contains(words)), "{kind}: {w:?}");
    };
    says("plug:nobody.here@1", "nobody.here@1 is not on this Mac");
    let key = plug::register(made("unread", "float4 shade(Pixel at, Params p, Picture source) { return float4(1, 0, 0, 1); }", |_| {}), false, String::new()).unwrap().key.clone();
    says(&key, "was not reviewed on this Mac");
    let shut = Package { files: None, msl: "".into(), sealed: "x".into(), ..made("shut", "float4 shade(Pixel at, Params p, Picture source) { return 1.0; }", |_| {}) };
    let key = plug::register(shut, true, String::new()).unwrap().key.clone();
    says(&key, "is sealed");
    // what passed every check and is refused by the compiler all the same
    let mut broken = made("broken", "float4 shade(Pixel at, Params p, Picture source) { return 1.0; }", |_| {});
    broken.msl = "this is no kernel".into();
    let key = plug::register(broken, true, String::new()).unwrap().key.clone();
    says(&key, "cannot be drawn");
    let (p, i) = render_info(&plan_of_transition("plug:nobody.trans@1", json!({}), 0.5), &pair());
    assert!(i.warnings.iter().any(|w| w.contains("nobody.trans@1 is not on this Mac")) && max_diff(&shown(&p), &transition("cross_dissolve", json!({}), 0.5)) < 0.01);
    let (p, i) = render_info(&plan_of_generator("plug:nobody.gen@1", json!({}), 0.0), &|_: &Need| None);
    assert!(i.warnings.iter().any(|w| w.contains("nobody.gen@1")) && p.px.iter().all(|c| c[0] == 0.0 && c[1] == 0.0));
}
/// What a kernel does not set is nothing, what it is not given it does not see: no memory of others, no number that is none.
#[test]
fn a_kernel_sees_nothing_but_its_own() {
    let f = grey_frame();
    // leave something in the pool
    for _ in 0..3 {
        run(&f, &one("red", "return float4(1, 0.5, 0.25, 1);"), json!({}));
    }
    let black = |key: &str| {
        let p = run(&f, key, json!({}));
        assert!(p.px.iter().all(|c| c[0] == 0.0 && c[1] == 0.0 && c[2] == 0.0), "{key}: {:?}", p.px.iter().find(|c| c[0] != 0.0 || c[1] != 0.0 || c[2] != 0.0));
    };
    black(&one("unset", "float4 a[64]; float4 b; float3x3 m; int k; float4 s = b; for (int i = 0; i < 64; i++) { s += a[i]; } return float4(s.xyz + m[0] + float(k), 1);"));
    black(&one("outside", "float4 s = 0; float a[2]; for (int i = -500; i < 500; i++) { s.x += a[i * 1000000]; } return float4(s.xyz, 1);"));
    black(&one("nothing", "float4 s = 0; s.x = sqrt(-1.0 - at.uv.x); s.y = log(-1.0 - at.uv.y); s.z = 0.0 / (at.uv.x * 0.0); return float4(s.xyz, 1);"));
    let p = run(&f, &one("far", "return float4(source.sample(float2(1e30, -1e30)).rgb, 1) + source.read(int2(2147483647, -2147483647)) * 0.0;"), json!({}));
    assert!(p.finite() && p.px.iter().all(|c| (c[1] - 0.5).abs() < 0.01));
    let p = run(&f, &one("huge", "return float4(exp(at.uv.x * 1000.0 + 100.0));"), json!({}));
    assert!(p.finite());
}
/// What its loops were measured by holds whatever a keyframe makes of a value; what takes long is drawn in bands that are one picture.
#[test]
fn values_stay_in_their_limits_and_bands_are_one_picture() {
    let f = grey_frame();
    let p = made("limits", "float4 shade(Pixel at, Params p, Picture source) { float s = 0; for (int i = 0; i < p.n; i++) { s += 1.0; } return float4(s == float(p.n) ? s / 100.0 : 0.0, p.v == 4.0 ? 1.0 : 0.0, 0, 1); }", |v| {
        v["params"] = json!([{"id": "n", "name": {"en": "N", "zh": "数"}, "type": "int", "default": 1, "min": 0, "max": 50}, {"id": "v", "name": {"en": "V", "zh": "值"}, "type": "float", "default": 1, "min": 0, "max": 4}])
    });
    let x = plug::register(p, true, String::new()).unwrap();
    let mut e = Effect::new(9, &x.key);
    for id in ["n", "v"] {
        e.params.set_keys(x.schema, id, vec![Keyframe::new(Time::ZERO, 1e9), Keyframe::new(Time::SECOND * 9, 2e9)]).unwrap()
    }
    let (p, w) = plan_of(&f, vec![e], (W, H));
    assert!(w.is_empty() && (p.at(9, 9)[0] - 0.5).abs() < 0.01 && p.at(9, 9)[1] > 0.99, "{:?} {w:?}", p.at(9, 9));
    // (looks long, and is short)
    let key = one("bands", "float v = 0; for (int i = 0; i < 1000; i++) { if (i > 0) break; v += sin(v) + cos(v) + tan(v) + pow(v, 2.0) + atan2(v, 2.0); } return float4(at.position.y / at.size.y, at.uv.y, at.position.x / 4096.0 + v, 1);");
    let (w, h) = (3840u32, 2160u32);
    assert!(plug::find(&key).unwrap().package.cost.work as f64 * (w * h) as f64 > 8e10, "it is drawn in several goes: {:?}", plug::find(&key).unwrap().package.cost);
    let small = frame_rgba(&Pic::flat(64, 36, [0.25, 0.5, 0.75, 1.0]));
    let (p, _) = plan_of(&small, vec![effect(&key, json!({"mix": 100}))], (w, h));
    let one = run(&small, &self::one("bands-small", "return float4(at.position.y / at.size.y, at.uv.y, at.position.x / 4096.0, 1);"), json!({}));
    assert_eq!((one.w, one.h), (W as usize, H as usize));
    for y in 0..H as usize {
        // a picture twelve times as high: the same light at the same place
        let (a, b) = (p.at(1920, y * 12 + 6), one.at(160, y));
        assert!((a[0] - b[0]).abs() < 0.004 && (a[1] - b[1]).abs() < 0.004, "{y}: {a:?} {b:?}");
    }
}
/// Another version of it is another picture, with another name in every cache: on clips, grade nodes, transitions, generators and in compositions.
#[test]
fn a_plug_in_that_changes_is_drawn_anew() {
    let f = grey_frame();
    let register = |v: &str| plug::register(made("hot", &format!("float4 shade(Pixel at, Params p, Picture source) {{ return float4({v}, 1); }}"), |_| {}), true, String::new()).unwrap();
    let a = register("1, 0, 0");
    let key = a.key.clone();
    let plan = |kind: &str| {
        let mut s = Setup::new(W, H);
        s.clip.fx = vec![effect(kind, json!({}))];
        let (p, q) = s.build();
        Plan::build(&p, &q, Time::SECOND, &opts(W, H))
    };
    let name = |p: &Plan| p.identity().unwrap().key;
    let p1 = plan(&key);
    let before = (run(&f, &key, json!({})), name(&p1));
    assert!(before.0.at(5, 5)[0] > 0.99 && before.0.at(5, 5)[1] < 0.01 && before.1 == name(&plan(&key)));
    let b = register("0, 1, 0");
    assert!(std::ptr::eq(a.schema, b.schema), "what it can be set to is the same");
    let after = (run(&f, &key, json!({})), name(&p1));
    assert!(after.0.at(5, 5)[1] > 0.99 && after.0.at(5, 5)[0] < 0.01 && after.1 != before.1);
    // as it was: the pictures that were kept are good again
    register("1, 0, 0");
    assert_eq!(name(&p1), before.1);
    // of grade nodes, transitions and generators
    samples();
    let node = |change: bool| {
        register(if change { "0, 0, 1" } else { "1, 0, 0" });
        let mut s = Setup::new(W, H);
        let mut g = Grade::default();
        g.nodes = vec![Node { id: 1, kind: NodeType::Fx, fx: key.clone(), ..Node::default() }];
        g.output = 1;
        s.clip.grade = Some(std::sync::Arc::new(g));
        let (p, q) = s.build();
        let plan = Plan::build(&p, &q, Time::SECOND, &opts(W, H));
        let f = f.clone();
        let (pic, i) = render_info(&plan, &move |_: &Need| Some(f.clone()));
        assert!(i.warnings.is_empty(), "{:?}", i.warnings);
        (pic.at(9, 9), name(&plan))
    };
    let (x, y) = (node(false), node(true));
    assert!(x.0[0] > 0.9 && y.0[2] > 0.9 && x.1 != y.1, "{x:?} {y:?}");
    for (id, kind) in [("ripple", true), ("stripes", false)] {
        let of = |p: &Plan| p.identity().unwrap().key;
        let plan = if kind { plan_of_transition("plug:sample.ripple@1", json!({}), 0.5) } else { plan_of_generator("plug:sample.stripes@2", json!({}), 0.0) };
        let was = of(&plan);
        let p = package(id);
        let mut q = p.clone();
        q.msl = format!("{}\n", p.msl).into();
        plug::register(q, true, String::new()).unwrap();
        assert_ne!(of(&plan), was, "{id}");
        plug::register(p.clone(), false, String::new()).unwrap();
        assert_ne!(of(&plan), was, "{id} that was not reviewed is called what it is");
        plug::register(p, true, String::new()).unwrap();
        assert_eq!(of(&plan), was, "{id}");
    }
}
/// Many that take long are too many for one picture: what is beyond is left out, and said; the next picture is drawn as ever.
#[test]
fn too_many_of_them_are_left_out() {
    let f = frame_rgba(&Pic::flat(64, 36, [0.25, 0.5, 0.75, 1.0]));
    // (they look long, and are short)
    let body = |k: usize| format!("float v = 0; for (int i = 0; i < 1000; i++) {{ if (i > 0) break; v = sin(v) + cos(v) + tan(v) + pow(v, 2.0) + atan2(v, 2.0); }} float4 c = source.read(int2(at.position)); return float4(c.rgb * 0.5 + v * 0.0 + float({k}) * 0.0, c.a);");
    let keys: Vec<String> = (0..9).map(|k| one(&format!("many-{k}"), &body(k))).collect();
    let c = plug::find(&keys[0]).unwrap().package.cost;
    let cost = fx::plug::heavy(c, 3840.0 * 2160.0) * 3840.0 * 2160.0;
    let fit = (fx::plug::ONE_PICTURE / cost) as usize;
    let all = |n: usize| plan_of(&f, (0..n).map(|i| Effect { id: 100 + i as Id, ..effect(&keys[i % keys.len()], json!({})) }).collect(), (3840, 2160));
    let (n, more) = (fit, fit + 3);
    assert!((2..400).contains(&n), "{cost} {n}");
    let (a, w) = all(n);
    assert!(w.is_empty(), "{n} fit: {w:?}");
    let (b, w) = all(more);
    assert!(w.iter().any(|w| w.contains("take too long together")), "{w:?}");
    assert!(max_diff(&a, &b) < 1e-4 && b.finite());
    assert!(all(1).1.is_empty());
}
/// The worst that the checks let through: how long the compiler and a picture of 3840 x 2160 take.
#[test]
fn the_worst_that_is_allowed_is_bounded() {
    let cases = [
        ("reads", "float4 s = 0; for (int i = 0; i < 1000; i++) { s += source.sample(at.uv + float2(float(i) * 0.001, sin(float(i)) * 0.01)) + source.sample(at.uv * float(i)); } return s * 0.001;".to_string()),
        ("nested", "float4 s = 0; for (int i = 0; i < 28; i++) { for (int j = 0; j < 28; j++) { s += source.read(int2(at.position) + int2(i, j)) * noise2(float2(i, j)); } } return s * 0.001;".into()),
        ("work", "float v = at.uv.x; for (int i = 0; i < 1000; i++) { v = fract(sin(v * 12.9898) * 43758.5453) + cos(v) * sqrt(abs(v)) + atan2(v, 0.3) * 0.1; } return float4(v);".into()),
        ("written", format!("float v = at.uv.x; {} return float4(v);", (0..150).map(|i| format!("v = noise3(float3(v, {i}.0, at.uv.y)) + v * 0.5;")).collect::<String>())),
    ];
    let f = frame_rgba(&Pic::flat(64, 36, [0.25, 0.5, 0.75, 1.0]));
    for (id, body) in &cases {
        let t = Instant::now();
        let key = one(&format!("worst-{id}"), body);
        let cost = plug::find(&key).unwrap().package.cost;
        fx::plug::compile(&plug::find(&key).unwrap().package).unwrap();
        let compile = t.elapsed();
        let t = Instant::now();
        let (_, w) = plan_of(&f, vec![effect(&key, json!({}))], (3840, 2160));
        let drawn = t.elapsed();
        println!("{id}: {cost:?}, compiled in {compile:.2?}, drawn in {drawn:.2?}");
        assert!(w.is_empty(), "{id}: {w:?}");
        assert!(compile.as_secs_f64() < 8.0, "{id}: compiled in {compile:.2?}");
        assert!(drawn.as_secs_f64() < 8.0, "{id}: drawn in {drawn:.2?}");
    }
}
