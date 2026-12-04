//! Measurements of b-mend17  run alone, through tools/perf/quiet): what the first scene of a process waits for, and what a scene costs.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Instant;

fn add(p: &mut Project, comp: Id, kind: &str, v: Value) -> Id {
    let mut params = ParamSet::default();
    let k = comp_kinds::kind(kind).unwrap_or_else(|| panic!("{kind}"));
    for (id, x) in v.as_object().into_iter().flatten() {
        params.set_json(k.schema, id, x, None).unwrap_or_else(|e| panic!("{kind}.{id}: {e}"))
    }
    add_comp_node(p, comp, &NewNode { kind: kind.into(), params, ..Default::default() }).unwrap()
}
fn wire(p: &mut Project, comp: Id, from: Id, to: Id, port: &str) {
    let i = p.comp(comp).unwrap().find(to).unwrap().info().unwrap().port_named(port).unwrap();
    connect_comp_nodes(p, comp, from, to, i).unwrap()
}
/// A room of things and three lights, seen by many samples.
fn room(w: u32, h: u32, samples: u32, seed: u32) -> (ProjectRef, SequenceRef) {
    let (p, s) = Setup::space(w, h, "rec709").build();
    let mut p = Project::clone(&p);
    let (sid, clip) = (s.id, s.video[0].clips[0].id);
    let (_, g) = comp_of_clips(&mut p, sid, &[clip], "").unwrap();
    let mut all = vec![];
    for (shape, size, at, color) in [("plane", [3000., 3000., 1.], [0., 300., 0.], "#909090"), ("sphere", [400.; 3], [-350., 100., 100.], "#c03020"), ("cube", [250.; 3], [450., 175., 200.], "#208040"), ("torus", [300.; 3], [100., 150., -100.], "#e0c060")] {
        let o = add(&mut p, g, "3d.shape", json!({"shape": shape, "size": size, "position": at, "turn": if shape == "plane" { [90., 0., 0.] } else { [0., 30., 0.] }}));
        let m = add(&mut p, g, "mat.pbr", json!({"color": color, "rough": 40}));
        wire(&mut p, g, m, o, "material");
        all.push(o)
    }
    for l in [json!({"type": "sun", "position": [-400., -600., -800.], "intensity": 0.3}), json!({"type": "point", "position": [500., -300., -300.], "intensity": 0.4, "size": 60}), json!({"type": "spot", "position": [0., -800., -200.], "target": [0., 300., 100.], "cone": 50, "intensity": 0.5})] {
        all.push(add(&mut p, g, "3d.light", l))
    }
    let m = add(&mut p, g, "3d.merge", json!({}));
    for (i, t) in all.iter().enumerate() {
        connect_comp_nodes(&mut p, g, *t, m, i).unwrap()
    }
    let r = add(&mut p, g, "3d.render", json!({"samples": samples, "seed": seed}));
    wire(&mut p, g, m, r, "scene");
    connect_comp_nodes(&mut p, g, r, 0, 0).unwrap();
    let p = Arc::new(p);
    let s = p.seq(sid).unwrap().clone();
    (p, s)
}
fn draw(p: &ProjectRef, s: &SequenceRef) -> f64 {
    let f = frame_rgba(&Pic::from_fn(16, 16, |_, _, _, _| [0.5, 0.5, 0.5, 1.0]));
    let plan = Plan::build(p, s, Time::ZERO, &opts(s.width, s.height));
    let t = Instant::now();
    let (_, i) = render_info(&plan, &move |_: &Need| Some(f.clone()));
    assert!(i.warnings.is_empty(), "{:?}", i.warnings);
    t.elapsed().as_secs_f64() * 1e3
}
/// The first scene of a process, with nothing made ahead (B17_WARM=1: after `pn_render::warm_here`, as the application makes it at its start).
#[test]
#[ignore]
fn the_first_scene_of_a_process() {
    let (p, s) = room(320, 180, 1, 0);
    if std::env::var("B17_WARM").is_ok() {
        let t = Instant::now();
        pn_render::warm_here();
        println!("made ahead in {:.0} ms", t.elapsed().as_secs_f64() * 1e3)
    }
    let first = draw(&p, &s);
    let second = draw(&p, &s);
    println!("first scene {first:.1} ms, the next {second:.1} ms")
}
/// What a scene costs: the median of nine pictures of 640 x 360 with 64 samples each (of other seeds: nothing is taken from what was made before).
#[test]
#[ignore]
fn what_a_scene_costs() {
    let (p, s) = room(640, 360, 64, 100);
    draw(&p, &s);
    let mut v: Vec<f64> = (0..9).map(|k| room(640, 360, 64, k)).map(|(p, s)| draw(&p, &s)).collect();
    v.sort_by(f64::total_cmp);
    println!("a scene: {:.1} ms (of {:.1} to {:.1})", v[4], v[0], v[8])
}
/// Pictures of models lie as their files say: by the second set of texture places where a picture is read by it, with its own edges across and down; colours of
/// corners go over into each other.
#[test]
fn pictures_lie_as_files_say() {
    let dir = std::env::temp_dir().join(format!("m17-lie-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // left black, right white
    let img = pn_media::Image { w: 2, h: 1, px: vec![[0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0, 1.0]], color_space: "srgb".into() };
    std::fs::write(dir.join("t.png"), pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let plane = |name: &str, x: f64, more: &str| {
        format!("def Mesh \"{name}\"\n{{\n    point3f[] points = [({}, -1, 0), ({}, -1, 0), ({}, 1, 0), ({}, 1, 0)]\n    int[] faceVertexCounts = [4]\n    int[] faceVertexIndices = [0, 1, 2, 3]\n{more}}}\n", x - 1.0, x + 1.0, x + 1.0, x - 1.0)
    };
    let st = |name: &str, u: f64| format!("    texCoord2f[] primvars:{name} = [({u}, 0.5), ({u}, 0.5), ({u}, 0.5), ({u}, 0.5)] (\n        interpolation = \"vertex\"\n    )\n");
    let texture = |m: &str, name: &str, var: &str, wrap: &str| format!("    def Shader \"{name}\"\n    {{\n        uniform token info:id = \"UsdUVTexture\"\n        asset inputs:file = @t.png@\n        float2 inputs:st.connect = </{m}/R{var}.outputs:result>\n        token inputs:wrapS = \"{wrap}\"\n        token inputs:wrapT = \"repeat\"\n        float3 outputs:rgb\n    }}\n    def Shader \"R{var}\"\n    {{\n        uniform token info:id = \"UsdPrimvarReader_float2\"\n        string inputs:varname = \"{var}\"\n        float2 outputs:result\n    }}\n");
    let file = format!(
        "#usda 1.0\n(\n    upAxis = \"Y\"\n)\n{}{}{}def Material \"A\"\n{{\n    token outputs:surface.connect = </A/S.outputs:surface>\n    def Shader \"S\"\n    {{\n        uniform token info:id = \"UsdPreviewSurface\"\n        color3f inputs:diffuseColor.connect = </A/T.outputs:rgb>\n        color3f inputs:emissiveColor.connect = </A/E.outputs:rgb>\n        token outputs:surface\n    }}\n{}{}}}\ndef Material \"C\"\n{{\n    token outputs:surface.connect = </C/S.outputs:surface>\n    def Shader \"S\"\n    {{\n        uniform token info:id = \"UsdPreviewSurface\"\n        color3f inputs:diffuseColor.connect = </C/T.outputs:rgb>\n        token outputs:surface\n    }}\n{}}}\n",
        plane("PA", -4.0, &format!("{}{}    rel material:binding = </A>\n", st("st", 0.25), st("st1", 0.75))),
        plane("PC", 0.0, &format!("{}    rel material:binding = </C>\n", st("st", 1.25))),
        plane("PD", 4.0, "    color3f[] primvars:displayColor = [(1, 0, 0), (1, 0, 0), (0, 1, 0), (0, 1, 0)] (\n        interpolation = \"vertex\"\n    )\n"),
        texture("A", "T", "st", "repeat"),
        texture("A", "E", "st1", "repeat"),
        texture("C", "T", "st", "clamp"),
    );
    std::fs::write(dir.join("m.usda"), file).unwrap();
    let (p, s) = Setup::space(640, 360, "rec709").build();
    let mut p = Project::clone(&p);
    let (sid, clip) = (s.id, s.video[0].clips[0].id);
    let (_, g) = comp_of_clips(&mut p, sid, &[clip], "").unwrap();
    let o = add(&mut p, g, "3d.model", json!({"path": dir.join("m.usda"), "fit": 0, "unit": 100}));
    let c = add(&mut p, g, "3d.camera", json!({"type": "orthographic"}));
    let m = add(&mut p, g, "3d.merge", json!({}));
    for (i, t) in [o, c].iter().enumerate() {
        connect_comp_nodes(&mut p, g, *t, m, i).unwrap()
    }
    let r = add(&mut p, g, "3d.render", json!({"samples": 16}));
    wire(&mut p, g, m, r, "scene");
    connect_comp_nodes(&mut p, g, r, 0, 0).unwrap();
    let p = Arc::new(p);
    let s = p.seq(sid).unwrap().clone();
    let f = frame_rgba(&Pic::from_fn(16, 16, |_, _, _, _| [0.0, 0.0, 0.0, 1.0]));
    let plan = Plan::build(&p, &s, Time::ZERO, &opts(640, 360));
    let (pic, i) = render_info(&plan, &move |_: &Need| Some(f.clone()));
    println!("{:?}", i.warnings);
    // a plane is 2 units, 67 px; their middles 133 px apart
    let at = |x: f64| pic.at((320.0 + x * 100.0 / 3.0) as usize, 180);
    let (a, c, d) = (at(-4.0), at(0.0), at(4.0));
    let edge = |x: f64| pic.at((320.0 + x * 100.0 / 3.0) as usize, 160);
    println!("glowing by the second set {a:?}; white by its own edge across {c:?}; colours of corners {d:?} {:?}", edge(4.0));
    assert!(a[0] > 0.9 && a[1] > 0.9, "by the second set of texture places it glows: {a:?}");
    assert!(c[0] > 0.6, "its own edge across holds it on the white side: {c:?}");
    assert!(d[0] > 0.15 && d[1] > 0.15 && (d[0] - d[1]).abs() < 0.2 * d[0].max(d[1]), "between red and green both: {d:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}
/// Letters of bodies that come in blurred as flat letters would (blur, defocus, and what else blurs) say that they are sharp.
#[test]
fn bodies_say_that_they_are_not_blurred() {
    for (a, blurs) in [("blur", true), ("defocus", true), ("word_rise", true), ("fade", false), ("wipe", false)] {
        let (p, s) = Setup::space(320, 180, "rec709").build();
        let mut p = Project::clone(&p);
        let mut q = Sequence::clone(&s);
        let t = q.video.iter_mut().map(Arc::make_mut).next().unwrap();
        let c = Arc::make_mut(&mut t.clips[0]);
        let mut g = ParamSet::default();
        for (id, v) in [("text", json!("one two")), ("size", json!(90)), ("d3", json!(true)), ("anim_in", json!(a)), ("anim_in_dur", json!(3.0))] {
            g.set_json(schemas::title(), id, &v, None).unwrap_or_else(|e| panic!("{id}: {e:#}"));
        }
        *c = Clip { id: c.id, kind: ClipKind::Title, gen_params: g, dur: Time::SECOND * 5, ..Default::default() };
        let s = Arc::new(q);
        p.sequences.insert(s.id, s.clone());
        let f = frame_rgba(&Pic::from_fn(16, 16, |_, _, _, _| [0.5, 0.5, 0.5, 1.0]));
        let plan = Plan::build(&Arc::new(p), &s, Time::from_secs(1.0), &RenderOpts { transparent: true, ..opts(320, 180) });
        let told: Vec<String> = render_info(&plan, &move |_: &Need| Some(f.clone())).1.warnings.into_iter().map(|w| w.to_string()).collect();
        assert_eq!(told.iter().any(|w| w.contains("not blurred")), blurs, "{a}: {told:?}")
    }
}
