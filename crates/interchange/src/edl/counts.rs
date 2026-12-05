//! What a list counts by. A CMX list does not say its frame rate, but it is written in it: an event without a speed is as long in its source as in the film,
//! and where one of the two goes over more full seconds than the other, that is so at one rate only. A list that says nothing in that way (a few short
//! events) is read as its project makes timelines, or as all of its media count. A source may count by itself (a sound recorder at 30 in a film at 23.976).
use super::read::{Doc, Event, file, is_drop, key, name};
use super::{AUX, BLACK, C_RATE, C_REEL};
use crate::build::{Import, called};
use crate::clock::{can_drop, day, parse_label};
use pn_base::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub(super) struct Counts {
    pub rate: FrameRate,
    /// Sources that count otherwise, by `source`.
    own: HashMap<String, FrameRate>,
}
impl Counts {
    pub fn of(&self, e: &Event) -> FrameRate {
        if self.own.is_empty() { self.rate } else { self.own.get(&source(e)).copied().unwrap_or(self.rate) }
    }
}
/// What one clock counted: a tape or card, else a file.
fn source(e: &Event) -> String {
    if e.reel.eq_ignore_ascii_case(AUX) || e.reel.eq_ignore_ascii_case(BLACK) { key(e) } else { e.reel.clone() }
}
const N24: FrameRate = FrameRate::new(24000, 1001);
const N30: FrameRate = FrameRate::new(30000, 1001);
const N60: FrameRate = FrameRate::new(60000, 1001);
const fn whole(n: i32) -> FrameRate {
    FrameRate::new(n, 1)
}
/// Of two that count alike the one that is met more often comes first.
const ALL: [FrameRate; 12] = [N24, whole(24), whole(25), N30, whole(30), whole(48), whole(50), N60, whole(60), whole(100), FrameRate::new(120_000, 1001), whole(120)];

fn field(tc: &str) -> i64 {
    tc.rsplit([':', ';', '.', ',']).next().and_then(|f| f.parse().ok()).unwrap_or(0)
}
/// How many frames lie between two timecodes of an event.
fn frames(doc: &Doc, e: &Event, i: usize, rate: FrameRate) -> Option<i64> {
    let drop = is_drop(e, i, doc.marked);
    let (a, b) = (parse_label(rate, &e.tc[i], drop)?, parse_label(rate, &e.tc[i + 1], drop)?);
    Some(if b < a { b + day(rate, drop) - a } else { b - a })
}
/// Plays as it was recorded, as far as the event says: from a source with timecode, with no speed.
fn plain(e: &Event) -> bool {
    e.motion.is_none() && e.comment("FREEZE FRAME").is_none() && e.tc[0] != e.tc[1] && e.tc[2] != e.tc[3] && !e.reel.eq_ignore_ascii_case(BLACK)
}
/// Source and place are as long as each other. (Avid ends the source of a sound a frame later.)
pub(super) fn even(e: &Event, src: i64, rec: i64) -> bool {
    src == rec || (e.sound() && (src - rec).abs() == 1)
}
fn agrees(doc: &Doc, e: &Event, rate: FrameRate) -> bool {
    frames(doc, e, 0, rate).zip(frames(doc, e, 2, rate)).is_some_and(|(s, r)| s == r || (e.sound() && s == r + 1))
}
/// Whether the two lengths depend on what is counted by: one goes over more full seconds than the other.
fn tells(e: &Event) -> bool {
    let full = |i: usize| parse_label(whole(1000), &e.tc[i], false).map(|n| n / 1000);
    let over = |i: usize| full(i + 1).zip(full(i)).map(|(b, a)| (b - a).rem_euclid(86_400));
    over(0) != over(2)
}

/// What the events of a list say of its rate by their lengths.
struct Lengths<'a> {
    doc: &'a Doc,
    told: Vec<&'a Event>,
    drop: bool,
    /// The highest frame of the film's timecodes. (A source may count otherwise.)
    top: i64,
}
impl Lengths<'_> {
    fn of(doc: &Doc) -> Lengths<'_> {
        let told = doc.events.iter().filter(|e| plain(e) && tells(e)).take(5000).collect();
        let top = doc.events.iter().flat_map(|e| &e.tc[2..]).map(|t| field(t)).max().unwrap_or(0);
        Lengths { doc, told, drop: doc.events.iter().any(|e| is_drop(e, 2, doc.marked)), top }
    }
    /// How many events are as long in their source as in the film at a rate.
    fn votes(&self, r: FrameRate) -> usize {
        let fits = r.nominal() > self.top && (!self.drop || can_drop(r));
        if fits { self.told.iter().filter(|e| agrees(self.doc, e, r)).count() } else { 0 }
    }
    /// The rate at which most of them are.
    fn rate(&self) -> Option<FrameRate> {
        let best = ALL.into_iter().map(|r| (self.votes(r), r)).rev().max_by_key(|v| v.0)?;
        (best.0 * 2 > self.told.len()).then_some(best.1)
    }
}
/// What a CMX list counts by, where its events tell: frames a second.
pub fn told(bytes: &[u8]) -> Option<i64> {
    let (p, opts) = (pn_model::Project::default(), crate::ImportOptions::default());
    let text = crate::text::decode(bytes, None).ok()?.text;
    let doc = super::read::parse(&text, &mut Import::new(&p, &opts)).ok()?;
    Lengths::of(&doc).rate().map(|r| r.nominal())
}

