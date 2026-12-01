//! "Clear cache" takes away what Pounce made and nothing else. The place of the cache is a folder that a person chose: it may hold anything,
//! also in folders that have the names Pounce uses. A file of its own, because the place of the cache belongs to the whole process.
use pn_commands::App;
use pn_engine::Engine;
use pn_ui::prelude::*;
use pn_views::shell::Shell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Every file below a folder with its bytes, every empty folder and every link, by path.
fn tree(d: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let Ok(list) = std::fs::read_dir(d) else { return out };
    for p in list.flatten().map(|e| e.path()) {
        let m = std::fs::symlink_metadata(&p).unwrap();
        if m.is_symlink() {
            out.insert(p.clone(), std::fs::read_link(&p).unwrap().to_string_lossy().into_owned().into_bytes());
        } else if m.is_dir() {
            let t = tree(&p);
            if t.is_empty() {
                out.insert(p, vec![]);
            }
            out.extend(t);
        } else {
            out.insert(p.clone(), std::fs::read(&p).unwrap());
        }
    }
    out
}
fn write(p: PathBuf, text: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}
#[test]
fn foreign_files_survive_clearing_the_cache() {
    let home = pn_base::Home::new();
    let (dir, outside) = (home.path().join("chosen"), home.path().join("outside"));
    for f in [
        "Wedding.mov",
        "notes.txt",
        ".hidden",
        "Album/a.jpg",
        "Album/deep/b.jpg",
        // folders that Pounce has as well, with files of somebody else
        "audio/my song.wav",
        "audio/deep/take 1.wav",
        "proxies/old edit.mov",
        "masks/mask.png",
        "stabilize/readme.txt",
        "spool/letter.txt",
        "thumbs/me.jpg",
    ] {
        write(dir.join(f), f);
    }
    std::fs::create_dir_all(dir.join("empty")).unwrap();
    write(outside.join("keep.txt"), "kept");
    std::os::unix::fs::symlink(&outside, dir.join("link")).unwrap();
    let foreign = tree(&dir);
    let mut sh = Shell::new(App::new(Engine::new()));
    let mut h = Headless::new(1728.0, 1117.0, 1.0);
    let mut step = |sh: &mut Shell| h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    step(&mut sh);
    sh.s.real = true;
    let mut p = sh.s.prefs.clone();
    p.cache_dir = dir.to_string_lossy().into_owned();
    sh.s.set_prefs(p);
    // a folder of Pounce's own in the place
    assert_eq!(pn_base::cache_dir(), dir.join(pn_base::cache::FOLDER));
    // something of Pounce's own: sound that was conformed to another rate
    let wav = outside.join("tone.wav");
    let x: Vec<f32> = (0..48000).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
    pn_media::write_wav(&wav, 48000, 1, 16, &x).unwrap();
    let a = pn_media::open_audio(&wav, 0, 44100).unwrap();
    a.wait_ready(a.frames()).unwrap();
    drop(a);
    let own: Vec<PathBuf> = tree(&dir).into_keys().filter(|p| !foreign.contains_key(p) && !p.ends_with(pn_base::cache::MARKER)).collect();
    assert!(!own.is_empty(), "the cache is used");
    let outer = tree(&outside);
    h.ui.run("cache.clear");
    let t0 = Instant::now();
    // it is asked, and somebody says yes
    while sh.s.win.ask.is_empty() {
        assert!(t0.elapsed() < Duration::from_secs(60), "nothing is asked");
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        std::thread::sleep(Duration::from_millis(5));
    }
    h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    let yes = h.tree().nodes.iter().find(|n| n.label == sh.s.win.ask[0].proceed && n.role == Role::Button && !n.visible.is_empty()).map(|n| n.path.clone()).expect("the button");
    h.run(&format!("click {yes}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
    let mut idle = 0;
    while idle < 20 {
        assert!(t0.elapsed() < Duration::from_secs(60), "it does not end");
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        std::thread::sleep(Duration::from_millis(5));
        idle = if sh.s.tasks.running() == 0 { idle + 1 } else { 0 };
    }
    let now = tree(&dir);
    let lost: Vec<&PathBuf> = foreign.keys().filter(|p| now.get(*p) != foreign.get(*p)).collect();
    assert!(lost.is_empty(), "lost or changed: {lost:#?}");
    assert!(dir.is_dir() && tree(&outside) == outer, "behind a link");
    let left: Vec<&PathBuf> = own.iter().filter(|p| p.exists()).collect();
    assert!(left.is_empty(), "its own files are still there: {left:#?}");
}
