//! Titles and graphics through commands, in numbers: rolls (title-scroll), watermarks (title-watermark), callouts and counters (title-callouts), templates
//! (title-templates).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: usize = 640;
const H: usize = 360;
struct Rig(Arc<App>);
impl Rig {
    /// A timeline of 12 s: a plain picture on V1.
    fn new() -> Rig {
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        let c = Clip { id: 51, name: "Ground".into(), kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 12, ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence {
            name: "T".into(),
            width: W as u32,
            height: H as u32,
            rate: FrameRate::new(25, 1),
            video: vec![Arc::new(Track { id: 5, clips: vec![Arc::new(c)], ..Default::default() })],
            ..Default::default()
        });
        Rig(App::new(Engine::with(Document::new(p))))
    }
    /// The same without the picture.
    fn empty() -> Rig {
        let r = Rig::new();
        r.ok("edit", json!({"op": "delete", "clips": ["clip:51"]}));
        r
    }
    fn call(&self, tool: &str, a: Value) -> Result<Value> {
        self.0.call(&Ctx::none(), tool, a).map(|o| o.json)
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    #[track_caller]
    fn no(&self, tool: &str, a: Value) -> String {
        match self.call(tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} should fail: {o}"),
            Err(e) => format!("{e:#}"),
        }
    }
    fn p(&self) -> ProjectRef {
        self.0.engine.doc.snapshot()
    }
    fn seq(&self) -> SequenceRef {
        self.p().active().unwrap().clone()
    }
    fn picture(&self, t: f64) -> Vec<[f32; 4]> {
        let o = pn_render::RenderOpts { exact: true, transparent: true, ..pn_render::RenderOpts::new(W as u32, H as u32) };
        self.0.engine.render_frame(&self.seq(), Time::from_secs(t), &o).unwrap().px
    }
}
fn id(v: &Value) -> Id {
    v.as_str().unwrap_or_else(|| panic!("{v}"))[5..].parse().unwrap()
}
/// Where there is ink: x0, y0, x1, y1, and how much.
fn ink(px: &[[f32; 4]], on: impl Fn([f32; 4]) -> bool) -> ([f64; 4], f64) {
    let (mut b, mut n) = ([f64::MAX, f64::MAX, 0.0f64, 0.0f64], 0.0);
    for (i, c) in px.iter().enumerate() {
        if on(*c) {
            let (x, y) = ((i % W) as f64, (i / W) as f64);
            b = [b[0].min(x), b[1].min(y), b[2].max(x + 1.0), b[3].max(y + 1.0)];
            n += 1.0
        }
    }
    (b, n)
}
fn lit(c: [f32; 4]) -> bool {
    c[3] > 0.5 && c[0] > 0.5
}

