//! Face detection, open eyes and people, on procedurally rendered portraits.
#[path = "common/people.rs"]
#[allow(dead_code)]
mod people;
use people::*;
use pn_vision::apple;
use pn_vision::faces::*;

fn shot(who: Person, x: f32, size: f32, light: f32) -> pn_vision::frames::Picture {
    portrait(960, 540, &[Place { who, head: [x, 0.42], size }], light)
}

#[test]
fn open_and_closed_eyes() {
    for id in 0..4 {
        let judge = |lids: f32| {
            let p = shot(Person { lids, ..Person::cast(id) }, 0.5, 0.2, 1.0);
            let f = apple::faces(&p, true, true).unwrap();
            assert_eq!(f.len(), 1);
            eye_openness(&p, &f[0]).unwrap()
        };
        let (open, half, closed) = (judge(1.0), judge(0.35), judge(0.0));
        println!("person {id}: open {open:.2} half {half:.2} closed {closed:.2}");
        assert!(open > 0.75 && closed < 0.4 && half <= open + 0.01 && half >= closed - 0.05, "person {id}: {open} {half} {closed}");
    }
}
#[test]
fn boxes_and_pose_match_the_rendering() {
    for (x, size, yaw) in [(0.35, 0.2, 0.0), (0.6, 0.14, 0.35), (0.5, 0.24, -0.35)] {
        let p = shot(Person { yaw, ..Person::cast(1) }, x, size, 1.0);
        let f = apple::faces(&p, true, false).unwrap();
        assert_eq!(f.len(), 1);
        let c = f[0].bounds.center();
        assert!((c[0] - x).abs() < 0.04 && (f[0].bounds.h / (size * 1.45) - 1.0).abs() < 0.35, "{c:?} {:?}", f[0].bounds);
        assert!((f[0].yaw - yaw).abs() < 0.2, "{} {yaw}", f[0].yaw);
        let l = f[0].landmarks.as_ref().unwrap();
        assert!(l.left_eye.len() >= 6 && l.outer_lips.len() >= 6 && l.left_pupil.is_some());
        assert!(l.contour.iter().all(|q| f[0].bounds.scaled(1.6).contains(*q)));
    }
}
#[test]
fn tracks_people_through_a_clip_and_finds_them_again() {
    // four people in four "media" of two visits each, different light, size and pose
    let mut tracks = vec![];
    let mut who = vec![];
    for id in 0..4usize {
        for visit in 0..2usize {
            let mut t = FaceTracker::new((id * 2 + visit) as u64 + 1);
            for k in 0..4 {
                let u = k as f32 / 3.0 - 0.5;
                let (yaw, pitch, size, light, x) = if visit == 0 {
                    (u * 0.6, 0.05 * u, 0.20, 1.0, 0.45 + 0.02 * u)
                } else {
                    (0.15 - u * 0.45, -0.12 * u - 0.04, 0.13, 0.78, 0.58)
                };
                let p = shot(Person { yaw, pitch, ..Person::cast(id) }, x, size, light);
                t.add(k * 15, &p, &apple::faces(&p, true, true).unwrap()).unwrap();
            }
            let v = t.finish();
            assert_eq!(v.len(), 1, "person {id} visit {visit}: {} tracks", v.len());
            assert!(v[0].samples.len() == 4 && v[0].evidence >= 3);
            tracks.extend(v);
            who.push(id);
        }
    }
    let g = group(&tracks, &Known::default());
    println!("people {who:?} grouped as {g:?}");
    let c = Comparison::new(&tracks);
    let (mut same, mut other) = (f32::MAX, f32::MIN);
    for i in 0..8 {
        for j in 0..i {
            let l = c.likeness(i, j);
            if who[i] == who[j] { same = same.min(l) } else { other = other.max(l) }
        }
    }
    println!("least alike same person {same:.3}, most alike different people {other:.3}");
    assert!(same > other, "{same} {other}");
    for i in 0..8 {
        for j in 0..8 {
            assert_eq!(g[i] == g[j], who[i] == who[j], "{i} {j}: {g:?}");
        }
        // the best match of every track is the other visit of the same person
        assert_eq!(who[find(&tracks, i)[0].0], who[i]);
    }
}
#[test]
fn two_people_side_by_side_stay_apart() {
    let mut t = FaceTracker::new(1);
    for k in 0..5 {
        let x = 0.02 * k as f32;
        let p = portrait(
            960,
            540,
            &[
                Place { who: Person::cast(0), head: [0.3 + x, 0.42], size: 0.12 },
                Place { who: Person::cast(1), head: [0.7 - x, 0.45], size: 0.12 },
            ],
            1.0,
        );
        t.add(k * 10, &p, &apple::faces(&p, true, true).unwrap()).unwrap();
    }
    let v = t.finish();
    assert_eq!(v.len(), 2);
    assert!(v.iter().all(|t| t.samples.len() == 5));
    assert_ne!(group(&v, &Known::default())[0], group(&v, &Known::default())[1]);
}
