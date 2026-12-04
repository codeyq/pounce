//! The kernels of plug-ins: what the language takes, what it refuses and in which words, how the work of a pixel is limited, and that nothing of the text of a
//! plug-in reaches the compiler.
use pn_model::plug::kernel::*;
use pn_model::plug::{Package, parts, version};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

fn fields() -> Vec<Field> {
    let f = |n: &str, ty, range| Field { name: n.into(), ty, range };
    vec![f("radius", FLOAT, [0.0, 100.0]), f("count", INT, [0.0, 2000.0]), f("color", Ty::V(Float, 4), [-1e6, 1e6]), f("on", BOOL, [0.0, 1.0]), f("at", Ty::V(Float, 2), [0.0, 1.0])]
}
fn read(text: &str) -> Result<Program, Problem> {
    parse(text, &fields())
}
/// A pass with this body.
fn pass(body: &str) -> Result<Program, Problem> {
    read(&format!("float4 shade(Pixel at, Params p, Picture source) {{\n{body}\n}}"))
}
#[track_caller]
fn sound(body: &str) -> Program {
    pass(body).unwrap_or_else(|e| panic!("{e}\n{body}"))
}
#[track_caller]
fn refused(body: &str, kind: Fault, words: &str) {
    match pass(body) {
        Ok(_) => panic!("was taken: {body}"),
        Err(e) => assert!(e.kind == kind && e.message.contains(words), "{body}\n{e} ({:?}), wanted {kind:?} '{words}'", e.kind),
    }
}
#[track_caller]
fn refused_file(text: &str, kind: Fault, words: &str) {
    match read(text) {
        Ok(_) => panic!("was taken: {text}"),
        Err(e) => assert!(e.kind == kind && e.message.contains(words), "{text}\n{e} ({:?}), wanted {kind:?} '{words}'", e.kind),
    }
}
#[test]
fn what_metal_has_is_read_as_metal_has_it() {
    for b in [
        "return float4(1.0, 0.5f, .25, 1e0);",
        "float a = 1; a += 2; a++; ++a; a--; return float4(a);",
        "float3 c = source.sample(at.uv).rgb; c.gb = c.bg; c[1] = 0.5; return float4(c, 1);",
        "half3 c = half3(1); return float4(c, 1.0h);",
        "int2 q = int2(at.position); return source.read(q) + source.read(uint2(q));",
        "float4 v[3] = {float4(1), float4(0.5)}; v[2].xy = float2(1, 2); int i = 1; return v[i] + v[2];",
        "const int r = clamp(int(p.radius * at.px), 0, 32); float s = 0; for (int i = -r; i <= r; i += 2) { if (i == 3) continue; if (i > 7) break; s += float(i); } return float4(s);",
        "for (int i = 8; i > 0; --i) { for (int j = 0; j < i; j++) { if (j > 3) { return float4(0); } } } return float4(1);",
        "for (int i = 0; i < min(p.count, 16); i++) {} return float4(0);",
        "float3x3 m = float3x3(1.0); float3 v = m * float3(1, 2, 3) * m; m[0] = v; m[1][2] = 3; m = transpose(m) * 2.0 + m; return float4(v, determinant(m));",
        "bool3 b = float3(0.5) < p.color.rgb; bool q = any(b) && !all(b) || p.on; return q ? float4(1) : 0.0;",
        "uint h = 0x1F2u; h ^= h >> 3; h = h * 7u % 13u; h <<= 2; return float4(float(h & 255u) / 255.0);",
        "float3 c = select(float3(0), p.color.rgb, at.uv.x > 0.5); return float4(mix(c, 1.0, 0.5), 1);",
        "auto x = at.uv * 2.0; constexpr float k = M_PI_F; return float4(x, k, 1);",
        "{ float a = 1; } float a = 2; return float4(a, float(source.width()), float(source.get_height()), at.seed + at.progress + at.frame + at.time);",
        "return clamp(source.sample_mirror(at.uv) + source.sample_repeat(at.uv) - source.sample_zero(at.uv), 0.0, 1.0);",
        "if (at.uv.x < 0.5) return float4(0); else return float4(1);",
        "return float4(to_linear(straight(source.sample(at.uv)).rgb) * white() + grey(), noise2(at.uv) + noise3(float3(at.uv, 1)) + random2(at.uv) + luma(p.color.rgb));",
        "float a = (float)3 / 2, b = -a, c = +b; return float4(a, b, c, ~3);",
        "float2 step = 0.5; float length = 2; return float4(step * length, step(0.5, at.uv));",
    ] {
        sound(b);
    }
    read(
        "#include <metal_stdlib>\n#include <pounce>\nusing namespace metal;\n/* a\n b */\nconstant float W[3] = {1.0, 2.0 * 0.5, -M_PI_F}; constant float3x3 M = float3x3(1); constant int2 Q = int2(1, 2);\n\
         static inline void both(thread float &a, thread float2 &b, float k) { a += k; b *= k; return; }\n\
         inline float four(Picture t, Pixel at, constant Params &p) { return t.sample(at.uv).x * W[1] * p.radius + float(Q.x) + M[0][0]; }\n\
         float4 shade(Pixel at, constant Params &p, Picture a, Picture b) { float x = 1; float2 y = 2; both(x, y, 3); return float4(four(a, at, p) + x, four(b, at, p), y); }",
    )
    .unwrap_or_else(|e| panic!("{e}"));
}
#[test]
fn what_reaches_memory_is_not_of_the_language() {
    for (b, w) in [
        ("float a = 1; float *q = &a; return float4(*q);", "pointers"),
        ("float a = 1; return float4(*(&a));", "pointers"),
        ("float a = 1; float &b = a; return float4(b);", "references"),
        ("float a[4]; return float4(a[0], *a, 0, 0);", "pointers"),
        ("float a[4]; float b = a; return float4(b);", "array"),
        ("float a[4]; return float4(1[a]);", "parts"),
        ("device float* x; return float4(0);", "cannot stand here"),
        ("return as_type<float4>(uint4(1));", "as_type"),
        ("return float4(reinterpret_cast<float>(1));", "reinterpret_cast"),
        ("goto x; return float4(0);", "goto"),
        ("return source.gather(sampler(), at.uv);", "gather"),
        ("source.write(float4(0), uint2(0)); return float4(0);", "a kernel reads it"),
        ("asm(1); return float4(0);", "cannot stand here"),
        ("return metal::sin(float4(0));", "metal"),
        ("threadgroup_barrier(mem_flags::mem_none); return float4(0);", "nobody takes"),
        ("discard_fragment(); return float4(0);", "nobody takes"),
    ] {
        match pass(b) {
            Ok(_) => panic!("was taken: {b}"),
            Err(e) => assert!(e.message.contains(w), "{b}: {e}"),
        }
    }
    for (t, w) in [
        ("kernel void x(texture2d<float> a [[texture(0)]]) {}", "kernel"),
        ("#define X 1\nfloat4 shade() { return float4(X); }", "preprocessor"),
        ("#include \"/etc/passwd\"\nfloat4 shade() { return float4(0); }", "preprocessor"),
        ("#pragma once\nfloat4 shade() { return float4(0); }", "preprocessor"),
        ("struct A { float x; }; float4 shade() { return float4(0); }", "struct"),
        ("device float* g;", "device"),
        ("template <typename T> T a(T x) { return x; }", "template"),
        ("float4 shade(device float* x) { return float4(0); }", "memory"),
        ("float4 shade(float x[4]) { return float4(0); }", "array"),
        ("float4 shade(uint2 g [[thread_position_in_grid]]) { return float4(0); }", "attributes"),
        ("float4 shade(texture2d<float> t) { return float4(0); }", "Picture"),
        ("extern float4 shade();", "extern"),
    ] {
        let e = read(t).expect_err(t);
        assert!(e.message.contains(w), "{t}: {e}");
    }
}
#[test]
fn nothing_goes_round_without_end() {
    refused("while (true) {} return float4(0);", Fault::Syntax, "end that is known");
    refused("do {} while (true); return float4(0);", Fault::Syntax, "end that is known");
    refused("for (;;) {} return float4(0);", Fault::Syntax, "a loop is written");
    refused("for (int i = 0; i < 10; i += 0) {} return float4(0);", Fault::Syntax, "a step of a loop");
    refused("for (int i = 0; i < 10; i--) {} return float4(0);", Fault::Limit, "away from its end");
    refused("for (int i = 0; i < 10; i++) { i = 0; } return float4(0);", Fault::Type, "counts with");
    refused("int n = 3; for (int i = 0; i < n; i++) { n = n + 1; } return float4(0);", Fault::Limit, "not known");
    refused("for (int i = 0; i < int(p.radius * 1000.0); i++) {} return float4(0);", Fault::Limit, "at most 1024");
    refused("for (int i = 0; i < p.count; i++) {} return float4(0);", Fault::Limit, "up to 2000 steps");
    refused("for (int i = 0; i < int(source.sample(at.uv).x); i++) {} return float4(0);", Fault::Limit, "not known");
    refused("for (int i = 0; i < 2147483647; i += 65536) {} return float4(0);", Fault::Limit, "too far");
    refused("for (int i = 0; i < 1000; i++) { for (int j = 0; j < 1000; j++) {} } return float4(0);", Fault::Limit, "operations");
    refused("float4 s = 0; for (int i = 0; i < 50; i++) { for (int j = 0; j < 50; j++) { s += source.read(int2(i, j)); } } return s;", Fault::Limit, "readings");
    // a function that calls itself, or one behind it, is not known there
    refused_file("float sin(float x) { return x; } float4 shade() { return float4(0); }", Fault::Name, "word of the language");
    refused_file("float a(float x) { return a(x); } float4 shade() { return float4(0); }", Fault::Name, "'a'");
    refused_file("float a(float x) { return b(x); } float b(float x) { return a(x); } float4 shade() { return float4(0); }", Fault::Name, "'b'");
    // calls of calls are counted as they are written out
    let many: String = (1..24).map(|i| format!("float f{i}(float x) {{ return f{}(x) + f{}(x + 1.0); }}\n", i - 1, i - 1)).collect();
    refused_file(&format!("float f0(float x) {{ return x; }}\n{many}float4 shade() {{ return float4(0); }}"), Fault::Limit, "are possible");
}
#[test]
fn every_way_through_a_function_gives_a_value() {
    refused("if (p.on) { return float4(0); }", Fault::Type, "ends with return");
    refused("for (int i = 0; i < 3; i++) { return float4(0); }", Fault::Type, "ends with return");
    refused("return;", Fault::Type, "wanted behind return");
    refused("return float3(0);", Fault::Type, "float4 is wanted");
    refused("break; return float4(0);", Fault::Syntax, "stands in a loop");
}
#[test]
fn what_is_wrong_is_told_by_kind_and_place() {
    for (b, k, w) in [
        ("return float4(x);", Fault::Name, "no 'x'"),
        ("return float4(p.missing);", Fault::Name, "radius, count, color, on, at"),
        ("return float4(at.nowhere);", Fault::Name, "uv, position"),
        ("return sine(p.color);", Fault::Name, "Similar: sin"),
        ("return float4(p.color.q);", Fault::Name, "no part 'q'"),
        ("return float4(at.uv.z);", Fault::Name, "no part 'z'"),
        ("float3 a = at.uv; return float4(0);", Fault::Type, "a float3 is wanted here, this is a float2"),
        ("return p.color + at.uv;", Fault::Type, "do not fit"),
        ("return float4(1, 2, 3);", Fault::Arguments, "is not made of"),
        ("return float4(dot(at.uv, p.color.rgb));", Fault::Type, "do not fit"),
        ("return float4(sin());", Fault::Arguments, "takes 1"),
        ("return float4(5.0 % 2.0);", Fault::Type, "fmod"),
        ("return float4(1.0 & 2);", Fault::Type, "whole numbers"),
        ("const float a = 1; a = 2; return float4(a);", Fault::Type, "const"),
        ("p.radius = 2; return float4(0);", Fault::Type, "a kernel reads it"),
        ("float a = 1; float a = 2; float M_PI_F = 3; return float4(a);", Fault::Name, "word of the language"),
        ("float3 c = 0; c.xx = 1.0; return float4(0);", Fault::Type, "set once"),
        ("if (at.uv) {} return float4(0);", Fault::Type, "yes or no"),
        ("return float4(0)", Fault::Syntax, "';' is missing"),
        ("return float4(99999999999);", Fault::Syntax, "too large"),
        ("return float4(1e99);", Fault::Syntax, "too large"),
        ("return §;", Fault::Syntax, "not of the language"),
        ("float a[0]; return float4(0);", Fault::Limit, "1 to 256"),
        ("float a[300]; return float4(0);", Fault::Limit, "1 to 256"),
    ] {
        refused(b, k, w);
    }
    let e = pass("float a = 1;\n   return float4(b);").unwrap_err();
    assert_eq!((e.line, e.column), (3, 18), "{e}");
    // a comment does not move what stands behind it
    let e = pass("/* a\n\n b */ float a = 1; return float4(b);").unwrap_err();
    assert_eq!((e.line, e.column), (4, 34), "{e}");
}
#[test]
fn deep_and_long_texts_are_read_at_once_or_refused() {
    let quick = |text: String| {
        let t = Instant::now();
        let r = std::thread::Builder::new().stack_size(2 << 20).spawn(move || read(&text).map(|p| p.msl(&[0]).len())).unwrap().join().unwrap();
        assert!(t.elapsed() < Duration::from_secs(2), "took {:?}", t.elapsed());
        r
    };
    let body = |x: String| format!("float4 shade(Pixel at, Params p, Picture source) {{ {x} }}");
    quick(body(format!("return float4(at.uv.x{});", " + 1.0".repeat(250)))).unwrap();
    assert!(quick(body(format!("return float4(at.uv.x{});", " + 1.0".repeat(5000)))).is_err());
    assert!(quick(body(format!("return float4({}1.0{});", "(".repeat(5000), ")".repeat(5000)))).is_err());
    assert!(quick(body(format!("return float4({}1.0);", "-".repeat(5000)))).is_err());
    assert!(quick(body(format!("{} return float4(0); {}", "{".repeat(5000), "}".repeat(5000)))).is_err());
    assert!(quick(body(format!("{} return float4(0);", "if (p.on) ".repeat(5000)))).is_err());
    assert!(quick(body(format!("return {}float4(0);", "p.on ? float4(1) : ".repeat(5000)))).is_err());
    assert!(quick(body(format!("return float4({}1.0{});", "sin(".repeat(5000), ")".repeat(5000)))).is_err());
    assert!(quick(body(format!("return p.color{};", ".rgba".repeat(5000)))).is_err());
    assert!(quick(body(format!("return float4({}0{});", "int4(0)[".repeat(5000), "]".repeat(5000)))).is_err());
    assert!(quick("x".repeat(MAX_TEXT + 1)).is_err());
    assert!(quick(body("float a = 1;".repeat(600).replace("float a", "float b") + "return float4(0);")).is_err());
}
/// Whatever the text is made of, it is read or refused: never a panic, never long.
#[test]
fn any_text_is_read_or_refused() {
    const WORDS: &[&str] = &[
        "float4", "float", "int", "bool3", "float3x3", "(", ")", "{", "}", "[", "]", ";", ",", ".", "x", "y", "rgb", "at", "uv", "p", "radius", "source", "sample", "return", "if", "else", "for", "i", "=", "+=", "++", "-", "*", "/", "%", "<", ">", "?", ":", "&&", "!",
        "1", "0.5", "2u", "0x7fffffff", "const", "constant", "thread", "&", "shade", "Pixel", "Params", "Picture", "sin", "clamp", "select", "mix", "/*", "*/", "//", "\n", "#include <metal_stdlib>\n", "auto", "void", "break", "continue", "float4 shade(Pixel at, Params p, Picture source) {", "return float4(0); }", "int i = 0; i < 4; i++",
    ];
    let mut s = 0x1234_5678u64;
    let mut next = |n: usize| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s % n as u64) as usize
    };
    let t = Instant::now();
    let (mut sound, mut n) = (0, 0);
    while t.elapsed() < Duration::from_secs(4) {
        let long = 1 + next(60);
        let text: String = (0..long).map(|_| format!("{} ", WORDS[next(WORDS.len())])).collect();
        let text = if next(2) == 0 { text } else { format!("float4 shade(Pixel at, Params p, Picture source) {{ {text} return float4(0); }}") };
        if let Ok(p) = read(&text) {
            sound += 1;
            std::hint::black_box(p.msl(&[0]));
        }
        n += 1;
    }
    assert!(n > 1000 && sound > 5, "{sound} of {n}");
}
#[test]
fn nothing_of_the_text_reaches_the_compiler() {
    let p = read("constant float SECRETNAME = 7.25; float helperword(float innocentname) { return innocentname * SECRETNAME; } float4 shade(Pixel pixelword, Params wordp, Picture pictureword) { float localword = helperword(3.0); return pictureword.sample(pixelword.uv) * localword; }").unwrap();
    let m = p.msl(&[1]);
    for w in ["SECRETNAME", "helperword", "innocentname", "pixelword", "pictureword", "localword", "wordp"] {
        assert!(!m.contains(w), "{w} in\n{m}");
    }
    // an index is kept inside of what it counts, numbers of 32 bits go round, floats become ints without harm, what is not set is nothing
    let p = sound("int i = int(at.uv.x * 1e9); float4 v[3]; float a; i = i * i / i % 3; return v[i] * a + p.color[i];");
    let m = p.msl(&[0]);
    for w in ["pk_at(v3, 3)", "pk_int(", "pk_div(pk_mul(v3, v3), v3)", "pk_mod(", "float v5 = float(0.0f)", "float4 v4[3] = {}", "[pk_at(v3, 4)]"] {
        assert!(m.contains(w), "{w} is not in\n{m}");
    }
    // and a loop ends by a count of its own
    let m = sound("for (int i = 0; i < 9; i++) {} return float4(0);").msl(&[0]);
    assert!(m.contains("n3 < 9 &&"), "{m}");
}
fn folder(manifest: &str, kernels: &str) -> Result<Package, Vec<String>> {
    Package::parse(manifest, Some(BTreeMap::from([("kernels.metal".to_string(), kernels.to_string())])), String::new())
}
const SHADE: &str = "float4 shade(Pixel at, Params p, Picture source) { return source.sample(at.uv) * p.a; }";
fn manifest(change: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut v = serde_json::json!({"pounce_plugin": 1, "id": "test.one", "version": "1.0.0", "kind": "effect", "name": {"en": "One", "zh": "一"},
        "params": [{"id": "a", "name": {"en": "A", "zh": "甲"}, "type": "float", "default": 0.5, "min": 0, "max": 1}]});
    change(&mut v);
    v.to_string()
}
#[test]
fn malformed_packages_are_refused_in_words() {
    let p = folder(&manifest(|_| {}), SHADE).unwrap();
    assert_eq!((p.manifest.key().as_str(), p.works.len(), p.pixelwise), ("plug:test.one@1", 1, true));
    let mut bad = |words: &str, f: &dyn Fn(&mut serde_json::Value)| {
        let e = folder(&manifest(f), SHADE).expect_err(words).join("\n");
        assert!(e.contains(words), "wanted '{words}': {e}");
    };
    bad("(the format)", &|v| v["pounce_plugin"] = 2.into());
    bad("id:", &|v| v["id"] = "Test One".into());
    bad("id:", &|v| v["id"] = "../x".into());
    bad("version:", &|v| v["version"] = "1.0".into());
    bad("version:", &|v| v["version"] = "01.0.0".into());
    bad("missing field `name`", &|v| drop(v.as_object_mut().unwrap().remove("name")));
    bad("English and Chinese", &|v| v["name"]["zh"] = "".into());
    bad("unknown field", &|v| v["surprise"] = 1.into());
    bad("unknown variant", &|v| v["kind"] = "filter".into());
    bad("category:", &|v| v["category"] = "dissolve".into());
    bad("no type 'str'", &|v| v["params"][0]["type"] = "str".into());
    bad("min and max", &|v| drop(v["params"][0].as_object_mut().unwrap().remove("max")));
    bad("min is below max", &|v| v["params"][0]["min"] = 2.into());
    bad("outside of its limits", &|v| v["params"][0]["default"] = 2.into());
    bad("its default is none", &|v| v["params"][0]["default"] = "x".into());
    bad("slider lies", &|v| v["params"][0]["slider"] = serde_json::json!([-1, 2]));
    bad("no unit", &|v| v["params"][0]["unit"] = "furlong".into());
    bad("an id has", &|v| v["params"][0]["id"] = "A b".into());
    bad("every effect has", &|v| v["params"][0]["id"] = "mix".into());
    bad("there are two", &|v| { let p = v["params"][0].clone(); v["params"].as_array_mut().unwrap().push(p) });
    bad("no group", &|v| v["params"][0]["group"] = "x".into());
    bad("has choices", &|v| v["params"][0] = serde_json::json!({"id": "a", "name": {"en": "A", "zh": "甲"}, "type": "choice"}));
    bad("no file", &|v| v["kernels"] = serde_json::json!(["other.metal"]));
    bad("no file of the plug-in", &|v| v["kernels"] = serde_json::json!(["../../x.metal"]));
    bad("no function 'other'", &|v| v["passes"] = serde_json::json!([{"kernel": "other", "inputs": ["source"]}]));
    bad("no picture 'to'", &|v| v["passes"] = serde_json::json!([{"kernel": "shade", "inputs": ["to"]}]));
    bad("takes 1 pictures", &|v| v["passes"] = serde_json::json!([{"kernel": "shade", "inputs": []}]));
    bad("size of the frame", &|v| v["passes"] = serde_json::json!([{"kernel": "shade", "inputs": ["source"], "scale": 0.5}]));
    bad("a picture 'shade' already", &|v| v["passes"] = serde_json::json!([{"kernel": "shade", "inputs": ["source"]}, {"kernel": "shade", "inputs": ["source"]}]));
    let e = folder("{", SHADE).unwrap_err().join("\n");
    assert!(e.starts_with("plugin.json:"), "{e}");
    // what is wrong in the kernels is told by file, line and kind
    let e = folder(&manifest(|_| {}), "float4 shade(Pixel at, Params p, Picture source) {\n  return source.sample(at.uv) * p.b;\n}").unwrap_err().join("\n");
    assert!(e.starts_with("kernels.metal: name error at line 2, column 35"), "{e}");
    let two = BTreeMap::from([("a.metal".to_string(), "float one() { return 1.0; }\n".to_string()), ("b.metal".to_string(), "float4 shade(Pixel at, Params p, Picture source) {\n return float4(one() + two()); }".to_string())]);
    let e = Package::parse(&manifest(|v| v["kernels"] = serde_json::json!(["a.metal", "b.metal"])), Some(two), String::new()).unwrap_err().join("\n");
    assert!(e.starts_with("b.metal: name error at line 2"), "{e}");
    // the work of all passes together
    let heavy = "float4 shade(Pixel at, Params p, Picture source) { float4 s = 0; for (int i = 0; i < 1000; i++) { s += source.read(int2(i, 0)); } return s; }\n\
                 float4 again(Pixel at, Params p, Picture source) { float4 s = 0; for (int i = 0; i < 1000; i++) { s += source.read(int2(i, 0)); } return s; }\n\
                 float4 last(Pixel at, Params p, Picture source) { float4 s = 0; for (int i = 0; i < 1000; i++) { s += source.read(int2(i, 0)); } return s; }";
    let passes = |v: &mut serde_json::Value| v["passes"] = serde_json::json!([{"kernel": "shade", "inputs": ["source"]}, {"kernel": "again", "inputs": ["shade"]}, {"kernel": "last", "inputs": ["again"]}]);
    let e = folder(&manifest(passes), heavy).unwrap_err().join("\n");
    assert!(e.contains("the passes together take"), "{e}");
}
#[test]
fn a_shader_is_one_file() {
    let p = Package::parse_file("My Look.metal", "float4 shade(Pixel at, Params p, Picture source) { return source.sample(at.uv).bgra; }").unwrap();
    assert_eq!((p.manifest.id.as_str(), p.manifest.version.as_str(), p.manifest.name.en.as_str()), ("shader.my-look", "1.0.0", "My Look"));
    let p = Package::parse_file("x.metal", "/*{\"id\": \"my.grey\", \"version\": \"2.1.0\", \"name\": {\"en\": \"Grey\", \"zh\": \"灰\"}, \"params\": [{\"id\": \"k\", \"name\": {\"en\": \"K\", \"zh\": \"量\"}, \"type\": \"float\", \"min\": 0, \"max\": 1}]}*/\nfloat4 shade(Pixel at, Params p, Picture source) { float4 c = source.sample(at.uv); return float4(mix(c.rgb, luma(c.rgb), p.k), c.a); }").unwrap();
    assert_eq!((p.manifest.key().as_str(), p.manifest.params.len(), p.pixelwise), ("plug:my.grey@2", 1, true));
    let e = Package::parse_file("x.metal", "/*{\"id\": 3}*/\nfloat4 shade() { return 1; }").unwrap_err().join("\n");
    assert!(e.starts_with("x.metal:"), "{e}");
    let e = Package::parse_file("x.metal", "float4 shade(Pixel at, Params p, Picture source) { return nope; }").unwrap_err().join("\n");
    assert!(e.starts_with("x.metal: name error at line 1"), "{e}");
}
#[test]
fn versions_of_one_number_stay_what_projects_use() {
    let of = |f: &dyn Fn(&mut serde_json::Value)| folder(&manifest(|v| f(v)), "float4 shade(Pixel at, Params p, Picture source) { return source.sample(at.uv); }").unwrap();
    let old = of(&|_| {});
    let more = of(&|v| { v["version"] = "1.1.0".into(); v["params"].as_array_mut().unwrap().push(serde_json::json!({"id": "b", "name": {"en": "B", "zh": "乙"}, "type": "bool"})) });
    assert!(more.breaks(&old.manifest).is_empty());
    assert!(old.breaks(&more.manifest)[0].contains("'b' is gone"));
    let int = of(&|v| { v["params"][0]["type"] = "int".into(); v["params"][0]["default"] = 1.into() });
    assert!(int.breaks(&old.manifest)[0].contains("was a float"));
    let c = |l: &[&str]| { let l: Vec<_> = l.iter().map(|i| serde_json::json!({"id": i, "name": {"en": "X", "zh": "项"}})).collect(); of(&|v| v["params"][0] = serde_json::json!({"id": "a", "name": {"en": "A", "zh": "甲"}, "type": "choice", "choices": l})) };
    assert!(c(&["x", "y", "z"]).breaks(&c(&["x", "y"]).manifest).is_empty());
    assert!(!c(&["y", "x"]).breaks(&c(&["x", "y"]).manifest).is_empty() && !c(&["x"]).breaks(&c(&["x", "y"]).manifest).is_empty());
    assert_eq!((version("1.2.3"), version("1.2"), version("1.2.x"), version("70000.0.0")), (Some([1, 2, 3]), None, None, None));
    assert_eq!((parts("plug:a.b@3"), parts("plug:a.b"), parts("blur"), parts("plug:a.b@x")), (Some(("a.b", Some(3))), Some(("a.b", None)), None, None));
}
#[test]
fn what_is_made_of_its_own_place_alone_is_known() {
    let of = |b: &str| folder(&manifest(|_| {}), &format!("float4 shade(Pixel at, Params p, Picture source) {{ {b} }}")).unwrap().pixelwise;
    assert!(of("return source.sample(at.uv) * at.time;"));
    assert!(!of("return source.sample(at.uv + 0.1);") && !of("return source.sample(at.uv) * at.uv.x;") && !of("return source.read(int2(0));") && !of("float2 q = at.uv; return source.sample(q);"));
}
