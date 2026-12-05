//! fmt-lossless-misc: FFV1 whose colours have a quarter of the samples of a line or a column (4:1:1, 4:1:0) is refused when it is opened, with
//! words of its own; the renderer has no picture of it. Files of another program (ffmpeg, from outside), versions 1 and 3, MKV, AVI and MOV.
mod common;
use common::*;
use pn_media::*;

fn made(name: &str, fmt: &str, enc: &str) -> Option<std::path::PathBuf> {
    make(name, |o| {
        let src = format!("testsrc2=s=160x90:r=25:d=0.2,format={fmt}");
        let mut a = vec!["-v", "error", "-y", "-timelimit", "60", "-f", "lavfi", "-i", &src, "-pix_fmt", fmt];
        a.extend(enc.split(' '));
        a.push(o);
        drop(run("ffmpeg", &a));
    })
}
#[test]
fn colours_of_a_quarter_are_refused_when_opened() {
    let cases = [
        ("b_quarter_v3_411.mkv", "yuv411p", "-c:v ffv1 -level 3 -g 1"),
        ("b_quarter_v3_410.mkv", "yuv410p", "-c:v ffv1 -level 3 -g 1"),
        ("b_quarter_v1_411.avi", "yuv411p", "-c:v ffv1 -level 1 -g 1"),
        ("b_quarter_v3_410.mov", "yuv410p", "-c:v ffv1 -level 3 -g 5"),
        ("b_quarter_v1_410.mkv", "yuv410p", "-c:v ffv1 -level 1 -coder 1 -g 5"),
    ];
    for (name, fmt, enc) in cases {
        let Some(p) = made(name, fmt, enc) else { return pn_base::skips::missing("ffmpeg") };
        let e = open_video(&p, 0, OpenOptions::default()).err().unwrap_or_else(|| panic!("{name}: opened"));
        let said = format!("{e:#}");
        assert!(
            said.contains("FFV1 with colours of a quarter of a line or a column, or less (4:1:1, 4:1:0), is not read"),
            "{name}: {said}"
        );
        assert_eq!(MediaError::of(&e), Some(Fault::Decoder), "{name}");
    }
    // what has a half is opened as ever
    for (name, fmt, enc) in
        [("b_quarter_v1_420.avi", "yuv420p", "-c:v ffv1 -level 1 -g 1"), ("b_quarter_v3_422.mkv", "yuv422p", "-c:v ffv1 -level 3 -g 1")]
    {
        let Some(p) = made(name, fmt, enc) else { return };
        let s = open_video(&p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert!(s.get(1).is_ok(), "{name}");
    }
}
