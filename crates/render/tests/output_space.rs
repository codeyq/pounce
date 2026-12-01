//! What arrives in each kind of output: scene light, SDR, HDR.
mod common;
use common::*;
use pn_base::*;
use pn_color::*;
use pn_model::*;
use pn_render::*;
use serde_json::json;
use std::sync::Arc;

fn space(id: &str) -> ColorSpace {
    find_space(id).unwrap().space
}
/// The centre of a flat picture of code value `v` in `src`, rendered to `out`.
fn through(src: &str, out: &str, v: V4, edit: impl Fn(&mut Project, &mut Clip)) -> (V4, RenderInfo) {
    let mut s = Setup::space(32, 32, src);
    s.p.color.output = out.into();
    edit(&mut s.p, &mut s.clip);
    let (p, q) = s.build();
    let f = frame_rgba(&Pic::flat(32, 32, v));
    let (pic, info) = render_info(&Plan::build(&p, &q, Time::ZERO, &opts(32, 32)), &move |_: &Need| Some(f.clone()));
    assert!(info.complete);
    (pic.at(16, 16), info)
}
fn grey(v: f64) -> V4 {
    [v as f32, v as f32, v as f32, 1.0]
}
/// One node that changes nothing but makes the layer run its working space.
fn graded(c: &mut Clip) {
    let n = Node { id: 5, ..Default::default() };
    c.grade = Some(Arc::new(Grade { output: 5, nodes: vec![n], ..Default::default() }));
}

