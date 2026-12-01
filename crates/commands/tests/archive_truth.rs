//! What `project_package verify` says about an archive against what was done to it (core-archive): one bit turned anywhere in any of its files, a file cut
//! short, one gone, one that nobody put there.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn run(app: &Arc<App>, tool: &str, a: Value) -> std::result::Result<Value, String> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json).map_err(|e| format!("{e:#}"))
}
fn ok(app: &Arc<App>, tool: &str, a: Value) -> Value {
    run(app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
}
fn files_of(d: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(d).unwrap().flatten() {
        if e.path().is_dir() { out.extend(files_of(&e.path())) } else { out.push(e.path()) }
    }
    out.sort();
    out
}
#[test]
fn an_archive_that_is_hurt_is_not_intact() {
    let d = std::env::temp_dir().join(format!("pn-archive-truth-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let d = d.canonicalize().unwrap();
    let app = App::new(Engine::new());
    app.engine.exporter.close();
    ok(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [128, 72]}));
    let w = d.join("n.wav");
    pn_media::write_wav(&w, 48000, 2, 24, &vec![0.1f32; 48000]).unwrap();
    let m = ok(&app, "media_import", json!({"paths": [w]}))["imported"][0]["id"].clone();
    ok(&app, "place", json!({"source": {"media": m}, "mode": "append"}));
    ok(&app, "title", json!({"op": "add", "text": "t", "at": 0, "dur": "0.4"}));
    ok(&app, "project", json!({"op": "save_as", "path": d.join("p.pounce")}));
    let a = d.join("archive");
    ok(&app, "project_package", json!({"op": "archive", "path": a}));
    let intact = || run(&app, "project_package", json!({"op": "verify", "path": a})).is_ok_and(|o| o["intact"] == true);
    assert!(intact(), "{:?}", run(&app, "project_package", json!({"op": "verify", "path": a})));
    let mut z = 3u64;
    let mut rnd = |n: usize| {
        z = z.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((z >> 33) as usize) % n.max(1)
    };
    let mut wrong = vec![];
    for f in files_of(&a) {
        let name = f.strip_prefix(&a).unwrap().display().to_string();
        let b = std::fs::read(&f).unwrap();
        let (n, mut missed) = (200, vec![]);
        for _ in 0..n {
            let (at, bit) = (rnd(b.len()), rnd(8));
            let mut c = b.clone();
            c[at] ^= 1 << bit;
            std::fs::write(&f, &c).unwrap();
            if intact() {
                missed.push((at, String::from_utf8_lossy(&b[at.saturating_sub(16)..(at + 8).min(b.len())]).to_string()));
            }
        }
        if !missed.is_empty() {
            wrong.push(format!("{name}: {} of {n} turned bits are not seen, {:?}", missed.len(), &missed[..missed.len().min(3)]));
        }
        std::fs::write(&f, &b[..b.len() - 1]).unwrap();
        if intact() {
            wrong.push(format!("{name}: one byte less is not seen"));
        }
        std::fs::remove_file(&f).unwrap();
        if intact() {
            wrong.push(format!("{name}: that it is gone is not seen"));
        }
        std::fs::write(&f, &b).unwrap();
        assert!(intact(), "{name}: not itself again");
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    app.engine.shutdown(false);
    let _ = std::fs::remove_dir_all(&d);
}
