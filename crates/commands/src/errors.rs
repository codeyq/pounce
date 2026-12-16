//! What a refusal says besides its words (mcp-errors): a code that stays the same whatever the words are, in both languages, the argument that is meant,
//! what it may be, the nearest of what was written, and the call that helps. The words themselves are for reading; they are part of it as they are.
use crate::{ToolDef, find};
use serde_json::{Map, Value, json};

pub struct Code {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    /// What to do, in both languages.
    pub hint: (&'static str, &'static str),
    /// Pieces of the sentences that are of this kind.
    said: &'static [&'static str],
}
/// In the order in which they are looked for: what is meant most particularly first.
pub const CODES: &[Code] = &[
    Code { id: "internal", en: "A fault of Pounce", zh: "Pounce 内部错误", hint: ("Do not repeat the call; diagnostics has what there is of it.", "不要重复调用；诊断信息中有详细记录。"), said: &["internal error", "panicked", "draft lost", "bug in the server"] },
    Code { id: "cancelled", en: "Cancelled", zh: "已取消", hint: ("Nothing is left half done; call again if it was not meant.", "没有留下半成品；如非本意请重新调用。"), said: &["cancelled", "was stopped"] },
    Code { id: "stale", en: "The project has changed meanwhile", zh: "项目已被更改", hint: ("Read what changed (collab op=changes), then call again with the new revision.", "先读取变更（collab op=changes），再用新的修订号调用。"), said: &["is at revision", "expect_rev", "changed by someone else", "faster than", "was changed by", "another project is open", "no longer the open project", "numbers begin anew", "revision "] },
    Code { id: "reserved", en: "Reserved by another agent", zh: "已被其他代理保留", hint: ("Work on something else, wait, or see collab op=list.", "先处理其他内容、等待，或查看 collab op=list。"), said: &["is reserved by", "reserved:", "had reserved"] },
    Code { id: "being_asked", en: "The person is being asked", zh: "正在询问使用者", hint: ("Tell them what it is for, go on with something else, and repeat the same call: it finds their answer.", "请说明用途，先做其他事，再重复同一调用即可得到答复。"), said: &["is being asked", "waiting for approval"] },
    Code { id: "not_allowed", en: "Only with the person's word", zh: "需要使用者许可", hint: ("Ask the person; without a window pounce mcp --allow says it.", "请询问使用者；没有窗口时由 pounce mcp --allow 授权。"), said: &["--allow", "not allowed", "the person", "a person", "consent", "by hand only", "is not permitted", "did not confirm", "cannot show the question", "allow-list", "has no scope"] },
    Code { id: "needs_window", en: "Needs the window of the application", zh: "需要应用窗口", hint: ("Start the application, or use a command that works without it.", "请启动应用，或使用无需窗口的命令。"), said: &["app window", "the window is", "needs the window", "without the application", "window is not open", "no window", "headless"] },
    Code { id: "locked", en: "Locked", zh: "已锁定", hint: ("Unlock the track (track op=set) or leave it out.", "解锁轨道（track op=set）或不要包含它。"), said: &["locked", "is write-protected"] },
    Code { id: "busy", en: "Something is running", zh: "正在运行其他任务", hint: ("Wait for it (job op=wait, tasks op=list) and call again.", "等待其完成（job op=wait、tasks op=list）后重试。"), said: &["is running", "already running", "is being", "still running", "busy", "in progress", "are running", "is rendering"] },
    Code { id: "empty", en: "Names nothing", zh: "没有指定任何对象", hint: ("Leave the argument out for what is meant without it, or name what is meant.", "省略该参数以使用默认含义，或明确指定对象。"), said: &["is an empty list", "names nothing", "is empty", "are empty", "matched nothing", "matched no", "matches nothing", "match nothing", "nothing is selected", "is blank"] },
    Code { id: "exists", en: "Is there already", zh: "已存在", hint: ("Choose another name, or say that it may be replaced (overwrite=true).", "换一个名称，或允许替换（overwrite=true）。"), said: &["overwrite=true", "already exists", "exists already", "there is already", "is there already", "already has", "already is", "already in", "already", "is taken"] },
    Code { id: "offline", en: "The media is not there", zh: "素材离线", hint: ("media_relink op=list shows what is missing and where it was.", "media_relink op=list 可查看缺失的素材。"), said: &["offline", "is not there any more", "file is missing", "media is gone", "lies there no more"] },
    Code { id: "file", en: "The file cannot be used", zh: "文件无法使用", hint: ("Look at the path, the format and the rights of the folder.", "请检查路径、格式和文件夹权限。"), said: &["cannot open", "cannot read", "cannot write", "cannot save", "cannot create", "no such file", "no space", "disk is full", "is full", "is no folder", "is not a folder", "does not exist", "is no file", "not a file", "cannot be read", "cannot be written", "cannot be opened", "could not be", "os error", "no file", "is a folder", "the folder", "is not a movie", "is no picture", "is not a picture", "unreadable", "inside the bundle", "never written", "is written"] },
    Code { id: "unknown_tool", en: "There is no such command", zh: "没有这个命令", hint: ("schema_get kind=tools lists all of them.", "schema_get kind=tools 列出全部命令。"), said: &["unknown tool", "no tool '", "no command '", "there is no command", "is no tool", "unknown command"] },
    Code { id: "unknown_argument", en: "An argument that is not taken", zh: "不接受的参数", hint: ("schema_get kind=tool describes the arguments of every operation.", "schema_get kind=tool 说明各操作的参数。"), said: &["unknown argument", "unknown key", "is not taken", "does not take", "takes no", "not an argument", "are not taken", " takes ", "only with", "unknown '", "would be ignored", "is for op", "fits one", "unknown field", "unknown parameter", "unknown media property", "unknown setting", "has no parameter", "does not go with", "go together", "together with"] },
    Code { id: "out_of_range", en: "Outside of what is possible", zh: "超出范围", hint: ("Use a value of the range that is named.", "请使用所给范围内的值。"), said: &["out of range", "outside", "at most", "at least", "limits ", "too long", "is not within", "is longer than", "is shorter than", "too large", "too many", "too small", "too short", "too far", "is before", "is after", "behind the end", "behind the", "before the beginning", "must be around", "above", "below", "1 to ", "0 to ", "must hold", " from ", "is negative", "negative", "must lie", "not behind", "more than"] },
    Code { id: "missing_argument", en: "An argument is missing", zh: "缺少参数", hint: ("schema_get kind=tool says what the operation needs.", "schema_get kind=tool 说明该操作需要什么。"), said: &["is required", "are required", "is needed", "are needed", "needs a ", "needs an ", "give ", "name the", "needs edits", "of which", "which ones", "which masks", "which bus", " needs ", "say ", "missing", "nothing to ", "choose "] },
    Code { id: "invalid_value", en: "A value that cannot be", zh: "无效的值", hint: ("Use one of the values that are named.", "请使用所列出的值之一。"), said: &["is not valid", "expected", "must be", "is no ", "is not a", "cannot read", "invalid", "is none of", "use one of", "valid:", "should be", "not '", "cannot be used", "must have", "is neither", "bad ", "unknown ", "is not one of", "are not", "has to be", "does not fit", "is not an"] },
    Code { id: "not_found", en: "Is not there", zh: "不存在", hint: ("Read what is there (project_get, timeline_get, media_get) and name one of those.", "先读取现有内容（project_get、timeline_get、media_get），再指定其中之一。"), said: &["there is no ", "no clip", "no timeline", "no media", "no node", "no window", "no track", "no marker", "no still", "no group", "no job", "no bin", "no effect", "no bus", "no project", "no active", "not found", "has no ", "there are no", "no such", "is gone", "is a node of", "is not of", "no preset", "no '", "no grade", "no key", "no subtitle", "no transcript", "no lease", "no comment", "no snapshot", "no macro", "no recipe", "no plan", "no review", "no session", "is not in", "not among", "none of", "no edit", "no sound", "no picture", "no fx", "nobody", "no "] },
    Code { id: "unsupported", en: "Cannot be done on this Mac", zh: "此 Mac 不支持", hint: ("app_info says what this Mac can do.", "app_info 说明此 Mac 的能力。"), said: &["not supported", "unsupported", "needs macos", "this mac", "not available here", "no device", "not built"] },
    Code { id: "not_possible", en: "Not possible as things are", zh: "当前无法执行", hint: ("The sentence says what stands in the way; change that first.", "说明中指出了阻碍，请先处理。"), said: &[] },
];
/// What to do about a provider that the person has not allowed.
pub const PROVIDER_HINT: (&str, &str) = ("Ask the person to allow it in Pounce > Settings, Providers.", "请使用者在 Pounce > 设置 > 生成服务 中允许它。");
pub fn code(id: &str) -> &'static Code {
    CODES.iter().find(|c| c.id == id).unwrap_or(&CODES[CODES.len() - 1])
}
/// Sentences of the door (`check`, `there`): what they are is plain from their own words, whatever they list behind them.
const DOOR: &[(&str, &str)] = &[
    ("unknown argument", "unknown_argument"), ("is an empty list", "empty"), (": expected ", "invalid_value"), ("is not valid. use one of", "invalid_value"), ("unknown tool", "unknown_tool"), ("no command '", "unknown_tool"),
    // (what nothing here does, with what does it instead)
    ("is a project that only", "unsupported"), ("is an encrypted draft", "unsupported"), ("is a document that only", "unsupported"), ("for which there is no decoder", "unsupported"), ("sound in dts", "unsupported"), ("tape output is not supported", "unsupported"), ("with a protocol of their own are not supported", "unsupported"),
    ("is beyond the end", "out_of_range"), ("is not before the end", "out_of_range"), ("is not on the timeline", "out_of_range"), ("can only move between", "out_of_range"), ("cannot reach", "out_of_range"),
    ("there is nothing with", "not_found"), ("is reserved by", "reserved"), ("no clip:", "not_found"), ("no media:", "not_found"), ("no timeline:", "not_found"), ("as a time: no ", "not_found"), ("as a time", "invalid_value"), ("as a duration", "invalid_value"), ("as an id", "invalid_value"), ("project changed", "stale"), ("expect_rev", "stale"), ("the project is at revision", "stale"), ("changed by someone else", "stale"),
];
/// The kind of a refusal, by its words.
pub fn kind(text: &str) -> &'static Code {
    // (names that people gave say nothing about the kind, nor does what is listed for choice)
    let t = unquoted(text).to_lowercase();
    if let Some(d) = DOOR.iter().filter_map(|d| Some((t.find(d.0)?, d.1))).min_by_key(|d| d.0) {
        return code(d.1);
    }
    let end = ["did you mean", " similar: ", "; there are", ". there are", ". valid:"].iter().filter_map(|e| t.find(e)).min().unwrap_or(t.len());
    let t = &t[..end];
    CODES.iter().find(|c| c.said.iter().any(|s| t.contains(s))).unwrap_or(&CODES[CODES.len() - 1])
}
/// A sentence without what stands in quotes ("'the locked room' has no sound": no lock). The quotes stay.
fn unquoted(text: &str) -> String {
    let (mut out, mut inside, mut before) = (String::new(), false, ' ');
    let chars: Vec<char> = text.chars().collect();
    for (i, c) in chars.iter().copied().enumerate() {
        let after = chars.get(i + 1).copied().unwrap_or(' ');
        // an apostrophe stands between letters
        let quote = c == '\'' && !(before.is_alphanumeric() && after.is_alphanumeric());
        if quote {
            inside = !inside;
            out.push(c)
        } else if !inside {
            out.push(c)
        }
        before = c;
    }
    out
}
/// The tool that refused: of a batch the one of the operation that failed.
fn of(tool: &str, text: &str) -> Option<&'static ToolDef> {
    let inner = text.find("ops[").and_then(|i| {
        let rest = &text[i..];
        let (a, b) = (rest.find(" (")?, rest.find(')')?);
        find(rest.get(a + 2..b)?)
    });
    inner.or_else(|| find(tool))
}
fn word(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'
}
/// Words of a sentence that could be the name of an argument, those in quotes first.
fn names(text: &str) -> Vec<&str> {
    let quoted = text.split('\'').skip(1).step_by(2).filter(|w| !w.is_empty() && w.chars().all(word));
    let plain = text.split(|c: char| !word(c)).filter(|w| !w.is_empty());
    quoted.chain(plain).collect()
}
/// What may stand there, as the schema has it.
fn valid(p: &Value) -> Option<Value> {
    if p["enum"].is_array() {
        return Some(p["enum"].clone());
    }
    if p["items"]["enum"].is_array() {
        return Some(p["items"]["enum"].clone());
    }
    let (lo, hi) = (&p["minimum"], &p["maximum"]);
    (!lo.is_null() || !hi.is_null()).then(|| json!({"min": lo, "max": hi}))
}
/// "Did you mean a, b?"
fn nearest(text: &str) -> Vec<String> {
    let Some((_, rest)) = text.split_once("Did you mean ") else { return vec![] };
    let end = rest.find(['?', '.', ';']).unwrap_or(rest.len());
    rest[..end].split([',', '|']).flat_map(|x| x.split(" or ")).map(|x| x.trim().trim_matches('\'').to_string()).filter(|x| !x.is_empty()).collect()
}
/// The first call that a sentence names: "collab(op=list)".
fn call(text: &str) -> Option<Value> {
    let b = text.as_bytes();
    for (i, _) in text.match_indices('(') {
        let start = text[..i].char_indices().rev().take_while(|x| word(x.1)).last().map(|x| x.0);
        let Some(t) = start.and_then(|s| find(&text[s..i])) else { continue };
        let end = text[i..].find(')').map(|k| i + k)?;
        debug_assert!(b[i] == b'(');
        let mut args = Map::new();
        for p in text[i + 1..end].split([',', ' ']).filter(|p| !p.is_empty()) {
            if let Some((k, v)) = p.split_once('=').filter(|(k, v)| k.chars().all(word) && !v.is_empty() && !v.contains(['<', '[', '{', '?', '|'])) {
                args.insert(k.into(), json!(v.trim_matches(['\'', '"'])));
            }
        }
        return Some(json!({"tool": t.name, "args": args}));
    }
    None
}
/// All that a refusal says, for a program: `code`, its sentence in both languages, what to do in both, the words themselves; where they are known the
/// argument (`field`), what it may be (`valid`), the nearest of what was written and the call that helps.
pub fn told(tool: &str, text: &str) -> Value {
    let c = kind(text);
    let t = of(tool, text);
    let mut o = json!({"code": c.id, "message": text, "en": c.en, "zh": c.zh, "hint": c.hint.0, "hint_zh": c.hint.1});
    // (a provider is allowed in the window alone: no switch of a program allows it)
    if c.id == "not_allowed" && text.contains("Settings, Providers") {
        (o["hint"], o["hint_zh"]) = (json!(PROVIDER_HINT.0), json!(PROVIDER_HINT.1))
    }
    if let Some(t) = t {
        if t.name != tool {
            o["tool"] = json!(t.name)
        }
        let schema = t.input_schema();
        // ("speed: speed: expected ...": the tool, then the argument)
        let own = text.strip_prefix(&format!("{}: ", t.name)).unwrap_or(text);
        let field = names(own).into_iter().find(|w| schema["properties"].get(*w).is_some());
        if let Some(f) = field {
            o["field"] = json!(f);
            if let Some(v) = valid(&schema["properties"][f]) {
                o["valid"] = v
            }
        }
    }
    let near = nearest(text);
    if !near.is_empty() {
        o["nearest"] = json!(near)
    }
    o["call"] = call(text).unwrap_or_else(|| match (c.id, t) {
        ("unknown_tool", _) | (_, None) => json!({"tool": "schema_get", "args": {"kind": "tools"}}),
        ("stale", _) => json!({"tool": "collab", "args": {"op": "changes"}}),
        ("reserved", _) => json!({"tool": "collab", "args": {"op": "list"}}),
        ("busy", _) => json!({"tool": "job", "args": {"op": "list"}}),
        ("offline", _) => json!({"tool": "media_relink", "args": {"op": "list"}}),
        ("needs_window" | "unsupported", _) => json!({"tool": "app_info", "args": {}}),
        ("not_found", _) => json!({"tool": "project_get", "args": {}}),
        (_, Some(t)) => json!({"tool": "schema_get", "args": {"kind": "tool", "id": t.name}}),
    });
    o
}
/// All codes, for `schema_get(kind=errors)`.
pub fn list() -> Value {
    json!(CODES.iter().map(|c| json!({"code": c.id, "en": c.en, "zh": c.zh, "hint": c.hint.0, "hint_zh": c.hint.1})).collect::<Vec<_>>())
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A provider that the person has not allowed is allowed in the window: the hint says so, not the switch of `pounce mcp`.
    #[test]
    fn a_provider_is_allowed_in_settings() {
        let o = told("generate", "provider acme was not allowed on this Mac, or was changed since: the person at this Mac reads it and allows it (Pounce > Settings, Providers). Nothing was done");
        assert!(o["code"] == "not_allowed" && o["hint"] == PROVIDER_HINT.0 && o["hint_zh"] == PROVIDER_HINT.1, "{o}");
        let o = told("media_import", "not allowed: /etc/hosts is in none of the folders that agents may use (/a). Ask the person.");
        assert!(o["code"] == "not_allowed" && o["hint"] == code("not_allowed").hint.0, "{o}");
    }
    #[test]
    fn a_name_is_not_the_kind() {
        assert_eq!(kind("'the locked room' has no sound").id, "not_found");
        assert_eq!(kind("V1 is locked").id, "locked");
        assert_eq!(kind("that can't be: it's locked").id, "locked");
    }
    #[test]
    fn what_a_sentence_names() {
        let o = told("grade", "ops[2] (edit): op='splt' is not valid. Use one of: split, delete. Did you mean split?");
        assert_eq!((&o["code"], &o["tool"], &o["field"], &o["nearest"]), (&json!("invalid_value"), &json!("edit"), &json!("op"), &json!(["split"])));
        assert!(o["valid"].as_array().is_some_and(|l| l.iter().any(|x| x == "split")), "{o}");
        assert_eq!(told("param_set", "clip:3 is reserved by agent:b for 12 s more: see collab(op=list)")["call"], json!({"tool": "collab", "args": {"op": "list"}}));
        assert_eq!(told("nonsense", "unknown tool 'nonsense'")["call"], json!({"tool": "schema_get", "args": {"kind": "tools"}}));
    }
}
