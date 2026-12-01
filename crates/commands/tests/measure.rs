//! What commands say about pictures: numbers that are the scopes' own, warnings instead of silent fallbacks, and the display an output is made for.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_render::scopes::{AnalyzeOpts, Source, measure};
use serde_json::{Value, json};
use std::sync::Arc;

struct Rig(Arc<App>);
impl Rig {
    /// One clip of a generator, with a grade of one node.
    fn new(generator: &str, color: [f32; 4]) -> Rig {
        let mut p = Project { next_id: 1000, ..Default::default() };
        let mut c = Clip { id: 51, kind: ClipKind::Generator, generator: generator.into(), dur: Time::SECOND, ..Default::default() };
        let _ = c.gen_params.set_json(schemas::generator(generator).unwrap(), "color", &json!(color), None);
        c.grade =
            Some(Arc::new(Grade { nodes: vec![Node { id: 7, inputs: vec![0], ..Default::default() }], output: 7, ..Default::default() }));
        let track = Track { id: 5, clips: vec![Arc::new(c)], ..Default::default() };
        let s = Sequence {
            name: "T".into(),
            width: 640,
            height: 360,
            rate: FrameRate::new(25, 1),
            video: vec![Arc::new(track)],
            ..Default::default()
        };
        p.active_sequence = p.add_sequence(s);
        Rig(App::new(Engine::with(Document::new(p))))
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.0.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn err(&self, tool: &str, a: Value) -> String {
        match self.0.call(&Ctx::none(), tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} should fail: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    fn peak(&self) -> f32 {
        self.0.engine.doc.snapshot().color.peak_nits
    }
    fn lut(&self, lut: &str) {
        let r = self.0.engine.doc.edit("lut", "", |p: &mut Project| -> Result<()> {
            let id = p.active_sequence;
            let s = p.seq_mut(id)?;
            let c = Arc::make_mut(&mut Arc::make_mut(&mut s.video[0]).clips[0]);
            Arc::make_mut(c.grade.as_mut().unwrap()).nodes[0].lut = lut.into();
            Ok(())
        });
        r.unwrap()
    }
}
#[test]
fn scope_read_is_the_scopes() {
    let r = Rig::new("smpte_bars", [0.0; 4]);
    let o = r.ok("scope_read", json!({"at": ["0s"], "histogram": true}));
    let s = &o["frames"][0]["stats"];
    // the same frame through the GPU scopes
    let seq = r.0.engine.active().unwrap();
    let (w, h) = Engine::fit_size(&seq, 960, 960);
    let img = r.0.engine.render_frame(&seq, Time::ZERO, &pn_render::RenderOpts::new(w, h)).unwrap();
    let q = &pn_gpu::gpu().background;
    let px: Vec<u8> = img.px.iter().flatten().flat_map(|v| v.to_ne_bytes()).collect();
    let tex = q.texture_from(img.w, img.h, pn_gpu::fmt::RGBA32F, &px);
    let src = Source { tex, space: pn_color::space("rec709"), rendering: pn_render::Rendering::default() };
    let m = measure(q, &src, &AnalyzeOpts::default()).unwrap();
    let near = |a: &Value, b: f32| assert!((a.as_f64().unwrap() - b as f64).abs() < 1e-4, "{a} {b}");
    near(&s["luma"]["median"], m.luma.median);
    near(&s["r"]["p95"], m.r.p95);
    near(&s["b"]["clip_low_pct"], m.b.clipped_low_pct);
    near(&s["saturation_mean"], m.color.unwrap().saturation_mean);
    near(&s["cast_cb"], m.color.unwrap().cast_cb);
    near(&s["illegal_pct"]["above"], m.gamut.above_pct);
    let bins = s["histogram_luma_r_g_b"].as_array().unwrap();
    assert_eq!(bins.len(), 64);
    let total = |c: usize| bins.iter().map(|b| b[c].as_u64().unwrap()).sum::<u64>();
    assert!((0..4).all(|c| total(c) == m.samples));
    assert!(s.get("nits").is_none());
    // HDR adds light levels
    r.ok("color_manage", json!({"op": "set", "values": {"output": "pq"}}));
    let o = r.ok("scope_read", json!({"at": ["0s"]}));
    assert!(o["frames"][0]["stats"]["nits"]["max"].as_f64().is_some_and(|n| n > 50.0 && n < 1100.0), "{o}");
}
#[test]
fn unusable_luts_are_said_with_the_picture() {
    let r = Rig::new("solid", [0.5, 0.5, 0.5, 1.0]);
    assert!(r.ok("frame_get", json!({"op": "frame", "at": ["0s"]})).get("warnings").is_none());
    r.lut("/no/such.cube");
    let o = r.ok("frame_get", json!({"op": "grid", "at": ["0s", "0.2s"], "stats": true}));
    let w = o["warnings"].as_array().unwrap_or_else(|| panic!("{o}"));
    assert!(w.len() == 1 && w[0].as_str().unwrap().contains("/no/such.cube"), "{o}");
    assert!(o["frames"][1]["stats"]["luma"]["mean"].as_f64().is_some());
}
#[test]
fn unusable_luts_belong_to_the_render_job() {
    let r = Rig::new("solid", [0.5, 0.5, 0.5, 1.0]);
    r.lut("/no/such.cube");
    let path = std::env::temp_dir().join(format!("pn-measure-{}.png", std::process::id()));
    let o = r.ok("render", json!({"op": "add", "path": path, "settings": {"kind": "still", "image_format": "png8"}}));
    let o = r.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 60}));
    let w = o["warnings"].as_array().unwrap_or_else(|| panic!("{o}"));
    assert!(path.exists() && w.len() == 1 && w[0].as_str().unwrap().contains("/no/such.cube"), "{o}");
    std::fs::remove_file(&path).unwrap();
}
#[test]
fn an_output_brings_the_display_it_is_made_for() {
    let r = Rig::new("solid", [0.5; 4]);
    let set = |v: Value| r.ok("color_manage", json!({"op": "set", "values": v}));
    let note = |o: &Value| {
        o["warnings"]
            .as_array()
            .map(|n| n.iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>().join(" "))
            .unwrap_or_default()
    };
    assert_eq!(r.peak(), 100.0);
    let o = set(json!({"output": "pq"}));
    assert!(r.peak() == 1000.0 && note(&o).contains("100 to 1000") && note(&o).contains("HDR10"), "{o}");
    // back to SDR, and undo brings the HDR display back with the output
    let o = set(json!({"output": "rec709"}));
    assert!(r.peak() == 100.0 && note(&o).contains("SDR"), "{o}");
    r.0.engine.doc.undo();
    assert_eq!((r.peak(), r.0.engine.doc.snapshot().color.output.as_str()), (1000.0, "pq"));
    set(json!({"output": "rec709"}));
    let o = set(json!({"output": "hlg"}));
    assert!(r.peak() == 1000.0 && note(&o).contains("HLG"), "{o}");
    // a display that was chosen stays
    set(json!({"peak_nits": 4000}));
    let o = set(json!({"output": "pq"}));
    assert!(r.peak() == 4000.0 && note(&o).is_empty(), "{o}");
    // given in the same call, whatever the order
    set(json!({"output": "rec709"}));
    let o = set(json!({"peak_nits": 600, "output": "p3d65-pq"}));
    assert!(r.peak() == 600.0 && note(&o).is_empty(), "{o}");
    // out of range is refused, not clamped
    for (k, v) in [("peak_nits", 20000.0), ("peak_nits", 10.0), ("paper_white", 5000.0)] {
        let e = r.err("color_manage", json!({"op": "set", "values": {k: v}}));
        assert!(e.contains(k) && e.contains("48"), "{e}");
    }
    assert_eq!(r.peak(), 600.0);
    // through the parameters of the project, as the inspector does it
    let project = |v: Value| r.ok("param_set", json!({"target": "project", "values": v}));
    let o = project(json!({"output": "rec709"}));
    assert!(r.peak() == 100.0 && note(&o).contains("SDR"), "{o}");
    let hlg = project(json!({"output": "hlg"}));
    assert_eq!(r.peak(), 1000.0);
    set(json!({"output": "rec709"}));
    assert_eq!(note(&hlg), note(&set(json!({"output": "hlg"}))), "both ways say the same");
    project(json!({"output": "rec709"}));
    let o = project(json!({"output": "pq", "peak_nits": 4000}));
    assert!(r.peak() == 4000.0 && note(&o).is_empty(), "{o}");
}
