//! The spline of curves against a reference that is not the product's (tools/qa/grade_reference.py: Fritsch and Butland 1984) at 4,096 places: through
//! the points, between them, and beyond the ends, where the line goes on straight with the slope of its last piece (ui-spec C-29).
use pn_color::{bake_curve, eval_curve};

/// name, periodic, points, samples × 1e7. The file is a list of objects; nothing in it has an escape.
struct Case {
    name: String,
    periodic: bool,
    points: Vec<[f32; 2]>,
    want: Vec<f64>,
}
fn cases() -> Vec<Case> {
    let text = include_str!("reference/spline.json");
    let part = |o: &str, key: &str| -> String {
        let at = o.find(&format!("\"{key}\":")).unwrap_or_else(|| panic!("{key}")) + key.len() + 3;
        let rest = &o[at..];
        match rest.as_bytes()[0] {
            b'[' => {
                let mut depth = 0;
                let end = rest.bytes().position(|b| {
                    depth += (b == b'[') as i32 - (b == b']') as i32;
                    depth == 0
                });
                rest[..=end.unwrap()].into()
            }
            b'"' => rest[1..].split('"').next().unwrap().into(),
            _ => rest.split([',', '}']).next().unwrap().into(),
        }
    };
    let numbers =
        |s: &str| s.split(['[', ']', ',']).filter(|x| !x.trim().is_empty()).map(|x| x.trim().parse::<f64>().unwrap()).collect::<Vec<_>>();
    text.split("{\"name\"")
        .skip(1)
        .map(|o| format!("{{\"name\"{o}"))
        .map(|o| Case {
            name: part(&o, "name"),
            periodic: part(&o, "periodic") == "true",
            points: numbers(&part(&o, "points")).chunks(2).map(|c| [c[0] as f32, c[1] as f32]).collect(),
            want: numbers(&part(&o, "want")).iter().map(|v| v / 1e7).collect(),
        })
        .collect()
}
fn place(c: &Case, i: usize) -> f64 {
    if c.periodic { i as f64 / 4096.0 } else { -0.25 + 1.5 * i as f64 / 4095.0 }
}
#[test]
fn the_spline_is_the_reference_at_4096_places() {
    let all = cases();
    assert_eq!(all.len(), 7);
    for c in &all {
        assert_eq!(c.want.len(), 4096);
        let mut worst = (0.0f64, 0.0);
        for (i, want) in c.want.iter().enumerate() {
            let x = place(c, i);
            let d = (eval_curve(&c.points, x as f32, c.periodic, x as f32) as f64 - want).abs();
            if d > worst.0 {
                worst = (d, x)
            }
        }
        // steep pieces make most of the rounding of x
        assert!(worst.0 < 6e-6, "{}: {} off at {}", c.name, worst.0, worst.1);
    }
}
/// The tables that the graphics processor reads are the spline: between their entries, too.
#[test]
fn the_table_is_the_spline() {
    for c in cases() {
        let n = if c.periodic { 512 } else { 1024 };
        let t = bake_curve(&c.points, n, c.periodic, None);
        assert_eq!(t.len(), n);
        for (i, want) in c.want.iter().enumerate() {
            let x = place(&c, i);
            if !(0.0..=1.0).contains(&x) {
                continue;
            }
            let p = if c.periodic { x * n as f64 } else { x * (n - 1) as f64 };
            let (k, f) = (p.floor() as usize, p.fract());
            let b = if c.periodic { t[(k + 1) % n] } else { t[(k + 1).min(n - 1)] };
            let got = t[k.min(n - 1)] as f64 * (1.0 - f) + b as f64 * f;
            // a sixteenth of a 10-bit code where pieces are 1/10 wide and wider. Two points as near as the hand can set them (0.004, 0.1 apart
            // in height) are only four entries: three codes
            let room = if c.name == "close" { 3.2e-3 } else { 6e-5 };
            assert!((got - want).abs() < room, "{}: {got} at {x} instead of {want}", c.name);
        }
    }
}
/// What no point says: an empty curve changes nothing, one point is a constant, and it is the points that count, not how they came in.
#[test]
fn few_points() {
    for x in [-0.5f32, 0.0, 0.3, 1.0, 1.5] {
        assert_eq!(eval_curve(&[], x, false, x), x);
        assert_eq!(eval_curve(&[[0.4, 0.7]], x, false, x), 0.7);
    }
}
