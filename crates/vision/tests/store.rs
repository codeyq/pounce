//! Stabilisations in memory: whoever draws never waits, and what took long is not made twice.
use pn_base::*;
use pn_vision::camera::{CameraPath, Model, Motion};
use pn_vision::geom::{Mat3, Pose};
use pn_vision::stabilize::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Normally distributed numbers.
struct Rng(u64);
impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn normal(&mut self) -> f64 {
        (-2.0 * self.unit().max(1e-12).ln()).sqrt() * (std::f64::consts::TAU * self.unit()).cos()
    }
}
const MEDIA: u64 = 0x2222_3333_4444_5555;
/// What is in memory is shared by all tests of this file.
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn home() -> PathBuf {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/vision/store");
    set_cache_dir(Some(d.clone()));
    d
}
fn measured(n: usize, seed: u64) -> Stabilization {
    let mut r = Rng(88172645463325252 + seed);
    let motion = (0..n)
        .map(|i| {
            let p = Pose { pos: [r.normal() * 0.004, r.normal() * 0.004], rotation: r.normal() * 0.002, ..Default::default() };
            Motion {
                m: if i == 0 { Mat3::ID } else { p.matrix([0.0; 2]) },
                confidence: 1.0,
                cut: i > 0 && i % 4000 == 0,
                sigma: 0.0,
                depth: None,
            }
        })
        .collect();
    let path = CameraPath { first: 0, aspect: 16.0 / 9.0, model: Model::Similarity, readout: 0.3, motion };
    Stabilization::new(MEDIA, 0, FrameRate::new(25, 1), path, Settings::default()).unwrap()
}
/// The settings of a clip whose measurement `x` is kept under.
fn keep(x: &Stabilization, name: i64) -> pn_model::Stabilize {
    home();
    let s = pn_model::Stabilize { first: name, last: name + 1000, ..Default::default() };
    let f = file(MEDIA, 0, &s);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    for e in std::fs::read_dir(f.parent().unwrap()).unwrap().flatten() {
        if e.file_name().to_string_lossy().starts_with(&*f.file_stem().unwrap().to_string_lossy()) {
            std::fs::remove_file(e.path()).unwrap()
        }
    }
    x.save(&f).unwrap();
    s
}
fn files(s: &pn_model::Stabilize) -> usize {
    let f = file(MEDIA, 0, s);
    let stem = f.file_stem().unwrap().to_string_lossy().into_owned();
    std::fs::read_dir(f.parent().unwrap()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(&stem)).count()
}
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(60), "{what} never came");
        std::thread::sleep(Duration::from_millis(2))
    }
}

