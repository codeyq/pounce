//! SRT: a program calls, with the passphrase, and has the stream, also over a network that loses a part of it. One written here after the draft, and one of others
//! (ffmpeg with libsrt), where this Mac has it.
use pn_base::sys::{self, cipher};
use pn_live::srt::{Listener, PAYLOAD};
use pn_live::ts::{LATER, Mux};
use pn_live::udp::Srt;
use std::io::Read;
use std::net::{IpAddr, SocketAddr};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const PASS: &str = "BCDFGHJKLMNPQRST";
fn be(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap())
}
/// Who calls, as the draft says it.
struct Caller {
    from: SocketAddr,
    key: Vec<u8>,
    salt: [u8; 16],
    to: u32,
}
impl Caller {
    fn packet(kind: u16, info: u32, to: u32, body: &[u32]) -> Vec<u8> {
        let mut o = (0x8000_0000 | (kind as u32) << 16).to_be_bytes().to_vec();
        for v in [info, 0, to].iter().chain(body) {
            o.extend(v.to_be_bytes())
        }
        o
    }
    fn call(l: &mut Listener, from: SocketAddr, pass: &str, now: Instant) -> Result<Caller, u32> {
        let mut out = vec![];
        l.came(from, &Self::packet(0, 0, 0, &[4, 2, 1000, 1500, 8192, 1, 7, 0, 0, 0, 0, 0]), now, &mut out);
        let a = out.pop().unwrap().1;
        assert!(be(&a, 16) == 5 && be(&a, 20) & 0xffff == 0x4a17 && be(&a, 12) == 7);
        let (id, cookie) = (be(&a, 40), be(&a, 44));
        let (key, salt) = (sys::unguessable::<16>().to_vec(), sys::unguessable::<16>());
        let kek = cipher::key_of(pass.as_bytes(), &salt[8..], 2048, 16).unwrap();
        let mut b = Self::packet(0, 0, id, &[5, 3, 0x7fff_fffe, 1500, 8192, u32::MAX, 7, cookie, 0, 0, 0, 0, 1 << 16 | 3, 0x10500, 0x3f, 200 << 16 | 100, 3 << 16 | 14, 0x1220_2901, 0, 0x0200_0200, 0x0404]);
        b.extend(salt);
        b.extend(cipher::wrap(&kek, &key).unwrap());
        l.came(from, &b, now, &mut out);
        let Some((_, a)) = out.pop() else { return Err(0) };
        if be(&a, 36) != u32::MAX {
            return Err(be(&a, 36));
        }
        // the answer has the greater latency of both, and the message with the key as it was sent
        assert_eq!((be(&a, 24), be(&a, 64), be(&a, 76), be(&a, 80)), (0x7fff_fffe, 2 << 16 | 3, 200 << 16 | 200, 4 << 16 | 14));
        assert_eq!(a[84..], b[16 + 48 + 16 + 4..]);
        // once more, as if nothing had come
        l.came(from, &b, now, &mut out);
        assert_eq!(be(&out[0].1, 40), be(&a, 40));
        Ok(Caller { from, key, salt, to: be(&a, 40) })
    }
    fn open(&self, p: &[u8]) -> (u32, Vec<u8>) {
        assert_eq!((p[4] >> 6, p[4] >> 3 & 3, be(p, 12)), (3, 1, 7));
        let seq = be(p, 0);
        let mut iv = [0; 16];
        iv[..14].copy_from_slice(&self.salt[..14]);
        iv[10..14].iter_mut().zip(seq.to_be_bytes()).for_each(|(a, b)| *a ^= b);
        let mut d = p[16..].to_vec();
        assert!(cipher::ctr(&self.key, &iv, &mut d));
        (seq, d)
    }
}
#[test]
fn a_program_calls_and_has_all_of_it() {
    let t = Instant::now();
    let mut l = Listener::new(PASS, 120, t);
    let c = Caller::call(&mut l, "10.0.0.2:5000".parse().unwrap(), PASS, t).map_err(|e| e.to_string()).unwrap();
    assert_eq!(l.count(), 1);
    let (mut out, mut got) = (vec![], std::collections::BTreeMap::new());
    // numbers begin again after 31 bits; every third packet is lost
    for n in 0..60u64 {
        l.send(&[n as u8; PAYLOAD], t + Duration::from_millis(n), &mut out)
    }
    let mut lost = vec![];
    for (n, (to, p)) in std::mem::take(&mut out).into_iter().enumerate() {
        assert!(to == c.from && !p[16..].contains(&0) | (p[16..] != [n as u8; PAYLOAD]), "encrypted");
        assert_eq!(be(&p, 8), 1000 * n as u32, "the time of it");
        match n % 3 {
            1 => lost.push(be(&p, 0)),
            _ => drop(got.insert(n, c.open(&p).1)),
        }
    }
    assert_eq!(lost[..2], [0x7fff_ffff, 2]);
    // what is lost is asked for, as a number and as a range
    let mut ask = lost[..19].to_vec();
    ask.extend([lost[19] | 1 << 31, lost[19]]);
    let now = t + Duration::from_millis(100);
    l.came(c.from, &Caller::packet(3, 0, c.to, &ask), now, &mut out);
    assert_eq!(out.len(), 20);
    for (_, p) in std::mem::take(&mut out) {
        assert_eq!(p[4] & 4, 4, "it says that it comes again");
        let (seq, d) = c.open(&p);
        got.insert(seq.wrapping_sub(0x7fff_fffe) as usize & 0x7fff_ffff, d);
    }
    assert!(got.len() == 60 && got.iter().all(|(n, d)| *d == [*n as u8; PAYLOAD]));
    assert_eq!(l.callers(now)[0].again, 20);
    // what has arrived is not kept; the word about it is answered
    l.came(c.from, &Caller::packet(2, 5, c.to, &[(0x7fff_fffe + 60) & 0x7fff_ffff]), now, &mut out);
    assert_eq!((be(&out[0].1, 0), be(&out[0].1, 4)), (0x8006_0000, 5));
    out.clear();
    l.came(c.from, &Caller::packet(3, 0, c.to, &[lost[3]]), now, &mut out);
    assert!(out.is_empty());
    // another one with its number, from elsewhere
    l.came("10.0.0.3:5000".parse().unwrap(), &Caller::packet(5, 0, c.to, &[0]), now, &mut out);
    assert_eq!(l.count(), 1);
    l.tick(now + Duration::from_secs(2), &mut out);
    assert_eq!(be(&out[0].1, 0), 0x8001_0000, "somebody is there");
    l.tick(now + Duration::from_secs(6), &mut out);
    assert_eq!(l.count(), 0, "who is not heard of any more is gone");
}
#[test]
fn a_wrong_passphrase_is_slow() {
    let t = Instant::now();
    let mut l = Listener::new(PASS, 120, t);
    let from: SocketAddr = "10.0.0.2:5000".parse().unwrap();
    let no = |l: &mut Listener, pass: &str, from, now| Caller::call(l, from, pass, now).err();
    assert_eq!(no(&mut l, "BCDFGHJKLMNPQRSS", from, t), Some(1010));
    assert_eq!(no(&mut l, PASS, from, t), Some(0), "also a right one is not looked at");
    assert_eq!(no(&mut l, "x", from, t + Duration::from_millis(2001)), Some(1010));
    assert_eq!(no(&mut l, PASS, from, t + Duration::from_millis(5900)), Some(0), "twice as long");
    assert_eq!(no(&mut l, PASS, from, t + Duration::from_millis(6100)), None);
    // without one
    let mut out = vec![];
    let from: SocketAddr = "10.0.0.5:5000".parse().unwrap();
    l.came(from, &Caller::packet(0, 0, 0, &[4, 2, 1000, 1500, 8192, 1, 7, 0, 0, 0, 0, 0]), t, &mut out);
    let (id, cookie) = (be(&out[0].1, 40), be(&out[0].1, 44));
    out.clear();
    l.came(from, &Caller::packet(0, 0, id, &[5, 1, 1, 1500, 8192, u32::MAX, 7, cookie, 0, 0, 0, 0, 1 << 16 | 3, 0x10500, 0x3f, 0]), t, &mut out);
    assert_eq!(be(&out[0].1, 36), 1011);
}
fn there(tool: &str) -> bool {
    Command::new(tool).arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}
