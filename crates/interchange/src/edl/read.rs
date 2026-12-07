use super::counts::{Counts, counts, even};
use super::{BLACK, C_CUT, C_RATE, C_REEL, C_SPEED, C_START, speed};
use crate::cdl;
use crate::build::{Cut, Draft, Import, TrackDraft};
use crate::clock::{can_drop, day, parse_label};
use crate::labels;
use crate::media::{Source, Timing};
use crate::{text, transitions, url};
use pn_base::*;
use pn_model::*;
use std::collections::{BTreeSet, HashMap};

const MAX_LINES: usize = 2_000_000;

#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) enum Kind {
    Cut,
    Dissolve(i64),
    Wipe(i64),
}
impl Kind {
    fn frames(self) -> i64 {
        match self {
            Kind::Cut => 0,
            Kind::Dissolve(n) | Kind::Wipe(n) => n,
        }
    }
}
/// A track of the list: V, V2, A, A2, ...; the number counts from 1.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Channel {
    Video(usize),
    Audio(usize),
}
/// A statement about one source range on some channels.
#[derive(Clone, Debug)]
pub(super) struct Event {
    line: usize,
    number: String,
    pub reel: String,
    channels: BTreeSet<Channel>,
    kind: Kind,
    pub tc: [String; 4],
    /// Frame code mode in force; only counts in lists that never write ';'.
    drop: bool,
    pub motion: Option<(f64, u32)>,
    comments: Vec<(String, String)>,
}
impl Event {
    pub fn comment(&self, key: &str) -> Option<&str> {
        self.comments.iter().find(|c| c.0 == key).map(|c| c.1.as_str())
    }
    /// Sound alone.
    pub fn sound(&self) -> bool {
        !self.channels.is_empty() && self.channels.iter().all(|c| matches!(c, Channel::Audio(_)))
    }
    /// Sound that has no timecode (music, a mix): the list says where it is heard, not what of it.
    fn bare(&self) -> bool {
        self.sound() && self.motion.is_none() && !self.reel.eq_ignore_ascii_case(BLACK) && self.tc[..2].iter().all(|t| t.bytes().all(|b| b == b'0' || !b.is_ascii_digit()))
    }
}
/// A complete edit in frames.
struct Edit {
    e: Event,
    /// Drop frame counting of the source.
    drop: bool,
    /// What its source counts by.
    clock: FrameRate,
    /// Transition at its start: what it comes from is black.
    from_black: bool,
    src: (i64, i64),
    rec: (i64, i64),
}

