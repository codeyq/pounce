//! aud-devices, with devices that are not there (none of the Mac is opened): the one that was chosen sounds, on the channels that were chosen, with the
//! buffer that was chosen; what plays goes on when a device is pulled out, comes back or another one becomes the default, without a sample twice and
//! without the picture jumping.
mod common;
use common::*;
use pn_audio::device::host_time_ns;
use pn_audio::device::ports::{Setup, Virtual, channel_map, pair_of};
use pn_audio::{DeviceChoice, Player, PlayerConfig};
use pn_base::Time;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::{Duration, Instant};

const LONG: f64 = 30.0;
/// Every sample says which one it is, on the left; on the right there is a half, or less while it fades.
fn value(i: i64) -> f32 {
    0.1 + i as f32 / (SR as f64 * LONG) as f32 * 0.8
}
struct Deck {
    hw: Arc<Virtual>,
    p: Arc<Player>,
}
fn deck(hw: &Arc<Virtual>, device: DeviceChoice, pairs: &[(&str, [u32; 2])], buffer: u32) -> Deck {
    let mut r = Rig::new(1);
    let m = r.media(2, (0..(SR as f64 * LONG) as i64).flat_map(|i| [value(i), 0.5]).collect());
    r.clip(0, m, 0.0, LONG, 0.0);
    let a = Arc::new(TestAssets(r.assets.0.clone()));
    let pairs: BTreeMap<String, [u32; 2]> = pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    let p = Player::new(PlayerConfig { rate: SR, device, buffer, pairs, ports: hw.clone().into(), ..Default::default() }, a).unwrap();
    let (proj, seq) = r.snap();
    p.set_project(&proj, &seq);
    Deck { hw: hw.clone(), p }
}
fn until(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}
impl Deck {
    fn on(&self) -> Option<String> {
        self.p.stats().device.map(|d| d.uid)
    }
    /// So much of what the device that runs is given, as it comes.
    fn pull(&self, frames: usize) -> Vec<f32> {
        let mut out = vec![];
        let mut at = host_time_ns();
        for _ in 0..frames / 256 {
            until("sound", || self.p.stats().queued >= 256);
            out.extend(self.hw.pump(256, at).expect("a device runs"));
            at += 256 * 1_000_000_000 / SR as u64;
        }
        out
    }
}
fn two() -> Arc<Virtual> {
    let hw = Virtual::new();
    hw.plug(Virtual::device("speakers", 2));
    hw.plug(Virtual::device("phones", 2));
    hw
}
/// Where a channel goes to: the pair that was chosen, else the device's own, else the first two.
#[test]
fn a_pair_of_channels() {
    assert_eq!(channel_map(2, [1, 2], [0, 0]), [0, 1]);
    assert_eq!(channel_map(8, [1, 2], [0, 0]), [0, 1, -1, -1, -1, -1, -1, -1]);
    assert_eq!(channel_map(8, [3, 4], [0, 0]), [-1, -1, 0, 1, -1, -1, -1, -1]);
    assert_eq!(channel_map(8, [3, 4], [7, 8]), [-1, -1, -1, -1, -1, -1, 0, 1]);
    assert_eq!(channel_map(4, [1, 2], [4, 1]), [1, -1, -1, 0], "the other way round");
    // one that is not there, or the same twice
    for bad in [[4, 5], [9, 10], [2, 2], [0, 1]] {
        assert_eq!((channel_map(4, [1, 2], bad), pair_of(4, [1, 2], bad)), (vec![0, 1, -1, -1], [1, 2]), "{bad:?}");
    }
    assert_eq!(channel_map(4, [5, 6], [0, 0]), [0, 1, -1, -1], "a device that says nonsense");
}
/// The device that is chosen is opened with what was chosen for it, and left and right come out there and nowhere else.
#[test]
fn what_is_chosen_sounds() {
    let hw = Virtual::new();
    hw.plug(Virtual::device("speakers", 2));
    hw.plug(Virtual::device("desk", 8));
    let d = deck(&hw, DeviceChoice::Uid("desk".into()), &[("desk", [5, 6]), ("speakers", [2, 1])], 128);
    assert_eq!(hw.running().unwrap().0, Setup { uid: Some("desk".into()), rate: SR, buffer: 128, pair: [5, 6] });
    assert_eq!((d.on().as_deref(), d.p.pair()), (Some("desk"), Some([5, 6])));
    d.p.play(Time::ZERO, 1.0);
    until("it plays", || d.p.is_playing());
    let y = d.pull(9600);
    let of = |c: usize| y.iter().skip(c).step_by(8).copied().collect::<Vec<f32>>();
    for c in [0, 1, 2, 3, 6, 7] {
        assert_eq!(peak(&of(c)), 0.0, "channel {}", c + 1);
    }
    assert_eq!((of(4)[4800], of(5)[4800]), (value(4800), 0.5));
    // other channels while it plays: it goes on where the picture is
    let n = hw.running().unwrap().1;
    d.p.set_outputs(128, BTreeMap::from([("desk".to_string(), [1, 2])]));
    assert_eq!(hw.running().unwrap().1, n + 1);
    until("it plays", || d.p.is_playing());
    let z = d.pull(4800);
    assert!(z.iter().skip(4).step_by(8).all(|v| *v == 0.0) && z[8 * 4000] > value(9600) - 0.01, "{}", z[8 * 4000]);
    // the same once more changes nothing; another buffer does; none of it is a matter of the pair of another device
    let n = hw.running().unwrap().1;
    d.p.set_outputs(128, BTreeMap::from([("desk".to_string(), [1, 2]), ("speakers".to_string(), [2, 1])]));
    assert_eq!(hw.running().unwrap().1, n);
    d.p.set_outputs(512, BTreeMap::new());
    assert_eq!(hw.running().unwrap().0, Setup { uid: Some("desk".into()), rate: SR, buffer: 512, pair: [0, 0] });
    // the default one has its pair too
    d.p.set_outputs(0, BTreeMap::from([("speakers".to_string(), [2, 1])]));
    d.p.set_device(DeviceChoice::Default);
    assert_eq!(hw.running().unwrap().0, Setup { uid: None, rate: SR, buffer: 0, pair: [2, 1] });
    hw.make_default("desk");
    until("the default is followed", || d.on().as_deref() == Some("desk"));
    assert_eq!(hw.running().unwrap().0.pair, [0, 0]);
}
/// Plays in real time, all the while somebody pulls out and puts in: the place goes on and never back, every sample that is heard is the one of its place,
/// and none is heard twice.
#[test]
fn what_plays_goes_on_when_a_device_goes() {
    let hw = two();
    let d = deck(&hw, DeviceChoice::Default, &[], 0);
    assert_eq!(d.on().as_deref(), Some("speakers"));
    let stop = Arc::new(AtomicBool::new(false));
    let (h, s) = (hw.clone(), stop.clone());
    // a device that asks for its sound every five milliseconds and keeps what it was given, with when it was heard
    let ear = std::thread::spawn(move || {
        let mut heard: Vec<(u64, Vec<f32>, u32)> = vec![];
        let t0 = host_time_ns();
        let mut k = 0u64;
        while !s.load(Acquire) {
            let due = t0 + k * 240 * 1_000_000_000 / SR as u64;
            let now = host_time_ns();
            if due > now {
                std::thread::sleep(Duration::from_nanos(due - now));
            }
            if let Some(x) = h.pump(240, due + 10_000_000) {
                heard.push((due + 10_000_000, x, h.channels()))
            }
            k += 1;
        }
        heard
    });
    let watch = |what: &str, secs: f64, then: &dyn Fn()| {
        let t = Instant::now();
        let (mut last, mut seen) = (d.p.clock().0, Instant::now());
        let mut done = false;
        while t.elapsed().as_secs_f64() < secs {
            if !done && t.elapsed().as_secs_f64() > secs * 0.3 {
                then();
                done = true
            }
            let now = d.p.clock().0;
            assert!(now.secs() >= last.secs() - 0.0005, "{what}: {} after {}", now.secs(), last.secs());
            assert!(now.secs() - last.secs() < 0.12 + seen.elapsed().as_secs_f64(), "{what}: {} after {}", now.secs(), last.secs());
            (last, seen) = (now, Instant::now());
            std::thread::sleep(Duration::from_millis(1));
        }
        last
    };
    d.p.play(Time::SECOND, 1.0);
    until("it plays", || d.p.is_playing());
    watch("speakers", 0.5, &|| {});
    // the default is pulled out: the next one takes over
    let a = watch("pulled out", 1.2, &|| hw.unplug("speakers"));
    assert_eq!(d.on().as_deref(), Some("phones"));
    // a better one becomes the default
    hw.plug(Virtual::device("desk", 8));
    let b = watch("another default", 1.2, &|| hw.make_default("desk"));
    assert_eq!(d.on().as_deref(), Some("desk"));
    hw.make_default("phones");
    until("back", || d.on().as_deref() == Some("phones"));
    // all gone: the picture plays on, silently
    let c = watch("none", 1.2, &|| { hw.unplug("phones"); hw.unplug("desk") });
    assert!(d.on().is_none() && c > b && b > a && c.secs() - b.secs() > 0.6, "{} {} {}", a.secs(), b.secs(), c.secs());
    // and one comes
    let e = watch("again", 1.2, &|| hw.plug(Virtual::device("speakers", 2)));
    assert_eq!(d.on().as_deref(), Some("speakers"));
    assert!(e.secs() - c.secs() > 0.6);
    let t = d.p.pause();
    assert!((t.secs() - e.secs()).abs() < 0.3);
    stop.store(true, Release);
    let heard = ear.join().unwrap();
    // which sample each is, where nothing fades (a sample of these numbers is known to within one)
    let all: Vec<i64> = heard.iter().flat_map(|h| h.1.chunks(h.2 as usize)).filter(|f| (f[1] - 0.5).abs() < 1e-6).map(|f| ((f[0] as f64 - 0.1) / 0.8 * SR as f64 * LONG).round() as i64).collect();
    assert!(all.len() > SR as usize * 3 && all[0] >= SR as i64, "{} {}", all.len(), all[0]);
    let (mut gaps, mut back) = (vec![], 0);
    for w in all.windows(2) {
        // (a device that goes has ten milliseconds that were given to it and that nobody hears any more)
        assert!(w[1] >= w[0] - 2 || w[0] - w[1] < 720, "{} is heard after {}", w[1], w[0]);
        back += (w[1] < w[0] - 2) as usize;
        if w[1] > w[0] + 3 {
            gaps.push(w[1] - w[0])
        }
    }
    assert!(back <= 4, "{back}");
    // (changes of the device: pulled out, another default and back, none and again)
    assert!((3..=8).contains(&(gaps.len() + back)), "{gaps:?} {back}");
    assert!(gaps.iter().filter(|g| **g > SR as i64 / 2).count() == 1, "{gaps:?}");
}
/// A device that was chosen is waited for, in silence, and not replaced by another one; when it is there again it sounds again.
#[test]
fn a_chosen_device_is_waited_for() {
    let hw = two();
    let d = deck(&hw, DeviceChoice::Uid("phones".into()), &[], 0);
    d.p.play(Time::ZERO, 1.0);
    until("it plays", || d.p.is_playing());
    d.pull(2560);
    hw.make_default("phones");
    hw.make_default("speakers");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!((d.on().as_deref(), hw.running().unwrap().1), (Some("phones"), 1), "which one is the default is no matter");
    hw.unplug("phones");
    until("nothing sounds", || d.on().is_none());
    assert!(hw.running().is_none() && d.p.output_latency().is_none());
    let a = d.p.clock().0;
    std::thread::sleep(Duration::from_millis(400));
    assert!(d.p.clock().0.secs() > a.secs() + 0.2, "the picture goes on");
    hw.plug(Virtual::device("phones", 2));
    until("it is back", || d.on().as_deref() == Some("phones"));
    until("it plays", || d.p.is_playing());
    let y = d.pull(4800);
    assert!(y[2 * 4000] > value((a.secs() * SR as f64) as i64) && y[2 * 4000] < value(SR as i64 * 5));
    // a player that is closed watches nothing
    drop(d);
    hw.unplug("phones");
    hw.plug(Virtual::device("phones", 2));
    assert!(hw.running().is_none());
}
/// `play-av-sync`: a device says how late it sounds, and the place that is shown is the one that is heard then (to two samples): with each of them, and from
/// one to another that is later.
#[test]
fn the_place_is_what_is_heard_of_a_device_that_is_late() {
    let hw = Virtual::new();
    for (uid, late) in [("speakers", 0.0), ("desk", 0.012), ("ear buds", 0.18)] {
        hw.plug(pn_audio::device::DeviceInfo { latency: late, ..Virtual::device(uid, 2) });
    }
    let d = deck(&hw, DeviceChoice::Uid("speakers".into()), &[], 256);
    let mut seen = vec![];
    for (uid, late) in [("speakers", 0.0), ("ear buds", 0.18), ("desk", 0.012)] {
        d.p.pause();
        d.p.set_device(DeviceChoice::Uid(uid.into()));
        until("the device is open", || d.on().as_deref() == Some(uid));
        assert_eq!(d.p.output_latency(), Some(late), "{uid}");
        d.p.play(Time::from_secs(2.0), 1.0);
        until("it plays", || d.p.is_playing());
        let begun = host_time_ns();
        let mut at = begun;
        for k in 0..40 {
            until("sound", || d.p.stats().queued >= 256);
            let y = hw.pump(256, at).expect("a device runs");
            // (the first milliseconds fade in; the clock has settled then)
            if k >= 8 {
                let n = 128usize;
                let heard = at + (late * 1e9) as u64 + n as u64 * 1_000_000_000 / SR as u64;
                let sample = (y[n * 2] as f64 - value(0) as f64) / 0.8 * SR as f64 * LONG;
                let place = d.p.position_at(heard).secs() * SR as f64;
                assert!((place - sample).abs() <= 2.0, "{uid}: the place is {place:.1} where sample {sample:.1} is heard");
            }
            at += 256 * 1_000_000_000 / SR as u64;
        }
        // now, as the viewer asks: so much earlier than what the device was given last
        seen.push(d.p.position_at(at).secs() - 2.0);
    }
    // (40 buffers are 213 ms; what is heard now is as much less as the device is late)
    assert!(seen[0] - seen[1] > 0.175 && seen[0] - seen[1] < 0.185 && (seen[0] - seen[2] - 0.012).abs() < 0.001, "{seen:?}");
}
