//! SRT as the side that is called and sends (draft-sharabayko-srt-01, "The SRT Protocol"): a program of somebody else calls, with the passphrase, and gets the stream.
//! No sockets here: packets come in and go out as bytes, with the time, so that everything that strangers can send is tried in tests.
use parking_lot::Mutex;
use pn_base::sys::{self, cipher};
use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

/// Bytes of a packet of the stream: seven of a transport stream.
pub const PAYLOAD: usize = 7 * 188;
/// Programs that get it at once.
pub const MOST: usize = 4;
/// Packets that are kept for those that ask for one again: about ten seconds of 8 Mbit/s.
const KEPT: usize = 8192;
/// Nothing was heard of it.
const GONE: Duration = Duration::from_secs(5);
/// Calls with a passphrase that are looked at, a second (each costs 2048 rounds of a hash).
const LOOKS: u32 = 20;
/// Programs end and call again before a key has been used for too many packets (6.1.6 asks for another one after 2²⁵; a counter does not come twice before 2³¹).
const WORN: u32 = 1 << 30;

type Out = Vec<(SocketAddr, Vec<u8>)>;
#[derive(Copy, Clone)]
enum Control {
    Handshake = 0,
    KeepAlive = 1,
    Shutdown = 5,
    AckAck = 6,
}
/// Table 7.
const ROGUE: u32 = 1004;
const BACKLOG: u32 = 1005;
const VERSION: u32 = 1008;
const BAD_SECRET: u32 = 1010;
const UNSECURE: u32 = 1011;
const INDUCTION: u32 = 1;
const CONCLUSION: u32 = u32::MAX;

