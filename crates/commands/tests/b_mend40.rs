//! What judge 35 found : networks that are missing or take the place of others, and what a film is asked about.
mod common;
use common::*;
use pn_commands::Ctx;
use pn_commands::rights::{Right, agreed, needed};
use pn_model::*;
use pn_vision::nets::{self, For};
use serde_json::{Value, json};

fn person(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// Bars with detail by a network that is on another Mac.
fn elsewhere(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [320, 180]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "3f"}, "mode": "append"}));
    let clip = k.p().active().unwrap().video[0].clips[0].id;
    k.ok("fx", json!({"op": "add", "target": format!("clip:{clip}"), "type": "detail_recovery", "values": {"method": "network", "amount": 100}}));
    k.app
        .engine
        .doc
        .edit("from another Mac", "", |p| {
            p.networks.insert("detail".into(), Network { id: "somebody.detail".into(), name: "Somebody's".into(), sha256: "00".repeat(32) });
            Ok(())
        })
        .unwrap();
    k
}
fn film(k: &Kit, name: &str, whole: bool) -> Value {
    json!({"op": "add", "path": k.dir.join(name), "settings": {"codec": "dnxhr_lb", "audio": "none", "refuse_missing": whole}})
}
/// A render is told to refuse what is missing: it is not begun, says which network, and what helps. Without that it is made, and the check says it as a warning.
#[test]
fn a_render_is_told_to_refuse_what_is_missing() {
    let _home = pn_base::Home::new();
    let k = elsewhere("b40-refuse");
    let e = k.no("render", film(&k, "no.mxf", true));
    assert!(e.contains("Somebody's") && e.contains("model(op=install") && !k.dir.join("no.mxf").exists(), "{e}");
    let levels = |whole: bool| -> Vec<String> {
        let mut a = film(&k, if whole { "a.mxf" } else { "b.mxf" }, whole);
        a["start"] = json!(false);
        let j = k.ok("render", a)["job"].clone();
        let c = k.ok("render", json!({"op": "check", "job": j}));
        k.ok("render", json!({"op": "remove", "job": j}));
        c["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == "network").map(|f| f["level"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!((levels(true), levels(false)), (vec!["error".to_string()], vec!["warning".to_string()]));
    // one that was there when the job was begun, and is gone when it is rendered (force: what the check says is passed over)
    let mut a = film(&k, "late.mxf", true);
    a["force"] = json!(true);
    let j = k.ok("render", a);
    let r = k.run("job", json!({"op": "wait", "job": j["job"], "timeout": 60})).map_or_else(|e| json!({"error": format!("{e:#}")}), |r| r);
    assert!(r["error"].as_str().unwrap_or("").contains("Somebody's") && !k.dir.join("late.mxf").exists(), "{r}");
}
/// The same of a LUT that is not there.
#[test]
fn a_missing_lut_is_refused_too() {
    let _home = pn_base::Home::new();
    let k = elsewhere("b40-lut");
    k.ok("model", json!({"op": "use", "id": "pounce.detail"}));
    let clip = k.p().active().unwrap().video[0].clips[0].id;
    let f = k.ok("fx", json!({"op": "add", "target": format!("clip:{clip}"), "type": "lut"}));
    assert!(f.is_object());
    k.app
        .engine
        .doc
        .edit("gone", "", |p| {
            let s = p.active_sequence;
            let t = std::sync::Arc::make_mut(&mut p.seq_mut(s)?.video[0]);
            std::sync::Arc::make_mut(&mut t.clips[0]).fx.last_mut().unwrap().params.set_text("path", "/nowhere/gone.cube");
            Ok(())
        })
        .unwrap();
    let e = k.no("render", film(&k, "no.mxf", true));
    assert!(e.contains("gone.cube"), "{e}");
}
/// A package of the person is replaced by an agent when they say so, and is kept aside; of its own making an agent asks nobody.
#[test]
fn an_agent_asks_before_it_replaces_a_package() {
    let _home = pn_base::Home::new();
    let k = empty("b40-package");
    let given = |last: f32| {
        let mut p = nets::own(For::FilmNoise);
        let n = p.numbers.len();
        p.numbers[n - 2..].copy_from_slice(&half::f16::from_f32(last).to_le_bytes());
        (p.manifest.id, p.manifest.sha256) = ("somebody.film".into(), nets::sha256(&p.numbers));
        let f = k.dir.join(format!("{last}.pouncenet"));
        std::fs::write(&f, p.write().unwrap()).unwrap();
        f
    };
    let (one, two, three) = (given(0.01), given(0.02), given(0.03));
    person(&k, "model", json!({"op": "install", "path": one}));
    let a = json!({"op": "install", "path": two, "overwrite": true});
    let n = needed(&k.app, "model", &a);
    assert!(n.len() == 1 && n[0].0 == Right::Replace && n[0].1.to_string().contains("somebody.film"), "{:?}", n.iter().map(|n| n.1.to_string()).collect::<Vec<_>>());
    // (what is not replaced needs nobody's word)
    assert!(needed(&k.app, "model", &json!({"op": "install", "path": one, "overwrite": true})).is_empty() && needed(&k.app, "model", &json!({"op": "install", "path": two})).is_empty());
    let e = k.no("model", a.clone());
    assert!(e.contains("a person decides") && nets::given()[0].package.as_ref().unwrap().numbers == nets::look(&one).unwrap().numbers, "{e}");
    agreed(n, || k.ok("model", a));
    let sum = |f: &std::path::Path| nets::look(f).unwrap().manifest.sha256;
    assert_eq!(nets::given()[0].package.as_ref().unwrap().manifest.sha256, sum(&two));
    // its own
    assert!(needed(&k.app, "model", &json!({"op": "install", "path": three, "overwrite": true})).is_empty());
    k.ok("model", json!({"op": "install", "path": three, "overwrite": true}));
    let aside = pn_base::support_path().join("Networks/Removed");
    let mut kept: Vec<String> = std::fs::read_dir(&aside).unwrap().flatten().map(|e| sum(&e.path())).collect();
    kept.sort();
    let mut want = vec![sum(&one), sum(&two)];
    want.sort();
    assert_eq!(kept, want);
}
/// With the person's yes to both files of an OP-Atom both are replaced.
#[test]
fn both_files_are_replaced_with_a_yes() {
    let k = empty("b40-atom");
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [160, 90]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [160, 90]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "2f"}, "mode": "append"}));
    let w = k.dir.join("a.wav");
    pn_audio::offline::write_wav(&w, 48_000, 2, 24, &vec![0.2; 48_000]).unwrap();
    let m = k.ok("media_import", json!({"paths": [w]}))["imported"][0]["id"].clone();
    k.ok("place", json!({"source": {"media": m, "duration": "2f"}, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
    let out = k.dir.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(86_400);
    for f in ["film.mxf", "film_A1.mxf"] {
        std::fs::write(out.join(f), "the person's").unwrap();
        std::fs::File::options().write(true).open(out.join(f)).unwrap().set_modified(old).unwrap();
    }
    let call = json!({"op": "add", "path": out.join("film.mxf"), "overwrite": true, "settings": {"codec": "dnxhr_lb", "audio": "pcm24", "mxf_pattern": "op_atom"}});
    assert!(k.run("render", call.clone()).is_err() && std::fs::read(out.join("film_A1.mxf")).unwrap() == b"the person's");
    let n = needed(&k.app, "render", &call);
    let j = agreed(n, || k.ok("render", call));
    let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 60}));
    assert_eq!(r["state"], "done", "{r}");
    let mut all: Vec<String> = std::fs::read_dir(&out).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    all.sort();
    assert!(all == ["film.mxf", "film_A1.mxf"] && all.iter().all(|f| std::fs::metadata(out.join(f)).unwrap().len() > 1000), "{all:?}");
}
