//! The clips of the Color page's strip (Shots): what is graded, the filters, and the two orders. Agents get the same sets by the selectors
//! (`graded`, `flag:`, `camera:`, `space:` …) and the order by `timeline_get(events=source)`.
use pn_model::*;

/// A clip of a visible video track: its place in the order of the programme (from 1) and its track (from 0).
#[derive(Clone)]
pub struct Shot {
    pub clip: ClipRef,
    pub number: usize,
    pub track: usize,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Filter {
    #[default]
    All,
    Ungraded,
    Graded,
    Windows,
    Label(LabelColor),
    /// None: any flag, of the clip or of its media.
    Flag(Option<LabelColor>),
    /// The model of the camera, as the recording says it.
    Camera(String),
    /// The colour space that the recording is taken for.
    Space(String),
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Order {
    /// As they are shown one after the other (A).
    #[default]
    Record,
    /// As they were recorded (C).
    Source,
}
/// A node that changes the picture, or is set up to.
fn does(n: &Node) -> bool {
    let s = n.schema();
    let moving = s.defs.iter().any(|d| n.params.animated(d.id)) || n.windows.iter().any(|w| schemas::window().defs.iter().any(|d| w.params.animated(d.id)));
    let set = |d: &pn_model::params::ParamDef| n.params.find(d.id).is_some() && !n.params.is_default(d.id);
    let group = ["primary", "wheels", "log", "hdr", "mixer", "softclip", "detail", "nr", "key"];
    n.kind != NodeType::Corrector
        || !n.windows.is_empty()
        || n.key_in != 0
        || !n.lut.is_empty()
        || n.curves != Curves::default()
        || moving
        || s.defs.iter().any(|d| (group.contains(&d.group) || d.id == "qual_on") && set(d))
}
/// Any node of its grade does something: an empty first node is no grade.
pub fn graded(c: &Clip) -> bool {
    c.grade.as_ref().is_some_and(|g| g.nodes.len() > 1 || g.nodes.iter().any(does))
}
fn media<'a>(p: &'a Project, c: &Clip) -> Option<&'a MediaItem> {
    p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media).map(|m| &**m)
}
/// The camera of a clip's recording; "" = not known.
pub fn camera<'a>(p: &'a Project, c: &Clip) -> &'a str {
    media(p, c).map_or("", |m| m.info.camera())
}
/// The colour space of a clip's recording.
pub fn space<'a>(p: &'a Project, c: &'a Clip) -> Option<&'a str> {
    media(p, c).map(|m| if c.input.space.is_empty() { m.color_space() } else { c.input.space.as_str() })
}
/// Seconds of timecode at which a clip was recorded: where it begins in its recording (the smallest source time). Without a timecode the file
/// begins at 0.
pub fn recorded(p: &Project, c: &Clip) -> Option<f64> {
    let m = media(p, c)?;
    let rate = m.info.tc_rate.or(m.info.video.first().map(|v| v.rate)).filter(|r| r.num > 0);
    // timecode counts frames: two rates that count alike agree
    Some(rate.map_or(c.src_in.secs(), |r| m.info.start_tc.unwrap_or(0) as f64 / r.nominal() as f64 + c.src_in.secs() * r.fps() / r.nominal() as f64))
}
impl Filter {
    /// As it is written: graded, label:teal, flag, flag:pink, camera:X-T5, space:slog3.
    pub fn of(s: &str) -> pn_base::Result<Filter> {
        let (k, v) = s.split_once(':').map_or((s, None), |(k, v)| (k, Some(v.trim())));
        let colour = |v: &str| serde_json::from_value::<LabelColor>(serde_json::json!(v.to_ascii_lowercase())).ok().filter(|c| *c != LabelColor::None).ok_or_else(|| pn_base::anyhow!("'{v}' is no colour of a label"));
        Ok(match (k.trim(), v) {
            ("all", None) => Filter::All,
            ("graded", None) => Filter::Graded,
            ("ungraded", None) => Filter::Ungraded,
            ("windows", None) => Filter::Windows,
            ("flag", None) => Filter::Flag(None),
            ("flag", Some(v)) => Filter::Flag(Some(colour(v)?)),
            ("label", Some(v)) => Filter::Label(colour(v)?),
            ("camera", Some(v)) if !v.is_empty() => Filter::Camera(v.into()),
            ("space", Some(v)) if !v.is_empty() => Filter::Space(v.into()),
            _ => pn_base::bail!("filter: '{s}' is none. Use all, graded, ungraded, windows, flag, flag:<colour>, label:<colour>, camera:<model> or space:<id>"),
        })
    }
    /// How it is written.
    pub fn text(&self) -> String {
        let word = |l: &LabelColor| serde_json::to_value(l).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
        match self {
            Filter::All => "all".into(),
            Filter::Ungraded => "ungraded".into(),
            Filter::Graded => "graded".into(),
            Filter::Windows => "windows".into(),
            Filter::Label(l) => format!("label:{}", word(l)),
            Filter::Flag(None) => "flag".into(),
            Filter::Flag(Some(l)) => format!("flag:{}", word(l)),
            Filter::Camera(m) => format!("camera:{m}"),
            Filter::Space(s) => format!("space:{s}"),
        }
    }
    pub fn keeps(&self, p: &Project, c: &Clip) -> bool {
        match self {
            Filter::All => true,
            Filter::Ungraded => !graded(c),
            Filter::Graded => graded(c),
            Filter::Windows => c.grade.as_ref().is_some_and(|g| g.nodes.iter().any(|n| !n.windows.is_empty())),
            Filter::Label(l) => c.label == *l,
            Filter::Flag(None) => !p.flags_seen(c).is_empty(),
            Filter::Flag(Some(f)) => p.flags_seen(c).contains(f),
            Filter::Camera(m) => camera(p, c) == m,
            Filter::Space(s) => space(p, c) == Some(s),
        }
    }
    /// What it keeps is not in the clip alone.
    pub fn asks_media(&self) -> bool {
        matches!(self, Filter::Flag(_) | Filter::Camera(_) | Filter::Space(_))
    }
}
/// The clips that a filter keeps, in an order; and how many there are of them all.
pub fn shots(p: &Project, seq: &Sequence, filter: &Filter, order: Order) -> (Vec<Shot>, usize) {
    let mut all: Vec<(ClipRef, usize)> = seq.video.iter().enumerate().filter(|(_, t)| !t.muted).flat_map(|(i, t)| t.clips.iter().map(move |c| (c.clone(), i))).collect();
    all.sort_by_key(|(c, i)| (c.start, *i));
    let total = all.len();
    let mut v: Vec<Shot> = all.into_iter().enumerate().filter(|(_, (c, _))| filter.keeps(p, c)).map(|(n, (clip, track))| Shot { clip, number: n + 1, track }).collect();
    if order == Order::Source {
        // what was recorded at the same moment: by reel and name, so that the cameras stand beside each other in the same order; what was not
        // recorded comes last
        let key = |s: &Shot| {
            let m = media(p, &s.clip);
            (recorded(p, &s.clip).unwrap_or(f64::INFINITY), m.map_or("", |m| m.field("reel")).to_string(), m.map_or(String::new(), |m| m.name.clone()))
        };
        v.sort_by_cached_key(|s| {
            let (t, reel, name) = key(s);
            (ordered(t), reel, name, s.number)
        });
    }
    (v, total)
}
/// Seconds as a number that sorts (a hundredth of a millisecond apart is the same moment).
fn ordered(t: f64) -> i64 {
    if t.is_finite() { (t * 1e5).round() as i64 } else { i64::MAX }
}