// ------------------------------------------------------------------ title-scroll
/// A roll that goes too fast is said with its speed, and what would do; one that is not in whole pixels too. The numbers are those of the pictures.
#[test]
fn fast_rolls_are_told_with_their_numbers() {
    let r = Rig::empty();
    let lines = (1..=30).map(|i| format!("Line {i}")).collect::<Vec<_>>().join("\n");
    let o = r.ok("title", json!({"op": "add", "text": lines, "at": 0.0, "dur": 4.0, "values": {"roll": "roll_up", "size": 48}}));
    let c = o["clip"].clone();
    let notes = r.ok("title", json!({"op": "check", "clips": [c]}));
    let text = notes.to_string();
    assert!(text.contains("roll_too_fast") && text.contains("roll_uneven"), "{text}");
    // pixels per frame, from two pictures
    let top = |t: f64| ink(&r.picture(t), |c| c[3] > 0.5).0[1];
    // the first line while it comes in from below
    let (a, b) = (top(0.2), top(0.4));
    let per_frame = (a - b) / 5.0;
    let said: f64 = text.split("pixels per frame").next().unwrap().rsplit(['(', ' ']).find(|x| x.parse::<f64>().is_ok()).unwrap().parse().unwrap();
    assert!((per_frame - said).abs() < 0.3, "{per_frame} in the pictures, {said} is told: {text}");
    // the length that is told is enough
    let dur: f64 = text.split("a length of ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    let frames = ((dur + 0.1) * 25.0).ceil() as i64;
    r.ok("trim", json!({"op": "resize", "clip": c, "edge": "tail", "to": format!("00:00:{:02}:{:02}", frames / 25, frames % 25)}));
    let slow = r.ok("title", json!({"op": "check", "clips": [c]})).to_string();
    assert!(!slow.contains("roll_too_fast"), "{slow}");
    r.ok("param_set", json!({"target": format!("title:{}", id(&c)), "values": {"roll_snap": true}}));
    assert!(!r.ok("title", json!({"op": "check", "clips": [c]})).to_string().contains("roll_uneven"));
    // a crawl is told the same way, with its own numbers
    let r = Rig::empty();
    let o = r.ok("title", json!({"op": "add", "text": "A long line of text that goes from the right to the left", "at": 0.0, "dur": 2.0, "values": {"roll": "crawl_left", "size": 60}}));
    let text = r.ok("title", json!({"op": "check", "clips": [o["clip"]]})).to_string();
    assert!(text.contains("roll_too_fast"), "{text}");
    let left = |t: f64| ink(&r.picture(t), |c| c[3] > 0.5).0[0];
    let per_frame = (left(0.2) - left(0.4)) / 5.0;
    let said: f64 = text.split("pixels per frame").next().unwrap().rsplit(['(', ' ']).find(|x| x.parse::<f64>().is_ok()).unwrap().parse().unwrap();
    assert!((per_frame - said).abs() < 0.5, "{per_frame} in the pictures, {said} is told");
    let dur: f64 = text.split("a length of ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    let frames = ((dur + 0.1) * 25.0).ceil() as i64;
    r.ok("trim", json!({"op": "resize", "clip": o["clip"], "edge": "tail", "to": format!("00:00:{:02}:{:02}", frames / 25, frames % 25)}));
    assert!(!r.ok("title", json!({"op": "check", "clips": [o["clip"]]})).to_string().contains("roll_too_fast"));
    // one that stands is not told anything about its speed
    let o = r.ok("title", json!({"op": "add", "text": "Short", "at": 0.0, "dur": 2.0}));
    assert!(!r.ok("title", json!({"op": "check", "clips": [o["clip"]]})).to_string().contains("roll"));
    // two columns: what is before the tab ends where what is behind it begins, on every line
    let r = Rig::empty();
    let o = r.ok("title", json!({"op": "add", "text": "Director\tA. Long Name\nCamera\tB. N.\nSound and music\tC.", "at": 0.0, "dur": 4.0, "values": {"size": 60, "line_spacing": 2.5}}));
    assert!(o["clip"].is_string());
    let px = r.picture(1.0);
    let rows = {
        let full: Vec<bool> = (0..H).map(|y| (0..W).any(|x| px[y * W + x][3] > 0.3)).collect();
        let mut v: Vec<(usize, usize)> = vec![];
        for (y, on) in full.iter().enumerate().filter(|x| *x.1) {
            let _ = on;
            match v.last_mut() {
                Some(l) if y - l.1 < 5 => l.1 = y,
                _ => v.push((y, y)),
            }
        }
        v
    };
    assert_eq!(rows.len(), 3, "{rows:?}");
    // the widest gap of a row is the gutter, at the same place on all of them
    let gutter = |r: &(usize, usize)| {
        let on: Vec<usize> = (0..W).filter(|x| (r.0..=r.1).any(|y| px[y * W + x][3] > 0.3)).collect();
        on.windows(2).map(|w| (w[0], w[1])).max_by_key(|w| w.1 - w.0).unwrap()
    };
    let g: Vec<_> = rows.iter().map(gutter).collect();
    assert!(g.windows(2).all(|w| w[0].0.abs_diff(w[1].0) <= 3 && w[0].1.abs_diff(w[1].1) <= 4), "{g:?}");
}

// ------------------------------------------------------------------ title-watermark
#[test]
fn a_watermark_without_a_range_is_on_all_of_it() {
    let r = Rig::new();
    let o = r.ok("title", json!({"op": "watermark", "text": "DRAFT"}));
    let c = r.seq().clip(id(&o["clip"])).unwrap().clone();
    assert_eq!((c.start, c.end()), (Time::ZERO, Time::SECOND * 12));
    let plain = Rig::new();
    for t in [0.0, 6.0, 11.96] {
        let n = r.picture(t).iter().zip(&plain.picture(t)).filter(|(a, b)| a != b).count();
        assert!(n > 100, "at {t}: {n} pixels");
    }
}

/// A picture and a text as watermark in all nine places, wide and tall: every pixel is the half of the picture over what is there, inside of its box and nowhere
/// else; a text is as far from the edges as it says, also by the distance that is the usual one; in the range alone; as large as it says.
#[test]
fn a_watermark_is_to_the_pixel_at_every_anchor() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b_titles");
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(format!("{}-mark.png", std::process::id())).to_string_lossy().to_string();
    let img = pn_media::Image { w: 40, h: 20, px: vec![[1.0, 0.0, 0.0, 1.0]; 800], color_space: "srgb".into() };
    pn_media::save_image(std::path::Path::new(&f), &img, pn_media::ImageFormat::Png16, 1.0).unwrap();
    for (w, h) in [(640usize, 360usize), (360, 640)] {
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        let c = Clip { id: 51, name: "Ground".into(), kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 12, ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: w as u32, height: h as u32, rate: FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 5, clips: vec![Arc::new(c)], ..Default::default() })], ..Default::default() });
        let r = Rig(App::new(Engine::with(Document::new(p))));
        let shot = |t: f64| {
            let o = pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(w as u32, h as u32) };
            r.0.engine.render_frame(&r.seq(), Time::from_secs(t), &o).unwrap().px
        };
        let bare = shot(5.0);
        let m = r.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
        for (n, place) in pn_engine::burnin::PLACES.iter().enumerate() {
            // a quarter of the width, 5 % of the shorter side from the edges
            r.ok("title", json!({"op": "watermark", "media": m, "position": place, "size": 25, "margin": 5, "opacity": 40, "from": 2.0, "to": 8.0}));
            let (mw, mh, e) = (w as f64 * 0.25, w as f64 * 0.125, w.min(h) as f64 * 0.05);
            let at = |i: usize, size: f64, mine: f64| [e, (size - mine) * 0.5, size - e - mine][i];
            let (x0, y0) = (at(n % 3, w as f64, mw), at(n / 3, h as f64, mh));
            let px = shot(5.0);
            for y in 0..h {
                for x in 0..w {
                    let (a, b) = (px[y * w + x], bare[y * w + x]);
                    let (u, v) = (x as f64 + 0.5, y as f64 + 0.5);
                    if u > x0 + 1.0 && u < x0 + mw - 1.0 && v > y0 + 1.0 && v < y0 + mh - 1.0 {
                        let red = [1.0, 0.0, 0.0];
                        assert!((0..3).all(|k| (a[k] - (0.4 * red[k] + 0.6 * b[k])).abs() < 0.004), "{place} {w}x{h} {x},{y}: {a:?} over {b:?}");
                    } else if u < x0 - 1.0 || u > x0 + mw + 1.0 || v < y0 - 1.0 || v > y0 + mh + 1.0 {
                        assert_eq!(a, b, "{place} {w}x{h} {x},{y}");
                    }
                }
            }
            for t in [1.9, 8.1] {
                assert_eq!(shot(t), bare, "{place} at {t}");
            }
            // a text
            for margin in [Some(10.0), Some(4.0), None] {
                let mut a = json!({"op": "watermark", "text": "DRAFT", "position": place, "size": 10, "opacity": 100});
                if let Some(m) = margin {
                    a["margin"] = json!(m)
                }
                let o = r.ok("title", a);
                let c = r.seq().clip(id(&o["clip"])).unwrap().clone();
                let b = pn_render::titles::measure(&r.seq(), &c, c.start, w as u32, h as u32).text;
                let e = (w.min(h) as f64 * margin.unwrap_or(4.0) / 100.0) as f32;
                let (l, t) = ([e, (w as f32 - b.w) * 0.5, w as f32 - e - b.w][n % 3], [e, (h as f32 - b.h) * 0.5, h as f32 - e - b.h][n / 3]);
                assert!((b.x - l).abs() < 0.6 && (b.y - t).abs() < 0.6, "{place} {w}x{h}, {margin:?}: {b:?}, not at {l},{t}");
                let px = shot(5.0);
                let ink: Vec<(f32, f32)> = (0..w * h).filter(|i| px[*i][0] > bare[*i][0] + 0.1).map(|i| ((i % w) as f32, (i / w) as f32)).collect();
                assert!(ink.len() > 30 && ink.iter().all(|(x, y)| *x >= b.x - 2.0 && *x <= b.r() + 1.0 && *y >= b.y - 2.0 && *y <= b.b() + 1.0), "{place}: {} pixels of {b:?}", ink.len());
            }
        }
        // twice the size is twice as wide
        let wide = |s: f64| {
            let o = r.ok("title", json!({"op": "watermark", "text": "DRAFT", "size": s}));
            let c = r.seq().clip(id(&o["clip"])).unwrap().clone();
            pn_render::titles::measure(&r.seq(), &c, c.start, w as u32, h as u32).ink.w
        };
        assert!((wide(16.0) / wide(8.0) - 2.0).abs() < 0.08, "{} {}", wide(16.0), wide(8.0));
    }
    let _ = std::fs::remove_file(f);
}

