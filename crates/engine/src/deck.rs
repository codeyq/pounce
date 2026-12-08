//! A deck or a camera behind an input of a capture card (hw-capture), and a batch: a list of places of a tape, each of which is cued up, played and recorded, frame for frame by the time code
//! of the pictures, into a file of its own. One input at a time.
use crate::Engine;
use crate::capture::Plan;
use parking_lot::Mutex;
use pn_base::*;
use pn_media::card::{Card, Deck, PREFIX, open};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::{Duration, Instant};

/// How far from where it was sent a deck may stop.
const NEAR: i64 = 3;
/// How long a tape may wind.
const WINDS: Duration = Duration::from_secs(600);
/// The most places of one batch.
pub const MOST: usize = 1000;

/// What a batch does while it waits for a tape.
pub const TAPE: &str = "tape";

/// A place of a tape: its first frame, and the first behind it.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Item {
    pub name: String,
    pub reel: String,
    pub from: i64,
    pub to: i64,
}
/// What became of a place.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Done {
    #[serde(flatten)]
    pub item: Item,
    pub path: String,
    pub media: Id,
    /// Frames that show the one before again, because the tape did not give theirs.
    pub repeated: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Batch {
    pub on: bool,
    pub source: String,
    /// The one that is under way, from 1, and what is done about it: cueing, recording, or tape: it waits for the tape `reel` to be put in.
    pub n: usize,
    pub of: usize,
    pub does: &'static str,
    pub reel: String,
    pub done: Vec<Done>,
}
#[derive(Default)]
pub struct Decks {
    card: Mutex<Option<(String, Arc<Card>)>>,
    batch: Arc<Mutex<Batch>>,
    stop: Arc<AtomicBool>,
    /// The tape that the batch waits for is in the deck.
    put_in: Arc<AtomicBool>,
}
impl Decks {
    /// The input whose deck is driven: opened when it is first told something.
    fn card(&self, id: &str) -> Result<Arc<Card>> {
        ensure!(id.starts_with(PREFIX), "a deck is behind an input of a capture card: {PREFIX}<plug-in>/<number>");
        let mut g = self.card.lock();
        if let Some((_, c)) = g.as_ref().filter(|x| x.0 == id && x.1.ended().is_none()) {
            return Ok(c.clone());
        }
        let c = open(id, None)?;
        *g = Some((id.into(), c.clone()));
        Ok(c)
    }
    pub fn tell(&self, id: &str, command: &str, value: i64) -> Result<(Deck, FrameRate)> {
        let c = self.card(id)?;
        Ok((c.deck(command, value)?, c.format.2))
    }
    /// The input that is open for its deck, and what that does.
    pub fn now(&self) -> Option<(String, Result<Deck>, FrameRate)> {
        let (id, c) = self.card.lock().clone()?;
        let d = match c.ended() {
            Some(w) => Err(anyhow!("{w}")),
            None => c.deck("ask", 0),
        };
        Some((id, d, c.format.2))
    }
    pub fn is_open(&self) -> bool {
        self.card.lock().is_some() || self.batch.lock().on
    }
    /// Lets it go: a batch ends, the deck stops, the input is closed.
    pub fn end(&self) {
        self.stop.store(true, Release);
        if let Some((_, c)) = self.card.lock().take().filter(|x| x.1.input.deck) {
            let _ = c.deck("stop", 0);
        }
    }
    pub fn batch(&self) -> Batch {
        self.batch.lock().clone()
    }
    /// A batch ends; what it has recorded stays.
    pub fn stop_batch(&self) {
        self.stop.store(true, Release)
    }
    /// The person has put in the tape that the batch waits for.
    pub fn tape_is_in(&self) -> Result<()> {
        let b = self.batch.lock();
        ensure!(b.on && b.does == TAPE, "no batch waits for a tape");
        self.put_in.store(true, Release);
        Ok(())
    }
    /// Records the places one after the other, for the film that is open: tape by tape, where the list says which place is on which. The first one is in the deck; for each other one the person is
    /// waited for. `base`: everything of a recording but its name and its frames; `preroll`: frames that the tape plays before.
    pub fn start(&self, e: &Arc<Engine>, id: &str, items: Vec<Item>, base: Plan, preroll: i64) -> Result<()> {
        ensure!(!self.batch.lock().on, "a batch is being recorded already");
        ensure!(!e.capture.busy(), "something is being recorded already");
        ensure!(!items.is_empty() && items.len() <= MOST, "a batch has 1 to {MOST} places");
        let c = self.card(id)?;
        ensure!(c.input.deck, "there is no deck behind {}", c.input.name);
        ensure!(base.rate == c.format.2, "{} gives {} pictures per second, not {}", c.input.name, c.format.2, base.rate);
        let items = by_tape(items);
        let base = Plan { opened: Some(e.doc.opened()), ..base };
        self.stop.store(false, Release);
        let mut tape = items[0].reel.clone();
        *self.batch.lock() = Batch { on: true, source: id.into(), of: items.len(), reel: tape.clone(), ..Default::default() };
        let (w, b, stop, put_in) = (Arc::downgrade(e), self.batch.clone(), self.stop.clone(), self.put_in.clone());
        sys::spawn("pounce.batch", sys::Qos::UserInitiated, move || {
            for (i, x) in items.into_iter().enumerate() {
                if stop.load(Acquire) {
                    break;
                }
                // another tape: what lies at this place of the one that is in is something else
                if !same_tape(&x.reel, &tape) {
                    tape = x.reel.clone();
                    put_in.store(false, Release);
                    {
                        let mut g = b.lock();
                        (g.n, g.does, g.reel) = (i + 1, TAPE, tape.clone())
                    }
                    let _ = c.deck("stop", 0);
                    while !put_in.load(Acquire) && !stop.load(Acquire) && w.strong_count() > 0 {
                        std::thread::sleep(Duration::from_millis(50))
                    }
                    if stop.load(Acquire) {
                        break;
                    }
                }
                let Some(e) = w.upgrade() else { break };
                // (another film is open: its recordings are its own)
                if base.opened.is_some_and(|o| o != e.doc.opened()) {
                    b.lock().done.push(Done { item: x, error: "another film was opened: it was not recorded".into(), ..Default::default() });
                    continue;
                }
                {
                    let mut g = b.lock();
                    (g.n, g.does) = (i + 1, "cueing")
                }
                let does = |what: &'static str| b.lock().does = what;
                let mut d = one(&e, &c, &x, &base, preroll, &stop, &does).unwrap_or_else(|e| Done { error: format!("{e:#}"), ..Default::default() });
                d.item = x;
                b.lock().done.push(d)
            }
            let _ = c.deck("stop", 0);
            let mut g = b.lock();
            (g.on, g.does) = (false, "")
        });
        Ok(())
    }
}
fn same_tape(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}
/// Tape by tape, in the order in which the list first names them. A place that names none is on the tape of the one before it.
fn by_tape(items: Vec<Item>) -> Vec<Item> {
    let mut tapes: Vec<(String, Vec<Item>)> = vec![];
    let mut last = items.iter().map(|x| x.reel.trim()).find(|r| !r.is_empty()).unwrap_or("").to_string();
    for mut x in items {
        if x.reel.trim().is_empty() {
            x.reel = last.clone()
        }
        last = x.reel.clone();
        match tapes.iter_mut().find(|t| same_tape(&t.0, &last)) {
            Some(t) => t.1.push(x),
            None => tapes.push((last.clone(), vec![x])),
        }
    }
    tapes.into_iter().flat_map(|t| t.1).collect()
}
fn one(e: &Engine, c: &Card, x: &Item, base: &Plan, preroll: i64, stop: &AtomicBool, does: &dyn Fn(&'static str)) -> Result<Done> {
    let before = (x.from - preroll).max(0);
    c.deck("cue", before)?;
    let end = Instant::now() + WINDS;
    loop {
        ensure!(!stop.load(Acquire), "stopped");
        let d = c.deck("ask", 0)?;
        if d.does == "stop" && d.timecode.is_some_and(|t| (t - before).abs() <= NEAR) {
            break;
        }
        ensure!(Instant::now() < end, "the deck did not come to where it was sent");
        std::thread::sleep(Duration::from_millis(40))
    }
    does("recording");
    let rate = c.format.2;
    let secs = |n: i64| Duration::from_secs_f64(rate.from_frame(n.max(0)).secs());
    let plan = Plan { pictures: vec![c.input.id.clone()], name: x.name.clone(), reel: x.reel.clone(), timecode: Some(x.from), gate: Some((x.from, x.to, secs(x.from - before) + Duration::from_secs(20))), ..base.clone() };
    e.capture.start(plan)?;
    let r = (|| {
        c.deck("play", 0)?;
        let end = Instant::now() + secs(x.to - before) + Duration::from_secs(60);
        while e.capture.busy() {
            ensure!(!stop.load(Acquire), "stopped");
            ensure!(Instant::now() < end, "the tape did not come to the end of the place");
            std::thread::sleep(Duration::from_millis(20))
        }
        Ok(())
    })();
    let _ = c.deck("stop", 0);
    if let Err(x) = r {
        let _ = e.capture.cancel();
        return Err(x);
    }
    let made = e.capture.stop()?;
    let m = made.into_iter().next().context("nothing was recorded")?;
    let repeated = e.capture.status().sources.first().map_or(0, |s| s.repeated);
    Ok(Done { path: m.path, media: m.media, repeated, ..Default::default() })
}
/// What is between the marks of a line of a table; a mark between quotes is none, and two quotes there are one.
fn cells(l: &str, by: char) -> Vec<String> {
    let (mut all, mut now, mut quoted) = (vec![], String::new(), false);
    let mut it = l.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if quoted && it.peek() == Some(&'"') => now.extend(it.next()),
            '"' if by != '\t' => quoted = !quoted,
            c if c == by && !quoted => all.push(std::mem::take(&mut now)),
            c => now.push(c),
        }
    }
    all.push(now);
    all.iter().map(|x| x.trim().to_string()).collect()
}
/// The places of a list: a table with a line of names (Name, In or Start, Out or End, Reel or Tape; comma, semicolon or tab), an ALE, or an EDL (CMX 3600: the source of every event).
pub fn list(text: &str, rate: FrameRate) -> Result<Vec<Item>> {
    let text = text.trim_start_matches('\u{feff}');
    let tc = |s: &str| rate.parse_timecode(s.trim()).map(|x| x.0).with_context(|| format!("'{}' is no time code at {rate}", s.trim()));
    let mut v: Vec<Item> = vec![];
    let is_tc = |s: &str| s.len() >= 11 && s.matches([':', ';']).count() == 3;
    if text.lines().any(|l| l.trim_start().starts_with("TITLE:") || l.trim_start().starts_with("FCM:")) {
        // (CMX 3600 says above the events, and again where it changes, how their time codes are counted; what stands between the numbers says nothing then)
        let mut drop = None;
        let counted = |s: &str, drop: Option<bool>| -> Result<i64> {
            let s = match drop.filter(|_| rate.has_drop_frame()) {
                Some(true) => s.rsplit_once([':', ';']).map_or(s.to_string(), |x| format!("{};{}", x.0.replace(';', ":"), x.1)),
                Some(false) => s.replace(';', ":"),
                None => s.to_string(),
            };
            tc(&s)
        };
        // the events of one number (a dissolve has two: where it comes from, and where it goes to), each with its place in the list, where it has one
        let mut event: (u32, Vec<Option<usize>>) = (0, vec![]);
        for l in text.lines() {
            if let Some(f) = l.trim_start().strip_prefix("FCM:") {
                drop = Some(!f.trim().to_ascii_uppercase().starts_with("NON"));
                continue;
            }
            let w: Vec<&str> = l.split_whitespace().collect();
            let number = w.first().and_then(|n| n.parse::<u32>().ok()).filter(|_| w.len() >= 8 && w[w.len() - 4..].iter().all(|x| is_tc(x)));
            if let Some(n) = number {
                if n != event.0 {
                    event = (n, vec![])
                }
                // (picture: V; picture and sound: B, AA/V, A2/V)
                let seen = w[1] != "BL" && w[2].split('/').any(|c| c == "V" || c == "B" || c.starts_with('V'));
                let (from, to) = (counted(w[w.len() - 4], drop)?, counted(w[w.len() - 3], drop)?);
                event.1.push((seen && to > from).then_some(v.len()));
                if seen && to > from {
                    v.push(Item { name: format!("{} {}", w[1], w[0]), reel: w[1].into(), from, to })
                }
                continue;
            }
            let named = |k: &str| l.trim().strip_prefix("*").and_then(|x| x.trim_start().strip_prefix(k)).map(str::trim).filter(|x| !x.is_empty());
            // (of a dissolve the name of where it comes from is that of its first line, and the one of where it goes to that of its last)
            let (n, at) = match (named("FROM CLIP NAME:"), named("TO CLIP NAME:")) {
                (Some(n), _) => (n, event.1.first()),
                (_, Some(n)) => (n, event.1.last()),
                _ => continue,
            };
            if let Some(x) = at.copied().flatten().and_then(|i| v.get_mut(i)) {
                x.name = n.into()
            }
        }
        ensure!(!v.is_empty(), "there is no event of pictures in this EDL");
        return Ok(v);
    }
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    // (an ALE has its names behind the line Column and its rows behind the line Data)
    let at = lines.iter().position(|l| l.trim() == "Column").map_or(0, |i| i + 1);
    let head = lines.get(at).context("the list is empty")?;
    let by = ['\t', ';', ','].into_iter().find(|c| head.contains(*c)).context("the list has no columns: Name, In, Out, Reel")?;
    let names: Vec<String> = cells(head, by).iter().map(|n| n.to_lowercase()).collect();
    let col = |of: &[&str]| names.iter().position(|n| of.contains(&n.as_str()));
    let (name, from, to, reel) = (col(&["name", "clip", "clip name"]), col(&["in", "start"]), col(&["out", "end"]), col(&["reel", "tape"]));
    let (Some(from), Some(to)) = (from, to) else { bail!("the list has no columns In and Out (or Start and End)") };
    for l in lines[at + 1..].iter().filter(|l| l.trim() != "Data") {
        let w = cells(l, by);
        let get = |i: Option<usize>| i.and_then(|i| w.get(i)).map_or("", String::as_str);
        let n = v.len() + 1;
        let (a, b) = (tc(get(Some(from)))?, tc(get(Some(to)))?);
        v.push(Item { name: if get(name).is_empty() { format!("{n:03}") } else { get(name).into() }, reel: get(reel).into(), from: a, to: b })
    }
    ensure!(!v.is_empty(), "the list is empty");
    Ok(v)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lists_of_places() {
        let r = FrameRate::new(25, 1);
        let want = [Item { name: "Wide".into(), reel: "A001".into(), from: 90_000, to: 90_050 }, Item { name: "Close, 2".into(), reel: "A001".into(), from: 90_250, to: 90_275 }];
        for t in [
            "Name\tStart\tEnd\tTape\nWide\t01:00:00:00\t01:00:02:00\tA001\nClose, 2\t01:00:10:00\t01:00:11:00\tA001\n",
            "Name,In,Out,Reel\nWide,01:00:00:00,01:00:02:00,A001\n\"Close, 2\",01:00:10:00,01:00:11:00,A001\n",
            "Name;In;Out;Reel\nWide;01:00:00:00;01:00:02:00;A001\n\"Close, 2\";01:00:10:00;01:00:11:00;A001\n",
            "Heading\nFIELD_DELIM\tTABS\n\nColumn\nName\tTracks\tStart\tEnd\tTape\n\nData\nWide\tV\t01:00:00:00\t01:00:02:00\tA001\nClose, 2\tV\t01:00:10:00\t01:00:11:00\tA001\n",
            "TITLE: X\nFCM: NON-DROP FRAME\n\n001  A001     V     C        01:00:00:00 01:00:02:00 10:00:00:00 10:00:02:00\n* FROM CLIP NAME: Wide\n002  BL       V     C        00:00:00:00 00:00:01:00 10:00:02:00 10:00:03:00\n003  A001     V     D    025 01:00:10:00 01:00:11:00 10:00:03:00 10:00:04:00\n* FROM CLIP NAME: Close, 2\n004  A001     A     C        01:00:00:00 01:00:02:00 10:00:00:00 10:00:02:00\n",
        ] {
            assert_eq!(list(t, r).unwrap_or_else(|e| panic!("{t}: {e:#}")), want, "{t}");
        }
        for (t, says) in [("", "empty"), ("Name,Reel\na,b\n", "In and Out"), ("Name,In,Out\na,x,01:00:00:00\n", "no time code"), ("TITLE: x\n", "no event"), ("one column\n1\n", "no columns")] {
            let e = format!("{:#}", list(t, r).unwrap_err());
            assert!(e.contains(says), "{t}: {e}");
        }
    }
}
