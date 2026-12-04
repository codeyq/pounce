//! OpenColorIO configurations, versions 1 and 2: their colour spaces, displays, views, looks, and transforms of files and CDL, as a list of steps that is the
//! same on the CPU (`Chain::apply`) and in the shader (`Chain::code`).
//!
//! The format and what each transform does: OpenColorIO 2.5.0 (BSD-3-Clause, Copyright Contributors to the OpenColorIO Project), its documentation
//! (Config syntax, Transforms) and src/OpenColorIO. The numbers it is held to: tests/ocio.rs. What is not read is refused by its name, never passed over.
//!
//! A configuration is a stranger's: it reads files only that lie in its own folder, in folders that its search path names inside of that, and knows the
//! variables that it sets itself and none of the process.
mod archive;
mod builtin;
pub mod configs;
mod files;
mod grading;
mod hue;
mod ops;
mod tone;
mod yaml;
use crate::clf::{self, Curve};
pub use ops::{Bend, Op, Piece, V};
use ops::{Fixed, Spline, fewer, inverted};
use pn_base::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use yaml::{Kind, Node};

/// Steps of one transform, at most; transforms inside of each other; bytes of tables of one transform and of one file.
/// It says already which line of the configuration it is about.
fn placed(e: &AnyError) -> bool {
    const LINE: &str = "line ";
    e.to_string().starts_with(LINE)
}
const STEPS: usize = 400;
const DEEP: usize = 24;
const TABLES: usize = 96 << 20;
const FILE: u64 = 64 << 20;

