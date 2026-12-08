//! comp-usd in the reader: variants that a file has are listed and chosen; MaterialX surfaces (in UsdShade networks and in .mtlx files that a file references)
//! are surfaces; UsdLux lights are as the file says; a scene is written as USD and read back the same; damaged files are errors. Fixtures in files/scene
//! (written for these tests); OpenUSD's own composition where `usdcat` is on the Mac.
use pn_three::M34;
use pn_three::math::V;
use pn_three::read::usd::Choice;
use pn_three::read::{self, Asset, LampKind, Surface, write};
use std::path::{Path, PathBuf};

fn files() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/scene")
}
fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-usd-scene-{name}-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    d
}
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * (1.0 + a.abs().max(b.abs()))
}
fn near3(a: V, b: V) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-4)
}
fn surface<'a>(a: &'a Asset, name: &str) -> &'a Surface {
    a.surfaces.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("no surface {name}: {:?}", a.surfaces.iter().map(|s| &s.name).collect::<Vec<_>>()))
}
fn part(a: &Asset, name: &str) -> usize {
    a.parts.iter().position(|p| p.name == name).unwrap_or_else(|| panic!("no part {name}"))
}
/// The surface of the first body of a part.
fn of_part<'a>(a: &'a Asset, name: &str) -> &'a Surface {
    let b = &a.parts[part(a, name)].bodies[0];
    &a.surfaces[b.mats[0].unwrap()]
}
/// Corners of the triangles of a part, in space of the picture.
fn corners(a: &Asset, i: usize, t: f64) -> Vec<V> {
    let places = a.places(t);
    let mut out = vec![];
    for b in &a.parts[i].bodies {
        let m = pn_three::Mesh::new(a.soup(b, i, t, &places, 0.1));
        // (triangles of no area are none: a ball has some at its poles, which are written as one place)
        for x in m.tris.iter().filter(|x| {
            let (a, b, c) = (x.p0.map(f64::from), x.p1.map(f64::from), x.p2.map(f64::from));
            pn_three::math::len(pn_three::math::cross(pn_three::math::sub(b, a), pn_three::math::sub(c, a))) > 1e-9
        }) {
            for p in [x.p0, x.p1, x.p2] {
                out.push(a.turn.mul(&places[i]).point(p.map(f64::from)))
            }
        }
    }
    out
}
/// All that is seen at a moment, sorted.
fn seen(a: &Asset, t: f64) -> Vec<V> {
    let shown = a.shown();
    let mut v: Vec<V> = (0..a.parts.len()).filter(|i| shown[*i]).flat_map(|i| corners(a, i, t)).collect();
    v.sort_by_key(|p| p.map(|x| (x * 1e4).round() as i64));
    v
}
fn wide(v: &[V]) -> V {
    let lo = v.iter().fold([f64::MAX; 3], |a, p| std::array::from_fn(|k| a[k].min(p[k])));
    let hi = v.iter().fold([f64::MIN; 3], |a, p| std::array::from_fn(|k| a[k].max(p[k])));
    std::array::from_fn(|k| hi[k] - lo[k])
}
fn usdcat(args: &[&str]) -> bool {
    std::process::Command::new("/usr/bin/usdcat").args(args).output().is_ok_and(|o| o.status.success())
}

