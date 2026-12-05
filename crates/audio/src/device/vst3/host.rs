//! What the host gives a VST 3 plug-in: objects with the tables of `com`, counted as the SDK counts them (a plug-in may keep what it is
//! given; the last release frees it).
use super::com::*;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{NonNull, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};

/// The beginning of every object here.
#[repr(C)]
struct Head {
    vt: *const c_void,
    refs: AtomicU32,
}
/// Which interfaces an object answers to.
pub(super) trait Ids {
    const IDS: &'static [Tuid];
}
unsafe extern "C" fn query<T: Ids>(this: *mut c_void, iid: *const Tuid, out: *mut *mut c_void) -> Res {
    // SAFETY: `this` is an object of type T (it is called through T's table); `iid` points to 16 bytes and `out` to a pointer, as the SDK says.
    unsafe {
        if out.is_null() || iid.is_null() {
            return INVALID;
        }
        if T::IDS.contains(&*iid) || *iid == FUNKNOWN {
            add_ref(this);
            *out = this;
            return OK;
        }
        *out = null_mut();
        NO_INTERFACE
    }
}
unsafe extern "C" fn add_ref(this: *mut c_void) -> u32 {
    // SAFETY: every object here begins with a `Head`.
    unsafe { (*this.cast::<Head>()).refs.fetch_add(1, AcqRel) + 1 }
}
unsafe extern "C" fn release<T>(this: *mut c_void) -> u32 {
    // SAFETY: as `add_ref`; the object was made by `Own::new` as a Box of T, and is freed once, by the last release.
    unsafe {
        let n = (*this.cast::<Head>()).refs.fetch_sub(1, AcqRel) - 1;
        if n == 0 {
            drop(Box::from_raw(this.cast::<T>()));
        }
        n
    }
}
/// Parts of another object: counted by it.
unsafe extern "C" fn keep(_: *mut c_void) -> u32 {
    1
}
/// One reference of ours to an object of the host.
pub(super) struct Own<T>(NonNull<T>);
// SAFETY: the objects are counted atomically; what they hold is behind locks or used by one thread at a time (the plug-in's rules).
unsafe impl<T> Send for Own<T> {}
impl<T> Own<T> {
    fn new(t: T) -> Own<T> {
        Own(NonNull::from(Box::leak(Box::new(t))))
    }
    pub fn ptr(&self) -> *mut c_void {
        self.0.as_ptr().cast()
    }
    pub fn get(&self) -> &T {
        // SAFETY: alive while we hold a reference.
        unsafe { self.0.as_ref() }
    }
    pub fn get_mut(&mut self) -> &mut T {
        // SAFETY: as `get`; the plug-in does not use the object while the host changes it (between calls).
        unsafe { self.0.as_mut() }
    }
}
impl<T> Drop for Own<T> {
    fn drop(&mut self) {
        // SAFETY: the object begins with a Head whose table has the release of T.
        unsafe {
            let u = &*(*self.0.as_ptr().cast::<Head>()).vt.cast::<Unknown>();
            (u.release)(self.ptr());
        }
    }
}

