//! `play-scrub`: what a drag of the playhead shows is the frame where it stands, read out of the picture that is shown (its number is drawn into every frame
//! of the footage), and it comes before the places that were passed. Footage by a software encoder, made once.
use parking_lot::Mutex;
use pn_base::*;
use pn_engine::Engine;
use pn_engine::cache::{From, Mode, Settings};
use pn_engine::playback::*;
use pn_model::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

static ONE: Mutex<()> = Mutex::new(());
const FRAMES: i64 = 500;

/// 500 frames, one group of pictures of at most 250, the number of each as ten bars (dark or light), over the whole picture. None: there is no ffmpeg here.
fn footage(w: u32, h: u32, rate: &str, codec: &str) -> Option<PathBuf> {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/scrub");
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join(format!("ids-{codec}-{w}x{h}-{}.mp4", rate.replace('/', "-")));
    if f.is_file() {
        return Some(f);
    }
    let made = d.join(format!("{}-{}", std::process::id(), f.file_name().unwrap().to_string_lossy()));
    // drawn small, with a grain of its own in every frame, so that frames are not cheap
    let from = format!("nullsrc=s=160x90:r={rate},format=yuv420p10le,geq=lum='if(gt(bitand(N\\,pow(2\\,floor(X/16)))\\,0)\\,680\\,240)+20*random(1)':cb=512:cr=512,scale={w}:{h}:flags=neighbor");
    let mut a = vec!["-y".to_string(), "-v".into(), "error".into(), "-f".into(), "lavfi".into(), "-i".into(), from, "-frames:v".into(), FRAMES.to_string(), "-threads".into(), "4".into()];
    let more: &[&str] = if codec == "hevc10" {
        &["-c:v", "libx265", "-preset", "ultrafast", "-crf", "20", "-tag:v", "hvc1", "-x265-params", "log-level=error:keyint=250:min-keyint=250:scenecut=0:pools=4"]
    } else {
        &["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-g", "250", "-bf", "2", "-sc_threshold", "0", "-pix_fmt", "yuv420p"]
    };
    a.extend(more.iter().map(|s| s.to_string()));
    a.extend(["-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"].map(String::from));
    a.push(made.to_string_lossy().into());
    match std::process::Command::new("ffmpeg").args(&a).output() {
        Ok(o) => {
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            std::fs::rename(&made, &f).unwrap();
            Some(f)
        }
        Err(_) => {
            pn_base::skips::missing("ffmpeg");
            None
        }
    }
}
/// The number that is drawn into a picture.
fn id(f: &ViewerFrame) -> i64 {
    let i = pn_render::output::read_image(&pn_gpu::gpu().background, &f.tex, &f.out_space).unwrap();
    let (w, h) = (i.w as usize, i.h as usize);
    (0..10).map(|b| if i.px[h / 2 * w + (b * 2 + 1) * w / 20][1] > 0.45 { 1 << b } else { 0 }).sum()
}
/// The whole of the footage on a timeline, graded by `nodes` nodes that leave the bars bars.
fn engine(f: &Path, w: u32, h: u32, nodes: usize) -> Arc<Engine> {
    let mut p = Project { uuid: new_uuid(), ..Default::default() };
    let mut m = pn_engine::import::item(f).unwrap();
    m.id = p.new_id();
    let (media, rate) = (m.id, m.info.video[0].rate);
    p.media.insert(media, Arc::new(m));
    let mut c = Clip { id: p.new_id(), media, dur: rate.from_frame(FRAMES), ..Default::default() };
    let (mut g, mut last) = (Grade::default(), 0);
    for k in 0..nodes {
        let mut n = Node { id: p.new_id(), inputs: vec![last], ..Default::default() };
        n.params.set_f(schemas::node(), "exposure", if k % 2 == 0 { 0.1 } else { -0.1 }).unwrap();
        n.params.set_f(schemas::node(), "saturation", 1.05).unwrap();
        n.params.set_f(schemas::node(), "contrast", 1.03).unwrap();
        n.curves.y = vec![[0.0, 0.0], [0.3, 0.29], [0.6, 0.61], [1.0, 1.0]];
        n.curves.hue_sat = vec![[0.1, 0.55], [0.5, 0.48], [0.8, 0.52]];
        last = n.id;
        g.nodes.push(n);
    }
    if nodes > 0 {
        g.output = last;
        c.grade = Some(Arc::new(g));
    }
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { rate, width: w, height: h, video: vec![Arc::new(t)], ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.background.pretend(Some((0, false, false)));
    e.cache.pretend(|s| *s = Settings { mode: Mode::Off, ..Default::default() });
    e
}
/// The picture of `n`, as soon as it is shown; how long it took.
fn shown(pb: &Arc<Playback>, n: i64, t: Instant) -> (Arc<ViewerFrame>, Duration) {
    loop {
        if let Some(f) = pb.current().filter(|f| f.frame == n && f.complete) {
            return (f, t.elapsed());
        }
        assert!(t.elapsed() < Duration::from_secs(60), "frame {n} never came: {:?}", pb.error());
        std::thread::sleep(Duration::from_micros(300));
    }
}
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: i64) -> i64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n as u64) as i64
    }
}
/// Places by chance, places beside each other, forwards and backwards: what is shown is the frame that was asked for, as the picture itself says.
#[test]
fn the_picture_is_the_frame_where_the_playhead_stands() {
    let _one = ONE.lock();
    for (codec, rate) in [("h264", "25"), ("hevc10", "30000/1001")] {
        let Some(f) = footage(640, 360, rate, codec) else { return };
        let e = engine(&f, 640, 360, 2);
        let pb = &e.playback;
        pb.set_view(ViewSettings { w: 640, h: 360, ..ViewSettings::default() });
        let r = e.active().unwrap().rate;
        let mut g = Rng(3);
        let mut places: Vec<i64> = (0..40).map(|_| g.below(FRAMES)).collect();
        // the edges of groups and of the footage, and a slow hand
        places.extend([0, 249, 250, 251, FRAMES - 1, 0]);
        places.extend(300..312);
        places.extend((80..92).rev());
        for n in places {
            // any moment of a frame is that frame
            let t = r.from_frame(n) + Time(r.frame_dur().0 * g.below(1000) / 1000);
            pb.seek(t, false);
            let (x, _) = shown(pb, n, Instant::now());
            assert_eq!(id(&x), n, "{codec}: asked for {n}, the picture says {}", id(&x));
        }
        e.shutdown(false);
    }
}
/// A drag that is faster than the decoder: the last place comes before those that were passed, and none of them is shown behind it.
#[test]
fn the_last_place_of_a_drag_comes_first() {
    let _one = ONE.lock();
    let Some(f) = footage(1920, 1080, "25", "hevc10") else { return };
    let e = engine(&f, 640, 360, 2);
    let pb = &e.playback;
    pb.set_view(ViewSettings { w: 640, h: 360, ..ViewSettings::default() });
    let r = e.active().unwrap().rate;
    let mut g = Rng(9);
    // what one place costs here and now: nothing near it is decoded
    let one: Vec<f64> = (0..12)
        .map(|k| {
            let n = 60 + (k * 173) % 400;
            let t = Instant::now();
            pb.seek(r.from_frame(n), false);
            shown(pb, n, t).1.as_secs_f64()
        })
        .collect();
    let cost = { let mut v = one.clone(); v.sort_by(f64::total_cmp); v[6] };
    for round in 0..3 {
        // a hundred places, a few milliseconds apart
        let mut last = 0;
        for _ in 0..100 {
            last = 40 + g.below(FRAMES - 80);
            pb.seek(r.from_frame(last), false);
            std::thread::sleep(Duration::from_millis(3));
        }
        let t = Instant::now();
        let at_rest = pb.current().map(|f| f.frame);
        let mut seen = vec![];
        let came = loop {
            if let Some(f) = pb.current() {
                if seen.last() != Some(&f.frame) {
                    seen.push(f.frame)
                }
                if f.frame == last && f.complete {
                    assert_eq!(id(&f), last);
                    break t.elapsed().as_secs_f64();
                }
            }
            assert!(t.elapsed() < Duration::from_secs(60), "frame {last} never came: {:?}", pb.error());
            std::thread::sleep(Duration::from_micros(300));
        };
        println!("round {round}: one place {:.0} ms, the last of a hundred {:.0} ms, shown on the way {seen:?}", cost * 1e3, came * 1e3);
        // (what is being decoded when it is asked for ends first, a hundred do not)
        assert!(came < 0.25 + 12.0 * cost, "the last place came after {came:.2} s, one costs {cost:.2} s");
        let passed: Vec<i64> = seen.iter().copied().filter(|n| *n != last && Some(*n) != at_rest).collect();
        assert!(passed.len() <= 1, "places that were passed were shown after the hand had come to rest: {passed:?}");
        // and it stays
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(400) {
            assert_eq!(pb.current().map(|f| f.frame), Some(last), "the picture went back to a place that was passed");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    e.shutdown(false);
}
/// The criterion, on a quiet Mac : 500 random seeks on long-GOP 4K with a grade, 95 of 100 below 50 ms, and every picture is its frame.
#[test]
#[ignore = "measures time: a quiet Mac"]
fn five_hundred_seeks_of_4k() {
    let _one = ONE.lock();
    let Some(f) = footage(3840, 2160, "60", "hevc10") else { return };
    let e = engine(&f, 3840, 2160, 4);
    let pb = &e.playback;
    pb.set_view(ViewSettings { w: 1920, h: 1080, ..ViewSettings::default() });
    let r = e.active().unwrap().rate;
    let mut g = Rng(21);
    let (mut ms, mut last) = (vec![], -1);
    for _ in 0..500 {
        let n = loop {
            let n = g.below(FRAMES);
            if (n - last).abs() > 2 { break n }
        };
        last = n;
        let t = Instant::now();
        pb.seek(r.from_frame(n), false);
        let (x, took) = shown(pb, n, t);
        assert_eq!(id(&x), n, "asked for {n}");
        ms.push(took.as_secs_f64() * 1e3);
    }
    ms.sort_by(f64::total_cmp);
    println!("500 seeks: median {:.1} ms, p95 {:.1} ms, worst {:.1} ms", ms[250], ms[475], ms[499]);
    assert!(ms[475] < 50.0, "p95 {:.1} ms", ms[475]);
    e.shutdown(false);
}
/// `play-frame-cache`, on a quiet Mac: at real speed the second pass of a loop comes from memory, all of it.
#[test]
#[ignore = "measures time: a quiet Mac"]
fn the_second_pass_at_real_speed_is_kept() {
    let _one = ONE.lock();
    let Some(f) = footage(1920, 1080, "25", "hevc10") else { return };
    let e = engine(&f, 1920, 1080, 4);
    let pb = &e.playback;
    pb.set_view(ViewSettings { w: 1920, h: 1080, ..ViewSettings::default() });
    let r = e.active().unwrap().rate;
    // (the marks of a loop of two seconds)
    let id = e.active().unwrap().id;
    e.doc.edit("test", "loop", |p| {
        let q = p.seq_mut(id)?;
        (q.mark_in, q.mark_out) = (Some(r.from_frame(100)), Some(r.from_frame(150)));
        Ok(())
    }).unwrap();
    pb.seek(r.from_frame(100), false);
    shown(pb, 100, Instant::now());
    // rest: files are kept only when they are at rest
    std::thread::sleep(Duration::from_secs(3));
    pb.set_loop(true);
    pb.play(1.0);
    let (t, mut last, mut passes, mut kept, mut seen, mut drawn) = (Instant::now(), -1, 0, [0usize; 4], [0usize; 4], vec![]);
    while passes < 4 && t.elapsed() < Duration::from_secs(30) {
        if let Some(f) = pb.current().filter(|f| f.frame != last && f.complete) {
            if f.frame < last {
                passes += 1;
            }
            last = f.frame;
            if passes < 4 {
                seen[passes] += 1;
                kept[passes] += usize::from(f.kept == Some(From::Memory));
                if passes == 1 && f.kept.is_none() {
                    drawn.push(f.frame)
                }
            }
        }
        std::thread::sleep(Duration::from_micros(500));
    }
    pb.pause();
    println!("pictures seen in each pass {seen:?}, of them from memory {kept:?}; drawn in the second {drawn:?}");
    assert!(seen[1] >= 49 && kept[1] == seen[1], "second pass: {} of {}", kept[1], seen[1]);
    e.shutdown(false);
}
/// `play-perf-mode`, on a quiet Mac: a timeline of 24p that the GPU cannot draw in time holds its rate all the same, with fewer pixels, as the viewer asks
/// the player for them (`Adaptive`).
#[test]
#[ignore = "measures time: a quiet Mac"]
fn an_overloaded_timeline_of_24p_holds_its_rate() {
    let _one = ONE.lock();
    let Some(f) = footage(3840, 2160, "24", "hevc10") else { return };
    // (so many nodes that a picture takes longer than a frame, whatever this Mac is)
    let mut nodes = 48;
    loop {
        let e = engine(&f, 3840, 2160, nodes);
        let pb = &e.playback;
        let full = ViewSettings { w: 3840, h: 2160, ..ViewSettings::default() };
        pb.set_view(full.clone());
        pb.seek(Time::ZERO, false);
        shown(pb, 0, Instant::now());
        // the specialised shader is there
        std::thread::sleep(Duration::from_secs(6));
        pb.play(1.0);
        let (t, mut load, mut last, mut d) = (Instant::now(), pn_engine::adaptive::Adaptive::default(), None, 1);
        let (mut whole, mut held, mut gone) = (vec![], vec![], 0);
        while t.elapsed() < Duration::from_secs(16) {
            let now = t.elapsed().as_secs_f64();
            if let Some(f) = pb.current().filter(|f| Some(f.serial) != last) {
                last = Some(f.serial);
                if d == 1 && now > 1.0 {
                    whole.push(pb.stats().gpu_ms as f64)
                }
                if now >= 11.0 {
                    held.push(now)
                }
            }
            let st = pb.stats();
            let want = load.look(now, st.shown, st.dropped, 24.0);
            if want != d {
                d = want;
                pb.set_view(ViewSettings { w: 3840 / d, h: 2160 / d, ..full.clone() });
            }
            gone = st.dropped;
            std::thread::sleep(Duration::from_millis(4));
        }
        pb.pause();
        whole.sort_by(f64::total_cmp);
        let (cost, fps) = (whole.get(whole.len() / 2).copied().unwrap_or(0.0), held.len().saturating_sub(1) as f64 / (held.last().unwrap_or(&1.0) - held.first().unwrap_or(&0.0)).max(1.0));
        println!("{nodes} nodes: the GPU {cost:.1} ms a picture at full size, {:?} reached; 1/{d} in the end, {fps:.1} of 24 pictures a second; {gone} dropped", load.reached());
        e.shutdown(false);
        if d == 1 && nodes < 400 {
            // not overloaded
            nodes *= 2;
            continue;
        }
        assert!(d > 1 && gone > 0 && load.reached().is_some(), "nothing was too much for it");
        assert!(fps >= 23.9, "{fps:.2}");
        break;
    }
}
/// `play-proxy-res`, on a quiet Mac: in a quarter of the size a picture takes the GPU half the time at most (4K, a grade of eight nodes, at real speed).
#[test]
#[ignore = "measures time: a quiet Mac"]
fn a_quarter_halves_the_time_of_the_gpu() {
    let _one = ONE.lock();
    let Some(f) = footage(3840, 2160, "60", "hevc10") else { return };
    let e = engine(&f, 3840, 2160, 8);
    let pb = &e.playback;
    let r = e.active().unwrap().rate;
    let mut took = vec![];
    for (w, h, fewer) in [(3840, 2160, 1u8), (1920, 1080, 2), (960, 540, 4)] {
        pb.set_view(ViewSettings { w, h, fewer, ..ViewSettings::default() });
        pb.seek(r.from_frame(0), false);
        shown(pb, 0, Instant::now());
        pb.play(1.0);
        let (t, mut v, mut last) = (Instant::now(), vec![], -1);
        while t.elapsed() < Duration::from_secs(5) {
            if let Some(f) = pb.current().filter(|f| f.frame != last) {
                last = f.frame;
                if t.elapsed() > Duration::from_secs(1) {
                    v.push(pb.stats().gpu_ms as f64);
                }
            }
            std::thread::sleep(Duration::from_micros(500));
        }
        pb.pause();
        v.sort_by(f64::total_cmp);
        println!("1/{fewer}: {} pictures, the GPU {:.2} ms (median), {} dropped", v.len(), v[v.len() / 2], pb.stats().dropped);
        took.push(v[v.len() / 2]);
    }
    assert!(took[2] <= took[0] / 2.0, "{took:?}");
    e.shutdown(false);
}
