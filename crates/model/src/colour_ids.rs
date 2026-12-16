//! Names of colour spaces and display transforms in a project (I-5, E-3). What this version does not know is kept in the file as it is, named at
//! every opening and shown as something that is named too; an edit cannot set it. The spaces themselves are `pn_color`'s; a test in
//! `pn-commands` holds the two lists together.
use crate::model::*;
use std::collections::BTreeMap;

pub const SPACES: &[&str] = &[
    "slog3-sgamut3cine",
    "slog3-sgamut3",
    "slog2-sgamut",
    "nlog",
    "dlogm",
    "dlog-dgamut",
    "dlog2",
    "applelog",
    "applelog2",
    "clog2-cgamut",
    "clog3-cgamut",
    "clog3-rec2020",
    "clog-cgamut",
    "vlog-vgamut",
    "flog",
    "flog2",
    "flog2c",
    "logc3-awg3",
    "logc4-awg4",
    "bmdfilm5",
    "log3g10-rwg",
    "llog",
    "protune",
    "gplog",
    "gplog2",
    "ilog",
    "samsunglog",
    "milog",
    "olog",
    "olog2",
    "kinelog3",
    "hlg",
    "davinci-intermediate",
    "acescct",
    "acescc",
    "cineon",
    "rec709",
    "rec709-g22",
    "srgb",
    "rec709-scene",
    "display-p3",
    "p3d65-g26",
    "p3d65-g24",
    "rec2020",
    "pq",
    "p3d65-pq",
    "adobe-rgb",
    "dcdm",
    "linear-rec709",
    "linear-rec2020",
    "linear-p3d65",
    "acescg",
    "aces2065-1",
];
/// Other names of the same.
pub const ALIASES: &[&str] = &[
    "rec709-g24",
    "bt709",
    "slog3",
    "s-log3",
    "slog2",
    "n-log",
    "dlog",
    "d-log",
    "d-log-m",
    "d-log m",
    "d-log2",
    "d-log 2",
    "vlog",
    "clog2",
    "clog3",
    "clog",
    "logc3",
    "logc4",
    "apple-log",
    "apple log",
    "apple-log-2",
    "rec2020-hlg",
    "rec2020-pq",
    "hdr10",
    "p3",
    "di",
    "linear-ap1",
    "xyz",
    "dci-xyz",
];
/// Curves without a published formula: what a picture may have been recorded in, and nothing is converted into.
pub const CLOSED: &[&str] = &["vivolog", "zlog2", "bmdfilm4", "bmdfilm3", "bmdfilm6", "omlog400"];
/// Gamuts that a curve can have in place of its own ("nlog+ap1").
pub const GAMUTS: &[&str] = &["davinci-wide", "rec2020", "p3-d65", "sgamut3cine", "ap1", "ap0"];
pub const DRTS: &[&str] = &["pounce2", "pounce", "filmic", "aces", "aces2", "hue", "ocio", "none"];
/// The display transform of new projects.
pub const NEW: &str = "pounce2";
/// What the colours of the output stay in, its white, SDR in HDR and HDR in SDR: as they are stored ("" = the first, as it was before there was a choice).
pub const GAMUT_LIMITS: &[&str] = &["", "p3", "rec709"];
pub const WHITES: &[&str] = &["", "d60", "dci"];
pub const SDR_TO_HDR: &[&str] = &["", "expand"];
pub const HDR_TO_SDR: &[&str] = &["", "bt2408"];
/// What stands in for a space that is not known: for what is shown, what is graded in, what a clip is.
pub const OUTPUT: &str = "Rec.709 Gamma 2.4";
pub const WORKING: &str = "DaVinci Intermediate";
pub const INPUT: &str = "Rec.709 Gamma 2.4";
pub const DRT: &str = "Pounce";

