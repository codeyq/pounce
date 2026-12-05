//! What other programs of this Mac can ask for by name: links (pounce://intent/play), AppleScript, Shortcuts through either (script-os). An intent is a command
//! with the few arguments that a person would say. Off until the person has switched links on (`doors`); what changes something is asked about in the window
//! every time when a link asks for it, since a page of the web can be where the link stood.
use crate::*;

/// What becomes of it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Does {
    /// The transport and what is shown: nothing changes.
    Looks,
    /// The project, its file, or files: a link is asked about.
    Changes,
}
pub struct Intent {
    pub name: &'static str,
    pub title: &'static str,
    pub title_zh: &'static str,
    /// (name, required)
    pub args: &'static [(&'static str, bool)],
    pub reach: Does,
    make: fn(&serde_json::Map<String, Value>) -> Result<(&'static str, Value)>,
}
fn text<'a>(m: &'a serde_json::Map<String, Value>, k: &str) -> &'a str {
    m.get(k).and_then(Value::as_str).unwrap_or("").trim()
}
fn file(m: &serde_json::Map<String, Value>, k: &str) -> Result<String> {
    let p = text(m, k);
    ensure!(p.starts_with('/') || p.starts_with("~/"), "{k}: a file from the root of the disk, not '{p}'");
    Ok(abs_path(p).display().to_string())
}
use Does::*;
pub const ALL: &[Intent] = &[
    Intent { name: "play", title: "Play", title_zh: "播放", args: &[], reach: Looks, make: |_| Ok(("ui_control", json!({"op": "play"}))) },
    Intent { name: "stop", title: "Stop", title_zh: "停止", args: &[], reach: Looks, make: |_| Ok(("ui_control", json!({"op": "pause"}))) },
    Intent { name: "go_to", title: "Go to", title_zh: "跳转到", args: &[("time", true)], reach: Looks, make: |m| Ok(("ui_control", json!({"op": "seek", "at": text(m, "time")}))) },
    Intent { name: "state", title: "Where it is", title_zh: "当前状态", args: &[], reach: Looks, make: |_| Ok(("app_info", json!({}))) },
    Intent { name: "open_project", title: "Open project", title_zh: "打开项目", args: &[("path", true)], reach: Changes, make: |m| Ok(("project", json!({"op": "open", "path": file(m, "path")?}))) },
    Intent { name: "save_project", title: "Save project", title_zh: "存储项目", args: &[], reach: Changes, make: |_| Ok(("project", json!({"op": "save"}))) },
    Intent { name: "import_media", title: "Import media", title_zh: "导入素材", args: &[("path", true), ("bin", false)], reach: Changes, make: |m| {
        let mut a = json!({"paths": [file(m, "path")?]});
        if !text(m, "bin").is_empty() {
            a["bin"] = json!(text(m, "bin"))
        }
        Ok(("media_import", a))
    } },
    Intent { name: "add_marker", title: "Add marker", title_zh: "添加标记", args: &[("name", false), ("time", false)], reach: Changes, make: |m| {
        let at = text(m, "time");
        Ok(("marker", json!({"op": "add", "at": if at.is_empty() { "playhead" } else { at }, "name": text(m, "name")})))
    } },
    Intent { name: "render", title: "Render", title_zh: "渲染", args: &[("preset", false), ("path", false)], reach: Changes, make: |m| {
        let mut a = json!({"op": "add"});
        if !text(m, "preset").is_empty() {
            a["preset"] = json!(text(m, "preset"))
        }
        if !text(m, "path").is_empty() {
            a["path"] = json!(file(m, "path")?)
        }
        Ok(("render", a))
    } },
    Intent { name: "run_macro", title: "Run macro", title_zh: "运行宏", args: &[("name", true)], reach: Changes, make: |m| Ok(("macro", json!({"op": "run", "name": text(m, "name")}))) },
    Intent { name: "run_recipe", title: "Run recipe", title_zh: "运行工作流", args: &[("id", true)], reach: Changes, make: |m| Ok(("recipe", json!({"op": "run", "id": text(m, "id")}))) },
    Intent { name: "run_script", title: "Run script", title_zh: "运行脚本", args: &[("name", true)], reach: Changes, make: |m| Ok(("script", json!({"op": "run", "name": text(m, "name")}))) },
];
/// Those that this version has.
pub fn there() -> impl Iterator<Item = &'static Intent> {
    ALL.iter().filter(|i| i.name != "run_script" || !doors::held(doors::Door::Scripts))
}
/// Those that Shortcuts are told of when this version is built.
fn built() -> impl Iterator<Item = &'static Intent> {
    ALL.iter().filter(|i| i.name != "state" && (i.name != "run_script" || !doors::HELD.contains(&doors::Door::Scripts)))
}
pub fn find(name: &str) -> Result<&'static Intent> {
    there().find(|i| i.name == name).with_context(|| format!("there is no intent '{name}'. There are: {}", there().map(|i| i.name).collect::<Vec<_>>().join(", ")))
}
impl Intent {
    /// The command, and what it is called with.
    pub fn call(&self, args: &serde_json::Map<String, Value>) -> Result<(&'static str, Value)> {
        for k in args.keys() {
            ensure!(self.args.iter().any(|a| a.0 == k), "{} has no '{k}'; it takes {}", self.name, if self.args.is_empty() { "nothing".into() } else { self.args.iter().map(|a| a.0).collect::<Vec<_>>().join(", ") })
        }
        for (k, v) in args {
            ensure!(v.as_str().is_some_and(|s| s.len() <= 4096 && !s.contains('\0')), "{k}: a text")
        }
        for (k, must) in self.args {
            ensure!(!must || !text(args, k).is_empty(), "{} needs {k}", self.name)
        }
        (self.make)(args)
    }
    /// What it does, in a line, for a person who is asked.
    pub fn words(&self, args: &serde_json::Map<String, Value>) -> String {
        let more = args.values().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
        if more.is_empty() { self.title.into() } else { format!("{}: {more}", self.title) }
    }
}
/// What an argument is called where a person fills it in.
fn called(arg: &str) -> (&'static str, &'static str) {
    match arg {
        "time" => ("Time", "时间"),
        "path" => ("File", "文件"),
        "bin" => ("Bin", "素材箱"),
        "name" => ("Name", "名称"),
        "preset" => ("Preset", "预设"),
        _ => ("Identifier", "标识"),
    }
}
/// The intents for Shortcuts (App Intents), as Swift: assets/intents/Intents.swift. Each opens its link, and so does what a link does, with the same question. One
/// that only answers has no use there: a link answers nothing.
pub fn swift() -> String {
    let mut s = String::from(SWIFT);
    for i in built() {
        let camel: String = i.name.split('_').map(|w| w[..1].to_uppercase() + &w[1..]).collect();
        s += &format!("struct {camel}: AppIntent {{\n    static let title: LocalizedStringResource = \"{}\"\n", i.title);
        for (a, must) in i.args {
            s += &format!("    @Parameter(title: \"{}\") var {a}: String{}\n", called(a).0, if *must { "" } else { "?" })
        }
        let args: Vec<String> = i.args.iter().map(|(a, _)| format!("(\"{a}\", {a})")).collect();
        s += &format!("    func perform() async throws -> some IntentResult & OpensIntent {{ .result(opensIntent: link(\"{}\", [{}])) }}\n}}\n", i.name, args.join(", "))
    }
    s
}
const SWIFT: &str = r#"// Pounce in Shortcuts. Made of the table of intents (crates/commands/src/scripts/intents.rs); built by tools/intents.sh.
import AppIntents
import ExtensionFoundation
import Foundation

