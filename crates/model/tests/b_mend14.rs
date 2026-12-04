//! What no test asked of plug-ins of pictures : what is counted of arrays, locals and functions; what a thread that is bound knows on a Mac that has
//! no plug-in any more; what the compiler writes out.
use pn_model::plug::{self, Package, kernel};
use serde_json::json;
use std::collections::BTreeMap;

fn package(id: &str, kernels: &str) -> Result<Package, Vec<String>> {
    let v = json!({"pounce_plugin": 1, "id": format!("m14.{id}"), "version": "1.0.0", "kind": "effect", "name": {"en": id, "zh": id}});
    Package::parse(&v.to_string(), Some(BTreeMap::from([("kernels.metal".into(), kernels.into())])), String::new())
}
fn shade(b: &str) -> String {
    format!("float4 shade(Pixel at, Params p, Picture source) {{ {b} }}")
}
#[track_caller]
fn cost(text: &str) -> kernel::Cost {
    package("cost", text).unwrap_or_else(|e| panic!("{e:?}\n{text}")).cost
}
/// A place of an array that every pixel takes for itself costs sixteen times what one costs that is the same for all; what it was made of does not matter.
#[test]
fn places_of_ones_own_are_dear() {
    let of = |index: &str| cost(&shade(&format!("float a[256]; int q = int(at.position.x); int same = 3; float s = 0; for (int i = 0; i < 100; i++) {{ s += a[({index}) & 255]; }} return float4(s);"))).work;
    let even = of("i * 7");
    let set = of("i * 7 + int(at.px) + int(at.progress) + int(at.size.x)");
    assert!(set < even + 12_000, "{set} and {even}");
    for own in ["i * 7 + q", "i + int(at.uv.x * 99.0)", "int(s)", "int(source.sample(at.uv).x * 9.0)", "q"] {
        assert!(of(own) > even + 80_000, "{own}: {} and {even}", of(own));
    }
}
/// What a function holds is held while it is called: the arrays of those that it calls lie beside its own, their numbers beside its numbers, also those inside of branches and
/// loops.
#[test]
fn what_is_called_is_held() {
    let quiet = "float g(float x) { return x * 1.1; }\n";
    let arrays = "float g(float x) { float4 q[64]; q[int(x) & 63] = float4(x); return q[int(x * 3.0) & 63].x; }\n";
    let many = format!("float g(float x) {{ {} return {}; }}\n", (0..40).map(|i| format!("float4 w{i} = float4(x, {i}.5, 0.1, 0.2);")).collect::<String>(), (0..40).map(|i| format!("w{i}.x")).collect::<Vec<_>>().join(" + "));
    let around = |g: &str| cost(&format!("{g}{}", shade("float b[16]; int q = int(at.position.x); float s = 0; for (int i = 0; i < 100; i++) { b[(q + i) & 15] = s; s += b[(q * 3 + i) & 15]; } return float4(s + g(s));"))).work;
    let own = |g: &str| cost(&format!("{g}{}", shade("return float4(g(at.uv.x));"))).work;
    let plain = around(quiet);
    // (1,088 bytes instead of 64: a byte is a hundred times as dear, whoever reads it)
    assert!(around(arrays) > plain + own(arrays) + 200_000, "{} {plain} {}", around(arrays), own(arrays));
    let numbers = |g: &str| cost(&format!("{g}{}", shade("float4 v = float4(at.uv, 0.3, 0.7); for (int i = 0; i < 500; i++) { v = v * v + 0.1; } return v + g(v.x);"))).work;
    assert!(numbers(&many) > numbers(quiet) + own(&many) + 20_000, "{} {} {}", numbers(&many), numbers(quiet), own(&many));
    // inside of a branch, of a loop, of braces, as beside them
    let locals: String = (0..60).map(|i| format!("float4 w{i} = v * {i}.5;")).collect();
    let sum = (0..60).map(|i| format!("w{i}")).collect::<Vec<_>>().join(" + ");
    let body = |inner: &str| cost(&shade(&format!("float4 v = float4(at.uv, 0.3, 0.7); float4 s = 0; {} return s;", inner.replace('#', &format!("{locals} s += {sum};"))))).work;
    let beside = body("#");
    for (what, inner) in [("a branch", "if (v.x > 0.5) { # }"), ("the other branch", "if (v.x > 0.5) { s += 1.0; } else { # }"), ("a loop", "for (int i = 0; i < 1; i++) { # }"), ("braces", "{ # }"), ("a branch of a loop", "for (int i = 0; i < 1; i++) { if (v.y > 0.1) { # } }")] {
        assert!(body(inner) * 10 > beside * 9, "{what}: {} and {beside}", body(inner));
    }
    // (they are dear: beyond what lies in registers)
    let few: String = (0..10).map(|i| format!("float4 w{i} = v * {i}.5;")).collect();
    let small = cost(&shade(&format!("float4 v = float4(at.uv, 0.3, 0.7); float4 s = 0; {few} s += {}; return s;", (0..10).map(|i| format!("w{i}")).collect::<Vec<_>>().join(" + ")))).work;
    assert!(beside > small * 20, "{beside} {small}");
}
/// What the compiler writes out to more than its own counts as more (the judge's kernels of 233840f3 are refused, with the number of their parts).
#[test]
fn what_is_written_out_is_counted() {
    let of = |before: &str, one: &str, n: usize, back: &str| package("out", &shade(&format!("{before} {} return {back};", one.repeat(n))));
    let refused = |r: Result<Package, Vec<String>>| assert!(r.as_ref().is_err_and(|e| e[0].contains("parts when every call is written out, at most 20000")), "{:?}", r.map(|p| p.cost));
    let v = "float4 v = float4(at.uv, 0.3, 0.7);";
    refused(of(v, "v.xyz = to_linear(v.xyz); v.xyz = from_linear(v.xyz + 0.1); v = premultiplied(straight(v));", 544, "v"));
    refused(of("float4x4 m = float4x4(at.uv.x);", "m = transpose(m) * determinant(m) + float4x4(at.uv.y);", 400, "m[0]"));
    refused(of("float4x4 m = float4x4(at.uv.x);", "m = m * m + float4x4(at.uv.y); m[int(at.position.x) & 3] = m[1];", 200, "m[0]"));
    refused(of(v, "v.x += noise3(v.xyz); v.y += noise2(v.xy);", 800, "v"));
    refused(of(v, "v = asin(v * 0.1) + acos(v * 0.1);", 400, "v"));
    // one kind at a time
    refused(of("float4x4 m = float4x4(at.uv.x);", "m = m * determinant(m);", 150, "m[0]"));
    refused(of("float4x4 m = float4x4(at.uv.x);", "m = m * m;", 400, "m[0]"));
    refused(of("float4x4 m = float4x4(at.uv.x);", "m = transpose(m);", 500, "m[0]"));
    refused(of(&format!("{v} float4x4 m = float4x4(at.uv.x);"), "v += m[int(v.x * 9.0)];", 150, "v"));
    refused(of(&format!("{v} float4x4 m = float4x4(at.uv.x);"), "m[int(v.x * 9.0)] = v;", 80, "m[0]"));
    // and what others need is taken
    for (n, one) in [(40, "v.xyz = to_linear(v.xyz); v.xyz = from_linear(v.xyz + 0.1);"), (200, "v.x += noise3(v.xyz);"), (500, "v = sin(v) + cos(v.wzyx);"), (100, "v = asin(v * 0.1);")] {
        of(v, one, n, "v").unwrap_or_else(|e| panic!("{n} {one}: {e:?}"));
    }
    of("float3x3 m = float3x3(at.uv.x);", "m = m * m;", 300, "float4(m[0], 1)").unwrap();
    of("float4x4 m = float4x4(at.uv.x);", "m = transpose(m) * determinant(m);", 60, "m[0]").unwrap();
}
/// A thread that is bound knows the plug-ins of its moment, also when there are none on this Mac any more; another one does not.
#[test]
fn what_is_bound_is_known_where_there_is_none() {
    // (no other test of this program makes one known)
    assert!(!plug::any());
    let key = plug::register(package("bound", &shade("return float4(1.0);")).unwrap(), true, String::new()).unwrap().key.clone();
    let then = plug::now();
    plug::forget(&key);
    assert!(!plug::any() && plug::find(&key).is_none() && plug::all().is_empty() && plug::stamp_of(&key) == 0);
    {
        let _bound = then.bind();
        assert!(plug::any() && plug::find(&key).is_some_and(|p| p.runs()) && plug::all().len() == 1 && plug::stamp_of(&key) != 0 && plug::named("plug:m14.bound").as_deref() == Some(&*key));
        std::thread::scope(|s| s.spawn(|| assert!(!plug::any() && plug::find(&key).is_none())).join().unwrap());
    }
    assert!(!plug::any() && plug::find(&key).is_none());
}
