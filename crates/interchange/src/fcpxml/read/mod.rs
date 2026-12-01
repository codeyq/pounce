//! Documents of Final Cut Pro as timelines. This file has the document and the types; resources, stories, clips and lanes have their own.
mod assets;
mod clips;
mod lanes;
mod story;

use clips::frame_rate;
use lanes::{add, relink, tracks};
use story::is_story;

use super::adjust::{self, Local, Sizes};
use super::resources::parse_format_name;
use super::{CONFORM, REEL_KEY, title};
use crate::build::{Cut, Draft, Import, TrackDraft};
use crate::clock::can_drop;
use crate::exact::{SPEEDS, parse_secs, scale, time_ratio};
use crate::media::Source;
use crate::xml::{self, Element, parse_bool, parse_i64};
use crate::{transitions, url};
use pn_base::*;
use pn_model::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

const MAX_PLACES: usize = 1_000_000;
const MAX_LANE: i64 = 1000;

pub(crate) fn read(bytes: &[u8], imp: &mut Import) -> Result<()> {
    let root = xml::parse(bytes)?;
    ensure!(root.name == "fcpxml", "the root element is <{}>, not <fcpxml>", root.name);
    let version = root.get("version").unwrap_or("");
    if !["1.8", "1.9"].contains(&version) && super::FcpxmlVersion::named(version).is_none() {
        imp.notes.assumed("an FCPXML version that is not 1.8 to 1.14 is read as 1.14", version);
    }
    let mut r = Reader {
        imp,
        formats: HashMap::new(),
        assets: HashMap::new(),
        effects: HashMap::new(),
        uids: HashMap::new(),
        media: HashMap::new(),
        nested: HashMap::new(),
        link: 0,
    };
    r.resources(root.child("resources"));
    let (mut projects, mut clips) = (vec![], vec![]);
    collect(&root, &mut projects, &mut clips);
    ensure!(!projects.is_empty() || !clips.is_empty(), "the document contains no project and no clip");
    for p in projects {
        let name = p.get("name").unwrap_or("Project");
        match p.child("sequence") {
            Some(s) => drop(r.timeline(name, s, true)),
            None => r.imp.notes.dropped("a project without a sequence", name),
        }
    }
    for c in clips {
        r.event_clip(c);
    }
    Ok(())
}
/// Projects and the clips of events, wherever libraries, events and folders keep them.
fn collect<'a>(e: &'a Element, projects: &mut Vec<&'a Element>, clips: &mut Vec<&'a Element>) {
    for c in e.elements() {
        match c.name.as_str() {
            "project" => projects.push(c),
            "library" | "event" | "collection-folder" => collect(c, projects, clips),
            "asset-clip" | "clip" | "ref-clip" | "mc-clip" | "sync-clip" | "audition" => clips.push(c),
            _ => {}
        }
    }
}
fn time(e: &Element, attr: &str) -> Option<Time> {
    e.get(attr).and_then(parse_secs)
}
fn lane_of(e: &Element) -> i64 {
    e.get("lane").and_then(parse_i64).unwrap_or(0).clamp(-MAX_LANE, MAX_LANE)
}
fn disabled(e: &Element) -> bool {
    e.get("enabled").and_then(parse_bool) == Some(false)
}

#[derive(Copy, Clone, Default)]
struct Format {
    rate: Option<FrameRate>,
    size: Option<(u32, u32)>,
}
#[derive(Clone, Default)]
struct Asset {
    source: Source,
    start: Time,
    duration: Time,
    video: bool,
    /// Channels per audio stream, empty without sound.
    streams: Vec<u32>,
    format: Format,
    still: bool,
}
/// A nested timeline that has been read.
#[derive(Clone, Default)]
struct Nested {
    handle: Id,
    start: Time,
    size: (u32, u32),
    picture: bool,
    sound: bool,
    angles: Vec<String>,
}
#[derive(Copy, Clone, PartialEq)]
enum Kind {
    Picture,
    Sound,
    Caption,
}
/// A clip with its lane, not yet on a track.
struct Place {
    kind: Kind,
    lane: i64,
    role: String,
    clip: Clip,
    cuts: Vec<Cut>,
    /// One half of a clip whose picture or sound is switched off: detached sound, or the picture it was detached from.
    half: bool,
}
#[derive(Default)]
struct Story {
    rate: FrameRate,
    size: (u32, u32),
    places: Vec<Place>,
    markers: Vec<Marker>,
}
/// What an element itself (not what is anchored to it) has put on the timeline.
#[derive(Default)]
struct Own {
    places: Vec<usize>,
    start: Time,
    end: Time,
}
/// How element time becomes source time.
#[derive(Clone)]
struct Mapping {
    /// (element time, source time), empty = as it is.
    points: Vec<(Time, Time)>,
    smooth: bool,
    /// Source seconds per element second where the rate is conformed.
    conform: f64,
    mode: RetimeMode,
    pitch: bool,
}
struct Reader<'a, 'x, 'b> {
    imp: &'a mut Import<'b>,
    formats: HashMap<&'x str, Format>,
    assets: HashMap<&'x str, Asset>,
    /// Names of effects, and what they are in every language.
    effects: HashMap<&'x str, &'x str>,
    uids: HashMap<&'x str, &'x str>,
    media: HashMap<&'x str, &'x Element>,
    nested: HashMap<String, Nested>,
    link: Id,
}
