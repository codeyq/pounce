//! The manual, made from the registry: a page for every command, effect, transition and generator, in Chinese and in English. What a command
//! does is written once (its description and schema); what Chinese pages say more is in `help_zh`.
use crate::{ToolDef, help_zh, tools};
use pn_base::*;
use pn_model::{ParamSchema, schemas};
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Page {
    /// "command:trim", "effect:glow"
    pub id: String,
    pub title: String,
    pub text: String,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Lang {
    Zh,
    En,
}
/// What can be asked about: (id, English, Chinese).
pub fn topics() -> Vec<(String, String, String)> {
    let mut v: Vec<(String, String, String)> = tools::there().map(|t| (format!("command:{}", t.name), t.title.to_string(), t.title_zh.to_string())).collect();
    let lists: [(&str, Vec<&ParamSchema>); 4] = [("effect", schemas::all_video_fx().collect()), ("sound", schemas::AUDIO_FX.iter().collect()), ("transition", schemas::all_transitions().collect()), ("generator", schemas::all_generators().collect())];
    for (k, l) in lists {
        v.extend(l.iter().map(|s| (format!("{k}:{}", s.id), s.en.to_string(), s.zh.to_string())));
    }
    v
}
fn kind_of(v: &Value) -> String {
    if let Some(e) = v["enum"].as_array() {
        return e.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" | ");
    }
    match v["type"].as_str() {
        Some("array") => format!("[{}]", kind_of(&v["items"])),
        Some(t) => t.into(),
        None => "any".into(),
    }
}
fn command(t: &ToolDef, l: Lang) -> Page {
    let s = t.input_schema();
    let mut x = String::new();
    let zh = l == Lang::Zh;
    if zh {
        x += help_zh::tool(t.name);
        x += "\n\n";
        if !t.ops.is_empty() {
            x += "操作 op：\n";
            for o in t.ops {
                x += &format!("- {o} {}\n", help_zh::op(t.name, o));
            }
            x.push('\n');
        }
        x += "说明（英文）：\n";
    }
    // one line per operation
    let mut first = true;
    for part in t.desc.split(" ; ") {
        x += if first { "" } else { "- " };
        x += part.trim();
        x.push('\n');
        first = false;
    }
    if let Some(p) = s["properties"].as_object().filter(|p| !p.is_empty()) {
        x += if zh { "\n参数：\n" } else { "\nArguments:\n" };
        let need: Vec<&str> = s["required"].as_array().into_iter().flatten().filter_map(|r| r.as_str()).collect();
        for (k, v) in p {
            let must = if need.contains(&k.as_str()) { if zh { "，必填" } else { ", required" } } else { "" };
            x += &format!("- {k} ({}{must}) {}\n", kind_of(v), v["description"].as_str().unwrap_or(""));
        }
    }
    let flags: Vec<&str> = [(t.read_only, "only looks, changes nothing", "只读"), (t.destructive, "can remove or replace something", "可能删除或替换内容")].iter().filter(|f| f.0).map(|f| if zh { f.2 } else { f.1 }).collect();
    if !flags.is_empty() {
        x += &format!("\n{}\n", flags.join(if zh { "，" } else { ", " }));
    }
    Page { id: format!("command:{}", t.name), title: if zh { format!("{} · {}", t.title_zh, t.name) } else { format!("{} · {}", t.title, t.name) }, text: x }
}
fn parameters(k: &str, s: &'static ParamSchema, l: Lang) -> Page {
    let zh = l == Lang::Zh;
    let mut x = String::new();
    x += if zh { "参数：\n" } else { "Parameters:\n" };
    if s.defs.is_empty() {
        x = if zh { "没有参数。\n".into() } else { "No parameters.\n".into() };
    }
    for d in s.defs {
        let name = if zh { d.zh } else { d.en };
        let range = if !d.choices.is_empty() {
            d.choices.join(" | ")
        } else if d.ty == pn_model::ParamType::Str {
            String::new()
        } else if d.ty == pn_model::ParamType::Bool {
            if zh { "开 | 关".into() } else { "on | off".into() }
        } else {
            format!("{} … {}{}", d.min, d.max, if d.unit.is_empty() { String::new() } else { format!(" {}", d.unit) })
        };
        x += &format!("- {name} ({}) {range}\n", d.id);
    }
    Page { id: format!("{k}:{}", s.id), title: if zh { format!("{} · {}", s.zh, s.id) } else { format!("{} · {}", s.en, s.id) }, text: x }
}
/// What an operation of a command is called, in Chinese.
pub fn operation(tool: &str, op: &str) -> &'static str {
    help_zh::op(tool, op)
}
/// A page by its id; "trim" alone is the command.
pub fn page(id: &str, l: Lang) -> Result<Page> {
    let (k, n) = id.split_once(':').unwrap_or(("command", id));
    let found = match k {
        "command" => crate::find(n).filter(|t| !crate::doors::held_tool(t.name)).map(|t| command(t, l)),
        "effect" => schemas::video_fx(n).map(|s| parameters(k, s, l)),
        "sound" => schemas::audio_fx(n).map(|s| parameters(k, s, l)),
        "transition" => schemas::transition(n).map(|s| parameters(k, s, l)),
        "generator" => schemas::generator(n).map(|s| parameters(k, s, l)),
        _ => None,
    };
    found.with_context(|| {
        let near = crate::nearest(n, topics().iter().map(|t| t.0.split_once(':').map_or("", |x| x.1).to_string()).collect::<Vec<_>>().iter().map(String::as_str));
        format!("there is no page '{id}'. Near: {}. help(op=search) finds pages by words", near.join(", "))
    })
}
/// Pages with these words, best first: in the name, in the title, in the text.
pub fn search(text: &str, l: Lang, most: usize) -> Vec<(Page, f32)> {
    let words: Vec<String> = text.to_lowercase().split_whitespace().map(str::to_string).collect();
    if words.is_empty() {
        return vec![];
    }
    let mut v: Vec<(Page, f32)> = topics()
        .into_iter()
        .filter_map(|(id, en, zh)| {
            let p = page(&id, l).ok()?;
            let (name, title, body) = (id.to_lowercase(), format!("{en} {zh}").to_lowercase(), p.text.to_lowercase());
            let mut score = 0.0;
            for w in &words {
                let mut s = 0.0;
                if name.split([':', '_']).any(|x| x == w) {
                    s += 6.0
                }
                if name.contains(w) {
                    s += 2.0
                }
                if title.split([' ', '·']).any(|x| x == w) {
                    s += 5.0
                }
                if title.contains(w) {
                    s += 3.0
                }
                if body.contains(w) {
                    s += 1.0 + (body.matches(w.as_str()).count() as f32).min(5.0) * 0.1
                }
                if s == 0.0 {
                    return None;
                }
                score += s;
            }
            Some((p, score))
        })
        .collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.id.cmp(&b.0.id)));
    v.truncate(most);
    v
}
/// The whole manual as one page for a browser.
pub fn manual(l: Lang) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let zh = l == Lang::Zh;
    let title = if zh { "Pounce 手册" } else { "Pounce manual" };
    let mut o = format!("<!doctype html>\n<html lang=\"{}\"><head><meta charset=\"utf-8\"><title>{title}</title><style>body{{font:14px/1.5 -apple-system,\"PingFang SC\",sans-serif;max-width:860px;margin:32px auto;padding:0 16px;color-scheme:light dark}}pre{{white-space:pre-wrap;font:inherit}}h2{{margin-top:32px}}</style></head><body><h1>{title}</h1>\n<ul>\n", if zh { "zh" } else { "en" });
    let t = topics();
    for (id, en, z) in &t {
        o += &format!("<li><a href=\"#{id}\">{}</a></li>\n", esc(if zh { z } else { en }));
    }
    o += "</ul>\n";
    for (id, ..) in &t {
        if let Ok(p) = page(id, l) {
            o += &format!("<h2 id=\"{id}\">{}</h2>\n<pre>{}</pre>\n", esc(&p.title), esc(&p.text));
        }
    }
    o + "</body></html>\n"
}
pub(crate) fn tool(app: &crate::App, a: &crate::Args) -> Result<Value> {
    let l = if a.str("language") == Some("en") { Lang::En } else { Lang::Zh };
    Ok(match a.op() {
        "topics" => json!({"topics": topics().iter().map(|(id, en, zh)| json!({"id": id, "name": en, "name_zh": zh})).collect::<Vec<_>>()}),
        "get" => json!(page(a.need("id")?, l)?),
        "search" => json!({"pages": search(a.need("text")?, l, 12).iter().map(|(p, s)| json!({"id": p.id, "title": p.title, "score": (s * 10.0).round() / 10.0, "begins": p.text.lines().next().unwrap_or("").chars().take(160).collect::<String>()})).collect::<Vec<_>>()}),
        _ => {
            let to = crate::files::target(a, crate::files::HTML)?;
            crate::files::put(app, a, &to, manual(l).as_bytes())?;
            json!({"path": to, "pages": topics().len()})
        }
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_command_has_a_page_in_both_languages() {
        let cjk = |s: &str| s.chars().filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c)).count();
        let mut missing = vec![];
        for t in tools::all() {
            for l in [Lang::En, Lang::Zh] {
                // (also of those that this version does not have)
                let p = if crate::doors::held_tool(t.name) { command(t, l) } else { page(t.name, l).unwrap() };
                assert!(p.text.len() > 40 && !p.title.is_empty(), "{}", t.name);
            }
            if cjk(help_zh::tool(t.name)) < 8 {
                missing.push(t.name.to_string());
            }
            missing.extend(t.ops.iter().filter(|o| cjk(help_zh::op(t.name, o)) < 1).map(|o| format!("{} {o}", t.name)));
        }
        assert!(missing.is_empty(), "no Chinese words in help_zh for {missing:?}");
        // (an operation that means something else in one tool: "tool op")
        assert_eq!(help_zh::twice(), Vec::<&str>::new(), "two words for one operation: the second is never read");
        for (id, ..) in topics() {
            for l in [Lang::En, Lang::Zh] {
                assert!(!page(&id, l).unwrap().text.is_empty(), "{id}");
            }
        }
        // nothing is left over of commands that are gone
        for (n, _) in help_zh::TOOLS {
            assert!(crate::find(n).is_some(), "help_zh speaks of '{n}', which is no command");
        }
    }
    #[test]
    fn pages_are_found() {
        for (q, want, l) in [("trim", "command:trim", Lang::En), ("归档", "command:project_package", Lang::Zh), ("glow", "effect:glow", Lang::En), ("辉光", "effect:glow", Lang::Zh), ("transcode prores", "command:media_transcode", Lang::En), ("批注", "command:review", Lang::Zh), ("keyword rating", "command:keywords", Lang::En), ("宏", "command:macro", Lang::Zh)] {
            let r = search(q, l, 3);
            assert!(r.iter().any(|p| p.0.id == want), "{q}: {:?}", r.iter().map(|p| &p.0.id).collect::<Vec<_>>());
        }
        assert!(search("", Lang::Zh, 5).is_empty() && search("zzzzqqq", Lang::En, 5).is_empty());
        assert!(page("trimm", Lang::En).unwrap_err().to_string().contains("trim"));
        let m = manual(Lang::Zh);
        assert!(m.contains("id=\"command:trim\"") && !m.contains("http"));
    }
}
