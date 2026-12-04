//! OpenColorIO configurations as version 2 has them (cm-ocio): its grading transforms, archives (.ocioz), the configurations it has built in (`ocio://`)
//! and every kind of file of a FileTransform. The numbers are those of the tests of OpenColorIO 2.5.0 itself (tests/cpu, BSD-3-Clause, Copyright
//! Contributors to the OpenColorIO Project), named beside each; the archives of tests/ocio/v2 are its own (tests/data/files/configs).
use pn_color::ocio::{Chain, Config};
use std::path::{Path, PathBuf};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ocio/v2")
}
fn one(transform: &str) -> pn_base::Result<Chain> {
    let t = format!("ocio_profile_version: 2.4\nroles: {{default: a}}\ncolorspaces:\n  - !<ColorSpace> {{name: a}}\n  - !<ColorSpace>\n    name: b\n    from_scene_reference: {transform}\n");
    Config::parse(&t, &dir())?.convert("a", "b")
}
/// Pixels in, pixels out, as far apart as the tests of OpenColorIO allow (1e-5 of 1, relative above).
fn near(c: &Chain, input: &[[f64; 3]], want: &[[f64; 3]], limit: f64, what: &str) {
    for (a, w) in input.iter().zip(want) {
        let g = c.apply(*a);
        let d = (0..3).map(|i| (g[i] - w[i]).abs() / w[i].abs().max(1.0)).fold(0.0, f64::max);
        assert!(d <= limit, "{what}: {a:?} is {g:?}, OpenColorIO says {w:?} ({d:.2e})");
    }
}

// ------------------------------------------------------------------ GradingPrimaryTransform
/// tests/cpu/ops/gradingprimary/GradingPrimaryOpCPU_tests.cpp, TS1 (log), TS2 (lin), TS3 (video): forward, clamped, other pivots of black and white, and
/// the way back. (GradingRGBM there is red, green, blue, master.)
#[test]
fn grading_primary_as_opencolorio_has_it() {
    let input = [[0.1, 0.9, 1.2], [-0.4, 0.2, 1.2]];
    let log = "{rgb: [-10, 45, -5], master: 50}, contrast: {rgb: [0.9, 1.4, 0.7], master: 0.75}, gamma: {rgb: [1.1, 0.7, 1.05], master: 1.15}, saturation: 1.21";
    let cases: [(&str, &[[f64; 3]], &[[f64; 3]]); 9] = [
        (&format!("{{style: log, brightness: {log}, pivot: {{contrast: -0.3}}}}"), &input, &[[0.23327083, 1.77384381, 0.86027701], [-0.10117631, 0.79016840, 1.02051931]]),
        (&format!("{{style: log, brightness: {log}, pivot: {{contrast: -0.3}}, clamp: {{black: -0.05, white: 1.5}}}}"), &input, &[[0.23327083, 1.5, 0.86027701], [-0.05, 0.79016840, 1.02051931]]),
        (&format!("{{style: log, brightness: {log}, pivot: {{contrast: -0.3, black: 0.05, white: 0.9}}, clamp: {{black: -100, white: 100}}}}"), &input, &[[0.21137053, 1.82456972, 0.83339811], [-0.16370305, 0.81365125, 0.99945772]]),
        ("{style: linear, exposure: {rgb: [0.5, -0.2, 0.4], master: -0.25}, offset: {rgb: [-0.03, 0.02, 0.1], master: -0.1}, contrast: {rgb: [0.9, 1.4, 0.7], master: 0.75}, pivot: {contrast: 0.5}, saturation: 1.33}", &[[0.1, 0.9, 1.2], [-0.1, 0.9, 3.2]], &[[-0.24746465, 0.67575505, 0.64940625], [-0.50871492, 0.68002410, 1.19721858]]),
        ("{style: linear, exposure: {rgb: [0.5, -0.2, 0.4], master: -0.25}, offset: {rgb: [-0.03, 0.02, 0.1], master: -0.1}, contrast: {rgb: [0.9, 1.4, 0.7], master: 0.75}, pivot: {contrast: 0.5}, saturation: 1.33, clamp: {black: -0.4, white: 1.05}}", &[[0.1, 0.9, 1.2], [-0.1, 0.9, 3.2]], &[[-0.24746465, 0.67575505, 0.64940625], [-0.4, 0.68002410, 1.05]]),
        ("{style: video, lift: {rgb: [0.05, -0.04, 0.02], master: 0.05}, gamma: {rgb: [0.9, 1.4, 0.7], master: 0.75}, gain: {rgb: [1.2, 1.1, 1.25], master: 0.8}, offset: {rgb: [-0.03, 0.02, 0.1], master: -0.1}, saturation: 1.2}", &[[0.1, 0.9, 1.2], [-0.1, 0.9, 1.2]], &[[-0.10667760, 0.75643484, 1.53729499], [-0.17148458, 0.75881552, 1.53967567]]),
        ("{style: video, lift: {rgb: [0.05, -0.04, 0.02], master: 0.05}, gamma: {rgb: [0.9, 1.4, 0.7], master: 0.75}, gain: {rgb: [1.2, 1.1, 1.25], master: 0.8}, offset: {rgb: [-0.03, 0.02, 0.1], master: -0.1}, saturation: 1.2, clamp: {black: -0.15, white: 1.5}}", &[[0.1, 0.9, 1.2], [-0.1, 0.9, 1.2]], &[[-0.10667760, 0.75643484, 1.5], [-0.15, 0.75881552, 1.5]]),
        ("{style: video, lift: {rgb: [0.05, -0.04, 0.02], master: 0.05}, gamma: {rgb: [0.9, 1.4, 0.7], master: 0.75}, gain: {rgb: [1.2, 1.1, 1.25], master: 0.8}, offset: {rgb: [-0.03, 0.02, 0.1], master: -0.1}, saturation: 1.2, pivot: {black: 0.05, white: 0.9}, clamp: {black: -100, white: 100}}", &[[0.1, 0.9, 1.2], [-0.1, 0.9, 1.2]], &[[-0.06553329, 0.74984638, 1.67741281], [-0.14759934, 0.75286107, 1.68042750]]),
        ("{style: log}", &input, &input),
    ];
    for (i, (t, a, w)) in cases.iter().enumerate() {
        let c = one(&format!("!<GradingPrimaryTransform> {t}")).unwrap_or_else(|e| panic!("{i}: {e:#}"));
        near(&c, a, w, 2e-6, &format!("case {i}"));
        // the way back takes what came out to what went in (where nothing was held)
        if !t.contains("clamp: {black: -0.") {
            let back = one(&format!("!<GradingPrimaryTransform> {}, direction: inverse}}", &t[..t.len() - 1])).unwrap_or_else(|e| panic!("{i} back: {e:#}"));
            near(&back, w, a, 2e-5, &format!("case {i} back"));
        }
    }
    // what it says is held to what OpenColorIO allows
    for (t, why) in [("{style: log, gamma: {rgb: [0, 1, 1], master: 1}}", "gamma"), ("{style: linear, contrast: {rgb: [1, 1, 1], master: 0.001}}", "contrast"), ("{pivot: {black: 0.5, white: 0.5}}", "pivot"), ("{clamp: {black: 1, white: 0}}", "clamp"), ("{brightness: {rgb: [1, 2, 3]}}", "master"), ("{style: lin}", "style"), ("{exposur: {rgb: [1, 2, 3], master: 0}}", "exposur")] {
        let e = format!("{:#}", one(&format!("!<GradingPrimaryTransform> {t}")).unwrap_err());
        assert!(e.contains(why), "{t}: {e}");
    }
}

