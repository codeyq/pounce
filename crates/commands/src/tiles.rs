//! Pictures beside each other that a colourist compares (color-versions, color-split-compare): a clip with each of its versions, beside stills, other clips,
//! its neighbours or a reference. What agents get as a sheet (`frame_sheet`) and what the viewer shows are made of these.
use pn_base::*;
use pn_model::*;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum With {
    #[default]
    Versions,
    Stills,
    Clips,
    Neighbours,
    Reference,
}
impl With {
    pub const ALL: [With; 5] = [With::Versions, With::Stills, With::Clips, With::Neighbours, With::Reference];
    pub const NAMES: [&str; 5] = ["versions", "stills", "clips", "neighbours", "reference"];
    pub fn name(self) -> &'static str {
        With::NAMES[self as usize]
    }
    pub fn of(s: &str) -> Option<With> {
        With::ALL.into_iter().find(|w| w.name() == s)
    }
}
/// What a tile is a picture of.
#[derive(Clone)]
pub enum Of {
    /// The timeline as it is.
    Now,
    /// Without grades and effects.
    Plain,
    /// The timeline of another state of the project.
    State(ProjectRef),
    /// The picture of a still.
    File(PathBuf),
}
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Version { index: usize, shared: bool },
    Still(Id),
    Clip(Id),
    Plain,
}
#[derive(Clone)]
pub struct Tile {
    pub of: Of,
    pub t: Time,
    pub what: What,
    pub name: String,
    /// It is what is seen now.
    pub current: bool,
}
/// The middle of a clip, where a clip is shown that is not the one at the playhead.
pub fn middle(seq: &Sequence, c: &Clip) -> Time {
    seq.rate.snap_down(c.start + c.dur / 2)
}
/// A frame of a clip: first, middle, last, a share of it (25%) or a time in it (12f, 1.5).
pub fn frame_of(seq: &Sequence, c: &Clip, place: &str) -> Result<Time> {
    let last = (c.end() - seq.rate.frame_dur()).max(c.start);
    let x = match place {
        "first" => c.start,
        "last" => last,
        "middle" => c.start + c.dur / 2,
        s => match s.strip_suffix('%').map(|n| n.trim().parse::<f64>()) {
            Some(Ok(n)) if (0.0..=100.0).contains(&n) => c.start + c.dur.mul_f64(n / 100.0),
            Some(_) => bail!("frame: {s} is no share of a clip: 0% to 100%"),
            None => c.start + crate::args::parse_dur(&serde_json::json!(s), seq.rate).with_context(|| format!("frame: {s} is neither first, middle, last, a share (25%) nor a time in the clip (12f, 1.5)"))?,
        },
    };
    Ok(seq.rate.snap_down(x.clamp(c.start, last)))
}
fn now(c: &Clip, t: Time) -> Tile {
    Tile { of: Of::Now, t, what: What::Clip(c.id), name: c.name.to_string(), current: true }
}
/// Every version of a clip, those of its own and those that its source shares, at a time.
pub fn versions(p: &ProjectRef, seq: &Sequence, c: &Clip, t: Time) -> Result<Vec<Tile>> {
    let mut out = vec![];
    for (index, v) in crate::tools::color::versions_of(p, c).into_iter().enumerate() {
        let of = match v.current {
            true => Of::Now,
            false => Of::State(with_version(p, seq.id, c.id, crate::tools::color::version_grade(p, c, index))?),
        };
        let name = if v.name.is_empty() { (index + 1).to_string() } else { v.name };
        out.push(Tile { of, t, what: What::Version { index, shared: v.shared }, name, current: v.current })
    }
    Ok(out)
}
/// The project with another grade of a clip in use.
pub fn with_version(p: &ProjectRef, seq: Id, clip: Id, grade: Option<Arc<Grade>>) -> Result<ProjectRef> {
    let mut q = Project::clone(p);
    let k = q.clip_mut(seq, clip)?;
    (k.grade, k.grade_off) = (grade, false);
    Ok(Arc::new(q))
}
fn still(s: &Still) -> Tile {
    Tile { of: Of::File(s.image_path.clone().into()), t: Time::ZERO, what: What::Still(s.id), name: s.name.clone(), current: false }
}
/// A clip as it is, then stills (no ids: every one).
pub fn stills(p: &Project, c: &Clip, t: Time, ids: &[Id]) -> Result<Vec<Tile>> {
    for i in ids {
        ensure!(p.stills.iter().any(|s| s.id == *i), "no still:{i}")
    }
    let mut out = vec![now(c, t)];
    out.extend(p.stills.iter().filter(|s| ids.is_empty() || ids.contains(&s.id)).map(still));
    ensure!(out.len() > 1, "there is no still to compare with");
    Ok(out)
}
/// A clip at a time and others at their middle, each once.
pub fn clips(seq: &Sequence, c: &Clip, t: Time, others: &[Id]) -> Result<Vec<Tile>> {
    let mut list = vec![c.id];
    list.extend(others);
    Ok(beside(seq, c, t, crate::applies::pictures(seq, list)?))
}
fn beside(seq: &Sequence, c: &Clip, t: Time, list: Vec<Id>) -> Vec<Tile> {
    let mut seen = std::collections::BTreeSet::new();
    let one = |k: &Clip| if k.id == c.id { now(c, t) } else { Tile { t: middle(seq, k), current: false, ..now(k, t) } };
    list.into_iter().filter(|k| seen.insert(*k)).filter_map(|k| seq.clip(k).map(|k| one(k))).collect()
}
/// A clip between the one before and the one behind it on its track.
pub fn neighbours(seq: &Sequence, c: &Clip, t: Time) -> Result<Vec<Tile>> {
    let tr = seq.video.iter().find(|t| t.index_of(c.id).is_some()).context("no track")?;
    let i = tr.index_of(c.id).context("no clip")?;
    let near = |k: Option<usize>| k.and_then(|k| tr.clips.get(k)).map(|c| c.id);
    let list: Vec<Id> = [near(i.checked_sub(1)), Some(c.id), near(Some(i + 1))].into_iter().flatten().collect();
    ensure!(list.len() > 1, "clip:{} has no neighbours", c.id);
    Ok(beside(seq, c, t, list))
}
/// A clip beside a reference: a still, another clip, or itself without grades and effects (none).
pub fn reference(p: &Project, seq: &Sequence, c: &Clip, t: Time, to: Option<&str>) -> Result<Vec<Tile>> {
    let plain = Tile { of: Of::Plain, what: What::Plain, name: "without grades and effects".into(), current: false, ..now(c, t) };
    let other = match to.map(str::trim).filter(|s| !s.is_empty()) {
        None => plain,
        Some(s) => {
            let id = crate::parse_id(s).with_context(|| format!("reference: '{s}' is neither a still (still:3) nor a clip (clip:5)"))?;
            match s.split(':').next() {
                Some("still") => p.stills.iter().find(|x| x.id == id).map(still).with_context(|| format!("no still:{id}"))?,
                Some("clip") => {
                    let k = seq.clip(id).filter(|_| seq.video.iter().any(|t| t.index_of(id).is_some())).with_context(|| format!("no picture of clip:{id} in '{}'", seq.name))?;
                    Tile { t: middle(seq, k), current: false, ..now(k, t) }
                }
                _ => bail!("reference: '{s}' is neither a still (still:3) nor a clip (clip:5)"),
            }
        }
    };
    Ok(vec![now(c, t), other])
}
/// Columns and rows in which so many pictures stand.
pub fn grid(n: usize) -> (usize, usize) {
    let cols = (n as f64).sqrt().ceil().max(1.0) as usize;
    (cols, n.div_ceil(cols).max(1))
}
