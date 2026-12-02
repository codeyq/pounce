//! The language of custom nodes: what it takes, what it refuses and how that is called.
use pn_model::ParamType;
use pn_model::pixel_code::*;

fn env<'a>(params: &'a [[f64; 4]], read: &'a dyn Fn(usize, f64, f64) -> [f64; 4]) -> Env<'a> {
    Env { x: 0.25, y: 0.5, size: [1920.0, 1080.0], time: 2.0, frame: 50.0, luma: [0.2126, 0.7152, 0.0722], params, read }
}
fn value(code: &str) -> [f64; 4] {
    let p = parse(code).unwrap_or_else(|e| panic!("{code}: {e}"));
    p.eval(&env(&[], &|i, x, y| [[0.2, 0.4, 0.8, 1.0], [x, y, 0.0, 0.5], [0.0; 4]][i]))
}
#[test]
fn programs_are_what_they_say() {
    let rgb = |c: &str| value(c)[0];
    for (code, want) in [
        ("1 + 2 * 3", 7.0),
        ("-2 ^ 2", -4.0),
        ("2 ^ 3 ^ 2", 512.0),
        ("(1 + 2) * 3", 9.0),
        ("7 % 4 - 10 / 4", 0.5),
        ("1 < 2 && !(3 == 4) ? 5 : 6", 5.0),
        ("x * width", 480.0),
        ("px + py", 480.0 + 540.0),
        ("frame / time", 25.0),
        ("a.b", 0.8),
        ("a.rgb.z", 0.8),
        ("luma(a)", 0.2126 * 0.2 + 0.7152 * 0.4 + 0.0722 * 0.8),
        ("dot(vec3(1, 2, 3), vec3(4, 5, 6))", 32.0),
        ("length(vec2(3, 4))", 5.0),
        ("mix(1, 3, 0.25)", 1.5),
        ("smoothstep(0, 1, 0.5)", 0.5),
        ("clamp(5, 0, 2)", 2.0),
        ("round(-0.5)", 0.0),
        ("pow(-2, 3)", -8.0),
        ("pow(-2, 0.5)", 0.0),
        ("1 / 0", 0.0),
        ("sqrt(-1)", 0.0),
        ("at(b, 0.75, 0.1).r", 0.75),
        ("near(b, 192, 0).r", 0.35),
        ("let s = 0; for i in 1..4 { s += i * i; } out = s;", 30.0),
        ("let s = 0; if x > 0.5 { s = 1; } else if y > 0.4 { s = 2; } else { s = 3; } out = s;", 2.0),
        ("fn twice(v) = v + v; fn four(v) = twice(twice(v)); out = four(a.g);", 1.6),
        ("// a word\nout = vec4(a.gg, 0, 1);", 0.4),
    ] {
        let got = rgb(code);
        assert!((got - want).abs() < 1e-12, "{code}: {got}, not {want}")
    }
    // a colour without alpha is as opaque as the first picture
    assert_eq!(value("vec3(1, 2, 3)"), [1.0, 2.0, 3.0, 1.0]);
    assert_eq!(value("0.5"), [0.5, 0.5, 0.5, 1.0]);
    assert_eq!(value("vec4(1, 2, 3, 0.25)"), [1.0, 2.0, 3.0, 0.25]);
}
#[test]
fn what_is_wrong_has_a_kind_and_a_place() {
    use Fault::*;
    for (code, kind, line, column) in [
        ("", Syntax, 1, 1),
        ("1 +", Syntax, 1, 4),
        ("out = 1", Syntax, 1, 8),
        ("let v = 1;", Syntax, 1, 11),
        ("out = 1; }", Syntax, 1, 10),
        ("out = 1 $ 2;", Syntax, 1, 9),
        ("a\n  * zz", Name, 2, 5),
        ("foo(1)", Name, 1, 1),
        ("let a = 1; out = a;", Name, 1, 5),
        ("s = 1; out = 1;", Name, 1, 1),
        ("for i in 0..3 { i = 2; } out = 1;", Name, 1, 17),
        ("fn f(v) = f(v); out = f(1);", Name, 1, 11),
        ("a.q", Name, 1, 3),
        ("vec2(1, 2).z", Type, 1, 12),
        ("vec2(1, 2) + vec3(1, 2, 3)", Type, 1, 1),
        ("vec2(1, 2) < 3", Type, 1, 1),
        ("vec2(1, 2)", Type, 1, 1),
        ("let v = vec2(1, 2); v = vec3(1, 2, 3); out = 1;", Type, 1, 21),
        ("sin(1, 2)", Arguments, 1, 1),
        ("vec3(1, 2)", Type, 1, 1),
        ("noise(1)", Arguments, 1, 1),
        ("for i in 0..1000 { out = 1; }", Limit, 1, 10),
        ("for i in 0..255 { for j in 0..255 { out = near(a, i, j); } }", Limit, 1, 1),
        ("param g = 5 in 0..4; out = g;", Type, 1, 16),
        ("param g = 1; param g = 2; out = g;", Name, 1, 20),
        ("node \"\"; out = 1;", Syntax, 1, 6),
    ] {
        match parse(code) {
            Ok(_) => panic!("'{code}' is taken"),
            Err(e) => assert_eq!((e.kind, e.line, e.column), (kind, line, column), "'{code}': {e}"),
        }
    }
    let deep = format!("{}1{}", "(".repeat(200), ")".repeat(200));
    assert_eq!(parse(&deep).unwrap_err().kind, Limit);
    let long = "x".repeat(MAX_TEXT + 1);
    assert_eq!(parse(&long).unwrap_err().kind, Limit);
    // formulas of formulas cannot become more than the limit
    let mut f = String::from("fn f0(v) = v + v;");
    for i in 1..30 {
        f += &format!("fn f{i}(v) = f{}(v) + f{}(v);", i - 1, i - 1)
    }
    f += "out = f29(1);";
    assert_eq!(parse(&f).unwrap_err().kind, Limit);
}
/// No text of a program reaches the compiler: whatever it says, the kernel holds our words and numbers only.
#[test]
fn nothing_of_the_text_is_in_the_kernel() {
    let words = "float float2 float3 float4 int for if else out w u at size time frame luma xy xyz x y z r p0 p1 p2 t0 t1 t2 length distance dot abs cx_sin cx_cos cx_tan cx_asin cx_acos cx_atan cx_atan2 cx_exp cx_log cx_log2 cx_sqrt cx_abs cx_sign cx_floor cx_ceil cx_round cx_fract cx_min cx_max cx_mod cx_pow cx_clamp cx_mix cx_step cx_smoothstep cx_div cx_normalize cx_noise cx_rand cx_straight cx_at void";
    let ours: Vec<&str> = words.split(' ').collect();
    for code in [
        "node \"kernel void evil\"; param system = 1 in 0..4 \"asm\"; fn device(thread_) = thread_ * 2; let discard_fragment = system; for constant_ in -2..2 { discard_fragment += device(constant_); } out = vec4(near(a, 1, 2).rgb * discard_fragment, a.a);",
        "mix(a, b, noise(px * 0.01, py * 0.01, time)) + at(c, x, y)",
        "let q = sin(x) ^ 2; if q > 0.5 || x < 0.1 { out = normalize(vec3(q, 1, 2)); } else { out = straight(a).rgb * rand(px, py, frame); }",
    ] {
        let p = parse(code).unwrap();
        let k = p.msl();
        for w in k.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').filter(|w| w.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')) {
            let local = w.len() > 1 && "vi".contains(&w[..1]) && w[1..].chars().all(|c| c.is_ascii_digit());
            let part = w.len() <= 4 && w.chars().all(|c| "xyzw".contains(c));
            assert!(local || part || ours.contains(&w), "'{w}' of {k}")
        }
    }
}
#[test]
fn a_program_declares_the_values_of_its_node() {
    let code = "node \"Glow\"; param gain = 1.5 in 0..4 \"Gain\"; param tint = #ff8000; param at_ = (0.25, 0.5) \"Place\"; param flip = true; out = a * gain;";
    let p = parse(code).unwrap();
    assert_eq!(p.name, "Glow");
    let s = schema(code);
    let of = |id: &str| s.def(id).unwrap_or_else(|| panic!("{id}"));
    assert_eq!(s.defs.len(), 5);
    assert_eq!((of("gain").ty, of("gain").en, of("gain").min, of("gain").max, of("gain").def[0]), (ParamType::Float, "Gain", 0.0, 4.0, 1.5));
    assert_eq!((of("tint").ty, of("tint").def), (ParamType::Color, [1.0, 128.0 / 255.0, 0.0, 1.0]));
    assert_eq!((of("at_").ty, of("at_").def[..2].to_vec()), (ParamType::Vec2, vec![0.25, 0.5]));
    assert_eq!((of("flip").ty, of("flip").def[0]), (ParamType::Bool, 1.0));
    assert!(std::ptr::eq(s, schema(code)), "one schema for one set of declarations");
    // a damaged program has its code alone
    assert_eq!(schema("param gain = ;").defs.len(), 1);
    // how far it looks around itself
    assert_eq!(parse("near(a, 3, -4)").unwrap().reach, Some(4.0));
    assert_eq!(parse("let s = vec4(0, 0, 0, 0); for i in -5..5 { s += near(a, i * 2, 0); } out = s;").unwrap().reach, Some(10.0));
    assert_eq!(parse("near(a, px, 0)").unwrap().reach, None);
    assert_eq!(parse("at(a, 0.5, 0.5)").unwrap().reach, None);
    assert_eq!(parse("a").unwrap().reach, Some(0.0));
}
