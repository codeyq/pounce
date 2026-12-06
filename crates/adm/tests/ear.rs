//! The renderer of the EBU (ear 2.1.0, ITU-R BS.2127, BSD-3-Clause-Clear) as a reference from outside: `data/ear.json` has what it makes of these places, for mixers
//! to be compared with. One place after the other is heard for 4800 samples, so every gain can be read off its output.
mod common;
use common::*;
use pn_adm::{file::*, *};

pub const SLICE: u64 = 4800;
/// Azimuth, elevation, distance, gain, width.
const PLACES: [[f64; 5]; 16] = [
    [30.0, 0.0, 1.0, 1.0, 0.0],
    [15.0, 0.0, 1.0, 1.0, 0.0],
    [0.0, 0.0, 1.0, 1.0, 0.0],
    [-70.0, 0.0, 1.0, 1.0, 0.0],
    [90.0, 0.0, 1.0, 1.0, 0.0],
    [180.0, 0.0, 1.0, 1.0, 0.0],
    [30.0, 30.0, 1.0, 1.0, 0.0],
    [0.0, 30.0, 1.0, 1.0, 0.0],
    [-45.0, 15.0, 1.0, 1.0, 0.0],
    [110.0, 45.0, 1.0, 1.0, 0.0],
    [0.0, 90.0, 1.0, 1.0, 0.0],
    [-135.0, -20.0, 1.0, 1.0, 0.0],
    [30.0, 0.0, 1.0, 0.5, 0.0],
    [60.0, 0.0, 0.5, 1.0, 0.0],
    [0.0, 0.0, 1.0, 1.0, 60.0],
    [30.0, 0.0, 1.0, 0.5, 60.0],
];
/// The bed 4+7+0, one loudspeaker after the other, then the places, then an object that stands at 30 degrees and moves to -110.
fn programme() -> (Scene, Vec<u8>) {
    let speakers = Speaker::layout("4+7+0").unwrap();
    let slices = (speakers.len() + PLACES.len() + 2) as u64;
    let frames = slices * SLICE;
    let mut s = Scene { name: "Reference".into(), rate: RATE, frames, ..Default::default() };
    s.items.push(bed("Bed", speakers.len() as u64 * SLICE, (0..12).collect(), speakers.clone()));
    for (n, p) in PLACES.iter().enumerate() {
        let at = (speakers.len() + n) as u64 * SLICE;
        let b = Block { dur: SLICE, azimuth: p[0], elevation: p[1], distance: p[2], gain: p[3], width: p[4], ..Default::default() };
        s.items.push(object(&format!("Place {n}"), at, at + SLICE, 12, vec![b]));
    }
    let place = |at, azimuth| Block { at, dur: SLICE, azimuth, ..Default::default() };
    s.items.push(object("Moving", frames - 2 * SLICE, frames, 12, vec![place(0, 30.0), place(SLICE, -110.0)]));
    // half of full scale in the one channel that is heard, 24 bits
    let mut data = vec![0; frames as usize * 13 * 3];
    for (n, f) in data.as_chunks_mut::<{ 13 * 3 }>().0.iter_mut().enumerate() {
        f[(n / SLICE as usize).min(12) * 3 + 2] = 0x40;
    }
    (s, data)
}
#[test]
fn the_reference_has_every_place_of_the_programme() {
    let json = include_str!("data/ear.json");
    for [a, e, d, g, w] in PLACES {
        let line = format!("{{\"azimuth\": {a:?}, \"elevation\": {e:?}, \"distance\": {d:?}, \"gain\": {g:?}, \"width\": {w:?}, ");
        assert!(json.contains(&line), "{line}");
    }
    // the layouts of ITU-R BS.2051 have the same loudspeakers there, in the same order (with one channel of low frequencies it is LFE1 there)
    for l in ["0+2+0", "0+5+0", "0+7+0", "2+5+0", "4+5+0", "4+5+1", "3+7+0", "4+7+0", "4+9+0", "9+10+3"] {
        let labels: Vec<&str> = Speaker::layout(l).unwrap().iter().map(|s| if s.label() == "LFE" { "LFE1" } else { s.label() }).collect();
        let line = format!("\"{l}\": {labels:?}");
        assert!(json.contains(&line), "{line}");
    }
}
/// `PN_ADM_OUT=FILE cargo test -p pn-adm --test ear -- --ignored`, then `data/ear.py` with the renderer. `PN_ADM_BACK`: the same file, read and written again by
/// `ear-utils regenerate`, is the same programme.
#[test]
#[ignore = "writes the file that the renderer reads"]
fn a_file_for_the_renderer() {
    let out = std::path::PathBuf::from(std::env::var("PN_ADM_OUT").expect("PN_ADM_OUT"));
    let (s, data) = programme();
    std::fs::write(&out, riff(&[chunk("JUNK", &[0; 28]), fmt(13, 24), chunk("data", &data)])).unwrap();
    assert_eq!(attach(&out, &s).unwrap(), Vec::<String>::new());
    assert_eq!(read_file(&out).unwrap().scene.as_ref(), Some(&s));
    if let Ok(back) = std::env::var("PN_ADM_BACK") {
        let f = read_file(back.as_ref()).unwrap();
        assert_eq!((f.scene, f.notes), (Some(s), vec![]));
    }
}