// ------------------------------------------------------------------ title-callouts
/// Every callout at its start, in its middle and at its end: where its ink is, how much of it, in what colour.
#[test]
fn callouts_are_where_they_are_put() {
    const K: f64 = H as f64 / 1080.0;
    let amber = |c: [f32; 4]| c[3] > 0.3 && c[0] / c[3] > 0.8 && c[2] / c[3] < 0.35;
    let made = |t: &str, v: Value| {
        let r = Rig::empty();
        r.ok("generator", json!({"op": "add", "type": t, "at": "00:00:00:00", "dur": "00:00:06:00", "values": v}));
        r
    };
    let near = |a: f64, b: f64, tol: f64, what: &str| assert!((a - b).abs() <= tol, "{what}: {a:.1}, not {b:.1}");
    // an arrow of 300 px@1080 that points to the right: it is drawn from its tail, stands whole, and leaves
    let r = made("callout.arrow", json!({"size": [300, 0], "rotation": 0, "center": [0.5, 0.5], "width": 15, "arrow_head": 60}));
    let (b, n) = ink(&r.picture(3.0), amber);
    println!("arrow {b:?} {n}");
    // what is set is what is told, also when it is the default of the node's kind; what is not set is what the node has
    let clip = r.seq().video.iter().flat_map(|t| &t.clips).next().unwrap().id;
    let told = r.ok("param_get", json!({"target": format!("generator:{clip}"), "all": true}));
    let of = |id: &str| told["params"].as_array().unwrap().iter().find(|p| p["id"] == id).unwrap()["value"].clone();
    assert!(of("rotation") == json!(0) && of("size") == json!([300, 0]) && of("heads") == json!("end"), "{told}");
    let c = of("color");
    assert!(c[0] == json!(1) && (c[1].as_f64().unwrap() - 0.769).abs() < 0.01 && c[2] == json!(0), "the colour that it has: {c}");
    near(b[0], 320.0 - 150.0 * K - 2.0, 3.0, "its tail");
    near(b[2], 320.0 + 150.0 * K + 30.0 * K, 2.0, "its tip");
    near((b[1] + b[3]) / 2.0, 180.0, 1.0, "its line");
    near(b[3] - b[1], 66.0 * K, 2.0, "its head");
    assert!(ink(&r.picture(0.0), amber).1 < 0.35 * n, "nothing but its head at the start");
    let half = ink(&r.picture(0.28), amber);
    assert!(half.0[0] < b[0] + 3.0 && half.0[2] < b[2] - 4.0, "from its tail on: {:?} of {b:?}", half.0);
    assert!(ink(&r.picture(5.97), |c| c[3] > 0.2).1 == 0.0, "gone at the end");
    // a circle about its middle
    let r = made("callout.circle", json!({"size": [240, 240], "center": [0.25, 0.5], "width": 12}));
    let (b, n) = ink(&r.picture(3.0), amber);
    for (i, want) in [160.0 - 126.0 * K, 180.0 - 126.0 * K, 160.0 + 126.0 * K, 180.0 + 126.0 * K].into_iter().enumerate() {
        near(b[i], want, 1.5, "circle")
    }
    let ring = std::f64::consts::PI * ((126.0 * K).powi(2) - (114.0 * K).powi(2));
    assert!((n / ring - 1.0).abs() < 0.15, "{n} of {ring}");
    assert!(ink(&r.picture(0.0), amber).1 < 0.2 * n && ink(&r.picture(5.97), |c| c[3] > 0.2).1 == 0.0);
    // a box: its outline, and the light inside of it
    let r = made("callout.box", json!({"size": [480, 270], "center": [0.5, 0.5], "width": 9, "fill_opacity": 40}));
    let px = r.picture(3.0);
    let at = |x: f64, y: f64| px[(180.0 + y * K).floor() as usize * W + (320.0 + x * K).floor() as usize];
    assert!((at(0.0, 0.0)[3] - 0.4).abs() < 0.02 && amber([at(0.0, 0.0)[0] / 0.4, at(0.0, 0.0)[1] / 0.4, at(0.0, 0.0)[2] / 0.4, 1.0]), "{:?}", at(0.0, 0.0));
    assert!(at(240.0, 0.0)[3] > 0.9 && at(0.0, -135.0)[3] > 0.9 && at(260.0, 0.0)[3] < 0.01 && at(0.0, 150.0)[3] < 0.01);
    // a bar fills as far as its number, the number is the one that is told
    let r = made("callout.progress", json!({"from": 0, "to": 50, "length": [600, 0], "center": [0.5, 0.5], "width": 30}));
    let (b, _) = ink(&r.picture(3.0), |c| amber(c) && c[3] > 0.9);
    near(b[0], 320.0 - 300.0 * K - 15.0 * K, 1.5, "where the bar begins");
    near(b[2], 320.0 + 15.0 * K, 1.5, "half of it");
    let (early, _) = ink(&r.picture(0.3), |c| amber(c) && c[3] > 0.9);
    assert!(early[2] < b[2] - 10.0, "it fills: {early:?}");
    let track = ink(&r.picture(3.0), |c| c[3] > 0.15 && c[3] < 0.5);
    near(track.0[2], 320.0 + 300.0 * K + 15.0 * K, 1.5, "its track");
    // a magnifier shows what is under its point, enlarged about it, inside of its lens
    let r = Rig::new();
    r.ok("edit", json!({"op": "delete", "clips": ["clip:51"]}));
    r.ok("place", json!({"source": {"kind": "generator", "generator": "checkerboard", "duration": "6", "params": {"size": 120, "a": "#000000", "b": "#ffffff"}}, "mode": "overwrite", "at": "0"}));
    let clip = r.seq().video[0].clips[0].id;
    let bare = r.picture(1.0);
    r.ok("generator", json!({"op": "add", "type": "callout.magnifier", "clip": format!("clip:{clip}"), "values": {"looks_at": [0.3, 0.4], "center": [0.7, 0.5], "size": [0.2, 0.2], "enlargement": [2, 2]}}));
    let px = r.picture(1.0);
    let get = |p: &[[f32; 4]], x: f64, y: f64| p[y.round() as usize * W + x.round() as usize][0];
    let (mut same, mut wrong, mut out) = (0, 0, 0);
    for j in -60..=60i32 {
        for i in -60..=60i32 {
            let d = (i as f64 / (0.2 * 640.0)).hypot(j as f64 / (0.2 * 360.0));
            let (x, y) = (0.7 * W as f64 + i as f64, 0.5 * H as f64 + j as f64);
            let (sx, sy) = (0.3 * W as f64 + i as f64 / 2.0, 0.4 * H as f64 + j as f64 / 2.0);
            // not where two fields meet
            let edge = [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0)].iter().any(|k| get(&bare, sx + k.0, sy + k.1) != get(&bare, sx, sy));
            if d < 0.85 && !edge {
                if (get(&px, x, y) - get(&bare, sx, sy)).abs() < 0.05 { same += 1 } else { wrong += 1 }
            }
        }
    }
    for y in 0..H {
        for x in 0..W / 2 - 8 {
            out += ((px[y * W + x][0] - bare[y * W + x][0]).abs() > 0.02) as u32
        }
    }
    assert!(same > 1500 && wrong < same / 50 && out == 0, "{same} {wrong} {out}");
    // the ring of the lens goes round it, whatever its size
    for (size, rx, ry) in [([0.2, 0.2], 128.0, 72.0), ([0.1, 0.25], 64.0, 90.0)] {
        let fx = r.seq().clip(clip).unwrap().fx[0].id;
        r.ok("param_set", json!({"target": format!("fx:{fx}"), "values": {"size": size, "center": [0.5, 0.5], "ring_color": "#ff0000"}}));
        let px = r.picture(1.0);
        let (b, _) = ink(&px, |c| c[0] > 0.8 && c[1] < 0.3);
        near(b[0], 320.0 - rx, 3.0, "ring");
        near(b[1], 180.0 - ry, 3.0, "ring");
        near(b[2], 320.0 + rx, 3.0, "ring");
        near(b[3], 180.0 + ry, 3.0, "ring");
    }
    // the other ways in which they come and go
    let of = |t: &str, anim: &str| made(t, json!({"anim": anim, "center": [0.5, 0.5]}));
    for t in ["callout.arrow", "callout.circle", "callout.box"] {
        let solid = |r: &Rig, t: f64| r.picture(t).iter().map(|c| c[3] as f64).sum::<f64>();
        let (fade, pop, none) = (of(t, "fade"), of(t, "pop"), of(t, "none"));
        let whole = solid(&none, 3.0);
        assert!((solid(&none, 0.0) - whole).abs() < 1.0 && (solid(&none, 5.96) - whole).abs() < 1.0, "{t}: it stands from the first frame to the last");
        assert!(solid(&fade, 0.0) < 1.0 && (solid(&fade, 3.0) - whole).abs() < 1.0 && solid(&fade, 5.97) < 0.02 * whole, "{t}");
        let (b, full) = (ink(&fade.picture(0.2), |c| c[3] > 0.02).0, ink(&fade.picture(3.0), |c| c[3] > 0.02).0);
        assert!((0..4).all(|k| (b[k] - full[k]).abs() <= 1.0) && solid(&fade, 0.2) < 0.8 * whole, "{t}: all of it, fainter");
        let (b, full) = (ink(&pop.picture(0.12), |c| c[3] > 0.1).0, ink(&pop.picture(3.0), |c| c[3] > 0.1).0);
        assert!(solid(&pop, 0.0) < 1.0 && b[2] - b[0] < 0.9 * (full[2] - full[0]) && (solid(&pop, 3.0) - whole).abs() < 1.0, "{t}: {b:?} of {full:?}");
    }
    for anim in ["fade", "pop", "none"] {
        let r = made("callout.counter", json!({"anim": anim}));
        let n = |t: f64| ink(&r.picture(t), |c| c[3] > 0.5).1;
        assert!(n(3.0) > 200.0 && (n(0.0) < 20.0) == (anim != "none") && (n(5.97) < 20.0) == (anim != "none"), "{anim}: {} {} {}", n(0.0), n(3.0), n(5.97));
    }
    let r = Rig::empty();
    assert!(r.no("generator", json!({"op": "add", "type": "callout.box", "values": {"anim": "spin"}})).contains("draw, fade, pop, none"));
    assert!(r.no("generator", json!({"op": "add", "type": "shape", "values": {"anim": "pop"}})).contains("keyframes"));
    // counters: what is told at every moment is from + (to - from) of the way
    let r = Rig::empty();
    let o = r.ok("generator", json!({"op": "add", "type": "callout.counter", "at": "00:00:00:00", "dur": "00:00:05:00", "values": {"from": 10, "to": -5, "decimals": 2, "before": "T ", "after": " °C"}}));
    let (comp, p) = (o["comp"].as_str().unwrap().to_string(), r.p());
    let g = p.comp(comp[5..].parse().unwrap()).unwrap().clone();
    let number = g.nodes.iter().find(|n| n.kind == "text").unwrap().id;
    let control = g.nodes.iter().find(|n| n.kind == "control").unwrap().clone();
    for f in [0, 5, 12, 20, 60] {
        let at = format!("00:00:{:02}:{:02}", f / 25, f % 25);
        let said = r.ok("link", json!({"op": "list", "target": format!("{comp}/{number}"), "at": at})).to_string();
        let k = control.params.value(control.schema().unwrap(), "a", FrameRate::new(25, 1).from_frame(f))[0];
        let want = format!("T {:.2} °C", 10.0 + (-5.0 - 10.0) * k as f64);
        assert!(said.contains(&want) || said.contains(&want.replace('-', "−")), "frame {f}: {want} in {said}");
    }
}

