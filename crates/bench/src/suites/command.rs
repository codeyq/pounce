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
