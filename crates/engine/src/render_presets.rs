//! Render presets of a person's own: one file each, beside the other things of the library, shared by the application, the CLI and agents. What a
//! newer version wrote into such a file is kept when this one changes it. Files that cannot be read are listed with the reason.
use parking_lot::Mutex;
use pn_base::*;
use pn_model::*;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// Ids of own presets begin with this.
pub const OWN: &str = "user:";
pub const EXT: &str = "pouncepreset";
/// What such a file says it is.
const MARK: &str = "pounce_render_preset";
/// Choices that 0.4.x does not know, of parameters that it reads by their names (it refuses the whole file for one): (parameter, its first choice that
/// 0.4.x does not know). Such a choice is written beside `values`, where 0.4.x keeps it and reads nothing (`NEWER`), and taken from there where `values`
/// says nothing of that parameter (what 0.4.x set there since is its).
pub const OF_05: [(&str, usize); 3] = [("embed_as", 2), ("sidecar", 5), ("dynamic_hdr", 3)];
/// Where they are written.
const NEWER: &str = "values_05";
#[derive(Clone, Debug)]
pub struct UserPreset {
    /// "user:<name of the file>".
    pub id: String,
    pub name: String,
    /// Name of an icon, "" = none.
    pub icon: String,
    pub note: String,
    pub params: ParamSet,
    /// "burn": it holds burn-ins and nothing else.
    pub only: String,
    /// The file as it is, with what this version does not know.
    file: Map<String, Value>,
    /// Parameters in the file that this version does not know.
    pub unknown: Vec<String>,
}
#[derive(Clone, Debug, Default)]
pub struct Shelf {
    pub presets: Vec<UserPreset>,
    /// (file, why it is none).
    pub broken: Vec<(String, String)>,
}
pub fn folder() -> PathBuf {
    support_dir().join("Render Presets")
}
fn file_of(id: &str) -> Result<PathBuf> {
    let slug = id.strip_prefix(OWN).with_context(|| format!("'{id}' is not a preset of your own (those begin with {OWN})"))?;
    ensure!(!slug.is_empty() && !slug.contains(['/', '\\', '\0']) && !slug.starts_with('.'), "'{id}' is not a preset");
    Ok(folder().join(format!("{slug}.{EXT}")))
}
/// A name as a file name.
fn slug(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') { c } else { '_' }).collect();
    let mut s = s.trim_matches(['.', ' ']).to_string();
    while s.len() > 120 {
        s.pop();
    }
    if s.is_empty() { "preset".into() } else { s }
}
fn parse(id: String, d: &[u8]) -> Result<UserPreset> {
    ensure!(d.len() < 4 << 20, "the file is too large to be a preset");
    let v: Value = serde_json::from_slice(d).context("it is not JSON")?;
    let file = v.as_object().cloned().context("it is not a preset")?;
    ensure!(file.get(MARK).is_some_and(Value::is_number), "it is not a render preset");
    let text = |k: &str| file.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let mut params = ParamSet::default();
    let mut unknown = vec![];
    let values = file.get("values").and_then(Value::as_object).cloned().unwrap_or_default();
    let newer = file.get(NEWER).and_then(Value::as_object).into_iter().flatten().filter(|(k, _)| OF_05.iter().any(|o| o.0 == k.as_str()) && pn_model::twin::still(None, values.get(k.as_str())));
    for (k, x) in values.iter().chain(newer) {
        match schemas::job().def(k) {
            // file name and place belong to a job
            Some(_) if !crate::job::is_preset_param(k) => {}
            Some(d) => match d.ty == ParamType::Str {
                true => params.set_text(k, x.as_str().with_context(|| format!("{k} must be a text"))?),
                false => params.set_json(schemas::job(), k, x, None).with_context(|| format!("value of {k}"))?,
            },
            None => unknown.push(k.clone()),
        }
    }
    let name = text("name");
    Ok(UserPreset { name: if name.is_empty() { id.trim_start_matches(OWN).into() } else { name }, icon: text("icon"), note: text("note"), only: text("only"), id, params, file, unknown })
}
impl UserPreset {
    /// The file with these values; everything else in it stays.
    fn bytes(&self) -> Result<Vec<u8>> {
        let mut f = self.file.clone();
        f.entry(MARK).or_insert(json!(1));
        f.insert("name".into(), json!(self.name));
        for (k, v) in [("icon", &self.icon), ("note", &self.note), ("only", &self.only)] {
            if v.is_empty() { f.remove(k) } else { f.insert(k.into(), json!(v)) };
        }
        let mut values = Map::new();
        for (k, v) in f.get("values").and_then(Value::as_object).into_iter().flatten() {
            if schemas::job().def(k).is_none() {
                values.insert(k.clone(), v.clone());
            }
        }
        for (i, d) in schemas::job().defs.iter().enumerate().filter(|(_, d)| crate::job::is_preset_param(d.id)) {
            let v = match d.ty {
                ParamType::Str => json!(self.params.text(d.id)),
                _ => pn_model::params::value_json(d, &self.params.get(schemas::job(), i, Time::ZERO)),
            };
            if self.params.find(d.id).is_some() && v != json!("") {
                values.insert(d.id.into(), v);
            }
        }
        // (what 0.4.x does not know of a choice is beside)
        let mut newer = Map::new();
        for (k, first) in OF_05 {
            let at = schemas::job().find(k).map(|i| self.params.get(schemas::job(), i, Time::ZERO)[0].round() as usize);
            if at.is_some_and(|i| i >= first) {
                newer.extend(values.remove(k).map(|v| (k.to_string(), v)))
            }
        }
        if newer.is_empty() { f.remove(NEWER) } else { f.insert(NEWER.into(), Value::Object(newer)) };
        f.insert("values".into(), Value::Object(values));
        Ok(serde_json::to_vec_pretty(&f)?)
    }
}
struct Cached {
    at: Instant,
    /// Dates of the files.
    stamp: Vec<(PathBuf, SystemTime)>,
    shelf: Arc<Shelf>,
}
static CACHE: Mutex<Option<(PathBuf, Cached)>> = Mutex::new(None);
fn stamp(dir: &Path) -> Vec<(PathBuf, SystemTime)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut v: Vec<(PathBuf, SystemTime)> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == EXT) && !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| (e.path(), e.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH)))
        .collect();
    v.sort();
    v
}
/// Every preset of one's own, by name. The folder is looked at again after a second.
pub fn shelf() -> Arc<Shelf> {
    let dir = folder();
    let mut g = CACHE.lock();
    if let Some((d, c)) = &mut *g {
        if *d == dir && c.at.elapsed() < Duration::from_secs(1) {
            return c.shelf.clone();
        }
        if *d == dir && stamp(&dir) == c.stamp {
            c.at = Instant::now();
            return c.shelf.clone();
        }
    }
    let stamp = stamp(&dir);
    let mut s = Shelf::default();
    for (p, _) in &stamp {
        let id = format!("{OWN}{}", p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        match std::fs::read(p).map_err(AnyError::from).and_then(|d| parse(id, &d)) {
            Ok(x) => s.presets.push(x),
            Err(e) => s.broken.push((p.to_string_lossy().into_owned(), format!("{e:#}"))),
        }
    }
    s.presets.sort_by(|a, b| crate::files::natural_cmp(&a.name, &b.name));
    let shelf = Arc::new(s);
    *g = Some((dir, Cached { at: Instant::now(), stamp, shelf: shelf.clone() }));
    shelf
}
fn forget() {
    *CACHE.lock() = None
}
/// The file of a new preset with these values, and the values that are read of such a file (`tests` of 0.4.x and of here).
pub fn file_of_values(params: &ParamSet) -> Result<Vec<u8>> {
    UserPreset { id: format!("{OWN}x"), name: "x".into(), icon: String::new(), note: String::new(), params: kept(params), only: String::new(), file: Map::new(), unknown: vec![] }.bytes()
}
pub fn values_of_file(d: &[u8]) -> Result<ParamSet> {
    Ok(parse(format!("{OWN}x"), d)?.params)
}
pub fn get(id: &str) -> Option<UserPreset> {
    if !id.starts_with(OWN) {
        return None;
    }
    shelf().presets.iter().find(|p| p.id == id).cloned()
}
fn write(p: &UserPreset, to: &Path, taken: Taken) -> Result<()> {
    std::fs::create_dir_all(folder()).with_context(|| format!("cannot create {}", folder().display()))?;
    write_own(to, &p.bytes()?, taken)?;
    forget();
    Ok(())
}
/// Keeps parameters under a name; the name must be new unless `replace`.
pub fn save(name: &str, params: &ParamSet, icon: &str, note: &str, replace: bool) -> Result<UserPreset> {
    save_of(name, params, icon, note, replace, "")
}
/// The same; `only`: "burn" keeps the burn-ins and nothing else, and is put over other settings (`job::apply_preset`).
pub fn save_of(name: &str, params: &ParamSet, icon: &str, note: &str, replace: bool, only: &str) -> Result<UserPreset> {
    ensure!(!name.trim().is_empty(), "a preset needs a name");
    ensure!(matches!(only, "" | "burn"), "only can be burn, not '{only}'");
    let part;
    let params = if only.is_empty() {
        params
    } else {
        let mut x = ParamSet::default();
        for n in pn_model::burns::NAMES {
            if let Some(v) = params.find(n) {
                match &v.text {
                    Some(t) => x.set_text(n, t),
                    None => x.set(schemas::job(), n, v.v, None)?,
                }
            }
        }
        ensure!(x.iter().next().is_some(), "there are no burn-ins in these settings: {}", pn_model::burns::NAMES.join(", "));
        part = x;
        &part
    };
    let id = format!("{OWN}{}", slug(name));
    let to = file_of(&id)?;
    let old = get(&id);
    ensure!(replace || !to.exists(), "there is a preset '{name}' already; pass replace=true or choose another name");
    let p = UserPreset { id, name: name.trim().into(), icon: icon.into(), note: note.into(), only: only.into(), params: kept(params), file: old.map(|o| o.file).unwrap_or_default(), unknown: vec![] };
    write(&p, &to, Taken::said(replace))?;
    get(&p.id).context("the preset could not be read back")
}
/// What a preset keeps of the settings of a job: file name and place belong to the job, a track or bus is one of a timeline.
fn kept(params: &ParamSet) -> ParamSet {
    let mut keep = params.clone();
    for d in schemas::job().defs.iter().filter(|d| !crate::job::is_preset_param(d.id)) {
        keep.reset(d.id);
    }
    keep.reset("audio_of");
    keep
}
/// Changes the name, icon, note or values; the rest of the file stays, and so does the id: jobs made from it still know it.
pub fn update(id: &str, name: Option<&str>, icon: Option<&str>, note: Option<&str>, params: Option<&ParamSet>) -> Result<UserPreset> {
    let mut p = get(id).with_context(|| unknown(id))?;
    if let Some(n) = name {
        ensure!(!n.trim().is_empty(), "a preset needs a name");
        p.name = n.trim().into();
    }
    p.icon = icon.unwrap_or(&p.icon).into();
    p.note = note.unwrap_or(&p.note).into();
    if let Some(v) = params {
        p.params = kept(v);
    }
    write(&p, &file_of(id)?, Taken::Replace)?;
    get(id).context("the preset could not be read back")
}
/// Takes a preset off the list; it stays in the folder "Removed" until `restore`.
pub fn remove(id: &str) -> Result<PathBuf> {
    let from = file_of(id)?;
    ensure!(from.exists(), "{}", unknown(id));
    let dir = folder().join("Removed");
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let to = dir.join(from.file_name().unwrap_or_default());
    // one of that name that was removed before stays too
    if std::fs::symlink_metadata(&to).is_ok() {
        sys::rename_new(&to, &crate::job::free_path(&to)).with_context(|| format!("cannot remove {}", from.display()))?;
    }
    sys::rename_new(&from, &to).with_context(|| format!("cannot remove {}", from.display()))?;
    forget();
    Ok(to)
}
pub fn restore(id: &str) -> Result<UserPreset> {
    let to = file_of(id)?;
    let from = folder().join("Removed").join(to.file_name().unwrap_or_default());
    ensure!(from.exists(), "no removed preset '{id}'");
    ensure!(!to.exists(), "there is a preset '{id}' again");
    sys::rename_new(&from, &to).with_context(|| format!("cannot restore {}", to.display()))?;
    forget();
    get(id).context("the preset cannot be read")
}
/// A preset as a file that travels: what it is called, and what is in it (as it is, with what is not known here).
pub fn text(id: &str) -> Result<(String, Vec<u8>)> {
    let p = get(id).with_context(|| unknown(id))?;
    Ok((format!("{}.{EXT}", slug(&p.name)), std::fs::read(file_of(id)?)?))
}
/// Takes a preset file in; the name gets a number when it is taken.
pub fn import(from: &Path) -> Result<UserPreset> {
    let d = pn_base::bounded::read(from, pn_base::bounded::DOCUMENT).with_context(|| format!("cannot read {}", from.display()))?;
    let mut p = parse(format!("{OWN}{}", slug(&file_stem(&from.to_string_lossy()).to_string())), &d).with_context(|| format!("{}", from.display()))?;
    let base = p.name.clone();
    for n in 1..1000 {
        let name = if n == 1 { base.clone() } else { format!("{base} {n}") };
        let id = format!("{OWN}{}", slug(&name));
        let to = file_of(&id)?;
        if to.exists() {
            // the same file again is not a second preset
            if std::fs::read(&to).is_ok_and(|x| x == d) {
                return get(&id).context("the preset cannot be read");
            }
            continue;
        }
        (p.id, p.name) = (id, name);
        write(&p, &to, Taken::Fail)?;
        return get(&p.id).context("the preset could not be read back");
    }
    bail!("there are too many presets called '{base}'")
}
fn unknown(id: &str) -> String {
    let all = shelf().presets.iter().map(|p| p.id.clone()).collect::<Vec<_>>().join(", ");
    format!("no preset '{id}'. Yours: {}", if all.is_empty() { "none".into() } else { all })
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Every setting that a preset decides, each with another value than its own.
    fn other() -> ParamSet {
        let mut v = ParamSet::default();
        for (i, d) in schemas::job().defs.iter().enumerate().filter(|(_, d)| crate::job::is_preset_param(d.id) && d.id != "audio_of") {
            let now = pn_model::params::value_json(d, &ParamSet::default().get(schemas::job(), i, Time::ZERO));
            let want = match (d.ty, d.choices.last()) {
                (ParamType::Str, _) => {
                    v.set_text(d.id, &format!("text of {}", d.id));
                    continue;
                }
                (_, Some(c)) => if now == json!(c) { json!(d.choices[0]) } else { json!(c) },
                _ if now.is_boolean() => json!(!now.as_bool().unwrap_or_default()),
                _ if now.is_array() => Value::Array(now.as_array().into_iter().flatten().enumerate().map(|(k, _)| json!(d.min + 1.0 + k as f32)).collect()),
                _ => json!(if now.as_f64() == Some(d.max as f64) { d.min } else { d.max }),
            };
            v.set_json(schemas::job(), d.id, &want, None).unwrap_or_else(|e| panic!("{} = {want}: {e:#}", d.id));
        }
        v
    }
    fn view(p: &ParamSet) -> Value {
        p.to_view(schemas::job(), None)
    }
    /// The file goes out and comes in on another Mac: the name, the icon, the note and every setting are there.
    #[test]
    fn a_preset_file_brings_everything_back() {
        let want = other();
        let (name, icon, note) = ("Für den Schnitt / 交片", "film", "two\nlines");
        let file = {
            let _home = Home::new();
            let p = save(name, &want, icon, note, false).unwrap();
            assert_eq!(view(&p.params), view(&want), "as it was saved");
            text(&p.id).unwrap()
        };
        let set = view(&want).as_object().unwrap().len();
        assert!(set > 40, "{set}");
        let _home = Home::new();
        assert!(shelf().presets.is_empty());
        let dir = support_dir().join("from elsewhere");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join(&file.0);
        std::fs::write(&f, &file.1).unwrap();
        let p = import(&f).unwrap();
        assert_eq!((p.name.as_str(), p.icon.as_str(), p.note.as_str(), view(&p.params)), (name, icon, note, view(&want)));
        assert_eq!(text(&p.id).unwrap().1, file.1, "and out again: the same file");
        // the same once more is no second one, another of that name is
        assert_eq!(import(&f).unwrap().id, p.id);
        let mut x: Value = serde_json::from_slice(&file.1).unwrap();
        x["note"] = json!("another");
        std::fs::write(&f, serde_json::to_vec(&x).unwrap()).unwrap();
        let q = import(&f).unwrap();
        assert!(q.id != p.id && q.name == format!("{name} 2") && shelf().presets.len() == 2, "{q:?}");
    }
    /// What a newer version wrote stays through everything that is done with the preset here.
    #[test]
    fn what_is_not_known_stays() {
        let _home = Home::new();
        let id = save("New", &other(), "", "", false).unwrap().id;
        let f = file_of(&id).unwrap();
        let mut x: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
        x["future"] = json!({"deep": [1, {"a": null}], "b": "ä"});
        x[MARK] = json!(7);
        x["values"]["holograms"] = json!({"on": true});
        std::fs::write(&f, serde_json::to_vec(&x).unwrap()).unwrap();
        forget();
        let there = |id: &str, what: &str| {
            let y: Value = serde_json::from_slice(&std::fs::read(file_of(id).unwrap()).unwrap()).unwrap();
            assert_eq!((&y["future"], &y[MARK], &y["values"]["holograms"]), (&x["future"], &json!(7), &json!({"on": true})), "{what}");
            assert_eq!(get(id).unwrap().unknown, ["holograms"], "{what}");
        };
        there(&id, "read");
        update(&id, Some("Renamed"), Some("star"), Some("n"), None).unwrap();
        there(&id, "renamed");
        let mut v = other();
        v.set_json(schemas::job(), "codec", &json!("prores422_lt"), None).unwrap();
        update(&id, None, None, None, Some(&v)).unwrap();
        there(&id, "other values");
        assert_eq!((get(&id).unwrap().name.as_str(), view(&get(&id).unwrap().params)["codec"].clone()), ("Renamed", json!("prores422_lt")));
        save("New", &ParamSet::default(), "", "", true).unwrap();
        there(&id, "replaced");
        remove(&id).unwrap();
        assert!(get(&id).is_none());
        restore(&id).unwrap();
        there(&id, "removed and back");
        let (name, d) = text(&id).unwrap();
        remove(&id).unwrap();
        let out = support_dir().join(&name);
        std::fs::write(&out, &d).unwrap();
        there(&import(&out).unwrap().id, "out and in");
    }
    /// What belongs to a job or to a timeline is in no preset, however it comes to its values.
    #[test]
    fn a_preset_is_of_no_job() {
        let _home = Home::new();
        let mut v = other();
        for (k, x) in [("file_name", "mine"), ("location", "/nowhere"), ("cover", "/nowhere/a.png"), ("audio_of", "track:A7")] {
            v.set_text(k, x);
        }
        let id = save("p", &v, "", "", false).unwrap().id;
        let clean = |id: &str| {
            let y: Value = serde_json::from_slice(&std::fs::read(file_of(id).unwrap()).unwrap()).unwrap();
            ["file_name", "location", "cover", "audio_of"].iter().all(|k| y["values"][*k].is_null())
        };
        assert!(clean(&id), "saved");
        update(&id, None, None, None, Some(&v)).unwrap();
        assert!(clean(&id), "updated");
        // refused: nothing of it was done
        assert!(update(&id, Some(" "), Some("x"), None, Some(&ParamSet::default())).is_err());
        assert_eq!((get(&id).unwrap().icon.as_str(), view(&get(&id).unwrap().params)), ("", view(&other())));
    }
}
