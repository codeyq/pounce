//! Files that are still being written (media-growing) are read on from where the last look ended: what is known then is what a file of the same bytes says that is
//! opened for the first time, whatever the last piece ended in.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

fn made(name: &str, args: &[&str]) -> Option<PathBuf> {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/demux-growing");
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join(name);
    if !p.exists() {
        let tmp = d.join(format!("tmp-{}-{name}", std::process::id()));
        let ok = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).args(["-threads", "2"]).arg(&tmp).status().is_ok_and(|s| s.success());
        if !ok {
            pn_base::skips::missing("ffmpeg");
            return None;
        }
        std::fs::rename(&tmp, &p).unwrap();
    }
    Some(p)
}
/// Everything that is known of the samples of a file.
fn known(p: &Path) -> Vec<String> {
    let c = match pn_demux::open(p) {
        Ok(c) => c,
        Err(e) => return vec![e.to_string().replace(&p.display().to_string(), "")],
    };
    let one = |t: &pn_demux::Track| format!("{} {:?} {:?} {:?} {:?}", t.codec, t.start, t.duration, t.video.as_ref().map(|v| (v.coded_w, v.coded_h)), t.samples.iter().map(|s| (s.offset, s.size, s.pts, s.dts, s.sync)).collect::<Vec<_>>());
    c.tracks.iter().map(one).collect()
}
#[test]
fn what_is_read_on_is_what_is_read_at_once() {
    let src = ["-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=25,noise=alls=40:allf=t,trim=end_frame=150", "-f", "lavfi", "-i", "sine=440:d=6:r=48000"];
    let ts = [&src[..], &["-c:v", "libx264", "-preset", "ultrafast", "-b:v", "60M", "-maxrate", "60M", "-bufsize", "10M", "-g", "12", "-bf", "2", "-pix_fmt", "yuv420p", "-c:a", "aac", "-f", "mpegts"]].concat();
    let mxf = [&src[..], &["-c:v", "mpeg2video", "-b:v", "50M", "-g", "12", "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le", "-f", "mxf"]].concat();
    for (name, args) in [("grow.ts", ts), ("grow.mxf", mxf)] {
        let Some(whole) = made(name, &args) else { return };
        let b = std::fs::read(&whole).unwrap();
        let dir = whole.parent().unwrap();
        let (path, other) = (dir.join(format!("{}-a-{name}", std::process::id())), dir.join(format!("{}-b-{name}", std::process::id())));
        // (opened twice where it is, as a look and whoever shows it do; pieces end anywhere)
        let ends = [3usize, 35, 36, 50, 51, 52, 70, 90, 100, 100];
        let mut at = 0;
        let mut f = std::fs::File::create(&path).unwrap();
        for (k, e) in ends.iter().enumerate() {
            let to = (b.len() * e / 100 + 7 * k).min(b.len());
            // (every other one with a packet)
            let to = if k % 2 == 0 { to / 188 * 188 } else { to };
            f.write_all(&b[at..to]).unwrap();
            at = to;
            std::fs::write(&other, &b[..to]).unwrap();
            let want = known(&other);
            std::fs::remove_file(&other).unwrap();
            for look in 0..2 {
                let is = known(&path);
                let first = is.iter().zip(&want).position(|(a, b)| a != b);
                assert!(is == want, "{name}, {to} bytes, look {look}: track {first:?} of {} and {}", is.len(), want.len());
            }
        }
        // another recording in the place of it (the file keeps its number): nothing of the first one is left
        drop(f);
        // (a longer one, whose second half is the first one's beginning)
        let n = b.len() / 5 / 188 * 188;
        let o = [&b[..n], &b[2 * n..], &b[..2 * n]].concat();
        std::fs::write(&path, &o).unwrap();
        std::fs::write(&other, &o).unwrap();
        assert!(known(&path) == known(&other), "{name}: another recording");
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(&other).unwrap();
    }
}