// ------------------------------------------------------------------ configurations built in
#[test]
fn built_in_configurations_by_their_names() {
    let all = pn_color::ocio::configs::ALL;
    assert_eq!(all.len(), 8);
    let mut views = 0;
    let mut refused = std::collections::BTreeSet::new();
    for name in all.iter().map(|c| c.0).chain(["default", "cg-config-latest", "studio-config-latest", "CG-Config-Latest"]) {
        let uri = format!("ocio://{name}");
        let c = Config::open(&uri).unwrap_or_else(|e| panic!("{uri}: {e:#}"));
        assert!(c.built_in() && c.files().is_empty(), "{uri}");
        assert_eq!(c.interchange(), Some("ACES2065-1"), "{uri}");
        let linear = c.roles.get("scene_linear").unwrap_or_else(|| panic!("{uri} has no scene_linear")).clone();
        // every space from the scene, every view of every display, every look
        for s in &c.spaces {
            let from = if s.display { c.xyz().unwrap().to_string() } else { linear.clone() };
            c.convert(&s.name, &from).unwrap_or_else(|e| panic!("{uri}: {} {e:#}", s.name));
            if let Err(e) = c.convert(&from, &s.name) {
                refused.insert(format!("{} {e:#}", s.name));
            }
        }
        for d in &c.displays {
            for v in &d.views {
                let k = c.display(&linear, &d.name, &v.name, None).unwrap_or_else(|e| panic!("{uri}: {} / {} {e:#}", d.name, v.name));
                let out = k.apply([0.18, 0.18, 0.18]);
                assert!(out.iter().all(|x| x.is_finite()), "{uri}: {} / {} gives {out:?}", d.name, v.name);
                views += 1
            }
        }
        for l in &c.looks {
            c.look(&linear, &linear, &l.name).unwrap_or_else(|e| panic!("{uri}: look {} {e:#}", l.name));
        }
    }
    println!("{views} views; refused {refused:#?}");
    // the latest is the one of ACES 2.0, and grey is grey on its display of Rec.709
    let c = Config::open("ocio://default").unwrap();
    assert_eq!(c.name, "cg-config-v4.0.0_aces-v2.0_ocio-v2.5");
    let e = format!("{:#}", Config::open("ocio://cg-config-v9").unwrap_err());
    assert!(e.contains("ocio://default") && e.contains("studio-config-v4.0.0_aces-v2.0_ocio-v2.5"), "{e}");
}

// ------------------------------------------------------------------ archives
/// The archives of OpenColorIO's own tests (OCIOZArchive_tests.cpp, context_test1): each matrix of a CLF multiplies by a number that says which file it is.
/// What the configuration's own environment says is what is used (SHOT is shot4; the process's variables are never read).
#[test]
fn archives_are_read_as_their_folders() {
    let folder = Config::open(dir().join("context_test1/config.ocio").to_str().unwrap()).unwrap();
    for z in ["context_test1_linux.ocioz", "context_test1_windows.ocioz"] {
        let path = dir().join("context_test1").join(z);
        let a = Config::open(path.to_str().unwrap()).unwrap_or_else(|e| panic!("{z}: {e:#}"));
        assert_eq!(a.files(), vec![path.clone()], "{z}: what a picture is named by is the archive");
        for (space, k) in [("shot1_lut1_cs", 10.0), ("shot2_lut1_cs", 20.0), ("shot2_lut2_cs", 2.0), ("lut3_cs", 3.0), ("lut_path_cs", 30.0), ("plain_lut1_cs", 40.0), ("SHOT_lut1_cs", 40.0), ("lut4_cs", 4.0), ("context_camera", 3.0)] {
            let c = a.convert(space, "reference").unwrap_or_else(|e| panic!("{z} {space}: {e:#}"));
            let f = folder.convert(space, "reference").unwrap();
            for v in [[0.1, 0.2, 0.3], [1.0, 0.5, 0.25]] {
                let (x, y) = (c.apply(v), f.apply(v));
                assert!((0..3).all(|i| (x[i] - v[i] * k).abs() < 1e-9 && (x[i] - y[i]).abs() < 1e-12), "{z} {space}: {v:?} is {x:?}, ×{k}");
            }
        }
        // the look and its CDL out of the archive
        let l = a.look("reference", "reference", "shot_look").unwrap();
        let m = folder.look("reference", "reference", "shot_look").unwrap();
        assert_eq!(l.apply([0.3, 0.4, 0.5]), m.apply([0.3, 0.4, 0.5]));
        assert_ne!(l.apply([0.3, 0.4, 0.5]), [0.3, 0.4, 0.5]);
    }
    for (z, why) in [("missing_config.ocioz", "config.ocio"), ("empty.ocioz", "config.ocio")] {
        let e = format!("{:#}", Config::open(dir().join(z).to_str().unwrap()).unwrap_err());
        assert!(e.contains(why), "{z}: {e}");
    }
    let c = Config::open(dir().join("config_missing_luts.ocioz").to_str().unwrap()).unwrap();
    let bad: Vec<String> = c.spaces.iter().filter_map(|s| c.convert(&s.name, &c.spaces[0].name).err()).map(|e| format!("{e:#}")).collect();
    assert!(!bad.is_empty() && bad.iter().all(|e| e.contains("not in the archive")), "{bad:?}");
}
/// Names inside lead nowhere outside: `..` beyond the top, absolute names. Any case, either slash; with a search path, only its folders are looked in.
#[test]
fn nothing_outside_of_an_archive() {
    let lut = "LUT_1D_SIZE 2\n0 0 0\n2 2 2\n";
    let config = |src: &str| format!("ocio_profile_version: 2\nsearch_path: [luts]\nroles: {{default: a}}\ncolorspaces:\n  - !<ColorSpace> {{name: a}}\n  - !<ColorSpace> {{name: b, from_scene_reference: !<FileTransform> {{src: '{src}'}}}}\n");
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/ocio-v2-test");
    std::fs::create_dir_all(&d).unwrap();
    for (src, ok) in [("x.cube", true), ("X.CUBE", true), ("..\\luts\\x.cube", true), ("./../luts/x.cube", true), ("../x.cube", false), ("/luts/x.cube", false), ("../../x.cube", false), ("../LUTS/x.cube", true), ("../../luts/x.cube", false)] {
        let z = pn_base::zip::write(&[("config.ocio".into(), config(src).into_bytes()), ("luts/x.cube".into(), lut.as_bytes().to_vec())]).unwrap();
        let f = d.join("t.ocioz");
        std::fs::write(&f, z).unwrap();
        let c = Config::open(f.to_str().unwrap()).unwrap();
        let r = c.convert("a", "b");
        assert_eq!(r.is_ok(), ok, "{src}: {r:?}");
        if ok {
            assert!((r.unwrap().apply([0.5; 3])[0] - 1.0).abs() < 1e-6, "{src}")
        }
    }
}

