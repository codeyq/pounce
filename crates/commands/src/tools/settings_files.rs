//! Settings as files: presets that are kept on this Mac by name, and files that go to another one. What belongs to the person at one Mac (the
//! settings marked consent: what agents may do, what the network reaches, where files are kept) is neither written into them nor read from them.
use super::*;
use serde_json::Map;
use std::path::{Path, PathBuf};

pub const EXT: &str = "pouncesettings";
/// What such a file says it is.
const MARK: &str = "pounce_settings";
pub type Values = Map<String, Value>;

pub struct Preset {
    pub name: String,
    pub path: PathBuf,
    /// Why it cannot be read.
    pub values: std::result::Result<Values, String>,
}
fn folder() -> PathBuf {
    support_dir().join("Settings Presets")
}
/// A name as a file name.
fn file(name: &str) -> Result<PathBuf> {
    let name = name.trim();
    ensure!(!name.is_empty() && name.chars().count() <= 60, "'name' is 1 to 60 characters");
    let s: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') { c } else { '_' }).collect();
    Ok(folder().join(format!("{}.{EXT}", s.trim())))
}
/// The settings that go along, by id.
pub fn portable(all: &[Value]) -> Values {
    all.iter().filter(|v| v["consent"] != true).filter_map(|v| Some((v["id"].as_str()?.to_string(), v["value"].clone()))).collect()
}
pub fn bytes(name: &str, values: &Values) -> Vec<u8> {
    serde_json::to_vec_pretty(&json!({MARK: 1, "name": name, "values": values})).unwrap_or_default()
}
/// Name and values of a file. Every setting in it must be one that this version knows and that files may carry.
pub fn parse(d: &[u8], all: &[Value]) -> Result<(String, Values)> {
    ensure!(d.len() < 1 << 20, "the file is too large to hold settings");
    let v: Value = serde_json::from_slice(d).map_err(|e| anyhow!("it is not a file of settings ({e})"))?;
    ensure!(v[MARK].is_number(), "it is not a file of settings");
    let values = v["values"].as_object().context("there are no values in it")?.clone();
    for k in values.keys() {
        let d = all.iter().find(|d| d["id"] == *k).with_context(|| {
            let near = nearest(k, all.iter().filter_map(|v| v["id"].as_str()));
            format!("it has a setting '{k}' that does not exist here{}", if near.is_empty() { String::new() } else { format!(" (did you mean {}?)", near.join(", ")) })
        })?;
        ensure!(d["consent"] != true, "it has the setting '{k}', which is decided on each Mac and never comes from a file");
    }
    Ok((v["name"].as_str().unwrap_or("").to_string(), values))
}
pub fn read(p: &Path, all: &[Value]) -> Result<(String, Values)> {
    let d = pn_base::bounded::read(p, pn_base::bounded::DOCUMENT).map_err(|e| anyhow!("{}: {}", p.display(), pn_engine::walk::why(&e)))?;
    let (name, v) = parse(&d, all).map_err(|e| anyhow!("{}: {e:#}; nothing was changed", p.display()))?;
    Ok((if name.trim().is_empty() { file_stem(&p.to_string_lossy()).to_string() } else { name }, v))
}
/// What is kept, by name.
pub fn list(all: &[Value]) -> Vec<Preset> {
    let mut v: Vec<Preset> = std::fs::read_dir(folder())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == EXT))
        .map(|path| {
            let own = std::fs::read(&path).map_err(|e| anyhow!("{}", pn_engine::walk::why(&e))).and_then(|d| parse(&d, all));
            let stem = file_stem(&path.to_string_lossy()).to_string();
            match own {
                Ok((n, v)) => Preset { name: if n.trim().is_empty() { stem } else { n }, path, values: Ok(v) },
                Err(e) => Preset { name: stem, path, values: Err(format!("{e:#}")) },
            }
        })
        .collect();
    v.sort_by(|a, b| pn_engine::files::natural_cmp(&a.name, &b.name));
    v
}
pub fn find(name: &str, all: &[Value]) -> Result<Preset> {
    let mut v = list(all);
    match v.iter().position(|p| p.name.eq_ignore_ascii_case(name.trim())) {
        Some(i) => Ok(v.swap_remove(i)),
        None => bail!("there is no preset '{name}'. Presets: {}", if v.is_empty() { "none".into() } else { v.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ") }),
    }
}
/// Keeps values under a name; one that is taken is replaced only when that is said.
pub fn keep(name: &str, values: &Values, replace: bool, all: &[Value]) -> Result<PathBuf> {
    let there = list(all).into_iter().find(|p| p.name.eq_ignore_ascii_case(name.trim()));
    ensure!(there.is_none() || replace, "there is a preset '{}' already: overwrite=true replaces it", name.trim());
    let mut to = match there {
        Some(p) => p.path,
        None => file(name)?,
    };
    // another name that makes the same file name
    let mut n = 2;
    while !replace && to.exists() {
        to = file(&format!("{} {n}", name.trim()))?;
        n += 1;
    }
    std::fs::create_dir_all(folder())?;
    write_own(&to, &bytes(name.trim(), values), Taken::said(replace))?;
    Ok(to)
}
/// What this Mac cannot take from a file: audio devices that are not connected, channels that the one here has not. The rest is judged by the table of settings.
pub fn split(mut values: Values, all: &[Value]) -> (Values, Values) {
    let mut left = Values::new();
    let here = |id: &str, v: &Value| all.iter().find(|d| d["id"] == id).and_then(|d| d["choices"].as_array()).is_none_or(|c| c.contains(v));
    for (id, why) in [("audio_device", "is not connected here"), ("audio_input", "is not connected here"), ("audio_outputs", "are not channels of the device here")] {
        if let Some(v) = values.get(id).filter(|v| !here(id, v)).cloned() {
            values.remove(id);
            left.insert(id.into(), json!(format!("{} {why}", v.as_str().unwrap_or("it"))));
        }
    }
    (values, left)
}
pub(super) fn shown(all: &[Value]) -> Value {
    let now = portable(all);
    let v: Vec<Value> = list(all)
        .iter()
        .map(|p| match &p.values {
            Ok(v) => json!({"name": p.name, "file": p.path, "settings": v.len(), "differs": v.iter().filter(|(k, x)| now.get(*k) != Some(*x)).map(|(k, _)| k).collect::<Vec<_>>()}),
            Err(e) => json!({"name": p.name, "file": p.path, "unreadable": e}),
        })
        .collect();
    json!({"presets": v})
}