pub fn known_space(id: &str) -> bool {
    delivered(id) || crate::own_spaces::known(id)
}
/// What a picture may have been recorded in.
pub fn known_input(id: &str) -> bool {
    known_space(id) || CLOSED.contains(&id.trim().to_ascii_lowercase().as_str())
}
/// One that Pounce has.
pub fn delivered(id: &str) -> bool {
    let id = id.trim().to_ascii_lowercase();
    SPACES.contains(&&*id) || ALIASES.contains(&&*id) || id.split_once('+').is_some_and(|(curve, gamut)| SPACES.contains(&curve) && GAMUTS.contains(&gamut))
}
pub fn known_drt(id: &str) -> bool {
    DRTS.contains(&id)
}
/// The texts of nodes and effects that name a space; nothing stands in for the one a node works in.
const NAMED: [(&str, &str); 3] = [("in_space", "input colour space"), ("out_space", "output colour space"), ("node_space", "colour space of a node")];
/// The keys under which a timeline names a colour space (`unknown`): what it is shown in, the LUTs of a grade, what nodes and effects work in, how a clip
/// reads its recording.
const KEYS: [&str; 7] = ["output", "lut_input", "lut_output", "in_space", "out_space", "node_space", "space"];
/// The text of a timeline (as this version writes it) may name a colour space that this version does not know: it has a text under one of `KEYS`
/// (or under the object of one, as a value that is off) that is no space that is known.
pub(crate) fn may_be_unknown(text: &str) -> bool {
    // (nearly every timeline has none of these keys at all)
    if !KEYS.iter().any(|k| text.contains(&format!("\"{k}\""))) {
        return false;
    }
    crate::timelines::any_text(text, &mut |key, around, s| {
        if !(KEYS.contains(&key) || KEYS.contains(&around)) || s.is_empty() {
            return false;
        }
        let s = if s.contains('\\') { serde_json::from_str::<String>(&format!("\"{s}\"")).unwrap_or_default() } else { s.to_string() };
        s != "native" && s != LAB && !known_input(&s) && !known_drt(&s)
    })
}
/// What a node may work on that is no colour space: CIE L*a*b*.
pub const LAB: &str = "lab";
pub const OWN: &str = "the space it works in";

/// A name that this version does not know.
#[derive(Clone, Debug, PartialEq)]
pub struct Unknown {
    /// "the project", "media 4 'C0001.MP4'": the first object that names it, and how many more do.
    pub of: String,
    pub more: usize,
    /// "output colour space", "display transform" …
    pub what: &'static str,
    pub id: String,
    /// What stands in for it; empty = it has no effect.
    pub shown: &'static str,
}
impl Unknown {
    /// The sentence of the model about it.
    pub fn line(&self) -> String {
        let (of, what, id, shown, more) = (&self.of, self.what, crate::load::short(&self.id), self.shown, self.more);
        match (shown, more) {
            ("", _) => format!("{of}: its {what} '{id}' is unknown, it has no effect"),
            (_, 0) => format!("{of}: its {what} '{id}' is unknown, {shown} stands in for it"),
            _ => format!("{of}: its {what} '{id}' is unknown, {shown} stands in for it, here and in {more} more"),
        }
    }
}
type Say<'a> = &'a mut dyn FnMut(&'static str, &str, &'static str);

