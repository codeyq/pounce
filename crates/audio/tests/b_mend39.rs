//! The disk is full with the last piece of a recording, in the moment in which it is stopped: it ends, with everything that got onto the disk. No disk is filled: a process of
//! its own may write no file beyond a length (ulimit -f). No device is opened.
use pn_audio::record::{Fake, Recorder, Source};
use std::sync::Arc;
use std::time::{Duration, Instant};

const NAME: &str = "the_disk_is_full_when_it_is_stopped";
/// Beyond so many blocks (of 512 bytes or of 1024, as the shell has it) a file does not grow.
const MOST: usize = 300;
#[test]
fn the_disk_is_full_when_it_is_stopped() {
    if std::env::var_os("M39_LIMITED").is_none() {
        let me = std::env::current_exe().unwrap();
        let mut c = std::process::Command::new("/bin/sh").args(["-c", &format!("trap '' XFSZ; ulimit -f {MOST}; exec \"$0\" \"$@\"")]).arg(me).args([NAME, "--exact", "--nocapture"]).env("M39_LIMITED", "1").spawn().unwrap();
        let t = Instant::now();
        loop {
            if let Some(s) = c.try_wait().unwrap() {
                return assert!(s.success(), "red in the process of its own, see above");
            }
            if t.elapsed() > Duration::from_secs(30) {
                let _ = std::process::Command::new("/bin/kill").arg("-TERM").arg(c.id().to_string()).status();
                let _ = c.wait();
                panic!("it does not end")
            }
            std::thread::sleep(Duration::from_millis(20))
        }
    }
    let dir = std::env::temp_dir().join(format!("pn-m39-full-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for by_host in [false, true] {
        let f = Fake::new(1, 48000.0);
        let mut r = Recorder::open(&Source::Fake(f.clone()), Arc::default()).unwrap();
        r.by_host = by_host;
        let p = dir.join(format!("{by_host}.wav"));
        r.start(&p).unwrap();
        // three seconds come at once, and it is stopped in the same moment
        let t0 = Recorder::now();
        (0..300).for_each(|n| f.push(&[0.25; 480], t0 + n * 10_000_000));
        let t = Instant::now();
        let o = r.stop().unwrap();
        println!("{by_host}: {:.2} s, {o:?}", t.elapsed().as_secs_f64());
        assert!(t.elapsed() < Duration::from_secs(5) && o.broke.contains("os error 27"), "{o:?}");
        let b = std::fs::read(&p).unwrap();
        let told = u32::from_le_bytes(b[76..80].try_into().unwrap()) as usize;
        assert!(o.frames as usize * 4 == told && b.len() == 80 + told && [512, 1024].iter().any(|n| (MOST * n - 3..=MOST * n).contains(&b.len())), "everything that got onto the disk: {} frames, {told} bytes told, {} there", o.frames, b.len());
        assert!(b[80..].chunks(4).skip(100).all(|v| v == 0.25f32.to_le_bytes()));
        std::fs::remove_file(&p).unwrap();
    }
    std::fs::remove_dir(&dir).unwrap();
}
