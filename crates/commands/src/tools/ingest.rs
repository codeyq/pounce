//! Presets of an ingest: copy, verify, rename, bin, metadata, colour and proxies in one (media-ingest).
use super::*;
use pn_engine::ingest as copy;
use pn_engine::ingest_presets as kept;
use pn_engine::query::{Around, Query};
use serde_json::Map;

/// Of a media item: what is set, and how it reaches the screen.
struct Rule {
    text: String,
    query: Query,
    values: Map<String, Value>,
    transform: Option<Args>,
}
fn object(v: &Value, what: &str) -> Result<Map<String, Value>> {
    match v {
        Value::Null => Ok(Map::new()),
        Value::Object(m) => Ok(m.clone()),
        _ => bail!("{what} is an object, {{\"name\": value}}"),
    }
}
fn rule(v: &Value, what: &str) -> Result<Rule> {
    let text = v["text"].as_str().unwrap_or("").to_string();
    let query = Query::parse(&text);
    ensure!(query.unfinished().is_empty(), "{what}: '{text}' is not finished: {} needs what it is compared with", query.unfinished().join(", "));
    let t = object(&v["transform"], &format!("{what}.transform"))?;
    if let Some(k) = t.keys().find(|k| !["mode", "lut", "lut_input", "lut_output", "lut_mix", "look", "look_mix"].contains(&k.as_str())) {
        bail!("{what}.transform does not take '{k}'; it takes mode, lut, lut_input, lut_output, lut_mix, look, look_mix")
    }
    Ok(Rule { text, query, values: object(&v["values"], &format!("{what}.values"))?, transform: if t.is_empty() { None } else { Some(Args::new(json!(t))?) } })
}
/// The rules in their order: what is for all of it, then what is for those that a search finds.
fn rules(v: &Map<String, Value>) -> Result<Vec<Rule>> {
    let of = |k: &str| v.get(k).cloned().unwrap_or(Value::Null);
    let mut out = vec![rule(&json!({"values": of("values"), "transform": of("transform")}), "values")?];
    for (n, r) in of("rules").as_array().into_iter().flatten().enumerate() {
        let what = format!("rules[{n}]");
        if let Some(k) = r.as_object().with_context(|| format!("{what} is {{text, values?, transform?}}"))?.keys().find(|k| !["text", "values", "transform"].contains(&k.as_str())) {
            bail!("{what} does not take '{k}'; it takes text, values, transform")
        }
        ensure!(r["text"].as_str().is_some_and(|t| !t.trim().is_empty()), "{what} needs text: the search of the pool that finds what it is for (\"cam:zf\")");
        out.push(rule(r, &what)?)
    }
    Ok(out)
}
impl Rule {
    /// What of it does not go with a recording is named, the rest is done.
    fn on(&self, m: &mut MediaItem, left: &mut Vec<String>) -> Result<()> {
        for (k, x) in &self.values {
            let said = pn_model::acting_as("agent", || crate::applies::check_media(m, k));
            match said {
                Ok(()) => super::media::set_one(m, k, x)?,
                Err(e) => left.push(format!("{}: {k}: {e:#}", m.name)),
            }
        }
        if let Some(t) = &self.transform {
            match pn_model::acting_as("agent", || crate::applies::check_media(m, "mode")) {
                Ok(()) => m.pipeline = color::pipeline_from(t, m.pipeline.clone())?,
                Err(_) => left.push(format!("{}: it has no picture for the transform", m.name)),
            }
        }
        Ok(())
    }
}
/// A preset is looked at when it is kept, not when a card is full.
fn check(v: &Map<String, Value>) -> Result<()> {
    if let Some(k) = v.keys().find(|k| !kept::KEYS.contains(&k.as_str())) {
        bail!("a preset of an ingest has no '{k}'; it has {}", kept::KEYS.join(", "))
    }
    let text = |k: &str| -> Result<String> { v.get(k).filter(|x| !x.is_null()).map_or(Ok(String::new()), |x| Ok(x.as_str().with_context(|| format!("{k} is a text"))?.to_string())) };
    let to = text("to")?;
    ensure!(to.is_empty() || to.starts_with(['/', '~']), "to: '{to}' is no folder; write the whole path, /Volumes/...");
    if let Some(x) = v.get("also") {
        let l = x.as_array().context("also is a list of folders")?;
        ensure!(l.iter().all(|x| x.as_str().is_some_and(|x| x.starts_with(['/', '~']))), "also is a list of folders, each with its whole path");
    }
    for k in ["name", "rename", "bin"] {
        kept::check(k, &text(k)?)?
    }
    ensure!(!text("name")?.contains('/') && !text("rename")?.contains('/'), "name and rename are names, not paths: there is no / in them");
    let verify = text("verify")?;
    ensure!(verify.is_empty() || pn_engine::hash::Verify::parse(&verify).is_some(), "verify is xxh64, md5 or off, not '{verify}'");
    let proxy = object(v.get("proxy").unwrap_or(&Value::Null), "proxy")?;
    if let Some(k) = proxy.keys().find(|k| !["codec", "height", "only_hard"].contains(&k.as_str())) {
        bail!("proxy does not take '{k}'; it takes codec, height, only_hard")
    }
    if v.contains_key("proxy") {
        let mut a = proxy.clone();
        a.insert("op".into(), json!("generate"));
        crate::validate(crate::find("media_proxy").context("media_proxy")?, Value::Object(a), "agent").context("proxy")?;
    }
    // on a recording that has everything
    let mut m = MediaItem { name: "x".into(), ..Default::default() };
    m.info.video.push(VideoStream { width: 64, height: 64, rate: FrameRate::new(25, 1), frames: 25, ..Default::default() });
    m.info.audio.push(AudioStream { channels: 2, sample_rate: 48_000, ..Default::default() });
    m.info.duration = Time::SECOND;
    for r in rules(v)? {
        let mut left = vec![];
        r.on(&mut m, &mut left)?;
        ensure!(left.is_empty(), "{}", left.join("; "))
    }
    Ok(())
}
pub(super) fn cards(app: &App) -> Vec<pn_engine::files::Volume> {
    app.engine.files.disks().volumes().into_iter().filter(|v| v.card.is_some()).collect()
}
pub(super) fn presets(app: &App, a: &Args) -> Result<Value> {
    Ok(match a.op() {
        "ingest_presets" => {
            let (all, broken) = kept::all();
            json!({
                "presets": all.iter().map(|p| json!({"name": p.name, "values": p.values})).collect::<Vec<_>>(),
                "broken": broken.iter().map(|b| json!({"file": b.0, "error": b.1})).collect::<Vec<_>>(),
                "folder": kept::folder(), "words": kept::WORDS,
                "cards": cards(app).iter().map(|v| json!({"path": v.path, "name": v.name, "system": v.card.as_ref().map(|c| c.system)})).collect::<Vec<_>>(),
            })
        }
        "ingest_save" => {
            let values = object(a.get("values").unwrap_or(&Value::Null), "values")?;
            check(&values)?;
            let p = kept::Preset { name: a.need("name")?.trim().into(), values };
            kept::save(&p, a.bool("overwrite") == Some(true))?;
            crate::makers::library_kept("Ingest Presets", &crate::makers::entry(&p.values), &[]);
            json!({"name": p.name, "values": p.values})
        }
        "ingest_remove" => {
            kept::remove(a.need("name")?)?;
            json!({"removed": a.need("name")?, "back": {"op": "ingest_restore", "name": a.need("name")?}})
        }
        _ => {
            let p = kept::restore(a.need("name")?)?;
            json!({"name": p.name, "values": p.values})
        }
    })
}
/// A bin by its names, "Rushes/2026", made where it is not there.
fn bin(p: &mut Project, path: &str) -> Id {
    let mut at = 0;
    for n in path.split('/').map(str::trim).filter(|n| !n.is_empty()) {
        let there = p.bins.iter().find(|b| b.parent == at && b.query.is_empty() && !b.trash && sys::same_name(&b.name, n)).map(|b| b.id);
        at = there.unwrap_or_else(|| {
            let id = p.new_id();
            p.bins.push(Bin { id, name: n.into(), parent: at, ..Default::default() });
            id
        })
    }
    at
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let preset = kept::get(a.need("preset")?)?;
    check(&preset.values)?;
    let of = |k: &str| a.get(k).filter(|v| !v.is_null()).or(preset.values.get(k)).cloned();
    let text = |k: &str| of(k).and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    let to = text("to");
    ensure!(!to.is_empty(), "'to' is required: the preset '{}' does not say where copies go", preset.name);
    let mut paths = a.strings("paths");
    if paths.is_empty() {
        paths = cards(app).into_iter().map(|v| v.path).collect();
        ensure!(!paths.is_empty(), "no camera card is connected; paths says what is copied");
    }
    let card = {
        let p = abs_path(&paths[0]);
        let v = app.engine.files.disks().volumes();
        let name = v.iter().find(|v| v.path != "/" && p.starts_with(&v.path)).map(|v| v.name.clone());
        let dir = if p.is_dir() { Some(&*p) } else { p.parent() };
        name.or_else(|| dir.and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned())).unwrap_or_default()
    };
    let look = copy::plan(&paths, &abs_path(&to), "")?;
    let name = match text("name") {
        n if n.is_empty() => String::new(),
        n => kept::subfolder(&n, &look, &card)?,
    };
    let place = kept::by_first("bin", &text("bin"), &look, &card)?;
    let rules = rules(&preset.values)?;
    let mut inner = json!({"paths": paths, "to": to, "import": true});
    for (k, v) in [("also", of("also")), ("verify", of("verify")), ("report", a.get("report").cloned()), ("overwrite", a.get("overwrite").cloned()), ("dry_run", a.get("dry_run").cloned()), ("label", a.get("label").cloned()), ("name", (!name.is_empty()).then(|| json!(name)))] {
        if let Some(v) = v {
            inner[k] = v
        }
    }
    // what a preset names is named by whoever runs it
    let copying = crate::find("media_ingest").context("media_ingest")?;
    let args = Args::new(inner)?;
    crate::scopes::admit(app, copying, &args, c.actor)?;
    crate::files::admit(app, copying, &args)?;
    let set = crate::find("media_set").context("media_set")?;
    for r in &rules {
        let named = Args::new(json!({"op": "transform", "ids": [], "values": r.values, "transform": r.transform.as_ref().map(|t| t.raw().clone())}))?;
        crate::scopes::admit(app, set, &named, c.actor)?
    }
    let left = std::sync::Mutex::new(vec![]);
    // (how its recordings look is of whoever made the preset, and of whoever brings them in with it)
    crate::makers::library_used("Ingest Presets", &crate::makers::entry(&preset.values));
    let then = |p: &mut Project, ids: &[Id]| -> Result<()> {
        let home = bin(p, &place);
        let names: std::collections::HashMap<Id, String> = p.bins.iter().map(|b| (b.id, b.name.clone())).collect();
        let mut out = vec![];
        for id in ids {
            let m = p.media_mut(*id)?;
            if home != 0 {
                m.bin = home
            }
            let was = m.clone();
            for r in &rules {
                let around = Around { bin: names.get(&m.bin).map_or("", String::as_str), offline: m.offline, ..Default::default() };
                if r.text.is_empty() || r.query.matches(m, &around) {
                    r.on(m, &mut out)?
                }
            }
            pn_model::by_ai::came_in(&was, m);
        }
        color::settle(p);
        *left.lock().unwrap_or_else(|e| e.into_inner()) = out;
        Ok(())
    };
    let rename = text("rename");
    let mut o = super::media::ingest_as(app, c, &args, &super::media::How { rename: &rename, card: &card, then: Some(&then) })?;
    o.json["preset"] = json!(preset.name);
    if !place.is_empty() {
        o.json["bin"] = json!(place);
    }
    let left = left.into_inner().unwrap_or_else(|e| e.into_inner());
    if !left.is_empty() {
        o.json["not_set"] = json!(left);
    }
    let proxy = preset.values.get("proxy").filter(|v| !v.is_null());
    let ids: Vec<Value> = o.json["imported"].as_array().into_iter().flatten().map(|m| m["id"].clone()).collect();
    if let Some(v) = proxy.filter(|_| args.bool("dry_run") != Some(true) && !DRY.get()) {
        let p = app.project();
        let moving: Vec<Value> = ids.into_iter().filter(|v| id_of(v).and_then(|i| p.media.get(&i)).is_some_and(|m| m.info.has_video() && !m.info.is_still() && m.proxy().is_empty())).collect();
        if !moving.is_empty() {
            let mut g = object(v, "proxy")?;
            g.insert("op".into(), json!("generate"));
            g.insert("ids".into(), json!(moving));
            // the copies are there and in the project, whatever becomes of proxies
            o.json["proxies"] = match app.call(c, "media_proxy", Value::Object(g)) {
                Ok(x) => x.json["jobs"].clone(),
                Err(e) => json!({"error": format!("{e:#}")}),
            };
        }
    }
    Ok(o)
}