/// The ways in which a magnifier comes and leaves: with a fade, growing, or with its ring drawn round it is not there at the first frame and gone at the last one;
/// without it stands from the first one to the last. In between it is the same lens.
#[test]
fn a_magnifier_comes_and_leaves_as_it_is_told() {
    let shot = |anim: Option<&str>| {
        let r = Rig::new();
        r.ok("edit", json!({"op": "delete", "clips": ["clip:51"]}));
        r.ok("place", json!({"source": {"kind": "generator", "generator": "checkerboard", "duration": "6", "params": {"size": 90, "a": "#000000", "b": "#ffffff"}}, "mode": "overwrite", "at": "0"}));
        let clip = r.seq().video[0].clips[0].id;
        let bare = r.picture(1.0);
        let mut v = json!({"looks_at": [0.3, 0.4], "center": [0.7, 0.5], "size": [0.2, 0.2], "enlargement": [2, 2]});
        if let Some(a) = anim {
            v["anim"] = json!(a)
        }
        r.ok("generator", json!({"op": "add", "type": "callout.magnifier", "clip": format!("clip:{clip}"), "values": v}));
        let off = |t: f64| r.picture(t).iter().zip(&bare).filter(|(a, b)| (a[0] - b[0]).abs() > 0.05).count();
        [0.0, 0.12, 0.36, 3.0, 5.6, 5.96].map(off)
    };
    let (none, fade, pop, draw) = (shot(Some("none")), shot(Some("fade")), shot(Some("pop")), shot(Some("draw")));
    println!("none {none:?}\nfade {fade:?}\npop {pop:?}\ndraw {draw:?}");
    assert_eq!(draw, shot(None), "drawn, when nothing is said");
    let whole = none[3];
    assert!(whole > 3000 && none.iter().all(|n| n.abs_diff(whole) < whole / 50), "none: it stands all the time: {none:?}");
    for (name, v) in [("fade", fade), ("pop", pop), ("draw", draw)] {
        assert!(v[0] < whole / 50 && v[5] < whole / 50 && v[3].abs_diff(whole) < whole / 50, "{name}: {v:?} of {whole}");
        assert!(v[1] > v[0] && v[4] > whole / 2, "{name}: on its way: {v:?}");
    }
    // drawn round it is another way than faded in
    assert!(draw[1] != fade[1] && draw[2] != fade[2], "{draw:?} {fade:?}");
    // grown to a part of its size it changes less of the picture than a faint one, which is all of it already; a little over its size it changes more
    assert!(pop[1] < fade[2] / 2 && pop[2] > whole, "{pop:?} {fade:?}");
}
/// It comes when it is told and stays as long, at any place of its clip; however the clip is trimmed it comes with its beginning and leaves at its end; a cut
/// through it is not seen; of a clip with a source it is the clip that counts, not the source.
#[test]
fn a_magnifier_stays_with_its_clip() {
    let rig = || {
        let r = Rig::new();
        r.ok("edit", json!({"op": "delete", "clips": ["clip:51"]}));
        r.ok("place", json!({"source": {"kind": "generator", "generator": "checkerboard", "duration": "6", "params": {"size": 90, "a": "#000000", "b": "#ffffff"}}, "mode": "overwrite", "at": "1"}));
        r
    };
    let bare = rig().picture(2.0);
    let first = |r: &Rig| r.seq().video[0].clips[0].id;
    let off = |r: &Rig, t: f64| r.picture(t).iter().zip(&bare).filter(|(a, b)| (a[0] - b[0]).abs() > 0.05).count();
    let add = |r: &Rig, more: Value| {
        let mut a = json!({"op": "add", "type": "callout.magnifier", "clip": format!("clip:{}", first(r)), "values": {"anim": "fade", "looks_at": [0.3, 0.4], "center": [0.7, 0.5], "size": [0.2, 0.2]}});
        more.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
        r.ok("generator", a)
    };
    // from 3 s to 5 s of the timeline
    let r = rig();
    add(&r, json!({"at": "00:00:03:00", "dur": "00:00:02:00"}));
    let seen: Vec<usize> = [1.5, 2.96, 3.0, 3.2, 4.0, 4.8, 4.96, 5.04, 6.5].iter().map(|t| off(&r, *t)).collect();
    println!("{seen:?}");
    let whole = seen[4];
    assert!(whole > 3000 && [0, 1, 2, 6, 7, 8].iter().all(|i| seen[*i] < whole / 50) && seen[3] > whole / 4 && seen[5] > whole / 4, "{seen:?}");
    // its values say so, and can be set
    let fx = r.seq().video[0].clips[0].fx[0].id;
    let told = r.ok("param_get", json!({"target": format!("fx:{fx}"), "all": true})).to_string();
    assert!(told.contains("comes_after") && told.contains("stays_for"), "{told}");
    r.ok("param_set", json!({"target": format!("fx:{fx}"), "values": {"comes_after": 0, "stays_for": 0}}));
    assert!(off(&r, 2.0) == whole && off(&r, 6.2) == whole);
    assert!(r.no("generator", json!({"op": "add", "type": "callout.magnifier", "clip": format!("clip:{}", first(&r)), "at": "00:00:08:00"})).contains("is not in"));
    assert!(r.no("generator", json!({"op": "add", "type": "callout.magnifier", "clip": format!("clip:{}", first(&r)), "at": "00:00:02:00", "dur": "0"})).contains("dur"));
    // trimmed at both ends: not there at the first and the last frame that are left, all of it after the 0.6 s that it takes
    let r = rig();
    add(&r, json!({}));
    let c = format!("clip:{}", first(&r));
    r.ok("trim", json!({"op": "resize", "clip": c, "edge": "head", "to": "00:00:02:10"}));
    r.ok("trim", json!({"op": "resize", "clip": c, "edge": "tail", "to": "00:00:05:10"}));
    let seen: Vec<usize> = [2.4, 3.04, 4.0, 4.76, 5.36].iter().map(|t| off(&r, *t)).collect();
    assert!(seen[0] < whole / 50 && seen[4] < whole / 50 && [1, 2, 3].iter().all(|i| seen[*i] == whole), "{seen:?}");
    // cut in two it goes on
    r.ok("edit", json!({"op": "split", "at": "00:00:04:00"}));
    assert_eq!(r.seq().video[0].clips.len(), 2);
    assert!([3.96, 4.0, 4.04].iter().all(|t| off(&r, *t) == whole), "{:?}", [3.96, 4.0, 4.04].map(|t| off(&r, t)));
    // a clip that shows two seconds from the third second of its source on
    let r = rig();
    let inner = r.p().active_sequence;
    let outer = r.ok("timeline", json!({"op": "create", "name": "Outer", "rate": "25", "size": [W, H]}));
    r.ok("place", json!({"source": {"kind": "compound", "timeline": inner, "in": "3", "duration": "2"}, "mode": "overwrite", "at": "0"}));
    add(&r, json!({}));
    let seen: Vec<usize> = [0.0, 0.2, 1.0, 1.96].iter().map(|t| off(&r, *t)).collect();
    assert!(seen[0] < whole / 50 && seen[1] > whole / 4 && seen[1] <= whole && seen[2].abs_diff(whole) < whole / 50 && seen[3] < whole / 50, "{seen:?} {outer}");
}

