//! comp-usd in the renderer: a USD file drawn by Pounce's own renderer (node 3d.render) through its camera, with its lights and materials, is the stored
//! picture (`stored/usd-room.png`, and `usd-room-blue.png` with other variants; POUNCE_BLESS=1 makes them again, then somebody looks at them); its lights
//! are as the file says, measured in the picture: what falls off with the square of the distance, what shines to one side, a colour temperature, the
//! picture of what is around and which way it lies.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::edit::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const W: usize = 320;
const H: usize = 180;
const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stored");
const SCENE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../three/tests/files/scene");

fn add(p: &mut Project, comp: Id, kind: &str, v: Value) -> Id {
    let mut params = ParamSet::default();
    let k = comp_kinds::kind(kind).unwrap_or_else(|| panic!("{kind}"));
    for (id, x) in v.as_object().into_iter().flatten() {
        params.set_json(k.schema, id, x, None).unwrap_or_else(|e| panic!("{kind}.{id}: {e}"))
    }
    add_comp_node(p, comp, &NewNode { kind: kind.into(), params, ..Default::default() }).unwrap()
}
/// A file drawn alone, with its camera and its lights, through Pounce's renderer: the picture and what was said.
fn drawn(path: &Path, model: Value, samples: u32) -> (Pic, Vec<String>) {
    let (p, s) = Setup::space(W as u32, H as u32, "rec709").build();
    let mut p = Project::clone(&p);
    let sid = s.id;
    let clip = s.video[0].clips[0].id;
    let (_, comp) = comp_of_clips(&mut p, sid, &[clip], "").unwrap();
    let mut v = json!({"path": path.to_str().unwrap(), "fit": 0, "unit": 100, "camera": true, "lights": true});
    for (k, x) in model.as_object().into_iter().flatten() {
        v[k] = x.clone()
    }
    let m = add(&mut p, comp, "3d.model", v);
    let r = add(&mut p, comp, "3d.render", json!({"samples": samples, "default_light": false}));
    connect_comp_nodes(&mut p, comp, m, r, 0).unwrap();
    connect_comp_nodes(&mut p, comp, r, 0, 0).unwrap();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let p = Arc::new(p);
    let s = p.seq(sid).unwrap().clone();
    let plan = Plan::build(&p, &s, Time::ZERO, &opts(W as u32, H as u32));
    let f: FrameRef = frame(&Pic::flat(W, H, [0.0, 0.0, 0.0, 1.0]));
    let (pic, i) = render_info(&plan, &move |_: &Need| Some(f.clone()));
    (pic, i.warnings.into_iter().map(|w| w.to_string()).collect())
}
/// Linear light of a pixel (the picture is Rec.709).
fn light(p: &Pic, x: usize, y: usize) -> [f64; 3] {
    let mut s = [0.0; 3];
    // (the mean of a few, of what is drawn by samples)
    for dy in 0..3 {
        for dx in 0..3 {
            let c = p.at((x + dx).saturating_sub(1).min(W - 1), (y + dy).saturating_sub(1).min(H - 1));
            (0..3).for_each(|k| s[k] += pn_color::space("rec709").tf.decode(c[k] as f64) / 9.0)
        }
    }
    s
}
fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-usd-golden-{name}-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    d
}

