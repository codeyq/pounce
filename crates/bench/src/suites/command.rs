//! Commands: what every menu item, shortcut and agent call costs on top of the work itself.
use crate::harness::*;
use crate::result::Kind;
use crate::scene;
use pn_base::*;
use pn_commands::{App, Ctx, find, tools};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

fn app(clips: usize) -> Arc<App> {
    App::new(Engine::with(Document::new(scene::project(clips))))
}
fn call(a: &App, tool: &str, args: Value) -> Result<pn_commands::Out> {
    a.call(&Ctx::none(), tool, args)
}
pub fn add(s: &mut Suite) {
    s.add(Weight::Cpu, "command.memory.later", "what the program holds of a film of 10,128 clips in 100 timelines once File > Open has opened it: read later, and read whole", |c| {
        use super::model::{large_film, settled};
        let dir = std::env::temp_dir().join(format!("pounce-bench-open-later-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let f = dir.join("large.pounce");
        Document::new(large_film()).save(Some(&f))?;
        let whole = dir.join("whole.pounce");
        std::fs::write(&whole, std::fs::read(&f)?)?;
        let held = |g: &std::path::Path| -> Result<(f64, usize)> {
            let a = App::new(Engine::new());
            settled();
            let b0 = crate::alloc::live_bytes();
            a.call(&Ctx { actor: "person", ..Ctx::none() }, "project", json!({"op": "open", "path": g, "discard": true}))?;
            settled();
            let held = (crate::alloc::live_bytes() - b0) as f64;
            let unread = a.project().sequences.unread();
            drop(a);
            Ok((held, unread))
        };
        let (later, unread) = held(&f)?;
        let (all, none) = held(&whole)?;
        for x in [&f, &whole] {
            let _ = std::fs::remove_file(x);
        }
        ensure!(unread == 99 && none == 0, "read later: {unread} unread; read whole: {none}");
        c.value("bytes_read_later", Kind::Bytes, later);
        c.value("bytes_read_whole", Kind::Bytes, all);
        Ok(())
    });
    // the usual edits of the open timeline of the large film, as a person and as an agent make them (`core-scale`: edit commit < 8 ms): five of each kind,
    // one after the other, in a film that was just opened (the same edit over and over says little of the first ones)
    for (who, actor) in [("person", "person"), ("agent", "agent:bench")] {
        let about = format!("edits of a film of 10,128 clips in 100 timelines that File > Open has just opened, by {who}: the whole call");
        s.add(Weight::Cpu, format!("command.edits.later.{who}"), about, move |c| {
            const KINDS: [&str; 6] = ["marker", "parameter", "split", "ripple_trim", "ripple_delete", "insert"];
            let dir = std::env::temp_dir().join(format!("pounce-bench-edits-later-{who}-{}", std::process::id()));
            std::fs::create_dir_all(&dir)?;
            let f = dir.join("large.pounce");
            Document::new(super::model::large_film()).save(Some(&f))?;
            let ctx = Ctx { actor, ..Ctx::none() };
            let mut steps = Steps::new(KINDS.len());
            let mut round = || -> Result<()> {
                let a = App::new(Engine::new());
                a.call(&Ctx { actor: "person", ..Ctx::none() }, "project", json!({"op": "open", "path": f, "discard": true}))?;
                let shot = |m: usize| format!("clip:{}", a.project().active().map_or(0, |s| s.video[0].clips[m].id));
                for (j, kind) in KINDS.iter().enumerate() {
                    for i in 0..5 {
                        let (tool, args) = match *kind {
                            "marker" => ("marker", json!({"op": "add", "at": format!("{}f", i * 7 + 3), "name": "m"})),
                            "parameter" => ("param_set", json!({"target": shot(40 + i), "values": {"opacity": 50 + i}})),
                            "split" => ("edit", json!({"op": "split", "clips": [shot(100 + 2 * i)], "at": format!("{}f", (100 + i) * 50 + 20)})),
                            "ripple_trim" => ("trim", json!({"op": "ripple", "clip": shot(5 + i), "edge": "tail", "delta": "-2f"})),
                            "ripple_delete" => ("edit", json!({"op": "ripple_delete", "clips": [shot(10 + i)]})),
                            _ => ("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "20f"}, "mode": "insert", "at": format!("{}f", i * 50), "track": "V1"})),
                        };
                        // (a refused edit is fast and proves nothing)
                        steps.time(j, || a.call(&ctx, tool, args))?;
                    }
                }
                ensure!(a.project().sequences.unread() == 99, "the edits read {} timelines", 99 - a.project().sequences.unread());
                Ok(())
            };
            let done = (0..c.scaled(6)).try_for_each(|_| round());
            let _ = std::fs::remove_file(&f);
            let _ = std::fs::remove_dir(&dir);
            done?;
            c.steps(&KINDS, steps);
            Ok(())
        });
    }
    s.add(Weight::Cpu, "command.dispatch", "call a command that does nothing (argument check, schema, dispatch)", |c| {
        let a = app(100);
        call(&a, "app_info", json!({"topic": "time"}))?;
        c.cpu(|| call(&a, "app_info", json!({"topic": "time"})).is_ok());
        Ok(())
    });
    s.key();
    s.add(Weight::Cpu, "command.schema.param_set", "build the JSON schema of one command (every call does)", |c| {
        let t = find("param_set").context("no param_set")?;
        c.cpu(|| t.input_schema());
        Ok(())
    });
    s.add(Weight::Cpu, "command.schema.all", "build all schemas (tools/list)", |c| {
        c.param("tools", tools::all().len());
        let n: usize = tools::all().iter().map(|t| t.input_schema().to_string().len() + t.desc.len()).sum();
        c.value("bytes", Kind::Info, n as f64);
        c.cpu(|| tools::all().iter().map(|t| t.input_schema()).collect::<Vec<_>>());
        Ok(())
    });
    s.add(Weight::Cpu, "command.unknown", "a mistyped command (nearest-name suggestions)", |c| {
        let a = app(100);
        c.cpu(|| call(&a, "timelin_get", json!({})).is_err());
        Ok(())
    });
    // (id, about, tool, arguments for the project with a middle clip)
    type Make = fn(Id, usize) -> Value;
    let cases: &[(&str, &str, &str, Make, usize, bool)] = &[
        (
            "command.param_set.5k",
            "set a parameter of one clip of 5,000, with undo and semantic diff",
            "param_set",
            |c, k| json!({"target": format!("clip:{c}"), "values": {"opacity": 10 + k % 80}}),
            5_000,
            true,
        ),
        (
            "command.param_set.50k",
            "the same on 50,000 clips",
            "param_set",
            |c, k| json!({"target": format!("clip:{c}"), "values": {"opacity": 10 + k % 80}}),
            50_000,
            false,
        ),
        (
            "command.param_get.5k",
            "read all parameters of one clip",
            "param_get",
            |c, _| json!({"target": format!("clip:{c}"), "all": true}),
            5_000,
            false,
        ),
        ("command.timeline_get.5k", "compact timeline listing, 300 clips", "timeline_get", |_, _| json!({}), 5_000, false),
        (
            "command.timeline_get.clip.5k",
            "one clip of 5,000 in full",
            "timeline_get",
            |c, _| json!({"clips": [format!("clip:{c}")], "format": "full"}),
            5_000,
            false,
        ),
        (
            "command.select.5k",
            "resolve a selector over 5,000 clips",
            "select",
            |_, _| json!({"clips": ["track:V3 and graded and dur>2s"]}),
            5_000,
            false,
        ),
        ("command.project_get.5k", "project overview", "project_get", |_, _| json!({}), 5_000, false),
        ("command.media_get.200", "media listing of 200 items", "media_get", |_, _| json!({}), 5_000, false),
        ("command.history.5k", "read the undo history", "history", |_, _| json!({"op": "list"}), 5_000, false),
    ];
    for &(id, about, tool, make, clips, key) in cases {
        s.add(Weight::Cpu, id, about, move |c| {
            let a = app(clips);
            let (_, clip) = scene::middle(&a.project());
            let out = call(&a, tool, make(clip, 0))?;
            c.value("reply_bytes", Kind::Info, out.json.to_string().len() as f64);
            let (mut k, mut failed) = (0, None);
            c.cpu(|| {
                k += 1;
                if let Err(e) = call(&a, tool, make(clip, k)) {
                    failed.get_or_insert(e);
                }
            });
            // a refused command is fast and proves nothing
            failed.map_or(Ok(()), Err)
        });
        if key {
            s.key()
        }
    }
    s.add(Weight::Cpu, "command.batch100.5k", "100 parameter changes as one batch on 5,000 clips", |c| {
        let a = app(5_000);
        let ids: Vec<Id> = a.project().active().context("sequence")?.video.iter().flat_map(|t| t.clips.iter().map(|c| c.id)).take(100).collect();
        let ops = |k: usize| -> Value { json!({"ops": ids.iter().map(|i| json!({"tool": "param_set", "args": {"target": format!("clip:{i}"), "values": {"opacity": 10 + k % 80}}})).collect::<Vec<_>>()}) };
        call(&a, "batch", ops(0))?;
        c.events("", c.scaled(8), |k| call(&a, "batch", ops(k + 1)).map(|_| ()))
    });
    // what a colourist waits for when a grade goes to a monitor or a camera: the table made and written
    for n in [17usize, 33, 65] {
        s.add(Weight::System, format!("command.lut_export.{n}"), format!("lut export of an S-Log3 clip with 4 rich nodes to a .cube of {n} points"), move |c| {
            let (p, _) = scene::layers(3840, 2160, &[scene::LayerSpec { nodes: 4, kind: scene::Nodes::Rich, ..Default::default() }], |_, _, _| {});
            let a = App::new(Engine::with(Document::new((*p).clone())));
            let clip = a.project().active().and_then(|q| q.video.first()).and_then(|t| t.clips.first()).context("no clip")?.id;
            let dir = crate::telemetry::workspace_root().join("target/scratch/perf/lut-export").join(format!("{}-{n}", std::process::id()));
            std::fs::create_dir_all(&dir)?;
            let f = dir.join("grade.cube");
            let args = json!({"op": "export", "clip": format!("clip:{clip}"), "path": f, "size": n, "overwrite": true});
            let r = call(&a, "lut", args.clone()).and_then(|o| {
                c.value("reply_bytes", Kind::Info, o.json.to_string().len() as f64);
                c.value("file_bytes", Kind::Bytes, std::fs::metadata(&f)?.len() as f64);
                c.events("", c.scaled(12), |_| call(&a, "lut", args.clone()).map(|_| ()))
            });
            // (only the folder that was made here, by its name)
            let _ = std::fs::remove_dir_all(&dir);
            r
        });
    }
    s.add(Weight::System, "command.frame_get", "frame_get of a graded 4K timeline at 1280 px as JPEG: what an agent waits for", |c| {
        let (spec, path) = super::media::clip("zf-uhd60-hevc10")?;
        let p = super::play::timeline(&spec, &path, 2.0, &super::play::Load { nodes: 4, ..Default::default() })?;
        let a = App::new(Engine::with(Document::new(p)));
        call(&a, "frame_get", json!({"op": "frame", "at": ["0.5"]}))?;
        let mut r = crate::stats::Rng::new(3);
        c.events("", c.scaled(20), |_| {
            super::media::fresh_cache();
            call(&a, "frame_get", json!({"op": "frame", "at": [format!("{}f", r.below(110))]})).map(|o| drop(o.images))
        })
    });
    s.key();
    s.add(Weight::System, "command.contact_sheet", "contact sheet of 12 graded frames", |c| {
        let (spec, path) = super::media::clip("zf-uhd60-hevc10")?;
        let p = super::play::timeline(&spec, &path, 6.0, &super::play::Load { nodes: 4, ..Default::default() })?;
        let a = App::new(Engine::with(Document::new(p)));
        c.events("", c.scaled(5), |_| {
            super::media::fresh_cache();
            call(&a, "frame_get", json!({"op": "contact_sheet", "count": 12})).map(|o| drop(o.images))
        })
    });
}
