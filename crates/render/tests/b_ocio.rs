//! OpenColorIO on the GPU (cm-ocio). The transforms themselves are held to the reference in color/tests/ocio.rs; here the shader is held to them, every built-in
//! transform, every single one and every way through the configuration of those tests, and pictures through the effect and the rendering of a project are.
mod common;
use common::*;
use half::f16;
use pn_base::*;
use pn_color::ocio::{Chain, Config};
use pn_color::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

fn dir() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../color/tests/ocio")
}
fn scratch() -> PathBuf {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b-ocio");
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn reference() -> Value {
    serde_json::from_str(&std::fs::read_to_string(dir().join("reference.json")).unwrap()).unwrap()
}
/// As half floats have them: what comes in and goes out of a picture.
fn colours(v: &Value) -> Vec<[f64; 3]> {
    v.as_array().unwrap().iter().map(|c| std::array::from_fn(|i| f16::from_f64(c[i].as_f64().unwrap_or(0.0)).to_f64())).collect()
}
/// A thousandth of what it is, or of 1 for what is less.
fn far(got: [f64; 3], want: [f64; 3]) -> f64 {
    (0..3).map(|i| if want[i].is_finite() && want[i].abs() < 6e4 { (got[i] - want[i]).abs() / want[i].abs().max(1.0) } else { 0.0 }).fold(0.0, |a, b| if b.is_nan() { f64::INFINITY } else { a.max(b) })
}
const K: usize = 8;
/// Colours, a block for each, as a clip whose codes are those of `space`, drawn as `set` has it.
fn drawn(px: &[[f64; 3]], space: &str, fx: Option<Value>, set: impl FnOnce(&mut Project)) -> (Vec<[f64; 3]>, Vec<String>) {
    let (w, h) = (px.len() * K, K);
    let mut s = Setup::space(w as u32, h as u32, space);
    s.clip.fx = fx.map(|v| effect("ocio", v)).into_iter().collect();
    set(&mut s.p);
    let (p, q) = s.build();
    let pic = frame_rgba(&Pic::from_fn(w, h, |_, _, x, _| { let c = px[(x as usize / K).min(px.len() - 1)]; [c[0] as f32, c[1] as f32, c[2] as f32, 1.0] }));
    let plan = Plan::build(&p, &q, Time::ZERO, &RenderOpts { exact: true, ..opts(w as u32, h as u32) });
    let (out, info) = render_info(&plan, &move |_: &Need| Some(pic.clone()));
    ((0..px.len()).map(|i| { let c = out.at(i * K + K / 2, K / 2); std::array::from_fn(|k| c[k] as f64) }).collect(), info.warnings.iter().map(|w| format!("{w:?}")).collect())
}
fn bypassed(config: &std::path::Path) -> impl Fn(&mut Project) + '_ {
    move |p| {
        p.color.ocio = config.to_string_lossy().into_owned();
        p.color.defaults.mode = PipelineMode::Bypass
    }
}
#[test]
fn the_shader_makes_every_transform_as_it_is() {
    let r = reference();
    // every built-in and every single transform is a space of one configuration
    let f = scratch().join("every.ocio");
    let mut t = "ocio_profile_version: 2.4\ncolorspaces:\n  - !<ColorSpace> {name: a}\n".to_string();
    let mut list: Vec<(String, Value)> = r["builtins"].as_object().unwrap().iter().map(|(k, v)| (format!("!<BuiltinTransform> {{style: \"{k}\"}}"), r[v[0].as_str().unwrap()].clone())).collect();
    list.extend(r["single"].as_array().unwrap().iter().map(|k| (k[0].as_str().unwrap().to_string(), k[1].clone())));
    for (i, (k, _)) in list.iter().enumerate() {
        t += &format!("  - !<ColorSpace>\n    name: b{i}\n    from_scene_reference: {k}\n");
    }
    std::fs::write(&f, t).unwrap();
    let cfg = Config::load(&f).unwrap();
    let mut all: Vec<(f64, String)> = vec![];
    let mut judge = |what: &str, c: &Chain, from: &[[f64; 3]], got: &[[f64; 3]]| {
        let w = (0..from.len()).map(|i| (far(got[i], c.apply(from[i])), i)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        all.push((w.0, format!("{:.5} {what}: {:?} is {:?}, not {:?}", w.0, from[w.1], got[w.1], c.apply(from[w.1]))))
    };
    for (i, (k, v)) in list.iter().enumerate() {
        let from = colours(v);
        let (got, told) = drawn(&from, "rec709", Some(json!({"mode": "space", "from": "a", "to": format!("b{i}")})), bypassed(&f));
        assert!(told.is_empty(), "{k}: {told:?}");
        judge(k, &cfg.convert("a", &format!("b{i}")).unwrap(), &from, &got);
    }
    let f = dir().join("config.ocio");
    let cfg = Config::load(&f).unwrap();
    for k in r["cases"].as_array().unwrap() {
        let a: Vec<&str> = k["do"].as_array().unwrap().iter().map(|x| x.as_str().unwrap_or("")).collect();
        let fwd = k["do"][4].as_bool().unwrap_or(true);
        let (c, v) = match a[0] {
            "convert" => (cfg.convert(a[1], a[2]), json!({"mode": "space", "from": a[1], "to": a[2]})),
            "display" => (cfg.display(a[1], a[2], a[3], None), json!({"mode": "display", "from": a[1], "display": a[2], "view": a[3]})),
            "look" => (cfg.look(a[1], a[2], a[3]), json!({"mode": "look", "from": a[1], "to": a[2], "looks": a[3]})),
            _ if a[3] == "best" => continue,
            _ => (cfg.file(a[1], a[2], a[3], fwd), json!({"mode": "file", "file": a[1], "correction": a[2], "interpolation": if a[3].is_empty() { "default" } else { a[3] }, "inverse": !fwd})),
        };
        let from = colours(&k["in"]);
        let (got, told) = drawn(&from, "rec709", Some(v), bypassed(&f));
        assert!(told.is_empty(), "{a:?}: {told:?}");
        judge(&format!("{a:?}"), &c.unwrap(), &from, &got);
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("{} transforms, the worst {}", all.len(), all[0].1);
    let bad: Vec<&String> = all.iter().filter(|x| x.0 > 1e-3).map(|x| &x.1).collect();
    assert!(all.len() > 200 && bad.is_empty(), "{} of {}:\n{bad:#?}", bad.len(), all.len());
}
/// A view renders a project: the light of a camera as the display of the configuration shows it, whatever its curve.
#[test]
fn a_view_is_the_rendering_of_a_project() {
    let f = dir().join("config.ocio");
    let cfg = Config::load(&f).unwrap();
    let px: Vec<[f64; 3]> = [[0.5, 0.45, 0.4], [0.3, 0.3, 0.3], [0.7, 0.4, 0.5], [0.45, 0.6, 0.5], [0.8, 0.8, 0.75]].map(|c| c.map(|x| f16::from_f64(x).to_f64())).to_vec();
    for (display, view, looks, out) in [("sRGB - Display", "ACES 1.0", "", "srgb"), ("sRGB - Display", "ACES 1.0", "Warm", "srgb"), ("Rec.1886 Rec.709 - Display", "ACES 2.0", "", "rec709"), ("Rec.2100-PQ - Display", "ACES 1.1 - HDR 1000", "", "pq"), ("Rec.2100-HLG - Display", "ACES 1.1 - HDR 1000", "", "hlg")] {
        assert_eq!(pn_render::ocio::shown_in(&cfg, display, view), Some(out));
        for src in ["slog3-sgamut3cine", "nlog"] {
            let set = |p: &mut Project| {
                p.color.ocio = f.to_string_lossy().into_owned();
                (p.color.ocio_display, p.color.ocio_view, p.color.ocio_looks) = (display.into(), view.into(), looks.into());
                (p.color.drt, p.color.output) = ("ocio".into(), out.into());
                p.color.peak_nits = if out == "pq" || out == "hlg" { 1000.0 } else { 100.0 };
            };
            let (got, told) = drawn(&px, src, None, set);
            assert!(told.is_empty(), "{told:?}");
            let s = space(src);
            // through the working space, as a grade would see it
            let m = space("davinci-intermediate").gamut.to(Gamut::Ap0).mul(&s.gamut.to(space("davinci-intermediate").gamut));
            let c = Chain::matrix(m).then(cfg.display("ACES2065-1", display, view, (!looks.is_empty()).then_some(looks)).unwrap());
            for (p, g) in px.iter().zip(&got) {
                let want = c.apply(p.map(|x| s.tf.decode(x)));
                assert!(far(*g, want) < 2e-3, "{display} {view} {looks} {src}: {p:?} is {g:?}, not {want:?}");
            }
        }
    }
}
/// Where the output is another one than the view is made for Pounce renders, and says so; the same where the configuration is not there.
#[test]
fn what_cannot_be_shown_by_it_is_said() {
    let f = dir().join("config.ocio").to_string_lossy().into_owned();
    let px = [[0.4, 0.4, 0.4]; 3];
    let with = |ocio: String, view: &'static str, out: &'static str| {
        move |p: &mut Project| {
            (p.color.ocio, p.color.ocio_display, p.color.ocio_view) = (ocio, "sRGB - Display".into(), view.into());
            (p.color.drt, p.color.output) = ("ocio".into(), out.into());
        }
    };
    let plain = drawn(&px, "nlog", None, |p| p.color.output = "pq".into()).0;
    for (ocio, view, out, says) in [(f.clone(), "ACES 1.0", "pq", "rendered by Pounce"), ("/nowhere/config.ocio".into(), "ACES 1.0", "pq", "was not found"), (f.clone(), "Nothing", "pq", "cannot be told")] {
        let (got, told) = drawn(&px, "nlog", None, with(ocio, view, out));
        assert!(told.iter().any(|t| t.contains("OpenColorIO") && t.contains(says)), "{says}: {told:?}");
        assert!(far(got[0], plain[0]) < 1e-4);
    }
    // an effect that cannot be made leaves the picture as it is, and says why
    let cfg = bypassed(std::path::Path::new(&f));
    for (v, says) in [(json!({"mode": "space", "from": "nix", "to": "ACEScg"}), "no colour space 'nix'"), (json!({"mode": "display", "from": "ACEScg", "display": "x", "view": "y"}), "no display 'x'"), (json!({"mode": "look", "from": "ACEScg", "looks": "Not there"}), "nowhere.cube"), (json!({"mode": "file", "file": "../ocio.rs"}), "outside"), (json!({"mode": "file", "file": "print.cube", "inverse": true}), "not inverted")] {
        let (got, told) = drawn(&px, "rec709", Some(v.clone()), &cfg);
        assert!(told.iter().any(|t| t.contains(says)), "{v}: {told:?}");
        assert!(far(got[0], px[0]) < 1e-3, "{v}: {got:?}");
    }
    let (_, told) = drawn(&px, "rec709", Some(json!({"mode": "space", "from": "ACEScg", "to": "ACEScct"})), |p| p.color.defaults.mode = PipelineMode::Bypass);
    assert!(told.iter().any(|t| t.contains("no OpenColorIO configuration")), "{told:?}");
}
/// Where no space is named the picture's own light is meant: it comes back as it was through a way there and back, and a CDL without one is on the codes.
#[test]
fn the_light_of_the_picture_joins_the_configuration() {
    let f = dir().join("config.ocio");
    let cfg = Config::load(&f).unwrap();
    let px: Vec<[f64; 3]> = [[0.5, 0.3, 0.2], [0.2, 0.6, 0.4], [0.7, 0.7, 0.7]].map(|c| c.map(|x| f16::from_f64(x).to_f64())).to_vec();
    let s = space("rec709");
    let light = |c: [f64; 3]| s.gamut.to(Gamut::Ap0).apply(c.map(|x| s.tf.decode(x)));
    let (got, told) = drawn(&px, "rec709", Some(json!({"mode": "space", "to": "ACEScct"})), bypassed(&f));
    let c = cfg.convert("ACES2065-1", "ACEScct").unwrap();
    assert!(told.is_empty());
    px.iter().zip(&got).for_each(|(p, g)| assert!(far(*g, c.apply(light(*p))) < 1e-3));
    // looks, in their own space, on the light
    let (got, _) = drawn(&px, "rec709", Some(json!({"mode": "look", "looks": "Warm"})), bypassed(&f));
    let c = cfg.look("ACES2065-1", "ACES2065-1", "Warm").unwrap();
    for (p, g) in px.iter().zip(&got) {
        let l = Gamut::Ap0.to(s.gamut).apply(c.apply(light(*p)));
        assert!(far(*g, l.map(|x| s.tf.encode(x))) < 1e-3, "{g:?}");
    }
    let cdl = json!({"mode": "cdl", "slope": [1.2, 1, 0.8], "offset": [0.05, 0, -0.02], "power": [1.1, 1, 0.9], "saturation": 0.8});
    let want = pn_color::ocio::cdl([1.2, 1.0, 0.8], [0.05, 0.0, -0.02], [1.1, 1.0, 0.9], 0.8, false).unwrap();
    let (got, _) = drawn(&px, "rec709", Some(cdl.clone()), |p| p.color.defaults.mode = PipelineMode::Bypass);
    px.iter().zip(&got).for_each(|(p, g)| assert!(far(*g, want.apply(*p)) < 1e-3));
    // and in a space of the configuration
    let mut v = cdl;
    v["from"] = json!("ACEScct");
    let (got, _) = drawn(&px, "rec709", Some(v), bypassed(&f));
    let c = cfg.convert("ACES2065-1", "ACEScct").unwrap().then(want).then(cfg.convert("ACEScct", "ACES2065-1").unwrap());
    for (p, g) in px.iter().zip(&got) {
        let l = Gamut::Ap0.to(s.gamut).apply(c.apply(light(*p)));
        assert!(far(*g, l.map(|x| s.tf.encode(x))) < 1.5e-3, "{g:?}");
    }
    let _ = Arc::new(0);
}
