//! The settings of the application as a command. The table of settings and their file belong to the interface (`PrefsHost`).
use super::*;
use serde_json::Map;

/// Who keeps the settings of the application on this Mac.
pub trait PrefsHost: Send + Sync {
    /// Every setting: id, name, name_zh, group, value, default, unit, choices or range, consent.
    fn list(&self) -> Result<Vec<Value>>;
    /// All of them or none; effective at once and kept.
    fn set(&self, values: &Map<String, Value>) -> Result<()>;
    /// The keys of the commands of the interface (`keymap_…`): `op` with its arguments, all of it or none; effective at once and kept.
    fn keymap(&self, _: &Value) -> Result<Value> {
        bail!("the keys of the commands are not available here: this process runs without the application")
    }
    /// Only the person at this Mac decides about it: what agents may do, what is reachable from the network, where files are kept.
    fn needs_consent(&self, id: &str) -> bool;
}
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "prefs", title: "Settings", zh: "设置", core: false, ro: false, destr: false, idem: true, ops: &["get", "set", "reset", "presets", "preset_save", "preset_load", "preset_remove", "export", "import", "keymap_get", "keymap_set", "keymap_preset", "keymap_export", "keymap_import"],
            desc: "Settings of the application on this Mac, the same for every project (project defaults: project_settings). op=get(keys?, text?) value, default, choices or range of each (keys: [\"network\"]: what Pounce connects to by itself, which is nothing, and the hosts that its buttons open in the browser) ; set(values: {language: \"zh\", cache_gb: 50}) takes effect at once and is kept, all of them or none ; reset(keys) back to their defaults, keys: [\"all\"] every one that is not marked consent. Sound: audio_device (get lists the outputs with their channels and latency), audio_outputs (the channels left and right go to: \"3-4\"; of other devices {name: \"3-4\"}; \"\": as the device has it), audio_buffer (frames, or auto), audio_input (for recordings that name none): what plays goes on. monitor_levels (of the picture on another display: auto, full, video; of one {name: \"video\"}). Presets: presets lists them with what differs now; preset_save(name, values?, overwrite?) keeps the settings as they are (or these values) under a name; preset_load(name); preset_remove(name). export(path .pouncesettings, name?) writes the settings as they are, or a preset, into a file; import(path, keep?) sets what is in such a file (keep=true: it becomes a preset as well); a file with an unknown setting or a value that does not fit is refused whole. Keys of the commands of the interface: keymap_get(keys: command ids, text) the set in use, every command with its keys as they are written and shown, and keys that two commands have ; keymap_set(values: {\"cut.split\": \"cmd+k\" or [\"cmd+k\", \"f5\"], [] none, null as it comes}, take?) gives keys, all of them or none: one that another command has is refused with its name, take=true takes it over and the answer says who lost what ; keymap_preset(name: premiere, finalcut, resolve, or pounce as they come) ; keymap_export(path .json, overwrite?) and keymap_import(path) what differs from the delivered keys, as the editor of shortcuts saves and loads it. Settings marked consent (agent access and rights, HTTP, port, cache location, autosave) belong to the person: a change by an agent waits for their answer in the window, and without a window it is refused; presets and files leave them out. Not part of the history: undo does not bring the old value back.",
            schema: || obj(json!({"keys": strs("Setting ids; keymap_get: command ids."), "text": st("Filter by id, name or group."), "values": free("{setting id: value}; keymap_set: {command id: keys}"), "take": boolean("keymap_set: take keys over from the commands that have them."), "name": st("Name of a preset, or of a set of keys."), "path": st("File (.pouncesettings)."), "keep": boolean("import: keep it as a preset as well."), "overwrite": boolean("Replace an existing preset or file.")})), run }.into(),
    ]
}
/// A change as the person is asked about it.
pub fn change(id: &str, v: &Value) -> String {
    format!("{id} = {}", v.as_str().map_or(v.to_string(), str::to_string))
}
/// Only with the person's answer to exactly these changes does an agent get through, by whatever way the call came here.
pub(crate) fn need_consent<'a>(app: &App, c: &Ctx, changes: impl Iterator<Item = (&'a String, &'a Value)>) -> Result<()> {
    let changes: Vec<_> = changes.collect();
    crate::doors::only_the_person(app, c, changes.iter().copied())?;
    // what was set up earlier switches off, and gives nobody a right
    if let (Some(way), Some(h)) = (app.activity.way(), app.prefs.read().clone()) {
        let theirs: Vec<&str> = changes.iter().map(|x| x.0.strip_prefix("app.").unwrap_or(x.0)).filter(|k| h.needs_consent(k) && crate::doors::Door::of(k).is_none()).collect();
        ensure!(theirs.is_empty(), "{} {} for the person at this Mac to change, with their own hand (Settings): a {way} cannot. Nothing was changed", theirs.join(", "), if theirs.len() == 1 { "is" } else { "are" });
    }
    let Some(h) = app.prefs.read().clone() else { return Ok(()) };
    // a program of the command line is nobody's word: who may come in, and what agents may do, is said by a person at the terminal
    if c.actor == "cli" {
        let now = h.list()?;
        for (k, v) in &changes {
            let id = k.strip_prefix("app.").unwrap_or(k);
            let Some(what) = crate::doors::lets_in(k, v).filter(|_| !now.iter().any(|x| x["id"] == id && x["value"] == **v)) else { continue };
            ensure!(crate::doors::typed(app, c, &app.may_open, &what), "{id} says who may come in or what agents may do, and only the person at this Mac changes it: in the window, or pounce call at a terminal (without one: --allow connections). Nothing was changed");
        }
    }
    let Some(client) = c.actor.strip_prefix("agent:") else { return Ok(()) };
    let theirs: Vec<(&str, &Value)> = changes.into_iter().map(|(k, v)| (k.strip_prefix("app.").unwrap_or(k), v)).filter(|(k, _)| h.needs_consent(k)).collect();
    let names = || theirs.iter().map(|x| x.0).collect::<Vec<_>>().join(", ");
    ensure!(
        theirs.is_empty() || app.activity.gated(),
        "{} {} for the person at this Mac to change (Settings in the window); an agent cannot do it without a window that asks them. Nothing was changed",
        names(),
        if theirs.len() == 1 { "is" } else { "are" }
    );
    // every one of them is looked up, so that a grant is used up even when another one is missing
    let asked: Vec<bool> = theirs.iter().map(|(k, v)| app.activity.granted(client, &change(k, v))).collect();
    ensure!(asked.iter().all(|x| *x), "the person at this Mac was not asked about {}: call prefs (op=set) by itself. Nothing was changed", names());
    Ok(())
}
fn host(app: &App) -> Result<std::sync::Arc<dyn PrefsHost>> {
    app.prefs.read().clone().context("settings are not available here: this process runs without the application")
}
/// Who can come to Pounce.
fn listens(app: &App) -> String {
    use crate::doors::Door;
    let on = |d| app.doors.open(d);
    let here = "for agents on this Mac, when the person allows it";
    let mut l = vec![];
    if on(Door::Remote) {
        l.push("on the network, for devices that the person has paired (remote agents)")
    }
    if on(Door::Osc) && app.control.on_network() {
        l.push("on the network, for OSC of the devices that the person has named")
    } else if on(Door::Osc) {
        l.push("for OSC of programs on this Mac")
    }
    if on(Door::Streams) && app.engine.live.on() {
        l.push("on the network, for people who are shown the viewer")
    }
    if l.is_empty() { format!("only {here}") } else { format!("{here}; {}", l.join("; ")) }
}
/// What the network sees of Pounce. It is the same with and without a window.
fn network(app: &App) -> Value {
    // what the person has set up, and nothing else
    let hosts: std::collections::BTreeSet<String> = if app.doors.open(crate::doors::Door::Hooks) { crate::hooks::all().unwrap_or_default().iter().filter(|h| h.kind == "webhook").filter_map(|h| crate::hooks::host(&h.url).ok()).filter(|h| !h.1).map(|h| h.0).collect() } else { Default::default() };
    // (a provider is a program of its own: where it goes is what its writer says)
    let there = !crate::doors::held(crate::doors::Door::Providers);
    let others: Vec<Value> = if !there { vec![] } else { crate::providers::list().unwrap_or_default().iter().filter(|k| k.allowed).filter_map(|k| k.provider.as_ref().ok()).map(|p| json!({"provider": p.manifest.id, "says_it_sends_to": plain::name(&p.manifest.to, 100)})).collect() };
    let mut o = json!({"connects_to": hosts, "open": app.doors.now().iter().map(|d| json!({"setting": d.0.id(), "now": d.1})).collect::<Vec<_>>(), "listens": listens(app), "opens_in_browser_when_a_button_is_pressed": pn_engine::looks::hosts()});
    if there {
        o["programs_of_others_that_may"] = json!(others)
    }
    o
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let of_network = a.op() == "get" && a.strings("keys").iter().any(|k| k == "network");
    if of_network && a.strings("keys").len() == 1 {
        return Ok(json!({"settings": [], "network": network(app)}).into());
    }
    let h = host(app)?;
    if a.op().starts_with("keymap_") {
        return keymap(app, c, &*h, a);
    }
    let mut all = h.list()?;
    // (what is for something that this version does not have is kept as it is, and not told of)
    all.retain(|v| !v["id"].as_str().is_some_and(crate::doors::held_setting));
    let id = |v: &Value| v["id"].as_str().unwrap_or("").to_string();
    let known = |k: &str| -> Result<&Value> {
        let k = k.strip_prefix("app.").unwrap_or(k);
        all.iter().find(|v| v["id"] == k).with_context(|| {
            format!("no setting '{k}'. Did you mean {}? Settings: {}", nearest(k, all.iter().filter_map(|v| v["id"].as_str())).join(", "), all.iter().map(&id).collect::<Vec<_>>().join(", "))
        })
    };
    let mut keys = a.strings("keys");
    if of_network {
        keys.retain(|k| k != "network")
    }
    if a.op() == "get" {
        for k in &keys {
            known(k)?;
        }
        let t = a.str("text").unwrap_or("").to_lowercase();
        let has = |v: &Value, k: &str| v[k].as_str().is_some_and(|s| s.to_lowercase().contains(&t));
        let v: Vec<&Value> = all
            .iter()
            .filter(|v| keys.is_empty() || keys.iter().any(|k| v["id"] == k.strip_prefix("app.").unwrap_or(k)))
            .filter(|v| t.is_empty() || has(v, "id") || has(v, "name") || has(v, "name_zh") || has(v, "group"))
            .collect();
        let mut o = json!({"settings": v});
        if of_network {
            o["network"] = network(app)
        }
        return Ok(o.into());
    }
    let mut values = Map::new();
    let mut skipped = Map::new();
    let mut extra = json!({});
    match a.op() {
        "presets" => return Ok(settings_files::shown(&all).into()),
        "preset_save" => {
            let name = a.need("name")?;
            let mut v = settings_files::portable(&all);
            if let Some(given) = a.get("values").and_then(|v| v.as_object()) {
                // checked like a file that comes from elsewhere
                v = settings_files::parse(&settings_files::bytes(name, given), &all).map_err(|e| anyhow!("{e:#}; nothing was kept"))?.1;
            }
            let file = settings_files::keep(name, &v, a.bool("overwrite") == Some(true), &all)?;
            return Ok(json!({"kept": name.trim(), "file": file, "settings": v.len()}).into());
        }
        "preset_remove" => {
            let p = settings_files::find(a.need("name")?, &all)?;
            std::fs::remove_file(&p.path)?;
            let mut o = json!({"removed": p.name});
            if let Ok(v) = p.values {
                o["back"] = json!({"op": "preset_save", "name": p.name, "values": v})
            }
            return Ok(o.into());
        }
        "export" => {
            let path = abs_path(a.need("path")?);
            let (name, v) = match a.str("name") {
                Some(n) => {
                    let p = settings_files::find(n, &all)?;
                    (p.name, p.values.map_err(|e| anyhow!("the preset '{n}' cannot be read: {e}"))?)
                }
                None => (file_stem(&path.to_string_lossy()).to_string(), settings_files::portable(&all)),
            };
            crate::files::put(app, a, &path, &settings_files::bytes(&name, &v))?;
            return Ok(json!({"exported": path, "settings": v.len()}).into());
        }
        op @ ("preset_load" | "import") => {
            let (name, v) = if op == "import" {
                settings_files::read(&abs_path(a.need("path")?), &all)?
            } else {
                let p = settings_files::find(a.need("name")?, &all)?;
                let v = p.values.map_err(|e| anyhow!("the preset '{}' cannot be read: {e}; nothing was changed", p.name))?;
                (p.name, v)
            };
            extra["name"] = json!(name);
            (values, skipped) = settings_files::split(v, &all);
        }
        "reset" => {
            ensure!(!keys.is_empty(), "'keys' is required: which settings ([\"all\"] = every one that is not marked consent)");
            if keys == ["all"] {
                keys = all.iter().filter(|d| d["consent"] != true).map(&id).collect()
            }
            for k in &keys {
                let d = known(k)?;
                values.insert(id(d), d["default"].clone());
            }
        }
        _ => {
            let v = a.get("values").and_then(|v| v.as_object()).filter(|v| !v.is_empty()).context("values is required, e.g. {\"language\": \"zh\"}")?;
            for (k, x) in v {
                values.insert(id(known(k)?), x.clone());
            }
        }
    }
    need_consent(app, c, values.iter())?;
    if !values.is_empty() {
        h.set(&values)?
    }
    if a.op() == "import" && a.bool("keep") == Some(true) {
        settings_files::keep(extra["name"].as_str().unwrap_or("settings"), &values, a.bool("overwrite") == Some(true), &all)?;
    }
    let now = h.list()?;
    let value = |l: &[Value], k: &str| l.iter().find(|v| v["id"] == k).map(|v| v["value"].clone()).unwrap_or_default();
    let changed: Map<String, Value> = values
        .keys()
        .filter(|k| value(&all, k) != value(&now, k))
        .map(|k| (k.clone(), json!({"from": value(&all, k), "to": value(&now, k)})))
        .collect();
    extra["changed"] = json!(changed);
    if !skipped.is_empty() {
        extra["skipped"] = json!(skipped)
    }
    Ok(extra.into())
}
/// The keys of the commands. The window knows them; files are read and written here.
fn keymap(app: &App, c: &Ctx, h: &dyn PrefsHost, a: &Args) -> Result<Out> {
    // (a key that the person presses is their hand: what opens the microphone by it, they put there themselves)
    let hand = crate::doors::person(app, c);
    let given = |op: &str, keys: &[&str]| {
        let mut o = json!({"op": op, "hand": hand});
        for k in keys {
            if let Some(v) = a.get(k) {
                o[*k] = v.clone()
            }
        }
        o
    };
    Ok(match a.op() {
        "keymap_get" => {
            let mut o = given("get", &["text"]);
            o["ids"] = json!(a.strings("keys"));
            h.keymap(&o)?
        }
        "keymap_set" => h.keymap(&given("set", &["values", "take"]))?,
        "keymap_preset" => {
            a.need("name")?;
            h.keymap(&given("preset", &["name"]))?
        }
        "keymap_export" => {
            let path = abs_path(a.need("path")?);
            let keys = h.keymap(&json!({"op": "own"}))?["keys"].clone();
            crate::files::put(app, a, &path, &serde_json::to_vec_pretty(&keys)?)?;
            json!({"exported": path, "commands": keys.as_object().map_or(0, Map::len)})
        }
        _ => {
            let path = abs_path(a.need("path")?);
            let name = file_name(&path.to_string_lossy()).to_string();
            let d = pn_base::bounded::read(&path, pn_base::bounded::DOCUMENT).map_err(|e| anyhow!("{}: {}", path.display(), pn_engine::walk::why(&e)))?;
            let keys: Value = serde_json::from_slice(&d).map_err(|e| anyhow!("{name} is not a list of shortcuts: {e}. Nothing was changed"))?;
            h.keymap(&json!({"op": "import", "name": name, "keys": keys, "hand": hand}))?
        }
    }
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    /// Two settings: one of the interface, one of the person.
    #[derive(Default)]
    struct Kept(Mutex<Map<String, Value>>);
    impl PrefsHost for Kept {
        fn list(&self) -> Result<Vec<Value>> {
            let m = self.0.lock();
            let get = |k: &str, d: Value| m.get(k).cloned().unwrap_or(d);
            Ok(vec![
                json!({"id": "language", "name": "Language", "name_zh": "语言", "value": get("language", json!("system")), "default": "system", "consent": false}),
                json!({"id": "agent_rights", "name": "Rights", "name_zh": "权限", "value": get("agent_rights", json!("ask")), "default": "ask", "consent": true}),
            ])
        }
        fn set(&self, v: &Map<String, Value>) -> Result<()> {
            ensure!(!v.values().any(|x| x == "bad"), "bad");
            self.0.lock().extend(v.clone());
            Ok(())
        }
        fn needs_consent(&self, id: &str) -> bool {
            id == "agent_rights"
        }
    }
    fn app() -> Arc<App> {
        let a = App::new(Engine::new());
        *a.prefs.write() = Some(Arc::new(Kept::default()));
        // (the person at the terminal has said so: no agent has it from that)
        a.allow("connections").unwrap();
        a
    }
    fn as_(a: &App, who: &'static str, v: Value) -> Result<Value> {
        a.call(&Ctx { actor: who, ..Ctx::none() }, "prefs", v).map(|o| o.json)
    }
    #[test]
    fn settings_are_read_set_and_reset() {
        let a = app();
        let v = as_(&a, "agent:t", json!({"op": "get"})).unwrap();
        assert_eq!(v["settings"].as_array().unwrap().len(), 2);
        assert_eq!(as_(&a, "agent:t", json!({"op": "get", "text": "语言"})).unwrap()["settings"].as_array().unwrap().len(), 1);
        let v = as_(&a, "agent:t", json!({"op": "set", "values": {"app.language": "zh"}})).unwrap();
        assert_eq!(v["changed"]["language"], json!({"from": "system", "to": "zh"}));
        // the same again changes nothing
        assert_eq!(as_(&a, "agent:t", json!({"op": "set", "values": {"language": "zh"}})).unwrap()["changed"], json!({}));
        assert_eq!(as_(&a, "agent:t", json!({"op": "reset", "keys": ["language"]})).unwrap()["changed"]["language"]["to"], "system");
        let e = as_(&a, "agent:t", json!({"op": "set", "values": {"langage": "zh"}})).unwrap_err().to_string();
        assert!(e.contains("language"), "{e}");
        assert!(as_(&a, "agent:t", json!({"op": "set", "values": {}})).is_err() && as_(&a, "agent:t", json!({"op": "reset"})).is_err());
        // nothing is kept of what cannot be set whole; a rehearsal says that nothing was done
        assert!(as_(&a, "cli", json!({"op": "set", "values": {"language": "bad", "agent_rights": "allow"}})).is_err());
        assert_eq!(as_(&a, "cli", json!({"op": "get", "keys": ["agent_rights"]})).unwrap()["settings"][0]["value"], "ask");
        let told = as_(&a, "cli", json!({"op": "set", "values": {"language": "en"}, "dry_run": true})).unwrap();
        let now = as_(&a, "cli", json!({"op": "get", "keys": ["language"]})).unwrap()["settings"][0]["value"].clone();
        assert!(told["done"] == false && now == "system", "{told} {now}");
    }
    #[test]
    fn presets_and_files() {
        let _home = pn_base::Home::new();
        let a = app();
        let set = |v: Value| as_(&a, "agent:t", json!({"op": "set", "values": v})).unwrap();
        let value = |k: &str| as_(&a, "cli", json!({"op": "get", "keys": [k]})).unwrap()["settings"][0]["value"].clone();
        as_(&a, "cli", json!({"op": "set", "values": {"agent_rights": "allow"}})).unwrap();
        set(json!({"language": "zh"}));
        // kept by name; what is the person's at this Mac is not in it
        let o = as_(&a, "agent:t", json!({"op": "preset_save", "name": "Cutting room"})).unwrap();
        assert_eq!((&o["kept"], &o["settings"]), (&json!("Cutting room"), &json!(1)));
        let text = std::fs::read_to_string(o["file"].as_str().unwrap()).unwrap();
        assert!(text.contains("language") && !text.contains("agent_rights"), "{text}");
        let e = as_(&a, "agent:t", json!({"op": "preset_save", "name": "cutting ROOM"})).unwrap_err().to_string();
        assert!(e.contains("overwrite"), "{e}");
        assert!(as_(&a, "agent:t", json!({"op": "preset_save", "name": "  "})).is_err());
        as_(&a, "agent:t", json!({"op": "preset_save", "name": "English", "values": {"language": "en"}})).unwrap();
        for bad in [json!({"langage": "en"}), json!({"agent_rights": "allow"})] {
            assert!(as_(&a, "agent:t", json!({"op": "preset_save", "name": "Bad", "values": bad})).is_err(), "{bad}");
        }
        // listed with what is different now
        let l = as_(&a, "agent:t", json!({"op": "presets"})).unwrap();
        let of = |l: &Value, n: &str| l["presets"].as_array().unwrap().iter().find(|p| p["name"] == n).unwrap_or_else(|| panic!("{n}: {l}")).clone();
        assert_eq!((of(&l, "Cutting room")["differs"].clone(), of(&l, "English")["differs"].clone()), (json!([]), json!(["language"])));
        // loaded
        let o = as_(&a, "agent:t", json!({"op": "preset_load", "name": "english"})).unwrap();
        assert_eq!((&o["name"], &o["changed"]["language"]), (&json!("English"), &json!({"from": "zh", "to": "en"})));
        assert_eq!((value("language"), value("agent_rights")), (json!("en"), json!("allow")));
        let e = as_(&a, "agent:t", json!({"op": "preset_load", "name": "Nope"})).unwrap_err().to_string();
        assert!(e.contains("Cutting room, English"), "{e}");
        // removed, and what brings it back
        let o = as_(&a, "agent:t", json!({"op": "preset_remove", "name": "English"})).unwrap();
        assert_eq!(as_(&a, "agent:t", json!({"op": "presets"})).unwrap()["presets"].as_array().unwrap().len(), 1);
        as_(&a, "agent:t", o["back"].clone()).unwrap();
        as_(&a, "agent:t", json!({"op": "preset_load", "name": "English"})).unwrap();
        // through a file: export, reset, import is what it was
        let dir = std::env::temp_dir().join(format!("pn-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("mine.pouncesettings");
        let before = as_(&a, "agent:t", json!({"op": "get"})).unwrap();
        as_(&a, "agent:t", json!({"op": "export", "path": f})).unwrap();
        assert!(as_(&a, "agent:t", json!({"op": "export", "path": f})).is_err(), "a file that is there is not replaced unasked");
        as_(&a, "agent:t", json!({"op": "reset", "keys": ["all"]})).unwrap();
        assert_eq!((value("language"), value("agent_rights")), (json!("system"), json!("allow")), "what is the person's stays");
        as_(&a, "agent:t", json!({"op": "import", "path": f})).unwrap();
        assert_eq!(as_(&a, "agent:t", json!({"op": "get"})).unwrap(), before);
        // a preset goes into a file as well, and a file becomes a preset
        let g = dir.join("cutting.pouncesettings");
        as_(&a, "agent:t", json!({"op": "export", "path": g, "name": "Cutting room"})).unwrap();
        as_(&a, "agent:t", json!({"op": "preset_remove", "name": "Cutting room"})).unwrap();
        assert_eq!(as_(&a, "agent:t", json!({"op": "import", "path": g, "keep": true})).unwrap()["changed"]["language"]["to"], "zh");
        assert_eq!(of(&as_(&a, "agent:t", json!({"op": "presets"})).unwrap(), "Cutting room")["differs"], json!([]));
        // refused whole: unknown settings, the person's, values that do not fit, what is no such file
        for (what, why) in [
            (json!({"pounce_settings": 1, "values": {"language": "en", "langage": "zh"}}), "did you mean language"),
            (json!({"pounce_settings": 1, "values": {"language": "en", "agent_rights": "refuse"}}), "decided on each Mac"),
            (json!({"pounce_settings": 1, "values": {"language": "bad"}}), "bad"),
            (json!({"values": {"language": "en"}}), "not a file of settings"),
            (json!({"pounce_settings": 1}), "no values"),
            (json!("x"), "not a file of settings"),
        ] {
            let bad = dir.join("bad.pouncesettings");
            std::fs::write(&bad, what.to_string()).unwrap();
            let e = format!("{:#}", as_(&a, "cli", json!({"op": "import", "path": bad})).unwrap_err());
            assert!(e.contains(why), "{what}: {e}");
            assert_eq!((value("language"), value("agent_rights")), (json!("zh"), json!("allow")), "{what}");
        }
        assert!(format!("{:#}", as_(&a, "cli", json!({"op": "import", "path": dir.join("none.pouncesettings")})).unwrap_err()).contains("none.pouncesettings"));
        // one that was damaged on disk is listed and loads nothing
        let p = std::path::PathBuf::from(of(&as_(&a, "cli", json!({"op": "presets"})).unwrap(), "English")["file"].as_str().unwrap());
        std::fs::write(&p, "{").unwrap();
        assert!(of(&as_(&a, "cli", json!({"op": "presets"})).unwrap(), "English")["unreadable"].is_string());
        assert!(as_(&a, "cli", json!({"op": "preset_load", "name": "English"})).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
    /// The hosts are there without a window too, and are those of the list that the buttons open their pages from.
    #[test]
    fn what_the_network_sees_is_said() {
        let bare = App::new(pn_engine::Engine::new());
        let v = bare.call(&Ctx::none(), "prefs", json!({"op": "get", "keys": ["network"]})).unwrap().json;
        assert_eq!(v["network"]["connects_to"], json!([]));
        let mine: Vec<&str> = v["network"]["opens_in_browser_when_a_button_is_pressed"].as_array().unwrap().iter().map(|h| h["host"].as_str().unwrap()).collect();
        assert_eq!(mine, pn_engine::looks::hosts().iter().map(|h| h.host).collect::<Vec<_>>());
        assert!(mine.len() >= 4);
        // with a setting as well
        let a = app();
        let v = as_(&a, "person", json!({"op": "get", "keys": ["network", "language"]})).unwrap();
        assert!(v["settings"].as_array().unwrap().len() == 1 && v["network"].is_object(), "{v}");
        assert!(as_(&a, "person", json!({"op": "get"})).unwrap().get("network").is_none());
        assert!(as_(&a, "person", json!({"op": "reset", "keys": ["network"]})).is_err(), "nothing to change");
    }
    #[test]
    fn an_agent_cannot_give_itself_rights() {
        let a = app();
        for v in [json!({"op": "set", "values": {"agent_rights": "allow"}}), json!({"op": "set", "values": {"language": "zh", "app.agent_rights": "allow"}})] {
            let e = as_(&a, "agent:t", v.clone()).unwrap_err().to_string();
            assert!(e.contains("agent_rights is for the person"), "{e}");
            // wrapped
            let wrapped = a.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "command_run", json!({"id": "prefs", "args": v}));
            assert!(wrapped.is_err());
            assert!(a.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "batch", json!({"ops": [{"tool": "prefs", "args": v}]})).is_err());
        }
        assert_eq!(as_(&a, "agent:t", json!({"op": "get"})).unwrap()["settings"][0]["value"], "system");
        // with somebody to ask: not without having asked about exactly this, however deep it is wrapped
        struct Open;
        impl activity::Gate for Open {
            fn admit(&self, _: &activity::Op, _: &Value, _: &(dyn Fn() -> bool + Sync)) -> Result<()> {
                Ok(())
            }
        }
        a.activity.set_gate(Some(Arc::new(Open)));
        let set = json!({"op": "set", "values": {"agent_rights": "allow"}});
        let wrap = |t: &str, x: Value| json!({"ops": [{"tool": t, "args": x}]});
        let run = |x: Value| json!({"id": "prefs", "args": x});
        for (tool, args) in [
            ("prefs", set.clone()),
            ("prefs", json!({"op": "set", "values": {"app.agent_rights": "allow", "language": "zh"}})),
            ("prefs", json!({"op": "reset", "keys": ["agent_rights"]})),
            ("command_run", run(set.clone())),
            ("batch", wrap("prefs", set.clone())),
            ("batch", wrap("command_run", run(set.clone()))),
            ("command_run", json!({"id": "batch", "args": wrap("prefs", set.clone())})),
            ("ui_control", json!({"op": "set_view", "values": {"app.agent_rights": "allow"}})),
            ("command_run", json!({"id": "ui_control", "args": {"op": "set_view", "values": {"app.agent_rights": "allow"}}})),
            ("batch", wrap("ui_control", json!({"op": "set_view", "values": {"app.agent_rights": "allow"}}))),
        ] {
            // a grant for another change, or for another agent, is none for this one
            a.activity.grant("t", "agent_rights = refuse");
            a.activity.grant("other", "agent_rights = allow");
            let r = a.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, args.clone());
            assert!(r.is_err(), "{tool} {args} got through");
            assert_eq!(as_(&a, "agent:t", json!({"op": "get", "keys": ["agent_rights"]})).unwrap()["settings"][0]["value"], "ask", "{tool} {args}");
        }
        // what was agreed to is done, once
        a.activity.grant("t", "agent_rights = allow");
        as_(&a, "agent:t", set.clone()).unwrap();
        as_(&a, "cli", json!({"op": "reset", "keys": ["agent_rights"]})).unwrap();
        assert!(as_(&a, "agent:t", set).is_err());
        // the person at the terminal can
        as_(&a, "cli", json!({"op": "set", "values": {"agent_rights": "refuse"}})).unwrap();
    }
}