pub fn pipeline(p: &ColorPipeline, say: Say) {
    if !p.lut_input.is_empty() && p.lut_input != "native" && !known_space(&p.lut_input) {
        say("LUT input", &p.lut_input, INPUT);
    }
    if !p.lut_output.is_empty() && !known_space(&p.lut_output) {
        say("LUT output", &p.lut_output, INPUT);
    }
}
/// Parameters of a node or an effect.
pub fn params(set: &crate::params::ParamSet, say: Say) {
    for (key, what) in NAMED {
        let id = set.find(key).and_then(|v| v.text.as_deref()).unwrap_or("");
        if !id.is_empty() && !known_space(id) && !(key == "node_space" && id == LAB) {
            say(what, id, OWN);
        }
    }
}
pub fn settings(c: &ColorSettings, say: Say) {
    if !known_space(&c.output) {
        say("output colour space", &c.output, OUTPUT);
    }
    if !known_space(&c.working) {
        say("working colour space", &c.working, WORKING);
    }
    if !known_drt(&c.drt) {
        say("display transform", &c.drt, DRT);
    }
    for (what, id, known) in [
        ("gamut limit", &c.gamut_limit, GAMUT_LIMITS),
        ("white", &c.white, WHITES),
        ("mapping of SDR into HDR", &c.sdr_to_hdr, SDR_TO_HDR),
        ("mapping of HDR into SDR", &c.hdr_to_sdr, HDR_TO_SDR),
    ] {
        if !known.contains(&id.as_str()) {
            say(what, id, "")
        }
    }
}
pub fn media(m: &MediaItem, say: Say) {
    let id = m.color_space();
    if !id.is_empty() && !known_input(id) {
        say("colour space", id, INPUT);
    }
}
/// How a clip, or a take of it, reads its recording.
pub fn reading(c: &Clip, say: Say) {
    for r in std::iter::once(&c.input).chain(c.takes.iter().map(|t| &t.input)) {
        if !r.space.is_empty() && !known_input(&r.space) {
            say("colour space", &r.space, INPUT);
        }
    }
}
pub fn rule(r: &CameraRule, say: Say) {
    for part in r.parts() {
        if let crate::camera_rules::Asks::Space(id) = part {
            if !id.is_empty() && !known_input(id) {
                say("camera rule", id, "");
            }
        }
    }
}
pub fn grade(g: &Grade, say: Say) {
    pipeline(&g.pipeline, say);
    g.nodes.iter().for_each(|n| params(&n.params, say));
}
/// Every name in a project that this version does not know, one by one: what it is for and the first object with it.
pub fn unknown(p: &Project) -> Vec<Unknown> {
    let short = crate::load::short;
    let mut found: Vec<Unknown> = vec![];
    let mut at: BTreeMap<(&'static str, String), usize> = BTreeMap::new();
    let mut add = |of: &dyn Fn() -> String, what: &'static str, id: &str, shown: &'static str| {
        let key = (what, id.to_string());
        match at.get(&key) {
            Some(i) => found[*i].more += 1,
            None => {
                at.insert(key, found.len());
                found.push(Unknown { of: of(), more: 0, what, id: id.into(), shown });
            }
        }
    };
    let the_project = || "the project".to_string();
    settings(&p.color, &mut |w, id, s| add(&the_project, w, id, s));
    pipeline(&p.color.defaults, &mut |w, id, s| add(&the_project, w, id, s));
    for t in p.targets.iter().filter(|t| !t.drt.is_empty() && !known_drt(&t.drt)) {
        add(&the_project, "display transform", &t.drt, DRT);
    }
    for r in &p.camera_rules {
        rule(r, &mut |w, id, s| add(&the_project, w, id, s));
        pipeline(&r.pipeline, &mut |w, id, s| add(&the_project, w, id, s));
    }
    for (k, m) in &p.media {
        let me = || format!("media {k} '{}'", short(&m.name));
        media(m, &mut |w, id, s| add(&me, w, id, s));
        pipeline(&m.pipeline, &mut |w, id, s| add(&me, w, id, s));
        m.grades.iter().for_each(|g| grade(g, &mut |w, id, x| add(&me, w, id, x)));
    }
    for s in p.sequences.values() {
        let me = || format!("timeline {} '{}'", s.id, short(&s.name));
        if !s.output.is_empty() && !known_space(&s.output) {
            add(&me, "output colour space", &s.output, OUTPUT);
        }
        s.grade.iter().for_each(|g| grade(g, &mut |w, id, x| add(&me, w, id, x)));
        s.picture_fx().for_each(|e| params(&e.params, &mut |w, id, x| add(&me, w, id, x)));
        for c in s.tracks().flat_map(|t| &t.clips) {
            let me = || format!("clip {} '{}' of '{}'", c.id, short(&c.name), short(&s.name));
            reading(c, &mut |w, id, x| add(&me, w, id, x));
            c.grade.iter().chain(&c.versions).for_each(|g| grade(g, &mut |w, id, x| add(&me, w, id, x)));
            c.fx.iter().for_each(|e| params(&e.params, &mut |w, id, x| add(&me, w, id, x)));
        }
    }
    for (k, g) in &p.comps {
        let me = || format!("composition {k} '{}'", short(&g.name));
        g.visit(&mut |n| params(&n.params, &mut |w, id, x| add(&me, w, id, x)));
    }
    for g in &p.groups {
        let me = || format!("grade group {} '{}'", g.id, short(&g.name));
        g.graphs().for_each(|x| grade(x, &mut |w, id, s| add(&me, w, id, s)));
        g.fx.iter().for_each(|e| params(&e.params, &mut |w, id, s| add(&me, w, id, s)));
    }
    for x in &p.stills {
        let me = || format!("still {} '{}'", x.id, short(&x.name));
        grade(&x.grade, &mut |w, id, s| add(&me, w, id, s));
    }
    found
}
