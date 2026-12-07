//! OGraf templates: the manifest (OGraf v1, Graphics Specification of 2025-09-17, "Requirements for a Graphic → Manifest Model"), its fields, and the
//! library of templates that were used, kept by the SHA-256 of their files and the manifest that each is drawn by.
//!
//! What is read of the manifest: `id`, `name` (required), `main` (the module, a path inside the folder), `supportsNonRealTime`, `schema` (JSON Schema of
//! the data of `load` and `updateAction`; a property with `hidden` true is not shown), `stepCount`, `customActions` (`id`, `name`, `schema`),
//! `actionDurations` (`type`, `duration` in ms), `renderRequirements[].accessToPublicInternet` (a graphic that must have the internet is refused: it has none here).
use pn_base::{Context, Result, bail, ensure};
use pn_model::{ParamDef, ParamSchema, ParamType};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Ids of the tables of OGraf templates begin with this; the rest is the beginning of their key.
pub const OGRAF: &str = pn_model::plugins::OGRAF;
/// The parameter of a graphic that holds its actions (hidden: the command and the timeline show them).
pub const ACTIONS: &str = "ograf_actions";
/// At most so many files, and so many bytes in all, a template.
pub const MOST_FILES: usize = 2000;
pub const MOST_BYTES: u64 = 256 << 20;

