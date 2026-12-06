//! A new passphrase of SRT (`device op=stream_out action=new_code`): whoever called with the one before is ended, and comes in again with the new one alone,
//! as a new code of the page shuts out who came with the old one. Packets go in and out as bytes; one test listens on 127.0.0.1.
use pn_base::sys::{self, cipher};
use pn_live::srt::Listener;
use pn_live::udp::Srt;
use std::net::{IpAddr, SocketAddr};
use std::time::Instant;

const OLD: &str = "BCDFGHJKLMNPQRST";
const NEW: &str = "TSRQPNMLKJHGFDCB";
fn be(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap())
}
fn packet(kind: u16, info: u32, to: u32, body: &[u32]) -> Vec<u8> {
    let mut o = (0x8000_0000 | (kind as u32) << 16).to_be_bytes().to_vec();
    for v in [info, 0, to].iter().chain(body) {
        o.extend(v.to_be_bytes())
    }
    o
}
/// A caller as the draft says it (handshake v5 with a key wrapped by `pass`): Ok its number at the listener, Err the reason of a refusal.
fn call(l: &mut Listener, from: SocketAddr, pass: &str, now: Instant) -> Result<u32, u32> {
    let mut out = vec![];
    l.came(from, &packet(0, 0, 0, &[4, 2, 1000, 1500, 8192, 1, 7, 0, 0, 0, 0, 0]), now, &mut out);
    let a = out.pop().unwrap().1;
    let (id, cookie) = (be(&a, 40), be(&a, 44));
    let (key, salt) = (sys::unguessable::<16>().to_vec(), sys::unguessable::<16>());
    let kek = cipher::key_of(pass.as_bytes(), &salt[8..], 2048, 16).unwrap();
    let mut b = packet(
        0,
        0,
        id,
        &[
            5,
            3,
            0x7fff_fffe,
            1500,
            8192,
            u32::MAX,
            7,
            cookie,
            0,
            0,
            0,
            0,
            1 << 16 | 3,
            0x10500,
            0x3f,
            200 << 16 | 100,
            3 << 16 | 14,
            0x1220_2901,
            0,
            0x0200_0200,
            0x0404,
        ],
    );
    b.extend(salt);
    b.extend(cipher::wrap(&kek, &key).unwrap());
    l.came(from, &b, now, &mut out);
    let Some((_, a)) = out.pop() else { return Err(0) };
    if be(&a, 36) != u32::MAX { Err(be(&a, 36)) } else { Ok(be(&a, 40)) }
}
#[test]
fn a_new_passphrase_ends_who_called_with_the_old_one() {
    let t = Instant::now();
    let mut l = Listener::new(OLD, 120, t);
    let (a, b): (SocketAddr, SocketAddr) = ("10.0.0.2:5000".parse().unwrap(), "10.0.0.3:5000".parse().unwrap());
    call(&mut l, a, OLD, t).unwrap();
    call(&mut l, b, OLD, t).unwrap();
    assert_eq!(l.count(), 2);
    let mut out = vec![];
    l.renew(NEW, t, &mut out);
    // each is told that it is over (a shutdown), and is gone
    let told: Vec<SocketAddr> = out.iter().filter(|(_, p)| be(p, 0) == 0x8005_0000).map(|(to, _)| *to).collect();
    assert!(l.count() == 0 && told.contains(&a) && told.contains(&b), "after a new passphrase: {} still there, told {told:?}", l.count());
    out.clear();
    l.send(&[7; 1316], t, &mut out);
    assert!(out.is_empty(), "nothing more goes to who called with the passphrase before");
    // the one before is refused (a wrong passphrase), the new one comes in
    assert_eq!(call(&mut l, a, OLD, t), Err(1010));
    let c: SocketAddr = "10.0.0.4:5000".parse().unwrap();
    assert!(call(&mut l, c, NEW, t).is_ok() && l.count() == 1);
}
/// The address that the person gives to a program has the new passphrase, and the stream goes on at its port.
#[test]
fn the_address_has_the_new_passphrase() {
    let s = Srt::start(&[IpAddr::from([127, 0, 0, 1])], 0, 120).unwrap();
    let pass = |s: &Srt| s.urls()[0].split("passphrase=").nth(1).unwrap().to_string();
    let (was, port) = (pass(&s), s.urls()[0].split(':').nth(2).unwrap().split('?').next().unwrap().to_string());
    s.renew();
    let now = pass(&s);
    assert!(now != was && now.len() == 16, "{was} → {now}");
    assert!(s.urls()[0].contains(&format!(":{port}?")), "{}", s.urls()[0]);
}
