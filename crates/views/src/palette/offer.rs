//! A name with a value behind it ("增益 1.2", "speed 50%", "marker green \"fix flare\""): offered only where what stands in front is a name of the thing and
//! the rest is a value that it takes. "Nudge back" is not the setting "Nudge by" of "back".
use super::*;
use crate::params::choice_of;
use pn_ui::core::value::parse_number;

/// A number by itself, sums and all (G-43); not `+=5`, where what it is now is not known.
pub(super) fn alone(v: &str, unit: &str) -> Option<f64> {
    if v.contains("+=") || v.contains("-=") || v.contains("*=") || v.contains("/=") { None } else { parse_number(v, 0.0, unit) }
}
/// What a command takes behind its name.
enum Takes {
    /// A number, a time, one of a few: the value as it is said, None for anything else.
    Value(fn(&Session, &str) -> Option<String>),
    /// Any words: only behind the whole name, or a name of what is made.
    Words(&'static [&'static str]),
}
fn takes(id: &str) -> Option<Takes> {
    use Takes::*;
    Some(match id {
        "clip.speed" => Value(|_, v| alone(v, "%").map(|_| v.to_string())),
        "go.timecode" => Value(|s, v| time_of(s, v).map(|_| v.to_string())),
        "go.timecodePlus" | "go.timecodeMinus" | "gap.insert" => {
            Value(|s, v| pn_commands::parse_dur(&json!(v), s.rate()).filter(|t| *t > Time::ZERO).map(|_| v.to_string()))
        }
        "object.label" => Value(|_, v| label_of(v).map(|l| l.map_or_else(|| v.to_string(), |l| pick(l.en, l.zh).to_string()))),
        "play.resolution" => Value(|_, v| resolution(v).map(|_| v.to_string())),
        "app.language" => Value(|_, v| prefs::find("language").and_then(|d| setting(d, v))),
        "media.rate" => Value(|_, v| stars(v).map(|_| v.to_string())),
        "object.edit" => Words(&["rename", "重命名"]),
        "marker.add" => Words(&["marker", "标记"]),
        "title.add" => Words(&["title", "text", "标题", "文字"]),
        "subtitle.add" => Words(&["subtitle", "caption", "字幕"]),
        "timeline.new" => Words(&["timeline", "时间线"]),
        "bin.new" => Words(&["bin", "素材箱"]),
        _ => return None,
    })
}
/// What a command makes of words, as its row says it: "fix flare", "Green · fix flare".
pub(super) fn made(what: &What, v: &str) -> Option<String> {
    let What::Cmd(id) = what else { return None };
    let Some(Takes::Words(_)) = takes(id) else { return None };
    Some(match (*id, words_of_marker(v)) {
        ("marker.add", (Some(c), text)) => LABELS.iter().find(|l| l.id == c).map_or(text.clone(), |l| format!("{} · {text}", pick(l.en, l.zh))),
        _ => unquote(v).to_string(),
    })
}
/// The value as it is said and will be set, and how well the name in front of it fits.
pub(super) fn of(s: &Session, it: &Item, name: &str, v: &str) -> Option<(i32, String)> {
    let fits = named(name, &it.words).filter(|n| *n >= WORD)?;
    let (whole, v, names): (bool, String, &[&str]) = match &it.what {
        What::Param(addr, id) => {
            let d = def_of(addr, id)?;
            (d.ty == ParamType::Str, param(d, v)?, &[])
        }
        What::Setting(id) => {
            let d = prefs::find(id)?;
            (d.kind == ParamKind::Text, setting(d, v)?, &[])
        }
        What::Cmd("object.edit") if s.target_clips().is_empty() => return None,
        What::Cmd(id) => match takes(id)? {
            Takes::Value(f) => (false, f(s, v)?, &[]),
            Takes::Words(names) => (true, v.to_string(), names),
        },
        _ => return None,
    };
    if whole && fits < WHOLE {
        // what is made, and any words: behind everything that has what was typed in its name
        let of_it = |n: &&str| *n == name || latin(n).split(' ').any(|l| l == name);
        return names.iter().any(of_it).then_some((SAID - VALUED, v));
    }
    Some((fits, v))
}
/// Of a few: the one that is meant, also by its beginning while it is typed.
fn of_a_few<'a>(v: &str, all: impl Iterator<Item = (&'a str, &'a str)> + Clone) -> Option<String> {
    let v = v.trim().to_lowercase();
    let is = |x: &(&str, &str)| x.0 == v || x.1.to_lowercase() == v;
    let begins = |x: &(&str, &str)| x.0.starts_with(&v) || x.1.to_lowercase().starts_with(&v);
    (!v.is_empty()).then(|| all.clone().find(is).or_else(|| all.clone().find(begins))).flatten().map(|x| x.1.to_string())
}
/// A value of a parameter. (A number out of its range is one: what is allowed is said when it is run.)
fn param(d: &ParamDef, v: &str) -> Option<String> {
    let n = v.trim().trim_end_matches(d.unit).trim().replace('−', "-").to_lowercase();
    match d.ty {
        ParamType::Choice => return of_a_few(v, d.choices.iter().map(|c| (*c, choice_of(d, c)))),
        ParamType::Bool => ["on", "off", "true", "false", "1", "0", "yes", "no", "开", "关"].contains(&n.as_str()),
        ParamType::Str => true,
        ParamType::Color => pn_model::params::parse_value(d, &json!(v.trim())).is_ok(),
        _ => {
            let n = ["+=", "-=", "*=", "/="].iter().find_map(|p| n.strip_prefix(p)).unwrap_or(&n);
            let each: Vec<&str> = n.split([',', ' ']).filter(|x| !x.is_empty()).collect();
            !each.is_empty() && each.len() <= d.ty.comps().max(1) && each.iter().all(|x| parse_number(x, 0.0, d.unit).is_some())
        }
    }
    .then(|| v.to_string())
}
fn setting(d: &prefs::Def, v: &str) -> Option<String> {
    match d.kind {
        ParamKind::Choice if !d.choices.is_empty() => of_a_few(v, d.choices.iter().map(|c| (c.0, pick(c.1, c.2)))).or_else(|| d.parse(&json!(v)).ok().map(|_| v.to_string())),
        ParamKind::Float | ParamKind::Int => alone(v, d.unit).map(|_| v.to_string()),
        _ => d.parse(&json!(v)).ok().map(|_| v.to_string()),
    }
}
/// A label by its id or its name; Some(None) takes the label off.
pub(super) fn label_of(v: &str) -> Option<Option<&'static LabelColor>> {
    let l = LABELS.iter().find(|l| l.id == v.to_lowercase() || l.zh == v || l.en.eq_ignore_ascii_case(v));
    l.map(Some).or_else(|| ["none", "无"].contains(&v).then_some(None))
}
/// Playback resolution as people write it.
pub(super) fn resolution(v: &str) -> Option<&'static str> {
    Some(match v {
        "auto" | "自动" => "auto",
        "1/1" | "full" | "1" => "full",
        "1/2" | "half" | "2" => "half",
        "1/4" | "quarter" | "4" => "quarter",
        _ => return None,
    })
}
/// A rating: "3", "★★★".
pub(super) fn stars(v: &str) -> Option<i32> {
    let n = if v.chars().all(|c| c == '★') { v.chars().count() as i32 } else { v.parse().ok()? };
    (0..=5).contains(&n).then_some(n)
}
