//! out-patch: pictures in the place of others inside a master. What lies outside of the range is the same bytes, what lies inside is the new pictures, the file
//! reads whole in other programs, and what was replaced is no more in it. Masters are made by ffmpeg's software encoders.
use pn_demux::Kind;
use pn_media::patch;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("pn-patch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d.canonicalize().unwrap())
    }
    fn at(&self, n: &str) -> PathBuf {
        self.0.join(n)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn ffmpeg(args: &[&str], out: &Path) -> bool {
    Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "error", "-y"]).args(args).args(["-threads", "4"]).arg(out).status().is_ok_and(|s| s.success())
}
const TONE: &[&str] = &["-f", "lavfi", "-i", "sine=440:r=48000:d=2", "-c:a", "pcm_s16le", "-shortest"];
fn make(out: &Path, src: &str, coding: &[&str], more: &[&str]) -> bool {
    ffmpeg(&[&["-f", "lavfi", "-i", src][..], more, coding].concat(), out)
}
/// The pictures of a movie, as they lie in it.
fn packets(f: &Path) -> Vec<Vec<u8>> {
    let c = pn_demux::open(f).unwrap();
    let t = c.tracks.iter().find(|t| t.kind == Kind::Video).unwrap();
    t.samples.iter().map(|s| c.reader.read_vec(s.offset, s.size as usize).unwrap()).collect()
}
fn sound(f: &Path) -> Vec<u8> {
    let c = pn_demux::open(f).unwrap();
    let t = c.tracks.iter().find(|t| t.kind == Kind::Audio).unwrap();
    t.samples.iter().flat_map(|s| c.reader.read_vec(s.offset, s.size as usize).unwrap()).collect()
}
/// What another program makes of it: a hash of every decoded picture, and everything it says of the file. No word of complaint.
fn others(f: &Path) -> (Vec<String>, serde_json::Value) {
    let o = Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "warning", "-xerror", "-i"]).arg(f).args(["-map", "0:v:0", "-f", "framemd5", "-"]).output().unwrap();
    assert!(o.status.success() && o.stderr.is_empty(), "{}: {}", f.display(), String::from_utf8_lossy(&o.stderr));
    let hashes = String::from_utf8_lossy(&o.stdout).lines().filter(|l| !l.starts_with('#')).map(|l| l.rsplit(',').next().unwrap().trim().to_string()).collect();
    let o = Command::new("ffprobe").args(["-v", "error", "-show_streams", "-show_format", "-of", "json"]).arg(f).output().unwrap();
    let mut v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    for k in ["filename", "size", "bit_rate"] {
        v["format"].as_object_mut().unwrap().remove(k);
    }
    for s in v["streams"].as_array_mut().unwrap() {
        for k in ["bit_rate", "max_bit_rate", "extradata_size"] {
            s.as_object_mut().unwrap().remove(k);
        }
    }
    (hashes, v)
}
fn holds(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}
fn read(f: &Path) -> Vec<u8> {
    std::fs::read(f).unwrap()
}
#[test]
fn what_is_outside_stays_byte_for_byte() {
    let d = Dir::new("prores");
    for (name, profile, pix, start, extra) in [("hq", "3", "yuv422p10le", 10usize, &["-timecode", "01:00:00:00"][..]), ("proxy", "0", "yuv422p10le", 0, &["-movflags", "+faststart"]), ("4444", "4", "yuva444p10le", 41, &[])] {
        let coding = [&["-c:v", "prores_ks", "-profile:v", profile, "-pix_fmt", pix, "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"][..], extra].concat();
        let (m, p) = (d.at(&format!("{name}.mov")), d.at(&format!("{name}-new.mov")));
        if !make(&m, "testsrc2=size=320x180:rate=25,trim=end_frame=50", &coding, TONE) {
            return pn_base::skips::missing("ffmpeg");
        }
        assert!(make(&p, "mandelbrot=size=320x180:rate=25,trim=end_frame=8", &["-c:v", "prores_ks", "-profile:v", profile, "-pix_fmt", pix, "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"], &[]));
        assert_eq!((patch::problem(&m), patch::facts(&m).unwrap().0), (None, 50));
        let (was, new, heard, (old, facts), old_bytes) = (packets(&m), packets(&p), sound(&m), others(&m), read(&m));
        let out = d.at(&format!("{name}-patched.mov"));
        let (bytes, at) = patch::patch_to(&m, &p, start, &out, pn_base::Taken::Fail).unwrap();
        assert_eq!((at.clone(), std::fs::metadata(&at).unwrap().len()), (out.clone(), bytes));
        assert_eq!(read(&m), old_bytes, "the master itself is untouched");
        let now = packets(&out);
        assert_eq!(now.len(), 50);
        for (i, x) in now.iter().enumerate() {
            let inside = (start..start + 8).contains(&i);
            assert!(*x == if inside { new[i - start].clone() } else { was[i].clone() }, "{name}: picture {i}");
        }
        assert!(sound(&out) == heard, "{name}: the sound");
        let (hashes, said) = others(&out);
        assert_eq!(said, facts, "{name}: what others say of the file");
        assert!((0..50).all(|i| (hashes[i] == old[i]) != (start..start + 8).contains(&i)), "{name}: the pictures that others see");
        // what was replaced is not in the file any more
        let b = read(&out);
        assert!(!holds(&b, &was[start + 3][100..400]) && holds(&b, &was[(start + 20) % 50][100..400]), "{name}");
        // and again, over the new ones and their neighbours, in the place of the file itself
        let (again, at) = patch::patch(&out, &p, start + 1, pn_base::Taken::Replace).unwrap();
        assert!(at == out && std::fs::metadata(&out).unwrap().len() == again);
        let now = packets(&out);
        assert!(now[start] == new[0] && (0..8).all(|k| now[start + 1 + k] == new[k]) && (0..50).filter(|i| !(start..start + 9).contains(i)).all(|i| now[i] == was[i]));
        others(&out);
        // Pounce and the system decode it
        let o = Command::new("/usr/bin/avconvert").args(["--preset", "PresetPassthrough", "--source"]).arg(&out).arg("--output").arg(d.at("through.mov")).output();
        if let Ok(o) = o {
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            assert_eq!(packets(&d.at("through.mov")), now);
            std::fs::remove_file(d.at("through.mov")).unwrap();
        }
    }
}
/// Pictures of H.264 and H.265 that stand alone: those of another encoder's settings bring their own.
#[test]
fn pictures_that_stand_alone() {
    let d = Dir::new("intra");
    for (name, ext, a, b) in [
        ("avc", "mp4", &["-c:v", "libx264", "-g", "1", "-bf", "0", "-qp", "20", "-pix_fmt", "yuv420p"][..], &["-c:v", "libx264", "-g", "1", "-bf", "0", "-qp", "30", "-pix_fmt", "yuv420p", "-x264-params", "cabac=0"][..]),
        ("hevc", "mov", &["-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "keyint=1:log-level=error", "-tag:v", "hvc1", "-pix_fmt", "yuv420p10le"], &["-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "keyint=1:log-level=error:sao=1:ctu=32", "-tag:v", "hvc1", "-pix_fmt", "yuv420p10le"]),
    ] {
        let (m, p) = (d.at(&format!("{name}.{ext}")), d.at(&format!("{name}-new.{ext}")));
        if !make(&m, "testsrc2=size=320x180:rate=25,trim=end_frame=30", a, &[]) {
            return pn_base::skips::missing("ffmpeg");
        }
        assert!(make(&p, "mandelbrot=size=320x180:rate=25,trim=end_frame=5", b, &[]));
        let (was, new, (old, _), (theirs, _)) = (packets(&m), packets(&p), others(&m), others(&p));
        let out = d.at(&format!("{name}-patched.{ext}"));
        patch::patch_to(&m, &p, 12, &out, pn_base::Taken::Fail).unwrap();
        let now = packets(&out);
        assert!((0..30).all(|i| now[i] == if (12..17).contains(&i) { new[i - 12].clone() } else { was[i].clone() }));
        // others see the pictures of both
        let (hashes, _) = others(&out);
        for i in 0..30 {
            let want = if (12..17).contains(&i) { &theirs[i - 12] } else { &old[i] };
            assert_eq!(&hashes[i], want, "{name}: picture {i}");
        }
    }
}
#[test]
fn what_cannot_be_patched_says_why_and_changes_nothing() {
    let d = Dir::new("no");
    let pr = |pix: &'static str| ["-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", pix, "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"];
    let (m, long, small, deep, red, other) = (d.at("m.mov"), d.at("long.mov"), d.at("small.mov"), d.at("deep.mov"), d.at("red.mov"), d.at("avc.mov"));
    if !make(&m, "testsrc2=size=320x180:rate=25,trim=end_frame=20", &pr("yuv422p10le"), &[]) {
        return pn_base::skips::missing("ffmpeg");
    }
    assert!(make(&long, "testsrc2=size=320x180:rate=25,trim=end_frame=20", &["-c:v", "libx264", "-g", "10", "-pix_fmt", "yuv420p"], &[]));
    assert!(make(&small, "testsrc2=size=160x90:rate=25,trim=end_frame=3", &pr("yuv422p10le"), &[]));
    assert!(make(&deep, "testsrc2=size=320x180:rate=25,trim=end_frame=3", &pr("yuv444p10le"), &[]));
    assert!(make(&red, "testsrc2=size=320x180:rate=25,trim=end_frame=3", &["-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le", "-color_primaries", "bt2020", "-color_trc", "smpte2084", "-colorspace", "bt2020nc"], &[]));
    assert!(make(&other, "testsrc2=size=320x180:rate=25,trim=end_frame=3", &["-c:v", "libx264", "-g", "1", "-pix_fmt", "yuv420p"], &[]));
    let before = read(&m);
    for (p, at, why) in [(&small, 0, "160 × 90"), (&deep, 0, "sampling"), (&red, 0, "colour"), (&other, 0, "avc1"), (&m, 1, "do not lie in")] {
        let e = format!("{:#}", patch::patch_to(&m, p, at, &d.at("out.mov"), pn_base::Taken::Fail).unwrap_err());
        assert!(e.contains(why) || p == &deep && e.contains("ap4h"), "{}: {e}", p.display());
    }
    assert!(patch::problem(&long).is_some_and(|e| e.contains("stand alone")), "{:?}", patch::problem(&long));
    std::fs::write(d.at("t.mov"), b"nothing at all").unwrap();
    assert!(patch::problem(&d.at("t.mov")).is_some() && !d.at("out.mov").exists() && read(&m) == before);
    // damage in the header of the movie: refused or patched, never a panic
    let mut x = before.clone();
    let moov = x.windows(4).position(|w| w == b"moov").unwrap();
    let piece = d.at("piece.mov");
    assert!(make(&piece, "mandelbrot=size=320x180:rate=25,trim=end_frame=3", &pr("yuv422p10le"), &[]));
    let mut r = 7u32;
    for _ in 0..300 {
        x.copy_from_slice(&before);
        for _ in 0..3 {
            r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = moov + 4 + (r >> 8) as usize % (x.len() - moov - 4);
            x[at] = (r >> 24) as u8;
        }
        let f = d.at("damaged.mov");
        std::fs::write(&f, &x).unwrap();
        let _ = patch::patch_to(&f, &piece, 4, &d.at("maybe.mov"), pn_base::Taken::Replace);
    }
}
/// What can be taken as it is: whole groups, all of whose pictures are shown, from one on that begins with an IDR; an open one behind the one that it needs.
#[test]
fn groups_that_stand_for_themselves() {
    let d = Dir::new("groups");
    let make = |f: &std::path::Path, more: &str| {
        let x = format!("keyint=10:min-keyint=10:scenecut=0:bframes=2:{more}");
        std::process::Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=160x90:rate=25,trim=end_frame=60", "-c:v", "libx264", "-preset", "veryfast", "-x264-params", &x, "-pix_fmt", "yuv420p"]).arg(f).status().is_ok_and(|s| s.success())
    };
    let (shut, open, cut) = (d.at("shut.mp4"), d.at("open.mp4"), d.at("cut.mp4"));
    if !make(&shut, "open-gop=0") {
        return pn_base::skips::missing("ffmpeg");
    }
    assert!(make(&open, "open-gop=1"));
    // begun in the middle of a group: what stands before it is decoded and not shown
    assert!(std::process::Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "error", "-y", "-ss", "0.16", "-i"]).arg(&shut).args(["-c", "copy"]).arg(&cut).status().is_ok_and(|s| s.success()));
    let x = pn_media::Copyable::open(&shut, 0).unwrap();
    assert_eq!((x.frames(), x.whole(0, 60), x.whole(1, 60), x.whole(0, 59), x.whole(3, 19)), (60, Some((0, 60)), Some((10, 60)), Some((0, 50)), None));
    let x = pn_media::Copyable::open(&cut, 0).unwrap();
    assert_eq!((x.frames(), x.whole(0, 56), x.whole(0, 10)), (56, Some((6, 56)), None), "a group that is shown in part");
    assert_eq!((x.ends(6, 30), x.ends(6, 8)), (26, 8));
    // of open groups the first one needs nothing before it, and the others what lies before them
    let x = pn_media::Copyable::open(&open, 0).unwrap();
    let w = x.whole(0, 60);
    assert_eq!((w, x.whole(1, 60), x.whole(0, 5)), (Some((0, 60)), None, None));
    let parts = x.whole(0, 35).unwrap();
    assert!(parts.0 == 0 && (20..=35).contains(&parts.1), "{parts:?}");
    let v = x.packets(0, parts.1, 0).unwrap();
    assert!(v.len() == parts.1 && v[0].sync && v.iter().map(|p| p.frame).max() == Some(parts.1 as i64 - 1));
}
