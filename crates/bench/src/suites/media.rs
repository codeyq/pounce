//! Media layer: opening, decoding, seeking, thumbnails, audio, stills. One set of rows per format of docs/FORMATS.md.
use crate::fixtures::{self, Spec};
use crate::harness::*;
use crate::result::Kind;
use crate::stats::Rng;
use pn_base::*;
use pn_media::*;
use std::hint::black_box;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub fn add(s: &mut Suite) {
    rows(s);
    general(s);
    stills(s);
    audio(s);
}
/// The clip, made on first use. Making clips takes long, so only an explicit run does it.
pub fn clip(id: &str) -> Result<(Spec, PathBuf)> {
    let s = fixtures::find(id).with_context(|| format!("no fixture '{id}'"))?;
    let p = s.path();
    if !p.exists() {
        return Err(skipped(&format!("clip not made yet (bench fixtures make {id})")));
    }
    Ok((s, p))
}
/// Keeps the frames of earlier benchmarks out of the way.
pub fn fresh_cache() {
    pn_media::cache::clear();
}
fn stream_line(s: &Arc<dyn VideoSource>) -> String {
    let i = s.info();
    format!(
        "{} {} {}-bit {}, {:.0} Mb/s, {}",
        i.codec,
        i.profile,
        i.bit_depth,
        i.chroma,
        i.bitrate / 1e6,
        if s.is_hardware() { "hardware" } else { "software" }
    )
}
fn describe(c: &mut Cx, spec: &Spec, s: &Arc<dyn VideoSource>) {
    c.param("stream", stream_line(s));
    c.param("size", format!("{}x{}", spec.w, spec.h));
    c.param("rate", format!("{:.3}", spec.fps()));
}
/// Frames per second through the read-ahead window, looping over the clip for at least `secs`.
fn sequential(s: &Arc<dyn VideoSource>, secs: Duration, dir: i64) -> Result<(f64, Vec<f64>)> {
    let n = s.frame_count();
    let (t, mut k, mut waits) = (Instant::now(), 0i64, vec![]);
    while t.elapsed() < secs || k < n.min(48) {
        let p = k % n;
        let i = if dir > 0 { p } else { n - 1 - p };
        if p == 0 {
            fresh_cache()
        }
        s.hint(1, i, dir as i32, 24, 1);
        let w = Instant::now();
        s.get(i)?;
        waits.push(w.elapsed().as_nanos() as f64);
        k += 1;
        if t.elapsed() > secs * 6 {
            break;
        }
    }
    let fps = k as f64 / t.elapsed().as_secs_f64();
    s.hint(1, 0, 0, 0, 1);
    Ok((fps, waits))
}
fn rows(s: &mut Suite) {
    for spec in fixtures::specs() {
        let (id, about, key) = (spec.id, spec.about, spec.key);
        let sp = spec.clone();
        s.add(Weight::Media, format!("format.{id}.decode"), format!("{about}: open, sequential and reverse decode"), move |c| {
            let (_, path) = clip(sp.id)?;
            fresh_cache();
            let t = Instant::now();
            let v = open_video(&path, 0, OpenOptions::default())?;
            c.value("open", Kind::Wall, t.elapsed().as_nanos() as f64);
            let t = Instant::now();
            v.get(0)?;
            c.value("first_frame", Kind::Wall, t.elapsed().as_nanos() as f64);
            describe(c, &sp, &v);
            let u = crate::sys::usage();
            let (fps, waits) = sequential(&v, c.secs(1.2), 1)?;
            let du = crate::sys::usage() - u;
            c.value("fps", Kind::Rate, fps);
            c.value("realtime", Kind::Factor, fps / sp.fps());
            c.metric("wait", Kind::Wall, &waits);
            c.value("cpu_per_frame", Kind::Cpu, du.cpu_ns as f64 / waits.len() as f64);
            c.value("read_per_frame", Kind::Info, du.disk_read as f64 / waits.len() as f64);
            let (rev, _) = sequential(&v, c.secs(0.8), -1)?;
            c.value("reverse_fps", Kind::Rate, rev);
            if fps < sp.fps() {
                c.note(limit_reason(&sp, &v))
            }
            fresh_cache();
            Ok(())
        });
        if key {
            s.key()
        }
        let sp = spec.clone();
        s.add(Weight::Media, format!("format.{id}.seek"), format!("{about}: random exact seeks with a cold frame cache"), move |c| {
            let (_, path) = clip(sp.id)?;
            let v = open_video(&path, 0, OpenOptions::default())?;
            v.get(0)?;
            describe(c, &sp, &v);
            let (n, mut r) = (v.frame_count(), Rng::new(11));
            let w = Work::now();
            let seeks = c.scaled(60);
            c.events("seek", seeks, |_| {
                fresh_cache();
                v.get(r.below(n as u64) as i64).map(|_| ())
            })?;
            // how many pictures a seek decodes does not depend on who else is busy
            let w = Work::now() - w;
            c.value("decoded", Kind::Count, w.decoded as f64 / seeks as f64);
            c.value("read", Kind::Bytes, w.bytes as f64 / seeks as f64);
            fresh_cache();
            Ok(())
        });
        if id == "zf-uhd60-hevc10" {
            s.key()
        }
    }
}
/// Why the decoder cannot keep up, from  F.2.
fn limit_reason(s: &Spec, v: &Arc<dyn VideoSource>) -> String {
    let i = v.info();
    let gbps = i.bitrate / 1e9;
    let mpx = s.w as f64 * s.h as f64 * s.fps() / 1e6;
    if !v.is_hardware() {
        "decoded in software: the media engine has no decoder for this profile".into()
    } else if mpx > 5800.0 {
        format!("{mpx:.0} Mpixel/s, above the media engine's pixel limit of about 5800")
    } else if gbps > 0.5 && !i.codec.starts_with("prores") {
        format!("{gbps:.1} Gb/s of entropy-coded data, at the media engine's bitstream limit")
    } else {
        format!("{mpx:.0} Mpixel/s at {gbps:.2} Gb/s should fit the media engine: our own pipeline or another process is in the way")
    }
}
fn general(s: &mut Suite) {
    const ID: &str = "zf-uhd60-hevc10";
    s.add(Weight::Media, "media.probe", "full probe of one camera file (import)", |c| {
        let (_, path) = clip(ID)?;
        c.events("", c.scaled(40), |_| probe(&path).map(|_| ()))
    });
    s.add(Weight::Media, "media.demux", "parse the container only", |c| {
        let (_, path) = clip(ID)?;
        c.cpu(|| pn_demux::open(&path).map(|k| k.tracks.len()).unwrap_or(0));
        Ok(())
    });
    s.add(Weight::Media, "media.frame_index", "presentation index of 180 reordered frames", |c| {
        let (_, path) = clip(ID)?;
        let k = pn_demux::open(&path)?;
        let t = k.nth(pn_demux::Kind::Video, 0).context("video track")?;
        c.cpu(|| pn_demux::frame_index(t).frames.len());
        Ok(())
    });
    s.add(Weight::Media, "media.try_get", "decoded frame from the cache (several per layer and frame)", |c| {
        let (_, path) = clip(ID)?;
        let v = open_video(&path, 0, OpenOptions::default())?;
        v.get(0)?;
        c.cpu(|| black_box(v.try_get(0)).is_some());
        Ok(())
    });
    s.add(Weight::Media, "media.streams4", "four UHD60 HEVC streams of one file in real time, frames late", |c| {
        let (spec, path) = clip(ID)?;
        let (fps, secs) = (spec.fps(), c.secs(2.0).as_secs_f64());
        let late: usize = std::thread::scope(|sc| {
            let hs: Vec<_> = (0..4u64)
                .map(|k| {
                    let path = path.clone();
                    sc.spawn(move || -> Result<usize> {
                        let v = open_video(&path, 0, OpenOptions::default())?;
                        let (n, t0) = (v.frame_count(), Instant::now());
                        let mut late = 0;
                        for j in 0..(secs * fps) as i64 {
                            let i = (j + 17 * k as i64) % n;
                            v.hint(100 + k, i, 1, 12, 1);
                            let due = t0 + Duration::from_secs_f64(0.15 + j as f64 / fps);
                            crate::sys::sleep_until(due);
                            if v.try_get(i).is_none() {
                                late += 1;
                                v.get(i)?;
                            }
                        }
                        Ok(late)
                    })
                })
                .collect();
            let mut sum = 0;
            for h in hs {
                sum += h.join().map_err(|_| anyhow!("decoder thread panicked"))??;
            }
            Ok::<_, Error>(sum)
        })?;
        c.value("late", Kind::Count, late as f64);
        fresh_cache();
        Ok(())
    });
    for (id, about, exact) in [("poster", "poster frame, nearest keyframe", false), ("exact", "filmstrip cell, exact frame", true)] {
        s.add(Weight::Media, format!("media.thumbnail.{id}"), format!("{about}, 4K HEVC to 320 px"), move |c| {
            let (spec, path) = clip(ID)?;
            let d = spec.rate.from_frame(spec.frames as i64);
            let mut r = Rng::new(3);
            c.events("", c.scaled(24), |_| {
                fresh_cache();
                let t = Time((r.f64() * d.0 as f64) as i64);
                thumbnail(&path, 0, t, 320, 180, exact).map(|_| ())
            })
        });
    }
}
fn stills(s: &mut Suite) {
    let image = || Image {
        w: 1920,
        h: 1080,
        px: (0..1920 * 1080).map(|i| [(i % 1920) as f32 / 1920.0, (i / 1920) as f32 / 1080.0, 0.3, 1.0]).collect(),
        color_space: "rec709-g24".into(),
    };
    for (id, f) in [("jpeg", ImageFormat::Jpeg), ("png", ImageFormat::Png8)] {
        s.add(Weight::Cpu, format!("media.encode.{id}"), format!("encode a 1080p frame as {id} for an agent"), move |c| {
            let img = image();
            c.param("bytes", encode_image(&img, f, 0.86)?.len());
            c.events("", c.scaled(16), |_| encode_image(&img, f, 0.86).map(|_| ()))
        });
    }
}
fn audio(s: &mut Suite) {
    s.add(Weight::Media, "media.audio.conform", "conform 60 s of 24-bit WAV at 44.1 kHz to 48 kHz", |c| {
        let path = wav(44_100, 60)?;
        let t = Instant::now();
        let a = open_audio(&path, 0, 48_000)?;
        a.wait_ready(a.frames())?;
        let el = t.elapsed().as_secs_f64();
        c.value("realtime", Kind::Factor, 60.0 / el);
        Ok(())
    });
    s.add(Weight::Media, "media.audio.peaks", "peaks of 60 s for drawing a waveform", |c| {
        let path = wav(48_000, 60)?;
        let a = open_audio(&path, 0, 48_000)?;
        a.wait_ready(a.frames())?;
        let mut v = vec![];
        c.cpu(|| {
            v.clear();
            a.peaks(0, 0, 0, 2000, &mut v);
            v.len()
        });
        Ok(())
    });
    s.add(Weight::Media, "media.audio.read", "read one 512-frame block from a conformed asset", |c| {
        let path = wav(48_000, 60)?;
        let a = open_audio(&path, 0, 48_000)?;
        a.wait_ready(a.frames())?;
        let mut b = [0f32; 1024];
        let mut k = 0;
        c.cpu(|| {
            k = (k + 512) % 2_000_000;
            a.read(k, &mut b)
        });
        Ok(())
    });
}
/// A WAV file of stereo 24-bit tones, written once.
fn wav(rate: u32, secs: u32) -> Result<PathBuf> {
    let p = fixtures::dir().join(format!("tone-{rate}-{secs}.wav"));
    if p.exists() {
        return Ok(p);
    }
    std::fs::create_dir_all(fixtures::dir())?;
    let n = rate as usize * secs as usize;
    let data = n * 6;
    let mut v = Vec::with_capacity(data + 44);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(data as u32 + 36).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * 6).to_le_bytes());
    v.extend_from_slice(&6u16.to_le_bytes());
    v.extend_from_slice(&24u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&(data as u32).to_le_bytes());
    for i in 0..n {
        let t = i as f64 / rate as f64;
        for f in [440.0, 554.4] {
            let x = ((t * f * std::f64::consts::TAU).sin() * 0.5 * 8_388_607.0) as i32;
            v.extend_from_slice(&x.to_le_bytes()[..3]);
        }
    }
    std::fs::write(&p, v)?;
    Ok(p)
}
