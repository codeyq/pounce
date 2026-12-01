//! What the timeline draws and what lies over it: labels of the ruler and the signs on it (B5), names of clips on pictures (N1).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Page, Shell};
use serde_json::json;
use std::sync::Arc;

struct T {
    sh: Shell,
    hl: Headless,
    _home: pn_base::Home,
}
fn rate() -> FrameRate {
    FrameRate::new(24, 1)
}
fn f(n: i64) -> Time {
    rate().from_frame(n)
}
fn clip(id: Id, at: i64, len: i64) -> ClipRef {
    Arc::new(Clip { id, media: 7, name: format!("DSC_{id}"), start: f(at), dur: f(len), src_in: f(100), ..Default::default() })
}
fn project(tracks: usize, markers: &[(i64, i64)]) -> Project {
    let mut p = Project { next_id: 10_000, uuid: "00000000-0000-0000-0000-000000drawn0".into(), name: "T".into(), ..Default::default() };
    let info = MediaInfo { duration: f(4000), video: vec![VideoStream { rate: rate(), duration: f(4000), width: 1920, height: 1080, frames: 4000, ..Default::default() }], ..Default::default() };
    p.media.insert(7, Arc::new(MediaItem { id: 7, name: "A".into(), path: "/nowhere/7.mov".into(), info, offline: true, ..Default::default() }));
    let s = Sequence {
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: rate(),
        video: (0..tracks).map(|k| Arc::new(Track { id: 100 + k as Id, kind: TrackKind::Video, clips: (0..4).map(|n| clip(1000 + (k * 10 + n) as Id, n as i64 * 96, 96)).collect(), ..Default::default() })).collect(),
        markers: markers.iter().enumerate().map(|(i, (t, d))| Marker { id: 40 + i as Id, t: f(*t), dur: f(*d), name: format!("M{i}"), color: LabelColor::Blue, ..Default::default() }).collect(),
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(s);
    p
}
impl T {
    fn new(p: Project, scale: f32, lang: Lang, page: Page) -> T {
        let _home = pn_base::Home::new();
        pn_ui::i18n::set_thread_lang(Some(lang));
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = page;
        let mut hl = Headless::new(1728.0, 1117.0, scale);
        hl.platform().inset = 72.0;
        let mut t = T { sh, hl, _home };
        t.frames(4);
        t
    }
    fn frames(&mut self, n: usize) {
        let T { sh, hl, .. } = self;
        for _ in 0..n {
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    fn zoom(&mut self, ppf: f64, origin: i64) {
        self.sh.s.tl.scale = ppf * rate().fps();
        self.sh.s.tl.origin = f(origin);
        self.frames(3);
    }
    fn drawn(&mut self) -> Vec<pn_ui::core::audit::Drawn> {
        let T { sh, hl, .. } = self;
        hl.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui))
    }
    fn nodes(&self, part: &str) -> Vec<(String, Rect)> {
        self.hl.tree().nodes.iter().filter(|n| n.path.contains(part)).map(|n| (n.path.clone(), n.rect)).collect()
    }
    /// Times in the label band of the ruler.
    fn labels(&mut self) -> Vec<(String, Rect)> {
        let r = self.nodes("timeline/ruler").into_iter().find(|n| n.0.ends_with("timeline/ruler")).expect("the ruler").1;
        self.drawn().into_iter().filter(|d| d.rect.cy() >= r.y && d.rect.cy() < r.y + 13.0 && d.rect.x >= r.x - 1.0 && d.text.contains([':', ';'])).map(|d| (d.text, d.rect)).collect()
    }
    /// Where markers are drawn: those that give way to other signs stand in the label band and are smaller.
    fn markers(&self) -> Vec<(String, Rect)> {
        let r = self.nodes("timeline/ruler").into_iter().find(|n| n.0.ends_with("timeline/ruler")).expect("the ruler").1;
        self.nodes("timeline/ruler/marker.")
            .into_iter()
            .map(|(n, h)| {
                let (x, top) = (h.cx(), h.y + 1.5);
                let (w, tall) = if top < r.y + 8.0 { (4.0, 10.0) } else { (5.0, 13.0) };
                (n, rect(x - w, top, 2.0 * w, tall))
            })
            .collect()
    }
}
fn over(a: Rect, b: Rect) -> bool {
    let x = a.intersect(&b);
    x.w > 0.5 && x.h > 0.5
}
/// B5: a time that a sign would cover is left out, the others stay; nothing is lost but that label.
#[test]
fn labels_give_way_to_signs() {
    let (mut left_out, mut kept) = (0, 0);
    for k in [1.0, 2.0] {
        for ppf in [1.5, 4.0, 9.0, 45.0] {
            for head in [0i64, 3, 5, 12, 24, 30, 48, 52, 73, 97, 120, 124] {
                // markers round the head and round labels
                let marks = [(head + 1, 0), (head - 1, 0), (52, 24), (120, 0), (127, 0), (200, 0)].map(|m| (m.0.max(0), m.1));
                let mut t = T::new(project(2, &marks), k, Lang::En, Page::Edit);
                t.sh.s.place_playhead(f(head), false);
                t.zoom(ppf, 0);
                let (labels, markers) = (t.labels(), t.markers());
                let at = format!("{k}x {ppf} pt a frame, playhead {head}");
                for (text, r) in &labels {
                    for (name, m) in &markers {
                        assert!(!over(*r, *m), "{at}: {text} at {r:?} under {name} at {m:?}");
                    }
                }
                // what no sign is near is there: the same ruler without signs shows which labels there are
                let mut bare = T::new(project(2, &[]), k, Lang::En, Page::Edit);
                bare.sh.s.place_playhead(f(head), false);
                bare.zoom(ppf, 0);
                for (text, r) in bare.labels() {
                    let touched = markers.iter().any(|m| over(rect(r.x - 4.0, r.y - 2.0, r.w + 8.0, r.h + 4.0), m.1));
                    let there = labels.iter().any(|l| l.0 == text);
                    if !touched {
                        assert!(there, "{at}: {text} is gone and nothing is there");
                        kept += 1;
                    } else if !there {
                        left_out += 1;
                    }
                }
            }
        }
    }
    println!("{left_out} labels left out, {kept} kept");
    assert!(left_out > 10 && kept > 100, "{left_out} {kept}");
}
/// What lies under other signs: of two markers close to each other both are seen, beside ears and the playhead too.
#[test]
fn markers_do_not_hide_each_other() {
    for k in [1.0, 2.0] {
        for (a, b, head) in [(60, 61, 300), (60, 62, 300), (60, 61, 64), (60, 62, 58), (100, 101, 0)] {
            let mut t = T::new(project(2, &[(a, 0), (b, 0)]), k, Lang::En, Page::Edit);
            t.sh.s.place_playhead(f(head), false);
            t.zoom(4.0, 0);
            let m = t.markers();
            assert_eq!(m.len(), 2);
            let (p, q) = (m[0].1, m[1].1);
            let x = p.intersect(&q);
            let hidden = (x.w.max(0.0) * x.h.max(0.0)) / (p.w * p.h).min(q.w * q.h);
            assert!(hidden < 0.5, "{k}x markers at {a} and {b}, playhead {head}: {:.0} % of one is covered: {p:?} {q:?}", hidden * 100.0);
        }
    }
}
/// N1: names on tracks without a name strip stand on a plate, not on the picture; bow-ties of transitions and ears do not lie on them.
#[test]
fn names_stand_on_a_plate() {
    for (k, far) in [(1.0, 0), (2.0, 0), (1.0, 1200), (2.0, 1200)] {
        let mut p = project(14, &[]);
        let sid = p.active_sequence;
        // a clip that is off, and one with fades
        // a clip far away makes the others narrow (Deliver shows everything)
        if far > 0 {
            Arc::make_mut(&mut p.seq_mut(sid).unwrap().video[5]).clips.push(clip(5000, far, 96));
        }
        let off = Arc::make_mut(&mut Arc::make_mut(&mut p.seq_mut(sid).unwrap().video[0]).clips[2]);
        off.enabled = false;
        let fade = Arc::make_mut(&mut Arc::make_mut(&mut p.seq_mut(sid).unwrap().video[0]).clips[3]);
        fade.fade_in = f(10);
        let mut t = T::new(p, k, Lang::En, Page::Deliver);
        for (c, edge) in [(1001, "head"), (1011, "head"), (1013, "tail")] {
            t.sh.s.app.call(&Ctx::none(), "transition", json!({"op": "set", "clips": [format!("clip:{c}")], "edge": edge, "type": "cross_dissolve", "dur": "30f"})).unwrap();
        }
        t.frames(3);
        t.frames(2);
        let clips: Vec<(String, Rect)> = t.nodes("timeline/tracks/clip.").into_iter().collect();
        let low: Vec<_> = clips.iter().filter(|c| c.1.h < 30.0 && c.1.h >= 18.0).collect();
        assert!(low.len() >= 8, "low tracks: {clips:?}");
        let names: Vec<_> = t.drawn().into_iter().filter(|d| d.text.starts_with("DSC_")).collect();
        let (w, _) = t.hl.pixel_size();
        let px = t.hl.pixels().unwrap();
        let at = |x: f32, y: f32| { let i = (((y * k) as usize) * w as usize + (x * k) as usize) * 4; [px[i] as f32, px[i + 1] as f32, px[i + 2] as f32] };
        // where transitions lie, from the model
        let seq = t.sh.s.app.engine.doc.snapshot().active().cloned().unwrap();
        let mut trans: Vec<(String, Rect)> = vec![];
        for track in &seq.video {
            for (i, c) in track.clips.iter().enumerate() {
                let Some((_, r)) = clips.iter().find(|n| n.0.ends_with(&format!("clip.{}", c.id))) else { continue };
                let ppf = r.w / rate().to_frame_round(c.dur) as f32;
                let at = |t: Time| r.x + rate().to_frame_round(t - c.start) as f32 * ppf;
                for (h, cut, head) in [(&c.head, c.start, true), (&c.tail, c.end(), false)] {
                    let Some(h) = h else { continue };
                    // at a free end all of it is inside the clip
                    let joined = if head { i > 0 && track.clips[i - 1].end() == c.start } else { track.clips.get(i + 1).is_some_and(|n| n.start == c.end()) };
                    let before = if joined { h.dur.mul_f64(h.align as f64) } else if head { Time::ZERO } else { h.dur };
                    let from = cut - before;
                    trans.push((format!("{} {i}", c.id), rect(at(from), r.y, rate().to_frame_round(h.dur) as f32 * ppf, r.h)));
                }
            }
        }
        assert!(trans.len() >= 3, "{trans:?}");
        let mut seen = 0;
        for (path, r) in &low {
            let Some(n) = names.iter().find(|n| n.rect.cy() >= r.y && n.rect.cy() < r.b() && n.rect.x >= r.x - 1.0 && n.rect.r() <= r.r() + 1.0) else { continue };
            // the plate: the body of the clip, darkened, beside the text on both sides, as high as the letters
            // (the brightest of the body: offline clips are hatched)
            let body = (0..40).map(|i| at(r.x + 4.0 + i as f32 * (r.w - 8.0) / 40.0, r.y + 2.0)).max_by(|a, b| a.iter().sum::<f32>().total_cmp(&b.iter().sum::<f32>())).unwrap();
            for x in [n.rect.x - 2.0, n.rect.r() + 2.0] {
                let p = at(x, n.rect.cy());
                let ratio = (p[0] + p[1] + p[2]) / (body[0] + body[1] + body[2]).max(1.0);
                assert!(ratio < 0.55 || body.iter().sum::<f32>() < 60.0, "{k}x {path}: no plate at {x} ({p:?} on {body:?})");
            }
            seen += 1;
        }
        println!("DBG {k} {far}: seen {seen}, names {}, clips {:?}", names.len(), low.iter().take(5).map(|c| c.1).collect::<Vec<_>>());
        assert!(seen >= 4, "{seen} names were looked at");
        // nothing of a transition is on a name
        for (path, r) in trans {
            for n in &names {
                assert!(!over(r, n.rect), "{k}x {far}: the transition {path} lies on '{}' {:?}", n.text, n.rect);
            }
        }
    }
}

/// edit-names-clear: on tracks of 24 pt the name is laid out in what transitions and the ears of fades leave free, shortened there, and left out where less
/// than the icon fits; it stays where it is when the pointer comes, where there is room for it.
#[test]
fn names_are_clear_of_transitions_and_ears() {
    // (length, transition before, transition after, fade in, fade out): frames
    let cases: [(i64, i64, i64, i64, i64); 16] = [
        (96, 0, 0, 0, 0), (96, 24, 24, 0, 0), (96, 0, 0, 12, 12), (96, 24, 24, 20, 20), (96, 60, 0, 0, 0), (96, 0, 60, 0, 0), (96, 48, 48, 0, 0), (96, 0, 0, 70, 0),
        (96, 0, 0, 0, 70), (96, 0, 0, 48, 48), (96, 0, 0, 60, 60), (40, 10, 10, 0, 0), (40, 0, 0, 10, 0), (20, 0, 0, 0, 0), (12, 0, 0, 0, 0), (300, 30, 30, 40, 40),
    ];
    let mut drawn_names = 0;
    for (k, ppf) in [(1.0, 1.5), (2.0, 1.5), (1.0, 4.0), (2.0, 0.6)] {
        let mut p = project(1, &[]);
        let sid = p.active_sequence;
        let q = p.seq_mut(sid).unwrap();
        // the name of a clip says which it is; enough tracks that all are low
        q.video = (0..10)
            .map(|t| {
                let (mut at, mut clips) = (0, vec![]);
                for (i, (len, head, tail, fi, fo)) in cases.iter().enumerate() {
                    let mut c = (*clip(2000 + t * 100 + i as Id, at, *len)).clone();
                    c.name = format!("N{t}x{i:02} with quite a long name that has to be shortened");
                    (c.fade_in, c.fade_out) = (f(*fi), f(*fo));
                    c.head = (*head > 0).then(|| Transition { kind: "cross_dissolve".into(), dur: f(*head), align: 0.5, ..Default::default() });
                    c.tail = (*tail > 0).then(|| Transition { kind: "cross_dissolve".into(), dur: f(*tail), align: 0.5, ..Default::default() });
                    clips.push(Arc::new(c));
                    // (with a gap, so that each has its own transitions)
                    at += len + 10;
                }
                Arc::new(Track { id: 100 + t as Id, kind: TrackKind::Video, clips, ..Default::default() })
            })
            .collect();
        // with the sign of media that are not here before the name, and without it
        Arc::make_mut(p.media.get_mut(&7).unwrap()).offline = ppf != 4.0;
        let mut t = T::new(p, k, Lang::En, Page::Deliver);
        t.zoom(ppf, 0);
        for pass in 0..2 {
            let clips: Vec<(String, Rect)> = t.nodes("timeline/tracks/clip.").into_iter().filter(|c| c.1.h < 30.0 && c.1.h >= 18.0).collect();
            assert!(clips.len() >= 16, "low tracks: {:?}", t.nodes("timeline/tracks/clip.").iter().take(3).collect::<Vec<_>>());
            // (there is a limit to how far it zooms out)
            let ppf = clips.iter().find(|c| c.0.ends_with("00")).map(|c| c.1.w / 96.0).unwrap();
            if pass == 1 {
                // the pointer over each clip in turn would be slow: over one of every kind
                let over = clips.iter().filter(|c| c.1.w > 60.0).nth(3).unwrap().1;
                t.hl.run(&format!("mouse {} {}", over.cx(), over.cy()), &mut |ui: &mut Ui| t.sh.ui(ui)).unwrap();
                t.frames(3);
            }
            let seq = t.sh.s.app.engine.doc.snapshot().active().cloned().unwrap();
            // (what is shortened is several pieces)
            let names: Vec<_> = t.drawn().into_iter().filter(|d| d.text.starts_with('N') && d.text[1..].starts_with(|c: char| c.is_ascii_digit()) || d.text.is_empty()).collect();
            for (path, r) in &clips {
                let id: Id = path.rsplit('.').next().unwrap().parse().unwrap();
                let c = seq.clip(id).unwrap();
                // (the last one leaves the view)
                let x = |frames: Time| rate().to_frame_round(frames) as f32 * ppf;
                let end = r.x + x(c.dur);
                let mut things: Vec<(&str, Rect)> = vec![];
                if let Some(h) = &c.head {
                    things.push(("transition", rect(r.x, r.y, x(h.dur), r.h)))
                }
                if let Some(h) = &c.tail {
                    things.push(("transition", rect(end - x(h.dur), r.y, x(h.dur), r.h)))
                }
                let ears = x(c.dur) >= 48.0;
                if ears && c.fade_in > Time::ZERO {
                    things.push(("ear", rect(r.x + x(c.fade_in).max(10.0), r.y, 8.0, 8.0)))
                }
                if ears && c.fade_out > Time::ZERO {
                    things.push(("ear", rect(end - x(c.fade_out).max(10.0) - 8.0, r.y, 8.0, 8.0)))
                }
                let name = names.iter().find(|n| n.rect.cy() >= r.y && n.rect.cy() < r.b() && n.rect.x >= r.x - 1.0 && n.rect.x < r.r());
                // what is free, to a point, as a person would measure it
                let free = {
                    let mut best = 0.0f32;
                    let mut run = 0.0f32;
                    let mut px = r.x + 4.0;
                    while px < r.r() - 4.0 {
                        let taken = things.iter().any(|(_, t)| px > t.x - 7.0 && px < t.r() + 7.0);
                        run = if taken { 0.0 } else { run + 1.0 };
                        best = best.max(run);
                        px += 1.0;
                    }
                    best
                };
                match name {
                    Some(n) => {
                        drawn_names += 1;
                        for (what, t) in &things {
                            // (its plate, and 2 pt of air to a transition)
                            let side = if *what == "transition" { 6.0 } else { 4.0 };
                            let plate = rect(n.rect.x - side, n.rect.y, n.rect.w + 2.0 * side, n.rect.h);
                            // (an ear is a triangle of 8 pt at the top; the plate is as high as the letters and a little more)
                            let t = rect(t.x, r.y, t.w, r.h);
                            assert!(!over(t, plate), "{k}x {ppf}: a {what} {t:?} meets '{}' {plate:?} of {id} in {r:?}", n.text);
                        }
                        assert!(n.rect.x >= r.x && n.rect.r() <= r.r() + 1.0, "{k}x {ppf}: '{}' leaves its clip", n.text);
                    }
                    None => assert!(free < 30.0 || r.w < 24.0, "{k}x {ppf} {pass}: {id} has {free} pt free in {r:?} and no name: {things:?}"),
                }
                if free < 8.0 {
                    assert!(name.is_none(), "{k}x {ppf}: {id} has {free} pt and a name");
                }
            }
        }
    }
    assert!(drawn_names > 150, "{drawn_names}");
    // nothing moves when the pointer comes, where there is room
    let mut p = project(10, &[]);
    let sid = p.active_sequence;
    for t in &mut p.seq_mut(sid).unwrap().video {
        for c in &mut Arc::make_mut(t).clips {
            Arc::make_mut(c).name = "N a name that is longer than its clip is wide, however wide it may be, and longer".into();
        }
    }
    let mut t = T::new(p, 1.0, Lang::En, Page::Deliver);
    t.zoom(1.5, 0);
    let r = t.nodes("timeline/tracks/clip.").into_iter().find(|c| c.1.h < 30.0 && c.1.h >= 18.0 && c.1.w > 100.0).unwrap().1;
    let at = |t: &mut T| t.drawn().into_iter().find(|n| (n.text.starts_with('N') || n.text.is_empty()) && n.rect.cy() > r.y && n.rect.cy() < r.b() && n.rect.x >= r.x && n.rect.x < r.r()).map(|n| n.rect).unwrap();
    let before = at(&mut t);
    t.hl.run(&format!("mouse {} {}", r.cx(), r.cy()), &mut |ui: &mut Ui| t.sh.ui(ui)).unwrap();
    t.frames(4);
    assert_eq!(at(&mut t), before);
}
/// edit-names-clear: low tracks with transitions at both ends and fades look as they did. Made on the reference machine; `POUNCE_BLESS=1` makes it again, and
/// then somebody looks at it.
#[test]
fn low_tracks_look_as_they_did() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/low-tracks.png");
    let mut p = project(1, &[]);
    let sid = p.active_sequence;
    let kinds = [(24, 24, 0, 0), (0, 0, 14, 14), (24, 24, 30, 30), (60, 0, 0, 0), (0, 0, 70, 0), (0, 0, 60, 60)];
    let q = p.seq_mut(sid).unwrap();
    q.video = (0..10)
        .map(|t| {
            let clips = kinds.iter().enumerate().map(|(i, (head, tail, fi, fo))| {
                let mut c = (*clip(2000 + t * 100 + i as Id, i as i64 * 106, 96)).clone();
                (c.kind, c.generator, c.media) = (ClipKind::Generator, "solid".into(), 0);
                c.name = if t % 2 == 0 { format!("Day {i}") } else { format!("Clip {i} of the first day, the second take") };
                (c.fade_in, c.fade_out) = (f(*fi), f(*fo));
                let x = |n: i64| (n > 0).then(|| Transition { kind: "cross_dissolve".into(), dur: f(n), align: 0.5, ..Default::default() });
                (c.head, c.tail) = (x(*head), x(*tail));
                Arc::new(c)
            });
            Arc::new(Track { id: 100 + t as Id, kind: TrackKind::Video, clips: clips.collect(), ..Default::default() })
        })
        .collect();
    let mut t = T::new(p, 1.0, Lang::En, Page::Deliver);
    t.zoom(1.5, 0);
    t.frames(6);
    let low: Vec<Rect> = t.nodes("timeline/tracks/clip.").into_iter().map(|c| c.1).filter(|r| r.h < 30.0 && r.h >= 18.0).collect();
    let (top, left) = (low.iter().map(|r| r.y).fold(f32::MAX, f32::min), low.iter().map(|r| r.x).fold(f32::MAX, f32::min));
    let (x0, y0, w, h) = (left as usize, top as usize, 960, 50);
    let cut = |t: &mut T| -> Vec<u8> {
        let wide = t.hl.pixel_size().0 as usize;
        let px = t.hl.pixels().unwrap();
        (y0..y0 + h).flat_map(|y| px[(y * wide + x0) * 4..(y * wide + x0 + w) * 4].to_vec()).collect()
    };
    let _ = cut(&mut t);
    let px = cut(&mut t);
    if std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1") {
        let i = pn_media::Image { w: w as u32, h: h as u32, px: px.chunks_exact(4).map(|c| [c[0], c[1], c[2], 255].map(|v| v as f32 / 255.0)).collect(), color_space: "srgb".into() };
        pn_media::save_image(&file, &i, pn_media::ImageFormat::Png8, 1.0).unwrap();
    }
    let want = pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display()));
    assert_eq!((want.w as usize, want.h as usize), (w, h));
    let distance = |px: &[u8]| {
        let d = px.chunks_exact(4).zip(&want.px).map(|(a, b)| (0..3).map(|i| (a[i] as f32 - b[i] * 255.0).abs()).fold(0.0, f32::max));
        d.fold((0.0, 0), |(s, far), d| (s + d as f64 / (w * h) as f64, far + (d > 24.0) as usize))
    };
    let same = |d: (f64, usize)| d.0 < 0.35 && d.1 * 2000 < w * h;
    assert!(same(distance(&px)), "{:?}", distance(&px));
    // a name that stands three points to the side would not be the same
    let moved: Vec<u8> = px.chunks_exact(w * 4).flat_map(|r| [&r[12..], &r[..12]].concat()).collect();
    assert!(!same(distance(&moved)), "{:?}", distance(&moved));
}