#[test]
fn drawing_never_waits_and_sees_the_old_camera_until_the_new_one_is_there() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let x = measured(6000, 3);
    let mut s = keep(&x, 1);
    let told = Arc::new(AtomicUsize::new(0));
    let t2 = told.clone();
    when_ready(move || {
        t2.fetch_add(1, Ordering::SeqCst);
        true
    });
    // nothing is known yet: as it was shot, then the camera of the file
    assert!(matches!(look(MEDIA, 0, &s), Look::Soon(None)));
    until("the measurement", || matches!(look(MEDIA, 0, &s), Look::Ready(_)));
    assert!(told.load(Ordering::SeqCst) >= 1);
    let Look::Ready(first) = look(MEDIA, 0, &s) else { panic!() };
    assert_eq!(first.transform(777, 1.0, 0.0), x.transform(777, 1.0, 0.0), "what was read is what was written");
    // a setting that needs the camera solved again: the old one until then, and no call takes time
    s.max_zoom = 1.3;
    let (mut longest, mut old) = (Duration::ZERO, 0);
    until("the other camera", || {
        let t = Instant::now();
        let l = look(MEDIA, 0, &s);
        longest = longest.max(t.elapsed());
        match l {
            Look::Soon(Some(a)) => {
                old += 1;
                assert_eq!(a.settings().max_zoom, 1.2);
                false
            }
            Look::Ready(a) => a.settings().max_zoom == 1.3,
            l => panic!("{l:?}"),
        }
    });
    assert!(old > 0 && longest < Duration::from_millis(60), "{old} pictures with the old camera, longest wait {longest:?}");
    // whoever needs the answer waits and gets the same one
    let Look::Ready(a) = look(MEDIA, 0, &s) else { panic!() };
    assert!(Arc::ptr_eq(&a, &find(MEDIA, 0, &s).unwrap()));
    // how much it is enlarged is no reason to solve anything
    let t = Instant::now();
    s.adaptive = true;
    s.rolling_shutter = false;
    let b = find(MEDIA, 0, &s).unwrap();
    assert!(t.elapsed() < Duration::from_millis(100), "{:?}", t.elapsed());
    assert_eq!(b.transform(50, 1.0, 1.0), a.transform(50, 1.0, 1.0));
    assert!(!b.rolling_shutter());
}
#[test]
fn a_slow_solution_is_kept_and_read_again_bit_for_bit() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let x = measured(9000, 4);
    let mut s = keep(&x, 2);
    s.max_zoom = 1.35;
    let a = find(MEDIA, 0, &s).unwrap();
    let kept = files(&s);
    forget();
    let b = find(MEDIA, 0, &s).unwrap();
    assert!(!Arc::ptr_eq(&a, &b));
    for i in [0, 1, 4000, 8999] {
        assert_eq!(a.transform(i, 1.0, 0.0), b.transform(i, 1.0, 0.0));
        assert_eq!(a.rows(i, 0.7, 0.0, 9), b.rows(i, 0.7, 0.0, 9));
    }
    // solving again gives the same as well
    let solved = Stabilization::load(&file(MEDIA, 0, &s), MEDIA).unwrap().with(*a.settings()).unwrap();
    assert_eq!(solved.transform(5000, 1.0, 0.0), a.transform(5000, 1.0, 0.0));
    // a drag through many values leaves a few files, not one for every value
    for k in 0..12 {
        s.max_zoom = 1.4 + k as f64 * 0.01;
        find(MEDIA, 0, &s).unwrap();
    }
    assert!(kept <= 2 && files(&s) <= 5, "{kept} then {}", files(&s));
}
#[test]
fn only_the_last_wish_counts_and_a_new_measurement_replaces_the_old() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let x = measured(3000, 5);
    let mut s = keep(&x, 3);
    until("the measurement", || matches!(look(MEDIA, 0, &s), Look::Ready(_)));
    // a drag: every step asks for another camera
    for k in 0..200 {
        s.max_zoom = 1.25 + k as f64 * 1e-3;
        look(MEDIA, 0, &s);
    }
    until("the last one", || matches!(look(MEDIA, 0, &s), Look::Ready(a) if a.settings().max_zoom == s.max_zoom));
    // measured again
    let y = measured(3000, 6);
    let s = pn_model::Stabilize { max_zoom: 1.2, ..s };
    y.save(&file(MEDIA, 0, &s)).unwrap();
    assert_eq!(find(MEDIA, 0, &s).unwrap().transform(9, 1.0, 0.0), y.transform(9, 1.0, 0.0));
    until("the new measurement", || matches!(look(MEDIA, 0, &s), Look::Ready(a) if a.transform(9, 1.0, 0.0) == y.transform(9, 1.0, 0.0)));
    std::fs::remove_file(file(MEDIA, 0, &s)).unwrap();
    assert!(format!("{:#}", find(MEDIA, 0, &s).unwrap_err()).contains("measured again"));
    assert!(matches!(look(MEDIA, 0, &s), Look::Missing));
    // a damaged file says so, and does not keep anybody busy
    std::fs::write(file(MEDIA, 0, &s), b"PNSTAB1\nrubbish").unwrap();
    assert!(find(MEDIA, 0, &s).is_err());
    assert!(matches!(look(MEDIA, 0, &s), Look::Failed(_)));
}
