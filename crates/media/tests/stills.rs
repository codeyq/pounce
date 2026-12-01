//! Stills and image sequences as video sources.
mod common;
use common::*;
use pn_base::*;
use pn_media::*;
use pn_media::cache;
use std::path::PathBuf;
use std::sync::Arc;

fn work(name: &str) -> PathBuf {
    home();
    let d = dir().join("out").join(format!("{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// Picture carrying a number the way test movies do.
fn numbered(n: i64, w: u32, h: u32, space: &str) -> Image {
    let (bw, bh) = (w as usize / (BITS + 2), h as usize / 8);
    let px = (0..w as usize * h as usize)
        .map(|i| {
            let (x, y) = (i % w as usize, i / w as usize);
            let v = if y < bh * 2 && x >= bw && x < bw * (BITS + 1) {
                let bit = n >> (x / bw - 1) & 1 == 1;
                (bit == (y < bh)) as u8 as f32
            } else {
                0.25
            };
            [v, v, v, 1.]
        })
        .collect();
    Image { w, h, px, color_space: space.into() }
}
fn is(s: &Arc<dyn VideoSource>, i: i64, want: i64) {
    let f = s.get(i).unwrap_or_else(|e| panic!("{e:#}"));
    assert_eq!((f.index, number(&f)), (i, Some(want)))
}
#[test]
fn single_stills() {
    let d = work("single");
    for (f, name, fmt, space) in [
        (ImageFormat::Png8, "a.png", "BGRA", "srgb"),
        (ImageFormat::Png16, "b.png", "l64r", "display-p3"),
        (ImageFormat::Tiff16, "c.tif", "l64r", "rec709"),
        (ImageFormat::Exr, "d.exr", "RGhA", "acescg"),
        (ImageFormat::Dpx10, "e.dpx", "l64r", "rec709"),
        (ImageFormat::Jpeg, "f.jpg", "BGRA", "srgb"),
        (ImageFormat::Heic, "g.heic", "l64r", "srgb"),
    ] {
        let p = d.join(name);
        save_image(&p, &numbered(1234, 360, 180, space), f, 1.0).unwrap();
        let m = probe(&p).unwrap_or_else(|e| panic!("{e:#}"));
        assert!(m.is_still(), "{name}");
        assert_eq!(
            (m.video[0].width, m.video[0].height, m.color_space.as_str(), m.container.as_str()),
            (360, 180, space, "image"),
            "{name}"
        );
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        assert_eq!((s.frame_count(), s.frame_at(Time::from_secs(1000.)), s.info().codec.as_str()), (1, 0, "image"));
        assert!(s.info().duration > Time::from_secs(3600.));
        let f = s.get(0).unwrap();
        assert_eq!(
            (pn_gpu::fourcc_str(f.pb.format()).as_str(), f.layout, f.color.matrix, f.color.full_range),
            (fmt, Layout::Rgba, 0, true),
            "{name}"
        );
        assert_eq!(number(&f), Some(1234), "{name}");
        assert!(Arc::ptr_eq(&s, &open_video(&p, 0, OpenOptions::default()).unwrap()));
        assert!(s.get(1).is_err() && open_video(&p, 1, OpenOptions::default()).is_err());
        // thumbnails keep the picture upright and in proportion
        let (w, h, t) = thumbnail(&p, 0, Time::ZERO, 180, 180, false).unwrap();
        assert_eq!((w, h), (180, 90));
        assert_eq!(decode_number(180., 90., |x, y| t[(y as usize * 180 + x as usize) * 4 + 1] as f64 / 255.), Some(1234), "{name}");
    }
    // alpha survives straight
    let mut i = numbered(7, 64, 32, "srgb");
    for (k, p) in i.px.iter_mut().enumerate() {
        *p = [0.8, 0.4, 0.2, (k % 64) as f32 / 63.]
    }
    let p = d.join("alpha.png");
    save_image(&p, &i, ImageFormat::Png16, 1.0).unwrap();
    let f = open_video(&p, 0, OpenOptions::default()).unwrap().get(0).unwrap();
    assert!(!f.color.premultiplied && probe(&p).unwrap().video[0].alpha);
    f.pb.map_read(0, |d, bpr| {
        for x in [5usize, 30, 60] {
            let g = |c: usize| u16::from_le_bytes([d[bpr + x * 8 + c * 2], d[bpr + x * 8 + c * 2 + 1]]) as f32 / 65535.;
            assert!((g(0) - 0.8).abs() < 1e-3 && (g(3) - x as f32 / 63.).abs() < 1e-3)
        }
    })
    .unwrap();
    std::fs::remove_dir_all(d).unwrap();
}
#[test]
fn sequences() {
    let d = work("seq");
    for n in 0..30i64 {
        if n != 13 {
            save_image(&d.join(format!("shot.{:04}.dpx", 100 + n)), &numbered(n, 360, 180, "rec709"), ImageFormat::Dpx10, 1.0).unwrap()
        }
    }
    // unrelated neighbours
    for n in ["shot.0100.exr", "shot.100.dpx", "other.0101.dpx", "shot.0101b.dpx"] {
        std::fs::write(d.join(n), b"x").unwrap()
    }
    let p = d.join("shot.%04d.dpx");
    let m = probe(&p).unwrap_or_else(|e| panic!("{e:#}"));
    assert_eq!(
        (m.container.as_str(), m.video[0].frames, m.video[0].rate, m.is_still()),
        ("image_sequence", 30, FrameRate::new(24, 1), false)
    );
    assert_eq!((m.meta["sequence.first"].as_str(), m.meta["sequence.missing"].as_str()), ("100", "1"));
    assert_eq!(m.duration, FrameRate::new(24, 1).from_frame(30));
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    for i in (0..30).chain((0..30).rev()) {
        is(&s, i, if i == 13 { 12 } else { i })
    }
    assert_eq!((s.frame_at(Time::from_secs(0.5)), s.frame_pts(12), s.frame_at(Time::from_secs(99.))), (12, Time::from_secs(0.5), 29));
    // a window fills by itself
    cache::clear();
    s.hint(1, 3, 1, 8, 1);
    let t = std::time::Instant::now();
    while (3..=11).any(|i| s.try_get(i).is_none()) {
        assert!(t.elapsed().as_secs() < 10);
        std::thread::sleep(std::time::Duration::from_millis(2))
    }
    s.hint(1, 0, 0, 0, 1);
    // picking one file of a film sequence means the contiguous run around it
    let q = open_video(&d.join("shot.0120.dpx"), 0, OpenOptions::default()).unwrap();
    assert_eq!(q.frame_count(), 16);
    is(&q, 0, 14);
    // consecutive camera pictures are separate stills
    for n in 0..12i64 {
        save_image(&d.join(format!("IMG_{n:04}.jpg")), &numbered(n, 360, 180, "srgb"), ImageFormat::Jpeg, 0.95).unwrap()
    }
    assert_eq!(open_video(&d.join("IMG_0003.jpg"), 0, OpenOptions::default()).unwrap().frame_count(), 1);
    assert_eq!(open_video(&d.join("IMG_%04d.jpg"), 0, OpenOptions::default()).unwrap().frame_count(), 12);
    assert!(probe(&d.join("nothing.%03d.png")).is_err());
    // many threads, asynchronous requests
    cache::clear();
    let th: Vec<_> = (0..8)
        .map(|k| {
            let s = s.clone();
            std::thread::spawn(move || {
                let mut r = Rng(k + 1);
                for _ in 0..20 {
                    let i = r.below(30) as i64;
                    is(&s, i, if i == 13 { 12 } else { i })
                }
            })
        })
        .collect();
    for t in th {
        t.join().unwrap()
    }
    let (tx, rx) = crossbeam_channel::unbounded();
    cache::clear();
    for i in 0..30 {
        let tx = tx.clone();
        s.request(
            i,
            Priority::Background,
            Box::new(move |f| {
                let _ = tx.send((i, f));
            }),
        )
    }
    for _ in 0..30 {
        let (i, f) = rx.recv_timeout(std::time::Duration::from_secs(20)).unwrap();
        assert_eq!(f.unwrap().index, i)
    }
    // for a damaged member the one before it stands in, with a mark, and for that frame only
    std::fs::write(d.join("shot.0105.dpx"), b"SDPX").unwrap();
    cache::clear();
    is(&s, 5, 4);
    // 13 is the member that is missing
    assert!(s.get(5).unwrap().concealed && !s.get(4).unwrap().concealed && !s.get(6).unwrap().concealed);
    assert_eq!(
        s.damage().iter().map(|d| (d.from, d.to, d.fault)).collect::<Vec<_>>(),
        [(5, 6, Fault::Damaged), (13, 14, Fault::Unreadable)]
    );
    is(&s, 6, 6);
    let bad: Vec<(i64, i64, Fault)> = s.damage().iter().map(|d| (d.from, d.to, d.fault)).collect();
    assert_eq!(bad, [(5, 6, Fault::Damaged), (13, 14, Fault::Unreadable)]);
    std::fs::remove_dir_all(d).unwrap();
}
/// A still that is exchanged after it was opened is not read under the name of what was opened.
#[test]
fn a_still_that_was_exchanged() {
    let d = work("exchanged");
    let (p, q) = (d.join("a.png"), d.join("b.png"));
    save_image(&p, &numbered(1, 360, 180, "srgb"), ImageFormat::Png8, 1.0).unwrap();
    save_image(&q, &numbered(2, 360, 180, "srgb"), ImageFormat::Png8, 1.0).unwrap();
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    std::fs::rename(&q, &p).unwrap();
    let e = s.get(0).err().expect("it was read");
    assert!(format!("{e:#}").contains("exchanged"), "{e:#}");
    is(&open_video(&p, 0, OpenOptions::default()).unwrap(), 0, 2);
}
