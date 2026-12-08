//! hw-capture, color-live: plug-ins of capture cards (include/pounce_card.h), tried with a card that is none (tests/card/sim.c): inputs, pictures, their time code, the deck behind one; what
//! crashes or hangs takes only its helper along. No device of this Mac is opened.
use pn_media::capture::Picture;
use pn_media::card;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
#[path = "card/built.rs"]
mod built;

/// One test at a time: an input is opened once, and all of them open the same ones.
static ONE: Mutex<()> = Mutex::new(());
fn one() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}
fn begin() -> (pn_base::Home, Vec<card::Input>) {
    pn_media::ofx::set_helper(env!("CARGO_BIN_EXE_pounce-ofx-host").into(), &[], &[]);
    let home = pn_base::Home::new();
    built::put();
    built::FILES.iter().for_each(|f| drop(card::allow(f, true).unwrap()));
    (home, card::look().0)
}
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !f() {
        assert!(Instant::now() < end, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(5))
    }
}
/// What a picture says: its number, and three of its pixels (Y, Cb, Cr).
fn says(p: &Picture) -> (i64, [u8; 3]) {
    let (mut n, mut o) = (0i64, [0u8; 3]);
    p.pixels.map_read(0, |d, row| {
        (0..24).for_each(|b| n |= ((d[20 * row + b * 8 + 4] > 128) as i64) << b);
        o[0] = d[100 * row + 256]
    }).unwrap();
    p.pixels.map_read(1, |d, row| (o[1], o[2]) = (d[40 * row + 200], d[40 * row + 201])).unwrap();
    (n, o)
}
type Seen = Arc<Mutex<Vec<(u64, Option<i64>, i64, [u8; 3])>>>;
fn ear() -> (Seen, pn_media::capture::OnPicture) {
    let v: Seen = Arc::default();
    let w = v.clone();
    (v, Arc::new(move |p: Picture| { let (n, o) = says(&p); w.lock().unwrap().push((p.host, p.timecode, n, o)) }))
}
#[test]
fn inputs_are_listed_and_what_is_no_plug_in_says_why() {
    let _one = one();
    let (_home, all) = begin();
    let names: Vec<(&str, &str, bool)> = all.iter().map(|i| (&*i.id, &*i.name, i.deck)).collect();
    assert_eq!(names, [("camera:card:Sim/0", "Sim SDI", true), ("camera:card:Sim/1", "Sim HDMI", false), ("camera:card:Sim/2", "Sim Crash", false), ("camera:card:Sim/3", "Sim Hang", true), ("camera:card:Sim/4", "Sim Ends", false)]);
    let s = all[0].seen();
    assert!((s.width, s.height, s.external) == (320, 180, true) && s.formats.len() == 1 && s.formats[0].rates.len() == 2 && (s.formats[0].rates[1] - 29.97).abs() < 0.01, "{s:?}");
    let broken = card::look().1;
    let why = |n: &str| broken.iter().find(|b| b.0 == n).unwrap_or_else(|| panic!("{n}: {broken:?}")).1.clone();
    assert!(broken.len() == 3 && why("Old.dylib").contains("interface 7") && why("None.dylib").contains("no pounce_card_plugin") && !why("Text.dylib").is_empty(), "{broken:?}");
    assert!(card::open("camera:card:Sim/9", None).err().unwrap().to_string().contains("looked for first"));
    assert!(card::open("camera:card:Sim/1", Some((640, 480, 25.0))).is_err());
}
/// Every picture comes whole, with the time code of its frame; those of 4:2:2 become 4:2:0.
#[test]
fn pictures_come_with_their_time_code() {
    let _one = one();
    let (_home, _) = begin();
    for (id, code) in [("camera:card:Sim/0", true), ("camera:card:Sim/1", false)] {
        let c = card::open(id, Some((320, 180, 25.0))).unwrap();
        assert!(Arc::ptr_eq(&c, &card::open(id, None).unwrap()), "an input is opened once");
        let (seen, on) = ear();
        let l = c.listen(on);
        if code {
            c.deck("play", 0).unwrap();
        }
        until("two seconds of pictures", || seen.lock().unwrap().len() > 50);
        drop(l);
        let v = seen.lock().unwrap().clone();
        assert_eq!(c.lost.load(std::sync::atomic::Ordering::Relaxed), 0);
        for p in &v {
            assert_eq!(p.1, code.then_some(p.2), "the number in the picture is its time code");
            assert!(p.3[0].abs_diff(126) <= 1 && p.3[1] == 100 && p.3[2] == 160, "{:?}", p.3);
        }
        // one after the other, forty milliseconds apart
        assert!(v[5..].windows(2).all(|w| w[1].2 - w[0].2 == 1 && (w[1].0 - w[0].0).abs_diff(40_000_000) < 12_000_000), "{:?}", v.iter().map(|x| x.2).collect::<Vec<_>>());
        // nobody listens: nothing comes
        let n = seen.lock().unwrap().len();
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(seen.lock().unwrap().len(), n);
    }
}
#[test]
fn the_deck_does_what_it_is_told() {
    let _one = one();
    let (_home, _) = begin();
    let c = card::open("camera:card:Sim/0", None).unwrap();
    let at = |c: &card::Card| c.deck("ask", 0).unwrap();
    c.deck("cue", 90_500).unwrap();
    until("it is there", || at(&c) == card::Deck { does: "stop", timecode: Some(90_500) });
    c.deck("play", 0).unwrap();
    until("it plays", || at(&c).timecode.unwrap() > 90_510 && at(&c).does == "play");
    c.deck("rewind", 0).unwrap();
    until("it goes back", || at(&c).timecode.unwrap() < 90_400);
    c.deck("forward", 0).unwrap();
    until("it goes on", || at(&c).timecode.unwrap() > 90_600);
    c.deck("record", 0).unwrap();
    assert_eq!(at(&c).does, "record");
    c.deck("stop", 0).unwrap();
    let a = at(&c);
    std::thread::sleep(Duration::from_millis(120));
    assert_eq!(at(&c), a);
    let e = format!("{:#}", c.deck("cue", 999_999).unwrap_err());
    assert!(e.contains("an hour and a half long"), "{e}");
    assert!(c.deck("dance", 0).unwrap_err().to_string().contains("stop, play, rewind"));
    assert!(card::open("camera:card:Sim/1", None).unwrap().deck("play", 0).unwrap_err().to_string().contains("no deck"));
}
/// What goes wrong in a plug-in is said, and nothing else goes wrong.
#[test]
fn what_crashes_or_hangs_takes_only_its_helper_along() {
    let _one = one();
    let (_home, _) = begin();
    let c = card::open("camera:card:Sim/2", None).unwrap();
    let good = card::open("camera:card:Sim/1", None).unwrap();
    until("it crashed", || c.ended().is_some());
    assert!(c.ended().unwrap().contains("crashed"), "{:?}", c.ended());
    let (seen, on) = ear();
    let _l = good.listen(on);
    until("the other goes on", || seen.lock().unwrap().len() > 5);
    // it is opened again, in a new helper
    drop(c);
    let c = card::open("camera:card:Sim/2", None).unwrap();
    until("it crashed again", || c.ended().is_some());
    let t = Instant::now();
    let c = card::open("camera:card:Sim/3", None).unwrap();
    let e = format!("{:#}", c.deck("play", 0).unwrap_err());
    assert!(e.contains("does not answer") && t.elapsed() < Duration::from_secs(20), "{e}");
    let c = card::open("camera:card:Sim/4", None).unwrap();
    until("its signal ended", || c.ended().is_some());
    assert_eq!(c.ended().unwrap(), "no signal");
    assert!(good.ended().is_none());
}
