//! What changes over time is seen changing, in the other places (G-81): effects, generators, fades, retiming, ramps, moves and keys, with a dot that
//! runs their curve; a node that is left out; states of the project; caption styles.
use looked::*;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::*;
use pn_ui::prelude::Role;
use pn_views::Obj;
use pn_views::session::Page;
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod looked;

/// A clip over the first colour, from 0.4 s for three seconds; the playhead is at 2 s.
fn over(make: impl FnOnce(&mut Project) -> Clip) -> (T, Id) {
    let mut id = 0;
    let t = T::with(2400.0, |p, q| {
        let mut c = make(p);
        (c.start, c.dur) = (Time::from_secs(0.4), Time::SECOND * 3);
        if c.id == 0 {
            c.id = p.new_id();
        }
        id = c.id;
        q.video.push(Arc::new(Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() }));
    });
    (t, id)
}
fn made(kind: &str) -> Clip {
    Clip { kind: ClipKind::Generator, generator: kind.into(), name: kind.into(), ..Default::default() }
}
fn checker(fx: &[&str]) -> impl FnOnce(&mut Project) -> Clip {
    let fx: Vec<String> = fx.iter().map(|x| x.to_string()).collect();
    move |p| {
        let mut c = made("color_checker");
        c.fx = fx.iter().map(|k| Effect::new(p.new_id(), k)).collect();
        c
    }
}
impl T {
    fn clip(&self, id: Id) -> ClipRef {
        self.sh.s.seq().unwrap().clip(id).unwrap().clone()
    }
    /// What the viewer shows of a clip.
    fn shown(&self, id: Id) -> Option<ClipRef> {
        let p = self.sh.s.app.engine.playback.program()?;
        p.project.seq(p.seq)?.clip(id).cloned()
    }
    /// A choice of the open list: the first that is not the one that is set.
    fn other(&self) -> String {
        let rows = self.rows();
        rows.iter().find(|r| !r.flags.has(pn_ui::prelude::Flags::CHECKED)).unwrap_or_else(|| panic!("one choice: {rows:?}")).label.clone()
    }
    /// Pixels of the interface in a rectangle of points.
    fn pixels(&mut self, r: Rect) -> Vec<[u8; 4]> {
        let v = self.hl.pixels().unwrap();
        let w = self.hl.pixel_size().0 as usize;
        let mut out = vec![];
        for y in r.y as usize..r.b() as usize {
            for x in r.x as usize..r.r() as usize {
                let i = (y * w + x) * 4;
                out.push(v[i..i + 4].try_into().unwrap());
            }
        }
        out
    }
    /// The palette with something typed.
    fn palette(&mut self, text: &str) {
        self.go("command app.palette");
        self.frames(3);
        self.go(&format!("type {text}"));
        self.pass(1.0 / 1000.0);
    }
    fn gone(&mut self) {
        self.pass(1.0 / 60.0);
        self.pass(1.0 / 60.0);
        assert!(self.playing().is_none() && self.sh.s.preview.is_none() && self.sh.s.app.engine.playback.program().is_none(), "{:?}", self.sh.s.preview);
    }
}
fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.07
}
// ------------------------------------------------------------------ (3)
/// A choice of an effect whose picture depends on the time: three seconds of it on the frame of the playhead; its clip is there as it was.
#[test]
fn a_choice_of_an_effect_that_runs() {
    let (mut t, id) = over(checker(&["film_look"]));
    let fx = t.clip(id).fx[0].id;
    t.select(Obj::Clip(id));
    let before = t.state();
    t.list(&format!("fx.{fx}/params"), "stock");
    let name = t.other();
    t.over(&name);
    t.rests();
    assert!(t.playing().is_some(), "{:?}", t.sh.s.preview);
    let v = t.course(id, 3.9);
    assert!(same(ends(&v).0, 1.6) && same(ends(&v).1, 4.6), "from the playhead, three seconds: {:?}", ends(&v));
    let i = v.iter().position(|x| same(*x, 1.6)).unwrap();
    let j = i + v[i..].iter().position(|x| *x >= 3.6).unwrap();
    assert!(((j - i) as f64 / 60.0 - 2.0).abs() < 0.15, "at its real speed");
    t.until("it begins", |t| same(t.along(id), 1.6));
    let a = t.picture();
    t.until("it goes on", |t| t.along(id) > 2.6);
    let b = t.picture();
    assert!(points(&a, &b, 8) > 1000, "it runs");
    assert!(!t.sh.s.split, "nothing is beside what moves");
    assert_eq!(t.state(), before);
    t.go("key escape");
    t.gone();
    // the clip is not under the playhead: it is seen there all the same
    t.sh.s.place_playhead(Time::SECOND * 6, false);
    t.frames(4);
    t.list(&format!("fx.{fx}/params"), "stock");
    t.over(&name);
    t.rests();
    for _ in 0..120 {
        t.pass(1.0 / 60.0);
        assert!(t.shown(id).unwrap().contains(t.sh.s.f.t), "it is not in the picture");
    }
    t.go("key escape");
    t.gone();
}
/// An effect that stands: one picture, with what it was before at the left; in the viewer and in its row.
#[test]
fn an_effect_that_stands() {
    let (mut t, id) = over(checker(&[]));
    t.select(Obj::Clip(id));
    t.frames(4);
    let before = t.state();
    let bare = t.picture();
    t.find("effects", "Gaussian");
    t.hover("fx:gaussian_blur");
    for _ in 0..40 {
        t.pass(1.0 / 60.0);
        assert_eq!(t.playing(), None, "it stands");
    }
    assert_eq!(t.sh.s.preview.as_deref(), Some("Gaussian Blur"));
    let hang = Instant::now();
    while !t.hl.dump().contains("Before / After") {
        t.pass(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(3));
        assert!(hang.elapsed() < Duration::from_secs(120), "what it was before is not there");
    }
    let after = t.picture();
    t.frames(4);
    assert!(points(&bare, &after, 8) > 5000, "the effect is in the picture");
    // the viewer on the screen: the left half is the picture before, the right half is not
    let pic = t.hl.tree().nodes.iter().find(|n| n.path.ends_with("/sides")).expect("the two sides").visible;
    let (l, r) = (rect(pic.x + 40.0, pic.y + 60.0, pic.w * 0.5 - 60.0, pic.h - 120.0), rect(pic.cx() + 20.0, pic.y + 60.0, pic.w * 0.5 - 60.0, pic.h - 120.0));
    let (la, ra) = (t.pixels(l), t.pixels(r));
    t.away();
    t.frames(6);
    t.picture();
    t.frames(3);
    let (lb, rb) = (t.pixels(l), t.pixels(r));
    let off = |a: &[[u8; 4]], b: &[[u8; 4]]| a.iter().zip(b).filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 6)).count();
    assert!(off(&la, &lb) * 100 < la.len(), "left: as it was: {} of {}", off(&la, &lb), la.len());
    assert!(off(&ra, &rb) * 20 > ra.len(), "right: blurred: {} of {}", off(&ra, &rb), ra.len());
    assert_eq!(t.state(), before);
    assert!(!t.hl.dump().contains("Before / After"));
    // the row: a line in its middle, and the left half is that of every effect
    let row = t.row("fx:gaussian_blur");
    let left = rect(row.x + 10.0, row.y + 4.0, 24.0, 30.0);
    let hang = Instant::now();
    loop {
        t.pass_made(1.0 / 60.0);
        let a = t.pixels(left);
        if a.iter().any(|p| p[0] != a[0][0]) {
            break;
        }
        assert!(hang.elapsed() < Duration::from_secs(60), "no picture in the row");
    }
    let a = t.pixels(left);
    t.find("effects", "Posterize");
    t.pass_made(1.0 / 60.0);
    t.pass_made(1.0 / 60.0);
    let row = t.row("fx:posterize");
    let b = t.pixels(rect(row.x + 10.0, row.y + 4.0, 24.0, 30.0));
    assert!(off(&a, &b) * 20 < a.len(), "before is the same for all: {} of {}", off(&a, &b), a.len());
}
/// The menu that adds effects shows them before they are chosen.
#[test]
fn the_menu_that_adds_effects() {
    let (mut t, id) = over(checker(&[]));
    t.select(Obj::Clip(id));
    let before = t.state();
    let add = t.hl.tree().nodes.iter().find(|n| n.path.contains("inspector") && n.path.ends_with("/add_fx")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", t.hl.dump()));
    t.reveal(&add);
    t.go(&format!("click {add}"));
    t.frames(2);
    t.menu(&["Stylize", "Glitch"]);
    assert!(t.sh.s.preview.as_deref().is_some_and(|n| n.contains("Glitch")), "{:?}", t.sh.s.preview);
    t.rests();
    assert_eq!(t.playing().as_deref(), Some("fx:glitch"));
    t.go("key escape");
    t.gone();
    assert_eq!(t.state(), before);
}
impl T {
    /// Goes through an open menu: the pointer to each item in turn.
    fn menu(&mut self, names: &[&str]) {
        for (i, n) in names.iter().enumerate() {
            let hang = Instant::now();
            let at = loop {
                if let Some(x) = self.hl.tree().nodes.iter().filter(|r| r.role == Role::MenuItem && r.visible.h > 12.0).find(|r| r.label == *n) {
                    break x.visible.center();
                }
                self.pass(1.0 / 60.0);
                assert!(hang.elapsed() < Duration::from_secs(20), "no {n}: {:?}", self.hl.tree().nodes.iter().filter(|r| r.role == Role::MenuItem).map(|r| r.label.clone()).collect::<Vec<_>>());
            };
            self.hl.mouse_move(at.x - 1.0, at.y);
            self.pass(1.0 / 1000.0);
            self.hl.mouse_move(at.x, at.y);
            self.pass(1.0 / 1000.0);
            if i + 1 < names.len() {
                // its submenu opens after a moment
                self.pass(0.13);
                self.pass(1.0 / 60.0);
            }
        }
    }
}
/// The kind of a generator and what is chosen of it: one that runs is seen running from its beginning, one that stands stands.
#[test]
fn choices_of_a_generator() {
    let (mut t, id) = over(|_| made("grid"));
    t.select(Obj::Clip(id));
    let before = t.state();
    t.list("clip∕generator", "generator");
    t.go("type countdown");
    t.frames(2);
    t.over("Countdown Leader");
    t.rests();
    let v = t.course(id, 3.9);
    assert!(same(ends(&v).0, 0.0) && same(ends(&v).1, 3.0), "{:?}", ends(&v));
    assert_eq!(t.shown(id).unwrap().generator, "countdown");
    t.go("key escape");
    t.gone();
    t.list("clip∕generator", "generator");
    t.go("type checkerb");
    t.frames(2);
    t.over("Checkerboard");
    for _ in 0..40 {
        t.pass(1.0 / 60.0);
        assert_eq!(t.playing(), None);
    }
    assert!(t.sh.s.preview.is_some());
    assert_eq!(t.state(), before);
}
// ------------------------------------------------------------------ (4)
/// The dot on the curve of the row that is looked at: where it is in the row, 0..1.
fn dot(t: &mut T, name: &str) -> Option<f32> {
    let row = t.hl.tree().nodes.iter().find(|r| r.role == Role::MenuItem && r.label == name).unwrap_or_else(|| panic!("no {name}")).visible;
    let g = rect(row.r() - 46.0, row.y, 46.0, row.h);
    let px = t.pixels(g);
    let accent = |p: &[u8; 4]| {
        // (yellow, whichever of red and blue comes first)
        p[1] > 150 && p[0].max(p[2]) > 130 && p[0].min(p[2]) < 120
    };
    let w = g.w as usize;
    let v: Vec<f32> = px.iter().enumerate().filter(|(_, p)| accent(p)).map(|(i, _)| (i % w) as f32).collect();
    (v.len() >= 4).then(|| v.iter().sum::<f32>() / v.len() as f32 / g.w)
}
/// How pictures come and go: a fade runs, with the frame of the playhead, and a dot on its curve.
#[test]
fn fades_run_with_a_dot() {
    let (mut t, id) = over(checker(&[]));
    t.sh.s.app.engine.doc.edit("fade", "", |p| { let q = p.active_sequence; let c = p.clip_mut(q, id)?; (c.fade_in, c.fade_out) = (Time::SECOND, Time::from_secs(0.5)); Ok(()) }).unwrap();
    t.frames(3);
    t.select(Obj::Clip(id));
    let before = t.state();
    t.list("clip∕fades", "fade_curve");
    let name = t.other();
    t.over(&name);
    assert!(dot(&mut t, &name).is_none(), "at rest it is the curve");
    t.rests();
    let mut at = vec![];
    let mut dots = vec![];
    for k in 0..60 {
        t.pass(1.0 / 60.0);
        at.push(t.along(id));
        if k % 6 == 0 {
            dots.push((t.along(id), t.sh.s.moving.run(), dot(&mut t, &name)));
        }
    }
    assert!(same(ends(&at).0, 0.0) && ends(&at).1 > 0.8, "{:?}", ends(&at));
    let seen: Vec<f32> = dots.iter().filter_map(|d| d.2).collect();
    assert!(seen.len() > 5 && seen.windows(2).all(|w| w[1] >= w[0] - 0.02) && seen.last().unwrap() - seen[0] > 0.3, "the dot goes along: {dots:?}");
    let v = t.course(id, 3.0);
    assert!(same(ends(&v).0, 0.0) && same(ends(&v).1, 3.0) && v.iter().all(|x| *x < 2.1 || *x > 2.43), "in, one second, out");
    assert_eq!(t.state(), before);
    t.go("key escape");
    t.gone();
    assert_eq!(t.sh.s.moving.run(), None);
}
/// A fade of sound: the dot runs in its row, and the viewer shows nothing.
#[test]
fn a_fade_of_sound_has_only_its_dot() {
    let mut id = 0;
    let mut t = T::with(2400.0, |p, q| {
        let c = Clip { id: p.new_id(), kind: ClipKind::Media, media: media(p), start: Time::ZERO, dur: Time::SECOND * 4, ..Default::default() };
        id = c.id;
        q.audio.push(Arc::new(Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() }));
    });
    t.select(Obj::Clip(id));
    t.list("clip∕sound_fades", "fade_in_curve");
    let name = t.other();
    t.over(&name);
    t.rests();
    assert!(t.playing().is_some());
    let mut seen = vec![];
    for _ in 0..50 {
        t.pass(1.0 / 60.0);
        seen.push(t.sh.s.moving.run().expect("it runs"));
        assert!(t.sh.s.app.engine.playback.program().is_none() && t.sh.s.preview.is_none());
    }
    assert!(seen.windows(2).all(|w| w[1] >= w[0]) && seen.last().unwrap() - seen[0] > 0.7, "{seen:?}");
    assert_eq!(t.made(), (0, 0), "no picture is made");
}
/// A media item that is not there: a picture at fifty frames a second, and sound.
fn media(p: &mut Project) -> Id {
    let mut m = MediaItem { id: p.new_id(), name: "A".into(), path: "/no/a.mov".into(), ..Default::default() };
    m.info.video.push(VideoStream { codec: "hevc".into(), width: 1920, height: 1080, bit_depth: 8, chroma: 420, rate: FrameRate::new(25, 1), frames: 1000, duration: Time::SECOND * 40, ..Default::default() });
    m.info.audio.push(AudioStream { codec: "pcm24".into(), sample_rate: 48000, channels: 2, bit_depth: 24, ..Default::default() });
    m.info.duration = Time::SECOND * 40;
    let id = m.id;
    p.add_media(m);
    id
}
fn footage(speed: f64) -> impl FnOnce(&mut Project) -> Clip {
    move |p| Clip { kind: ClipKind::Media, media: media(p), name: "A".into(), speed, src_in: Time::SECOND, ..Default::default() }
}
/// How frames between frames are made: the clip runs from the playhead on, where it has not one for every frame; else nothing changes.
#[test]
fn retiming_runs_from_the_playhead() {
    for (speed, moves) in [(0.5, true), (1.0, false)] {
        let (mut t, id) = over(footage(speed));
        t.select(Obj::Clip(id));
        let before = t.state();
        t.list("clip∕speed", "retime");
        let name = t.other();
        t.over(&name);
        if !moves {
            for _ in 0..40 {
                t.pass(1.0 / 60.0);
                assert_eq!(t.playing(), None, "there is a frame for every frame");
            }
            continue;
        }
        t.rests();
        let v = t.course(id, 2.4);
        assert!(same(ends(&v).0, 1.6) && same(ends(&v).1, 3.0), "{:?}", ends(&v));
        // its picture runs with it
        let c = t.shown(id).unwrap();
        assert!(!c.freeze && c.source_time(t.sh.s.f.t) == t.clip(id).source_time(t.clip(id).start + (t.sh.s.f.t - c.start)), "what it shows there");
        assert_eq!(t.state(), before);
    }
}
/// Ramps from the menu of a clip, and from the palette: the whole clip with its new speed, with a dot on the curve.
#[test]
fn ramps_of_a_clip() {
    let (mut t, id) = over(footage(1.0));
    t.select(Obj::Clip(id));
    let before = t.state();
    let at = t.hl.tree().nodes.iter().find(|n| n.path.contains("timeline") && n.addr == format!("clip:{id}") && n.visible.w > 4.0).unwrap_or_else(|| panic!("{}", t.hl.dump())).clone();
    t.go(&format!("rclick {}", at.path));
    t.frames(2);
    t.menu(&["Speed", "Hero"]);
    assert_eq!(t.sh.s.preview.as_deref(), Some("Hero"), "{:?}", t.rows());
    t.rests();
    assert!(t.playing().is_some_and(|k| k.starts_with("speed")));
    let whole = t.shown(id).unwrap().dur.secs();
    assert!(whole < 2.9, "two thirds of it run twice as fast: {whole}");
    let v = t.course(id, whole + 0.9);
    assert!(same(ends(&v).0, 0.0) && same(ends(&v).1, whole), "{:?} {whole}", ends(&v));
    assert!(t.shown(id).unwrap().remap.len() > 2 && !t.shown(id).unwrap().freeze, "its picture runs with it");
    t.until("it begins", |t| same(t.along(id), 0.0));
    let mut seen = vec![];
    for _ in 0..8 {
        for _ in 0..8 {
            t.pass(1.0 / 60.0);
        }
        seen.push(dot(&mut t, "Hero"));
    }
    let xs: Vec<f32> = seen.iter().flatten().copied().collect();
    assert!(xs.len() >= 5 && xs.windows(2).all(|w| w[1] > w[0] - 0.02) && xs.last().unwrap() - xs[0] > 0.2, "{seen:?}");
    t.go("key escape");
    t.frames(2);
    t.go("key escape");
    t.frames(2);
    t.go("key escape");
    t.gone();
    assert_eq!(t.state().0, before.0);
    // the palette
    t.palette("Bullet");
    assert_eq!(t.sh.s.preview.as_deref(), Some("Bullet time"), "{}", t.hl.dump());
    t.pass(0.26);
    t.pass(1.0 / 1000.0);
    assert!(t.playing().is_some_and(|k| k.contains("bullet")));
    t.go("key escape");
    t.gone();
    assert_eq!((t.state().0, t.state().1), (before.0, before.1));
}
/// A move over the picture: from the beginning of the clip, on the frame of the playhead.
#[test]
fn moves_over_the_picture() {
    let (mut t, id) = over(footage(1.0));
    t.select(Obj::Clip(id));
    let before = t.state();
    let frame = t.clip(id).source_time(t.sh.s.f.t);
    t.palette("Push in");
    let name = t.sh.s.preview.clone().unwrap_or_else(|| panic!("{}", t.hl.dump()));
    t.pass(0.26);
    t.pass(1.0 / 1000.0);
    assert!(t.playing().is_some_and(|k| k.starts_with("pan_zoom")), "{name} {:?}", t.playing());
    let v = t.course(id, 3.9);
    assert!(same(ends(&v).0, 0.0) && same(ends(&v).1, 3.0), "{:?}", ends(&v));
    let c = t.shown(id).unwrap();
    assert!(c.video.animated("zoom") && c.source_time(t.sh.s.f.t) == frame, "it moves over the frame of the playhead");
    t.go("key escape");
    t.gone();
    assert_eq!(t.state(), before);
}
/// Interpolation of keys: the stretch to the next key runs, with a dot on the curve of the choice.
#[test]
fn keys_run_between_each_other() {
    let (mut t, id) = over(checker(&[]));
    for (at, v) in [("1", 20.0), ("2.2", 100.0)] {
        t.sh.s.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": format!("clip:{id}"), "param": "opacity", "at": at, "value": v})).unwrap();
    }
    t.frames(3);
    t.select(Obj::Clip(id));
    let key = t.clip(id).video.keys("opacity").unwrap()[0].t;
    t.sh.s.set_sub(Obj::Key(format!("clip:{id}.opacity").as_str().into(), key));
    t.frames(3);
    let before = t.state();
    t.palette("Ease in");
    let name = t.sh.s.preview.clone().unwrap_or_else(|| panic!("{}", t.hl.dump()));
    assert!(name.to_lowercase().contains("ease in"), "{name}");
    t.pass(0.26);
    t.pass(1.0 / 1000.0);
    assert!(t.playing().is_some(), "{name}");
    let v = t.course(id, 2.2);
    // the keys are 0.6 s and 1.8 s from the beginning of the clip
    assert!(same(ends(&v).0, 0.6) && same(ends(&v).1, 1.8), "{:?}", ends(&v));
    assert_eq!(t.shown(id).unwrap().video.keys("opacity").unwrap()[0].interp, Interp::Bezier);
    assert!(t.sh.s.moving.run().is_some());
    t.go("key escape");
    t.gone();
    assert_eq!(t.state(), before);
}
// ------------------------------------------------------------------ (2), (A)
/// A transition whose middle is one colour stands at a quarter, in its row and in the viewer.
#[test]
fn a_dip_is_not_black_at_rest() {
    let mut t = T::new();
    t.sh.s.prefs.reduce_motion = reduced();
    t.find("transitions", "Dip");
    t.hover("transition:dip_to_color");
    t.frames(6);
    let at = t.sh.s.app.engine.playback.peeked().expect("its cut is looked at").secs();
    assert!((at - 3.75).abs() < 0.07, "{at}");
    let x = t.picture();
    assert!(x.chunks(8).any(|p| p[0] != 0 || p[1] != 0), "it is not black");
    let row = t.row("transition:dip_to_color");
    let hang = Instant::now();
    loop {
        t.pass_made(1.0 / 60.0);
        let a = t.pixels(rect(row.x + 10.0, row.y + 8.0, 44.0, 24.0));
        if a.iter().any(|p| p[0] > 20 || p[2] > 20) {
            break;
        }
        assert!(hang.elapsed() < Duration::from_secs(60), "its row is black");
    }
}
/// Caption styles in the Inspector of a subtitle and of its track: the look of the track, seen with the words of the subtitle.
#[test]
fn caption_styles() {
    let (mut sub, mut track) = (0, 0);
    let mut t = T::with(2400.0, |p, q| {
        let mut c = text(p, "one two three", 0.6, 3.0);
        c.words = (0..3).map(|i| CaptionWord { text: ["one", "two", "three"][i].into(), t: Time::from_secs(0.3 + i as f64 * 0.8), dur: Time::from_secs(0.7) }).collect();
        sub = c.id;
        let k = Track { id: p.new_id(), kind: TrackKind::Subtitle, clips: vec![Arc::new(c)], ..Default::default() };
        track = k.id;
        q.subs.push(Arc::new(k));
    });
    for (o, section) in [(Obj::Clip(sub), "title∕text"), (Obj::Track(track), "scroll")] {
        t.select(o);
        let before = t.state();
        t.list(section, "look");
        t.over("Word by word");
        assert!(t.sh.s.preview.as_deref().is_some_and(|n| n.contains("Word by word")));
        t.rests();
        let v = t.course(sub, 3.7);
        assert!(same(ends(&v).0, 0.0) && same(ends(&v).1, 3.0), "{:?}", ends(&v));
        t.until("it begins", |t| same(t.along(sub), 0.0));
        let a = t.picture();
        t.until("it goes on", |t| t.along(sub) > 2.6);
        let b = t.picture();
        assert!(points(&a, &b, 8) > 300, "its words come");
        // one without words is seen standing, wherever the playhead is
        t.over("Boxed");
        for _ in 0..40 {
            t.pass(1.0 / 60.0);
            assert_eq!(t.playing(), None);
        }
        assert!(t.sh.s.preview.as_deref().is_some_and(|n| n.contains("Boxed")) && same(t.along(sub), 1.5), "{}", t.along(sub));
        assert_eq!(t.state(), before);
        t.go("key escape");
        t.gone();
    }
    // chosen: one step, the style of the track, and the list says it
    let steps = t.state().1;
    t.list("scroll", "look");
    t.over("Karaoke");
    t.go("key enter");
    t.frames(4);
    assert_eq!(t.state().1, steps + 1);
    let style = t.sh.s.seq().unwrap().subs[0].style.clone();
    assert_eq!(pn_commands::tools::subtitle_look_of(&style), Some("karaoke"));
    let n = t.hl.tree().nodes.iter().find(|n| n.role == Role::Dropdown && n.path.ends_with("scroll/look")).unwrap().clone();
    assert_eq!(n.value, "Karaoke");
}
// ------------------------------------------------------------------ (5)
/// The viewer's picture in its whole size: it is asked for smaller while a page is being laid out.
fn whole(t: &mut T, of: Option<&[u8]>) -> Vec<u8> {
    let mut last = t.picture();
    for _ in 0..300 {
        t.pass(1.0 / 60.0);
        let x = t.picture();
        if of.map_or(x.len() == last.len() && x.len() > 4_000_000, |o| o.len() == x.len()) {
            return x;
        }
        last = x;
    }
    panic!("{} for {:?}", last.len(), of.map(<[u8]>::len));
}
/// Presets of a node in its menu, and the shared nodes of the menu that adds: each is seen before it is chosen, and stands; looking changes nothing.
#[test]
fn presets_and_shared_nodes_of_a_graph() {
    let (mut t, id) = over(checker(&[]));
    let call = |t: &T, a: serde_json::Value| t.sh.s.app.call(&Ctx::none(), "grade_node", a).unwrap().json;
    call(&t, json!({"op": "add", "clip": format!("clip:{id}"), "kind": "corrector"}));
    t.frames(3);
    let node = t.clip(id).grade.as_ref().unwrap().output;
    t.sh.s.app.call(&Ctx::none(), "param_set", json!({"targets": [format!("node:{id}/{node}")], "values": {"gain": [0.2, 0.2, 0.2, 0.2]}})).unwrap();
    // a node that is shared and stands in no clip that is chosen
    let c = t.sh.s.app.call(&Ctx::none(), "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1s"}, "mode": "append"})).unwrap().json["video"][0].clone();
    let n = call(&t, json!({"op": "add", "clip": c, "kind": "corrector"}))["node"].clone();
    t.sh.s.app.call(&Ctx::none(), "param_set", json!({"targets": [format!("node:{}/{n}", c.as_str().unwrap().trim_start_matches("clip:"))], "values": {"gain": [0.3, 0.3, 0.3, 0.3]}})).unwrap();
    call(&t, json!({"op": "share", "clip": c, "node": n, "name": "Dusk"}));
    t.frames(3);
    t.sh.s.page = Page::Color;
    t.frames(6);
    t.select(Obj::Clip(id));
    t.frames(60);
    let with = whole(&mut t, None);
    let look = |t: &mut T, way: &[&str], name: &str, open: &dyn Fn(&mut T)| {
        t.select(Obj::Clip(id));
        t.frames(6);
        let before = t.state();
        open(t);
        t.frames(2);
        t.menu(way);
        t.pass(0.3);
        t.frames(3);
        assert!(t.sh.s.preview.as_deref().is_some_and(|n| n.contains(name)), "{name}: {:?}", t.sh.s.preview);
        assert_eq!(t.playing(), None, "{name} stands");
        let seen = whole(t, Some(&with));
        assert!(points(&with, &seen, 8) > 1000, "{name} is in the picture");
        // (the menus, one after the other: what is chosen is one level up from there)
        for _ in 0..4 {
            if t.hl.ui.any_popup() {
                t.go("key escape");
                t.frames(2);
            }
        }
        assert!(!t.hl.ui.any_popup(), "{name}: a menu is left");
        t.away();
        t.gone();
        assert_eq!(t.state(), before, "{name}: looking changes nothing");
    };
    let card = move |t: &mut T| {
        let p = t.hl.tree().nodes.iter().find(|n| n.addr == format!("node:{id}/{node}") && n.path.contains("nodes") && n.rect.w > 40.0).unwrap().path.clone();
        t.go(&format!("rclick {p}"));
    };
    look(&mut t, &["Node presets", "Vignette"], "Vignette", &card);
    let add = |t: &mut T| {
        let p = t.hl.tree().nodes.iter().find(|n| n.role == Role::Button && n.path.contains("nodes") && n.path.ends_with("nodes.add")).unwrap().path.clone();
        t.go(&format!("click {p}"));
    };
    look(&mut t, &["Shared nodes", "Dusk"], "Dusk", &add);
}
/// A node that the pointer rests on is left out of the picture, by the viewer alone; leaving it, a press and Esc bring it back.
#[test]
fn a_node_is_left_out() {
    let (mut t, id) = over(checker(&[]));
    t.sh.s.app.call(&Ctx::none(), "grade_node", json!({"op": "add", "clip": format!("clip:{id}"), "kind": "corrector"})).unwrap();
    t.frames(3);
    let node = t.clip(id).grade.as_ref().unwrap().output;
    t.sh.s.app.call(&Ctx::none(), "param_set", json!({"targets": [format!("node:{id}/{node}")], "values": {"gain": [0.2, 0.2, 0.2, 0.2]}})).unwrap();
    t.sh.s.page = Page::Color;
    t.frames(6);
    t.select(Obj::Clip(id));
    t.frames(6);
    let before = t.state();
    t.frames(60);
    let with = whole(&mut t, None);
    let card = |t: &T| t.hl.tree().nodes.iter().find(|n| n.addr == format!("node:{id}/{node}") && n.path.contains("nodes") && n.rect.w > 40.0).unwrap_or_else(|| panic!("{}", t.hl.dump())).visible;
    let r = card(&t);
    let hover = |t: &mut T| {
        t.hl.mouse_move(r.cx(), r.cy());
        t.pass(1.0 / 60.0);
    };
    hover(&mut t);
    t.pass(0.2);
    assert!(t.sh.s.without.is_none() && t.sh.s.preview.is_none(), "less than a quarter of a second");
    t.pass(0.06);
    t.frames(3);
    assert_eq!(t.sh.s.without, Some((id, node)));
    assert!(t.sh.s.preview.as_deref().is_some_and(|n| n.starts_with("Without")), "{:?}", t.sh.s.preview);
    assert_eq!(t.playing(), None, "nothing moves");
    let without = whole(&mut t, Some(&with));
    assert!(points(&with, &without, 8) > 5000);
    // it is the picture with the node off, made by the project
    t.sh.s.app.engine.doc.edit("off", "", |p| { let q = p.active_sequence; let g = p.clip_mut(q, id)?.grade.as_mut().unwrap(); Arc::make_mut(g).nodes.iter_mut().find(|n| n.id == node).unwrap().enabled = false; Ok(()) }).unwrap();
    t.away();
    t.frames(6);
    let off = whole(&mut t, Some(&with));
    assert_eq!(points(&off, &without, 8), 0);
    // one that is off already leaves nothing out
    hover(&mut t);
    t.pass(0.3);
    t.frames(3);
    assert!(t.sh.s.without.is_none() && t.sh.s.preview.is_none());
    assert!(t.sh.s.app.engine.doc.undo());
    t.away();
    t.frames(6);
    assert_eq!(t.state(), before);
    let back = whole(&mut t, Some(&with));
    assert_eq!(points(&back, &with, 8), 0, "and back");
    // a press and Esc
    for esc in [false, true] {
        hover(&mut t);
        t.pass(0.3);
        t.frames(3);
        assert!(t.sh.s.without.is_some());
        if esc {
            t.go("key escape");
        } else {
            t.hl.mouse_down(r.cx(), r.cy());
            t.pass(1.0 / 60.0);
            t.hl.mouse_up(r.cx(), r.cy());
        }
        t.frames(3);
        for _ in 0..30 {
            t.pass(1.0 / 60.0);
            assert!(t.sh.s.without.is_none() && t.sh.s.preview.is_none(), "esc {esc}");
        }
        t.away();
        t.frames(3);
    }
    // playback
    let pb = t.sh.s.app.engine.playback.clone();
    pb.set_loop(true);
    pb.play(1.0);
    hover(&mut t);
    t.pass(0.3);
    for _ in 0..10 {
        t.pass(1.0 / 60.0);
        assert!(t.sh.s.without.is_none());
    }
    pb.pause();
}
// ------------------------------------------------------------------ (6)
/// States of the project: steps of the history, named states, restore points. One picture at once (a restore point when it is read), nothing that
/// moves, not while something is played; leaving and Esc end it.
#[test]
fn states_of_the_project() {
    let dir = std::env::temp_dir().join(format!("pounce-states-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (mut t, id) = over(checker(&[]));
    let path = dir.join("a.pounce");
    let save = |t: &T| t.sh.s.app.call(&Ctx::none(), "project", json!({"op": "save", "path": path.to_string_lossy()})).map(drop);
    save(&t).unwrap();
    t.sh.s.app.call(&Ctx::none(), "snapshot", json!({"op": "add", "name": "Bright"})).unwrap();
    t.sh.s.app.call(&Ctx::none(), "param_set", json!({"targets": [format!("clip:{id}")], "values": {"opacity": 10}})).unwrap();
    t.frames(3);
    save(&t).unwrap();
    t.sh.s.app.call(&Ctx::none(), "param_set", json!({"targets": [format!("clip:{id}")], "values": {"opacity": 60}})).unwrap();
    t.frames(3);
    t.go("command panel.history");
    t.away();
    t.frames(8);
    let before = t.state();
    let opacity = |t: &T| t.shown(id).map(|c| c.video.f(schemas::clip_video(), schemas::cv::OPACITY, Time::ZERO));
    let look = |t: &mut T, n: &pn_ui::prelude::Node| {
        let c = n.visible.center();
        t.hl.mouse_move(c.x - 20.0, c.y);
        t.pass(1.0 / 60.0);
        t.hl.mouse_move(c.x - 21.0, c.y);
        t.pass(1.0 / 60.0);
    };
    let row = |t: &T, end: &str| t.hl.tree().nodes.iter().find(|n| n.role == Role::Row && n.path.ends_with(end)).cloned();
    let steps: Vec<_> = t.hl.tree().nodes.iter().filter(|n| n.role == Role::Row && n.addr.starts_with("step:")).cloned().collect();
    assert!(steps.len() >= 3, "{}", t.hl.dump());
    // the step before the last one: ten per cent
    let past = steps.iter().find(|n| n.addr == format!("step:{}", steps.len() - 2)).unwrap().clone();
    look(&mut t, &past);
    assert_eq!(opacity(&t), Some(10.0), "{:?}", t.sh.s.preview);
    for _ in 0..40 {
        t.pass(1.0 / 60.0);
        assert!(t.playing().is_none() && opacity(&t) == Some(10.0));
    }
    t.go("key escape");
    t.frames(2);
    assert!(t.sh.s.preview.is_none() && opacity(&t).is_none(), "Esc: {:?}", t.sh.s.preview);
    t.away();
    t.frames(2);
    let pb = t.sh.s.app.engine.playback.clone();
    pb.set_loop(true);
    pb.play(1.0);
    t.frames(3);
    look(&mut t, &past);
    assert!(t.sh.s.preview.is_none(), "while it plays");
    // a trim by playing shows what it trims to while it plays: that is no choice that is looked at
    let state = t.sh.s.app.engine.doc.state(steps.len() - 2).unwrap();
    for (hover, seen) in [(true, None), (false, Some("trim"))] {
        let T { sh, hl, .. } = &mut t;
        hl.step(1.0 / 60.0, &mut |ui| {
            sh.ui(ui);
            if hover { sh.s.hover_state(ui, "trim", state.clone()) } else { sh.s.preview_state(ui, "trim", state.clone()) }
        });
        assert_eq!(t.sh.s.preview.as_deref(), seen, "hover {hover}");
    }
    t.frames(2);
    pb.pause();
    t.frames(3);
    // (playing moves the playhead as far as the clock went meanwhile, on a busy Mac further: that is no change by looking)
    let played = t.state().3;
    t.away();
    t.frames(3);
    assert_eq!(t.state(), (before.0.clone(), before.1, before.2.clone(), played));
    // the second tab
    t.go("click edit/history/tabs");
    t.over("Restore points");
    t.go("key enter");
    t.away();
    t.frames(8);
    let named = row(&t, "snapshot,0").or_else(|| t.hl.tree().nodes.iter().find(|n| n.role == Role::Row && n.label == "Bright").cloned()).unwrap_or_else(|| panic!("{}", t.hl.dump()));
    look(&mut t, &named);
    assert_eq!(opacity(&t), Some(100.0), "{:?}", t.sh.s.preview);
    t.away();
    t.frames(3);
    assert!(opacity(&t).is_none());
    let point = t.hl.tree().nodes.iter().find(|n| n.role == Role::Row && n.path.contains("point") && n.label != "Bright").cloned().unwrap_or_else(|| panic!("{}", t.hl.dump()));
    look(&mut t, &point);
    t.pass(0.1);
    assert!(t.sh.s.preview.is_none(), "it is not read before the pointer rests");
    t.pass(0.2);
    let hang = Instant::now();
    while opacity(&t).is_none() {
        t.pass(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(3));
        assert!(hang.elapsed() < Duration::from_secs(60), "{:?}", t.sh.s.preview);
    }
    assert_eq!(opacity(&t), Some(100.0), "the project as it was saved first");
    t.away();
    t.frames(3);
    assert!(opacity(&t).is_none() && t.sh.s.preview.is_none());
    assert_eq!((t.state().0, t.state().1), (before.0, before.1));
    let _ = std::fs::remove_dir_all(&dir);
}
/// Versions of a grade in the menu of a clip: the version, before it is chosen.
#[test]
fn versions_in_a_menu() {
    let (mut t, id) = over(checker(&[]));
    t.sh.s.app.call(&Ctx::none(), "grade_node", json!({"op": "add", "clip": format!("clip:{id}"), "kind": "corrector"})).unwrap();
    for _ in 0..2 {
        t.sh.s.app.call(&Ctx::none(), "grade_version", json!({"op": "add", "clips": [format!("clip:{id}")]})).unwrap();
    }
    t.frames(3);
    t.select(Obj::Clip(id));
    let before = t.state();
    let at = t.hl.tree().nodes.iter().find(|n| n.path.contains("timeline") && n.addr == format!("clip:{id}") && n.visible.w > 4.0).unwrap().clone();
    t.go(&format!("rclick {}", at.path));
    t.frames(2);
    t.menu(&["Version"]);
    t.pass(0.15);
    t.frames(2);
    let items: Vec<String> = t.hl.tree().nodes.iter().filter(|n| n.role == Role::MenuItem && n.path.contains("version.")).map(|n| n.label.clone()).collect();
    let other = t.hl.tree().nodes.iter().find(|n| n.role == Role::MenuItem && n.path.ends_with("version.0")).unwrap_or_else(|| panic!("{items:?}")).label.clone();
    t.menu(&[&other]);
    assert!(t.sh.s.preview.is_some() && t.shown(id).is_some(), "{items:?}");
    let now = t.clip(id).grade.as_ref().map(|g| g.name.clone());
    assert_ne!(t.shown(id).unwrap().grade.as_ref().map(|g| g.name.clone()), now, "another version than the one in use");
    for _ in 0..30 {
        t.pass(1.0 / 60.0);
        assert_eq!(t.playing(), None);
    }
    for _ in 0..3 {
        t.go("key escape");
        t.frames(2);
    }
    t.gone();
    assert_eq!((t.state().0, t.state().1), (before.0, before.1));
}
/// A clip small in a corner is seen before it is chosen, and choosing nothing leaves nothing.
#[test]
fn a_corner_is_seen_before_it_is_chosen() {
    for corner in ["pip.topLeft", "pip.bottomRight"] {
        let (mut t, id) = over(checker(&[]));
        t.select(Obj::Clip(id));
        let before = t.state();
        let at = t.hl.tree().nodes.iter().find(|n| n.path.contains("timeline") && n.addr == format!("clip:{id}") && n.visible.w > 4.0).unwrap().clone();
        t.go(&format!("rclick {}", at.path));
        t.frames(2);
        // (pictures in pictures and collages have a submenu of their own beside Picture)
        t.menu(&["Picture in picture"]);
        t.pass(0.15);
        t.frames(2);
        let name = t.hl.tree().nodes.iter().find(|n| n.role == Role::MenuItem && n.path.ends_with(corner)).unwrap_or_else(|| panic!("{}", t.hl.dump())).label.clone();
        t.menu(&[&name]);
        assert_eq!(t.sh.s.preview.as_deref(), Some(name.as_str()), "{corner}");
        let (shown, now) = (format!("{:?}", t.shown(id).unwrap()), format!("{:?}", t.clip(id)));
        assert_ne!(shown, now, "{corner}: the clip is shown as it would be");
        assert_eq!((t.state().0, t.state().1), (before.0.clone(), before.1), "{corner}: nothing is changed by looking");
        for _ in 0..3 {
            t.go("key escape");
            t.frames(2);
        }
        t.gone();
        assert_eq!((t.state().0, t.state().1), (before.0, before.1), "{corner}");
    }
}
/// Crops in the menu of a clip stand; the effects of a node's menu are seen before they are chosen.
#[test]
fn menus_of_a_clip_and_of_a_graph() {
    let (mut t, id) = over(checker(&[]));
    t.select(Obj::Clip(id));
    let before = t.state();
    let at = t.hl.tree().nodes.iter().find(|n| n.path.contains("timeline") && n.addr == format!("clip:{id}") && n.visible.w > 4.0).unwrap().clone();
    t.go(&format!("rclick {}", at.path));
    t.frames(2);
    t.menu(&["Picture"]);
    t.pass(0.15);
    t.frames(2);
    let name = t.hl.tree().nodes.iter().find(|n| n.role == Role::MenuItem && n.path.ends_with("crop.r239")).unwrap_or_else(|| panic!("{}", t.hl.dump())).label.clone();
    t.menu(&[&name]);
    assert_eq!(t.sh.s.preview.as_deref(), Some(name.as_str()));
    for _ in 0..30 {
        t.pass(1.0 / 60.0);
        assert_eq!(t.playing(), None);
    }
    for _ in 0..3 {
        t.go("key escape");
        t.frames(2);
    }
    t.gone();
    assert_eq!((t.state().0, t.state().1), (before.0.clone(), before.1));
    // the graph
    t.sh.s.page = Page::Color;
    t.frames(6);
    t.select(Obj::Clip(id));
    t.frames(6);
    let before = t.state();
    let add = t.hl.tree().nodes.iter().find(|n| n.role == Role::Button && n.path.contains("nodes") && n.path.ends_with("nodes.add")).unwrap_or_else(|| panic!("{}", t.hl.dump())).path.clone();
    t.go(&format!("click {add}"));
    t.frames(2);
    t.menu(&["Effect", "Stylize", "Glitch"]);
    assert!(t.sh.s.preview.as_deref().is_some_and(|n| n.contains("Glitch")), "{:?}", t.sh.s.preview);
    t.rests();
    assert!(t.playing().is_some());
    let v = t.course(id, 3.9);
    assert!(same(ends(&v).0, 1.6) && same(ends(&v).1, 4.6), "{:?}", ends(&v));
    for _ in 0..3 {
        t.go("key escape");
        t.frames(2);
    }
    t.gone();
    assert_eq!(t.state(), before);
}
