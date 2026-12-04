//! b-mend22 (the lead's word): programs of custom nodes that come into the open project with a merge, or with what others saved of a shared film (a
//! refresh, a save), are from elsewhere as those of a project that is opened: they are not drawn before the person at this Mac has reviewed them, the
//! call that brought them says so, and an agent that writes the same text again does not make it its own.
mod common;
use common::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};

pn_gpu::shader_host!();

/// (The library of programs is of the process: one at a time.)
static ONE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
const W: u32 = 64;

fn unique() -> u64 {
    (pn_base::sys::absolute_time() ^ std::process::id() as u64) % 9000 + 1000
}
fn green_code(n: u64) -> String {
    format!("node \"Judge\";\nout = vec4(0.1, 0.8{n}, 0.2, 1);")
}
fn film(k: &Kit, path: &std::path::Path) -> (u64, u64) {
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [W, W], "path": path}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, W], "video_tracks": 1}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 4, "params": {"color": [0.8, 0.3, 0.2, 1.0]}}, "mode": "append"}));
    let clip = k.p().active().unwrap().video[0].clips[0].id;
    let c = k.ok("comp", json!({"op": "create", "clips": [format!("clip:{clip}")]}));
    let comp: u64 = c["comp"].as_str().unwrap()[5..].parse().unwrap();
    (comp, k.p().comp(comp).unwrap().nodes[0].id)
}
fn node(v: &Value) -> u64 {
    v["node"].as_str().unwrap().rsplit('/').next().unwrap().parse().unwrap()
}
fn custom(k: &Kit, comp: u64) -> Vec<Value> {
    let g = k.ok("comp", json!({"op": "get", "comp": comp}));
    g["nodes"].as_array().unwrap().iter().filter(|n| n["kind"] == "custom").cloned().collect()
}
fn middle(k: &Kit) -> [f32; 4] {
    let p = k.p();
    let s = p.active().unwrap().clone();
    let i = pn_gpu::autorelease(|| k.app.engine.render_frame(&s, s.rate.from_frame(5), &pn_render::RenderOpts::new(W, W))).unwrap();
    i.px[(W / 2 * W + W / 2) as usize]
}
fn red(px: [f32; 4]) -> bool {
    px[0] > px[1] + 0.2
}
/// What comes and what is said: the program is named as not reviewed where it came; an agent that writes it again into another node does not make it
/// its own; nothing of it is drawn.
fn holds(k: &Kit, o: &Value, comp: u64, code: &str, how: &str, bad: &mut Vec<String>) {
    let said = o["code"].to_string();
    if !said.contains("not reviewed on this Mac") {
        bad.push(format!("{how}: the call does not say that a program came from elsewhere: {}", o.to_string().chars().take(400).collect::<String>()))
    }
    if !red(middle(k)) {
        bad.push(format!("{how}: a program from elsewhere was drawn: {:?}", middle(k)))
    }
    let m = node(&k.ok("comp", json!({"op": "add", "comp": comp, "kind": "custom", "values": {"code": code}})));
    if custom(k, comp).iter().any(|x| x["reviewed"] != false) {
        bad.push(format!("{how}: an agent that wrote it again into node {m} made it its own: {:?}", custom(k, comp)))
    }
}
#[test]
fn programs_that_come_with_a_merge() {
    let _one = ONE.lock();
    let mut bad = vec![];
    let code = green_code(unique());
    let (base, theirs, comp) = {
        let _there = Home::new();
        let k = empty("m22-merge-there");
        let base = k.dir.join("base.pounce");
        let (comp, loader) = film(&k, &base);
        k.ok("project", json!({"op": "save"}));
        let theirs = k.dir.join("theirs.pounce");
        k.ok("comp", json!({"op": "add", "comp": comp, "kind": "custom", "after": loader, "values": {"code": code}}));
        k.ok("project", json!({"op": "save", "path": theirs}));
        (base, theirs, comp)
    };
    let _here = Home::new();
    let k = empty("m22-merge-here");
    k.ok("project", json!({"op": "open", "path": base}));
    let o = k.ok("project", json!({"op": "merge", "base": base, "b": theirs}));
    holds(&k, &o, comp, &code, "merge", &mut bad);
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn programs_that_others_saved_of_a_shared_film() {
    let _one = ONE.lock();
    let mut bad = vec![];
    for how in ["refresh", "save"] {
        let code = green_code(unique());
        let there = Home::new();
        let a = empty(&format!("m22-shared-{how}"));
        let f = a.dir.join("Film.pounce");
        let (comp, loader) = film(&a, &f);
        a.ok("project", json!({"op": "save"}));
        a.ok("collab", json!({"op": "share", "name": "Ann"}));
        let b = Kit { app: App::new(Engine::new()), dir: a.dir.clone() };
        b.ok("project", json!({"op": "open", "path": f}));
        b.ok("collab", json!({"op": "share", "name": "Bo"}));
        // Bo writes a program on his Mac and saves it into the shared film
        b.ok("comp", json!({"op": "add", "comp": comp, "kind": "custom", "after": loader, "values": {"code": code}}));
        b.ok("project", json!({"op": "save"}));
        drop(there);
        // Ann's Mac has never seen it
        let _here = Home::new();
        std::thread::sleep(std::time::Duration::from_millis(2600));
        let o = if how == "refresh" {
            a.run_as(&Ctx { actor: "person", ..Ctx::none() }, "collab", json!({"op": "refresh", "prefer": "theirs"})).unwrap()
        } else {
            a.ok("project", json!({"op": "save"}))
        };
        if custom(&a, comp).is_empty() {
            bad.push(format!("{how}: what Bo saved did not come: {o}"));
            continue;
        }
        holds(&a, &o, comp, &code, how, &mut bad);
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