#[derive(Clone, Debug)]
pub struct Space {
    pub name: String,
    pub family: String,
    pub aliases: Vec<String>,
    pub categories: Vec<String>,
    pub encoding: String,
    pub description: String,
    pub group: String,
    pub data: bool,
    /// Its reference is light of a display.
    pub display: bool,
    to: Option<Node>,
    from: Option<Node>,
}
#[derive(Clone, Debug)]
struct Way {
    name: String,
    /// Between scenes and displays; else between displays.
    scene: bool,
    to: Option<Node>,
    from: Option<Node>,
}
#[derive(Clone, Debug)]
pub struct Look {
    pub name: String,
    pub space: String,
    pub description: String,
    forward: Option<Node>,
    back: Option<Node>,
}
#[derive(Clone, Debug)]
pub struct View {
    pub name: String,
    pub space: String,
    pub way: String,
    pub looks: String,
    pub description: String,
}
#[derive(Clone, Debug)]
pub struct Display {
    pub name: String,
    pub views: Vec<View>,
}
#[derive(Clone, Debug)]
struct Named {
    name: String,
    aliases: Vec<String>,
    forward: Option<Node>,
    back: Option<Node>,
}
#[derive(Clone, Debug)]
pub struct Config {
    pub version: (u32, u32),
    pub name: String,
    pub description: String,
    pub spaces: Vec<Space>,
    pub looks: Vec<Look>,
    pub displays: Vec<Display>,
    pub roles: BTreeMap<String, String>,
    /// Displays and views as they are offered, where the configuration says.
    pub active_displays: Vec<String>,
    pub active_views: Vec<String>,
    pub inactive: Vec<String>,
    ways: Vec<Way>,
    named: Vec<Named>,
    default_way: String,
    env: BTreeMap<String, String>,
    search: Vec<String>,
    home: Home,
}
/// Where the files of a configuration are.
#[derive(Clone, Debug)]
enum Home {
    /// The folder of its file: files are read in it and below it alone.
    Folder(PathBuf),
    /// An archive (.ocioz), and where it lies.
    Archive(archive::Archive, PathBuf),
    /// One that is built in (`ocio://`): it has no files.
    Builtin,
}
/// A file that a transform names.
enum Found {
    Disk(PathBuf),
    Inside(String),
}
/// A transform, ready to be made.
#[derive(Clone, Debug, Default)]
pub struct Chain {
    pub ops: Vec<Op>,
}
impl Chain {
    pub fn apply(&self, v: V) -> V {
        self.ops.iter().fold(v, |v, o| o.apply(v))
    }
    pub fn inverse(&self) -> Result<Chain> {
        Ok(Chain { ops: inverted(&self.ops)? })
    }
    pub fn then(mut self, o: Chain) -> Chain {
        self.ops.extend(o.ops);
        Chain { ops: fewer(self.ops) }
    }
    /// A matrix as the only step.
    pub fn matrix(m: crate::Mat3) -> Chain {
        Chain { ops: fewer(vec![builtin::matrix(m)]) }
    }
    pub fn identity(&self) -> bool {
        self.ops.is_empty()
    }
    /// What the shader reads, and what of ACES 2.0 it reads beside it (with whether it is the way back).
    #[allow(clippy::type_complexity)]
    pub fn code(&self) -> Result<(Vec<f32>, Vec<(Arc<crate::aces2::Aces2>, bool)>)> {
        ops::code(&self.ops)
    }
}
/// A CDL as a step: `asc` holds it between 0 and 1.
pub fn cdl(slope: V, offset: V, power: V, sat: f64, asc: bool) -> Result<Chain> {
    ensure!(slope.iter().chain(&offset).chain(&power).chain([&sat]).all(|x| x.is_finite()) && power.iter().all(|p| *p > 0.0) && sat >= 0.0 && slope.iter().all(|s| *s >= 0.0), "a CDL has a slope of 0 or more, a power above 0 and a saturation of 0 or more");
    Ok(Chain { ops: fewer(vec![Op::Cdl { slope, offset, power, sat, clamp: asc, back: false }]) })
}
fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}
fn text(n: &Node, key: &str) -> String {
    n.get(key).and_then(Node::text).unwrap_or("").trim().to_string()
}
fn texts(n: &Node, key: &str) -> Vec<String> {
    match n.get(key).map(|n| &n.kind) {
        Some(Kind::List(v)) => v.iter().filter_map(Node::text).map(str::to_string).collect(),
        Some(Kind::Text(s)) => s.split([',', ':']).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
        _ => vec![],
    }
}
fn number(n: &Node) -> Result<f64> {
    n.text().and_then(|t| t.trim().parse::<f64>().ok()).filter(|x| x.is_finite()).with_context(|| format!("line {}: a number is expected", n.line))
}
fn num(n: &Node, key: &str, or: f64) -> Result<f64> {
    n.get(key).map_or(Ok(or), number)
}
fn nums(n: &Node, key: &str) -> Result<Option<Vec<f64>>> {
    n.get(key).map(|v| v.list().iter().map(number).collect()).transpose()
}
/// One number for all channels, or one for each (a fourth is alpha's).
fn three(n: &Node, key: &str, or: f64) -> Result<V> {
    let Some(v) = n.get(key) else { return Ok([or; 3]) };
    if v.text().is_some() {
        return Ok([number(v)?; 3]);
    }
    let v: Vec<f64> = v.list().iter().map(number).collect::<Result<_>>()?;
    match v[..] {
        [r, g, b] | [r, g, b, _] => Ok([r, g, b]),
        _ => bail!("line {}: {key} has {} numbers", n.line, v.len()),
    }
}
fn flag(n: &Node, key: &str) -> bool {
    matches!(text(n, key).to_ascii_lowercase().as_str(), "true" | "yes" | "1")
}
/// What a transform may say; anything else is refused.
fn only(n: &Node, keys: &[&str]) -> Result<()> {
    for (k, _) in n.map() {
        ensure!(keys.contains(&k.as_str()) || matches!(k.as_str(), "direction" | "name" | "metadata"), "line {}: {} has no '{k}'", n.line, n.tag)
    }
    Ok(())
}
impl Config {
    /// The files that the FileTransforms of its spaces, looks, view transforms and named transforms name, as they are written.
    fn named_files(&self) -> BTreeSet<String> {
        fn named(n: &Node, out: &mut BTreeSet<String>) {
            if n.tag == "FileTransform" && let Some(s) = n.get("src").and_then(Node::text) {
                out.insert(s.into());
            }
            n.map().iter().map(|x| &x.1).chain(n.list()).for_each(|c| named(c, out))
        }
        let mut all = BTreeSet::new();
        let nodes = self.spaces.iter().flat_map(|s| [&s.to, &s.from]).chain(self.looks.iter().flat_map(|l| [&l.forward, &l.back]));
        let nodes = nodes.chain(self.ways.iter().flat_map(|w| [&w.to, &w.from])).chain(self.named.iter().flat_map(|n| [&n.forward, &n.back]));
        nodes.flatten().for_each(|n| named(n, &mut all));
        all
    }
    /// Every file that its transforms name and that is there.
    pub fn files(&self) -> Vec<PathBuf> {
        let found: BTreeSet<PathBuf> = self.named_files().iter().filter_map(|s| self.file_named(s).ok()).collect();
        found.into_iter().collect()
    }
    /// The files that are read from its search path now where a file of the same name lies in the folder of the configuration as well, which Pounce read
    /// first before it looked as OpenColorIO does (Context.cpp: where there is a search path, its folders alone): of each the name as the configuration
    /// writes it, the file read now, and the file that was read before. Of a FileTransform of any space, look, view transform or named transform; none of a
    /// configuration without a search path, in an archive or built in. It asks the disk where files are (stat calls) and reads none.
    pub fn moved_by_search_path(&self) -> Vec<(String, PathBuf, PathBuf)> {
        let Home::Folder(dir) = &self.home else { return vec![] };
        let Ok(home) = std::fs::canonicalize(dir) else { return vec![] };
        if self.search.is_empty() {
            return vec![];
        }
        let b = Build { c: self, deep: Default::default() };
        let moved = |src: String| {
            let Found::Disk(now) = b.path(&src).ok()? else { return None };
            // (before: the folder of the configuration first, with what the variables of the configuration stand for, and nothing outside of it)
            let before = std::fs::canonicalize(dir.join(b.named_by(&src).ok()?)).ok().filter(|p| p.starts_with(&home) && p.is_file())?;
            (before != now).then_some((src, now, before))
        };
        self.named_files().into_iter().filter_map(moved).collect()
    }
    /// A configuration by what a project calls it: its file (`config.ocio`), an archive (`.ocioz`), or one that is built in (`ocio://name`).
    pub fn open(name: &str) -> Result<Config> {
        if name.starts_with(configs::SCHEME) {
            let (n, text) = configs::named(name)?;
            return Config::parse_in(text, Home::Builtin).with_context(|| format!("{}{n}", configs::SCHEME));
        }
        let path = Path::new(name);
        if file_ext(name) == "ocioz" {
            let (a, text) = archive::Archive::open(path)?;
            return Config::parse_in(&text, Home::Archive(a, path.to_path_buf())).with_context(|| format!("{}", path.display()));
        }
        Config::load(path)
    }
    /// It is built in: it has no file.
    pub fn built_in(&self) -> bool {
        matches!(self.home, Home::Builtin)
    }
    /// The file that a name of it stands for.
    /// (Of an archive: the archive.)
    pub fn file_named(&self, name: &str) -> Result<PathBuf> {
        match (Build { c: self, deep: Default::default() }.path(name)?, &self.home) {
            (Found::Disk(p), _) => Ok(p),
            (Found::Inside(_), Home::Archive(_, p)) => Ok(p.clone()),
            (Found::Inside(_), _) => bail!("'{name}' is not there"),
        }
    }
    pub fn load(path: &Path) -> Result<Config> {
        ensure!(path.is_file(), "there is no file {}", path.display());
        let len = std::fs::metadata(path)?.len();
        ensure!(len <= yaml::BYTES as u64, "{} has {len} bytes, at most {} are read", path.display(), yaml::BYTES);
        let raw = pn_base::bounded::read(path, yaml::BYTES as u64)?;
        let t = std::str::from_utf8(&raw).map_err(|_| anyhow!("{} is no text in UTF-8", path.display()))?;
        Config::parse(t, path.parent().unwrap_or(Path::new("."))).with_context(|| format!("{}", path.display()))
    }
    /// `dir`: where it lies, and the only place where files of it are looked for.
    pub fn parse(t: &str, dir: &Path) -> Result<Config> {
        Config::parse_in(t, Home::Folder(dir.to_path_buf()))
    }
    fn parse_in(t: &str, home: Home) -> Result<Config> {
        let n = yaml::parse(t)?;
        let v = n.get("ocio_profile_version").and_then(Node::text).context("it is no OpenColorIO configuration: ocio_profile_version is missing")?;
        let (a, b) = v.split_once('.').unwrap_or((v, "0"));
        let version = a.trim().parse().ok().zip(b.trim().parse().ok()).with_context(|| format!("ocio_profile_version: '{v}' is no version"))?;
        ensure!(matches!(version.0, 1 | 2), "a configuration of version {v}: 1 and 2 are read");
        let tagged = |key: &str, tag: &str| -> Result<Vec<Node>> {
            let l = n.get(key).map(|n| n.list().to_vec()).unwrap_or_default();
            for x in &l {
                ensure!(x.tag == tag, "line {}: '{}' stands among the {key}", x.line, x.tag)
            }
            Ok(l)
        };
        let space = |n: &Node, display: bool| -> Result<Space> {
            let name = text(n, "name");
            ensure!(!name.is_empty(), "line {}: a colour space has no name", n.line);
            let (to, from) = if display { ("to_display_reference", "from_display_reference") } else { ("to_scene_reference", "from_scene_reference") };
            let get = |a: &str, b: &str| n.get(a).or_else(|| n.get(b)).filter(|n| n.kind != Kind::None || !n.tag.is_empty()).cloned();
            Ok(Space { name, family: text(n, "family"), aliases: texts(n, "aliases"), categories: texts(n, "categories"), encoding: text(n, "encoding"), description: text(n, "description"), group: text(n, "equalitygroup"), data: flag(n, "isdata"), display, to: get(to, if display { to } else { "to_reference" }), from: get(from, if display { from } else { "from_reference" }) })
        };
        let mut spaces = tagged("colorspaces", "ColorSpace")?.iter().map(|n| space(n, false)).collect::<Result<Vec<_>>>()?;
        for x in tagged("display_colorspaces", "ColorSpace")? {
            spaces.push(space(&x, true)?)
        }
        ensure!(!spaces.is_empty(), "it has no colour space");
        let named = tagged("named_transforms", "NamedTransform")?.iter().map(|n| Named { name: text(n, "name"), aliases: texts(n, "aliases"), forward: n.get("transform").cloned(), back: n.get("inverse_transform").cloned() }).collect();
        let ways = tagged("view_transforms", "ViewTransform")?.iter().map(|n| {
            let get = |k: &str| n.get(k).cloned();
            let display = get("to_display_reference").is_some() || get("from_display_reference").is_some();
            Way { name: text(n, "name"), scene: !display, to: get("to_scene_reference").or_else(|| get("to_display_reference")), from: get("from_scene_reference").or_else(|| get("from_display_reference")) }
        }).collect();
        let looks = tagged("looks", "Look")?.iter().map(|n| Look { name: text(n, "name"), space: text(n, "process_space"), description: text(n, "description"), forward: n.get("transform").cloned(), back: n.get("inverse_transform").cloned() }).collect();
        let view = |n: &Node| View {
            name: text(n, "name"),
            space: Some(text(n, "display_colorspace")).filter(|s| !s.is_empty()).unwrap_or_else(|| text(n, "colorspace")),
            way: text(n, "view_transform"),
            looks: text(n, "looks"),
            description: text(n, "description"),
        };
        let shared: Vec<View> = tagged("shared_views", "View")?.iter().map(view).collect();
        let mut displays: Vec<Display> = vec![];
        for (name, d) in n.get("displays").map(Node::map).unwrap_or_default() {
            let mut views = vec![];
            for x in d.list() {
                match x.tag.as_str() {
                    "View" => views.push(view(x)),
                    "Views" => {
                        for s in x.list().iter().filter_map(Node::text) {
                            views.push(shared.iter().find(|v| same(&v.name, s)).cloned().with_context(|| format!("line {}: there is no shared view '{s}'", x.line))?)
                        }
                    }
                    t => bail!("line {}: '{t}' stands among the views of {name}", x.line),
                }
            }
            displays.push(Display { name: name.clone(), views })
        }
        // (what it is called here is the variable's own value)
        let env = n.get("environment").map(Node::map).unwrap_or_default().iter().filter_map(|(k, v)| Some((k.clone(), v.text()?.to_string()))).collect();
        let search = match n.get("search_path").map(|n| &n.kind) {
            Some(Kind::Text(s)) => s.split(':').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            Some(Kind::List(v)) => v.iter().filter_map(Node::text).map(str::to_string).collect(),
            _ => vec![],
        };
        Ok(Config {
            version,
            name: text(&n, "name"),
            description: text(&n, "description"),
            spaces,
            looks,
            displays,
            roles: n.get("roles").map(Node::map).unwrap_or_default().iter().filter_map(|(k, v)| Some((k.to_ascii_lowercase(), v.text()?.to_string()))).collect(),
            active_displays: texts(&n, "active_displays"),
            active_views: texts(&n, "active_views"),
            inactive: texts(&n, "inactive_colorspaces"),
            ways,
            named,
            default_way: text(&n, "default_view_transform"),
            env,
            search,
            home,
        })
    }
    /// A colour space by its name, another name of it, or a role.
    pub fn space(&self, name: &str) -> Option<&Space> {
        let own = |n: &str| self.spaces.iter().find(|s| same(&s.name, n)).or_else(|| self.spaces.iter().find(|s| s.aliases.iter().any(|a| same(a, n))));
        own(name).or_else(|| own(self.roles.get(&name.to_ascii_lowercase())?))
    }
    fn need(&self, name: &str) -> Result<&Space> {
        self.space(name).with_context(|| format!("the configuration has no colour space '{name}'"))
    }
    fn named(&self, name: &str) -> Option<&Named> {
        self.named.iter().find(|x| same(&x.name, name) || x.aliases.iter().any(|a| same(a, name)))
    }
    /// The displays that are offered, in their order.
    pub fn shown_displays(&self) -> Vec<&Display> {
        let of = |n: &String| self.displays.iter().find(|d| same(&d.name, n));
        let v: Vec<&Display> = self.active_displays.iter().filter_map(of).collect();
        if v.is_empty() { self.displays.iter().collect() } else { v }
    }
    /// The views of a display that are offered, in their order.
    pub fn shown_views<'a>(&'a self, d: &'a Display) -> Vec<&'a View> {
        let v: Vec<&View> = self.active_views.iter().filter_map(|n| d.views.iter().find(|v| same(&v.name, n))).collect();
        if v.is_empty() { d.views.iter().collect() } else { v }
    }
    pub fn view(&self, display: &str, view: &str) -> Result<(&Display, &View)> {
        let d = self.displays.iter().find(|d| same(&d.name, display)).with_context(|| format!("the configuration has no display '{display}'; it has {}", self.displays.iter().map(|d| d.name.as_str()).collect::<Vec<_>>().join(", ")))?;
        let v = d.views.iter().find(|v| same(&v.name, view)).with_context(|| format!("the display '{display}' has no view '{view}'; it has {}", d.views.iter().map(|v| v.name.as_str()).collect::<Vec<_>>().join(", ")))?;
        Ok((d, v))
    }
    /// The colour space that the pictures of a view are encoded in.
    pub fn space_of_view<'a>(&'a self, d: &'a Display, v: &'a View) -> Option<&'a Space> {
        self.space(if v.space == "<USE_DISPLAY_NAME>" { &d.name } else { &v.space })
    }
    fn chain(&self, f: impl FnOnce(&Build, &mut Vec<Op>) -> Result<()>) -> Result<Chain> {
        let b = Build { c: self, deep: std::cell::Cell::new(0) };
        let mut ops = vec![];
        f(&b, &mut ops)?;
        Ok(Chain { ops: fewer(ops) })
    }
    /// From one colour space to another.
    pub fn convert(&self, from: &str, to: &str) -> Result<Chain> {
        self.chain(|b, o| b.convert(from, to, o))
    }
    /// What a display shows of a view. `looks` None: those of the view.
    pub fn display(&self, from: &str, display: &str, view: &str, looks: Option<&str>) -> Result<Chain> {
        self.chain(|b, o| b.display(from, display, view, looks, o))
    }
    /// Looks, between two colour spaces.
    pub fn look(&self, from: &str, to: &str, looks: &str) -> Result<Chain> {
        self.chain(|b, o| b.looked(from, looks, o).and_then(|at| b.convert(&at, to, o)))
    }
    /// A file with a LUT, a matrix or a CDL (`id`: which one of the file).
    pub fn file(&self, src: &str, id: &str, interpolation: &str, forward: bool) -> Result<Chain> {
        self.chain(|b, o| b.file(src, id, interpolation, false, forward, o))
    }
    /// The space that light of ACES (AP0) is, and XYZ of D65: what joins a configuration with everything else.
    pub fn interchange(&self) -> Option<&str> {
        ["aces_interchange", "ACES2065-1", "aces2065_1", "ACES - ACES2065-1", "lin_ap0"].into_iter().find_map(|n| self.space(n)).map(|s| s.name.as_str())
    }
    pub fn xyz(&self) -> Option<&str> {
        ["cie_xyz_d65_interchange", "CIE-XYZ-D65", "CIE XYZ-D65 - Display-referred"].into_iter().find_map(|n| self.space(n)).map(|s| s.name.as_str())
    }
}
struct Build<'a> {
    c: &'a Config,
    deep: std::cell::Cell<usize>,
}
type Out<'o> = &'o mut Vec<Op>;
impl Build<'_> {
    /// One inside of another.
    fn within<R>(&self, f: impl FnOnce() -> Result<R>) -> Result<R> {
        self.deep.set(self.deep.get() + 1);
        ensure!(self.deep.get() <= DEEP, "transforms lie more than {DEEP} deep in each other, or lead back to themselves");
        let r = f();
        self.deep.set(self.deep.get() - 1);
        r
    }
    fn add(&self, out: Out, ops: Vec<Op>, forward: bool) -> Result<()> {
        out.extend(if forward { ops } else { inverted(&ops)? });
        ensure!(out.len() <= STEPS, "it has more than {STEPS} steps");
        ensure!(out.iter().map(Op::tables).sum::<usize>() <= TABLES, "its tables have more than {TABLES} bytes");
        Ok(())
    }
    /// Space to its reference, or the way back.
    fn reference(&self, s: &Space, to: bool, out: Out) -> Result<()> {
        let r = match (to, &s.to, &s.from) {
            (true, Some(t), _) => self.transform(t, true, out),
            (true, None, Some(f)) => self.transform(f, false, out),
            (false, _, Some(f)) => self.transform(f, true, out),
            (false, Some(t), None) => self.transform(t, false, out),
            _ => Ok(()),
        };
        r.with_context(|| format!("colour space '{}'", s.name))
    }
    /// Between the references of scenes and of displays.
    fn cross(&self, to_display: bool, out: Out) -> Result<()> {
        let w = self.c.ways.iter().find(|w| w.scene && same(&w.name, &self.c.default_way)).or_else(|| self.c.ways.iter().find(|w| w.scene)).context("it goes from a scene to a display, and the configuration has no view transform for that")?;
        self.way(w, to_display, out)
    }
    fn way(&self, w: &Way, forward: bool, out: Out) -> Result<()> {
        let r = match (forward, &w.from, &w.to) {
            (true, Some(f), _) => self.transform(f, true, out),
            (true, None, Some(t)) => self.transform(t, false, out),
            (false, _, Some(t)) => self.transform(t, true, out),
            (false, Some(f), None) => self.transform(f, false, out),
            _ => Ok(()),
        };
        r.with_context(|| format!("view transform '{}'", w.name))
    }
    fn named(&self, n: &Named, forward: bool, out: Out) -> Result<()> {
        match (forward, &n.forward, &n.back) {
            (true, Some(f), _) => self.transform(f, true, out),
            (true, None, Some(b)) => self.transform(b, false, out),
            (false, _, Some(b)) => self.transform(b, true, out),
            (false, Some(f), None) => self.transform(f, false, out),
            _ => Ok(()),
        }
    }
    fn convert(&self, from: &str, to: &str, out: Out) -> Result<()> {
        self.within(|| {
            // (a named transform is what it does, whatever stands on the other side)
            let (a, b) = (self.c.space(from), self.c.space(to));
            if a.is_none() || b.is_none() {
                let (x, y) = (a.is_none().then(|| self.c.named(from)).flatten(), b.is_none().then(|| self.c.named(to)).flatten());
                ensure!(a.is_some() || x.is_some(), "the configuration has no colour space '{from}'");
                ensure!(b.is_some() || y.is_some(), "the configuration has no colour space '{to}'");
                if let Some(x) = x {
                    self.named(x, true, out)?
                }
                if let Some(y) = y {
                    self.named(y, false, out)?
                }
                return Ok(());
            }
            let (Some(a), Some(b)) = (a, b) else { return Ok(()) };
            if a.data || b.data || same(&a.name, &b.name) || !a.group.is_empty() && a.group == b.group {
                return Ok(());
            }
            self.reference(a, true, out)?;
            if a.display != b.display {
                self.cross(b.display, out)?
            }
            self.reference(b, false, out)
        })
    }
    /// Looks one behind the other; the name of the space that it is in then.
    fn looked(&self, from: &str, looks: &str, out: Out) -> Result<String> {
        let mut why = None;
        // the first way of several that there is
        for option in looks.split('|') {
            let mut ops = vec![];
            let mut at = from.to_string();
            let r = (|| {
                for l in option.split([',', ':']).map(str::trim).filter(|l| !l.is_empty()) {
                    let (forward, name) = match l.strip_prefix('-') {
                        Some(n) => (false, n.trim()),
                        None => (true, l.strip_prefix('+').unwrap_or(l).trim()),
                    };
                    let k = self.c.looks.iter().find(|k| same(&k.name, name)).with_context(|| format!("the configuration has no look '{name}'"))?;
                    if !k.space.is_empty() {
                        self.convert(&at, &k.space, &mut ops)?;
                        at = k.space.clone()
                    }
                    let r = match (forward, &k.forward, &k.back) {
                        (true, Some(f), _) => self.transform(f, true, &mut ops),
                        (true, None, Some(b)) => self.transform(b, false, &mut ops),
                        (false, _, Some(b)) => self.transform(b, true, &mut ops),
                        (false, Some(f), None) => self.transform(f, false, &mut ops),
                        _ => Ok(()),
                    };
                    r.with_context(|| format!("look '{name}'"))?
                }
                Ok(())
            })();
            match r {
                Ok(()) => {
                    self.add(out, ops, true)?;
                    return Ok(at);
                }
                Err(e) => why = why.or(Some(e)),
            }
        }
        Err(why.unwrap_or_else(|| anyhow!("no look is named")))
    }
    fn display(&self, from: &str, display: &str, view: &str, looks: Option<&str>, out: Out) -> Result<()> {
        self.within(|| {
            let (d, v) = self.c.view(display, view)?;
            let src = self.c.need(from)?;
            let looks = looks.unwrap_or(&v.looks);
            let to = if v.space == "<USE_DISPLAY_NAME>" { d.name.as_str() } else { v.space.as_str() };
            if src.data || self.c.space(to).is_some_and(|s| s.data) {
                return Ok(());
            }
            let at = if looks.trim().is_empty() { src.name.clone() } else { self.looked(from, looks, out)? };
            if v.way.is_empty() {
                return self.convert(&at, to, out);
            }
            if let Some(n) = self.c.named(&v.way).filter(|_| !self.c.ways.iter().any(|w| same(&w.name, &v.way))) {
                // (a named transform takes it as it is)
                self.named(n, true, out)?;
                return self.reference(self.c.need(to)?, false, out);
            }
            let w = self.c.ways.iter().find(|w| same(&w.name, &v.way)).with_context(|| format!("the configuration has no view transform '{}'", v.way))?;
            let s = self.c.need(&at)?;
            self.reference(s, true, out)?;
            // the side that the way begins on
            if s.display == w.scene {
                self.cross(!s.display, out)?
            }
            self.way(w, true, out)?;
            self.reference(self.c.need(to)?, false, out)
        })
    }
    /// With what the variables of the configuration stand for.
    fn named_by(&self, src: &str) -> Result<String> {
        let mut name = src.to_string();
        // what stands for itself in the configuration's own environment
        for _ in 0..8 {
            let before = name.clone();
            for (k, v) in &self.c.env {
                for p in [format!("${{{k}}}"), format!("%{k}%"), format!("${k}")] {
                    name = name.replace(&p, v)
                }
                ensure!(name.len() < 4096, "the name of a file is too long")
            }
            if name == before {
                break;
            }
        }
        ensure!(!name.contains(['$', '%']), "'{src}' needs a variable that the configuration does not set");
        Ok(name)
    }
    /// Where a file is looked for: the folders of the search path in their order, or (none) the folder of the configuration alone (Context.cpp,
    /// GetAbsoluteSearchPaths: that folder is no place of a search path that does not name it).
    fn searched(&self) -> Vec<&str> {
        if self.c.search.is_empty() { vec![""] } else { self.c.search.iter().map(|d| d.trim().trim_end_matches('/')).collect() }
    }
    /// The folders of the search path as it names them, where a file that is not found was looked for; None: there is none. (Each sentence that says
    /// it is written whole where it is refused, so that it has its words in both languages.)
    fn search_named(&self) -> Option<String> {
        (!self.c.search.is_empty()).then(|| self.searched().iter().map(|d| if d.is_empty() { "." } else { d }).collect::<Vec<_>>().join(", "))
    }
    fn path(&self, src: &str) -> Result<Found> {
        let name = self.named_by(src)?;
        let dir = match &self.c.home {
            Home::Folder(d) => d,
            Home::Archive(a, _) => {
                // (from the top of the archive, as its search path says)
                for d in self.searched() {
                    let Ok(d) = self.named_by(d) else { continue };
                    let n = if d.is_empty() { name.clone() } else { format!("{d}/{name}") };
                    if a.has(&n) {
                        return Ok(Found::Inside(n));
                    }
                }
                match self.search_named() {
                    Some(l) => bail!("'{src}' is not in the archive: it is looked for in the folders of the search path alone: {l}"),
                    None => bail!("'{src}' is not in the archive: it is looked for at the top of the archive"),
                }
            }
            Home::Builtin => bail!("'{src}': a configuration that is built in has no files"),
        };
        let home = std::fs::canonicalize(dir).with_context(|| format!("{} is not there", dir.display()))?;
        let mut outside = false;
        for d in self.searched() {
            // (a folder that needs a variable of somebody else is none of it)
            let Ok(d) = self.named_by(d) else { continue };
            let p = dir.join(d).join(&name);
            let Ok(real) = std::fs::canonicalize(&p) else { continue };
            if !real.starts_with(&home) {
                outside = true;
                continue;
            }
            if real.is_file() {
                return Ok(Found::Disk(real));
            }
        }
        ensure!(!outside, "'{src}' lies outside of the folder of the configuration, where nothing is read");
        match self.search_named() {
            Some(l) => bail!("'{src}' is not there: it is looked for in the folders of the search path alone: {l}"),
            None => bail!("'{src}' is not there: it is looked for beside the configuration"),
        }
    }
    fn file(&self, src: &str, id: &str, interpolation: &str, asc: bool, forward: bool, out: Out) -> Result<()> {
        let (name, bytes) = match (self.path(src)?, &self.c.home) {
            (Found::Disk(p), _) => {
                let len = std::fs::metadata(&p)?.len();
                ensure!(len <= FILE, "{} has {len} bytes, at most {FILE} are read", p.display());
                (p.to_string_lossy().into_owned(), pn_base::bounded::read(&p, FILE)?)
            }
            (Found::Inside(n), Home::Archive(a, _)) => {
                let b = a.read(&n, FILE as usize).with_context(|| format!("'{src}'"))?;
                (n, b)
            }
            (Found::Inside(_), _) => bail!("'{src}' is not there"),
        };
        let ops = self.read(&name, &bytes, id, interpolation, asc).with_context(|| format!("'{src}'"))?;
        self.add(out, ops, forward)
    }
    fn read(&self, name: &str, bytes: &[u8], id: &str, interpolation: &str, asc: bool) -> Result<Vec<Op>> {
        let ext = file_ext(name);
        let words = || -> Result<String> { Ok(String::from_utf8_lossy(bytes).into_owned()) };
        Ok(match ext.as_str() {
            "spimtx" => {
                let v: Vec<f64> = words()?.split_whitespace().map(|x| x.parse::<f64>().ok().filter(|x| x.is_finite())).collect::<Option<_>>().context("a matrix is twelve numbers")?;
                ensure!(v.len() == 12, "a matrix is twelve numbers, not {}", v.len());
                // (offsets are in codes of 16 bits)
                vec![Op::Matrix(std::array::from_fn(|r| std::array::from_fn(|c| v[r * 4 + c] / if c == 3 { 65535.0 } else { 1.0 })))]
            }
            "cc" | "ccc" | "cdl" => {
                let l = crate::cdl::parse(&words()?)?;
                let c = match id {
                    "" => l.first(),
                    id => l.iter().find(|c| c.0 == id).or_else(|| l.get(id.parse::<usize>().ok()?)),
                };
                let c = &c.with_context(|| format!("it has no correction '{id}'; it has {}", l.iter().take(20).map(|c| c.0.as_str()).collect::<Vec<_>>().join(", ")))?.1;
                cdl(c.slope, c.offset, c.power, c.sat, asc)?.ops
            }
            "clf" | "ctf" => clf::processes(&words()?)?.into_iter().flat_map(|o| of_clf(o, interpolation)).collect(),
            e if crate::lut_text::FILES.contains(&e) => of_lut(crate::Lut::parse_as(&e, bytes)?.0, interpolation),
            e if files::KINDS.contains(&e) => files::read(name, bytes, interpolation)?,
            e => bail!("files of the kind .{e} are not read: spimtx, cc, ccc, cdl, {}, {}", crate::lut_text::FILES.join(", "), files::KINDS.join(", ")),
        })
    }
    /// What a node of the configuration does.
    fn transform(&self, n: &Node, forward: bool, out: Out) -> Result<()> {
        let forward = forward == !text(n, "direction").starts_with("inv");
        self.within(|| self.one(n, forward, out)).map_err(|e| if placed(&e) { e } else { e.context(format!("line {}: {}", n.line, n.tag)) })
    }
    fn one(&self, n: &Node, forward: bool, out: Out) -> Result<()> {
        let ops = match n.tag.as_str() {
            "GroupTransform" => {
                only(n, &["children"])?;
                let v = n.get("children").map(|c| c.list()).unwrap_or_default();
                let mut all: Vec<&Node> = v.iter().collect();
                if !forward {
                    all.reverse()
                }
                for c in all {
                    self.transform(c, forward, out)?
                }
                return Ok(());
            }
            "ColorSpaceTransform" => {
                only(n, &["src", "dst", "data_bypass"])?;
                // (they may name a variable of the configuration)
                let (a, b) = (self.named_by(&text(n, "src"))?, self.named_by(&text(n, "dst"))?);
                return if forward { self.convert(&a, &b, out) } else { self.convert(&b, &a, out) };
            }
            "LookTransform" => {
                only(n, &["src", "dst", "looks", "skip_color_space_conversion"])?;
                let (a, b, l) = (text(n, "src"), text(n, "dst"), text(n, "looks"));
                let mut ops = vec![];
                let at = self.looked(&a, &l, &mut ops)?;
                self.convert(&at, &b, &mut ops)?;
                ops
            }
            "DisplayViewTransform" => {
                only(n, &["src", "display", "view", "looks_bypass", "data_bypass"])?;
                let mut ops = vec![];
                let none = flag(n, "looks_bypass").then_some("");
                self.display(&text(n, "src"), &text(n, "display"), &text(n, "view"), none, &mut ops)?;
                ops
            }
            "FileTransform" => {
                only(n, &["src", "cccid", "interpolation", "cdl_style"])?;
                return self.file(&text(n, "src"), &self.named_by(&text(n, "cccid"))?, &text(n, "interpolation"), text(n, "cdl_style") == "asc", forward, out);
            }
            "BuiltinTransform" => {
                only(n, &["style"])?;
                builtin::builtin(&text(n, "style"))?
            }
            "MatrixTransform" => {
                only(n, &["matrix", "offset"])?;
                let m = nums(n, "matrix")?.unwrap_or_else(|| (0..16).map(|i| (i % 5 == 0) as u8 as f64).collect());
                let m: Vec<f64> = match m.len() {
                    16 => m,
                    9 => vec![m[0], m[1], m[2], 0.0, m[3], m[4], m[5], 0.0, m[6], m[7], m[8], 0.0],
                    k => bail!("line {}: a matrix has {k} numbers", n.line),
                };
                let o = three(n, "offset", 0.0)?;
                vec![Op::Matrix(std::array::from_fn(|r| [m[r * 4], m[r * 4 + 1], m[r * 4 + 2], o[r]]))]
            }
            "RangeTransform" => {
                only(n, &["min_in_value", "max_in_value", "min_out_value", "max_out_value", "style"])?;
                let get = |k: &str| n.get(k).map(number).transpose();
                let (a, b, x, y) = (get("min_in_value")?, get("max_in_value")?, get("min_out_value")?, get("max_out_value")?);
                ensure!(a.is_some() == x.is_some() && b.is_some() == y.is_some() && (a.is_some() || b.is_some()), "line {}: a range says what goes to what, below or above", n.line);
                let (scale, offset) = match (a.zip(x), b.zip(y)) {
                    (Some((a, x)), Some((b, y))) => {
                        ensure!(b > a, "line {}: a range goes from less to more", n.line);
                        let k = (y - x) / (b - a);
                        (k, x - k * a)
                    }
                    (Some((a, x)), None) => (1.0, x - a),
                    (None, Some((b, y))) => (1.0, y - b),
                    _ => (1.0, 0.0),
                };
                let held = !text(n, "style").eq_ignore_ascii_case("noclamp");
                vec![Op::Range { scale, offset, min: x.filter(|_| held), max: y.filter(|_| held) }]
            }
            "CDLTransform" => {
                only(n, &["slope", "offset", "power", "sat", "saturation", "style"])?;
                let sat = if n.get("sat").is_some() { num(n, "sat", 1.0)? } else { num(n, "saturation", 1.0)? };
                cdl(three(n, "slope", 1.0)?, three(n, "offset", 0.0)?, three(n, "power", 1.0)?, sat, text(n, "style") == "asc")?.ops
            }
            "ExponentTransform" => {
                only(n, &["value", "style"])?;
                // (version 1 holds what is below 0 at 0)
                let below = match text(n, "style").as_str() {
                    "mirror" => 1,
                    "pass_thru" => 2,
                    _ => 0,
                };
                vec![Op::Curve(three(n, "value", 1.0)?.map(|g| Curve::Pow(g, below, true)))]
            }
            "ExponentWithLinearTransform" => {
                only(n, &["gamma", "offset", "style"])?;
                let (g, o) = (three(n, "gamma", 1.0)?, three(n, "offset", 0.0)?);
                let mirror = text(n, "style") == "mirror";
                ensure!(g.iter().all(|g| *g >= 1.0) && o.iter().all(|o| (0.0..=0.9).contains(o)), "line {}: gamma is 1 or more, offset 0 to 0.9", n.line);
                vec![Op::Curve(std::array::from_fn(|i| if o[i] < 1e-9 || g[i] <= 1.0 { Curve::Pow(g[i], 1, true) } else { Curve::Mon(g[i], o[i], true, mirror) }))]
            }
            "LogTransform" => {
                only(n, &["base"])?;
                let b = num(n, "base", 2.0)?;
                ensure!(b > 0.0 && b != 1.0, "line {}: {b} is no base", n.line);
                vec![Op::Curve([Curve::Plain(b, true); 3])]
            }
            "LogAffineTransform" | "LogCameraTransform" => {
                only(n, &["base", "log_side_slope", "log_side_offset", "lin_side_slope", "lin_side_offset", "lin_side_break", "linear_slope"])?;
                let b = num(n, "base", 2.0)?;
                ensure!(b > 0.0 && b != 1.0, "line {}: {b} is no base", n.line);
                let (ls, lo, xs, xo) = (three(n, "log_side_slope", 1.0)?, three(n, "log_side_offset", 0.0)?, three(n, "lin_side_slope", 1.0)?, three(n, "lin_side_offset", 0.0)?);
                ensure!(ls.iter().chain(&xs).all(|x| *x != 0.0), "line {}: a slope is 0", n.line);
                let at = n.get("lin_side_break").map(|_| three(n, "lin_side_break", 0.0)).transpose()?;
                ensure!(at.is_some() == (n.tag == "LogCameraTransform"), "line {}: LogCameraTransform has a lin_side_break, LogAffineTransform none", n.line);
                let slope = n.get("linear_slope").map(|_| three(n, "linear_slope", 1.0)).transpose()?;
                vec![Op::Curve(std::array::from_fn(|i| {
                    let brk = at.map(|a| (a[i], slope.map_or_else(|| ls[i] * xs[i] / ((xs[i] * a[i] + xo[i]) * b.ln()), |s| s[i])));
                    Curve::Log { lin: [xs[i], xo[i]], log: [ls[i], lo[i]], base: b, brk, forward: true }
                }))]
            }
            "AllocationTransform" => {
                only(n, &["allocation", "vars"])?;
                let v = nums(n, "vars")?.unwrap_or_default();
                let (a, b) = match v.len() {
                    0 => (if text(n, "allocation") == "lg2" { -10.0 } else { 0.0 }, if text(n, "allocation") == "lg2" { 6.0 } else { 1.0 }),
                    _ => (v[0], *v.get(1).unwrap_or(&1.0)),
                };
                ensure!(b != a, "line {}: an allocation from {a} to {b}", n.line);
                let fit = Op::Range { scale: 1.0 / (b - a), offset: -a / (b - a), min: None, max: None };
                match text(n, "allocation").as_str() {
                    "lg2" => {
                        let off = v.get(2).copied().unwrap_or(0.0);
                        vec![Op::Curve([Curve::Log { lin: [1.0, off], log: [1.0, 0.0], base: 2.0, brk: None, forward: true }; 3]), fit]
                    }
                    "uniform" | "" => vec![fit],
                    a => bail!("line {}: the allocation '{a}' is not known", n.line),
                }
            }
            "FixedFunctionTransform" => {
                only(n, &["style", "params"])?;
                let p = nums(n, "params")?.unwrap_or_default();
                fixed(&text(n, "style"), &p).with_context(|| format!("line {}", n.line))?
            }
            "GradingPrimaryTransform" => return self.add(out, grading::primary(n, forward)?, true),
            "GradingToneTransform" => return self.add(out, tone::tone(n, forward)?, true),
            "GradingHueCurveTransform" => hue::hue(n)?,
            "GradingRGBCurveTransform" => {
                only(n, &["style", "red", "green", "blue", "master", "lintolog_bypass"])?;
                let one = |k: &str| -> Result<Spline> {
                    let Some(c) = n.get(k) else { return Ok(Spline::default()) };
                    let pts = c.get("control_points").map(|_| nums(c, "control_points")).transpose()?.flatten().unwrap_or_default();
                    ensure!(pts.len() % 2 == 0, "line {}: points are pairs", c.line);
                    Spline::new(&pts.chunks(2).map(|p| [p[0], p[1]]).collect::<Vec<_>>(), &nums(c, "slopes")?.unwrap_or_default()).with_context(|| format!("line {}", c.line))
                };
                let x = Op::Spline { curves: [one("red")?, one("green")?, one("blue")?, one("master")?], back: false };
                match text(n, "style").as_str() {
                    "linear" if !flag(n, "lintolog_bypass") => vec![linlog(true), x, linlog(false)],
                    "log" | "video" | "linear" | "" => vec![x],
                    s => bail!("line {}: the style '{s}' is not known", n.line),
                }
            }
            "ExposureContrastTransform" => {
                only(n, &["style", "exposure", "contrast", "gamma", "pivot", "log_exposure_step", "log_midway_gray"])?;
                let (e, k, pivot) = (num(n, "exposure", 0.0)?, num(n, "contrast", 1.0)? * num(n, "gamma", 1.0)?, num(n, "pivot", 0.18)?.max(0.001));
                let k = k.max(0.001);
                match text(n, "style").as_str() {
                    // (x * 2^e / pivot) ^ contrast * pivot
                    s @ ("linear" | "video" | "") => {
                        let video = 0.54644808743169393;
                        let (gain, p) = if s == "video" { (2f64.powf(e * video), pivot.powf(video)) } else { (2f64.powf(e), pivot) };
                        if k == 1.0 { vec![diag(gain, 0.0)] } else { vec![diag(gain / p, 0.0), Op::Curve([Curve::Pow(k, 0, true); 3]), diag(p, 0.0)] }
                    }
                    "log" => {
                        let (step, grey) = (num(n, "log_exposure_step", 0.088)?, num(n, "log_midway_gray", 0.435)?);
                        let p = ((pivot / 0.18).log2() * step + grey).max(0.0);
                        vec![diag(k, (e * step - p) * k + p)]
                    }
                    s => bail!("line {}: the style '{s}' is not known", n.line),
                }
            }
            "" => bail!("line {}: a transform has no kind", n.line),
            t => bail!("line {}: {t} is not read here", n.line),
        };
        self.add(out, ops, forward)
    }
}
fn diag(k: f64, o: f64) -> Op {
    Op::Matrix([[k, 0.0, 0.0, o], [0.0, k, 0.0, o], [0.0, 0.0, k, o]])
}
/// The logarithm with a line that curves of linear light work in (LogLinConstants of GradingToneOpCPU.cpp and GradingRGBCurveOpCPU.cpp).
fn linlog(forward: bool) -> Op {
    const SHIFT: f64 = -0.000157849851665374;
    const K: f64 = 1.0 / (0.18 + SHIFT);
    Op::Curve([Curve::Log { lin: [K, SHIFT * K], log: [1.0, 0.0], base: 2.0, brk: Some((0.0041318374739483946, 363.034608563)), forward }; 3])
}
fn fixed(style: &str, p: &[f64]) -> Result<Vec<Op>> {
    let f = |what: Fixed| vec![Op::Fixed { what, back: false }];
    let back = |what: Fixed| vec![Op::Fixed { what, back: true }];
    let luma = [0.27222871678091454, 0.67408176581114831, 0.053689517407937051];
    let plain = style.to_ascii_lowercase().replace(['_', ' ', '-'], "");
    Ok(match plain.as_str() {
        "acesredmod03" => f(Fixed::RedMod { width: 1.9098593171027443, less: 0.15, hue: true }),
        "acesredmod10" => f(Fixed::RedMod { width: 1.6976527263135504, less: 0.18, hue: false }),
        "acesglow03" => f(Fixed::Glow { gain: 0.075, mid: 0.1 }),
        "acesglow10" => f(Fixed::Glow { gain: 0.05, mid: 0.08 }),
        "acesdarktodim10" => f(Fixed::Surround { gamma: 0.9811, luma, least: 1e-10 }),
        "acesgamutcomp13" => match p {
            [a, b, c, d, e, g, pow] => f(Fixed::GamutComp { limit: [*a, *b, *c], threshold: [*d, *e, *g], power: *pow }),
            _ => bail!("{style} has seven numbers"),
        },
        "acesoutputtransform20" => match p {
            [peak, rest @ ..] if rest.len() == 8 => builtin::aces2(*peak, rest)?,
            _ => bail!("{style} has nine numbers"),
        },
        "rec2100surround" => match p {
            [g] if *g > 0.0 => f(Fixed::Surround { gamma: *g, luma: [0.2627, 0.678, 0.0593], least: 1e-4 }),
            _ => bail!("{style} has one number"),
        },
        "rgbtohsv" => f(Fixed::Hsv),
        "hsvtorgb" => back(Fixed::Hsv),
        "xyztoxyy" => f(Fixed::XyY),
        "xyytoxyz" => back(Fixed::XyY),
        "xyztouvy" => f(Fixed::UvY),
        "uvytoxyz" => back(Fixed::UvY),
        "xyztoluv" => f(Fixed::Luv),
        "luvtoxyz" => back(Fixed::Luv),
        "lintopq" => f(Fixed::Pq),
        "pqtolin" => back(Fixed::Pq),
        "lintogammalog" => f(Fixed::GammaLog(p.try_into().map_err(|_| anyhow!("{style} has ten numbers"))?)),
        "lintodoublelog" => f(Fixed::DoubleLog(p.try_into().map_err(|_| anyhow!("{style} has thirteen numbers"))?)),
        _ => bail!("the fixed function '{style}' is not read here"),
    })
}
fn tetra(i: &str) -> bool {
    matches!(i, "tetrahedral" | "best")
}
fn of_lut(l: crate::Lut, interpolation: &str) -> Vec<Op> {
    let mut v = vec![];
    if !l.shaper.is_empty() {
        v.push(Op::Lut1 { rows: Arc::new(l.shaper), from: l.shaper_min.map(f64::from), to: l.shaper_max.map(f64::from), half: false, back: false })
    }
    if l.n >= 2 {
        v.push(Op::Lut3 { n: l.n, table: Arc::new(l.table), from: l.min.map(f64::from), to: l.max.map(f64::from), tetra: tetra(interpolation) })
    }
    v
}
fn of_clf(o: clf::Op, interpolation: &str) -> Vec<Op> {
    vec![match o {
        clf::Op::Range { scale, min, max } => Op::Range { scale: scale[0], offset: scale[1], min, max },
        clf::Op::Matrix(m) => Op::Matrix(m),
        clf::Op::Lut1 { rows, half } => Op::Lut1 { rows: Arc::new(rows), from: [0.0; 3], to: [1.0; 3], half, back: false },
        // (a process list says tetrahedral itself; what is not said is left to who reads it)
        clf::Op::Lut3 { n, table } => Op::Lut3 { n, table: Arc::new(table), from: [0.0; 3], to: [1.0; 3], tetra: tetra(interpolation) },
        clf::Op::Cdl { slope, offset, power, forward, clamp } => Op::Cdl { slope, offset, power, sat: 1.0, clamp, back: !forward },
        clf::Op::Curve(c) => Op::Curve(c),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A configuration with `search_path: luts` and grade.cube both beside it and in luts: the file of luts is read now, the one beside it was read
    /// before; a file in luts alone, and one beside it alone, are no such files; nor is anything of the same configuration without a search path.
    #[test]
    fn files_that_the_search_path_reads_now() {
        let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/ocio-moved");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("luts")).unwrap();
        for f in ["grade.cube", "luts/grade.cube", "luts/only.cube", "beside.cube"] {
            std::fs::write(d.join(f), "LUT_1D_SIZE 2\n0 0 0\n1 1 1\n").unwrap();
        }
        let config = |search: &str| format!("ocio_profile_version: 2\n{search}roles: {{default: a}}\ncolorspaces:\n  - !<ColorSpace> {{name: a}}\n  - !<ColorSpace> {{name: b, from_scene_reference: !<GroupTransform> {{children: [!<FileTransform> {{src: grade.cube}}, !<FileTransform> {{src: only.cube}}]}}}}\nlooks:\n  - !<Look> {{name: l, process_space: a, transform: !<FileTransform> {{src: beside.cube}}}}\n");
        let c = Config::parse(&config("search_path: luts\n"), &d).unwrap();
        let real = |f: &str| std::fs::canonicalize(d.join(f)).unwrap();
        assert_eq!(c.moved_by_search_path(), vec![("grade.cube".to_string(), real("luts/grade.cube"), real("grade.cube"))]);
        assert_eq!(Config::parse(&config(""), &d).unwrap().moved_by_search_path(), vec![]);
        // (and what the search path names first is what is read now)
        assert_eq!(Config::parse(&config("search_path: \".:luts\"\n"), &d).unwrap().moved_by_search_path(), vec![]);
    }
}