// ------------------------------------------------------------------ files of every kind that version 2 reads
/// A FileTransform of a file in `dir`, as a step from a to b.
fn file_in(dir: &Path, src: &str, more: &str) -> pn_base::Result<Chain> {
    let t = format!("ocio_profile_version: 2\nroles: {{default: a}}\ncolorspaces:\n  - !<ColorSpace> {{name: a}}\n  - !<ColorSpace>\n    name: b\n    from_scene_reference: !<FileTransform> {{src: '{src}'{more}}}\n");
    Config::parse(&t, dir)?.convert("a", "b")
}
fn files() -> PathBuf {
    dir().join("files")
}
fn scratch() -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/ocio-v2-files");
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// The files of OpenColorIO's tests (tests/data/files) and some written here, each through the transform it makes: what the test of OpenColorIO says of it,
/// or what its numbers are by hand.
#[test]
fn every_kind_of_file_of_version_2() {
    let x = [[0.1, 0.2, 0.3], [0.0, 0.5, 1.0], [0.25, 0.75, 0.05]];
    let twice: Vec<[f64; 3]> = x.iter().map(|v| v.map(|c| 2.0 * c)).collect();
    // Iridas .itx: a cube of two whose corners are twice what they are (iridas_3d.itx)
    near(&file_in(&files(), "iridas_3d.itx", "").unwrap(), &x, &twice, 1e-6, "itx");
    // Nuke .vf: the matrix of the grid (twice, as FileFormatVF_tests.cpp says: 2.0 on its diagonal), then a cube blue fastest of twice (nuke_3d.vf)
    let vf: Vec<[f64; 3]> = x.iter().map(|v| v.map(|c| 2.0 * (2.0 * c).min(1.0))).collect();
    near(&file_in(&files(), "nuke_3d.vf", "").unwrap(), &x, &vf, 1e-6, "vf");
    // Cinespace .csp: a prelut that does nothing and a cube of 0.1 to 1.1 (lut3d_arbitrary.csp)
    let plus: Vec<[f64; 3]> = x.iter().map(|v| v.map(|c| c + 0.1)).collect();
    near(&file_in(&files(), "lut3d_arbitrary.csp", "").unwrap(), &x, &plus, 1e-6, "csp");
    // FileFormatCSP_tests.cpp simple_1d: preluts of two, six and three points that double, then tables of six
    let d = scratch();
    std::fs::write(d.join("simple.csp"), "CSPLUTV100\n1D\n\nBEGIN METADATA\nfoobar\nEND METADATA\n\n2\n0.0 1.0\n0.0 2.0\n6\n0.0 0.2 0.4 0.6 0.8 1.0\n0.0 0.4 0.8 1.2 1.6 2.0\n3\n0.0 0.1 1.0\n0.0 0.2 2.0\n\n6\n0.0 0.0 0.0\n0.2 0.3 0.1\n0.4 0.5 0.2\n0.5 0.6 0.3\n0.6 0.8 0.4\n1.0 0.9 0.5\n").unwrap();
    near(&file_in(&d, "simple.csp", "").unwrap(), &[[0.25; 3], [0.05; 3]], &[[0.45, 0.55, 0.25], [0.1, 0.15, 0.05]], 2e-5, "csp 1D");
    // complete_3d: a prelut of ten points (x ^ 1/2.6, as OpenColorIO bakes it) and a cube of 0.1 + its input: at its points, 0.1 + where they go
    let xs = [0.0, 0.003303, 0.020028, 0.057476, 0.121430, 0.216916, 0.348468, 0.520265, 0.736213, 1.0];
    let ys = [0.0, 0.111111, 0.222222, 0.333333, 0.444444, 0.555556, 0.666667, 0.777778, 0.888889, 1.0];
    let row = |v: &[f64]| v.iter().map(|x| format!("{x:.6}")).collect::<Vec<_>>().join(" ");
    let pre = format!("10\n{}\n{}\n", row(&xs), row(&ys));
    std::fs::write(d.join("baked.csp"), format!("CSPLUTV100\n3D\n\n{pre}{pre}{pre}\n2 2 2\n0.1 0.1 0.1\n1.1 0.1 0.1\n0.1 1.1 0.1\n1.1 1.1 0.1\n0.1 0.1 1.1\n1.1 0.1 1.1\n0.1 1.1 1.1\n1.1 1.1 1.1\n")).unwrap();
    let c = file_in(&d, "baked.csp", "").unwrap();
    near(&c, &xs.map(|v| [v; 3]), &ys.map(|v| [v + 0.1; 3]), 1e-4, "csp prelut");
    // between its points it is the curve of Cinespace, not a line: x ^ (1/2.6) within what ten points hold
    let mid = c.apply([0.4; 3])[0] - 0.1;
    assert!((mid - 0.4f64.powf(1.0 / 2.6)).abs() < 3e-3 && (mid - (0.666667 + (0.4 - 0.348468) / (0.520265 - 0.348468) * 0.111111)).abs() > 1e-3, "csp between its points: {mid}");
    // Iridas .look: a cube of two of twice, in hexadecimal (as FileFormatIridasLook.cpp reads it)
    let hex: String = (0..8).flat_map(|i| [i & 1, i >> 1 & 1, i >> 2 & 1]).map(|k| (2.0f32 * k as f32).to_le_bytes().iter().map(|b| format!("{b:02X}")).collect::<String>()).collect();
    std::fs::write(d.join("twice.look"), format!("<?xml version=\"1.0\" ?>\n<look>\n  <shaders><base></base></shaders>\n  <LUT>\n    <size>\"2\"</size>\n    <data>\"\n      {}\n      {}\"\n    </data>\n  </LUT>\n</look>\n", &hex[..96], &hex[96..])).unwrap();
    near(&file_in(&d, "twice.look", "").unwrap(), &x, &twice, 1e-6, "look");
    // Truelight .cub: an input table in places of a cube of three (0, 0.5, 2: 0, 0.25, 1 of it) and a cube of twice, red fastest
    let cube: String = (0..27).map(|i| format!("{} {} {}\n", i % 3, i / 3 % 3, i / 9)).collect();
    std::fs::write(d.join("square.cub"), format!("# Truelight Cube v2.0\n# iDims 3\n# oDims 3\n# width 3 3 3\n# lutLength 3\n# InputLUT\n0 0 0\n0.5 0.5 0.5\n2 2 2\n# Cube\n{cube}# end\n")).unwrap();
    let sq: Vec<[f64; 3]> = x.iter().map(|v| v.map(|c| 2.0 * if c < 0.5 { c * 0.5 } else { 0.25 + (c - 0.5) * 1.5 })).collect();
    near(&file_in(&d, "square.cub", "").unwrap(), &x, &sq, 1e-6, "cub");
    // Houdini, type C (houdini.lut, 1024 values from 0 to 1): at every value, the value
    let text = std::fs::read_to_string(files().join("houdini.lut")).unwrap();
    let values: Vec<f64> = text.split_once("RGB {").unwrap().1.split('}').next().unwrap().split_whitespace().map(|v| v.parse().unwrap()).collect();
    assert_eq!(values.len(), 1024);
    let c = file_in(&files(), "houdini.lut", "").unwrap();
    for k in [0usize, 1, 100, 511, 777, 1023] {
        let v = c.apply([k as f64 / 1023.0; 3]);
        assert!((v[0] - values[k]).abs() < 1e-6 && v[0] == v[2], "houdini {k}: {v:?}, {}", values[k]);
    }
    // Houdini 3D+1D: From 0 2, a prelut 0, 0.25, 1 over it, a cube of twice
    std::fs::write(d.join("pre.hdl"), "Version 3\nFormat any\nType 3D+1D\nFrom 0.0 2.0\nTo 0.0 1.0\nBlack 0\nWhite 1\nLength 2 3\nLUT:\nPre {\n 0 0.25 1\n}\n{\n 0 0 0\n 2 0 0\n 0 2 0\n 2 2 0\n 0 0 2\n 2 0 2\n 0 2 2\n 2 2 2\n}\n").unwrap();
    near(&file_in(&d, "pre.hdl", "").unwrap(), &[[0.5, 1.0, 1.5]], &[[0.25, 0.5, 1.25]], 1e-6, "hdl 3D+1D");
    // Discreet: logtolin_8to8.lut against the samples of FileFormatDiscreet1DL_tests.cpp (test_lut1d_8i_8i: every 13th value of the table, times 255)
    let samples = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 3.0, 6.0, 9.0, 12.0, 15.0, 18.0, 22.0, 25.0, 30.0, 33.0, 37.0, 43.0, 48.0, 52.0, 59.0, 64.0, 70.0, 78.0, 85.0, 92.0, 101.0, 109.0, 117.0, 129.0, 138.0, 148.0, 161.0, 173.0, 185.0, 201.0, 214.0, 229.0, 248.0, 255.0, 255.0, 255.0, 255.0, 255.0, 255.0, 255.0, 255.0, 255.0, 255.0, 255.0, 255.0, 255.0, 255.0, 255.0, 255.0, 255.0, 255.0, 255.0, 255.0];
    let c = file_in(&files(), "logtolin_8to8.lut", "").unwrap();
    for (k, want) in samples.iter().enumerate() {
        let (entry, ch) = (13 * k / 3, 13 * k % 3);
        let v = c.apply([entry as f64 / 255.0; 3]);
        assert!((v[ch] * 255.0 - want).abs() < 1e-3, "8to8 sample {k}: {} for {want}", v[ch] * 255.0);
    }
    // Test_12to16fp.lut: halves out (test_lut1d_12i_16f: every 207th value, its bits)
    let bits = [0u16, 12546, 13171, 13491, 13705, 13898, 14074, 14238, 14365, 14438, 14507, 14574, 14638, 14700, 14760, 14818, 14875, 14930, 14983, 15037, 15094, 15156, 15222, 15294, 15366, 15408, 15453, 15501, 15553, 15609, 15669, 15733, 15802, 15876, 15954, 16038, 16128, 16224, 16327, 16410, 16468, 16530, 16596, 16667, 16741, 16821, 16905, 16995, 17090, 17191, 17298, 17410, 17470, 17534, 17602, 17673, 17749, 17829, 17914, 18003];
    let c = file_in(&files(), "Test_12to16fp.lut", "").unwrap();
    for (k, b) in bits.iter().enumerate() {
        let (entry, ch) = (207 * k / 3, 207 * k % 3);
        let v = c.apply([entry as f64 / 4095.0; 3]);
        assert!((v[ch] - unhalf(*b)).abs() <= unhalf(*b).abs() * 1e-6, "12to16fp sample {k}: {} for {}", v[ch], unhalf(*b));
    }
    // a table over every half float (its length is 65,536), to 12 bits by its name: what a half is, held between 0 and 1
    let mut t = String::from("LUT: 1 65536\n");
    for h in 0..=65535u16 {
        let v = unhalf(h);
        t += &format!("{}\n", (v.clamp(0.0, 1.0) * 4095.0).round() as u32)
    }
    std::fs::write(d.join("x_16fpto12.lut"), t).unwrap();
    let c = file_in(&d, "x_16fpto12.lut", "").unwrap();
    near(&c, &[[0.5, 0.25, 1.5], [-2.0, 0.0, 0.7]], &[[0.5, 0.25, 1.0], [0.0, 0.0, (0.7f64 * 4095.0).round() / 4095.0]], 2e-4, "16fpto12");
    // ICC: FileFormatICC_tests.cpp test_apply, the way from the codes (inverse) and back (forward), of a table (icc-test-3.icm) and of a gamma (icc-test-2.pf)
    let codes = [[-0.1, 0.0, 0.3], [0.4, 0.5, 0.6], [0.7, 1.0, 1.9]];
    let held = [[0.0, 0.0, 0.3], [0.4, 0.5, 0.6], [0.7, 1.0, 1.0]];
    for (f, xyz, back) in [("icc-test-3.icm", [[0.013221, 0.005287, 0.069636], [0.188847, 0.204323, 0.330955], [0.722887, 0.882591, 1.078655]], 2e-5), ("icc-test-2.pf", [[0.012437, 0.004702, 0.070333], [0.188392, 0.206965, 0.343595], [0.693246, 0.863199, 1.07867]], 2e-4)] {
        let inv = file_in(&files(), f, ", direction: inverse").unwrap();
        near(&inv, &codes, &xyz, 2e-5, f);
        // (what it made, not the six places of the test, goes back: a gamma near black is steep)
        let fwd = file_in(&files(), f, "").unwrap();
        let made: Vec<[f64; 3]> = codes.iter().map(|c| inv.apply(*c)).collect();
        near(&fwd, &made, &held, back, &format!("{f} back"));
    }
    // what is not read says so by its name, and lists what is
    std::fs::write(d.join("x.abc"), "1").unwrap();
    let e = format!("{:#}", file_in(&d, "x.abc", "").unwrap_err());
    assert!(e.contains(".abc") && ["csp", "cub", "hdl", "icc", "icm", "pf", "itx", "look", "lut", "vf", "cube", "3dl", "spimtx", "cdl"].iter().all(|k| e.contains(k)), "{e}");
    std::fs::write(d.join("x.lut"), "nothing\n").unwrap();
    let e = format!("{:#}", file_in(&d, "x.lut", "").unwrap_err());
    assert!(e.contains("Discreet") && e.contains("Houdini"), "{e}");
}
/// A half float as a number.
fn unhalf(h: u16) -> f64 {
    let (s, e, m) = ((h >> 15) as i32, ((h >> 10) & 31) as i32, (h & 1023) as f64);
    let v = match e {
        0 => m * 2f64.powi(-24),
        31 => if m == 0.0 { f64::INFINITY } else { f64::NAN },
        _ => (1.0 + m / 1024.0) * 2f64.powi(e - 15),
    };
    if s == 1 { -v } else { v }
}