pub(crate) fn read(bytes: &[u8], imp: &mut Import) -> Result<()> {
    let text = text::decode(bytes, imp.opts.encoding)?;
    if text.read.guessed() {
        imp.notes.assumed("text encoding", text.read.said());
    }
    let doc = parse(&text.text, imp)?;
    ensure!(!doc.events.is_empty(), "no events: this is not a CMX 3600 EDL");
    let counts = counts(&doc, imp);
    let rate = counts.rate;
    let drop = (doc.drop || doc.marked) && doc.events.iter().all(|e| doc.drop_of(e, 2));
    let edits = resolve(doc.events, doc.marked, &counts, imp);
    ensure!(!edits.is_empty(), "no event has usable timecodes at {rate} fps");
    let mut d = Draft { main: true, ..Default::default() };
    d.seq =
        Sequence { name: doc.title, rate, width: imp.size.0, height: imp.size.1, drop_frame: drop && can_drop(rate), ..Default::default() };
    if !imp.opts.name.is_empty() {
        d.seq.name = imp.opts.name.clone();
    }
    d.seq.notes = doc.notes.join("\n");
    // the timeline starts on the hour before the first event, unless the list says where
    let first = edits.iter().map(|e| e.rec.0).min().unwrap_or(0);
    let hour = parse_label(rate, "01:00:00:00", drop).unwrap_or(1).max(1);
    let stated = edits.iter().find_map(|e| parse_label(rate, e.e.comment(C_START)?, drop)).filter(|s| *s <= first);
    let start = stated.unwrap_or(first / hour * hour);
    d.seq.start_tc = rate.from_frame(start);
    d.seq.markers =
        edits.iter().flat_map(|e| &e.e.comments).filter(|c| c.0 == "LOC").filter_map(|c| locator(&c.1, rate, drop, start)).collect();
    d.seq.markers.sort_by_key(|m| m.t);
    // source times count from the first frame used; a reversed clip reads further back when it plays on under a transition
    let longest = edits.iter().map(|e| e.e.kind.frames()).max().unwrap_or(0);
    let mut bases: HashMap<String, i64> = HashMap::new();
    for e in edits.iter().filter(|e| !e.e.bare()) {
        let back = e.e.motion.filter(|m| m.0 < 0.0).map_or(0, |m| (longest as f64 * (m.0 / rate.fps()).abs() * e.clock.fps() / rate.fps()).ceil() as i64);
        let first = (e.src.0 - back).max(0);
        let base = bases.entry(key(&e.e)).or_insert(first);
        *base = (*base).min(first);
    }
    let channels: BTreeSet<Channel> = edits.iter().flat_map(|e| e.e.channels.iter().copied()).collect();
    let mut tracks: Vec<(Channel, TrackDraft)> = vec![];
    for &ch in &channels {
        let mut t = TrackDraft::new(if matches!(ch, Channel::Video(_)) { TrackKind::Video } else { TrackKind::Audio }, "");
        let mut list: Vec<(usize, &Edit)> = edits.iter().enumerate().filter(|(_, e)| e.e.channels.contains(&ch)).collect();
        list.sort_by_key(|(_, e)| e.rec.0);
        for (i, e) in list {
            place(&mut t, e, i as Id + 1, ch, start, rate, bases.get(&key(&e.e)).copied(), imp);
        }
        tracks.push((ch, t));
    }
    // channel numbers are track numbers
    for (ch, t) in tracks {
        let (list, kind, n) = match ch {
            Channel::Video(n) => (&mut d.video, TrackKind::Video, n),
            Channel::Audio(n) => (&mut d.audio, TrackKind::Audio, n),
        };
        while list.len() + 1 < n {
            list.push(TrackDraft::new(kind, ""));
        }
        list.push(t);
    }
    imp.draft(d);
    Ok(())
}

