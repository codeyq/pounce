//! b-mend53, `out-smart-copy`: which pictures of a recording of H.264 are I pictures that are no IDR (Rec. ITU-T H.264, 7.4.1 and table 7-6), so that a render that
//! encodes a whole and untouched group of them says why. The recording is made by x264 (software) with closed groups and a change of scene inside of
//! min-keyint, as judge 42b made it: no encoder of the system.
use pn_media::Copyable;
use std::path::Path;
use std::process::Command;

/// Three scenes of 35, 35 and 30 frames: frame 35 is an I picture that is no IDR, frame 70 an IDR (judge42b_copy).
fn make(f: &Path) -> bool {
    Command::new("ffmpeg").args(["-timelimit", "600"])
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25,trim=end_frame=35", "-f", "lavfi", "-i", "mandelbrot=size=320x180:rate=25,trim=end_frame=35"])
        .args(["-f", "lavfi", "-i", "testsrc=size=320x180:rate=25,trim=end_frame=30"])
        .args(["-filter_complex", "[0][1][2]concat=n=3:v=1:a=0,format=yuv420p"])
        .args(["-c:v", "libx264", "-x264-params", "keyint=100:min-keyint=100:scenecut=40:open-gop=0:bframes=2:ref=3", "-qp", "14", "-threads", "4"])
        .arg(f)
        .status()
        .is_ok_and(|s| s.success())
}
/// Which pictures are I pictures, as another program reads them (ffprobe: key_frame, pict_type).
fn kinds(f: &Path) -> Vec<char> {
    let o = Command::new("ffprobe").args(["-v", "error", "-select_streams", "v", "-show_entries", "frame=pict_type,key_frame", "-of", "csv"]).arg(f).output().unwrap();
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .map(|l| match l.split(',').collect::<Vec<_>>()[..] {
            [_, "1", ..] => 'K',
            [_, _, t, ..] if t.starts_with('I') => 'I',
            _ => '.',
        })
        .collect()
}

#[test]
fn an_i_picture_that_is_no_idr_is_known() {
    let d = std::env::temp_dir().join(format!("pn-bm53-idr-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("0.mp4");
    if !make(&f) {
        let _ = std::fs::remove_dir_all(&d);
        return pn_base::skips::missing("ffmpeg");
    }
    let ks = kinds(&f);
    let c = Copyable::open(&f, 0).unwrap();
    let no_idr: Vec<usize> = (0..c.frames()).filter(|i| c.no_idr(*i)).collect();
    let want: Vec<usize> = ks.iter().enumerate().filter(|(_, k)| **k == 'I').map(|x| x.0).collect();
    std::fs::remove_dir_all(&d).unwrap();
    assert_eq!((ks[0], ks[35], ks[70]), ('K', 'I', 'K'), "the fixture: {}", ks.iter().collect::<String>());
    assert_eq!(no_idr, want, "I pictures that are no IDR, as ffprobe sees them: {}", ks.iter().collect::<String>());
}
