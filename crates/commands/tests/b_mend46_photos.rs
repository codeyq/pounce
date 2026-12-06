//! Photos written again (`again`): an agent that asks for it replaces what an earlier export made of these photos, as with `overwrite`, and the person is asked
//! about those files first, as about every file that an agent replaces and did not make itself.
mod cutting;
mod photos;
use photos::*;
use pn_base::Result;
use pn_commands::Ctx;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Says yes, and keeps what it was asked about.
struct Yes(Mutex<Vec<String>>);
impl pn_commands::activity::Gate for Yes {
    fn admit(&self, op: &pn_commands::activity::Op, _: &Value, _: &(dyn Fn() -> bool + Sync)) -> Result<()> {
        self.0.lock().unwrap().push(format!("{} {:?}", op.tool, op.about.needs));
        Ok(())
    }
}
fn paths(o: &Value) -> Vec<PathBuf> {
    o["photos"].as_array().into_iter().flatten().filter_map(|p| p["path"].as_str()).map(PathBuf::from).collect()
}
/// The person has exported a photo; it is edited since. An agent writes it again, by `photo op=export` and by a job of the queue: the person is asked about the file that
/// goes, and it is replaced. Nothing else of the folder is asked about.
#[test]
fn again_asks_the_person_about_what_it_replaces() {
    let d = desk("b-mend46-again");
    let id = d.photo("a.jpg", USUAL);
    let o = d.f.call("photo", json!({"op": "album", "name": "A", "ids": [id]}));
    let c = o["added"][0]["clip"].as_str().unwrap().to_string();
    let to = d.dir.join("out");
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(to.join("theirs.png"), "the person's").unwrap();
    let a = paths(&d.f.call("photo", json!({"op": "export", "ids": [c], "folder": to, "format": "png", "space": "srgb"})))[0].clone();
    let app = d.f.app.clone();
    let mut bad = vec![];
    for (n, (tool, args)) in [
        ("photo", json!({"op": "export", "ids": [c], "folder": to, "format": "png", "space": "srgb", "again": true})),
        ("render", json!({"op": "add", "photos": [c], "path": to, "values": {"format": "png", "space": "srgb", "again": true}})),
    ]
    .into_iter()
    .enumerate()
    {
        // (what the person writes again is theirs, also where the agent has written it before)
        d.f.call("photo", json!({"op": "edit", "ids": [c], "values": {"exposure": 0.2 + n as f64}}));
        assert_eq!(paths(&d.f.call("photo", json!({"op": "export", "ids": [c], "folder": to, "format": "png", "space": "srgb", "again": true}))), [a.clone()]);
        d.f.call("photo", json!({"op": "edit", "ids": [c], "values": {"exposure": 0.5 + n as f64}}));
        let was = std::fs::read(&a).unwrap();
        let gate = Arc::new(Yes(Mutex::default()));
        app.activity.set_gate(Some(gate.clone()));
        let r = app.call(&Ctx { actor: "agent:robot", ..Ctx::none() }, tool, args.clone()).map(|o| o.json).map_err(|e| format!("{e:#}"));
        if let Ok(o) = &r
            && tool == "render"
        {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
            while app.engine.exporter.status(o["job"].as_str().unwrap()[4..].parse().unwrap()).is_none_or(|s| s.live()) {
                assert!(std::time::Instant::now() < end, "it does not end");
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
        }
        app.activity.set_gate(None);
        let asked = gate.0.lock().unwrap().join("\n");
        if r.is_err() || std::fs::read(&a).unwrap() == was || !asked.contains("a.png") || asked.contains("theirs.png") {
            bad.push(format!("{tool}: {r:?}; asked: {asked}"))
        }
        assert_eq!(std::fs::read_to_string(to.join("theirs.png")).unwrap(), "the person's");
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
