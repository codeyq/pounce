//! Sizing (color-sizing, ui-spec C-31b): the five places in which a picture is sized, presets for all of them, and blanking. The values are parameters of
//! their objects (`param_set`); here they are told together, kept and set.
use super::params::{Target, resolve};
use super::*;
use pn_model::schemas;

/// In the order in which they apply; the last one is of what is compared with.
pub const PLACES: [&str; 5] = ["input", "edit", "node", "output", "reference"];
/// The values that every place has, in the order of `schemas::sz`.
const VALUES: [&str; 7] = ["position", "zoom", "rotation", "pitch", "yaw", "flip_h", "flip_v"];
const BLANK: &str = "blanking";

/// The parameter of a value in a place.
fn id_of(place: &str, v: &str) -> String {
    if place == "input" { format!("input_{v}") } else { v.to_string() }
}
/// `values: {"sizing": {"zoom": 1.2}}` of a node, a timeline or a still, as what it has.
pub(super) fn spelled(t: &Target, vals: &serde_json::Map<String, Value>) -> Result<Option<serde_json::Map<String, Value>>> {
    let Some(o) = vals.get("sizing") else { return Ok(None) };
    let o = o.as_object().with_context(|| format!("sizing: an object of {} is expected, not {o}", VALUES.join(", ")))?;
    ensure!(!matches!(t, Target::Clip(_)), "a clip has two: position, zoom, rotation ... where it lies (edit sizing), input_position, input_zoom ... of its picture inside of that (input sizing)");
    ensure!(matches!(t, Target::Node(..) | Target::Timeline(_) | Target::Still(_)), "sizing is of nodes, timelines and stills");
    let mut out = vals.clone();
    out.remove("sizing");
    for (k, v) in o {
        ensure!(VALUES.contains(&k.as_str()) || k == BLANK || k == "key_moves", "sizing has {}, {BLANK} (of a timeline) and key_moves (of a node), not '{k}'", VALUES.join(", "));
        ensure!(out.insert(k.clone(), v.clone()).is_none(), "{k} is given twice");
    }
    Ok(Some(out))
}
/// What is kept of a sizing: its values at one moment, in pixels of the timeline that it was kept from.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SizingPreset {
    pub name: String,
    pub values: std::collections::BTreeMap<String, [f32; 4]>,
    pub frame: (u32, u32),
    /// Blanking to a shape of the picture, whatever the timeline's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect: Option<[f32; 2]>,
    /// Comes with Pounce; its Chinese name.
    #[serde(skip)]
    pub delivered: Option<&'static str>,
}
fn file() -> std::path::PathBuf {
    support_dir().join("SizingPresets.json")
}
fn own() -> Result<Vec<SizingPreset>> {
    match std::fs::read(file()) {
        Ok(b) => serde_json::from_slice(&b).with_context(|| format!("{} cannot be read", file().display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.into()),
    }
}
static WRITING: Mutex<()> = Mutex::new(());
fn keep<R>(f: impl FnOnce(&mut Vec<SizingPreset>) -> Result<R>) -> Result<R> {
    let _one = WRITING.lock();
    let mut v = own()?;
    let before = v.clone();
    let r = f(&mut v)?;
    write_atomic(&file(), serde_json::to_string_pretty(&v)?.as_bytes())?;
    // whoever keeps a preset has made it (`makers`)
    for x in v.iter().filter(|x| !before.contains(x)) {
        crate::makers::library_kept("SizingPresets.json", &crate::makers::entry(x), &[])
    }
    Ok(r)
}
fn delivered() -> Vec<SizingPreset> {
    let shape = |name: &str, zh: &'static str, w: f32, h: f32| SizingPreset { name: name.into(), values: Default::default(), frame: (1920, 1080), aspect: Some([w, h]), delivered: Some(zh) };
    let sized = |name: &str, zh: &'static str, v: &[(&str, [f32; 4])]| SizingPreset { name: name.into(), values: v.iter().map(|x| (x.0.to_string(), x.1)).collect(), frame: (1920, 1080), aspect: None, delivered: Some(zh) };
    vec![
        shape("2.39:1", "2.39:1", 2.39, 1.0),
        shape("2.35:1", "2.35:1", 2.35, 1.0),
        shape("2:1", "2:1", 2.0, 1.0),
        shape("1.85:1", "1.85:1", 1.85, 1.0),
        shape("16:9", "16:9", 16.0, 9.0),
        shape("1.66:1", "1.66:1", 1.66, 1.0),
        shape("4:3", "4:3", 4.0, 3.0),
        shape("1:1", "1:1", 1.0, 1.0),
        shape("4:5", "4:5", 4.0, 5.0),
        shape("9:16", "9:16", 9.0, 16.0),
        sized("Mirrored", "镜像", &[("flip_h", [1.0, 0.0, 0.0, 0.0])]),
        sized("Upside down", "上下颠倒", &[("rotation", [180.0, 0.0, 0.0, 0.0])]),
        sized("125 %", "125 %", &[("zoom", [1.25, 1.25, 0.0, 0.0])]),
        sized("150 %", "150 %", &[("zoom", [1.5, 1.5, 0.0, 0.0])]),
        sized("200 %", "200 %", &[("zoom", [2.0, 2.0, 0.0, 0.0])]),
    ]
}
impl SizingPreset {
    /// It sets something in this place: blanking is of the timeline alone.
    pub fn fits(&self, place: &str) -> bool {
        place == "output" || self.values.keys().any(|k| k != BLANK)
    }
    /// What it sets in a frame of this size.
    fn in_frame(&self, (w, h): (u32, u32)) -> Vec<(&str, [f32; 4])> {
        let (kx, ky) = (w as f32 / self.frame.0.max(1) as f32, h as f32 / self.frame.1.max(1) as f32);
        let mut out: Vec<(&str, [f32; 4])> = self
            .values
            .iter()
            .map(|(k, v)| match k.as_str() {
                "position" => (k.as_str(), [v[0] * kx, v[1] * ky, 0.0, 0.0]),
                BLANK => (k.as_str(), [v[0] * kx, v[1] * kx, v[2] * ky, v[3] * ky]),
                _ => (k.as_str(), *v),
            })
            .collect();
        if let Some([a, b]) = self.aspect {
            out.push((BLANK, blanking(w, h, a / b)))
        }
        out
    }
}
/// What is blank around a picture of this shape in the middle of a frame: left, right, top, bottom.
pub fn blanking(w: u32, h: u32, aspect: f32) -> [f32; 4] {
    let (w, h) = (w as f64, h as f64);
    let (pw, ph) = if aspect as f64 >= w / h { (w, w / aspect as f64) } else { (h * aspect as f64, h) };
    let (x, y) = ((w - pw) * 0.5, (h - ph) * 0.5);
    // (a whole number of pixels: an edge is an edge)
    let [x, y] = [x, y].map(|v| v.round().max(0.0) as f32);
    [x, x, y, y]
}
/// All of them, those of one's own first. (A window asks in every frame: the file is read again when it has changed.)
pub fn presets() -> Vec<SizingPreset> {
    type Seen = (std::path::PathBuf, Option<(std::time::SystemTime, u64)>);
    static KEPT: Mutex<Option<(Seen, Vec<SizingPreset>)>> = Mutex::new(None);
    let f = file();
    let state = std::fs::metadata(&f).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
    let seen = (f, state);
    let mut k = KEPT.lock();
    if let Some(k) = k.as_ref().filter(|k| k.0 == seen) {
        return k.1.clone();
    }
    let v: Vec<SizingPreset> = own().unwrap_or_default().into_iter().chain(delivered()).collect();
    *k = Some((seen, v.clone()));
    v
}
fn called(name: &str) -> Result<SizingPreset> {
    let all: Vec<SizingPreset> = own()?.into_iter().chain(delivered()).collect();
    let is = |p: &&SizingPreset| sys::same_name(&p.name, name) || p.delivered == Some(name);
    // (what is made of a preset of the library is also of the agents who made it)
    if let Some(p) = all.iter().find(is).filter(|p| p.delivered.is_none()) {
        crate::makers::library_used("SizingPresets.json", &crate::makers::entry(p))
    }
    all.iter().find(is).cloned().with_context(|| format!("there is no sizing preset '{name}'. Presets: {}", all.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(", ")))
}
/// The objects that a call means, with the place.
fn targets(app: &App, a: &Args, seq: &Sequence) -> Result<(&'static str, Vec<Target>)> {
    let given = a.get("target").is_some() || a.get("targets").is_some();
    let mut t: Vec<Target> = vec![];
    for n in a.str("target").into_iter().map(String::from).chain(a.strings("targets")) {
        match resolve(app, seq, &n) {
            Ok(x) => t.push(x),
            Err(e) => {
                let v = select(app, seq, &n).map_err(|_| e)?;
                ensure!(!v.is_empty(), "'{n}' matched no clips");
                t.extend(v.into_iter().map(Target::Clip))
            }
        }
    }
    let kind = |t: &Target| match t {
        Target::Clip(_) => Some("edit"),
        Target::Node(..) => Some("node"),
        Target::Timeline(_) => Some("output"),
        Target::Still(_) => Some("reference"),
        _ => None,
    };
    let place = match a.str("place") {
        Some(p) => PLACES.into_iter().find(|x| *x == p).with_context(|| format!("place: '{p}' is none. Places: {}", PLACES.join(", ")))?,
        None => t.first().and_then(kind).with_context(|| "target is required: a clip (place edit or input), node:<clip>/<node>, timeline or still:<id>")?,
    };
    if !given && place == "output" {
        t.push(Target::Timeline(seq.id))
    }
    ensure!(!t.is_empty(), "target is required: {}", match place { "node" => "node:<clip>/<node>", "reference" => "still:<id>", _ => "a clip" });
    for x in &t {
        let of = kind(x).map(|k| if k == "edit" && place == "input" { "input" } else { k });
        ensure!(of == Some(place), "{} sizing is of {}", place, match place { "node" => "nodes", "output" => "timelines", "reference" => "stills", _ => "clips" });
    }
    // what is shown has a picture
    for x in &t {
        crate::applies::check(&app.project(), seq, x, &id_of(place, "position"))?
    }
    Ok((place, t))
}
fn frame_of(p: &Project, seq: &Sequence, t: &Target) -> (u32, u32) {
    let s = match t {
        Target::Timeline(i) => p.seq(*i).map(|s| (s.width, s.height)),
        _ => None,
    };
    s.unwrap_or((seq.width, seq.height))
}
/// The values of a place that are not as they are, at a moment.
fn values(p: &Project, seq: &Sequence, place: &str, t: &Target, at: Option<Time>) -> Result<std::collections::BTreeMap<String, [f32; 4]>> {
    let kt = super::params::key_time(p, seq, t, at).unwrap_or_default();
    let mut q = super::params::to_read(p, seq.id, t);
    let mut out = std::collections::BTreeMap::new();
    super::params::with_sets(&mut q, seq.id, t, |ps, s| {
        if s.id == schemas::clip_audio().id {
            return Ok(());
        }
        for v in VALUES.into_iter().chain([BLANK]) {
            let id = id_of(place, v);
            let Some(i) = s.find(&id) else { continue };
            let x = ps.get(s, i, kt);
            if x != s.defs[i].def {
                out.insert(v.to_string(), x);
            }
        }
        Ok(())
    })?;
    Ok(out)
}
fn told(place: &str, s: &ParamSchema, v: &std::collections::BTreeMap<String, [f32; 4]>) -> Value {
    json!(v.iter().filter_map(|(k, x)| Some((k.clone(), pn_model::params::value_json(s.def(&id_of(place, k))?, x)))).collect::<serde_json::Map<_, _>>())
}
fn schema_of(place: &str) -> &'static ParamSchema {
    match place {
        "input" | "edit" => schemas::clip_video(),
        "node" => schemas::node(),
        "reference" => schemas::reference_sizing(),
        _ => schemas::output_sizing(),
    }
}
/// Sets the values of a place; what is not among them stays, or with `all` goes back.
fn set(app: &App, a: &Args, seq: &Sequence, place: &str, to: &[Target], what: &str, of: impl Fn((u32, u32)) -> Vec<(String, [f32; 4])>, all: bool) -> Result<Value> {
    let sid = seq.id;
    let ((), info) = app.mutate(a, what, |p| {
        for t in to {
            let v = of(frame_of(p, seq, t));
            super::params::with_sets(p, sid, t, |ps, s| {
                if s.id == schemas::clip_audio().id {
                    return Ok(());
                }
                if all {
                    VALUES.into_iter().chain([BLANK]).map(|x| id_of(place, x)).filter(|i| s.find(i).is_some()).for_each(|i| ps.reset(&i));
                }
                for (k, x) in &v {
                    let id = id_of(place, k);
                    if s.find(&id).is_some() {
                        ps.reset(&id);
                        ps.set(s, &id, *x, None)?
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    })?;
    Ok(info)
}
pub(super) fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "presets" => {
            let one = |p: &SizingPreset| json!({"name": p.name, "delivered": p.delivered.is_some(), "places": PLACES.iter().filter(|x| p.fits(x)).collect::<Vec<_>>(), "blanking": p.aspect.map(|a| format!("{}:{}", a[0], a[1])), "values": p.values.keys().collect::<Vec<_>>()});
            return Ok(json!({"presets": own()?.iter().chain(&delivered()).map(one).collect::<Vec<_>>()}).into());
        }
        "preset_remove" => {
            let name = a.need("name")?;
            ensure!(!delivered().iter().any(|p| sys::same_name(&p.name, name)), "'{name}' comes with Pounce and stays");
            keep(|v| {
                let n = v.len();
                v.retain(|p| !sys::same_name(&p.name, name));
                ensure!(v.len() < n, "there is no sizing preset '{name}' of your own");
                Ok(())
            })?;
            return Ok(json!({"removed": name}).into());
        }
        _ => {}
    }
    let seq = app.seq(a)?;
    let at = match a.time("at", app, &seq)? {
        Some(t) => Some(crate::there::inside(&seq, t)?),
        None => Some(app.playhead(&seq)),
    };
    let p0 = app.project();
    match a.op() {
        "get" => {
            // everything that sizes a picture on its way to the screen, in order
            let mut rows = vec![];
            let mut row = |place: &str, t: &Target, name: String| -> Result<()> {
                let v = values(&p0, &seq, place, t, at)?;
                rows.push(json!({"place": place, "target": name, "values": told(place, schema_of(place), &v)}));
                Ok(())
            };
            if a.get("clip").is_some() {
                let c = a.clip("clip", app, &seq)?;
                let t = Target::Clip(c);
                crate::applies::check(&p0, &seq, &t, "position")?;
                if crate::applies::idle(&p0, &seq, &t, "input_position").is_none() {
                    row("input", &t, cid(c).to_string())?
                }
                row("edit", &t, cid(c).to_string())?;
                let g = seq.clip(c).and_then(|c| c.grade.clone());
                for n in g.iter().flat_map(|g| pn_render::grade::topo(g)).filter(|n| n.kind == NodeType::Corrector) {
                    row("node", &Target::Node(c, n.id), format!("node:{c}/{}", n.id))?
                }
            }
            row("output", &Target::Timeline(seq.id), format!("timeline:{}", seq.id))?;
            return Ok(json!({"order": rows}).into());
        }
        "save" => {
            let name = a.need("name")?.trim().to_string();
            ensure!(!name.is_empty(), "a preset needs a name");
            ensure!(!delivered().iter().any(|p| sys::same_name(&p.name, &name)), "'{name}' comes with Pounce: give it another name");
            let (place, t) = targets(app, a, &seq)?;
            ensure!(t.len() == 1, "a preset is of one object");
            let v = values(&p0, &seq, place, &t[0], at)?;
            ensure!(!v.is_empty(), "nothing is sized there: there is nothing to keep");
            let x = SizingPreset { name: name.clone(), values: v, frame: frame_of(&p0, &seq, &t[0]), aspect: None, delivered: None };
            let replaced = keep(|v| {
                let i = v.iter().position(|p| sys::same_name(&p.name, &name));
                ensure!(i.is_none() || a.bool("overwrite") == Some(true), "there is a sizing preset '{name}' already: overwrite replaces it");
                match i {
                    Some(i) => v[i] = x,
                    None => v.push(x),
                }
                Ok(i.is_some())
            })?;
            return Ok(json!({"name": name, "replaced": replaced}).into());
        }
        _ => {}
    }
    let (place, t) = targets(app, a, &seq)?;
    if a.op() == "reset" {
        let info = set(app, a, &seq, place, &t, "Reset sizing", |_| vec![], true)?;
        return Ok(with(info, json!({"place": place, "targets": t.len()})).into());
    }
    let x = called(a.need("name")?)?;
    ensure!(x.fits(place), "'{}' is blanking alone, which is of the timeline: place=output", x.name);
    let of = |frame: (u32, u32)| x.in_frame(frame).into_iter().filter(|v| place == "output" || v.0 != BLANK).map(|v| (v.0.to_string(), v.1)).collect();
    let info = set(app, a, &seq, place, &t, "Sizing preset", of, false)?;
    Ok(with(info, json!({"name": x.name, "place": place, "targets": t.len()})).into())
}
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "sizing", title: "Sizing", zh: "调色尺寸", core: false, ro: false, destr: false, idem: true, ops: &["get", "presets", "save", "apply", "reset", "preset_remove"],
            desc: "Where a picture lies, in five places. In the order in which they apply: input (the picture of a clip inside of its own frame: input_position, input_zoom ... of clip:12), edit (where that frame lies: position, zoom ... of clip:12), node (the picture that goes into a node of its grade: position, zoom ... of node:12/3; the node's key stays, with key_moves it goes along; what has no picture is black and has no key), output (the finished picture of the timeline, after its effects and its grade: position, zoom ... and blanking of timeline; subtitles lie on it and stay), and reference (a still that is compared with: position, zoom ... of still:4). Values are set with param_set (also {\"sizing\": {\"zoom\": 1.2}} of a node, timeline or still) and keyed with keyframe, a still has no keys. op=get(clip?, at?) tells them in order ; presets lists those that are kept and those that come with Pounce (blanking to 2.39:1, 1.85:1, 4:3, 9:16 ..., sizes) ; save(target, place?, name, at?, overwrite?) keeps the values at a moment for every project ; apply(target | targets, place?, name): what the preset does not have stays ; reset(target | targets, place?) ; preset_remove(name). place: of a clip edit (default) or input; without a target output is of the active timeline.",
            schema: || obj(json!({"target": st("clip:12, node:12/3, timeline, still:4."), "targets": strs("Several."), "clip": st("get: a clip."), "place": en(&PLACES, "Which sizing (default by the target)."), "name": st("Name of a preset."), "at": time_s(), "overwrite": boolean("save: replace one of that name."), "timeline": tl_s()})), run }.into(),
    ]
}
