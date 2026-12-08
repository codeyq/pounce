//! Providers are held back in this version (`pn_commands::doors::HELD`), as scripts and hooks are: one that was allowed before does not run, whoever calls and however it is wrapped;
//! nobody reads of them; what runs no program of others (the pages of services, lists of comments) is there. Nothing here opens what is held back.
mod common;
use common::*;
use pn_base::*;
use pn_commands::doors::{self, Door};
use pn_commands::{Ctx, providers};
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// A provider on this Mac that was allowed by a version that had them, as its files say it.
fn allowed_before(d: &Path) -> PathBuf {
    let ran = d.join("ran");
    let manifest = json!({"pounce": "provider", "version": 1, "id": "mock.studio", "name": {"en": "Mock Studio"}, "program": "make.sh", "to": "nowhere.invalid", "kinds": {"image": {"price": {"currency": "USD", "each": 0.04}}, "review": {"price": {"currency": "USD"}}}}).to_string();
    let text = format!("#!/bin/sh\necho x > '{}'\necho '{{\"no\": \"x\"}}'\n", ran.display());
    let all = [("make.sh", text.as_bytes()), ("provider.json", manifest.as_bytes())];
    let mark = plain::mark(json!(all.iter().map(|(n, b)| json!([n, plain::mark(b)])).collect::<Vec<_>>()).to_string().as_bytes());
    let to = support_dir().join("Providers").join(format!("mock.studio-{}", &mark[..16]));
    std::fs::create_dir_all(&to).unwrap();
    for (n, b) in all {
        std::fs::write(to.join(n), b).unwrap();
        std::fs::set_permissions(to.join(n), std::fs::Permissions::from_mode(0o500)).unwrap();
    }
    std::fs::write(support_dir().join("Providers.json"), json!({"format": "pounce-providers", "version": 1, "providers": [{"id": "mock.studio", "hash": mark, "allowed": mark, "per_day": 100.0, "at": 1}], "spent": []}).to_string()).unwrap();
    ran
}
#[test]
fn none_runs_and_nobody_reads_of_them() {
    let _home = Home::new();
    providers::keys_stay_here();
    let k = empty("mend65-held");
    let ran = allowed_before(&k.dir);
    assert!(doors::held(Door::Providers) && doors::HELD.contains(&Door::Providers));
    // (it is one that would run)
    assert!(providers::list().unwrap()[0].allowed, "{:?}", providers::list().unwrap()[0].provider);
    let Some(m) = movie() else { return };
    let cut = k.dir.join("cut.mov");
    std::fs::copy(m, &cut).unwrap();
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 64], "path": k.dir.join("Film.pounce")}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 64]}));
    k.app.allow("all").unwrap();
    assert!(k.app.allow("provider").is_err(), "a right to what is not there");
    let by = |who: &str, tool: &str, a: Value| k.run_as(&Ctx { actor: who, ..Ctx::none() }, tool, a).map_err(|e| format!("{e:#}"));
    let calls = [
        ("model", json!({"op": "generate", "kind": "image", "prompt": "a cat", "cost": "0.04 USD"})),
        ("model", json!({"op": "generate", "kind": "image", "prompt": "a cat", "dry_run": true})),
        ("model", json!({"op": "providers"})),
        ("model", json!({"op": "providers", "id": "mock.studio"})),
        ("model", json!({"op": "provider_add", "path": k.dir})),
        ("model", json!({"op": "provider_allow", "id": "mock.studio", "hash": "x"})),
        ("model", json!({"op": "provider_key", "id": "mock.studio", "key": "x"})),
        ("model", json!({"op": "provider_remove", "id": "mock.studio"})),
        ("review", json!({"op": "sync", "service": "mock.studio", "movie": [cut]})),
    ];
    for who in ["person", "cli", "agent:t"] {
        for (tool, a) in &calls {
            for (t, a) in [(*tool, a.clone()), ("command_run", json!({"id": tool, "args": a}))] {
                let e = by(who, t, a.clone()).unwrap_err();
                assert!(e.contains("not in this version") || e.contains("there is no 'mock.studio'"), "{who} {t} {a}: {e}");
            }
        }
    }
    assert!(!ran.exists(), "it ran");
    assert!(providers::for_kind("image", None).is_err());
    // the pages of services are there, and the lists of comments
    let o = by("person", "review", json!({"op": "sync", "service": "frameio", "movie": [cut]})).unwrap();
    assert!(o["sent"] == false && o["page"].as_str().is_some_and(|p| p.starts_with("https://")), "{o}");
    // what is told of the commands
    let o = by("agent:t", "schema_get", json!({"kind": "tool", "id": "model"})).unwrap();
    assert!(o["description"].as_str().unwrap().contains("op=list") && !o.to_string().to_lowercase().contains("provider") && !o.to_string().contains("generate"), "{o}");
    let o = by("agent:t", "schema_get", json!({"kind": "tools"})).unwrap();
    let ops = o["tools"].as_array().unwrap().iter().find(|t| t["name"] == "model").unwrap()["ops"].clone();
    assert_eq!(ops, json!(["list", "check", "install", "use", "remove", "write"]));
    for (tool, a) in [("schema_get", json!({"kind": "tool", "id": "review"})), ("help", json!({"op": "get", "id": "command:model"})), ("help", json!({"op": "get", "id": "command:review"})), ("prefs", json!({"op": "get", "keys": ["network"]}))] {
        let o = by("person", tool, a.clone()).unwrap();
        assert!(!o.to_string().to_lowercase().contains("provider") && !o.to_string().contains("生成服务"), "{tool} {a}: {o}");
    }
    // what somebody has from before stays where it is
    assert!(support_dir().join("Providers.json").is_file());
}
/// The manual and what is written for those who build on Pounce say nothing of them.
#[test]
fn no_public_document_speaks_of_them() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = vec![root.join("docs/DEVELOPING.md"), root.join("README.md"), root.join("README.zh-CN.md")];
    for d in ["docs/manual", "docs/manual/zh-CN"] {
        files.extend(std::fs::read_dir(root.join(d)).unwrap().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "md")))
    }
    assert!(files.len() > 30);
    for f in files {
        let t = std::fs::read_to_string(&f).unwrap();
        for w in ["Providers", "a provider", "provider.json", "生成服务", "Generate from words", "用文字生成", "media.generate"] {
            let said: Vec<&str> = t.lines().filter(|l| l.contains(w) && !l.contains("cloud provider")).collect();
            assert!(said.is_empty(), "{}: {said:?}", f.display());
        }
    }
}