// ------------------------------------------------------------------ streams
#[repr(C)]
pub(super) struct Stream {
    vt: *const StreamVt,
    refs: AtomicU32,
    pub data: Vec<u8>,
    at: usize,
}
impl Ids for Stream {
    const IDS: &'static [Tuid] = &[BSTREAM];
}
static STREAM: StreamVt = StreamVt {
    u: Unknown { query: query::<Stream>, add_ref, release: release::<Stream> },
    read: s_read,
    write: s_write,
    seek: s_seek,
    tell: s_tell,
};
unsafe extern "C" fn s_read(this: *mut c_void, buf: *mut c_void, n: i32, done: *mut i32) -> Res {
    // SAFETY: a Stream; `buf` has room for `n` bytes (the caller's promise).
    unsafe {
        let s = &mut *this.cast::<Stream>();
        let n = (n.max(0) as usize).min(s.data.len().saturating_sub(s.at));
        if n > 0 && !buf.is_null() {
            std::ptr::copy_nonoverlapping(s.data.as_ptr().add(s.at), buf.cast::<u8>(), n);
        }
        s.at += n;
        if !done.is_null() {
            *done = n as i32;
        }
        OK
    }
}
unsafe extern "C" fn s_write(this: *mut c_void, buf: *mut c_void, n: i32, done: *mut i32) -> Res {
    // SAFETY: a Stream; `buf` holds `n` bytes.
    unsafe {
        let s = &mut *this.cast::<Stream>();
        let n = n.max(0) as usize;
        if n > 0 && buf.is_null() {
            return INVALID;
        }
        if s.data.len() < s.at + n {
            s.data.resize(s.at + n, 0);
        }
        if n > 0 {
            std::ptr::copy_nonoverlapping(buf.cast::<u8>(), s.data.as_mut_ptr().add(s.at), n);
        }
        s.at += n;
        if !done.is_null() {
            *done = n as i32;
        }
        OK
    }
}
unsafe extern "C" fn s_seek(this: *mut c_void, pos: i64, mode: i32, out: *mut i64) -> Res {
    // SAFETY: a Stream.
    unsafe {
        let s = &mut *this.cast::<Stream>();
        let base = match mode {
            0 => 0,
            1 => s.at as i64,
            2 => s.data.len() as i64,
            _ => return INVALID,
        };
        let to = base + pos;
        if to < 0 {
            return INVALID;
        }
        s.at = to as usize;
        if !out.is_null() {
            *out = to;
        }
        OK
    }
}
unsafe extern "C" fn s_tell(this: *mut c_void, out: *mut i64) -> Res {
    // SAFETY: a Stream.
    unsafe {
        if out.is_null() {
            return INVALID;
        }
        *out = (*this.cast::<Stream>()).at as i64;
        OK
    }
}
pub(super) fn stream(data: &[u8]) -> Own<Stream> {
    Own::new(Stream { vt: &STREAM, refs: AtomicU32::new(1), data: data.to_vec(), at: 0 })
}

// ------------------------------------------------------------------ what the controller tells the host
/// What happens in the controller (its window, mostly).
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Edit {
    Begin(u32),
    /// A normalized value.
    Perform(u32, f64),
    End(u32),
}
#[repr(C)]
pub(super) struct Handler {
    vt: *const HandlerVt,
    refs: AtomicU32,
    pub latency: AtomicBool,
    pub values: AtomicBool,
    pub sink: Mutex<Option<Box<dyn FnMut(Edit) + Send>>>,
    /// Values set in the controller (its window) that the processor is to have: the host carries them.
    pub edits: Mutex<Vec<(u32, f64)>>,
}
impl Ids for Handler {
    const IDS: &'static [Tuid] = &[COMPONENT_HANDLER];
}
static HANDLER: HandlerVt = HandlerVt {
    u: Unknown { query: query::<Handler>, add_ref, release: release::<Handler> },
    begin: h_begin,
    perform: h_perform,
    end: h_end,
    restart: h_restart,
};
fn tell(this: *mut c_void, e: Edit) -> Res {
    // SAFETY: a Handler.
    let h = unsafe { &*this.cast::<Handler>() };
    if let Some(f) = h.sink.lock().as_mut() {
        f(e)
    }
    OK
}
unsafe extern "C" fn h_begin(this: *mut c_void, id: u32) -> Res {
    tell(this, Edit::Begin(id))
}
unsafe extern "C" fn h_perform(this: *mut c_void, id: u32, v: f64) -> Res {
    if !v.is_finite() {
        return INVALID;
    }
    let v = v.clamp(0.0, 1.0);
    // SAFETY: a Handler.
    let h = unsafe { &*this.cast::<Handler>() };
    let mut e = h.edits.lock();
    e.retain(|x| x.0 != id);
    if e.len() < 4096 {
        e.push((id, v));
    }
    drop(e);
    tell(this, Edit::Perform(id, v))
}
unsafe extern "C" fn h_end(this: *mut c_void, id: u32) -> Res {
    tell(this, Edit::End(id))
}
unsafe extern "C" fn h_restart(this: *mut c_void, flags: i32) -> Res {
    // SAFETY: a Handler.
    let h = unsafe { &*this.cast::<Handler>() };
    if flags & LATENCY_CHANGED != 0 {
        h.latency.store(true, Release);
    }
    if flags & VALUES_CHANGED != 0 {
        h.values.store(true, Release);
    }
    OK
}
pub(super) fn handler() -> Own<Handler> {
    Own::new(Handler {
        vt: &HANDLER,
        refs: AtomicU32::new(1),
        latency: AtomicBool::new(false),
        values: AtomicBool::new(false),
        sink: Mutex::new(None),
        edits: Mutex::new(Vec::with_capacity(64)),
    })
}

