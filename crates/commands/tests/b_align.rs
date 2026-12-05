//! clip-align: pictures put in line with the frame, the title-safe area and each other, and spread at even distances. Measured in the rendered
//! picture: an edge that is asked for at a whole pixel is there (the pixel inside covered, the one outside empty), one between pixels is where its
//! partly covered pixel says.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::serialize::project_bytes;
use serde_json::{Value, json};
use std::sync::Arc;

const W: usize = 320;
const H: usize = 180;

struct Kit {
    app: Arc<App>,
    dir: std::path::PathBuf,
    _home: Home,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Kit {
    fn new(name: &str) -> Kit {
        let home = Home::new();
        let dir = std::env::temp_dir().join(format!("pn-align-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let k = Kit { app: App::new(Engine::new()), dir, _home: home };
        k.call("timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [W, H]}));
        k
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
    /// Rehearsed, done, taken back by one step to the same bytes, done again.
    #[track_caller]
    fn once(&self, v: Value) -> Value {
        let before = self.app.project();
        let bytes = project_bytes(&before, None).unwrap();
        let mut d = v.clone();
        d["dry_run"] = json!(true);
        let dry = self.call("edit", d);
        assert!(*self.app.project() == *before, "{v}: the rehearsal changed the project");
        let o = self.call("edit", v.clone());
        assert_eq!(dry["diff"], o["diff"], "{v}: the rehearsal says something else");
        let after = self.app.project();
        assert!(pn_model::validate::validate(&after).is_empty());
        self.app.engine.doc.undo();
        assert!(project_bytes(&self.app.project(), None).unwrap() == bytes, "{v}: undo is not one step");
        self.app.engine.doc.redo();
        assert!(*self.app.project() == *after, "{v}: redo");
        o
    }
    /// A still of one colour, `w` × `h` pixels, on a track of its own from 0.
    fn still(&self, name: &str, (w, h): (u32, u32), rgb: [f32; 3]) -> String {
        let path = self.dir.join(format!("{name}.png"));
        let px = vec![[rgb[0], rgb[1], rgb[2], 1.0]; (w * h) as usize];
        pn_media::save_image(&path, &pn_media::Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
        let m = self.call("media_import", json!({"paths": [path]}))["imported"][0]["id"].clone();
        let c = self.call("place", json!({"source": {"media": m}, "mode": "on_top", "at": 0}))["video"][0].as_str().unwrap().to_string();
        // its own size: one pixel of it is one of the frame
        self.call("param_set", json!({"target": c, "values": {"fit": "none"}}));
        c
    }
    fn set(&self, c: &str, values: Value) {
        self.call("param_set", json!({"target": c, "values": values}));
    }
    fn picture(&self, frame: i64) -> Vec<[f32; 4]> {
        let p = self.app.project();
        let s = p.active().unwrap().clone();
        pn_gpu::autorelease(|| self.app.engine.render_frame(&s, s.rate.from_frame(frame), &pn_render::RenderOpts { raw: true, ..pn_render::RenderOpts::new(s.width, s.height) }).unwrap().px)
    }
}
/// How much of a pixel the colour `ch` covers (the others are 0 there).
fn cover(p: &[[f32; 4]], ch: usize, x: usize, y: usize) -> f64 {
    p[y * W + x][ch] as f64
}
/// The edges of what has colour `ch`, to a part of a pixel: left, top, right, bottom, from the rows and columns through its middle.
fn edges(p: &[[f32; 4]], ch: usize) -> [f64; 4] {
    let (mut lo, mut hi) = ([usize::MAX; 2], [0usize; 2]);
    for y in 0..H {
        for x in 0..W {
            if cover(p, ch, x, y) > 0.02 {
                (lo[0], lo[1], hi[0], hi[1]) = (lo[0].min(x), lo[1].min(y), hi[0].max(x), hi[1].max(y));
            }
        }
    }
    assert!(lo[0] != usize::MAX, "nothing of colour {ch} is seen");
    let (mx, my) = ((lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2);
    // a pixel at the edge is covered as much as the shape reaches into it
    let row: f64 = (0..W).map(|x| cover(p, ch, x, my)).sum();
    let col: f64 = (0..H).map(|y| cover(p, ch, mx, y)).sum();
    let left = lo[0] as f64 + 1.0 - cover(p, ch, lo[0], my);
    let top = lo[1] as f64 + 1.0 - cover(p, ch, mx, lo[1]);
    [left, top, left + row, top + col]
}
fn near(a: [f64; 4], b: [f64; 4], tol: f64, what: &str) {
    assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol), "{what}: {a:?} instead of {b:?}");
}
fn boxes(o: &Value, c: &str) -> [f64; 4] {
    let r = o["clips"].as_array().unwrap().iter().find(|r| r["clip"] == c).unwrap_or_else(|| panic!("{c} not in {o}"));
    let b: Vec<f64> = r["box"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    [b[0], b[1], b[2], b[3]]
}
const RED: usize = 0;
const GREEN: usize = 1;
const BLUE: usize = 2;

#[test]
fn edges_land_on_the_frame_the_safe_area_and_each_other() {
    let k = Kit::new("edges");
    let r = k.still("red", (60, 30), [1.0, 0.0, 0.0]);
    let g = k.still("green", (40, 40), [0.0, 1.0, 0.0]);
    let b = k.still("blue", (50, 20), [0.0, 0.0, 1.0]);
    // apart from each other up and down, at places between pixels; the green one smaller, the blue one cropped
    k.set(&r, json!({"position": [-37.3, -50.25]}));
    k.set(&g, json!({"position": [21.6, 0.4], "zoom": [1.25, 1.25]}));
    k.set(&b, json!({"position": [55.7, 55.1], "crop": [8, 4, 0, 0]}));
    let all = json!([r, g, b]);
    near(edges(&k.picture(0), GREEN), [160.0 + 21.6 - 25.0, 90.0 + 0.4 - 25.0, 160.0 + 21.6 + 25.0, 90.0 + 0.4 + 25.0], 0.05, "as it was placed");
    // to the frame: what is seen of each is against the edge
    k.once(json!({"op": "align_frame", "clips": all, "anchor": "left"}));
    let p = k.picture(0);
    near(edges(&p, RED), [0.0, 24.75, 60.0, 54.75], 0.05, "red to the left");
    near(edges(&p, GREEN), [0.0, 65.4, 50.0, 115.4], 0.05, "green to the left, its size as zoomed");
    // the crop cuts 8 px from the left and 4 from the right: 38 are seen, from 0
    near(edges(&p, BLUE), [0.0, 135.1, 38.0, 155.1], 0.05, "blue to the left without what is cropped");
    k.once(json!({"op": "align_frame", "clips": all, "anchor": "right"}));
    let p = k.picture(0);
    for (ch, w) in [(RED, 60.0), (GREEN, 50.0), (BLUE, 38.0)] {
        let e = edges(&p, ch);
        near([e[0], e[2], 0.0, 0.0], [W as f64 - w, W as f64, 0.0, 0.0], 0.05, &format!("{ch} to the right"));
    }
    // to the title-safe area: 5 % of 320 and of 180
    k.once(json!({"op": "align_frame", "clips": all, "anchor": "left", "reference": "safe"}));
    let p = k.picture(0);
    for ch in [RED, GREEN, BLUE] {
        assert!(cover(&p, ch, 16, edges(&p, ch)[1] as usize + 2) > 0.98 && cover(&p, ch, 15, edges(&p, ch)[1] as usize + 2) < 0.02, "{ch}: the safe area begins at 16 px");
    }
    k.once(json!({"op": "align_frame", "clips": [r], "anchor": "top", "reference": "safe"}));
    k.once(json!({"op": "align_frame", "clips": [b], "anchor": "bottom", "reference": "safe"}));
    let p = k.picture(0);
    assert!((edges(&p, RED)[1] - 9.0).abs() < 0.01 && (edges(&p, BLUE)[3] - 171.0).abs() < 0.01, "the safe area from 9 to 171 px");
    // the middle of the frame
    k.once(json!({"op": "align_frame", "clips": all, "anchor": "center"}));
    let p = k.picture(0);
    for ch in [RED, GREEN, BLUE] {
        let e = edges(&p, ch);
        assert!(((e[0] + e[2]) / 2.0 - 160.0).abs() < 0.05, "{ch}: its middle at {}", (e[0] + e[2]) / 2.0);
    }
    // to each other: the box around all, and another clip that stays
    k.set(&g, json!({"position": [-71.35, 0.4]}));
    let o = k.once(json!({"op": "align_frame", "clips": all, "anchor": "left", "reference": "selection"}));
    let p = k.picture(0);
    let left = edges(&p, GREEN)[0];
    assert!((left - (160.0 - 71.35 - 25.0)).abs() < 0.05, "the leftmost stays: {left}");
    for ch in [RED, BLUE] {
        assert!((edges(&p, ch)[0] - left).abs() < 0.05, "{ch} against the leftmost: {} and {left}", edges(&p, ch)[0]);
    }
    assert_eq!(boxes(&o, &g)[0], (left * 1000.0).round() / 1000.0);
    k.set(&r, json!({"position": [33.33, -50.25]}));
    let o = k.once(json!({"op": "align_frame", "clips": [g, b], "anchor": "right", "reference": r}));
    assert_eq!(o["stays"], json!(r));
    let p = k.picture(0);
    let right = edges(&p, RED)[2];
    assert!((right - (160.0 + 33.33 + 30.0)).abs() < 0.05);
    for ch in [GREEN, BLUE] {
        assert!((edges(&p, ch)[2] - right).abs() < 0.05, "{ch} against red: {} and {right}", edges(&p, ch)[2]);
    }
    // the reference among the clips stays where it is (the others beside it, so that nothing covers it)
    k.set(&g, json!({"position": [-100.0, 0.4]}));
    k.set(&b, json!({"position": [-40.0, 55.1]}));
    let red = edges(&k.picture(0), RED);
    k.once(json!({"op": "align_frame", "clips": [r, g, b], "anchor": "bottom", "reference": r}));
    let p = k.picture(0);
    near(edges(&p, RED), red, 0.01, "the reference stays");
    for ch in [GREEN, BLUE] {
        assert!((edges(&p, ch)[3] - red[3]).abs() < 0.05, "{ch} against the bottom of red");
    }
    // aligned again, nothing moves: what was claimed is what is there
    let o = k.call("edit", json!({"op": "align_frame", "clips": [r, g, b], "anchor": "bottom", "reference": r, "dry_run": true}));
    for row in o["clips"].as_array().unwrap() {
        assert_eq!(row["moved_px"], json!([0.0, 0.0]), "{row}");
    }
}

#[test]
fn a_turned_picture_and_a_title() {
    let k = Kit::new("turned");
    let r = k.still("red", (60, 30), [1.0, 0.0, 0.0]);
    k.set(&r, json!({"rotation": 30, "position": [10.0, 5.0]}));
    // the corners of a picture turned by 30 degrees: 60 cos + 30 sin wide
    let o = k.once(json!({"op": "align_frame", "clips": [r], "anchor": "left"}));
    let wide = 60.0 * 30f64.to_radians().cos() + 30.0 * 30f64.to_radians().sin();
    let bx = boxes(&o, &r);
    assert!(bx[0].abs() < 1e-3 && (bx[2] - wide).abs() < 1e-3, "{bx:?}");
    let p = k.picture(0);
    let seen: Vec<usize> = (0..W).filter(|x| (0..H).any(|y| cover(&p, RED, *x, y) > 0.02)).collect();
    assert_eq!((seen[0], *seen.last().unwrap()), (0, wide.floor() as usize), "its corners are at 0 and {wide}");
    let o = k.call("edit", json!({"op": "align_frame", "clips": [r], "anchor": "left", "dry_run": true}));
    assert_eq!(o["clips"][0]["moved_px"], json!([0.0, 0.0]));
    // a title: its letters, not the frame its picture has
    let t = k.call("title", json!({"op": "add", "text": "HIH", "at": 0, "values": {"size": 30, "color": "#00ff00"}}))["clip"].as_str().unwrap().to_string();
    k.once(json!({"op": "align_frame", "clips": [t], "anchor": "right", "reference": "safe"}));
    k.once(json!({"op": "align_frame", "clips": [t], "anchor": "top"}));
    let p = k.picture(0);
    let green = |x: usize, y: usize| p[y * W + x][GREEN] as f64 * (1.0 - p[y * W + x][RED] as f64);
    let cols: Vec<usize> = (0..W).filter(|x| (0..H).any(|y| green(*x, y) > 0.3)).collect();
    let rows: Vec<usize> = (0..H).filter(|y| (0..W).any(|x| green(x, *y) > 0.3)).collect();
    assert!(*cols.last().unwrap() <= 303 && *cols.last().unwrap() >= 302, "the letters end at the safe area (304): {cols:?}");
    assert!(rows[0] <= 1, "the letters begin at the top: {rows:?}");
}

/// The box behind a title is of it: its edge lands on the frame, not that of the letters.
#[test]
fn the_box_of_a_title() {
    let k = Kit::new("box");
    let t = k.call("title", json!({"op": "add", "text": "HIH", "at": 0, "values": {"size": 30, "color": "#000000", "box": true, "box_color": "#00ff00", "box_pad": [60, 40], "box_radius": 0}}))["clip"].as_str().unwrap().to_string();
    let seen = || -> [Vec<usize>; 2] {
        let p = k.picture(0);
        let green = |x: usize, y: usize| p[y * W + x][GREEN] > 0.4;
        [(0..W).filter(|x| (0..H).any(|y| green(*x, y))).collect(), (0..H).filter(|y| (0..W).any(|x| green(x, *y))).collect()]
    };
    let whole = seen();
    for (anchor, i, edge) in [("left", 0, 0), ("bottom", 1, H - 1)] {
        k.once(json!({"op": "align_frame", "clips": [t], "anchor": anchor}));
        let on = &seen()[i];
        let at = if i == 0 { on[0] } else { *on.last().unwrap() };
        // at the edge, and none of it beyond it
        assert!(at.abs_diff(edge) <= 1 && on.len().abs_diff(whole[i].len()) <= 1, "{anchor}: the box is at {at}, {} long of {}", on.len(), whole[i].len());
    }
}
/// A shape is aligned by what is drawn of it, also one that was sized and moved inside of its composition, and not by the frame that it is drawn in.
#[test]
fn shapes_by_their_outline() {
    let k = Kit::new("shapes");
    let o = k.call("place", json!({"source": {"kind": "generator", "generator": "shape/rectangle", "duration": 1}, "mode": "on_top", "at": 0}));
    let c = o["video"][0].as_str().unwrap().to_string();
    for (anchor, i, edge) in [("left", 0, 0.0), ("top", 1, 0.0), ("right", 2, W as f64), ("bottom", 3, H as f64)] {
        let o = k.once(json!({"op": "align_frame", "clips": [c], "anchor": anchor}));
        let b = boxes(&o, &c);
        assert!((b[i] - edge).abs() < 1e-2 && b[2] - b[0] < W as f64 * 0.8 && b[3] - b[1] < H as f64 * 0.8, "{anchor}: {b:?}");
        // where it is said to be, it is seen
        let p = k.picture(0);
        let lit = |x: usize, y: usize| p[y * W + x][..3].iter().fold(0f32, |m, v| m.max(*v)) > 0.4;
        let xs: Vec<usize> = (0..W).filter(|x| (0..H).any(|y| lit(*x, y))).collect();
        let ys: Vec<usize> = (0..H).filter(|y| (0..W).any(|x| lit(x, *y))).collect();
        let seen = [xs[0] as f64, ys[0] as f64, *xs.last().unwrap() as f64 + 1.0, *ys.last().unwrap() as f64 + 1.0];
        assert!((0..4).all(|i| (seen[i] - b[i]).abs() <= 1.0), "{anchor}: seen {seen:?}, said {b:?}");
    }
}

#[test]
fn spread_at_even_distances() {
    let k = Kit::new("spread");
    let r = k.still("red", (60, 20), [1.0, 0.0, 0.0]);
    let g = k.still("green", (20, 20), [0.0, 1.0, 0.0]);
    let b = k.still("blue", (40, 20), [0.0, 0.0, 1.0]);
    k.set(&r, json!({"position": [-90.0, -40.0]}));
    k.set(&g, json!({"position": [-30.5, 0.0]}));
    k.set(&b, json!({"position": [100.25, 40.0]}));
    let all = json!([b, r, g]);
    // the outer ones stay, the gaps between them are the same
    k.once(json!({"op": "distribute_frame", "clips": all, "axis": "x"}));
    let p = k.picture(0);
    let (er, eg, eb) = (edges(&p, RED), edges(&p, GREEN), edges(&p, BLUE));
    near([er[0], eb[2], 0.0, 0.0], [160.0 - 90.0 - 30.0, 160.0 + 100.25 + 20.0, 0.0, 0.0], 0.05, "the outer ones stay");
    assert!(((eg[0] - er[2]) - (eb[0] - eg[2])).abs() < 0.1, "gaps {} and {}", eg[0] - er[2], eb[0] - eg[2]);
    // over the frame: the outer ones touch its edges
    k.once(json!({"op": "distribute_frame", "clips": all, "axis": "x", "reference": "frame"}));
    let p = k.picture(0);
    let (er, eg, eb) = (edges(&p, RED), edges(&p, GREEN), edges(&p, BLUE));
    near([er[0], eb[2], 0.0, 0.0], [0.0, 320.0, 0.0, 0.0], 0.05, "against the frame");
    assert!((eg[0] - er[2] - 100.0).abs() < 0.1 && (eb[0] - eg[2] - 100.0).abs() < 0.1, "(320 - 120) / 2 between them: {er:?} {eg:?} {eb:?}");
    // middles at even distances over the safe area, up and down
    k.once(json!({"op": "distribute_frame", "clips": all, "axis": "y", "anchor": "middle", "reference": "safe"}));
    let p = k.picture(0);
    let mid = |e: [f64; 4]| (e[1] + e[3]) / 2.0;
    let (mr, mg, mb) = (mid(edges(&p, RED)), mid(edges(&p, GREEN)), mid(edges(&p, BLUE)));
    assert!((edges(&p, RED)[1] - 9.0).abs() < 0.05 && (edges(&p, BLUE)[3] - 171.0).abs() < 0.05, "the outer ones touch the safe area");
    assert!(((mg - mr) - (mb - mg)).abs() < 0.1, "middles at {mr} {mg} {mb}");
    // left edges at even distances, between where the outer ones are
    k.set(&g, json!({"position": [70.0, 0.0]}));
    k.once(json!({"op": "distribute_frame", "clips": all, "axis": "x", "anchor": "left"}));
    let p = k.picture(0);
    let (lr, lg, lb) = (edges(&p, RED)[0], edges(&p, GREEN)[0], edges(&p, BLUE)[0]);
    assert!(((lg - lr) - (lb - lg)).abs() < 0.1, "left edges at {lr} {lg} {lb}");
}

#[test]
fn keys_where_there_are_keys_and_what_cannot_be() {
    let k = Kit::new("keys");
    let r = k.still("red", (60, 30), [1.0, 0.0, 0.0]);
    let g = k.still("green", (40, 40), [0.0, 1.0, 0.0]);
    // a move from the left to the right in two seconds
    k.set(&r, json!({"position": {"keys": [{"t": 0, "v": [-100, -40]}, {"t": 2, "v": [100, -40]}]}}));
    k.no("edit", json!({"op": "align_frame", "clips": [r], "anchor": "top", "at": 4.5 + 1.0}));
    k.once(json!({"op": "align_frame", "clips": [r], "anchor": "top", "at": 1}));
    let p = k.picture(25);
    assert!((edges(&p, RED)[1]).abs() < 0.05, "at 1 s it touches the top");
    // the keys that were there stay, one more is there
    let keys = k.call("param_get", json!({"target": format!("{r}.position")}));
    let text = keys.to_string();
    assert!(text.contains("-100") && text.contains("100"), "{text}");
    let p = k.picture(0);
    assert!((edges(&p, RED)[0] - (160.0 - 100.0 - 30.0)).abs() < 0.05, "at 0 it is where its first key says");
    // what cannot be is said, and nothing changes
    k.set(&g, json!({"crop_stays": true, "crop": [4, 0, 0, 0]}));
    assert!(k.no("edit", json!({"op": "align_frame", "clips": [g], "anchor": "left"})).contains("stays"));
    k.set(&g, json!({"crop_stays": false}));
    assert!(k.no("edit", json!({"op": "align_frame", "clips": [g], "anchor": "left", "reference": "selection"})).contains("box around themselves"));
    let e = k.no("edit", json!({"op": "align_frame", "clips": [g], "anchor": "up"}));
    assert!(e.contains("anchor") && e.contains("left"), "{e}");
    let e = k.no("edit", json!({"op": "distribute_frame", "clips": [g, r], "axis": "x", "anchor": "top", "reference": "frame"}));
    assert!(e.contains("other axis"), "{e}");
}