// ------------------------------------------------------------------ GradingToneTransform
/// tests/cpu/ops/gradingtone/GradingToneOpCPU_tests.cpp, TS1 to TS7 (midtones, highlights, shadows, whites, blacks, the contrast of an S of two strengths,
/// midtones of linear light), forward and back; and nothing at all where every value is 1.
#[test]
fn grading_tone_as_opencolorio_has_it() {
    let cases: [(&str, [[f64; 3]; 3], [[f64; 3]; 3]); 8] = [
        ("{style: log, midtones: {rgb: [0.3, 1.0, 1.8], master: 1.2, center: 0.47, width: 0.6}}", [[0.1, -0.4, 0.9], [0.3, 0.6, 0.7], [0.8, 2.2, 0.5]], [[0.09440361, -0.4, 0.90645507], [0.23564218, 0.62838000, 0.76080927], [0.78783701, 2.2, 0.67159981]]),
        ("{style: log, highlights: {rgb: [0.3, 1.0, 1.8], master: 1.4, start: -0.1, pivot: 0.9}}", [[0.8, 0.2, -0.05], [-0.4, 0.7, 0.8], [0.5, 1.0, 2.2]], [[0.75833820, 0.218, -0.04847980], [-0.4, 0.756, 0.88018560], [0.46114011, 0.96, 1.056]]),
        ("{style: video, shadows: {rgb: [0.3, 1, 1.79], master: 0.6, start: 0.8, pivot: -0.1}}", [[-0.05, -0.3, -0.05], [0.2, 0.2, 0.1], [0.5, 1.2, 0.4]], [[-0.08903600, -0.22, -0.0101064], [0.04235, 0.14, 0.158287734], [0.44006111, 1.2, 0.426106364]]),
        ("{style: video, whites: {rgb: [0.3, 1, 1.9], master: 0.6, start: -0.2, width: 1.4}}", [[0.9, -0.4, 0.8], [1.2, 0.8, 1.0], [8.0, 4.0, 2.0]], [[0.50664196, -0.4, 0.85713846], [0.5917, 0.65714286, 1.11661389], [1.85, 2.6, 17.73099488]]),
        ("{style: log, blacks: {rgb: [0.3, 1, 1.9], master: 0.6, start: 0.8, width: 0.9}}", [[-0.05, -0.5, -0.2], [0.05, 0.0, -0.05], [0.4, 1.2, 0.4]], [[-0.88574485, -0.99166667, 0.23906196], [-0.50105701, -0.16583916, 0.25926968], [0.30488108, 1.2, 0.45937302]]),
        ("{style: log, s_contrast: 1.8}", [[0.15, 0.3, 0.42], [-0.1, 0.6, 1.2], [0.8, 0.0, 1.0]], [[0.0525, 0.15283050, 0.45714286], [-0.035, 0.83910667, 1.07], [0.93, 0.0, 1.0]]),
        ("{style: log, s_contrast: 0.3}", [[0.04, 0.3, 0.15], [-0.1, 0.6, 1.2], [0.8, 0.0, 1.0]], [[0.08050314, 0.3503125, 0.26213396], [-0.20125786, 0.499375, 1.40251572], [0.63561388, 0.0, 1.0]]),
        ("{style: linear, midtones: {rgb: [0.3, 1.4, 1.8], master: 1, center: 1, width: 8}}", [[0.1, -0.1, 0.9], [0.3, 0.6, 0.7], [0.8, 1.5, 0.05]], [[0.04102994, -0.1, 3.07542735], [0.08530666, 1.195693, 2.65221218], [0.2608038, 2.37429354, 0.08896667]]),
    ];
    for (t, a, w) in cases {
        let c = one(&format!("!<GradingToneTransform> {t}")).unwrap_or_else(|e| panic!("{t}: {e:#}"));
        near(&c, &a, &w, 2e-5, t);
        let back = one(&format!("!<GradingToneTransform> {}, direction: inverse}}", &t[..t.len() - 1])).unwrap_or_else(|e| panic!("{t} back: {e:#}"));
        near(&back, &w, &a, 2e-5, &format!("{t} back"));
    }
    // what goes beyond the largest half float is held there (ClampMaxRGB)
    let c = one("!<GradingToneTransform> {style: log, s_contrast: 1.8}").unwrap();
    let v = c.apply([2e5, 3e5, 1e5]);
    assert!(v[..2] == [65504.0, 65504.0] && v[2] < 65504.0, "{v:?}");
    for style in ["log", "linear", "video"] {
        assert!(one(&format!("!<GradingToneTransform> {{style: {style}}}")).unwrap().identity(), "{style}");
    }
    for (t, why) in [("{blacks: {rgb: [2, 1, 1], master: 1, start: 0.4, width: 0.4}}", "blacks"), ("{shadows: {rgb: [1, 1, 1], master: 0.1, start: 0.5, pivot: 0}}", "shadows"), ("{s_contrast: 2}", "s_contrast"), ("{midtones: {rgb: [1, 1, 1], master: 1, start: 0.4, width: 0.6}}", "no 'start'"), ("{highlights: {rgb: [1, 1, 1], master: 1.2, start: 1, pivot: 1}}", "highlights")] {
        let e = format!("{:#}", one(&format!("!<GradingToneTransform> {t}")).unwrap_err());
        assert!(e.contains(why), "{t}: {e}");
    }
}

