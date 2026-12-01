//! trans-jump-smooth, "face-aware": the command finds the faces on either side of a cut that becomes smooth, in rendered people whose places are known.
#[path = "../../vision/tests/common/people.rs"]
#[allow(dead_code)]
mod people;
use people::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: u32 = 960;
const H: u32 = 540;
struct Rig {
    app: Arc<App>,
    dir: std::path::PathBuf,
    clips: Vec<String>,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    /// Pictures of these people, one after the other.
    fn new(name: &str, shots: &[Vec<Place>]) -> Rig {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/b_faces/{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: W, height: H, rate: FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 5, ..Default::default() })], ..Default::default() });
        let mut r = Rig { app: App::new(Engine::with(Document::new(p))), dir, clips: vec![] };
        for (k, s) in shots.iter().enumerate() {
            let i = portrait(W, H, s, 1.0);
            let px = i.bgra.chunks_exact(4).map(|c| [c[2] as f32 / 255.0, c[1] as f32 / 255.0, c[0] as f32 / 255.0, 1.0]).collect();
            let f = r.dir.join(format!("{k}.png"));
            std::fs::write(&f, pn_media::encode_image(&pn_media::Image { w: W, h: H, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
            let m = r.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
            let c = r.ok("place", json!({"source": {"media": m, "duration": "2"}, "mode": "overwrite", "at": format!("{}", 2 * k), "track": "V1"}))["video"][0].as_str().unwrap().to_string();
            r.clips.push(c)
        }
        r
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        pn_gpu::autorelease(|| self.app.call(&Ctx::none(), tool, a.clone())).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    /// The faces that the transition between the first two has.
    fn faces(&self) -> Option<[[f32; 4]; 2]> {
        let s = self.app.engine.doc.snapshot().active().unwrap().clone();
        let t = s.video[0].clips[1].head.clone().or_else(|| s.video[0].clips[0].tail.clone())?;
        assert_eq!(t.kind, "morph_cut");
        let of = |id: &str| t.params.find(id).map(|_| t.params.value(schemas::transition("morph_cut").unwrap(), id, Time::ZERO));
        Some([of("face_a")?, of("face_b")?])
    }
    fn smooth(&self, more: Value) -> Value {
        let mut a = json!({"op": "add", "clips": [self.clips[0], self.clips[1]], "type": "morph_cut", "dur": "12f"});
        more.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
        self.ok("transition", a)
    }
}
fn at(id: usize, head: [f32; 2], size: f32) -> Place {
    Place { who: Person::cast(id), head, size }
}
/// One person who sits a little elsewhere behind the cut: both faces are found where they are, and as large as they are.
#[test]
fn the_faces_beside_a_cut_are_found() {
    for (a, b) in [(at(1, [0.42, 0.42], 0.2), at(1, [0.52, 0.45], 0.23)), (at(2, [0.6, 0.45], 0.22), at(2, [0.5, 0.42], 0.2))] {
        let heads = [(a.head, a.size), (b.head, b.size)];
        let r = Rig::new(&format!("two-{}", (a.head[0] * 100.0) as u32), &[vec![a], vec![b]]);
        r.smooth(json!({}));
        let f = r.faces().expect("no faces");
        println!("FACES {f:?} of {heads:?}");
        for (f, (h, s)) in f.iter().zip(heads) {
            assert!((f[0] - h[0]).abs() < 0.04, "{f:?} of {h:?}");
            // a face is about 1.45 heads' sizes high (vision/tests/faces.rs)
            assert!((f[3] * 2.0 / (s * 1.45) - 1.0).abs() < 0.35, "{f:?} of {s}");
        }
        let (moved, want) = ([f[1][0] - f[0][0], f[1][1] - f[0][1]], [heads[1].0[0] - heads[0].0[0], heads[1].0[1] - heads[0].0[1]]);
        assert!((moved[0] - want[0]).abs() < 0.02 && (moved[1] - want[1]).abs() < 0.03, "{moved:?} {want:?}");
    }
}
/// Of several the one that is the same as far as size and place tell; none where there is nobody, or where only a look is asked for.
#[test]
fn the_same_face_is_taken_and_no_other() {
    let r = Rig::new("more", &[vec![at(1, [0.3, 0.42], 0.22)], vec![at(3, [0.75, 0.42], 0.3), at(1, [0.34, 0.43], 0.22)]]);
    r.smooth(json!({}));
    let f = r.faces().expect("no faces");
    assert!((f[0][0] - 0.3).abs() < 0.04 && (f[1][0] - 0.34).abs() < 0.04, "{f:?}");
    let r = Rig::new("nobody", &[vec![], vec![at(1, [0.5, 0.42], 0.22)]]);
    r.smooth(json!({}));
    assert_eq!(r.faces(), None);
    let r = Rig::new("look", &[vec![at(1, [0.4, 0.42], 0.22)], vec![at(1, [0.5, 0.42], 0.22)]]);
    r.smooth(json!({"dry_run": true}));
    assert!(r.app.engine.doc.snapshot().active().unwrap().video[0].clips.iter().all(|c| c.head.is_none() && c.tail.is_none()));
}
