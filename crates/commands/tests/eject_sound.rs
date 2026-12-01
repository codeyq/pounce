//! Somebody pauses and presses Eject: a sound that only waits to be prepared keeps no card (`media_release eject`). Whatever the Mac is busy with: the
//! turn is held by the test.
#![cfg(debug_assertions)]
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::disks::Disks;
use pn_engine::files::{Volume, VolumeKind};
use pn_media::inject::{Turn, hold_sound};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Fake(Volume, parking_lot::Mutex<u32>);
impl Disks for Fake {
    fn volumes(&self) -> Vec<Volume> {
        vec![self.0.clone()]
    }
    fn unmount(&self, _: &Volume) -> Result<(bool, String)> {
        *self.1.lock() += 1;
        Ok((true, String::new()))
    }
}
fn handles(f: &Path) -> usize {
    let o = std::process::Command::new("/usr/sbin/lsof").args(["-a", "-p", &std::process::id().to_string(), "--"]).arg(f).output().unwrap();
    String::from_utf8_lossy(&o.stdout).lines().skip(1).count()
}
#[test]
fn pause_and_eject() {
    let _home = Home::new();
    let d = std::env::temp_dir().join(format!("pounce-eject-sound-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("CARD")).unwrap();
    let d = d.canonicalize().unwrap();
    let f = d.join("CARD/a.wav");
    let data = vec![0u8; 96000 * 20];
    let mut w = b"RIFF".to_vec();
    w.extend((36 + data.len() as u32).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend([1, 0, 1, 0]);
    w.extend(48000u32.to_le_bytes());
    w.extend(96000u32.to_le_bytes());
    w.extend([2, 0, 16, 0]);
    w.extend(b"data");
    w.extend((data.len() as u32).to_le_bytes());
    w.extend(data);
    std::fs::write(&f, w).unwrap();
    let at = d.join("CARD").to_string_lossy().into_owned();
    let fake = Arc::new(Fake(Volume { path: at.clone(), name: "CARD".into(), kind: VolumeKind::External, total: 1, free: 1, read_only: false, fs: String::new(), card: None }, Default::default()));
    let app = App::new(Engine::new());
    app.engine.files.set_disks(fake.clone());
    app.engine.sound.set_silent();
    let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
    call("media_import", json!({"paths": [at]}));
    let media = *app.engine.doc.snapshot().media.keys().next().unwrap();
    call("timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{media}")]}));
    let held = hold_sound(Turn::Queue);
    app.engine.playback.play(1.0);
    // playing asks for the sound, which waits for its turn with the file open
    let t = Instant::now();
    while handles(&f) == 0 {
        assert!(t.elapsed() < Duration::from_secs(120), "the sound is not asked for");
        std::thread::sleep(Duration::from_millis(5));
    }
    let v = call("media_release", json!({"volume": at, "eject": true}));
    assert!(v["busy"][0]["state"] == "playing" && *fake.1.lock() == 0, "{v}");
    app.engine.playback.pause();
    let v = call("media_release", json!({"volume": at, "eject": true}));
    assert!(v["ok"] == true && v["ejected"] == "CARD", "nothing reads it any more: {v}");
    assert_eq!((*fake.1.lock(), handles(&f)), (1, 0));
    drop(held);
    drop(app);
    std::fs::remove_dir_all(&d).unwrap();
}
