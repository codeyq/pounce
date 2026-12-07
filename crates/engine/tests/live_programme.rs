//! play-ndi by SRT: a program of others (ffmpeg with libsrt) calls on loopback and gets the programme, each picture with its time; a render of pictures
//! does not hold it up (one that works with the encoder does: `export::tests::what_stands_still_has_nothing_in_the_encoder`). What needs the hardware encoder is run through tools/qa/encoder.py alone.
use pn_base::*;
use pn_engine::Engine;
use pn_engine::export::{ExportSettings, Kind as Export};
use pn_engine::live::{Kind, Plan};
use pn_engine::playback::ViewSettings;
use pn_media::ImageFormat;
use pn_model::*;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
fn engine(secs: i64) -> Arc<Engine> {
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
    let s = schemas::generator("solid").unwrap();
    let clips = (0..secs * 25 / 5)
        .map(|i| {
            let mut c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), start: R.from_frame(i * 5), dur: R.from_frame(5), ..Default::default() };
            let v = (i % 10) as f32 / 9.0;
            c.gen_params.set(s, s.defs[0].id, [v, v, v, 1.0], None).unwrap();
            Arc::new(c)
        })
        .collect();
    let seq = Sequence { rate: R, width: 640, height: 360, video: vec![Arc::new(Track { id: p.new_id(), clips, ..Default::default() })], ..Default::default() };
    p.active_sequence = p.add_sequence(seq);
    let e = Engine::with(Document::new(p));
    e.playback.set_sequence(e.doc.snapshot().active_sequence);
    e.playback.set_view(ViewSettings { w: 640, h: 360, ..e.playback.view() });
    e
}
fn ffmpeg_with_srt() -> bool {
    Command::new("ffmpeg").arg("-protocols").output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).lines().any(|l| l.trim() == "srt"))
}
/// It calls, and says of every picture when it is to be seen and how bright it is.
fn receiver(url: &str, secs: u32) -> (Child, std::thread::JoinHandle<String>) {
    let mut c = Command::new("ffmpeg")
        .args(["-v", "info", "-nostats", "-copyts", "-probesize", "300000", "-analyzeduration", "1500000", "-i", url, "-map", "0:v", "-vf", "showinfo", "-fps_mode", "passthrough", "-f", "null", "-t", &secs.to_string(), "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut e = c.stderr.take().unwrap();
    (c, std::thread::spawn(move || {
        let mut b = vec![];
        let _ = e.read_to_end(&mut b);
        String::from_utf8_lossy(&b).into_owned()
    }))
}
fn end(mut c: Child, r: std::thread::JoinHandle<String>, within: Duration) -> String {
    let until = Instant::now() + within;
    while c.try_wait().unwrap().is_none() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20))
    }
    if c.try_wait().unwrap().is_none() {
        let _ = Command::new("kill").arg(c.id().to_string()).status();
    }
    let _ = c.wait();
    r.join().unwrap()
}
/// The window, at every refresh of the display, for so long.
fn window(e: &Arc<Engine>, secs: f64) -> std::thread::JoinHandle<()> {
    let e = e.clone();
    std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs_f64(secs);
        while Instant::now() < end {
            let _ = e.playback.current();
            std::thread::sleep(Duration::from_micros(16_667))
        }
    })
}
fn times(said: &str) -> Vec<f64> {
    said.lines().filter(|l| l.contains("pts_time:")).filter_map(|l| l.split("pts_time:").nth(1)?.split_whitespace().next()?.parse().ok()).collect()
}
/// A render that has no encoder leaves it to the stream, which asks for it at once (a lock that cannot be had: every attempt at it is an error), and goes on with
/// its clock where it gets none.
#[test]
fn a_render_of_pictures_leaves_the_encoder_to_the_stream() {
    let e = engine(4);
    e.live.start(Kind::Srt, Plan { height: 720, ..Plan::default() }).unwrap();
    let st = e.live.status()[0].clone();
    assert!(st.urls[0].starts_with("srt://127.0.0.1:") && st.urls[0].contains("passphrase="), "{:?}", st.urls);
    if !ffmpeg_with_srt() {
        return eprintln!("not run: this Mac has no ffmpeg with SRT");
    }
    let dir = std::env::temp_dir().join(format!("pn-live-render-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // pictures that need no encoder, slowly
    let set = ExportSettings { kind: Export::ImageSequence, image_format: ImageFormat::Tiff16, width: 3840, height: 2160, ..Default::default() };
    let id = e.exporter.add(0, dir.join("f.tif").to_str().unwrap(), set, None).unwrap();
    let w = window(&e, 4.0);
    let (c, r) = receiver(&st.urls[0], 3);
    let until = Instant::now() + Duration::from_secs(5);
    while e.live.watched() == 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10))
    }
    e.playback.play(1.0);
    std::thread::sleep(Duration::from_millis(1500));
    let now = e.live.status()[0].clone();
    let running = e.exporter.current().is_some();
    e.exporter.cancel(id);
    let _ = e.exporter.wait(id, Duration::from_secs(30));
    w.join().unwrap();
    e.live.stop(None);
    let said = end(c, r, Duration::from_secs(10));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(running, "the render was over before it was looked at");
    assert_eq!(e.live.watched(), 0);
    assert!(!now.waits && (now.sessions > 0 || now.error.contains("POUNCE_ENCODER_LOCK")), "{now:?}");
    assert!(said.contains("Input #0, mpegts"), "the stream went on with its clock: {said}");
}
/// The programme as a program of others sees it: pictures at the rate of the timeline, each with its time.
#[test]
#[ignore = "the hardware encoder: tools/qa/encoder.py"]
fn the_programme_goes_out_with_its_times() {
    if !ffmpeg_with_srt() {
        return eprintln!("not run: this Mac has no ffmpeg with SRT");
    }
    let e = engine(6);
    e.live.start(Kind::Srt, Plan { height: 720, network: false, name: "Cut 3 · 第三版".into(), ..Plan::default() }).unwrap();
    let url = e.live.status()[0].urls[0].clone();
    let w = window(&e, 5.0);
    let (c, r) = receiver(&url, 4);
    let until = Instant::now() + Duration::from_secs(5);
    while e.live.watched() == 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10))
    }
    e.playback.play(1.0);
    w.join().unwrap();
    let st = e.live.status()[0].clone();
    e.live.stop(None);
    let said = end(c, r, Duration::from_secs(15));
    assert!(st.error.is_empty(), "{}", st.error);
    assert_eq!(st.sessions, 1, "one session of the encoder");
    let t = times(&said);
    assert!(t.len() > 50, "{} pictures: {said}", t.len());
    // a constant rate: every picture 40 ms after the one before, none twice, nearly none left out
    let steps: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).collect();
    eprintln!("{} pictures, steps {:?}", t.len(), steps.iter().map(|d| (d * 1e4).round() / 10.0).collect::<Vec<_>>());
    let off = steps.iter().filter(|d| (**d - 0.04).abs() > 0.0005).count();
    assert!(off * 20 <= steps.len() && steps.iter().all(|d| *d > 0.0395), "{steps:?}");
    assert!(said.contains("h264") && said.contains("aac") && said.contains("Cut 3 · 第三版"), "{said}");
}
