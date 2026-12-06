//! (vr-180) VR180: pictures of fisheye lenses drawn as the half in front (half-equirectangular), timelines of that half, places of everything around that
//! are covered by a patch, what a headset would show of it. Fisheye pictures are drawn by formula from what their half-equirectangular picture is to be:
//! blobs on a grid of directions, whose middles are found again.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_render::RenderOpts;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

/// Side of the half-equirectangular picture.
const S: usize = 1024;
/// The grid: directions (degrees to the right, down) of the blobs.
fn grid() -> Vec<(f64, f64)> {
    (-5..=5).flat_map(|i| (-4..=4).map(move |j| (i as f64 * 15.0, j as f64 * 15.0))).collect()
}
/// Where a direction is in the half-equirectangular picture, pixels.
fn spot(lon: f64, lat: f64) -> (f64, f64) {
    ((lon / 180.0 + 0.5) * S as f64, (lat / 180.0 + 0.5) * S as f64)
}
/// A fisheye picture of `side` pixels square whose circle sees `fov` degrees (equidistant), of blobs that are round in the half-equirectangular picture.
fn fisheye(side: usize, fov: f64, tint: [f32; 3]) -> Vec<[f32; 4]> {
    let g: Vec<(f64, f64)> = grid().into_iter().map(|(a, b)| spot(a, b)).collect();
    (0..side * side)
        .map(|k| {
            let (dx, dy) = (((k % side) as f64 + 0.5) / side as f64 * 2.0 - 1.0, ((k / side) as f64 + 0.5) / side as f64 * 2.0 - 1.0);
            let r = dx.hypot(dy);
            let t = r * (fov * 0.5).to_radians();
            if r > 1.0 {
                return [0.0, 0.0, 0.0, 1.0];
            }
            let (x, y, z) = if r > 1e-12 { (t.sin() * dx / r, t.sin() * dy / r, t.cos()) } else { (0.0, 0.0, 1.0) };
            let (lon, lat) = (x.atan2(z).to_degrees(), y.atan2(x.hypot(z)).to_degrees());
            let (px, py) = spot(lon, lat);
            let mut v = 0.05;
            for (gx, gy) in &g {
                let d2 = (px - gx).powi(2) + (py - gy).powi(2);
                if d2 < 200.0 {
                    v += 0.85 * (-d2 / (2.0 * 2.5 * 2.5)).exp()
                }
            }
            [v as f32 * tint[0], v as f32 * tint[1], v as f32 * tint[2], 1.0]
        })
        .collect()
}
struct Set {
    app: Arc<App>,
    dir: PathBuf,
    _home: Home,
}
impl Drop for Set {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Set {
    fn new(name: &str) -> Set {
        let home = Home::new();
        let dir = std::env::temp_dir().join(format!("pn-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Set { app: App::new(Engine::new()), dir, _home: home }
    }
    #[track_caller]
    fn call(&self, tool: &str, v: Value) -> Value {
        pn_gpu::autorelease(|| self.app.call(&Ctx::none(), tool, v.clone())).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    #[track_caller]
    fn no(&self, tool: &str, v: Value) -> String {
        let before = self.app.project();
        let e = match pn_gpu::autorelease(|| self.app.call(&Ctx::none(), tool, v.clone())) {
            Err(e) => format!("{e:#}"),
            Ok(o) => panic!("{tool} {v} went through: {}", o.json),
        };
        assert!(*self.app.project() == *before, "{tool} {v}: a refusal changed the project");
        e
    }
    fn picture(&self, name: &str, w: usize, h: usize, px: Vec<[f32; 4]>) -> String {
        let p = self.dir.join(name);
        pn_media::save_image(&p, &Image { w: w as u32, h: h as u32, px, color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
        self.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].as_str().unwrap().to_string()
    }
    fn frame(&self, eye: u8, w: u32, h: u32) -> Vec<[f32; 4]> {
        let p = self.app.project();
        let s = p.active().unwrap().clone();
        pn_gpu::autorelease(|| self.app.engine.render_frame(&s, Time::ZERO, &RenderOpts { raw: true, eye, ..RenderOpts::new(w, h) }).unwrap().px)
    }
}
/// Middles of blobs near where they are expected.
fn middles(px: &[[f32; 4]], w: usize, near: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let h = px.len() / w;
    near.iter()
        .map(|(cx, cy)| {
            let (mut s, mut sx, mut sy) = (0.0, 0.0, 0.0);
            for y in (cy - 9.0).max(0.0) as usize..((cy + 9.0) as usize).min(h) {
                for x in (cx - 9.0).max(0.0) as usize..((cx + 9.0) as usize).min(w) {
                    let p = px[y * w + x];
                    let v = ((p[0].max(p[1]).max(p[2])) as f64 - 0.08).max(0.0);
                    (s, sx, sy) = (s + v, sx + v * (x as f64 + 0.5), sy + v * (y as f64 + 0.5));
                }
            }
            // (a blob that is not there is as far as can be)
            if s > 1e-3 { (sx / s, sy / s) } else { (f64::INFINITY, f64::INFINITY) }
        })
        .collect()
}
fn worst(px: &[[f32; 4]]) -> f64 {
    let want: Vec<(f64, f64)> = grid().into_iter().map(|(a, b)| spot(a, b)).collect();
    middles(px, S, &want).iter().zip(&want).map(|(a, b)| (a.0 - b.0).hypot(a.1 - b.1)).map(|d| if d.is_nan() { f64::INFINITY } else { d }).fold(0.0, f64::max)
}
/// A timeline of the half in front, the clip turned into it.
fn half_in_front(s: &Set, media: &str, stereo: bool) -> String {
    s.call("timeline", json!({"op": "create", "name": "vr180", "rate": "25", "size": [S, S], "values": {"vr180": true, "stereo": stereo}}));
    let c = s.call("place", json!({"source": {"media": media, "duration": "5f"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    s.call("immersive", json!({"op": "turn", "clips": [c], "yaw": 0, "pitch": 0, "roll": 0}));
    c
}
/// Fisheye to half-equirectangular: every blob of the grid within 0.3 pixels of where its direction is, of a circle of 180 degrees and of one of 190.
#[test]
fn fisheye_to_half_equirect_within_a_third_of_a_pixel() {
    for fov in [180.0, 190.0] {
        let s = Set::new(&format!("b-vr180-fish{fov}"));
        let side = 1440;
        let m = s.picture("fish.png", side, side, fisheye(side, fov, [1.0; 3]));
        s.call("media_set", json!({"op": "set", "ids": [m], "values": {"projection": "fisheye", "fisheye_fov": fov}}));
        let told = s.call("media_get", json!({"ids": [m]}));
        println!("{}", &told.to_string()[..told.to_string().len().min(400)]);
        half_in_front(&s, &m, false);
        let e = worst(&s.frame(0, S as u32, S as u32));
        println!("{fov} degrees: {e:.3} px");
        assert!(e < 0.3, "a circle of {fov} degrees: {e} px");
    }
}
/// Two circles side by side are the eyes: the left one at the left.
#[test]
fn two_circles_are_the_eyes() {
    let s = Set::new("b-vr180-two");
    let side = 1024;
    let (l, r) = (fisheye(side, 180.0, [1.0, 0.3, 0.3]), fisheye(side, 180.0, [0.3, 0.3, 1.0]));
    let px = (0..side).flat_map(|y| l[y * side..(y + 1) * side].iter().chain(&r[y * side..(y + 1) * side]).copied().collect::<Vec<_>>()).collect();
    let m = s.picture("two.png", side * 2, side, px);
    s.call("media_set", json!({"op": "set", "ids": [m], "values": {"projection": "fisheye"}}));
    half_in_front(&s, &m, true);
    let (a, b) = (s.frame(1, S as u32, S as u32), s.frame(2, S as u32, S as u32));
    let mid = S / 2 * S + S / 2;
    assert!(a[mid][0] > a[mid][2] * 2.0 && b[mid][2] > b[mid][0] * 2.0, "left {:?} right {:?}", a[mid], b[mid]);
    assert!(worst(&a) < 0.4 && worst(&b) < 0.4, "{} {}", worst(&a), worst(&b));
}
/// A timeline of the half in front is as wide as high; a half-equirectangular picture fills it, and what a 360 timeline of the same shows there is the same.
#[test]
fn the_half_in_front_is_a_timeline() {
    let s = Set::new("b-vr180-half");
    // a half-equirectangular picture of the grid itself
    let want: Vec<(f64, f64)> = grid().into_iter().map(|(a, b)| spot(a, b)).collect();
    let px = (0..S * S)
        .map(|k| {
            let (x, y) = ((k % S) as f64 + 0.5, (k / S) as f64 + 0.5);
            let v = 0.05 + want.iter().map(|(gx, gy)| 0.85 * (-((x - gx).powi(2) + (y - gy).powi(2)) / 12.5).exp()).sum::<f64>();
            [v as f32, v as f32, v as f32, 1.0]
        })
        .collect();
    let m = s.picture("half.png", S, S, px);
    s.call("media_set", json!({"op": "set", "ids": [m], "values": {"projection": "half_equirect"}}));
    half_in_front(&s, &m, false);
    assert!(worst(&s.frame(0, S as u32, S as u32)) < 0.05);
    let told = s.call("timeline", json!({"op": "settings"}));
    assert!(told.to_string().contains("\"vr180\":true"), "{told}");
    // the shape is said
    s.call("timeline", json!({"op": "create", "name": "flat", "rate": "25", "size": [1920, 1080]}));
    assert!(s.no("timeline", json!({"op": "settings", "values": {"vr180": true}})).contains("as wide as high"));
}
/// A patch: what is at a place becomes a flat timeline and goes back there. Untouched it changes nothing; what covers it there covers that place alone.
#[test]
fn a_patch_covers_its_place_alone() {
    let s = Set::new("b-vr180-patch");
    let (w, h) = (1024usize, 512usize);
    let px = (0..w * h)
        .map(|k| {
            let (u, v) = ((k % w) as f32 / w as f32, (k / w) as f32 / h as f32);
            [0.3 + 0.2 * (u * 31.0).sin() * (v * 9.0).cos(), 0.4 + 0.2 * (u * 7.0 + v * 13.0).sin(), 0.5 + 0.3 * v, 1.0]
        })
        .collect();
    let m = s.picture("all.png", w, h, px);
    s.call("media_set", json!({"op": "set", "ids": [m], "values": {"projection": "equirect"}}));
    s.call("timeline", json!({"op": "create", "name": "360", "rate": "25", "size": [w, h], "values": {"sphere": true}}));
    let c = s.call("place", json!({"source": {"media": m, "duration": "5f"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    s.call("immersive", json!({"op": "turn", "clips": [c], "yaw": 20, "pitch": 0, "roll": 0}));
    let was = s.frame(0, w as u32, h as u32);
    let bytes = pn_model::serialize::project_bytes(&s.app.project(), None).unwrap();
    let o = s.call("immersive", json!({"op": "patch", "clips": [c], "yaw": 40, "pitch": -50, "fov": 50}));
    println!("{o}");
    // one step back, and again
    let after = pn_model::serialize::project_bytes(&s.app.project(), None).unwrap();
    s.app.engine.doc.undo();
    assert!(pn_model::serialize::project_bytes(&s.app.project(), None).unwrap() == bytes, "undo");
    s.app.engine.doc.redo();
    assert!(pn_model::serialize::project_bytes(&s.app.project(), None).unwrap() == after, "redo");
    let now = s.frame(0, w as u32, h as u32);
    let e = was.iter().zip(&now).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
    assert!(e < 0.03, "an untouched patch changes {e}");
    // a colour over the place, in the patch's own timeline
    let flat = o["timeline"].as_str().unwrap().to_string();
    let card = s.picture("card.png", 64, 64, vec![[1.0, 0.0, 1.0, 1.0]; 64 * 64]);
    s.call("timeline", json!({"op": "activate", "timeline": flat}));
    s.call("place", json!({"source": {"media": card, "duration": "5f"}, "mode": "overwrite", "at": "0f", "track": "V2"}));
    let active = s.app.project().sequences.values().find(|q| q.name == "360").unwrap().id;
    s.call("timeline", json!({"op": "activate", "timeline": format!("timeline:{active}")}));
    let cov = s.frame(0, w as u32, h as u32);
    // the direction of the place, and one far from it
    let at = |lon: f64, lat: f64| cov[(((lat / 180.0 + 0.5) * h as f64) as usize).min(h - 1) * w + (((lon / 360.0 + 0.5) * w as f64) as usize).min(w - 1)];
    let (inside, outside) = (at(40.0, 50.0), at(-120.0, 10.0));
    let below = was[(((10.0 / 180.0 + 0.5) * h as f64) as usize) * w + ((-120.0 / 360.0 + 0.5) * w as f64) as usize];
    assert!(inside[0] > 0.9 && inside[1] < 0.1 && inside[2] > 0.9, "{inside:?}");
    assert!((0..3).all(|k| (outside[k] - below[k]).abs() < 0.03), "{outside:?} {below:?}");
    assert!(s.no("immersive", json!({"op": "patch", "clips": [c], "pitch": 100})).contains("pitch"));
}
/// What a headset shows, without one: both eyes of a look into the timeline, side by side.
#[test]
fn what_a_headset_shows() {
    let s = Set::new("b-vr180-headset");
    let side = 1024;
    let (l, r) = (fisheye(side, 180.0, [1.0, 0.3, 0.3]), fisheye(side, 180.0, [0.3, 0.3, 1.0]));
    let px = (0..side).flat_map(|y| l[y * side..(y + 1) * side].iter().chain(&r[y * side..(y + 1) * side]).copied().collect::<Vec<_>>()).collect();
    let m = s.picture("two.png", side * 2, side, px);
    s.call("media_set", json!({"op": "set", "ids": [m], "values": {"projection": "fisheye"}}));
    half_in_front(&s, &m, true);
    let o = pn_gpu::autorelease(|| s.app.call(&Ctx::none(), "immersive", json!({"op": "view", "yaw": 10, "pitch": 5, "fov": 90, "eye": "side_by_side", "width": 640, "format": "png", "at": "0f"}))).unwrap();
    assert_eq!(o.json["size"], json!([1280, 360]));
    let p = s.dir.join("seen.png");
    std::fs::write(&p, &o.images[0].bytes).unwrap();
    let i = pn_media::load_image(&p).unwrap();
    let (a, b) = (i.px[180 * 1280 + 320], i.px[180 * 1280 + 960]);
    assert!(a[0] > a[2] && b[2] > b[0], "{a:?} {b:?}");
    s.call("immersive", json!({"op": "viewer", "on": true, "yaw": 10, "pitch": 5, "fov": 90, "eye": "side_by_side"}));
    assert_eq!(s.app.engine.playback.view().eye, 3);
}
/// Files of the half in front say so: read back, they are that half again.
#[test]
fn files_say_the_half_in_front() {
    use pn_demux::around::equirect;
    for (name, entry, want) in [("half", equirect(true, 0), "half_equirect"), ("beside", equirect(true, 2), "equirect eyes=left_right cut=0,0,0.25,0.25"), ("whole", equirect(false, 0), "equirect")] {
        // (the boxes of a sample entry, read as the reader of movies reads them)
        let mut v = pn_demux::VideoDesc::default();
        let mut at = 0;
        while at + 8 <= entry.len() {
            let n = u32::from_be_bytes(entry[at..at + 4].try_into().unwrap()) as usize;
            let t: [u8; 4] = entry[at + 4..at + 8].try_into().unwrap();
            pn_demux::around::entry(&t, &entry[at + 8..at + n], &mut v);
            at += n;
        }
        assert_eq!(v.projection, want, "{name}");
    }
}
