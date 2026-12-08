//! What a call does, in the words of a person who is asked about it: no names of commands, no JSON, no paths of the interface. All that it is given is in them.
use crate::prefs;
use pn_ui::i18n::{Entry, Lang, lang, pick, trf};
use pn_ui::prelude::*;
use serde_json::Value;

pub const STRINGS: &[Entry] = &[
    ("asked.click", "Clicks on {what}", "点击 {what}"),
    ("asked.type", "Types “{text}” into {what}", "在 {what} 中输入“{text}”"),
    ("asked.key", "Presses {key}", "按下 {key}"),
    ("asked.hand", "In the window, on {what}: {how}", "在窗口中，对 {what}：{how}"),
    ("asked.steps", "Does this in the window, one after the other:", "在窗口中依次执行："),
    ("asked.seek", "Moves the playhead to {at}", "将播放头移到 {at}"),
    ("asked.select", "Selects {what}", "选择 {what}"),
    ("asked.command", "{name}, as from the menu", "{name}（与菜单相同）"),
    ("asked.window", "the window", "窗口"),
    ("asked.set", "Sets “{name}” to: {value}", "将“{name}”设为：{value}"),
    ("asked.nothing", "nothing", "空"),
    ("asked.back", "Goes back to the file: what you have not saved since is given up", "回到文件：此后没有存储的内容会被放弃"),
    ("asked.practice", "Puts a practice project in the place of this one", "用练习项目取代当前项目"),
];
/// A value without its brackets.
fn value(v: &Value) -> String {
    match v {
        Value::String(s) => pn_base::plain::shown(s),
        Value::Array(l) => l.iter().map(value).collect::<Vec<_>>().join(", "),
        Value::Object(o) => o.iter().map(|(k, v)| format!("{} {}", word(k), value(v))).collect::<Vec<_>>().join("; "),
        v => v.to_string(),
    }
}
/// The name of an argument.
fn word(k: &str) -> String {
    k.replace('_', " ")
}
/// What something of the interface is called by its path: the last of it, with what it lies in.
fn place(a: &Value) -> String {
    let p = a["path"].as_str().unwrap_or("");
    let v: Vec<String> = p.split('/').filter(|x| !x.is_empty()).map(|x| word(x).replace(['-', '.'], " ")).collect();
    match v.as_slice() {
        [] => tr("asked.window").text.into(),
        [one] => one.clone(),
        l => format!("{} ({})", l[l.len() - 1], l[0]),
    }
}
/// A command of the interface by its name in the menu.
fn of_menu(id: &str) -> Option<&'static str> {
    crate::registry::CMDS.iter().find(|d| d.id == id).map(|d| d.name())
}
/// One setting, as "id = value" (`settings_in`), in the words of the settings.
pub fn setting(change: &str) -> String {
    let (id, v) = change.split_once(" = ").unwrap_or((change, ""));
    set(id, &Value::from(v))
}
fn set(id: &str, v: &Value) -> String {
    let id = id.strip_prefix("app.").unwrap_or(id);
    let mut p = prefs::Prefs::default();
    let (name, text) = match prefs::find(id) {
        Some(d) => (d.name().to_string(), if p.set(id, v).is_ok() { d.show(&p) } else { value(v) }),
        None => (word(id).replace('.', " "), value(v)),
    };
    let text = if text.trim().is_empty() { tr("asked.nothing").text.into() } else { pn_base::plain::shown(&text) };
    let words = trf("asked.set", &[("name", &name), ("value", &text)]);
    // what it lets in is said here as it is where the person sets it
    let lets = if pn_commands::doors::lets_in(id, v).is_some() { prefs::lets(id) } else { "" };
    if lets.is_empty() { words } else { format!("{words}\n{lets}") }
}
fn settings(a: &Value) -> Option<String> {
    let v = a["values"].as_object().filter(|v| !v.is_empty())?;
    Some(v.iter().map(|(k, x)| set(k, x)).collect::<Vec<_>>().join("\n"))
}
/// The call in words.
pub fn call(tool: &str, a: &Value) -> String {
    let op = a["op"].as_str().unwrap_or("");
    let s = |k: &str| value(&a[k]);
    let known = match (tool, op) {
        ("ui_control", "act" | "gesture") => {
            let (g, what, v) = (a[if op == "act" { "gesture" } else { "kind" }].as_str().unwrap_or("click"), place(a), s("value"));
            Some(match g {
                "click" => trf("asked.click", &[("what", &what)]),
                "type" | "set" => trf("asked.type", &[("text", &v), ("what", &what)]),
                "key" => trf("asked.key", &[("key", &v)]),
                "script" => format!("{}\n{v}", tr("asked.steps").text),
                g => trf("asked.hand", &[("what", &what), ("how", format!("{} {v}", word(g)).trim())]),
            })
        }
        ("ui_control", "script") => Some(format!("{}\n{}", tr("asked.steps").text, s("value"))),
        ("ui_control", "seek") if !a["at"].is_null() => Some(trf("asked.seek", &[("at", &s("at"))])),
        ("ui_control", "page") => a["name"].as_str().and_then(|n| of_menu(&format!("page.{n}"))).map(|n| trf("asked.command", &[("name", n)])),
        ("ui_control", "select") => Some(trf("asked.select", &[("what", &value(if a["objects"].is_null() { &a["clips"] } else { &a["objects"] }))])),
        ("ui_control", "command") | ("command_run", _) => a["id"].as_str().and_then(of_menu).map(|n| {
            let n = if a["value"].is_null() { n.to_string() } else { format!("{n}: {}", s("value")) };
            trf("asked.command", &[("name", &n)])
        }),
        ("prefs", "set") | ("ui_control", "set_view") => settings(a),
        ("project", "revert") => Some(tr("asked.back").text.into()),
        ("recipe", "setup") => Some(tr("asked.practice").text.into()),
        _ => None,
    };
    known.unwrap_or_else(|| general(tool, op, a))
}
/// Calls as they are kept, one in a line ("marker add {…}", "marker {…}"): each in words, with what stands beside it. Another line is left as it is.
pub fn lines(text: &str) -> String {
    let one = |l: &str| -> Option<String> {
        let (head, json) = l.split_once(" {")?;
        let mut v = serde_json::Deserializer::from_str(&l[head.len() + 1..]).into_iter::<Value>();
        let mut a = v.next()?.ok()?;
        let rest = &json[(v.byte_offset() - 1).min(json.len())..];
        let mut w = head.split_whitespace();
        let tool = w.next().filter(|t| pn_commands::find(t).is_some())?;
        let more: Vec<&str> = w.collect();
        // (an operation stands behind the command; what a step says of itself is in brackets)
        let said = match more.split_first() {
            Some((op, rest)) if !op.starts_with('(') => {
                a["op"] = Value::from(*op);
                rest.join(" ")
            }
            _ => more.join(" "),
        };
        Some(format!("{} {said}{rest}", call(tool, &a)).trim().to_string())
    };
    text.lines().map(|l| one(l.trim_start()).unwrap_or_else(|| l.to_string())).collect::<Vec<_>>().join("\n")
}
/// What it is called, what it does, and what it is given.
fn general(tool: &str, op: &str, a: &Value) -> String {
    let title = pn_commands::find(tool).map_or_else(|| word(tool), |t| pick(t.title, t.title_zh).to_string());
    let mut v = vec![];
    if !op.is_empty() {
        v.push(if lang() == Lang::Zh { pn_commands::help::operation(tool, op).to_string() } else { word(op) })
    }
    v.extend(a.as_object().into_iter().flatten().filter(|(k, x)| *k != "op" && !x.is_null()).map(|(k, x)| format!("{} {}", word(k), value(x))));
    if v.is_empty() { title } else { format!("{title}: {}", v.join(", ")) }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn kept_calls_are_said_in_words() {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        crate::strings::register();
        let t = lines("marker add (a mark) {\"at\":0} when ${x}\nmarker {\"op\":\"add\",\"name\":\"a {b}\"}\n${x} = 1");
        assert_eq!(t, "Markers: add, at 0 (a mark) when ${x}\nMarkers: add, name a {b}\n${x} = 1");
    }
    /// Nothing that it is given is left out, and nothing of it is JSON.
    #[test]
    fn a_call_is_said_whole() {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        crate::strings::register();
        for (tool, a, has) in [
            ("ui_control", json!({"op": "act", "path": "edit/timeline", "gesture": "click"}), vec!["Clicks", "timeline"]),
            ("ui_control", json!({"op": "act", "path": "edit/inspector/body", "gesture": "type", "value": "all"}), vec!["all", "body"]),
            ("ui_control", json!({"op": "page", "name": "color"}), vec!["Colour page"]),
            ("command_run", json!({"id": "cut.split"}), vec!["Split"]),
            ("prefs", json!({"op": "set", "values": {"agent_port": 4000, "language": "en"}}), vec!["4000", "English"]),
            ("marker", json!({"op": "add", "at": 1, "name": "Look here", "x_y": {"a": [1, 2]}}), vec!["Markers", "add", "Look here", "at 1", "1, 2"]),
        ] {
            let t = call(tool, &a);
            assert!(has.iter().all(|w| t.contains(w)) && !t.contains(['{', '_', '"']) && !t.contains(" · "), "{tool} {a}: {t}");
        }
    }
}