// ------------------------------------------------------------------ GradingHueCurveTransform
/// tests/cpu/ops/gradinghuecurve/GradingHueCurveOpCPU_tests.cpp of OpenColorIO 2.5.0: log_identity, hh_hfx_curves, log_all_curves, lin_all_curves and
/// bypass_rgbtohsy, forward and back (2e-5 there); video by hand from GradingHueCurveOpCPU.cpp and applyRGBToHSY / applyHSYToRGB: a sat-lum of 1 + s
/// shifts luma by 0.1 s, and s is 1.25 of the sum of how far each channel is from luma (4 for log), so every channel goes up by 0.125 of that sum (0.4).
#[test]
fn grading_hue_curves_as_opencolorio_has_them() {
    let pts = |v: &[f64]| format!("{{control_points: [{}]}}", v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", "));
    let hh = pts(&[0.05, 0.15, 0.2, 0.3, 0.35, 0.4, 0.45, 0.45, 0.6, 0.7, 0.8, 0.85]);
    let hfx = pts(&[0.2, 0.05, 0.4, -0.09, 0.6, -0.2, 0.8, 0.05, 0.99, -0.02]);
    let (hs, hl) = (pts(&[-0.1, 1.2, 0.2, 0.7, 0.4, 1.5, 0.5, 0.5, 0.6, 1.4, 0.8, 0.7]), pts(&[0.1, 1.5, 0.2, 0.7, 0.4, 1.4, 0.5, 0.8, 0.8, 0.5]));
    let (ss, sl) = (pts(&[0.0, 0.1, 0.5, 0.45, 1.0, 1.1]), pts(&[0.0, 1.2, 0.6, 0.8, 0.9, 1.1]));
    let identity = format!(
        "{{style: log, hue_hue: {}, hue_sat: {}, hue_lum: {}, lum_sat: {}, sat_sat: {}, lum_lum: {}, sat_lum: {}, hue_fx: {}}}",
        pts(&[0.0, 0.0, 0.1, 0.1, 0.2, 0.2, 0.4, 0.4, 0.6, 0.6, 0.8, 0.8]),
        pts(&[0.0, 1.0, 0.1, 1.0, 0.2, 1.0, 0.4, 1.0, 0.6, 1.0, 0.8, 1.0]),
        pts(&[0.0, 1.0, 0.1, 1.0, 0.2, 1.0, 0.4, 1.0, 0.6, 1.0, 0.8, 1.0]),
        pts(&[0.0, 1.0, 1.0, 1.0]),
        pts(&[0.0, 0.0, 0.25, 0.25, 1.0, 1.0]),
        pts(&[0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 1.0, 1.0]),
        pts(&[0.0, 1.0, 0.25, 1.0, 0.5, 1.0, 1.0, 1.0]),
        pts(&[0.0, 0.0, 0.1, 0.0, 0.2, 0.0, 0.4, 0.0, 0.6, 0.0, 0.8, 0.0])
    );
    let v: [f64; 3] = [0.6, 0.3, 0.1];
    let y = 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2];
    let far: f64 = v.iter().map(|c| (c - y).abs()).sum();
    let cases: Vec<(String, Vec<[f64; 3]>, Vec<[f64; 3]>)> = vec![
        (identity, vec![[-0.2, 0.2, 0.5], [0.8, 1.0, 2.0]], vec![[-0.2, 0.2, 0.5], [0.8, 1.0, 2.0]]),
        (
            format!("{{style: log, hue_hue: {hh}, hue_fx: {hfx}}}"),
            vec![[0.1, 0.5, 0.7], [0.6, 0.9, 0.8], [0.4, 0.35, 0.3], [0.0, 0.0, 0.0]],
            vec![[0.3984785676, 0.3790940642, 1.0187726020], [0.6117081642, 0.8883015513, 0.8814064860], [0.3847683966, 0.3567464352, 0.2780219615], [0.0, 0.0, 0.0]],
        ),
        (
            format!("{{style: log, hue_hue: {hh}, hue_sat: {hs}, hue_lum: {hl}, lum_sat: {}, sat_sat: {ss}, lum_lum: {}, sat_lum: {sl}, hue_fx: {hfx}}}", pts(&[0.05, 1.5, 0.5, 0.9, 1.1, 1.4]), pts(&[-0.02, -0.04, 0.2, 0.1, 0.8, 0.95, 1.1, 1.2])),
            vec![[0.1, 0.5, 0.7], [0.6, 0.9, 0.8], [0.4, 0.35, 0.3], [0.4, -0.2, -0.05], [0.0, 0.0, 0.0]],
            vec![[0.651269494808, 0.630018105394, 1.331314732772], [0.787401154155, 1.286561695129, 1.274118545611], [0.317389674917, 0.297787779440, 0.242718507572], [0.830653473122, 0.449246419743, -0.173027078802], [0.004989255546, -0.033773428950, -0.019725339077]],
        ),
        (
            format!("{{style: linear, hue_hue: {hh}, hue_sat: {hs}, hue_lum: {hl}, lum_sat: {}, sat_sat: {ss}, lum_lum: {}, sat_lum: {sl}, hue_fx: {hfx}}}", pts(&[-6.0, 0.9, -3.0, 0.8, 0.0, 1.2, 2.0, 1.0, 4.0, 0.6, 6.0, 0.55]), pts(&[-8.0, -7.0, -2.0, -3.0, 2.0, 3.5, 8.0, 7.0])),
            vec![[0.1, 0.5, 0.7], [0.6, 0.9, 0.8], [2.4, 2.35, 2.3], [0.4, 0.2, -0.05], [0.0, 0.0, 0.0]],
            vec![[0.527229344453, 0.490778616791, 1.693653961874], [1.253512415394, 2.240034381083, 2.215442212203], [6.983003751281, 6.772174817271, 6.179875164501], [0.527554073346, 0.360480028655, -0.135388205576], [0.011308048228, -0.001711436982, 0.003006990049]],
        ),
        (format!("{{style: log, hsy_transform: none, sat_sat: {}}}", pts(&[0.0, 0.0, 0.4, 0.8, 1.0, 1.0])), vec![[0.2, 0.2, -0.1], [0.1, 0.4, 2.0]], vec![[0.2, 0.4475418, -0.1], [0.1, 0.8, 2.0]]),
        (format!("{{style: video, sat_lum: {}}}", pts(&[0.0, 1.0, 1.0, 2.0])), vec![v], vec![v.map(|c| c + 0.125 * far)]),
        (format!("{{style: log, sat_lum: {}}}", pts(&[0.0, 1.0, 1.0, 2.0])), vec![v], vec![v.map(|c| c + 0.4 * far)]),
    ];
    for (t, a, w) in &cases {
        let c = one(&format!("!<GradingHueCurveTransform> {t}")).unwrap_or_else(|e| panic!("{t}: {e:#}"));
        near(&c, a, w, 2e-5, t);
        let back = one(&format!("!<GradingHueCurveTransform> {}, direction: inverse}}", &t[..t.len() - 1])).unwrap_or_else(|e| panic!("{t} back: {e:#}"));
        near(&back, w, a, 2e-5, &format!("{t} back"));
        // (and the way back of the chain itself, as a view turned round has it)
        near(&c.inverse().unwrap(), w, a, 2e-5, &format!("{t} turned"));
    }
    // by hand from GradingHueCurveOpCPU.cpp: where only saturation is bent (sat-sat), luma goes through the logarithm of linear light and back, and every
    // style keeps it (applyHSYToRGB makes the luma it is given); about the break of that logarithm (0.0041) and above it
    for style in ["log", "linear", "video"] {
        let t = format!("!<GradingHueCurveTransform> {{style: {style}, sat_sat: {}}}", pts(&[0.0, 0.0, 0.5, 0.7, 2.0, 2.0]));
        for dir in ["", ", direction: inverse"] {
            let c = one(&format!("{}{dir}}}", &t[..t.len() - 1])).unwrap();
            for v in [[0.004, 0.0035, 0.006], [0.0052, 0.0049, 0.0031], [0.003, 0.0058, 0.0044], [0.6, 0.2, 0.1]] {
                let (o, y) = (c.apply(v), |v: [f64; 3]| 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]);
                assert!((y(o) - y(v)).abs() < 1e-12 && (o[0] - v[0]).abs() > 1e-6, "{style}{dir}: {v:?} is {o:?}");
            }
        }
    }
    // every curve the identity of its kind is no step at all (isNoOp), of every style
    assert!(one(&format!("!<GradingHueCurveTransform> {}", cases[0].0)).unwrap().identity());
    for style in ["log", "linear", "video"] {
        assert!(one(&format!("!<GradingHueCurveTransform> {{style: {style}}}")).unwrap().identity(), "{style}");
    }
}

