//! hw-probe by commands: colours are shown, a probe is read (one that stands in, numbers that are typed, the file of a measuring program), a LUT is made, checked and used, and the
//! report says it. No device of this Mac is opened or looked for.
mod common;
use common::*;
use pn_base::Home;
use pn_color::calibrate::{Probe, Simulated, checks, files, patches};
use pn_commands::Ctx;
use pn_commands::calibration::Shown;
use serde_json::{Value, json};

/// A display with a known error: too blue, its gamma 2.2, its colours too wide, black that is not black.
fn display() -> Simulated {
    Simulated { gamma: [2.15, 2.25, 2.3], white: (0.297, 0.311), primaries: [(0.680, 0.320), (0.265, 0.690), (0.150, 0.060)], black: [0.05, 0.05, 0.07], bent: -0.12, mixed: 0.02, peak: 143.0, ..Default::default() }
}
fn kit(name: &str) -> Kit {
    let k = empty(name);
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    k
}
fn cal(k: &Kit, a: Value) -> Value {
    k.ok("device", with(a))
}
fn with(mut a: Value) -> Value {
    a["op"] = json!("calibrate");
    a
}
fn no(k: &Kit, a: Value) -> String {
    k.no("device", with(a))
}
fn person(k: &Kit, a: Value) -> Value {
    k.run_as(&Ctx { actor: "person", ..Ctx::none() }, "device", with(a)).unwrap()
}
#[test]
fn a_display_with_a_known_error_is_corrected_and_the_report_says_it() {
    let _home = Home::new();
    let k = kit("b-probe-all");
    k.app.calibration.stand_in(Box::new(display()));
    let o = cal(&k, json!({"action": "start", "name": "Desk", "set": "standard"}));
    assert_eq!((&o["phase"], &o["patch"]["name"], &o["patch"]["of"], &o["left"], &o["space"]), (&json!("measure"), &json!("White"), &json!(165), &json!(165), &json!("rec709")), "{o}");
    // the viewer shows it, without a LUT
    assert_eq!(k.app.calibration.shown("viewer"), Some(Shown { code: [1.0; 3], space: "rec709".into(), area: 0.18, lut: None }));
    assert_eq!(k.app.calibration.shown("feed"), None);
    // a LUT needs readings
    let e = no(&k, json!({"action": "build"}));
    assert!(e.contains("white, black, red, green, blue is missing"), "{e}");
    let o = cal(&k, json!({"action": "measure"}));
    assert_eq!((&o["left"], &o["probe"], &o["missing"]), (&json!(0), &json!("Simulated"), &json!([])));
    let before = o["before"].clone();
    assert!(before["de_max"].as_f64().unwrap() > 4.0 && before["de_mean"].as_f64().unwrap() > 2.0, "{before}");
    let o = cal(&k, json!({"action": "build"}));
    let black = display().light([0.0; 3]);
    assert_eq!((&o["phase"], &o["left"], &o["patch"]["name"], &o["cannot_show"]), (&json!("check"), &json!(47), &json!("White"), &json!([])), "{o}");
    let lut = o["lut"].as_str().unwrap().to_string();
    assert!(lut.ends_with("LUTs/Displays/Desk.cube") && std::path::Path::new(&lut).is_file(), "{lut}");
    // now with the LUT
    assert_eq!(k.app.calibration.shown("viewer").unwrap().lut.as_deref(), Some(&*lut));
    let o = cal(&k, json!({"action": "measure"}));
    let after = o["after"].clone();
    println!("before {before}\nafter {after}");
    assert!(after["de_max"].as_f64().unwrap() <= 1.0 && after["colours"] == 47, "{after}");
    assert!((after["white_xy"][0].as_f64().unwrap() - 0.3127).abs() < 5e-4 && (after["white_xy"][1].as_f64().unwrap() - 0.3290).abs() < 5e-4 && (after["kelvin"].as_f64().unwrap() - 6504.0).abs() < 20.0);
    // the same LUT by hand, against the display itself: the numbers of the report are those of the light
    let l = pn_color::Lut::load(std::path::Path::new(&lut)).unwrap();
    let t = pn_color::calibrate::Target::new(pn_color::find_space("rec709").unwrap(), k.app.calibration.now().unwrap().kept.white, black);
    // black has no more light than it had
    assert!((after["black_nits"].as_f64().unwrap() - black[1]).abs() < 1e-3, "{after}");
    let worst = checks(pn_color::space("rec709")).iter().map(|p| t.off(&pn_color::calibrate::Reading { code: p.code, light: display().light(l.sample(p.code.map(|v| v as f32)).map(f64::from)) })).fold(0.0, f64::max);
    assert!((worst - after["de_max"].as_f64().unwrap()).abs() < 0.001, "{worst}");
    // where monitor LUTs live, as one step, and nowhere else
    let at = k.app.engine.doc.position();
    for (s, key) in [("viewer", "viewer_lut"), ("feed", "feed_lut"), ("scopes", "scopes_lut")] {
        cal(&k, json!({"action": "use", "surface": s}));
        assert_eq!(k.ok("color_manage", json!({"op": "get"}))["settings"][key], json!(lut));
        assert!(k.app.engine.doc.undo() && k.app.engine.doc.position() == at);
    }
    // the report, as a page to print and as a table
    for (f, lang, words) in [("r.pdf", "en", ["Display calibration", "Before: ΔE2000 mean", "With the LUT: ΔE2000 mean", "Every colour is within", "Magenta 75 %", "Chart 24"]), ("z.pdf", "zh", ["显示器校准", "校准前：", "使用 LUT 后：", "均不超过 1", "品红 75 %", "色卡 24"])] {
        let path = k.dir.join(f);
        let o = cal(&k, json!({"action": "report", "path": path, "language": lang}));
        assert_eq!(o["after"], after);
        let text = pn_interchange::report::pdf::text_of(&std::fs::read(&path).unwrap()).concat().replace('\n', "");
        for w in words {
            assert!(text.contains(w), "{f}: no '{w}' in {text}");
        }
    }
    let path = k.dir.join("r.csv");
    cal(&k, json!({"action": "report", "path": path}));
    let rows: Vec<String> = std::fs::read_to_string(&path).unwrap().lines().map(str::to_string).collect();
    assert_eq!(rows.len(), 48);
    let de: Vec<f64> = rows[1..].iter().map(|r| r.rsplit(',').next().unwrap().parse().unwrap()).collect();
    assert!((de.iter().copied().fold(0.0, f64::max) - after["de_max"].as_f64().unwrap()).abs() < 0.006 && (de.iter().sum::<f64>() / 47.0 - after["de_mean"].as_f64().unwrap()).abs() < 0.006);
    assert!(rows[1].starts_with("1,White,100.0 100.0 100.0,"), "{}", rows[1]);
    // the end: nothing is shown any more
    assert_eq!(cal(&k, json!({"action": "stop"})), json!({"on": false}));
    assert_eq!(k.app.calibration.shown("viewer"), None);
    // it is kept
    let o = cal(&k, json!({"action": "list"}));
    assert_eq!((&o["calibrations"][0]["name"], &o["calibrations"][0]["after"]), (&json!("Desk"), &after));
}
/// Numbers that the person types, colour by colour: each is kept, also when Pounce ends in between.
#[test]
fn readings_are_typed_and_kept() {
    let _home = Home::new();
    let k = kit("b-probe-typed");
    let mut d = display();
    cal(&k, json!({"action": "start", "name": "Desk", "set": "quick", "surface": "feed", "area": 100}));
    assert_eq!((k.app.calibration.shown("viewer"), k.app.calibration.shown("feed").map(|s| s.area)), (None, Some(1.0)));
    let all = patches("quick");
    for (i, p) in all.iter().enumerate().take(20) {
        let o = cal(&k, json!({"action": "state"}));
        assert_eq!((&o["patch"]["number"], &o["patch"]["name"], &o["left"]), (&json!(i + 1), &json!(p.name), &json!(all.len() - i)));
        let l = d.read(p.code).unwrap();
        // X, Y, Z or Y, x, y
        let o = if i % 2 == 0 { cal(&k, json!({"action": "read", "xyz": l})) } else { let c = pn_color::calibrate::xy(l); cal(&k, json!({"action": "read", "yxy": [l[1], c.0, c.1]})) };
        assert_eq!(o["read"], json!(i + 1));
    }
    let kept: Vec<_> = k.app.calibration.now().unwrap().kept.readings;
    assert!(kept.iter().zip(&all).all(|(r, p)| r.code == p.code && (0..3).all(|i| (r.light[i] - d.light(p.code)[i]).abs() < 1e-6)), "{kept:?}");
    // one is read again: it takes the place of what was read before
    let o = cal(&k, json!({"action": "show", "patch": 3}));
    assert_eq!((&o["patch"]["number"], &o["patch"]["read"]), (&json!(3), &json!(true)));
    let o = cal(&k, json!({"action": "read", "xyz": [1.0, 2.0, 3.0]}));
    assert_eq!((&o["read"], &o["patch"]["number"]), (&json!(20), &json!(21)));
    cal(&k, json!({"action": "show", "patch": 3}));
    cal(&k, json!({"action": "read", "xyz": d.light(all[2].code)}));
    // another session goes on where this one was
    let k2 = kit("b-probe-typed-2");
    assert_eq!(cal(&k2, json!({"action": "state"}))["on"], false);
    let o = cal(&k2, json!({"action": "start", "name": "Desk"}));
    assert_eq!((&o["patch"]["number"], &o["read"], &o["set"]), (&json!(21), &json!(20), &json!("quick")));
    for p in &all[20..] {
        cal(&k2, json!({"action": "read", "xyz": d.light(p.code)}));
    }
    assert_eq!(cal(&k2, json!({"action": "state"}))["left"], 0);
    cal(&k2, json!({"action": "build", "points": 65}));
    let l = pn_color::Lut::load(std::path::Path::new(&k2.app.calibration.now().unwrap().kept.lut)).unwrap();
    assert_eq!(l.n, 65);
    for p in checks(pn_color::space("rec709")) {
        cal(&k2, json!({"action": "read", "xyz": d.light(l.sample(p.code.map(|v| v as f32)).map(f64::from))}));
    }
    let o = cal(&k2, json!({"action": "state"}));
    assert!(o["after"]["de_max"].as_f64().unwrap() <= 1.0, "{o}");
    // with less light than there is
    let o = cal(&k2, json!({"action": "build", "nits": 100}));
    assert!((o["target"]["white_nits"].as_f64().unwrap() - 100.0).abs() < 0.01 && o["target"]["most_nits"].as_f64().unwrap() > 120.0 && o["after"].is_null(), "{o}");
    let e = no(&k2, json!({"action": "build", "nits": 300}));
    assert!(e.contains("this display has up to 13"), "{e}");
}
/// The file of a measuring program: CGATS and a table.
#[test]
fn readings_come_from_files() {
    let _home = Home::new();
    let k = kit("b-probe-files");
    let d = display();
    let all = patches("standard");
    let cgats = k.dir.join("r.ti3");
    let rows: String = all.iter().enumerate().map(|(i, p)| { let (c, l) = (p.code.map(|v| v * 100.0), d.light(p.code)); format!("{} {} {} {} {} {} {}\n", i + 1, c[0], c[1], c[2], l[0], l[1], l[2]) }).collect();
    std::fs::write(&cgats, format!("CTI3\nBEGIN_DATA_FORMAT\nSAMPLE_ID RGB_R RGB_G RGB_B XYZ_X XYZ_Y XYZ_Z\nEND_DATA_FORMAT\nNUMBER_OF_SETS {}\nBEGIN_DATA\n{rows}END_DATA\n", all.len())).unwrap();
    // the same in codes of 8 bits, as many programs show them
    let table = k.dir.join("r.csv");
    let rows: String = all.iter().map(|p| { let c = p.code.map(|v| (v * 255.0).round()); let l = d.light(c.map(|v| v / 255.0)); format!("{},{},{},{},{},{}\n", c[0], c[1], c[2], l[0], l[1], l[2]) }).collect();
    std::fs::write(&table, format!("R,G,B,X,Y,Z\n{rows}")).unwrap();
    for (name, f) in [("a", &cgats), ("b", &table)] {
        cal(&k, json!({"action": "start", "name": name}));
        let o = cal(&k, json!({"action": "read", "readings": f}));
        assert_eq!((&o["left"], &o["missing"]), (&json!(0), &json!([])), "{name}: {o}");
        cal(&k, json!({"action": "build"}));
        let l = pn_color::Lut::load(std::path::Path::new(&k.app.calibration.now().unwrap().kept.lut)).unwrap();
        let rows: String = checks(pn_color::space("rec709")).iter().map(|p| { let x = d.light(l.sample(p.code.map(|v| v as f32)).map(f64::from)); format!("{},{},{},{},{},{}\n", p.code[0], p.code[1], p.code[2], x[0], x[1], x[2]) }).collect();
        let f = k.dir.join(format!("{name}-after.csv"));
        std::fs::write(&f, format!("R,G,B,X,Y,Z\n{rows}")).unwrap();
        let o = cal(&k, json!({"action": "read", "readings": f}));
        assert!(o["left"] == 0 && o["after"]["de_max"].as_f64().unwrap() <= 1.0, "{name}: {o}");
    }
}
/// The colours as files, for a program or a box that shows them itself: their codes are exact, and with a LUT they are the corrected ones.
#[test]
fn colours_are_written_as_pictures() {
    let _home = Home::new();
    let k = kit("b-probe-pictures");
    k.app.calibration.stand_in(Box::new(display()));
    cal(&k, json!({"action": "start", "name": "Desk", "set": "quick"}));
    let dir = k.dir.join("colours");
    let o = cal(&k, json!({"action": "patches", "folder": dir}));
    let all = patches("quick");
    assert_eq!((&o["pictures"], &o["corrected"]), (&json!(all.len()), &json!(false)));
    let code = |dir: &std::path::Path, i: usize| pn_media::load_image(&dir.join(format!("{:04}.png", i + 1))).map(|m| { assert_eq!((m.w, m.h), (1920, 1080)); [m.px[0], m.px[m.px.len() - 1]] }).unwrap();
    for i in [0, 1, 4, 20, all.len() - 1] {
        for px in code(&dir, i) {
            assert!((0..3).all(|c| (px[c] as f64 - all[i].code[c]).abs() < 1.0 / 60000.0), "{i}: {px:?} {:?}", all[i]);
        }
    }
    let text = std::fs::read_to_string(dir.join("colours.csv")).unwrap();
    assert!(text.lines().count() == all.len() + 1 && text.contains("3,Grey 90 %,0.900000,0.900000,0.900000,,,") && std::fs::read_to_string(dir.join("colours.txt")).unwrap().starts_with("CGATS.17"));
    assert!(no(&k, json!({"action": "patches", "folder": dir})).contains("is there already"));
    cal(&k, json!({"action": "measure"}));
    cal(&k, json!({"action": "build"}));
    let l = pn_color::Lut::load(std::path::Path::new(&k.app.calibration.now().unwrap().kept.lut)).unwrap();
    let dir = k.dir.join("corrected");
    assert_eq!(cal(&k, json!({"action": "patches", "folder": dir}))["corrected"], true);
    let all = checks(pn_color::space("rec709"));
    for i in [0, 4, 30] {
        let (px, want) = (code(&dir, i)[0], l.sample(all[i].code.map(|v| v as f32)));
        assert!((0..3).all(|c| (px[c] - want[c]).abs() < 1.0 / 60000.0), "{i}: {px:?} {want:?}");
    }
    assert_eq!(files::parse(&std::fs::read_to_string(dir.join("colours.csv")).unwrap().replace(",,,", ",1,2,3")).unwrap().len(), all.len());
}
#[test]
fn what_cannot_be_done_says_why() {
    let _home = Home::new();
    let k = kit("b-probe-no");
    for a in ["stop", "show", "read", "build", "measure", "use"] {
        let e = no(&k, json!({"action": a}));
        assert!(e.contains("no display is being calibrated"), "{a}: {e}");
    }
    for (a, says) in [
        (json!({"action": "start"}), "name"),
        (json!({"action": "start", "name": "a/b"}), "separator"),
        (json!({"action": "start", "name": "x".repeat(80)}), "up to 60"),
        (json!({"action": "start", "name": "x", "surface": "scopes"}), "in the viewer or on the feed"),
        (json!({"action": "report", "name": "none", "path": k.dir.join("r.pdf")}), "no calibration is called 'none'"),
        (json!({"action": "new_code"}), "action:"),
    ] {
        let e = no(&k, a.clone());
        assert!(e.contains(says), "{a}: {e}");
    }
    cal(&k, json!({"action": "start", "name": "Desk", "set": "quick"}));
    for (a, says) in [
        (json!({"action": "measure"}), "no probe is read by Pounce itself"),
        (json!({"action": "read"}), "one of xyz"),
        (json!({"action": "read", "xyz": [1, 2]}), "xyz: expected"),
        (json!({"action": "read", "xyz": [1, -2, 3]}), "to 30000"),
        (json!({"action": "read", "yxy": [10, 0.5, 0.0]}), "chromaticity"),
        (json!({"action": "read", "xyz": [1, 2, 3], "yxy": [1, 0.3, 0.3]}), "one of xyz"),
        (json!({"action": "read", "readings": k.dir.join("none.csv")}), "cannot be read"),
        (json!({"action": "show", "patch": 900}), "1 to 53"),
        (json!({"action": "start", "name": "Desk", "set": "fine"}), "goes on"),
        (json!({"action": "use"}), "no LUT yet"),
        (json!({"action": "report", "path": k.dir.join("r.pdf")}), "white is missing"),
        (json!({"action": "remove", "name": "Desk"}), "they remove it"),
    ] {
        let e = no(&k, a.clone());
        assert!(e.contains(says), "{a}: {e}");
    }
    // a file of something else
    std::fs::write(k.dir.join("x.csv"), "hello\n").unwrap();
    assert!(no(&k, json!({"action": "read", "readings": k.dir.join("x.csv")})).contains("R, G and B"));
    // nothing of it was kept
    assert_eq!(cal(&k, json!({"action": "state"}))["read"], 0);
    // begun anew: what was read is kept beside
    cal(&k, json!({"action": "read", "xyz": [95, 100, 108]}));
    let o = cal(&k, json!({"action": "start", "name": "Desk", "set": "fine", "overwrite": true}));
    assert_eq!((&o["read"], &o["patch"]["of"]), (&json!(0), &json!(777)));
    assert!(pn_commands::calibration::folder().join("Removed/Desk.pouncecalibration").is_file());
    // the output is HDR
    k.ok("color_manage", json!({"op": "set", "values": {"output": "pq"}}));
    let e = no(&k, json!({"action": "start", "name": "HDR"}));
    assert!(e.contains("SDR") && e.contains("PQ"), "{e}");
    // a LUT of another output is not used
    k.ok("color_manage", json!({"op": "set", "values": {"output": "rec709"}}));
    k.app.calibration.stand_in(Box::new(display()));
    cal(&k, json!({"action": "start", "name": "Two", "set": "quick"}));
    cal(&k, json!({"action": "measure"}));
    cal(&k, json!({"action": "build"}));
    k.ok("color_manage", json!({"op": "set", "values": {"output": "display-p3"}}));
    let e = no(&k, json!({"action": "use"}));
    assert!(e.contains("was made for Rec.709 Gamma 2.4") && k.app.project().color.viewer_lut.is_empty(), "{e}");
    // the person removes one, and what shows it ends
    assert_eq!(person(&k, json!({"action": "remove", "name": "Two"}))["removed"], "Two");
    assert!(k.app.calibration.now().is_none());
}