/// One field of a template: a property of its schema.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub id: String,
    pub name: String,
    pub ty: ParamType,
    /// The JSON type that the graphic gets ("string", "number", "integer", "boolean"); a colour is a string #rrggbb.
    pub json: String,
    pub def: Value,
    pub min: f64,
    pub max: f64,
    pub choices: Vec<String>,
    pub hidden: bool,
}
#[derive(Clone, Debug)]
pub struct Template {
    /// `ograf:` and 16 hex digits of the SHA-256 of its files and of the manifest that it is drawn by (`key_of`).
    pub key: String,
    /// SHA-256 of the files: paths and contents, in order.
    pub mark: String,
    pub name: String,
    pub id: String,
    /// The manifest's path inside the folder.
    pub manifest_path: String,
    pub manifest: Value,
    /// The module of the web component (`main`), inside the folder.
    pub main: String,
    pub non_real_time: bool,
    pub fields: Vec<Field>,
    /// Paths inside the folder, with their bytes.
    pub files: BTreeMap<String, Vec<u8>>,
    /// Where it was read.
    pub folder: PathBuf,
    /// Its table, once it was made (`register`): the render asks for it at every frame.
    table: std::sync::OnceLock<&'static ParamSchema>,
}
fn walk(root: &Path, d: &Path, out: &mut BTreeMap<String, Vec<u8>>, total: &mut u64, skipped: &mut Vec<String>) -> Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(d).with_context(|| format!("{} cannot be read", d.display()))?.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let m = std::fs::symlink_metadata(&p)?;
        let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().into_owned();
        if m.file_type().is_symlink() {
            // (a link may lead out of the folder: nothing of outside is sent)
            skipped.push(rel);
        } else if m.is_dir() {
            walk(root, &p, out, total, skipped)?
        } else if m.is_file() {
            ensure!(out.len() < MOST_FILES, "a template has at most {MOST_FILES} files: {} has more", root.display());
            *total += m.len();
            ensure!(*total <= MOST_BYTES, "a template has at most {} MB: {} has more", MOST_BYTES >> 20, root.display());
            ensure!(!rel.starts_with(super::OWN), "{rel}: the folder {} is Pounce's own in a template", super::OWN);
            out.insert(rel, pn_base::bounded::read(&p, MOST_BYTES)?);
        }
    }
    Ok(())
}
/// The files of a folder, as a template has them: paths inside it with their bytes; links are left out (and named).
pub fn files_of(folder: &Path) -> Result<(BTreeMap<String, Vec<u8>>, Vec<String>)> {
    let (mut files, mut total, mut skipped) = (BTreeMap::new(), 0, vec![]);
    walk(folder, folder, &mut files, &mut total, &mut skipped)?;
    Ok((files, skipped))
}
/// SHA-256 of files: each path, a zero, its length, its bytes.
pub fn mark_of(files: &BTreeMap<String, Vec<u8>>) -> String {
    let mut all = vec![];
    for (p, b) in files {
        all.extend(p.as_bytes());
        all.push(0);
        all.extend((b.len() as u64).to_le_bytes());
        all.extend(b);
    }
    pn_base::plain::mark(&all)
}
/// The key of a graphic: of all files of its folder (`mark`) and of the manifest that it is drawn by. A folder may have several manifests, each of
/// which is a graphic of its own.
fn key_of(mark: &str, manifest_path: &str) -> String {
    format!("{OGRAF}{}", &pn_base::plain::mark(format!("{mark}\0{manifest_path}").as_bytes())[..16])
}
impl Template {
    /// A folder with one manifest, or a manifest (`*.ograf.json`) in its folder.
    pub fn read(path: &Path) -> Result<Template> {
        let path = std::fs::canonicalize(path).with_context(|| format!("{} is not there", path.display()))?;
        let (folder, named) = if path.is_dir() { (path.clone(), None) } else { (path.parent().context("a manifest in no folder")?.to_path_buf(), path.file_name().map(|n| n.to_string_lossy().into_owned())) };
        let (files, _) = files_of(&folder)?;
        let manifests: Vec<&String> = files.keys().filter(|p| p.ends_with(".ograf.json")).collect();
        let manifest_path = match named {
            Some(n) => {
                ensure!(n.ends_with(".ograf.json"), "{n} is no OGraf manifest: its name ends with .ograf.json (OGraf v1, Manifest Model)");
                n
            }
            None => match manifests.as_slice() {
                [one] => one.to_string(),
                [] => bail!("{} has no OGraf manifest (a file whose name ends with .ograf.json)", folder.display()),
                more => bail!("{} has {} manifests ({}): name one of them", folder.display(), more.len(), more.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")),
            },
        };
        Template::of(folder, files, &manifest_path)
    }
    /// From files that were read: those of the library are what they were when they came.
    pub fn of(folder: PathBuf, files: BTreeMap<String, Vec<u8>>, manifest_path: &str) -> Result<Template> {
        let text = files.get(manifest_path).with_context(|| format!("{} has no OGraf manifest named {manifest_path}", folder.display()))?;
        let m: Value = serde_json::from_slice(text).with_context(|| format!("{manifest_path} is no JSON"))?;
        let s = |k: &str| m[k].as_str().map(str::to_string);
        let name = s("name").filter(|n| !n.trim().is_empty()).with_context(|| format!("{manifest_path} has no name (OGraf v1: name is required)"))?;
        let id = s("id").filter(|n| !n.is_empty()).with_context(|| format!("{manifest_path} has no id (OGraf v1: id is required)"))?;
        let main = s("main").with_context(|| format!("{manifest_path} names no main module (OGraf v1: main is required)"))?;
        let base = Path::new(manifest_path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let main = normal(&if base.is_empty() { main.clone() } else { format!("{base}/{main}") }).with_context(|| format!("{manifest_path}: main {main} leads out of its folder"))?;
        ensure!(files.contains_key(&main), "{manifest_path}: its main module {main} is not in the folder");
        let internet = m["renderRequirements"].as_array().is_some_and(|r| !r.is_empty() && r.iter().all(|r| r["accessToPublicInternet"]["exact"] == true));
        ensure!(!internet, "{name} wants the internet to be drawn (renderRequirements: accessToPublicInternet), and graphics have none in Pounce");
        let fields = fields(&m["schema"]);
        let mark = mark_of(&files);
        Ok(Template { key: key_of(&mark, manifest_path), mark, name, id, manifest_path: manifest_path.into(), non_real_time: m["supportsNonRealTime"] == true, manifest: m, main, fields, files, folder, table: Default::default() })
    }
    /// Steps of `playAction` (`stepCount`, 1 when it is not said; -1: not known).
    pub fn steps(&self) -> i64 {
        self.manifest["stepCount"].as_i64().unwrap_or(1)
    }
    /// How long an action takes, in ms, when the manifest says it (`actionDurations`).
    pub fn duration(&self, ty: &str) -> Option<f64> {
        self.manifest["actionDurations"].as_array()?.iter().find(|d| d["type"] == ty && d.get("step").is_none()).and_then(|d| d["duration"].as_f64()).filter(|d| *d >= 0.0)
    }
    /// Its custom actions: id and name.
    pub fn custom_actions(&self) -> Vec<(String, String)> {
        let all = self.manifest["customActions"].as_array().cloned().unwrap_or_default();
        all.iter().filter_map(|a| Some((a["id"].as_str()?.to_string(), a["name"].as_str().unwrap_or("").to_string()))).collect()
    }
    /// The table of parameters (made once a key, and looked up once a template): the fields, and the actions, hidden.
    pub fn register(&self) -> &'static ParamSchema {
        self.table.get_or_init(|| {
            let mut defs: Vec<ParamDef> = self.fields.iter().filter(|f| f.id != ACTIONS).map(Field::def).collect();
            defs.push(pn_model::schemas::txt(ACTIONS, "Actions", "动作", pn_model::plugins::SECRET));
            pn_model::plugins::register_defs(pn_model::plug::Kind::Generator, &self.key, &self.name, defs)
        })
    }
    /// What a graphic does when: its actions as `ograf_actions` holds them (seconds from the start of the clip; empty: it comes in at the
    /// start and goes out so that it is gone at the end), as OGraf's schedule (`setActionsSchedule`: milliseconds, OGraf v1 "Non-real-time rendering").
    pub fn schedule(&self, actions: &str, dur_ms: f64) -> Result<Value> {
        let list: Vec<Action> = if actions.trim().is_empty() { self.usual(dur_ms) } else { Action::parse(actions)? };
        let mut out = vec![];
        for a in &list {
            let (ty, params) = match a.kind.as_str() {
                "play" => ("playAction", if let Some(g) = a.step { json!({"goto": g, "skipAnimation": a.skip}) } else { json!({"delta": 1, "skipAnimation": a.skip}) }),
                "stop" => ("stopAction", json!({"skipAnimation": a.skip})),
                "update" => ("updateAction", json!({"data": a.data, "skipAnimation": a.skip})),
                "custom" => ("customAction", json!({"id": a.id, "payload": a.payload, "skipAnimation": a.skip})),
                k => bail!("an action is play, stop, update or custom, not '{k}'"),
            };
            out.push(json!({"timestamp": (a.at * 1000.0).round(), "action": {"type": ty, "params": params}}));
        }
        Ok(Value::Array(out))
    }
    /// In at the start, out so that it is gone at the end (as long as its manifest says that going out takes, else half a second).
    pub fn usual(&self, dur_ms: f64) -> Vec<Action> {
        let out = self.duration("stopAction").unwrap_or(500.0).min(dur_ms);
        vec![Action { at: 0.0, kind: "play".into(), ..Default::default() }, Action { at: ((dur_ms - out) / 1000.0).max(0.0), kind: "stop".into(), ..Default::default() }]
    }
    /// Actions that a command gives, checked against what the graphic has: custom ones by their id, steps within its count.
    pub fn check(&self, list: &[Action], dur_s: f64) -> Result<()> {
        for a in list {
            ensure!(a.at >= 0.0 && a.at <= dur_s + 1e-9, "an action at {:.3} s lies outside of the clip (0 to {dur_s:.3} s)", a.at);
            match a.kind.as_str() {
                "play" => {
                    if let Some(g) = a.step {
                        let n = self.steps();
                        ensure!(g >= 0 && (n < 0 || g < n.max(1)), "step {g}: {} has {} step{}, counted from 0", self.name, n, if n == 1 { "" } else { "s" })
                    }
                }
                "stop" | "update" => {}
                "custom" => {
                    let all = self.custom_actions();
                    ensure!(all.iter().any(|c| c.0 == a.id), "{} has no action '{}'; it has {}", self.name, a.id, if all.is_empty() { "none".to_string() } else { all.iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join(", ") })
                }
                k => bail!("an action is play, stop, update or custom, not '{k}'"),
            }
        }
        Ok(())
    }
    /// The data of the graphic from values of parameters: what each field is, as JSON of the type that the schema says.
    pub fn data(&self, value: impl Fn(&Field) -> Value) -> Value {
        let mut o = serde_json::Map::new();
        for f in &self.fields {
            o.insert(f.id.clone(), value(f));
        }
        Value::Object(o)
    }
}
/// One action of a graphic on the timeline.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Action {
    /// Seconds from the start of the clip.
    pub at: f64,
    /// play, stop, update, custom.
    #[serde(rename = "type")]
    pub kind: String,
    /// custom: its id in the manifest (`customActions`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub payload: Value,
    /// update: what changes of the data.
    #[serde(skip_serializing_if = "Value::is_null")]
    pub data: Value,
    /// play: to this step (else the next one).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<i64>,
    /// Without its animation.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub skip: bool,
}
impl Action {
    pub fn parse(text: &str) -> Result<Vec<Action>> {
        let mut v: Vec<Action> = serde_json::from_str(text).context("actions are a list of {at, type: play|stop|update|custom, id?, payload?, data?, step?, skip?}")?;
        v.sort_by(|a, b| a.at.total_cmp(&b.at));
        Ok(v)
    }
}
/// A path inside a folder, without "." and "..": None when it leads out.
fn normal(p: &str) -> Option<String> {
    let mut out: Vec<&str> = vec![];
    for part in p.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                out.pop()?;
            }
            x => out.push(x),
        }
    }
    Some(out.join("/"))
}
fn colour(p: &Value) -> bool {
    let g = p["gddType"].as_str().unwrap_or("");
    g.starts_with("color") || p["format"] == "color" || p["v_type"] == "color"
}
/// Fields of a schema: its properties of a type that a parameter can be, in their order.
pub fn fields(schema: &Value) -> Vec<Field> {
    let Some(props) = schema["properties"].as_object() else { return vec![] };
    let mut out = vec![];
    for (id, p) in props {
        let ty = p["type"].as_str().unwrap_or("");
        let name = p["title"].as_str().or(p["label"].as_str()).unwrap_or(id).to_string();
        let hidden = p["hidden"] == true;
        let choices: Vec<String> = p["enum"].as_array().map(|e| e.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
        let num = |k: &str, d: f64| p[k].as_f64().unwrap_or(d);
        let (pty, def, min, max) = match ty {
            "string" if colour(p) => (ParamType::Color, p["default"].clone(), 0.0, 1.0),
            "string" if !choices.is_empty() => (ParamType::Choice, p["default"].clone(), 0.0, (choices.len() - 1) as f64),
            "string" => (ParamType::Str, p["default"].clone(), 0.0, 0.0),
            "number" => (ParamType::Float, p["default"].clone(), num("minimum", -1e6), num("maximum", 1e6)),
            "integer" => (ParamType::Int, p["default"].clone(), num("minimum", -1e6), num("maximum", 1e6)),
            "boolean" => (ParamType::Bool, p["default"].clone(), 0.0, 1.0),
            _ => continue,
        };
        out.push(Field { id: id.clone(), name, ty: pty, json: ty.into(), def, min, max, choices, hidden });
    }
    out
}
/// #rrggbb or #rrggbbaa as 0..1.
pub fn hex(s: &str) -> Option<[f32; 4]> {
    let h = s.trim().strip_prefix('#')?;
    let b = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok().map(|v| v as f32 / 255.0);
    match h.len() {
        6 => Some([b(0)?, b(2)?, b(4)?, 1.0]),
        8 => Some([b(0)?, b(2)?, b(4)?, b(6)?]),
        3 => {
            let c = |i: usize| u8::from_str_radix(&h[i..i + 1].repeat(2), 16).ok().map(|v| v as f32 / 255.0);
            Some([c(0)?, c(1)?, c(2)?, 1.0])
        }
        _ => None,
    }
}
/// 0..1 as #rrggbb (with aa when it is not opaque).
pub fn to_hex(c: [f32; 4]) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    if c[3] >= 1.0 { format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2])) } else { format!("#{:02x}{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]), b(c[3])) }
}
impl Field {
    pub fn def(&self) -> ParamDef {
        let leak = pn_model::plugins::kept;
        let choices: &'static [&'static str] = if self.choices.is_empty() { &[] } else { Vec::leak(self.choices.iter().map(|c| leak(c)).collect::<Vec<_>>()) };
        let def = match self.ty {
            ParamType::Color => self.def.as_str().and_then(hex).unwrap_or([1.0; 4]),
            ParamType::Choice => [self.def.as_str().and_then(|d| self.choices.iter().position(|c| c == d)).unwrap_or(0) as f32, 0.0, 0.0, 0.0],
            ParamType::Bool => [(self.def == true) as u8 as f32, 0.0, 0.0, 0.0],
            ParamType::Str => [0.0; 4],
            _ => [self.def.as_f64().unwrap_or(self.min.max(0.0).min(self.max)) as f32, 0.0, 0.0, 0.0],
        };
        let (smin, smax) = match self.ty {
            ParamType::Float | ParamType::Int if self.max - self.min > 1e5 => (def[0].min(0.0), def[0].max(100.0).max(1.0)),
            _ => (self.min as f32, self.max as f32),
        };
        let d = ParamDef {
            id: leak(&self.id),
            en: leak(&self.name),
            zh: leak(&self.name),
            ty: self.ty,
            def,
            min: self.min as f32,
            max: self.max as f32,
            smin,
            smax,
            unit: "",
            choices,
            group: if self.hidden { pn_model::plugins::SECRET } else { "graphic" },
            auto: false,
        };
        // (a text that nobody gave is the template's: the Inspector shows it as the default)
        pn_model::plugins::with_text(d, &self.text_default())
    }
    /// The text default of a field of text.
    pub fn text_default(&self) -> String {
        self.def.as_str().unwrap_or("").to_string()
    }
    /// A value of Pounce as the graphic gets it.
    pub fn json(&self, v: [f32; 4], text: Option<&str>) -> Value {
        match self.ty {
            ParamType::Color => json!(to_hex(v)),
            ParamType::Choice => json!(self.choices.get(v[0].round().max(0.0) as usize).cloned().unwrap_or_default()),
            ParamType::Bool => json!(v[0] >= 0.5),
            ParamType::Int => json!(v[0].round() as i64),
            // (a text that nobody gave, or that was emptied, is the template's)
            ParamType::Str => json!(text.filter(|t| !t.is_empty()).map_or_else(|| self.text_default(), str::to_string)),
            _ => json!(v[0] as f64),
        }
    }
}
// ------------------------------------------------------------------ the library
/// Where templates that were used are kept, each in a folder named by its key.
pub fn library() -> PathBuf {
    pn_base::support_dir().join("Graphics")
}
/// Keeps a template in the library (once: the same files are the same template) and makes its table. Its key is returned.
pub fn install(t: &Template) -> Result<String> {
    let dir = library().join(t.key.trim_start_matches(OGRAF));
    if !dir.join(".mark").is_file() || std::fs::read_to_string(dir.join(".mark")).ok().as_deref() != Some(&format!("{}\n{}", t.mark, t.manifest_path)) {
        let part = library().join(format!(".{}-{}", t.key.trim_start_matches(OGRAF), std::process::id()));
        let _ = std::fs::remove_dir_all(&part);
        for (p, b) in &t.files {
            let f = part.join(p);
            std::fs::create_dir_all(f.parent().context("a file without a folder")?)?;
            std::fs::write(&f, b)?;
        }
        std::fs::write(part.join(NOTE), format!("{}\n{}", t.mark, t.manifest_path))?;
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::rename(&part, &dir).with_context(|| format!("the library of graphics cannot be written: {}", dir.display()))?;
    }
    t.register();
    find_tables();
    remember(t.clone());
    Ok(t.key.clone())
}
/// The note beside the files of a template in the library: its mark and the path of its manifest.
pub const NOTE: &str = ".mark";
/// Where the library keeps the template of `key`, and its files there (paths inside the folder, its note among them): what a project that draws it needs
/// elsewhere (an archive, a package). Refused where the template is not in the library as it was.
pub fn kept(key: &str) -> Result<(PathBuf, Vec<String>)> {
    let t = installed(key)?;
    let dir = library().join(key.trim_start_matches(OGRAF));
    let mut files: Vec<String> = t.files.keys().cloned().collect();
    files.push(NOTE.into());
    Ok((dir, files))
}
/// A template of `key` that lies in `dir` (as an archive or a package holds it, beside the project: `kept`) comes into the library of this Mac, where it
/// is not there yet. True: it came.
pub fn take_in(dir: &Path, key: &str) -> Result<bool> {
    if installed(key).is_ok() {
        return Ok(false);
    }
    let said = pn_base::bounded::text(&dir.join(NOTE), 64 << 10).with_context(|| format!("{} holds no template of a graphic", dir.display()))?;
    let (mark, manifest) = said.trim_end().split_once('\n').context("the note beside the template of a graphic has lost its mark")?;
    let (files, _) = files_of(dir)?;
    let t = Template::of(dir.to_path_buf(), files, manifest)?;
    ensure!(t.mark == mark && t.key == key, "the template of the graphic {key} in {} is not the one that was kept: its files were changed", dir.display());
    install(&t)?;
    Ok(true)
}
/// From here on the tables of graphics of the library are made when they are first asked for (a project that has one is opened).
pub fn find_tables() {
    pn_model::plugins::set_finder(|id| installed(id).is_ok())
}
fn known() -> &'static parking_lot::Mutex<BTreeMap<String, std::sync::Arc<Template>>> {
    static K: std::sync::OnceLock<parking_lot::Mutex<BTreeMap<String, std::sync::Arc<Template>>>> = std::sync::OnceLock::new();
    K.get_or_init(Default::default)
}
/// (by where the library keeps it: another library, as that of another person or Mac, does not have what this one has)
fn kept_at(key: &str) -> String {
    library().join(key.trim_start_matches(OGRAF)).to_string_lossy().into_owned()
}
fn remember(t: Template) {
    known().lock().insert(kept_at(&t.key), std::sync::Arc::new(t));
}
/// The template of a key, from memory or from the library (whose files must still have their mark); its table is made.
pub fn installed(key: &str) -> Result<std::sync::Arc<Template>> {
    if let Some(t) = known().lock().get(&kept_at(key)) {
        return Ok(t.clone());
    }
    let short = key.strip_prefix(OGRAF).with_context(|| format!("{key} is no graphic"))?;
    ensure!(short.len() == 16 && short.bytes().all(|b| b.is_ascii_hexdigit()), "{key} is no graphic");
    let dir = library().join(short);
    let said = std::fs::read_to_string(dir.join(".mark")).with_context(|| format!("the graphic {key} is not in the library of this Mac ({}): add its template again", dir.display()))?;
    let (mark, manifest) = said.trim_end().split_once('\n').context("the library's note of a graphic is damaged")?;
    let (files, _) = files_of(&dir)?;
    let t = Template::of(dir.clone(), files, manifest)?;
    ensure!(t.mark == mark && t.key == key, "the graphic {key} was changed in the library ({}): add its template again", dir.display());
    t.register();
    remember(t);
    Ok(known().lock().get(&kept_at(key)).cloned().context("gone")?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths_stay_inside() {
        assert_eq!(normal("a/./b/../c.js").as_deref(), Some("a/c.js"));
        assert_eq!(normal("../x.js"), None);
        assert_eq!(normal("a/../../x.js"), None);
    }
    #[test]
    fn fields_are_parameters() {
        let s = json!({"type": "object", "properties": {
            "name": {"type": "string", "title": "Name", "default": "Ada"},
            "size": {"type": "number", "minimum": 10, "maximum": 200, "default": 48},
            "count": {"type": "integer", "default": 3},
            "shown": {"type": "boolean", "default": true},
            "side": {"type": "string", "enum": ["left", "right"], "default": "right"},
            "tint": {"type": "string", "gddType": "color-rrggbb", "default": "#ff8000"},
            "list": {"type": "array"}}});
        let f = fields(&s);
        let ids: Vec<_> = f.iter().map(|f| (f.id.as_str(), f.ty)).collect();
        assert_eq!(ids, [("name", ParamType::Str), ("size", ParamType::Float), ("count", ParamType::Int), ("shown", ParamType::Bool), ("side", ParamType::Choice), ("tint", ParamType::Color)]);
        let d: Vec<_> = f.iter().map(|f| f.def().def).collect();
        assert_eq!(d[1][0], 48.0);
        assert_eq!(d[4][0], 1.0);
        assert_eq!(d[5], [1.0, 128.0 / 255.0, 0.0, 1.0]);
        assert_eq!(f[5].json(d[5], None), json!("#ff8000"));
        assert_eq!(f[4].json([0.0; 4], None), json!("left"));
        assert_eq!(f[0].json([0.0; 4], None), json!("Ada"));
        assert_eq!(f[2].json([2.6, 0.0, 0.0, 0.0], None), json!(3));
    }
}