// ------------------------------------------------------------------ title-templates
/// A template's clip is its source, pixel by pixel; its drop zones are asked for and filled; beginning and end keep their time; a later version is refused, and so
/// is a loader that is not there.
#[test]
fn templates_give_the_picture_back() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b_titles");
    std::fs::create_dir_all(&dir).unwrap();
    let path = |n: &str| dir.join(format!("{}-{n}", std::process::id())).to_string_lossy().to_string();
    // two pictures of one colour each
    let still = |name: &str, c: [f32; 4]| {
        let f = path(&format!("{name}.png"));
        let img = pn_media::Image { w: 64, h: 36, px: vec![c; 64 * 36], color_space: "srgb".into() };
        pn_media::save_image(std::path::Path::new(&f), &img, pn_media::ImageFormat::Png16, 1.0).unwrap();
        f
    };
    let (red, blue) = (still("red", [0.8, 0.1, 0.1, 1.0]), still("blue", [0.1, 0.2, 0.9, 1.0]));
    let r = Rig::empty();
    let media = |r: &Rig, f: &str| r.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let m = media(&r, &red);
    r.ok("place", json!({"source": {"kind": "title", "text": "Name", "duration": "3"}, "mode": "overwrite", "at": "0"}));
    let t = r.seq().video[0].clips[0].id;
    let c = r.ok("comp", json!({"op": "create", "clips": [format!("clip:{t}")], "name": "Card"}))["comp"].as_str().unwrap().to_string();
    let load = r.ok("comp", json!({"op": "add", "comp": c, "kind": "media", "media": m, "label": "Portrait"}))["node"].as_str().unwrap().to_string();
    let was = r.p().comp(c[5..].parse().unwrap()).unwrap().output;
    let merge = r.ok("comp", json!({"op": "add", "comp": c, "kind": "merge", "to": 0}))["node"].as_str().unwrap().to_string();
    r.ok("comp", json!({"op": "connect", "comp": c, "from": load, "to": merge, "port": "bg"}));
    r.ok("comp", json!({"op": "connect", "comp": c, "from": was, "to": merge, "port": "fg"}));
    r.ok("comp", json!({"op": "set", "comp": c, "node": load, "values": {"drop_zone": true}}));
    let text = r.p().comp(c[5..].parse().unwrap()).unwrap().nodes.iter().find(|n| n.kind == "text").unwrap().id;
    r.ok("comp", json!({"op": "publish", "comp": c, "node": format!("{c}/{text}"), "param": "size", "name": "Text Size"}));
    let card = r.p().comp_users(c[5..].parse().unwrap())[0].1;
    r.ok("param_set", json!({"target": format!("generator:{card}"), "values": {"text_size": 140}}));
    let source = r.picture(1.0);
    let file = path("card.pouncetemplate");
    r.ok("title", json!({"op": "template_save", "clip": format!("clip:{card}"), "path": file, "name": "Card", "intro": "00:00:00:10", "outro": "00:00:00:05"}));
    let v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!((v["version"].as_u64(), v["media"].as_object().map(|m| m.len())), (Some(1), Some(1)));
    // elsewhere: filled by the name of its loader it is the same picture
    let far = |a: &[[f32; 4]], b: &[[f32; 4]]| a.iter().zip(b).flat_map(|(x, y)| (0..4).map(move |k| (x[k] - y[k]).abs())).fold(0.0f32, f32::max);
    let o = Rig::empty();
    let own = media(&o, &red);
    let a = o.ok("title", json!({"op": "template_apply", "path": file, "at": "00:00:00:00", "media": {"Portrait": own}}));
    assert!(far(&o.picture(1.0), &source) < 1e-3, "{}", far(&o.picture(1.0), &source));
    // another picture in the zone, and another value
    let x = Rig::empty();
    let other = media(&x, &blue);
    x.ok("title", json!({"op": "template_apply", "path": file, "at": "00:00:00:00", "media": {"Portrait": other}, "values": {"text_size": 60}}));
    let p = x.picture(1.0);
    assert!(p[10 * W + 10][2] > 0.7 && p[10 * W + 10][0] < 0.3, "{:?}", p[10 * W + 10]);
    assert!(ink(&p, |c| c[0] > 0.8 && c[1] > 0.8).1 < 0.4 * ink(&source, |c| c[0] > 0.8 && c[1] > 0.8).1, "a smaller text");
    // a drop zone is not filled by itself, although the file is in this project
    let n = Rig::empty();
    media(&n, &red);
    let z = n.ok("title", json!({"op": "template_apply", "path": file, "at": "00:00:00:00"}));
    assert!(n.picture(1.0)[10 * W + 10][0] < 0.3, "{z}");
    // longer: the beginning and the end take their time, as in the source
    let clip = id(&a["clip"]);
    o.ok("trim", json!({"op": "resize", "clip": format!("clip:{clip}"), "edge": "tail", "to": "00:00:09:00"}));
    let (q, cl) = (o.p(), o.seq().clip(clip).unwrap().clone());
    let t = |s: f64| links::comp_time(&q, &cl, Time::from_secs(s)).secs();
    assert!((t(0.3) - 0.3).abs() < 1e-6 && (t(8.9) - 2.9).abs() < 1e-6 && t(4.5) > 0.4 && t(4.5) < 2.8, "{} {} {}", t(0.3), t(8.9), t(4.5));
    // refused with a reason
    assert!(o.no("title", json!({"op": "template_apply", "path": file, "at": "00:00:10:00", "media": {"Nobody": own}})).contains("no loader 'Nobody'"));
    let mut later = v.clone();
    later["version"] = json!(4);
    let l = path("later.pouncetemplate");
    std::fs::write(&l, serde_json::to_vec(&later).unwrap()).unwrap();
    assert!(o.no("title", json!({"op": "template_apply", "path": l, "at": "00:00:10:00"})).contains("later version"));
    for f in [&file, &l, &red, &blue] {
        let _ = std::fs::remove_file(f);
    }
}

