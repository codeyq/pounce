//! Files of things in space: what is in them, and that damaged ones are errors.
use pn_three::math::*;
use pn_three::read::{self, *};
use std::path::Path;

/// Whatever lies in a folder, in a few words (a look at files of others; `POUNCE_3D=folder`).
#[test]
#[ignore]
fn look() {
    let Ok(dir) = std::env::var("POUNCE_3D") else { return };
    let mut list: Vec<_> = std::fs::read_dir(dir).unwrap().filter_map(|e| Some(e.ok()?.path())).filter(|p| read::reads(p)).collect();
    list.sort();
    for p in list {
        let t = std::time::Instant::now();
        match read::load(&p) {
            Ok(a) => {
                let b = a.bounds(0.0);
                let tris: usize = a.meshes.iter().map(|m| m.corners.len() / 3).sum();
                println!("{}: {:.0} ms, {} parts, {} meshes, {tris} triangles, {} surfaces, {} pictures, {} skins, {:.2} s, bounds {:?}", p.file_name().unwrap().to_string_lossy(), t.elapsed().as_secs_f64() * 1e3, a.parts.len(), a.meshes.len(), a.surfaces.len(), a.pictures.len(), a.skins.len(), a.length, b.map(|b| b.map(|v| v.map(|x| (x * 1000.0).round() / 1000.0))));
                for (i, q) in a.parts.iter().enumerate().take(12) {
                    println!("   {i} '{}' under {:?}: {} bodies, camera {:?}, light {:?} at {:?}", q.name, q.parent, q.bodies.len(), q.camera.as_ref().map(|c| c.fov), q.light.as_ref().map(|l| l.kind), a.places(0.0)[i].col(3).map(|v| (v * 1000.0).round() / 1000.0))
                }
                let places = a.places(a.length * 0.5);
                let n: usize = a.parts.iter().enumerate().flat_map(|(i, p)| p.bodies.iter().map(move |b| (i, b))).map(|(i, b)| a.soup(b, i, a.length * 0.5, &places, 0.01).tris.len()).sum();
                println!("   drawn at half of it: {n} triangles; {:?}", a.notes)
            }
            Err(e) => println!("{}: {e:#}", p.display()),
        }
    }
}

