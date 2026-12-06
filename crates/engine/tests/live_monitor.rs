//! play-remote-monitor: the viewer, with its sound, in a browser of the same network, through TLS. Here the browser is curl and a VP9 decoder of the processor, on
//! loopback; no device is opened (the silent clock).
use filmcraft_vp9 as vp9;
use pn_audio::device::host_time_ns;
use pn_base::*;
use pn_engine::Engine;
use pn_engine::live::{Kind, Plan};
use pn_engine::playback::ViewSettings;
use pn_model::*;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
/// Greys of a picture, one after the other, each so many frames.
const GREYS: i64 = 12;
const EACH: i64 = 4;
fn grey(k: i64) -> f32 {
    k as f32 / (GREYS - 1) as f32
}
fn solid(p: &mut Project, at: i64, frames: i64, v: f32) -> Arc<Clip> {
    let mut c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), start: R.from_frame(at), dur: R.from_frame(frames), ..Default::default() };
    let s = schemas::generator("solid").unwrap();
    c.gen_params.set(s, s.defs[0].id, [v, v, v, 1.0], None).unwrap();
    Arc::new(c)
}
/// `sound`: a tone from that frame on, and the picture white from there.
fn engine(frames: i64, sound: Option<i64>) -> Arc<Engine> {
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
    let mut clips: Vec<Arc<Clip>> = match sound {
        None => (0..frames / EACH).map(|i| solid(&mut p, i * EACH, EACH, grey(i % GREYS))).collect(),
        Some(at) => vec![solid(&mut p, 0, at, 0.0), solid(&mut p, at, frames - at, 1.0)],
    };
    clips.sort_by_key(|c| c.start);
    let mut s = Sequence { rate: R, width: 640, height: 360, video: vec![Arc::new(Track { id: p.new_id(), clips, ..Default::default() })], ..Default::default() };
    if let Some(at) = sound {
        let t = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "tone".into(), start: R.from_frame(at), dur: R.from_frame(frames - at), ..Default::default() };
        s.audio = vec![Arc::new(Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(t)], ..Default::default() })]
    }
    p.active_sequence = p.add_sequence(s);
    let e = Engine::with(Document::new(p));
    e.playback.set_sequence(e.doc.snapshot().active_sequence);
    e.playback.set_view(ViewSettings { w: 640, h: 360, ..e.playback.view() });
    e
}
/// What the page gets: kind, does it stand alone, when, what; and when it came (host time).
type Got = Vec<(u8, bool, u64, Vec<u8>, u64)>;
struct Browser {
    jar: std::path::PathBuf,
    curl: Option<Child>,
    read: Option<std::thread::JoinHandle<Got>>,
}
impl Browser {
    fn curl(url: &str) -> Command {
        let mut c = Command::new("/usr/bin/curl");
        c.args(["-sk", "--http1.1", "--max-time", "30", url]).stdin(Stdio::null()).stderr(Stdio::null());
        c
    }
    /// Types the code, and looks.
    fn open(e: &Engine, code: &str) -> Browser {
        let st = e.live.status();
        let url = st[0].urls[0].clone();
        let jar = std::env::temp_dir().join(format!("pn-live-jar-{}-{}", std::process::id(), host_time_ns()));
        let origin = format!("Origin: {}", url.trim_end_matches('/'));
        let o = Self::curl(&format!("{url}enter")).args(["-o", "/dev/null", "-w", "%{http_code}", "-c", jar.to_str().unwrap(), "-H", &origin, "--data-binary", code]).output().unwrap();
        let status = String::from_utf8_lossy(&o.stdout).to_string();
        if status != "204" {
            let _ = std::fs::remove_file(&jar);
            return Browser { jar, curl: None, read: Some(std::thread::spawn(move || vec![(0, false, status.parse().unwrap_or(0), vec![], 0)])) };
        }
        let mut c = Self::curl(&format!("{url}live")).args(["-N", "-b", jar.to_str().unwrap()]).stdout(Stdio::piped()).spawn().unwrap();
        let mut out = c.stdout.take().unwrap();
        let read = std::thread::spawn(move || {
            let mut got = vec![];
            let mut head = [0u8; 16];
            while out.read_exact(&mut head).is_ok() {
                let n = u32::from_be_bytes(head[4..8].try_into().unwrap()) as usize;
                let mut d = vec![0; n];
                if out.read_exact(&mut d).is_err() {
                    break;
                }
                got.push((head[0], head[1] == 1, u64::from_be_bytes(head[8..16].try_into().unwrap()), d, host_time_ns()))
            }
            got
        });
        Browser { jar, curl: Some(c), read: Some(read) }
    }
    fn close(mut self) -> Got {
        let end = Instant::now() + Duration::from_secs(10);
        if let Some(c) = &mut self.curl {
            while c.try_wait().unwrap().is_none() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(20))
            }
            if c.try_wait().unwrap().is_none() {
                let _ = c.kill();
            }
            let _ = c.wait();
        }
        let _ = std::fs::remove_file(&self.jar);
        self.read.take().unwrap().join().unwrap()
    }
}
/// The window: it asks for the picture at every refresh of the display, and says when each frame was there first.
fn window(e: &Arc<Engine>, secs: f64) -> std::thread::JoinHandle<Vec<(i64, u64)>> {
    let e = e.clone();
    std::thread::spawn(move || {
        let (end, mut seen) = (Instant::now() + Duration::from_secs_f64(secs), vec![]);
        let mut last = -1;
        while Instant::now() < end {
            if let Some(f) = e.playback.current()
                && f.frame != last
            {
                last = f.frame;
                seen.push((f.frame, host_time_ns()))
            }
            std::thread::sleep(Duration::from_micros(16_667))
        }
        seen
    })
}
/// Mean of the middle of the luma of every picture, as it is decoded, with the time at which it came and when it is seen. (With threads of its own
/// the decoder gives a picture out of a later call: the picture has the time of its own part, `pts`, and came when that part came.)
fn decoded(got: &Got) -> Vec<(f64, u64, u64)> {
    let mut d: Option<vp9::Decoder> = None;
    let mut came_at = std::collections::HashMap::new();
    let mut out = vec![];
    let mut look = |pictures: Vec<vp9::Picture>, came_at: &std::collections::HashMap<i64, u64>| {
        for p in pictures {
            let vp9::Plane::U8(y) = &p.y else { panic!() };
            let (w, h) = (p.width as usize, p.height as usize);
            let mut sum = 0.0;
            for r in h / 4..3 * h / 4 {
                sum += y[r * p.y_stride + w / 4..r * p.y_stride + 3 * w / 4].iter().map(|v| *v as f64).sum::<f64>()
            }
            out.push((sum / (w / 2 * (h / 2)) as f64, came_at[&p.pts], p.pts as u64))
        }
    };
    for (kind, _, at, data, came) in got {
        match kind {
            0 if !data.is_empty() => {
                if let Some(mut d) = d.take() {
                    look(d.flush(), &came_at)
                }
                d = Some(vp9::Decoder::with_threads(2))
            }
            1 => {
                came_at.entry(*at as i64).or_insert(*came);
                look(d.as_mut().expect("a head first").decode(data, *at as i64).unwrap(), &came_at)
            }
            _ => {}
        }
    }
    if let Some(mut d) = d {
        look(d.flush(), &came_at)
    }
    out
}
#[test]
fn the_viewer_is_seen_elsewhere_within_300_ms() {
    let frames = 6 * R.fps() as i64;
    let e = engine(frames, None);
    e.live.start(Kind::Monitor, Plan { height: 720, ..Plan::default() }).unwrap();
    let st = &e.live.status()[0];
    assert!(st.urls.len() == 1 && st.urls[0].starts_with("https://127.0.0.1:"), "a test listens on this Mac alone: {:?}", st.urls);
    assert_eq!(st.fingerprint.len(), 95);
    let b = Browser::open(&e, &st.code.to_lowercase());
    let w = window(&e, 5.0);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(e.live.watched(), 1);
    e.playback.play(1.0);
    let seen = w.join().unwrap();
    e.playback.pause();
    assert!(e.live.stop(Some(Kind::Monitor)) && !e.live.on());
    let got = b.close();
    let pictures = decoded(&got);
    assert!(seen.len() > 80, "the window saw {} frames", seen.len());
    assert!(pictures.len() > 60, "{} pictures came", pictures.len());
    let mut late = vec![];
    for (mean, came, _) in &pictures {
        let k = ((mean - 16.0) / 219.0 * (GREYS - 1) as f64).round() as i64;
        // the last time that this grey began to be seen before it came
        let shown = seen.iter().filter(|(f, t)| (f / EACH) % GREYS == k && f % EACH == 0 && t <= came).map(|x| x.1).max();
        if let Some(t) = shown {
            late.push((came - t) as f64 / 1e6)
        }
    }
    // every grey from when the window showed it first to when the first picture of it came
    let played = seen.iter().find(|x| x.0 > 0).map_or(0, |x| x.1);
    let mut late = vec![];
    for (f, t) in seen.iter().filter(|(f, t)| f % EACH == 0 && *t >= played) {
        let k = (f / EACH) % GREYS;
        let first = pictures.iter().find(|(mean, came, _)| ((mean - 16.0) / 219.0 * (GREYS - 1) as f64).round() as i64 == k && came >= t);
        if let Some((_, came, _)) = first.filter(|p| p.1 - t < 1_500_000_000) {
            late.push((came - t) as f64 / 1e6)
        }
    }
    eprintln!("in order: {:?}", late.iter().map(|x| *x as i64).collect::<Vec<_>>());
    late.sort_by(f64::total_cmp);
    // (the page shows it at its next refresh)
    let most = late.last().copied().unwrap_or(f64::MAX) + 1000.0 / 60.0;
    eprintln!("{} greys came; glass to glass {:.0} ms in the middle, {:.0} at most", late.len(), late[late.len() / 2] + 1000.0 / 60.0, most);
    assert!(late.len() >= 12, "{late:?}");
    assert!(most < 300.0, "{late:?}");
}
#[test]
fn the_sound_comes_with_its_picture() {
    let frames = 4 * R.fps() as i64;
    let at = 50;
    let e = engine(frames, Some(at));
    e.live.start(Kind::Monitor, Plan { height: 720, network: false, ..Plan::default() }).unwrap();
    let b = Browser::open(&e, &e.live.status()[0].code);
    let w = window(&e, 3.4);
    std::thread::sleep(Duration::from_millis(300));
    e.playback.play(1.0);
    let _ = w.join().unwrap();
    e.live.stop(None);
    let got = b.close();
    // the first white picture, and the first sample that is heard
    let white = decoded(&got).into_iter().find(|p| p.0 > 200.0).expect("no white picture").2 as f64 / 1e3;
    let mut heard = None;
    for (kind, _, at, d, _) in got.iter().filter(|g| g.0 == 2) {
        let _ = kind;
        if let Some(i) = d.chunks(4).position(|s| i16::from_le_bytes([s[0], s[1]]).abs() > 300) {
            heard = Some(*at as f64 / 1e3 + i as f64 / 48.0);
            break;
        }
    }
    let heard = heard.expect("no sound came");
    eprintln!("white at {white:.1} ms, heard at {heard:.1} ms");
    // (a picture is there for a frame, and seen at the next refresh)
    assert!((white - heard).abs() < 40.0 + 17.0, "white at {white:.1} ms, heard at {heard:.1} ms");
}
#[test]
fn who_has_no_code_sees_nothing() {
    let e = engine(250, None);
    e.live.start(Kind::Monitor, Plan::default()).unwrap();
    // without TLS nothing is answered
    let url = e.live.status()[0].urls[0].replace("https://", "http://");
    let plain = Browser::curl(&url).args(["-o", "/dev/null", "-w", "%{http_code}"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&plain.stdout), "000");
    // while nobody looks nothing is drawn nor coded, also while it plays
    let w = window(&e, 1.0);
    e.playback.play(1.0);
    let got = Browser::open(&e, "BCDF-GHJK").close();
    w.join().unwrap();
    e.playback.pause();
    assert_eq!(e.live.status()[0].pictures, 0);
    assert_eq!(got[0].2, 401);
    let got = Browser::open(&e, "BCDF-GHJK").close();
    assert_eq!(got[0].2, 429, "and the next one waits");
    assert_eq!(e.live.watched(), 0);
    // (from this address the right one too, for 4 s)
    std::thread::sleep(pn_live::gate::pause(2));
    // whoever has it comes in, and is out when it ends
    let b = Browser::open(&e, &e.live.status()[0].code);
    let end = Instant::now() + Duration::from_secs(5);
    while e.live.watched() == 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10))
    }
    assert_eq!(e.live.watched(), 1);
    let t = Instant::now();
    e.live.stop(None);
    b.close();
    assert!(t.elapsed() < Duration::from_secs(3), "it ends at once");
    assert!(e.live.status().is_empty())
}
