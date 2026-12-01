//! A title is drawn by commands of its own and kept when it is asked for again: one that went wrong is neither kept nor taken for good.
use pn_base::*;
use pn_gpu::*;
use pn_model::*;
use pn_render::titles::{self, Encoding, Request};

fn bytes(t: &Tex) -> Vec<u8> {
    let q = &gpu().main;
    let s = q.texture_desc(&TexDesc { w: t.width(), h: t.height(), fmt: t.format(), shared: true, ..Default::default() });
    let mut c = q.cmd("read");
    c.copy(t, &s);
    c.commit().wait().unwrap();
    s.read()
}
#[test]
fn a_title_that_went_wrong_is_not_kept() {
    let enc = Encoding::new(pn_color::space("rec709"), 203.0, 100.0);
    let mut p = ParamSet::default();
    p.set_text("text", "Kept 夜");
    let draw = || titles::render_title(&gpu().main, &Request { params: &p, t: Time::SECOND, tau: 1.0, dur: 5.0, w: 320, h: 180, enc }).unwrap();
    let first = draw();
    let good = bytes(&first);
    assert!(good.iter().any(|b| *b != 0));
    // the second time it would be kept
    fault::arm("gpu.title", 1);
    let wrong = draw();
    let _ = bytes(&wrong);
    assert_eq!(fault::left("gpu.title"), 0, "it was drawn again");
    let third = draw();
    assert!(!third.ptr_eq(&wrong), "what went wrong is not taken");
    assert_eq!(bytes(&third), good);
    // and the right one is
    let fourth = draw();
    assert!(fourth.ptr_eq(&third));
    let fifth = draw();
    assert!(fifth.ptr_eq(&third));
}
