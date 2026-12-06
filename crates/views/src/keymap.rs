//! The keys of the commands as a command (`prefs`, op=keymap_get/keymap_set/keymap_preset/keymap_import): the editor of shortcuts and programs change them by
//! the same rules, here. One key is one command (G-14), what the system keeps for itself stays its own, and only what differs from the delivered keys
//! is kept (ui-keymap-editor).
use crate::keyboard::{key_text, reserved};
use crate::prefs::Prefs;
use crate::{keysets, registry};
use pn_base::*;
use pn_ui::prelude::*;
use pn_ui::widgets::latin_initials;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

type Keys = BTreeMap<String, Vec<String>>;

/// The keys of a command as they are.
fn now(k: &Keys, id: &str) -> Vec<String> {
    k.get(id).cloned().unwrap_or_else(|| keysets::delivered(id))
}
fn label(k: &str) -> String {
    Shortcut::parse(k).map_or_else(|| k.to_string(), |s| s.label_in(Lang::En))
}
fn known(id: &str) -> Result<&'static CmdDef> {
    let d = registry::CMDS.iter().find(|d| d.id == id);
    d.with_context(|| format!("there is no command '{id}' to give a key. Did you mean {}?", pn_commands::nearest(id, registry::CMDS.iter().map(|d| d.id)).join(", ")))
}
/// A command is found by its name in either language, its id, its keys as they are written and as they are shown.
pub fn found(d: &CmdDef, keys: &[Shortcut], q: &str) -> bool {
    let k = || keys.iter().map(|k| format!("{} {}", key_text(k), k.label())).collect::<Vec<_>>().join(" ").to_lowercase();
    q.is_empty() || k().contains(q) || [d.en, d.zh, d.id].iter().any(|x| x.to_lowercase().contains(q)) || latin_initials(d.zh).contains(q)
}
fn of_command(k: &Keys, d: &CmdDef) -> Value {
    let has = now(k, d.id);
    let mut o = json!({"id": d.id, "name": d.en, "name_zh": d.zh, "keys": has, "shown": has.iter().map(|k| label(k)).collect::<Vec<_>>()});
    if k.contains_key(d.id) {
        o["delivered"] = json!(keysets::delivered(d.id))
    }
    o
}
fn sets() -> Value {
    keysets::CHOICES.iter().map(|c| json!({"id": c.0, "name": c.1, "name_zh": c.2})).collect()
}
/// Keys that more than one command has (in settings that were written by hand: here nothing gives one to two).
fn conflicts(k: &Keys) -> Vec<Value> {
    let mut by: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for d in registry::CMDS {
        now(k, d.id).into_iter().for_each(|key| by.entry(key).or_default().push(d.id));
    }
    by.into_iter().filter(|x| x.1.len() > 1).map(|(key, c)| json!({"key": key, "shown": label(&key), "commands": c})).collect()
}
fn get(p: &Prefs, a: &Value) -> Result<Value> {
    let ids: Vec<&str> = a["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    for id in &ids {
        known(id)?;
    }
    let q = a["text"].as_str().unwrap_or("").to_lowercase();
    let list = registry::CMDS.iter().filter(|d| ids.is_empty() || ids.contains(&d.id)).filter(|d| {
        let keys: Vec<Shortcut> = now(&p.keys, d.id).iter().filter_map(|k| Shortcut::parse(k)).collect();
        found(d, &keys, &q)
    });
    Ok(json!({
        "preset": keysets::CHOICES[keysets::of(&p.keys)].0, "presets": sets(), "changed": p.keys.len(), "conflicts": conflicts(&p.keys),
        "commands": list.map(|d| of_command(&p.keys, d)).collect::<Vec<_>>(),
    }))
}
/// What a key is called by those who write it.
fn one(k: &str) -> Result<String> {
    let s = Shortcut::parse(k).with_context(|| format!("'{k}' is not a key: write it like cmd+shift+b, f5, space or comma"))?;
    ensure!(!reserved(&s), "{} belongs to the system. Nothing was changed", s.label_in(Lang::En));
    Ok(key_text(&s))
}
fn wanted(id: &str, v: &Value) -> Result<Vec<String>> {
    let list: Vec<&str> = match v {
        Value::Null => return Ok(keysets::delivered(id)),
        Value::String(s) => vec![s.as_str()],
        Value::Array(l) => l.iter().map(|x| x.as_str().with_context(|| format!("{id}: a key is a text"))).collect::<Result<_>>()?,
        _ => bail!("{id}: a key, a list of keys ([] is none), or null for what it comes with"),
    };
    let mut out: Vec<String> = vec![];
    for k in list {
        let k = one(k)?;
        if !out.contains(&k) {
            out.push(k)
        }
    }
    Ok(out)
}
fn twice(m: &Keys, whose: &str) -> Result<()> {
    if let Some((k, a, b)) = keysets::twice(m) {
        bail!("{whose}: {} stands for {a} and for {b}. Nothing was changed", label(k))
    }
    Ok(())
}
/// Keys for some commands. Whoever else has one of them loses it, when that is agreed (`take`), else nothing is changed.
fn set(p: &Prefs, a: &Value) -> Result<Keys> {
    let given = a["values"].as_object().filter(|v| !v.is_empty()).context("values is required, e.g. {\"cut.split\": \"cmd+k\"}")?;
    let mut m = Keys::new();
    for (id, v) in given {
        known(id)?;
        m.insert(id.clone(), wanted(id, v)?);
    }
    twice(&m, "values")?;
    let mut all = p.keys.clone();
    let mut said = vec![];
    for d in registry::CMDS.iter().filter(|d| !m.contains_key(d.id)) {
        let has = now(&p.keys, d.id);
        let left: Vec<String> = has.iter().filter(|k| !m.values().any(|g| g.contains(k))).cloned().collect();
        if left.len() != has.len() {
            said.extend(has.iter().filter(|k| !left.contains(k)).map(|k| format!("{} is used by {} ({})", label(k), d.en, d.id)));
            all.insert(d.id.into(), left);
        }
    }
    ensure!(said.is_empty() || a["take"] == true, "conflict: {}. take=true takes it over; nothing was changed", said.join(", "));
    all.extend(m);
    Ok(keysets::trimmed(all))
}
fn preset(a: &Value) -> Result<Keys> {
    let name = a["name"].as_str().unwrap_or("");
    let i = keysets::CHOICES.iter().position(|c| [c.0, c.1, c.2].iter().any(|x| x.eq_ignore_ascii_case(name)));
    let ids = || keysets::CHOICES.iter().map(|c| c.0).filter(|c| *c != "own").collect::<Vec<_>>().join(", ");
    match i {
        Some(i) if keysets::CHOICES[i].0 != "own" => Ok(keysets::keys(i)),
        Some(_) => bail!("'own' is what is made with keymap_set; sets of keys: {}", ids()),
        None => bail!("there is no set of keys '{name}'; sets of keys: {}", ids()),
    }
}
/// From a file: command id → keys.
fn import(a: &Value) -> Result<Keys> {
    let name = a["name"].as_str().unwrap_or("");
    let no = |why: String| anyhow!("{name} is not a list of shortcuts: {why}. Nothing was changed");
    let m = a["keys"].as_object().ok_or_else(|| no("it has no commands with their keys".into()))?;
    let mut out = Keys::new();
    for (id, v) in m {
        let keys = v.as_array().ok_or_else(|| no(format!("{id} has no list of keys")))?;
        known(id).map_err(|e| no(format!("{e:#}")))?;
        let mut l = vec![];
        for k in keys {
            let k = k.as_str().ok_or_else(|| no(format!("{id} has no list of keys")))?;
            // keys as they are written here, whatever the order of their signs in the file
            l.push(one(k).map_err(|e| no(format!("{e:#}")))?)
        }
        out.insert(id.clone(), l);
    }
    twice(&out, name)?;
    Ok(keysets::settled(&out).1)
}
/// Commands that open an input of this Mac.
pub const LISTEN: [&str; 4] = ["audio.record", "audio.recordCue", "capture.record", "capture.liveGrade"];
/// A call: the settings as they are afterwards, when it changes them, and the answer.
pub fn call(p: &Prefs, a: &Value) -> Result<(Option<Prefs>, Value)> {
    let keys = match a["op"].as_str().unwrap_or("") {
        "get" => return Ok((None, get(p, a)?)),
        "own" => return Ok((None, json!({"keys": p.keys}))),
        "set" => set(p, a)?,
        "preset" => preset(a)?,
        "import" => import(a)?,
        op => bail!("unknown op '{op}'"),
    };
    let (mut changed, mut lost) = (Map::new(), vec![]);
    let given: Vec<&String> = a["values"].as_object().or(a["keys"].as_object()).into_iter().flat_map(|m| m.keys()).collect();
    for d in registry::CMDS {
        let (from, to) = (now(&p.keys, d.id), now(&keys, d.id));
        if from != to {
            // what comes by a call, or in a file, puts no microphone under a key of the person (the delivered sets are nobody's doing)
            let new = to.iter().any(|k| !from.contains(k));
            // (nor what they have kept as a macro, which may do the same)
            let runs = crate::macros::SLOTS.contains(&d.id);
            ensure!(a["hand"] != false || a["op"] == "preset" || !new || !(runs || LISTEN.contains(&d.id)), "{} {}: only the person at this Mac gives it a key, in Shortcuts. Nothing was changed", d.id, if runs { "runs a macro" } else { "records" });
            changed.insert(d.id.into(), json!({"from": from, "to": to}));
            // another command has it now
            for k in from.iter().filter(|k| !to.contains(k) && !given.iter().any(|g| *g == d.id)) {
                if let Some(by) = registry::CMDS.iter().find(|o| now(&keys, o.id).contains(k)) {
                    lost.push(json!({"command": d.id, "name": d.en, "name_zh": d.zh, "key": k, "shown": label(k), "to": by.id}))
                }
            }
        }
    }
    let mut o = json!({"preset": keysets::CHOICES[keysets::of(&keys)].0, "changed": changed, "lost": lost});
    if let Some(n) = a["name"].as_str() {
        o["name"] = json!(n)
    }
    Ok((Some(Prefs { keys, ..p.clone() }), o))
}
