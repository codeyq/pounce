//! Whatever strangers send: nothing falls over, nothing is kept for them, and nobody but who has the code gets anything of the picture.
use pn_live::hub::{Hub, Kind, Unit};
use pn_live::srt::{Listener, MOST};
use pn_live::watch::Page;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn spoil(&mut self, b: &mut Vec<u8>) {
        for _ in 0..=self.below(6) {
            let at = self.below(b.len());
            match self.below(5) {
                0 if !b.is_empty() => b[at] = self.next() as u8,
                1 if !b.is_empty() => b[at] ^= 1 << self.below(8),
                2 => b.truncate(at),
                3 => b.insert(at, self.next() as u8),
                _ if b.len() < 4000 => {
                    let x = b.clone();
                    b.extend(&x[at.min(x.len())..])
                }
                _ => {}
            }
        }
    }
}
/// What a stranger sends, and what comes back; it is not listened to for longer than a while.
struct Wire(std::io::Cursor<Vec<u8>>, Vec<u8>, Instant);
impl Read for Wire {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(b)
    }
}
impl Write for Wire {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.1.extend(b);
        // (who looks goes after a while)
        if self.1.len() > 1 << 20 || self.2.elapsed() > Duration::from_secs(3) { Err(std::io::ErrorKind::BrokenPipe.into()) } else { Ok(b.len()) }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
const SECRET: &[u8] = b"a picture of the film";
#[test]
fn requests_of_strangers() {
    let hub = Arc::new(Hub::default());
    let mut page = Page::new(vec!["127.0.0.1:9".into()], hub.clone());
    page.wrong = Duration::ZERO;
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let code = page.gate.code();
    let seeds: Vec<Vec<u8>> = [
        "GET / HTTP/1.1\r\nHost: 127.0.0.1:9\r\nUser-Agent: x\r\n\r\n".to_string(),
        format!("GET /live HTTP/1.1\r\nHost: 127.0.0.1:9\r\nCookie: pounce={}\r\n\r\n", "0".repeat(64)),
        "POST /enter HTTP/1.1\r\nHost: 127.0.0.1:9\r\nOrigin: https://127.0.0.1:9\r\nContent-Length: 9\r\n\r\nBCDF-GHJK".into(),
        "GET /../../etc/passwd HTTP/1.1\r\nHost: 127.0.0.1:9\r\n\r\n".into(),
        "GET /watch.js?x HTTP/1.1\r\nHost: 127.0.0.1:9\r\n\r\n".into(),
    ]
    .map(String::into_bytes)
    .to_vec();
    let end = Instant::now() + Duration::from_secs(60);
    let mut answers = std::collections::BTreeSet::new();
    for i in 0..40_000u32 {
        assert!(Instant::now() < end, "it takes too long");
        let mut b = seeds[r.below(seeds.len())].clone();
        if i as usize >= seeds.len() {
            r.spoil(&mut b)
        }
        hub.put(Unit { kind: Kind::Picture, key: true, at: 0, data: SECRET.to_vec() });
        let mut w = Wire(std::io::Cursor::new(b), vec![], Instant::now());
        page.serve(&mut w, IpAddr::from([10, 1, (i >> 8) as u8, i as u8]));
        assert!(!w.1.windows(SECRET.len()).any(|x| x == SECRET), "somebody got the picture without a code");
        assert!(!w.1.windows(10).any(|x| x == b"Set-Cookie"));
        assert!(!w.1.windows(24).any(|x| x == b"application/octet-stream"), "a stream was begun without a code");
        answers.insert(String::from_utf8_lossy(&w.1).split(' ').nth(1).unwrap_or("none").to_string());
        assert!(page.gate.code() == code && hub.count() == 0)
    }
    assert!(["200", "400", "401", "404", "410", "421"].iter().all(|a| answers.contains(*a)), "{answers:?}");
}
#[test]
fn who_has_the_code_gets_the_picture_and_nothing_else() {
    let hub = Arc::new(Hub::default());
    let mut page = Page::new(vec!["127.0.0.1:9".into(), "localhost:9".into()], hub.clone());
    page.wrong = Duration::from_millis(300);
    let from: IpAddr = "10.0.0.7".parse().unwrap();
    let ask = |s: String| {
        let mut w = Wire(std::io::Cursor::new(s.into_bytes()), vec![], Instant::now());
        page.serve(&mut w, from);
        String::from_utf8_lossy(&w.1).into_owned()
    };
    let enter = |host: &str, origin: &str, code: &str| ask(format!("POST /enter HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nContent-Length: {}\r\n\r\n{code}", code.len()));
    let code = page.gate.code();
    assert!(enter("127.0.0.1:9", "https://evil.example", &code).starts_with("HTTP/1.1 403"), "the page of somebody else does not type codes");
    assert!(enter("evil.example", "https://evil.example", &code).starts_with("HTTP/1.1 421"), "by its own name alone");
    assert!(enter("127.0.0.1:9", "http://127.0.0.1:9", &code).starts_with("HTTP/1.1 403"));
    let yes = enter("localhost:9", "https://localhost:9", &code);
    let cookie = yes.split("Set-Cookie: ").nth(1).unwrap().split(';').next().unwrap().to_string();
    assert!(yes.starts_with("HTTP/1.1 204") && yes.contains("Secure; HttpOnly; SameSite=Strict"));
    let h2 = hub.clone();
    let t = std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(5);
        while h2.count() == 0 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5))
        }
        for n in 0..3 {
            h2.put(Unit { kind: Kind::Picture, key: n == 0, at: n, data: SECRET.to_vec() })
        }
        std::thread::sleep(Duration::from_millis(50));
        h2.end()
    });
    let live = ask(format!("GET /live HTTP/1.1\r\nHost: localhost:9\r\nCookie: {cookie}\r\n\r\n"));
    t.join().unwrap();
    assert_eq!(live.matches(std::str::from_utf8(SECRET).unwrap()).count(), 3);
    let t = Instant::now();
    assert!(enter("localhost:9", "https://localhost:9", "BCDF-GHJK").starts_with("HTTP/1.1 401"));
    assert!(t.elapsed() >= Duration::from_millis(300), "a wrong code is slow");
    let again = enter("localhost:9", "https://localhost:9", &code);
    assert!(again.starts_with("HTTP/1.1 429") && again.contains("Retry-After: "), "{again}");
}
#[test]
fn packets_of_strangers() {
    let t0 = Instant::now();
    let mut l = Listener::new("BCDFGHJKLMNPQRST", 120, t0);
    let mut r = Rng(0x2545_f491_4f6c_dd1d);
    // a first call, and a second one whose cookie is not known
    let mut call = vec![0x80u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    for v in [4u32, 2, 77, 1500, 8192, 1, 99, 0, 0, 0, 0, 0] {
        call.extend(v.to_be_bytes())
    }
    let end = Instant::now() + Duration::from_secs(60);
    let mut heard = 0;
    for i in 0..400_000u64 {
        assert!(Instant::now() < end, "it takes too long");
        let mut b = call.clone();
        if i % 3 == 0 {
            b[16..20].copy_from_slice(&5u32.to_be_bytes());
            b[36..40].copy_from_slice(&u32::MAX.to_be_bytes());
            for v in [1u32 << 16 | 3, 0x10500, 0x3f, 0x0078_0078, 3 << 16 | 14] {
                b.extend(v.to_be_bytes())
            }
            b.extend([0x12; 56])
        }
        if i > 0 {
            r.spoil(&mut b)
        }
        let from = SocketAddr::from(([10, 2, (i >> 8) as u8, i as u8], 1000 + (i % 7) as u16));
        let mut out = vec![];
        l.came(from, &b, t0 + Duration::from_micros(i * 100), &mut out);
        heard += out.len();
        // nobody is sent more than they have sent: it is no use to who says that they are somebody else
        assert!(out.iter().all(|o| o.0 == from) && out.iter().map(|o| o.1.len()).sum::<usize>() <= b.len().max(64));
        assert_eq!(l.count(), 0)
    }
    assert!(heard > 1000 && MOST > 0);
}
