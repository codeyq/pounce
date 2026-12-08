//! A camera that stands in for one: it speaks PTP as the standard says it, or as Sony's cameras do, is as strict as they are, and makes pictures that are as bright as its settings say.
//! Tests speak with it; no camera of this Mac is ever looked for by one.
use super::ptp::*;
use parking_lot::Mutex;
use pn_base::*;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug)]
struct Prop {
    kind: u16,
    /// 0: to be read, 1: to be set, 0x80 and more: a button or a wheel (Sony).
    set: u8,
    now: i64,
    choices: Vec<i64>,
}
#[derive(Default)]
pub struct World {
    sony: bool,
    open: bool,
    /// How far the handshake of Sony's has come.
    phase: u32,
    props: BTreeMap<u16, Prop>,
    /// What waits on it, by its handle.
    files: BTreeMap<u32, (String, Vec<u8>)>,
    events: Vec<(u16, Vec<u32>)>,
    taken: u32,
    /// Pictures that are not ready yet: how often it is asked until they are.
    under_way: u32,
    half: bool,
    full: bool,
    /// Steps of its focus, from where it began.
    pub focus: i64,
    /// Every question that it was asked.
    pub asked: Vec<u16>,
    /// The cable is out.
    pub gone: bool,
    /// Camera RAW comes with every picture.
    pub raw: bool,
    /// It says yes and does nothing (as cameras do to what is not possible now).
    pub deaf: bool,
    /// What it calls its pictures from now on.
    pub called: Option<String>,
    /// Of a file it sends the half.
    pub short: bool,
}
/// The camera; what it does can be looked at and changed through any copy.
#[derive(Clone)]
pub struct Simulated(pub Arc<Mutex<World>>);

