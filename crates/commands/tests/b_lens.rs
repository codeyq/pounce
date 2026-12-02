//! clip-lens-correction: the amount of a distortion, the one that is found in the edges of a picture, and the profile of the lens that a file names. A
//! grid that a lens has bent is straight within 0.3 % of the height when it is corrected.
mod cutting;
use cutting::*;
use pn_base::*;
use pn_model::*;
use serde_json::json;
use std::sync::Arc;

const W: usize = 640;
const H: usize = 360;
const HALF: f64 = 367.151_195_016_8; // √(320² + 180²)
/// What a lens does to a place (from the middle, 1 at the corners): the recorded one of a place in the world.
#[derive(Copy, Clone)]
enum Bend {
    /// r -> r / (1 - k r²)
    Division(f64),
    /// r -> r (1 + a r²): the model of most lens data.
    Polynomial(f64),
}
impl Bend {
    fn recorded(self, r: f64) -> f64 {
        match self {
            Bend::Division(k) => r / (1.0 - k * r * r),
            Bend::Polynomial(a) => r * (1.0 + a * r * r),
        }
    }
    /// The world's radius of a recorded one, by halving.
    fn world(self, r: f64) -> f64 {
        let (mut lo, mut hi) = (0.0, 2.0);
        for _ in 0..80 {
            let m = (lo + hi) / 2.0;
            if self.recorded(m) < r { lo = m } else { hi = m }
        }
        lo
    }
}
const CELL: f64 = 0.22;
/// Distance of a place of the world to the nearest line of the grid.
fn grid(x: f64, y: f64) -> f64 {
    let d = |v: f64| {
        let f = (v / CELL + 0.37).rem_euclid(1.0);
        f.min(1.0 - f) * CELL
    };
    d(x).min(d(y))
}
fn film(name: &str, b: Bend) -> Film {
    picture_film(name, 13, (W, H), (W as u32, H as u32), move |_, x, y| {
        let (u, v) = ((x as f64 - W as f64 / 2.0) / HALF, (y as f64 - H as f64 / 2.0) / HALF);
        let r = u.hypot(v).max(1e-9);
        let k = b.world(r) / r;
        let line = (1.6 - grid(u * k, v * k) * HALF).clamp(0.0, 1.0);
        [(0.85 - 0.7 * line) as f32; 3]
    })
}
/// How far the upright and the level lines of a picture of the grid bend: the most that a place of one lies off its best straight line, as a share of the
/// height. Lines of which enough is seen.
fn crooked(p: &[[f32; 4]]) -> f64 {
    let dark = |x: usize, y: usize| (0.85 - p[y * W + x][1] as f64).max(0.0);
    let mut worst = 0f64;
    let mut lines = 0;
    for level in [true, false] {
        let (n, m) = if level { (H, W) } else { (W, H) };
        let at = |along: usize, across: usize| if level { dark(along, across) } else { dark(across, along) };
        // lines that are found on the middle of the picture, then followed to both sides
        let mid = m / 2;
        let mut starts = vec![];
        for j in 3..n - 3 {
            if at(mid + 7, j) > 0.3 && at(mid + 7, j) >= at(mid + 7, j - 1) && at(mid + 7, j) > at(mid + 7, j + 1) {
                starts.push(j as f64 + 0.5)
            }
        }
        for s in starts {
            let mut pts: Vec<(f64, f64)> = vec![];
            for side in [1i64, -1] {
                let mut y = s;
                let mut x = mid as i64 + 7;
                while x > 3 && x < m as i64 - 3 {
                    let c = y.floor() as i64;
                    if c < 4 || c >= n as i64 - 4 {
                        break;
                    }
                    let (mut a, mut b) = (0.0, 0.0);
                    for k in -3..=3 {
                        let v = at(x as usize, (c + k) as usize);
                        (a, b) = (a + v, b + v * ((c + k) as f64 + 0.5));
                    }
                    // where lines cross the other one is everywhere
                    if a > 0.4 && a < 2.6 {
                        y += (b / a - y).clamp(-0.6, 0.6);
                        pts.push((x as f64 + 0.5, b / a));
                    }
                    x += side;
                }
            }
            if pts.len() < m / 2 {
                continue;
            }
            let k = pts.len() as f64;
            let (mx, my) = (pts.iter().map(|p| p.0).sum::<f64>() / k, pts.iter().map(|p| p.1).sum::<f64>() / k);
            let slope = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>() / pts.iter().map(|p| (p.0 - mx).powi(2)).sum::<f64>();
            // (single places are a pixel off by noise: groups of eight)
            for g in pts.chunks(8).filter(|g| g.len() == 8) {
                let off = g.iter().map(|p| p.1 - my - slope * (p.0 - mx)).sum::<f64>() / 8.0;
                worst = worst.max(off.abs())
            }
            lines += 1;
        }
    }
    assert!(lines >= 6, "only {lines} lines were followed");
    worst / H as f64
}
#[test]
fn a_grid_is_straight_within_three_thousandths() {
    for (i, b) in [Bend::Division(-0.25), Bend::Division(-0.1), Bend::Division(0.12), Bend::Polynomial(-0.09), Bend::Polynomial(0.06)].into_iter().enumerate() {
        let f = film(&format!("lens{i}"), b);
        let bent = crooked(&f.picture(3));
        let o = f.call("lens", json!({"op": "analyze", "clips": [f.clip]}));
        let row = &o["clips"][0];
        let straight = crooked(&f.picture(3));
        println!("{i}: {bent:.4} -> {straight:.4} {row}");
        assert!(bent > 0.006, "it was bent: {bent}");
        assert!(straight <= 0.003, "{i}: {bent} -> {straight}, {row}");
        assert!(row["edges"].as_u64().unwrap() >= 4 && row["bend_after"].as_f64() < row["bend_before"].as_f64(), "{row}");
        if let Bend::Division(k) = b {
            let d = if k > 0.0 { 2.0 * k } else { k };
            assert!((row["distort"].as_f64().unwrap() - d).abs() < 0.02, "{d}: {row}");
        }
        // it is the parameter of the clip, one step takes it back
        assert!((f.clip().video.get(schemas::clip_video(), schemas::cv::DISTORT, Time::ZERO)[0] as f64 - row["distort"].as_f64().unwrap()).abs() < 1e-4);
        f.undo();
        assert!(f.clip().video.is_empty() && (crooked(&f.picture(3)) - bent).abs() < 1e-9);
        // the amount by hand does the same
        f.call("param_set", json!({"target": f.clip, "values": {"distort": row["distort"]}}));
        assert!((crooked(&f.picture(3)) - straight).abs() < 1e-6);
    }
}
#[test]
fn what_has_no_lines_is_refused() {
    let f = picture_film("nolens", 13, (W, H), (W as u32, H as u32), |_, x, y| [0.5 + 0.2 * ((x * 0.031).sin() * (y * 0.043).cos()); 3]);
    let e = f.no("lens", json!({"op": "analyze", "clips": [f.clip]}));
    assert!(e.contains("nothing long and straight"), "{e}");
    let e = f.no("lens", json!({"op": "save", "clip": f.clip}));
    assert!(e.contains("names neither a lens nor a camera"), "{e}");
}
/// A file says what it was recorded with.
fn says(f: &Film, camera: &str, lens: &str, focal: &str) {
    let mut p = Project::clone(&f.app.project());
    let id = pn_commands::id_of(&f.media).unwrap();
    let m = Arc::make_mut(p.media.get_mut(&id).unwrap());
    for (k, v) in [("camera.model", camera), ("lens", lens), ("focal_length", focal)] {
        if v.is_empty() { m.info.meta.remove(k); } else { m.info.meta.insert(k.into(), v.into()); }
    }
    f.app.engine.doc.reset(p);
}
#[test]
fn profiles_are_found_by_what_a_file_names() {
    let f = picture_film("profiles", 3, (W, H), (W as u32, H as u32), |_, x, _| [x / W as f32; 3]);
    let distort = |f: &Film| f.clip().video.get(schemas::clip_video(), schemas::cv::DISTORT, Time::ZERO)[0];
    says(&f, "Zf", "NIKKOR Z 24-120mm f/4 S", "24.0 mm");
    assert!(f.no("lens", json!({"op": "save", "clip": f.clip})).contains("nothing to keep"));
    f.call("param_set", json!({"target": f.clip, "values": {"distort": -0.12}}));
    f.call("fx", json!({"op": "add", "target": f.clip, "type": "chromatic_correction", "values": {"red": 1.5, "blue": -0.75, "purple": 40, "green": 15}}));
    let o = f.call("lens", json!({"op": "save", "clip": f.clip}));
    let key = o["key"].as_str().unwrap().to_string();
    assert_eq!((o["name"].as_str(), o["values"]["distort"].as_f64(), o["values"]["red"].as_f64()), (Some("NIKKOR Z 24-120mm f/4 S 24 mm"), Some(-0.12), Some(1.5)), "{o}");
    // the same lens further in has another
    says(&f, "Zf", "NIKKOR Z 24-120mm f/4 S", "85.0 mm");
    f.call("param_set", json!({"target": f.clip, "values": {"distort": 0.04}}));
    f.call("fx", json!({"op": "clear", "target": f.clip}));
    f.call("lens", json!({"op": "save", "clip": f.clip}));
    // what the file names decides, not what the clip has
    for (camera, lens, focal, want) in [
        ("Zf", "NIKKOR Z 24-120mm f/4 S", "24.0 mm", Some((-0.12f32, 1))),
        ("Zf", "nikkor z 24-120MM f/4 s", "25.0 mm", Some((-0.12, 1))),
        ("Zf", "NIKKOR Z 24-120mm f/4 S", "85.0 mm", Some((0.04, 0))),
        ("Zf", "NIKKOR Z 24-120mm f/4 S", "50.0 mm", None),
        ("Z8", "NIKKOR Z 24-120mm f/4 S", "24.0 mm", None),
        ("Zf", "NIKKOR Z 50mm f/1.8 S", "24.0 mm", None),
        ("", "", "", None),
    ] {
        says(&f, camera, lens, focal);
        f.call("param_set", json!({"target": f.clip, "values": {"distort": 0.33}}));
        f.call("fx", json!({"op": "clear", "target": f.clip}));
        match want {
            Some((d, fx)) => {
                let o = f.call("lens", json!({"op": "apply", "clips": [f.clip]}));
                assert!((distort(&f) - d).abs() < 1e-5 && f.clip().fx.len() == fx, "{camera} {lens} {focal}: {} {o}", distort(&f));
                if fx > 0 {
                    let s = schemas::video_fx("chromatic_correction").unwrap();
                    let of = |k: &str| f.clip().fx[0].params.float(s, k, Time::ZERO);
                    assert!([("red", 1.5), ("blue", -0.75), ("purple", 40.0), ("green", 15.0)].iter().all(|(k, v)| (of(k) - v).abs() < 1e-5), "{:?}", ["red", "blue", "purple", "green"].map(of));
                }
            }
            None => {
                let e = f.no("lens", json!({"op": "apply", "clips": [f.clip]}));
                assert!(e.contains("none of the clips has a profile") && e.contains(if lens.is_empty() { "names no lens" } else { "no profile for" }), "{e}");
            }
        }
    }
    // they are things of the library: renamed, removed, put back
    assert_eq!(f.call("lens", json!({"op": "list"}))["profiles"].as_array().unwrap().len(), 2);
    f.call("library", json!({"op": "set", "keys": [key], "name": "Mine"}));
    assert_eq!(f.call("lens", json!({"op": "list", "text": "mine"}))["profiles"].as_array().unwrap().len(), 1);
    f.call("library", json!({"op": "remove", "keys": [key]}));
    assert_eq!(f.call("lens", json!({"op": "list"}))["profiles"].as_array().unwrap().len(), 1);
    f.call("library", json!({"op": "restore", "keys": [key]}));
    assert_eq!(f.call("lens", json!({"op": "list"}))["profiles"].as_array().unwrap().len(), 2);
}