const FILES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files");
fn bytes(name: &str) -> Vec<u8> {
    std::fs::read(Path::new(FILES).join(name)).unwrap()
}
fn near(a: V, b: V, e: f64) {
    assert!((0..3).all(|i| (a[i] - b[i]).abs() < e), "{a:?} {b:?}")
}
fn part<'a>(a: &'a Asset, name: &str) -> (usize, &'a Part) {
    a.parts.iter().enumerate().find(|p| p.1.name == name).unwrap_or_else(|| panic!("no part '{name}': {:?}", a.parts.iter().map(|p| &p.name).collect::<Vec<_>>()))
}
fn tris(a: &Asset, i: usize, t: f64) -> Vec<pn_three::mesh::Tri> {
    let places = a.places(t);
    a.parts[i].bodies.iter().flat_map(|b| a.soup(b, i, t, &places, 0.1).tris).collect()
}
const OBJ: &str = "# a square and a triangle\nmtllib none.mtl\no Square\nv 0 0 0 1 0 0\nv 2 0 0 0 1 0\nv 2 2 0 0 0 1\nv 0 2 0 1 1 1\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvn 0 0 1\ns off\nf 1/1/1 2/2/1 \\\n 3/3/1 4/4/1\no Tri\nf -4 -3 -2\n";
#[test]
fn obj_is_read() {
    let a = read::parse(OBJ.as_bytes(), "obj", None).unwrap();
    assert_eq!((a.parts.len(), a.meshes.len()), (2, 2));
    let g = &a.meshes[0];
    assert_eq!((g.places.len(), g.corners.len()), (4, 6));
    // pictures lie the other way up, and their places are those of the file
    assert!(g.corners.iter().any(|c| c.place == 2 && c.uv == [1.0, 0.0] && c.normal == Some([0.0, 0.0, 1.0])));
    assert_eq!(g.corners[0].color, codes(255, 0, 0, 255));
    // y up becomes y down: what looked at us still does
    let m = a.turn;
    near(m.point([0.0, 1.0, 0.0]), [0.0, -1.0, 0.0], 1e-12);
    near(m.dir([0.0, 0.0, 1.0]), [0.0, 0.0, -1.0], 1e-12);
    assert!(a.notes.iter().any(|n| n.contains("none.mtl")));
    // a hollow face: triangles that cover it and nothing beside it
    let l = "v 0 0 0\nv 4 0 0\nv 4 1 0\nv 1 1 0\nv 1 4 0\nv 0 4 0\nf 1 2 3 4 5 6\n";
    let a = read::parse(l.as_bytes(), "obj", None).unwrap();
    let t = tris(&a, 0, 0.0);
    let area: f64 = t.iter().map(|t| len(cross(sub(t.p1.map(f64::from), t.p0.map(f64::from)), sub(t.p2.map(f64::from), t.p0.map(f64::from)))) / 2.0).sum();
    assert!((area - 7.0).abs() < 1e-6, "{area}");
    // places alone are a cloud of points
    let a = read::parse(b"v 1 2 3 0.5 0.5 0.5\nv 4 5 6\n", "obj", None).unwrap();
    assert!(a.meshes[0].dots && a.meshes[0].places.len() == 2);
    for bad in ["f 1 2 3\n", "v 1 2\n", "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 9\n", ""] {
        assert!(read::parse(bad.as_bytes(), "obj", None).is_err(), "{bad}")
    }
}
#[test]
fn materials_of_obj_and_files_beside_it() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/three-obj");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.mtl"), "newmtl red\nKd 1 0 0\nd 0.5\nNs 98\nPm 0.25\nmap_Kd -clamp on skin.png\nmap_Bump -bm 0.3 ../../../Cargo.toml\nnewmtl plain\nKd 0 1 0\n").unwrap();
    std::fs::write(dir.join("skin.png"), b"x").unwrap();
    std::fs::write(dir.join("a.obj"), "mtllib a.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl plain\nf 1 2 3\nusemtl red\nf 1 3 2\n").unwrap();
    let a = read::load(&dir.join("a.obj")).unwrap();
    let red = a.surfaces.iter().find(|s| s.name == "red").unwrap();
    assert!(red.color == [1.0, 0.0, 0.0, 0.5] && red.metal == 0.25 && (red.rough - (2.0f64 / 100.0).powf(0.25)).abs() < 1e-9, "{red:?}");
    assert!(matches!(&red.pictures[COLOR], Some(t) if t.wrap == [2, 2]) && red.pictures[HEIGHT].is_none(), "a picture is never looked for outside of the folder");
    let m = &a.meshes[0].mats;
    assert_eq!([a.surfaces[m[0] as usize].name.as_str(), a.surfaces[m[1] as usize].name.as_str()], ["plain", "red"]);
    // a link out of the folder is none either
    let _ = std::fs::remove_file(dir.join("link.png"));
    std::os::unix::fs::symlink("/etc/hosts", dir.join("link.png")).unwrap();
    assert!(beside(Some(&dir), "link.png").is_none() && beside(Some(&dir), "/etc/hosts").is_none() && beside(Some(&dir), "../x").is_none());
    assert!(beside(Some(&dir), "C:\\somewhere\\skin.png").is_some(), "the same name beside it stands for a path of another machine")
}
fn ply(big: bool) -> Vec<u8> {
    let mut b = format!("ply\nformat {} 1.0\ncomment x\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n", if big { "binary_big_endian" } else { "binary_little_endian" }).into_bytes();
    for (i, p) in [[0f32, 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]].iter().enumerate() {
        p.iter().for_each(|v| b.extend(if big { v.to_be_bytes() } else { v.to_le_bytes() }));
        b.extend([i as u8 * 60, 10, 20])
    }
    b.push(4);
    (0..4i32).for_each(|v| b.extend(if big { v.to_be_bytes() } else { v.to_le_bytes() }));
    b
}
#[test]
fn ply_is_read() {
    for b in [ply(false), ply(true)] {
        let a = read::parse(&b, "ply", None).unwrap();
        assert!(a.meshes[0].corners.len() == 6 && !a.meshes[0].dots && a.meshes[0].places[2] == [1.0, 1.0, 0.0] && a.meshes[0].colors[2] == codes(120, 10, 20, 255))
    }
    let a = read::parse(b"ply\nformat ascii 1.0\nelement vertex 3\nproperty double x\nproperty double y\nproperty double z\nproperty float radius\nend_header\n0 0 0 0.5\n1 2 3 1\n4 5 6 2\n", "ply", None).unwrap();
    assert!(a.meshes[0].dots && a.meshes[0].widths == [1.0, 2.0, 4.0]);
    let t = tris(&a, 0, 0.0);
    assert!(t.len() == 3 && t[1].p0 == [1.0, 2.0, 3.0] && t[2].p1[0] == 2.0)
}
/// A box that goes round over two seconds, a camera, a light, a skin: as JSON with its numbers in it.
fn gltf() -> String {
    let mut b: Vec<u8> = vec![];
    let f = |b: &mut Vec<u8>, v: &[f32]| v.iter().for_each(|x| b.extend(x.to_le_bytes()));
    f(&mut b, &[0., 0., 0., 1., 0., 0., 0., 1., 0.]); // 0: places
    f(&mut b, &[0., 0., 1., 0., 0., 1., 0., 0., 1.]); // 36: normals
    f(&mut b, &[0., 0., 1., 0., 0., 1.]); // 72: uv
    b.extend([0u8, 0, 1, 0, 2, 0, 0, 0]); // 96: indices and two of nothing
    f(&mut b, &[0., 1., 2.]); // 104: moments
    f(&mut b, &[0., 0., 0., 10., 0., 0., 10., 10., 0.]); // 116: places of the part
    let s = std::f32::consts::FRAC_1_SQRT_2;
    f(&mut b, &[0., 0., 0., 1., 0., 0., s, s, 0., 0., 1., 0.]); // 152: turns
    f(&mut b, &[0., 0., 0., 0., 0., 0., 0., 0., 0.]); // 200
    let uri = "data:application/octet-stream;base64,".to_string() + &to64(&b);
    serde_json::json!({
        "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0, 2, 3]}],
        "extensions": {"KHR_lights_punctual": {"lights": [{"type": "spot", "color": [1.0, 0.5, 0.25], "intensity": 2.0, "spot": {"outerConeAngle": 0.5, "innerConeAngle": 0.25}}]}},
        "nodes": [
            {"name": "Root", "translation": [1, 2, 3], "children": [1], "scale": [2, 2, 2]},
            {"name": "Thing", "mesh": 0},
            {"name": "Eye", "camera": 0, "translation": [0, 0, 5]},
            {"name": "Lamp", "extensions": {"KHR_lights_punctual": {"light": 0}}},
            {"name": "Elsewhere", "mesh": 0},
        ],
        "cameras": [{"type": "perspective", "perspective": {"yfov": 0.8, "znear": 0.1}}],
        "materials": [{"name": "Red", "pbrMetallicRoughness": {"baseColorFactor": [1, 0, 0, 0.5], "metallicFactor": 0.25, "roughnessFactor": 0.75}, "alphaMode": "BLEND", "emissiveFactor": [0, 0, 1]}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2}, "indices": 3, "material": 0}]}],
        "animations": [{"channels": [{"sampler": 0, "target": {"node": 1, "path": "translation"}}, {"sampler": 1, "target": {"node": 1, "path": "rotation"}}], "samplers": [{"input": 4, "output": 5}, {"input": 4, "output": 6, "interpolation": "LINEAR"}]}],
        "buffers": [{"byteLength": b.len(), "uri": uri}],
        "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": 36}, {"buffer": 0, "byteOffset": 36, "byteLength": 36}, {"buffer": 0, "byteOffset": 72, "byteLength": 24}, {"buffer": 0, "byteOffset": 96, "byteLength": 6}, {"buffer": 0, "byteOffset": 104, "byteLength": 12}, {"buffer": 0, "byteOffset": 116, "byteLength": 36}, {"buffer": 0, "byteOffset": 152, "byteLength": 48}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}, {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"}, {"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC2"},
            {"bufferView": 3, "componentType": 5123, "count": 3, "type": "SCALAR"}, {"bufferView": 4, "componentType": 5126, "count": 3, "type": "SCALAR"}, {"bufferView": 5, "componentType": 5126, "count": 3, "type": "VEC3"}, {"bufferView": 6, "componentType": 5126, "count": 3, "type": "VEC4"},
        ],
    })
    .to_string()
}
fn to64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3)
        .map(|c| {
            let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            (0..4).map(|k| if k > c.len() { '=' } else { T[(v >> (18 - 6 * k) & 63) as usize] as char }).collect::<String>()
        })
        .collect()
}
#[test]
fn gltf_is_read() {
    let a = read::parse(gltf().as_bytes(), "gltf", None).unwrap();
    let (i, p) = part(&a, "Thing");
    assert_eq!(p.parent, Some(0));
    assert!(a.shown()[i] && !a.shown()[part(&a, "Elsewhere").0], "only what the scene has");
    // half of a second: five to the right, an eighth of a turn; under a part that is twice as large
    let m = a.places(0.5)[i];
    near(m.col(3), [11.0, 2.0, 3.0], 1e-6);
    near(m.dir([1.0, 0.0, 0.0]), [2.0 * 0.5f64.sqrt(), 2.0 * 0.5f64.sqrt(), 0.0], 1e-5);
    near(a.places(1.5)[i].col(3), [21.0, 12.0, 3.0], 1e-6);
    near(a.places(99.0)[i].col(3), [21.0, 22.0, 3.0], 1e-6);
    assert_eq!(tris(&a, i, 0.0).len(), 1);
    let (_, eye) = part(&a, "Eye");
    assert!((eye.camera.as_ref().unwrap().fov - 0.8f64.to_degrees()).abs() < 1e-4);
    let lamp = part(&a, "Lamp").1.light.clone().unwrap();
    assert!(lamp.kind == LampKind::Spot && lamp.color == [2.0, 1.0, 0.5] && (lamp.cone - 1f64.to_degrees()).abs() < 1e-4 && (lamp.soft - 0.5).abs() < 1e-6);
    let s = &a.surfaces[0];
    assert!(s.color == [1.0, 0.0, 0.0, 0.5] && s.metal == 0.25 && s.rough == 0.75 && s.glow == [0.0, 0.0, 1.0] && s.cut.is_none());
    // what lies elsewhere, or is packed in another way, is refused
    for (from, to) in [("data:application/octet-stream;base64,", "https://x.y/"), ("\"componentType\":5123", "\"componentType\":5199"), ("\"count\":3,\"type\":\"SCALAR\"", "\"count\":3000000000,\"type\":\"SCALAR\""), ("\"byteLength\":6}", "\"byteLength\":4}")] {
        let t = gltf();
        assert!(t.contains(from), "{from}");
        assert!(read::parse(t.replacen(from, to, 1).as_bytes(), "gltf", None).is_err(), "{to}")
    }
    // a circle of parts ends
    let t = gltf().replace("{\"name\":\"Thing\",\"mesh\":0}", "{\"name\":\"Thing\",\"mesh\":0,\"children\":[0]}");
    let a = read::parse(t.as_bytes(), "gltf", None).unwrap();
    assert!(a.places(0.0).iter().all(M34::finite));
    a.shown();
}
/// A tube of two bones: what hangs on the one goes with it, what hangs on both lies between.
#[test]
fn bones_move_what_hangs_on_them() {
    let a = Asset {
        parts: vec![
            Part { name: "mesh".into(), steps: vec![Step::Move([50.0, 0.0, 0.0])], bodies: vec![Body { blends: vec![], mesh: 0, mats: vec![Some(0)], skin: Some(0) }], ..Default::default() },
            Part { name: "a".into(), ..Default::default() },
            Part { name: "b".into(), parent: Some(1), steps: vec![Step::Move([0.0, 1.0, 0.0]), Step::Turns(Track::new(vec![0.0, 1.0], vec![0., 0., 0., 0., 0., 90.], 3, How::Linear).unwrap(), [0, 1, 2])], ..Default::default() },
        ],
        meshes: vec![Geometry {
            places: vec![[0., 0., 0.], [0., 1.5, 0.], [0., 2., 0.]],
            corners: (0..3).map(|i| Corner::new(i, None, [0.0; 2], u32::MAX)).collect(),
            mats: vec![0],
            weights: vec![[(0, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)], [(0, 0.5), (1, 0.5), (0, 0.0), (0, 0.0)], [(1, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]],
            ..Default::default()
        }],
        skins: vec![Skin { bones: vec![(1, M34::ID), (2, M34::moved([0.0, -1.0, 0.0]))], bind: None, rest: None }],
        ..Default::default()
    };
    let places = a.places(1.0);
    let s = a.soup(&a.parts[0].bodies[0], 0, 1.0, &places, 0.1);
    let p: Vec<V> = [s.tris[0].p0, s.tris[0].p1, s.tris[0].p2].map(|v| v.map(f64::from)).to_vec();
    // a quarter turn about z in a world with y up: up becomes left
    for want in [[0., 0., 0.], [-0.25, 1.25, 0.], [-1., 1., 0.]] {
        assert!(p.iter().any(|q| len(sub(*q, want)) < 1e-6), "{want:?} in {p:?}")
    }
}
#[test]
fn usd_is_the_same_in_all_of_its_forms() {
    let all: Vec<Asset> = ["usda", "usdc", "usdz"].iter().map(|e| read::parse(&bytes(&format!("more.{e}")), e, None).unwrap_or_else(|x| panic!("{e}: {x:#}"))).collect();
    for a in &all {
        let (quad, p) = part(a, "Quad");
        assert_eq!(p.parent, Some(part(a, "World").0));
        // twice as large, turned by a quarter about z, moved, in a world whose z is up
        let w = a.places(0.0)[quad];
        near(w.point([1.0, 0.0, 0.0]), [1.0, 4.0, 3.0], 1e-6);
        near(a.turn.point([0.0, 0.0, 1.0]), [0.0, -1.0, 0.0], 1e-12);
        near(a.turn.point([0.0, 1.0, 0.0]), [0.0, 0.0, 1.0], 1e-12);
        let g = &a.meshes[p.bodies[0].mesh];
        assert_eq!((g.places.len(), g.corners.len(), g.moved.len()), (6, 12, 2));
        // the second face has a material of its own
        let names: Vec<&str> = g.mats.iter().map(|m| a.surfaces[p.bodies[0].mats[*m as usize].unwrap()].name.as_str()).collect();
        assert_eq!(names, ["Red", "Red", "Blue", "Blue"]);
        let red = a.surfaces.iter().find(|s| s.name == "Red").unwrap();
        assert!(red.color == [1.0, 0.0, 0.0, 1.0] && red.metal == 1.0 && red.rough == 0.25);
        assert!(a.surfaces.iter().any(|s| s.name == "Blue" && s.color == [0.0, 0.0, 1.0, 0.5]));
        assert!(g.corners.iter().any(|c| c.place == 2 && c.uv == [1.0, 0.0]), "v goes down");
        // between two moments places lie between
        let t = tris(a, quad, 0.5);
        assert!(t.iter().any(|t| [t.p0, t.p1, t.p2].contains(&[1.0, 0.5, 2.0])), "{t:?}");
        // a ball goes once round in two seconds
        let (ball, b) = part(a, "Ball");
        near(sub(a.places(0.5)[ball].point([1.0, 0.0, 0.0]), a.places(0.5)[ball].point([0.0; 3])), [-2.0, 0.0, 0.0], 1e-5);
        assert_eq!(a.meshes[b.bodies[0].mesh].corners[0].color, codes(0, 255, 0, 255));
        let (d, p) = part(a, "Dust");
        let g = &a.meshes[p.bodies[0].mesh];
        assert!(g.dots && g.widths.len() == 3 && (g.widths[2] - 0.3).abs() < 1e-6 && g.colors[2] == codes(0, 0, 255, 255));
        assert_eq!(tris(a, d, 0.0).len(), 3);
        let (e, p) = part(a, "Eye");
        let lens = p.camera.as_ref().unwrap();
        assert!((lens.fov_at(0.0) - fov_of(35.0, 11.787188)).abs() < 1e-5 && (lens.fov_at(2.0) - fov_of(70.0, 11.787188)).abs() < 1e-5 && lens.fov_at(1.0) < lens.fov_at(0.0));
        assert!(lens.focus == 4.0 && (lens.lens - 3.5 / 2.0).abs() < 1e-6);
        // it looks along y (orient is written with its real part first)
        near(unit(a.places(0.0)[e].dir([0.0, 0.0, -1.0])), [-1.0, 0.0, 0.0], 1e-5);
        let sun = part(a, "Sun").1.light.clone().unwrap();
        // (radiance times the disc of its angle, 0.53° where none is written: UsdLuxLightAPI, UsdLuxDistantLight)
        let disc = std::f64::consts::PI * (0.53f64.to_radians() * 0.5).sin().powi(2);
        assert!(sun.kind == LampKind::Sun && sun.color.iter().zip([2.0, 1.0, 0.5]).all(|(a, b)| (a - b * disc).abs() < 1e-12), "{sun:?}");
        assert!((a.length - 2.0).abs() < 1e-9, "{}", a.length)
    }
    // what the system wrote
    let a = read::parse(&bytes("box.usdc"), "usdc", None).unwrap();
    near(a.places(0.0)[part(&a, "Box").0].col(3), [1.0, 2.0, 3.0], 1e-6);
    near(a.places(0.5)[part(&a, "Box").0].col(3), [2.5, 2.0, 3.0], 1e-6);
    let b = a.bounds(0.0).unwrap();
    near(b[0], [0.0, -4.0, -6.0], 1e-6);
    near(b[1], [2.0, 0.0, 0.0], 1e-6)
}
const FBX: &str = include_str!("files/cube.fbx.txt");
#[test]
fn fbx_is_read_as_text_and_binary() {
    let t = read::parse(FBX.as_bytes(), "fbx", None).unwrap();
    for (what, a) in [("text", t), ("binary 7.4", read::parse(&binary_fbx(FBX, 7400), "fbx", None).unwrap()), ("binary 7.5", read::parse(&binary_fbx(FBX, 7500), "fbx", None).unwrap())] {
        let (i, p) = part(&a, "Cube");
        let g = &a.meshes[p.bodies[0].mesh];
        assert_eq!((g.places.len(), g.corners.len()), (4, 6), "{what}");
        assert_eq!(a.surfaces[p.bodies[0].mats[0].unwrap()].name, "Red", "{what}");
        let s = &a.surfaces[p.bodies[0].mats[0].unwrap()];
        assert!(s.color == [0.8, 0.0, 0.0, 1.0] && (s.rough - (2.0f64 / 27.0).powf(0.25)).abs() < 1e-9, "{what}: {s:?}");
        // a quarter turn about z about the pivot, after being moved: a place at the pivot stays
        let m = a.places(0.0)[i];
        near(m.point([1.0, 0.0, 0.0]), [11.0, 0.0, 0.0], 1e-6);
        near(m.point([2.0, 0.0, 0.0]), [11.0, 1.0, 0.0], 1e-6);
        // it moves over one second: a straight curve along x, a step along y
        near(a.places(0.5)[i].point([1.0, 0.0, 0.0]), [16.0, 0.0, 0.0], 1e-5);
        near(a.places(0.999)[i].point([1.0, 0.0, 0.0]), [20.99, 0.0, 0.0], 1e-2);
        near(a.places(1.0)[i].point([1.0, 0.0, 0.0]), [21.0, 5.0, 0.0], 1e-5);
        assert!((a.length - 1.0).abs() < 1e-6, "{what}: {}", a.length);
        // cameras look along their x
        let (c, _) = a.parts.iter().enumerate().find(|p| p.1.camera.is_some()).unwrap();
        near(a.places(0.0)[c].dir([0.0, 0.0, -1.0]), [1.0, 0.0, 0.0], 1e-6);
        near(a.places(0.0)[c].dir([0.0, 1.0, 0.0]), [0.0, 1.0, 0.0], 1e-6);
        assert!((a.parts[c].camera.as_ref().unwrap().fov - fov_of(50.0, 25.4)).abs() < 1e-6);
        let (l, _) = a.parts.iter().enumerate().find(|p| p.1.light.is_some()).unwrap();
        near(a.places(0.0)[l].dir([0.0, 0.0, -1.0]), [0.0, -1.0, 0.0], 1e-6);
        assert_eq!(a.parts[l].light.as_ref().unwrap().kind, LampKind::Spot);
        assert!((a.metres - 0.01).abs() < 1e-12)
    }
    assert!(format!("{:#}", read::parse(b"; FBX 6.1.0 project file\nFBXHeaderExtension: {\n FBXVersion: 6100\n}\nObjects: {\n}\n", "fbx", None).unwrap_err()).contains("6.1"))
}
/// The records of a text as binary ones; every second list is packed (stored blocks of deflate).
fn binary_fbx(text: &str, version: u32) -> Vec<u8> {
    #[derive(Default, Debug)]
    struct N {
        name: String,
        vals: Vec<String>,
        kids: Vec<N>,
    }
    fn parse<'a>(it: &mut std::iter::Peekable<impl Iterator<Item = &'a str>>) -> Vec<N> {
        let mut out = vec![];
        while let Some(l) = it.next() {
            let l = l.trim();
            if l.is_empty() || l.starts_with(';') {
                continue;
            }
            if l == "}" {
                break;
            }
            let (name, rest) = l.split_once(':').unwrap();
            let open = rest.trim_end().ends_with('{');
            let rest = rest.trim().trim_end_matches('{').trim();
            let mut vals = vec![];
            let mut cur = String::new();
            let mut q = false;
            for c in rest.chars() {
                match c {
                    '"' => {
                        q = !q;
                        cur.push(c)
                    }
                    ',' if !q => vals.push(std::mem::take(&mut cur).trim().to_string()),
                    c => cur.push(c),
                }
            }
            if !cur.trim().is_empty() {
                vals.push(cur.trim().to_string())
            }
            let kids = if open { parse(it) } else { vec![] };
            out.push(N { name: name.trim().into(), vals, kids })
        }
        out
    }
    fn adler(b: &[u8]) -> u32 {
        let (mut a, mut c) = (1u32, 0u32);
        b.iter().for_each(|x| {
            a = (a + *x as u32) % 65521;
            c = (c + a) % 65521
        });
        c << 16 | a
    }
    fn list(vals: &[String], out: &mut Vec<u8>, pack: bool) {
        let ints = vals.iter().all(|v| v.parse::<i64>().is_ok());
        let long = ints && vals.iter().any(|v| v.parse::<i64>().unwrap().abs() > i32::MAX as i64);
        let mut b = vec![];
        for v in vals {
            match (ints, long) {
                (true, true) => b.extend(v.parse::<i64>().unwrap().to_le_bytes()),
                (true, false) => b.extend(v.parse::<i32>().unwrap().to_le_bytes()),
                _ => b.extend(v.parse::<f64>().unwrap().to_le_bytes()),
            }
        }
        out.push(if long { b'l' } else if ints { b'i' } else { b'd' });
        out.extend((vals.len() as u32).to_le_bytes());
        if pack {
            let mut z = vec![0x78, 1, 1];
            z.extend((b.len() as u16).to_le_bytes());
            z.extend((!(b.len() as u16)).to_le_bytes());
            z.extend(&b);
            z.extend(adler(&b).to_be_bytes());
            out.extend(1u32.to_le_bytes());
            out.extend((z.len() as u32).to_le_bytes());
            out.extend(z)
        } else {
            out.extend(0u32.to_le_bytes());
            out.extend((b.len() as u32).to_le_bytes());
            out.extend(b)
        }
    }
    fn write(n: &N, out: &mut Vec<u8>, wide: bool, count: &mut usize) {
        let head = out.len();
        let w = if wide { 8 } else { 4 };
        out.extend(vec![0; w * 3]);
        out.push(n.name.len() as u8);
        out.extend(n.name.as_bytes());
        let from = out.len();
        let mut many = 0u64;
        // lists of text files lie in a part of their own
        let a = n.kids.iter().find(|k| k.name == "a");
        if let Some(a) = a {
            *count += 1;
            list(&a.vals, out, *count % 2 == 0);
            many = 1
        } else {
            for v in &n.vals {
                many += 1;
                if let Some(s) = v.strip_prefix('"') {
                    let s = s.trim_end_matches('"');
                    let s = match s.split_once("::") {
                        Some((class, name)) => format!("{name}\0\x01{class}"),
                        None => s.to_string(),
                    };
                    out.push(b'S');
                    out.extend((s.len() as u32).to_le_bytes());
                    out.extend(s.as_bytes())
                } else if let Ok(i) = v.parse::<i64>() {
                    out.push(b'L');
                    out.extend(i.to_le_bytes())
                } else {
                    out.push(b'D');
                    out.extend(v.parse::<f64>().unwrap().to_le_bytes())
                }
            }
        }
        let len = out.len() - from;
        if !n.kids.is_empty() && a.is_none() {
            n.kids.iter().for_each(|k| write(k, out, wide, count));
            out.extend(vec![0; w * 3 + 1])
        }
        let end = out.len();
        let put = |out: &mut Vec<u8>, i: usize, v: u64| out[head + i * w..head + i * w + w].copy_from_slice(&v.to_le_bytes()[..w]);
        put(out, 0, end as u64);
        put(out, 1, many);
        put(out, 2, len as u64)
    }
    let tree = parse(&mut text.lines().peekable());
    let mut out = b"Kaydara FBX Binary  \0\x1a\0".to_vec();
    out.extend(version.to_le_bytes());
    let mut count = 0;
    tree.iter().for_each(|n| write(n, &mut out, version >= 7500, &mut count));
    out.extend([0; 25]);
    out
}
/// An Ogawa archive as the library lays it out: a transform that moves over time, a mesh under it whose places move, a camera.
fn alembic() -> Vec<u8> {
    const DATA: u64 = 1 << 63;
    fn data(b: &mut Vec<u8>, d: &[u8]) -> u64 {
        if d.is_empty() {
            return DATA;
        }
        let at = b.len() as u64;
        b.extend((d.len() as u64).to_le_bytes());
        b.extend(d);
        at | DATA
    }
    fn group(b: &mut Vec<u8>, kids: &[u64]) -> u64 {
        if kids.is_empty() {
            return 0;
        }
        let at = b.len() as u64;
        b.extend((kids.len() as u64).to_le_bytes());
        kids.iter().for_each(|k| b.extend(k.to_le_bytes()));
        at
    }
    struct P(&'static str, u8, u8, usize, usize, Vec<Vec<u8>>, &'static str); // name, kind, pod, extent, time sampling, samples, meta
    fn keyed(d: &[u8]) -> Vec<u8> {
        [vec![7u8; 16], d.to_vec()].concat()
    }
    // a compound of properties: groups, then headers
    fn compound(b: &mut Vec<u8>, props: &[P], inner: &[(&str, u64)]) -> u64 {
        let mut kids = vec![];
        let mut heads: Vec<u8> = vec![];
        for P(name, kind, pod, extent, ts, samples, meta) in props {
            let mut s = vec![];
            for d in samples {
                s.push(data(b, &keyed(d)));
                if *kind == 2 {
                    s.push(DATA)
                }
            }
            kids.push(group(b, &s));
            let constant = samples.len() == 1;
            let info = *kind as u32 | 1 << 2 | (*pod as u32) << 4 | if *ts > 0 { 0x100 } else { 0 } | 0x400 | if constant { 0x800 } else { 0 } | (*extent as u32) << 12 | 0xff << 20;
            heads.extend(info.to_le_bytes());
            heads.extend((samples.len() as u16).to_le_bytes());
            if *ts > 0 {
                heads.extend((*ts as u16).to_le_bytes())
            }
            heads.extend((name.len() as u16).to_le_bytes());
            heads.extend(name.as_bytes());
            heads.extend((meta.len() as u16).to_le_bytes());
            heads.extend(meta.as_bytes())
        }
        for (name, at) in inner {
            kids.push(*at);
            heads.extend((1u32 << 2 | 0xff << 20).to_le_bytes());
            heads.extend((name.len() as u16).to_le_bytes());
            heads.extend(name.as_bytes());
            heads.extend(0u16.to_le_bytes())
        }
        let h = data(b, &heads);
        kids.push(h);
        group(b, &kids)
    }
    // an object: what it says of itself, its children, their headers
    fn object(b: &mut Vec<u8>, props: u64, kids: &[(&str, &str, u64)]) -> u64 {
        let mut list = vec![props];
        let mut heads: Vec<u8> = vec![];
        for (name, meta, at) in kids {
            list.push(*at);
            heads.extend((name.len() as u32).to_le_bytes());
            heads.extend(name.as_bytes());
            heads.push(0xff);
            heads.extend((meta.len() as u32).to_le_bytes());
            heads.extend(meta.as_bytes())
        }
        heads.extend([0; 32]);
        let h = data(b, &heads);
        list.push(h);
        group(b, &list)
    }
    let f64s = |v: &[f64]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let f32s = |v: &[f32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let i32s = |v: &[i32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let mut b = b"Ogawa\xff\0\x01".to_vec();
    b.extend([0; 8]);
    let a: Vec<f32> = vec![0., 0., 0., 1., 0., 0., 1., 1., 0., 0., 1., 0.];
    let mut c = a.clone();
    c[2] = 2.0;
    let geom = compound(
        &mut b,
        &[
            P("P", 2, 10, 3, 1, vec![f32s(&a), f32s(&c)], "geoScope=vtx"),
            P(".faceIndices", 2, 6, 1, 0, vec![i32s(&[0, 3, 2, 1])], ""),
            P(".faceCounts", 2, 6, 1, 0, vec![i32s(&[4])], ""),
            P("uv", 2, 10, 2, 0, vec![f32s(&[0., 0., 0., 1., 1., 1., 1., 0.])], "geoScope=fvr"),
        ],
        &[],
    );
    let mesh_props = compound(&mut b, &[], &[(".geom", geom)]);
    let mesh = object(&mut b, mesh_props, &[]);
    // moved by (1, 2, 3) to (4, 2, 3), then turned about z by 90 degrees
    let xf = compound(
        &mut b,
        &[P(".inherits", 1, 0, 1, 0, vec![vec![1]], ""), P(".ops", 1, 1, 2, 0, vec![vec![1 << 4, 6 << 4]], ""), P(".vals", 1, 11, 4, 1, vec![f64s(&[1., 2., 3., 90.]), f64s(&[4., 2., 3., 90.])], "")],
        &[],
    );
    let xform_props = compound(&mut b, &[], &[(".xform", xf)]);
    let xform = object(&mut b, xform_props, &[("Shape", "schema=AbcGeom_PolyMesh_v1;schemaObjTitle=x", mesh)]);
    let core = compound(&mut b, &[P(".core", 1, 11, 16, 0, vec![f64s(&[35., 3.6, 0.2, 2.4, 0.1, 1., 0., 0., 0., 0., 4., 250., 0., 0.02, 0.1, 1000.])], "")], &[]);
    let cam_props = compound(&mut b, &[], &[(".geom", core)]);
    let cam = object(&mut b, cam_props, &[]);
    let none = compound(&mut b, &[], &[]);
    let root = object(&mut b, none, &[("Box", "schema=AbcGeom_Xform_v3", xform), ("Eye", "schema=AbcGeom_Camera_v1", cam)]);
    let v = data(&mut b, &1i32.to_le_bytes());
    let w = data(&mut b, &10700i32.to_le_bytes());
    let m = data(&mut b, b"_ai_Application=x");
    // two samplings: none, and every half second from a quarter
    let mut times: Vec<u8> = vec![];
    for (per, at) in [(1.0f64, 0.0f64), (0.5, 0.25)] {
        times.extend(2u32.to_le_bytes());
        times.extend(per.to_le_bytes());
        times.extend(1u32.to_le_bytes());
        times.extend(at.to_le_bytes())
    }
    let t = data(&mut b, &times);
    let top = group(&mut b, &[v, w, root, m, t, DATA]);
    b[8..16].copy_from_slice(&top.to_le_bytes());
    b
}
#[test]
fn alembic_is_read() {
    let a = read::parse(&alembic(), "abc", None).unwrap();
    let (i, p) = part(&a, "Shape");
    assert_eq!(p.parent, Some(part(&a, "Box").0));
    // at a quarter of a second it is where it begins, at three quarters where it ends
    near(a.places(0.25)[i].point([1.0, 0.0, 0.0]), [1.0, 3.0, 3.0], 1e-6);
    near(a.places(0.5)[i].point([0.0; 3]), [2.5, 2.0, 3.0], 1e-6);
    near(a.places(0.75)[i].point([0.0; 3]), [4.0, 2.0, 3.0], 1e-6);
    let g = &a.meshes[p.bodies[0].mesh];
    assert_eq!((g.places.len(), g.corners.len(), g.moved.len()), (4, 6, 2));
    assert!(tris(&a, i, 0.5).iter().any(|t| [t.p0, t.p1, t.p2].contains(&[0.0, 0.0, 1.0])), "{:?}", tris(&a, i, 0.5));
    // its faces turn the other way: the normal of one is along z
    let t = tris(&a, i, 0.25)[0];
    let n = cross(sub(t.p1.map(f64::from), t.p0.map(f64::from)), sub(t.p2.map(f64::from), t.p0.map(f64::from)));
    assert!(n[2] > 0.0, "{n:?}");
    assert!(g.corners.iter().any(|c| c.place == 1 && c.uv == [1.0, 1.0]), "{:?}", g.corners);
    let lens = part(&a, "Eye").1.camera.clone().unwrap();
    assert!((lens.fov - fov_of(35.0, 24.0)).abs() < 1e-9 && lens.focus == 250.0 && (lens.lens - 3.5 / 4.0).abs() < 1e-9 && (lens.shift[0] - 0.2 / 2.4).abs() < 1e-9);
    assert!((a.length - 0.75).abs() < 1e-9);
    // what the system wrote
    let a = read::parse(&bytes("box.abc"), "abc", None).unwrap();
    let b = a.bounds(0.0).unwrap();
    near(b[0], [0.0, -4.0, -6.0], 1e-6);
    near(b[1], [2.0, 0.0, 0.0], 1e-6);
    assert!(read::parse(b"\x89HDF\r\n\x1a\n", "abc", None).unwrap_err().to_string().contains("HDF5"))
}
/// A camera that is written is read as it was, in both formats.
#[test]
fn cameras_that_are_written_are_read() {
    use pn_three::Camera;
    use pn_three::read::write::{self, Shot};
    let shot = |i: usize| {
        let t = i as f64 / 24.0;
        let place = M34::moved([i as f64 * 10.0, -50.0, -1200.0 + i as f64]).mul(&M34::turned([5.0, i as f64 * 3.0, 2.0]));
        Shot { t, cam: Camera { place, fov: 40.0 + i as f64, focus: 900.0, lens: 12.0, shift: [0.1, -0.05], ..Camera::default() } }
    };
    let shots: Vec<Shot> = (0..25).map(shot).collect();
    for (ext, text) in [("usda", write::usda("Camera 1", &shots, 24.0, 16.0 / 9.0, 100.0)), ("gltf", write::gltf("Camera 1", &shots, 16.0 / 9.0, 100.0).unwrap())] {
        let a = read::parse(text.as_bytes(), ext, None).unwrap_or_else(|e| panic!("{ext}: {e:#}\n{text}"));
        let (i, p) = a.parts.iter().enumerate().find(|p| p.1.camera.is_some()).unwrap();
        for s in &shots {
            let m = a.turn.mul(&a.places(s.t)[i]).mul(&Y_UP);
            near(mul(m.col(3), 100.0), s.cam.place.col(3), 1e-3);
            (0..3).for_each(|k| near(m.col(k), s.cam.place.col(k), 1e-5));
            let lens = p.camera.as_ref().unwrap();
            if ext == "usda" {
                assert!((lens.fov_at(s.t) - s.cam.fov).abs() < 1e-4, "{} {}", lens.fov_at(s.t), s.cam.fov);
                assert!((lens.shift[0] - 0.1).abs() < 1e-6 && (lens.shift[1] + 0.05).abs() < 1e-6 && (lens.focus * 100.0 - 900.0).abs() < 1e-3 && (lens.lens * 100.0 - 12.0).abs() < 1e-2, "{lens:?}")
            }
        }
        let lens = p.camera.as_ref().unwrap();
        assert!((lens.fov_at(0.0) - 40.0).abs() < 1e-4)
    }
    // without perspective
    let flat = [Shot { t: 0.0, cam: Camera { flat: Some(1080.0), ..Camera::default() } }];
    for (ext, text) in [("usda", write::usda("x", &flat, 24.0, 16.0 / 9.0, 100.0)), ("gltf", write::gltf("x", &flat, 16.0 / 9.0, 100.0).unwrap())] {
        let a = read::parse(text.as_bytes(), ext, None).unwrap();
        let c = a.parts.iter().find_map(|p| p.camera.clone()).unwrap();
        assert!((c.flat.unwrap() * 100.0 - 1080.0).abs() < 1e-3, "{ext}: {:?}", c.flat)
    }
}
/// Damaged files end in an error or in something sound: cut anywhere, with bytes changed, with numbers that are too large. Nothing panics, nothing goes on without
/// end, nothing asks for more memory than a file of its size can be worth.
#[test]
fn damaged_files_are_errors() {
    let all: Vec<(&str, Vec<u8>)> = vec![
        ("obj", OBJ.as_bytes().to_vec()),
        ("ply", ply(false)),
        ("gltf", gltf().into_bytes()),
        ("usda", bytes("more.usda")),
        ("usdc", bytes("more.usdc")),
        ("usdc", bytes("box.usdc")),
        ("usdz", bytes("more.usdz")),
        ("fbx", FBX.as_bytes().to_vec()),
        ("fbx", binary_fbx(FBX, 7400)),
        ("fbx", binary_fbx(FBX, 7500)),
        ("abc", alembic()),
        ("abc", bytes("box.abc")),
    ];
    let mut x = 12345u64;
    let mut r = move || {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (x >> 33) as usize
    };
    let many: usize = std::env::var("POUNCE_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(400);
    let t = std::time::Instant::now();
    let mut sound = 0;
    for (ext, b) in &all {
        let mut tries: Vec<Vec<u8>> = (0..60).map(|i| b[..b.len() * i / 60].to_vec()).collect();
        for _ in 0..many {
            let mut c = b.clone();
            for _ in 0..1 + r() % 6 {
                let i = r() % c.len();
                match r() % 5 {
                    0 => c[i] = r() as u8,
                    1 => c[i] = 0xff,
                    2 => c[i] ^= 1 << (r() % 8),
                    3 => {
                        let n = (r() % 8).min(c.len() - i);
                        c[i..i + n].fill([0, 0xff, 0x7f, 0x80][r() % 4])
                    }
                    _ => {
                        let j = r() % c.len();
                        let n = (1 + r() % 24).min(c.len() - i.max(j));
                        c.copy_within(j..j + n, i)
                    }
                }
            }
            tries.push(c)
        }
        for c in tries {
            let from = std::time::Instant::now();
            if let Ok(a) = read::parse(&c, ext, None) {
                sound += 1;
                for t in [0.0, 0.4, 1e9] {
                    let places = a.places(t);
                    let shown = a.shown();
                    a.bounds(t);
                    for i in 0..a.parts.len() {
                        if shown[i] {
                            for b in &a.parts[i].bodies {
                                let m = pn_three::Mesh::new(a.soup(b, i, t, &places, 0.1));
                                assert!(m.deep() <= pn_three::mesh::DEEPEST && m.tris.iter().all(|t| t.p0.iter().chain(&t.p1).chain(&t.p2).all(|v| v.is_finite())))
                            }
                        }
                    }
                }
            }
            assert!(from.elapsed().as_secs_f64() < 20.0, "{ext}: {:?}", from.elapsed())
        }
    }
    println!("{sound} sound ones in {:?}", t.elapsed())
}
