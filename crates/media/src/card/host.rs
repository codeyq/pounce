//! The side of the helper process: it loads a plug-in of a capture card (`include/pounce_card.h`), and gives what that says and shows on to Pounce. Pictures go through shared memory.
use pn_base::{Context, Result, bail, ensure};
use pn_gpu::Shared;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_char, c_void};
use std::os::fd::OwnedFd;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

// ------------------------------------------------------------------ the interface, as the header has it
pub const INTERFACE: u32 = 1;
const FORMATS: usize = 32;
#[repr(C)]
#[derive(Copy, Clone, Default)]
struct Format {
    width: u32,
    height: u32,
    rate_num: u32,
    rate_den: u32,
}
#[repr(C)]
struct Input {
    name: [c_char; 64],
    has_deck: u32,
    formats: u32,
    format: [Format; FORMATS],
}
#[repr(C)]
struct Picture {
    host_ns: u64,
    timecode: i64,
    width: u32,
    height: u32,
    layout: u32,
    reserved: u32,
    plane: [*const c_void; 2],
    row: [u32; 2],
}
#[repr(C)]
struct Sink {
    to: *mut c_void,
    picture: unsafe extern "C" fn(*mut c_void, *const Picture),
    ended: unsafe extern "C" fn(*mut c_void, *const c_char),
}
#[repr(C)]
#[derive(Default)]
struct Deck {
    does: u32,
    reserved: u32,
    timecode: i64,
}
#[repr(C)]
struct Card {
    interface: u32,
    size: u32,
    name: *const c_char,
    inputs: Option<unsafe extern "C" fn() -> u32>,
    input: Option<unsafe extern "C" fn(u32, *mut Input) -> i32>,
    open: Option<unsafe extern "C" fn(u32, *const Format, *const Sink) -> *mut c_void>,
    close: Option<unsafe extern "C" fn(*mut c_void)>,
    deck: Option<unsafe extern "C" fn(*mut c_void, u32, i64, *mut Deck) -> i32>,
    error: Option<unsafe extern "C" fn() -> *const c_char>,
}
/// A picture that lies in a slot of the shared memory.
struct Held {
    slot: usize,
    host: u64,
    timecode: i64,
}
#[derive(Default)]
struct Room {
    free: Vec<usize>,
    come: VecDeque<Held>,
    lost: u64,
    /// Pictures of another size, one after the other.
    odd: u32,
    ended: Option<String>,
}
/// What a sink writes into.
struct Into {
    mem: Arc<Shared>,
    slot: usize,
    width: u32,
    height: u32,
    room: Mutex<Room>,
    more: Condvar,
}
impl Into {
    fn lock(&self) -> std::sync::MutexGuard<'_, Room> {
        self.room.lock().unwrap_or_else(|e| e.into_inner())
    }
}
struct Served {
    card: *const Card,
    opened: *mut c_void,
    into: Option<Arc<Into>>,
    /// Lives as long as what is open may call it.
    _sink: Option<Box<Sink>>,
}
impl Default for Served {
    fn default() -> Self {
        Served { card: std::ptr::null(), opened: std::ptr::null_mut(), into: None, _sink: None }
    }
}
/// Pictures of another size that an input may give while it changes.
const ODD: u32 = 8;
/// The largest picture that is taken.
pub const LARGEST: (u32, u32) = (8192, 4320);

