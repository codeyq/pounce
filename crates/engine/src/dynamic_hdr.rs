//! Dynamic HDR metadata of a render (cm-hdr10plus, cm-hdrvivid): what a file of it says, or what the sources say of the pictures that are shown, goes in
//! front of every picture of the movie (`pn_model::dynamic_hdr`). Nothing of it is made from pictures here (`making`).
use crate::export::ExportSettings;
use pn_base::*;
use pn_model::dynamic_hdr::{Kind, Run, runs, st2094_40};
use pn_model::*;
use pn_render::{Content, Item, Layer, Plan, RenderOpts};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Where the metadata of a render comes from.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Carry {
    #[default]
    None,
    /// What the recording says of the frame that is shown.
    Source,
    /// A file of it (.json of ST 2094-40, .xml of HDR Vivid), from the first frame of the range on.
    File,
    /// Dolby Vision of profile 8.4 over HLG, which the encoder of the system makes of every picture.
    Dv84,
}

pub use pn_demux::dynamic::Found;
/// The dynamic metadata of every picture of a movie, in the order shown.
pub fn read(path: &Path, stop: &dyn Fn() -> bool) -> Result<Found> {
    pn_demux::dynamic::read(path, stop)
}
/// The payloads of every frame of a file, and their format.
pub fn load(path: &Path) -> Result<(Kind, Vec<Vec<u8>>)> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let bytes = pn_base::bounded::read(path, pn_base::bounded::DOCUMENT).with_context(|| format!("{} cannot be read", path.display()))?;
    match ext.as_str() {
        "json" => Ok((Kind::St2094_40, st2094_40::from_json(&String::from_utf8_lossy(&bytes)).with_context(|| format!("{}", path.display()))?)),
        "xml" => Ok((Kind::Vivid, pn_interchange::vivid_from_xml(&bytes).with_context(|| format!("{}", path.display()))?)),
        _ => bail!("{}: metadata of ST 2094-40 is a .json file, of HDR Vivid an .xml file", path.display()),
    }
}
/// The file of one format of every frame (`load` reads it).
pub fn save(k: Kind, frames: &[Vec<u8>]) -> Result<Vec<u8>> {
    match k {
        Kind::St2094_40 => Ok(serde_json::to_vec_pretty(&st2094_40::to_json(frames, "Pounce", env!("CARGO_PKG_VERSION"))?)?),
        Kind::Vivid => pn_interchange::vivid_to_xml(frames),
    }
}
/// The formats that a transfer of the output can carry: ST 2094-40 is of PQ (its light is absolute), HDR Vivid of PQ and HLG (T/UWA 005.1-2022 9, 11).
pub fn carried(k: Kind, transfer: u16) -> bool {
    match k {
        Kind::St2094_40 => transfer == 16,
        Kind::Vivid => matches!(transfer, 16 | 18),
    }
}

