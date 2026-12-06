//! The visual check (mcp-visual-check) on footage that is made for it: a clean cut passes, and each fault that is sown in it is found, in its shot, at its
//! picture: colours outside of the gamut, pictures that stand still, flashes, steps of light and colour between shots. What is meant is none of them.
mod common;
use common::*;
use serde_json::{Value, json};
use std::path::PathBuf;

/// Moving stripes with soft colours, 80 frames; `more` goes on top of them. (Software encoder.)
fn footage(name: &str, more: &str) -> Option<PathBuf> {
    let look = "geq=lum='110+50*sin((X+N*4)/18)+20*sin((Y-N*2)/11)':cb='128+10*sin((Y+N)/15)':cr='128+10*cos((X-N*2)/25)'";
    let vf = format!("{look}{more},format=yuv420p,setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv");
    fixture(&format!("check-{name}.mp4"), &["-f", "lavfi", "-i", "nullsrc=size=320x180:rate=25,trim=end_frame=80", "-vf", &vf, "-c:v", "libx264", "-qp", "4", "-g", "10", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"])
}
struct Cut {
    k: Kit,
    clips: Vec<String>,
}
impl Cut {
    /// Shots of 40 frames, one after the other, from these files.
    fn new(name: &str, files: &[PathBuf]) -> Cut {
        let k = empty(name);
        k.ok("project", json!({"op": "new", "name": "Check", "rate": "25", "size": [320, 180]}));
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
        let clips = files
            .iter()
            .map(|f| {
                let r = k.ok("media_import", json!({"paths": [f]}));
                let m = r["imported"][0]["id"].as_str().or(r["existing"][0].as_str()).unwrap_or_else(|| panic!("{r}")).to_string();
                k.ok("place", json!({"source": {"media": m, "in": "0f", "duration": "40f", "audio": false}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()
            })
            .collect();
        Cut { k, clips }
    }
    fn look(&self, more: Value) -> Value {
        let mut a = json!({"op": "visual", "images": false});
        more.as_object().unwrap().iter().for_each(|(i, v)| a[i] = v.clone());
        self.k.ok("qc", a)
    }
    /// What was found: kind, shots, frame.
    fn found(&self, more: Value) -> Vec<(String, Vec<String>, i64)> {
        let o = self.look(more);
        o["findings"].as_array().unwrap().iter().map(|f| (f["what"].as_str().unwrap().into(), f["clips"].as_array().unwrap().iter().map(|c| c.as_str().unwrap().into()).collect(), f["frame"].as_i64().unwrap())).collect()
    }
    fn set(&self, target: &str, v: Value) {
        self.k.ok("param_set", json!({"target": target, "values": v}));
    }
    fn node(&self, i: usize) -> String {
        format!("node:{}/1", &self.clips[i][5..])
    }
}
#[test]
fn sown_faults_are_found_where_they_are() {
    let (Some(plain), Some(frozen), Some(flash), Some(dark)) = (footage("plain", ""), footage("frozen", ",trim=end_frame=1,loop=loop=79:size=1,setpts=N/25/TB"), footage("flash", ",drawbox=w=iw:h=ih:t=fill:color=white:enable='eq(n,20)'"), footage("dark", ",drawbox=w=iw:h=ih:t=fill:color=black:enable='eq(n,10)'")) else { return };
    let c = Cut::new("check", &[plain.clone(), plain.clone(), plain.clone(), plain.clone()]);
    let clean = c.look(json!({}));
    assert!(clean["pass"] == true && clean["shots"] == 4 && clean["findings"] == json!([]), "{clean}");
    let undo = |n: i64| drop(c.k.ok("history", json!({"op": "undo", "count": n})));
    // colours that the output cannot show: in a wide output they are there, and only the shot that is made more colourful has more of them
    c.k.ok("color_manage", json!({"op": "set", "values": {"output": "rec2020"}}));
    assert!(c.found(json!({})).is_empty(), "{:?}", c.found(json!({})));
    let rev = c.k.app.engine.doc.revision();
    c.set(&c.node(1), json!({"saturation": 300}));
    let o = c.look(json!({"since_rev": rev}));
    let f = o["findings"].as_array().unwrap().iter().find(|f| f["what"] == "gamut").unwrap_or_else(|| panic!("no gamut: {o}"));
    assert!(f["clips"] == json!([c.clips[1]]) && f["value"].as_f64() > f["limit"].as_f64() && o["shots"] == 1, "{f}");
    assert!(f["text"].as_str().unwrap().contains("outside of Rec.709"));
    // the limit is the one that is said
    assert!(!c.found(json!({"since_rev": rev, "limits": {"gamut": 99}})).iter().any(|f| f.0 == "gamut"));
    undo(2);
    assert!(c.found(json!({})).is_empty());
    // steps between shots: light, and colour without light; both shots are named, at the cut
    for (v, what) in [(json!({"exposure": -4}), "light_jump"), (json!({"exposure": 3}), "light_jump"), (json!({"offset": [0.12, 0.0, -0.12, 0.0]}), "colour_jump"), (json!({"offset": [-0.09, 0.0, 0.1, 0.0]}), "colour_jump")] {
        c.set(&c.node(2), v.clone());
        let found = c.found(json!({}));
        let jumps: Vec<_> = found.iter().filter(|f| f.0.ends_with("_jump")).collect();
        assert!(jumps.len() == 2 && jumps.iter().all(|j| j.0 == what), "{v}: {found:?}");
        assert_eq!((&jumps[0].1, jumps[0].2), (&vec![c.clips[1].clone(), c.clips[2].clone()], 80), "into it");
        assert_eq!((&jumps[1].1, jumps[1].2), (&vec![c.clips[2].clone(), c.clips[3].clone()], 120), "out of it");
        // a step that is dissolved is none, however short that is and however much of it would do (half of it is between the two pictures at the cut)
        for dur in ["8f", "2f"] {
            c.k.ok("transition", json!({"op": "set", "clips": [c.clips[2]], "edge": "head", "type": "cross_dissolve", "dur": dur}));
            let soft = c.found(json!({"limits": if dur == "2f" { json!({"light": 0.04, "colour": 0.02}) } else { json!({}) }}));
            assert!(soft.iter().filter(|f| f.0.ends_with("_jump")).count() == 1, "{v} {dur}: {soft:?}");
            undo(1);
        }
        undo(1);
    }
    assert!(c.found(json!({})).is_empty());
    // a picture that stands still while the footage runs
    let c = Cut::new("check-frozen", &[plain.clone(), frozen.clone(), plain.clone()]);
    let found = c.found(json!({}));
    assert!(found.iter().filter(|f| f.0 == "frozen").map(|f| (f.1.clone(), f.2)).collect::<Vec<_>>() == [(vec![c.clips[1].clone()], 40)], "{found:?}");
    // held on purpose it is none, nor is a photograph, nor a short one
    let c = Cut::new("check-held", &[plain.clone(), plain.clone()]);
    c.k.ok("edit", json!({"op": "freeze", "clips": [c.clips[1]], "at": "60f"}));
    assert!(!c.found(json!({})).iter().any(|f| f.0 == "frozen"), "{:?}", c.found(json!({})));
    let png = c.k.dir.join("still.png");
    let px = (0..320 * 180).map(|i| [0.3 + (i % 320) as f32 / 900.0, 0.4, 0.4, 1.0]).collect();
    std::fs::write(&png, pn_media::encode_image(&pn_media::Image { w: 320, h: 180, px, color_space: "rec709".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let m = c.k.ok("media_import", json!({"paths": [png]}))["imported"][0]["id"].clone();
    c.k.ok("place", json!({"source": {"media": m, "duration": "40f"}, "mode": "append"}));
    assert!(!c.found(json!({})).iter().any(|f| f.0 == "frozen"), "{:?}", c.found(json!({})));
    // one picture that is white, one that is black
    let c = Cut::new("check-flash", &[plain.clone(), flash.clone(), dark.clone()]);
    let found = c.found(json!({}));
    let at: Vec<_> = found.iter().filter(|f| f.0 == "flash").map(|f| (f.1.clone(), f.2)).collect();
    assert_eq!(at, [(vec![c.clips[1].clone()], 60), (vec![c.clips[2].clone()], 90)], "{found:?}");
    // every finding has its pictures
    let o = pn_gpu::autorelease(|| c.k.app.call(&pn_commands::Ctx::none(), "qc", json!({"op": "visual"}))).unwrap();
    assert!(o.images.len() == 1 && o.json["pass"] == false && o.json["by_kind"]["flash"] == 2, "{}", o.json);
    let sheet = c.k.dir.join("sheet.jpg");
    std::fs::write(&sheet, &o.images[0].bytes).unwrap();
    let i = pn_media::load_image(&sheet).unwrap();
    assert!(i.w >= 2 * 320, "two of each beside each other: {} x {}", i.w, i.h);
    // light that comes to stay is no flash
    let c = Cut::new("check-step", &[plain.clone()]);
    c.k.ok("keyframe", json!({"op": "add", "target": c.node(0), "param": "exposure", "at": "0f", "value": 0, "interp": "hold"}));
    c.k.ok("keyframe", json!({"op": "add", "target": c.node(0), "param": "exposure", "at": "15f", "value": -6, "interp": "hold"}));
    assert!(!c.found(json!({})).iter().any(|f| f.0 == "flash"), "{:?}", c.found(json!({})));
    c.k.ok("keyframe", json!({"op": "add", "target": c.node(0), "param": "exposure", "at": "24f", "value": 0, "interp": "hold"}));
    assert!(c.found(json!({})).iter().any(|f| f.0 == "flash" && f.2 == 20), "and one that goes again is: {:?}", c.found(json!({})));
    // nor light that goes down in two steps
    let c = Cut::new("check-stairs", &[plain.clone()]);
    for (at, v) in [("0f", 3), ("5f", 0), ("15f", -6)] {
        c.k.ok("keyframe", json!({"op": "add", "target": c.node(0), "param": "exposure", "at": at, "value": v, "interp": "hold"}));
    }
    assert!(!c.found(json!({})).iter().any(|f| f.0 == "flash"), "{:?}", c.found(json!({})));
}