// ------------------------------------------------------------------ the way back of a table over half floats
/// BuiltinTransform ADX10_to_ACES2065-1 and ADX16_to_ACES2065-1: tests/cpu/transforms/BuiltinTransform_tests.cpp of OpenColorIO 2.5.0 gives one pixel of
/// each forward (1e-6 there); the way back (into ADX, a table over every half float turned round as OpenColorIO's Lut1DOpCPU.cpp, FindLutInvHalf, does)
/// takes it to where it came from. Then 3000 codes there and back, and 3000 colours of ACES back and there; and the ADX spaces of every Studio
/// configuration, both ways.
#[test]
fn into_adx_and_out_of_it() {
    let x = std::cell::Cell::new(0x7f4a_7c15u32);
    let r = |lo: f64, hi: f64| {
        let mut y = x.get();
        y ^= y << 13;
        y ^= y >> 17;
        y ^= y << 5;
        x.set(y);
        lo + (hi - lo) * (y as f64 / u32::MAX as f64)
    };
    let off = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| (a[i] - b[i]).abs() / b[i].abs().max(1e-3)).fold(0.0, f64::max);
    for (style, a, w, top) in [("ADX10_to_ACES2065-1", [0.5, 0.4, 0.3], [0.210518101020, 0.148655364394, 0.085189053481], 1.0), ("ADX16_to_ACES2065-1", [0.125, 0.1, 0.075], [0.211320835792, 0.149169650771, 0.085452970479], 0.25)] {
        let f = one(&format!("!<BuiltinTransform> {{style: {style}}}")).unwrap();
        let b = one(&format!("!<BuiltinTransform> {{style: {style}, direction: inverse}}")).unwrap_or_else(|e| panic!("{style} back: {e:#}"));
        near(&f, &[a], &[w], 1e-6, style);
        near(&b, &[w], &[a], 1e-6, &format!("{style} back"));
        let (mut worst, mut worst_aces) = (0.0f64, 0.0f64);
        for _ in 0..3000 {
            let v = [r(0.1, 0.9) * top, r(0.1, 0.9) * top, r(0.1, 0.9) * top];
            worst = worst.max(off(b.apply(f.apply(v)), v));
            // (colours that film holds: about a grey, of a stop below 0.002 to above 8)
            let g = r(0.002, 8.0);
            let e = [g * r(0.7, 1.3), g * r(0.7, 1.3), g * r(0.7, 1.3)];
            worst_aces = worst_aces.max(off(f.apply(b.apply(e)), e));
        }
        println!("{style}: there and back {worst:.1e}, back and there {worst_aces:.1e}");
        // (where the table is flat in single floats, about no density at all, a value goes to where the flat begins: within 1e-7)
        assert!(worst < 1e-6 && worst_aces < 1e-6, "{style}: {worst:.1e} {worst_aces:.1e}");
    }
    // OpenColorIO's own way back (tests/ocio/reference.json: PyOpenColorIO 2.5.0 run as a black box, its processor as it is by default, which samples this
    // way back at every half and draws lines between) of what its way there made of 24 codes, where it finds them again: not where the way there held them
    // at an end of the table (most of ADX16 above 0.48), nor where a channel is lost among the others in the 7 digits the reference keeps (within 1e-4)
    let r: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ocio/reference.json")).unwrap()).unwrap();
    let colours = |v: &serde_json::Value| -> Vec<[f64; 3]> { v.as_array().unwrap().iter().map(|c| std::array::from_fn(|i| c[i].as_f64().unwrap())).collect() };
    let codes = colours(&r["code"]);
    for (style, least) in [("ADX10_to_ACES2065-1", 20), ("ADX16_to_ACES2065-1", 3)] {
        let b = one(&format!("!<BuiltinTransform> {{style: {style}, direction: inverse}}")).unwrap();
        let (there, back) = (colours(&r["builtins"][style][1]), colours(&r["inverse"][style]));
        let found: Vec<_> = there.iter().zip(&back).zip(&codes).filter(|((_, w), c)| (0..3).all(|i| (w[i] - c[i]).abs() < 1e-4)).collect();
        let apart = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f64::max);
        let worst = found.iter().map(|((t, w), _)| apart(b.apply(**t), **w)).fold(0.0, f64::max);
        let mine = found.iter().map(|((t, _), c)| apart(b.apply(**t), **c)).fold(0.0, f64::max);
        println!("{style}: OpenColorIO's way back finds {} of {} codes; this one is {worst:.1e} from it, {mine:.1e} from the codes", found.len(), there.len());
        assert!(found.len() >= least && worst < 2e-5 && mine < 1e-4, "{style}: {} found, {worst:.1e}, {mine:.1e}", found.len());
    }
    for (name, _) in pn_color::ocio::configs::ALL.iter().filter(|n| n.0.starts_with("studio")) {
        let s = Config::open(&format!("ocio://{name}")).unwrap();
        let linear = s.roles.get("scene_linear").unwrap().clone();
        let adx: Vec<String> = s.spaces.iter().filter(|x| x.name.to_lowercase().contains("adx")).map(|x| x.name.clone()).collect();
        assert_eq!(adx.len(), 2, "{name}: {adx:?}");
        for n in &adx {
            let (into, out) = (s.convert(&linear, n).unwrap_or_else(|e| panic!("{name} into {n}: {e:#}")), s.convert(n, &linear).unwrap());
            let v = [0.18, 0.05, 0.6];
            assert!(off(out.apply(into.apply(v)), v) < 1e-9, "{name} {n}: {:?}", out.apply(into.apply(v)));
        }
    }
}
/// The way back of tables over every half float as OpenColorIO's own test files have them: lut1d_hd_16f_16i_1chan.ctf of tests/data/files (Lustre's
/// log_default.fclut: every half of zero and above to its own code of 16 bits) takes every one of them back to itself, losslessly
/// (Lut1DOpCPU_tests.cpp, lut_1d_inv_half_fclut). And a table written here that rises in red, falls in green and rises in blue, with flat ends and
/// values below zero (as lut1d_halfdom.ctf, lut_1d_inv_half_ctf): what lies between flat ends goes back to itself; a flat end goes back to where it begins,
/// the nearest the middle of the table, and so does a flat start (blue about zero) to where it ends (Lut1DOpData::initializeFromForward).
#[test]
fn tables_over_half_floats_turned_round() {
    let f = file_in(&files(), "lut1d_hd_16f_16i_1chan.ctf", "").unwrap();
    let b = file_in(&files(), "lut1d_hd_16f_16i_1chan.ctf", ", direction: inverse").unwrap();
    let mut wrong = vec![];
    for h in 0..31744u16 {
        let x = unhalf(h);
        let back = b.apply(f.apply([x; 3]));
        if back != [x; 3] {
            wrong.push((h, x, back))
        }
    }
    assert!(wrong.is_empty(), "{} of 31744 halves are not themselves: {:?}", wrong.len(), &wrong[..wrong.len().min(5)]);
    let d = scratch();
    let curve = |x: f64| [x.clamp(-0.1, 50.0) * 2.0 + 0.3, -x.clamp(-20.0, 20.0), if x.abs() < 1e-3 { 0.0 } else { x * x.abs().min(1e4) }];
    let mut rows = String::new();
    for h in 0..=u16::MAX {
        let x = unhalf(h);
        let v = if x.is_finite() { curve(x) } else { [0.0; 3] };
        rows += &format!("{:.9e} {:.9e} {:.9e}\n", v[0], v[1], v[2]);
    }
    std::fs::write(d.join("halves.ctf"), format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ProcessList id=\"halves\" version=\"1.3\">\n<LUT1D inBitDepth=\"32f\" outBitDepth=\"32f\" halfDomain=\"true\">\n<Array dim=\"65536 3\">\n{rows}</Array>\n</LUT1D>\n</ProcessList>\n")).unwrap();
    let f = file_in(&d, "halves.ctf", "").unwrap();
    let b = file_in(&d, "halves.ctf", ", direction: inverse").unwrap();
    // (each a value of a half, so that what the table holds is the curve itself)
    let h = |x: f64| unhalf(half_of(x));
    for v in [[1.0, 1.0, 0.5], [0.001, 0.1, 4.0], [-0.08, -1.0, -10.0], [h(0.3), h(-7.5), h(-0.02)], [h(49.0), h(19.5), h(90.0)]] {
        let v = v.map(h);
        let back = b.apply(f.apply(v));
        assert!((0..3).all(|i| (back[i] - v[i]).abs() <= 1e-6 * v[i].abs().max(1e-3)), "{v:?} goes back to {back:?}");
    }
    // flat ends: red below -0.1 (from the first half beyond it, -0.10003662) and above 50, green beyond 20 either way (on its own side of +0)
    assert_eq!(b.apply(f.apply([-5.0, 300.0, 1.0])), [-0.10003662109375, 20.0, 1.0]);
    assert_eq!(b.apply(f.apply([5e3, -300.0, -1.0])), [50.0, -20.0, -1.0]);
    // a flat start: blue is 0 from -0.001 to 0.001, and 0 goes back to the last half below 0.001 (zero and above take it)
    assert_eq!(b.apply(f.apply([1.0, 1.0, 0.0005]))[2], unhalf(half_of(0.001)));
}
/// The half float nearest below in size (as the tables read it).
fn half_of(x: f64) -> u16 {
    (0..=u16::MAX).filter(|h| (h & 0x7c00) != 0x7c00).filter(|h| unhalf(*h).abs() <= x.abs() && (unhalf(*h) >= 0.0) == (x >= 0.0)).max_by(|a, b| unhalf(*a).abs().total_cmp(&unhalf(*b).abs())).unwrap()
}

