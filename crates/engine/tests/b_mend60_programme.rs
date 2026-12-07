//! play-ndi ("Send program as an NDI or SRT source"): the programme goes out whatever the window shows. Nobody drew the timeline yet; the viewer shows the source side, or
//! the window is hidden, while the timeline plays or is edited; a tool of the window showed something in its place. A caller written after the draft
//! (draft-sharabayko-srt-01) calls on 127.0.0.1. No picture is coded (the lock of tests: no encoder); which picture the stream took is asked of it.
use pn_base::sys::{self, cipher};
use pn_base::*;
use pn_engine::Engine;
use pn_engine::live::{Kind, Plan};
use pn_engine::playback::ViewSettings;
use pn_gpu::{bytes_per_pixel, gpu};
use pn_model::*;
use std::net::UdpSocket;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
fn solid(id: Id, v: f32) -> Arc<Clip> {
    let s = schemas::generator("solid").unwrap();
    let mut c = Clip { id, kind: ClipKind::Generator, generator: "solid".into(), start: Time::ZERO, dur: R.from_frame(500), ..Default::default() };
    c.gen_params.set(s, s.defs[0].id, [v, v, v, 1.0], None).unwrap();
    Arc::new(c)
}
fn timeline(p: &mut Project, v: f32, (w, h): (u32, u32)) -> Id {
    let track = Track { id: p.new_id(), clips: vec![solid(p.new_id(), v)], ..Default::default() };
    p.add_sequence(Sequence { rate: R, width: w, height: h, video: vec![Arc::new(track)], ..Default::default() })
}
/// The cut (a fifth), another one that stands upright (a half), and what the source side shows (four fifths).
fn engine() -> (Arc<Engine>, [Id; 3]) {
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
    let ids = [timeline(&mut p, 0.2, (640, 360)), timeline(&mut p, 0.5, (360, 640)), timeline(&mut p, 0.8, (640, 360))];
    p.active_sequence = ids[0];
    let e = Engine::with(Document::new(p));
    e.source.set_sequence(ids[2]);
    e.source.set_view(ViewSettings { w: 640, h: 360, ..e.source.view() });
    (e, ids)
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
/// Somebody looks by SRT, until it is dropped.
struct Looks(Arc<Engine>, #[allow(dead_code)] UdpSocket);
fn looks(e: &Arc<Engine>) -> Looks {
    e.live.start(Kind::Srt, Plan { height: 720, network: false, ..Plan::default() }).unwrap();
    let s = call(&e.live.status()[0].urls[0]);
    Looks(e.clone(), s)
}
impl Drop for Looks {
    fn drop(&mut self) {
        self.0.live.stop(None);
    }
}
/// A window that shows the source side alone, at every refresh, until it is dropped.
struct Window(Arc<AtomicBool>, Option<std::thread::JoinHandle<()>>);
fn source_side(e: &Arc<Engine>) -> Window {
    let (e, on) = (e.clone(), Arc::new(AtomicBool::new(true)));
    let o = on.clone();
    Window(on, Some(std::thread::spawn(move || {
        while o.load(Acquire) {
            let _ = e.source.current();
            std::thread::sleep(Duration::from_micros(16_667))
        }
    })))
}
impl Drop for Window {
    fn drop(&mut self) {
        self.0.store(false, Release);
        let _ = self.1.take().map(|t| t.join());
    }
}
/// What the stream took last: of which timeline, how bright (0 to 1), how large. None: nothing yet, or another one is there meanwhile.
fn took(e: &Engine) -> Option<(Id, f32, (u32, u32))> {
    let n = e.live.status()[0].picture;
    let f = e.playback.on_screen().filter(|f| f.serial == n && f.complete)?;
    let (t, q) = (f.tex.clone(), &gpu().background);
    let (w, h) = (t.width(), t.height());
    let n = (w * h) as usize * bytes_per_pixel(t.format());
    let b = q.buffer(n);
    let mut cmd = q.cmd("test");
    cmd.copy_to_buffer(&t, &b);
    cmd.commit().wait().unwrap();
    // (half floats; the one in the middle)
    let x = b.read::<u16>(0, n / 2)[((h / 2 * w + w / 2) * 4) as usize] as u32;
    let v = if x >> 10 == 0 { 0.0 } else { (1.0 + (x & 1023) as f32 / 1024.0) * 2f32.powi((x >> 10 & 31) as i32 - 15) };
    Some((f.seq, v, (w, h)))
}
/// The stream takes this within 20 s. `bright`: as the solid says it (sRGB); the picture is of gamma 2.4.
fn goes_out(e: &Engine, what: &str, seq: Id, bright: f32) -> (u32, u32) {
    let light = if bright <= 0.04045 { bright / 12.92 } else { ((bright + 0.055) / 1.055).powf(2.4) };
    let bright = light.powf(1.0 / 2.4);
    let (end, mut last) = (Instant::now() + Duration::from_secs(20), None);
    while Instant::now() < end {
        last = took(e).or(last);
        if let Some((s, v, wh)) = last
            && s == seq
            && (v - bright).abs() < 0.02
        {
            return wh;
        }
        std::thread::sleep(Duration::from_millis(20))
    }
    panic!("{what}: {last:?} goes out (timeline, how bright, size), not {seq} of {bright}")
}
/// How many pictures of the timeline the stream takes within 2.4 s of playing (60 frames).
fn pictures(e: &Engine) -> usize {
    let (end, mut seen) = (Instant::now() + Duration::from_millis(2400), std::collections::BTreeSet::new());
    while Instant::now() < end {
        seen.insert(e.live.status()[0].picture);
        std::thread::sleep(Duration::from_millis(4))
    }
    seen.len()
}
#[test]
fn a_timeline_that_no_window_ever_showed_goes_out() {
    let (e, ids) = engine();
    let (_w, _l) = (source_side(&e), looks(&e));
    // as large as it is sent, no larger than it is
    assert_eq!(goes_out(&e, "never drawn", ids[0], 0.2), (640, 360));
    // another one, of another shape, while no window shows it
    e.playback.set_sequence(ids[1]);
    assert_eq!(goes_out(&e, "another timeline", ids[1], 0.5), (360, 640));
}
#[test]
fn an_edit_goes_out_while_the_window_shows_the_source_side() {
    for drawn in [false, true] {
        let (e, ids) = engine();
        if drawn {
            e.playback.set_view(ViewSettings { w: 320, h: 180, ..e.playback.view() });
            e.playback.left_window()
        }
        let (_w, _l) = (source_side(&e), looks(&e));
        goes_out(&e, "before", ids[0], 0.2);
        e.doc.edit("Edit", "", |p| {
            let q = p.seq_mut(ids[0])?;
            let t = Arc::make_mut(&mut q.video[0]);
            t.clips[0] = solid(t.clips[0].id, 0.6);
            Ok(())
        })
        .unwrap();
        goes_out(&e, "after the edit", ids[0], 0.6);
        // and where the playhead is put
        e.playback.seek(R.from_frame(600), false);
        goes_out(&e, "behind the last clip", ids[0], 0.0);
    }
}
/// The timeline plays (a key, an agent) and the window shows the source side, or is hidden: the programme goes on at its rate. (It had five pictures a second.)
#[test]
fn the_programme_plays_on_whatever_the_window_shows() {
    for how in ["the source side", "hidden"] {
        let (e, ids) = engine();
        e.playback.set_view(ViewSettings { w: 640, h: 360, ..e.playback.view() });
        let _w = (how == "the source side").then(|| {
            e.playback.left_window();
            source_side(&e)
        });
        let _l = looks(&e);
        goes_out(&e, how, ids[0], 0.2);
        e.playback.play(1.0);
        let n = pictures(&e);
        assert!(e.playback.is_playing());
        e.playback.pause();
        assert!(n >= 45, "{how}: {n} pictures of 60 went out")
    }
}
/// What a tool of the window showed in the place of the timeline (a clip alone, a key, a photo without its crop) is not the programme when the window shows something else;
/// and a window that shows the timeline again has it as it says, while somebody looks by SRT.
#[test]
fn what_a_tool_showed_is_not_the_programme() {
    let (e, ids) = engine();
    let window = ViewSettings { w: 320, h: 180, only: Some(9999), ..e.playback.view() };
    e.playback.set_view(window.clone());
    let _l = looks(&e);
    goes_out(&e, "a clip alone, in the window", ids[0], 0.0);
    e.playback.left_window();
    assert_eq!(goes_out(&e, "no window shows it", ids[0], 0.2), (640, 360));
    assert!(!e.playback.in_window());
    e.playback.set_view(window);
    assert!(e.playback.in_window());
    assert_eq!(goes_out(&e, "in the window again", ids[0], 0.0), (320, 180));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!((e.playback.view().w, e.playback.view().only), (320, Some(9999)), "the window says how it is shown")
}