fn text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: text of a plug-in, which ends with 0 as the header says. (A plug-in that breaks its word breaks this process, which is there for that.)
    pn_base::plain::name(&unsafe { CStr::from_ptr(p) }.to_string_lossy(), 200)
}
/// A picture of the plug-in becomes 4:2:0 in a slot of the shared memory.
unsafe extern "C" fn picture(to: *mut c_void, p: *const Picture) {
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: `to` is the Into that `open` gave (`Served` keeps it until `close` has returned); the picture is valid during the call.
        let (into, p) = unsafe { (&*(to as *const Into), &*p) };
        let (w, h) = (into.width as usize, into.height as usize);
        if (p.width as usize, p.height as usize) != (w, h) {
            // (somebody set the camera to another size: what was opened does not come any more)
            let mut r = into.lock();
            (r.lost, r.odd) = (r.lost + 1, r.odd + 1);
            if r.odd >= ODD && r.ended.is_none() {
                r.ended = Some(format!("the input gives pictures of {} x {} now, and was opened for {w} x {h}: look for capture cards again", p.width, p.height));
                into.more.notify_all()
            }
            return;
        }
        if p.plane[0].is_null() {
            return;
        }
        into.lock().odd = 0;
        let Some(slot) = into.lock().free.pop() else {
            into.lock().lost += 1;
            return;
        };
        let at = slot * into.slot;
        let line = |plane: usize, y: usize, n: usize| {
            // SAFETY: line `y` of a plane whose lines are `row` bytes apart, as the plug-in says.
            unsafe { std::slice::from_raw_parts((p.plane[plane] as *const u8).add(y * p.row[plane] as usize), n) }
        };
        let fits = match p.layout {
            1 => !p.plane[1].is_null() && p.row[0] as usize >= w && p.row[1] as usize >= w,
            2 => p.row[0] as usize >= w * 2,
            _ => false,
        };
        if !fits {
            into.lock().free.push(slot);
            return;
        }
        if p.layout == 1 {
            (0..h).for_each(|y| into.mem.copy_in(at + y * w, line(0, y, w)));
            (0..h / 2).for_each(|y| into.mem.copy_in(at + w * h + y * w, line(1, y, w)))
        } else {
            let mut row = vec![0u8; w];
            for y in 0..h {
                let l = line(0, y, w * 2);
                (0..w).for_each(|x| row[x] = l[x * 2 + 1]);
                into.mem.copy_in(at + y * w, &row)
            }
            // (the colours of two lines: their mean)
            for y in 0..h / 2 {
                let (a, b) = (line(0, y * 2, w * 2), line(0, y * 2 + 1, w * 2));
                (0..w).for_each(|x| row[x] = ((a[x * 2] as u16 + b[x * 2] as u16 + 1) / 2) as u8);
                into.mem.copy_in(at + w * h + y * w, &row)
            }
        }
        into.lock().come.push_back(Held { slot, host: p.host_ns, timecode: p.timecode });
        into.more.notify_all()
    });
}
unsafe extern "C" fn ended(to: *mut c_void, why: *const c_char) {
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: as above.
        let into = unsafe { &*(to as *const Into) };
        let w = text(why);
        into.lock().ended = Some(if w.is_empty() { "the input ended".into() } else { w });
        into.more.notify_all()
    });
}
impl Served {
    fn card(&self) -> Result<&Card> {
        // SAFETY: set by `load` to what the plug-in returned and was checked; it stays as long as the process.
        unsafe { self.card.as_ref() }.context("no plug-in is loaded")
    }
    fn why(&self, what: &str) -> String {
        // SAFETY: a function of the interface without arguments.
        let w = self.card().ok().and_then(|c| c.error).map(|f| text(unsafe { f() })).unwrap_or_default();
        if w.is_empty() { what.into() } else { format!("{what}: {w}") }
    }
    fn load(&mut self, path: &str) -> Result<Value> {
        let c = CString::new(path)?;
        // SAFETY: loading a library runs its code, which is what this process is for.
        let lib = unsafe { libc::dlopen(c.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if lib.is_null() {
            // SAFETY: text or none.
            bail!("{}", text(unsafe { libc::dlerror() }))
        }
        // SAFETY: a name that ends with 0.
        let f = unsafe { libc::dlsym(lib, c"pounce_card_plugin".as_ptr()) };
        ensure!(!f.is_null(), "it is no plug-in of a capture card: it has no pounce_card_plugin");
        // SAFETY: the one function of the interface.
        let f: unsafe extern "C" fn(u32) -> *const Card = unsafe { std::mem::transmute(f) };
        // SAFETY: as the header says.
        let card = unsafe { f(INTERFACE) };
        // SAFETY: null or what the header says.
        let k = unsafe { card.as_ref() }.with_context(|| format!("it does not speak interface {INTERFACE} of capture cards"))?;
        ensure!(k.interface == INTERFACE && k.size as usize >= std::mem::size_of::<Card>(), "it speaks interface {} of capture cards, not {INTERFACE}", k.interface);
        ensure!(k.inputs.is_some() && k.input.is_some() && k.open.is_some() && k.close.is_some(), "it leaves out functions of the interface");
        self.card = card;
        Ok(json!({"name": text(k.name), "inputs": self.inputs()?}))
    }
    fn inputs(&self) -> Result<Vec<Value>> {
        let k = self.card()?;
        let (Some(inputs), Some(input)) = (k.inputs, k.input) else { bail!("it leaves out functions of the interface") };
        // SAFETY: a function of the interface.
        let n = unsafe { inputs() }.min(64);
        let mut v = vec![];
        for i in 0..n {
            let mut x = Input { name: [0; 64], has_deck: 0, formats: 0, format: [Format::default(); FORMATS] };
            // SAFETY: room for what it writes.
            if unsafe { input(i, &mut x) } != 0 {
                continue;
            }
            x.name[63] = 0;
            let f: Vec<Value> = x.format[..(x.formats as usize).min(FORMATS)].iter().filter(|f| usable(f.width, f.height) && f.rate_num > 0 && f.rate_den > 0).map(|f| json!([f.width, f.height, f.rate_num, f.rate_den])).collect();
            if !f.is_empty() {
                v.push(json!({"n": i, "name": text(x.name.as_ptr()), "deck": x.has_deck != 0 && k.deck.is_some(), "formats": f}))
            }
        }
        Ok(v)
    }
    fn open(&mut self, a: &Value, fd: OwnedFd) -> Result<Value> {
        self.close();
        let n = |k: &str| a[k].as_u64().unwrap_or(0) as u32;
        let f = Format { width: n("width"), height: n("height"), rate_num: n("num"), rate_den: n("den") };
        ensure!(usable(f.width, f.height), "the input has pictures of {} x {}", f.width, f.height);
        let (slots, len) = ((n("slots") as usize).clamp(1, 16), n("bytes") as usize);
        let slot = f.width as usize * f.height as usize * 3 / 2;
        ensure!(slot * slots <= len, "shared memory that is too small");
        let into = Arc::new(Into { mem: Shared::open(fd, len)?, slot, width: f.width, height: f.height, room: Mutex::new(Room { free: (0..slots).collect(), ..Default::default() }), more: Condvar::new() });
        let sink = Box::new(Sink { to: Arc::as_ptr(&into) as *mut c_void, picture, ended });
        let open = self.card()?.open.context("it leaves out functions of the interface")?;
        // (kept before it is opened: pictures may come at once)
        self.into = Some(into);
        // SAFETY: as the header says; format and sink live longer than the call, the sink as long as what is open.
        let opened = unsafe { open(n("input"), &f, &*sink) };
        self._sink = Some(sink);
        if opened.is_null() {
            let w = self.why("the input cannot be opened");
            (self.into, self._sink) = (None, None);
            bail!("{w}")
        }
        self.opened = opened;
        Ok(json!({}))
    }
    fn close(&mut self) {
        if !self.opened.is_null() {
            if let Ok(Some(close)) = self.card().map(|c| c.close) {
                // SAFETY: what `open` returned, once; no call of the sink comes after it.
                unsafe { close(self.opened) }
            }
            self.opened = std::ptr::null_mut()
        }
        (self.into, self._sink) = (None, None)
    }
    /// The next picture; what was read before is free again.
    fn next(&self, a: &Value) -> Result<Value> {
        let into = self.into.as_ref().context("no input is open")?;
        let mut r = into.lock();
        if let Some(d) = a["done"].as_u64().filter(|d| (*d as usize) * into.slot < into.mem.len() && !r.free.contains(&(*d as usize))) {
            r.free.push(d as usize)
        }
        if r.come.is_empty() && r.ended.is_none() {
            let wait = Duration::from_millis(a["wait"].as_u64().unwrap_or(30).min(500));
            r = into.more.wait_timeout_while(r, wait, |r| r.come.is_empty() && r.ended.is_none()).map(|x| x.0).unwrap_or_else(|e| e.into_inner().0)
        }
        let lost = std::mem::take(&mut r.lost);
        Ok(match (r.come.pop_front(), &r.ended) {
            (Some(h), _) => json!({"slot": h.slot, "host": h.host, "timecode": h.timecode, "lost": lost}),
            (None, Some(w)) => json!({"ended": w}),
            _ => json!({"lost": lost}),
        })
    }
    fn deck(&self, a: &Value) -> Result<Value> {
        ensure!(!self.opened.is_null(), "no input is open");
        let f = self.card()?.deck.context("there is no deck behind this input")?;
        let mut d = Deck::default();
        // SAFETY: as the header says.
        let r = unsafe { f(self.opened, a["command"].as_u64().unwrap_or(0) as u32, a["value"].as_i64().unwrap_or(0), &mut d) };
        ensure!(r == 0, "{}", self.why("the deck does not do that"));
        Ok(json!({"does": d.does, "timecode": d.timecode}))
    }
    /// One question of Pounce.
    fn serve(&mut self, a: &Value, fds: Vec<OwnedFd>) -> Result<Value> {
        match a["op"].as_str().unwrap_or("") {
            "load" => self.load(a["path"].as_str().unwrap_or("")),
            "open" => self.open(a, fds.into_iter().next().context("no shared memory")?),
            "next" => self.next(a),
            "deck" => self.deck(a),
            "close" => {
                self.close();
                Ok(json!({}))
            }
            op => bail!("the helper has no op {op}"),
        }
    }
}
/// Serves until the other side is gone.
pub(crate) fn run() -> Result<()> {
    let mut served = Served::default();
    crate::allowed::serve(|a, fds| served.serve(a, fds))
}
impl Drop for Served {
    fn drop(&mut self) {
        self.close()
    }
}
pub(super) fn usable(w: u32, h: u32) -> bool {
    (16..=LARGEST.0).contains(&w) && (16..=LARGEST.1).contains(&h) && w % 2 == 0 && h % 2 == 0
}