// ------------------------------------------------------------------ the host, messages
#[repr(C)]
pub(super) struct Host {
    vt: *const HostVt,
    refs: AtomicU32,
}
impl Ids for Host {
    const IDS: &'static [Tuid] = &[HOST_APPLICATION];
}
static HOST: HostVt =
    HostVt { u: Unknown { query: query::<Host>, add_ref, release: release::<Host> }, name: host_name, create: host_create };
unsafe extern "C" fn host_name(_: *mut c_void, out: *mut [u16; 128]) -> Res {
    // SAFETY: room for 128 characters.
    unsafe {
        let Some(o) = out.as_mut() else { return INVALID };
        o.fill(0);
        for (d, c) in o.iter_mut().zip("Pounce".encode_utf16()) {
            *d = c
        }
        OK
    }
}
unsafe extern "C" fn host_create(_: *mut c_void, cid: *const Tuid, iid: *const Tuid, out: *mut *mut c_void) -> Res {
    // SAFETY: ids of 16 bytes, `out` a pointer to a pointer.
    unsafe {
        if cid.is_null() || iid.is_null() || out.is_null() {
            return INVALID;
        }
        *out = null_mut();
        // (the reference that is made goes to the caller)
        *out = if *cid == MESSAGE && *iid == MESSAGE {
            let m = Own::new(Message { vt: &MESSAGE_VT, refs: AtomicU32::new(1), id: vec![0], attrs: attributes() });
            let p = m.ptr();
            std::mem::forget(m);
            p
        } else if *cid == ATTRIBUTE_LIST && *iid == ATTRIBUTE_LIST {
            let a = attributes();
            let p = a.ptr();
            std::mem::forget(a);
            p
        } else {
            return FALSE;
        };
        OK
    }
}
pub(super) fn host() -> Own<Host> {
    Own::new(Host { vt: &HOST, refs: AtomicU32::new(1) })
}
#[repr(C)]
struct Message {
    vt: *const MessageVt,
    refs: AtomicU32,
    id: Vec<u8>,
    attrs: Own<Attributes>,
}
impl Ids for Message {
    const IDS: &'static [Tuid] = &[MESSAGE];
}
static MESSAGE_VT: MessageVt = MessageVt {
    u: Unknown { query: query::<Message>, add_ref, release: release::<Message> },
    id: m_id,
    set_id: m_set_id,
    attributes: m_attrs,
};
unsafe extern "C" fn m_id(this: *mut c_void) -> *const u8 {
    // SAFETY: a Message; its id ends with 0.
    unsafe { (*this.cast::<Message>()).id.as_ptr() }
}
unsafe extern "C" fn m_set_id(this: *mut c_void, id: *const u8) {
    // SAFETY: a Message; `id` a C string or null.
    unsafe {
        let m = &mut *this.cast::<Message>();
        m.id = if id.is_null() { vec![0] } else { std::ffi::CStr::from_ptr(id.cast()).to_bytes_with_nul().to_vec() };
    }
}
unsafe extern "C" fn m_attrs(this: *mut c_void) -> *mut c_void {
    // SAFETY: a Message (the list is not counted for the caller, as in the SDK's own host).
    unsafe { (*this.cast::<Message>()).attrs.ptr() }
}
enum Attr {
    Int(i64),
    Float(f64),
    Text(Vec<u16>),
    Bytes(Vec<u8>),
}
#[repr(C)]
struct Attributes {
    vt: *const AttributesVt,
    refs: AtomicU32,
    map: HashMap<Vec<u8>, Attr>,
}
impl Ids for Attributes {
    const IDS: &'static [Tuid] = &[ATTRIBUTE_LIST];
}
static ATTRS: AttributesVt = AttributesVt {
    u: Unknown { query: query::<Attributes>, add_ref, release: release::<Attributes> },
    set_int: a_set_int,
    get_int: a_get_int,
    set_float: a_set_float,
    get_float: a_get_float,
    set_string: a_set_string,
    get_string: a_get_string,
    set_binary: a_set_binary,
    get_binary: a_get_binary,
};
fn attributes() -> Own<Attributes> {
    Own::new(Attributes { vt: &ATTRS, refs: AtomicU32::new(1), map: HashMap::new() })
}
/// The list and the key of a call.
unsafe fn list<'a>(this: *mut c_void, key: *const u8) -> Option<(&'a mut HashMap<Vec<u8>, Attr>, Vec<u8>)> {
    // SAFETY: an Attributes; `key` a C string.
    unsafe {
        if key.is_null() {
            return None;
        }
        Some((&mut (*this.cast::<Attributes>()).map, std::ffi::CStr::from_ptr(key.cast()).to_bytes().to_vec()))
    }
}
unsafe extern "C" fn a_set_int(this: *mut c_void, key: *const u8, v: i64) -> Res {
    // SAFETY: see `list`.
    let Some((m, k)) = (unsafe { list(this, key) }) else { return INVALID };
    m.insert(k, Attr::Int(v));
    OK
}
unsafe extern "C" fn a_get_int(this: *mut c_void, key: *const u8, out: *mut i64) -> Res {
    // SAFETY: see `list`; `out` points to an integer.
    unsafe {
        let Some((m, k)) = list(this, key) else { return INVALID };
        match (m.get(&k), out.as_mut()) {
            (Some(Attr::Int(v)), Some(o)) => {
                *o = *v;
                OK
            }
            _ => FALSE,
        }
    }
}
unsafe extern "C" fn a_set_float(this: *mut c_void, key: *const u8, v: f64) -> Res {
    // SAFETY: see `list`.
    let Some((m, k)) = (unsafe { list(this, key) }) else { return INVALID };
    m.insert(k, Attr::Float(v));
    OK
}
unsafe extern "C" fn a_get_float(this: *mut c_void, key: *const u8, out: *mut f64) -> Res {
    // SAFETY: see `list`; `out` points to a number.
    unsafe {
        let Some((m, k)) = list(this, key) else { return INVALID };
        match (m.get(&k), out.as_mut()) {
            (Some(Attr::Float(v)), Some(o)) => {
                *o = *v;
                OK
            }
            _ => FALSE,
        }
    }
}
unsafe extern "C" fn a_set_string(this: *mut c_void, key: *const u8, s: *const u16) -> Res {
    // SAFETY: see `list`; `s` ends with 0.
    unsafe {
        let Some((m, k)) = list(this, key) else { return INVALID };
        if s.is_null() {
            return INVALID;
        }
        let mut v = vec![];
        let mut i = 0;
        while *s.add(i) != 0 && i < 1 << 20 {
            v.push(*s.add(i));
            i += 1;
        }
        m.insert(k, Attr::Text(v));
        OK
    }
}
unsafe extern "C" fn a_get_string(this: *mut c_void, key: *const u8, out: *mut u16, bytes: u32) -> Res {
    // SAFETY: see `list`; `out` has room for `bytes` bytes.
    unsafe {
        let Some((m, k)) = list(this, key) else { return INVALID };
        let (Some(Attr::Text(v)), false) = (m.get(&k), out.is_null()) else { return FALSE };
        let room = bytes as usize / 2;
        if room == 0 {
            return FALSE;
        }
        let n = v.len().min(room - 1);
        std::ptr::copy_nonoverlapping(v.as_ptr(), out, n);
        *out.add(n) = 0;
        OK
    }
}
unsafe extern "C" fn a_set_binary(this: *mut c_void, key: *const u8, data: *const c_void, n: u32) -> Res {
    // SAFETY: see `list`; `data` holds `n` bytes.
    unsafe {
        let Some((m, k)) = list(this, key) else { return INVALID };
        let v = if n == 0 || data.is_null() { vec![] } else { std::slice::from_raw_parts(data.cast::<u8>(), n as usize).to_vec() };
        m.insert(k, Attr::Bytes(v));
        OK
    }
}
unsafe extern "C" fn a_get_binary(this: *mut c_void, key: *const u8, data: *mut *const c_void, n: *mut u32) -> Res {
    // SAFETY: see `list`; the bytes stay while the list does.
    unsafe {
        let Some((m, k)) = list(this, key) else { return INVALID };
        match (m.get(&k), data.is_null() || n.is_null()) {
            (Some(Attr::Bytes(v)), false) => {
                *data = v.as_ptr().cast();
                *n = v.len() as u32;
                OK
            }
            _ => FALSE,
        }
    }
}