// ---- lines
pub(super) struct Doc {
    title: String,
    drop: bool,
    /// Drop frame timecodes are marked with ';', so ':' means non-drop whatever the mode says.
    pub marked: bool,
    /// What is said in plain words before its first event.
    notes: Vec<String>,
    pub events: Vec<Event>,
}
impl Doc {
    fn drop_of(&self, e: &Event, i: usize) -> bool {
        is_drop(e, i, self.marked)
    }
}
pub(super) fn is_drop(e: &Event, i: usize, marked: bool) -> bool {
    if marked { e.tc[i].contains([';', ',']) } else { e.drop }
}
pub(super) fn parse(text: &str, imp: &mut Import) -> Result<Doc> {
    let mut doc = Doc { title: "EDL".into(), drop: false, marked: false, notes: vec![], events: vec![] };
    let mut drop = false;
    let mut first_fcm = true;
    let mut long_reels: HashMap<String, String> = HashMap::new();
    let lines = text::lines(text);
    ensure!(lines.len() <= MAX_LINES, "more than {MAX_LINES} lines");
    for (i, raw) in lines.iter().enumerate() {
        let line = raw.trim();
        let upper = line.to_ascii_uppercase();
        if line.is_empty() {
            continue;
        }
        if let Some(t) = upper.strip_prefix("TITLE:") {
            doc.title = line[line.len() - t.len()..].trim().to_string();
        } else if let Some(m) = upper.strip_prefix("FCM:") {
            drop = !m.contains("NON");
            if std::mem::take(&mut first_fcm) {
                doc.drop = drop;
            }
        } else if let Some(e) = event(line, i + 1, drop) {
            doc.events.push(e);
        } else if let Some(m) = upper.strip_prefix("M2") {
            let (reel, m) = (reel_of(m), motion(m));
            // behind a dissolve there may be one for the clip that goes, whose own event has it already
            let goes = matches!(&doc.events[..], [.., a, b] if a.number == b.number && b.kind != Kind::Cut && a.reel.eq_ignore_ascii_case(&reel) && !b.reel.eq_ignore_ascii_case(&reel));
            match (doc.events.last_mut(), m) {
                (Some(_), Some(_)) if goes => {}
                (Some(e), Some(m)) => e.motion = Some(m),
                _ => imp.notes.dropped("motion lines that are not understood", format!("line {}", i + 1)),
            }
        } else if let Some(r) = upper.strip_prefix("AUD") {
            if let Some(e) = doc.events.last_mut() {
                e.channels.extend(r.split_whitespace().filter_map(|n| n.parse::<usize>().ok()).filter(|n| (3..=64).contains(n)).map(Channel::Audio));
            }
        } else if let Some(r) = line.strip_prefix(">>> SOURCE") {
            let mut w = r.split_whitespace();
            if let (Some(reel), Some(name)) = (w.next(), w.next()) {
                long_reels.insert(reel.to_string(), name.to_string());
            }
        } else if let Some(c) = line.strip_prefix('*') {
            comment(c.trim(), i + 1, &mut doc, imp);
        } else if upper.starts_with("EFFECTS NAME IS") {
            if let Some(e) = doc.events.last_mut() {
                e.comments.push(("EFFECT NAME".into(), line["EFFECTS NAME IS".len()..].trim().into()));
            }
        } else {
            imp.notes.dropped("lines that are not understood", format!("line {}: {line}", i + 1));
        }
    }
    doc.marked = doc.events.iter().any(|e| e.tc.iter().any(|t| t.contains([';', ','])));
    for e in &mut doc.events {
        if let Some(name) = long_reels.get(&e.reel).filter(|_| e.comment(C_REEL).is_none()) {
            e.comments.push((C_REEL.into(), name.clone()));
        }
    }
    Ok(doc)
}
fn is_tc(s: &str) -> bool {
    s.len() >= 8 && s.bytes().all(|b| b.is_ascii_digit() || b":;.,".contains(&b)) && s.matches([':', ';', '.', ',']).count() == 3
}
/// `001  REEL     V     C        src in   src out  rec in   rec out`: read from the right, because reels may contain spaces.
fn event(line: &str, number: usize, drop: bool) -> Option<Event> {
    let w: Vec<&str> = line.split_whitespace().collect();
    if w.len() < 8 || !w[0].as_bytes()[0].is_ascii_digit() {
        return None;
    }
    let n = w.len();
    if !w[n - 4..].iter().all(|t| is_tc(t)) {
        return None;
    }
    let mut at = n - 4;
    let mut frames = None;
    // an effect has a length; keys ("K B", "K O") have letters there
    if at > 3
        && (w[at - 1].bytes().all(|b| b.is_ascii_digit()) || w[at - 2] == "K")
        && edit_type(w[at - 2]).is_some()
        && !w[at - 2].eq_ignore_ascii_case("C")
    {
        frames = w[at - 1].parse::<i64>().ok();
        at -= 1;
    }
    let kind = edit_type(w[at - 1])?;
    let channels = channels(w[at - 2])?;
    let reel = w[1..at - 2].join(" ");
    if reel.is_empty() {
        return None;
    }
    let len = frames.unwrap_or(0).clamp(0, 100_000);
    let kind = match kind {
        'D' => Kind::Dissolve(len),
        'W' => Kind::Wipe(len),
        _ => Kind::Cut,
    };
    let tc = [w[n - 4], w[n - 3], w[n - 2], w[n - 1]].map(str::to_string);
    Some(Event { line: number, number: w[0].into(), reel, channels, kind, tc, drop, motion: None, comments: vec![] })
}
fn edit_type(s: &str) -> Option<char> {
    let u = s.to_ascii_uppercase();
    match u.as_str() {
        "C" | "D" | "K" | "KB" | "KO" => u.chars().next(),
        _ => (u.starts_with('W') && u.len() <= 5 && u[1..].bytes().all(|b| b.is_ascii_digit())).then_some('W'),
    }
}
/// "V", "A", "A2", "AA", "B", "AA/V", "A1A2V", "V2", "NONE", …
fn channels(s: &str) -> Option<BTreeSet<Channel>> {
    use Channel::*;
    let u = s.to_ascii_uppercase();
    Some(match u.as_str() {
        "V" => BTreeSet::from([Video(1)]),
        "B" => BTreeSet::from([Video(1), Audio(1)]),
        "AA" => BTreeSet::from([Audio(1), Audio(2)]),
        "AA/V" => BTreeSet::from([Video(1), Audio(1), Audio(2)]),
        "NONE" => BTreeSet::new(),
        _ => {
            let mut set = BTreeSet::new();
            let mut rest = u.as_str();
            while let Some(c) = rest.chars().next() {
                rest = &rest[c.len_utf8()..];
                let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                let number = rest[..digits].parse().unwrap_or(1usize).clamp(1, 64);
                rest = &rest[digits..];
                match c {
                    'V' => set.insert(Video(number)),
                    'A' => set.insert(Audio(number)),
                    '/' | ',' | '+' => false,
                    _ => return None,
                };
            }
            set
        }
    })
}
/// The reel of a motion line.
fn reel_of(rest: &str) -> String {
    let w: Vec<&str> = rest.split_whitespace().take_while(|x| !is_tc(x)).collect();
    w[..w.len().saturating_sub(1)].join(" ")
}
/// `REEL  047.6  trigger`, the reel may be missing. Returns the speed and its number of decimals.
fn motion(rest: &str) -> Option<(f64, u32)> {
    let w: Vec<&str> = rest.split_whitespace().collect();
    let t = w.iter().position(|x| is_tc(x)).unwrap_or(w.len());
    let s = w[..t].last()?;
    let v: f64 = s.parse().ok().filter(|v: &f64| v.is_finite() && v.abs() < 1e6)?;
    Some((v, s.split('.').nth(1).map_or(0, str::len) as u32))
}
/// What stands behind a `*`. Words that lists have for something say that; all others are somebody's, and the note of the clip, or of the timeline before its first event.
fn comment(c: &str, line: usize, doc: &mut Doc, imp: &mut Import) {
    if c.is_empty() {
        return;
    }
    let upper = c.to_ascii_uppercase();
    let keys = [
        "FROM CLIP NAME",
        "TO CLIP NAME",
        "SOURCE FILE",
        "FROM FILE",
        "TO FILE",
        "FROM CLIP",
        "TO CLIP",
        "CLIP NAME",
        "EFFECT NAME",
        "LOC",
        "COMMENT",
        "TAPE NAME",
        C_REEL,
        C_SPEED,
        C_CUT,
        C_RATE,
        C_START,
        "ASC_SOP",
        "ASC_SAT",
        "FREEZE FRAME",
    ];
    let (key, value) = match keys.iter().find(|k| upper.starts_with(**k) && !upper[k.len()..].starts_with(|c: char| c.is_alphanumeric())) {
        Some(k) => (*k, c[k.len()..].trim_start_matches([' ', ':']).trim()),
        None => ("COMMENT", c),
    };
    match doc.events.last_mut() {
        Some(e) => e.comments.push((key.to_string(), value.to_string())),
        None if key == "COMMENT" => doc.notes.push(value.to_string()),
        None => imp.notes.dropped("comments before the first event", format!("line {line}: {c}")),
    }
}

