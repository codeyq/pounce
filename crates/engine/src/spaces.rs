//! Colour spaces of one's own in the user library (cm-custom-spaces): one file each, shared by the application, the CLI and agents, read when Pounce starts.
//! A file is what `color_manage op=register` takes, and can be given to somebody else. A project that uses one carries its definition (`pn_model::own_spaces`).
use pn_base::*;
use parking_lot::Mutex;
use pn_color::own::{Curve, Own, curve_of_luts, plain};
use pn_color::{Category, Lut, Xy};
use pn_model::own_spaces::{self, Beside, OwnSpace};
use pn_model::Project;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const EXT: &str = "pouncespace";
/// What such a file says it is.
const MARK: &str = "pounce_color_space";
pub fn folder() -> PathBuf {
    support_dir().join(FOLDER)
}
const FOLDER: &str = "Color Spaces";
pub fn file_of(id: &str) -> PathBuf {
    folder().join(format!("{id}.{EXT}"))
}
fn num(m: &Map<String, Value>, k: &str) -> Result<f64> {
    m.get(k).and_then(Value::as_f64).with_context(|| format!("{k} must be a number"))
}
fn only(m: &Map<String, Value>, what: &str, known: &[&str]) -> Result<()> {
    for k in m.keys() {
        ensure!(known.contains(&k.as_str()), "{what} has no '{k}': {}", known.join(", "));
    }
    Ok(())
}
fn xy(v: &Value, what: &str) -> Result<Xy> {
    if let Some(s) = v.as_str() {
        return Ok(match s.to_ascii_lowercase().as_str() {
            "d65" => pn_color::D65,
            "d60" => pn_color::D60,
            "d50" => (0.3457, 0.3585),
            "dci" => pn_color::DCI,
            _ => bail!("{what}: '{s}' is no white point: D65, D60, D50, DCI or [x, y]"),
        });
    }
    let l = v.as_array().filter(|l| l.len() == 2).with_context(|| format!("{what} is [x, y]"))?;
    Ok((l[0].as_f64().with_context(|| format!("{what} is [x, y]"))?, l[1].as_f64().with_context(|| format!("{what} is [x, y]"))?))
}
/// A space that is written down; what its LUTs were, if it has a pair. `read`: where a relative name of a file is looked for.
pub fn parse(v: &Value, dir: Option<&Path>) -> Result<(Own, Value)> {
    let m = v.as_object().context("a colour space is an object: {id, name, primaries, white, curve | luts}")?;
    only(m, "a colour space", &["id", "name", "primaries", "white", "curve", "luts", "kind", "clip", MARK])?;
    let text = |k: &str| m.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let id = text("id");
    ensure!(!id.is_empty(), "a colour space has an id");
    let name = if text("name").is_empty() { id.clone() } else { text("name") };
    // the gamut: three chromaticities and a white, or that of a space
    let (primaries, white) = match m.get("primaries") {
        Some(Value::String(s)) => {
            let d = pn_color::find_space(s).with_context(|| format!("primaries: '{s}' is no colour space; give [[x, y], [x, y], [x, y]] for red, green and blue"))?;
            let (r, g, b, w) = d.space.gamut.primaries();
            ensure!(d.space.gamut != pn_color::Gamut::DLogM, "primaries: those of {} are an approximation; give the numbers", d.name);
            ([r, g, b], Some(w))
        }
        Some(Value::Array(l)) if l.len() == 3 => ([xy(&l[0], "red")?, xy(&l[1], "green")?, xy(&l[2], "blue")?], None),
        _ => bail!("primaries are [[x, y], [x, y], [x, y]] for red, green and blue, or the id of a space"),
    };
    let white = match (m.get("white"), white) {
        (Some(v), _) => xy(v, "white")?,
        (None, Some(w)) => w,
        (None, None) => bail!("white is [x, y] or D65, D60, D50, DCI"),
    };
    ensure!(m.contains_key("curve") != m.contains_key("luts"), "a colour space has either a curve or luts {{to_linear, from_linear}}");
    let mut said = json!({});
    let curve = match m.get("curve") {
        None => {
            let l = m["luts"].as_object().context("luts are {to_linear, from_linear}")?;
            only(l, "luts", &["to_linear", "from_linear"])?;
            let load = |k: &str| -> Result<Lut> {
                let p = l.get(k).and_then(Value::as_str).with_context(|| format!("luts: {k} is a file"))?;
                let p = PathBuf::from(p);
                let p = if p.is_relative() { dir.with_context(|| format!("luts: {k} is an absolute path"))?.join(p) } else { p };
                Lut::load(&p).with_context(|| format!("luts: {k}"))
            };
            let (c, far) = curve_of_luts(&load("to_linear")?, &load("from_linear")?)?;
            said["fit_error"] = json!((far * 1e6).round() / 1e6);
            c
        }
        Some(Value::String(s)) if s == "linear" => Curve::Linear,
        Some(Value::String(s)) => {
            let d = pn_color::find_space(s).with_context(|| format!("curve: '{s}' is no colour space"))?;
            of_space(d.space.tf).with_context(|| format!("curve: that of {} is none of these: a power, a line and a power, a line and a logarithm", d.name))?
        }
        Some(Value::Object(c)) if c.contains_key("log") => {
            only(c, "curve", &["log"])?;
            let l = c["log"].as_object().context("log is {a, b, c, d, e, f, cut, base}")?;
            only(l, "log", &["a", "b", "c", "d", "e", "f", "cut", "base"])?;
            let base = match l.get("base") {
                None => 10.0,
                Some(Value::String(s)) if s == "e" => std::f64::consts::E,
                Some(v) => v.as_f64().filter(|b| *b > 1.0 && b.is_finite()).context("base is above 1: 10, 2 or \"e\"")?,
            };
            Curve::Log { a: num(l, "a")?, b: num(l, "b")?, c: num(l, "c")? / base.log2(), d: num(l, "d")?, e: num(l, "e")?, f: num(l, "f")?, cut: num(l, "cut")? }
        }
        Some(Value::Object(c)) => {
            only(c, "curve", &["gamma", "offset", "slope", "cut"])?;
            let gamma = num(c, "gamma")?;
            match c.len() {
                1 => Curve::Gamma(gamma),
                _ => Curve::Piecewise { gamma, offset: num(c, "offset")?, slope: num(c, "slope")?, cut: num(c, "cut")? },
            }
        }
        _ => bail!("curve is linear, the id of a space, {{gamma}}, {{gamma, offset, slope, cut}} or {{log: {{a, b, c, d, e, f, cut, base}}}}"),
    };
    let log = matches!(curve, Curve::Log { .. });
    let cat = match m.get("kind").map(|k| k.as_str().unwrap_or("")) {
        None if log => Category::Camera,
        None if curve == Curve::Linear => Category::Linear,
        None => Category::Display,
        Some("camera") => Category::Camera,
        Some("working") => Category::Working,
        Some("display") => Category::Display,
        Some("linear") => Category::Linear,
        Some(k) => bail!("kind is camera, working, display or linear, not '{k}'"),
    };
    let clip = m.get("clip").map(|c| c.as_f64().context("clip must be a number")).transpose()?;
    let scene = cat != Category::Display;
    let own = Own { id, name, primaries, white, curve, scene, cat, clip };
    own.check()?;
    Ok((own, said))
}
/// The curve of a space, when it is of the families.
fn of_space(t: pn_color::Transfer) -> Option<Curve> {
    let p = t.params();
    let k = p.k.map(|v| v as f64);
    Some(match p.kind {
        pn_color::TF_LINEAR => Curve::Linear,
        pn_color::TF_GAMMA => Curve::Gamma(k[0]),
        pn_color::TF_PIECEWISE => Curve::Piecewise { gamma: k[0], offset: k[2], slope: k[3], cut: k[4] },
        pn_color::TF_LOGLIN => Curve::Log { a: k[0], b: k[1], c: k[2], d: k[3], e: k[4], f: k[5], cut: k[6] },
        _ => return None,
    })
}
/// A space as it is written.
pub fn json_of(o: &Own) -> Value {
    let p = |x: Xy| json!([x.0, x.1]);
    let curve = match o.curve {
        Curve::Linear => json!("linear"),
        Curve::Gamma(g) => json!({"gamma": g}),
        Curve::Piecewise { gamma, offset, slope, cut } => json!({"gamma": gamma, "offset": offset, "slope": slope, "cut": cut}),
        Curve::Log { a, b, c, d, e, f, cut } => json!({"log": {"a": a, "b": b, "c": c, "d": d, "e": e, "f": f, "cut": cut, "base": 2}}),
    };
    let kind = match o.cat {
        Category::Camera => "camera",
        Category::Working => "working",
        Category::Display => "display",
        Category::Linear => "linear",
    };
    let mut v = json!({MARK: 1, "id": o.id, "name": o.name, "primaries": o.primaries.map(p), "white": p(o.white), "curve": curve, "kind": kind});
    if let Some(c) = o.clip {
        v["clip"] = json!(c)
    }
    v
}
/// What a file says.
pub fn read(path: &Path) -> Result<(Own, Value)> {
    let d = std::fs::metadata(path).with_context(|| format!("there is no file {}", path.display()))?;
    ensure!(d.is_file() && d.len() < 1 << 20, "{} is no colour space", path.display());
    let v: Value = serde_json::from_slice(&pn_base::bounded::read(path, 1 << 20)?).with_context(|| format!("{} is no JSON", path.display()))?;
    parse(&v, path.parent())
}
/// What a folder of the library holds.
#[derive(Clone, Default)]
pub struct Library {
    pub spaces: Vec<Own>,
    /// (file, why it is none).
    pub broken: Vec<(String, String)>,
    /// Their names with their marks.
    pub names: Arc<[String]>,
}
type Stamp = Vec<(PathBuf, Option<std::time::SystemTime>, u64)>;
/// What was read last: where, when the folder itself was changed last (nanoseconds since 1970; 0: it is not there), what lay in it, the library.
static READ: Mutex<Option<(PathBuf, i128, Stamp, Arc<Library>)>> = Mutex::new(None);
/// When something was put into the folder, taken out or renamed, or it was let in or shut. What lies in it may change without it.
fn touched(dir: &Path) -> i128 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(dir).map_or(0, |m| m.ctime() as i128 * 1_000_000_000 + m.ctime_nsec() as i128)
}
#[cfg(test)]
thread_local!(static LISTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });
fn stamp(dir: &Path) -> Stamp {
    #[cfg(test)]
    LISTED.set(LISTED.get() + 1);
    let mut v: Stamp = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == EXT) && !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| (e.path(), e.metadata().and_then(|m| m.modified()).ok(), e.metadata().map_or(0, |m| m.len())))
        .collect();
    v.sort();
    v
}
/// The library as it is now; what it holds is known from then on.
pub fn library() -> Arc<Library> {
    // only looked at, by every call that is not a person's
    let dir = support_path().join(FOLDER);
    let at = touched(&dir);
    let mut g = READ.lock();
    // nearly everybody has none: nothing can have come into a folder that nobody touched
    if let Some((.., l)) = g.as_ref().filter(|x| x.0 == dir && x.1 == at && x.2.is_empty()) {
        return l.clone();
    }
    let now = stamp(&dir);
    if let Some(x) = g.as_mut().filter(|x| x.0 == dir && x.2 == now) {
        x.1 = at;
        return x.3.clone();
    }
    let mut l = Library::default();
    for (f, ..) in &now {
        match read(f).and_then(|(o, _)| o.known().map(|_| o)) {
            Ok(o) if file_of(&o.id) == *f => l.spaces.push(o),
            Ok(o) => l.broken.push((file(f), format!("it holds '{}': a file is called as its space", o.id))),
            Err(e) => l.broken.push((file(f), format!("{e:#}"))),
        }
    }
    l.names = l.spaces.iter().map(Own::marked).collect();
    let l = Arc::new(l);
    *g = Some((dir, at, now, l.clone()));
    l
}
fn file(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
/// Into the library, as it is called. What is there under the name is another one: refused, unless `over` (then it is kept aside).
pub fn register(o: &Own, over: bool) -> Result<()> {
    o.check()?;
    o.known()?;
    let f = file_of(&o.id);
    if f.exists() {
        match read(&f) {
            Ok((x, _)) if x == *o => return Ok(()),
            _ if over => aside(&f)?,
            _ => bail!("the library has a space '{}' that is another one: unregister it first, or give this one another id", o.id),
        }
    }
    std::fs::create_dir_all(folder()).with_context(|| format!("cannot make {}", folder().display()))?;
    // (what had the name is aside: another one that came since stays)
    write_own(&f, &serde_json::to_vec_pretty(&json_of(o))?, Taken::Fail).with_context(|| format!("cannot write {}", f.display()))?;
    library();
    Ok(())
}
/// Kept, as everything that a person made.
fn aside(f: &Path) -> Result<()> {
    let dir = folder().join("Removed");
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot make {}", dir.display()))?;
    let to = crate::job::free_path(&dir.join(f.file_name().unwrap_or_default()));
    sys::rename_new(f, &to).with_context(|| format!("cannot remove {}", f.display()))
}
/// Out of the library. Projects that use it carry it.
pub fn remove(id: &str) -> Result<()> {
    let f = file_of(plain(id));
    ensure!(f.exists(), "the library has no colour space '{id}'");
    aside(&f)?;
    library();
    Ok(())
}
/// The definition that a name in a project stands for.
fn definition(id: &str) -> Option<Value> {
    pn_color::own::own_space(id).map(json_of)
}
/// A name with its mark, where it is known.
fn marked(id: &str) -> Option<String> {
    pn_color::find_space(id).filter(|d| pn_color::delivered(d.id).is_none()).map(|d| d.id.to_string())
}
fn take(s: &OwnSpace) -> Beside {
    let known = || -> Result<()> {
        let (o, _) = parse(&s.def, None)?;
        ensure!(o.marked() == s.id, "it is another one than its name says");
        o.known().map(|_| ())
    };
    if let Err(e) = known() {
        return Beside::Bad(format!("{e:#}"));
    }
    match library().spaces.iter().find(|o| o.id == plain(&s.id)) {
        None => Beside::Nothing,
        Some(o) if o.marked() == s.id => Beside::Same,
        Some(_) => Beside::Other,
    }
}
/// The model learns from here what is known of them.
pub(crate) fn connect() {
    own_spaces::connect(own_spaces::Known { any: pn_color::own::any, marked, definition, take });
    for (f, why) in &library().broken {
        logw!("color", "{f}: {why}");
    }
}
/// The library as it was read last: the window never waits for a disk. What this process writes is read again.
fn read_last() -> Arc<Library> {
    let dir = support_path().join(FOLDER);
    if let Some(x) = READ.lock().as_ref().filter(|x| x.0 == dir) {
        return x.3.clone();
    }
    library()
}
/// The names that are meant while a project is worked on: its own, then those of the library. `look`: as it lies on the disk now.
pub fn names(p: &Project, look: bool) -> Arc<[String]> {
    let l = if look { library() } else { read_last() };
    if p.spaces.is_empty() {
        return l.names.clone();
    }
    p.spaces.iter().map(|s| s.id.clone()).chain(l.names.iter().cloned()).collect()
}
/// The spaces of a project that the library has not, by the names that people use: (name, the library has another one). Asks no disk.
pub fn not_in_library(p: &Project) -> Vec<(String, bool)> {
    if p.spaces.is_empty() {
        return vec![];
    }
    let l = read_last();
    let there = |id: &str| l.names.iter().any(|n| n == id);
    p.spaces.iter().filter(|s| !there(&s.id)).map(|s| (plain(&s.id).to_string(), l.spaces.iter().any(|o| o.id == plain(&s.id)))).collect()
}
/// Of a space that a project carries: what the library has under its name.
pub fn beside(s: &OwnSpace) -> Beside {
    take(s)
}
#[cfg(test)]
mod tests {
    use super::*;
    /// What lies in an empty folder is asked of it again only when the folder was touched, and whatever comes or goes is known at the next look.
    #[test]
    fn an_empty_library_is_not_listed_twice() {
        let _home = Home::new();
        assert!(library().broken.is_empty() && library().spaces.is_empty());
        // (another test of this process may have read another folder meanwhile)
        let quiet = |n: usize| {
            (0..n).any(|_| {
                let before = LISTED.get();
                (0..4).for_each(|_| drop(library()));
                LISTED.get() == before
            })
        };
        assert!(quiet(50), "nothing was touched, and the folder that is not there was listed again");
        let f = folder().join(format!("none.{EXT}"));
        std::fs::create_dir_all(folder()).unwrap();
        assert!(library().broken.is_empty());
        assert!(quiet(50), "an empty folder was listed again");
        std::fs::write(&f, "{").unwrap();
        assert_eq!(library().broken.len(), 1, "a file that came is not known");
        std::fs::write(&f, "[]").unwrap();
        assert_eq!(library().broken.len(), 1);
        std::fs::remove_file(&f).unwrap();
        assert!(library().broken.is_empty(), "a file that went is still known");
        assert!(quiet(50));
    }
}