// ------------------------------------------------------------------ parameter changes, events
#[repr(C)]
pub(super) struct Queue {
    vt: *const QueueVt,
    refs: AtomicU32,
    pub id: u32,
    pub points: Vec<(i32, f64)>,
}
impl Ids for Queue {
    const IDS: &'static [Tuid] = &[PARAM_VALUE_QUEUE];
}
static QUEUE: QueueVt =
    QueueVt { u: Unknown { query: query::<Queue>, add_ref: keep, release: keep }, id: q_id, count: q_count, point: q_point, add: q_add };
/// Points one queue holds at most.
const POINTS: usize = 64;
unsafe extern "C" fn q_id(this: *mut c_void) -> u32 {
    // SAFETY: a Queue.
    unsafe { (*this.cast::<Queue>()).id }
}
unsafe extern "C" fn q_count(this: *mut c_void) -> i32 {
    // SAFETY: a Queue.
    unsafe { (*this.cast::<Queue>()).points.len() as i32 }
}
unsafe extern "C" fn q_point(this: *mut c_void, i: i32, offset: *mut i32, v: *mut f64) -> Res {
    // SAFETY: a Queue; the outputs point to numbers.
    unsafe {
        let q = &*this.cast::<Queue>();
        match (q.points.get(i.max(0) as usize).filter(|_| i >= 0), offset.as_mut(), v.as_mut()) {
            (Some(p), Some(o), Some(x)) => {
                (*o, *x) = *p;
                OK
            }
            _ => INVALID,
        }
    }
}
unsafe extern "C" fn q_add(this: *mut c_void, offset: i32, v: f64, index: *mut i32) -> Res {
    // SAFETY: a Queue.
    unsafe {
        let q = &mut *this.cast::<Queue>();
        if q.points.len() >= POINTS || !v.is_finite() {
            return FALSE;
        }
        q.points.push((offset, v.clamp(0.0, 1.0)));
        if let Some(i) = index.as_mut() {
            *i = q.points.len() as i32 - 1
        }
        OK
    }
}
#[repr(C)]
pub(super) struct Changes {
    vt: *const ChangesVt,
    refs: AtomicU32,
    queues: Vec<Queue>,
    used: usize,
}
impl Ids for Changes {
    const IDS: &'static [Tuid] = &[PARAMETER_CHANGES];
}
static CHANGES: ChangesVt =
    ChangesVt { u: Unknown { query: query::<Changes>, add_ref, release: release::<Changes> }, count: c_count, data: c_data, add: c_add };
