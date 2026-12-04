//! b-mend21: programs of custom nodes that a project brings from elsewhere are code of a stranger (comp-custom under the rule of fx-plugin): a project
//! with them opens, plays without them and says so; nothing of them reaches the compiler before the person at this Mac has reviewed them, and then first
//! apart; what is written here is its writer's own. Plug-ins and programs that were reviewed and are not compiled for this system yet are compiled in the
//! background when the program begins (judge16 fault 17).
mod common;
use common::*;
use pn_base::*;
use pn_commands::Ctx;
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

pn_gpu::shader_host!();

/// (What is counted is of the process: one at a time.)
static ONE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
const W: u32 = 64;

fn person(k: &Kit, tool: &str, a: Value) -> Result<Value> {
    k.run_as(&Ctx { actor: "person", ..Ctx::none() }, tool, a)
}
fn count(name: &'static str) -> u64 {
    perf::stat(name).snapshot().count
}
fn unique() -> u64 {
    (sys::absolute_time() ^ std::process::id() as u64) % 9000 + 1000
}
/// A program that makes the picture green; another number each run, so that no cache of the process has it.
fn green_code(n: u64) -> String {
    format!("node \"Judge\";\nout = vec4(0.1, 0.8{n}, 0.2, 1);")
}
/// A timeline of one red clip that is a composition: the composition and its loader.
fn film(k: &Kit) -> (u64, u64) {
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [W, W]}));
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
/// The middle of frame 5, and what the renderer said; `live`: as the viewer asks.
fn middle_of(k: &Kit, live: bool) -> ([f32; 4], Vec<String>) {
    let p = k.p();
    let s = p.active().unwrap().clone();
    let o = pn_render::RenderOpts { live, ..pn_render::RenderOpts::new(W, W) };
    let (i, info) = pn_gpu::autorelease(|| k.app.engine.render_frame_info(&s, s.rate.from_frame(5), &o)).unwrap();
    (i.px[(W / 2 * W + W / 2) as usize], info.warnings)
}
fn middle(k: &Kit) -> [f32; 4] {
    middle_of(k, false).0
}
fn green(px: [f32; 4]) -> bool {
    px[1] > px[0] + 0.3
}
fn red(px: [f32; 4]) -> bool {
    px[0] > px[1] + 0.2
}
fn custom(k: &Kit, comp: u64) -> Vec<Value> {
    let g = k.ok("comp", json!({"op": "get", "comp": comp}));
    g["nodes"].as_array().unwrap().iter().filter(|n| n["kind"] == "custom").cloned().collect()
}
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()))
        } else {
            std::fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}
/// A project written on one Mac, with a program that is drawn there at once: the file, the composition, the node, the program.
fn written_elsewhere(name: &str) -> (std::path::PathBuf, u64, u64, String) {
    let _there = Home::new();
    let k = empty(name);
    let (comp, loader) = film(&k);
    let code = green_code(unique());
    let apart = count("gpu.compile_apart");
    // an agent writes it: it is the agent's own, drawn at once and compiled here as it was before
    let n = node(&k.ok("comp", json!({"op": "add", "comp": comp, "kind": "custom", "after": loader, "values": {"code": code}})));
    assert!(green(middle(&k)), "written here, not drawn: {:?}", middle(&k));
    assert_eq!(count("gpu.compile_apart"), apart, "what is written here is compiled where it is drawn");
    assert_eq!(custom(&k, comp)[0]["reviewed"], "written on this Mac");
    let file = k.dir.join("from.pounce");
    k.ok("project", json!({"op": "save", "path": file}));
    // (what the other Mac wrote was compiled by this process: the file gets a program of its own, which nothing here has seen)
    let theirs = green_code(unique() + 10_000);
    let text = std::fs::read_to_string(&file).unwrap();
    let (a, b) = (serde_json::to_string(&code).unwrap(), serde_json::to_string(&theirs).unwrap());
    assert_eq!(text.matches(&a).count(), 1);
    std::fs::write(&file, text.replace(&a, &b)).unwrap();
    (file, comp, n, theirs)
}

