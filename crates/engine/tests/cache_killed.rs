//! A process that writes kept pictures is killed in the middle, again and again: what is there afterwards is whole, and the rest is swept away.
//! Only files: the child writes bytes that look like pictures. It draws nothing, uses no GPU and no encoder (docs/WORKING.md, rule 3), so nothing
//! here imports them.
use pn_engine::cache::store::{Raw, Store, encode_raw, whole};
use pn_render::identity::Key;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

const NAMES: u64 = 40;
fn key(n: u64) -> Key {
    Key([n.wrapping_mul(0x9e37_79b9_7f4a_7c15), n])
}
/// Bytes of picture `n`, always the same; large enough that a kill lands in the middle of one.
fn parts(n: u64) -> [Vec<u8>; 3] {
    let noise = |salt: u64, len: usize| -> Vec<u8> {
        let mut x = (n + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ salt;
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect()
    };
    [noise(1, 4096), noise(2, 2048), noise(3, 300_000 + n as usize * 50_000)]
}
fn files(d: &Path) -> Vec<PathBuf> {
    let sub = std::fs::read_dir(d).unwrap().flatten().filter(|e| e.file_name().len() == 2);
    sub.flat_map(|e| std::fs::read_dir(e.path()).unwrap().flatten()).map(|e| e.path()).collect()
}
fn partial(d: &Path) -> usize {
    files(d).iter().filter(|f| f.to_string_lossy().contains(".part-")).count()
}
/// What the child does, for ever: files are replaced while the parent reads.
fn write_for_ever(d: PathBuf) -> ! {
    let s = Store::new(d, 1 << 40, 0);
    let all: Vec<[Vec<u8>; 3]> = (0..NAMES).map(parts).collect();
    let mut n = 0;
    loop {
        let [a, b, c] = &all[n as usize];
        s.remove(key(n));
        s.put_raw(key(n), &Raw { w: 64, h: 64, parts: [a, b, c], shift: Default::default() }, 0).unwrap().unwrap();
        s.own("a-project", "Film", &[key(n)]);
        n = (n + 1) % NAMES;
    }
}
#[test]
fn killed_while_writing() {
    if let Some(d) = std::env::var_os("POUNCE_TEST_WRITE_FILES") {
        write_for_ever(d.into())
    }
    let d = std::env::temp_dir().join(format!("pn-killed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let want: Vec<[Vec<u8>; 3]> = (0..NAMES).map(parts).collect();
    let s = Store::new(d.clone(), 1 << 40, 0);
    let there = |n: u64| s.read(key(n), |v| whole(key(n), v).map(|r| r.parts.map(<[u8]>::to_vec)));
    let (mut read, mut left) = (0, 0);
    for round in 0..12u64 {
        let mut c = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "killed_while_writing"])
            .env("POUNCE_TEST_WRITE_FILES", &d)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let t = Instant::now();
        while !(0..NAMES).any(|n| there(n).is_some()) {
            assert!(c.try_wait().unwrap().is_none(), "round {round}: it ended by itself");
            assert!(t.elapsed() < Duration::from_secs(60), "round {round}: it writes nothing");
            std::thread::sleep(Duration::from_millis(2));
        }
        std::thread::sleep(Duration::from_millis(30 + round * 17));
        // only bytes of a test are at stake: nothing is drawn or encoded there
        c.kill().unwrap();
        c.wait().unwrap();
        for n in 0..NAMES {
            if let Some(x) = there(n) {
                assert!(x == want[n as usize], "round {round}: picture {n}");
                read += 1;
            }
        }
        left += (partial(&d) > 0) as u32;
    }
    assert!(read > 12, "{read} pictures were read");
    assert_eq!(s.spoiled.load(Relaxed), 0, "nobody ever sees half a file");
    // the list of a project is read in whole keys, whatever was cut off
    let t = Store::new(d.clone(), 1 << 40, 0);
    t.own("a-project", "Film", &[key(0)]);
    assert_eq!(std::fs::metadata(d.join("projects/a-project")).unwrap().len() % 16, 0);
    // what was cut off goes when somebody writes there next
    for n in 0..NAMES {
        let [a, b, c] = &want[n as usize];
        t.remove(key(n));
        t.put_raw(key(n), &Raw { w: 64, h: 64, parts: [a, b, c], shift: Default::default() }, 0).unwrap().unwrap();
        let name = format!("{}.pnpic", key(n));
        let f = files(&d).into_iter().find(|f| f.file_name().is_some_and(|x| *x == *name)).unwrap();
        assert!(std::fs::read(f).unwrap() == encode_raw(key(n), &Raw { w: 64, h: 64, parts: [a, b, c], shift: Default::default() }));
    }
    assert_eq!(partial(&d), 0, "what killed writers left is swept away");
    eprintln!("12 kills, {left} left a partial file, {read} pictures read whole");
    let _ = std::fs::remove_dir_all(&d);
}
