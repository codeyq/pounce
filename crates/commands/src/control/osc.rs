//! Open Sound Control 1.0 (the specification of opensoundcontrol.org): messages and bundles in datagrams, addresses with patterns. And the transport in lines of text.
use super::{Event, Raw, Reply};
use parking_lot::Mutex;
use pn_base::*;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    I(i32),
    F(f32),
    S(String),
    B(Vec<u8>),
    T(bool),
    D(f64),
    H(i64),
    Nil,
}
impl Arg {
    pub fn number(&self) -> Option<f64> {
        match self {
            Arg::I(x) => Some(*x as f64),
            Arg::F(x) => Some(*x as f64),
            Arg::D(x) => Some(*x),
            Arg::H(x) => Some(*x as f64),
            Arg::T(x) => Some(*x as u8 as f64),
            _ => None,
        }
    }
    pub fn text(&self) -> Option<&str> {
        if let Arg::S(s) = self { Some(s) } else { None }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub address: String,
    pub args: Vec<Arg>,
}
fn pad(v: &mut Vec<u8>) {
    while v.len() % 4 != 0 {
        v.push(0)
    }
}
fn put_text(v: &mut Vec<u8>, s: &str) {
    v.extend(s.bytes().filter(|b| *b != 0));
    v.push(0);
    pad(v)
}
pub fn encode(m: &Message) -> Vec<u8> {
    let mut v = vec![];
    put_text(&mut v, &m.address);
    let tags: String = m.args.iter().map(|a| match a { Arg::I(_) => 'i', Arg::F(_) => 'f', Arg::S(_) => 's', Arg::B(_) => 'b', Arg::T(true) => 'T', Arg::T(false) => 'F', Arg::D(_) => 'd', Arg::H(_) => 'h', Arg::Nil => 'N' }).collect();
    put_text(&mut v, &format!(",{tags}"));
    for a in &m.args {
        match a {
            Arg::I(x) => v.extend(x.to_be_bytes()),
            Arg::F(x) => v.extend(x.to_be_bytes()),
            Arg::D(x) => v.extend(x.to_be_bytes()),
            Arg::H(x) => v.extend(x.to_be_bytes()),
            Arg::S(s) => put_text(&mut v, s),
            Arg::B(b) => {
                v.extend((b.len() as u32).to_be_bytes());
                v.extend(b);
                pad(&mut v)
            }
            Arg::T(_) | Arg::Nil => {}
        }
    }
    v
}
struct Bytes<'a>(&'a [u8]);
impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        ensure!(self.0.len() >= n, "the message is cut off");
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn four<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into()?)
    }
    fn text(&mut self) -> Result<String> {
        let n = self.0.iter().position(|b| *b == 0).context("a text without an end")?;
        let s = std::str::from_utf8(&self.0[..n]).context("a text that is none")?.to_string();
        self.take((n / 4 + 1) * 4)?;
        Ok(s)
    }
}
/// Every message of a datagram, those of bundles too (their time tags are of no interest: what comes is done).
pub fn decode(b: &[u8]) -> Result<Vec<Message>> {
    let mut out = vec![];
    packet(b, &mut out, 0)?;
    Ok(out)
}
fn packet(b: &[u8], out: &mut Vec<Message>, deep: u32) -> Result<()> {
    ensure!(deep < 8 && out.len() < 1000, "too much in one datagram");
    let mut r = Bytes(b);
    if b.starts_with(b"#bundle\0") {
        r.take(16)?;
        while !r.0.is_empty() {
            let n = u32::from_be_bytes(r.four()?) as usize;
            packet(r.take(n)?, out, deep + 1)?
        }
        return Ok(());
    }
    let address = r.text()?;
    ensure!(address.starts_with('/'), "an address begins with /");
    // (older programs leave the tags out)
    let tags = if r.0.is_empty() { ",".into() } else { r.text()? };
    ensure!(tags.starts_with(','), "the types of the arguments are missing");
    let mut args = vec![];
    for t in tags.chars().skip(1) {
        args.push(match t {
            'i' => Arg::I(i32::from_be_bytes(r.four()?)),
            'f' => Arg::F(f32::from_be_bytes(r.four()?)),
            'd' => Arg::D(f64::from_be_bytes(r.four()?)),
            'h' | 't' => Arg::H(i64::from_be_bytes(r.four()?)),
            's' | 'S' => Arg::S(r.text()?),
            'b' => {
                let n = u32::from_be_bytes(r.four()?) as usize;
                let b = r.take(n)?.to_vec();
                r.take((4 - n % 4) % 4)?;
                Arg::B(b)
            }
            'c' | 'r' | 'm' => Arg::I(i32::from_be_bytes(r.four()?)),
            'T' => Arg::T(true),
            'F' => Arg::T(false),
            'N' | 'I' => Arg::Nil,
            '[' | ']' => continue,
            t => bail!("an argument of type '{t}' is not known"),
        })
    }
    ensure!(args.iter().all(|a| a.number().is_none_or(f64::is_finite)), "a number that is none");
    out.push(Message { address, args });
    Ok(())
}
/// An address that was sent is a pattern (the specification's "OSC Message Dispatching and Pattern Matching"): ? * [a-z] [!x] {one,two}.
pub fn matches(pattern: &str, address: &str) -> bool {
    let (p, a): (Vec<&str>, Vec<&str>) = (pattern.split('/').collect(), address.split('/').collect());
    p.len() == a.len() && p.iter().zip(&a).all(|(p, a)| part(p.as_bytes(), a.as_bytes(), &mut 10_000))
}
fn part(p: &[u8], a: &[u8], left: &mut u32) -> bool {
    *left = left.saturating_sub(1);
    if *left == 0 {
        return false;
    }
    match p.first() {
        None => a.is_empty(),
        Some(b'*') => (0..=a.len()).any(|i| part(&p[1..], &a[i..], left)),
        Some(b'?') => !a.is_empty() && part(&p[1..], &a[1..], left),
        Some(b'[') => {
            let Some(e) = p.iter().position(|b| *b == b']') else { return false };
            let Some(&c) = a.first() else { return false };
            let (not, set) = match &p[1..e] {
                [b'!', s @ ..] => (true, s),
                s => (false, s),
            };
            let mut hit = false;
            let mut i = 0;
            while i < set.len() {
                if i + 2 < set.len() && set[i + 1] == b'-' {
                    hit |= (set[i]..=set[i + 2]).contains(&c);
                    i += 3
                } else {
                    hit |= set[i] == c;
                    i += 1
                }
            }
            hit != not && part(&p[e + 1..], &a[1..], left)
        }
        Some(b'{') => {
            let Some(e) = p.iter().position(|b| *b == b'}') else { return false };
            p[1..e].split(|b| *b == b',').any(|w| a.starts_with(w) && part(&p[e + 1..], &a[w.len()..], left))
        }
        Some(c) => a.first() == Some(c) && part(&p[1..], &a[1..], left),
    }
}
// ------------------------------------------------------------------ the port
/// Who may send beside this Mac.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub port: u16,
    /// Hosts of the network by address; none: this Mac alone.
    pub hosts: Vec<IpAddr>,
    /// Where values are sent beside to those who send: "host:port".
    pub to: Vec<SocketAddr>,
}
/// The address of one device that can be heard here (the port is one of IPv4): not that of nobody, of everybody, or of a group.
fn one_device(a: IpAddr) -> bool {
    matches!(a, IpAddr::V4(v) if !v.is_unspecified() && !v.is_broadcast() && !v.is_multicast())
}
impl Place {
    /// "192.168.1.20, 192.168.1.21:9000": those may send; with a port values are sent there.
    pub fn parse(port: u16, words: &str) -> Result<Place> {
        let mut p = Place { port, ..Default::default() };
        for w in words.split([',', ' ', ';', '\n']).map(str::trim).filter(|w| !w.is_empty()) {
            match (w.parse::<SocketAddr>(), w.parse::<IpAddr>()) {
                (Ok(a), _) if one_device(a.ip()) => {
                    p.to.push(a);
                    p.hosts.push(a.ip())
                }
                (_, Ok(a)) if one_device(a) => p.hosts.push(a),
                (Ok(_), _) | (_, Ok(_)) => bail!("'{w}' is an address from which nothing is ever heard: name one device of the network by its IPv4 address (192.168.1.20, or 192.168.1.20:9000 to send values there)"),
                _ => bail!("'{w}' is no address of a device (192.168.1.20, or 192.168.1.20:9000 to send values there)"),
            }
        }
        p.hosts.retain(|h| !h.is_loopback());
        p.hosts.sort();
        p.hosts.dedup();
        Ok(p)
    }
    fn admits(&self, from: IpAddr) -> bool {
        from.is_loopback() || self.hosts.contains(&from)
    }
}
struct Shared {
    place: Place,
    on: Box<dyn Fn(Event) + Send + Sync>,
    stop: AtomicBool,
    /// Those who sent lately: they are told what becomes of it.
    peers: Mutex<BTreeMap<SocketAddr, Instant>>,
    /// Datagrams of hosts that may not send.
    strangers: AtomicUsize,
    lines: AtomicUsize,
}
pub struct Osc {
    sh: Arc<Shared>,
    socket: UdpSocket,
    port: u16,
    _told: Option<sys::bonjour::Announced>,
    threads: Vec<std::thread::JoinHandle<()>>,
}
/// Values go back to whoever has said something within this time, and to so many.
const PEER: Duration = Duration::from_secs(600);
const PEERS: usize = 64;
impl Osc {
    /// `announce`: the name under which it is found.
    pub fn listen(place: Place, announce: Option<&str>, on: impl Fn(Event) + Send + Sync + 'static) -> Result<Osc> {
        let any = if place.hosts.is_empty() { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
        let socket = UdpSocket::bind((any, place.port)).with_context(|| format!("UDP port {} cannot be opened", place.port))?;
        let port = socket.local_addr()?.port();
        // the transport never leaves this Mac
        let lines = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).with_context(|| format!("TCP port {port} cannot be opened"))?;
        socket.set_read_timeout(Some(Duration::from_millis(200)))?;
        lines.set_nonblocking(true)?;
        let reach = if place.hosts.is_empty() { sys::bonjour::Reach::ThisMac } else { sys::bonjour::Reach::Network };
        // (one name for each: two of the same are renamed after a while)
        let name = |n: &str| if place.hosts.is_empty() { format!("{n} {port}") } else { format!("{n} {} {port}", sys::local_name()) };
        let told = announce.and_then(|n| sys::bonjour::announce(&name(n), "_osc._udp", port, reach));
        let sh = Arc::new(Shared { place, on: Box::new(on), stop: AtomicBool::new(false), peers: Mutex::default(), strangers: AtomicUsize::new(0), lines: AtomicUsize::new(0) });
        let (a, s) = (sh.clone(), socket.try_clone()?);
        let (b, c) = (sh.clone(), sh.clone());
        let threads = vec![
            sys::spawn("pounce.osc", sys::Qos::UserInteractive, move || datagrams(&a, &s)),
            sys::spawn("pounce.transport", sys::Qos::UserInitiated, move || accept(&b, &c, &lines)),
        ];
        Ok(Osc { sh, socket, port, _told: told, threads })
    }
    pub fn port(&self) -> u16 {
        self.port
    }
    /// Where it listens.
    pub fn address(&self) -> Option<SocketAddr> {
        self.socket.local_addr().ok()
    }
    pub fn strangers(&self) -> usize {
        self.sh.strangers.load(Ordering::Relaxed)
    }
    pub fn peers(&self) -> Vec<SocketAddr> {
        let mut p = self.sh.peers.lock();
        p.retain(|_, t| t.elapsed() < PEER);
        let mut v: Vec<SocketAddr> = p.keys().copied().collect();
        v.extend(self.sh.place.to.iter().filter(|a| !p.contains_key(a)));
        v
    }
    pub fn send(&self, to: SocketAddr, m: &Message) -> bool {
        self.sh.place.admits(to.ip()) && self.socket.send_to(&encode(m), to).is_ok()
    }
}
impl Drop for Osc {
    fn drop(&mut self) {
        self.sh.stop.store(true, Ordering::Release);
        self.threads.drain(..).for_each(|t| _ = t.join());
    }
}
/// Who is told nothing any more when somebody new speaks: of the machine that has most of the places (a program may take another port for each message), the one that has said
/// nothing for the longest time.
fn gives_way(p: &BTreeMap<SocketAddr, Instant>) -> Option<SocketAddr> {
    let many = |ip: IpAddr| p.keys().filter(|a| a.ip() == ip).count();
    p.iter().min_by_key(|(a, t)| (std::cmp::Reverse(many(a.ip())), **t)).map(|x| *x.0)
}
fn datagrams(sh: &Shared, s: &UdpSocket) {
    let mut b = vec![0u8; 64 << 10];
    while !sh.stop.load(Ordering::Acquire) {
        let Ok((n, from)) = s.recv_from(&mut b) else { continue };
        if !sh.place.admits(from.ip()) {
            sh.strangers.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        {
            let mut p = sh.peers.lock();
            // (no more than can be looked at)
            if p.len() >= PEERS && !p.contains_key(&from) {
                p.retain(|_, t| t.elapsed() < PEER);
                if let Some(old) = gives_way(&p).filter(|_| p.len() >= PEERS) {
                    p.remove(&old);
                }
            }
            p.insert(from, Instant::now());
        }
        match decode(&b[..n]) {
            Ok(v) => v.into_iter().for_each(|m| (sh.on)(Event::now("osc", Raw::Osc(m, Some(from))))),
            Err(e) => {
                let m = Message { address: "/pounce/error".into(), args: vec![Arg::S(format!("{e:#}"))] };
                let _ = s.send_to(&encode(&m), from);
            }
        }
    }
}
/// The transport: a line of text, a line of answer.
fn accept(sh: &Arc<Shared>, _: &Arc<Shared>, l: &TcpListener) {
    while !sh.stop.load(Ordering::Acquire) {
        match l.accept() {
            Ok((s, from)) if from.ip().is_loopback() && sh.lines.load(Ordering::Acquire) < 8 => {
                sh.lines.fetch_add(1, Ordering::AcqRel);
                let sh = sh.clone();
                sys::spawn("pounce.transport.line", sys::Qos::UserInitiated, move || {
                    let _ = serve(&sh, s);
                    sh.lines.fetch_sub(1, Ordering::AcqRel);
                });
            }
            Ok(_) => {}
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}
fn serve(sh: &Shared, s: TcpStream) -> std::io::Result<()> {
    s.set_nonblocking(false)?;
    s.set_read_timeout(Some(Duration::from_millis(250)))?;
    s.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut out = s.try_clone()?;
    let mut r = BufReader::new(s);
    let mut line = vec![];
    loop {
        if sh.stop.load(Ordering::Acquire) {
            return Ok(());
        }
        match (&mut r).take(256 - line.len() as u64).read_until(b'\n', &mut line) {
            Ok(0) => return Ok(()),
            Ok(_) => {}
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
            Err(e) => return Err(e),
        }
        if line.last() != Some(&b'\n') {
            if line.len() >= 256 {
                return out.write_all(b"error a line has up to 255 characters\n");
            }
            continue;
        }
        let words = String::from_utf8_lossy(&line).trim().to_string();
        line.clear();
        if words.is_empty() {
            continue;
        }
        // (a page in a browser, which can write to every port of this Mac, begins like this: nothing of it is heard)
        if words == "bye" || words.contains(" HTTP/") {
            return Ok(());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        (sh.on)(Event::now("transport", Raw::Line(words, Reply(tx))));
        let answer = rx.recv_timeout(Duration::from_secs(3)).unwrap_or_else(|_| "error Pounce does not answer".into());
        out.write_all(format!("{answer}\n").as_bytes())?
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A program that takes a new port for each message pushes out its own older ones, and not the tablet that was touched a while ago; with one machine, the oldest goes.
    #[test]
    fn who_gives_way() {
        let t = Instant::now();
        let at = |a: &str, ms: u64| (a.parse::<SocketAddr>().unwrap(), t + Duration::from_millis(ms));
        let mut p: BTreeMap<SocketAddr, Instant> = (0..62u64).map(|i| at(&format!("127.0.0.1:{}", 60_000 - i), 1000 + i)).collect();
        p.extend([at("10.0.0.5:9000", 0), at("192.168.1.20:9000", 1)]);
        assert_eq!(gives_way(&p), Some("127.0.0.1:60000".parse().unwrap()));
        let one: BTreeMap<SocketAddr, Instant> = [at("127.0.0.1:5", 9), at("127.0.0.1:6", 3), at("127.0.0.1:7", 5)].into();
        assert_eq!(gives_way(&one), Some("127.0.0.1:6".parse().unwrap()));
        assert_eq!(gives_way(&BTreeMap::new()), None);
    }
    /// Bytes as the specification's examples have them ("OSC Message Examples").
    #[test]
    fn the_examples_of_the_specification() {
        let m = Message { address: "/oscillator/4/frequency".into(), args: vec![Arg::F(440.0)] };
        let b = encode(&m);
        assert_eq!(b, [&b"/oscillator/4/frequency\0,f\0\0"[..], &[0x43, 0xdc, 0, 0]].concat());
        assert_eq!(decode(&b).unwrap(), [m]);
        let m = Message { address: "/foo".into(), args: vec![Arg::I(1000), Arg::I(-1), Arg::S("hello".into()), Arg::F(1.234), Arg::F(5.678)] };
        let b = encode(&m);
        assert_eq!(b, [&b"/foo\0\0\0\0,iisff\0\0"[..], &[0, 0, 3, 0xe8, 0xff, 0xff, 0xff, 0xff], b"hello\0\0\0", &[0x3f, 0x9d, 0xf3, 0xb6, 0x40, 0xb5, 0xb2, 0x2d]].concat());
        assert_eq!(decode(&b).unwrap(), [m]);
    }
    #[test]
    fn bundles_every_type_and_what_is_none() {
        let a = Message { address: "/a".into(), args: vec![Arg::T(true), Arg::T(false), Arg::Nil, Arg::D(0.5), Arg::H(-9), Arg::B(vec![1, 2, 3, 4, 5]), Arg::S(String::new())] };
        let b = Message { address: "/b".into(), args: vec![] };
        let bundle = |l: &[Vec<u8>]| l.iter().fold([&b"#bundle\0"[..], &[0, 0, 0, 0, 0, 0, 0, 1]].concat(), |mut v, x| { v.extend((x.len() as u32).to_be_bytes()); v.extend(x); v });
        let inner = bundle(&[encode(&b)]);
        assert_eq!(decode(&bundle(&[encode(&a), inner])).unwrap(), [a.clone(), b]);
        // every cut of a message is refused, none is half read, and nothing panics on what is none
        let whole = encode(&a);
        for n in 1..whole.len() {
            assert!(decode(&whole[..n]).is_err() || whole[..n].len() % 4 == 0, "{n}");
        }
        let mut x = 7u32;
        for _ in 0..20_000 {
            let mut v = whole.clone();
            for _ in 0..3 {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let i = x as usize % v.len();
                v[i] = (x >> 16) as u8
            }
            let _ = decode(&v);
        }
        let mut deep = encode(&a);
        for _ in 0..20 {
            deep = bundle(&[deep])
        }
        assert!(decode(&deep).is_err());
        assert!(decode(&encode(&Message { address: "/x".into(), args: vec![Arg::F(f32::NAN)] })).is_err());
    }
    #[test]
    fn addresses_are_patterns() {
        for (p, a, want) in [
            ("/a/b", "/a/b", true),
            ("/a/b", "/a/bc", false),
            ("/a/*", "/a/bcd", true),
            ("/a/*", "/a/b/c", false),
            ("/a/?", "/a/b", true),
            ("/a/?", "/a/", false),
            ("/track/[1-3]/mute", "/track/2/mute", true),
            ("/track/[!1-3]/mute", "/track/2/mute", false),
            ("/{one,two}/x", "/two/x", true),
            ("/{one,two}/x", "/three/x", false),
            ("/a[", "/a[", false),
        ] {
            assert_eq!(matches(p, a), want, "{p} {a}");
        }
        // a pattern that takes long is given up
        assert!(!matches(&format!("/{}b", "*".repeat(40)), &format!("/{}", "a".repeat(200))));
    }
    #[test]
    fn who_may_send() {
        let p = Place::parse(9000, "192.168.1.20, 192.168.1.21:9001").unwrap();
        assert!(p.admits("192.168.1.20".parse().unwrap()) && p.admits("127.0.0.1".parse().unwrap()) && !p.admits("192.168.1.9".parse().unwrap()));
        assert_eq!(p.to, ["192.168.1.21:9001".parse().unwrap()]);
        assert!(Place::parse(9000, "studio.example").is_err());
        assert!(Place::parse(9000, "").unwrap().hosts.is_empty());
    }
}