@main struct PounceIntents: AppIntentsExtension {}

func link(_ name: String, _ args: [(String, String?)]) -> OpenURLIntent {
    let plain = CharacterSet(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~")
    let q = args.compactMap { k, v in v.flatMap { $0.isEmpty ? nil : k + "=" + ($0.addingPercentEncoding(withAllowedCharacters: plain) ?? "") } }
    return OpenURLIntent(URL(string: "pounce://intent/" + name + (q.isEmpty ? "" : "?" + q.joined(separator: "&")))!)
}
"#;
/// Its words in Chinese: assets/intents/zh-Hans.lproj/Localizable.strings.
pub fn swift_zh() -> String {
    let mut all: std::collections::BTreeMap<&str, &str> = built().map(|i| (i.title, i.title_zh)).collect();
    all.extend(built().flat_map(|i| i.args).map(|a| called(a.0)));
    all.into_iter().map(|(en, zh)| format!("\"{en}\" = \"{zh}\";\n")).collect()
}
/// pounce://intent/go_to?time=01:00:05:00 — nothing else is a link.
pub fn link(url: &str) -> Result<(&'static Intent, serde_json::Map<String, Value>)> {
    ensure!(url.len() <= 8192, "the link is too long");
    let rest = url.strip_prefix("pounce://").context("a link begins with pounce://")?;
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let name = path.strip_prefix("intent/").context("a link is pounce://intent/NAME?argument=value")?;
    let i = find(name.trim_end_matches('/'))?;
    let mut m = serde_json::Map::new();
    for p in query.split('#').next().unwrap_or("").split('&').filter(|p| !p.is_empty()) {
        let (k, v) = p.split_once('=').context("a link's arguments are name=value")?;
        let (k, v) = (decoded(k)?, decoded(v)?);
        ensure!(m.insert(k.clone(), json!(v)).is_none(), "{k} stands twice in the link");
    }
    i.call(&m)?;
    Ok((i, m))
}
/// %41 and + (RFC 3986, 2.1; + as in forms).
fn decoded(s: &str) -> Result<String> {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => {
                let h = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok().filter(|_| h.bytes().all(|b| b.is_ascii_hexdigit()))).context("a % in the link that is none")?;
                out.push(h);
                i += 3
            }
            b'+' => {
                out.push(b' ');
                i += 1
            }
            c => {
                out.push(c);
                i += 1
            }
        }
    }
    String::from_utf8(out).map_err(|_| anyhow!("the link is no text"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links_are_read_or_refused() {
        let (i, m) = link("pounce://intent/go_to?time=01%3A00%3A05%3A00").unwrap();
        assert_eq!((i.name, m["time"].as_str()), ("go_to", Some("01:00:05:00")));
        assert_eq!(link("pounce://intent/add_marker?name=two+words%20%E5%A5%BD").unwrap().1["name"], "two words 好");
        for bad in [
            "http://intent/play",
            "pounce://play",
            "pounce://intent/quit",
            "pounce://intent/go_to",
            "pounce://intent/play?x=1",
            "pounce://intent/go_to?time=1&time=2",
            "pounce://intent/go_to?time=%zz",
            "pounce://intent/go_to?time=%+1",
            "pounce://intent/go_to?time=%ff",
            "pounce://intent/open_project?path=film.pounce",
            "pounce://intent/open_project?path=../../x",
            "pounce://intent/render?path=movie.mov",
            "pounce://intent/go_to?time",
        ] {
            assert!(link(bad).is_err(), "{bad}");
        }
        assert!(link(&format!("pounce://intent/go_to?time={}", "1".repeat(9000))).is_err());
    }
    /// What Shortcuts has is the table. (POUNCE_WRITE_INTENTS=1 writes the files again.)
    #[test]
    fn shortcuts_have_the_same_intents() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/intents");
        for (f, text) in [("Intents.swift", swift()), ("zh-Hans.lproj/Localizable.strings", swift_zh())] {
            if std::env::var_os("POUNCE_WRITE_INTENTS").is_some() {
                std::fs::write(dir.join(f), &text).unwrap()
            }
            assert!(std::fs::read_to_string(dir.join(f)).unwrap_or_default() == text, "assets/intents/{f} is not what the table says: POUNCE_WRITE_INTENTS=1 writes it");
        }
    }
    /// Every intent makes a call that its command takes.
    #[test]
    fn every_intent_is_a_command() {
        for i in ALL {
            let m: serde_json::Map<String, Value> = i.args.iter().map(|a| (a.0.to_string(), json!(if a.0 == "path" { "/tmp/x" } else { "1" }))).collect();
            let (tool, a) = i.call(&m).unwrap();
            let t = crate::find(tool).unwrap_or_else(|| panic!("{tool}"));
            assert!(validate(t, a, "cli").is_ok(), "{}", i.name);
            assert!(!i.title_zh.is_empty());
            assert!(i.reach == Looks || !t.read_only);
        }
    }
}
