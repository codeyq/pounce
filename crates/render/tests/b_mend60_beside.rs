//! comp-3d-import: a file beside a model (materials of an OBJ, a layer below a USD) that is saved while the model is read: what is drawn is what lies there afterwards, not what
//! was read of it before. (It was called by what it had become and kept as it was, until somebody saved it once more.)
use pn_render::three::assets;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("pn-b-mend60-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// As programs save: a file beside it, in its place then.
fn save(f: &Path, text: &str) {
    let t = f.with_extension("tmp");
    std::fs::write(&t, text).unwrap();
    std::fs::rename(&t, f).unwrap()
}
/// Saves a file while a model is read, and says how it looks then: at once, and whenever it is asked again.
fn read_while(model: &Path, f: &Path, text: &str, look: impl Fn(&assets::Loaded) -> String) -> [String; 2] {
    let m = model.to_path_buf();
    let t = Instant::now();
    let reader = std::thread::spawn(move || (assets::load(&m).unwrap(), t.elapsed()));
    std::thread::sleep(Duration::from_millis(50));
    save(f, text);
    let saved = t.elapsed();
    let (l, took) = reader.join().unwrap();
    assert!(took > saved, "it was read in {took:?}, before the other file was saved ({saved:?}): the test needs a larger one");
    [look(&l), look(&assets::load(model).unwrap())]
}
/// Many places, so that it takes a while.
fn many(n: usize) -> String {
    (0..n).map(|i| format!("v {} {} 0\nv {} {} 0\nv {} {} 0\nf {} {} {}\n", i % 100, i / 100, i % 100 + 1, i / 100, i % 100, i / 100 + 1, 3 * i + 1, 3 * i + 2, 3 * i + 3)).collect()
}
#[test]
fn materials_saved_while_a_model_is_read() {
    let d = Dir::new("mtl");
    let (obj, mtl) = (d.0.join("m.obj"), d.0.join("m.mtl"));
    std::fs::write(&mtl, "newmtl a\nKd 1 0 0\n").unwrap();
    std::fs::write(&obj, format!("mtllib m.mtl\nusemtl a\n{}", many(500_000))).unwrap();
    let color = |l: &assets::Loaded| l.asset.surfaces.iter().find(|s| s.name == "a").map_or("none".into(), |s| format!("{:?}", &s.color[..3]));
    let got = read_while(&obj, &mtl, "newmtl a\nKd 0 0 1\n", color);
    assert_eq!(got, ["[0.0, 0.0, 1.0]", "[0.0, 0.0, 1.0]"], "the materials that lie there now are blue");
}
#[test]
fn a_layer_saved_while_a_model_is_read() {
    let d = Dir::new("usd");
    let (top, below) = (d.0.join("top.usda"), d.0.join("below.usda"));
    let square = |x: f32| format!("#usda 1.0\n\ndef Mesh \"sq\"\n{{\n    int[] faceVertexCounts = [3]\n    int[] faceVertexIndices = [0, 1, 2]\n    point3f[] points = [({x}, 0, 0), ({x}, 1, 0), ({x}, 0, 1)]\n}}\n");
    // (the layers are read one after the other: the small one first, then one that takes a while)
    let n = 500_000;
    let list = |f: &dyn Fn(usize) -> String, k: usize| (0..k).map(f).collect::<Vec<_>>().join(", ");
    let large = format!(
        "#usda 1.0\n\ndef Mesh \"large\"\n{{\n    int[] faceVertexCounts = [{}]\n    int[] faceVertexIndices = [{}]\n    point3f[] points = [{}]\n}}\n",
        list(&|_| "3".into(), n),
        list(&|i| i.to_string(), 3 * n),
        list(&|i| format!("({}, {}, 0)", i % 100, i / 100), 3 * n)
    );
    std::fs::write(d.0.join("large.usda"), large).unwrap();
    std::fs::write(&below, square(0.0)).unwrap();
    std::fs::write(&top, "#usda 1.0\n(\n    subLayers = [@./below.usda@, @./large.usda@]\n    upAxis = \"Y\"\n)\n").unwrap();
    let place = |l: &assets::Loaded| l.asset.meshes.iter().find(|m| m.places.len() == 3).map_or("none".into(), |m| format!("{:?}", m.places[0][0]));
    let got = read_while(&top, &below, &square(9.0), place);
    assert_eq!(got, ["9.0", "9.0"], "the layer that lies there now is at 9");
}