/// A template has versions: saving over it makes the next one, the older ones stay; what was made of one knows which, is told that there is a newer one, and
/// becomes it with its own values and media, as if it had been made of that; one that was sent joins the library. All of it is taken back in one step.
#[test]
fn templates_have_versions() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b_titles");
    std::fs::create_dir_all(&dir).unwrap();
    let path = |n: &str| dir.join(format!("{}-v-{n}", std::process::id())).to_string_lossy().to_string();
    let f = path("still.png");
    let img = pn_media::Image { w: 64, h: 36, px: vec![[0.1, 0.5, 0.2, 1.0]; 64 * 36], color_space: "srgb".into() };
    pn_media::save_image(std::path::Path::new(&f), &img, pn_media::ImageFormat::Png16, 1.0).unwrap();
    let name = format!("Versions {}", std::process::id());
    let comp = |r: &Rig, c: &str| r.p().comp(c[5..].parse().unwrap()).unwrap().clone();
    // a card: a picture in a zone, a title over it whose size and colour are offered
    let r = Rig::empty();
    let m = r.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    r.ok("place", json!({"source": {"kind": "title", "text": "Name", "duration": "3"}, "mode": "overwrite", "at": "0"}));
    let t = r.seq().video[0].clips[0].id;
    let c = r.ok("comp", json!({"op": "create", "clips": [format!("clip:{t}")], "name": "Card"}))["comp"].as_str().unwrap().to_string();
    let was = comp(&r, &c).output;
    let load = r.ok("comp", json!({"op": "add", "comp": c, "kind": "media", "media": m, "label": "Portrait"}))["node"].as_str().unwrap().to_string();
    let merge = r.ok("comp", json!({"op": "add", "comp": c, "kind": "merge", "to": 0}))["node"].as_str().unwrap().to_string();
    r.ok("comp", json!({"op": "connect", "comp": c, "from": load, "to": merge, "port": "bg"}));
    r.ok("comp", json!({"op": "connect", "comp": c, "from": was, "to": merge, "port": "fg"}));
    r.ok("comp", json!({"op": "set", "comp": c, "node": load, "values": {"drop_zone": true}}));
    let text = comp(&r, &c).nodes.iter().find(|n| n.kind == "text").unwrap().id;
    let node = format!("{c}/{text}");
    r.ok("comp", json!({"op": "publish", "comp": c, "node": node, "param": "size", "name": "Text Size"}));
    r.ok("comp", json!({"op": "publish", "comp": c, "node": node, "param": "tracking", "name": "Spacing"}));
    let card = r.p().comp_users(c[5..].parse().unwrap())[0].1;
    let save = |over: bool| r.ok("title", json!({"op": "template_save", "clip": format!("clip:{card}"), "name": name, "overwrite": over}));
    assert_eq!(save(false)["version"], json!(1));
    assert!(r.no("title", json!({"op": "template_save", "clip": format!("clip:{card}"), "name": name})).contains("overwrite"));
    let apply = |r: &Rig, at: &str, more: Value| {
        let mut a = json!({"op": "template_apply", "name": name, "at": at, "media": {"Portrait": m}});
        more.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
        id(&r.ok("title", a)["clip"])
    };
    let first = apply(&r, "00:00:04:00", json!({"values": {"text_size": 150, "spacing": 200}}));
    let of = |r: &Rig, clip: Id| r.p().comp(r.seq().clip(clip).unwrap().comp).unwrap().clone();
    let was = of(&r, first).template.clone().unwrap();
    assert_eq!((was.name.as_str(), was.version), (name.as_str(), 1));
    let one = r.picture(5.0);
    // the next version: another colour, offered; the spacing is not offered any more
    r.ok("param_set", json!({"target": node, "values": {"color": "#ff2020"}}));
    r.ok("comp", json!({"op": "publish", "comp": c, "node": node, "param": "color", "name": "Ink"}));
    r.ok("comp", json!({"op": "unpublish", "comp": c, "id": "spacing"}));
    assert_eq!(save(true)["version"], json!(2));
    let told = r.ok("title", json!({"op": "template_list"}));
    let mine = told["templates"].as_array().unwrap().iter().find(|t| t["name"] == json!(name)).unwrap().clone();
    assert!(mine["version"] == json!(2) && mine["versions"] == json!([1, 2]), "{mine}");
    assert_eq!(mine["used"], json!([{"clip": format!("clip:{first}"), "version": 1, "newer": true}]));
    // what is made now is of the second, of the first when that is asked for
    let second = apply(&r, "00:00:07:00", json!({"values": {"text_size": 150}}));
    let old = apply(&r, "00:00:10:00", json!({"version": 1, "values": {"text_size": 150, "spacing": 200}, "dur": "00:00:03:00"}));
    let two = r.picture(8.0);
    let far = |a: &[[f32; 4]], b: &[[f32; 4]]| a.iter().zip(b).flat_map(|(x, y)| (0..4).map(move |k| (x[k] - y[k]).abs())).fold(0.0f32, f32::max);
    assert!(far(&one, &two) > 0.3 && far(&one, &r.picture(11.0)) < 1e-3, "{} {}", far(&one, &two), far(&one, &r.picture(11.0)));
    assert!(r.no("title", json!({"op": "template_apply", "name": name, "version": 7, "at": "0"})).contains("1, 2"));
    assert!(r.no("title", json!({"op": "template_apply", "name": name, "version": 0, "at": "0"})).contains("version"));
    // the first one becomes what the second one is: its size and its picture stay, what is not offered any more is said
    let before = serde_json::to_value(&*r.p()).unwrap();
    let o = r.ok("title", json!({"op": "template_update", "clips": [format!("clip:{first}")]}));
    assert!(o["updated"][0]["lost"] == json!(["spacing"]) && o["warnings"].to_string().contains("spacing"), "{o}");
    assert!(far(&r.picture(5.0), &two) < 1e-3, "{}", far(&r.picture(5.0), &two));
    assert_eq!(of(&r, first).template.as_ref().unwrap().version, 2);
    assert!(validate::validate(&r.p()).is_empty(), "{:?}", validate::validate(&r.p()));
    r.ok("history", json!({"op": "undo"}));
    assert_eq!(serde_json::to_value(&*r.p()).unwrap()["comps"], before["comps"]);
    assert!(far(&r.picture(5.0), &one) < 1e-6);
    // all of the timeline, and back to the first; nothing to do says so
    assert_eq!(r.ok("title", json!({"op": "template_update"}))["updated"].as_array().unwrap().len(), 2);
    assert!(r.ok("title", json!({"op": "template_update"}))["updated"].as_array().unwrap().is_empty());
    r.ok("title", json!({"op": "template_update", "clips": [format!("clip:{second}")], "version": 1}));
    assert_eq!(of(&r, second).template.as_ref().unwrap().version, 1);
    assert!(r.no("title", json!({"op": "template_update", "clips": ["clip:51"]})).len() > 5);
    assert!(r.no("title", json!({"op": "template_update", "clips": [format!("clip:{card}")]})).contains("not made of a template"));
    let _ = old;
    // sent: a file that another Mac puts into its library. (Here it is the same one: what is there already is said, a newer version becomes the newest.)
    let sent = path("sent.pouncetemplate");
    let shelf: std::path::PathBuf = mine["path"].as_str().unwrap().into();
    std::fs::copy(&shelf, &sent).unwrap();
    assert!(r.no("title", json!({"op": "template_import", "path": sent})).contains("version 2"));
    let mut v: Value = serde_json::from_slice(&std::fs::read(&sent).unwrap()).unwrap();
    v["revision"] = json!(5);
    std::fs::write(&sent, serde_json::to_vec(&v).unwrap()).unwrap();
    assert_eq!(r.ok("title", json!({"op": "template_import", "path": sent}))["version"], json!(5));
    let told = r.ok("title", json!({"op": "template_list"}));
    assert!(told["templates"].as_array().unwrap().iter().any(|t| t["name"] == json!(name) && t["versions"] == json!([1, 2, 5])), "{told}");
    v["id"] = json!("another-0");
    std::fs::write(&sent, serde_json::to_vec(&v).unwrap()).unwrap();
    assert!(r.no("title", json!({"op": "template_import", "path": sent})).contains("another name"));
    let other = format!("{name} b");
    let o = r.ok("title", json!({"op": "template_import", "path": sent, "name": other}));
    let x = r.ok("title", json!({"op": "template_apply", "name": other, "at": "00:00:00:00", "track": "V1", "media": {"Portrait": m}, "values": {"text_size": 150}}));
    assert!(x["version"] == json!(5) && far(&r.picture(1.0), &two) < 1e-3, "{x}");
    v["graph"] = json!("nothing");
    std::fs::write(&sent, serde_json::to_vec(&v).unwrap()).unwrap();
    assert!(r.no("title", json!({"op": "template_import", "path": sent, "name": "Broken"})).contains("no readable"));
    // one whose template is not here says so, and keeps its picture
    let gone = r.seq().clip(id(&x["clip"])).unwrap().comp;
    let b: std::path::PathBuf = o["path"].as_str().unwrap().into();
    std::fs::remove_file(&b).unwrap();
    assert!(r.no("title", json!({"op": "template_update", "clips": [x["clip"]]})).contains("not in the library"));
    assert!(r.p().comp(gone).is_some() && far(&r.picture(1.0), &two) < 1e-3);
    // the project keeps where it is from
    let p = r.p();
    let back = pn_model::serialize::project_from_str(&serde_json::to_string(&*p).unwrap(), None).unwrap();
    assert_eq!(back.comps.get(&gone).unwrap().template, p.comps.get(&gone).unwrap().template);
    let versions = shelf.parent().unwrap().join("Versions").join(&was.id);
    for x in [shelf, sent.into(), f.into()] {
        let _ = std::fs::remove_file(x);
    }
    for n in [1, 2] {
        let _ = std::fs::remove_file(versions.join(format!("{n}.pouncetemplate")));
    }
}

