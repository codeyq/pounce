//! ACES Metadata Files (cm-aces): `grade op=amf_export` and `op=amf_import`.
use pn_base::{Id, Time};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_interchange::amf::{self, Recording};
use pn_media::{Image, ImageFormat};

use pn_render::{Quality, RenderOpts};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const W: u32 = 192;
const H: u32 = 108;
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    clip: Id,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    /// A still of codes of a camera, which nothing has been said about.
    fn new(name: &str) -> Rig {
        let dir = std::env::temp_dir().join(format!("pounce-b-amf-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = Rig { app: App::new(Engine::new()), dir, clip: 0 };
        r.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
        let px = (0..W * H).map(|i| {
            let (x, y) = ((i % W) as f32 / W as f32, (i / W) as f32 / H as f32);
            [0.2 + 0.5 * x, 0.25 + 0.4 * y, 0.65 - 0.4 * x * y, 1.0]
        });
        let path = r.dir.join("A001 C002.png");
        pn_media::save_image(&path, &Image { w: W, h: H, px: px.collect(), color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
        let m = r.ok("media_import", json!({"paths": [path]}))["imported"][0]["id"].clone();
        let o = r.ok("place", json!({"source": {"media": m, "duration": "2s"}, "mode": "append"}));
        r.clip = o["video"][0].as_str().unwrap().trim_start_matches("clip:").parse().unwrap();
        r
    }
    fn call(&self, tool: &str, v: Value) -> Result<Value, String> {
        self.app.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    fn clip(&self) -> String {
        format!("clip:{}", self.clip)
    }
    fn node(&self) -> String {
        format!("node:{}/1", self.clip)
    }
    fn picture(&self) -> Image {
        let q = self.app.engine.active().unwrap();
        self.app.engine.render_frame(&q, Time::SECOND, &RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(W, H) }).unwrap()
    }
    fn export(&self, name: &str) -> (Value, PathBuf) {
        let f = self.dir.join(name);
        (self.ok("grade", json!({"op": "amf_export", "clip": self.clip(), "path": f, "overwrite": true})), f)
    }
}
fn apart(a: &Image, b: &Image) -> f32 {
    a.px.iter().zip(&b.px).flat_map(|(x, y)| (0..3).map(move |i| (x[i] - y[i]).abs())).fold(0.0, f32::max)
}
fn read(f: &Path) -> amf::Amf {
    amf::read(&std::fs::read(f).unwrap()).unwrap()
}
/// What a clip is seen through is in the file; another project shows the same recording as this one with it.
#[test]
fn a_file_makes_the_same_picture_elsewhere() {
    let r = Rig::new("there");
    r.ok("color_manage", json!({"op": "set", "values": {"science": "aces", "aces_output": "pq-1000-p3", "gamut_compress": true}}));
    r.ok("color_manage", json!({"op": "input", "clips": [r.clip()], "space": "slog3-sgamut3cine"}));
    r.ok("grade", json!({"op": "cdl_set", "clip": r.clip(), "slope": [1.1, 0.95, 0.9], "offset": [0.01, 0.0, -0.02], "power": [1.05, 1.0, 0.9], "sat": 1.2}));
    let (o, f) = r.export("shot.amf");
    assert!(o["warnings"].is_null() && o["input_file"].is_null(), "{o}");
    let a = read(&f);
    assert_eq!(a.clip.as_ref().unwrap().is, Recording::File("A001 C002.png".into()));
    assert!(a.input.as_ref().unwrap().id.ends_with(":CSC.Sony.SLog3_SGamut3Cine_to_ACES.a2.v1") && a.output.as_ref().unwrap().id.ends_with(":Output.Academy.P3-D65_1000nit_in_Rec2100-D65_ST2084.a2.v1"));
    assert!(a.looks.len() == 2 && a.looks[0].is.id.contains("ReferenceGamutCompress") && a.looks[1].into.contains("ACES_to_ACEScct") && a.work == Some(1) && a.version == [2, 0, 0]);
    let c = a.looks[1].cdl.unwrap();
    assert!([1.1, 0.95, 0.9].iter().zip(c.slope).all(|(x, y)| (x - y).abs() < 1e-6) && (c.sat - 1.2).abs() < 1e-6, "{c:?}");
    // elsewhere: nothing was set there
    let q = Rig::new("elsewhere");
    let before = q.picture();
    let o = q.ok("grade", json!({"op": "amf_import", "path": f, "clips": [q.clip()]}));
    let said = &o["read"];
    assert_eq!((said["input"].as_str(), said["output"].as_str(), said["corrections"].as_u64(), said["gamut_compression"].as_bool()), (Some("slog3-sgamut3cine"), Some("pq-1000-p3"), Some(1), Some(true)), "{o}");
    let (a, b) = (r.picture(), q.picture());
    assert!(apart(&a, &b) < 1.5e-3 && apart(&a, &before) > 0.05, "{} {}", apart(&a, &b), apart(&a, &before));
    let p = q.app.project();
    assert!(p.color.drt == "aces2" && p.color.working == "acescct" && p.color.gamut_compress && p.color.output == "pq");
    // one step
    q.ok("history", json!({"op": "undo"}));
    assert!(apart(&q.picture(), &before) == 0.0 && q.app.project().color.drt != "aces2");
    // the clip alone: the project stays, the correction works in its own space
    let o = q.ok("grade", json!({"op": "amf_import", "path": f, "clips": [q.clip()], "project": false}));
    assert!(q.app.project().color.drt != "aces2" && o.to_string().contains("gamut compression of the file is a setting of the project"), "{o}");
    let g = q.app.project().active().unwrap().clip(q.clip).unwrap().grade.clone().unwrap();
    assert!(g.nodes.len() == 1 && g.nodes[0].params.text("node_space") == "acescct" && g.nodes[0].label == "Grade", "{g:?}");
    // on top of a grade that is there: a node behind it
    q.ok("grade", json!({"op": "amf_import", "path": f, "clips": [q.clip()]}));
    let g = q.app.project().active().unwrap().clip(q.clip).unwrap().grade.clone().unwrap();
    assert!(g.nodes.len() == 2 && g.output == g.nodes[1].id && g.nodes[1].inputs == [g.nodes[0].id] && g.nodes[1].params.text("node_space").is_empty());
}
/// A camera that ACES has no transform for has one in a file beside, which is what its colour space is; Pounce knows it by its name.
#[test]
fn other_cameras_have_their_transform_beside() {
    let r = Rig::new("nikon");
    r.ok("color_manage", json!({"op": "set", "values": {"science": "aces", "aces_output": "rec709"}}));
    r.ok("color_manage", json!({"op": "input", "clips": [r.clip()], "space": "nlog"}));
    let (o, f) = r.export("zf.amf");
    let beside = PathBuf::from(o["input_file"].as_str().unwrap());
    let t = read(&f).input.unwrap();
    let text = std::fs::read_to_string(&beside).unwrap();
    assert!(beside.parent() == f.parent() && t.file == "zf.nlog.clf" && t.id.is_empty() && t.sha256 == pn_engine::hash::sha256(text.as_bytes()), "{t:?}");
    // codes -> ACES2065-1, by the curve and the primaries themselves
    let chain = pn_color::clf::Chain::parse(&text).unwrap();
    let s = pn_color::space("nlog");
    let to = s.gamut.to(pn_color::Gamut::Ap0);
    for i in 0..=1023 {
        let v = [i, (i * 7) % 1024, 1023 - i].map(|c| c as f64 / 1023.0);
        let (got, want) = (chain.apply(v), to.apply(v.map(|c| s.tf.decode(c))));
        assert!((0..3).all(|k| (got[k] - want[k]).abs() < 1e-5 * want[k].abs().max(0.2)), "{v:?}: {got:?} {want:?}");
    }
    let q = Rig::new("nikon2");
    let o = q.ok("grade", json!({"op": "amf_import", "path": f, "clips": [q.clip()]}));
    assert!(o["read"]["input"] == "nlog" && apart(&q.picture(), &r.picture()) < 1.5e-3, "{o}");
    // neither of the two is replaced unasked
    let e = r.call("grade", json!({"op": "amf_export", "clip": r.clip(), "path": f})).unwrap_err();
    assert!(e.contains("overwrite"), "{e}");
    std::fs::remove_file(&f).unwrap();
    let e = r.call("grade", json!({"op": "amf_export", "clip": r.clip(), "path": f})).unwrap_err();
    assert!(e.contains("overwrite") && !f.exists(), "{e}");
}
/// A grade that is more than one correction, or made in another space of work, is a look in a file beside it, and is that look elsewhere.
#[test]
fn other_grades_are_a_look_in_a_file() {
    let r = Rig::new("look");
    // (a table of ACEScct holds what lies in AP1: the light of cameras is brought there first)
    r.ok("color_manage", json!({"op": "set", "values": {"drt": "aces2", "gamut_compress": true}}));
    r.ok("color_manage", json!({"op": "input", "clips": [r.clip()], "space": "slog3-sgamut3cine"}));
    r.ok("param_set", json!({"target": r.node(), "values": {"temp": 6, "gain": {"r": 1.02}, "saturation": 5}}));
    r.ok("grade", json!({"op": "set_curve", "clip": r.clip(), "curve": "y", "points": [[0, 0], [0.4, 0.43], [1, 1]]}));
    assert_eq!(r.app.project().color.working, "davinci-intermediate");
    let (o, f) = r.export("a.amf");
    let a = read(&f);
    let text = std::fs::read_to_string(o["look_file"].as_str().unwrap()).unwrap();
    assert!(a.looks.len() == 2 && a.looks[1].is.file == "a.look.clf" && a.looks[1].cdl.is_none() && a.looks[1].is.sha256 == pn_engine::hash::sha256(text.as_bytes()), "{a:?}");
    // light of ACES2065-1 in and out: grey that is brighter than white stays light
    let chain = pn_color::clf::Chain::parse(&text).unwrap();
    let (x, y) = (chain.apply([0.18; 3]), chain.apply([4.0; 3]));
    assert!(x[0] > 0.19 && x[0] > x[2] && y[1] > 2.0, "{x:?} {y:?}");
    // elsewhere, in ACEScct
    let q = Rig::new("look2");
    let o = q.ok("grade", json!({"op": "amf_import", "path": f, "clips": [q.clip()]}));
    assert!(o["read"]["looks"] == 1 && o["read"]["left_out"] == json!([]), "{o}");
    let (a, b) = (r.picture(), q.picture());
    let mean = a.px.iter().zip(&b.px).map(|(x, y)| (0..3).map(|i| (x[i] - y[i]).abs()).sum::<f32>() / 3.0).sum::<f32>() / a.px.len() as f32;
    let mut all: Vec<f32> = a.px.iter().zip(&b.px).map(|(x, y)| (0..3).map(|i| (x[i] - y[i]).abs()).fold(0.0, f32::max)).collect();
    all.sort_by(f32::total_cmp);
    // (a table of 33 points bends where a channel comes near no light at all)
    let most = all[all.len() * 97 / 100];
    println!("the look elsewhere: {most:.4} for 97 of 100, {:.4} at most, {mean:.5} in the mean", apart(&a, &b));
    assert!(most < 6e-3 && mean < 1e-3, "{most} {mean}");
    let g = q.app.project().active().unwrap().clip(q.clip).unwrap().grade.clone().unwrap();
    assert!(g.nodes[0].lut.ends_with("acescct.cube") && std::path::Path::new(&g.nodes[0].lut).is_file());
    // a file that has changed since is said
    std::fs::write(r.dir.join("a.look.clf"), text.replacen("0.18", "0.19", 1) + " ").unwrap();
    let o = q.ok("grade", json!({"op": "amf_import", "path": f, "clips": [q.clip()]}));
    assert!(o["warnings"].to_string().contains("another file than the one"), "{o}");
}
/// What cannot be said is said: a rendering that is none of ACES; a window is more than a look.
#[test]
fn what_is_not_in_the_file_is_told() {
    let r = Rig::new("told");
    let (o, f) = r.export("a.amf");
    assert!(o["warnings"].to_string().contains("no output transform is in the file") && o["look_file"].is_null(), "{o}");
    let a = read(&f);
    assert!(a.output.is_none() && a.looks.is_empty() && a.input.unwrap().id.contains(":InvOutput."), "pictures of a display are taken back");
    r.ok("color_manage", json!({"op": "set", "values": {"science": "aces", "aces_output": "rec709"}}));
    r.ok("param_set", json!({"target": r.node(), "values": {"gain": {"master": 1.2}}}));
    let n = r.app.project().active().unwrap().clip(r.clip).unwrap().grade.as_ref().unwrap().nodes[0].id;
    r.ok("grade_node", json!({"op": "window_add", "clip": r.clip(), "node": n, "shape": "circle"}));
    let o = r.export("b.amf").0;
    assert!(o.to_string().contains("windows of a grade") && !o["look_file"].is_null(), "{o}");
}
/// The examples of the ACES project: what they ask for is done, or said.
#[test]
fn the_examples_are_put_on_clips() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../interchange/tests/amf");
    let of = |name: &str| {
        let r = Rig::new(&format!("ex-{}", name.replace('.', "-")));
        let o = r.ok("grade", json!({"op": "amf_import", "path": dir.join(name), "clips": [r.clip()]}));
        (r, o)
    };
    for f in std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "amf")) {
        let (_, o) = of(f.file_name().unwrap().to_str().unwrap());
        assert!(o["read"].is_object(), "{o}");
    }
    // applied already: not again. A display of ACES 1 has that of 2.0
    let (r, o) = of("example3.amf");
    let (said, w) = (&o["read"], o["warnings"].to_string());
    assert!(said["input"].is_null() && said["corrections"] == 0 && said["output"] == "p3d65-g26" && said["left_out"] == json!(["Acme DI Show Look"]), "{o}");
    assert!(w.contains("a look is in the pictures already") && w.contains("ODT.Academy.P3D60_48nits") && w.contains("the pictures are ACES light already"), "{w}");
    assert_eq!(r.app.project().color.output, "p3d65-g26");
    // (the samples as files of what is still to be done)
    let of = |name: &str| {
        let r = Rig::new(&format!("to-{}", name.replace('.', "-")));
        std::fs::write(r.dir.join(name), std::fs::read_to_string(dir.join(name)).unwrap().replace("applied=\"true\"", "applied=\"false\"")).unwrap();
        std::fs::copy(dir.join("show_cdls.ccc"), r.dir.join("show_cdls.ccc")).unwrap();
        let o = r.ok("grade", json!({"op": "amf_import", "path": r.dir.join(name), "clips": [r.clip()]}));
        (r, o)
    };
    // a correction that lies in another file beside it, and one in LogC
    let (r, o) = of("30_cdl_reference_from_ccc.amf");
    assert_eq!(o["read"]["corrections"], 1, "{o}");
    let g = r.app.project().active().unwrap().clip(r.clip).unwrap().grade.clone().unwrap();
    let c = pn_interchange::cdl::of(&g);
    assert!((c.slope[0] - 1.024).abs() < 1e-5 && (c.sat - 1.1).abs() < 1e-5, "{c:?}");
    let (r, _) = of("17_cdl_in_logc_working_space.amf");
    let g = r.app.project().active().unwrap().clip(r.clip).unwrap().grade.clone().unwrap();
    assert_eq!(g.nodes[0].params.text("node_space"), "logc3-awg3");
    let (r, o) = of("33_aces_1_3_1_acescg_cdl.amf");
    assert_eq!((r.app.project().color.working.as_str(), o["read"]["corrections"].as_u64()), ("acescg", Some(1)));
    // a file that names one outside of its folder reads nothing there
    let text = std::fs::read_to_string(dir.join("30_cdl_reference_from_ccc.amf")).unwrap().replace("show_cdls.ccc", "../show_cdls.ccc").replace("applied=\"true\"", "applied=\"false\"");
    let f = r.dir.join("sub").join("bad.amf");
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, text).unwrap();
    std::fs::copy(dir.join("show_cdls.ccc"), r.dir.join("show_cdls.ccc")).unwrap();
    let o = r.ok("grade", json!({"op": "amf_import", "path": f, "clips": [r.clip()]}));
    assert!(o["read"]["corrections"] == 0 && o["warnings"].to_string().contains("outside of its folder"), "{o}");
    let e = r.call("grade", json!({"op": "amf_import", "path": dir.join("show_cdls.ccc"), "clips": [r.clip()]})).unwrap_err();
    assert!(e.contains("no ACES metadata file"), "{e}");
}
