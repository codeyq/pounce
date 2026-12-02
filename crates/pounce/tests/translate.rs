//! The translation of macOS itself (sub-translate), by the program as it is shipped: on this Mac, in as many texts as there were, with the glossary.
use serde_json::{Value, json};
use std::process::Command;

fn pounce(home: &std::path::Path, args: &[&str]) -> (bool, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pounce")).args(args).env("POUNCE_HOME", home).env("POUNCE_AUDIO", "null").output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
}
/// Where English and Chinese are installed, five subtitles become five in Chinese, in their times, a term of the glossary as it says whatever macOS would call
/// it; where they are not, it is refused with what to do. Languages that macOS does not know are refused, and nothing is written.
#[test]
fn macos_translates_on_this_mac() {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/translate").join(std::process::id().to_string());
    std::fs::create_dir_all(&d).unwrap();
    let d = d.canonicalize().unwrap();
    let film = d.join("film.pounce");
    let f = film.to_string_lossy().into_owned();
    let call = |tool: &str, a: Value| pounce(&d.join("home"), &["call", "-p", &f, tool, &a.to_string()]);
    let ok = |tool: &str, a: Value| {
        let (good, text) = call(tool, a.clone());
        assert!(good, "{tool} {a}: {text}");
        text
    };
    let (good, text) = pounce(&d.join("home"), &["call", "project", &json!({"op": "new", "name": "Film", "path": f}).to_string()]);
    assert!(good, "{text}");
    ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let lines = [(1.0, 3.0, "Before sunrise the valley is completely silent."), (3.5, 6.0, "We stayed at Sayram Lake."), (6.5, 8.0, "The lakes were frozen."), (9.0, 11.0, "Nobody spoke."), (12.0, 14.0, "Sayram lake, again.")];
    let items: Vec<Value> = lines.iter().map(|l| json!({"text": l.2, "start": l.0, "end": l.1})).collect();
    ok("subtitle", json!({"op": "add_many", "items": items}));
    ok("subtitle", json!({"op": "language", "language": "en"}));
    let (good, text) = call("subtitle", json!({"op": "translate", "language": "zh", "provider": "apple", "glossary": {"Sayram Lake": "赛湖", "valley": "幽谷"}}));
    if !good {
        assert!(text.contains("System Settings") || text.contains("macOS 26"), "{text}");
        println!("not installed here: {text}");
        return pn_base::skips::missing("the translation of macOS from English to Chinese");
    }
    let p = pn_model::serialize::load_project(&film).unwrap();
    let subs = &p.active().unwrap().subs;
    let (en, zh) = (subs.iter().find(|t| t.language != "zh-Hans").unwrap(), subs.iter().find(|t| t.language == "zh-Hans").unwrap());
    let times = |t: &pn_model::Track| t.clips.iter().map(|c| (c.start, c.dur)).collect::<Vec<_>>();
    assert_eq!(times(en), times(zh));
    let l = ok("subtitle", json!({"op": "list", "track": "S1"})) + &ok("subtitle", json!({"op": "list", "track": "S2"}));
    println!("{l}");
    assert!(zh.clips.len() == 5 && l.matches("赛湖").count() == 2 && l.matches("幽谷").count() == 1 && !l.contains("QX"), "{l}");
    let (good, text) = call("subtitle", json!({"op": "translate", "track": "S1", "language": "bo", "provider": "apple"}));
    assert!(!good && (text.contains("does not translate") || text.contains("not known") || text.contains("not installed")), "{text}");
    let _ = std::fs::remove_dir_all(&d);
}
