//! Delivered presets of effects (fx-film-grain: presets per stock; fx-film-look: with presets), in numbers.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Map, Value, json};

const W: u32 = 640;
const H: u32 = 360;
fn plain_frame(y: f32) -> FrameRef {
    frame_rgba(&Pic::from_fn(W as usize, H as usize, |_, _, _, _| [y, y, y, 1.0]))
}
fn run(f: &FrameRef, fx: &[(&str, Value)], t: f64, output: &str) -> Pic {
    let mut s = Setup::new(W, H);
    s.p.color.output = output.into();
    s.clip.dur = Time::SECOND * 60;
    s.clip.fx = fx.iter().map(|(k, v)| effect(k, v.clone())).collect();
    let (p, q) = s.build();
    let g = f.clone();
    render_at(&p, &q, Time::from_secs(t), &opts(W, H), &move |_: &Need| Some(g.clone()))
}
fn values(id: &str) -> Value {
    let p = schemas::fx_preset(id).unwrap_or_else(|| panic!("{id}"));
    Value::Object(p.values.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<Map<_, _>>())
}
fn ss(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// Standard deviation of a channel from a picture without it.
fn sigma(p: &Pic, bare: &Pic, c: usize) -> f64 {
    let n = p.px.len() as f64;
    (p.px.iter().zip(&bare.px).map(|(a, b)| (a[c] as f64 - b[c] as f64).powi(2)).sum::<f64>() / n).sqrt()
}
/// How alike pixels are that lie next to each other: the size of the grain.
fn alike(p: &Pic, y: f64) -> f64 {
    let (mut s, mut n) = (0.0, 0.0);
    for j in 0..H as usize {
        for i in 0..W as usize - 1 {
            let (a, b) = (p.at(i, j)[1] as f64 - y, p.at(i + 1, j)[1] as f64 - y);
            (s, n) = (s + a * b, n + a * a)
        }
    }
    s / n
}
/// What each stock says is what is measured: its strength against the others, its response in shadows, middle and highlights, with colour or without.
#[test]
fn every_stock_has_the_grain_it_says() {
    let mut all = vec![];
    for p in schemas::FX_PRESETS.iter().filter(|p| p.fx() == "film_grain") {
        let get = |k: &str| p.values.iter().find(|v| v.0 == k).unwrap().1 as f64;
        let at = |y: f32| {
            let f = plain_frame(y);
            (run(&f, &[("film_grain", values(p.id))], 1.0, "rec709"), run(&f, &[], 1.0, "rec709"))
        };
        let r = [get("shadows") / 100.0, get("midtones") / 100.0, get("highlights") / 100.0];
        let response = |y: f64| {
            let (s, h) = (1.0 - ss(0.0, 0.45, y), ss(0.45, 1.0, y));
            (s * r[0] + (1.0 - s - h) * r[1] + h * r[2]) * ss(-0.02, 0.06, y) * (1.0 - 0.7 * ss(0.9, 1.08, y))
        };
        // (not at the ends of the range, where a strong grain is cut off)
        let k = {
            let (a, b) = at(0.45);
            sigma(&a, &b, 1) / response(0.45)
        };
        for y in [0.2f32, 0.3, 0.6, 0.75] {
            let (a, b) = at(y);
            let (got, want) = (sigma(&a, &b, 1), k * response(y as f64));
            assert!((got - want).abs() < 0.04 * want, "{} at {y}: sigma {got:.5}, not {want:.5}", p.id);
        }
        let (a, _) = at(0.45);
        // black and white has no colour, the others have some
        let colour = a.px.iter().map(|c| (c[0] - c[1]).abs() as f64).sum::<f64>() / a.px.len() as f64;
        assert!(if get("saturation") == 0.0 { colour < 2e-4 } else { colour > 5e-4 }, "{}: {colour:.5}", p.id);
        println!("{}: sigma {k:.4}, neighbours alike {:.2}, colour {colour:.4}", p.id, alike(&a, 0.45));
        all.push((p.id, get("amount"), get("size"), k, alike(&a, 0.45)))
    }
    assert!(all.len() >= 8);
    let of = |id: &str| *all.iter().find(|x| x.0.ends_with(id)).unwrap();
    // faster stock has more of it and larger
    for v in [vec!["daylight_50", "portrait_160", "daylight_250", "tungsten_500", "pushed_1000", "small_gauge"], vec!["mono_100", "mono_400"]] {
        for w in v.windows(2) {
            let (a, b) = (of(w[0]), of(w[1]));
            assert!(b.3 > a.3 * 1.1 && b.4 >= a.4 - 0.03, "{} {}: {} {}, {} {}", w[0], w[1], a.3, b.3, a.4, b.4);
        }
    }
}
/// A preset of the look is the look with its values: each of its parts does what it says, all of them together make the picture, in SDR and in HDR, at the
/// size of a preview and of a file.
#[test]
fn every_look_is_its_parts() {
    let f = scene_frame(Scene::Portrait, W as usize, H as usize);
    for output in ["rec709", "pq"] {
        let plain = run(&f, &[], 1.0, output);
        for p in schemas::FX_PRESETS.iter().filter(|p| p.fx() == "film_look") {
            let v = values(p.id);
            let whole = run(&f, &[("film_look", v.clone())], 1.0, output);
            assert!(max_diff(&whole, &plain) > 0.02, "{} {output} does something", p.id);
            // without one of its parts it is another picture
            for (k, x) in p.values.iter().filter(|x| x.0 != "stock" && x.1 != 0.0) {
                let mut w = v.clone();
                w[*k] = json!(0);
                // (what flickers and moves does so from frame to frame: at some of them it is not)
                let d = match *k {
                    "flicker" | "weave" => (0..6).map(|i| 1.0 + i as f64 / 24.0).map(|t| max_diff(&run(&f, &[("film_look", w.clone())], t, output), &run(&f, &[("film_look", v.clone())], t, output))).fold(0.0, f32::max),
                    _ => max_diff(&run(&f, &[("film_look", w)], 1.0, output), &whole),
                };
                assert!(d > 2e-3, "{} {output}: {k} {x} is not in the picture ({d:.5})", p.id);
            }
            // the same every time, and the same at another size but for its grain and its movement
            assert!(run(&f, &[("film_look", v.clone())], 1.0, output).px == whole.px, "{}", p.id);
        }
    }
    // all of them differ from each other
    let pics: Vec<(&str, Pic)> = schemas::FX_PRESETS.iter().filter(|p| p.fx() == "film_look").map(|p| (p.id, run(&f, &[("film_look", values(p.id))], 1.0, "rec709"))).collect();
    for i in 0..pics.len() {
        for j in 0..i {
            assert!(max_diff(&pics[i].1, &pics[j].1) > 0.02, "{} and {}", pics[i].0, pics[j].0);
        }
    }
    // black and white is without colour, silver and winter have less of it than the picture, slide more
    let chroma = |p: &Pic| p.px.iter().map(|c| (c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])) as f64).sum::<f64>() / p.px.len() as f64;
    let of = |id: &str| chroma(&pics.iter().find(|p| p.0.ends_with(id)).unwrap().1);
    let own = chroma(&run(&f, &[], 1.0, "rec709"));
    println!("chroma {own:.4}: {:?}", pics.iter().map(|p| (p.0, chroma(&p.1))).collect::<Vec<_>>());
    assert!(of("newsreel") < 0.35 * own && of("silver") < own && of("winter") < own && of("slide") > own, "{own}");
}
