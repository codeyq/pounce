//! fast-close-up: the same shot lies on a track above, closer, with the face that is found in it where it is wanted.
#[path = "../../vision/tests/common/people.rs"]
#[allow(dead_code)]
mod people;
mod common;
use common::{Kit, empty};
use people::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

const W: u32 = 1280;
const H: u32 = 720;
fn at(id: usize, head: [f32; 2], size: f32) -> Place {
    Place { who: Person::cast(id), head, size }
}
fn shot(name: &str, people: Vec<Place>) -> (Kit, String) {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [W, H]}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [W, H], "video_tracks": 1, "audio_tracks": 1}));
    let i = portrait(W, H, &people, 1.0);
    let px = i.bgra.chunks_exact(4).map(|c| [c[2] as f32 / 255.0, c[1] as f32 / 255.0, c[0] as f32 / 255.0, 1.0]).collect();
    let f = k.dir.join("p.png");
    pn_media::save_image(&f, &pn_media::Image { w: W, h: H, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let c = k.ok("place", json!({"source": {"media": m, "duration": "2s"}, "mode": "overwrite", "at": "0f", "track": "V1"}))["video"][0].as_str().unwrap().to_string();
    (k, c)
}
fn seq(k: &Kit) -> SequenceRef {
    k.p().active().unwrap().clone()
}
/// The middle of the face that is seen in the frame, found again in what is rendered.
fn face(k: &Kit, f: i64) -> [f64; 2] {
    let s = seq(k);
    pn_gpu::autorelease(|| {
        let i = k.app.engine.render_frame(&s, s.rate.from_frame(f), &pn_render::RenderOpts::new(W, H)).unwrap();
        let rgb: Vec<u8> = i.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
        let l = pn_vision::apple::faces(&pn_vision::frames::Picture::from_rgb(i.w, i.h, &rgb), false, false).unwrap();
        let b = l.iter().max_by(|a, b| (a.bounds.w * a.bounds.h).total_cmp(&(b.bounds.w * b.bounds.h))).expect("a face").bounds;
        [(b.x + b.w / 2.0) as f64, (b.y + b.h / 2.0) as f64]
    })
}
#[test]
fn a_face_comes_closer_to_its_place() {
    for (i, (who, head, size, scale)) in [(1, [0.45, 0.45], 0.2, 1.6), (2, [0.56, 0.5], 0.16, 2.0), (1, [0.5, 0.4], 0.2, 1.4)].into_iter().enumerate() {
        let (k, c) = shot(&format!("close-{i}"), vec![at(who, head, size)]);
        let was = seq(&k);
        let o = k.ok("place", json!({"mode": "close_up", "at": "10f", "scale": scale}));
        let s = seq(&k);
        assert_eq!((s.video.len(), s.video[0].clips.len(), s.video[1].clips.len()), (2, 1, 1), "{o}");
        let (below, above) = (&s.video[0].clips[0], &s.video[1].clips[0]);
        // the same shot: the same recording at the same time, from the frame that was asked to its end, over it
        assert_eq!((above.media, above.start, above.end()), (below.media, s.rate.from_frame(10), below.end()), "{o}");
        assert!(**below == *was.video[0].clips[0], "what lies there is as it was");
        // closer, and the face within 2 % of where it is wanted
        let zoom = above.video.value(schemas::clip_video(), "zoom", Time::ZERO);
        assert!((zoom[0] - scale as f32).abs() < 1e-4, "{zoom:?}");
        let f = face(&k, 20);
        assert!((f[0] - 0.5).abs() < 0.02 && (f[1] - 0.42).abs() < 0.02, "{f:?}: {o}");
        // before it begins the shot is as it was
        let g = face(&k, 5);
        assert!((g[0] - head[0] as f64).abs() < 0.04, "{g:?}");
        k.ok("history", json!({"op": "undo"}));
        assert!(*seq(&k) == *was, "one step");
        let _ = c;
    }
}
#[test]
fn a_close_up_says_why_it_cannot() {
    let (k, c) = shot("close-none", vec![]);
    let no = |a: Value| {
        let was = k.p();
        let e = k.no("place", a);
        assert!(*was == *k.p());
        e
    };
    assert!(no(json!({"mode": "close_up", "at": "10f"})).contains("no face was found"));
    assert!(no(json!({"mode": "close_up", "at": "90f"})).contains("there is no picture"));
    assert!(no(json!({"mode": "close_up", "at": "10f", "scale": 1.0})).contains("1.05 to 4"));
    assert!(no(json!({"mode": "close_up", "at": "10f", "source": {"kind": "generator", "generator": "solid"}})).contains("leave source out"));
    // a point instead of a face; no edge of the picture comes into the frame
    let o = k.ok("place", json!({"mode": "close_up", "clip": c, "at": "10f", "scale": 2.0, "point": [0.02, 0.02], "duration": "12f"}));
    assert!(o["limited"].is_string(), "{o}");
    let s = seq(&k);
    let x = &s.video[1].clips[0];
    assert_eq!((s.rate.to_frame_round(x.start), s.rate.to_frame_round(x.end())), (10, 22));
    let p = x.video.value(schemas::clip_video(), "position", Time::ZERO);
    assert!((p[0] - W as f32 / 2.0).abs() < 1.0 && (p[1] - H as f32 / 2.0).abs() < 1.0, "the corner is in the corner: {p:?}");
}
