//! color-qualifier: the eyedropper as a command, on a chart. What is picked becomes the key: intersection over union of at least 0.97 for every colour of a
//! ColorChecker, with grain and shading, in three ways of keying and in the space of a camera; what is added and subtracted; what is refused.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use serde_json::{Value, json};
use std::sync::Arc;

/// ColorChecker Classic, sRGB (after X-Rite).
const CHECKER: [[u8; 3]; 24] = [
    [115, 82, 68], [194, 150, 130], [98, 122, 157], [87, 108, 67], [133, 128, 177], [103, 189, 170], [214, 126, 44], [80, 91, 166], [193, 90, 99], [94, 60, 108], [157, 188, 64],
    [224, 163, 46], [56, 61, 150], [70, 148, 73], [175, 54, 60], [231, 199, 31], [187, 86, 149], [8, 133, 161], [243, 243, 242], [200, 200, 200], [160, 160, 160], [122, 122, 121],
    [85, 85, 85], [52, 52, 52],
];
const W: usize = 960;
const H: usize = 640;
/// Patches of 130 px in cells of 160; what lies between is a dark grey card.
fn patch(x: usize, y: usize) -> Option<usize> {
    let (cx, cy) = (x / 160, y / 160);
    ((15..145).contains(&(x % 160)) && (15..145).contains(&(y % 160))).then_some(cy * 6 + cx)
}
/// The chart as a file of a space; `clear`: nothing to the right of this.
fn chart(space: &str, clear: usize) -> Image {
    let mut s = 7u32;
    let mut noise = || {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        (s >> 16) as f32 / 65535.0 - 0.5
    };
    let (from, to) = (pn_color::space("srgb"), pn_color::space(space));
    let px = (0..W * H)
        .map(|i| {
            let (x, y) = (i % W, i / W);
            let base = patch(x, y).map_or([0.09f32, 0.09, 0.09], |k| CHECKER[k].map(|v| v as f32 / 255.0));
            // grain of 0.8 % peak to peak, shading of 4 % from left to right of every cell
            let shade = 1.0 + 0.04 * ((x % 160) as f32 / 160.0 - 0.5);
            let mut c = base.map(|v| (v * shade + 0.008 * noise()).clamp(0.0, 1.0));
            if space != "srgb" {
                c = from.gamut.to(to.gamut).apply(c.map(|v| from.tf.decode(v as f64))).map(|v| to.tf.encode(v).clamp(0.0, 1.0) as f32);
            }
            [c[0], c[1], c[2], if x < clear { 1.0 } else { 0.0 }]
        })
        .collect();
    Image { w: W as u32, h: H as u32, px, color_space: "srgb".into() }
}
struct Kit {
    app: Arc<App>,
    clip: Id,
    _home: pn_base::Home,
}
impl Kit {
    fn new(name: &str, space: &str, clear: usize) -> Kit {
        let _home = pn_base::Home::new();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/key-pick");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}.png"));
        pn_media::save_image(&path, &chart(space, clear), ImageFormat::Png16, 1.0).unwrap();
        let app = App::new(Engine::new());
        let mut k = Kit { app, clip: 0, _home };
        k.call("media_import", json!({"paths": [path]}));
        let media = *k.app.project().media.keys().next().unwrap();
        if space != "srgb" {
            k.call("color_manage", json!({"op": "input", "ids": [format!("media:{media}")], "space": space, "range": "full"}));
        }
        k.call("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
        k.call("place", json!({"source": {"media": format!("media:{media}"), "in": "0", "out": "2"}}));
        k.clip = k.seq().video[0].clips[0].id;
        k
    }
    fn agent(&self, tool: &str, v: Value) -> pn_base::Result<Value> {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, v)).map(|o| o.json)
    }
    fn call(&self, tool: &str, v: Value) -> Value {
        self.agent(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}"))
    }
    fn no(&self, v: Value) -> String {
        let before = self.app.project();
        let e = match self.agent("grade", v.clone()) {
            Err(e) => format!("{e:#}"),
            Ok(o) => panic!("{v} went through: {o}"),
        };
        assert!(*self.app.project() == *before, "{v}: a refusal changed the project");
        e
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().active().cloned().unwrap()
    }
    fn node(&self, n: usize) -> Arc<Grade> {
        let g = self.seq().clip(self.clip).unwrap().grade.clone().unwrap();
        assert!(n < g.nodes.len());
        g
    }
    fn addr(&self, n: usize) -> String {
        format!("node:{}/{}", self.clip, self.node(n).nodes[n].id)
    }
    fn pick(&self, v: Value) -> Value {
        let mut v = v;
        v["op"] = json!("pick");
        if v.get("node").is_none() {
            v["clip"] = json!(format!("clip:{}", self.clip));
        }
        self.call("grade", v)
    }
    fn of(&self, n: usize, id: &str) -> [f32; 4] {
        self.node(n).nodes[n].params.value(schemas::node(), id, Time::ZERO)
    }
    /// Share of each patch that the key (more than half) covers, of what lies between them (last), and of the picture; the intersection over union
    /// with patch `want`, in the rows of patches `rows`. Pixels at the edges of patches are nobody's.
    fn covered(&self, want: usize, rows: std::ops::Range<usize>) -> (Vec<f64>, f64, f64) {
        let q = self.seq();
        let node = q.clip(self.clip).unwrap().grade.as_ref().unwrap().nodes[0].id;
        let o = RenderOpts { key: Some((self.clip, node)), quality: Quality::High, ..RenderOpts::new(W as u32, H as u32) };
        let img = pn_gpu::autorelease(|| self.app.engine.render_frame(&q, Time::ZERO, &o).unwrap());
        let (mut on, mut all, mut both, mut any) = ([0u32; 25], [0u32; 25], 0u32, 0u32);
        for y in (rows.start * 160).max(2)..(rows.end * 160).min(H - 2) {
            for x in 2..W - 2 {
                let of = patch(x, y);
                if patch(x - 2, y) != of || patch(x + 2, y) != of || patch(x, y - 2) != of || patch(x, y + 2) != of {
                    continue;
                }
                let (a, b) = (img.px[y * W + x][0] > 0.5, of == Some(want));
                on[of.unwrap_or(24)] += a as u32;
                all[of.unwrap_or(24)] += 1;
                both += (a && b) as u32;
                any += (a || b) as u32;
            }
        }
        let whole = img.px.iter().filter(|p| p[0] > 0.5).count() as f64 / img.px.len() as f64;
        (on.iter().zip(all).map(|(a, b)| *a as f64 / b.max(1) as f64).collect(), both as f64 / any.max(1) as f64, whole)
    }
}
/// The middle of a patch as two corners.
fn corners(k: usize) -> Value {
    let (cx, cy) = ((k % 6 * 160) as f64, (k / 6 * 160) as f64);
    json!([(cx + 25.0) / W as f64, (cy + 30.0) / H as f64, (cx + 135.0) / W as f64, (cy + 130.0) / H as f64])
}
fn place(k: usize) -> Value {
    json!([((k % 6 * 160) as f64 + 80.0) / W as f64, ((k / 6 * 160) as f64 + 80.0) / H as f64])
}
#[test]
fn a_picked_patch_is_the_key() {
    let (mut bad, mut first, mut n) = (vec![], 0, 0);
    for (space, mode, patches, rows) in [("srgb", "hsl", 0..24usize, 0..4usize), ("srgb", "rgb", 0..24, 0..4), ("srgb", "luma", 18..24, 3..4), ("slog3-sgamut3cine", "hsl", 0..18, 0..4)] {
        let r = Kit::new(&format!("chart-{space}-{mode}"), space, W);
        // (the grade comes with the first pick)
        r.pick(json!({"xy": [0.5, 0.5]}));
        let node = r.addr(0);
        for k in patches {
            r.call("param_set", json!({"target": node, "values": {"qual_on": false, "qual_mode": mode}}));
            let sweep = |how: &str, k: usize| {
                r.pick(json!({"node": node, "patch": corners(k), "mode": how}))
            };
            // corners in any order are the same patch
            let c = corners(k);
            let o = r.pick(json!({"node": node, "patch": [c[2], c[1], c[0], c[3]], "mode": "replace"}));
            assert!(o["mode"] == "replace" && o["qualifier"] == mode && o.get("was").is_none(), "{o}");
            let (mut c, mut iou, mut whole) = r.covered(k, rows.clone());
            let mut sweeps = vec![iou];
            let mut last = o;
            while iou < 0.97 && sweeps.len() < 5 {
                let other = (0..24).filter(|i| *i != k).max_by(|a, b| c[*a].total_cmp(&c[*b])).unwrap();
                last = if c[other] > 0.02 { sweep("subtract", other) } else { sweep("add", k) };
                (c, iou, whole) = r.covered(k, rows.clone());
                sweeps.push(iou)
            }
            println!("{space} {mode} {k:>2}: {}", sweeps.iter().map(|o| format!("{o:.3}")).collect::<Vec<_>>().join(" "));
            first += (sweeps.len() == 1) as usize;
            n += 1;
            // what it says of the picture is what the picture is
            let said = last["picture_in_key"]["after"].as_f64().unwrap();
            assert!((said - whole).abs() < 0.03, "{space} {mode} {k}: {said} of the picture in the key, it is {whole}");
            if iou < 0.97 {
                bad.push(format!("{space} {mode} {k}: {sweeps:.4?}, covers {:?}", c.iter().enumerate().filter(|x| *x.1 > 0.02).collect::<Vec<_>>()))
            }
        }
    }
    println!("{first} of {n} with one pick");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    assert!(first * 10 >= n * 6, "{first} of {n} with one pick");
}
#[test]
fn picks_replace_add_and_subtract() {
    let r = Kit::new("modes", "srgb", W);
    let steps = || r.app.engine.doc.position().0;
    let (n, p) = (steps(), r.app.project());
    // the first pick of a clip without a grade: it gets one, and there is nothing to add to
    let o = r.pick(json!({"xy": place(13), "mode": "add"}));
    assert!(o["mode"] == "replace" && o["note"].as_str().is_some_and(|x| x.contains("no key")) && o["node"] == r.addr(0) && steps() == n + 1, "{o}");
    assert_eq!((o["picked_in_key"].clone(), o["picked"]["places"].clone()), (json!({"before": 0.0, "after": 1.0}), json!(1)));
    let key = |o: &Value, k: &str| o["set"][k].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>();
    // what it says it set is what is set
    for id in ["qual_hue", "qual_sat", "qual_lum"] {
        for (i, v) in key(&o, id).iter().enumerate() {
            assert!((r.of(0, id)[i] as f64 - v).abs() < 1e-6, "{id}: {o}");
        }
    }
    assert!(r.of(0, "qual_on")[0] > 0.5 && o["set"]["qual_on"] == true);
    // a green: the hue of [70, 148, 73], and saturation and luma around what was seen
    let (c, hue) = (CHECKER[13].map(|v| v as f64 / 255.0), key(&o, "qual_hue"));
    let h = ((c[2] - c[0]) / (c[1] - c[0]) + 2.0) / 6.0;
    let (sat, lum, was) = (key(&o, "qual_sat"), key(&o, "qual_lum"), |k: &str| o["picked"][k][0].as_f64().unwrap());
    assert!((hue[0] - h).abs() < 0.01 && hue[1] < 0.06 && sat[0] < was("saturation") && sat[1] > was("saturation") && lum[0] < was("luma") && lum[1] > was("luma"), "{o}");
    let rgb = ["red", "green", "blue"].map(was);
    assert!(rgb[1] > rgb[0] && rgb[1] > rgb[2] && (1.0 - rgb[0].min(rgb[2]) / rgb[1] - was("saturation")).abs() < 1e-3 && (0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2] - was("luma")).abs() < 1e-3, "{o}");
    // and no other patch
    let (covers, iou, _) = r.covered(13, 0..4);
    assert!(covers[13] > 0.98 && iou > 0.9, "{covers:?}");
    let one = r.app.project();
    // adding a second: both are in it, what it adds is said
    let o = r.pick(json!({"patch": corners(14), "mode": "add"}));
    assert!(o["mode"] == "add" && o["picked"]["places"].as_u64().unwrap() > 200 && o["picked_in_key"]["before"] == 0.0 && o["picked_in_key"]["after"].as_f64().unwrap() > 0.98, "{o}");
    let part = |o: &Value, k: &str| o["picture_in_key"][k].as_f64().unwrap();
    assert!(part(&o, "after") > part(&o, "before") + 0.02 && key(&json!({"set": o["was"]}), "qual_hue") == hue, "{o}");
    let (covers, ..) = r.covered(14, 0..4);
    assert!(covers[13] > 0.98 && covers[14] > 0.98, "{covers:?}");
    // taking it out again
    let o = r.pick(json!({"patch": corners(14), "mode": "subtract"}));
    assert!(o["mode"] == "subtract" && o["picked_in_key"]["after"].as_f64().unwrap() < 0.02 && part(&o, "after") < part(&o, "before"), "{o}");
    let (covers, ..) = r.covered(13, 0..4);
    assert!(covers[14] < 0.02 && covers[13] > 0.9, "{covers:?}");
    // another replaces all of it
    r.pick(json!({"xy": place(15)}));
    let (covers, ..) = r.covered(15, 0..4);
    assert!(covers[15] > 0.98 && covers[13] < 0.02, "{covers:?}");
    for _ in 0..3 {
        r.call("history", json!({"op": "undo"}));
    }
    assert!(*r.app.project() == *one, "every pick is one step");
    r.call("history", json!({"op": "undo"}));
    assert!(*r.app.project() == *p);
    // a rehearsal says the same and changes nothing
    let o = r.pick(json!({"xy": place(13), "dry_run": true}));
    assert!(*r.app.project() == *p && o["picked_in_key"]["after"] == 1.0, "{o}");
    // a patch is all that lies between its corners
    let mut two = corners(13);
    two[2] = corners(14)[2].clone();
    r.pick(json!({"patch": two}));
    let (covers, ..) = r.covered(13, 0..4);
    assert!(covers[13] > 0.98 && covers[14] > 0.98, "{covers:?}");
    r.call("history", json!({"op": "undo"}));
    // a way of the pointer is what lies on it
    let way: Vec<Value> = (0..=40).map(|i| json!([(25.0 + i as f64 * 2.7) / W as f64, (2.0 * 160.0 + 25.0 + i as f64 * 2.7) / H as f64])).collect();
    let o = r.pick(json!({"points": way}));
    assert_eq!(o["picked"]["places"], 41);
    assert!(r.covered(12, 0..4).1 > 0.9);
    // the last place of a long one counts
    let mut long: Vec<Value> = (0..3001).map(|_| place(12)).collect();
    long.push(place(15));
    let o = r.pick(json!({"points": long}));
    assert!(o["picked"]["places"].as_u64().unwrap() <= 1025 && r.covered(15, 0..4).0[15] > 0.98, "{o}");
    // several nodes get the same key, in one step
    r.call("grade_node", json!({"op": "add", "node": r.addr(0), "kind": "corrector"}));
    let n = steps();
    let o = r.pick(json!({"node": r.addr(0), "targets": [r.addr(1)], "xy": place(16)}));
    assert_eq!((o["targets"].as_array().map(Vec::len), steps()), (Some(2), n + 1));
    for id in ["qual_hue", "qual_sat", "qual_lum", "qual_on"] {
        assert_eq!(r.of(0, id), r.of(1, id), "{id}");
    }
}
/// What is picked from is the picture that reaches the node at that time: what comes before it is in it, what the node itself and what follows does is not.
#[test]
fn what_is_picked_is_what_reaches_the_node() {
    let r = Kit::new("reaches", "srgb", W);
    let o = r.pick(json!({"xy": place(13)}));
    let hue = |o: &Value| o["set"]["qual_hue"][0].as_f64().unwrap();
    let at_first = hue(&o);
    // itself and what follows
    r.call("param_set", json!({"target": r.addr(0), "values": {"hue": 60, "saturation": 1.8}}));
    r.call("grade_node", json!({"op": "add", "node": r.addr(0), "kind": "corrector"}));
    assert!((hue(&r.pick(json!({"node": r.addr(0), "xy": place(13)}))) - at_first).abs() < 1e-6);
    // the one behind it sees what it makes
    let o = r.pick(json!({"node": r.addr(1), "xy": place(13)}));
    let d = (hue(&o) - at_first + 0.5).rem_euclid(1.0) - 0.5;
    assert!(d.abs() > 0.1, "{o}");
    // at its time: a node before it that moves
    let keys = json!({"hue": {"keys": [{"t": 0, "v": 0}, {"t": 1.9, "v": 90}]}});
    r.call("param_set", json!({"target": r.addr(0), "values": keys}));
    let (a, b) = (hue(&r.pick(json!({"node": r.addr(1), "xy": place(13), "at": 0}))), hue(&r.pick(json!({"node": r.addr(1), "xy": place(13), "at": 1.8}))));
    let d = (a - b + 0.5).rem_euclid(1.0) - 0.5;
    assert!((a - at_first).abs() < 0.02 && d.abs() > 0.1, "{a} {b} {at_first}");
    // without a time: the middle of the clip
    let (m, n) = (hue(&r.pick(json!({"node": r.addr(1), "xy": place(13)}))), hue(&r.pick(json!({"node": r.addr(1), "xy": place(13), "at": 1.0}))));
    assert_eq!(m, n);
    // a drag looks at one picture again and again, and it is made once; at another time, and when what comes before has changed, it is another one
    let source = |k: &Kit, t: f64| pn_commands::key_pick::source(&k.app.engine, &k.app.project(), &k.seq(), k.clip, k.node(1).nodes[1].id, Time::from_secs(t)).unwrap();
    // (a few are kept, and the other tests pick too; a picture is kept once its shaders are compiled, which a busy machine takes its time for)
    let t0 = std::time::Instant::now();
    while !Arc::ptr_eq(&source(&r, 0.4), &source(&r, 0.4)) {
        assert!(t0.elapsed().as_secs() < 30, "it is made again and again");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let one = source(&r, 0.4);
    assert!(!Arc::ptr_eq(&one, &source(&r, 1.2)) && one.px != source(&r, 1.2).px);
    r.call("param_set", json!({"target": r.addr(0), "values": {"saturation": 0.2}}));
    assert!(!Arc::ptr_eq(&one, &source(&r, 0.4)));
    r.call("history", json!({"op": "undo"}));
    // a key that moves gets a keyframe there
    r.call("keyframe", json!({"op": "add", "target": r.addr(1), "param": "qual_hue", "at": 0, "value": [0.1, 0.2, 0.05]}));
    r.pick(json!({"node": r.addr(1), "xy": place(13), "at": 1.0}));
    let g = r.node(1);
    let k = g.nodes[1].params.keys("qual_hue").unwrap();
    assert_eq!(k.iter().map(|k| k.t).collect::<Vec<_>>(), [Time::ZERO, Time::SECOND]);
}
#[test]
fn what_cannot_be_picked_is_refused() {
    let r = Kit::new("clear", "srgb", 480);
    let c = format!("clip:{}", r.clip);
    let want = |v: Value, why: &str| {
        let mut v = v;
        v["op"] = json!("pick");
        if v.get("clip").is_none() && v.get("node").is_none() {
            v["clip"] = json!(c);
        }
        let e = r.no(v.clone());
        assert!(e.contains(why), "{v}: {e}");
    };
    // outside of the frame
    for xy in [json!([1.2, 0.5]), json!([0.5, -0.01])] {
        want(json!({"xy": xy}), "xy");
        want(json!({"points": [[0.1, 0.1], xy]}), "outside of the frame");
        want(json!({"patch": [xy[0], xy[1], 0.2, 0.2]}), "patch");
        want(json!({"patch": [0.2, 0.2, xy[0], xy[1]]}), "patch");
    }
    // where the picture is transparent
    want(json!({"xy": place(4)}), "transparent");
    want(json!({"points": [place(0), place(4)]}), "1 of 2 places");
    want(json!({"patch": [0.4, 0.1, 0.6, 0.2]}), "transparent");
    // and where it is not: there is one
    r.pick(json!({"xy": place(0)}));
    r.call("history", json!({"op": "undo"}));
    // where the clip is not: beside a picture that is narrower than the frame
    let q = Kit::new("narrow", "srgb", W);
    q.call("param_set", json!({"target": format!("clip:{}", q.clip), "values": {"zoom": [0.5, 0.5]}}));
    let e = q.no(json!({"op": "pick", "clip": format!("clip:{}", q.clip), "xy": [0.1, 0.5]}));
    assert!(e.contains("transparent"), "{e}");
    q.pick(json!({"xy": [0.5, 0.5]}));
    // what is said must be one thing
    want(json!({}), "xy (a place)");
    want(json!({"xy": [0.1, 0.1], "points": [[0.1, 0.1]]}), "takes one of");
    want(json!({"xy": [0.1, 0.1], "patch": [0.1, 0.1, 0.2, 0.2]}), "takes one of");
    want(json!({"patch": [0.1, 0.1]}), "patch");
    want(json!({"points": []}), "points");
    want(json!({"points": [[0.1]]}), "points");
    want(json!({"xy": [0.1]}), "xy");
    want(json!({"xy": place(0), "mode": "managed"}), "mode");
    want(json!({"xy": place(0), "at": 30}), "not there at that time");
    // no picture, no key
    r.call("grade", json!({"op": "pick", "clip": c, "xy": place(0)}));
    r.call("grade_node", json!({"op": "add", "node": r.addr(0), "kind": "parallel"}));
    let mixer = r.node(0).nodes.iter().find(|n| n.kind != NodeType::Corrector).map(|n| format!("node:{}/{}", r.clip, n.id)).unwrap();
    want(json!({"node": mixer, "xy": place(0)}), "no corrector");
    want(json!({"node": r.addr(0), "xy": place(0), "targets": [c]}), "not a node");
    // and other operations do not take what is for a pick
    for v in [json!({"op": "pipeline", "clips": [c], "mode": "add"}), json!({"op": "pick_grey", "clip": c, "patch": [0.1, 0.1, 0.2, 0.2]})] {
        r.no(v);
    }
    // media that is gone: its stand-in is no picture to pick from
    let m = *r.app.project().media.keys().next().unwrap();
    let path = r.app.project().media[&m].path.clone();
    std::fs::rename(&path, format!("{path}.away")).unwrap();
    let app = App::new(Engine::new());
    let p = (*r.app.project()).clone();
    app.engine.doc.reset(p);
    let e = match app.call(&Ctx::none(), "grade", json!({"op": "pick", "clip": c, "xy": place(1), "at": 0.2})) {
        Err(e) => format!("{e:#}"),
        Ok(o) => panic!("{}", o.json),
    };
    std::fs::rename(format!("{path}.away"), &path).unwrap();
    assert!(e.contains("clear.png") || e.contains("missing") || e.contains("offline"), "{e}");
}

/// color-qualifier-3d: a volume that is made of strokes, some that add and some that take out, in each of its spaces and in log: every patch of the chart is the
/// key (intersection over union 0.97 at least), and no other patch is in it.
#[test]
fn a_volume_of_strokes_is_the_patch_and_no_other() {
    let (mut bad, mut first, mut n) = (vec![], 0, 0);
    for (space, axes) in [("srgb", "rgb"), ("srgb", "yuv"), ("srgb", "lab"), ("srgb", "hsl"), ("slog3-sgamut3cine", "lab")] {
        let r = Kit::new(&format!("volume-{space}-{axes}"), space, W);
        r.pick(json!({"xy": [0.5, 0.5]}));
        let node = r.addr(0);
        // (in log the darkest greys lie within the grain of each other as they are seen)
        let patches = if space == "srgb" { 0..24usize } else { 0..18 };
        let rows = if space == "srgb" { 0..4usize } else { 0..3 };
        for k in patches {
            r.call("param_set", json!({"target": node, "values": {"qual_on": false, "qual_mode": "volume", "qual_space": axes, "qual_size": 0.02, "qual_soft": 0.02}}));
            let sweep = |how: &str, k: usize| r.pick(json!({"node": node, "patch": corners(k), "mode": how}));
            let mut last = sweep("replace", k);
            assert!(last["mode"] == "replace" && last["qualifier"] == "volume" && last["strokes"]["in"] == 1 && last["strokes"]["out"] == 0, "{last}");
            let (mut c, mut iou, mut whole) = r.covered(k, rows.clone());
            let mut sweeps = vec![iou];
            let other = |c: &[f64]| (0..24).filter(|i| *i != k).map(|i| (i, c[i])).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
            while (iou < 0.97 || other(&c).1 > 0.02) && sweeps.len() < 6 {
                last = if other(&c).1 > 0.02 { sweep("subtract", other(&c).0) } else { sweep("add", k) };
                (c, iou, whole) = r.covered(k, rows.clone());
                sweeps.push(iou)
            }
            println!("{space} {axes} {k:>2}: {}", sweeps.iter().map(|o| format!("{o:.3}")).collect::<Vec<_>>().join(" "));
            first += (sweeps.len() == 1) as usize;
            n += 1;
            let said = last["picture_in_key"]["after"].as_f64().unwrap();
            assert!((said - whole).abs() < 0.03, "{space} {axes} {k}: {said} of the picture in the key, it is {whole}");
            if iou < 0.97 || other(&c).1 > 0.02 {
                bad.push(format!("{space} {axes} {k}: {sweeps:.4?}, covers {:?}", c.iter().enumerate().filter(|x| *x.1 > 0.02).collect::<Vec<_>>()))
            }
        }
    }
    println!("{first} of {n} with one stroke");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// Strokes are kept: added, taken out, replaced, undone, gone with a reset; what cannot be is refused.
#[test]
fn strokes_are_kept_in_the_node() {
    let r = Kit::new("strokes", "srgb", W);
    r.pick(json!({"xy": [0.5, 0.5]}));
    let node = r.addr(0);
    r.call("param_set", json!({"target": node, "values": {"qual_on": false, "qual_mode": "volume"}}));
    let strokes = || r.node(0).nodes[0].strokes.clone();
    r.pick(json!({"node": node, "xy": place(13)}));
    r.pick(json!({"node": node, "points": [place(14), place(15)], "mode": "add"}));
    let o = r.pick(json!({"node": node, "xy": place(6), "mode": "subtract"}));
    assert_eq!((strokes().len(), strokes().iter().filter(|s| s.sub).count(), o["strokes"]["in"].clone(), o["strokes"]["out"].clone()), (3, 1, json!(2), json!(1)));
    assert_eq!(strokes()[1].colors.len(), 2, "two places of two colours");
    // a place of a patch is in the key, one that was taken out is not
    assert!(o["picked_in_key"]["before"].as_f64().unwrap() < 0.5 && o["picked_in_key"]["after"] == 0.0, "{o}");
    r.call("history", json!({"op": "undo"}));
    assert_eq!(strokes().len(), 2);
    // read with the grade, set and taken away by it
    let g = r.call("grade", json!({"op": "get", "clips": [format!("clip:{}", r.clip)]}));
    assert_eq!(g["grades"][0]["nodes"][0]["strokes"], json!([{"sub": false, "colors": 1}, {"sub": false, "colors": 2}]));
    r.call("grade_node", json!({"op": "set", "node": node, "values": {"strokes": [{"colors": [[0.2, 0.4, 0.6]]}]}}));
    assert_eq!(strokes(), [KeyStroke { sub: false, colors: vec![[0.2, 0.4, 0.6]] }]);
    r.call("grade_node", json!({"op": "set", "node": node, "values": {"strokes": []}}));
    assert!(strokes().is_empty());
    let e = r.no(json!({"op": "pick", "node": node, "xy": place(6), "mode": "subtract"}));
    assert!(e.contains("nothing in the key"), "{e}");
    r.pick(json!({"node": node, "xy": place(13)}));
    r.call("grade", json!({"op": "reset", "node": node}));
    assert!(strokes().is_empty());
    // the file keeps it, and a node without has nothing of it
    r.call("param_set", json!({"target": node, "values": {"qual_mode": "volume"}}));
    r.pick(json!({"node": node, "xy": place(13)}));
    let p = r.app.project();
    let q: Project = serde_json::from_str(&serde_json::to_string(&*p).unwrap()).unwrap();
    assert_eq!(q.sequences, p.sequences);
    assert!(serde_json::to_value(Node::default()).unwrap().get("strokes").is_none());
}