pub(super) fn counts(doc: &Doc, imp: &mut Import) -> Counts {
    let rate = film(doc, imp);
    Counts { rate, own: own(doc, rate, imp) }
}
fn film(doc: &Doc, imp: &mut Import) -> FrameRate {
    if let Some(r) = imp.opts.rate {
        return r;
    }
    if let Some(r) = doc.events.iter().find_map(|e| FrameRate::parse(e.comment(C_RATE)?)).filter(|r| crate::build::sane_rate(*r)) {
        return r;
    }
    const WHAT: &str = "the list states no frame rate";
    // how its media count, where all of those that are known count alike
    let known: Vec<Option<FrameRate>> = doc.events.iter().filter(|e| !e.reel.eq_ignore_ascii_case(BLACK)).map(|e| media(e, imp)).collect();
    let alike = known.iter().flatten().next().copied().filter(|r| known.iter().flatten().all(|o| o == r));
    let lengths = Lengths::of(doc);
    if let Some(r) = lengths.rate() {
        let as_many = |o: &FrameRate| lengths.votes(*o) == lengths.votes(r);
        let first = [Some(imp.rate).filter(|_| imp.chosen), alike.filter(|a| a.nominal() == r.nominal()), Some(imp.rate)];
        let r = first.into_iter().flatten().find(as_many).unwrap_or(r);
        let how = if r == imp.rate { format!("{r} fps") } else { format!("{r} fps, as its timecodes count") };
        imp.notes.assumed(WHAT, how);
        return r;
    }
    // nothing tells: as all of its media count, if they are there (pictures of 50 and 60 a second are mostly cut at fewer: their frames have to be in the list)
    let all = doc.events.iter().flat_map(|e| &e.tc).map(|t| field(t)).max().unwrap_or(0);
    let fits = |r: FrameRate| r.nominal() > all && (!lengths.drop || can_drop(r));
    let media = alike.filter(|r| known.iter().all(Option::is_some) && fits(*r) && (r.nominal() <= 30 || all >= r.nominal() / 2));
    if let Some(r) = media.filter(|r| *r != imp.rate) {
        imp.notes.assumed(WHAT, format!("{r} fps, as its media; rate says another one"));
        return r;
    }
    // (so many timecodes that none is above 24 by chance)
    let labels: BTreeSet<&String> = doc.events.iter().flat_map(|e| &e.tc).collect();
    let pal = all == 24 && (25.0f64 / 30.0).powi(labels.len().min(1000) as i32) < 0.05;
    let guess = [Some(imp.rate), Some(whole(25)).filter(|_| pal), Some(N30), Some(whole(25)), Some(whole(30)), Some(N60), Some(whole(60)), Some(whole(120))];
    let guess = guess.into_iter().flatten().find(|r| fits(*r)).unwrap_or(imp.rate);
    imp.notes.assumed(WHAT, format!("{guess} fps"));
    guess
}
/// How the recording of an event counts, if the project has it.
fn media(e: &Event, imp: &Import) -> Option<FrameRate> {
    let file = called(file(e));
    let reel = e.comment(C_REEL).or(e.comment("TAPE NAME")).unwrap_or(if e.reel.eq_ignore_ascii_case(AUX) { "" } else { &e.reel });
    [file, called(name(e))].iter().find_map(|n| imp.counts.get(n)).copied().or_else(|| imp.counts.get(&crate::media::reel_name(reel)).copied()).flatten()
}
/// Sources whose timecodes do not exist in the film, or are as long as their places only as their recording counts.
fn own(doc: &Doc, rate: FrameRate, imp: &mut Import) -> HashMap<String, FrameRate> {
    let mut of: HashMap<String, Vec<&Event>> = HashMap::new();
    for e in doc.events.iter().filter(|e| !e.reel.eq_ignore_ascii_case(BLACK)) {
        of.entry(source(e)).or_default().push(e)
    }
    // in time, to a frame of the coarser one and the frame more of a sound
    let same = |e: &Event, r: FrameRate| {
        let lengths = frames(doc, e, 0, r).zip(frames(doc, e, 2, rate));
        lengths.is_some_and(|(s, f)| (s as f64 / r.fps() - f as f64 / rate.fps()).abs() < 2.0 / r.nominal().min(rate.nominal()) as f64)
    };
    let mut out = HashMap::new();
    for (k, events) in of {
        let top = events.iter().flat_map(|e| &e.tc[..2]).map(|t| field(t)).max().unwrap_or(0);
        let lengths: Vec<&&Event> = events.iter().filter(|e| plain(e)).collect();
        let fits = |r: &FrameRate| r.nominal() > top && r.nominal() != rate.nominal() && (r.nominal() % 25 == 0 || r.is_ntsc() == rate.is_ntsc());
        let good = |r: &FrameRate| lengths.iter().all(|e| same(e, *r));
        let recording = events.iter().find_map(|e| media(e, imp)).filter(|r| r.nominal() > top && r.nominal() != rate.nominal());
        let found = if top >= rate.nominal() {
            let all = || ALL.into_iter().filter(fits);
            recording.filter(good).or_else(|| all().find(good)).or(recording).or_else(|| all().next())
        } else {
            recording.filter(|r| !lengths.is_empty() && good(r) && !lengths.iter().all(|e| same(e, rate)))
        };
        if let Some(r) = found {
            out.insert(k, r);
        }
    }
    for (k, r) in out.iter().collect::<BTreeMap<_, _>>() {
        imp.notes.assumed("a source counts its frames otherwise than the list", format!("{}: {r}", k.replace('\n', " ").trim()));
    }
    out
}
