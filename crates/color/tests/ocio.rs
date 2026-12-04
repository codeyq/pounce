//! OpenColorIO configurations against numbers of OpenColorIO 2.5.0 (PyOpenColorIO, run as a black box on the configuration and the files of tests/ocio,
//! which were written for this): colours in, colours out (cm-ocio: within 1e-3 of the reference).
use pn_color::ocio::{Chain, Config};
use serde_json::Value;
use std::path::{Path, PathBuf};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ocio")
}
fn reference() -> Value {
    serde_json::from_str(&std::fs::read_to_string(dir().join("reference.json")).unwrap()).unwrap()
}
fn colours(v: &Value) -> Vec<[f64; 3]> {
    v.as_array().unwrap().iter().map(|c| std::array::from_fn(|i| c[i].as_f64().unwrap_or(f64::NAN))).collect()
}
/// A thousandth of what it is, and of 1 for what is less than that. (Light that is thousands of times white is told in its own measure.)
fn far(got: [f64; 3], want: [f64; 3]) -> f64 {
    (0..3).map(|i| if want[i].is_finite() && want[i].abs() < 1e30 { (got[i] - want[i]).abs() / want[i].abs().max(1.0) } else { 0.0 }).fold(0.0, |a, b| if b.is_nan() { f64::INFINITY } else { a.max(b) })
}
fn worst(what: &str, c: &Chain, from: &[[f64; 3]], to: &[[f64; 3]], limit: f64, all: &mut Vec<(f64, String)>) {
    let mut w = (0.0, String::new());
    for (a, b) in from.iter().zip(to) {
        let g = c.apply(*a);
        let f = far(g, *b);
        if f >= w.0 {
            w = (f, format!("{what}: {a:?} is {g:?}, the reference {b:?}"))
        }
    }
    all.push((w.0, w.1));
    let _ = limit;
}
fn one(transform: &str, version: &str) -> pn_base::Result<Chain> {
    let t = format!("ocio_profile_version: {version}\nroles: {{default: a}}\ncolorspaces:\n  - !<ColorSpace> {{name: a}}\n  - !<ColorSpace>\n    name: b\n    from_scene_reference: {transform}\n");
    Config::parse(&t, &dir())?.convert("a", "b")
}
fn judged(mut all: Vec<(f64, String)>, limit: f64) {
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let bad: Vec<String> = all.iter().filter(|x| x.0 > limit).map(|x| format!("{:.5}  {}", x.0, x.1)).collect();
    assert!(bad.is_empty(), "{} of {} are further than {limit}:\n{}", bad.len(), all.len(), bad.join("\n"));
    println!("{} transforms, the worst {:.2e}: {}", all.len(), all[0].0, all[0].1);
}
#[test]
fn every_built_in_transform_is_the_one_of_the_reference() {
    let r = reference();
    let mut all = vec![];
    for (name, v) in r["builtins"].as_object().unwrap() {
        let from = colours(&r[v[0].as_str().unwrap()]);
        let c = one(&format!("!<BuiltinTransform> {{style: \"{name}\"}}"), "2.4").unwrap_or_else(|e| panic!("{name}: {e:#}"));
        worst(name, &c, &from, &colours(&v[1]), 1e-3, &mut all);
    }
    assert_eq!(all.len(), 98);
    judged(all, 1e-3)
}
#[test]
fn and_its_way_back() {
    let r = reference();
    let mut all = vec![];
    let mut none = vec![];
    for (name, want) in r["inverse"].as_object().unwrap() {
        let from = colours(&r["builtins"][name][1]);
        match one(&format!("!<BuiltinTransform> {{style: \"{name}\", direction: inverse}}"), "2.4") {
            Ok(c) => {
                // light that the way there made the same as other light has no one way back: only what comes back to the same is asked for
                let there = one(&format!("!<BuiltinTransform> {{style: \"{name}\"}}"), "2.4").unwrap();
                let (a, b): (Vec<_>, Vec<_>) = from.iter().zip(colours(want)).filter(|(f, w)| far(there.apply(*w), **f) < 1e-4 && (0..3).all(|i| there.apply(*w)[i].abs() > 1e-4)).map(|(f, _)| (*f, *f)).unzip();
                let round = there.clone();
                let c = c.then(round);
                worst(name, &c, &a, &b, 1e-3, &mut all)
            }
            Err(e) => none.push(format!("{name}: {e:#}")),
        }
    }
    // the two whose roll of the white is no formula that can be turned round (the ways into ADX, tables over half floats, are turned round)
    assert!(none.len() == 2 && none.iter().all(|n| n.contains("DCI")), "{none:#?}");
    judged(all, 1e-3)
}
#[test]
fn spaces_displays_looks_and_files() {
    let r = reference();
    let c = Config::load(&dir().join("config.ocio")).unwrap();
    let mut all = vec![];
    for k in r["cases"].as_array().unwrap() {
        let a: Vec<&str> = k["do"].as_array().unwrap().iter().map(|x| x.as_str().unwrap_or("")).collect();
        let chain = match a[0] {
            "convert" => c.convert(a[1], a[2]),
            "display" => c.display(a[1], a[2], a[3], None),
            "look" => c.look(a[1], a[2], a[3]),
            _ => c.file(a[1], a[2], a[3], k["do"][4].as_bool().unwrap()),
        }
        .unwrap_or_else(|e| panic!("{a:?}: {e:#}"));
        worst(&format!("{a:?}"), &chain, &colours(&k["in"]), &colours(&k["out"]), 1e-3, &mut all);
    }
    assert!(all.len() >= 50);
    judged(all, 1e-3)
}
#[test]
fn every_single_transform() {
    let r = reference();
    let mut all = vec![];
    for k in r["single"].as_array().unwrap() {
        let t = k[0].as_str().unwrap();
        let c = one(t, "2.4").unwrap_or_else(|e| panic!("{t}: {e:#}"));
        worst(t, &c, &colours(&k[1]), &colours(&k[2]), 1e-3, &mut all);
    }
    assert!(all.len() >= 48);
    judged(all, 1e-3)
}
#[test]
fn what_is_in_it_is_told() {
    let c = Config::load(&dir().join("config.ocio")).unwrap();
    assert_eq!((c.version, c.name.as_str(), c.spaces.len(), c.looks.len(), c.displays.len()), ((2, 4), "pounce-tests", 14, 4, 5));
    assert_eq!(c.shown_displays().iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["sRGB - Display", "Rec.1886 Rec.709 - Display"]);
    let d = c.shown_displays()[0];
    assert_eq!(c.shown_views(d).iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["ACES 1.0", "ACES 1.0 warm", "Un-tone-mapped", "Raw"]);
    assert_eq!((c.space("scene_linear").unwrap().name.as_str(), c.space("SRGB_TX").unwrap().name.as_str()), ("ACEScg", "sRGB - Texture"));
    assert_eq!((c.interchange(), c.xyz()), (Some("ACES2065-1"), Some("CIE XYZ-D65")));
    let (d, v) = c.view("sRGB - Display", "un-tone-mapped").unwrap();
    assert_eq!(c.space_of_view(d, v).unwrap().name, "sRGB - Display");
    // what is not there is said, with what is
    let e = c.display("ACEScg", "sRGB - Display", "Nothing", None).unwrap_err().to_string();
    assert!(e.contains("no view 'Nothing'") && e.contains("ACES 1.0"), "{e}");
    let e = format!("{:#}", c.convert("ACEScg", "nix").unwrap_err());
    assert!(e.contains("no colour space 'nix'"), "{e}");
    let e = format!("{:#}", c.look("ACEScg", "ACEScct", "Not there").unwrap_err());
    assert!(e.contains("nowhere.cube") && e.contains("is not there"), "{e}");
}
/// A configuration is a stranger's: what it names outside of its folder is not read, what leads back to itself ends, what is too much is refused.
#[test]
fn a_stranger_s_configuration() {
    let cfg = |body: &str| Config::parse(&format!("ocio_profile_version: 2\ncolorspaces:\n  - !<ColorSpace> {{name: a}}\n{body}"), &dir());
    // out of its folder: by a way up, by a whole path, by a link
    let out = std::env::temp_dir().join(format!("pounce-ocio-{}", std::process::id()));
    std::fs::create_dir_all(out.join("in")).unwrap();
    std::fs::write(out.join("secret.spimtx"), "1 0 0 0 0 1 0 0 0 0 1 0").unwrap();
    let _ = std::os::unix::fs::symlink(out.join("secret.spimtx"), out.join("in/link.spimtx"));
    for src in ["../secret.spimtx".to_string(), out.join("secret.spimtx").to_string_lossy().into_owned(), "link.spimtx".into()] {
        let t = format!("ocio_profile_version: 2\ncolorspaces:\n  - !<ColorSpace> {{name: a}}\n  - !<ColorSpace>\n    name: b\n    from_scene_reference: !<FileTransform> {{src: \"{src}\"}}\n");
        let e = format!("{:#}", Config::parse(&t, &out.join("in")).unwrap().convert("a", "b").unwrap_err());
        assert!(e.contains("outside of the folder"), "{src}: {e}");
    }
    // a variable of the process is none of its own
    let e = format!("{:#}", cfg("  - !<ColorSpace> {name: b, from_scene_reference: !<FileTransform> {src: \"$HOME.spimtx\"}}\n").unwrap().convert("a", "b").unwrap_err());
    assert!(e.contains("variable"), "{e}");
    std::fs::remove_file(out.join("secret.spimtx")).unwrap();
    // round in a ring
    let e = format!("{:#}", cfg("  - !<ColorSpace> {name: b, from_scene_reference: !<ColorSpaceTransform> {src: a, dst: c}}\n  - !<ColorSpace> {name: c, from_scene_reference: !<ColorSpaceTransform> {src: a, dst: b}}\n").unwrap().convert("a", "b").unwrap_err());
    assert!(e.contains("deep"), "{e}");
    // twice as many at every step
    let mut t = String::new();
    t += "  - !<ColorSpace> {name: s0, from_scene_reference: !<LogTransform> {base: 2}}\n";
    for i in 1..8 {
        t += &format!("  - !<ColorSpace> {{name: s{i}, from_scene_reference: !<GroupTransform> {{children: [!<ColorSpaceTransform> {{src: a, dst: s{0}}}, !<ColorSpaceTransform> {{src: a, dst: s{0}}}, !<ColorSpaceTransform> {{src: a, dst: s{0}}}]}}}}\n", i - 1);
    }
    let began = std::time::Instant::now();
    let e = format!("{:#}", cfg(&t).unwrap().convert("a", "s7").unwrap_err());
    assert!(e.contains("steps") && began.elapsed().as_secs() < 5, "{e}");
    for (t, want) in [
        ("ocio_profile_version: 3\ncolorspaces:\n  - !<ColorSpace> {name: a}", "1 and 2 are read"),
        ("colorspaces:\n  - !<ColorSpace> {name: a}", "ocio_profile_version"),
        ("ocio_profile_version: 2", "no colour space"),
        ("ocio_profile_version: 2\ncolorspaces:\n  - !<Nonsense> {name: a}", "Nonsense"),
        ("ocio_profile_version: 2\ncolorspaces:\n  - !<ColorSpace> {family: a}", "no name"),
    ] {
        let e = format!("{:#}", Config::parse(t, &dir()).unwrap_err());
        assert!(e.contains(want), "{t}: {e}");
    }
    // what is not read is refused by its name
    for (t, want) in [("!<SpectralTransform> {style: log}", "SpectralTransform"), ("!<GradingHueCurveTransform> {style: log, hsy_transform: hsv}", "hsy_transform"), ("!<FixedFunctionTransform> {style: ACES_Future}", "ACES_Future"), ("!<BuiltinTransform> {style: Nobody_to_Nothing}", "Nobody_to_Nothing"), ("!<MatrixTransform> {matrix: [1, 2]}", "2 numbers"), ("!<LogTransform> {base: 1}", "no base"), ("!<CDLTransform> {power: 0}", "power"), ("!<LogTransform> {bass: 2}", "bass"), ("!<FileTransform> {src: luts/film.xyz}", "is not there")] {
        let e = format!("{:#}", one(t, "2").unwrap_err());
        assert!(e.contains(want), "{t}: {e}");
    }
}
/// Damaged at random, it is read or refused: never a panic, never long.
#[test]
fn damaged_configurations() {
    let t = std::fs::read_to_string(dir().join("config.ocio")).unwrap();
    let mut r = 0x1234_5677u32;
    let mut next = move || {
        r ^= r << 13;
        r ^= r >> 17;
        r ^= r << 5;
        r
    };
    let began = std::time::Instant::now();
    let (mut read, mut made) = (0, 0);
    for _ in 0..1500 {
        let mut b: Vec<char> = t.chars().collect();
        for _ in 0..1 + next() % 6 {
            let i = next() as usize % b.len();
            match next() % 4 {
                0 => b[i] = char::from_u32(next() % 128).unwrap_or('x'),
                1 => drop(b.remove(i)),
                2 => b.insert(i, ['[', '{', '"', ':', '\n', ' ', '-', '!', '0', 'e'][next() as usize % 10]),
                _ => {
                    let n = (next() as usize % 200).min(b.len() - i);
                    b.drain(i..i + n);
                }
            }
        }
        let Ok(c) = Config::parse(&b.into_iter().collect::<String>(), &dir()) else { continue };
        read += 1;
        for d in &c.displays {
            for v in &d.views {
                if let Ok(x) = c.display("ACEScg", &d.name, &v.name, None) {
                    made += 1;
                    let _ = x.apply([0.18, f64::NAN, -1e30]);
                    let _ = x.code();
                }
            }
        }
    }
    println!("{read} read, {made} made, {:?}", began.elapsed());
    assert!(read > 100 && made > 100 && began.elapsed().as_secs() < 120);
}