#[test]
fn scene_light_is_delivered_as_it_is() {
    assert!((through("acescg", "acescg", grey(4.0), |_, _| {}).0[0] - 4.0).abs() < 4e-3);
    let linear_or_log: Vec<&SpaceDef> =
        SPACES.iter().filter(|d| d.space.scene_referred() && !matches!(d.space.tf, Transfer::Hlg | Transfer::Rec709Oetf)).collect();
    assert!(linear_or_log.len() > 15);
    for d in linear_or_log {
        for nodes in [false, true] {
            let v = d.space.tf.encode(0.5);
            let (c, _) = through(d.id, d.id, grey(v), |_, c| {
                if nodes {
                    graded(c)
                }
            });
            assert!((c[0] as f64 - v).abs() < 2e-3 * v.abs().max(0.5), "{} nodes {nodes}: {v} became {}", d.id, c[0]);
        }
    }
    // the light of one space in another: matrices only, highlights and all
    for (a, b, l) in [
        ("slog3-sgamut3cine", "acescg", [6.0, 2.0, 0.4]),
        ("acescg", "aces2065-1", [0.18, 0.18, 0.18]),
        ("nlog", "slog3-sgamut3cine", [0.7, 0.2, 0.1]),
    ] {
        let (a_, b_) = (space(a), space(b));
        let v = l.map(|x| a_.tf.encode(x));
        let want = a_.convert(b_, v);
        let (c, _) = through(a, b, [v[0] as f32, v[1] as f32, v[2] as f32, 1.0], |_, _| {});
        for k in 0..3 {
            assert!((c[k] as f64 - want[k]).abs() < 4e-3 * want[k].abs().max(1.0), "{a} in {b}: {c:?} want {want:?}");
        }
    }
}
/// Pictures made for a display come out of the rendering as they went in.
#[test]
fn display_pictures_survive_a_scene_referred_output() {
    for out in ["acescg", "slog3-sgamut3cine"] {
        for nodes in [false, true] {
            for v in [0.02, 0.2, 0.5, 0.8, 0.97] {
                let (s, _) = through("rec709", out, grey(v), |_, c| {
                    if nodes {
                        graded(c)
                    }
                });
                let (back, _) = through(out, "rec709", s, |_, _| {});
                assert!((back[0] as f64 - v).abs() < 8e-3, "{out} nodes {nodes}: {v} came back as {}", back[0]);
            }
            // colours keep their hue and most of their strength
            let (s, _) = through("rec709", out, [0.7, 0.35, 0.3, 1.0], |_, c| {
                if nodes {
                    graded(c)
                }
            });
            let (b, _) = through(out, "rec709", s, |_, _| {});
            assert!((b[0] - 0.7).abs() < 0.05 && (b[1] - 0.35).abs() < 0.05 && (b[2] - 0.3).abs() < 0.05, "{out}: {b:?}");
        }
    }
    // without a rendering it is a plain conversion
    let (c, _) = through("rec709", "acescg", grey(0.5), |p, _| p.color.drt = "none".into());
    assert!((c[0] as f64 - 0.5f64.powf(2.4)).abs() < 2e-3, "{c:?}");
    // a LUT that renders for a display is followed by the inverse too
    let lut = std::env::temp_dir().join(format!("pounce-id-{}.cube", std::process::id()));
    std::fs::write(&lut, "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").unwrap();
    let with_lut = |c: &mut Clip, mix: f32| {
        let pipeline = ColorPipeline {
            mode: PipelineMode::Lut,
            lut: lut.to_string_lossy().into(),
            lut_input: "native".into(),
            lut_mix: mix,
            ..Default::default()
        };
        c.grade = Some(Arc::new(Grade { pipeline, ..Default::default() }));
    };
    let (a, _) = through("slog3-sgamut3cine", "acescg", grey(0.45), |_, c| with_lut(c, 1.0));
    let (b, _) = through("rec709", "acescg", grey(0.45), |_, _| {});
    assert!((a[0] - b[0]).abs() < 3e-3, "{a:?} {b:?}");
    // part of a LUT is part of the managed picture, never of the log code
    for (src, out) in
        ["rec709", "pq", "display-p3", "acescg", "slog3-sgamut3cine"].map(|o| [("slog3-sgamut3cine", o), ("rec709", o)]).concat()
    {
        let edit = |mix: Option<f32>| {
            move |p: &mut Project, c: &mut Clip| {
                p.color.peak_nits = if out == "pq" { 1000.0 } else { 100.0 };
                if let Some(m) = mix {
                    with_lut(c, m)
                }
            }
        };
        let of = |mix| through(src, out, [0.5, 0.42, 0.38, 1.0], edit(mix)).0;
        let (managed, full, none, half) = (of(None), of(Some(1.0)), of(Some(0.0)), of(Some(0.5)));
        for k in 0..3 {
            assert!((none[k] - managed[k]).abs() < 3e-3, "{src} to {out}: {none:?} {managed:?}");
            assert!((half[k] - 0.5 * (managed[k] + full[k])).abs() < 3e-3, "{src} to {out}: {half:?} of {managed:?} and {full:?}");
        }
    }
    let _ = std::fs::remove_file(lut);
}
#[test]
fn titles_and_generators_are_display_pictures() {
    let white = |kind: ClipKind, out: &str| {
        let edit = |_: &mut Project, c: &mut Clip| {
            c.kind = kind;
            if kind == ClipKind::Generator {
                c.generator = "solid".into();
                let s = schemas::generator("solid").unwrap();
                c.gen_params.set_json(s, "color", &json!([1, 1, 1, 1]), None).unwrap();
            }
        };
        through("rec709", out, grey(1.0), edit).0
    };
    let clip = through("rec709", "acescg", grey(1.0), |_, _| {}).0;
    let solid = white(ClipKind::Generator, "acescg");
    assert!((clip[0] / solid[0] - 1.0).abs() < 0.02, "{clip:?} {solid:?}");
    assert!(clip[0] > 4.0, "white of a display is bright scene light: {clip:?}");
}
/// Effects of a clip work on the light of the scene: the same parameters do the same as in a node, and the same in every master.
#[test]
fn clip_effects_work_before_the_output_stage() {
    let (w, h) = (192usize, 108usize);
    let cs = space("slog3-sgamut3cine");
    // lamps five stops over white on a dim ground
    let lamps = Pic::from_fn(w, h, |_, _, x, y| {
        let lamp = [(40, 30), (100, 60), (150, 80)].iter().any(|(a, b)| (x - a).pow(2) + (y - b).pow(2) < 9);
        let l = if lamp { [30.0, 24.0, 14.0] } else { [0.05, 0.06, 0.08] };
        let v = l.map(|x: f64| cs.tf.encode(x) as f32);
        [v[0], v[1], v[2], 1.0]
    });
    let f = frame_rgba(&lamps);
    let shot = |out: &str, clip: &[(&str, serde_json::Value)], node: Option<(&str, serde_json::Value)>| {
        let mut s = Setup::space(w as u32, h as u32, "slog3-sgamut3cine");
        s.p.color.output = out.into();
        s.p.color.peak_nits = if out == "pq" { 1000.0 } else { 100.0 };
        s.clip.fx = clip.iter().map(|(k, v)| effect(k, v.clone())).collect();
        if let Some((k, v)) = node {
            let n = Node { id: 5, kind: NodeType::Fx, fx: k.into(), params: effect(k, v).params, ..Default::default() };
            s.clip.grade = Some(Arc::new(Grade { output: 5, nodes: vec![n], ..Default::default() }));
        }
        let (p, q) = s.build();
        render_at(&p, &q, Time::ZERO, &opts(w as u32, h as u32), &|_: &Need| Some(f.clone()))
    };
    for (k, v) in [
        ("lens_blur", json!({"radius": 60})),
        ("gaussian_blur", json!({"radius": 40})),
        ("glow", json!({"threshold": 60, "radius": 60})),
        ("halation", json!({})),
        ("vignette", json!({"amount": 60})),
        ("sharpen", json!({})),
    ] {
        for out in ["rec709", "pq"] {
            let (c, n) = (shot(out, &[(k, v.clone())], None), shot(out, &[], Some((k, v.clone()))));
            assert!(max_diff(&c, &n) < 0.012, "{k} in {out}: clip and node differ by {}", max_diff(&c, &n));
        }
    }
    // a defocused lamp stays a light: its disc is far brighter than what averaging the finished picture leaves
    let blurred = shot("rec709", &[("lens_blur", json!({"radius": 60}))], None);
    assert!(blurred.at(100, 60)[0] > 0.55, "{:?}", blurred.at(100, 60));
    // both masters hold the same scene: the PQ one decodes to more light wherever the SDR one is not black, in the same order
    let (a, b) = (shot("rec709", &[("glow", json!({}))], None), shot("pq", &[("glow", json!({}))], None));
    let mut worst = 0f64;
    for (x, y) in [(10usize, 10usize), (60, 40), (100, 66), (170, 20)] {
        // through the tonescales back to scene light
        let back = |p: V4, out: &str, peak: f64, nits: fn(f64) -> f64| {
            DrtParams::new(Drt::Pounce, cs.gamut, space(out), peak).clip(cs.tf.sensor_clip()).ts.inv(nits(p[1] as f64))
        };
        let s = back(a.at(x, y), "rec709", 100.0, |v| v.powf(2.4) * 100.0);
        let h = back(b.at(x, y), "pq", 1000.0, pq_to_nits);
        worst = worst.max((s / h).ln().abs());
    }
    assert!(worst < 0.25, "scene light differs by {worst} nepers");
    // colours chosen for the display stay: a border is the colour it says
    for (out, want) in [("rec709", 1.0f32), ("pq", nits_to_pq(203.0) as f32)] {
        let p = shot(out, &[("border", json!({"width": 60, "position": "inside", "color": [1, 1, 1, 1]}))], None);
        assert!((p.at(1, 50)[0] - want).abs() < 4e-3, "{out}: {:?}", p.at(1, 50));
        // also after an effect that works on light
        let p = shot(out, &[("glow", json!({})), ("border", json!({"width": 60, "position": "inside", "color": [1, 1, 1, 1]}))], None);
        assert!((p.at(1, 50)[0] - want).abs() < 4e-3, "{out} after glow: {:?}", p.at(1, 50));
    }
    // mattes are shown as they are
    for out in ["rec709", "display-p3"] {
        let p = shot(out, &[("luma_key", json!({"low": 0.9, "low_soft": 0.02, "view": "matte"}))], None);
        assert!(p.at(100, 60)[0] > 0.999 && p.at(5, 5)[0] < 1e-3, "{out}: {:?} {:?}", p.at(100, 60), p.at(5, 5));
    }
}
/// Looks belong to SDR pictures: HDR outputs show the same look up to paper white and keep their highlights above it.
#[test]
fn looks_are_the_same_in_every_output() {
    let file = |name: &str, f: fn([f32; 3]) -> [f32; 3]| {
        let path = std::env::temp_dir().join(format!("pounce-{name}-{}.cube", std::process::id()));
        let mut t = String::from("LUT_3D_SIZE 17\n");
        for b in 0..17 {
            for g in 0..17 {
                for r in 0..17 {
                    let o = f([r as f32 / 16.0, g as f32 / 16.0, b as f32 / 16.0]);
                    t += &format!("{} {} {}\n", o[0], o[1], o[2])
                }
            }
        }
        std::fs::write(&path, t).unwrap();
        path
    };
    let same = file("same", |c| c);
    let warm = file("warm", |c| [c[0] * 0.9 + 0.08, c[1] * 0.95, c[2] * 0.8]);
    let run = |src: &str, out: &str, v: V4, look: Option<(&std::path::Path, f32)>| {
        through(src, out, v, |p, c| {
            p.color.peak_nits = if matches!(out, "pq" | "hlg") { 1000.0 } else { 100.0 };
            if let Some((l, m)) = look {
                let pipeline = ColorPipeline { look: l.to_string_lossy().into(), look_mix: m, ..Default::default() };
                c.grade = Some(Arc::new(Grade { pipeline, ..Default::default() }));
            }
        })
    };
    for out in ["pq", "hlg", "rec709", "display-p3"] {
        for (src, v) in [
            ("slog3-sgamut3cine", [0.5, 0.42, 0.38, 1.0]),
            ("slog3-sgamut3cine", [0.9, 0.8, 0.7, 1.0]),
            ("rec709", [0.6, 0.2, 0.9, 1.0]),
            ("rec2020", [0.9, 0.05, 0.02, 1.0]),
        ] {
            let (plain, looked) = (run(src, out, v, None).0, run(src, out, v, Some((&same, 1.0))).0);
            // SDR codes beyond black and white are the look's to clip
            let plain = if matches!(out, "pq" | "hlg") { plain } else { plain.map(|v| v.clamp(0.0, 1.0)) };
            assert!(
                (0..3).all(|k| (plain[k] - looked[k]).abs() < 4e-3),
                "{src} {v:?} in {out}: a look that changes nothing made {looked:?} of {plain:?}"
            );
        }
    }
    // an SDR picture on a PQ timeline (its white is paper white): nits follow the look's code values
    for v in [[0.5f32, 0.5, 0.5, 1.0], [0.8, 0.4, 0.3, 1.0], [0.98, 0.98, 0.98, 1.0]] {
        for mix in [1.0, 0.4] {
            let sdr = run("rec709", "rec709", v, Some((&warm, mix))).0;
            let hdr = run("rec709", "pq", v, Some((&warm, mix))).0;
            let back = space("pq").gamut.to(pn_color::Gamut::Rec709).apply([0, 1, 2].map(|k| pq_to_nits(hdr[k] as f64) / 203.0));
            for k in 0..3 {
                let code = back[k].max(0.0).powf(1.0 / 2.4) as f32;
                assert!((code - sdr[k]).abs() < 5e-3, "{v:?} mix {mix}: SDR {sdr:?}, HDR {back:?}");
            }
        }
    }
    // highlights above paper white keep their brightness and get the colour of the look's white
    let bright = grey(space("slog3-sgamut3cine").tf.encode(6.0));
    let (plain, warm_) = (run("slog3-sgamut3cine", "pq", bright, None).0, run("slog3-sgamut3cine", "pq", bright, Some((&warm, 1.0))).0);
    let light = |c: V4| [0, 1, 2].map(|k| pq_to_nits(c[k] as f64));
    let (a, b) = (light(plain), light(warm_));
    assert!(a[1] > 400.0 && b[1] > a[1] * 0.75 && b[0] > b[2] * 1.2, "{a:?} {b:?}");
    for f in [same, warm] {
        let _ = std::fs::remove_file(f);
    }
}