/// A template leaves the library and comes back, as presets do; what was made of it stays, its place and its versions are not somebody else's.
#[test]
fn a_template_leaves_the_library_and_comes_back() {
    let r = Rig::empty();
    let name = format!("Leaving {}", std::process::id());
    let key = format!("generator:template:{name}");
    let names = |r: &Rig| r.ok("title", json!({"op": "template_list"}))["templates"].as_array().unwrap().iter().filter(|t| t["name"] == json!(name)).map(|t| t["versions"].clone()).collect::<Vec<_>>();
    let c = r.ok("generator", json!({"op": "add", "type": "callout.arrow", "at": "0", "dur": "2"}))["clip"].clone();
    r.ok("title", json!({"op": "template_save", "clip": c, "name": name}));
    r.ok("title", json!({"op": "template_save", "clip": c, "name": name, "overwrite": true}));
    let made = r.ok("place", json!({"source": {"kind": "generator", "generator": format!("template:{name}"), "duration": "2"}, "mode": "overwrite", "at": "10"}));
    assert_eq!(names(&r), [json!([1, 2])]);
    let listed = || pn_commands::tools::templates().iter().any(|t| t.name == name);
    assert!(listed());
    let was = r.p();
    // what is not there is not taken out, nor is anything that was named with it
    let e = r.no("library", json!({"op": "remove", "keys": [key, format!("{key} no")]}));
    assert!(e.contains("no template") && names(&r).len() == 1, "{e}");
    let out = r.ok("library", json!({"op": "remove", "keys": [key, key]}));
    assert_eq!(out["templates"], json!([key]));
    assert!(names(&r).is_empty() && !listed(), "it is out of the library");
    assert!(Arc::ptr_eq(&was, &r.p()), "the project is not touched");
    let e = r.no("place", json!({"source": {"kind": "generator", "generator": format!("template:{name}"), "duration": "2"}, "mode": "overwrite", "at": "20"}));
    assert!(!e.is_empty() && r.seq().video.iter().flat_map(|t| &t.clips).any(|c| c.start == Time::SECOND * 10), "{e} {made}");
    let e = r.no("title", json!({"op": "template_update"}));
    assert!(e.contains("not in the library"), "{e}");
    assert!(r.no("library", json!({"op": "remove", "keys": [key]})).contains("no template"));
    // back, with its versions
    assert_eq!(r.ok("library", json!({"op": "restore", "keys": [key]}))["templates"], json!([key]));
    assert!(names(&r) == [json!([1, 2])] && listed());
    assert_eq!(r.ok("title", json!({"op": "template_update", "version": 1}))["updated"][0]["to"], 1);
    // another one has the name: both stay, and it is said
    r.ok("library", json!({"op": "remove", "keys": [key]}));
    r.ok("title", json!({"op": "template_save", "clip": c, "name": name}));
    let e = r.no("library", json!({"op": "restore", "keys": [key]}));
    assert!(e.contains("another template") && names(&r) == [json!([1])], "{e} {:?}", names(&r));
    // the one that was taken out last is the one that comes back
    r.ok("library", json!({"op": "remove", "keys": [key]}));
    r.ok("library", json!({"op": "restore", "keys": [key]}));
    assert_eq!(names(&r), [json!([1])]);
    // without a name everything comes back whose name is free
    r.ok("library", json!({"op": "remove", "keys": [key]}));
    let back = r.ok("library", json!({"op": "restore"}));
    assert!(back["templates"].as_array().is_some_and(|v| v.contains(&json!(key))) && names(&r) == [json!([1])], "{back}");
    r.ok("library", json!({"op": "remove", "keys": [key]}));
    assert!(r.no("library", json!({"op": "restore", "keys": [format!("{key} no")]})).contains("no template"));
}

