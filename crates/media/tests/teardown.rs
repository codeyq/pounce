//! Closing many files in one moment, as closing a project does.
mod common;
use common::*;
use pn_media::*;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Descriptors of this process that are open on files of a folder.
fn files(under: &Path) -> usize {
    let want = under.canonicalize().unwrap();
    (0..8192)
        .filter(|fd| {
            let mut b = [0u8; 1024];
            // SAFETY: F_GETPATH writes at most MAXPATHLEN bytes into the buffer.
            let r = unsafe { libc::fcntl(*fd, libc::F_GETPATH, b.as_mut_ptr()) };
            let name = std::ffi::CStr::from_bytes_until_nul(&b).ok().and_then(|c| c.to_str().ok());
            r == 0 && name.is_some_and(|c| Path::new(c).starts_with(&want))
        })
        .count()
}
/// All decoders of a hundred files are given back in the same moment: none is left behind with its file, and the card can be ejected.
#[test]
fn many_files_closed_at_once() {
    home();
    let p = make("burst.mp4", |o| {
        let src = source(640, 360, "25", 120);
        let codec = ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-g", "25", "-bf", "2", "-movflags", "faststart"];
        run("ffmpeg", &[&["-v", "error", "-y", "-f", "lavfi", "-i", &src][..], &codec, &[o]].concat());
    });
    let Some(p) = p else { return };
    let d = dir().join("out").join(format!("{}-burst", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let name = |i: usize| d.join(format!("{i:03}.mp4"));
    for i in 0..100 {
        std::fs::copy(&p, name(i)).unwrap();
    }
    let open = |i: usize| open_video(&name(i), 0, OpenOptions::default()).unwrap();
    for round in 0..2 {
        cache::clear();
        let all: Vec<Arc<dyn VideoSource>> = (0..100).map(open).collect();
        // places apart from each other have decoders of their own
        for s in &all {
            [60, 10, 100].iter().for_each(|i| drop(s.get(*i).unwrap()));
        }
        assert!(files(&d) > 50, "{} files are open, too few for this test", files(&d));
        drop(all);
        let t = Instant::now();
        while files(&d) > 0 {
            assert!(t.elapsed() < Duration::from_secs(30), "round {round}: {} files stay open", files(&d));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(release(&d).is_empty());
    }
    std::fs::remove_dir_all(&d).unwrap();
}