/// "Nothing reaches the compiler before a person has reviewed it on this Mac; the compile at the review in the helper process; a project with unreviewed
/// code opens, plays without it and says so; code a person writes here is theirs."
#[test]
fn a_program_from_elsewhere_is_reviewed_before_it_is_compiled() {
    let _one = ONE.lock();
    let (file, comp, n, code) = written_elsewhere("b21-code-there");
    // another Mac: a library that never saw it
    let _here = Home::new();
    let k = empty("b21-code-here");
    let (here, apart) = (count("comp.custom.compile"), count("gpu.compile_apart"));
    let o = k.ok("project", json!({"op": "open", "path": file}));
    let said = o["code"].to_string();
    assert!(said.contains(&format!("comp:{comp}/{n}")) && said.contains("not reviewed on this Mac"), "the opening does not say it: {o}");
    // it plays without it, and the picture says why
    let (px, w) = middle_of(&k, false);
    assert!(red(px), "a program from elsewhere was drawn: {px:?}");
    assert!(w.iter().any(|w| w.contains("not reviewed on this Mac")), "{w:?}");
    let (px, _) = middle_of(&k, true);
    assert!(red(px), "{px:?}");
    let v = k.ok("project", json!({"op": "validate"}));
    assert!(v["findings"].as_array().unwrap().iter().any(|f| f["kind"] == "code" && f["message"].as_str().is_some_and(|m| m.contains(&format!("comp:{comp}/{n}")))), "{v}");
    let x = custom(&k, comp);
    assert!(x[0]["reviewed"] == false && x[0]["why"].as_str().is_some_and(|w| w.contains("op=review")), "{x:?}");
    // an agent reviews nothing; what it writes again of it stays a stranger's
    let e = k.no("comp", json!({"op": "review", "comp": comp, "node": n}));
    assert!(e.contains("only the person"), "{e}");
    let m = node(&k.ok("comp", json!({"op": "add", "comp": comp, "kind": "custom", "values": {"code": code}})));
    assert!(custom(&k, comp).iter().all(|x| x["reviewed"] == false), "an agent made it its own by writing it again: {m}");
    assert!(red(middle(&k)));
    assert_eq!((count("comp.custom.compile"), count("gpu.compile_apart")), (here, apart), "something of it reached a compiler before it was reviewed");
    // the person: what was read, apart first, then here
    let e = person(&k, "comp", json!({"op": "review", "comp": comp, "node": n, "values": {"code": "a * 2"}})).unwrap_err();
    assert!(format!("{e:#}").contains("another one than the one that was read"), "{e:#}");
    let o = person(&k, "comp", json!({"op": "review", "comp": comp, "node": n, "values": {"code": code}})).unwrap();
    assert!(o["reviewed"] == "reviewed on this Mac" && o["nodes"] == 2, "{o}");
    assert_eq!(count("gpu.compile_apart"), apart + 1, "the review did not compile it apart");
    assert!(green(middle(&k)), "reviewed, not drawn: {:?}", middle(&k));
    assert!(count("comp.custom.compile") > here);
    assert!(custom(&k, comp).iter().all(|x| x["reviewed"] == "reviewed on this Mac"));
    // the review holds on this Mac
    let k2 = empty("b21-code-anew");
    let o = k2.ok("project", json!({"op": "open", "path": file}));
    assert!(o.get("code").is_none() && green(middle(&k2)), "{o}");
}

/// What a person writes into the node is theirs: drawn at once, also when the program is begun anew.
#[test]
fn what_the_person_writes_is_theirs() {
    let _one = ONE.lock();
    let (file, comp, n, _) = written_elsewhere("b21-own-there");
    let _here = Home::new();
    let k = empty("b21-own-here");
    k.ok("project", json!({"op": "open", "path": file}));
    assert!(red(middle(&k)));
    let mine = green_code(unique());
    let apart = count("gpu.compile_apart");
    person(&k, "param_set", json!({"target": format!("comp:{comp}/{n}"), "values": {"code": mine}})).unwrap();
    assert!(green(middle(&k)), "written by the person, not drawn: {:?}", middle(&k));
    assert_eq!(count("gpu.compile_apart"), apart);
    assert_eq!(custom(&k, comp)[0]["reviewed"], "written on this Mac");
    let f = k.dir.join("mine.pounce");
    k.ok("project", json!({"op": "save", "path": f}));
    let k2 = empty("b21-own-anew");
    let o = k2.ok("project", json!({"op": "open", "path": f}));
    assert!(o.get("code").is_none() && green(middle(&k2)), "{o}");
}