// ------------------------------------------------------------------ archives with a directory of zip64
/// An archive made by Python's zipfile (`python3 -I`, the script given), in the scratch folder.
fn python_zip(name: &str, script: &str) -> PathBuf {
    let f = scratch().join(name);
    let s = format!("import sys, zipfile, zlib, struct\nout = sys.argv[1]\n{script}\n");
    let o = std::process::Command::new("python3").arg("-I").arg("-c").arg(&s).arg(&f).output().expect("python3");
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    f
}
/// Archives whose directory is of zip64 (APPNOTE.TXT 4.3.14 to 4.3.16): the end record full (0xFFFF, 0xFFFFFFFF) and the record of zip64 behind its
/// locator, as a writer leaves them where 32 bits do not hold the directory. Made by Python's zipfile (its limit of entries set to 0, so that it writes them,
/// and the end record then made full), and by hand with every entry of zip64 (sizes and where it lies in the extra field). Read as their folders; a locator
/// that points nowhere is refused in words.
#[test]
fn archives_with_a_directory_of_zip64() {
    let cfg = "ocio_profile_version: 2\nsearch_path: luts\nroles: {default: a}\ncolorspaces:\n  - !<ColorSpace> {name: a}\n  - !<ColorSpace> {name: b, from_scene_reference: !<FileTransform> {src: grade.cube}}\n";
    let files = format!("cfg = {cfg:?}\nlut = {:?}\n", "LUT_1D_SIZE 2\n0 0 0\n3 3 3\n");
    let by_zipfile = format!("{files}zipfile.ZIP_FILECOUNT_LIMIT = 0\nz = zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED)\nz.writestr('config.ocio', cfg); z.writestr('luts/grade.cube', lut)\nz.close()\nb = bytearray(open(out, 'rb').read())\nassert b.find(b'PK\\x06\\x06') > 0 and b.find(b'PK\\x06\\x07') > 0\ne = b.rfind(b'PK\\x05\\x06')\nb[e + 8:e + 20] = b'\\xff' * 12\nopen(out, 'wb').write(b)");
    let by_hand = |shift: u64| {
        format!(
            "{files}data = b''; central = b''; fs = [('config.ocio', cfg.encode()), ('luts/grade.cube', lut.encode())]
for n, raw in fs:
    c = zlib.compressobj(9, zlib.DEFLATED, -15); packed = c.compress(raw) + c.flush(); crc = zlib.crc32(raw); off = len(data); nb = n.encode()
    lx = struct.pack('<HHQQ', 1, 16, len(raw), len(packed))
    data += struct.pack('<IHHHHHIIIHH', 0x04034b50, 45, 0, 8, 0, 0x21, crc, 0xffffffff, 0xffffffff, len(nb), len(lx)) + nb + lx + packed
    cx = struct.pack('<HHQQQ', 1, 24, len(raw), len(packed), off)
    central += struct.pack('<IHHHHHHIIIHHHHHII', 0x02014b50, 45, 45, 0, 8, 0, 0x21, crc, 0xffffffff, 0xffffffff, len(nb), len(cx), 0, 0, 0, 0, 0xffffffff) + nb + cx
start = len(data); size = len(central)
end64 = struct.pack('<IQHHIIQQQQ', 0x06064b50, 44, 45, 45, 0, 0, len(fs), len(fs), size, start)
loc = struct.pack('<IIQI', 0x07064b50, 0, start + size + {shift}, 1)
end = struct.pack('<IHHHHIIH', 0x06054b50, 0xffff, 0xffff, 0xffff, 0xffff, 0xffffffff, 0xffffffff, 0)
open(out, 'wb').write(data + central + end64 + loc + end)"
        )
    };
    for (name, script) in [("zip64-by-zipfile.ocioz", by_zipfile), ("zip64-by-hand.ocioz", by_hand(0))] {
        let f = python_zip(name, &script);
        let c = Config::open(f.to_str().unwrap()).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let v = c.convert("a", "b").unwrap_or_else(|e| panic!("{name}: {e:#}")).apply([0.5; 3]);
        assert!((v[0] - 1.5).abs() < 1e-9, "{name}: {v:?}");
    }
    let f = python_zip("zip64-locator-astray.ocioz", &by_hand(1));
    let t = std::time::Instant::now();
    let e = format!("{:#}", Config::open(f.to_str().unwrap()).unwrap_err());
    assert!(e.contains("damaged zip directory") && t.elapsed().as_secs() < 2, "{e}");
}

