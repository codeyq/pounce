//! Movies: the range of ProRes, and how many pictures a second there may be (fmt-prores, fmt-hfr).
mod common;
use common::*;
use pn_base::*;
use pn_media::*;

/// The boxes of a movie with that of its colour (`nclc`: three numbers) replaced by one that also says a range (`nclx`).
fn with_range(b: &[u8], full: bool) -> Vec<u8> {
    let mut o = vec![];
    let mut at = 0;
    while at + 8 <= b.len() {
        let n = u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        let n = if n < 8 { b.len() - at } else { n.min(b.len() - at) };
        let (t, body) = (&b[at + 4..at + 8], &b[at + 8..at + n]);
        // what comes before the boxes inside of it
        let head = match t {
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" => Some(0),
            b"stsd" => Some(8),
            b"apch" | b"apcn" | b"apco" | b"apcs" | b"ap4h" | b"ap4x" => Some(78),
            _ => None,
        };
        let new = match head {
            Some(h) => [&body[..h], &with_range(&body[h..], full)].concat(),
            None if t == b"colr" && body.starts_with(b"nclc") => [b"nclx".as_slice(), &body[4..10], &[(full as u8) << 7]].concat(),
            None => body.to_vec(),
        };
        if t == b"mdat" {
            // (64 bits long or to the end: as it was)
            o.extend(&b[at..at + n]);
        } else {
            o.extend((new.len() as u32 + 8).to_be_bytes());
            o.extend(t);
            o.extend(new);
        }
        at += n;
    }
    o.extend(&b[at..]);
    o
}
/// ProRes is video range: a file whose box says full range is read as every other, its range is not taken for another one, and its pictures are the same.
#[test]
fn a_prores_file_that_says_full_range() {
    for (profile, fmt) in [("2", "yuv422p10le"), ("3", "yuv422p10le"), ("4", "yuv444p10le")] {
        let ramp = "color=c=black:size=640x360:rate=24,format=yuv444p10le,geq=lum='64+876*X/(W-1)':cb=512:cr=512,trim=end_frame=3";
        let Some(p) = make(&format!("sa_prores_ramp_{profile}.mov"), |o| {
            run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", ramp, "-c:v", "prores_ks", "-profile:v", profile, "-pix_fmt", fmt, "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-movflags", "write_colr", o]);
        }) else {
            return;
        };
        let plain = std::fs::read(&p).unwrap();
        let of = |full: bool| {
            let b = with_range(&plain, full);
            assert!(b.len() == plain.len() + 1 && b.windows(8).any(|w| w == b"colrnclx"), "profile {profile}: the box is of the other kind now");
            let f = dir().join("out").join(format!("{}-sa-range-{profile}-{full}.mov", std::process::id()));
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, b).unwrap();
            f
        };
        let look = |f: &std::path::Path| {
            let i = probe(f).unwrap();
            assert!(!i.video[0].tags.full_range && i.range_hint != 1, "profile {profile}: read as full range: {} ({})", i.range_hint, i.color_reason);
            let s = open_video(f, 0, OpenOptions::default()).unwrap();
            let v = s.get(1).unwrap();
            assert!(!v.color.full_range, "profile {profile}");
            // black and white of the ramp at both ends
            let luma: Vec<u16> = v.pb.map_read(0, |d, bpr| (0..640).map(|x| u16::from_le_bytes([d[180 * bpr + x * 2], d[180 * bpr + x * 2 + 1]])).collect()).unwrap();
            assert!((luma[0] as f64 / 64.0 - 64.0).abs() < 1.5 && (luma[639] as f64 / 64.0 - 940.0).abs() < 1.5, "profile {profile}: {} to {}", luma[0], luma[639]);
            luma
        };
        let want = look(&p);
        for full in [false, true] {
            let f = of(full);
            assert_eq!(look(&f), want, "profile {profile}, box says full {full}");
            std::fs::remove_file(f).unwrap();
        }
    }
}
/// 240 to 960 pictures a second: as many as there are, each at its time.
#[test]
fn footage_of_many_frames_a_second() {
    for (rate, fps) in [("240", FrameRate::new(240, 1)), ("300", FrameRate::new(300, 1)), ("480", FrameRate::new(480, 1)), ("960", FrameRate::new(960, 1)), ("480000/1001", FrameRate::new(480_000, 1001)), ("960000/1001", FrameRate::new(960_000, 1001))] {
        let name = format!("sa_hfr_{}.mov", rate.replace('/', "_"));
        let Some(p) = make(&name, |o| {
            run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", &source(192, 108, rate, 240), "-c:v", "libx264", "-preset", "ultrafast", "-qp", "8", "-g", "48", "-bf", "2", "-pix_fmt", "yuv420p", "-video_track_timescale", "960000", o]);
        }) else {
            return;
        };
        let i = probe(&p).unwrap();
        let v = &i.video[0];
        assert_eq!((v.rate, v.frames, v.vfr), (fps, 240, false), "{rate}");
        assert!((v.duration.secs() - 240.0 / fps.fps()).abs() < 1e-4, "{rate}: {} s", v.duration.secs());
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        assert_eq!(s.frame_count(), 240);
        for n in [0i64, 1, 2, 47, 48, 119, 200, 239] {
            // in the middle of the picture, and at its first moment
            for t in [fps.from_frame(n), fps.from_frame(n) + Time(fps.frame_dur().0 / 2)] {
                assert_eq!(s.frame_at(t), n, "{rate}");
            }
            assert_eq!(number(&s.get(n).unwrap()), Some(n), "{rate}: picture {n}");
        }
    }
}
