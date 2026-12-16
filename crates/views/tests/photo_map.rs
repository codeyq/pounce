//! The map of an album: photos are dragged onto it or put there by its menu, it says how many of them have a place, and one undo takes a step back.
use pn_commands::App;
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use pn_ui::prelude::*;
use pn_views::{Obj, Page, Shell};
use serde_json::json;
use std::path::PathBuf;

type Num = pn_base::Id;
/// EXIF of a camera: when it was taken and the zone that its clock says, as a TIFF stream.
fn exif(date: &str, zone: &str) -> Vec<u8> {
    let entry = |tag: u16, kind: u16, n: u32, v: [u8; 4]| [&tag.to_be_bytes()[..], &kind.to_be_bytes(), &n.to_be_bytes(), &v].concat();
    let (date, zone) = (format!("{date}\0"), format!("{zone}\0"));
    // IFD0: the model and the EXIF; EXIF: the date and the zone; then what they point at
    let exif_at = 8 + 2 + 2 * 12 + 4;
    let model_at = exif_at + 2 + 2 * 12 + 4;
    let (date_at, zone_at) = (model_at + 10, model_at + 10 + date.len());
    let mut x = b"MM\0*\0\0\0\x08".to_vec();
    x.extend(2u16.to_be_bytes());
    x.extend(entry(0x110, 2, 10, (model_at as u32).to_be_bytes()));
    x.extend(entry(0x8769, 4, 1, (exif_at as u32).to_be_bytes()));
    x.extend([0; 4]);
    x.extend(2u16.to_be_bytes());
    x.extend(entry(0x9003, 2, date.len() as u32, (date_at as u32).to_be_bytes()));
    x.extend(entry(0x9011, 2, zone.len() as u32, (zone_at as u32).to_be_bytes()));
    x.extend([0; 4]);
    x.extend(b"NIKON Z f\0");
    x.extend(date.as_bytes());
    x.extend(zone.as_bytes());
    x
}
struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    /// An album "A" of three photos, on the Photo page.
    fn new(name: &str) -> Rig {
        Rig::taken(name, None)
    }
    /// The same, taken one minute after the other from `at` ("2026:05:04 10:00") by a camera whose clock says it is in `zone` ("+00:00").
    fn taken(name: &str, at: Option<(&str, &str)>) -> Rig {
        pn_ui::i18n::set_lang(pn_ui::prelude::Lang::En);
        let dir = std::env::temp_dir().join(format!("pn-map-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project { name: "T".into(), ..Default::default() };
        let mut ids = vec![];
        for i in 0..3 {
            let f = dir.join(format!("DSC_{i:04}.jpg"));
            let px = (0..120 * 80u32).map(|k| [0.2 + 0.005 * (k % 120) as f32, 0.3, 0.1 + 0.2 * i as f32, 1.0]).collect();
            pn_media::save_image(&f, &Image { w: 120, h: 80, px, color_space: "srgb".into() }, ImageFormat::Jpeg, 1.0).unwrap();
            if let Some((at, zone)) = at {
                let j = std::fs::read(&f).unwrap();
                let seg = [&b"Exif\0\0"[..], &exif(&format!("{at}:{i:02}"), zone)].concat();
                std::fs::write(&f, [&j[..2], &[0xff, 0xe1], &((seg.len() + 2) as u16).to_be_bytes(), &seg, &j[2..]].concat()).unwrap();
            }
            ids.push(format!("media:{}", p.add_media(pn_engine::import::item(&f).unwrap())))
        }
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.app.call(&pn_commands::Ctx::none(), "photo", json!({"op": "album", "name": "A", "ids": ids})).unwrap();
        let q = sh.s.app.engine.doc.snapshot().sequences.values().find(|q| q.album).unwrap().id;
        sh.s.app.call(&pn_commands::Ctx::none(), "timeline", json!({"op": "activate", "timeline": format!("timeline:{q}")})).unwrap();
        sh.s.page = Page::Photo;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, dir };
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.settle();
    }
    fn clips(&self) -> Vec<Num> {
        let p = self.sh.s.app.engine.doc.snapshot();
        p.sequences.values().find(|q| q.album).map(|q| q.video[0].clips.iter().map(|c| c.id).collect()).unwrap_or_default()
    }
    /// Where each photo of the album is.
    fn places(&self) -> Vec<Option<[f64; 2]>> {
        let p = self.sh.s.app.engine.doc.snapshot();
        let q = p.sequences.values().find(|q| q.album).unwrap();
        q.video[0].clips.iter().map(|c| p.media.get(&c.media).and_then(|m| m.located())).collect()
    }
    fn texts(&mut self) -> Vec<String> {
        let Rig { sh, h, .. } = self;
        h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().map(|d| d.text.to_string()).collect()
    }
    fn node(&self, f: impl Fn(&pn_ui::core::Node) -> bool) -> String {
        self.h.tree().nodes.iter().find(|n| f(n)).unwrap_or_else(|| panic!("{}", self.h.dump())).path.clone()
    }
}
#[test]
fn photos_are_put_on_the_map() {
    let mut r = Rig::new("put");
    let c = r.clips();
    r.run("command viewer.map");
    assert!(r.texts().iter().any(|t| t.starts_with("None of these photos has a place")), "{:?}", r.texts());
    let map = r.node(|n| n.path.ends_with("/map"));
    // a photo of the strip that is let go over the map is where it was let go
    let first = r.node(|n| n.path.contains("shots") && n.addr == format!("clip:{}", c[0]));
    r.run(&format!("dragto {first} -> {map}"));
    let p = r.places();
    assert!(p[0].is_some_and(|a| a[0].abs() > 1.0) && p[1].is_none() && p[2].is_none(), "{p:?}");
    assert!(r.texts().iter().any(|t| t.contains("1 of 3 photos have a place")), "{:?}", r.texts());
    // two that are chosen, by the menu of the map, where it was opened
    r.sh.s.sel.set([Obj::Clip(c[1]), Obj::Clip(c[2])]);
    r.sh.s.hold();
    r.settle();
    r.run(&format!("rclick {map}"));
    let here = r.node(|n| n.label == "Put the chosen photos here");
    r.run(&format!("click {here}"));
    let p = r.places();
    assert!(p.iter().all(|x| x.is_some()) && p[1] == p[2], "{p:?}");
    assert!(r.texts().iter().any(|t| t.contains("3 of 3 photos have a place")), "{:?}", r.texts());
    // one step back takes them away again, and the first stays
    r.run("key cmd+z");
    let p = r.places();
    assert!(p[0].is_some() && p[1].is_none() && p[2].is_none(), "{p:?}");
}
/// A camera whose clock was left at home: it says UTC while it was two hours ahead. The track puts its photos where one was two hours later; the zone chosen
/// under Camera clock places the same photos again by the same track, where they were taken, as one step of undo, and the menu says which zone the photos named.
#[test]
fn the_camera_clock_reads_the_track_again() {
    let mut r = Rig::taken("clock", Some(("2026:05:04 10:00", "+00:00")));
    let gpx = r.dir.join("day.gpx");
    let pt = |lat: f64, lon: f64, t: &str| format!(r#"<trkpt lat="{lat}" lon="{lon}"><time>2026-05-04T{t}Z</time></trkpt>"#);
    let pts = [pt(48.8584, 2.2945, "08:00:00"), pt(48.8584, 2.2945, "08:05:00"), pt(51.5007, -0.1246, "10:00:00"), pt(51.5007, -0.1246, "10:05:00")].concat();
    std::fs::write(&gpx, format!(r#"<gpx xmlns="http://www.topografix.com/GPX/1/1"><trk><trkseg>{pts}</trkseg></trk></gpx>"#)).unwrap();
    r.run("command viewer.map");
    r.h.platform().open_answers.push_back(vec![gpx]);
    let map = r.node(|n| n.path.ends_with("/map"));
    r.run(&format!("rclick {map}"));
    let track = r.node(|n| n.label == "Places from a track…");
    r.run(&format!("click {track}"));
    r.settle();
    let near = |p: &[Option<[f64; 2]>], at: [f64; 2]| p.iter().all(|x| x.is_some_and(|x| (x[0] - at[0]).abs() < 1e-3 && (x[1] - at[1]).abs() < 1e-3));
    assert!(near(&r.places(), [51.5007, -0.1246]), "read as UTC, where one was at 10:00 UTC: {:?}", r.places());
    // the camera was at UTC+2
    r.run(&format!("rclick {map}"));
    let clock = r.node(|n| n.label == "Camera clock");
    r.run(&format!("hover {clock}\nwait 0.2"));
    assert!(r.h.tree().nodes.iter().any(|n| n.label == "As the photos say: UTC+0"), "the zone that was read: {}", r.h.dump());
    let two = r.node(|n| n.label == "UTC+2");
    r.run(&format!("click {two}"));
    assert!(near(&r.places(), [48.8584, 2.2945]), "read in UTC+2: {:?}", r.places());
    assert!(r.texts().iter().any(|t| t.contains("Camera clock UTC+2")), "{:?}", r.texts());
    r.run("key cmd+z");
    assert!(near(&r.places(), [51.5007, -0.1246]), "one step back: {:?}", r.places());
}
