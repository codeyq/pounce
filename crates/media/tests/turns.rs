//! Files that change their configuration all the time. On their own: so many decoders at once disturb those of other tests  M-4).
mod common;
use common::*;
use pn_media::*;
use std::sync::{Arc, Mutex};

static ALONE: Mutex<()> = Mutex::new(());
/// Two sizes that take turns, six frames each.
fn turns(parts: usize) -> Option<std::path::PathBuf> {
    make(&format!("turns{parts}.ts"), |o| {
        let part = |w: u32, h: u32| {
            let src = source(w, h, "2", 6);
            let codec = ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-g", "10", "-bf", "2", "-f", "mpegts", "-"];
            run("ffmpeg", &[&["-v", "error", "-f", "lavfi", "-i", &src][..], &codec].concat())
        };
        let two = [part(640, 360), part(960, 540)];
        std::fs::write(o, (0..parts).flat_map(|k| two[k % 2].clone()).collect::<Vec<u8>>()).unwrap();
    })
}
fn right(what: &str, i: i64, f: &VideoFrame) {
    let width = [640, 960][i as usize / 6 % 2];
    assert_eq!((f.index, f.concealed, f.pb.width(), number(f)), (i, false, width, Some(i % 6)), "{what} frame {i}");
}
/// Two hundred changes of the configuration in one file: every frame is the right one.
#[test]
fn the_size_changes_all_the_time() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(p) = turns(200) else { return };
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    assert_eq!(s.frame_count(), 1200);
    let check = |i: i64| right("", i, &s.get(i).unwrap_or_else(|e| panic!("frame {i}: {e:#}")));
    (0..1200).for_each(check);
    cache::clear();
    (0..1200).rev().for_each(check);
    cache::clear();
    (0..1200).for_each(|k| check(k * 541 % 1200));
    assert!(s.damage().is_empty());
}
/// A timeline of a hundred such clips.
#[test]
fn a_hundred_files_that_change_all_the_time() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(p) = turns(10) else { return };
    let d = dir().join("out").join(format!("{}-turns", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let all: Vec<Arc<dyn VideoSource>> = (0..100)
        .map(|k| {
            let q = d.join(format!("{k:03}.ts"));
            std::fs::copy(&p, &q).unwrap();
            open_video(&q, 0, OpenOptions::default()).unwrap()
        })
        .collect();
    for i in 0..60 {
        let list: Vec<_> = all.iter().map(|s| (s.clone(), i)).collect();
        let ask = Ask { limit: std::time::Duration::from_secs(120), ..Ask::default() };
        for (k, r) in need(&list, &ask).into_iter().enumerate() {
            right(&format!("file {k}"), i, &r.unwrap_or_else(|e| panic!("file {k} frame {i}: {e:#}")));
        }
    }
    drop(all);
    std::fs::remove_dir_all(d).unwrap();
}
