//! Meters as they move (aud-meters): instant attack, the fall, the hold time, the latch of overs and what clears them. Each assertion fails when
//! the claim is false .
use pn_ui::prelude::Ballistics;

const FALL: f32 = 20.0 / 1.7;
/// Steps of a display of `hz` after a peak of `level`, in silence: (seconds, peak, hold).
fn after(level: f32, hz: f32, secs: f32) -> Vec<(f32, f32, f32)> {
    let mut b = Ballistics::default();
    b.feed(level, level - 3.0, None, false, 1.0 / hz);
    assert_eq!((b.level.peak, b.level.hold), (level, level), "the attack is instant");
    (1..=(secs * hz) as usize)
        .map(|i| {
            b.feed(-200.0, -200.0, None, false, 1.0 / hz);
            (i as f32 / hz, b.level.peak, b.level.hold)
        })
        .collect()
}
#[test]
fn the_fall_is_20_db_in_1700_ms() {
    for hz in [30.0f32, 60.0, 120.0] {
        for (t, peak, _) in after(-6.0, hz, 4.0) {
            assert!((peak - (-6.0 - FALL * t)).abs() < 0.1, "{hz} Hz: {peak} after {t} s");
        }
    }
}
#[test]
fn the_hold_time_is_1500_ms() {
    for hz in [30.0f32, 60.0, 120.0] {
        let v = after(-6.0, hz, 4.0);
        // to the step of the display: not one earlier, not two later
        let first = v.iter().find(|x| x.2 < -6.0).unwrap().0;
        assert!(first > 1.5 - 1e-3 && first <= 1.5 + 2.0 / hz + 1e-3, "{hz} Hz: it falls after {first} s");
        for (t, _, hold) in v.iter().filter(|x| x.0 <= 1.5 - 1e-3) {
            assert_eq!(*hold, -6.0, "{hz} Hz: at {t} s");
        }
        for (t, _, hold) in v.iter().filter(|x| x.0 > 1.6) {
            assert!((hold - (-6.0 - FALL * (t - 1.5))).abs() < FALL * 2.0 / hz + 0.1, "{hz} Hz: {hold} at {t} s");
        }
    }
}
/// A higher peak takes the hold over at once and the time begins anew; a lower one does not.
#[test]
fn a_new_peak_is_held_anew() {
    let dt = 0.01;
    let mut b = Ballistics::default();
    b.feed(-20.0, -23.0, None, false, dt);
    for _ in 0..140 {
        b.feed(-200.0, -200.0, None, false, dt);
    }
    b.feed(-10.0, -13.0, None, false, dt);
    for _ in 0..149 {
        b.feed(-30.0, -33.0, None, false, dt);
        assert_eq!(b.level.hold, -10.0);
    }
}
#[test]
fn an_over_stays_until_it_is_cleared() {
    let mut b = Ballistics::default();
    b.feed(0.2, -3.0, Some(0.4), true, 0.01);
    assert!(b.level.over && b.level.true_peak == Some(0.4));
    // an hour of silence
    for _ in 0..36000 {
        b.feed(-200.0, -200.0, None, false, 0.1);
    }
    assert!(b.level.over, "the latch");
    b.clear();
    assert!(!b.level.over, "cleared");
    assert_eq!(b.level.hold, b.level.peak);
    b.feed(-200.0, -200.0, None, false, 0.1);
    assert!(!b.level.over, "and it stays away");
    b.feed(0.1, -3.0, None, true, 0.1);
    assert!(b.level.over, "until the next one");
    // held for ever when it is asked for
    let mut b = Ballistics::default();
    b.infinite = true;
    b.feed(-6.0, -9.0, None, false, 0.1);
    for _ in 0..1000 {
        b.feed(-200.0, -200.0, None, false, 0.1);
    }
    assert_eq!(b.level.hold, -6.0);
    b.clear();
    assert!(b.level.hold < -90.0);
}