/// A recording that is seen in a picture.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    path: PathBuf,
    t: Time,
    /// Something changes what it was: a grade, an effect, an adjustment over it.
    changed: bool,
    /// It is shown with other light than it has in its file: its exposure, what its colours are taken for, how much of it is there.
    set: bool,
}
/// The light of a recording before any grade is not that of its file.
fn set(l: &Layer) -> bool {
    let m = l.media.as_ref().is_some_and(|m| m.exposure != 0.0 || !m.color_space_override.is_empty() || m.range_override.is_some());
    m || l.opacity < 1.0 || l.blend != 0 || l.clip.input != Default::default() || !l.pipeline.look.is_empty() || !l.pipeline.lut.is_empty()
}
/// How much of the frame something takes (what it is: None where it has no metadata of its own).
type Shares = Vec<(Option<Seen>, f64)>;
/// What is seen of a picture, from above: each as much of the frame as it takes of what is left.
fn shares(plan: &Plan) -> Shares {
    let (mut out, mut left, mut changed): (Shares, f64, bool) = (vec![], 1.0, plan.seq.grade.as_ref().is_some_and(|g| !g.off && !g.nodes.is_empty()));
    for item in plan.items.iter().rev() {
        if left < 1e-3 {
            break;
        }
        let layers = match item {
            Item::Layer(l) => vec![(l, 1.0)],
            Item::Transition { progress, a, b, .. } => {
                let p = *progress as f64;
                a.iter().map(|l| (l, 1.0 - p)).chain(b.iter().map(|l| (l, p))).collect()
            }
        };
        let mut taken = 0.0;
        for (l, weight) in layers {
            if matches!(l.content, Content::Adjustment) {
                changed = true;
                continue;
            }
            // (text lies over a picture and is none)
            if matches!(l.content, Content::Title) {
                continue;
            }
            let share = left * weight * l.opacity.clamp(0.0, 1.0) as f64 * area(plan, l);
            if share <= 0.0 {
                continue;
            }
            let own = changed || l.grade.as_ref().is_some_and(|g| !g.nodes.is_empty()) || !l.clip.fx.is_empty() || !l.comps.is_empty();
            match &l.content {
                Content::Frame { need, .. } => {
                    let of = l.media.as_ref().zip(plan.needs.get(*need));
                    out.push((of.map(|(m, n)| Seen { path: abs_path(&m.path), t: n.t, changed: own, set: set(l) }), share));
                    taken += share;
                }
                Content::Nested(inner) => {
                    for (x, s) in shares(inner) {
                        out.push((x.map(|x| Seen { changed: x.changed || own, set: x.set || l.opacity < 1.0 || l.blend != 0, ..x }), s * share));
                        taken += s * share
                    }
                }
                _ => {
                    out.push((None, share));
                    taken += share
                }
            }
        }
        left -= taken
    }
    out
}
/// The part of the frame that a layer takes. What masks and keys leave of it is not measured: it counts for half, so that what is seen through it is said.
fn area(plan: &Plan, l: &Layer) -> f64 {
    let alpha = |k: &str| schemas::video_fx(k).is_some_and(|s| s.flags & schemas::fx_flags::ALPHA != 0);
    let keyed = |n: &Node| n.enabled && n.params.b(schemas::node(), schemas::node().find("alpha_out").unwrap_or(0), l.local_t);
    let through = l.clip.fx.iter().any(|f| f.enabled && alpha(&f.kind)) || l.grade.as_ref().is_some_and(|g| g.nodes.iter().any(keyed));
    pn_render::fx::covered(plan, l) * if through { 0.5 } else { 1.0 }
}
/// The recording that takes most of the frame, and whether others are seen beside it.
fn most(plan: &Plan) -> (Option<Seen>, bool) {
    let all = shares(plan);
    let Some(k) = (0..all.len()).reduce(|a, b| if all[b].1 > all[a].1 { b } else { a }) else { return (None, false) };
    (all[k].0.clone(), all.iter().enumerate().any(|(i, x)| i != k && x.1 > 0.02))
}