unsafe extern "C" fn c_count(this: *mut c_void) -> i32 {
    // SAFETY: a Changes.
    unsafe { (*this.cast::<Changes>()).used as i32 }
}
unsafe extern "C" fn c_data(this: *mut c_void, i: i32) -> *mut c_void {
    // SAFETY: a Changes; its queues do not move while the plug-in processes (they are made once).
    unsafe {
        let c = &mut *this.cast::<Changes>();
        if i < 0 || i as usize >= c.used {
            return null_mut();
        }
        (&raw mut c.queues[i as usize]).cast()
    }
}
unsafe extern "C" fn c_add(this: *mut c_void, id: *const u32, index: *mut i32) -> *mut c_void {
    // SAFETY: a Changes; `id` points to a parameter id.
    unsafe {
        let c = &mut *this.cast::<Changes>();
        let Some(id) = id.as_ref() else { return null_mut() };
        let at = match c.queues[..c.used].iter().position(|q| q.id == *id) {
            Some(i) => i,
            None if c.used < c.queues.len() => {
                let q = &mut c.queues[c.used];
                q.id = *id;
                q.points.clear();
                c.used += 1;
                c.used - 1
            }
            None => return null_mut(),
        };
        if let Some(i) = index.as_mut() {
            *i = at as i32
        }
        (&raw mut c.queues[at]).cast()
    }
}
impl Changes {
    pub fn clear(&mut self) {
        self.used = 0
    }
    /// A change of a parameter at a frame (normalized); false when there is no room.
    pub fn push(&mut self, id: u32, offset: i32, v: f64) -> bool {
        let at = match self.queues[..self.used].iter().position(|q| q.id == id) {
            Some(i) => i,
            None if self.used < self.queues.len() => {
                self.queues[self.used].id = id;
                self.queues[self.used].points.clear();
                self.used += 1;
                self.used - 1
            }
            None => return false,
        };
        let q = &mut self.queues[at];
        if let Some(p) = q.points.last_mut().filter(|p| p.0 == offset) {
            p.1 = v
        } else if q.points.len() < POINTS {
            q.points.push((offset, v))
        } else {
            return false;
        }
        true
    }
    /// The last value of every parameter that changed.
    pub fn last(&self) -> impl Iterator<Item = (u32, f64)> + '_ {
        self.queues[..self.used].iter().filter_map(|q| q.points.last().map(|p| (q.id, p.1)))
    }
}
pub(super) fn changes(params: usize) -> Own<Changes> {
    let n = params.clamp(16, 4096);
    let queues = (0..n).map(|_| Queue { vt: &QUEUE, refs: AtomicU32::new(1), id: 0, points: Vec::with_capacity(POINTS) }).collect();
    Own::new(Changes { vt: &CHANGES, refs: AtomicU32::new(1), queues, used: 0 })
}
#[repr(C)]
pub(super) struct Events {
    vt: *const EventsVt,
    refs: AtomicU32,
    pub list: Vec<Event>,
}
impl Ids for Events {
    const IDS: &'static [Tuid] = &[EVENT_LIST];
}
static EVENTS_VT: EventsVt =
    EventsVt { u: Unknown { query: query::<Events>, add_ref, release: release::<Events> }, count: e_count, get: e_get, add: e_add };