/// A program that was reviewed before an update of macOS (what was compiled is of another system): the program begins without waiting for the compiler, a
/// picture that is delivered waits for it, it is compiled apart first.
#[test]
fn reviewed_programs_of_another_system_are_compiled_in_the_background() {
    let _one = ONE.lock();
    let (file, comp, n, code) = written_elsewhere("b21-sys-there");
    let lib = {
        let here = Home::new();
        let k = empty("b21-sys-here");
        k.ok("project", json!({"op": "open", "path": file}));
        person(&k, "comp", json!({"op": "review", "comp": comp, "node": n, "values": {"code": code}})).unwrap();
        assert!(green(middle(&k)));
        let lib = scratch("b21-sys-lib");
        copy_dir(&here.path().join("Programs"), &lib.join("Programs"));
        lib
    };
    // another system: nothing of what was compiled holds
    let f = lib.join("Programs/Code.json");
    let mut book: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    assert!(!book["compiled"].as_array().unwrap().is_empty() && book["reviewed"][0]["text"] == code.as_str(), "{book}");
    book["compiled"] = json!([]);
    std::fs::write(&f, serde_json::to_vec(&book).unwrap()).unwrap();
    let anew = Home::new();
    copy_dir(&lib.join("Programs"), &anew.path().join("Programs"));
    let apart = count("gpu.compile_apart");
    let t = Instant::now();
    let k = empty("b21-sys-anew");
    let engine = t.elapsed();
    k.ok("project", json!({"op": "open", "path": file}));
    assert!(green(middle(&k)), "a picture that is delivered did not wait for it: {:?}", middle(&k));
    assert_eq!(count("gpu.compile_apart"), apart + 1, "it was not compiled apart again");
    eprintln!("begun anew in {engine:?}");
}

// ------------------------------------------------------------------ plug-ins
fn write_plug(dir: &Path, id: &str, kernels: &str) {
    std::fs::create_dir_all(dir).unwrap();
    let m = json!({"pounce_plugin": 1, "id": id, "version": "1.0.0", "kind": "effect", "light": "display", "name": {"en": "B21", "zh": "B21"}});
    std::fs::write(dir.join("plugin.json"), serde_json::to_vec_pretty(&m).unwrap()).unwrap();
    std::fs::write(dir.join("kernels.metal"), kernels).unwrap();
}
/// Column exchanges by numbers that are not known: the compiler goes through them for seconds (as judge16_plug).
fn heavy(lines: usize) -> String {
    let n = unique();
    format!("float4 shade(Pixel at, Params p, Picture source) {{ float3x3 m = float3x3(at.uv.x); float4 v = float4(at.uv, 0.{n}, 0.7); {} return float4(0.1, 0.9, 0.2, 1.0) + 0.0 * (v + float4(m[0].x)); }}\n", "m[int(v.y * 3.0)] = m[int(v.x * 3.0)];".repeat(lines))
}
/// Fault 17: what a person reviewed and was not compiled for this system is compiled apart when the program begins: in the background. The engine is there at
/// once; what is shown goes on without it and says so; what is delivered waits for it.
#[test]
fn plug_ins_of_before_are_compiled_behind_the_start() {
    let _one = ONE.lock();
    let id = format!("b21.heavy{}", unique());
    let key = format!("plug:{id}@1");
    let lib = {
        let home = Home::new();
        let k = empty("b21-plug-there");
        film(&k);
        let dir = scratch("b21-plug").join("p.pounceplug");
        write_plug(&dir, &id, &heavy(16));
        person(&k, "fx", json!({"op": "install", "path": dir})).unwrap();
        person(&k, "fx", json!({"op": "review", "type": key})).unwrap();
        let clip = k.p().active().unwrap().video[0].clips[0].id;
        person(&k, "fx", json!({"op": "add", "target": format!("clip:{clip}"), "type": key})).unwrap();
        assert!(green(middle(&k)));
        let f = k.dir.join("plug.pounce");
        k.ok("project", json!({"op": "save", "path": f}));
        let lib = scratch("b21-plug-lib");
        copy_dir(&home.path().join("Plug-ins"), &lib.join("Plug-ins"));
        let _ = std::fs::remove_file(lib.join("Plug-ins/Compiled.json"));
        std::fs::copy(&f, lib.join("plug.pounce")).unwrap();
        lib
    };
    let anew = Home::new();
    copy_dir(&lib.join("Plug-ins"), &anew.path().join("Plug-ins"));
    let apart = count("gpu.compile_apart");
    let t = Instant::now();
    let k = empty("b21-plug-anew");
    let engine = t.elapsed();
    eprintln!("the engine is there in {engine:?}");
    assert!(engine < Duration::from_millis(1500), "the start waited for the compiler: {engine:?}");
    k.ok("project", json!({"op": "open", "path": lib.join("plug.pounce")}));
    // what is shown meanwhile is without it, and says why (the compiler takes seconds of it)
    let (px, w) = middle_of(&k, true);
    let shown = (red(px), w.iter().any(|w| w.contains("being compiled apart")));
    // what is delivered waits
    assert!(green(middle(&k)), "a picture that is delivered did not wait: {:?}", middle(&k));
    assert!(count("gpu.compile_apart") > apart, "it was not compiled apart before it was drawn");
    let o = person(&k, "fx", json!({"op": "list", "type": key})).unwrap();
    assert!(o.to_string().contains("\"drawn\":true"), "{o}");
    assert!(shown == (true, true), "the viewer meanwhile: red {}, said {}", shown.0, shown.1);
}
