//! Space through its commands: files that are brought in (comp-3d-import), cameras that are written, letters that are bodies (title-3d), a camera that is solved from
//! footage (comp-camera-track).
mod common;
use common::*;
use pn_base::*;
use pn_media::Image as Img;
use pn_model::*;
use pn_three::math::{self, M34, V, add, dot, len, mul, sub};
use pn_three::read;
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const FILES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../three/tests/files");
const W: usize = 320;
const H: usize = 180;
fn still(dir: &Path) -> PathBuf {
    let path = dir.join("busy.png");
    let px = (0..W * H).map(|i| [0.2, (i % W) as f32 / W as f32, 0.4, 1.0]).collect();
    let img = Img { w: W as u32, h: H as u32, px, color_space: "srgb".into() };
    std::fs::write(&path, pn_media::encode_image(&img, pn_media::ImageFormat::Png16, 1.0).unwrap()).unwrap();
    path
}
/// A timeline of 320 x 180 with a clip of the still, and a composition of it: (kit, composition, its loader).
fn kit(name: &str) -> (Kit, u64, u64) {
    let k = empty(name);
    let dir = scratch(&format!("{name}-files"));
    k.ok("media_import", json!({"paths": [still(&dir)]}));
    let id = format!("media:{}", k.p().media.keys().next().unwrap());
    k.ok("timeline", json!({"op": "create", "name": "T", "size": [W, H], "rate": "24"}));
    k.ok("place", json!({"source": {"media": id, "duration": "4s"}, "mode": "append"}));
    let clip = k.p().active().unwrap().video.iter().flat_map(|t| &t.clips).next().unwrap().id;
    let c = k.ok("comp", json!({"op": "create", "clips": [format!("clip:{clip}")]}));
    let comp: u64 = c["comp"].as_str().unwrap()[5..].parse().unwrap();
    let loader = k.p().comp(comp).unwrap().nodes[0].id;
    (k, comp, loader)
}
fn node(v: &Value) -> u64 {
    v.as_str().unwrap().rsplit('/').next().unwrap().parse().unwrap()
}
fn frame(k: &Kit, v: Value) -> Img {
    let dir = scratch(&format!("b-three-frames-{}", new_uuid()));
    let path = dir.join("f.png");
    let mut v = v;
    (v["op"], v["path"]) = (json!("frame"), json!(path));
    k.ok("frame_save", v);
    pn_media::load_image(&path).unwrap()
}
#[test]
fn files_become_nodes_that_are_drawn() {
    let (k, c, _) = kit("three-import");
    let before = k.p().comp(c).unwrap().clone();
    let footage = frame(&k, json!({"at": 0.5}));
    let o = k.ok("comp", json!({"op": "import_3d", "comp": c, "path": format!("{FILES}/more.usdc")}));
    assert!(o["cameras"] == json!(["Eye"]) && o["seconds"] == json!(2.0) && o["triangles"].as_u64().unwrap() > 100 && o["points"] == 3 && o["notes"] == json!([]), "{o}");
    let (n, r) = (node(&o["node"]), node(&o["drawn_by"]));
    let p = k.p();
    let g = p.comp(c).unwrap();
    let m = g.find(n).unwrap();
    // it is wired to what draws, and brings its camera
    let s = m.schema().unwrap();
    assert!(g.output == r && g.find(r).unwrap().inputs.contains(&before.output), "over what was shown");
    assert!(g.find(r).unwrap().input(0) == n && m.params.float(s, "camera", Time::ZERO) == 1.0 && m.label == "more");
    // what it draws is seen
    let img = frame(&k, json!({"at": 0.5}));
    assert!(img.px[0] == footage.px[0] && img.px != footage.px, "with what is under it: {:?}", img.px[0]);
    assert!(img.px.iter().filter(|p| p[1] > 0.4 && p[0] < 0.3).count() > 100, "the green ball is seen");
    // one step back
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().comp(c).unwrap().nodes.len(), before.nodes.len());
    k.ok("history", json!({"op": "redo"}));
    // a second one is merged, a third into the same merge
    let o = k.ok("comp", json!({"op": "import_3d", "comp": c, "path": format!("{FILES}/box.abc"), "values": {"fit": 300, "position": [100, 0, 0]}, "label": "Second"}));
    let b = node(&o["node"]);
    let p = k.p();
    let g = p.comp(c).unwrap();
    let merge = g.find(g.find(r).unwrap().input(0)).unwrap();
    assert!(merge.kind == "3d.merge" && merge.inputs == [n, b] && o["triangles"] == 12, "{o}");
    let o = k.ok("comp", json!({"op": "import_3d", "comp": c, "path": format!("{FILES}/more.usda")}));
    assert_eq!(k.p().comp(c).unwrap().find(merge.id).unwrap().inputs, [n, b, node(&o["node"])]);
    // what is none, and what is damaged, is refused and nothing is put anywhere
    let was = k.p().comp(c).unwrap().nodes.len();
    let dir = scratch("three-import-bad");
    std::fs::write(dir.join("bad.glb"), b"glTF\x02\0\0\0").unwrap();
    for (path, words) in [(dir.join("none.obj"), "none.obj"), (dir.join("bad.glb"), "too early"), (PathBuf::from("/etc/hosts"), "none of the files")] {
        let e = k.no("comp", json!({"op": "import_3d", "comp": c, "path": path}));
        assert!(e.contains(words), "{e}")
    }
    let e = k.no("comp", json!({"op": "import_3d", "comp": c, "path": format!("{FILES}/more.usda"), "values": {"fitt": 1}}));
    assert!(e.contains("fit"), "{e}");
    assert_eq!(k.p().comp(c).unwrap().nodes.len(), was);
    // a file that goes away is found by the check before a render
    let own = dir.join("own.obj");
    std::fs::write(&own, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    k.ok("comp", json!({"op": "import_3d", "comp": c, "path": own}));
    std::fs::remove_file(&own).unwrap();
    let v = k.ok("project", json!({"op": "validate"}));
    assert!(v.to_string().contains("own.obj"), "{v}");
}
/// A camera that moves is written frame by frame and read as it was.
#[test]
fn cameras_are_written_as_they_are_seen() {
    let (k, c, _) = kit("three-export");
    let o = k.ok("comp", json!({"op": "add", "comp": c, "kind": "3d.camera", "values": {"fov": 35, "lens": 20, "focus": 900}}));
    let n = node(&o["node"]);
    let t = format!("comp:{c}/{n}");
    for (at, v) in [(0.0, [0.0, 0.0, -1500.0]), (2.0, [600.0, -200.0, -1300.0])] {
        k.ok("keyframe", json!({"op": "add", "target": t, "param": "position", "at": at, "value": v}));
    }
    k.ok("param_set", json!({"target": t, "values": {"aim": true, "target": [0, 50, 0]}}));
    let dir = scratch("three-export-files");
    for e in ["usda", "gltf"] {
        let path = dir.join(format!("cam.{e}"));
        let _ = std::fs::remove_file(&path);
        let o = k.ok("comp", json!({"op": "export_camera", "comp": c, "node": n, "path": path, "dur": "2s"}));
        assert!(o["frames"] == 48 && o["unit_px"] == 100.0, "{o}");
        let a = read::load(&path).unwrap();
        let (i, _) = a.parts.iter().enumerate().find(|p| p.1.camera.is_some()).unwrap();
        for f in [0, 12, 47] {
            let time = f as f64 / 24.0;
            let m = a.turn.mul(&a.places(time)[i]).mul(&read::Y_UP);
            let want: V = std::array::from_fn(|j| [0.0, 0.0, -1500.0][j] + ([600.0, -200.0, -1300.0][j] - [0.0, 0.0, -1500.0][j]) * time / 2.0);
            let got = mul(m.col(3), 100.0);
            assert!(len(sub(got, want)) < 0.05, "{e} {f}: {got:?} {want:?}");
            // it looks at its point
            let way = math::unit(sub([0.0, 50.0, 0.0], want));
            assert!(dot(m.col(2), way) > 0.999999, "{e} {f}")
        }
        assert!((a.parts[i].camera.as_ref().unwrap().fov_at(1.0) - 35.0).abs() < 1e-3);
        // what is there is not written over without a word
        assert!(k.no("comp", json!({"op": "export_camera", "comp": c, "node": n, "path": path})).contains("overwrite"))
    }
    // a way that another program solved comes in as a file: the same camera
    let seen = |node: u64, t: f64| {
        let p = k.p();
        let s = p.active().unwrap().clone();
        let clip = s.video.iter().flat_map(|t| &t.clips).next().unwrap().clone();
        let at = clip.start + s.rate.snap_down(Time::from_secs(t));
        pn_render::three::camera(&p, &s, &clip, c, node, at).unwrap()
    };
    for e in ["usda", "gltf"] {
        let o = k.ok("comp", json!({"op": "import_3d", "comp": c, "path": dir.join(format!("cam.{e}")), "values": {"camera": true, "fit": 0}}));
        let m = node(&o["node"]);
        for t in [0.0, 0.5, 1.5] {
            let (a, b) = (seen(n, t), seen(m, t));
            assert!(len(sub(a.place.col(3), b.place.col(3))) < 0.1 && (0..3).all(|i| dot(a.place.col(i), b.place.col(i)) > 0.999999) && (a.fov - b.fov).abs() < 1e-3, "{e} {t}: {a:?} {b:?}");
            assert!((a.focus - b.focus).abs() < 0.5 || e == "gltf", "{} {}", a.focus, b.focus)
        }
    }
    let e = k.no("comp", json!({"op": "export_camera", "comp": c, "node": n, "path": dir.join("cam.txt")}));
    assert!(e.contains("usda"), "{e}");
    let l = k.p().comp(c).unwrap().nodes[0].id;
    assert!(k.no("comp", json!({"op": "export_camera", "comp": c, "node": l, "path": dir.join("x.usda")})).contains("no camera"))
}
/// title-3d: a title of bodies by command; its parameters are those of titles, one step, and back to flat it is the flat one.
#[test]
fn a_title_becomes_bodies() {
    let (k, _, _) = kit("three-title");
    let flat = k.ok("title", json!({"op": "add", "text": "AB", "at": 0, "dur": 2, "values": {"size": 300, "weight": 900}}));
    let id = flat["clip"].as_str().unwrap().to_string();
    let title = format!("title:{}", &id[5..]);
    let a = frame(&k, json!({"at": 1.0}));
    k.ok("param_set", json!({"target": title, "values": {"d3": true, "d3_turn": [0, 35, 0]}}));
    let b = frame(&k, json!({"at": 1.0}));
    assert!(a.px.iter().zip(&b.px).filter(|(x, y)| (x[0] - y[0]).abs() > 0.1).count() > 800);
    k.ok("param_set", json!({"target": title, "values": {"d3": false}}));
    assert!(frame(&k, json!({"at": 1.0})).px == a.px);
    let o = k.ok("title", json!({"op": "add", "type": "text3d", "text": "AB", "at": 2, "dur": 2, "values": {"size": 300, "weight": 900, "d3_turn": [0, 35, 0]}}));
    let c = k.p().active().unwrap().clip(o["clip"].as_str().unwrap()[5..].parse().unwrap()).unwrap().clone();
    assert_eq!(c.gen_params.float(schemas::title(), "d3", Time::ZERO), 1.0);
    let d = frame(&k, json!({"at": 3.0}));
    assert!(d.px.iter().zip(&b.px).filter(|(x, y)| (x[0] - y[0]).abs() > 0.02).count() < 200);
    // a preset that is one
    let o = k.ok("title", json!({"op": "add", "preset": "solid_gold", "text": "AB", "at": 4, "dur": 1}));
    let c = k.p().active().unwrap().clip(o["clip"].as_str().unwrap()[5..].parse().unwrap()).unwrap().clone();
    assert_eq!(c.gen_params.float(schemas::title(), "d3", Time::ZERO), 1.0);
    assert!(k.no("title", json!({"op": "add", "type": "text4d", "text": "x"})).contains("text3d"))
}
/// A project that goes to another Mac takes its models with what lies beside them.
#[test]
fn models_are_taken_along() {
    let (k, c, _) = kit("three-carry");
    let dir = scratch("three-carry-model");
    std::fs::create_dir_all(dir.join("skins")).unwrap();
    std::fs::copy(still(&dir), dir.join("skins/a.png")).unwrap();
    std::fs::write(dir.join("m.mtl"), "newmtl a\nKd 1 1 1\nmap_Kd skins/a.png\n").unwrap();
    std::fs::write(dir.join("m.obj"), "mtllib m.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nusemtl a\nf 1/1 2/2 3/3\n").unwrap();
    k.ok("comp", json!({"op": "import_3d", "comp": c, "path": dir.join("m.obj")}));
    let out = scratch("three-carry-out").join("p.pouncepkg");
    let _ = std::fs::remove_file(&out);
    let o = k.ok("project_package", json!({"op": "write", "path": out}));
    assert!(o["left_out"].as_array().is_none_or(|v| v.iter().all(|x| x["what"] == "busy.png")), "{o}");
    let text = std::process::Command::new("unzip").args(["-l", out.to_str().unwrap()]).output();
    if let Ok(t) = text {
        let t = String::from_utf8_lossy(&t.stdout).into_owned();
        assert!(t.contains("m.obj") && t.contains("m.mtl") && t.contains("skins/a.png"), "{t}")
    }
}

