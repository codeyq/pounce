//! play-ndi ("Send program as an NDI or SRT source"): SRT sends the programme, the timeline, whatever the source side of the viewer plays. A caller written
//! after the draft (draft-sharabayko-srt-01) calls on 127.0.0.1. No picture is coded here (the lock of tests: no encoder); what the stream takes its pictures
//! from is what it says it shows.
use pn_base::sys::{self, cipher};
use pn_base::*;
use pn_engine::Engine;
use pn_engine::live::{Kind, Plan, Side};
use pn_engine::playback::ViewSettings;
use pn_model::*;
use std::net::UdpSocket;
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
fn timeline(p: &mut Project, v: f32) -> Id {
    let s = schemas::generator("solid").unwrap();
    let mut c = Clip {
        id: p.new_id(),
        kind: ClipKind::Generator,
        generator: "solid".into(),
        start: Time::ZERO,
        dur: R.from_frame(250),
        ..Default::default()
    };
    c.gen_params.set(s, s.defs[0].id, [v, v, v, 1.0], None).unwrap();
    let track = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    p.add_sequence(Sequence { rate: R, width: 640, height: 360, video: vec![Arc::new(track)], ..Default::default() })
}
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
/// Calls with the passphrase of the address, and stays.
fn call(url: &str) -> UdpSocket {
    let at = url.trim_start_matches("srt://").split('?').next().unwrap().to_string();
    let pass = url.split("passphrase=").nth(1).unwrap();
    let s = UdpSocket::bind("127.0.0.1:0").unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.connect(&at).unwrap();
    let mut b = [0u8; 2048];
    s.send(&packet(0, 0, 0, &[4, 2, 1000, 1500, 8192, 1, 7, 0, 0, 0, 0, 0])).unwrap();
    let n = s.recv(&mut b).unwrap();
    let (id, cookie) = (be(&b[..n], 40), be(&b[..n], 44));
    let (key, salt) = (sys::unguessable::<16>().to_vec(), sys::unguessable::<16>());
    let kek = cipher::key_of(pass.as_bytes(), &salt[8..], 2048, 16).unwrap();
    let mut c = packet(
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
    c.extend(salt);
    c.extend(cipher::wrap(&kek, &key).unwrap());
    s.send(&c).unwrap();
    // (what comes first may be the stream's clock already)
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let n = s.recv(&mut b).unwrap();
        if be(&b[..n], 0) == 0x8000_0000 && be(&b[..n], 36) == u32::MAX {
            return s;
        }
        assert!(Instant::now() < end, "no answer to the call");
    }
}
#[test]
fn srt_sends_the_timeline_while_the_source_side_plays() {
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
    let (cut, other) = (timeline(&mut p, 0.2), timeline(&mut p, 0.8));
    p.active_sequence = cut;
    let e = Engine::with(Document::new(p));
    e.playback.set_sequence(cut);
    e.source.set_sequence(other);
    for pb in [&e.playback, &e.source] {
        pb.set_view(ViewSettings { w: 640, h: 360, ..pb.view() });
    }
    e.live.start(Kind::Srt, Plan { height: 720, network: false, ..Plan::default() }).unwrap();
    let url = e.live.status()[0].urls[0].clone();
    let _caller = call(&url);
    // the window, both sides of the viewer, at every refresh; the source side plays
    let e2 = e.clone();
    let window = std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            let _ = (e2.playback.current(), e2.source.current());
            std::thread::sleep(Duration::from_micros(16_667))
        }
    });
    e.source.play(1.0);
    let end = Instant::now() + Duration::from_millis(2500);
    let mut seen = vec![];
    while Instant::now() < end {
        let st = e.live.status()[0].clone();
        if e.source.is_playing() && e.live.watched() == 1 {
            seen.push(st.shows)
        }
        std::thread::sleep(Duration::from_millis(50))
    }
    e.source.pause();
    window.join().unwrap();
    e.live.stop(None);
    assert!(seen.len() > 10, "it was not looked at while the source side played ({} times)", seen.len());
    assert!(seen.iter().skip(4).all(|s| *s == Side::Timeline), "SRT shows the source side: {seen:?}");
}
