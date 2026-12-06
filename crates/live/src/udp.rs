//! The socket of `srt`.
use crate::srt::{Caller, Listener, MOST, PAYLOAD, Shared};
use parking_lot::Mutex;
use pn_base::{Context, Result, ensure, sys};
use std::collections::VecDeque;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::{Duration, Instant};

/// Packets that go out at once, and how long until the next ones: what receives them has a buffer that a whole picture would overflow.
const BURST: usize = 16;
const REST: Duration = Duration::from_micros(400);

/// An address of this Mac, and who has called it there.
#[derive(Clone)]
struct Place {
    s: Arc<UdpSocket>,
    l: Arc<Shared>,
}
/// From which place, to where, what.
type Packet = (usize, SocketAddr, Vec<u8>);
/// SRT at an address, until it goes.
pub struct Srt {
    places: Vec<Place>,
    go: Arc<Mutex<VecDeque<Packet>>>,
    over: Arc<AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
    pass: Mutex<String>,
    latency: u16,
}
impl Srt {
    /// At these addresses, which are of this Mac or a network near it (port 0: a free one).
    pub fn start(places: &[IpAddr], port: u16, latency: u16) -> Result<Srt> {
        ensure!(!places.is_empty(), "this Mac is in no network in which somebody could look");
        ensure!(places.iter().all(sys::net::is_near), "only the local network is listened to");
        // (a program types it: 69 bits)
        let pass = crate::letters(16);
        let (go, over) = (Arc::new(Mutex::new(VecDeque::<Packet>::new())), Arc::new(AtomicBool::new(false)));
        let mut port = port;
        let (mut all, mut threads) = (vec![], vec![]);
        for p in places {
            let s = Arc::new(UdpSocket::bind((*p, port)).with_context(|| format!("port {port} of {p} cannot be listened to"))?);
            port = s.local_addr()?.port();
            s.set_read_timeout(Some(Duration::from_millis(50)))?;
            let place = Place { s, l: Arc::new(Mutex::new(Listener::new(&pass, latency, Instant::now()))) };
            all.push(place)
        }
        for p in all.iter().cloned() {
            let over = over.clone();
            threads.push(sys::spawn("pounce.srt", sys::Qos::Utility, move || hear(&p, &over)))
        }
        let (a2, g2, o2) = (all.clone(), go.clone(), over.clone());
        threads.push(sys::spawn("pounce.srt.send", sys::Qos::Utility, move || {
            while !o2.load(Acquire) {
                let some: Vec<_> = {
                    let mut g = g2.lock();
                    let n = g.len().min(BURST);
                    g.drain(..n).collect()
                };
                // (what does not go is asked for again)
                some.iter().for_each(|(i, to, b)| _ = a2[*i].s.send_to(b, to));
                std::thread::sleep(if some.is_empty() { Duration::from_millis(2) } else { REST })
            }
        }));
        Ok(Srt { places: all, go, over, threads, pass: Mutex::new(pass), latency })
    }
    /// Where programs call it, with the passphrase.
    pub fn urls(&self) -> Vec<String> {
        let pass = self.pass.lock().clone();
        self.places.iter().filter_map(|p| p.s.local_addr().ok()).map(|a| format!("srt://{a}?mode=caller&latency={}&pbkeylen=16&passphrase={pass}", self.latency as u32 * 1000)).collect()
    }
    /// Another passphrase: the programs that called with the one before are ended, and call again with this one alone.
    pub fn renew(&self) {
        let pass = crate::letters(16);
        *self.pass.lock() = pass.clone();
        let now = Instant::now();
        for p in &self.places {
            let mut out = vec![];
            p.l.lock().renew(&pass, now, &mut out);
            out.iter().for_each(|(to, b)| _ = p.s.send_to(b, to))
        }
    }
    pub fn callers(&self) -> Vec<Caller> {
        self.places.iter().flat_map(|p| p.l.lock().callers(Instant::now())).collect()
    }
    pub fn count(&self) -> usize {
        self.places.iter().map(|p| p.l.lock().count()).sum()
    }
    /// Packets of a transport stream.
    pub fn send(&self, ts: &[u8]) {
        let now = Instant::now();
        for (i, p) in self.places.iter().enumerate() {
            let mut out = vec![];
            ts.chunks(PAYLOAD).for_each(|x| p.l.lock().send(x, now, &mut out));
            let mut g = self.go.lock();
            // (a network that takes nothing: what waits is of no use)
            if g.len() > 4096 * MOST {
                g.clear()
            }
            g.extend(out.into_iter().map(|(to, b)| (i, to, b)))
        }
    }
}
fn hear(Place { s, l }: &Place, over: &AtomicBool) {
    let mut b = [0u8; 2048];
    let mut tick = Instant::now();
    while !over.load(Acquire) {
        let mut out = vec![];
        // (an error is of a port that is not there any more: the next packet is of somebody else)
        if let Ok((n, from)) = s.recv_from(&mut b)
            && sys::net::is_near(&from.ip())
        {
            l.lock().came(from, &b[..n], Instant::now(), &mut out)
        }
        if tick.elapsed() > Duration::from_millis(200) {
            tick = Instant::now();
            l.lock().tick(tick, &mut out)
        }
        out.iter().for_each(|(to, b)| _ = s.send_to(b, to))
    }
}
impl Drop for Srt {
    fn drop(&mut self) {
        self.over.store(true, Release);
        for p in &self.places {
            let mut out = vec![];
            p.l.lock().end(Instant::now(), &mut out);
            out.iter().for_each(|(to, b)| _ = p.s.send_to(b, to))
        }
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}