// ------------------------------------------------------------------ a camera that is solved
const VW: usize = 1280;
const VH: usize = 720;
const N: usize = 72;
fn texture(x: f64, y: f64, seed: i64) -> f64 {
    let h = |ix: i64, iy: i64| {
        let mut v = (ix.wrapping_mul(374_761_393) ^ iy.wrapping_mul(668_265_263) ^ seed.wrapping_mul(0x5bd1_e995)) as u64;
        v = (v ^ (v >> 13)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        ((v >> 40) & 0xffff) as f64 / 65535.0
    };
    let n = |x: f64, y: f64| {
        let (fx, fy) = (x.floor(), y.floor());
        let (u, v) = (x - fx, y - fy);
        let (u, v) = (u * u * (3.0 - 2.0 * u), v * v * (3.0 - 2.0 * v));
        let (i, j) = (fx as i64, fy as i64);
        let a = h(i, j) + (h(i + 1, j) - h(i, j)) * u;
        let b = h(i, j + 1) + (h(i + 1, j + 1) - h(i, j + 1)) * u;
        a + (b - a) * v
    };
    0.1 + 0.4 * n(x * 2.0, y * 2.0) + 0.3 * n(x * 6.0 + 9.0, y * 6.0) + 0.18 * n(x * 15.0, y * 15.0 + 3.0)
}
/// Metres: the floor is 1.6 below the camera's beginning; a wall behind, one at the side, two boards.
fn seen(o: V, d: V) -> f64 {
    let mut best = (f64::INFINITY, 0.4);
    let mut plane = |t: f64, v: &dyn Fn(V) -> Option<f64>| {
        if t > 0.05 && t < best.0 {
            let p = add(o, mul(d, t));
            if let Some(v) = v(p) {
                best = (t, v)
            }
        }
    };
    plane((1.6 - o[1]) / d[1], &|p| Some(texture(p[0], p[2], 1)));
    plane((11.0 - o[2]) / d[2], &|p| Some(0.8 * texture(p[0], p[1], 2)));
    plane((-5.0 - o[0]) / d[0], &|p| Some(0.7 * texture(p[2], p[1], 3)));
    plane((5.0 - o[2]) / d[2], &|p| (p[0] > 0.6 && p[0] < 2.2 && p[1] > -0.4).then(|| texture(p[0], p[1], 4)));
    plane((7.0 - o[2]) / d[2], &|p| (p[0] > -2.2 && p[0] < -0.6 && p[1] > -1.0 && p[1] < 0.6).then(|| texture(p[0], p[1], 5)));
    best.1
}
fn shot(i: usize) -> (M34, f64) {
    let t = i as f64 / (N - 1) as f64;
    let place = [2.4 * t - 1.2, -0.2 * (t * 6.0).sin(), 0.6 * t];
    // 60 degrees of the height
    (M34::moved(place).mul(&M34::turned([-4.0 + 2.0 * t, -6.0 * t, 1.5 * (t * 5.0).sin()])), 60.0)
}
/// How the lens bends lines: by the square of the distance from the middle, 1 at the corners.
const BENT: f64 = -0.06;
fn bent(u: [f64; 2]) -> [f64; 2] {
    let corner = ((VW as f64 / VH as f64).powi(2) + 1.0) * 0.25;
    let k = 1.0 + BENT * (u[0] * u[0] + u[1] * u[1]) / corner;
    [u[0] * k, u[1] * k]
}
fn straight(p: [f64; 2]) -> [f64; 2] {
    let mut u = p;
    for _ in 0..12 {
        let q = bent(u);
        u = [u[0] + p[0] - q[0], u[1] + p[1] - q[1]]
    }
    u
}
#[test]
fn a_camera_is_solved_from_its_footage() {
    let dir = scratch("three-solve-files");
    let path = dir.join("world.mp4");
    let Ok(mut child) = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "gray", "-s", &format!("{VW}x{VH}"), "-r", "25", "-i", "-", "-c:v", "libx264", "-preset", "fast", "-crf", "12", "-pix_fmt", "yuv420p", "-threads", "4"])
        .arg(&path)
        .stdin(Stdio::piped())
        .spawn()
    else {
        pn_base::skips::missing("ffmpeg");
        return;
    };
    let mut pipe = child.stdin.take().unwrap();
    for i in 0..N {
        let (m, fov) = shot(i);
        let k = (fov.to_radians() * 0.5).tan() * 2.0;
        let mut rows = vec![0u8; VW * VH];
        std::thread::scope(|s| {
            for (y0, part) in rows.chunks_mut(VW * 45).enumerate() {
                s.spawn(move || {
                    for (j, o) in part.iter_mut().enumerate() {
                        let mut v = 0.0;
                        for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                            let (x, y) = ((j % VW) as f64 + dx, (y0 * 45 + j / VW) as f64 + dy);
                            let u = straight([(x - VW as f64 * 0.5) / VH as f64, (y - VH as f64 * 0.5) / VH as f64]);
                            let d = [u[0] * k, u[1] * k, 1.0];
                            v += seen(m.col(3), m.dir(d))
                        }
                        *o = (v * 0.25 * 255.0).clamp(0.0, 255.0).round() as u8
                    }
                });
            }
        });
        pipe.write_all(&rows).unwrap()
    }
    drop(pipe);
    assert!(child.wait().unwrap().success());
    let k = empty("three-solve");
    k.ok("media_import", json!({"paths": [path]}));
    let media = format!("media:{}", k.p().media.keys().next().unwrap());
    k.ok("timeline", json!({"op": "from_media", "name": "T", "media": [media]}));
    let clip = k.p().active().unwrap().video[0].clips[0].id;
    let c = k.ok("comp", json!({"op": "create", "clips": [format!("clip:{clip}")]}));
    let comp = c["comp"].as_str().unwrap().to_string();
    let id: u64 = comp[5..].parse().unwrap();
    let t = std::time::Instant::now();
    let o = k.ok("motion_track", json!({"op": "camera", "target": comp}));
    eprintln!("solved in {:.1} s: {o}", t.elapsed().as_secs_f64());
    assert!(o["error_px"].as_f64().unwrap() <= 0.5 && o["frames"] == N && o["frames_missing"] == 0 && o["ground"] == true && o["only_turns"] == false, "{o}");
    assert!((o["fov"].as_f64().unwrap() - 60.0).abs() < 1.5 && (o["k1"].as_f64().unwrap() - BENT).abs() < 0.01, "{o}");
    // the way is that of the camera, but for where, how large and how turned space is: lengths of steps are to each other as they are
    let p = k.p();
    let s = p.active().unwrap().clone();
    let cam = node(&o["camera"]);
    let user = s.video[0].clips[0].clone();
    let at = |i: usize| pn_render::three::camera(&p, &s, &user, id, cam, s.rate.from_frame(i as i64)).unwrap();
    let (a, b): (Vec<V>, Vec<V>) = (0..N).map(|i| (at(i).place.col(3), shot(i).0.col(3))).unzip();
    let whole = |v: &[V]| len(sub(v[N - 1], v[0]));
    let scale = whole(&a) / whole(&b);
    let mut worst = 0.0f64;
    for i in (0..N).step_by(5) {
        for j in (0..N).step_by(7) {
            worst = worst.max((len(sub(a[i], a[j])) / scale - len(sub(b[i], b[j]))).abs())
        }
    }
    assert!(worst < 0.03 * whole(&b), "{worst}");
    // what it looks at turns as it turned
    for i in (0..N).step_by(9) {
        let turn = |m: &M34, n: &M34| dot(m.col(2), n.col(2)).clamp(-1.0, 1.0).acos().to_degrees();
        let (x, y) = (turn(&at(0).place, &at(i).place), turn(&shot(0).0, &shot(i).0));
        assert!((x - y).abs() < 0.15, "{i}: {x} {y}")
    }
    // the ground is level: the floor's normal is up, and the camera stands 1.6 above it
    let up = at(0).place.col(1);
    let want = shot(0).0.col(1);
    assert!((up[1] - want[1]).abs() < 0.01, "{up:?} {want:?}");
    let high = -a[0][1] / scale;
    assert!((high - (1.6 - b[0][1])).abs() < 0.08, "{high}");
    // things that stand in space stay on what they stand on: a place of the floor is seen where it is, in every frame
    let place_of = |q: V| -> V {
        // from metres to space: by the first camera
        let (m, n) = (shot(0).0.inverse().unwrap(), at(0).place);
        n.point(mul(m.point(q), scale))
    };
    let mut off = 0.0f64;
    for q in [[0.5, 1.6, 6.0], [-1.0, 1.6, 8.0], [1.0, 0.0, 5.0], [-3.0, -1.0, 11.0]] {
        for i in (0..N).step_by(6) {
            let (m, fov) = shot(i);
            let real = math::Camera { place: m, fov, ..Default::default() };
            let (Some(x), Some(y)) = (real.pixel(q, [1920.0, 1080.0]), at(i).pixel(place_of(q), [1920.0, 1080.0])) else { continue };
            if x[0] > 0.0 && x[0] < 1920.0 && x[1] > 0.0 && x[1] < 1080.0 {
                off = off.max((x[0] - y[0]).hypot(x[1] - y[1]))
            }
        }
    }
    eprintln!("things are off by at most {off:.2} px of 1080 lines");
    assert!(off < 4.0, "{off}");
    // it is set up to be looked at: the scene over the footage; one step back
    let g = p.comp(id).unwrap();
    assert!(g.output == node(&o["over"]) && g.nodes.iter().any(|n| n.kind == "3d.points"));
    // what is drawn is bent as the footage is: marks lie where the places of the footage are
    let pts = node(&o["points"]);
    let cloud = pn_model::comp_space::points_of(g.find(pts).unwrap().params.text("points"));
    k.ok("param_set", json!({"target": o["points"], "values": {"dots": 12, "color": "#ff00ff"}}));
    let img = frame(&k, json!({"at": 1.0}));
    let size = [img.w as f64, img.h as f64];
    let c = at(25);
    let (mut all, mut hit) = (0, 0);
    for q in &cloud {
        let Some((u, z)) = c.seen(q.map(f64::from)) else { continue };
        let b = bent(u);
        let x = [size[0] * 0.5 + b[0] * size[1], size[1] * 0.5 + b[1] * size[1]];
        // (those beside the middle: there lines are bent)
        if z < 10.0 || u[0].hypot(u[1]) < 0.4 || x[0] < 1.0 || x[1] < 1.0 || x[0] > size[0] - 2.0 || x[1] > size[1] - 2.0 {
            continue;
        }
        all += 1;
        let v = img.px[x[1] as usize * img.w as usize + x[0] as usize];
        hit += (v[0] - v[1] > 0.3 && v[2] - v[1] > 0.3) as usize
    }
    assert!(all > 40 && hit * 100 >= all * 95, "{hit} of {all}");
    k.ok("history", json!({"op": "undo"}));
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().comp(id).unwrap().nodes.len(), 1);
    // a camera that is there gets the keys
    let o = k.ok("comp", json!({"op": "add", "comp": id, "kind": "3d.camera"}));
    let o2 = k.ok("motion_track", json!({"op": "camera", "target": o["node"], "from": 0, "to": 1.5, "fov": 60, "lens": false}));
    assert!(o2["camera"] == o["node"] && o2["fov"] == 60.0 && o2["k1"] == 0.0 && o2["frames"].as_u64().unwrap() >= 36, "{o2}");
    assert_eq!(k.p().comp(id).unwrap().nodes.len(), 2);
    // what is left out is not followed
    assert!(k.no("motion_track", json!({"op": "camera", "target": o["node"], "leave_out": [[0.5, 0.5, 9.0]]})).contains("too few"));
    // and the other ways round are refused
    assert!(k.no("motion_track", json!({"op": "camera", "target": format!("comp:{id}/{}", k.p().comp(id).unwrap().nodes[0].id)})).contains("no camera"));
    assert!(k.no("motion_track", json!({"op": "camera", "target": "clip:1"})).contains("composition"));
    assert!(k.no("motion_track", json!({"op": "camera", "target": o["node"], "from": 0, "to": 0.1})).contains("too few"))
}