/// The room of the fixtures (a chair of variants referenced, MaterialX in UsdShade and in a .mtlx file, UsdPreviewSurface, every kind of light, a dome with its
/// picture, its camera), drawn by 3d.render: the stored pictures; the variant that is chosen is what is drawn.
#[test]
fn a_usd_file_drawn_by_pounce_is_the_stored_picture() {
    let bless = std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1");
    let room = Path::new(SCENE).join("room.usda");
    let mut sheet = Sheet::new(2, 320, 180);
    let mut seen: Vec<Pic> = vec![];
    for (name, chosen) in [("usd-room", ""), ("usd-room-blue", "/Room/Chair{color=blue} /Room/Chair{size=big}")] {
        let (pic, said) = drawn(&room, json!({"variants": chosen}), 64);
        assert!(said.is_empty(), "{name}: {said:?}");
        assert!(pic.finite() && pic.px == drawn(&room, json!({"variants": chosen}), 64).0.px, "{name}: the same again");
        let file = Path::new(DIR).join(format!("{name}.png"));
        if bless {
            std::fs::write(&file, png(W, H, &pic.px.iter().map(|c| [0, 1, 2].map(|k| (c[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect::<Vec<_>>())).unwrap();
        }
        let want = Pic::from_image(&pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display())));
        let clamped = Pic { px: pic.px.iter().map(|c| [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), 1.0]).collect(), ..pic.clone() };
        let d = max_diff(&clamped, &want);
        assert!(d <= 1.0 / 255.0, "{name}: {:.2} codes off", d * 255.0);
        sheet.add(name, &clamped);
        seen.push(clamped)
    }
    // the chair is another colour and larger; the rest is as it was
    let chair = seen[0].crop(66, 38, 40, 36);
    let other = seen[1].crop(66, 38, 40, 36);
    assert!(psnr(&chair, &other) < 25.0);
    let (a, b) = (chair.mean(), other.mean());
    assert!(a[0] > a[2] && b[2] > b[0], "{a:?} {b:?}");
    assert!(psnr(&seen[0].crop(200, 0, 120, 40), &seen[1].crop(200, 0, 120, 40)) > 35.0);
    if std::env::var_os("POUNCE_SHEETS").is_some() {
        println!("{}", sheet.save("usd_golden").display());
    }
}

const DOWN: &str = r#"
def Camera "Eye"
{
    token projection = "orthographic"
    float verticalAperture = 40
    float horizontalAperture = 71.111
    double3 xformOp:translate = (0, 10, 0)
    float xformOp:rotateX = -90
    uniform token[] xformOpOrder = ["xformOp:translate", "xformOp:rotateX"]
}
def Mesh "Floor"
{
    point3f[] points = [(-6, 0, -6), (6, 0, -6), (6, 0, 6), (-6, 0, 6)]
    int[] faceVertexCounts = [4]
    int[] faceVertexIndices = [0, 3, 2, 1]
    rel material:binding = </Grey>
}
def Material "Grey"
{
    token outputs:surface.connect = </Grey/S.outputs:surface>
    def Shader "S"
    {
        uniform token info:id = "UsdPreviewSurface"
        color3f inputs:diffuseColor = (0.5, 0.5, 0.5)
        float inputs:roughness = 1
        float inputs:ior = 1
    }
}
"#;
/// Where a point of the floor is in a picture of it from above (4 units tall, x right, z down).
fn on_floor(x: f64, z: f64) -> (usize, usize) {
    ((W as f64 * 0.5 + x / 4.0 * H as f64) as usize, (H as f64 * 0.5 + z / 4.0 * H as f64) as usize)
}
fn file(dir: &Path, name: &str, text: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, format!("#usda 1.0\n(\n    metersPerUnit = 1\n    upAxis = \"Y\"\n)\n{DOWN}{text}")).unwrap();
    p
}

