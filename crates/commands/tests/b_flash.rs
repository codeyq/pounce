//! out-flash-test: flashes and patterns of a timeline and of a file are found and classified as they were made (Rec. ITU-R BT.1702-3); the darkness that is
//! suggested is tried, and makes the passage clean.
use pn_base::{FrameRate, Home, Id, Time};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const W: u32 = 320;
const H: u32 = 180;
struct Kit {
    app: Arc<App>,
    d: PathBuf,
    _home: Home,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
impl Kit {
    fn new(name: &str) -> Kit {
        let _home = Home::new();
        let d = std::env::temp_dir().join(format!("pn-flash-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let e = Engine::with(Document::new(Project { uuid: new_uuid(), next_id: 1000, ..Default::default() }));
        e.sound.set_silent();
        let k = Kit { app: App::new(e), d: d.canonicalize().unwrap(), _home };
        k.ok("color_manage", json!({"op": "set", "values": {"output": "rec709-g24"}}));
        k
    }
    fn call(&self, tool: &str, v: Value) -> Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    fn rate(&self) -> FrameRate {
        FrameRate::new(25, 1)
    }
    /// A timeline of colours: (frames, red, green, blue) one after the other on one track.
    fn colours(&self, v: &[(i64, [f32; 3])], above: Vec<Clip>) -> Id {
        let r = self.rate();
        let mut at = 0;
        let clips: Vec<Clip> = v
            .iter()
            .map(|(n, c)| {
                let x = solid(r.from_frame(at), r.from_frame(*n), *c);
                at += n;
                x
            })
            .collect();
        self.app
            .engine
            .doc
            .edit("timeline", "", |p| {
                let video = [clips, above]
                    .into_iter()
                    .filter(|v| !v.is_empty())
                    .map(|v| Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips: v.into_iter().map(|c| Arc::new(Clip { id: p.new_id(), ..c })).collect(), ..Default::default() }))
                    .collect();
                let id = p.add_sequence(Sequence { name: "F".into(), rate: r, width: W, height: H, video, ..Default::default() });
                p.active_sequence = id;
                Ok(id)
            })
            .unwrap()
    }
}
fn solid(start: Time, dur: Time, rgb: [f32; 3]) -> Clip {
    let mut c = Clip { kind: ClipKind::Generator, generator: "solid".into(), start, dur, ..Default::default() };
    c.gen_params.set_json(schemas::generator("solid").unwrap(), "color", &json!([rgb[0], rgb[1], rgb[2], 1.0]), None).unwrap();
    c
}
/// Code values of a light in cd/m² (200 is white, gamma 2.4).
fn code(light: f32) -> f32 {
    (light / 200.0).powf(1.0 / 2.4)
}
fn grey(light: f32) -> [f32; 3] {
    [code(light); 3]
}
/// `n` flashes, `on` frames of light and `off` of dark each.
fn flashes(n: usize, (on, off): (i64, i64), hi: [f32; 3], lo: [f32; 3]) -> Vec<(i64, [f32; 3])> {
    let mut v = vec![(25, lo)];
    for _ in 0..n {
        v.extend([(on, hi), (off, lo)]);
    }
    v.push((25, lo));
    v
}
fn kinds(o: &Value) -> Vec<(String, i64, i64)> {
    o["passages"].as_array().unwrap_or_else(|| panic!("{o}")).iter().map(|p| (p["kind"].as_str().unwrap().to_string(), p["frame"].as_i64().unwrap(), p["frames"].as_i64().unwrap())).collect()
}
#[test]
fn flashes_of_a_timeline_are_classified() {
    let k = Kit::new("timeline");
    let look = |v: &[(i64, [f32; 3])]| {
        k.colours(v, vec![]);
        k.ok("qc", json!({"op": "flash", "suggest": false}))
    };
    let (hi, lo) = (grey(120.0), grey(10.0));
    // three and four of six frames each, at 25 a second
    let o = look(&flashes(3, (3, 3), hi, lo));
    assert!(o["pass"] == true && kinds(&o).is_empty() && o["looked_at"]["frames"] == 68 && o["looked_at"]["screen"].as_str().unwrap().contains("200"), "{o}");
    let o = look(&flashes(4, (3, 3), hi, lo));
    assert_eq!(kinds(&o).iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["flash"], "{o}");
    assert!(o["pass"] == false && o["passages"][0]["flashes_a_second"].as_f64().unwrap() >= 3.5 && o["passages"][0]["area_percent"] == 100.0 && o["passages"][0]["clips"].as_array().is_some_and(|c| c.len() > 4), "{o}");
    // fewer than three a second for longer than five seconds: a caution, and it passes
    let o = look(&flashes(16, (5, 5), hi, lo));
    assert!(o["pass"] == true && o["caution"] == true && kinds(&o)[0].0 == "long", "{o}");
    // a red beside a blue of the same light; a red beside a paler one is none
    let (red, blue) = ([code(15.0 / 0.2126), 0.0, 0.0], [0.0, 0.0, code(15.0 / 0.0722)]);
    let o = look(&flashes(6, (2, 2), red, blue));
    assert_eq!(kinds(&o).iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["red"], "{o}");
    // too faint
    let o = look(&flashes(8, (2, 2), grey(28.0), lo));
    assert!(kinds(&o).is_empty(), "{o}");
    // a part alone is looked at
    look(&flashes(8, (2, 2), hi, lo));
    let o = k.ok("qc", json!({"op": "flash", "suggest": false, "to": "20f"}));
    assert!(o["pass"] == true && o["looked_at"]["frames"] == 20, "{o}");
    // what is no argument of it
    let e = k.call("qc", json!({"op": "flash", "rules": ["black"]})).unwrap_err();
    assert!(e.contains("rules"), "{e}");
}
#[test]
fn stripes_of_a_timeline_are_found() {
    let k = Kit::new("stripes");
    let r = k.rate();
    // bars of twenty pixels over half the picture: eight pairs, and five over all of it
    let bars = |n: usize, wide: f32| -> Vec<Clip> {
        (0..n)
            .map(|i| {
                let mut c = solid(Time::ZERO, r.from_frame(30), grey(130.0));
                // a piece of the picture as wide as a bar
                let left = (2 * i) as f32 * wide;
                c.video.set_json(schemas::clip_video(), "crop", &json!([left, (W as f32 - left - wide).max(0.0), 0.0, 0.0]), None).unwrap();
                c
            })
            .collect()
    };
    let look = |v: Vec<Clip>| {
        let tracks: Vec<TrackRef> = v.into_iter().map(|c| Arc::new(Track { kind: TrackKind::Video, clips: vec![Arc::new(c)], ..Default::default() })).collect();
        k.app
            .engine
            .doc
            .edit("timeline", "", |p| {
                let mut video = vec![Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips: vec![Arc::new(Clip { id: p.new_id(), ..solid(Time::ZERO, r.from_frame(30), grey(8.0)) })], ..Default::default() })];
                for t in &tracks {
                    video.push(Arc::new(Track { id: p.new_id(), clips: vec![Arc::new(Clip { id: p.new_id(), ..(*t.clips[0]).clone() })], ..(**t).clone() }));
                }
                let id = p.add_sequence(Sequence { name: "S".into(), rate: r, width: W, height: H, video, ..Default::default() });
                p.active_sequence = id;
                Ok(id)
            })
            .unwrap();
        k.ok("qc", json!({"op": "flash", "suggest": false}))
    };
    let o = look(bars(8, 20.0));
    assert!(kinds(&o).iter().map(|x| x.0.as_str()).collect::<Vec<_>>() == ["pattern"] && o["passages"][0]["pairs"].as_f64().unwrap() > 5.0, "{o}");
    let o = look(bars(5, 32.0));
    assert!(kinds(&o).is_empty(), "{o}");
}
#[test]
fn the_darkness_that_is_suggested_makes_it_clean() {
    let k = Kit::new("dim");
    k.colours(&flashes(6, (2, 3), grey(150.0), grey(12.0)), vec![]);
    let before = k.app.engine.doc.revision();
    let o = k.ok("qc", json!({"op": "flash"}));
    assert_eq!(k.app.engine.doc.revision(), before, "it only looks");
    let d = &o["passages"][0]["dim"];
    // the light alone: what is left of a step of 138 cd/m² is below 20
    let light = d["light"].as_f64().unwrap();
    assert!(light * 138.0 < 20.0 && light * 138.0 > 14.0, "{o}");
    assert!(d["tried"] == true && d["call"]["tool"] == "batch" && d["exposure"].as_f64().unwrap() < -1.0, "{o}");
    // made, it is clean, and one undo takes it back
    k.ok("batch", d["call"]["args"].clone());
    let now = k.ok("qc", json!({"op": "flash", "suggest": false}));
    assert!(now["pass"] == true && kinds(&now).is_empty(), "{now}");
    k.app.engine.doc.undo();
    assert_eq!(kinds(&k.ok("qc", json!({"op": "flash", "suggest": false}))).len(), 1);
    // red: it gets paler
    let (red, blue) = ([code(15.0 / 0.2126), 0.0, 0.0], [0.0, 0.0, code(15.0 / 0.0722)]);
    k.colours(&flashes(6, (2, 2), red, blue), vec![]);
    let o = k.ok("qc", json!({"op": "flash"}));
    let d = &o["passages"][0]["dim"];
    // (saturation as it is said: 0 = as it is, G-52a)
    assert!(d["tried"] == true && d["saturation"].as_f64().unwrap() < -5.0, "{o}");
    k.ok("batch", d["call"]["args"].clone());
    let now = k.ok("qc", json!({"op": "flash", "suggest": false}));
    assert!(kinds(&now).is_empty(), "{now}");
}
fn movie(f: &Path, light: &str) -> bool {
    let src = format!("color=black:size={W}x{H}:rate=25:duration=3,format=gray,geq=lum='{light}',format=yuv420p");
    std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-c:v", "libx264", "-qp", "8", "-preset", "ultrafast", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"]).arg(f).status().is_ok_and(|s| s.success())
}
#[test]
fn a_file_is_looked_at_as_it_is() {
    let k = Kit::new("file");
    // (of full range while it is made: the codes that the picture gets)
    let half = |share: f32, hz: f32| format!("if(lt(X\\,{}*W)*lt(mod(N/25*{hz}\\,1)\\,0.5)\\,220\\,60)", share);
    for (name, share, hz, want) in [("four", 1.0, 5.0, vec!["flash"]), ("two", 1.0, 1.5, vec![]), ("fifth", 0.2, 5.0, vec![]), ("third", 0.33, 5.0, vec!["flash"])] {
        let f = k.d.join(format!("{name}.mp4"));
        if !movie(&f, &half(share, hz)) {
            return pn_base::skips::missing("ffmpeg");
        }
        let o = k.ok("qc", json!({"op": "flash", "path": f}));
        assert_eq!(kinds(&o).iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), want, "{name}: {o}");
        if let Some(p) = o["passages"].get(0) {
            assert!((p["area_percent"].as_f64().unwrap() / 100.0 - share as f64).abs() < 0.04, "{o}");
            // a file has no clips to change: how much darker, and no call
            assert!(p["dim"]["light"].as_f64().is_some_and(|v| v < 0.6) && ["call", "tried", "not_tried"].iter().all(|x| p["dim"].get(x).is_none()), "{o}");
        }
    }
}
/// The same code values are another colour where a file says so: a red that Rec. 709 has not.
#[test]
fn a_file_of_a_wide_gamut() {
    let k = Kit::new("wide");
    for (name, primaries, want) in [("narrow", "bt709", vec![]), ("wide", "bt2020", vec!["red"])] {
        let f = k.d.join(format!("{name}.mp4"));
        let of = |a: u8, b: u8| format!("if(lt(mod(N/25*5\\,1)\\,0.5)\\,{a}\\,{b})");
        // (0.70 0.20 0.10 of light, and a green that is nearly as light in both)
        let src = format!("color=black:size={W}x{H}:rate=25:duration=3,format=gbrp,geq=r='{}':g='{}':b='{}',scale=out_color_matrix=bt709:out_range=tv,format=yuv444p", of(220, 73), of(130, 183), of(98, 98));
        let made = std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-vf", &format!("format=yuv420p,setparams=color_primaries={primaries}:color_trc=bt709:colorspace=bt709"), "-c:v", "libx264", "-qp", "8", "-preset", "ultrafast"]).arg(&f).status();
        if !made.is_ok_and(|s| s.success()) {
            return pn_base::skips::missing("ffmpeg");
        }
        let o = k.ok("qc", json!({"op": "flash", "path": f}));
        assert_eq!(kinds(&o).iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), want, "{name}: {o}");
    }
}
/// As a list: a line for each passage, as text and for people; nothing found is said too.
#[test]
fn the_report_is_a_list() {
    let k = Kit::new("report");
    k.colours(&flashes(6, (2, 3), grey(150.0), grey(12.0)), vec![]);
    let f = k.d.join("flashes.csv");
    let o = k.ok("report", json!({"op": "write", "list": "flashes", "path": f}));
    assert_eq!(o["rows"], 1);
    let t = std::fs::read_to_string(&f).unwrap();
    assert!(t.contains("flash") && t.contains("fail") && t.contains("00:00:0"), "{t}");
    for ext in ["html", "pdf", "json", "tsv"] {
        let f = k.d.join(format!("flashes.{ext}"));
        k.ok("report", json!({"op": "write", "list": "flashes", "path": f, "language": "zh"}));
        assert!(std::fs::metadata(&f).unwrap().len() > 100);
    }
    let t = std::fs::read_to_string(k.d.join("flashes.html")).unwrap();
    assert!(t.contains("BT.1702") && t.contains("种类"), "{t}");
    k.colours(&[(30, grey(50.0))], vec![]);
    let f = k.d.join("none.csv");
    assert_eq!(k.ok("report", json!({"op": "write", "list": "flashes", "path": f}))["rows"], 0);
}
