//! Whether every picture of a movie is always the same one, whatever else the Mac does: `cargo run -p pn-media --example same_frames -- file [readers] [passes]`.
use pn_media::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// What is in every plane of a picture.
fn mark(f: &VideoFrame) -> [u64; 2] {
    let of = |k: usize| f.pb.map_read(k, |d, _| d.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))).unwrap_or(0);
    [of(0), if f.pb.planes() > 2 { of(2) } else { 0 }]
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let file = Path::new(&a[0]);
    let n = |i: usize, d: usize| a.get(i).and_then(|x| x.parse().ok()).unwrap_or(d);
    let (readers, passes) = (n(1, 8), n(2, 50));
    let all = |p: &Path| {
        let s = open_video(p, 0, OpenOptions::default()).unwrap();
        let v: Vec<[u64; 2]> = (0..s.info().frames).map(|i| mark(&s.get(i).unwrap())).collect();
        v
    };
    let want = all(file);
    println!("{} pictures, {}", want.len(), String::from_utf8_lossy(&open_video(file, 0, OpenOptions::default()).unwrap().get(0).unwrap().pb.format().to_be_bytes()));
    let dir = std::env::temp_dir().join(format!("pn-same-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (read, wrong) = (AtomicU64::new(0), AtomicU64::new(0));
    std::thread::scope(|t| {
        for r in 0..readers {
            let (dir, want, read, wrong): (PathBuf, _, _, _) = (dir.clone(), &want, &read, &wrong);
            t.spawn(move || {
                let mine = dir.join(format!("{r}.mov"));
                std::fs::copy(file, &mine).unwrap();
                for _ in 0..passes {
                    let s = open_video(&mine, 0, OpenOptions::default()).unwrap();
                    cache::clear();
                    for i in 0..s.info().frames {
                        let m = mark(&s.get(i).unwrap());
                        read.fetch_add(1, Relaxed);
                        let w = want[i as usize];
                        if m != w {
                            let is = |k: usize| want.iter().position(|x| x[k] == m[k]);
                            println!("picture {i}: that of {:?}, its alpha {:?}", is(0), is(1));
                            wrong.fetch_add(1, Relaxed);
                        }
                    }
                }
            });
        }
    });
    let _ = std::fs::remove_dir_all(&dir);
    println!("{} of {} wrong", wrong.load(Relaxed), read.load(Relaxed));
}
