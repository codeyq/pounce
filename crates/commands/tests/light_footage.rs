//! How long the light of real footage takes to be measured (fx op=measure), and how often it is there in the time that an edit of a person gives it. On the camera
//! kit; a measurement, run alone: `cargo test --test light_footage -- --ignored --nocapture`.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

const CAMERAS: [&str; 6] = ["NIKON Z f", "SONY ILCE-7RM5", "DJI Osmo Pocket 4", "DJI Mini 4 Pro", "iPhone 17 Pro", "HD"];
const EDITS: usize = 20;

fn clips(camera: &str) -> Vec<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../media/kit").join(camera);
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "MP4" || e == "MOV")).collect();
    v.sort();
    v
}
#[test]
#[ignore = "measures real footage; run alone on a quiet machine"]
fn how_long_the_light_of_footage_takes() {
    let call = |app: &App, who: &'static str, tool: &str, a: Value| app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    for camera in CAMERAS {
        for path in clips(camera) {
            let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
            p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: 3840, height: 2160, rate: FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 5, ..Default::default() })], ..Default::default() });
            let app = App::new(Engine::with(Document::new(p)));
            let m = call(&app, "", "media_import", json!({"paths": [path]}))["imported"][0]["id"].clone();
            let name = format!("{camera}/{}", path.file_name().unwrap().to_string_lossy());
            if m.is_null() {
                println!("LIGHT {name}: not imported");
                continue;
            }
            let clip = call(&app, "", "place", json!({"source": {"media": m}, "mode": "overwrite", "at": "0", "track": "V1"}))["video"][0].as_str().unwrap().to_string();
            let seq = || app.engine.doc.snapshot().active().unwrap().clone();
            let secs = seq().video[0].clips[0].dur.secs();
            let f = call(&app, "", "fx", json!({"op": "add", "target": clip, "type": "glow"}))["fx"][0].as_str().unwrap().to_string();
            let t = Instant::now();
            let o = call(&app, "", "fx", json!({"op": "measure", "fx": f}));
            let cold = t.elapsed().as_secs_f64() * 1e3;
            let node = call(&app, "", "grade_node", json!({"op": "add", "clip": clip}))["node"].clone();
            let node = node.as_str().map(str::to_string).unwrap_or_else(|| format!("node:{}/{node}", &clip[5..]));
            let mut agent = vec![];
            for k in 0..5 {
                let t = Instant::now();
                call(&app, "", "grade_node", json!({"op": "set", "node": node, "values": {"exposure": 0.1 * (k + 1) as f64}}));
                agent.push(t.elapsed().as_secs_f64() * 1e3)
            }
            // a person: how long the call itself takes, when the number is there, and whether it is
            let (mut held, mut there, mut fresh) = (vec![], vec![], 0);
            for k in 0..EDITS {
                let t = Instant::now();
                call(&app, "person", "grade_node", json!({"op": "set", "node": node, "values": {"exposure": -0.05 * (k + 1) as f64}}));
                held.push(t.elapsed().as_secs_f64() * 1e3);
                while app.light_follows() {
                    app.light_followed(false);
                    std::thread::sleep(std::time::Duration::from_millis(1))
                }
                there.push(t.elapsed().as_secs_f64() * 1e3);
                let s = seq();
                let c = &s.video[0].clips[0];
                let l = c.fx[0].light.unwrap();
                fresh += (l.of == pn_model::found_light::FoundLight::of(&app.engine.doc.snapshot(), c, c.fx[0].id)) as usize;
                // the last one has ended: the next is measured by itself
                std::thread::sleep(std::time::Duration::from_millis(250))
            }
            let mid = |v: &mut Vec<f64>| {
                v.sort_by(f64::total_cmp);
                (v[v.len() / 2], v[v.len() - 1])
            };
            let (a, h, w) = (mid(&mut agent), mid(&mut held), mid(&mut there));
            println!("LIGHT {name} {secs:.1} s: light {} ; first {cold:.0} ms ; an agent's edit {:.0} (most {:.0}) ms ; a person's call {:.0} (most {:.0}) ms ; number there after {:.0} (most {:.0}) ms ; in time {fresh} of {EDITS}", o["measured"][0]["light"], a.0, a.1, h.0, h.1, w.0, w.1);
        }
    }
}