// ---- meaning
/// The file an event reads, as far as comments tell.
pub(super) fn file(e: &Event) -> &str {
    let keys = if e.kind == Kind::Cut { ["SOURCE FILE", "FROM CLIP", "FROM FILE"] } else { ["SOURCE FILE", "TO CLIP", "TO FILE"] };
    keys.into_iter().find_map(|k| e.comment(k)).unwrap_or("")
}
/// Events with the same key count their source times from the same timecode.
pub(super) fn key(e: &Event) -> String {
    if file(e).is_empty() { format!("{}\n{}", e.reel, name(e)) } else { file(e).into() }
}
pub(super) fn name(e: &Event) -> &str {
    if e.kind == Kind::Cut {
        e.comment("FROM CLIP NAME").or(e.comment("CLIP NAME"))
    } else {
        e.comment("TO CLIP NAME").or(e.comment("FROM CLIP NAME"))
    }
    .unwrap_or("")
}
/// Timecodes to frames; the zero-length first line of an effect becomes a property of the second.
fn resolve(events: Vec<Event>, marked: bool, counts: &Counts, imp: &mut Import) -> Vec<Edit> {
    let rate = counts.rate;
    let mut out: Vec<Edit> = vec![];
    let mut lead: Option<Event> = None;
    for mut e in events {
        let clock = counts.of(&e);
        let parse = |i: usize| parse_label(if i < 2 { clock } else { rate }, &e.tc[i], is_drop(&e, i, marked));
        let (Some(a), Some(b), Some(c), Some(d)) = (parse(0), parse(1), parse(2), parse(3)) else {
            imp.notes.dropped(
                &format!("events with timecodes that do not exist at {rate} fps"),
                format!("event {} (line {})", e.number, e.line),
            );
            continue;
        };
        // a range over midnight
        let (drop, rec_drop) = (is_drop(&e, 0, marked), is_drop(&e, 2, marked));
        let (b, d) = (if b < a { b + day(clock, drop) } else { b }, if d < c { d + day(rate, rec_drop) } else { d });
        if c == d && e.kind == Kind::Cut {
            // comments of the pair belong to the effect
            if let Some(old) = lead.replace(e) {
                imp.notes.dropped("events without length", format!("event {}", old.number));
            }
            continue;
        }
        let pair = lead.take().filter(|l| l.number == e.number && e.kind != Kind::Cut);
        if e.channels.is_empty() {
            imp.notes.dropped("events without channels", format!("event {}", e.number));
            continue;
        }
        if e.kind != Kind::Cut && pair.is_none() {
            imp.notes.assumed("an effect without its first line comes from the event before it", format!("event {}", e.number));
        }
        if let Some(l) = &pair {
            e.comments.splice(0..0, l.comments.iter().cloned());
        }
        let from_black = pair.is_some_and(|l| l.reel.eq_ignore_ascii_case(BLACK));
        out.push(Edit { e, drop, clock, from_black, src: (a, b), rec: (c, d) });
    }
    // events after midnight follow those before it
    let mut last = i64::MIN;
    for x in &mut out {
        let day = day(rate, is_drop(&x.e, 2, marked));
        if last != i64::MIN && x.rec.0 < last - day / 2 {
            x.rec = (x.rec.0 + day, x.rec.1 + day);
        }
        last = last.max(x.rec.0);
    }
    out
}
fn place(t: &mut TrackDraft, x: &Edit, group: Id, ch: Channel, start: i64, rate: FrameRate, base: Option<i64>, imp: &mut Import) {
    let e = &x.e;
    let (rec_in, rec_out) = (x.rec.0 - start, x.rec.1 - start);
    let at = rate.from_frame(rec_in);
    let audio = matches!(ch, Channel::Audio(_));
    // what is already there ends where this begins
    while let Some(last) = t.clips.last_mut().filter(|l| l.end() > at) {
        imp.notes.repaired("overlapping events: the later one wins", format!("event {} (line {})", e.number, e.line));
        if last.start >= at {
            t.clips.pop();
        } else {
            last.dur = at - last.start;
        }
    }
    let len = e.kind.frames().min(rec_out - rec_in);
    let black = e.reel.eq_ignore_ascii_case(BLACK);
    let previous = t.clips.last_mut().filter(|l| l.end() == at);
    let touches = previous.is_some();
    let frames = |n: i64| rate.from_frame(rec_in + n) - at;
    if len > 0 {
        let tr = transition(e, audio, imp);
        match previous {
            Some(p) if black => {
                // the clip plays on under the fade to black
                grow(p, frames(len));
                t.cuts.push(Cut { at: p.end(), before: frames(len), after: Time::ZERO, tr, told: false });
            }
            Some(p) if !x.from_black => {
                let cut = e.comment(C_CUT).and_then(|c| c.parse::<i64>().ok()).unwrap_or(0).clamp(0, len);
                grow(p, frames(cut));
                t.cuts.push(Cut { at: at + frames(cut), before: frames(cut), after: frames(len) - frames(cut), tr, told: false });
            }
            None if !black => t.cuts.push(Cut { at, before: Time::ZERO, after: frames(len), tr, told: false }),
            _ => {}
        }
    }
    if black {
        return;
    }
    let mut c = clip(x, ch, rate, base, imp);
    (c.start, c.dur) = (at, rate.from_frame(rec_out) - at);
    c.link = if e.channels.len() > 1 { group } else { 0 };
    if touches && x.from_black {
        // from black although a clip ends here: a fade of this clip alone, not a blend of the two
        c.fade_in = frames(len);
    }
    // under a dissolve the outgoing clip may reach into this one
    let covered = t.clips.last().map_or(at, |l| l.end());
    if covered > at {
        let by = covered - at;
        c.start += by;
        c.dur -= by;
        if !c.reverse && !c.freeze {
            c.src_in += by.mul_f64(c.speed);
        }
    }
    if c.dur.0 > 0 {
        t.clips.push(c);
    }
}
/// The effect's name tells more than its type, as long as it is a wipe where the type says so.
fn transition(e: &Event, audio: bool, imp: &mut Import) -> Transition {
    let wipe = matches!(e.kind, Kind::Wipe(_));
    let named = e.comment("EFFECT NAME").map(|n| (n, transitions::from_name(n, audio)));
    match named {
        Some((_, (t, true))) => t,
        Some((n, (t, false))) => {
            imp.notes.approximated("an unknown transition: the nearest known one is used", format!("'{n}' in event {}", e.number));
            t
        }
        None => transitions::from_name(if wipe { "wipe" } else { "dissolve" }, audio).0,
    }
}
/// Extends the tail.
fn grow(c: &mut Clip, by: Time) {
    c.dur += by;
    if c.reverse && !c.freeze {
        c.src_in -= by.mul_f64(c.speed);
    }
}
fn clip(x: &Edit, ch: Channel, rate: FrameRate, base: Option<i64>, imp: &mut Import) -> Clip {
    let e = &x.e;
    let (span, rec) = (x.clock.from_frame(x.src.1) - x.clock.from_frame(x.src.0), x.rec.1 - x.rec.0);
    // in frames of the film
    let src = if x.clock == rate { x.src.1 - x.src.0 } else { rate.to_frame_round(span) };
    let head = base.filter(|_| !e.bare()).map_or(Time::ZERO, |b| x.clock.from_frame(x.src.0) - x.clock.from_frame(b));
    let mut c = Clip { name: name(e).into(), src_in: head, ..Default::default() };
    // the exact value is believed as far as the standard line says the same
    let exact = e
        .comment(C_SPEED)
        .and_then(|s| s.parse::<f64>().ok())
        .zip(e.motion)
        .filter(|(x, m)| [rate.fps(), rate.nominal() as f64].iter().any(|fps| (x * fps - m.0).abs() <= 0.06 + m.0.abs() * 2e-3))
        .map(|p| p.0);
    let speed = match e.motion {
        Some((0.0, _)) => 0.0,
        Some((m, decimals)) => exact.unwrap_or_else(|| speed::recover(m, decimals, src, rec, rate)),
        None if e.comment("FREEZE FRAME").is_some() => 0.0,
        None if src == 0 && rec > 0 && matches!(ch, Channel::Audio(_)) => {
            imp.notes.assumed("sound without timecode: the list does not say which part of it is heard, it plays from its beginning", format!("event {}", e.number));
            1.0
        }
        None if src == 0 && rec > 0 => 0.0,
        None if even(e, src, rec) || (x.clock != rate && (src - rec).abs() == 1) => 1.0,
        None => {
            imp.notes.assumed("different source and record lengths mean a speed change", format!("event {}", e.number));
            src as f64 / rec as f64
        }
    };
    (c.freeze, c.speed, c.reverse) = (speed == 0.0, if speed == 0.0 { 1.0 } else { speed.abs() }, speed < 0.0);
    let file = file(e);
    let path =
        url::to_path(file, imp.opts.base_dir.as_deref().filter(|_| file.contains('/'))).filter(|p| p.starts_with('/')).unwrap_or_default();
    let reel = e.comment(C_REEL).or(e.comment("TAPE NAME")).unwrap_or(if e.reel.eq_ignore_ascii_case(super::AUX) { "" } else { &e.reel });
    let mut s = Source {
        name: if file.is_empty() { name(e).into() } else { file_name(&file.replace('\\', "/")).into() },
        path,
        reel: reel.into(),
        timing: if base.is_some() { Timing::Timecode } else { Timing::Start },
        start_tc: base,
        tc_rate: Some(x.clock),
        drop: x.drop,
        rate: Some(x.clock),
        ..Default::default()
    };
    if s.name.is_empty() && reel.is_empty() {
        s.name = format!("event {}", e.number);
    }
    if c.name.is_empty() {
        c.name = if s.name.is_empty() { reel.into() } else { s.name.clone() };
    }
    c.note = e.comments.iter().filter(|c| c.0 == "COMMENT").map(|c| c.1.as_str()).collect::<Vec<_>>().join("\n");
    if matches!(ch, Channel::Video(_)) {
        c.grade = color(e, imp);
    }
    (s.video_streams, s.audio_streams) = if matches!(ch, Channel::Video(_)) { (1, 0) } else { (0, 1) };
    s.uses(c.src_in, c.src_in + c.source_span().max(span));
    c.media = imp.source(s);
    c
}
/// Colour decisions of an event as a grade.
fn color(e: &Event, imp: &mut Import) -> Option<std::sync::Arc<Grade>> {
    let (sop, sat) = (e.comment("ASC_SOP"), e.comment("ASC_SAT"));
    if sop.is_none() && sat.is_none() {
        return None;
    }
    let mut d = cdl::Cdl::default();
    let mut good = sop.is_none_or(|s| cdl::parse_sop(s, &mut d));
    if let Some(s) = sat {
        match s.trim().parse::<f64>().ok().filter(|x| x.is_finite() && (0.0..=8.0).contains(x)) {
            Some(x) => d.sat = x,
            None => good = false,
        }
    }
    if !good {
        imp.notes.dropped("color decisions that cannot be read", format!("event {} (line {})", e.number, e.line));
        return None;
    }
    cdl::grade(&d).ok().map(std::sync::Arc::new)
}
/// `01:00:01:14 RED     text`
fn locator(text: &str, rate: FrameRate, drop: bool, start: i64) -> Option<Marker> {
    let mut w = text.splitn(2, char::is_whitespace);
    let frame = parse_label(rate, w.next()?, drop)? - start;
    let rest = w.next().unwrap_or("").trim_start();
    let (color, name) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let (color, name) = match labels::from_name(color) {
        Some(c) => (if color.eq_ignore_ascii_case("white") { LabelColor::None } else { c }, name.trim()),
        None => (LabelColor::None, rest),
    };
    (frame >= 0).then(|| Marker { t: rate.from_frame(frame), name: name.into(), color, ..Default::default() })
}