// ------------------------------------------------------------------ title-advanced
/// Several texts are layers of one composition: each with its own style, one over the other, and the clip is one clip.
#[test]
fn several_texts_are_layers() {
    let alone = |v: Value| {
        let r = Rig::empty();
        r.ok("title", json!({"op": "add", "text": v["text"], "at": 0.0, "dur": 4.0, "values": v["values"]}));
        r.picture(1.0)
    };
    let a = json!({"text": "BACK", "values": {"size": 200, "weight": 900, "color": [0.9, 0.2, 0.1, 1], "position": [0.5, 0.5], "shadow": false}});
    let b = json!({"text": "front", "values": {"size": 120, "color": [0.1, 0.5, 0.9, 0.7], "position": [0.52, 0.55], "stroke_width": 3, "stroke_color": [1, 1, 1, 1], "shadow": false}});
    let (pa, pb) = (alone(a.clone()), alone(b.clone()));
    let r = Rig::empty();
    let t = r.ok("title", json!({"op": "add", "text": a["text"], "at": 0.0, "dur": 4.0, "values": a["values"]}));
    let c = r.ok("comp", json!({"op": "create", "clips": [t["clip"]], "name": "Two"}))["comp"].as_str().unwrap().to_string();
    let was = r.p().comp(c[5..].parse().unwrap()).unwrap().output;
    let over = r.ok("comp", json!({"op": "add", "comp": c, "kind": "text", "values": {"text": b["text"], "size": 120, "color": [0.1, 0.5, 0.9, 0.7], "position": [0.52, 0.55], "stroke_width": 3, "stroke_color": [1, 1, 1, 1]}}))["node"].as_str().unwrap().to_string();
    let m = r.ok("comp", json!({"op": "add", "comp": c, "kind": "merge", "to": 0}))["node"].as_str().unwrap().to_string();
    r.ok("comp", json!({"op": "connect", "comp": c, "from": was, "to": m, "port": "bg"}));
    r.ok("comp", json!({"op": "connect", "comp": c, "from": over, "to": m, "port": "fg"}));
    let p = r.picture(1.0);
    assert_eq!(r.seq().video.iter().map(|t| t.clips.len()).sum::<usize>(), 1, "one clip");
    let (mut worst, mut both) = (0f32, 0);
    for i in 0..W * H {
        let (x, y, z) = (pa[i], pb[i], p[i]);
        // where only one of them is, it is that one; the coverage is that of both
        let want = y[3] + x[3] * (1.0 - y[3]);
        worst = worst.max((z[3] - want).abs());
        if y[3] < 1e-4 {
            worst = worst.max((0..3).map(|k| (z[k] - x[k]).abs()).fold(0.0, f32::max))
        } else if x[3] < 1e-4 {
            worst = worst.max((0..3).map(|k| (z[k] - y[k]).abs()).fold(0.0, f32::max))
        } else if x[3] > 0.99 && y[3] > 0.99 {
            both += 1;
            worst = worst.max((0..3).map(|k| (z[k] - y[k]).abs()).fold(0.0, f32::max))
        }
    }
    assert!(worst < 0.01 && both > 5, "{worst} {both}");
}

// ------------------------------------------------------------------ title-rich-text: pictures between letters
/// A picture is a run like others: set and taken away, refused with the reason, kept with its characters, told when its file is gone, and carried with the
/// project like every file that it names.
#[test]
fn a_picture_between_letters_is_a_run() {
    let r = Rig::new();
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/b_titles/{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(dir).unwrap();
    let (file, other) = (dir.join("logo.png"), dir.join("notes.txt"));
    let i = pn_media::Image { w: 80, h: 40, px: vec![[0.8, 0.2, 0.1, 1.0]; 80 * 40], color_space: "srgb".into() };
    std::fs::write(&file, pn_media::encode_image(&i, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    std::fs::write(&other, "no picture").unwrap();
    let path = file.to_string_lossy().into_owned();
    let add = |image: &str| json!({"op": "add", "text": "By \u{25A0} Films", "at": "0", "dur": "4", "runs": [{"from": 3, "to": 4, "image": image}]});
    assert!(r.no("title", add("/nowhere/logo.png")).contains("no picture can be read from /nowhere/logo.png"));
    assert!(r.no("title", add(&other.to_string_lossy())).contains("no picture can be read"));
    let clip = r.ok("title", add(&path))["clip"].as_str().unwrap().to_string();
    let id: Id = clip[5..].parse().unwrap();
    let runs = || r.p().active().unwrap().clip(id).unwrap().runs.clone();
    assert_eq!(runs(), [TextRun { image: path.clone(), ..TextRun::over(3, 4) }]);
    assert!(r.ok("title", json!({"op": "get", "clips": [clip]})).to_string().contains("logo.png"));
    // it stays with its characters when the text changes, goes with null, comes with op=style
    r.ok("title", json!({"op": "replace", "find": "By", "with": "Made by", "clips": [clip]}));
    assert_eq!((runs()[0].from, runs()[0].to, runs()[0].image.as_str()), (8, 9, path.as_str()));
    r.ok("title", json!({"op": "style", "clips": [clip], "chars": [8, 9], "values": {"image": null}}));
    assert!(runs().iter().all(|r| r.image.is_empty()));
    assert!(r.no("title", json!({"op": "style", "clips": [clip], "chars": [8, 9], "values": {"image": "/nowhere/x.png"}})).contains("no picture can be read"));
    r.ok("title", json!({"op": "style", "clips": [clip], "chars": [8, 9], "values": {"image": path, "size": 1.5}}));
    assert_eq!((runs()[0].image.as_str(), runs()[0].size), (path.as_str(), Some(1.5)));
    // the file keeps it; every list of the files of a project has it
    let p = r.p();
    let back = pn_model::serialize::project_from_str(&serde_json::to_string(&*p).unwrap(), None).unwrap();
    assert_eq!(back.active().unwrap().clip(id).unwrap().runs, runs());
    assert!(pn_model::places::list(&p).keys().any(|(k, s)| *k == pn_model::places::Place::Picture && *s == path));
    let mut moved = (*p).clone();
    pn_model::places::visit(&mut moved, &mut |_, s| (s == path).then(|| "/elsewhere/logo.png".to_string()));
    assert_eq!(moved.active().unwrap().clip(id).unwrap().runs[0].image, "/elsewhere/logo.png");
    // a file that is gone is told before anything is delivered
    let said = |p: &Project| format!("{:?}", pn_engine::needs::findings(p, p.active().unwrap(), Time::ZERO, Time::SECOND * 4, true, true));
    assert!(!said(&p).contains("is not there"));
    std::fs::remove_file(&file).unwrap();
    assert!(said(&p).contains("the picture") && said(&p).contains("logo.png is not there"), "{}", said(&p));
    let _ = std::fs::remove_dir_all(dir);
}