/// Events one block holds at most.
pub(super) const MOST_EVENTS: usize = 1024;
unsafe extern "C" fn e_count(this: *mut c_void) -> i32 {
    // SAFETY: an Events.
    unsafe { (*this.cast::<Events>()).list.len() as i32 }
}
unsafe extern "C" fn e_get(this: *mut c_void, i: i32, out: *mut Event) -> Res {
    // SAFETY: an Events; `out` points to an Event.
    unsafe {
        let l = &(*this.cast::<Events>()).list;
        match (l.get(i.max(0) as usize).filter(|_| i >= 0), out.as_mut()) {
            (Some(e), Some(o)) => {
                *o = *e;
                OK
            }
            _ => INVALID,
        }
    }
}
unsafe extern "C" fn e_add(this: *mut c_void, e: *mut Event) -> Res {
    // SAFETY: an Events; `e` points to an Event.
    unsafe {
        let l = &mut (*this.cast::<Events>()).list;
        match e.as_ref() {
            Some(e) if l.len() < MOST_EVENTS => {
                l.push(*e);
                OK
            }
            _ => FALSE,
        }
    }
}
pub(super) fn events() -> Own<Events> {
    Own::new(Events { vt: &EVENTS_VT, refs: AtomicU32::new(1), list: Vec::with_capacity(MOST_EVENTS) })
}
/// A note on (velocity 0 to 1) or off, at a frame of the block; channel and pitch as MIDI counts them.
pub(super) fn note(offset: i32, channel: u8, pitch: u8, velocity: f32) -> Event {
    let mut w = [0u32; 6];
    w[0] = (channel as u32 & 0xF) | ((pitch as u32 & 0x7F) << 16);
    let kind = if velocity > 0.0 {
        // channel, pitch, tuning, velocity, length, note id
        (w[1], w[2], w[3], w[4]) = (0f32.to_bits(), velocity.to_bits(), 0, u32::MAX);
        NOTE_ON
    } else {
        // channel, pitch, velocity, note id, tuning
        (w[1], w[2], w[3]) = (0f32.to_bits(), u32::MAX, 0f32.to_bits());
        NOTE_OFF
    };
    let body = [0, 1, 2].map(|i| w[2 * i] as u64 | (w[2 * i + 1] as u64) << 32);
    Event { bus: 0, offset, ppq: 0.0, flags: 1, kind, body }
}