const FRAME: u32 = 0xFFFF_C002;
const SHOT: u32 = 0xFFFF_C001;
impl Simulated {
    /// One as the standard has it.
    pub fn standard() -> Simulated {
        let mut p = BTreeMap::new();
        let mut put = |code: u16, kind: u16, set: u8, now: i64, choices: &[i64]| drop(p.insert(code, Prop { kind, set, now, choices: choices.to_vec() }));
        put(BATTERY, 2, 0, 80, &[]);
        put(WHITE_BALANCE, 4, 1, 2, &[2, 4, 6]);
        put(F_NUMBER, 4, 1, 400, &[280, 400, 560, 800]);
        put(FOCUS_MODE, 4, 1, 1, &[1, 2]);
        put(FOCUS_DISTANCE, 4, 1, 1000, &[500, 1000, 2000, 65535]);
        put(EXPOSURE_TIME, 6, 1, 80, &[10, 20, 40, 80, 167, 10000]);
        put(EXPOSURE_PROGRAM, 4, 0, 1, &[1, 2, 3, 4]);
        put(EXPOSURE_INDEX, 4, 1, 400, &[100, 200, 400, 800, 1600]);
        put(EXPOSURE_BIAS, 3, 1, 0, &[-1000, -333, 0, 333, 1000]);
        Simulated(Arc::new(Mutex::new(World { props: p, ..Default::default() })))
    }
    /// One of Sony's, in the mode PC Remote.
    pub fn sony() -> Simulated {
        let mut p = BTreeMap::new();
        let mut put = |code: u16, kind: u16, set: u8, now: i64, choices: &[i64]| drop(p.insert(code, Prop { kind, set, now, choices: choices.to_vec() }));
        let t = |a: i64, b: i64| a << 16 | b;
        put(WHITE_BALANCE, 4, 1, 2, &[2, 4, 6]);
        put(F_NUMBER, 4, 1, 400, &[280, 400, 560, 800]);
        put(FOCUS_MODE, 4, 1, 2, &[1, 2, 0x8004]);
        put(EXPOSURE_PROGRAM, 6, 0, 1, &[1, 2, 3, 4]);
        put(EXPOSURE_BIAS, 3, 1, 0, &[-1000, -300, 0, 300, 1000]);
        put(0xD20D, 6, 1, t(1, 125), &[t(1, 1000), t(1, 500), t(1, 250), t(1, 125), t(1, 60), t(10, 10)]);
        put(0xD218, 1, 0, 64, &[]);
        put(0xD213, 2, 0, 1, &[]);
        put(0xD215, 4, 0, 0, &[]);
        put(0xD21E, 6, 1, 400, &[0xFF_FFFF, 100, 200, 400, 800, 1600]);
        put(0xD221, 2, 0, 1, &[]);
        put(0xD222, 4, 1, 1, &[1, 0x10, 0x11]);
        put(0xD25A, 2, 1, 0, &[0, 1]);
        put(0xD2C1, 4, 0x81, 1, &[1, 2]);
        put(0xD2C2, 4, 0x81, 1, &[1, 2]);
        put(0xD2D1, 3, 0x82, 0, &[]);
        Simulated(Arc::new(Mutex::new(World { sony: true, props: p, ..Default::default() })))
    }
    pub fn boxed(&self) -> Box<dyn Link> {
        Box::new(self.clone())
    }
    /// The person at the camera presses its button.
    pub fn pressed(&self) -> Result<()> {
        self.0.lock().take()
    }
    /// The person at the camera turns a wheel of it.
    pub fn turned(&self, code: u16, to: i64) {
        if let Some(p) = self.0.lock().props.get_mut(&code) {
            p.now = to
        }
    }
    pub fn value(&self, code: u16) -> Option<i64> {
        self.0.lock().props.get(&code).map(|p| p.now)
    }
}
impl World {
    fn get(&self, code: u16) -> i64 {
        self.props.get(&code).map_or(0, |p| p.now)
    }
    /// How bright what it sees is: 0.18 at 1/125, f/4 and ISO 400.
    pub fn light(&self) -> f64 {
        let t = if self.sony { let n = self.get(0xD20D); (n >> 16) as f64 / ((n & 0xFFFF) as f64).max(1.0) } else { self.get(EXPOSURE_TIME) as f64 / 1e4 };
        let iso = if self.sony { self.get(0xD21E) & 0xFF_FFFF } else { self.get(EXPOSURE_INDEX) } as f64;
        let f = self.get(F_NUMBER) as f64 / 100.0;
        (0.18 * (t * 125.0) * (iso / 400.0) * (16.0 / (f * f))).clamp(0.0, 1.0)
    }
    fn picture(&self, w: u32, h: u32) -> Result<Vec<u8>> {
        let v = pn_color::Transfer::Srgb.encode(self.light()) as f32;
        // (a mark at its top left that is as far from the side as the focus is far)
        let at = (self.focus.clamp(-20, 20) + 20) as u32;
        let px = (0..w * h).map(|i| if i / w < h / 8 && i % w >= at && i % w < at + 4 { [1.0, 0.0, 0.0, 1.0] } else { [v, v, v, 1.0] }).collect();
        pn_media::encode_said(pn_media::Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Jpeg, 0.95, None, None)
    }
    fn take(&mut self) -> Result<()> {
        self.taken += 1;
        let d = self.picture(96, 64)?;
        let n = format!("DSC{:05}", self.taken);
        let h = self.taken * 16;
        self.files.insert(h, (format!("{n}.JPG"), d.clone()));
        if self.raw {
            self.files.insert(h + 1, (format!("{n}.TIF"), pn_media::encode_said(pn_media::Image { w: 96, h: 64, px: vec![[self.light() as f32; 4]; 96 * 64], color_space: "srgb".into() }, pn_media::ImageFormat::Tiff16, 1.0, None, None)?));
        }
        if self.sony {
            self.under_way = 2
        } else {
            self.events.push((OBJECT_ADDED, vec![h]));
            if self.raw {
                self.events.push((OBJECT_ADDED, vec![h + 1]))
            }
        }
        Ok(())
    }
    fn described(&self, code: u16, w: &mut Writer, two: bool) {
        let Some(p) = self.props.get(&code) else { return };
        w.u16(code).u16(p.kind).u8(p.set);
        if two {
            w.u8(1);
        }
        w.number(p.kind, p.now).number(p.kind, p.now);
        if p.choices.is_empty() {
            w.u8(0);
            return;
        }
        w.u8(2);
        for _ in 0..1 + two as usize {
            w.u16(p.choices.len() as u16);
            p.choices.iter().for_each(|c| drop(w.number(p.kind, *c)))
        }
    }
    fn set(&mut self, code: u16, d: &[u8]) -> u16 {
        let deaf = self.deaf;
        let Some(p) = self.props.get_mut(&code) else { return 0x200A };
        let Ok(v) = Reader::new(d).value(p.kind) else { return 0x201B };
        let Some(n) = v.number().filter(|n| bytes(p.kind, *n).is_some_and(|b| b.len() == d.len())) else { return 0x201B };
        if p.set != 1 {
            return 0x200F;
        }
        if !p.choices.is_empty() && !p.choices.contains(&n) {
            return 0x201C;
        }
        if !deaf {
            p.now = n
        }
        OK
    }
    fn control(&mut self, code: u16, d: &[u8]) -> Result<u16> {
        let Some(p) = self.props.get(&code).filter(|p| p.set & 0x80 != 0) else { return Ok(0x200A) };
        let Some(n) = Reader::new(d).value(p.kind)?.number() else { return Ok(0x201B) };
        match (code, n) {
            (0xD2C1, 2) => {
                self.half = true;
                let hand = self.get(FOCUS_MODE) == 1;
                if let Some(p) = self.props.get_mut(&0xD213) {
                    p.now = if hand { 1 } else { 2 }
                }
            }
            (0xD2C1, 1) => {
                self.half = false;
                if let Some(p) = self.props.get_mut(&0xD213) {
                    p.now = 1
                }
            }
            // (a shutter that is pressed without its first half does nothing)
            (0xD2C2, 2) if self.half && !self.full => {
                self.full = true;
                self.take()?
            }
            (0xD2C2, 1) => self.full = false,
            // (the mark of its picture; by hand alone)
            (0xD2D1, n) if self.get(FOCUS_MODE) == 1 => self.focus += n,
            (0xD2D1, _) => return Ok(0x200F),
            _ => {}
        }
        Ok(OK)
    }
    fn answer(&mut self, op: u16, p: &[u32], out: Option<&[u8]>) -> Result<Reply> {
        let first = p.first().copied().unwrap_or(0);
        let no = |code: u16| Ok(Reply { code, ..Default::default() });
        let yes = |data: Vec<u8>| Ok(Reply { code: OK, data, ..Default::default() });
        if op != GET_DEVICE_INFO && op != OPEN_SESSION && !self.open {
            return no(0x2003);
        }
        if self.sony && (0x9203..=0x9210).contains(&op) && self.phase < 3 {
            return no(0x200F);
        }
        match op {
            GET_DEVICE_INFO => {
                let mut w = Writer::default();
                let ops: &[u16] = if self.sony { &[GET_DEVICE_INFO, OPEN_SESSION, CLOSE_SESSION, GET_OBJECT_INFO, GET_OBJECT, 0x9201, 0x9202, 0x9205, 0x9207, 0x9209] } else { &[GET_DEVICE_INFO, OPEN_SESSION, CLOSE_SESSION, GET_OBJECT_INFO, GET_OBJECT, INITIATE_CAPTURE, GET_PROP_DESC, GET_PROP, SET_PROP] };
                let props: Vec<u16> = if self.sony { vec![] } else { self.props.keys().copied().collect() };
                w.u16(100).u32(if self.sony { 0x11 } else { 0 }).u16(100).text("").u16(0).codes(ops).codes(&[]).codes(&props).codes(&[]).codes(&[]);
                w.text(if self.sony { "Sony Corporation" } else { "Stand-in" }).text(if self.sony { "ILCE-7RM5" } else { "Camera" }).text("1.0").text("0000");
                yes(w.0)
            }
            OPEN_SESSION if self.open => no(SESSION_ALREADY_OPEN),
            OPEN_SESSION => {
                self.open = true;
                yes(vec![])
            }
            CLOSE_SESSION => {
                (self.open, self.phase) = (false, 0);
                if let Some(p) = self.props.get_mut(&0xD25A) {
                    p.now = 0
                }
                yes(vec![])
            }
            GET_PROP_DESC if !self.sony => {
                let mut w = Writer::default();
                self.described(first as u16, &mut w, false);
                if w.0.is_empty() { no(0x200A) } else { yes(w.0) }
            }
            SET_PROP if !self.sony => no(self.set(first as u16, out.unwrap_or(&[]))),
            INITIATE_CAPTURE if !self.sony => {
                self.take()?;
                yes(vec![])
            }
            0x9201 if self.sony => {
                // one phase after the other
                if first != self.phase + 1 && first != 1 {
                    return no(0x201D);
                }
                self.phase = first;
                yes(vec![0; 8])
            }
            0x9202 if self.sony && self.phase >= 2 => {
                let mut w = Writer::default();
                w.u16(first as u16).codes(&[]).codes(&[]);
                yes(w.0)
            }
            0x9205 if self.sony => no(self.set(first as u16, out.unwrap_or(&[]))),
            0x9207 if self.sony => {
                let code = self.control(first as u16, out.unwrap_or(&[]))?;
                no(code)
            }
            0x9209 if self.sony => {
                let n = self.files.len() as i64;
                self.under_way = self.under_way.saturating_sub(1);
                let ready = self.under_way == 0;
                if let Some(p) = self.props.get_mut(&0xD215) {
                    p.now = if n > 0 && ready { 0x8000 | n } else { n }
                }
                let mut w = Writer::default();
                w.u64(self.props.len() as u64);
                self.props.keys().copied().collect::<Vec<_>>().into_iter().for_each(|c| self.described(c, &mut w, true));
                yes(w.0)
            }
            GET_OBJECT_INFO | GET_OBJECT if self.sony && first == FRAME => {
                let j = self.picture(160, 90)?;
                let mut w = Writer::default();
                if op == GET_OBJECT_INFO {
                    object(&mut w, "LIVE", 0x3801, 1 << 20)
                } else {
                    w.u32(32).u32(j.len() as u32).u32(0).u32(0);
                    w.0.resize(32, 0);
                    w.0.extend(j)
                }
                yes(w.0)
            }
            GET_OBJECT_INFO | GET_OBJECT => {
                let h = if self.sony { if first == SHOT && self.under_way == 0 { self.files.keys().next().copied() } else { None } } else { Some(first) };
                let Some((n, d)) = h.and_then(|h| self.files.get(&h)).cloned() else { return no(0x2009) };
                if op == GET_OBJECT_INFO {
                    let mut w = Writer::default();
                    object(&mut w, self.called.as_deref().unwrap_or(&n), 0x3801, d.len() as u32);
                    return yes(w.0);
                }
                // what was sent is gone from its memory
                if self.sony {
                    h.map(|h| self.files.remove(&h));
                }
                let n = if self.short { d.len() / 2 } else { d.len() };
                yes(d[..n].to_vec())
            }
            _ => no(0x2005),
        }
    }
}
fn object(w: &mut Writer, name: &str, format: u16, size: u32) {
    w.u32(1).u16(format).u16(0).u32(size).u16(0).u32(0).u32(0).u32(0).u32(0).u32(0).u32(0).u32(0).u16(0).u32(0).u32(0).text(name).text("").text("");
}
impl Link for Simulated {
    fn name(&self) -> String {
        "Stand-in".into()
    }
    fn ask(&mut self, op: u16, params: &[u32], out: Option<&[u8]>) -> Result<Reply> {
        let mut w = self.0.lock();
        ensure!(!w.gone, "the camera is not connected any more");
        w.asked.push(op);
        w.answer(op, params, out)
    }
    fn events(&mut self) -> Vec<(u16, Vec<u32>)> {
        std::mem::take(&mut self.0.lock().events)
    }
}