/// Pictures whose brightness is their number, as H.264 (of the processor), one access unit each.
fn pictures(n: usize) -> Vec<(bool, Vec<u8>)> {
    let mut c = Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", &format!("color=black:s=320x180:r=25,format=yuv420p,geq=lum='16+N*4':cb=128:cr=128,trim=end_frame={n}")])
        .args(["-c:v", "libx264", "-preset", "ultrafast", "-tune", "zerolatency", "-x264-params", "aud=1:keyint=10:scenecut=0:sliced-threads=0:slices=1", "-f", "h264", "-"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut b = vec![];
    c.stdout.take().unwrap().read_to_end(&mut b).unwrap();
    assert!(c.wait().unwrap().success());
    // (each begins with its delimiter)
    let at: Vec<usize> = b.windows(5).enumerate().filter(|w| w.1 == [0, 0, 0, 1, 9]).map(|w| w.0).chain([b.len()]).collect();
    at.windows(2).map(|w| b[w[0]..w[1]].to_vec()).map(|u| (u.windows(4).any(|w| w[..3] == [0, 0, 1] && w[3] & 31 == 5), u)).collect()
}
/// A program of others gets the pictures, each with the time that it was sent with.
#[test]
fn a_program_of_others_gets_frames_with_their_times() {
    if !there("ffmpeg") || !Command::new("ffmpeg").arg("-protocols").output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).lines().any(|l| l.trim() == "srt")) {
        return eprintln!("not run: this Mac has no ffmpeg with SRT");
    }
    const N: usize = 50;
    let units = pictures(N);
    assert_eq!(units.len(), N);
    let s = Srt::start(&[IpAddr::from([127, 0, 0, 1])], 0, 120).unwrap();
    let url = s.urls()[0].clone();
    let end = Instant::now() + Duration::from_secs(40);
    let mut c = Command::new("ffmpeg")
        .args(["-v", "info", "-nostats", "-copyts", "-probesize", "200000", "-analyzeduration", "1000000", "-i", &url, "-map", "0:v", "-vf", "showinfo", "-fps_mode", "passthrough", "-f", "null", "-t", "20", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut e = c.stderr.take().unwrap();
    let read = std::thread::spawn(move || {
        let mut b = vec![];
        let _ = e.read_to_end(&mut b);
        String::from_utf8_lossy(&b).into_owned()
    });
    while s.count() == 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5))
    }
    assert_eq!(s.count(), 1, "it has called");
    let mut m = Mux::default();
    let t = Instant::now();
    for (n, (key, u)) in units.iter().enumerate() {
        std::thread::sleep((t + Duration::from_millis(40 * n as u64)).saturating_duration_since(Instant::now()));
        let mut o = vec![];
        m.picture(90_000 + 3600 * n as u64, *key, u, &mut o);
        s.send(&o)
    }
    std::thread::sleep(Duration::from_millis(600));
    drop(s);
    // (it ends with the stream; a program that does not is asked to)
    while c.try_wait().unwrap().is_none() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20))
    }
    if c.try_wait().unwrap().is_none() {
        let _ = Command::new("kill").arg(c.id().to_string()).status();
    }
    let _ = c.wait();
    let said = read.join().unwrap();
    let field = |l: &str, k: &str| l.split(k).nth(1).and_then(|x| x.trim_start_matches([' ', '[']).split([' ', ']']).next().map(str::to_string)).unwrap_or_default();
    let got: Vec<(f64, f64)> = said.lines().filter(|l| l.contains("pts_time:")).map(|l| (field(l, "pts_time:").parse().unwrap(), field(l, "mean:").parse().unwrap())).collect();
    assert!(got.len() >= N - 2, "{} of {N}: {said}", got.len());
    for (t, bright) in got {
        // which one it is says the picture itself
        let n = (bright - 16.0) / 4.0;
        assert!((n - n.round()).abs() < 0.3, "{bright}");
        let want = 1.0 + LATER as f64 / 90_000.0 + n.round() * 0.04;
        assert!((t - want).abs() < 0.0005, "picture {n:.1} at {t}, sent for {want}")
    }
}