// ------------------------------------------------------------------ the frame of a view
#[repr(C)]
pub(super) struct Frame {
    vt: *const FrameVt,
    refs: AtomicU32,
    /// Makes the window as large as the view asks; false: it cannot.
    pub resize: Mutex<Option<Box<dyn FnMut(ViewRect) -> bool>>>,
}
impl Ids for Frame {
    const IDS: &'static [Tuid] = &[PLUG_FRAME];
}
static FRAME: FrameVt = FrameVt { u: Unknown { query: query::<Frame>, add_ref, release: release::<Frame> }, resize: f_resize };
unsafe extern "C" fn f_resize(this: *mut c_void, view: *mut c_void, r: *mut ViewRect) -> Res {
    // SAFETY: a Frame; `r` a rectangle, `view` the view that asks (alive during the call).
    unsafe {
        let Some(rect) = r.as_mut() else { return INVALID };
        let ok = (*this.cast::<Frame>()).resize.lock().as_mut().is_some_and(|f| f(*rect));
        if !ok {
            return FALSE;
        }
        if let Some(v) = view.cast::<*const PlugView>().as_ref() {
            ((**v).on_size)(view, rect);
        }
        OK
    }
}
pub(super) fn frame() -> Own<Frame> {
    Own::new(Frame { vt: &FRAME, refs: AtomicU32::new(1), resize: Mutex::new(None) })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streams_read_write_seek() {
        let s = stream(b"abcdef");
        let p = s.ptr();
        let mut b = [0u8; 4];
        let mut n = 0;
        // SAFETY: the table of a live stream, buffers of their sizes.
        unsafe {
            let vt = &*(*p.cast::<Head>()).vt.cast::<StreamVt>();
            assert_eq!((vt.read)(p, b.as_mut_ptr().cast(), 4, &mut n), OK);
            assert_eq!((&b, n), (b"abcd", 4));
            assert_eq!((vt.read)(p, b.as_mut_ptr().cast(), 4, &mut n), OK);
            assert_eq!(n, 2);
            let mut at = 0;
            assert_eq!((vt.seek)(p, -3, 2, &mut at), OK);
            assert_eq!(at, 3);
            assert_eq!((vt.write)(p, b"XYZW".as_ptr() as *mut c_void, 4, &mut n), OK);
            assert_eq!((vt.seek)(p, -1, 0, &mut at), INVALID);
            let mut q: *mut c_void = null_mut();
            assert_eq!((vt.u.query)(p, &BSTREAM, &mut q), OK);
            assert_eq!((vt.u.query)(p, &MESSAGE, &mut q), NO_INTERFACE);
            assert_eq!((vt.u.release)(p), 1);
        }
        assert_eq!(s.get().data, b"abcXYZW");
    }
    #[test]
    fn changes_keep_their_places() {
        let mut c = changes(16);
        assert!(
            c.get_mut().push(7, 0, 0.5) && c.get_mut().push(7, 0, 0.25) && c.get_mut().push(9, 3, 1.0) && c.get_mut().push(7, 10, 0.75)
        );
        assert_eq!(c.get().last().collect::<Vec<_>>(), [(7, 0.75), (9, 1.0)]);
        assert_eq!(c.get().queues[0].points, [(0, 0.25), (10, 0.75)]);
        for i in 0..15 {
            c.get_mut().push(100 + i, 0, 0.0);
        }
        assert!(!c.get_mut().push(1000, 0, 0.0), "no room is said");
        c.get_mut().clear();
        assert_eq!(c.get().last().count(), 0);
    }
}
