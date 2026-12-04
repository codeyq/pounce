//! b-mend22: watched folders. A recording that grew twice is marked with the length that it had when it came (judge19's weak test: no test let an item
//! grow twice); what was read of it is of the whole from then on: a reader that is open, sound that is open.
use pn_base::*;
use pn_audio::Assets;
use pn_engine::Engine;
use pn_media::AudioAsset;
use pn_engine::watched::{REST, poll};
use pn_model::*;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/m22-media").join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn engine() -> Arc<Engine> {
    Engine::with(Document::new(Project { uuid: new_uuid(), next_id: 10, ..Default::default() }))
}
fn made(d: &Path, name: &str, args: &[&str]) -> Option<Vec<u8>> {
    let f = d.join(name);
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).args(["-threads", "4"]).arg(&f).status().is_ok_and(|s| s.success());
    if !ok {
        skips::missing("ffmpeg");
        return None;
    }
    std::fs::read(&f).ok()
}
/// Polls at t0 + ms.
struct Clock {
    e: Arc<Engine>,
    t0: Instant,
    ms: u64,
}
impl Clock {
    fn run(&mut self, span: u64, step: u64) -> usize {
        let end = self.ms + span;
        let mut n = 0;
        while self.ms < end {
            n += poll(&self.e, self.t0 + Duration::from_millis(self.ms), REST).len();
            self.ms += step;
        }
        n
    }
}
/// A transport stream that comes as a third, grows to two thirds and to the whole, its writer pausing longer than the folder waits each time: one item,
/// as long as the file, marked with how long it was when it came, in two steps; the sound that the mixer had open of the part is of the whole.
#[test]
fn what_grows_twice_says_how_long_it_was_when_it_came() {
    let src = dir("twice-src");
    let Some(data) = made(&src, "a.ts", &["-f", "lavfi", "-i", "testsrc2=size=160x90:rate=25,trim=end_frame=150", "-f", "lavfi", "-i", "sine=440:d=6:r=48000", "-c:v", "libx264", "-g", "25", "-c:a", "aac", "-shortest", "-f", "mpegts"]) else { return };
    let d = dir("twice");
    let e = engine();
    e.watched.begin(e.doc.opened(), &d, 0);
    e.watched.wait(&d, Some(Duration::from_secs(3)));
    let mut c = Clock { e: e.clone(), t0: Instant::now(), ms: 0 };
    let f = d.join("a.ts");
    let at = |k: usize| (data.len() * k / 3) / 188 * 188;
    std::fs::write(&f, &data[..at(1)]).unwrap();
    assert_eq!(c.run(8000, 500), 1, "the first part comes");
    let first = e.doc.snapshot().media.values().next().unwrap().info.duration;
    // the sound of the part is open in the mixer
    let m = e.doc.snapshot().media.values().next().unwrap().clone();
    let part = e.sound.assets.get(&m, 0, 48_000).map(|a| a.frames());
    std::fs::write(&f, &data[..at(2)]).unwrap();
    c.run(10_000, 500);
    std::fs::write(&f, &data).unwrap();
    c.run(10_000, 500);
    let p = e.doc.snapshot();
    let all: Vec<&Arc<MediaItem>> = p.media.values().collect();
    assert_eq!(all.len(), 1, "one item");
    let m = all[0];
    let grew = m.grew.expect("marked");
    eprintln!("came {:.2} s, now {:.2} s, said to have been {:.2} s; sound of the part {part:?}", first.secs(), m.info.duration.secs(), grew.was.secs());
    assert!((m.info.duration.secs() - 6.0).abs() < 0.1, "as long as the file: {:?}", m.info.duration);
    assert!((grew.was - first).abs() < Time::SECOND / 100, "it came {:.2} s long and is said to have been {:.2} s", first.secs(), grew.was.secs());
    assert_eq!(e.doc.history().iter().filter(|h| h.label.starts_with("Watch folder")).count(), 3, "it came and grew twice: three steps");
    // what the mixer opens of it now is the whole
    let now = e.sound.assets.get(m, 0, 48_000).map(|a| a.frames());
    assert!(now.is_some_and(|n| n as f64 > 5.9 * 48_000.0), "the sound open of it is of the part: {now:?} frames");
}
