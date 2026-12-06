//! b-mend21 (out-smart-copy): groups of pictures that are open (H.265 CRA), taken over from where a run of them may begin: their first picture on, what is
//! seen before it left out. What is written is the recording's own bytes, another program decodes it strictly, and Pounce reads the pictures of the recording.
//! Open groups of H.264 begin no stream (an I picture with a recovery point is no IDR). No hardware encoder: the movies are only copied.
mod common;
use common::*;
use pn_media::*;
use std::path::{Path, PathBuf};
use std::process::Command;

/// (name, coding, file): x264 open groups without pictures before their first one; with one that is no reference (fixed B pictures); x265 with RASL pictures.
const OPEN: [(&str, &str, &str); 3] = [
    ("open264", "-c:v libx264 -g 10 -keyint_min 10 -sc_threshold 0 -bf 3 -x264-params open-gop=1 -qp 14 -pix_fmt yuv420p", "mp4"),
    ("lead264", "-c:v libx264 -g 10 -keyint_min 10 -sc_threshold 0 -bf 3 -x264-params open-gop=1:b-adapt=0 -qp 14 -pix_fmt yuv420p", "mp4"),
    ("open265", "-c:v libx265 -preset ultrafast -x265-params keyint=10:min-keyint=10:scenecut=0:open-gop=1:bframes=3:log-level=none:qp=14 -tag:v hvc1 -pix_fmt yuv420p10le", "mov"),
];
fn film(name: &str, coding: &str, ext: &str) -> Option<PathBuf> {
    make(&format!("b_mend21_{name}.{ext}"), |o| {
        let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25,trim=end_frame=100,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709"];
        a.extend(coding.split(' '));
        a.extend(["-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", o]);
        drop(run("ffmpeg", &a));
    })
}
/// Pictures as they are coded, in the order in which they are seen.
fn coded(f: &Path) -> Vec<Vec<u8>> {
    let c = pn_demux::open(f).unwrap();
    let t = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
    let i = pn_demux::frame_index(t);
    i.frames.iter().map(|x| c.read_sample(t, &t.samples[x.0 as usize]).unwrap()).collect()
}
/// What another program sees, decoding strictly: a hash of every picture. None: it complains.
fn seen(f: &Path) -> Option<Vec<String>> {
    let o = Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "warning", "-threads", "1", "-xerror", "-err_detect", "explode", "-i"]).arg(f).args(["-map", "0:v:0", "-f", "framemd5", "-"]).output().unwrap();
    let said = String::from_utf8_lossy(&o.stderr).to_string();
    if !o.status.success() || !said.trim().is_empty() {
        eprintln!("{}: {said}", f.display());
        return None;
    }
    Some(String::from_utf8_lossy(&o.stdout).lines().filter(|l| !l.starts_with('#')).map(|l| l.rsplit(',').next().unwrap().trim().to_string()).collect())
}
/// The planes of a picture as Pounce reads it.
fn picture(s: &dyn VideoSource, n: i64) -> Vec<u8> {
    let f = s.get(n).unwrap();
    assert!(!f.concealed, "picture {n} is concealed");
    let (w, h) = (f.pb.width() as usize, f.pb.height() as usize);
    let Layout::BiPlanar { bits, .. } = f.layout else { panic!("{:?}", f.layout) };
    let wide = w * if bits > 8 { 2 } else { 1 };
    let mut v = vec![];
    for plane in [0, 1] {
        let rows = if plane == 0 { h } else { h / 2 };
        v.extend(f.pb.map_read(plane, |d, row| (0..rows).flat_map(|y| d[y * row..y * row + wide].to_vec()).collect::<Vec<u8>>()).unwrap());
    }
    v
}
/// The frames [a, 100) of it, taken over into a movie of their own, as `whole` gives them.
fn taken(name: &str, from: &Path, ext: &str, a: usize, b: usize) -> Option<PathBuf> {
    let c = Copyable::open(from, 0).unwrap();
    let p = dir().join("b_mend21").join(format!("{name}-{a}.{ext}"));
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let _ = std::fs::remove_file(&p);
    let s = WriterSettings { codec: c.codec, width: c.width, height: c.height, rate: c.rate(), copies: true, primaries: 1, transfer: 1, matrix: 1, audio: AudioCodec::None, replace: true, ..Default::default() };
    let mut w = create_writer(&p, &s).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
    for x in c.packets(a, b, 0).ok()? {
        w.append_packet(x).unwrap();
    }
    Some(w.finish_named().unwrap().1)
}
/// "Copy untouched GOPs": a head that is cut where an open group begins, or before it: from its first picture on everything is taken over, byte for byte, and
/// seen as the recording; what lies before it in the cut is no group that can be taken (it is made).
#[test]
fn open_groups_from_where_they_begin() {
    home();
    let mut bad = vec![];
    for (name, coding, ext) in OPEN {
        let Some(f) = film(name, coding, ext) else { return };
        let c = Copyable::open(&f, 0).unwrap();
        assert_eq!(c.frames(), 100, "{name}");
        let (was, whole) = (coded(&f), seen(&f).unwrap());
        let src = open_video(&f, 0, OpenOptions::default()).unwrap();
        // (the first of the recording begins anew)
        assert_eq!(c.whole(0, 100), Some((0, 100)), "{name}");
        assert!(c.anew(0), "{name}");
        for (cut, first) in [(10usize, 10usize), (20, 20), (50, 50), (90, 90), (8, 10), (13, 20), (11, 20)] {
            let got = c.whole(cut, 100);
            if name.ends_with("264") {
                // (Rec. ITU-T H.264, 3.30: a stream begins with an IDR; of x264's open groups taken from their I picture on, ffmpeg -err_detect explode said
                // "mmco: unref short failure" and gave up at 3 of 4 places, b-mend21)
                if got.is_some() {
                    bad.push(format!("{name} from {cut}: {got:?} begins with no IDR"));
                }
                continue;
            }
            if got != Some((first, 100)) {
                bad.push(format!("{name} from {cut}: {got:?}, not from {first}"));
                continue;
            }
            if c.anew(first) {
                bad.push(format!("{name} from {cut}: an open group is said to begin anew"));
            }
            let out = taken(name, &f, ext, first, 100).unwrap();
            if coded(&out) != was[first..] {
                bad.push(format!("{name} from {cut}: other bytes"));
            }
            if seen(&out).as_deref() != Some(&whole[first..]) {
                bad.push(format!("{name} from {cut}: another program sees other pictures, or complains"));
            }
            let x = open_video(&out, 0, OpenOptions::default()).unwrap();
            if x.frame_count() != (100 - first) as i64 {
                bad.push(format!("{name} from {cut}: Pounce reads {} pictures", x.frame_count()));
                continue;
            }
            for k in [0, 1, 2, 3, 9, 10, 11, 12, 13, (99 - first) as i64].into_iter().filter(|k| *k < (100 - first) as i64) {
                if picture(&*x, k) != picture(&*src, first as i64 + k) {
                    bad.push(format!("{name} from {cut}: picture {k} is read otherwise than picture {} of the recording", first as i64 + k));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// (Measured, b-mend21) Two runs of one H.265 recording, the second one beginning at a CRA right behind the first: what another program sees.
#[test]
#[ignore = "measures"]
fn a_clean_random_access_behind_pictures_of_the_same_coding() {
    home();
    let (name, coding, ext) = OPEN[2];
    let Some(f) = film(name, coding, ext) else { return };
    let c = Copyable::open(&f, 0).unwrap();
    let whole = seen(&f).unwrap();
    for ((a0, a1), (b0, b1)) in [((50usize, 77usize), (20usize, 47usize)), ((0, 17), (50, 100)), ((20, 47), (60, 87))] {
        let (x, y) = (c.whole(a0, a1).unwrap(), c.whole(b0, b1).unwrap());
        let p = dir().join("b_mend21").join(format!("two-{a0}-{b0}.{ext}"));
        let _ = std::fs::remove_file(&p);
        // (the folder is made by whichever test comes first)
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let s = WriterSettings { codec: c.codec, width: c.width, height: c.height, rate: c.rate(), copies: true, primaries: 1, transfer: 1, matrix: 1, audio: AudioCodec::None, replace: true, ..Default::default() };
        let mut w = create_writer(&p, &s).unwrap();
        for k in c.packets(x.0, x.1, 0).unwrap().into_iter().chain(c.packets(y.0, y.1, (x.1 - x.0) as i64).unwrap()) {
            w.append_packet(k).unwrap();
        }
        let out = w.finish_named().unwrap().1;
        let want: Vec<String> = whole[x.0..x.1].iter().chain(&whole[y.0..y.1]).cloned().collect();
        let got = seen(&out);
        let pounce = open_video(&out, 0, OpenOptions::default()).unwrap();
        let src = open_video(&f, 0, OpenOptions::default()).unwrap();
        let read: Vec<bool> = (0..(x.1 - x.0 + y.1 - y.0)).map(|k| { let i = if k < x.1 - x.0 { x.0 + k } else { y.0 + k - (x.1 - x.0) }; picture(&*pounce, k as i64) == picture(&*src, i as i64) }).collect();
        println!("{x:?} then {y:?}: ffmpeg {}, Pounce reads {} of {} as they were", match &got { None => "complains".into(), Some(g) => format!("{} of {} pictures as they were", g.iter().zip(&want).filter(|(a, b)| a == b).count(), want.len()) }, read.iter().filter(|r| **r).count(), read.len());
    }
}
/// A CRA behind pictures of another coding (as behind what a render made): another program and Pounce see both as they were recorded, also where the CRA counts
/// less than the pictures before it.
#[test]
fn a_clean_random_access_behind_another_coding() {
    home();
    let (name, coding, ext) = OPEN[2];
    let Some(f) = film(name, coding, ext) else { return };
    let Some(g) = film("closed265", "-c:v libx265 -preset ultrafast -x265-params keyint=25:min-keyint=25:scenecut=0:open-gop=0:bframes=2:log-level=none:qp=20 -tag:v hvc1 -pix_fmt yuv420p10le", ext) else { return };
    let (c, d) = (Copyable::open(&f, 0).unwrap(), Copyable::open(&g, 0).unwrap());
    assert!(c.atoms() != d.atoms());
    let (cw, dw) = (seen(&f).unwrap(), seen(&g).unwrap());
    let (cs, ds) = (open_video(&f, 0, OpenOptions::default()).unwrap(), open_video(&g, 0, OpenOptions::default()).unwrap());
    let mut bad = vec![];
    for ((a0, a1), b0) in [((0usize, 75usize), 20usize), ((25, 100), 10), ((0, 25), 50)] {
        let (x, y) = (d.whole(a0, a1).unwrap(), c.whole(b0, 100).unwrap());
        let p = dir().join("b_mend21").join(format!("other-{a0}-{b0}.{ext}"));
        let _ = std::fs::remove_file(&p);
        // (the folder is made by whichever test comes first)
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let s = WriterSettings { codec: c.codec, width: c.width, height: c.height, rate: c.rate(), copies: true, primaries: 1, transfer: 1, matrix: 1, audio: AudioCodec::None, replace: true, ..Default::default() };
        let mut w = create_writer(&p, &s).unwrap();
        for k in d.packets(x.0, x.1, 0).unwrap().into_iter().chain(c.packets(y.0, y.1, (x.1 - x.0) as i64).unwrap()) {
            w.append_packet(k).unwrap();
        }
        let out = w.finish_named().unwrap().1;
        let want: Vec<String> = dw[x.0..x.1].iter().chain(&cw[y.0..y.1]).cloned().collect();
        if seen(&out).as_ref() != Some(&want) {
            bad.push(format!("{x:?} then {y:?}: another program sees other pictures, or complains"));
        }
        let o = open_video(&out, 0, OpenOptions::default()).unwrap();
        let n = x.1 - x.0;
        for k in [0, n - 1, n, n + 1, n + 3, n + 9, n + y.1 - y.0 - 1] {
            let (src, i) = if k < n { (&ds, x.0 + k) } else { (&cs, y.0 + k - n) };
            if picture(&*o, k as i64) != picture(&**src, i as i64) {
                bad.push(format!("{x:?} then {y:?}: Pounce reads picture {k} otherwise"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
