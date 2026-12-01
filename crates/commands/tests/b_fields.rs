//! Interlaced recordings by command (fmt-interlaced): the method, the order of fields, film that is found in the fields of 29.97 and taken out, with undo
//! and through a file.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::json;
use std::path::PathBuf;

/// Film of 23.976 whose pictures say their number by a bar, with moving noise beside it, spread over the fields of 29.97. `cut` frames are gone at its
/// beginning, so that the cadence begins elsewhere.
fn telecined(name: &str, pattern: &str, cut: usize, top: bool) -> Option<PathBuf> {
    let pic = format!("testsrc2=s=320x240:r=24000/1001:d=6,format=yuv422p10le,telecine=first_field={}:pattern={pattern},trim=start_frame={cut},setpts=PTS-STARTPTS,setfield={},setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv", if top { "top" } else { "bottom" }, if top { "tff" } else { "bff" });
    fixture(name, &["-f", "lavfi", "-i", &pic, "-r", "30000/1001", "-c:v", "prores_ks", "-profile:v", "3", "-flags", "+ildct", "-field_order", if top { "tt" } else { "bb" }])
}
#[test]
fn pulldown_is_found_and_taken_out() {
    let Some(plain) = fixture("b-film.mov", &["-f", "lavfi", "-i", "testsrc2=s=320x240:r=24000/1001:d=6,format=yuv422p10le,setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv", "-c:v", "prores_ks", "-profile:v", "3"]) else { return };
    let frame = |k: &Kit, f: i64| k.pictures(&[f]).remove(0);
    let px = |b: &[u8]| -> Vec<f32> { b.as_chunks::<4>().0.iter().map(|x| f32::from_bits(u32::from_ne_bytes(*x))).collect() };
    let far = |a: &[u8], b: &[u8]| { let (a, b) = (px(a), px(b)); a.iter().zip(&b).map(|(x, y)| (x - y).abs() as f64).sum::<f64>() / a.len() as f64 };
    let film = |k: &Kit, f: &PathBuf| -> String {
        let mut p = Project::default();
        (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
        p.active_sequence = edit::new_sequence(&mut p, "T", FrameRate::new(24_000, 1001), 320, 240, 1, 1).unwrap();
        k.app.engine.doc.reset(p);
        let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
        k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"color_space": "rec709-g24"}}));
        k.ok("place", json!({"source": {"media": m}, "mode": "overwrite", "at": "0"}));
        m
    };
    let k = empty("b-fields-film");
    film(&k, &plain);
    let want: Vec<Vec<u8>> = (0..100).map(|f| frame(&k, f)).collect();
    for (pattern, cut, top) in [("23", 0, true), ("23", 1, true), ("23", 2, true), ("23", 3, true), ("23", 4, true), ("23", 0, false), ("2332", 0, true), ("2332", 3, true)] {
        let Some(f) = telecined(&format!("b-film-{pattern}-{cut}-{top}.mov"), pattern, cut, top) else { return };
        let what = format!("{pattern}, {cut} frames gone, top {top}");
        let m = film(&k, &f);
        let combed = frame(&k, 20);
        let steps = k.app.engine.doc.position().0;
        k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"attributes": {"pulldown": "detect"}}}));
        assert_eq!(k.app.engine.doc.position().0, steps + 1, "{what}: one step");
        let v = k.ok("param_get", json!({"target": m, "params": ["pulldown"]}))["params"][0]["value"].clone();
        assert!(v.as_str().unwrap().starts_with(if pattern == "23" { "2:3 +" } else { "2:3:3:2 +" }), "{what}: {v}");
        // every picture is one of the film, whole, one after the other
        let mut last: Option<usize> = None;
        for n in 4..60i64 {
            let a = frame(&k, n);
            let (best, d) = (0..want.len()).map(|i| (i, far(&a, &want[i]))).min_by(|x, y| x.1.total_cmp(&y.1)).unwrap();
            assert!(d < 0.004, "{what}: picture {n} is none of the film ({d})");
            assert!(last.is_none_or(|l| best == l + 1), "{what}: picture {n} is {best} after {last:?}");
            last = Some(best);
        }
        // through a file, and back
        let text = serde_json::to_string(&*k.app.project()).unwrap();
        let back: Project = serde_json::from_str(&text).unwrap();
        assert_eq!(back.media.values().next().unwrap().decode.pulldown, k.app.project().media.values().next().unwrap().decode.pulldown);
        k.ok("history", json!({"op": "undo"}));
        assert_eq!(frame(&k, 20), combed, "{what}: undone");
    }
    // what has none says so, and nothing is changed
    let Some(v) = fixture("b-video-i.mov", &["-f", "lavfi", "-i", "testsrc2=s=320x240:r=60000/1001:d=4,tinterlace=mode=interleave_top,setfield=tff,format=yuv422p10le", "-c:v", "prores_ks", "-profile:v", "3", "-flags", "+ildct", "-field_order", "tt"]) else { return };
    let m = film(&k, &v);
    let e = k.no("media_set", json!({"op": "set", "ids": [m], "values": {"attributes": {"pulldown": "detect"}}}));
    assert!(e.contains("no 3:2 pulldown was found"), "{e}");
    let m = film(&k, &plain);
    let e = k.no("media_set", json!({"op": "set", "ids": [m], "values": {"attributes": {"pulldown": "2:3 +1"}}}));
    assert!(e.contains("29.97"), "{e}");
}
/// The method and the order by command: they change the picture, are told, undone and reset; what has no fields refuses them.
#[test]
fn method_and_order_are_set() {
    let Some(v) = fixture("b-video-i.mov", &["-f", "lavfi", "-i", "testsrc2=s=320x240:r=60000/1001:d=4,tinterlace=mode=interleave_top,setfield=tff,format=yuv422p10le", "-c:v", "prores_ks", "-profile:v", "3", "-flags", "+ildct", "-field_order", "tt"]) else { return };
    let k = empty("b-fields-method");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "29.97", "size": [320, 240]}));
    let m = k.ok("media_import", json!({"paths": [v]}))["imported"][0]["id"].as_str().unwrap().to_string();
    assert!(k.app.project().media.values().next().unwrap().info.video[0].interlaced);
    k.ok("place", json!({"source": {"media": m}, "mode": "overwrite", "at": "0"}));
    let mut seen = vec![k.pictures(&[30]).remove(0)];
    for (key, v) in [("deinterlace", "linear"), ("deinterlace", "blend"), ("deinterlace", "off"), ("deinterlace", "adaptive")] {
        k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"attributes": {key: v}}}));
        assert_eq!(k.ok("param_get", json!({"target": m, "params": [key]}))["params"][0]["value"], v);
        seen.push(k.pictures(&[30]).remove(0));
    }
    assert_eq!(seen[0], seen[4], "adaptive is what it was");
    for (i, a) in seen[..4].iter().enumerate() {
        assert!(seen[..i].iter().all(|b| a != b), "{i} is one of its own");
    }
    k.ok("param_set", json!({"target": m, "values": {"field_order": "bottom"}}));
    assert_ne!(k.pictures(&[30]).remove(0), seen[0]);
    k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"attributes": {"field_order": null}}}));
    assert_eq!(k.pictures(&[30]).remove(0), seen[0]);
    // a picture has no fields
    let f = k.dir.join("still.png");
    pn_media::save_image(&f, &pn_media::Image { w: 32, h: 32, px: vec![[0.5; 4]; 1024], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let s = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    assert!(k.no("media_set", json!({"op": "set", "ids": [s], "values": {"attributes": {"deinterlace": "blend"}}})).contains("no fields"));
}
