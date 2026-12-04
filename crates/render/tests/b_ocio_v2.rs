//! OpenColorIO of version 2 on the GPU (cm-ocio): the grading transforms, the kinds of files that only OpenColorIO reads, an archive and a configuration
//! that is built in, drawn by the shader as the CPU makes them (the CPU is held to OpenColorIO in color/tests/ocio_v2.rs).
mod common;
use common::*;
use half::f16;
use pn_color::ocio::Config;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../color/tests/ocio/v2")
}
fn scratch() -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b-ocio-v2");
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// A thousandth of what it is, or of 1 for what is less.
fn far(got: [f64; 3], want: [f64; 3]) -> f64 {
    (0..3).map(|i| if want[i].is_finite() && want[i].abs() < 6e4 { (got[i] - want[i]).abs() / want[i].abs().max(1.0) } else { 0.0 }).fold(0.0, |a, b| if b.is_nan() { f64::INFINITY } else { a.max(b) })
}
const K: usize = 8;
fn drawn(px: &[[f64; 3]], fx: Value, config: &str) -> (Vec<[f64; 3]>, Vec<String>) {
    let (w, h) = (px.len() * K, K);
    let mut s = Setup::space(w as u32, h as u32, "rec709");
    s.clip.fx = vec![effect("ocio", fx)];
    s.p.color.ocio = config.into();
    s.p.color.defaults.mode = PipelineMode::Bypass;
    let (p, q) = s.build();
    let pic = frame_rgba(&Pic::from_fn(w, h, |_, _, x, _| { let c = px[(x as usize / K).min(px.len() - 1)]; [c[0] as f32, c[1] as f32, c[2] as f32, 1.0] }));
    let plan = Plan::build(&p, &q, pn_base::Time::ZERO, &RenderOpts { exact: true, ..opts(w as u32, h as u32) });
    let (out, info) = render_info(&plan, &move |_: &Need| Some(pic.clone()));
    ((0..px.len()).map(|i| { let c = out.at(i * K + K / 2, K / 2); std::array::from_fn(|k| c[k] as f64) }).collect(), info.warnings.iter().map(|w| format!("{w:?}")).collect())
}
fn px() -> Vec<[f64; 3]> {
    [[0.05, 0.2, 0.4], [0.3, 0.6, 0.7], [0.8, 0.45, 0.1], [0.95, 0.9, 0.85], [0.0, 0.02, 0.5]].map(|c| c.map(|x| f16::from_f64(x).to_f64())).to_vec()
}
#[test]
fn version_2_on_the_gpu() {
    let d = scratch();
    for f in ["houdini.lut", "icc-test-2.pf", "icc-test-3.icm", "iridas_3d.itx", "nuke_3d.vf", "lut3d_arbitrary.csp", "logtolin_8to8.lut", "Test_12to16fp.lut"] {
        std::fs::copy(fixtures().join("files").join(f), d.join(f)).unwrap();
    }
    let transforms = [
        "!<GradingPrimaryTransform> {style: log, brightness: {rgb: [-10, 45, -5], master: 50}, contrast: {rgb: [0.9, 1.4, 0.7], master: 0.75}, gamma: {rgb: [1.1, 0.7, 1.05], master: 1.15}, saturation: 1.21, pivot: {contrast: -0.3, black: 0.05, white: 0.9}, clamp: {black: -0.05, white: 1.5}}",
        "!<GradingPrimaryTransform> {style: linear, exposure: {rgb: [0.5, -0.2, 0.4], master: -0.25}, offset: {rgb: [-0.03, 0.02, 0.1], master: -0.1}, contrast: {rgb: [0.9, 1.4, 0.7], master: 0.75}, pivot: {contrast: 0.5}, saturation: 1.33}",
        "!<GradingPrimaryTransform> {style: video, lift: {rgb: [0.05, -0.04, 0.02], master: 0.05}, gamma: {rgb: [0.9, 1.4, 0.7], master: 0.75}, gain: {rgb: [1.2, 1.1, 1.25], master: 0.8}, offset: {rgb: [-0.03, 0.02, 0.1], master: -0.1}, saturation: 1.2, direction: inverse}",
        "!<GradingToneTransform> {style: log, midtones: {rgb: [0.3, 1.0, 1.8], master: 1.2, center: 0.47, width: 0.6}, highlights: {rgb: [0.3, 1.0, 1.8], master: 1.4, start: -0.1, pivot: 0.9}, s_contrast: 1.8}",
        "!<GradingToneTransform> {style: video, shadows: {rgb: [0.3, 1, 1.79], master: 0.6, start: 0.8, pivot: -0.1}, whites: {rgb: [0.3, 1, 1.9], master: 0.6, start: -0.2, width: 1.4}}",
        "!<GradingToneTransform> {style: log, blacks: {rgb: [0.3, 1, 1.9], master: 0.6, start: 0.8, width: 0.9}, s_contrast: 0.3, direction: inverse}",
        "!<GradingToneTransform> {style: linear, midtones: {rgb: [0.3, 1.4, 1.8], master: 1, center: 1, width: 8}}",
        "!<FileTransform> {src: houdini.lut}",
        "!<FileTransform> {src: icc-test-3.icm, direction: inverse}",
        "!<FileTransform> {src: icc-test-2.pf}",
        "!<FileTransform> {src: iridas_3d.itx}",
        "!<FileTransform> {src: nuke_3d.vf}",
        "!<FileTransform> {src: lut3d_arbitrary.csp}",
        "!<FileTransform> {src: logtolin_8to8.lut}",
        "!<FileTransform> {src: Test_12to16fp.lut}",
    ];
    let mut t = "ocio_profile_version: 2.4\nroles: {default: a}\ncolorspaces:\n  - !<ColorSpace> {name: a}\n".to_string();
    for (i, k) in transforms.iter().enumerate() {
        t += &format!("  - !<ColorSpace>\n    name: b{i}\n    from_scene_reference: {k}\n");
    }
    let f = d.join("v2.ocio");
    std::fs::write(&f, t).unwrap();
    let cfg = Config::load(&f).unwrap();
    let mut bad = vec![];
    for (i, k) in transforms.iter().enumerate() {
        let c = cfg.convert("a", &format!("b{i}")).unwrap();
        let (got, told) = drawn(&px(), json!({"mode": "space", "from": "a", "to": format!("b{i}")}), f.to_str().unwrap());
        assert!(told.is_empty(), "{k}: {told:?}");
        for (p, g) in px().iter().zip(&got) {
            let want = c.apply(*p);
            if far(*g, want) > 1e-3 {
                bad.push(format!("{k}: {p:?} is {g:?}, not {want:?}"))
            }
        }
    }
    // a configuration that is built in, and an archive, through their views
    for (config, from, display, view) in [("ocio://studio-config-latest", "ACEScg", "sRGB - Display", "ACES 2.0 - SDR 100 nits (Rec.709)"), ("ocio://cg-config-v2.2.0_aces-v1.3_ocio-v2.4", "ACEScg", "sRGB - Display", "ACES 1.0 - SDR Video")] {
        let c = Config::open(config).unwrap().display(from, display, view, None).unwrap();
        let (got, told) = drawn(&px(), json!({"mode": "display", "from": from, "display": display, "view": view}), config);
        assert!(told.is_empty(), "{config}: {told:?}");
        for (p, g) in px().iter().zip(&got) {
            if far(*g, c.apply(*p)) > 2e-3 {
                bad.push(format!("{config}: {p:?} is {g:?}, not {:?}", c.apply(*p)))
            }
        }
    }
    let z = fixtures().join("context_test1/context_test1_linux.ocioz");
    let c = Config::open(z.to_str().unwrap()).unwrap().convert("lut3_cs", "reference").unwrap();
    let (got, told) = drawn(&px(), json!({"mode": "space", "from": "lut3_cs", "to": "reference"}), z.to_str().unwrap());
    assert!(told.is_empty(), "{told:?}");
    for (p, g) in px().iter().zip(&got) {
        if far(*g, c.apply(*p)) > 1e-3 || far(*g, p.map(|x| x * 3.0)) > 1e-3 {
            bad.push(format!("archive: {p:?} is {g:?}"))
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// A file that an effect names and that the configuration has (in its search path, though none of its transforms names it) is part of what a picture is: when
/// it changes the picture is another one. A configuration that is built in has no file: a picture of it is what it is, and is kept.
#[test]
fn what_an_effect_takes_of_the_configuration_is_part_of_the_picture() {
    let d = scratch().join("beside");
    std::fs::create_dir_all(d.join("luts")).unwrap();
    std::fs::write(d.join("config.ocio"), "ocio_profile_version: 2\nsearch_path: [luts]\nroles: {default: a}\ncolorspaces:\n  - !<ColorSpace> {name: a}\n").unwrap();
    let lut = d.join("luts/extra.cube");
    let write = |k: f32| std::fs::write(&lut, format!("LUT_3D_SIZE 2\n{}", (0..8).map(|i| format!("{} {} {}\n", (i & 1) as f32 * k, (i >> 1 & 1) as f32 * k, (i >> 2) as f32 * k)).collect::<String>())).unwrap();
    write(1.0);
    let of = |config: &str, fx: Value| {
        let mut s = Setup::space(16, 16, "rec709");
        s.clip.fx = vec![effect("ocio", fx)];
        s.p.color.ocio = config.into();
        let (p, q) = s.build();
        Plan::build(&p, &q, pn_base::Time::ZERO, &opts(16, 16)).identity()
    };
    let cfg = d.join("config.ocio").to_string_lossy().into_owned();
    let fx = json!({"mode": "file", "file": "extra.cube"});
    let a = of(&cfg, fx.clone()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3100));
    let b = of(&cfg, fx.clone()).unwrap();
    assert!(b.rested && b.key == a.key, "the same file, the same picture");
    write(0.5);
    std::thread::sleep(std::time::Duration::from_millis(700));
    let c = of(&cfg, fx.clone()).unwrap();
    assert!(c.key != a.key, "the file that the effect takes through the search path changed: the picture is another one");
    // built in: no file, kept as it is
    let fx = json!({"mode": "display", "from": "ACEScg", "display": "sRGB - Display", "view": "ACES 2.0 - SDR 100 nits (Rec.709)"});
    let x = of("ocio://studio-config-latest", fx.clone()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3100));
    let y = of("ocio://studio-config-latest", fx.clone()).unwrap();
    assert!(y.rested && y.key == x.key && of("ocio://cg-config-latest", fx).unwrap().key != x.key);
}