fn be(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|x| u32::from_be_bytes([x[0], x[1], x[2], x[3]]))
}
struct Sent {
    seq: u32,
    at: Instant,
    packet: Vec<u8>,
}
struct Conn {
    to: SocketAddr,
    /// Its number of itself.
    peer: u32,
    key: Vec<u8>,
    salt: [u8; 16],
    /// Which of two keys it is (1 even, 2 odd).
    which: u8,
    began: Instant,
    heard: Instant,
    told: Instant,
    isn: u32,
    /// Of the next packet.
    seq: u32,
    message: u32,
    count: u32,
    /// Time for which it waits for what is lost.
    latency: Duration,
    kept: VecDeque<Sent>,
    again: u64,
    /// What it was answered, should it not have heard.
    key_message: Vec<u8>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Caller {
    pub from: SocketAddr,
    pub seconds: u64,
    /// Packets that were sent once more.
    pub again: u64,
}
pub struct Listener {
    pass: String,
    secret: [u8; 32],
    start: Instant,
    latency: u16,
    next: u32,
    all: HashMap<u32, Conn>,
    wrong: HashMap<IpAddr, (u32, Instant)>,
    looked: (Instant, u32),
}
/// (Sequence numbers have 31 bits and begin again.)
fn after(a: u32, b: u32) -> i32 {
    ((a.wrapping_sub(b) << 1) as i32) >> 1
}
impl Listener {
    /// `latency`: milliseconds in which what was lost comes again.
    pub fn new(pass: &str, latency: u16, now: Instant) -> Listener {
        let r = sys::unguessable::<4>();
        Listener { pass: pass.into(), secret: sys::unguessable(), start: now, latency, next: u32::from_be_bytes(r) >> 2 | 1, all: HashMap::new(), wrong: HashMap::new(), looked: (now, 0) }
    }
    pub fn callers(&self, now: Instant) -> Vec<Caller> {
        self.all.values().map(|c| Caller { from: c.to, seconds: (now - c.began).as_secs(), again: c.again }).collect()
    }
    pub fn count(&self) -> usize {
        self.all.len()
    }
    /// Of an address and port, for a minute (4.3.1.1).
    fn cookie(&self, from: SocketAddr, now: Instant, before: u64) -> u32 {
        let minute = ((now - self.start).as_secs() / 60 + 1).saturating_sub(before);
        let m = sys::hmac(&self.secret, &[format!("{from} {minute}").as_bytes()]);
        u32::from_be_bytes([m[0], m[1], m[2], m[3]])
    }
    /// Something came.
    pub fn came(&mut self, from: SocketAddr, b: &[u8], now: Instant, out: &mut Out) {
        let (Some(first), Some(info), Some(to)) = (be(b, 0), be(b, 4), be(b, 12)) else { return };
        if first >> 31 == 0 {
            // pictures of others: nothing comes in
            return;
        }
        let kind = first >> 16 & 0x7fff;
        if kind == Control::Handshake as u32 {
            return self.handshake(from, b, now, out);
        }
        let Some(c) = self.all.get_mut(&to).filter(|c| c.to == from) else { return };
        c.heard = now;
        match kind {
            2 => {
                let Some(seq) = be(b, 16).map(|s| s & 0x7fff_ffff) else { return };
                if after(seq, c.seq) <= 0 {
                    while c.kept.front().is_some_and(|k| after(k.seq, seq) < 0) {
                        c.kept.pop_front();
                    }
                }
                if info > 0 {
                    out.push((from, control(Control::AckAck, info, c, now, &[])))
                }
            }
            3 => c.lost(&b[16..], now, out),
            5 => drop(self.all.remove(&to)),
            _ => {}
        }
    }
    fn handshake(&mut self, from: SocketAddr, b: &[u8], now: Instant, out: &mut Out) {
        // (Figure 5: 48 bytes behind the header)
        let f: Vec<u32> = (0..12).map_while(|i| be(b, 16 + 4 * i)).collect();
        if f.len() < 12 {
            return;
        }
        let (version, extension, isn, kind, peer, cookie) = (f[0], f[1] as u16, f[2] & 0x7fff_ffff, f[5], f[6], f[7]);
        let reply = |version: u32, field: u32, kind: u32, id: u32, cookie: u32, isn: u32, time: u32, more: &[u8]| {
            let mut o = vec![0x80, 0, 0, 0, 0, 0, 0, 0];
            o.extend(time.to_be_bytes());
            o.extend(peer.to_be_bytes());
            for v in [version, field, isn, 1500, KEPT as u32, kind, id, cookie] {
                o.extend(v.to_be_bytes())
            }
            match from.ip() {
                IpAddr::V4(a) => o.extend([&a.octets()[..], &[0; 12]].concat()),
                IpAddr::V6(a) => o.extend(a.octets()),
            }
            o.extend(more);
            o
        };
        if kind == INDUCTION && version == 4 {
            // (AES-128, and the word of SRT)
            let c = self.cookie(from, now, 0);
            return out.push((from, reply(5, 2 << 16 | 0x4a17, INDUCTION, self.next, c, isn, 0, &[])));
        }
        // (nothing is kept, and nothing looked at, for who cannot hear at the address that it says)
        if kind != CONCLUSION || cookie != self.cookie(from, now, 0) && cookie != self.cookie(from, now, 1) {
            return;
        }
        let no = |why: u32| (from, reply(5, 0, why, 0, 0, isn, 0, &[]));
        if let Some((id, c)) = self.all.iter().find(|(_, c)| c.to == from && c.peer == peer) {
            // it did not hear the answer
            let more = extensions(c, self.latency);
            return out.push((from, reply(5, 3, CONCLUSION, *id, 0, c.isn, (now - c.began).as_micros() as u32, &more)));
        }
        if version != 5 || extension & 1 == 0 {
            return out.push(no(VERSION));
        }
        if self.all.len() >= MOST {
            return out.push(no(BACKLOG));
        }
        if self.wrong.get(&from.ip()).is_some_and(|w| w.1 > now) {
            return;
        }
        // extensions: kind, length in words, what it is
        let (mut hs, mut km) = (None, None);
        let mut x = &b[16 + 48..];
        while let Some(h) = be(x, 0) {
            let Some(body) = x.get(4..4 + 4 * (h & 0xffff) as usize) else { return out.push(no(ROGUE)) };
            match h >> 16 {
                1 => hs = be(body, 8),
                3 => km = Some(body),
                _ => {}
            }
            x = &x[4 + body.len()..]
        }
        let (Some(hs), Some(km)) = (hs, km) else { return out.push(no(if km.is_none() { UNSECURE } else { ROGUE })) };
        if now.saturating_duration_since(self.looked.0) > Duration::from_secs(1) {
            self.looked = (now, 0)
        }
        self.looked.1 += 1;
        if self.looked.1 > LOOKS {
            return;
        }
        let Some((key, salt, which)) = unwrapped(&self.pass, km) else {
            if self.wrong.len() > 1024 {
                self.wrong.retain(|_, w| w.1 > now)
            }
            if self.wrong.len() <= 4096 {
                let w = self.wrong.entry(from.ip()).or_insert((0, now));
                w.0 += 1;
                w.1 = now + crate::gate::pause(w.0)
            }
            return out.push(no(BAD_SECRET));
        };
        self.wrong.remove(&from.ip());
        let id = self.next;
        self.next = (self.next + 1) & 0x3fff_ffff | 1 << 8;
        // "the greater of those reported by each party" (4.3.1.2)
        let latency = (hs >> 16).max(hs & 0xffff).max(self.latency as u32).min(8000);
        let c = Conn { to: from, peer, key, salt, which, began: now, heard: now, told: now, isn, seq: isn, message: 1, count: 0, latency: Duration::from_millis(latency as u64), kept: VecDeque::new(), again: 0, key_message: km.to_vec() };
        let more = extensions(&c, latency as u16);
        out.push((from, reply(5, 3, CONCLUSION, id, 0, isn, 0, &more)));
        self.all.insert(id, c);
    }
    /// A part of the stream for everybody who has called.
    pub fn send(&mut self, data: &[u8], now: Instant, out: &mut Out) {
        for c in self.all.values_mut() {
            c.send(data, now, out)
        }
    }
    /// Now and then: that somebody is there, and who is not any more.
    pub fn tick(&mut self, now: Instant, out: &mut Out) {
        self.all.retain(|_, c| {
            if now.saturating_duration_since(c.heard) > GONE || c.count >= WORN {
                out.push((c.to, control(Control::Shutdown, 0, c, now, &[0; 4])));
                return false;
            }
            if now.saturating_duration_since(c.told) > Duration::from_secs(1) {
                c.told = now;
                out.push((c.to, control(Control::KeepAlive, 0, c, now, &[0; 4])))
            }
            true
        })
    }
    /// Another passphrase: whoever called with the one before is ended, and calls again with this one alone.
    pub fn renew(&mut self, pass: &str, now: Instant, out: &mut Out) {
        self.pass = pass.into();
        self.wrong.clear();
        self.end(now, out)
    }
    /// It ends: everybody is told.
    pub fn end(&mut self, now: Instant, out: &mut Out) {
        for c in self.all.drain().map(|x| x.1) {
            out.push((c.to, control(Control::Shutdown, 0, &c, now, &[0; 4])))
        }
    }
}
fn control(k: Control, info: u32, c: &Conn, now: Instant, body: &[u8]) -> Vec<u8> {
    let mut o = (0x8000_0000 | (k as u32) << 16).to_be_bytes().to_vec();
    for v in [info, now.saturating_duration_since(c.began).as_micros() as u32, c.peer] {
        o.extend(v.to_be_bytes())
    }
    o.extend(body);
    o
}
/// 3.2.1.1: version 1.5, delivery by time on both sides, encrypted, late packets are dropped, reports of what is lost come again and again; and the message with the
/// keys, which says that it was understood.
fn extensions(c: &Conn, latency: u16) -> Vec<u8> {
    let mut o = vec![];
    for v in [2 << 16 | 3, 0x0001_0500, 0x3f, (latency as u32) << 16 | latency as u32, 4 << 16 | (c.key_message.len() / 4) as u32] {
        o.extend(v.to_be_bytes())
    }
    o.extend(&c.key_message);
    o
}
/// The key of the stream out of a message with keys (3.2.2, 6.3.1). None: it was made with another passphrase, or is none.
fn unwrapped(pass: &str, km: &[u8]) -> Option<(Vec<u8>, [u8; 16], u8)> {
    let (which, words) = (km.get(3)? & 3, be(km, 12)?);
    let (salt, len) = (4 * (words >> 8 & 255) as usize, 4 * (words & 255) as usize);
    // (AES-CTR, a salt of 128 bits, one key)
    if km[0] != 0x12 || km[1..3] != [0x20, 0x29] || km[8] != 2 || salt != 16 || !matches!(len, 16 | 24 | 32) || !matches!(which, 1 | 2) || km.len() != 32 + len + 8 {
        return None;
    }
    let salt: [u8; 16] = km[16..32].try_into().ok()?;
    let kek = cipher::key_of(pass.as_bytes(), &salt[8..], 2048, len)?;
    Some((cipher::unwrap(&kek, &km[32..])?, salt, which))
}
/// 6.1.2: the number of the packet over the salt, and a counter of sixteen bits.
fn counter(salt: &[u8; 16], seq: u32) -> [u8; 16] {
    let mut iv = [0; 16];
    iv[..14].copy_from_slice(&salt[..14]);
    iv[10..14].iter_mut().zip(seq.to_be_bytes()).for_each(|(a, b)| *a ^= b);
    iv
}
impl Conn {
    fn send(&mut self, data: &[u8], now: Instant, out: &mut Out) {
        let seq = self.seq;
        self.seq = (seq + 1) & 0x7fff_ffff;
        self.count += 1;
        let mut o = seq.to_be_bytes().to_vec();
        // the whole of a message, encrypted
        let m = 3 << 30 | (self.which as u32) << 27 | self.message;
        self.message = if self.message >= 0x3ff_ffff { 1 } else { self.message + 1 };
        for v in [m, now.saturating_duration_since(self.began).as_micros() as u32, self.peer] {
            o.extend(v.to_be_bytes())
        }
        o.extend(data);
        if !cipher::ctr(&self.key, &counter(&self.salt, seq), &mut o[16..]) {
            return;
        }
        self.told = now;
        out.push((self.to, o.clone()));
        // what is too late is of no use any more (4.6)
        let most = (self.latency * 5 / 4).max(Duration::from_secs(1));
        while self.kept.front().is_some_and(|k| now.saturating_duration_since(k.at) > most) || self.kept.len() >= KEPT {
            self.kept.pop_front();
        }
        self.kept.push_back(Sent { seq, at: now, packet: o })
    }
    /// A list of what did not come (Appendix A): single numbers, and ranges.
    fn lost(&mut self, b: &[u8], _: Instant, out: &mut Out) {
        let mut words = (0..b.len() / 4).filter_map(|i| be(b, 4 * i));
        // (nobody is sent more than what is kept, whatever they ask for)
        let mut most = self.kept.len().min(1024);
        while let Some(a) = words.next() {
            let (from, to) = match a >> 31 {
                0 => (a, a),
                _ => (a & 0x7fff_ffff, words.next().unwrap_or(0) & 0x7fff_ffff),
            };
            let Some(first) = self.kept.front().map(|k| k.seq) else { return };
            let at = after(from, first).max(0) as usize;
            for k in self.kept.iter_mut().skip(at).take_while(|k| after(k.seq, to) <= 0) {
                if most == 0 {
                    return;
                }
                most -= 1;
                // (it says that it comes again: the bit R)
                k.packet[4] |= 4;
                self.again += 1;
                out.push((self.to, k.packet.clone()))
            }
        }
    }
}
/// The one that a thread with a socket and one with pictures share.
pub type Shared = Mutex<Listener>;
