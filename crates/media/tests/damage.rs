//! Files that are really damaged, and files that are not (M-4): how long it takes until damage is certain, what is marked, and that nothing else is.
#![cfg(debug_assertions)]
mod common;
use common::*;
use pn_media::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The numbers are those of one file at a time.
static ALONE: Mutex<()> = Mutex::new(());
/// The machine decides how long something takes (these tests run beside everything else): what is judged is how often it was tried.
const TRIES: usize = 12;
struct Patient;
impl Patient {
    fn new() -> Patient {
        inject::set_patience(Some(Duration::from_secs(300)));
        Patient
    }
}
impl Drop for Patient {
    fn drop(&mut self) {
        inject::set_patience(None)
    }
}
const FRAMES: i64 = 150;
fn fixture(name: &str, codec: &[&str]) -> Option<PathBuf> {
    make(&format!("damage_{name}"), |o| {
        let src = source(640, 360, "25", FRAMES as u32);
        run("ffmpeg", &[&["-v", "error", "-y", "-f", "lavfi", "-i", &src][..], codec, &[o]].concat());
    })
}
const CODECS: &[(&str, &[&str])] = &[
    ("h264_8.mp4", &["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-g", "25", "-bf", "2"]),
    ("h264_10.mp4", &["-pix_fmt", "yuv420p10le", "-c:v", "libx264", "-preset", "veryfast", "-g", "25", "-bf", "2"]),
    ("h264_422_10.mov", &["-pix_fmt", "yuv422p10le", "-c:v", "libx264", "-preset", "veryfast", "-g", "25", "-bf", "2"]),
    ("h264_intra.mov", &["-pix_fmt", "yuv422p10le", "-c:v", "libx264", "-preset", "veryfast", "-x264-params", "keyint=1"]),
    (
        "hevc_8.mp4",
        &[
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx265",
            "-preset",
            "ultrafast",
            "-tag:v",
            "hvc1",
            "-x265-params",
            "log-level=error:keyint=25:min-keyint=25:scenecut=0",
        ],
    ),
    (
        "hevc_10.mp4",
        &[
            "-pix_fmt",
            "yuv420p10le",
            "-c:v",
            "libx265",
            "-preset",
            "ultrafast",
            "-tag:v",
            "hvc1",
            "-x265-params",
            "log-level=error:keyint=25:min-keyint=25:scenecut=0",
        ],
    ),
    (
        "hevc_422_10.mp4",
        &[
            "-pix_fmt",
            "yuv422p10le",
            "-c:v",
            "libx265",
            "-preset",
            "ultrafast",
            "-tag:v",
            "hvc1",
            "-x265-params",
            "log-level=error:keyint=25:min-keyint=25:scenecut=0",
        ],
    ),
    ("prores.mov", &["-pix_fmt", "yuv422p10le", "-c:v", "prores_ks", "-profile:v", "2"]),
    ("av1_8.mp4", &["-pix_fmt", "yuv420p", "-c:v", "libsvtav1", "-preset", "10", "-g", "25"]),
    (
        "h264_open.mp4",
        &["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-g", "25", "-bf", "3", "-x264-params", "open-gop=1:scenecut=0"],
    ),
    (
        "hevc_open.mp4",
        &[
            "-pix_fmt",
            "yuv420p10le",
            "-c:v",
            "libx265",
            "-preset",
            "medium",
            "-tag:v",
            "hvc1",
            "-x265-params",
            "log-level=error:keyint=25:min-keyint=25:scenecut=0:bframes=4:open-gop=1",
        ],
    ),
    ("vp9_8.mp4", &["-pix_fmt", "yuv420p", "-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8", "-g", "25", "-b:v", "2M"]),
    ("mjpeg.mov", &["-pix_fmt", "yuvj420p", "-c:v", "mjpeg", "-q:v", "3"]),
    ("mpeg2.mov", &["-pix_fmt", "yuv422p", "-c:v", "mpeg2video", "-b:v", "10M", "-g", "25", "-bf", "2"]),
];
fn picture(f: &VideoFrame) -> u64 {
    f.pb.map_read(0, |d, bpr| {
        let (w, h) = (f.crop[2] as usize, f.crop[3] as usize);
        let bytes = (bpr / f.pb.width().max(1) as usize).max(1) * w;
        (0..h).fold(7u64, |a, y| pn_base::hash64(&d[y * bpr..][..bytes.min(bpr)], a))
    })
    .unwrap()
}
fn one(s: &Arc<dyn VideoSource>, i: i64) -> pn_base::Result<FrameRef> {
    need(&[(s.clone(), i)], &Ask { limit: Duration::from_secs(600), ..Ask::default() }).pop().unwrap()
}
/// How the data is hurt: all of a sample but its first bytes, its middle third (as with lost sectors), a few bits.
const KINDS: [&str; 3] = ["wiped", "zeros", "bits"];
fn hurt(kind: &str, d: &mut [u8]) {
    let n = d.len();
    match kind {
        "wiped" => d[12.min(n)..].iter_mut().enumerate().for_each(|(k, b)| *b = (k * 73 % 251) as u8),
        "zeros" => d[n / 3..n * 2 / 3].fill(0),
        _ => (1..=3).for_each(|k| d[n * k / 4] ^= 0x5a),
    }
}
struct Seen {
    /// Until the first frame of the place was there, in ms, and what the decoders said until then.
    verdict: u128,
    tries: usize,
    marked: Vec<i64>,
    /// Another picture than in the sound file, without a mark.
    wrong: Vec<i64>,
    said: BTreeMap<i32, usize>,
    all: Duration,
}
/// `places`: samples in decoding order.
fn look(p: &Path, good: &[u64], kind: &str, places: &[usize]) -> Seen {
    let q = p.with_file_name(format!("{}-{kind}-{}", std::process::id(), p.file_name().unwrap().to_str().unwrap()));
    let mut d = std::fs::read(p).unwrap();
    let first = {
        let c = pn_demux::open(p).unwrap();
        let t = c.nth(pn_demux::Kind::Video, 0).unwrap();
        for k in places {
            let s = t.samples[*k];
            hurt(kind, &mut d[s.offset as usize..][..s.size as usize]);
        }
        let mut pts: Vec<i64> = t.samples.iter().map(|s| s.pts).collect();
        pts.sort_unstable();
        pts.binary_search(&t.samples[places[0]].pts).unwrap() as i64
    };
    std::fs::write(&q, &d).unwrap();
    cache::clear();
    inject::said();
    let s = open_video(&q, 0, OpenOptions::default()).unwrap();
    // the decoder is there and has what is before the place
    one(&s, 2).unwrap();
    let t = Instant::now();
    one(&s, first).unwrap_or_else(|e| panic!("{kind} {}: {e:#}", p.display()));
    let verdict = t.elapsed().as_millis();
    let before = inject::said();
    // the whole file as a player or a render reads it
    cache::clear();
    drop(s);
    let s = open_video(&q, 0, OpenOptions::default()).unwrap();
    let t = Instant::now();
    let (mut marked, mut wrong) = (vec![], vec![]);
    for i in 0..s.frame_count() {
        s.hint(3, i, 1, 12, 1);
        let f = one(&s, i).unwrap_or_else(|e| panic!("{kind} {} frame {i}: {e:#}", p.display()));
        match f.concealed {
            true => marked.push(i),
            false if picture(&f) != good[i as usize] => wrong.push(i),
            false => {}
        }
    }
    let all = t.elapsed();
    s.hint(3, 0, 0, 0, 1);
    let list: Vec<i64> = s.damage().iter().flat_map(|d| d.from..d.to).collect();
    assert!(marked.iter().all(|i| list.contains(i)) && s.damage().iter().all(|d| d.fault == Fault::Damaged), "{marked:?} {:?}", s.damage());
    let mut said: BTreeMap<i32, usize> = BTreeMap::new();
    before.iter().chain(&inject::said()).for_each(|x| *said.entry(x.1).or_default() += 1);
    std::fs::remove_file(&q).unwrap();
    Seen { verdict, tries: before.len(), marked, wrong, said, all }
}
fn ranges(v: &[i64]) -> String {
    let mut o: Vec<(i64, i64)> = vec![];
    for i in v {
        match o.last_mut() {
            Some(l) if l.1 + 1 == *i => l.1 = *i,
            _ => o.push((*i, *i)),
        }
    }
    o.iter().map(|(a, b)| if a == b { format!("{a}") } else { format!("{a}-{b}") }).collect::<Vec<_>>().join(" ")
}
/// One place, and six places, in files of nine codecs: what is marked lies in the groups of pictures that are hurt, and the rest is as in the
/// sound file.
#[test]
fn real_damage() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let _p = Patient::new();
    let only = std::env::var("DAMAGE").unwrap_or_default();
    for (name, args) in CODECS.iter().filter(|c| c.0.contains(&only)) {
        let Some(p) = fixture(name, args) else { continue };
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        assert_eq!(s.frame_count(), FRAMES, "{name}");
        let t = Instant::now();
        let good: Vec<u64> = (0..FRAMES)
            .map(|i| {
                s.hint(3, i, 1, 12, 1);
                let f = one(&s, i).unwrap();
                assert!(!f.concealed, "{name} frame {i} of a sound file");
                picture(&f)
            })
            .collect();
        let base = t.elapsed();
        assert!(s.damage().is_empty(), "{name}: {:?}", s.damage());
        drop(s);
        let gop = if ["intra", "prores", "mjpeg"].iter().any(|x| name.contains(x)) { 1 } else { 25 };
        for kind in KINDS {
            for places in [vec![60usize], (0..6).map(|k| 10 + 25 * k).collect()] {
                let r = look(&p, &good, kind, &places);
                println!(
                    "REAL {name} {kind} {} place(s): certain after {} tries, {} ms; marked {} frames ({}); other pictures without a mark {} ({}); the file in {} ms, sound {} ms; said {:?}",
                    places.len(),
                    r.tries,
                    r.verdict,
                    r.marked.len(),
                    ranges(&r.marked),
                    r.wrong.len(),
                    ranges(&r.wrong),
                    r.all.as_millis(),
                    base.as_millis(),
                    r.said
                );
                // frames of other groups have nothing; MJPEG goes on with another decoder, whose pictures are not the same to the bit
                let near = |i: &i64| places.iter().any(|p| (*i - *p as i64).abs() <= gop + 4);
                assert!(r.marked.iter().all(near), "{name} {kind}: {:?}", r.marked);
                assert!(r.wrong.iter().all(near) || name.contains("mjpeg"), "{name} {kind}: {:?}", r.wrong);
                assert!(r.tries <= TRIES, "{name} {kind}: {} tries, {} ms", r.tries, r.verdict);
                // ProRes with a few wrong bits, VP9 and MPEG-2: the decoder says nothing, nobody can know; here nothing wrong goes without a mark
                let tells = ["h264", "hevc", "av1"].iter().any(|x| name.starts_with(x));
                assert!(r.wrong.is_empty() || !tells, "{name} {kind}: {:?}", r.wrong);
            }
        }
    }
}
/// M-6: a sample right behind a key frame, asked for first in a file that was just opened (found with the AV1 file of the end-to-end suite:
/// large samples at the lowest quantizer, so that the key frame takes longer than the next one takes to fail).
#[test]
fn damage_that_is_looked_at_first() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let _p = Patient::new();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/media/fixtures/out");
    std::fs::create_dir_all(&dir).unwrap();
    let codecs: [(&str, &[&str]); 3] = [
        ("key_av1_8.mp4", &["-pix_fmt", "yuv420p", "-c:v", "libsvtav1", "-preset", "6", "-crf", "4", "-svtav1-params", "tune=0:lp=4"]),
        (
            "key_hevc_8.mp4",
            &[
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx265",
                "-preset",
                "ultrafast",
                "-crf",
                "4",
                "-tag:v",
                "hvc1",
                "-x265-params",
                "log-level=error:keyint=24:min-keyint=24:scenecut=0",
            ],
        ),
        ("key_h264_10.mp4", &["-pix_fmt", "yuv420p10le", "-c:v", "libx264", "-preset", "veryfast", "-crf", "4", "-bf", "2"]),
    ];
    let mut late = vec![];
    for (name, args) in codecs {
        let Some(p) = make(&format!("damage_{name}"), |o| {
            let src = source(640, 360, "24", 48);
            run("ffmpeg", &[&["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-threads", "4"][..], args, &["-g", "24", o]].concat());
        }) else {
            continue;
        };
        let c = pn_demux::open(&p).unwrap();
        let track = c.nth(pn_demux::Kind::Video, 0).unwrap();
        let mut shown: Vec<i64> = track.samples.iter().map(|x| x.pts).collect();
        shown.sort_unstable();
        for kind in ["zeros", "wiped"] {
            for (round, at) in [25usize, 25, 25, 1, 30].into_iter().enumerate() {
                let q = dir.join(format!("{}-first-{kind}-{round}-{name}", std::process::id()));
                let mut d = std::fs::read(&p).unwrap();
                let x = &track.samples[at];
                hurt(kind, &mut d[x.offset as usize..][..x.size as usize]);
                std::fs::write(&q, &d).unwrap();
                cache::clear();
                inject::said();
                let s = open_video(&q, 0, OpenOptions::default()).unwrap();
                let frame = shown.binary_search(&x.pts).unwrap() as i64;
                let t = Instant::now();
                let r = one(&s, frame);
                let ms = t.elapsed().as_millis();
                let mut said: BTreeMap<i32, usize> = BTreeMap::new();
                inject::said().iter().for_each(|x| *said.entry(x.1).or_default() += 1);
                let what = match &r {
                    Ok(f) if f.concealed => "marked".into(),
                    Ok(_) => "a picture".into(),
                    Err(e) => format!("{e:#}"),
                };
                println!("FIRST {name} {kind} sample {at} frame {frame}: {ms} ms, {what}, said {said:?}");
                // what the decoder does not complain about is nothing that anybody can know
                let tries: usize = said.values().sum();
                if r.is_err() || tries > TRIES || (tries > 0 && !s.damage().iter().any(|d| d.fault == Fault::Damaged)) {
                    late.push(format!("{name} {kind} {at}: {tries} tries, {ms} ms, {what}"));
                }
                drop(s);
                std::fs::remove_file(&q).unwrap();
            }
        }
    }
    assert!(late.is_empty(), "{late:#?}");
}
/// M-6: the decoder does not fail at the same sample each time (AV1, a few wrong bits: once 34, once 35): the hurt picture is looked at first, then
/// the whole file is read as a render does. Every frame comes, marked or right; with the file of the end-to-end suite as well when it is there.
#[test]
fn damage_whose_failures_move() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let _p = Patient::new();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/media/fixtures/out");
    std::fs::create_dir_all(&dir).unwrap();
    let mut files: Vec<PathBuf> = make("damage_key_av1_8.mp4", |o| {
        let src = source(640, 360, "24", 48);
        let a = ["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-threads", "4"];
        let b = ["-pix_fmt", "yuv420p", "-c:v", "libsvtav1", "-preset", "6", "-crf", "4", "-svtav1-params", "tune=0:lp=4", "-g", "24", o];
        run("ffmpeg", &[&a[..], &b[..]].concat());
    })
    .into_iter()
    .collect();
    let e2e = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/e2e");
    files.extend(["av1_420_8.mp4", "av1_420_10.mp4"].map(|n| e2e.join(n)).into_iter().filter(|p| p.exists()));
    let rounds: usize = std::env::var("ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
    let mut bad = vec![];
    for p in &files {
        let name = p.file_name().unwrap().to_str().unwrap();
        let c = pn_demux::open(p).unwrap();
        let t = c.nth(pn_demux::Kind::Video, 0).unwrap();
        let n = t.samples.len() as i64;
        let s = open_video(p, 0, OpenOptions::default()).unwrap();
        let good: Vec<u64> = (0..n).map(|i| picture(&one(&s, i).unwrap())).collect();
        drop(s);
        for kind in KINDS {
            for (round, at) in [25usize, 30].into_iter().cycle().take(rounds * 2).enumerate() {
                let q = dir.join(format!("{}-moves-{kind}-{round}-{name}", std::process::id()));
                let mut d = std::fs::read(p).unwrap();
                let x = &t.samples[at];
                hurt(kind, &mut d[x.offset as usize..][..x.size as usize]);
                std::fs::write(&q, &d).unwrap();
                cache::clear();
                inject::said();
                let open = || open_video(&q, 0, OpenOptions::default()).unwrap();
                let s = open();
                let t0 = Instant::now();
                if let Err(e) = one(&s, at as i64) {
                    bad.push(format!("{name} {kind} {at}, first: {e:#}"))
                }
                let first = (t0.elapsed().as_millis(), inject::said().len());
                drop(s);
                cache::clear();
                let s = open();
                let t0 = Instant::now();
                let (mut marked, mut wrong) = (vec![], vec![]);
                for i in 0..n {
                    s.hint(3, i, 1, 12, 1);
                    match one(&s, i) {
                        Ok(f) if f.concealed => marked.push(i),
                        Ok(f) if picture(&f) != good[i as usize] => wrong.push(i),
                        Ok(_) => {}
                        Err(e) => bad.push(format!("{name} {kind} {at}, frame {i}: {e:#}")),
                    }
                }
                let said = inject::said();
                let list: Vec<String> = said.iter().map(|x| format!("{:.2}s {}", (x.0 - t0).as_secs_f32(), x.1)).collect();
                println!(
                    "MOVES {name} {kind} sample {at}: first look {} ms, {} tries; the file {} ms, marked {}, other pictures without a mark {}, said {} {list:?}",
                    first.0,
                    first.1,
                    t0.elapsed().as_millis(),
                    ranges(&marked),
                    ranges(&wrong),
                    said.len()
                );
                let inside = |i: &i64| (at as i64..if at < 24 { 24 } else { n }).contains(i);
                if !marked.iter().all(inside) || !wrong.iter().all(inside) || first.1 > TRIES || said.len() > 2 * n as usize {
                    bad.push(format!("{name} {kind} {at}: marked {marked:?}, wrong {wrong:?}, {} and {} tries", first.1, said.len()))
                }
                drop(s);
                std::fs::remove_file(&q).unwrap();
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// No clip of the kits is ever marked: each from the first frame to the last, then all of them at once in places all over. By hand.
#[test]
#[ignore]
fn every_kit_clip_is_sound() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media");
    let mut clips: Vec<PathBuf> = vec![];
    for kit in ["kit", "kit.new"] {
        let Ok(m) = std::fs::read(root.join(kit).join("manifest.json")) else { continue };
        let m: serde_json::Value = serde_json::from_slice(&m).unwrap();
        clips.extend(m["clips"].as_array().unwrap().iter().map(|c| root.join(kit).join(c["file"].as_str().unwrap())));
    }
    assert!(!clips.is_empty(), "media/kit is missing");
    inject::said();
    let (mut frames, mut bad) = (0, vec![]);
    let all: Vec<Arc<dyn VideoSource>> = clips.iter().map(|p| open_video(p, 0, OpenOptions::default()).unwrap()).collect();
    for (p, s) in clips.iter().zip(&all) {
        cache::clear();
        let t = Instant::now();
        for i in 0..s.frame_count() {
            s.hint(3, i, 1, 12, 1);
            match one(s, i) {
                Ok(f) if !f.concealed => {}
                Ok(_) => bad.push(format!("{} frame {i} is marked", p.display())),
                Err(e) => bad.push(format!("{} frame {i}: {e:#}", p.display())),
            }
        }
        s.hint(3, 0, 0, 0, 1);
        frames += s.frame_count();
        bad.extend(s.damage().iter().map(|d| format!("{}: {d:?}", p.display())));
        println!(
            "KIT {} {} frames in {} ms, {:?}",
            p.file_name().unwrap().to_str().unwrap(),
            s.frame_count(),
            t.elapsed().as_millis(),
            s.info().codec
        );
    }
    let mut said: BTreeMap<i32, usize> = BTreeMap::new();
    inject::said().iter().for_each(|x| *said.entry(x.1).or_default() += 1);
    println!("KIT one after another: {} clips, {frames} frames, {} marks or errors, said {said:?}", clips.len(), bad.len());
    cache::clear();
    // all at once: twelve threads jump about
    let late = Mutex::new(vec![]);
    let done = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for t in 0..12usize {
            let (all, clips, late, done) = (&all, &clips, &late, &done);
            sc.spawn(move || {
                for k in 0..all.len() * 2 {
                    let j = (t * 17 + k * 7) % all.len();
                    let n = all[j].frame_count();
                    let i = ((t * 7919 + k * 104_729) as i64).rem_euclid(n);
                    match one(&all[j], i) {
                        Ok(f) if !f.concealed => {}
                        Ok(_) => late.lock().unwrap().push(format!("{} frame {i} is marked", clips[j].display())),
                        Err(e) => late.lock().unwrap().push(format!("{} frame {i}: {e:#}", clips[j].display())),
                    }
                    done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
            });
        }
    });
    let mut said: BTreeMap<i32, usize> = BTreeMap::new();
    inject::said().iter().for_each(|x| *said.entry(x.1).or_default() += 1);
    println!("KIT all at once: {} frames, {} marks or errors, said {said:?}", done.into_inner(), late.lock().unwrap().len());
    bad.extend(late.into_inner().unwrap());
    bad.extend(clips.iter().zip(&all).filter(|(_, s)| !s.damage().is_empty()).map(|(p, s)| format!("{}: {:?}", p.display(), s.damage())));
    assert!(bad.is_empty(), "{bad:#?}");
}