/// UsdLux in the picture: of two lights alike, one twice as high lights what is under it a quarter as much; a disc lights the side it faces alone; a light
/// of 3000 K is warm and one of 6500 K white; the picture of what is around is seen behind, its top above and +x of it on the right of a camera that looks
/// along -z.
#[test]
fn lights_of_a_usd_file_are_drawn_as_it_says() {
    let dir = temp("lights");
    let spot = |name: &str, x: f64, h: f64| format!("def SphereLight \"{name}\" {{ float inputs:radius = 0.01  float inputs:intensity = 1000  float inputs:shaping:cone:angle = 25  double3 xformOp:translate = ({x}, {h}, 0)  float xformOp:rotateX = -90  uniform token[] xformOpOrder = [\"xformOp:translate\", \"xformOp:rotateX\"] }}\n");
    let (pic, said) = drawn(&file(&dir, "two.usda", &(spot("Low", -1.5, 2.0) + &spot("High", 1.5, 4.0))), json!({}), 64);
    assert!(said.is_empty(), "{said:?}");
    let (l, r) = (on_floor(-1.5, 0.0), on_floor(1.5, 0.0));
    let (low, high) = (light(&pic, l.0, l.1)[1], light(&pic, r.0, r.1)[1]);
    assert!(high > 0.01 && (low / high - 4.0).abs() < 0.4, "{low} {high}");
    // to one side alone
    let disc = |rx: f64| format!("def DiskLight \"D\" {{ float inputs:radius = 0.2  float inputs:intensity = 50  double3 xformOp:translate = (0, 1, 0)  float xformOp:rotateX = {rx}  uniform token[] xformOpOrder = [\"xformOp:translate\", \"xformOp:rotateX\"] }}\ndef DistantLight \"Faint\" {{ float inputs:intensity = 0.001  bool inputs:normalize = 1  float xformOp:rotateX = -90  uniform token[] xformOpOrder = [\"xformOp:rotateX\"] }}\n");
    let (down, _) = drawn(&file(&dir, "down.usda", &disc(-90.0)), json!({}), 32);
    let (up, _) = drawn(&file(&dir, "up.usda", &disc(90.0)), json!({}), 32);
    let m = on_floor(0.0, 0.0);
    let (a, b) = (light(&down, m.0, m.1)[1], light(&up, m.0, m.1)[1]);
    assert!(a > 0.2 && b < a * 0.01, "facing the floor {a}, away from it {b}");
    // colour temperature
    let warm = |k: f64| format!("def DistantLight \"S\" {{ float inputs:intensity = 1  bool inputs:normalize = 1  bool inputs:enableColorTemperature = 1  float inputs:colorTemperature = {k}  float xformOp:rotateX = -90  uniform token[] xformOpOrder = [\"xformOp:rotateX\"] }}\n");
    let (p3, _) = drawn(&file(&dir, "warm.usda", &warm(3000.0)), json!({}), 16);
    let (p6, _) = drawn(&file(&dir, "white.usda", &warm(6500.0)), json!({}), 16);
    let (c3, c6) = (light(&p3, m.0, m.1), light(&p6, m.0, m.1));
    assert!(c3[0] > c3[2] * 1.8 && (c6[0] / c6[2] - 1.0).abs() < 0.08, "3000 K {c3:?}, 6500 K {c6:?}");
    // what is around: a picture whose upper half is blue, lower half brown, its left half (longitude +π to 0) brighter
    let sky = Pic::from_fn(64, 32, |_, _, i, j| {
        let k = if i < 32 { 1.0 } else { 0.4 };
        if j < 16 { [0.1 * k, 0.2 * k, 0.9 * k, 1.0] } else { [0.6 * k, 0.35 * k, 0.1 * k, 1.0] }
    });
    std::fs::write(dir.join("sky.png"), png(64, 32, &sky.px.iter().map(|c| [0, 1, 2].map(|k| (c[k] * 255.0).round() as u8)).collect::<Vec<_>>())).unwrap();
    let t = "#usda 1.0\n(\n    metersPerUnit = 1\n    upAxis = \"Y\"\n)\ndef Camera \"Eye\" { float focalLength = 10  float verticalAperture = 15.2908 }\ndef Sphere \"Ball\" { double radius = 0.1  double3 xformOp:translate = (0, 0, -50)  uniform token[] xformOpOrder = [\"xformOp:translate\"] }\ndef DomeLight \"Sky\" { asset inputs:texture:file = @sky.png@  float inputs:intensity = 1 }\n";
    std::fs::write(dir.join("sky.usda"), t).unwrap();
    let (pic, said) = drawn(&dir.join("sky.usda"), json!({}), 16);
    assert!(said.is_empty(), "{said:?}");
    let (tl, tr, bl, br) = (light(&pic, 30, 20), light(&pic, W - 30, 20), light(&pic, 30, H - 20), light(&pic, W - 30, H - 20));
    assert!(tl[2] > tl[0] * 3.0 && tr[2] > tr[0] * 3.0, "blue above: {tl:?} {tr:?}");
    assert!(bl[0] > bl[2] * 2.0 && br[0] > br[2] * 2.0, "brown below: {bl:?} {br:?}");
    assert!(tr[2] > tl[2] * 1.8, "+x, its brighter half, on the right: {tl:?} {tr:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What a network of MaterialX computes is what is drawn: a ramp across a wall that fills the frame, times a colour, mixed with another by a ramp from above to below, as the light that
/// the wall gives, measured at places of the picture.
#[test]
fn a_network_of_materialx_is_drawn_as_it_computes() {
    let d = temp("net");
    std::fs::write(
        d.join("m.mtlx"),
        r#"<?xml version="1.0"?><materialx version="1.38">
        <ramplr name="across" type="color3"><input name="valuel" type="color3" value="0.9, 0.1, 0.1" /><input name="valuer" type="color3" value="0.1, 0.1, 0.9" /></ramplr>
        <multiply name="half" type="color3"><input name="in1" type="color3" nodename="across" /><input name="in2" type="color3" value="0.5, 1, 0.5" /></multiply>
        <ramptb name="down" type="float"><input name="valuet" type="float" value="1" /><input name="valueb" type="float" value="0" /></ramptb>
        <mix name="both" type="color3"><input name="fg" type="color3" nodename="half" /><input name="bg" type="color3" value="0.2, 0.6, 0.2" /><input name="mix" type="float" nodename="down" /></mix>
        <standard_surface name="S" type="surfaceshader"><input name="base" type="float" value="0" /><input name="specular" type="float" value="0" /><input name="emission" type="float" value="1" /><input name="emission_color" type="color3" nodename="both" /></standard_surface>
        <surfacematerial name="M" type="material"><input name="surfaceshader" type="surfaceshader" nodename="S" /></surfacematerial></materialx>"#,
    )
    .unwrap();
    // (a camera that sees 2 tan(θ/2) of its distance in height: the wall is as large)
    let (far, high) = (4.0, 4.0 * 15.2908 / 22.0);
    let (y, x) = (high / 2.0, high / 2.0 * W as f64 / H as f64);
    std::fs::write(
        d.join("w.usda"),
        format!("#usda 1.0\n(\n    defaultPrim = \"W\"\n    metersPerUnit = 1\n    upAxis = \"Y\"\n)\ndef Xform \"W\"\n{{\n    def Mesh \"Wall\"\n    {{\n        point3f[] points = [(-{x}, -{y}, 0), ({x}, -{y}, 0), ({x}, {y}, 0), (-{x}, {y}, 0)]\n        int[] faceVertexCounts = [4]\n        int[] faceVertexIndices = [0, 1, 2, 3]\n        texCoord2f[] primvars:st = [(0, 0), (1, 0), (1, 1), (0, 1)] (interpolation = \"vertex\")\n        uniform token subdivisionScheme = \"none\"\n        rel material:binding = </W/M>\n    }}\n    def Material \"M\" (references = @m.mtlx@</MaterialX/Materials/M>) {{}}\n    def Camera \"Eye\"\n    {{\n        float focalLength = 22\n        float verticalAperture = 15.2908\n        float horizontalAperture = 27.1836\n        double3 xformOp:translate = (0, 0, {far})\n        uniform token[] xformOpOrder = [\"xformOp:translate\"]\n    }}\n}}\n"),
    )
    .unwrap();
    let (pic, said) = drawn(&d.join("w.usda"), json!({}), 16);
    assert!(said.is_empty(), "{said:?}");
    let mut worst = 0f64;
    for py in [20usize, 60, 90, 120, 160] {
        for px in [20usize, 100, 160, 220, 300] {
            let (u, v) = ((px as f64 + 0.5) / W as f64, 1.0 - (py as f64 + 0.5) / H as f64);
            let ramp = [0.9 + (0.1 - 0.9) * u, 0.1, 0.1 + (0.9 - 0.1) * u];
            let want: [f64; 3] = std::array::from_fn(|k| ramp[k] * [0.5, 1.0, 0.5][k] * v + [0.2, 0.6, 0.2][k] * (1.0 - v));
            let got = light(&pic, px, py);
            let off = (0..3).map(|k| (got[k] - want[k]).abs()).fold(0.0, f64::max);
            worst = worst.max(off);
            assert!(off < 0.01, "at {px}, {py}: {got:?}, not {want:?}")
        }
    }
    println!("{worst:.4} at most");
    std::fs::remove_dir_all(&d).unwrap();
}