// ------------------------------------------------------------------ where a file is looked for, in words
/// A file that is not found says where it was looked for: with a search path, its folders alone as it names them (the folder of the configuration is not
/// looked in unless it names it, Context.cpp); without one, beside the configuration, or at the top of an archive.
#[test]
fn where_a_file_is_looked_for_in_words() {
    let d = scratch().join("looked");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("luts")).unwrap();
    std::fs::write(d.join("beside.cube"), "LUT_1D_SIZE 2\n0 0 0\n1 1 1\n").unwrap();
    let config = |search: &str, src: &str| format!("ocio_profile_version: 2\n{search}roles: {{default: a}}\ncolorspaces:\n  - !<ColorSpace> {{name: a}}\n  - !<ColorSpace> {{name: b, from_scene_reference: !<FileTransform> {{src: {src}}}}}\n");
    let said = |c: Config| format!("{:#}", c.convert("a", "b").unwrap_err());
    let e = said(Config::parse(&config("search_path: [luts, looks/]\n", "beside.cube"), &d).unwrap());
    assert!(e.contains("'beside.cube' is not there: it is looked for in the folders of the search path alone: luts, looks") && !e.contains("beside the configuration"), "{e}");
    let e = said(Config::parse(&config("", "gone.cube"), &d).unwrap());
    assert!(e.contains("'gone.cube' is not there: it is looked for beside the configuration"), "{e}");
    for (search, want) in [("search_path: luts\n", "it is looked for in the folders of the search path alone: luts"), ("", "it is looked for at the top of the archive")] {
        let z = pn_base::zip::write(&[("config.ocio".into(), config(search, "gone.cube").into_bytes()), ("gone.cube".into(), b"LUT_1D_SIZE 2\n0 0 0\n1 1 1\n".to_vec())]).unwrap();
        let f = d.join("looked.ocioz");
        std::fs::write(&f, z).unwrap();
        let c = Config::open(f.to_str().unwrap()).unwrap();
        if search.is_empty() {
            assert!(c.convert("a", "b").is_ok());
            let t = config(search, "other.cube");
            let z = pn_base::zip::write(&[("config.ocio".into(), t.into_bytes())]).unwrap();
            std::fs::write(&f, z).unwrap();
            let e = said(Config::open(f.to_str().unwrap()).unwrap());
            assert!(e.contains(&format!("'other.cube' is not in the archive: {want}")), "{e}");
        } else {
            let e = said(c);
            assert!(e.contains(&format!("'gone.cube' is not in the archive: {want}")), "{e}");
        }
    }
}
