//! Titles at rest are kept. The cache is the process's: these tests empty it, count on it and arm faults, one after the other and in a process of
//! their own.
use parking_lot::Mutex;
use pn_base::*;
use pn_gpu::*;
use pn_model::*;
use pn_render::titles::{self, Encoding, Request};

static ALONE: Mutex<()> = Mutex::new(());
fn make(json: &str) -> ParamSet {
    let mut p = ParamSet::default();
    let v: serde_json::Value = serde_json::from_str(json).unwrap();
    for (k, v) in v.as_object().unwrap() {
        p.set_json(schemas::title(), k, v, None).unwrap();
    }
    p
}
fn sdr() -> Encoding {
    Encoding::new(pn_color::space("rec709"), 203.0, 100.0)
}
fn pixels(t: &Tex) -> Vec<u8> {
    let q = &gpu().main;
    let s = q.texture_desc(&TexDesc { w: t.width(), h: t.height(), fmt: t.format(), shared: true, ..Default::default() });
    let mut c = q.cmd("read");
    c.copy(t, &s);
    c.commit().wait().unwrap();
    s.read()
}
#[test]
fn resting_titles_come_from_the_cache() {
    let _alone = ALONE.lock();
    let q = &gpu().main;
    let p = make(r##"{"text":"Cached 缓存","size":104,"shadow":1,"anim_in":2,"anim_in_dur":2.0}"##);
    let run = |t: f64, w: u32| {
        titles::render_title(q, &Request { params: &p, t: Time::from_secs(t), tau: t, dur: 6.0, w, h: 540, enc: sdr() }).unwrap()
    };
    // a frame is kept when it is asked for a second time
    let (first, a, b) = (run(4.0, 960), run(4.2, 960), run(4.5, 960));
    assert!(a.ptr_eq(&b) && !first.ptr_eq(&a) && a.width() == 960 && a.format() == fmt::RGBA16F);
    // animated frames, other sizes and other queues are their own pictures
    assert!(!run(0.5, 960).ptr_eq(&a) && !run(4.0, 1000).ptr_eq(&a));
    titles::purge();
    assert!(!run(4.0, 960).ptr_eq(&a));
    // keyframed titles are another picture in every frame: none of them is kept
    let p = make(r##"{"text":"Moving 移动","size":104}"##);
    let mut p2 = p.clone();
    p2.set_json(schemas::title(), "position", &serde_json::json!({"keys": [{"t": 0, "v": [0.3, 0.5]}, {"t": 4, "v": [0.6, 0.5]}]}), None)
        .unwrap();
    let at = |p: &ParamSet, t: f64| {
        titles::render_title(q, &Request { params: p, t: Time::from_secs(t), tau: t, dur: 6.0, w: 960, h: 540, enc: sdr() }).unwrap()
    };
    for i in 0..20 {
        assert!(!at(&p2, i as f64 * 0.1).ptr_eq(&at(&p2, i as f64 * 0.1 + 0.05)));
    }
}
/// A GPU that is slow draws a title at rest no more often than a fast one: the picture that is being drawn is the one that is kept, and whoever
/// asks meanwhile gets it. When it goes wrong it is not kept.
#[test]
fn a_resting_title_is_shared_while_it_is_being_drawn() {
    let _alone = ALONE.lock();
    let q = &gpu().main;
    for wrong in [false, true] {
        titles::purge();
        let p = make(&format!(r##"{{"text":"Held 慢 {wrong}","size":104,"shadow":1}}"##));
        let run = |t: f64| titles::render_title(q, &Request { params: &p, t: Time::from_secs(t), tau: t, dur: 6.0, w: 480, h: 270, enc: sdr() }).unwrap();
        // laid out and rasterized before: only the picture is drawn while the queue is held
        let want = pixels(&run(3.0));
        assert!(want.iter().any(|b| *b != 0));
        let hold = q.hold().unwrap();
        if wrong {
            fault::arm("gpu.title", 1);
        }
        let kept = run(3.1);
        assert_eq!(fault::left("gpu.title"), 0);
        let last = q.cmd("last").commit();
        for k in 0..12 {
            let t = run(3.2 + k as f64 * 0.04);
            assert!(t.ptr_eq(&kept), "frame {k}: drawn again while the first is not finished");
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
        assert!(!last.is_done() && last.verdict().is_none(), "the queue was held");
        assert!(run(3.9).ptr_eq(&kept), "and still is");
        drop(hold);
        last.wait().unwrap();
        // finished: the same one, or another one if it went wrong, which is kept then
        let (a, b) = (run(4.0), run(4.1));
        assert_eq!(a.ptr_eq(&kept), !wrong);
        assert!(b.ptr_eq(&a));
        assert_eq!(pixels(&a), want);
    }
}
/// A text is drawn with its own letters, whatever was drawn before it with the same letters in other places: digits of one width stand at the same
/// places in every timecode.
#[test]
fn a_text_is_never_drawn_as_another_one() {
    let _alone = ALONE.lock();
    let q = &gpu().main;
    let shot = |text: &str, font: &str, w: u32| {
        let p = make(&serde_json::json!({"text": text, "font": font, "size": 34, "box": true}).to_string());
        pixels(&titles::render_title(q, &Request { params: &p, t: Time::from_secs(1.0), tau: 1.0, dur: 4.0, w, h: w * 9 / 16, enc: sdr() }).unwrap())
    };
    let mut texts: Vec<String> = (0..50).map(|n| FrameRate::new(25, 1).timecode(50 + n, false)).collect();
    texts.extend(["abab", "abba", "aabb", "anna", "anan", "11:10", "10:11", "10:01"].map(String::from));
    for font in ["Menlo", ""] {
        for w in [640, 1920] {
            titles::purge();
            let seen: Vec<Vec<u8>> = texts.iter().map(|t| shot(t, font, w)).collect();
            for (i, (t, kept)) in texts.iter().zip(&seen).enumerate() {
                titles::purge();
                assert!(shot(t, font, w) == *kept, "'{t}' in '{font}' at {w} was drawn as another one");
                assert!(seen[..i].iter().all(|s| s != kept), "'{t}' looks as one before it");
            }
        }
    }
}
