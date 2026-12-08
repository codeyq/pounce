//! Capture cards through plug-ins (hw-capture, color-live): the inputs of a card, and the deck or the camera behind one. A plug-in is a library of a maker (or of anybody) that speaks the small
//! interface of `include/pounce_card.h`; Pounce has no code of makers. It is loaded in a helper process, the one of OpenFX plug-ins (`ofx`): what crashes there ends there. Nothing is loaded by
//! looking at the folders: the person says so (`look`).
pub mod host;

use crate::allowed::{INPUTS, Plugin};
use crate::capture::{Format, OnPicture, Picture, Seen};
use crate::ofx::link::Link;
use parking_lot::Mutex;
use pn_base::*;
use pn_gpu::Shared;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::sync::{Arc, Weak};
use std::time::Duration;

/// Sources of cards are called so: cameras to everything that takes pictures of one.
pub const PREFIX: &str = "camera:card:";
const SLOTS: usize = 6;
/// A plug-in that says nothing for so long hangs.
const WAIT: Duration = Duration::from_secs(8);

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Input {
    /// `camera:card:<plug-in>/<number>`
    pub id: String,
    pub name: String,
    pub deck: bool,
    #[serde(skip)]
    pub formats: Vec<(u32, u32, FrameRate)>,
    #[serde(skip)]
    n: u32,
    #[serde(skip)]
    file: String,
}
impl Input {
    pub fn seen(&self) -> Seen {
        let mut f: Vec<Format> = vec![];
        for (w, h, r) in &self.formats {
            match f.iter_mut().find(|x| (x.width, x.height) == (*w, *h)) {
                Some(x) => x.rates.push(r.fps()),
                None => f.push(Format { width: *w, height: *h, rates: vec![r.fps()] }),
            }
        }
        let (width, height) = f.first().map_or((0, 0), |f| (f.width, f.height));
        Seen { id: self.id.clone(), name: self.name.clone(), width, height, external: true, formats: f, ..Default::default() }
    }
}
/// Where plug-ins lie.
pub fn folder() -> PathBuf {
    INPUTS.folder()
}
/// The plug-ins that are there; none is run.
pub fn plugins() -> Vec<Plugin> {
    INPUTS.plugins()
}
/// The person says that this file, as it is now, may be run or may not. The inputs of one that may not are known no more, and those that are open have ended.
pub fn allow(file: &str, yes: bool) -> Result<Plugin> {
    let p = INPUTS.allow(file, yes)?;
    if !yes {
        KNOWN.lock().retain(|x| x.file != p.file);
        for c in OPEN.lock().iter().filter_map(|x| x.1.upgrade()).filter(|c| c.input.file == p.file) {
            c.ended.lock().get_or_insert_with(|| format!("the plug-in {} is not allowed any more", p.file));
            c.stop.store(true, Release)
        }
    }
    Ok(p)
}
/// Inputs that were looked at.
static KNOWN: Mutex<Vec<Input>> = Mutex::new(vec![]);
pub fn known() -> Vec<Input> {
    KNOWN.lock().clone()
}
/// Runs every plug-in that is allowed, each in a helper of its own, and asks it what it has. Those that could not be, with why.
pub fn look() -> (Vec<Input>, Vec<(String, String)>) {
    let (mut all, mut not) = (vec![], vec![]);
    for p in plugins().into_iter().filter(|p| p.allowed) {
        match loaded(&p.file) {
            Ok((_, v)) => all.extend(v),
            Err(e) => not.push((p.file, format!("{e:#}"))),
        }
    }
    *KNOWN.lock() = all.clone();
    (all, not)
}
fn loaded(file: &str) -> Result<(Link, Vec<Input>)> {
    let (l, o) = INPUTS.start(file, WAIT)?;
    let n = |v: &Value| v.as_u64().unwrap_or(0) as u32;
    let one = |x: &Value| {
        let formats = x["formats"].as_array().into_iter().flatten().map(|f| [0, 1, 2, 3].map(|i| n(&f[i]))).filter(|f| host::usable(f[0], f[1]) && (1..=240_000).contains(&f[2]) && (1..=10_000).contains(&f[3])).map(|f| (f[0], f[1], FrameRate::new(f[2] as i32, f[3] as i32))).collect();
        Input { id: format!("{PREFIX}{}/{}", crate::allowed::name(file), n(&x["n"])), name: plain::name(x["name"].as_str().unwrap_or(""), 80), deck: x["deck"] == true, formats, n: n(&x["n"]), file: file.into() }
    };
    let v = o["inputs"].as_array().into_iter().flatten().map(one).collect();
    Ok((l, v))
}
/// What a deck is told, and what it does (`include/pounce_card.h`).
pub const DECK: [&str; 7] = ["ask", "stop", "play", "rewind", "forward", "cue", "record"];
#[derive(Copy, Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Deck {
    pub does: &'static str,
    /// The frame that it is at.
    pub timecode: Option<i64>,
}
/// An input that is open. Whoever wants its pictures listens.
pub struct Card {
    pub input: Input,
    pub format: (u32, u32, FrameRate),
    link: Mutex<Link>,
    mem: Arc<Shared>,
    ears: Mutex<Vec<(u64, OnPicture)>>,
    ended: Mutex<Option<String>>,
    stop: AtomicBool,
    pub lost: AtomicU64,
}
static OPEN: Mutex<Vec<(String, Weak<Card>)>> = Mutex::new(vec![]);
/// Opens an input that was looked at, or gives the one that is open. `format`: one of its sizes, and a rate; none: the usual one.
pub fn open(id: &str, format: Option<(u32, u32, f64)>) -> Result<Arc<Card>> {
    let mut all = OPEN.lock();
    all.retain(|x| x.1.strong_count() > 0);
    if let Some(c) = all.iter().find(|x| x.0 == id).and_then(|x| x.1.upgrade()).filter(|c| c.ended().is_none()) {
        ensure!(format.is_none_or(|f| (f.0, f.1) == (c.format.0, c.format.1) && (f.2 - c.format.2.fps()).abs() < 0.01), "{} is open in another size or rate", c.input.name);
        return Ok(c);
    }
    let x = KNOWN.lock().iter().find(|x| x.id == id).cloned().with_context(|| format!("{id} is not there: capture cards are looked for first"))?;
    let f = match format {
        None => x.formats.first().copied(),
        Some((w, h, r)) => x.formats.iter().find(|f| (f.0, f.1) == (w, h) && (f.2.fps() - r).abs() < 0.01).copied(),
    };
    let f = f.with_context(|| format!("{} does not have that size at that rate", x.name))?;
    let (mut link, _) = loaded(&x.file)?;
    let mem = Shared::new(f.0 as usize * f.1 as usize * 3 / 2 * SLOTS)?;
    link.ask(&json!({"op": "open", "input": x.n, "width": f.0, "height": f.1, "num": f.2.num, "den": f.2.den, "slots": SLOTS, "bytes": mem.len()}), &[mem.fd()], WAIT)?;
    let c = Arc::new(Card { input: x, format: f, link: Mutex::new(link), mem, ears: Mutex::default(), ended: Mutex::default(), stop: AtomicBool::new(false), lost: AtomicU64::new(0) });
    all.push((id.into(), Arc::downgrade(&c)));
    let w = Arc::downgrade(&c);
    sys::spawn("pounce.card", sys::Qos::UserInitiated, move || follow(&w));
    Ok(c)
}
/// Fetches pictures as long as somebody has the card.
fn follow(w: &Weak<Card>) {
    let mut done: Option<u64> = None;
    while let Some(c) = w.upgrade().filter(|c| !c.stop.load(Acquire)) {
        // (the link is let go between two: a deck is told something)
        let r = c.link.lock().ask(&json!({"op": "next", "wait": 25, "done": done.take()}), &[], WAIT);
        match r {
            Err(e) => {
                *c.ended.lock() = Some(format!("{e:#}"));
                return;
            }
            Ok(o) => {
                c.lost.fetch_add(o["lost"].as_u64().unwrap_or(0), Relaxed);
                if let Some(why) = o["ended"].as_str() {
                    *c.ended.lock() = Some(plain::name(why, 200));
                    return;
                }
                if let Some(slot) = o["slot"].as_u64() {
                    done = Some(slot);
                    match c.picture(slot as usize) {
                        Ok(pixels) => {
                            let p = Picture { host: o["host"].as_u64().unwrap_or(0), pixels, timecode: o["timecode"].as_i64().filter(|t| *t >= 0) };
                            let ears: Vec<OnPicture> = c.ears.lock().iter().map(|e| e.1.clone()).collect();
                            ears.iter().for_each(|e| e(p.clone()))
                        }
                        Err(e) => logw!("card", "{e:#}"),
                    }
                }
            }
        }
    }
}
impl Card {
    fn picture(&self, slot: usize) -> Result<crate::PixelBuffer> {
        let (w, h) = (self.format.0 as usize, self.format.1 as usize);
        let at = slot * w * h * 3 / 2;
        ensure!(slot < SLOTS, "a picture that is nowhere");
        let d = self.mem.copy_out(at, w * h * 3 / 2);
        let mut b = crate::PixelBuffer::new(self.format.0, self.format.1, pn_gpu::fourcc(b"420v"))?;
        b.map_write(0, |p, row| (0..h).for_each(|y| p[y * row..y * row + w].copy_from_slice(&d[y * w..(y + 1) * w])))?;
        let c = &d[w * h..];
        b.map_write(1, |p, row| (0..h / 2).for_each(|y| p[y * row..y * row + w].copy_from_slice(&c[y * w..(y + 1) * w])))?;
        Ok(b.freeze())
    }
    /// Its pictures go there until `Listening` is let go.
    pub fn listen(self: &Arc<Card>, on: OnPicture) -> Listening {
        static N: AtomicU64 = AtomicU64::new(1);
        let n = N.fetch_add(1, Relaxed);
        self.ears.lock().push((n, on));
        Listening(self.clone(), n)
    }
    pub fn ended(&self) -> Option<String> {
        self.ended.lock().clone()
    }
    /// Tells the deck something, and what it does then.
    pub fn deck(&self, command: &str, value: i64) -> Result<Deck> {
        ensure!(self.input.deck, "there is no deck behind {}", self.input.name);
        let n = DECK.iter().position(|d| *d == command).with_context(|| format!("a deck is told {}, not {command}", DECK[1..].join(", ")))?;
        let o = self.link.lock().ask(&json!({"op": "deck", "command": n, "value": value}), &[], WAIT)?;
        Ok(Deck { does: DECK.get(o["does"].as_u64().unwrap_or(0) as usize).copied().unwrap_or("ask"), timecode: o["timecode"].as_i64().filter(|t| *t >= 0) })
    }
}
impl Drop for Card {
    fn drop(&mut self) {
        self.stop.store(true, Release);
        // (the plug-in closes its input in order; one that does not is ended with its helper)
        let _ = self.link.get_mut().ask(&json!({"op": "close"}), &[], Duration::from_secs(2));
    }
}
pub struct Listening(Arc<Card>, u64);
impl Listening {
    pub fn card(&self) -> &Arc<Card> {
        &self.0
    }
}
impl Drop for Listening {
    fn drop(&mut self) {
        self.0.ears.lock().retain(|e| e.0 != self.1)
    }
}
