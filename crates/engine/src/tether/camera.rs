//! A camera at the other end of a link: its settings, its focus, what it sees now, and the pictures that it takes.
//!
//! Two ways of speaking. The one of the standard (ISO 15740): settings by their descriptions, a picture by InitiateCapture, files by the events that say they are there. And that of Sony's
//! cameras in the mode PC Remote (Camera Control PTP 3), which have their own questions for all of it and say what they see now. Source of Sony's codes and sequences: the crate
//! sony-camera-ptp 0.2.0 (MIT or Apache 2, notice in tools/third_party.py), which took them from Sony's public reference; no line of it is here.
use super::ptp::{self, *};
use pn_base::*;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

// ------------------------------------------------------------------ Sony (see above)
const SONY: u32 = 0x11;
mod sony {
    pub const CONNECT: u16 = 0x9201;
    pub const INFO: u16 = 0x9202;
    pub const SET: u16 = 0x9205;
    pub const CONTROL: u16 = 0x9207;
    pub const ALL: u16 = 0x9209;
    /// The version that is spoken: 3.00.
    pub const V3: u16 = 0x012C;
    pub const SHUTTER: u16 = 0xD20D;
    pub const BATTERY: u16 = 0xD218;
    pub const FOCUS_FOUND: u16 = 0xD213;
    pub const WAITING: u16 = 0xD215;
    pub const ISO: u16 = 0xD21E;
    pub const LIVE: u16 = 0xD221;
    pub const SAVES_TO: u16 = 0xD222;
    pub const PRIORITY: u16 = 0xD25A;
    pub const HALF: u16 = 0xD2C1;
    pub const FULL: u16 = 0xD2C2;
    pub const NEAR_FAR: u16 = 0xD2D1;
    pub const UP: i64 = 1;
    pub const DOWN: i64 = 2;
    pub const SHOT: u32 = 0xFFFF_C001;
    pub const PICTURE: u32 = 0xFFFF_C002;
    /// The most that the wheel of the focus is turned at a time, either way.
    pub const WHEEL: i32 = 7;
}
/// How long a camera that says that it is busy (every answer of the standard may be that, ISO 15740 clause 11.3.25: it writes its card, it develops) is asked again.
const BUSY: Duration = Duration::from_secs(5);
/// The way to the camera is gone: its cable is out, it was switched off. Everything else that goes wrong with one may go right the next time.
#[derive(Debug)]
pub struct Gone(String);
impl std::fmt::Display for Gone {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Gone {}
pub fn is_gone(e: &AnyError) -> bool {
    e.downcast_ref::<Gone>().is_some()
}
/// How long a picture may take beyond its exposure.
const SLOW: Duration = Duration::from_secs(20);
/// The largest file that is taken from a camera.
const LARGEST: u32 = 2 << 30;

/// A setting as people know it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Setting {
    pub id: &'static str,
    pub value: String,
    pub choices: Vec<String>,
    /// It can be set from here now.
    pub set: bool,
}
pub const SETTINGS: [&str; 7] = ["shutter", "aperture", "iso", "compensation", "white_balance", "focus", "program"];
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Focus {
    Auto,
    /// Steps to what is far (below 0: to what is near).
    Step(i32),
}
/// A picture that was taken.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub name: String,
    pub data: Vec<u8>,
}
pub struct Camera {
    link: Box<dyn Link>,
    device: Device,
    sony: bool,
    props: BTreeMap<u16, Property>,
    /// Pictures that were announced and not fetched yet.
    added: Vec<u32>,
    seen_once: bool,
    /// Why a picture could not be had.
    lost: Option<String>,
    /// What came of it, where its end is missing.
    part: Option<Shot>,
    /// The last one that came: its name, its length and what is in it.
    last: Option<(String, usize, u64)>,
}
// ------------------------------------------------------------------ words of values
fn seconds(t: f64) -> String {
    if t >= 0.3 { format!("{} s", trim(t)) } else { format!("1/{}", (1.0 / t).round()) }
}
fn trim(v: f64) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map_or(s.clone(), str::to_string)
}
/// White balance, focus and program of the standard (clauses 13.5.5, 13.5.10, 13.5.14). What a maker has beyond it has a word where one is known, else it is "own" and its number.
const WHITE: [(i64, &str); 7] = [(1, "manual"), (2, "auto"), (3, "one_push"), (4, "daylight"), (5, "fluorescent"), (6, "tungsten"), (7, "flash")];
const FOCUS: [(i64, &str); 3] = [(1, "manual"), (2, "auto"), (3, "macro")];
const PROGRAM: [(i64, &str); 7] = [(1, "manual"), (2, "auto"), (3, "aperture"), (4, "shutter"), (5, "creative"), (6, "action"), (7, "portrait")];
/// Sony's beyond the standard: 0x8007 and 0x8009 from the crate that is named above, 0x8004 is the AF-C of its cameras.
const FOCUS_SONY: [(i64, &str); 3] = [(0x8004, "continuous"), (0x8007, "manual_reverse"), (0x8009, "preset")];
fn word(t: &[(i64, &str)], n: i64) -> String {
    t.iter().find(|x| x.0 == n).map_or_else(|| format!("own {n:X}"), |x| x.1.to_string())
}
fn shown(id: &str, sony: bool, n: i64) -> String {
    match id {
        "shutter" if sony => match (n as u32, (n >> 16) as f64, (n & 0xFFFF) as f64) {
            (0, ..) => "bulb".into(),
            (u32::MAX, ..) => "–".into(),
            (_, a, b) if a == 1.0 && b > 1.0 => format!("1/{b}"),
            (_, a, b) => seconds(a / b.max(1.0)),
        },
        "shutter" => match n as u32 {
            0xFFFF_FFFF => "bulb".into(),
            n => seconds(n as f64 / 1e4),
        },
        "aperture" if (0xFFFD..=0xFFFF).contains(&n) => "–".into(),
        "aperture" => format!("f/{}", trim(n as f64 / 100.0)),
        "iso" if sony && n & 0xFF_FFFF == 0xFF_FFFF || !sony && n == 0xFFFF => "auto".into(),
        "iso" => (if sony { n & 0xFF_FFFF } else { n }).to_string(),
        "compensation" => format!("{:+.1}", n as f64 / 1000.0).replace("+0.0", "0").replace("-0.0", "0"),
        "white_balance" => word(&WHITE, n),
        "focus" if sony && FOCUS_SONY.iter().any(|x| x.0 == n) => word(&FOCUS_SONY, n),
        "focus" => word(&FOCUS, n),
        _ => word(&PROGRAM, n),
    }
}
impl Camera {
    /// Speaks with the camera at the end of the link.
    pub fn open(mut link: Box<dyn Link>) -> Result<Camera> {
        let device = Device::read(&ask(&mut *link, "to say what it is", GET_DEVICE_INFO, &[], None)?.data).context("the camera cannot be understood")?;
        if !link.opened() {
            let r = link.ask(OPEN_SESSION, &[1], None)?;
            ensure!(r.code == OK || r.code == SESSION_ALREADY_OPEN, "the camera refuses to be used: {}", refusal(r.code));
        }
        let sony = device.extension == SONY && device.operations.contains(&sony::CONNECT);
        let mut c = Camera { link, device, sony, props: BTreeMap::new(), added: vec![], seen_once: false, lost: None, part: None, last: None };
        if sony {
            for phase in [1, 2] {
                c.ask("to be connected", sony::CONNECT, &[phase, 0, 0], None)?;
            }
            // (an empty answer: it is not ready yet)
            let mut version = None;
            for _ in 0..20 {
                let r = c.ask("to be connected", sony::INFO, &[sony::V3 as u32], None)?;
                if let Some(v) = Reader::new(&r.data).u16().ok().filter(|_| !r.data.is_empty()) {
                    version = Some(v);
                    break;
                }
                std::thread::sleep(Duration::from_millis(50))
            }
            let v = version.context("the camera is not ready: connect it again")?;
            ensure!(v >= sony::V3, "this camera speaks an older language of Sony's (version {}), which is not supported: what it takes can come through a folder", v as f64 / 100.0);
            c.ask("to be connected", sony::CONNECT, &[3, 0, 0], None)?;
        }
        c.look()?;
        // (what is set from here goes before the wheels of the camera while the session lasts)
        if c.props.get(&sony::PRIORITY).is_some_and(|_| sony) {
            c.put(sony::PRIORITY, 1)?;
            c.look()?
        }
        Ok(c)
    }
    /// Asks, and asks again where the camera is busy.
    fn raw(&mut self, op: u16, params: &[u32], out: Option<&[u8]>) -> Result<Reply> {
        let end = Instant::now() + BUSY;
        loop {
            let r = self.link.ask(op, params, out).map_err(|e| Gone(format!("{e:#}")))?;
            if r.code != DEVICE_BUSY || Instant::now() > end {
                return Ok(r);
            }
            std::thread::sleep(Duration::from_millis(50))
        }
    }
    fn ask(&mut self, what: &str, op: u16, params: &[u32], out: Option<&[u8]>) -> Result<Reply> {
        let r = self.raw(op, params, out)?;
        ensure!(r.code == OK, "the camera refuses {what}: {}", refusal(r.code));
        Ok(r)
    }
    pub fn name(&self) -> String {
        let n = format!("{} {}", self.device.maker.trim(), self.device.model.trim());
        let n = pn_base::plain::name(n.trim(), 80);
        if n.is_empty() { self.link.name() } else { n }
    }
    /// Its settings as they are now.
    pub fn look(&mut self) -> Result<()> {
        if self.sony {
            let d = self.ask("to say its settings", sony::ALL, &[], None)?.data;
            self.props = all_of_sony(&d)?;
            return Ok(());
        }
        let has: Vec<u16> = [BATTERY, WHITE_BALANCE, F_NUMBER, FOCUS_DISTANCE, FOCUS_MODE, EXPOSURE_TIME, EXPOSURE_PROGRAM, EXPOSURE_INDEX, EXPOSURE_BIAS].into_iter().filter(|p| self.device.properties.contains(p)).collect();
        for p in has {
            let r = self.raw(GET_PROP_DESC, &[p as u32], None)?;
            if r.code == DEVICE_BUSY {
                continue;
            }
            // (a setting that it does not have in this mode)
            match (r.code == OK).then(|| Property::read(&mut Reader::new(&r.data))) {
                Some(Ok(x)) => drop(self.props.insert(p, x)),
                _ => drop(self.props.remove(&p)),
            }
        }
        Ok(())
    }
    fn code(&self, id: &str) -> Option<u16> {
        Some(match id {
            "shutter" => if self.sony { sony::SHUTTER } else { EXPOSURE_TIME },
            "aperture" => F_NUMBER,
            "iso" => if self.sony { sony::ISO } else { EXPOSURE_INDEX },
            "compensation" => EXPOSURE_BIAS,
            "white_balance" => WHITE_BALANCE,
            "focus" => FOCUS_MODE,
            "program" => EXPOSURE_PROGRAM,
            _ => return None,
        })
    }
    pub fn settings(&self) -> Vec<Setting> {
        let one = |id: &'static str| {
            let p = self.props.get(&self.code(id)?)?;
            let mut all: Vec<i64> = p.choices.clone();
            if let Some((a, b, s)) = p.range.filter(|r| r.2 > 0 && (r.1 - r.0) / r.2 <= 400) {
                all = (0..=(b - a) / s).map(|k| a + k * s).collect()
            }
            // (several numbers of a maker can read the same: the first is the one)
            let mut choices: Vec<String> = vec![];
            all.iter().map(|n| shown(id, self.sony, *n)).for_each(|w| if !choices.contains(&w) { choices.push(w) });
            Some(Setting { id, value: p.now.number().map_or(String::new(), |n| shown(id, self.sony, n)), choices, set: p.set })
        };
        SETTINGS.into_iter().filter_map(one).collect()
    }
    pub fn battery(&self) -> Option<i64> {
        self.props.get(&if self.sony { sony::BATTERY } else { BATTERY })?.now.number().filter(|b| (0..=100).contains(b))
    }
    fn put(&mut self, code: u16, n: i64) -> Result<()> {
        let kind = self.props.get(&code).context("the camera has no such setting")?.kind;
        let b = bytes(kind, n).context("the camera does not take that value")?;
        let op = if self.sony { sony::SET } else { SET_PROP };
        self.ask("that", op, &[code as u32], Some(&b)).map(drop)
    }
    /// A setting by its name and a value as it is shown; true when the camera says afterwards that it has it.
    pub fn set(&mut self, id: &str, value: &str) -> Result<()> {
        let code = self.code(id).with_context(|| format!("'{id}' is no setting of a camera: {}", SETTINGS.join(", ")))?;
        let p = self.props.get(&code).cloned().with_context(|| format!("this camera does not have {id}"))?;
        ensure!(p.set, "{id} cannot be set from here now: the camera has it in its own hands (its mode dial, its lens)");
        let mut all = p.choices.clone();
        if let Some((a, b, s)) = p.range {
            let s = s.max(1);
            all.extend((0..=((b - a) / s).min(100_000)).map(|k| a + k * s))
        }
        let n = all.iter().copied().find(|n| shown(id, self.sony, *n).eq_ignore_ascii_case(value.trim())).with_context(|| {
            let v: Vec<String> = self.settings().into_iter().find(|s| s.id == id).map(|s| s.choices).unwrap_or_default();
            format!("{id}: this camera takes {}, not {value}", if v.len() > 60 { format!("{} to {}", v[0], v[v.len() - 1]) } else { v.join(", ") })
        })?;
        self.put(code, n)?;
        // a camera says yes also to what it does not do
        let end = Instant::now() + Duration::from_secs(2);
        loop {
            self.look()?;
            if self.props.get(&code).and_then(|p| p.now.number()) == Some(n) {
                return Ok(());
            }
            ensure!(Instant::now() < end, "the camera did not take {id} {value}");
            std::thread::sleep(Duration::from_millis(50))
        }
    }
    fn control(&mut self, what: &str, code: u16, n: i64) -> Result<()> {
        let kind = self.props.get(&code).filter(|p| p.control).with_context(|| format!("this camera does not {what} from here"))?.kind;
        let b = bytes(kind, n).with_context(|| format!("the camera does not {what} so far"))?;
        self.ask(&format!("to {what}"), sony::CONTROL, &[code as u32], Some(&b)).map(drop)
    }
    /// Whether it focuses by steps from here.
    pub fn steps(&self) -> bool {
        self.props.get(&if self.sony { sony::NEAR_FAR } else { FOCUS_DISTANCE }).is_some_and(|p| p.control || p.set)
    }
    pub fn focus(&mut self, f: Focus) -> Result<bool> {
        match f {
            Focus::Step(0) => Ok(true),
            Focus::Step(n) if self.sony => {
                // (as often as it takes: its wheel goes so far at a time)
                let mut left = n;
                while left != 0 {
                    let k = left.clamp(-sony::WHEEL, sony::WHEEL);
                    self.control("focus by steps", sony::NEAR_FAR, k as i64)?;
                    left -= k;
                    if left != 0 {
                        std::thread::sleep(Duration::from_millis(30))
                    }
                }
                Ok(true)
            }
            Focus::Step(n) => {
                self.look()?;
                let p = self.props.get(&FOCUS_DISTANCE).filter(|p| p.set).cloned().context("this camera does not focus by steps from here")?;
                let now = p.now.number().context("the camera does not say where it focuses")?;
                // (its own distances, one after the other)
                let to = match p.range {
                    Some((a, b, s)) => (now + n as i64 * s.max(1)).clamp(a, b),
                    None => {
                        let mut v = p.choices.clone();
                        v.sort_unstable();
                        let i = v.iter().position(|x| *x >= now).unwrap_or(v.len().saturating_sub(1)) as i64;
                        *v.get((i + n as i64).clamp(0, v.len() as i64 - 1) as usize).context("the camera does not say where it can focus")?
                    }
                };
                self.put(FOCUS_DISTANCE, to)?;
                self.look()?;
                Ok(true)
            }
            Focus::Auto if self.sony => {
                self.control("focus", sony::HALF, sony::DOWN)?;
                let found = self.settled(Duration::from_secs(3));
                self.control("focus", sony::HALF, sony::UP)?;
                found
            }
            Focus::Auto => bail!("this camera focuses when it takes a picture: it has no way to be told before"),
        }
    }
    /// Waits until the autofocus has come to an end: whether it found something.
    fn settled(&mut self, most: Duration) -> Result<bool> {
        let end = Instant::now() + most;
        loop {
            self.look()?;
            match self.props.get(&sony::FOCUS_FOUND).and_then(|p| p.now.number()) {
                Some(2 | 6) => return Ok(true),
                Some(3 | 7) => return Ok(false),
                None => return Ok(true),
                // (focused by hand there is nothing to wait for)
                _ if Instant::now() > end || self.props.get(&FOCUS_MODE).and_then(|p| p.now.number()) == Some(1) => return Ok(true),
                _ => std::thread::sleep(Duration::from_millis(30)),
            }
        }
    }
    /// It says what it sees now.
    pub fn sees(&self) -> bool {
        self.sony && self.props.get(&sony::LIVE).and_then(|p| p.now.number()) == Some(1)
    }
    /// What it sees now, as a JPEG. None: not ready yet.
    pub fn picture(&mut self) -> Result<Option<Vec<u8>>> {
        ensure!(self.sony, "this camera does not show what it sees: only Sony's in the mode PC Remote do here");
        if !self.seen_once {
            self.ask("to show what it sees", GET_OBJECT_INFO, &[sony::PICTURE], None)?;
            self.seen_once = true
        }
        let r = self.link.ask(GET_OBJECT, &[sony::PICTURE], None).map_err(|e| Gone(format!("{e:#}")))?;
        if r.code == ACCESS_DENIED || r.code == DEVICE_BUSY {
            return Ok(None);
        }
        ensure!(r.code == OK, "the camera refuses to show what it sees: {}", refusal(r.code));
        // (one that is not whole is left out: the next one comes at once)
        let mut h = Reader::new(&r.data);
        let (Ok(at), Ok(n)) = (h.u32(), h.u32()) else { return Ok(None) };
        let (at, n) = (at as usize, n as usize);
        Ok(at.checked_add(n).and_then(|e| r.data.get(at..e)).filter(|_| n > 0 && at >= 8).map(<[u8]>::to_vec))
    }
    /// Takes a picture. What comes of it: `fetch`.
    pub fn shoot(&mut self) -> Result<()> {
        if !self.sony {
            return self.ask("to take a picture", INITIATE_CAPTURE, &[0, 0], None).map(drop);
        }
        self.look()?;
        let to = self.props.get(&sony::SAVES_TO).and_then(|p| p.now.number());
        ensure!(to != Some(0x10), "the camera keeps what it takes on its card alone: set Still Image Save Destination to PC, or to both");
        self.control("take a picture", sony::HALF, sony::DOWN)?;
        let done = self.settled(Duration::from_secs(3)).and_then(|_| self.control("take a picture", sony::FULL, sony::DOWN)).and_then(|_| {
            // (as long as a finger is on it)
            std::thread::sleep(Duration::from_millis(60));
            self.control("take a picture", sony::FULL, sony::UP)
        });
        // what is held is let go, whatever happened
        let up = self.control("take a picture", sony::HALF, sony::UP);
        done.and(up)
    }
    /// How long a picture may be under way.
    pub fn patience(&self) -> Duration {
        let n = self.props.get(&self.code("shutter").unwrap_or(0)).and_then(|p| p.now.number()).unwrap_or(0);
        let t = if self.sony { (n >> 16) as f64 / ((n & 0xFFFF) as f64).max(1.0) } else { n as f64 / 1e4 };
        // (twice, for cameras that take a dark picture after a long one)
        SLOW + Duration::from_secs_f64((t * 2.5).clamp(0.0, 600.0))
    }
    /// How long the picture that is being exposed takes, twice (for cameras that take a dark picture after a long one).
    pub fn exposure(&self) -> Duration {
        self.patience() - SLOW
    }
    /// Pictures wait on the camera, also those that it has not developed yet.
    pub fn waits(&self) -> bool {
        if self.sony { self.props.get(&sony::WAITING).and_then(|p| p.now.number()).unwrap_or(0) & 0x7FFF != 0 } else { !self.added.is_empty() }
    }
    /// It keeps what it takes in its memory until it is fetched, and what is not fetched is gone with the connection. (Those of the standard have it on their card.)
    pub fn forgets(&self) -> bool {
        self.sony
    }
    /// The next picture that can be had now, whoever took it. One at a time: a camera may let a picture go when it has sent it, so it is kept before the next one is asked for. None: there is none
    /// now, or it did not come whole (`lost`).
    pub fn next(&mut self) -> Result<Option<Shot>> {
        if self.sony {
            self.link.events();
            self.look()?;
            let n = self.props.get(&sony::WAITING).and_then(|p| p.now.number()).unwrap_or(0);
            if n & 0x8000 == 0 || n & 0x7FFF == 0 {
                return Ok(None);
            }
            let s = self.one(sony::SHOT)?;
            // (a picture is gone from the camera when it was fetched: the same one again, byte for byte, is one that it has not let go yet)
            let is = s.as_ref().map(|s| (s.name.clone(), s.data.len(), hash64(&s.data, 0)));
            if is.is_some() && is == self.last {
                return Ok(None);
            }
            self.last = is.or(self.last.take());
            return Ok(s);
        }
        for (code, p) in self.link.events() {
            if let (OBJECT_ADDED, Some(h)) = (code, p.first()) {
                self.added.push(*h)
            }
        }
        while !self.added.is_empty() {
            match self.one(self.added[0]) {
                Ok(s) => {
                    self.added.remove(0);
                    // (a folder of the card is none)
                    if s.is_some() || self.lost.is_some() {
                        return Ok(s);
                    }
                }
                Err(e) if is_gone(&e) => return Err(e),
                Err(e) => {
                    self.added.remove(0);
                    self.lost = Some(format!("{e:#}"));
                    return Ok(None);
                }
            }
        }
        Ok(None)
    }
    /// Why a picture could not be had, once.
    pub fn lost(&mut self) -> Option<String> {
        self.lost.take()
    }
    /// What came of it, once, where its end is missing.
    pub fn part(&mut self) -> Option<Shot> {
        self.part.take()
    }
    /// None: a folder of the card, or a picture that did not come whole.
    fn one(&mut self, h: u32) -> Result<Option<Shot>> {
        let o = Object::read(&self.ask("to say what a picture is", GET_OBJECT_INFO, &[h], None)?.data)?;
        // 0x3001 is a folder
        if o.format == 0x3001 {
            return Ok(None);
        }
        ensure!(o.size <= LARGEST, "the camera has a file of {} bytes, which is too large", o.size);
        let data = self.ask("to send a picture", GET_OBJECT, &[h], None)?.data;
        if data.len() as u64 != o.size as u64 {
            self.lost = Some(format!("a picture did not come whole: {} of {} bytes", data.len(), o.size));
            // (one that the camera keeps no more is better than nothing: a RAW that lacks its end has its preview)
            self.part = Some(Shot { name: o.name, data }).filter(|s| self.sony && !s.data.is_empty());
            return Ok(None);
        }
        Ok(Some(Shot { name: o.name, data }))
    }
}
impl Drop for Camera {
    fn drop(&mut self) {
        if !self.link.opened() {
            let _ = self.link.ask(CLOSE_SESSION, &[], None);
        }
    }
}
/// The list of all settings and buttons: a count of 64 bits, then one after the other: code, kind, whether it can be set (or which kind of button it is), whether it is there now, the value
/// that it came with, the value that it has, and what it can be; of a list of values two, the first of which can be set. What is behind one that cannot be understood is left.
fn all_of_sony(d: &[u8]) -> Result<BTreeMap<u16, Property>> {
    let mut r = Reader::new(d);
    r.u64()?;
    let mut m = BTreeMap::new();
    let one = |r: &mut Reader| -> Result<Property> {
        let (code, kind) = (r.u16()?, r.u16()?);
        let (set, there) = (r.u8()?, r.u8()?);
        r.value(kind)?;
        let now = r.value(kind)?;
        let (mut choices, mut range) = (vec![], None);
        match r.u8()? {
            0 => {}
            1 => {
                let v = [r.value(kind)?, r.value(kind)?, r.value(kind)?];
                range = v[0].number().zip(v[1].number()).zip(v[2].number()).map(|((a, b), c)| (a, b, c))
            }
            2 => {
                let mut list = || -> Result<Vec<i64>> {
                    let n = r.u16()? as usize;
                    Ok((0..n).map(|_| r.value(kind)).collect::<Result<Vec<_>>>()?.iter().filter_map(Value::number).collect())
                };
                choices = list()?;
                list()?;
            }
            f => bail!("a form {f} of a setting"),
        }
        Ok(Property { code, kind, set: set == 1 && there == 1, control: set & 0x80 != 0, now, choices, range })
    };
    while r.left() > 0 && m.len() < 4096 {
        match one(&mut r) {
            Ok(p) => drop(m.insert(p.code, p)),
            Err(e) => {
                logw!("tether", "settings of the camera: {e:#}");
                break;
            }
        }
    }
    Ok(m)
}