/// What a render writes in front of its pictures, `total` frames of `rate` from `range.0` of the timeline on, and what it has to say about it.
pub fn of_render(p: &ProjectRef, seq: &SequenceRef, s: &ExportSettings, range: (i64, i64), rate: FrameRate, total: i64, transfer: u16, stop: &dyn Fn() -> bool) -> Result<(Vec<Run>, Vec<String>)> {
    let mut said = vec![];
    let frames: Vec<Vec<Vec<u8>>> = match s.dynamic_hdr {
        Carry::None => return Ok((vec![], said)),
        Carry::Dv84 => {
            ensure!(transfer == 18, "Dolby Vision 8.4 is HLG with metadata of its own, and this render is not HLG: choose the output Rec.2100 HLG");
            return Ok((vec![], said));
        }
        Carry::File => {
            let (k, f) = load(&abs_path(&s.dynamic_hdr_file))?;
            if f.len() as i64 != total {
                said.push(format!("the file of dynamic metadata has {} frames, the render {total}: {}", f.len(), if (f.len() as i64) < total { format!("frames from {} on have none", f.len()) } else { "those behind it are left out".into() }));
            }
            let _ = k;
            (0..total as usize).map(|n| f.get(n).filter(|x| !x.is_empty()).map_or(vec![], |x| vec![x.clone()])).collect()
        }
        Carry::Source => {
            let mut read: HashMap<PathBuf, Option<pn_demux::dynamic::Found>> = HashMap::new();
            let (mut graded, mut other, mut none, mut beside) = (0i64, 0i64, 0i64, 0i64);
            let t0 = seq.rate.from_frame(range.0);
            let opts = RenderOpts::new(seq.width.max(2), seq.height.max(2));
            let mut out = Vec::with_capacity(total as usize);
            for n in 0..total {
                if stop() {
                    bail!("stopped")
                }
                let (seen, others) = most(&Plan::build(p, seq, t0 + rate.from_frame(n), &opts));
                let Some(x) = seen else {
                    out.push(vec![]);
                    none += 1;
                    continue;
                };
                if !read.contains_key(&x.path) {
                    let f = pn_demux::dynamic::read(&x.path, stop).ok().filter(|f| !f.kinds().is_empty());
                    read.insert(x.path.clone(), f);
                }
                let here = read[&x.path].as_ref().map_or(vec![], |f| f.at(x.t).to_vec());
                if here.is_empty() {
                    none += 1
                } else {
                    graded += x.changed as i64;
                    other += (x.set && !x.changed) as i64;
                    beside += others as i64;
                }
                out.push(here);
            }
            if beside > 0 {
                said.push(format!("{beside} frames show more than one picture: the dynamic metadata is of the recording that takes most of the frame"));
            }
            if graded > 0 {
                said.push(format!("{graded} frames carry the dynamic metadata of a recording whose clip is graded: it says what the recording was, not what the grade made of it"));
            }
            if other > 0 {
                said.push(format!("{other} frames carry the dynamic metadata of a recording that is shown with other light than it was recorded with (its exposure, its opacity, a LUT, what its colours are taken for): it says what the recording was"));
            }
            if none > 0 && none < total {
                said.push(format!("{none} frames show nothing that has dynamic metadata, and have none"));
            }
            out
        }
    };
    let r = runs(frames);
    for k in Kind::ALL {
        if r.iter().flat_map(|x| &x.payloads).any(|x| Kind::of(x) == Some(k)) && !carried(k, transfer) {
            bail!("{} is of {}, and this render is {}: choose an output of PQ{}", k.name(), if k == Kind::Vivid { "PQ and HLG" } else { "PQ" }, if transfer == 18 { "HLG" } else { "not HDR" }, if k == Kind::Vivid { " or HLG" } else { "" });
        }
    }
    if s.dynamic_hdr == Carry::Source && r.is_empty() {
        said.push("nothing that the render shows has dynamic metadata: the movie has none".into());
    }
    Ok((r, said))
}

impl ExportSettings {
    /// What cannot carry dynamic metadata, in words that say what can.
    pub(crate) fn dynamic_problem(&self, ext: &str) -> Option<String> {
        use crate::export::{Kind as Out, Mode};
        use pn_media::VideoCodec::*;
        if self.dynamic_hdr == Carry::None {
            return None;
        }
        if self.kind != Out::Movie || self.mode == Mode::Individual || !matches!(self.codec, Hevc | Hevc10 | Hevc42210) || !matches!(ext, "mov" | "mp4" | "m4v") {
            return Some("dynamic HDR metadata is carried by pictures of H.265 in one .mov or .mp4 movie: choose kind movie, codec hevc10 and one file".into());
        }
        if self.dynamic_hdr == Carry::Dv84 && self.codec != Hevc10 {
            return Some("Dolby Vision 8.4 is H.265 of 10 bits (4:2:0): choose the codec hevc10".into());
        }
        if self.dynamic_hdr == Carry::File {
            if self.dynamic_hdr_file.is_empty() {
                return Some("dynamic_hdr=file needs dynamic_hdr_file: a .json file of ST 2094-40 or an .xml file of HDR Vivid".into());
            }
            let f = abs_path(&self.dynamic_hdr_file);
            if !matches!(f.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(), Some("json" | "xml")) {
                return Some(format!("{}: metadata of ST 2094-40 is a .json file, of HDR Vivid an .xml file", self.dynamic_hdr_file));
            }
            if !f.is_file() {
                return Some(format!("the file of dynamic metadata {} is not there", self.dynamic_hdr_file));
            }
        }
        None
    }
}
