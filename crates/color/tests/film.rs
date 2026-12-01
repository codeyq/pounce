//! Film looks against their formula (tools/qa/film_reference.py) and against what makes them film: they are fed with scene light, their mid grey is
//! where any picture's is, greys are neutral, more light is never darker, highlights end slowly, strong colours get darker and not brighter.
use pn_color::*;

fn after<'a>(t: &'a str, key: &str) -> &'a str {
    let k = format!("\"{key}\":");
    &t[t.find(&k).unwrap_or_else(|| panic!("no {key}")) + k.len()..]
}
fn rows(t: &str) -> Vec<[f64; 3]> {
    let end = t.find("]]").unwrap();
    let n: Vec<f64> = t[..end].split(['[', ']', ',']).filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
    n.chunks(3).map(|c| [c[0], c[1], c[2]]).collect()
}
const FILMS: [&str; 5] = ["film_print", "film_print_warm", "film_print_cool", "film_vivid", "film_mono"];
fn render(id: &str, code: [f64; 3]) -> [f64; 3] {
    let c = space(film::INPUT);
    film::Film::of(id).unwrap().render(c.gamut.to(film::LAYERS).apply(code.map(|v| c.tf.decode(v))))
}
#[test]
fn films_are_their_formula() {
    let t = include_str!("reference/film.json");
    let tolerance: f64 = after(t, "tolerance").split(',').next().unwrap().parse().unwrap();
    let codes = rows(after(t, "codes"));
    assert!(codes.len() > 100);
    for id in FILMS {
        let want = rows(after(t, id));
        assert_eq!(want.len(), codes.len());
        for (c, w) in codes.iter().zip(&want) {
            let got = render(id, *c);
            assert!((0..3).all(|k| (got[k] - w[k]).abs() < tolerance), "{id}: {c:?} is {got:?}, the formula gives {w:?}");
        }
    }
}
/// What the picture is made with is a table of 65³; between its entries it is the film as well.
#[test]
fn the_table_is_the_film() {
    for id in FILMS {
        let l = looks::builtin(id).unwrap();
        assert_eq!((l.n, looks::input(id)), (65, Some("davinci-intermediate")));
        for c in rows(after(include_str!("reference/film.json"), "codes")) {
            let (a, b) = (l.sample(c.map(|v| v as f32)), render(id, c));
            assert!((0..3).all(|k| (a[k] as f64 - b[k]).abs() < 0.008), "{id}: {c:?} is {a:?} in the table and {b:?}");
        }
    }
}
#[test]
fn films_are_film() {
    let code = |ev: f64| space(film::INPUT).tf.encode(0.18 * ev.exp2());
    let managed = DrtParams::new(Drt::Pounce, Gamut::Rec709, space("rec709"), 100.0);
    for id in FILMS {
        let at = |ev: f64| render(id, [code(ev); 3]);
        // grey is where the managed picture has it (0.400), neutral unless the printer's light says otherwise
        assert!((at(0.0)[1] - 0.40).abs() < 0.02, "{id}: {:?}", at(0.0));
        let tint = |ev: f64| at(ev)[0] - at(ev)[2];
        match id {
            "film_print_warm" => assert!(tint(0.0) > 0.02),
            "film_print_cool" => assert!(tint(0.0) < -0.02),
            _ => (-8..=6).for_each(|e| assert!(tint(e as f64).abs() < 1e-9 && (at(e as f64)[1] - at(e as f64)[0]).abs() < 1e-9)),
        }
        // a straight part with the contrast of a print, blacks that are not zero, whites that end slowly and never turn
        let slope = (at(0.5)[1].powf(2.4) / at(-0.5)[1].powf(2.4)).log2();
        assert!((1.25..1.75).contains(&slope), "{id}: {slope} stops per stop at grey");
        assert!((0.03..0.08).contains(&at(-9.0)[1]), "{id}: black {:?}", at(-9.0));
        let mut last = (0.0, f64::MAX);
        for i in 0..=64 {
            let ev = -10.0 + i as f64 * 0.25;
            let v = at(ev)[1];
            assert!(v >= last.0, "{id}: darker at {ev}");
            // from two stops over on every quarter of a stop adds less than the one before
            if ev > 2.0 {
                assert!(v - last.0 <= last.1 + 1e-9, "{id}: steeper again at {ev}");
            }
            last = (v, v - last.0);
        }
        assert!(at(3.0)[1] < 0.93 && at(5.0)[1] > 0.95, "{id}: {:?} at three stops over", at(3.0));
        // strong colours are dense: not brighter than the managed picture has them
        if !matches!(id, "film_mono") {
            let w = Gamut::Rec709.to(space(film::INPUT).gamut);
            let y = |v: [f64; 3]| v.iter().zip([0.2126, 0.7152, 0.0722]).map(|(v, k)| k * v.powf(2.4)).sum::<f64>();
            for c in [[0.4342, 0.0296, 0.0442], [0.0249, 0.0482, 0.2831], [0.5, 0.02, 0.4]] {
                let film = render(id, w.apply(c).map(|v| space(film::INPUT).tf.encode(v)));
                let plain = managed.render(c).map(|v| v.powf(1.0 / 2.4));
                assert!(y(film) < y(plain) * 1.1, "{id}: {c:?} has {:.3}, managed {:.3}", y(film), y(plain));
            }
        }
    }
}
/// What every built-in LUT expects, and that each says it.
#[test]
fn every_built_in_look_says_what_it_expects() {
    for l in looks::LOOKS {
        assert_eq!(looks::input(l.id), Some(if l.group == "film" { "davinci-intermediate" } else { "rec709" }), "{}", l.id);
    }
    assert_eq!(looks::input("nlog_to_rec709"), Some("nlog"));
    assert_eq!((looks::input("rec709_to_rec709"), looks::input("nothing")), (None, None));
}
/// Looks say what they look like. No maker, no product and no stock lends its name, in either language.
#[test]
fn looks_are_named_after_nothing_that_is_sold() {
    const SOLD: [&str; 40] = [
        "kodak", "fuji", "agfa", "ilford", "polaroid", "cinestill", "orwo", "lomo", "portra", "ektar", "ektachrome", "kodachrome", "gold 200", "ultramax", "vision3", "velvia", "provia", "astia", "eterna", "superia", "classic chrome",
        "reala", "pro 400", "tri-x", "t-max", "hp5", "fp4", "delta 3200", "technicolor", "arri", "alexa", "red ", "dehancer", "filmconvert", "resolve", "lut-", "柯达", "富士", "伊尔福", "爱克发",
    ];
    for l in looks::LOOKS {
        for name in [l.en, l.zh, &l.id.replace('_', " ")] {
            let name = format!("{} ", name.to_lowercase());
            assert!(!SOLD.iter().any(|s| name.contains(s)), "{name}");
            // numbers are how stocks are named (an age is none)
            assert!(!name.chars().any(|c| c.is_ascii_digit()) || l.id == "vintage", "{name}");
        }
    }
    let film: Vec<(&str, &str)> = looks::LOOKS.iter().filter(|l| l.group == "film").map(|l| (l.en, l.zh)).collect();
    assert_eq!(film, [("Film Print", "胶片拷贝"), ("Film Print, Warm", "胶片拷贝 暖"), ("Film Print, Cool", "胶片拷贝 冷"), ("Vivid Film", "鲜艳胶片"), ("Black and White Film", "黑白胶片")]);
}
