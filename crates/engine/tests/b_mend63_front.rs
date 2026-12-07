//! b-mend63: who waits for a render that has the hardware encoder (a stream of SRT, play-ndi) waits for none that has no encoder. Pictures; no encoder, no device. (A movie that
//! has it, and one that stands still: `export::tests::what_stands_still_has_nothing_in_the_encoder`.)
use pn_base::*;
use pn_engine::Engine;
use pn_engine::export::{ExportSettings, Kind};
use pn_model::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
#[test]
fn pictures_are_rendered_without_an_encoder() {
    let mut p = Project { uuid: new_uuid(), ..Default::default() };
    let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "noise".into(), dur: R.from_frame(20_000), ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { rate: R, width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    let d = std::env::temp_dir().join(format!("pn-b63-pictures-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let d = d.canonicalize().unwrap();
    let x = &e.exporter;
    assert!(!x.works() && !x.encodes());
    let j = x.add(e.active().unwrap().id, &d.join("x").to_string_lossy(), ExportSettings { kind: Kind::ImageSequence, ..Default::default() }, None).unwrap();
    let until = |what: &str, f: &dyn Fn() -> bool| {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(60), "{what}: not within 60 s");
            std::thread::sleep(Duration::from_millis(5))
        }
    };
    until("pictures", &|| x.status(j).is_some_and(|s| s.frames_done >= 3));
    let (works, encodes) = (x.works(), x.encodes());
    x.cancel(j);
    until("it ends", &|| x.status(j).is_none_or(|s| !s.live()));
    e.shutdown(false);
    let _ = std::fs::remove_dir_all(&d);
    assert!(works && !encodes, "it works: {works}, with an encoder: {encodes}")
}
