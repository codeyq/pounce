//! Codestreams in MXF (ST 422, OP1a, frame-wrapped, written by pn-mxf): what is written is read by Pounce's own MXF reader, ffprobe and ffmpeg,
//! frame for frame.
mod common;
#[path = "common/picture.rs"]
mod picture;
use pn_j2k::*;

#[test]
fn frames_in_mxf_come_back() {
    let work = common::scratch("mxf");
    for (name, sub, rgb) in [("rgb", (1, 1), true), ("yuv422", (2, 1), false)] {
        let mut frames = vec![];
        let mut pics = vec![];
        for k in 0..5 {
            let m = picture::make(128, 72, 3, 10, false, sub, 40 + k);
            frames.push(encode(&m.picture(), &Settings { mct: rgb, ..Settings::default() }).unwrap());
            pics.push(m);
        }
        let p = pn_mxf::j2k::Pictures {
            width: 128,
            height: 72,
            rate: (24000, 1001),
            rgb,
            chroma: if rgb { 444 } else { 422 },
            bits: 10,
            xyz: false,
            timecode: rgb.then_some((86_400, 24, false)),
        };
        let f = work.join(format!("{name}.mxf"));
        let out = std::fs::File::create(&f).unwrap();
        pn_mxf::j2k::write(out, &frames, &p, Some(&frames[0])).unwrap();
        // Pounce's reader: the codec, the size, the rate, every sample the codestream it was
        let c = pn_demux::open(&f).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let t = c.nth(pn_demux::Kind::Video, 0).expect("a picture track");
        assert_eq!(t.codec, "jpeg2000", "{name}");
        assert_eq!(t.samples.len(), frames.len(), "{name}");
        for (s, want) in t.samples.iter().zip(&frames) {
            assert_eq!(&c.read_sample(t, s).unwrap(), want, "{name}: a sample is not its codestream");
        }
        // the time code of the first frame (1:00:00:00 at 24); without one asked for, the time code track begins at 0 (pn-mxf writes one
        // always: ST 377-1 recommends it, ST 429-3 9.2 asks for it)
        assert_eq!(
            c.tracks.iter().find_map(|t| t.timecode).map(|t| (t.0, t.2)),
            Some(if rgb { (86_400, false) } else { (0, false) }),
            "{name}"
        );
        // the index of the footer points at every frame; every duration is the number of frames
        let file = std::fs::read(&f).unwrap();
        let element = [6u8, 0x0e, 0x2b, 0x34, 1, 2, 1, 1, 0x0d, 1, 3, 1, 0x15, 1, 8, 1];
        let start = file.windows(16).position(|w| w == element).expect("a frame");
        let index = [6u8, 0x0e, 0x2b, 0x34, 2, 0x53, 1, 1, 0x0d, 1, 2, 1, 1, 0x10, 1, 0];
        let at = file.windows(16).position(|w| w == index).expect("an index") + 20;
        let set = &file[at..];
        let mut k = 0;
        let mut entries = None;
        while k + 4 <= set.len() && entries.is_none() {
            let (tag, len) = (u16::from_be_bytes([set[k], set[k + 1]]), u16::from_be_bytes([set[k + 2], set[k + 3]]) as usize);
            if tag == 0x3f0a {
                entries = Some(&set[k + 4..k + 4 + len]);
            }
            k += 4 + len;
        }
        let e = entries.expect("an entry array");
        let count = u32::from_be_bytes([e[0], e[1], e[2], e[3]]) as usize;
        assert_eq!(count, frames.len(), "{name}: entries");
        for i in 0..count {
            let o = u64::from_be_bytes(e[8 + i * 11 + 3..8 + i * 11 + 11].try_into().unwrap()) as usize;
            assert_eq!(file[start + o..start + o + 16], element, "{name}: entry {i}");
        }
        let header = &file[..start];
        for tag in [[0x02u8, 0x02, 0, 8], [0x30, 0x02, 0, 8]] {
            let found: Vec<i64> =
                header.windows(12).filter(|w| w[..4] == tag).map(|w| i64::from_be_bytes(w[4..12].try_into().unwrap())).collect();
            assert!(!found.is_empty() && found.iter().all(|d| *d == frames.len() as i64), "{name}: durations {found:?}");
        }
        let v = t.video.as_ref().expect("video");
        assert_eq!((v.coded_w, v.coded_h, v.bit_depth), (128, 72, 10), "{name}");
        // ffmpeg: the pictures
        if common::have("ffmpeg") {
            let w = pics[0].wants();
            let raw = work.join(format!("{name}.raw"));
            let fmt = if rgb { "gbrp10le" } else { "yuv422p10le" };
            common::run(
                "ffmpeg",
                &[
                    "-hide_banner",
                    "-nostdin",
                    "-v",
                    "error",
                    "-y",
                    "-i",
                    f.to_str().unwrap(),
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    fmt,
                    raw.to_str().unwrap(),
                ],
            )
            .unwrap();
            let d = std::fs::read(&raw).unwrap();
            let per: usize = w.iter().map(|x| x.w * x.h * 2).sum();
            assert_eq!(d.len(), per * frames.len(), "{name}: ffmpeg made {} bytes", d.len());
            for (k, m) in pics.iter().enumerate() {
                let sizes: Vec<_> = w.iter().map(|x| (x.w * x.h, x.bits, false)).collect();
                let got = common::raw(&d[k * per..(k + 1) * per], &sizes, false).unwrap();
                // (gbrp: green, blue, red)
                let got = if rgb { vec![got[2].clone(), got[0].clone(), got[1].clone()] } else { got };
                assert_eq!(common::largest(&got, &m.components()), 0, "{name}: frame {k} through ffmpeg");
            }
        }
    }
    common::clean(&work);
}
