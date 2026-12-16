//! A large film as a person goes through it with the commands of the window: 10,000 clips in 100 timelines and 5,000 media (`system::large_film`), opened,
//! a clip of the open timeline changed, another timeline opened (by its tab) and a third by its name, saved and the change undone (core-scale, "lazy timeline
//! loading").
use crate::harness::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::Path;

fn call(a: &App, tool: &str, args: Value) -> Result<pn_commands::Out> {
    pn_gpu::autorelease(|| a.call(&Ctx::none(), tool, args))
}
/// Open, first edit, another timeline, one by name, save, undo of `f`, so many times; a new project between them (not measured). `bytes`: `f` is written of them
/// again before each open (not measured), so that what was saved of it is never what is opened.
fn steps(c: &mut Cx, a: &App, f: &Path, bytes: Option<&[u8]>) -> Result<()> {
    let (mut all, mut first) = (Steps::new(6), Steps::new(6));
    for k in 0..c.scaled(12) + 1 {
        call(a, "project", json!({"op": "new", "name": "x", "discard": true}))?;
        if let Some(b) = bytes {
            std::fs::write(f, b)?;
        }
        // (the first round is left out: what is made once in a process)
        let st_now = if k == 0 { &mut first } else { &mut all };
        st_now.time(0, || call(a, "project", json!({"op": "open", "path": f, "discard": true})))?;
        let p = a.project();
        let seq = p.active().context("no timeline is open")?;
        let clip = seq.video.first().and_then(|t| t.clips.get(20 + k % 20)).context("no clip")?.id;
        st_now.time(1, || call(a, "param_set", json!({"target": format!("clip:{clip}"), "values": {"opacity": 40 + k % 40}})))?;
        // another tab, as the window opens it (by its id), and a third by its name, as an agent may
        let other = *p.sequences.keys().nth(1 + (k * 7) % 99).context("no other timeline")?;
        st_now.time(2, || call(a, "timeline", json!({"op": "activate", "timeline": format!("timeline:{other}")})))?;
        let named = format!("Reel {}", 1 + (k * 7 + 49) % 99);
        st_now.time(3, || call(a, "timeline", json!({"op": "activate", "name": named})))?;
        st_now.time(4, || call(a, "project", json!({"op": "save"})))?;
        st_now.time(5, || call(a, "history", json!({"op": "undo"})))?;
    }
    c.steps(&["open", "edit", "second", "named", "save", "undo"], all);
    Ok(())
}
pub fn add(s: &mut Suite) {
    for (id, about, copy) in [
        ("film.large", "a film of 10,000 clips in 100 timelines that this version saved: open, the first edit, another timeline, save, undo", false),
        ("film.large.copy", "the same of a copy of its bytes that no version noted (read whole)", true),
    ] {
        s.add(Weight::Cpu, id, about, move |c| {
            let dir = crate::telemetry::workspace_root().join("target/scratch/perf/film-later").join(format!("{}", std::process::id()));
            std::fs::create_dir_all(&dir)?;
            let saved = dir.join("large.pounce");
            let a = App::new(Engine::with(Document::new(super::system::large_film())));
            call(&a, "project", json!({"op": "save_as", "path": saved, "overwrite": true}))?;
            call(&a, "project", json!({"op": "new", "name": "x", "discard": true}))?;
            let bytes = std::fs::read(&saved)?;
            c.value("film", crate::result::Kind::Bytes, bytes.len() as f64);
            let r = if copy { steps(c, &a, &dir.join("copy.pounce"), Some(&bytes)) } else { steps(c, &a, &saved, None) };
            drop(a);
            // (only the folder that was made here, by its name)
            let _ = std::fs::remove_dir_all(&dir);
            r
        });
    }
}