/// Variants: the sets of a file with their choices and what it chooses are listed; whoever draws it chooses one, by the path of the prim or of every prim;
/// a choice that is not there is said and the file's own is drawn; what a stronger layer chooses of a referenced file wins, as OpenUSD composes it.
#[test]
fn variants_are_listed_and_chosen() {
    let a = read::load(&files().join("room.usda")).unwrap();
    let sets: Vec<(String, String, Vec<String>, Option<String>)> = a.variants.iter().map(|v| (v.prim.clone(), v.set.clone(), v.choices.clone(), v.chosen.clone())).collect();
    let s = |x: &str| x.to_string();
    assert_eq!(sets, vec![(s("/Room/Chair"), s("color"), vec![s("red"), s("blue")], Some(s("red"))), (s("/Room/Chair"), s("size"), vec![s("small"), s("big")], Some(s("small")))]);
    assert_eq!(of_part(&a, "Seat").name, "Red");
    let small = wide(&corners(&a, part(&a, "Seat"), 0.0));
    // chosen by whoever draws it: shown, and said to be chosen
    let pick = Choice::list("/Room/Chair{color=blue} {size=big}").unwrap();
    let b = read::load_chosen(&files().join("room.usda"), &pick).unwrap();
    assert_eq!(of_part(&b, "Seat").name, "Blue");
    assert_eq!(b.variants.iter().map(|v| v.chosen.clone().unwrap()).collect::<Vec<_>>(), ["blue", "big"]);
    let big = wide(&corners(&b, part(&b, "Seat"), 0.0));
    assert!((0..3).all(|k| near(big[k], small[k] * 1.5)), "{small:?} {big:?}");
    // of another prim: nothing changes
    let c = read::load_chosen(&files().join("room.usda"), &Choice::list("/Room/Ball{color=blue}").unwrap()).unwrap();
    assert_eq!(of_part(&c, "Seat").name, "Red");
    // one that is not there
    let d = read::load_chosen(&files().join("room.usda"), &Choice::list("{color=green}").unwrap()).unwrap();
    assert_eq!(of_part(&d, "Seat").name, "Red");
    assert!(d.notes.iter().any(|n| n.contains("no variant 'green'")), "{:?}", d.notes);
    // as they are written
    assert_eq!(Choice::text(&pick), "/Room/Chair{color=blue} {size=big}");
    for bad in ["color=red", "/Room/Chair{color}", "Room{color=red}", "{=red}"] {
        assert!(Choice::list(bad).is_err(), "{bad}")
    }
    assert!(Choice::list("{color=}").unwrap().is_empty());
    // a set that nothing chooses adds nothing, and is said
    let t = r#"#usda 1.0
def Xform "A" (variantSets = ["v"])
{
    variantSet "v" = {
        "one" { def Cube "C" { double size = 1 } }
        "two" { def Cube "C" { double size = 3 } }
    }
    def Sphere "S" { double radius = 0.1 }
}
"#;
    let e = read::parse(t.as_bytes(), "usda", None).unwrap();
    assert!(e.parts.iter().all(|p| p.name != "C") && e.notes.iter().any(|n| n.contains("none is chosen")), "{:?}", e.notes);
    assert_eq!(e.variants[0].chosen, None);
    let f = read::parse_chosen(t.as_bytes(), "usda", None, &Choice::list("/A{v=two}").unwrap()).unwrap();
    assert!(near(wide(&corners(&f, part(&f, "C"), 0.0))[0], 3.0));
    // the same of binary USD, and what OpenUSD composes when a stronger layer chooses
    let dir = temp("variants");
    for n in ["chair.usda", "looks.mtlx"] {
        std::fs::copy(files().join(n), dir.join(n)).unwrap();
    }
    if usdcat(&[dir.join("chair.usda").to_str().unwrap(), "-o", dir.join("chair.usdc").to_str().unwrap()]) {
        let g = read::load(&dir.join("chair.usdc")).unwrap();
        assert_eq!(g.variants.len(), 2, "{:?}", g.variants);
        assert_eq!((g.variants[0].choices.clone(), g.variants[0].chosen.clone()), (vec![s("red"), s("blue")], Some(s("red"))));
        assert_eq!(of_part(&g, "Seat").name, "Red");
        let h = read::load_chosen(&dir.join("chair.usdc"), &Choice::list("/Chair{color=blue}{size=big}").unwrap()).unwrap();
        assert_eq!(of_part(&h, "Seat").name, "Blue");
        let top = "#usda 1.0\n(\n    defaultPrim = \"Top\"\n)\ndef Xform \"Top\" (\n    prepend references = @chair.usda@\n    variants = {\n        string color = \"blue\"\n        string size = \"big\"\n    }\n)\n{\n}\n";
        std::fs::write(dir.join("top.usda"), top).unwrap();
        assert!(usdcat(&["--flatten", dir.join("top.usda").to_str().unwrap(), "-o", dir.join("flat.usda").to_str().unwrap()]));
        let (ours, theirs) = (read::load(&dir.join("top.usda")).unwrap(), read::load(&dir.join("flat.usda")).unwrap());
        assert_eq!(of_part(&ours, "Seat").name, "Blue");
        assert_eq!(of_part(&theirs, "Seat").name, "Blue");
        let (x, y) = (seen(&ours, 0.0), seen(&theirs, 0.0));
        assert_eq!(x.len(), y.len());
        assert!(x.iter().zip(&y).all(|(p, q)| near3(*p, *q)));
    } else {
        println!("usdcat is not there: binary USD and OpenUSD's composition were not compared")
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// MaterialX: surfaces of standard_surface, open_pbr_surface, gltf_pbr and MaterialX's UsdPreviewSurface, in UsdShade networks and in .mtlx files that are
/// referenced, with their pictures through node graphs, how often they are repeated, a channel that is taken, normal maps; defaults as MaterialX's library
/// has them; what is not drawn is said.
#[test]
fn materialx_surfaces_are_surfaces() {
    let a = read::load(&files().join("room.usda")).unwrap();
    let gold = surface(&a, "Gold");
    assert!(near3([gold.color[0], gold.color[1], gold.color[2]], [0.944, 0.776, 0.373]) && gold.metal == 1.0 && near(gold.rough, 0.25), "{gold:?}");
    let wood = surface(&a, "Wood");
    let t = wood.pictures[read::COLOR].as_ref().expect("the wood has its picture");
    assert!(matches!(&a.pictures[t.picture], read::Source::File(p) if p.ends_with("wood.png")));
    assert_eq!(t.map, [[4.0, 0.0, 0.0], [0.0, 4.0, -3.0]]);
    assert!(near3([wood.color[0], wood.color[1], wood.color[2]], [0.9; 3]) && near(wood.rough, 0.7));
    let paint = surface(&a, "Paint");
    assert!(near3([paint.color[0], paint.color[1], paint.color[2]], [0.1, 0.3, 0.8]) && near(paint.rough, 0.35) && near(paint.ior, 1.5) && paint.metal == 0.0, "{paint:?}");
    let green = surface(&a, "Green");
    assert!(near3([green.color[0], green.color[1], green.color[2]], [0.2, 0.7, 0.25]) && near(green.rough, 0.4) && green.metal == 0.0, "{green:?}");
    assert!(a.notes.is_empty(), "{:?}", a.notes);
    // inputs through a graph and its interface, a channel, a normal map, a weight of the reflection, the defaults of version 1.0.0, what is not drawn
    let t = r#"#usda 1.0
def Mesh "M"
{
    point3f[] points = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
    int[] faceVertexCounts = [3]
    int[] faceVertexIndices = [0, 1, 2]
    rel material:binding = </L/A>
}
def Mesh "N"
{
    point3f[] points = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
    int[] faceVertexCounts = [3]
    int[] faceVertexIndices = [0, 1, 2]
    rel material:binding = </L/B>
}
def Mesh "O"
{
    point3f[] points = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
    int[] faceVertexCounts = [3]
    int[] faceVertexIndices = [0, 1, 2]
    rel material:binding = </L/C>
}
def Scope "L"
{
    def Material "A"
    {
        token outputs:mtlx:surface.connect = </L/A/S.outputs:out>
        def Shader "S"
        {
            uniform token info:id = "ND_standard_surface_surfaceshader"
            float inputs:specular = 0
            float inputs:coat = 0.5
            float inputs:specular_roughness.connect = </L/A/G.outputs:rough>
            vector3f inputs:normal.connect = </L/A/Bump.outputs:out>
        }
        def NodeGraph "G"
        {
            float inputs:which = 1
            float outputs:rough.connect = </L/A/G/X.outputs:out>
            def Shader "Img"
            {
                uniform token info:id = "ND_image_color3"
                asset inputs:file = @a.png@
                string inputs:uaddressmode = "clamp"
            }
            def Shader "X"
            {
                uniform token info:id = "ND_extract_color3"
                color3f inputs:in.connect = </L/A/G/Img.outputs:out>
                int inputs:index.connect = </L/A/G.inputs:which>
            }
        }
        def Shader "Bump"
        {
            uniform token info:id = "ND_normalmap"
            vector3f inputs:in.connect = </L/A/N.outputs:out>
            float inputs:scale = 0.5
        }
        def Shader "N"
        {
            uniform token info:id = "ND_image_vector3"
            asset inputs:file = @n.png@
        }
    }
    def Material "B"
    {
        token outputs:mtlx:surface.connect = </L/B/S.outputs:out>
        def Shader "S"
        {
            uniform token info:id = "ND_standard_surface_surfaceshader_100"
        }
    }
    def Material "C"
    {
        token outputs:surface.connect = </L/C/S.outputs:surface>
        def Shader "S"
        {
            uniform token info:id = "ND_UsdPreviewSurface_surfaceshader"
            color3f inputs:diffuseColor = (0.25, 0.5, 0.75)
            float inputs:opacityThreshold = 0.3
        }
    }
}
"#;
    let dir = temp("mtlx");
    for n in ["a.png", "n.png"] {
        std::fs::write(dir.join(n), b"x").unwrap();
    }
    let b = read::parse(t.as_bytes(), "usda", Some(&dir)).unwrap();
    let x = surface(&b, "A");
    let r = x.pictures[read::ROUGH].as_ref().expect("roughness of a picture");
    assert_eq!((r.channel, r.wrap), (2, [2, 0]));
    assert!(x.pictures[read::NORMAL].is_some() && near(x.normals, 0.5) && near(x.ior, 1.0), "{x:?}");
    assert!(near3([x.color[0], x.color[1], x.color[2]], [0.8; 3]));
    assert!(b.notes.iter().any(|n| n.contains("coat") && n.contains("not drawn")), "{:?}", b.notes);
    let y = surface(&b, "B");
    assert!(near3([y.color[0], y.color[1], y.color[2]], [0.8; 3]) && near(y.rough, 0.2) && near(y.ior, 1.5), "{y:?}");
    let z = surface(&b, "C");
    assert!(near3([z.color[0], z.color[1], z.color[2]], [0.25, 0.5, 0.75]) && z.cut == Some(0.3), "{z:?}");
    // a document of its own: entities, a prefix of files, a graph with an input of its own; a surface that is not read is said
    let m = r#"<?xml version="1.0" encoding="UTF-8"?>
<materialx version="1.39" fileprefix="pics/">
  <!-- a comment -->
  <nodegraph name="NG">
    <input name="tint" type="color3" value="0.5, 0.25, 1" />
    <multiply name="m" type="color3"><input name="in1" type="color3" interfacename="tint" /></multiply>
    <output name="out" type="color3" nodename="m" />
  </nodegraph>
  <open_pbr_surface name="S1" type="surfaceshader">
    <input name="base_color" type="color3" value="0.1, 0.2, 0.3" />
    <input name="base_metalness" type="float" value="1" />
    <input name="emission_luminance" type="float" value="2" />
  </open_pbr_surface>
  <surfacematerial name="Tom &amp; Jerry" type="material"><input name="surfaceshader" type="surfaceshader" nodename="S1" /></surfacematerial>
  <toon_surface name="S2" type="surfaceshader" />
  <surfacematerial name="Odd" type="material"><input name="surfaceshader" type="surfaceshader" nodename="S2" /></surfacematerial>
  <standard_surface name="S3" type="surfaceshader"><input name="base_color" type="color3" nodegraph="NG" output="out" /></standard_surface>
  <surfacematerial name="Graph" type="material"><input name="surfaceshader" type="surfaceshader" nodename="S3" /></surfacematerial>
  <noise2d name="n" type="color3" />
  <standard_surface name="S4" type="surfaceshader"><input name="base_color" type="color3" nodename="n" /></standard_surface>
  <surfacematerial name="Noise" type="material"><input name="surfaceshader" type="surfaceshader" nodename="S4" /></surfacematerial>
</materialx>
"#;
    std::fs::write(dir.join("m.mtlx"), m).unwrap();
    let u = r#"#usda 1.0
def Mesh "M"
{
    point3f[] points = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
    int[] faceVertexCounts = [3]
    int[] faceVertexIndices = [0, 1, 2]
    rel material:binding = </First>
}
def Mesh "N"
{
    point3f[] points = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
    int[] faceVertexCounts = [3]
    int[] faceVertexIndices = [0, 1, 2]
    rel material:binding = </Odd>
}
def Mesh "O"
{
    point3f[] points = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
    int[] faceVertexCounts = [3]
    int[] faceVertexIndices = [0, 1, 2]
    rel material:binding = </Graph>
}
def Mesh "P"
{
    point3f[] points = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
    int[] faceVertexCounts = [3]
    int[] faceVertexIndices = [0, 1, 2]
    rel material:binding = </Noise>
}
def Material "Noise" (references = @m.mtlx@</MaterialX/Materials/Noise>) {}
def Material "First" (references = @m.mtlx@) {}
def Material "Odd" (references = @m.mtlx@</MaterialX/Materials/Odd>) {}
def Material "Graph" (references = @m.mtlx@</MaterialX/Materials/Graph>) {}
"#;
    std::fs::write(dir.join("u.usda"), u).unwrap();
    let c = read::load(&dir.join("u.usda")).unwrap();
    let first = surface(&c, "First");
    assert!(near3([first.color[0], first.color[1], first.color[2]], [0.1, 0.2, 0.3]) && first.metal == 1.0 && near3(first.glow, [2.0; 3]), "{first:?}");
    assert!(near(surface(&c, "Odd").color[0], 0.18) && c.notes.iter().any(|n| n.contains("ND_toon_surface_surfaceshader")), "{:?}", c.notes);
    // a graph that computes: by one where nothing else is said
    let graph = surface(&c, "Graph");
    assert!(near3([graph.color[0], graph.color[1], graph.color[2]], [0.5, 0.25, 1.0]), "{graph:?}");
    // (a node that is not read is said, and its input stands at its default)
    assert!(near(surface(&c, "Noise").color[0], 0.8) && c.notes.iter().any(|n| n.contains("ND_noise2d_color3")), "{:?}", c.notes);
    assert!(c.beside.iter().any(|f| f.ends_with("m.mtlx")));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// UsdLux: each kind as the renderer has them, what it gives at a unit (intensity, exposure, colour, size, normalised), cones, shadows, colour temperature,
/// the picture of what is around; what is not drawn is said.
#[test]
fn lights_are_as_the_file_says() {
    use std::f64::consts::PI;
    let a = read::load(&files().join("room.usda")).unwrap();
    let lamp = |n: &str| {
        let p = &a.parts[part(&a, n)];
        (p.light.clone().unwrap(), p.reach.as_deref().cloned().unwrap())
    };
    let (l, r) = lamp("Lamp");
    assert_eq!((l.kind, l.size, r.unit, r.shadows), (LampKind::Point, 0.5, 1.0, true));
    assert!(near3(l.color, [60.0 * PI * 0.0625, 0.9 * 60.0 * PI * 0.0625, 0.8 * 60.0 * PI * 0.0625]), "{l:?}");
    let (l, r) = lamp("Sun");
    assert_eq!((l.kind, l.size, r.unit, r.kelvin), (LampKind::Sun, 2.0, 0.0, 4500.0));
    assert!(near3(l.color, [2.0; 3]), "{l:?}");
    let (l, r) = lamp("Sky");
    assert_eq!(l.kind, LampKind::Around);
    assert!(matches!(&a.pictures[r.picture.unwrap()], read::Source::File(p) if p.ends_with("sky.png")));
    let (l, _) = lamp("Panel");
    assert_eq!((l.kind, l.cone, l.soft), (LampKind::Spot, 180.0, 1.0));
    assert!(near(l.size, 1.2f64.sqrt()) && near3(l.color, [9.6; 3]), "{l:?}");
    let t = r#"#usda 1.0
def DiskLight "D" { float inputs:radius = 2  float inputs:intensity = 3  bool inputs:normalize = 1  bool inputs:shadow:enable = 0  float inputs:shaping:cone:angle = 30  float inputs:shaping:cone:softness = 0.5 }
def CylinderLight "C" { float inputs:radius = 0.5  float inputs:length = 4  float inputs:exposure = 1 }
def DistantLight "S" { float inputs:angle = 1 }
def SphereLight "P" { float inputs:radius = 1  float inputs:shaping:focus = 2  color3f inputs:shadow:color = (1, 0, 0) }
def GeometryLight "G" { }
def Camera "Eye" { }
"#;
    let b = read::parse(t.as_bytes(), "usda", None).unwrap();
    let get = |n: &str| b.parts[part(&b, n)].light.clone().unwrap();
    let d = get("D");
    assert_eq!((d.kind, d.cone, d.soft, d.size), (LampKind::Spot, 60.0, 0.5, 4.0));
    assert!(near3(d.color, [3.0; 3]) && !b.parts[part(&b, "D")].reach.as_ref().unwrap().shadows);
    let c = get("C");
    // (twice of the exposure, its length times its width)
    assert!(c.kind == LampKind::Point && near3(c.color, [2.0 * 4.0 * 1.0; 3]), "{c:?}");
    let s = get("S");
    let k = PI * (0.5f64.to_radians()).sin().powi(2);
    assert!(near3(s.color, [k; 3]), "{s:?}");
    for n in ["focus of lights", "shadows of a colour", "GeometryLight"] {
        assert!(b.notes.iter().any(|x| x.contains(n)), "{n}: {:?}", b.notes)
    }
}

/// A scene as a USD file: meshes with their materials and texture places, what moves (parts, places of meshes, the field of view), lights of every
/// kind with what they give, their shadows and colour temperature, a camera; read back it is the same, and so is the room of the fixtures.
#[test]
fn a_scene_is_written_and_read_back_the_same() {
    use read::{Body, Corner, Geometry, How, Lamp, Lens, Part, Reach, Step, Track};
    let tri = |k: f32| Geometry {
        places: vec![[0.0, 0.0, 0.0], [k, 0.0, 0.0], [0.0, k, 0.0], [k, k, 0.5]],
        corners: [0, 1, 2, 1, 3, 2].iter().map(|i| Corner::new(*i, Some([0.0, 0.0, 1.0]), [*i as f32 * 0.25, 0.5], u32::MAX)).collect(),
        mats: vec![0, 1],
        crease: 45.0,
        ..Default::default()
    };
    let mut moving = tri(2.0);
    moving.moved = vec![(0.0, moving.places.clone()), (1.0, moving.places.iter().map(|p| [p[0], p[1], p[2] + 1.0]).collect())];
    let surfaces = vec![
        Surface::default(),
        Surface { name: "Red".into(), color: [0.8, 0.1, 0.1, 1.0], rough: 0.3, metal: 0.0, ior: 1.45, ..Default::default() },
        Surface { name: "Metal".into(), color: [0.9, 0.9, 0.9, 0.5], rough: 0.1, metal: 1.0, glow: [0.0, 0.2, 0.0], cut: Some(0.25), ..Default::default() },
    ];
    let lamp = |kind, color: V, cone, soft, size| Some(Lamp { kind, color, cone, soft, size });
    let track = |v: &[(f64, [f64; 3])]| Track::new(v.iter().map(|x| x.0).collect(), v.iter().flat_map(|x| x.1).collect(), 3, How::Linear).unwrap();
    let parts = vec![
        Part { name: "Body".into(), steps: vec![Step::Moves(track(&[(0.0, [0.0; 3]), (1.0, [2.0, 0.0, 0.0])])), Step::Turn([0.0, 30.0, 0.0], [0, 1, 2])], bodies: vec![Body { mesh: 0, mats: vec![Some(1), Some(2)], ..Default::default() }], ..Default::default() },
        Part { name: "Soft".into(), parent: Some(0), steps: vec![Step::Move([0.0, 1.0, 0.0])], bodies: vec![Body { mesh: 1, mats: vec![Some(2)], ..Default::default() }], ..Default::default() },
        Part { name: "Hidden".into(), hidden: true, bodies: vec![Body { mesh: 0, mats: vec![Some(1)], ..Default::default() }], ..Default::default() },
        Part { name: "Sun".into(), steps: vec![Step::Turn([-40.0, 20.0, 0.0], [0, 1, 2])], light: lamp(LampKind::Sun, [1.5, 1.4, 1.2], 180.0, 0.0, 1.0), reach: Some(Box::new(Reach { kelvin: 5000.0, ..Default::default() })), ..Default::default() },
        Part { name: "Bulb".into(), steps: vec![Step::Move([1.0, 3.0, 1.0])], light: lamp(LampKind::Point, [3.0, 2.0, 1.0], 180.0, 0.0, 0.4), reach: Some(Box::new(Reach { unit: 1.0, shadows: false, ..Default::default() })), ..Default::default() },
        Part { name: "Spot".into(), steps: vec![Step::Move([-1.0, 3.0, 0.0])], light: lamp(LampKind::Spot, [5.0; 3], 50.0, 0.3, 0.0), reach: Some(Box::new(Reach { unit: 2.0, ..Default::default() })), ..Default::default() },
        Part { name: "Around".into(), light: lamp(LampKind::Around, [0.2, 0.3, 0.4], 180.0, 0.0, 0.0), reach: Some(Box::new(Reach::default())), ..Default::default() },
        Part {
            name: "Eye".into(),
            steps: vec![Step::Move([0.0, 1.0, 6.0])],
            camera: Some(Lens { fov: 40.0, fovs: Track::new(vec![0.0, 1.0], vec![40.0, 30.0], 1, How::Linear), shift: [0.1, -0.05], focus: 6.0, lens: 0.5, ..Default::default() }),
            ..Default::default()
        },
    ];
    let mut a = Asset { parts, meshes: vec![tri(1.0), moving], surfaces, turn: read::Y_UP, metres: 1.0, length: 1.0, ..Default::default() };
    a.parts[0].bodies[0].mats = vec![Some(1), Some(2)];
    let (text, said) = write::scene(&a, "Scene", 24.0, 16.0 / 9.0, None);
    assert!(said.iter().any(|s| s.contains("do not fall off")) == false, "{said:?}");
    let b = read::parse(text.as_bytes(), "usda", None).unwrap_or_else(|e| panic!("{e:#}\n{text}"));
    assert!(b.notes.is_empty(), "{:?}", b.notes);
    assert!(near(b.length, 1.0), "{}", b.length);
    for t in [0.0, 0.25, 0.5, 1.0] {
        let (x, y) = (seen(&a, t), seen(&b, t));
        assert_eq!(x.len(), y.len(), "{t}");
        assert!(x.iter().zip(&y).all(|(p, q)| near3(*p, *q)), "{t}: {x:?} {y:?}");
    }
    // materials, part by part
    for (n, k) in [("Body", 0), ("Body", 1), ("Soft", 0)] {
        let (pa, pb) = (&a.parts[part(&a, n)], &b.parts[part(&b, n)]);
        let ga = &a.meshes[pa.bodies[0].mesh];
        let gb = &b.meshes[pb.bodies[0].mesh];
        let at = |g: &Geometry, k: usize| g.mats.get(k).copied().unwrap_or(0) as usize;
        let (sa, sb) = (&a.surfaces[pa.bodies[0].mats[at(ga, k)].unwrap()], &b.surfaces[pb.bodies[0].mats[at(gb, k)].unwrap()]);
        assert_eq!(sa.name, sb.name);
        assert!(sa.color.iter().zip(&sb.color).all(|(x, y)| near(*x, *y)) && near(sa.rough, sb.rough) && near(sa.metal, sb.metal) && near(sa.ior, sb.ior) && sa.cut == sb.cut && near3(sa.glow, sb.glow), "{sa:?} {sb:?}");
        // texture places and normals
        assert!(ga.corners.iter().zip(&gb.corners).all(|(c, d)| (c.uv[0] - d.uv[0]).abs() < 1e-6 && (c.uv[1] - d.uv[1]).abs() < 1e-6 && c.normal == d.normal));
    }
    assert!(!b.shown()[part(&b, "Hidden")]);
    // lights
    for n in ["Sun", "Bulb", "Spot", "Around"] {
        let (pa, pb) = (&a.parts[part(&a, n)], &b.parts[part(&b, n)]);
        let (la, lb) = (pa.light.as_ref().unwrap(), pb.light.as_ref().unwrap());
        let (ra, rb) = (pa.reach.as_deref().unwrap(), pb.reach.as_deref().unwrap());
        // (what gives so much at two units gives four times as much at one)
        let k = if ra.unit > 0.0 { ra.unit * ra.unit } else { 1.0 };
        assert!(la.kind == lb.kind && near3(la.color.map(|v| v * k), lb.color) && near(la.cone, lb.cone) && near(la.soft, lb.soft) && near(la.size, lb.size), "{n}: {la:?} {lb:?}");
        assert_eq!((ra.shadows, ra.kelvin, ra.unit > 0.0), (rb.shadows, rb.kelvin, rb.unit > 0.0), "{n}");
        assert!(near3(a.places(0.0)[part(&a, n)].col(2), b.places(0.0)[part(&b, n)].col(2)), "{n}");
        assert!(near3(a.places(0.0)[part(&a, n)].col(3), b.places(0.0)[part(&b, n)].col(3)), "{n}");
    }
    // the camera, its way and its lens over time
    let (ca, cb) = (a.parts[part(&a, "Eye")].camera.as_ref().unwrap(), b.parts[part(&b, "Eye")].camera.as_ref().unwrap());
    for t in [0.0, 0.5, 1.0] {
        assert!((ca.fov_at(t) - cb.fov_at(t)).abs() < 1e-4, "{t}: {} {}", ca.fov_at(t), cb.fov_at(t));
    }
    assert!(near(ca.shift[0], cb.shift[0]) && near(ca.shift[1], cb.shift[1]) && near(ca.focus, cb.focus) && (ca.lens - cb.lens).abs() < 1e-6, "{ca:?} {cb:?}");
    // the room of the fixtures, with its pictures beside it
    let dir = temp("written");
    for n in ["room.usda", "chair.usda", "looks.mtlx", "sky.png", "wood.png"] {
        std::fs::copy(files().join(n), dir.join(n)).unwrap();
    }
    let room = read::load(&dir.join("room.usda")).unwrap();
    let (text, said) = write::scene(&room, "Room", 24.0, 16.0 / 9.0, Some(&dir));
    assert!(said.is_empty(), "{said:?}");
    std::fs::write(dir.join("again.usda"), &text).unwrap();
    let again = read::load(&dir.join("again.usda")).unwrap();
    let (x, y) = (seen(&room, 0.0), seen(&again, 0.0));
    let count = |a: &Asset| a.parts.iter().enumerate().map(|(i, p)| (p.name.clone(), corners(a, i, 0.0).len())).filter(|x| x.1 > 0).collect::<Vec<_>>();
    assert_eq!(x.len(), y.len(), "{:?} {:?}", count(&room), count(&again));
    assert!(x.iter().zip(&y).all(|(p, q)| near3(*p, *q)));
    assert_eq!(room.pictures.len(), again.pictures.len());
    for s in &room.surfaces[1..] {
        let t = surface(&again, &s.name);
        assert!(s.color.iter().zip(&t.color).all(|(x, y)| (x - y).abs() < 1e-6) && near(s.rough, t.rough) && near(s.metal, t.metal) && (s.ior - t.ior).abs() < 1e-6 && s.pictures.iter().zip(&t.pictures).all(|(p, q)| p.is_some() == q.is_some()), "{s:?} {t:?}");
    }
    let lights = |a: &Asset| a.parts.iter().filter_map(|p| p.light.clone()).map(|l| (l.kind, l.color.map(|v| (v * 1e4).round() as i64), (l.cone * 1e4).round() as i64)).collect::<Vec<_>>();
    assert_eq!(lights(&room), lights(&again));
    let _ = M34::ID;
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Damaged files of these kinds end in an error or in something sound, within a time; nothing panics.
#[test]
fn damaged_scenes_and_documents_are_errors() {
    let all: Vec<(&str, Vec<u8>)> = vec![
        ("usda", std::fs::read(files().join("room.usda")).unwrap()),
        ("usda", std::fs::read(files().join("chair.usda")).unwrap()),
        ("mtlx", std::fs::read(files().join("looks.mtlx")).unwrap()),
    ];
    let mut x = 777u64;
    let mut r = move || {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (x >> 33) as usize
    };
    let many: usize = std::env::var("POUNCE_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(400);
    let mut sound = 0;
    for (ext, b) in &all {
        let mut tries: Vec<Vec<u8>> = (0..60).map(|i| b[..b.len() * i / 60].to_vec()).collect();
        for _ in 0..many {
            let mut c = b.clone();
            for _ in 0..1 + r() % 6 {
                let i = r() % c.len();
                match r() % 5 {
                    0 => c[i] = r() as u8,
                    1 => c[i] = [b'{', b'}', b'<', b'>', b'=', b'"'][r() % 6],
                    2 => c[i] ^= 1 << (r() % 8),
                    3 => {
                        let n = (r() % 8).min(c.len() - i);
                        c[i..i + n].fill([0, 0xff, b'{', b'<'][r() % 4])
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
            let ok = if *ext == "mtlx" {
                read::mtlx::read(&c).is_ok()
            } else {
                let pick = Choice::list("{color=blue} /Room/Chair{size=big}").unwrap();
                match read::parse_chosen(&c, ext, None, &pick) {
                    Ok(a) => {
                        let places = a.places(0.5);
                        for i in 0..a.parts.len() {
                            for b in &a.parts[i].bodies {
                                let m = pn_three::Mesh::new(a.soup(b, i, 0.5, &places, 0.1));
                                assert!(m.tris.iter().all(|t| t.p0.iter().chain(&t.p1).chain(&t.p2).all(|v| v.is_finite())))
                            }
                        }
                        let _ = write::scene(&a, "S", 24.0, 1.5, None);
                        true
                    }
                    Err(_) => false,
                }
            };
            sound += ok as usize;
            assert!(from.elapsed().as_secs_f64() < 20.0, "{ext}: {:?}", from.elapsed())
        }
    }
    println!("{sound} sound ones")
}
