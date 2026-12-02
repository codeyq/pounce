//! A custom program of a person is read, counted and written in no time, whatever is joined in it; what is nested deeper than the compiler of Metal takes is refused in words.
use pn_model::pixel_code as code;
use std::time::{Duration, Instant};

fn read(text: &str) -> (Result<code::Program, code::Problem>, Duration) {
    let t = Instant::now();
    let r = code::parse(text);
    if let Ok(p) = &r {
        // (the kernel is written as well)
        std::hint::black_box(p.msl());
    }
    (r, t.elapsed())
}
fn quick(what: &str, text: &str) {
    // in a thread whose stack is what worker threads have
    let text = text.to_string();
    let (r, t) = std::thread::Builder::new().stack_size(2 << 20).spawn(move || read(&text)).unwrap().join().unwrap();
    r.unwrap_or_else(|e| panic!("{what}: {e}"));
    assert!(t < Duration::from_secs(2), "{what} took {t:?}");
}
#[test]
fn sums_of_many_terms_are_read_at_once() {
    for n in [10, 60, 200, 1000] {
        quick(&format!("{n} terms"), &format!("a{}", " + 1".repeat(n)));
        quick(&format!("{n} differences and sums"), &format!("a{}", " - 1 + b".repeat(n / 2).replace('b', "a")));
        quick(&format!("{n} factors"), &format!("a{}", " * 0.5".repeat(n)));
    }
    // joined to the right, in brackets
    quick("brackets on the right", &format!("{}a{}", "a - (".repeat(22), ")".repeat(22)));
    quick("at in at", &(0..18).fold("a.x".to_string(), |x, _| format!("at(a, {x}, 0.5).x")));
    // a mean of near() over 5 x 5 and 7 x 7
    for n in [5i32, 7, 15] {
        let h = n / 2;
        let parts: Vec<String> = (-h..=h).flat_map(|y| (-h..=h).map(move |x| format!("near(a, {x}, {y})"))).collect();
        quick(&format!("a mean of {n} by {n}"), &format!("({}) / {}", parts.join(" + "), n * n));
    }
}
/// What is written once in the program is written once in the kernel.
#[test]
fn functions_of_functions_are_written_once() {
    for (what, f) in [("luma", "luma(a.rgb * {})"), ("distance", "distance(a.x, {})"), ("length", "length(a.x - {})"), ("dot", "dot(a.x, {})")] {
        let mut x = "a.x".to_string();
        for _ in 0..9 {
            x = f.replace("{}", &format!("({x} + 1)"));
        }
        let (r, t) = read(&x);
        let k = r.unwrap_or_else(|e| panic!("{what}: {e}")).msl();
        assert!(k.len() < 4_000 && t < Duration::from_secs(2), "{what} in {what}: {} bytes of kernel in {t:?}", k.len());
    }
}
#[test]
fn what_is_nested_too_deep_is_refused() {
    let chain = format!("a{}", ".rgba".repeat(2000));
    let (r, t) = read(&chain);
    let e = r.expect_err("2000 parts of parts");
    assert!(e.to_string().contains("nested") && t < Duration::from_secs(2), "{e} in {t:?}");
    // what is nested in brackets is told as before; many quotients in a row nest in the kernel and are told by how many
    let (r, _) = read(&format!("{}a{}", "(".repeat(20), " ^ 2)".repeat(20)));
    r.unwrap_or_else(|e| panic!("{e}"));
    let (r, _) = read(&format!("a{}", " / 2".repeat(150)));
    r.unwrap_or_else(|e| panic!("{e}"));
    let (r, _) = read(&format!("a{}", " / 2".repeat(300)));
    assert!(r.expect_err("300 quotients in a row").to_string().contains("nested"));
}
/// The sum is written so that it is added in the same order as before: what stands in the kernel has one bracket around it.
#[test]
fn a_sum_is_one_bracket() {
    let p = read("a + b + a - b").0.unwrap_or_else(|e| panic!("{e}"));
    let k = p.msl();
    assert!(k.contains("w.p0 + w.p1 + w.p0 - w.p1"), "{k}");
    let p = read("a - (b - a)").0.unwrap_or_else(|e| panic!("{e}"));
    assert!(p.msl().contains("w.p0 - (w.p1 - w.p0)"), "{}", p.msl());
}
