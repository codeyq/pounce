//! What commands do to grades, seen in the picture: reset, off and on, LUTs and their place among the tools, copies, outputs. The clips hold codes
//! of the working space, so that the formulas of  9.4 are those of the file.
mod patches;
use patches::*;
use pn_model::{Grade, schemas};
use serde_json::{Value, json};

/// Clips whose codes are the working space's.
fn rig(name: &str, files: usize) -> (Rig, Vec<V3>) {
    let r = Rig::new(name, files);
    r.ok("color_manage", json!({"op": "input", "ids": (0..files).map(|k| r.addr(k)).collect::<Vec<_>>(), "space": "davinci-intermediate"}));
    let codes: Vec<V3> = rows(&reference()["codes"]).iter().map(|c| c.map(|v| v / 65535.0)).collect();
    (0..files).for_each(|k| r.is(k, &codes, "ungraded"));
    (r, codes)
}
fn map(c: &[V3], f: impl Fn(V3) -> V3) -> Vec<V3> {
    c.iter().map(|c| f(*c)).collect()
}
impl Rig {
    fn grade(&self, k: usize) -> Option<Grade> {
        self.clips()[k].grade.as_deref().cloned()
    }
    fn node(&self, k: usize, i: usize) -> String {
        format!("node:{}/{}", self.clips()[k].id, self.grade(k).unwrap().nodes[i].id)
    }
    fn set(&self, node: &str, values: Value) {
        self.ok("param_set", json!({"target": node, "values": values}));
    }
    /// Two nodes in a row on clip `k`: a gain, then an offset.
    fn two_nodes(&self, k: usize) -> (String, String) {
        self.set(&format!("node:{}/1", self.clips()[k].id), json!({"gain": [1.2, 0.9, 1.0, 1.0]}));
        self.ok("grade_node", json!({"op": "add", "clip": self.clip(k)}));
        let (a, b) = (self.node(k, 0), self.node(k, 1));
        self.set(&b, json!({"offset": [0.0, 0.03, -0.05, 0.02]}));
        (a, b)
    }
}
const GAIN: fn(V3) -> V3 = |c| [c[0] * 1.2, c[1] * 0.9, c[2]];
const OFFSET: fn(V3) -> V3 = |c| [c[0] + 0.02, c[1] + 0.05, c[2] - 0.03];
#[test]
fn a_reset_takes_back_what_was_set_and_nothing_else() {
    let (r, codes) = rig("reset", 2);
    let (a, _) = r.two_nodes(0);
    r.two_nodes(1);
    let graded = map(&codes, |c| OFFSET(GAIN(c)));
    (0..2).for_each(|k| r.is(k, &graded, "two nodes"));
    // everything that a node can have
    r.ok("grade", json!({"op": "set_curve", "targets": [a], "curve": "r", "points": [[0.0, 0.1], [1.0, 0.9]]}));
    r.ok("grade_node", json!({"op": "set", "node": a, "values": {"label": "first", "lut": "builtin:noir", "lut_mix": 0.5}}));
    r.set(&a, json!({"qual_on": true, "exposure": 1.0, "blur": 4.0}));
    assert!(apart(&r.shown(0), &graded) > 0.05);
    r.ok("grade", json!({"op": "reset", "clip": r.clip(0), "node": a}));
    r.is(0, &map(&codes, OFFSET), "the first node reset");
    r.is(1, &graded, "another clip");
    let g = r.grade(0).unwrap();
    let n = &g.nodes[0];
    assert_eq!((n.label.as_str(), g.nodes.len(), g.output), ("first", 2, g.nodes[1].id), "the node stays where it is");
    assert_eq!(g.nodes[1].inputs, [n.id]);
    let s = schemas::node();
    for d in s.defs {
        assert_eq!(n.params.value(s, d.id, pn_base::Time::ZERO), d.def, "{}", d.id);
    }
    assert!(n.lut.is_empty() && n.curves == Default::default(), "{n:?}");
    r.ok("history", json!({"op": "undo"}));
    assert!(apart(&r.shown(0), &graded) > 0.05, "undone");
    // the whole grade
    r.ok("grade", json!({"op": "reset", "clips": [r.clip(0)]}));
    r.is(0, &codes, "the whole grade reset");
    assert!(r.grade(0).is_none());
    r.is(1, &graded, "another clip");
    // several at once, one step
    r.two_nodes(0);
    let steps = r.app.engine.doc.history().len();
    r.ok("grade", json!({"op": "reset", "clips": [r.clip(0), r.clip(1)]}));
    assert_eq!(r.app.engine.doc.history().len(), steps + 1);
    (0..2).for_each(|k| r.is(k, &codes, "both reset"));
}
#[test]
fn nodes_and_grades_go_off_and_on() {
    let (r, codes) = rig("off", 2);
    let (a, b) = r.two_nodes(0);
    r.two_nodes(1);
    let graded = map(&codes, |c| OFFSET(GAIN(c)));
    let off = |node: &str, on: bool| r.ok("grade_node", json!({"op": "set", "node": node, "values": {"enabled": on}}));
    off(&a, false);
    r.is(0, &map(&codes, OFFSET), "the first node off");
    off(&b, false);
    r.is(0, &codes, "both off");
    off(&a, true);
    r.is(0, &map(&codes, GAIN), "the first on");
    off(&b, true);
    r.is(0, &graded, "both on");
    r.ok("grade", json!({"op": "disable", "clips": [r.clip(0)]}));
    r.is(0, &codes, "the whole grade off");
    r.is(1, &graded, "another clip");
    r.ok("grade", json!({"op": "enable", "clips": [r.clip(0)]}));
    r.is(0, &graded, "the whole grade on");
}
/// A LUT that a tetrahedral, trilinear or any other interpolation gives exactly: linear, with the channels turned.
const TURN: fn(V3) -> V3 = |c| [0.1 + 0.5 * c[1], 0.05 + 0.6 * c[2], 0.2 + 0.4 * c[0]];
fn cube(name: &str, f: fn(V3) -> V3) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/input").join(format!("{name}.cube"));
    let mut t = String::from("LUT_3D_SIZE 5\n");
    for i in 0..125 {
        let o = f([i % 5, i / 5 % 5, i / 25].map(|v| v as f64 / 4.0));
        t += &format!("{:.7} {:.7} {:.7}\n", o[0], o[1], o[2])
    }
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, t).unwrap();
    p.to_string_lossy().into_owned()
}
#[test]
fn a_lut_comes_after_the_tools_of_its_node_and_before_the_next_node() {
    let (r, codes) = rig("lut", 3);
    let turn = cube("turn", TURN);
    // an identity changes nothing
    r.ok("lut", json!({"op": "apply", "clips": [r.clip(0)], "lut": cube("same", |c| c)}));
    r.is(0, &codes, "an identity");
    assert!(r.grade(0).unwrap().nodes[0].lut.ends_with("same.cube"));
    // the node named; the picture is LUT(tools of the node), then the next node
    let (a, b) = r.two_nodes(0);
    r.ok("grade_node", json!({"op": "set", "node": a, "values": {"lut": ""}}));
    r.ok("lut", json!({"op": "apply", "targets": [a], "lut": turn}));
    let want = map(&codes, |c| OFFSET(TURN(GAIN(c))));
    for (other, what) in
        [(map(&codes, |c| OFFSET(GAIN(TURN(c)))), "before the tools"), (map(&codes, |c| TURN(OFFSET(GAIN(c)))), "after the next node")]
    {
        assert!(apart(&want, &other) > 0.02, "{what} looks alike")
    }
    r.is(0, &want, "in the first node");
    // without a node: the last corrector
    r.ok("grade_node", json!({"op": "set", "node": a, "values": {"lut": ""}}));
    r.ok("lut", json!({"op": "apply", "clips": [r.clip(0)], "lut": turn}));
    r.is(0, &map(&codes, |c| TURN(OFFSET(GAIN(c)))), "in the last node");
    // how much of it
    for mix in [0.0, 0.25, 1.0] {
        r.ok("lut", json!({"op": "apply", "targets": [b], "lut": turn, "mix": mix}));
        let want = map(&codes, |c| {
            let c = OFFSET(GAIN(c));
            let t = TURN(c);
            [0, 1, 2].map(|k| c[k] + (t[k] - c[k]) * mix)
        });
        r.is(0, &want, &format!("mix {mix}"));
    }
    // the whole desk of one node, then its LUT
    r.set(&format!("node:{}/1", r.clips()[1].id), json!({"gain": [1.2, 0.9, 1.0, 1.0], "offset": [0.0, 0.03, -0.05, 0.02]}));
    r.ok("grade", json!({"op": "set_curve", "clip": r.clip(1), "curve": "g", "points": [[0.0, 0.1], [1.0, 0.8]]}));
    r.ok("lut", json!({"op": "apply", "clips": [r.clip(1)], "lut": turn}));
    r.is(
        1,
        &map(&codes, |c| {
            let c = OFFSET(GAIN(c));
            TURN([c[0], 0.1 + 0.7 * c[1], c[2]])
        }),
        "after the curve",
    );
    // 1D, several clips at once, clear
    let p = std::path::Path::new(&turn).with_file_name("one.cube");
    std::fs::write(&p, "LUT_1D_SIZE 2\n0.1 0.0 0.2\n0.9 0.5 1.0\n").unwrap();
    r.ok("grade", json!({"op": "reset", "clips": [r.clip(0), r.clip(1), r.clip(2)]}));
    r.ok("lut", json!({"op": "apply", "clips": [r.clip(0), r.clip(2)], "lut": p}));
    let one = map(&codes, |c| [0.1 + 0.8 * c[0], 0.5 * c[1], 0.2 + 0.8 * c[2]]);
    r.is(0, &one, "1D");
    r.is(1, &codes, "another clip");
    r.is(2, &one, "1D");
    r.ok("lut", json!({"op": "clear", "clips": [r.clip(2)]}));
    r.is(2, &codes, "cleared");
}
/// The LUT as the conversion: fed with the codes of the space it expects, its codes read as the space it emits.
#[test]
fn a_camera_lut_reads_and_writes_the_spaces_that_were_said() {
    let r = Rig::new("camera-lut", 1);
    let reference = reference();
    let codes: Vec<V3> = rows(&reference["codes"]).iter().map(|c| c.map(|v| v / 65535.0)).collect();
    let soft: fn(V3) -> V3 = |c| [0.3 + 0.2 * c[1], 0.32 + 0.2 * c[0], 0.28 + 0.2 * c[2]];
    let lut = cube("soft", soft);
    r.ok("color_manage", json!({"op": "input", "ids": [r.addr(0)], "space": "nlog"}));
    r.ok("color_manage", json!({"op": "set", "values": {"output": "rec709"}}));
    // the codes of the camera as they are
    r.ok("grade", json!({"op": "pipeline", "clips": [r.clip(0)], "mode": "lut", "lut": lut, "lut_input": "native"}));
    r.is(0, &map(&codes, soft), "native");
    r.ok("lut", json!({"op": "apply", "clips": [r.clip(0)], "lut": lut, "stage": "camera", "lut_input": "nlog"}));
    r.is(0, &map(&codes, soft), "the space of the camera");
    // another space: the codes are converted first
    let slog = rows(&reference["nlog as slog3-sgamut3cine"]);
    assert!(apart(&slog, &codes) > 0.1);
    r.ok("grade", json!({"op": "pipeline", "clips": [r.clip(0)], "mode": "lut", "lut": lut, "lut_input": "slog3-sgamut3cine"}));
    r.is(0, &map(&slog, |c| soft(c.map(|v| v.clamp(0.0, 1.0)))), "S-Log3");
    // what it emits: P3 primaries and the sRGB curve, seen on a Rec.709 output of gamma 2.4
    r.ok(
        "grade",
        json!({"op": "pipeline", "clips": [r.clip(0)], "mode": "lut", "lut": lut, "lut_input": "native", "lut_output": "display-p3"}),
    );
    let p3 = [[1.2249401, -0.2249402, 0.0], [-0.0420569, 1.0420571, 0.0], [-0.0196376, -0.0786361, 1.0982735]];
    let want = map(&codes, |c| {
        let l = soft(c).map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
        [0, 1, 2].map(|i| (0..3).map(|k| p3[i][k] * l[k]).sum::<f64>().max(0.0).powf(1.0 / 2.4))
    });
    assert!(apart(&want, &map(&codes, soft)) > 0.01);
    r.is(0, &want, "P3");
    // nothing left of it
    r.ok("grade", json!({"op": "pipeline", "clips": [r.clip(0)], "mode": "inherit"}));
    assert!(apart(&r.shown(0), &want) > 0.05);
}
#[test]
fn a_copy_is_the_grade_of_the_source() {
    let (r, codes) = rig("copy", 3);
    let (a, _) = r.two_nodes(0);
    r.ok("grade_node", json!({"op": "window_add", "node": a, "shape": "circle"}));
    r.ok("grade", json!({"op": "pipeline", "clips": [r.clip(0)], "mode": "managed"}));
    // the targets have grades of their own
    for k in [1, 2] {
        r.set(&format!("node:{}/1", r.clips()[k].id), json!({"lift": [0.2, 0.0, 0.0, 0.0]}));
    }
    let source = r.shown(0);
    assert!(apart(&source, &r.shown(1)) > 0.05 && apart(&source, &codes) > 0.02);
    r.ok("grade", json!({"op": "apply", "from": r.clip(0), "clips": [r.clip(1)]}));
    r.is(1, &source, "applied");
    r.ok("grade", json!({"op": "copy", "clip": r.clip(0)}));
    r.ok("grade", json!({"op": "apply", "clips": [r.clip(2)]}));
    r.is(2, &source, "pasted");
    let g = r.grade(0).unwrap();
    for k in [1, 2] {
        let c = r.grade(k).unwrap();
        assert_eq!(c.nodes.len(), 2, "what was there is gone");
        for (x, y) in g.nodes.iter().zip(&c.nodes) {
            assert_eq!((&x.params, x.windows.len()), (&y.params, y.windows.len()));
            assert_ne!(x.id, y.id, "nodes of its own");
        }
        assert_eq!(c.output, c.nodes[1].id);
    }
    // a copy is not a link
    r.set(&r.node(1, 0), json!({"gain": [2.0, 2.0, 2.0, 1.0]}));
    r.is(0, &source, "the source");
    r.is(2, &source, "the other copy");
    r.ok("history", json!({"op": "undo"}));
    r.ok("history", json!({"op": "undo"}));
    assert!(apart(&r.shown(2), &source) > 0.05, "undone: its own grade is back");
}
/// Codes of the working space on five displays, without tone mapping.
#[test]
fn every_output_is_its_display() {
    let (r, _) = rig("outputs", 1);
    let reference = reference();
    let mut last: Option<Vec<V3>> = None;
    for (id, want) in reference["outputs"].as_object().unwrap() {
        r.ok("color_manage", json!({"op": "set", "values": {"output": id}}));
        let got = r.shown(0);
        let mut n = 0;
        for (g, w) in got.iter().zip(want.as_array().unwrap()).filter(|x| !x.1.is_null()) {
            let w: V3 = std::array::from_fn(|k| w[k].as_f64().unwrap());
            // half of a step of the half floats that the picture is of (files are worked out in 32 bits: files_exact.rs)
            assert!((0..3).all(|k| (g[k] - w[k]).abs() < 2.6e-4), "{id}: {g:.5?}, the display wants {w:.5?}");
            n += 1
        }
        assert!(n >= 12, "{id}: {n} patches");
        if let Some(l) = last {
            assert!(apart(&l, &got) > 0.004, "{id} is the same as the one before")
        }
        last = Some(got)
    }
}
