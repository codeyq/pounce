//! b-mend20: what a split of layers cannot keep the same is named by layer and reason, or the split is refused.
//! Documents of others: the tests of psd-tools (MIT), in target/scratch/j14/psd/data (not in the repository); without them the tests say so and pass.
mod common;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn documents() -> Option<Vec<PathBuf>> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/j14/psd/data");
    if !dir.is_dir() {
        pn_base::skips::missing("target/scratch/j14/psd");
        return None;
    }
    let mut names: Vec<PathBuf> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).collect();
    names.sort();
    Some(names)
}
/// What split_layers made of one document: Err(why it was refused), or what it answered. None: it is no document that a timeline takes.
fn split(p: &Path) -> Option<std::result::Result<Value, String>> {
    let k = common::empty("b20-layers");
    let m = k.run("media_import", json!({"paths": [p]})).ok().and_then(|o| o["imported"][0]["id"].as_str().map(str::to_string))?;
    let v = k.p().media[&m[6..].parse().unwrap()].info.video[0].clone();
    if v.width < 16 || v.height < 16 || v.width > 4096 || v.height > 4096 || k.run("timeline", json!({"op": "create", "name": "m", "rate": "25", "size": [v.width, v.height]})).is_err() {
        return None;
    }
    let c = k.ok("place", json!({"source": {"media": m, "duration": "1s"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    let tracks = |k: &common::Kit| k.p().active().unwrap().video.iter().map(|t| t.clips.len()).collect::<Vec<_>>();
    let before = tracks(&k);
    let r = k.run("edit", json!({"op": "split_layers", "clip": c}));
    if r.is_err() {
        // (refused: nothing of the timeline changed)
        assert_eq!(tracks(&k), before, "{}: refused, and the timeline changed all the same", p.display());
    }
    if std::env::var("B20_SPACES").is_ok() {
        let spaces: Vec<String> = k.p().media.values().map(|m| format!("{} {}: {}", m.name, m.decode.part, m.info.color_space)).collect();
        println!("{}: {spaces:?}", p.display());
    }
    Some(r.map_err(|e| format!("{e:#}")))
}
fn far(o: &Value) -> bool {
    let a = &o["apart"];
    a["most"].as_f64().unwrap_or(0.0) > 2.0 || a["mean"].as_f64().unwrap_or(0.0) > 0.5 || a["beyond_1"].as_str().and_then(|s| s.trim_end_matches(" %").parse::<f64>().ok()).unwrap_or(0.0) > 0.2
}
fn lost(o: &Value) -> Vec<(String, String)> {
    o["layers"].as_array().into_iter().flatten().flat_map(|l| l["not_kept"].as_array().into_iter().flatten().map(|x| (l["name"].as_str().unwrap_or("").to_string(), x.as_str().unwrap_or("").to_string()))).collect()
}
/// Of every document: one that is another picture than its flattened one names the layers that show where it is, each with what it does not keep; one whose
/// layers cannot be drawn (Lab, CMYK) or that differs where no layer shows is refused, saying why. Knockout, dissolve and what groups do are named where
/// they are.
#[test]
fn what_a_split_cannot_keep_is_named() {
    let Some(names) = documents() else { return };
    let (mut n, mut refused, mut named, mut unknown, mut bad) = (0, vec![], 0, 0, vec![]);
    let mut out = String::new();
    let only = std::env::var("B20_ONLY").unwrap_or_default();
    for p in &names {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if !name.contains(&only) {
            continue;
        }
        let Some(r) = split(p) else { continue };
        n += 1;
        let o = match r {
            Ok(o) => o,
            Err(e) => {
                out += &format!("{name}: refused: {e}\n");
                refused.push(name.clone());
                for (doc, word) in [("lab-color", "Lab"), ("descriptors-lab", "Lab"), ("cmyk", "CMYK")] {
                    if name.contains(doc) && !e.contains(word) && !e.contains("no layers") {
                        bad.push(format!("{name}: refused without saying {word}: {e}"))
                    }
                }
                continue;
            }
        };
        let l = lost(&o);
        out += &format!("{name}: apart {}; {}\n", o["apart"], l.iter().map(|(a, b)| format!("'{a}': {b}")).collect::<Vec<_>>().join("; "));
        let measured: Vec<&(String, String)> = l.iter().filter(|x| x.1.starts_with("how it looks over what lies below") || x.1.starts_with("what it draws beyond")).collect();
        if far(&o) && measured.is_empty() {
            bad.push(format!("{name}: another picture ({}) and no layer named by where it is", o["apart"]))
        }
        if !far(&o) && !measured.is_empty() {
            bad.push(format!("{name}: alike ({}) and a layer named as another picture", o["apart"]))
        }
        named += !measured.is_empty() as usize;
        unknown += measured.iter().any(|x| x.1.contains("not read")) as usize;
        for (doc, word) in [("knockout-deep", "knockout"), ("knockout-shallow", "knockout"), ("dissolve", "dissolve"), ("artboard.psd", "artboard")] {
            if name.contains(doc) && !l.iter().any(|x| x.1.contains(word)) {
                bad.push(format!("{name}: {word} is not named: {l:?}"))
            }
        }
        // (documents in Lab: their layers cannot be read)
        if ["lab-color-swatches", "stroke-color-descriptors-lab", "noise-gradient-lab"].iter().any(|d| name.contains(d)) {
            bad.push(format!("{name}: split although its layers are in Lab"))
        }
    }
    let to = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b20");
    let _ = std::fs::create_dir_all(&to);
    let _ = std::fs::write(to.join("split.txt"), &out);
    println!("{n} documents: {} refused, {named} name layers by where they are another picture ({unknown} of them by something that is not read)\nrefused: {refused:?}", refused.len());
    assert!(bad.is_empty(), "{bad:#?}");
}
/// A document whose flattened picture shows what none of its layers draws (red on the right, where no layer is) is not split and says why, and nothing of
/// the timeline changes; one whose layer shows where the flattened picture is another names that layer.
#[test]
fn what_no_layer_draws_is_refused() {
    use pn_image::psd::make::{L, psd};
    const W: u32 = 64;
    const H: u32 = 48;
    let code = |v: f64| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
    let grey = [code(0.5), code(0.5), code(0.5), 65535];
    let flat: Vec<[u16; 4]> = (0..W * H).map(|i| if i % W < W / 2 { grey } else { [65535, 0, 0, 65535] }).collect();
    for (name, right) in [("half", W / 2), ("whole", W)] {
        let k = common::empty("b20-none");
        let file = k.dir.join(format!("{name}.psd"));
        let l = [L { name: "grey", rect: [0, 0, H as i32, right as i32], opacity: 255, visible: true, blend: b"norm", section: 0, px: vec![grey; (right * H) as usize], packed: false }];
        std::fs::write(&file, psd(W, H, 16, &l, &flat)).unwrap();
        let m = k.ok("media_import", json!({"paths": [file]}))["imported"][0]["id"].clone();
        k.ok("timeline", json!({"op": "create", "name": "m", "rate": "25", "size": [W, H]}));
        let c = k.ok("place", json!({"source": {"media": m, "duration": "1s"}, "mode": "append"}))["video"][0].clone();
        let before: Vec<usize> = k.p().active().unwrap().video.iter().map(|t| t.clips.len()).collect();
        let r = k.run("edit", json!({"op": "split_layers", "clip": c}));
        match (name, r) {
            ("half", Err(e)) => {
                let e = format!("{e:#}");
                assert!(e.contains("where no layer shows"), "{e}");
                assert_eq!(k.p().active().unwrap().video.iter().map(|t| t.clips.len()).collect::<Vec<_>>(), before);
            }
            ("whole", Ok(o)) => {
                let l = lost(&o);
                assert!(l.iter().any(|x| x.0 == "grey" && x.1.starts_with("how it looks over what lies below")), "{o}");
            }
            (n, r) => panic!("{n}: {r:?}"),
        }
    }
}
/// An outline and a background box that a title of bodies is given by command are not drawn, and the picture says so (as the window says it).
#[test]
fn what_bodies_have_not_is_said() {
    let k = common::empty("b20-bodies");
    k.ok("timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [640, 360]}));
    for (values, want) in [(json!({"size": 120}), vec![]), (json!({"size": 120, "stroke_width": 6}), vec!["outline"]), (json!({"size": 120, "stroke_width": 6, "box": true}), vec!["outline", "background box"])] {
        let o = k.ok("title", json!({"op": "add", "type": "text3d", "text": "AB", "at": 0, "dur": 1, "values": values}));
        let clip: u64 = o["clip"].as_str().unwrap()[5..].parse().unwrap();
        let seq = k.p().active().unwrap().clone();
        let start = seq.clip(clip).unwrap().start;
        let i = pn_gpu::autorelease(|| k.app.engine.picture(&pn_render::Plan::build(&k.p(), &seq, start + seq.rate.from_frame(5), &pn_render::RenderOpts::new(640, 360)))).unwrap();
        let said: Vec<String> = i.info.warnings.iter().map(|w| w.to_string()).filter(|w| w.contains("bodies have no")).collect();
        for w in &want {
            assert!(said.iter().any(|s| s.contains(w)), "{values}: {said:?}");
        }
        assert_eq!(said.is_empty(), want.is_empty(), "{values}: {said:?}");
        k.ok("edit", json!({"op": "delete", "clips": [format!("clip:{clip}")]}));
    }
}
/// Masks with a feather stay as near to the flattened picture as they are (Photoshop's feather; judged-5ad6d515-a, weak test 24: what is kept is counted, not
/// what is told): at most ΔE 2.5, in the mean as now, and no more pixels beyond 1.
#[test]
fn masks_with_feather_stay_as_near() {
    let Some(names) = documents() else { return };
    let mut bad = vec![];
    for (doc, mean, beyond) in [("mask-feather-4.psd", 0.1, 3.0), ("mask-feather-21.psd", 0.45, 18.0), ("mask-feather-48.psd", 0.75, 33.0), ("mask-feather-21-density-50.psd", 0.25, 3.5)] {
        let Some(p) = names.iter().find(|p| p.to_string_lossy().ends_with(&format!("__{doc}"))) else { continue };
        let Some(Ok(o)) = split(p) else { bad.push(format!("{doc}: not split")); continue };
        let a = &o["apart"];
        let got = (a["mean"].as_f64().unwrap_or(99.0), a["most"].as_f64().unwrap_or(99.0), a["beyond_1"].as_str().and_then(|s| s.trim_end_matches(" %").parse::<f64>().ok()).unwrap_or(99.0));
        if got.0 > mean || got.1 > 2.5 || got.2 > beyond {
            bad.push(format!("{doc}: {got:?}"))
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
