//! The viewer: pixels on the screen are the pixels of the picture, transport and marks from the bar and the keyboard, overlays, handles.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::playback::ViewSettings;
use pn_gpu::{TexDesc, fmt, gpu};
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_ui::render::{FrameOpts, Renderer, png};
use pn_views::session::{Axis, Page};
use pn_views::verbs::time::marks;
use pn_views::viewer::{Reference, Viewer, Wipe};
use pn_views::{Obj, Session};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
/// Pictures for people: `POUNCE_SHOTS=directory`.
fn save(h: &mut Headless, name: &str) {
    if let Ok(d) = std::env::var("POUNCE_SHOTS") {
        h.save_png(format!("{d}/{name}.png")).unwrap();
    }
}
struct Rig {
    s: Session,
    v: Viewer,
    h: Headless,
    /// The picture has the whole window (cinema).
    cinema: bool,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
fn frame(s: &mut Session, v: &mut Viewer, ui: &mut Ui) {
    frame_of(s, v, ui, false)
}
fn frame_of(s: &mut Session, v: &mut Viewer, ui: &mut Ui, cinema: bool) {
    if ui.cmds.get("play.toggle").is_none() {
        ui.cmds.register(pn_views::registry::CMDS);
    }
    s.begin_frame();
    pn_views::verbs::update(s, ui);
    let r = ui.screen();
    if cinema {
        v.picture(ui, s, r);
    } else {
        v.ui(ui, s, r);
    }
    for c in ui.drain::<pn_ui::prelude::Subject>() {
        s.set_sub(Obj::Param(c.0.as_str().into()));
    }
    pn_views::verbs::dispatch(s, ui);
    s.end_frame();
}
impl Rig {
    fn new(p: Project, w: f32, h: f32, scale: f32) -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(pn_ui::i18n::Lang::En));
        let _home = pn_base::Home::new();
        let mut s = Session::new(App::new(Engine::with(Document::new(p))));
        s.page = Page::Edit;
        Rig { s, v: Viewer::default(), h: Headless::new(w, h, scale), cinema: false, _home }
    }
    fn step(&mut self) {
        let Rig { s, v, h, cinema, .. } = self;
        h.step(1.0 / 60.0, &mut |ui| frame_of(s, v, ui, *cinema));
    }
    /// Until the player shows the frame of the playhead at the size the viewer asked for.
    #[track_caller]
    fn ready(&mut self) {
        let t0 = Instant::now();
        loop {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
            let pb = self.s.app.engine.playback.clone();
            let at = pb.sequence().map(|q| q.rate.to_frame(pb.position()));
            let v = pb.view();
            let rev = self.s.f.rev;
            if self.h.ui.frame_no() > 12 && pb.current().is_some_and(|c| Some(c.frame) == at && (c.tex.width(), c.tex.height()) == (v.w, v.h) && c.rev == rev) {
                break;
            }
            let c = pb.current();
            let c = c.as_ref().map(|c| (c.frame, c.tex.width(), c.tex.height(), c.rev, c.seq));
            assert!(t0.elapsed() < Duration::from_secs(60), "the picture never came: {at:?} {}x{} rev {rev}, shown {c:?}", v.w, v.h);
        }
        for _ in 0..3 {
            self.step();
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { s, v, h, cinema, .. } = self;
        h.run(script, &mut |ui| frame_of(s, v, ui, *cinema)).unwrap();
        self.step();
    }
    fn rect(&self, path: &str) -> Rect {
        self.h.tree().find(path).unwrap_or_else(|| panic!("no {path} in\n{}", self.h.dump())).rect
    }
    fn has(&self, path: &str) -> bool {
        self.h.tree().find(path).is_some()
    }
    fn seq(&self) -> Arc<Sequence> {
        self.s.app.engine.doc.snapshot().active().cloned().unwrap()
    }
    /// Frame of the playhead.
    fn at(&self) -> i64 {
        R.to_frame(self.s.app.engine.playback.position())
    }
    fn clip(&self, id: Id) -> ClipRef {
        self.seq().clip(id).cloned().unwrap()
    }
    fn video(&self, id: Id, p: &str) -> [f32; 4] {
        let (c, s) = (self.clip(id), schemas::clip_video());
        c.video.get(s, s.find(p).unwrap(), Time::ZERO)
    }
}
fn solid(p: &mut Project, start: i64, dur: i64, color: [f32; 4]) -> Clip {
    let mut c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), name: format!("clip {start}"), start: R.from_frame(start), dur: R.from_frame(dur), ..Default::default() };
    let s = schemas::generator("solid").unwrap();
    c.gen_params.set(s, "color", color, None).unwrap();
    c
}
/// 100 frames of a grey plane on V1 (clip 1 of 60 frames, clip 2 of 40), 1920 x 1080.
fn project() -> (Project, [Id; 2]) {
    let mut p = Project::default();
    let (a, b) = (solid(&mut p, 0, 60, [0.5, 0.5, 0.5, 1.0]), solid(&mut p, 60, 40, [0.1, 0.3, 0.6, 1.0]));
    let ids = [a.id, b.id];
    let t = Track { id: p.new_id(), target: true, clips: vec![Arc::new(a), Arc::new(b)], ..Default::default() };
    let q = Sequence { name: "EP01".into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() };
    p.add_sequence(q);
    (p, ids)
}
/// A picture file as the only clip of a timeline of its size.
fn still(name: &str, w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 3], space: &str, output: &str, peak: f32) -> Project {
    let px: Vec<u8> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| { let c = f(x, y); [c[0], c[1], c[2], 255] }).collect();
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join(format!("viewer-{name}-{}.png", std::process::id()));
    std::fs::write(&path, png::encode_rgba(w, h, &px)).unwrap();
    let app = App::new(Engine::new());
    let call = |t: &str, a: serde_json::Value| app.call(&Ctx::none(), t, a).unwrap().json;
    let m = call("media_import", json!({"paths": [path]}));
    let id = m["imported"][0]["id"].as_str().unwrap().to_string();
    call("media_set", json!({"op": "set", "ids": [id], "values": {"color_space": space}}));
    call("timeline", json!({"op": "create", "name": "still", "rate": "25", "size": [w, h]}));
    call("place", json!({"source": {"media": id, "video": true, "audio": false}, "mode": "append"}));
    let mut p = (*app.engine.doc.snapshot()).clone();
    p.color.output = output.into();
    p.color.peak_nits = peak;
    p
}
fn at(px: &[u8], w: u32, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * w + x) * 4) as usize;
    [px[i], px[i + 1], px[i + 2]]
}

// ------------------------------------------------------------------ pixels
#[test]
fn a_checkerboard_at_100_percent_is_exact() {
    for scale in [1.0f32, 2.0] {
        let p = still("check", 128, 96, |x, y| if (x + y) % 2 == 0 { [255; 3] } else { [0; 3] }, "srgb", "srgb", 100.0);
        let mut r = Rig::new(p, 640.0, 480.0, scale);
        r.ready();
        // fitted it is larger than itself; actual size shows every pixel once
        r.run("mouse 300 200\nkey alt+z");
        r.ready();
        let b = r.rect("viewer/program");
        assert_eq!((b.w * scale, b.h * scale), (128.0, 96.0), "{b:?}");
        let px = r.h.pixels().unwrap();
        let w = r.h.pixel_size().0;
        let (x0, y0) = ((b.x * scale) as u32, (b.y * scale) as u32);
        for y in 0..96 {
            for x in 0..128 {
                let v = at(&px, w, x0 + x, y0 + y);
                let want = if (x + y) % 2 == 0 { 255i32 } else { 0 };
                assert!(v.iter().all(|c| (*c as i32 - want).abs() <= 1), "scale {scale}, pixel {x},{y}: {v:?}, wanted {want}");
            }
        }
        // surround around it
        assert_eq!(at(&px, w, x0 - 1, y0 + 4), [0x16; 3]);
    }
}
#[test]
fn large_pixels_are_squares() {
    let p = still("squares", 64, 36, |x, y| if (x + y) % 2 == 0 { [255; 3] } else { [0; 3] }, "srgb", "srgb", 100.0);
    let mut r = Rig::new(p, 640.0, 480.0, 1.0);
    r.ready();
    r.run("click viewer/zoom\nwait 0.3");
    r.run("click 400");
    r.ready();
    let b = r.rect("viewer/program");
    let px = r.h.pixels().unwrap();
    let w = r.h.pixel_size().0;
    for y in 0..36u32 {
        for x in 0..64u32 {
            let want = if (x + y) % 2 == 0 { 255i32 } else { 0 };
            for (dx, dy) in [(0, 0), (3, 3)] {
                let v = at(&px, w, b.x as u32 + x * 4 + dx, b.y as u32 + y * 4 + dy);
                assert!(v.iter().all(|c| (*c as i32 - want).abs() <= 1), "{x},{y}: {v:?}");
            }
        }
    }
}
#[test]
fn a_grey_ramp_is_exact() {
    let p = still("ramp", 256, 64, |x, _| [x as u8; 3], "srgb", "srgb", 100.0);
    let mut r = Rig::new(p, 800.0, 480.0, 1.0);
    r.ready();
    r.run("mouse 300 200\nkey alt+z");
    r.ready();
    let b = r.rect("viewer/program");
    let px = r.h.pixels().unwrap();
    let w = r.h.pixel_size().0;
    for x in 0..256 {
        let v = at(&px, w, b.x as u32 + x, b.y as u32 + 32);
        assert!(v.iter().all(|c| (*c as i32 - x as i32).abs() <= 1), "code {x} became {v:?}");
        assert!(v.iter().max().unwrap() - v.iter().min().unwrap() <= 1, "grey {x} has a colour: {v:?}");
    }
}
/// play-hdr-viewer: the values of the layer for patches of about 100, 400 and 1000 nits, of PQ and of HLG at 1000 nits, within 2 % of what they say, where 1 is
/// graphics white (203 nits); on a display without that much light nothing is above what it shows, and the order stays.
#[test]
fn patches_have_their_light_on_the_layer() {
    let pq = |code: f64| {
        let e = (code / 255.0).powf(1.0 / 78.84375);
        10000.0 * ((e - 0.8359375).max(0.0) / (18.8515625 - 18.6875 * e)).powf(1.0 / 0.1593017578125)
    };
    // BT.2100: the inverse of the curve, and the system gamma 1.2 of 1000 nits (grey)
    let hlg = |code: f64| {
        let e = code / 255.0;
        let l = if e <= 0.5 { e * e / 3.0 } else { (((e - 0.55991073) / 0.17883277).exp() + 0.28466892) / 12.0 };
        1000.0 * l.powf(1.2)
    };
    let cases: [(&str, [u8; 3], &dyn Fn(f64) -> f64); 2] = [("pq", [130, 166, 192], &pq), ("hlg", [128, 203, 255], &hlg)];
    for (space, codes, nits) in cases {
        let p = still(&format!("{space}-patches"), 129, 72, |x, _| [codes[(x / 43).min(2) as usize]; 3], space, space, 1000.0);
        let mut r = Rig::new(p, 640.0, 480.0, 1.0);
        r.ready();
        let b = r.rect("viewer/program");
        let mut show = |headroom: f32| -> [f32; 3] {
            let t = gpu().main.texture_desc(&TexDesc { w: 640, h: 480, fmt: fmt::RGBA16F, shared: true, ..Default::default() });
            let mut cmd = gpu().main.cmd("test");
            let o = FrameOpts { clear: r.h.ui.theme.bg_app, wide: true, headroom, time: 0.0 };
            Renderer::new().unwrap().encode(&mut cmd, &t, &mut r.h.ui.draw, &o).unwrap();
            cmd.commit().wait().unwrap();
            let px = t.read();
            let f: &[half::f16] = bytemuck::cast_slice(&px);
            [1.0 / 6.0, 0.5, 5.0 / 6.0].map(|k| {
                let (x, y) = ((b.x + b.w * k) as usize, b.cy() as usize);
                let v = f[(y * 640 + x) * 4].to_f32();
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            })
        };
        let full = show(16.0);
        for (v, code) in full.iter().zip(codes) {
            let want = (nits(code as f64) / 203.0) as f32;
            println!("{space} {code}: {:.1} nits, {v:.4} for {want:.4}", nits(code as f64));
            assert!((v / want - 1.0).abs() < 0.02, "{space} {code}: {v} instead of {want}");
        }
        let sdr = show(1.0);
        assert!(sdr.iter().all(|v| *v <= 1.01) && sdr[0] < sdr[1] && sdr[1] < sdr[2], "{space}: {sdr:?}");
    }
}
#[test]
fn hdr_light_reaches_the_screen_when_it_can_show_it() {
    // code 192 of 255 in PQ = 1010 nits = 4.97 times SDR white
    let p = still("pq", 128, 72, |x, _| if x < 64 { [192; 3] } else { [148; 3] }, "pq", "pq", 1000.0);
    let mut r = Rig::new(p, 640.0, 480.0, 1.0);
    r.ready();
    let b = r.rect("viewer/program");
    let mut show = |headroom: f32| -> [f32; 2] {
        let t = gpu().main.texture_desc(&TexDesc { w: 640, h: 480, fmt: fmt::RGBA16F, shared: true, ..Default::default() });
        let mut cmd = gpu().main.cmd("test");
        let o = FrameOpts { clear: r.h.ui.theme.bg_app, wide: true, headroom, time: 0.0 };
        Renderer::new().unwrap().encode(&mut cmd, &t, &mut r.h.ui.draw, &o).unwrap();
        cmd.commit().wait().unwrap();
        let px = t.read();
        let f: &[half::f16] = bytemuck::cast_slice(&px);
        [0.25, 0.75].map(|k| {
            let (x, y) = ((b.x + b.w * k) as usize, b.cy() as usize);
            let v = f[(y * 640 + x) * 4].to_f32();
            // extended sRGB back to light
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        })
    };
    let nits = |code: f64| {
        let e = (code / 255.0).powf(1.0 / 78.84375);
        10000.0 * ((e - 0.8359375).max(0.0) / (18.8515625 - 18.6875 * e)).powf(1.0 / 0.1593017578125)
    };
    let full = show(16.0);
    for (v, code) in full.iter().zip([192.0, 148.0]) {
        let want = (nits(code) / 203.0) as f32;
        assert!((v / want - 1.0).abs() < 0.02, "code {code}: {v} instead of {want}");
    }
    let sdr = show(1.0);
    assert!(sdr[0] <= 1.01 && sdr[0] > 0.9 && sdr[1] < sdr[0], "rolled off into the display's range: {sdr:?}");
}

// ------------------------------------------------------------------ transport
/// A channel is shown by its verb (menu, palette, an agent's `ui_control command`), one at a time, and goes back by the same; the picture that is
/// rendered, and the project, know nothing of it.
#[test]
fn a_channel_is_chosen_and_no_render_changes() {
    use pn_render::viewer::Channel;
    let (p, _) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    let e = r.s.app.engine.clone();
    let frame = || e.render_frame(&e.active().unwrap(), Time::ZERO, &pn_render::RenderOpts::new(64, 36)).unwrap().px;
    let (before, held) = (frame(), e.doc.snapshot());
    for (id, c) in [("red", Channel::Red), ("green", Channel::Green), ("blue", Channel::Blue), ("luma", Channel::Luma), ("alpha", Channel::Alpha), ("saturation", Channel::Saturation)] {
        r.run(&format!("command channel.{id}"));
        assert_eq!(r.s.viewer.channel, c, "{id}");
        let on: Vec<&str> = pn_views::viewer::header::CHANNEL_IDS.into_iter().filter(|x| r.h.ui.cmds.is_on(x)).collect();
        assert_eq!(on, [format!("channel.{id}")], "one at a time");
        assert!(frame() == before && *e.doc.snapshot() == *held, "{id}: only what is shown changes");
    }
    r.run("command channel.saturation");
    assert_eq!(r.s.viewer.channel, Channel::Color, "the same again goes back");
    r.run("command channel.alpha\ncommand channel.rgb");
    assert_eq!(r.s.viewer.channel, Channel::Color);
}
#[test]
fn keys_and_buttons_move_the_playhead() {
    let (p, _) = project();
    let mut r = Rig::new(p, 1000.0, 600.0, 1.0);
    r.ready();
    r.run("key right\nkey right\nkey right");
    assert_eq!(r.at(), 3);
    r.run("key left");
    assert_eq!(r.at(), 2);
    r.run("click step.forward");
    assert_eq!(r.at(), 3);
    r.run("click go.end");
    assert_eq!(r.at(), 99);
    r.run("key home\nkey shift+right");
    assert!(r.at() >= 1 || r.s.app.engine.playback.position() > Time::ZERO);
    // an edit is where the next clip starts
    r.run("key home\nclick selection.next");
    assert_eq!(r.at(), 60);
    r.run("click selection.prev");
    assert_eq!(r.at(), 0);
    // beyond the ends nothing happens
    r.run("key left");
    assert_eq!(r.at(), 0);
}
#[test]
fn holding_a_step_button_repeats() {
    let (p, _) = project();
    let mut r = Rig::new(p, 1000.0, 600.0, 1.0);
    r.ready();
    r.run("press step.forward");
    assert_eq!(r.at(), 1);
    r.run("wait 0.35");
    assert_eq!(r.at(), 1, "not before 400 ms");
    for _ in 0..62 {
        r.step();
    }
    let n = r.at();
    assert!((8..=16).contains(&n), "12 per second, was {n}");
    r.run("release");
    let n = r.at();
    r.run("wait 0.5");
    assert_eq!(r.at(), n);
}
#[test]
fn timecode_is_typed_absolute_and_relative() {
    let (p, _) = project();
    let mut r = Rig::new(p, 1000.0, 600.0, 1.0);
    r.ready();
    r.run("key =\ntype 112\nkey enter");
    assert_eq!(r.at(), 37, "1:12 at 25 frames per second");
    r.run("key shift+=\ntype 10\nkey enter");
    assert_eq!(r.at(), 47);
    r.run("key minus\ntype 7\nkey enter");
    assert_eq!(r.at(), 40);
    r.run("key =\nkey escape");
    assert_eq!(r.at(), 40);
}
#[test]
fn play_and_stop() {
    let (p, _) = project();
    let mut r = Rig::new(p, 1000.0, 600.0, 1.0);
    r.ready();
    let pb = r.s.app.engine.playback.clone();
    r.run("click play.toggle");
    assert!(pb.is_playing());
    r.run("key k");
    assert!(!pb.is_playing());
    r.run("key l\nkey l");
    assert_eq!((pb.is_playing(), pb.state().speed), (true, 2.0));
    assert!(r.has("speed"), "{}", r.h.dump());
    r.run("key j");
    assert!(pb.state().speed < 0.0);
    r.run("key k");
}
#[test]
fn marks_from_keys_are_one_step_each() {
    let (p, _) = project();
    let mut r = Rig::new(p, 1000.0, 600.0, 1.0);
    r.ready();
    let pb = r.s.app.engine.playback.clone();
    pb.seek(R.from_frame(10), false);
    r.run("key i");
    pb.seek(R.from_frame(20), false);
    r.step();
    r.run("key o");
    let m = |r: &Rig| marks(&r.s, Axis::Timeline);
    assert_eq!(m(&r), (Some(R.from_frame(10)), Some(R.from_frame(21))), "out includes the frame shown");
    r.run("key shift+i");
    assert_eq!(r.at(), 10);
    r.run("key shift+o");
    assert_eq!(r.at(), 20);
    // an in point behind the out point takes it away
    pb.seek(R.from_frame(50), false);
    r.step();
    r.run("key i");
    assert_eq!(m(&r), (Some(R.from_frame(50)), None));
    r.run("key alt+x");
    assert_eq!(m(&r), (None, None));
    let doc = r.s.app.engine.doc.clone();
    assert!(doc.undo());
    r.step();
    assert_eq!(m(&r), (Some(R.from_frame(50)), None));
}
#[test]
fn ears_on_the_scrub_bar_are_dragged_as_one_step() {
    let (mut p, _) = project();
    let id = p.active_sequence;
    let q = p.seq_mut(id).unwrap();
    (q.mark_in, q.mark_out) = (Some(R.from_frame(20)), Some(R.from_frame(80)));
    let mut r = Rig::new(p, 1020.0, 600.0, 1.0);
    r.s.page = Page::Media;
    r.ready();
    // 1000 points for 100 frames
    let rev = r.s.app.engine.doc.revision();
    r.run("drag in 100 0 6");
    let m = marks(&r.s, Axis::Timeline);
    assert_eq!(m.1, Some(R.from_frame(80)));
    let i = R.to_frame(m.0.unwrap());
    assert!((29..=31).contains(&i), "{i}");
    let doc = r.s.app.engine.doc.clone();
    assert!(doc.revision() > rev);
    assert!(doc.undo());
    r.step();
    assert_eq!(marks(&r.s, Axis::Timeline).0, Some(R.from_frame(20)), "one step");
    // Escape puts it back
    let b = r.rect("out");
    r.run(&format!("down {} {}\nmouse {} {}\nmouse {} {}\nkey escape", b.cx(), b.cy(), b.cx() - 60.0, b.cy(), b.cx() - 120.0, b.cy()));
    assert_eq!(marks(&r.s, Axis::Timeline).1, Some(R.from_frame(80)));
    r.run(&format!("up {} {}", b.cx() - 120.0, b.cy()));
    assert_eq!(marks(&r.s, Axis::Timeline).1, Some(R.from_frame(80)));
}

// ------------------------------------------------------------------ what is shown
#[test]
fn overlays_are_toggled_by_key_and_named_in_the_header() {
    let (p, _) = project();
    let mut r = Rig::new(p, 1400.0, 700.0, 1.0);
    r.ready();
    for (k, id) in ["safe", "guides", "falseColor", "peaking", "zebra", "gamut"].iter().enumerate() {
        assert!(!r.has(&format!("viewer/{id}")), "{id}");
        r.run(&format!("key alt+{}", k + 1));
        assert!(r.has(&format!("viewer/{id}")), "{id}: {}", r.h.dump());
    }
    r.run("key alt+8");
    assert!(r.has("viewer/data"));
    assert!(r.has("viewer/legend"));
    // a badge ends its state
    r.run("click viewer/zebra");
    assert!(!r.s.overlays.zebra && !r.has("viewer/zebra"));
    // controls are on by default: the badge says when they are not
    r.run("key alt+7");
    assert!(!r.s.overlays.controls && r.has("viewer/controls"));
    let px = r.h.pixels().unwrap();
    assert!(!px.is_empty());
}
/// scope-exposure-aids, legend: a band for every zone of the table, the darkest at the bottom, in its colour (a grey where the picture's own luma shows), all as high;
/// the other scale has the same bands with other numbers.
#[test]
fn the_legend_is_the_table() {
    let (p, _) = project();
    let mut r = Rig::new(p, 1400.0, 900.0, 1.0);
    r.ready();
    for of in [pn_render::viewer::FalseColor::Display, pn_render::viewer::FalseColor::Stops] {
        (r.s.overlays.false_color, r.s.viewer.false_color) = (true, of);
        r.ready();
        let q = r.s.app.project();
        let (zones, _) = of.zones(pn_color::space(&q.color.output), &pn_render::Rendering { drt: pn_color::Drt::parse(&q.color.drt), peak: q.color.peak_nits, white: q.color.paper_white, contrast: q.color.contrast, ..Default::default() });
        let b = r.rect("viewer/legend");
        let px = r.h.pixels().unwrap();
        let h = b.h / zones.len() as f32;
        assert!(zones.len() > 8 && h > 10.0);
        for (i, z) in zones.iter().enumerate() {
            let want = z.rgb.unwrap_or([((z.lo.max(0.0) + z.hi.clamp(0.0, 1.0)) * 0.5).clamp(0.0, 1.0); 3]).map(|v| (v * 255.0).round() as i32);
            // (near both ends of the band: it is as high as the others)
            for k in [0.15, 0.5, 0.85] {
                let got = at(&px, 1400, b.cx() as u32, (b.b() - (i as f32 + k) * h) as u32).map(i32::from);
                assert!((0..3).all(|c| (got[c] - want[c]).abs() <= 3), "{of:?}, band {i} ({}): {got:?}, not {want:?}", z.en);
            }
        }
    }
}
/// scope-exposure-aids: two zebra ranges, one above a level and one around another, alone or together; the last one goes with the overlay.
#[test]
fn zebra_marks_above_and_a_range_together() {
    let (p, _) = project();
    let mut r = Rig::new(p, 1400.0, 900.0, 1.0);
    r.ready();
    r.run("click viewer/overlays\nwait 0.3");
    let at = |r: &Rig, name: &str| r.h.tree().nodes.iter().find(|n| n.path.contains("popup") && n.label == name).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no {name}\n{}", r.h.dump()));
    assert_eq!((r.s.viewer.zebra_high, r.s.viewer.zebra_mid), (Some(0.95), None));
    let range = at(&r, "Range");
    r.run(&format!("click {range}"));
    assert_eq!((r.s.viewer.zebra_high, r.s.viewer.zebra_mid, r.s.overlays.zebra), (Some(0.95), Some([0.70, 0.05]), true), "both");
    let above = at(&r, "Above");
    r.run(&format!("click {above}"));
    assert_eq!((r.s.viewer.zebra_high, r.s.viewer.zebra_mid, r.s.overlays.zebra), (None, Some([0.70, 0.05]), true), "the range alone");
    let range = at(&r, "Range");
    r.run(&format!("click {range}"));
    assert_eq!((r.s.viewer.zebra_mid, r.s.overlays.zebra), (Some([0.70, 0.05]), false), "the overlay is off, and the range is there when it comes back");
    // both are drawn: what the viewer is given
    (r.s.viewer.zebra_high, r.s.overlays.zebra) = (Some(0.9), true);
    r.run("wait 0.1");
    let two = r.h.tree().nodes.iter().filter(|n| n.path.contains("popup") && (n.path.ends_with("/level") || n.path.ends_with("/above") || n.path.ends_with("/width"))).count();
    assert!(two >= 3, "a level, a width and the other level: {}", r.h.dump());
}
/// scope-gamut: the warning of limits is a command and a badge; what it marks (illegal, crushed, clipped) is chosen one by one, and the last one goes with it. What is
/// marked is seen in the picture: black is blue, white is red, and nothing is where it is not asked for.
#[test]
fn limits_are_marked_each_alone() {
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
    let (a, b) = (solid(&mut p, 0, 60, [0.0, 0.0, 0.0, 1.0]), solid(&mut p, 60, 40, [1.0, 1.0, 1.0, 1.0]));
    let t = Track { id: p.new_id(), target: true, clips: vec![Arc::new(a), Arc::new(b)], ..Default::default() };
    p.add_sequence(Sequence { name: "EP01".into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
    let mut r = Rig::new(p, 1400.0, 900.0, 1.0);
    r.ready();
    let centre = |r: &mut Rig| {
        r.ready();
        let c = r.rect("viewer/program");
        let px = r.h.pixels().unwrap();
        at(&px, 1400, c.cx() as u32, c.cy() as u32)
    };
    let seen = |c: [u8; 3]| if c[2] > 180 && c[0] < 120 { "blue" } else if c[0] > 180 && c[2] < 120 { "red" } else { "as it is" };
    assert!(!r.has("viewer/limits"));
    assert_eq!(seen(centre(&mut r)), "as it is");
    r.run("command viewer.limits");
    assert!(r.s.overlays.limits && r.has("viewer/limits"), "{}", r.h.dump());
    assert_eq!(seen(centre(&mut r)), "blue", "black is crushed");
    let l = |r: &Rig| (r.s.viewer.limits.illegal, r.s.viewer.limits.crushed, r.s.viewer.limits.clipped, r.s.overlays.limits);
    let choose = |r: &mut Rig, name: &str| {
        r.run("click viewer/overlays\nwait 0.3");
        let p = r.h.tree().nodes.iter().find(|n| n.path.contains("popup") && n.label == name).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no {name}\n{}", r.h.dump()));
        r.run(&format!("click {p}\nkey escape\nwait 0.3"));
    };
    assert_eq!(l(&r), (true, true, true, true));
    choose(&mut r, "Illegal");
    assert_eq!((l(&r), seen(centre(&mut r))), ((false, true, true, true), "blue"));
    choose(&mut r, "Crushed");
    assert_eq!((l(&r), seen(centre(&mut r))), ((false, false, true, true), "as it is"));
    r.s.place_playhead(R.from_frame(70), false);
    assert_eq!(seen(centre(&mut r)), "red", "white is clipped");
    choose(&mut r, "Clipped");
    assert_eq!((l(&r), seen(centre(&mut r))), ((false, false, true, false), "as it is"), "the last one goes with the overlay");
    r.run("command viewer.limits");
    assert_eq!((l(&r), seen(centre(&mut r))), ((false, false, true, true), "red"), "it comes back with what it was");
    r.run("click viewer/limits");
    assert!(!r.s.overlays.limits, "a badge ends its state");
}
#[test]
fn compare_shows_both_sides_and_is_held_or_tapped() {
    let (p, _) = project();
    let mut r = Rig::new(p, 1000.0, 600.0, 1.0);
    r.ready();
    r.run("key c");
    assert!(r.s.toggles.compare);
    for _ in 0..60 {
        r.step();
        std::thread::sleep(Duration::from_millis(3));
    }
    assert!(r.has("viewer/wipe") || r.h.dump().contains("wipe"), "{}", r.h.dump());
    let n = r.h.tree().find("viewer/sides").map(|n| n.label.clone());
    assert_eq!(n.as_deref(), Some("A Current / B Ungraded"));
    r.run("key shift+c");
    assert_eq!(r.s.viewer.wipe, Wipe::Horizontal);
    r.run("key c");
    assert!(!r.s.toggles.compare);
    assert_eq!(r.s.viewer.reference, Reference::Ungraded);
}
/// The frame of a timeline as a still in the project, as `still grab` keeps it.
fn with_still(p: Project) -> (Project, Id) {
    let e = Engine::with(Document::new(p));
    let q = e.doc.snapshot().active().cloned().unwrap();
    let img = e.render_frame(&q, Time::ZERO, &pn_render::RenderOpts::new(960, 540)).unwrap();
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("still-{}-{n}.png", std::process::id()));
    pn_media::save_image(&path, &img, pn_media::ImageFormat::Png16, 1.0).unwrap();
    let mut p = (*e.doc.snapshot()).clone();
    let id = p.new_id();
    p.stills.push(Still { id, name: "grabbed".into(), album: String::new(), grade: Default::default(), image_path: path.to_string_lossy().into_owned(), source_clip: 0, time: Time::ZERO, ..Default::default() });
    (p, id)
}
#[test]
fn a_grabbed_still_does_not_differ_from_its_frame() {
    for output in ["rec709", "srgb", "display-p3"] {
        let (mut p, _) = project();
        p.color.output = output.into();
        // a saturated plane shows errors of primaries, a grey one those of the curve
        let id = p.active_sequence;
        let c = p.seq(id).unwrap().video[0].clips[0].id;
        p.clip_mut(id, c).unwrap().gen_params.set(schemas::generator("solid").unwrap(), "color", [0.62, 0.35, 0.18, 1.0], None).unwrap();
        let (p, still) = with_still(p);
        let mut r = Rig::new(p, 800.0, 560.0, 1.0);
        r.ready();
        r.s.viewer.reference = Reference::Still(still);
        r.s.viewer.set_wipe(Wipe::Difference);
        r.s.toggles.compare = true;
        r.s.overlays.controls = false;
        for _ in 0..60 {
            r.step();
            std::thread::sleep(Duration::from_millis(4));
        }
        let b = r.rect("viewer/program");
        let px = r.h.pixels().unwrap();
        let v = at(&px, 800, b.cx() as u32, (b.cy() + 60.0) as u32);
        assert!(v.iter().all(|c| *c <= 3), "{output}: {v:?}");
        // and the wipe shows it: both sides have the same colour
        r.s.viewer.set_wipe(Wipe::Vertical);
        r.step();
        r.step();
        let px = r.h.pixels().unwrap();
        let (l, g) = (at(&px, 800, b.x as u32 + 60, b.cy() as u32 + 60), at(&px, 800, b.r() as u32 - 60, b.cy() as u32 + 60));
        assert!(l[0] > 60 && l.iter().zip(&g).all(|(a, b)| a.abs_diff(*b) <= 2), "{output}: {l:?} {g:?}");
    }
}
#[test]
fn a_held_clip_that_is_not_shown_has_its_thumbnail_and_the_way_to_it() {
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 600.0, 1.0);
    r.ready();
    r.s.sel.replace(Obj::Clip(ids[1]));
    r.s.held = true;
    r.step();
    r.step();
    assert!(r.has("viewer/away") && r.has("viewer/offscreen"), "{}", r.h.dump());
    r.run("click goToTarget");
    assert_eq!(r.at(), 60);
    r.step();
    assert!(!r.has("viewer/away"));
}
#[test]
fn the_fitted_picture_leaves_eight_points() {
    let (p, _) = project();
    for (w, h) in [(1061.0, 565.0), (480.0, 400.0), (900.0, 900.0)] {
        let mut r = Rig::new(p.clone(), w, h, 2.0);
        r.ready();
        let b = r.rect("viewer/program");
        let body = rect(0.0, 28.0, w, h - 28.0 - 36.0);
        assert!(b.x >= 8.0 && b.y >= body.y + 8.0 && b.r() <= w - 8.0 + 0.01 && b.b() <= body.b() - 8.0 + 0.01, "{b:?}");
        assert!((b.w / b.h - 16.0 / 9.0).abs() < 0.01);
    }
}

// ------------------------------------------------------------------ on-screen controls
#[test]
fn a_clip_is_moved_scaled_and_turned_in_the_picture() {
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    r.s.toggles.snap = false;
    r.s.click(Obj::Clip(ids[0]), None);
    r.step();
    r.step();
    let pic = r.rect("viewer/program");
    let k = 1920.0 / pic.w;
    r.run("drag transform/body 60 30 5");
    let v = r.video(ids[0], "position");
    assert!((v[0] - 60.0 * k).abs() < 2.0 * k && (v[1] - 30.0 * k).abs() < 2.0 * k, "{v:?}");
    let doc = r.s.app.engine.doc.clone();
    assert!(doc.undo());
    r.step();
    assert_eq!(r.video(ids[0], "position")[..2], [0.0, 0.0], "one step");
    r.run("drag transform/bottomRight -100 -56 5");
    let z = r.video(ids[0], "zoom");
    assert!(z[0] < 0.95 && (z[0] - z[1]).abs() < 1e-3, "{z:?}");
    assert!(doc.undo());
    r.step();
    r.run("drag transform/right -100 0 5");
    let z = r.video(ids[0], "zoom");
    assert!(z[0] < 0.95 && z[1] == 1.0, "{z:?}");
    assert!(doc.undo());
    r.step();
    // an animated parameter gets a keyframe at the playhead
    r.s.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": format!("clip:{}", ids[0]), "param": "position", "at": "0"})).unwrap();
    r.s.app.engine.playback.seek(R.from_frame(20), false);
    r.ready();
    r.run("drag transform/body 40 0 5");
    assert_eq!(r.clip(ids[0]).video.keys("position").map(|k| k.len()), Some(2));
}
/// With an output sizing what lies in the picture is held where it is seen: handles, clicks, picks; subtitles are not moved.
#[test]
fn handles_lie_on_the_sized_picture() {
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    r.s.toggles.snap = false;
    r.s.click(Obj::Clip(ids[0]), None);
    r.step();
    r.step();
    let pic = r.rect("viewer/program");
    let corner = r.rect("transform/bottomRight").center();
    assert!((corner - vec2(pic.r(), pic.b())).len() < 3.0, "{corner:?} {pic:?}");
    r.s.app.call(&Ctx::none(), "param_set", json!({"target": "timeline", "values": {"zoom": 0.5, "position": [192, 0]}})).unwrap();
    r.ready();
    r.step();
    r.step();
    // half as large, a tenth of the frame to the right
    let at = r.rect("transform/bottomRight").center();
    let want = vec2(pic.cx() + pic.w * 0.35, pic.cy() + pic.h * 0.25);
    assert!((at - want).len() < 3.0, "{at:?} {want:?}");
    // a pull on the screen is twice as long in the picture
    let k = 1920.0 / pic.w;
    r.run("drag transform/body 30 0 5");
    let v = r.video(ids[0], "position");
    assert!((v[0] - 60.0 * k).abs() < 3.0 * k, "{v:?}");
    let doc = r.s.app.engine.doc.clone();
    assert!(doc.undo());
    // a click beside the small picture finds nothing, one on it the clip
    r.s.sel.clear();
    r.step();
    let click = |r: &mut Rig, x: f32, y: f32| r.run(&format!("down {x} {y}\nup {x} {y}"));
    click(&mut r, pic.x + 20.0, pic.cy());
    assert!(r.s.sel.is_empty(), "{:?}", r.s.sel.to_vec());
    click(&mut r, pic.cx() + pic.w * 0.1, pic.cy());
    assert_eq!(r.s.sel.to_vec(), [Obj::Clip(ids[0])]);
}
/// A still that is compared with lies where its reference sizing says.
#[test]
fn a_reference_is_sized() {
    let (p, _) = project();
    let (mut p, still) = with_still(p);
    let x = p.stills.iter_mut().find(|x| x.id == still).unwrap();
    x.sizing.set(schemas::reference_sizing(), "zoom", [0.5, 0.5, 0.0, 0.0], None).unwrap();
    let mut r = Rig::new(p, 800.0, 560.0, 1.0);
    r.ready();
    r.s.viewer.reference = Reference::Still(still);
    r.s.viewer.set_wipe(Wipe::Difference);
    r.s.toggles.compare = true;
    r.s.overlays.controls = false;
    for _ in 0..60 {
        r.step();
        std::thread::sleep(Duration::from_millis(4));
    }
    let b = r.rect("viewer/program");
    let px = r.h.pixels().unwrap();
    let inside = at(&px, 800, b.cx() as u32, (b.cy() + b.h * 0.1) as u32);
    let outside = at(&px, 800, (b.x + b.w * 0.1) as u32, b.cy() as u32);
    assert!(inside.iter().all(|c| *c <= 3) && outside.iter().any(|c| *c > 40), "{inside:?} {outside:?}");
}
/// The anchor is the point that lies at `position`; dragging its handle changes both, so that the picture stays where it is.
#[test]
fn dragging_the_anchor_leaves_the_picture_alone() {
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    r.s.toggles.snap = false;
    r.s.app.call(&Ctx::none(), "param_set", json!({"target": format!("clip:{}", ids[0]), "values": {"position": [90, -40], "zoom": [0.5, 0.4], "rotation": 25}})).unwrap();
    r.s.click(Obj::Clip(ids[0]), None);
    r.step();
    r.step();
    // where points of the frame come from in the clip
    let seen = |r: &Rig| -> Vec<[f64; 2]> {
        let q = r.s.app.project().active().cloned().unwrap();
        let g = pn_render::geometry(&r.clip(ids[0]), Time::ZERO, 1920.0, 1080.0, &q, 1920, 1080);
        [(400.0, 300.0), (960.0, 540.0), (1300.0, 700.0)].iter().map(|(x, y)| { let w = g.inv.apply([*x, *y, 1.0]); [w[0] / w[2] * 1920.0, w[1] / w[2] * 1080.0] }).collect()
    };
    let (before, pos) = (seen(&r), r.video(ids[0], "position"));
    r.run("drag transform/anchor 45 -30 6");
    let a = r.video(ids[0], "anchor");
    assert!(a[0].abs() > 20.0 && a[1].abs() > 20.0, "the anchor moved: {a:?}");
    assert_ne!(r.video(ids[0], "position"), pos);
    for (x, y) in before.iter().zip(seen(&r)) {
        assert!((x[0] - y[0]).abs() < 0.2 && (x[1] - y[1]).abs() < 0.2, "{x:?} {y:?}");
    }
    let doc = r.s.app.engine.doc.clone();
    assert!(doc.undo());
    r.step();
    assert_eq!((r.video(ids[0], "anchor")[..2].to_vec(), r.video(ids[0], "position")), (vec![0.0, 0.0], pos), "one step");
    // turning about the new anchor keeps it where it is
    r.run("drag transform/anchor 45 -30 6");
    let at = r.video(ids[0], "position");
    r.s.app.call(&Ctx::none(), "param_set", json!({"target": format!("clip:{}", ids[0]), "values": {"rotation": 70}})).unwrap();
    r.step();
    assert_eq!(r.video(ids[0], "position"), at);
}
/// The rectangles of a move: the picture lies as it does before it is moved, each part is dragged as one step, the other stays, and playing or
/// another page rule (G-65) takes them away.
#[test]
fn the_parts_of_a_move_are_dragged_in_the_picture() {
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    r.s.toggles.snap = false;
    r.s.click(Obj::Clip(ids[0]), None);
    r.s.toggles.pan = true;
    r.step();
    r.step();
    assert!(!r.has("transform/topLeft") && r.has("pan.start/body") && r.has("pan.end/topLeft"), "{}", r.h.dump());
    let (addr, doc) = (format!("clip:{}", ids[0]), r.s.app.engine.doc.clone());
    let parts = |r: &Rig| pn_commands::pan_parts(&r.seq(), &r.clip(ids[0]));
    let k = 1920.0 / r.rect("viewer/program").w as f64;
    r.run("drag pan.end/topLeft 90 50 5");
    let [a, b] = parts(&r);
    assert!((a[0]).abs() < 0.1 && (a[2] - 1920.0).abs() < 0.1, "the start stays: {a:?}");
    assert!(b[2] < 1800.0 && (b[2] / b[3] - 16.0 / 9.0).abs() < 1e-3 && (b[0] + b[2] / 2.0 - 960.0).abs() < 2.0, "{b:?}");
    let keys = r.clip(ids[0]).video.keys("zoom").map(|k| k.len());
    assert_eq!(keys, Some(2));
    // the move is a step of its own
    r.run("drag pan.end/body 40 0 5");
    let [_, c] = parts(&r);
    assert!((c[0] - b[0] - 40.0 * k).abs() < 2.0 * k && (c[2] - b[2]).abs() < 0.5, "{b:?} {c:?}");
    assert!(doc.undo());
    r.step();
    assert!((parts(&r)[1][0] - b[0]).abs() < 0.1, "one step");
    // the picture is the whole one while the parts are chosen, at any time of the clip
    assert_eq!(r.s.app.engine.playback.view().whole, Some(ids[0]));
    // its ease stays what it was
    r.s.app.call(&Ctx::none(), "pan_zoom", json!({"op": "set", "clips": [addr], "preset": "zoom_in", "ease": "linear"})).unwrap();
    r.step();
    r.run("drag pan.end/body -20 0 5");
    assert!(r.clip(ids[0]).video.keys("zoom").is_some_and(|k| k[0].interp == Interp::Linear));
    // the ready-made ones and how they go, by their verbs: each one step, and an ease leaves the parts
    for (verb, start, end) in [("pan.pushLeft", [0.0, 0.0, 1920.0], [0.0, 70.43, 1669.57]), ("pan.pushRight", [0.0, 0.0, 1920.0], [250.43, 70.43, 1669.57])] {
        r.run(&format!("command {verb}"));
        for (got, want) in parts(&r).iter().zip([start, end]) {
            assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.1), "{verb} {got:?} {want:?}");
        }
    }
    let there = parts(&r);
    for (verb, ease) in [("pan.easeIn", Some([0.42, 0.0, 1.0, 1.0])), ("pan.easeOut", Some([0.0, 0.0, 0.58, 1.0])), ("pan.easeBoth", Some([0.42, 0.0, 0.58, 1.0])), ("pan.linear", None)] {
        let at = doc.position().0;
        r.run(&format!("command {verb}"));
        let c = r.clip(ids[0]);
        for id in ["zoom", "position"] {
            let k = c.video.keys(id).unwrap()[0];
            assert_eq!((k.interp, (k.interp == Interp::Bezier).then_some(k.ease)), (if ease.is_some() { Interp::Bezier } else { Interp::Linear }, ease), "{verb} {id}");
        }
        assert!(parts(&r).iter().flatten().zip(there.iter().flatten()).all(|(a, b)| (a - b).abs() < 0.1), "{verb}");
        assert_eq!(doc.position().0, at + 1, "{verb}");
    }
    // not for somebody who watches, not without a subject
    r.s.sel.clear();
    r.step();
    r.step();
    assert!(!r.has("pan.end/topLeft"));
    assert_eq!(r.s.app.engine.playback.view().whole, None);
}
#[test]
fn escape_takes_a_drag_back() {
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    r.s.click(Obj::Clip(ids[0]), None);
    r.step();
    r.step();
    let b = r.rect("viewer/program");
    let rev = r.s.app.engine.doc.history().len();
    r.run(&format!("down {} {}\nmouse {} {}\nmouse {} {}\nkey escape", b.cx() + 50.0, b.cy() + 60.0, b.cx() + 90.0, b.cy() + 60.0, b.cx() + 120.0, b.cy() + 60.0));
    assert_eq!(r.video(ids[0], "position")[..2], [0.0, 0.0]);
    r.run(&format!("up {} {}", b.cx() + 120.0, b.cy() + 60.0));
    assert_eq!(r.video(ids[0], "position")[..2], [0.0, 0.0]);
    assert_eq!(r.s.app.engine.doc.history().len(), rev);
}
#[test]
fn window_handles_change_the_window() {
    let (p, ids) = project();
    let app = App::new(Engine::with(Document::new(p)));
    app.call(&Ctx::none(), "grade_node", json!({"op": "window_add", "clip": format!("clip:{}", ids[0]), "shape": "circle"})).unwrap();
    let p = (*app.engine.doc.snapshot()).clone();
    let g = p.active().unwrap().clip(ids[0]).unwrap().grade.clone().unwrap();
    let (n, w) = g.nodes.iter().find_map(|n| n.windows.first().map(|w| (n.id, w.id))).unwrap();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    r.s.toggles.snap = false;
    r.s.click(Obj::Clip(ids[0]), None);
    r.s.set_sub(Obj::Window(ids[0], n, w));
    r.step();
    r.step();
    let get = |r: &Rig, id: &str| {
        let (c, s) = (r.clip(ids[0]), schemas::window());
        let w = c.grade.as_ref().unwrap().node(n).unwrap().windows[0].clone();
        w.params.get(s, s.find(id).unwrap(), Time::ZERO)
    };
    let pic = r.rect("viewer/program");
    let (c0, s0) = (get(&r, "center"), get(&r, "size"));
    let key = format!("window.{w}");
    r.run(&format!("drag {key}/anchor 80 0 5"));
    let c = get(&r, "center");
    assert!((c[0] - c0[0] - 80.0 / pic.w).abs() < 0.01 && (c[1] - c0[1]).abs() < 0.01, "{c0:?} {c:?}");
    r.run(&format!("drag {key}/right 40 0 5"));
    let z = get(&r, "size");
    assert!((z[0] - s0[0] - 40.0 / pic.w).abs() < 0.01 && (z[1] - s0[1]).abs() < 1e-4, "{s0:?} {z:?}");
    r.run(&format!("drag {key}/rotate 60 40 5"));
    assert!(get(&r, "rotation")[0].abs() > 5.0);
    r.run(&format!("drag {key}/softOut 20 20 5"));
    assert!(get(&r, "softness")[1] > 0.1);
}
#[test]
fn the_key_of_a_node_is_shown_in_three_styles() {
    use pn_views::viewer::state::KeyStyle;
    let (mut p, ids) = project();
    let id = p.active_sequence;
    p.clip_mut(id, ids[0]).unwrap().gen_params.set(schemas::generator("solid").unwrap(), "color", [0.8, 0.4, 0.1, 1.0], None).unwrap();
    let app = App::new(Engine::with(Document::new(p)));
    app.call(&Ctx::none(), "grade_node", json!({"op": "window_add", "clip": format!("clip:{}", ids[0]), "shape": "circle"})).unwrap();
    let p = (*app.engine.doc.snapshot()).clone();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    r.s.overlays.controls = false;
    let b = r.rect("viewer/program");
    // pictures beside the one that plays arrive when they are ready
    let see = |r: &mut Rig, what: &str, ok: &dyn Fn(&[[u8; 3]; 3]) -> bool| {
        let t0 = Instant::now();
        loop {
            for _ in 0..4 {
                r.step();
                std::thread::sleep(Duration::from_millis(5));
            }
            let px = r.h.pixels().unwrap();
            // the middle of the window, and outside of it left and right
            let v = [b.cx(), b.x + 12.0, b.r() - 12.0].map(|x| at(&px, 1000, x as u32, b.cy() as u32 + 8));
            if ok(&v) {
                return v;
            }
            assert!(t0.elapsed() < Duration::from_secs(60), "{what}: {v:?}");
        }
    };
    let near = |a: [u8; 3], b: [u8; 3], d: u8| a.iter().zip(&b).all(|(a, b)| a.abs_diff(*b) <= d);
    let grey = |g: [u8; 3]| g.iter().max().unwrap() - g.iter().min().unwrap() <= 2;
    let plain = see(&mut r, "picture", &|v| v[0] == v[1] && v[0][0] > v[0][2] + 60);
    r.s.toggles.key = true;
    r.s.viewer.key = KeyStyle::Highlight;
    see(&mut r, "inside the picture, outside dark grey", &|v| near(v[0], plain[0], 2) && grey(v[1]) && v[1][0] > 10 && v[1][0] < plain[0][0] / 3);
    save(&mut r.h, "key");
    r.s.viewer.key = KeyStyle::BlackWhite;
    see(&mut r, "white inside, black outside", &|v| near(v[0], [255; 3], 2) && near(v[1], [0; 3], 2));
    r.s.viewer.key = KeyStyle::Split;
    see(&mut r, "key left, picture right", &|v| near(v[1], [0; 3], 2) && near(v[2], plain[2], 2));
    assert!(r.has("viewer/key"));
}
#[test]
fn a_click_in_the_picture_selects_the_clip_there() {
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    assert!(r.s.sel.is_empty());
    r.run("click viewer/program");
    assert_eq!(r.s.sel.to_vec(), [Obj::Clip(ids[0])]);
    // on the surround nothing is there
    r.run("mouse 300 34\ndown 300 34\nup 300 34");
    assert!(r.s.sel.is_empty());
}

// ------------------------------------------------------------------ cost
#[test]
fn an_idle_viewer_asks_for_no_frames() {
    let (p, _) = project();
    let mut r = Rig::new(p, 1200.0, 700.0, 2.0);
    r.ready();
    let mut asked = 0;
    for _ in 0..30 {
        r.step();
        asked += r.h.ui.out.repaint as u32;
    }
    let mut without = 0;
    for _ in 0..30 {
        let Rig { s, h, .. } = &mut r;
        h.step(1.0 / 60.0, &mut |ui| {
            s.begin_frame();
            pn_views::verbs::update(s, ui);
            pn_views::verbs::dispatch(s, ui);
            s.end_frame();
        });
        without += r.h.ui.out.repaint as u32;
    }
    assert!(asked <= 2, "{asked} of 30 idle frames asked for another; without the viewer {without}");
}
#[test]
fn the_header_and_bar_are_consistent() {
    let (p, ids) = project();
    for (w, ht) in [(1400.0, 800.0), (700.0, 500.0), (400.0, 300.0), (260.0, 220.0)] {
        let mut r = Rig::new(p.clone(), w, ht, 1.0);
        r.ready();
        r.s.click(Obj::Clip(ids[0]), None);
        for o in [&mut r.s.overlays.safe, &mut r.s.overlays.guides, &mut r.s.overlays.false_color, &mut r.s.overlays.zebra, &mut r.s.overlays.data] {
            *o = true;
        }
        for _ in 0..4 {
            r.step();
        }
        let Rig { s, v, h, .. } = &mut r;
        // names of commands are the registry's matter
        let v: Vec<_> = h.consistency_audit(&mut |ui| frame(s, v, ui)).into_iter().filter(|v| v.rule != "G-70" || v.path.starts_with("viewer")).collect();
        assert!(v.is_empty(), "{w}x{ht}: {v:#?}");
    }
}

// ------------------------------------------------------------------ drops and trims
#[test]
fn things_dropped_on_the_picture_become_clips_or_go_to_the_target() {
    use pn_ui::prelude::Sense;
    use pn_views::ObjDrag;
    for (payload, to, start) in [("generator:smpte_bars", "place.append", 100i64), ("generator:smpte_bars", "viewer/program", 10), ("fx:gaussian_blur", "viewer/program", 0)] {
        let (p, ids) = project();
        let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
        r.ready();
        r.s.app.engine.playback.seek(R.from_frame(10), false);
        r.ready();
        let q = r.s.app.draft_call(&Ctx::none(), "place", json!({"sources": [{"kind": "generator", "generator": "smpte_bars"}], "mode": "append", "at": "playhead"}));
        let Rig { s, v, h, .. } = &mut r;
        let mut f = |ui: &mut Ui| {
            frame(s, v, ui);
            let id = ui.make_id("dragged");
            let o = ui.interact(rect(4.0, 2.0, 60.0, 22.0), id, Sense::CLICK | Sense::DRAG);
            ui.drag_source(&o, || ObjDrag(vec![Obj::Preset(payload.into())]), |_, _| {});
        };
        h.step(0.02, &mut f);
        h.step(0.02, &mut f);
        h.run("down 20 12\nmouse 60 30\nmouse 400 300\nwait 0.1", &mut f).unwrap();
        let n = h.tree().find(to).unwrap_or_else(|| panic!("{}", h.dump())).rect;
        let at = if to == "viewer/program" { (n.x + 60.0, n.cy()) } else { (n.cx(), n.cy()) };
        h.run(&format!("mouse {} {}\nwait 0.1\nwait 0.1", at.0, at.1), &mut f).unwrap();
        assert!(h.tree().find("viewer/preview").is_some(), "hovering previews and names it: {:?} {}", q.err(), h.dump());
        save(h, &format!("drop-{}", to.replace('/', ".")));
        h.run(&format!("up {} {}\nwait 0.1", at.0, at.1), &mut f).unwrap();
        if payload.starts_with("fx:") {
            assert_eq!(r.clip(ids[0]).fx.len(), 1);
        } else {
            let q = r.seq();
            let c = q.video.iter().flat_map(|t| t.clips.iter()).find(|c| c.generator == "smpte_bars").expect("placed");
            assert_eq!(R.to_frame(c.start), start, "{to}");
        }
        let doc = r.s.app.engine.doc.clone();
        assert!(doc.undo());
        assert_eq!((r.seq().video[0].clips.len(), r.clip(ids[0]).fx.len()), (2, 0), "one step");
    }
}
#[test]
fn the_trim_display_shows_every_picture_with_its_caption() {
    use pn_views::session::{TrimPicture, TrimView};
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    let pic = |c: Id, f: i64| TrimPicture { clip: c, src: R.from_frame(f), caption: format!("00:00:02:{f:02}") };
    r.s.trim = Some(TrimView { pictures: vec![pic(ids[0], 59), pic(ids[1], 0)], delta: -3, edit: None });
    for _ in 0..40 {
        r.step();
        std::thread::sleep(Duration::from_millis(4));
    }
    assert!(r.has("viewer/trim"), "badge: {}", r.h.dump());
    let a = r.h.tree().find("viewer/trim/0").or(r.h.tree().find("viewer/(trim, 0)")).map(|n| n.value.clone());
    assert!(a.is_some() || r.h.dump().contains("00:00:02:59"), "{}", r.h.dump());
    // both pictures are drawn: their own colours at their places
    let px = r.h.pixels().unwrap();
    let w = r.h.pixel_size().0;
    let (l, g) = (at(&px, w, 250, 320), at(&px, w, 750, 320));
    assert!(l[0].abs_diff(l[2]) <= 2 && g[2] > g[0] + 30, "{l:?} {g:?}");
    save(&mut r.h, "trim");
    r.s.trim = None;
    r.step();
    r.step();
    assert!(!r.has("viewer/trim"));
}
/// `cargo test --release -p pn-views --test viewer -- --ignored --nocapture cost`, with POUNCE_CLIP = a 4K 60 fps file.
#[test]
#[ignore]
fn cost_of_4k60_playback() {
    let Ok(file) = std::env::var("POUNCE_CLIP") else { return };
    let app = App::new(Engine::new());
    let call = |t: &str, a: serde_json::Value| app.call(&Ctx::none(), t, a).unwrap().json;
    let m = call("media_import", json!({"paths": [file]}));
    let id = m["imported"][0]["id"].as_str().unwrap().to_string();
    call("timeline", json!({"op": "from_media", "media": [id], "name": "4K"}));
    let p = (*app.engine.doc.snapshot()).clone();
    for (w, h, scale, playing) in [(1061.0, 565.0, 2.0, true), (1061.0, 565.0, 2.0, false), (2000.0, 1240.0, 2.0, true)] {
        let mut r = Rig::new(p.clone(), w, h, scale);
        r.ready();
        let pb = r.s.app.engine.playback.clone();
        if playing {
            pb.set_loop(true);
            pb.play(1.0);
        }
        let d0 = pb.stats().dropped;
        let (mut cpu, mut enc, mut gpu_ms, mut n) = (vec![], vec![], vec![], 0);
        let t0 = Instant::now();
        let mut shown = std::collections::HashSet::new();
        while t0.elapsed() < Duration::from_secs(6) {
            let t = Instant::now();
            r.step();
            if t0.elapsed() > Duration::from_secs(1) {
                cpu.push(r.h.cpu_ms);
                let (e, g) = r.h.render_timed(fmt::BGR10A2).unwrap();
                enc.push(e);
                gpu_ms.push(g);
                shown.extend(pb.current().map(|c| c.serial));
                n += 1;
            }
            std::thread::sleep(Duration::from_micros(8333).saturating_sub(t.elapsed()));
        }
        let med = |v: &mut Vec<f64>| {
            v.sort_by(f64::total_cmp);
            (v[v.len() / 2], v[v.len() * 99 / 100])
        };
        println!(
            "{w}x{h}@{scale} playing {playing}: {n} refreshes, {} pictures in 5 s, dropped {}, ui cpu {:.2?} ms, encode {:.2?} ms, gpu {:.2?} ms (median, 99 %), view {}x{}",
            shown.len(),
            pb.stats().dropped - d0,
            med(&mut cpu),
            med(&mut enc),
            med(&mut gpu_ms),
            pb.view().w,
            pb.view().h
        );
        pb.pause();
    }
}

#[test]
fn beside_shows_the_angles_of_a_multicam_clip() {
    let mut p = Project::default();
    let mut tracks = vec![];
    for (i, c) in [[0.8, 0.1, 0.1, 1.0], [0.1, 0.8, 0.1, 1.0], [0.1, 0.1, 0.8, 1.0]].into_iter().enumerate() {
        let k = solid(&mut p, 0, 100, c);
        tracks.push(Arc::new(Track { id: p.new_id(), name: format!("Cam {}", ["A", "B", "C"][i]), clips: vec![Arc::new(k)], ..Default::default() }));
    }
    let inner = p.add_sequence(Sequence { name: "cams".into(), rate: R, width: 640, height: 360, multicam: true, video: tracks, ..Default::default() });
    let c = Clip { id: p.new_id(), kind: ClipKind::Multicam, sequence: inner, name: "multi".into(), dur: R.from_frame(100), ..Default::default() };
    let id = c.id;
    let t = Track { id: p.new_id(), target: true, clips: vec![Arc::new(c)], ..Default::default() };
    let q = p.add_sequence(Sequence { name: "EP01".into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
    p.active_sequence = q;
    let mut r = Rig::new(p, 1200.0, 660.0, 1.0);
    r.s.toggles.beside = true;
    r.ready();
    r.s.app.engine.playback.seek(R.from_frame(40), false);
    r.ready();
    for _ in 0..60 {
        r.step();
        std::thread::sleep(Duration::from_millis(4));
    }
    let path = |i: usize| format!("viewer/angle/{i}");
    let cell = |r: &Rig, i: usize| r.h.tree().nodes.iter().find(|n| n.path.contains("angle") && n.path.ends_with(&i.to_string())).map(|n| (n.path.clone(), n.rect)).unwrap_or_else(|| panic!("{} {}", path(i), r.h.dump()));
    let px = r.h.pixels().unwrap();
    for i in 0..3 {
        let (_, b) = cell(&r, i);
        let v = at(&px, 1200, b.cx() as u32, b.cy() as u32);
        assert!((0..3).all(|k| k == i || v[i] > v[k] + 60), "angle {i}: {v:?}");
    }
    save(&mut r.h, "angles");
    // a double click cuts to the angle at the playhead
    let (p1, _) = cell(&r, 1);
    r.run(&format!("dblclick {p1}"));
    let q = r.seq();
    assert_eq!(q.video[0].clips.len(), 2);
    assert_eq!((q.video[0].clips[0].angle, q.video[0].clips[1].angle, R.to_frame(q.video[0].clips[1].start)), (0, 1, 40));
    assert_eq!(q.video[0].clips[0].id, id);
}
/// `project()` with a title on V2 above frames 0 to 60.
fn titled(text: &str) -> (Project, [Id; 2], Id) {
    let (mut p, ids) = project();
    let mut c = Clip { id: p.new_id(), kind: ClipKind::Title, name: "Title".into(), start: Time::ZERO, dur: R.from_frame(60), ..Default::default() };
    c.gen_params.set_text("text", text);
    let id = c.id;
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    let q = p.active_sequence;
    Arc::make_mut(p.sequences.get_mut(&q).unwrap()).video.push(Arc::new(t));
    (p, ids, id)
}
fn text_of(r: &Rig, id: Id) -> String {
    r.clip(id).gen_params.text("text").to_string()
}
/// A key as the window sends it: the key and its character.
fn keyed(r: &mut Rig, s: &str) {
    for c in s.chars() {
        let k = if c == ' ' { "space".to_string() } else { c.to_string() };
        let Rig { s, v, h, .. } = r;
        h.key(&k);
        h.text(&c.to_string());
        h.step(1.0 / 60.0, &mut |ui| frame(s, v, ui));
    }
    r.step();
}
#[test]
fn a_title_is_typed_in_the_picture() {
    for (text, open, keep) in [("标题", "dblclick viewer/program", "key escape"), ("Night 01", "dblclick viewer/program", "key cmd+enter"), ("Night 01", "command object.open", "click viewer/viewer.fit")] {
        let (p, ids, id) = titled(text);
        let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
        r.s.click(Obj::Clip(id), None);
        r.ready();
        let keep = if r.has("viewer/transport/mark.in") && keep.starts_with("click") { "click viewer/transport/mark.in" } else { keep };
        r.run(open);
        r.step();
        r.step();
        assert!(r.has("viewer/program/text") || r.h.dump().contains(&format!("title:{id}.text")), "{}", r.h.dump());
        let before = r.s.app.engine.doc.revision();
        // keys that are commands elsewhere: disable, blade, play, ripple delete
        keyed(&mut r, "db h");
        assert!(r.clip(id).enabled && r.clip(ids[0]).enabled && r.seq().video[0].clips.len() == 2, "no command");
        assert!(!r.s.app.engine.playback.is_playing());
        let now = text_of(&r, id);
        if text == "标题" {
            assert_eq!(now, "db h", "the words of the preset go with the first key");
        } else {
            assert!(now.contains("db h") && now.len() == text.len() + 4, "{now:?}");
        }
        r.run("key enter");
        keyed(&mut r, "x");
        assert!(text_of(&r, id).contains("\nx"), "Return is a new line: {:?}", text_of(&r, id));
        let whole = text_of(&r, id);
        r.run("key shift+cmd+up");
        for _ in 0..20 {
            r.step();
        }
        r.ready();
        let (w, rect) = (r.s.app.engine.playback.view().w, r.rect("viewer/program"));
        assert!((w as f32 - rect.w).abs() < 2.0, "sharp between two keys: {w} {rect:?}");
        save(&mut r.h, &format!("title-typed-{}", open.replace([' ', '/'], "-")));
        r.run(keep);
        r.step();
        assert_eq!(text_of(&r, id), whole, "{keep} keeps the text");
        assert!(!r.h.ui.editing_text(), "{keep} leaves the text");
        if keep.starts_with("click") {
            assert!(r.s.app.engine.doc.undo(), "the mark");
        }
        assert!(r.s.app.engine.doc.revision() != before && r.s.app.engine.doc.undo());
        r.step();
        assert_eq!(text_of(&r, id), text, "one step");
    }
}
/// The pictures of a rig's player, held back: they arrive when the test lets them, and the interface has time to look in between.
struct Gate {
    pb: Arc<pn_engine::playback::Playback>,
    n: Arc<Held>,
}
type Arrived = (pn_gpu::GpuTiming, Box<dyn FnOnce(pn_gpu::GpuTiming) + Send>);
#[derive(Default)]
struct Held {
    /// None: the test is over.
    waiting: std::sync::Mutex<Option<Vec<Arrived>>>,
    more: std::sync::Condvar,
}
impl Gate {
    fn new(r: &Rig) -> Gate {
        let g = Gate { pb: r.s.app.engine.playback.clone(), n: Default::default() };
        *g.n.waiting.lock().unwrap() = Some(vec![]);
        let n = g.n.clone();
        g.pb.set_arrival(move |t, then| {
            match &mut *n.waiting.lock().unwrap() {
                Some(v) => {
                    v.push((t, then));
                    n.more.notify_all();
                    return;
                }
                None => {}
            }
            then(t)
        });
        g
    }
    /// All that is drawn arrives.
    fn go(&self) {
        let v = std::mem::take(self.n.waiting.lock().unwrap().as_mut().unwrap());
        for (t, then) in v {
            then(t)
        }
    }
    /// Pictures arrive until that of this frame is there at the size that is asked for.
    fn picture(&self, frame: i64) -> Arc<pn_engine::playback::ViewerFrame> {
        let t = Instant::now();
        loop {
            let v = self.pb.view();
            if let Some(c) = self.pb.current().filter(|c| (c.frame, c.tex.width(), c.tex.height()) == (frame, v.w, v.h)) {
                return c;
            }
            let g = self.n.waiting.lock().unwrap();
            if g.as_ref().unwrap().is_empty() {
                drop(self.n.more.wait_timeout(g, Duration::from_millis(50)).unwrap());
            } else {
                drop(g);
            }
            self.go();
            assert!(t.elapsed() < Duration::from_secs(60), "no picture of frame {frame}");
        }
    }
}
impl Drop for Gate {
    fn drop(&mut self) {
        let v = self.n.waiting.lock().unwrap_or_else(|e| e.into_inner()).take();
        for (t, then) in v.into_iter().flatten() {
            then(t)
        }
    }
}
fn turn(r: &mut Rig, dt: f32) {
    let Rig { s, v, h, .. } = r;
    h.step(dt, &mut |ui| frame(s, v, ui));
}
/// A picture that is there is never replaced by a smaller one of the same moment: a sharp picture that gets soft and sharp again is a blink. The
/// first picture and one after a jump take 0.1 s here.
#[test]
fn a_sharp_picture_stays() {
    let (p, _, _) = titled("Night 01");
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    let g = Gate::new(&r);
    turn(&mut r, 0.0);
    let full = r.rect("viewer/program").w as u32;
    // (the next jump would be known to be slow, and is drawn smaller first)
    for k in [0i64, 12] {
        if k > 0 {
            // saved in between: that changes no picture
            let doc = r.s.app.engine.doc.clone();
            let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("sharp-{}.pounce", std::process::id()));
            doc.save(Some(&path)).unwrap();
            std::fs::remove_file(&path).unwrap();
            assert_ne!(doc.changes(), doc.revision());
            turn(&mut r, 1.0 / 60.0);
            r.s.place_playhead(R.from_frame(k), false);
            turn(&mut r, 1.0 / 60.0);
            g.go();
        }
        assert_eq!(g.pb.view().w, full, "frame {k} is asked for in its size");
        g.picture(k);
        turn(&mut r, 0.1);
        for pass in 0..30 {
            assert_eq!(g.pb.view().w, full, "frame {k}, pass {pass}: asked for again, smaller");
            assert_eq!(g.pb.current().map(|c| (c.frame, c.tex.width())), Some((k, full)));
            turn(&mut r, 1.0 / 60.0);
            assert!(!r.has("viewer/draft"), "frame {k}, pass {pass}");
        }
    }
}
/// What is drawn smaller because it is slow (G-79) is refined as soon as it rests, and is marked until it is (G-86).
#[test]
fn a_soft_picture_is_refined_at_once_and_marked() {
    let (p, _, _) = titled("Night 01");
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    let g = Gate::new(&r);
    turn(&mut r, 0.0);
    let full = r.rect("viewer/program").w as u32;
    g.picture(0);
    turn(&mut r, 1.0);
    // a jump that takes 0.1 s
    let jump = |r: &mut Rig, k: i64| {
        r.s.place_playhead(R.from_frame(k), false);
        turn(r, 1.0 / 60.0);
        g.go();
    };
    jump(&mut r, 5);
    assert_eq!(g.pb.view().w, full, "not known to be slow");
    g.picture(5);
    turn(&mut r, 0.1);
    turn(&mut r, 1.0);
    // the next one
    jump(&mut r, 9);
    assert_eq!(g.pb.view().w, full / 2, "known to be slow: smaller first");
    g.picture(9);
    turn(&mut r, 1.0 / 60.0);
    assert!(r.has("viewer/draft") && g.pb.view().w == full / 2, "{}", r.h.dump());
    // at rest: the whole one is asked for in the first pass, and it stays marked until it is there
    turn(&mut r, 0.15);
    assert_eq!(g.pb.view().w, full);
    for _ in 0..8 {
        turn(&mut r, 1.0 / 60.0);
        assert!(r.has("viewer/draft") && g.pb.current().unwrap().tex.width() == full / 2, "the player is still held");
    }
    g.go();
    assert_eq!(g.picture(9).tex.width(), full);
    turn(&mut r, 1.0 / 60.0);
    assert!(!r.has("viewer/draft"), "{}", r.h.dump());
}
/// The letters are part of the picture: what says that they are selected does not change their colour, and nothing else is drawn over them.
#[test]
fn letters_keep_their_colour_while_they_are_selected() {
    let (p, _, id) = titled("Night 01");
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.s.overlays.controls = false;
    r.s.click(Obj::Clip(id), None);
    r.ready();
    let shot = |r: &mut Rig| {
        r.h.mouse_move(2.0, 650.0);
        r.step();
        r.step();
        r.h.pixels().unwrap()
    };
    let plain = shot(&mut r);
    r.run("command object.open");
    r.step();
    let typing = shot(&mut r);
    r.run("key cmd+a");
    let all = shot(&mut r);
    save(&mut r.h, "title-selected");
    let (w, at_) = (r.h.pixel_size().0, r.rect("viewer/program"));
    // where two pictures differ, in the picture
    let differ = |a: &[u8], b: &[u8]| -> Vec<(u32, u32)> {
        let all = (at_.y as u32..at_.b() as u32).flat_map(|y| (at_.x as u32..at_.r() as u32).map(move |x| (x, y)));
        all.filter(|(x, y)| at(a, w, *x, *y) != at(b, w, *x, *y)).collect()
    };
    let d = differ(&plain, &typing);
    let xs: Vec<u32> = d.iter().map(|p| p.0).collect();
    assert!(!d.is_empty() && xs.iter().max().unwrap() - xs.iter().min().unwrap() <= 6, "the caret alone: {} px from {:?} to {:?}", d.len(), xs.iter().min(), xs.iter().max());
    // (the caret moved)
    let d: Vec<(u32, u32)> = differ(&plain, &all);
    let letters = |p: &(u32, u32)| at(&plain, w, p.0, p.1).iter().all(|v| *v > 235);
    let white = (at_.y as u32..at_.b() as u32).flat_map(|y| (at_.x as u32..at_.r() as u32).map(move |x| (x, y))).filter(letters).count();
    let changed = d.iter().filter(|p| letters(p)).count();
    assert!(white > 1000 && d.len() > 300, "{white} {}", d.len());
    assert!(changed * 100 < white, "{changed} of {white} pixels of the letters changed");
}
#[test]
fn a_title_opened_without_a_viewer_is_typed_in_the_inspector() {
    let (p, _, id) = titled("Night 01");
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.s.click(Obj::Clip(id), None);
    let (mut wanted, mut chosen) = (String::new(), 0);
    let Rig { s, h, .. } = &mut r;
    for i in 0..8 {
        h.step(1.0 / 60.0, &mut |ui| {
            if ui.cmds.get("play.toggle").is_none() {
                ui.cmds.register(pn_views::registry::CMDS);
            }
            s.begin_frame();
            pn_views::verbs::update(s, ui);
            if i == 2 {
                pn_views::viewer::text::edit(ui, s, id, None);
            }
            wanted = ui.asked_param().unwrap_or_default().to_string();
            chosen += ui.drain::<pn_ui::prelude::Subject>().len();
            s.end_frame();
        });
    }
    // (its field is open over the clip, which stays the subject, G-07)
    assert_eq!((wanted, chosen), (format!("title:{id}.text"), 0));
    assert!(r.s.viewer.text.is_none());
}
#[test]
fn handles_belong_to_the_selected_clip_and_to_pages_that_change_the_picture() {
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    // under the playhead, chosen in the timeline, chosen in the picture: the same handles, without the pointer over them
    r.h.mouse_move(2.0, 650.0);
    let mut seen = vec![];
    for how in 0..3 {
        r.s.sel.clear();
        r.s.sub.clear();
        r.step();
        if how == 0 {
            assert!(!r.has("transform/topLeft"), "an empty selection has none:\n{}", r.h.dump());
        }
        match how {
            0 => r.s.click(Obj::Clip(ids[0]), None),
            1 => {
                r.s.click(Obj::Clip(ids[0]), Some(R.from_frame(10)));
                r.s.held = true;
            }
            _ => r.run("click viewer/program"),
        }
        r.h.mouse_move(2.0, 650.0);
        r.step();
        r.step();
        seen.push(["transform/topLeft", "transform/bottomRight", "transform/rotate", "transform/anchor"].map(|k| r.rect(k)));
    }
    assert!(seen.iter().all(|x| x == &seen[0]), "{seen:?}");
    for (page, some) in [(Page::Deliver, false), (Page::Audio, false), (Page::Media, false), (Page::Color, false), (Page::Edit, true)] {
        r.s.page = page;
        r.step();
        r.step();
        assert_eq!(r.has("transform/topLeft"), some, "{page:?}");
        // a click on the output changes nothing
        if page == Page::Deliver {
            r.run("click viewer/program");
            assert_eq!(r.s.ids(pn_views::objects::Kind::Clip), vec![ids[0]]);
            assert!(!r.has("transform/topLeft"));
        }
    }
    // a picture parameter as subject shows the same on Audio
    r.s.page = Page::Audio;
    r.s.set_sub(Obj::Param(format!("clip:{}.position", ids[0]).as_str().into()));
    r.step();
    r.step();
    assert!(r.has("transform/topLeft"), "{}", r.h.dump());
}
/// The picture has no frame because the playhead stands on a clip: somebody has to choose the clip, or work on its transform (G-65).
#[test]
fn a_clip_that_follows_the_playhead_has_no_handles() {
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    r.h.mouse_move(2.0, 650.0);
    let clips = |r: &Rig| r.s.ids(pn_views::objects::Kind::Clip);
    let mut chosen: Vec<(&str, Box<dyn Fn(&mut Rig)>)> = vec![
        ("pressed in the picture", Box::new(|r| r.run("click viewer/program"))),
        ("pressed in the timeline", Box::new(move |r| r.s.click(Obj::Clip(ids[0]), None))),
        ("picked by a command", Box::new(move |r| pn_views::host::select(&mut r.s, vec![Obj::Clip(ids[0])]))),
        ("dragged", Box::new(|r| r.s.choose_clip())),
        ("its transform", Box::new(move |r| r.s.choose(&format!("clip:{}.rotation", ids[0])))),
        ("again, as it came along with the playhead", Box::new(move |r| r.s.choose(&format!("clip:{}.rotation", ids[0])))),
    ];
    for page in [Page::Color, Page::Edit] {
        r.s.page = page;
        for (how, choose) in &mut chosen {
            // nothing is selected, the playhead comes onto the clip
            r.s.sel.clear();
            r.s.sub.clear();
            r.s.held = false;
            for k in [70, 10] {
                r.s.playback().seek(R.from_frame(k), false);
                r.ready();
                r.step();
            }
            assert_eq!((clips(&r), r.s.clip_follows()), (vec![ids[0]], true), "{page:?}");
            for k in ["transform/topLeft", "transform/body", "transform"] {
                assert!(!r.has(k), "{page:?} before {how}: {}", r.h.dump());
            }
            // a parameter that is not its place does not bring them either
            r.s.choose(&format!("clip:{}.opacity", ids[0]));
            r.step();
            assert!(!r.has("transform/topLeft"), "{page:?}: opacity");
            r.s.sub.clear();
            r.step();
            choose(&mut r);
            r.h.mouse_move(2.0, 650.0);
            r.step();
            r.step();
            assert_eq!(clips(&r), vec![ids[0]]);
            // on Color only where the picture itself was touched
            let some = page == Page::Edit || !how.ends_with("timeline") && !how.ends_with("command") && *how != "dragged";
            assert_eq!(r.has("transform/topLeft"), some, "{page:?} {how}: {}", r.h.dump());
        }
    }
    // what it knows how to zoom to is still the clip
    r.s.sel.clear();
    for k in [70, 10] {
        r.s.playback().seek(R.from_frame(k), false);
        r.ready();
    }
    let q = r.s.seq().unwrap().clone();
    assert!(r.s.clip_follows() && pn_views::viewer::subject_rect(&r.s, &q).is_some());
}
/// On Color the picture is judged: walking through the shots lays nothing over it, a press on it does (G-65).
#[test]
fn on_color_the_handles_come_with_a_press_on_the_picture() {
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.s.page = Page::Color;
    r.ready();
    let sees = |r: &mut Rig, some: bool, what: &str| {
        r.h.mouse_move(2.0, 650.0);
        r.ready();
        assert_eq!(r.has("transform/topLeft"), some, "{what}: {:?}\n{}", r.s.sel.to_vec(), r.h.dump());
    };
    // Shots, its arrows, the keys
    r.s.click(Obj::Clip(ids[1]), None);
    sees(&mut r, false, "a cell of Shots");
    r.s.reach(ids[0]);
    sees(&mut r, false, "the arrows of Shots");
    r.run("click selection.next");
    sees(&mut r, false, "the next clip");
    assert_eq!(r.s.ids(pn_views::objects::Kind::Clip), vec![ids[1]]);
    r.run("click viewer/program");
    sees(&mut r, true, "pressed");
    // a step of the history does not take them away
    r.s.app.call(&Ctx::none(), "param_set", json!({"targets": [format!("clip:{}", ids[1])], "values": {"rotation": 4}})).unwrap();
    sees(&mut r, true, "turned");
    let serial = r.s.app.engine.doc.position().1;
    assert!(r.s.app.engine.doc.undo());
    r.s.select_as(serial, false);
    sees(&mut r, true, "turned back");
    // on to the next shot and back again: not pressed there, and not any more
    r.run("click selection.prev");
    sees(&mut r, false, "another shot");
    r.run("click selection.next");
    sees(&mut r, false, "back again");
    r.run("click viewer/program");
    sees(&mut r, true, "pressed again");
    r.s.reach(ids[1]);
    sees(&mut r, false, "the same shot, reached by an arrow");
    r.run("click viewer/program");
    sees(&mut r, true, "pressed once more");
    r.s.click(Obj::Clip(ids[1]), None);
    sees(&mut r, false, "its own cell of Shots");
    // the press was made on this page
    r.run("click viewer/program");
    sees(&mut r, true, "pressed on Color");
    r.s.page = Page::Edit;
    sees(&mut r, true, "Edit: chosen");
    r.s.page = Page::Color;
    sees(&mut r, false, "back on Color");
    // what is worked on in the Inspector shows where it is, and does not when it only came along
    r.s.choose(&format!("clip:{}.zoom", ids[1]));
    sees(&mut r, true, "its transform is the subject");
    r.s.reach(ids[0]);
    sees(&mut r, false, "the next shot");
    r.s.revisit(Obj::Clip(ids[1]), None);
    assert!(r.s.sub.contains(&Obj::Param(format!("clip:{}.zoom", ids[1]).as_str().into())), "{:?}", r.s.sub.to_vec());
    sees(&mut r, false, "its parameter came back by itself");
    r.s.reach(ids[0]);
    r.s.choose(&format!("clip:{}.crop", ids[0]));
    r.ready();
    assert!(r.has("crop/topLeft") || r.h.dump().contains("crop"), "{}", r.h.dump());
}
/// The rectangles of a move follow the same rule (G-65), and so does the picture under them: while they are not shown it is the one that the
/// move makes, whatever the switch says.
#[test]
fn the_parts_of_a_move_come_with_the_handles() {
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.s.page = Page::Color;
    r.s.toggles.pan = true;
    r.ready();
    let sees = |r: &mut Rig, some: bool, what: &str| {
        r.h.mouse_move(2.0, 650.0);
        r.ready();
        r.step();
        assert_eq!((r.has("pan.start/body"), r.has("pan.end/topLeft")), (some, some), "{what}: {:?}\n{}", r.s.sel.to_vec(), r.h.dump());
        assert!(!r.has("transform/topLeft"), "{what}: one or the other\n{}", r.h.dump());
        let whole = r.s.app.engine.playback.view().whole;
        assert_eq!(whole, some.then(|| r.s.ids(pn_views::objects::Kind::Clip)[0]), "{what}: the picture under them");
    };
    // Color: walking through the shots lays nothing over the picture
    r.s.click(Obj::Clip(ids[1]), None);
    sees(&mut r, false, "a cell of Shots");
    r.s.reach(ids[0]);
    sees(&mut r, false, "the arrows of Shots");
    r.run("click selection.next");
    sees(&mut r, false, "the next clip");
    r.run("click viewer/program");
    sees(&mut r, true, "pressed in the picture");
    r.run("click selection.prev");
    sees(&mut r, false, "another shot");
    r.run("click viewer/program");
    sees(&mut r, true, "pressed again");
    r.s.click(Obj::Clip(ids[0]), None);
    sees(&mut r, false, "its own cell of Shots");
    // the press was made on that page; a clip that was chosen has them on Edit, one that follows the playhead has not
    r.run("click viewer/program");
    sees(&mut r, true, "pressed on Color");
    for page in [Page::Audio, Page::Media, Page::Deliver] {
        r.s.page = page;
        sees(&mut r, false, "a page where the picture is for looking");
    }
    r.s.page = Page::Edit;
    sees(&mut r, true, "Edit: chosen");
    // something else has the picture, or the handles are off
    r.s.overlays.controls = false;
    sees(&mut r, false, "on-screen controls off");
    r.s.overlays.controls = true;
    r.s.toggles.compare = true;
    r.step();
    r.step();
    assert!(!r.has("pan.end/topLeft") && r.s.app.engine.playback.view().whole.is_none(), "a comparison has the picture");
    r.s.toggles.compare = false;
    sees(&mut r, true, "back");
    r.s.sel.clear();
    r.s.sub.clear();
    r.s.held = false;
    for k in [70, 10] {
        r.s.playback().seek(R.from_frame(k), false);
        r.ready();
        r.step();
    }
    assert!(r.s.clip_follows());
    sees(&mut r, false, "Edit: it only follows the playhead");
    // without the switch the same press brings the transform, as ever
    r.s.toggles.pan = false;
    r.run("click viewer/program");
    r.h.mouse_move(2.0, 650.0);
    r.ready();
    assert!(r.has("transform/topLeft") && !r.has("pan.start/body"), "{}", r.h.dump());
    assert_eq!(r.s.app.engine.playback.view().whole, None);
}
/// Two layers beside the whole frame: a title, and a plane that was made smaller and turned.
fn layered() -> (Project, [Id; 2], [Id; 2]) {
    let (mut p, ids, title) = titled("Night 01");
    let mut c = solid(&mut p, 0, 60, [0.7, 0.2, 0.2, 1.0]);
    for (k, v) in [("zoom", [0.6, 0.6, 0.0, 0.0]), ("rotation", [4.0, 0.0, 0.0, 0.0]), ("position", [-300.0, 160.0, 0.0, 0.0])] {
        c.video.set(schemas::clip_video(), k, v, None).unwrap();
    }
    let small = c.id;
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    let q = p.active_sequence;
    Arc::make_mut(p.sequences.get_mut(&q).unwrap()).video.insert(1, Arc::new(t));
    (p, ids, [title, small])
}
/// A picture in the picture: on Edit there is an outline while another clip has its handles, and it can be pressed.
#[test]
fn an_outline_that_is_pressed_gets_its_handles() {
    let (p, ids, others) = layered();
    for id in others {
        let mut r = Rig::new(p.clone(), 1000.0, 660.0, 1.0);
        r.ready();
        let outline = format!("outline.{id}/body");
        let b = r.rect("viewer/program");
        r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}", x = b.r() - 12.0, y = b.y + 12.0));
        r.ready();
        assert_eq!(r.s.ids(pn_views::objects::Kind::Clip), vec![ids[0]], "the picture behind them");
        assert!(r.has(&outline) && r.has("transform/topLeft"), "{}", r.h.dump());
        // on its line, left of the middle
        let (o, w) = (r.rect(&outline), b.w);
        let (x, y) = (if id == others[1] { o.cx() - 0.3 * w } else { o.x }, o.cy());
        r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
        r.ready();
        assert_eq!(r.s.ids(pn_views::objects::Kind::Clip), vec![id], "{}", r.h.dump());
        assert!(r.s.pressed_in_picture(id));
        assert!(!r.has(&outline), "it is the subject now");
    }
}
/// On Color the picture is judged: the clip that was pressed has its handles, the others in the picture have no line. A click finds them all the
/// same, a pull belongs to the one with the handles (G-65).
#[test]
fn on_color_only_the_pressed_clip_has_lines() {
    for scale in [1.0f32, 2.0] {
        let (p, ids, [title, small]) = layered();
        let mut r = Rig::new(p, 1000.0, 660.0, scale);
        r.s.toggles.snap = false;
        r.ready();
        let b = r.rect("viewer/program");
        let k = b.w / 1920.0;
        // where the outlines of the two would be, and the place of a press on each
        let words = {
            r.s.click(Obj::Clip(ids[0]), None);
            r.h.mouse_move(2.0, 655.0);
            r.ready();
            r.rect(&format!("outline.{title}/body"))
        };
        let c = vec2(b.cx() - 300.0 * k, b.cy() + 160.0 * k);
        let turn = |v: Vec2| { let (s, o) = 4.0f32.to_radians().sin_cos(); c + vec2(v.x * o - v.y * s, v.x * s + v.y * o) };
        let h = vec2(0.3 * b.w, 0.3 * b.h);
        let ring = |q: [Vec2; 4]| (0..4).flat_map(move |i| (1..20).map(move |j| q[i] + (q[(i + 1) % 4] - q[i]) * (j as f32 / 20.0))).collect::<Vec<_>>();
        let rings = [
            ring([vec2(words.x, words.y), vec2(words.r(), words.y), vec2(words.r(), words.b()), vec2(words.x, words.b())]),
            ring([turn(vec2(-h.x, -h.y)), turn(vec2(h.x, -h.y)), turn(h), turn(vec2(-h.x, h.y))]),
        ];
        for (page, drawn) in [(Page::Edit, true), (Page::Color, false)] {
            r.s.page = page;
            r.s.sel.clear();
            r.s.sub.clear();
            r.step();
            r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}", x = b.r() - 12.0, y = b.y + 12.0));
            r.h.mouse_move(2.0, 655.0);
            r.ready();
            assert!(r.s.pressed_in_picture(ids[0]) && r.has("transform/topLeft"), "{page:?}: {}", r.h.dump());
            assert_eq!(r.h.dump().contains("outline."), drawn, "{page:?}: {}", r.h.dump());
            let handles: Vec<Rect> = r.h.tree().nodes.iter().filter(|n| n.path.contains("transform/") && !n.path.ends_with("/body")).map(|n| n.rect.inset(-10.0)).collect();
            let with = r.h.pixels().unwrap();
            r.s.overlays.controls = false;
            r.ready();
            let without = r.h.pixels().unwrap();
            r.s.overlays.controls = true;
            r.ready();
            let w = r.h.pixel_size().0;
            for (i, ring) in rings.iter().enumerate() {
                let seen: Vec<bool> = ring
                    .iter()
                    .filter(|p| b.inset(12.0).contains(**p) && !handles.iter().any(|h| h.contains(**p)))
                    .map(|p| {
                        // the line and one pixel on both sides
                        let (x, y) = ((p.x * scale) as u32, (p.y * scale) as u32);
                        (0..9).any(|n| at(&with, w, x + n % 3 - 1, y + n / 3 - 1) != at(&without, w, x + n % 3 - 1, y + n / 3 - 1))
                    })
                    .collect();
                assert!(seen.len() > 25, "{i}: {}", seen.len());
                let n = seen.iter().filter(|x| **x).count();
                assert_eq!(n, if drawn { seen.len() } else { 0 }, "{page:?} at {scale}, outline {i}: {n} of {}", seen.len());
            }
        }
        // a pull inside moves the one with the handles, whatever lies there
        let (pos, steps) = (r.video(ids[0], "position"), r.s.app.engine.doc.position().0);
        let inside = turn(vec2(-60.0, 40.0));
        r.run(&format!("mouse {x} {y}\ndown {x} {y}\nmouse {} {y}\nmouse {} {y}\nup {} {y}", inside.x + 10.0, inside.x + 20.0, inside.x + 20.0, x = inside.x, y = inside.y));
        assert_ne!(r.video(ids[0], "position"), pos);
        assert_eq!((r.s.ids(pn_views::objects::Kind::Clip), r.s.app.engine.doc.position().0), (vec![ids[0]], steps + 1));
        assert!(r.s.app.engine.doc.undo());
        r.ready();
        // a click chooses what is seen there
        for (id, at) in [(small, inside), (title, vec2(words.x + 12.0, words.cy()))] {
            r.s.press_in_picture(ids[0]);
            r.ready();
            assert!(r.has("transform/topLeft"));
            r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}", x = at.x, y = at.y));
            r.ready();
            assert_eq!((r.s.ids(pn_views::objects::Kind::Clip), r.s.pressed_in_picture(id)), (vec![id], true), "{}", r.h.dump());
            assert!(r.has(if id == title { "title/topLeft" } else { "transform/topLeft" }) && !r.h.dump().contains("outline."), "{}", r.h.dump());
            assert_eq!(r.s.app.engine.doc.position().0, steps, "no step");
        }
        // on Edit a click inside stays with the one that has the handles: there the outline is for that
        r.s.page = Page::Edit;
        r.s.press_in_picture(ids[0]);
        r.ready();
        r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}", x = inside.x, y = inside.y));
        assert_eq!(r.s.ids(pn_views::objects::Kind::Clip), vec![ids[0]]);
    }
}
/// Pixels of the side: the picture and what is around it.
fn side(r: &mut Rig) -> Vec<u8> {
    let (px, (w, h)) = (r.h.pixels().unwrap(), r.h.pixel_size());
    let k = w as f32 / r.h.ui.screen().w;
    let (y0, y1) = ((28.0 * k) as u32, h - (36.0 * k) as u32);
    px[(y0 * w * 4) as usize..(y1 * w * 4) as usize].to_vec()
}
/// Nothing is drawn over a picture, nor beside it, for what nobody chose and nobody works on (G-65).
#[test]
fn a_reframed_clip_at_rest_has_no_line() {
    for scale in [1.0f32, 2.0] {
        let (p, ids, others) = layered();
        let mut r = Rig::new(p, 1000.0, 660.0, scale);
        r.s.app.call(&Ctx::none(), "grade_node", json!({"op": "add", "clip": format!("clip:{}", ids[0]), "kind": "corrector"})).unwrap();
        let node = r.clip(ids[0]).grade.as_ref().unwrap().nodes[0].id;
        r.ready();
        let mut states: Vec<(&str, Option<Page>, Box<dyn Fn(&mut Rig)>)> = vec![
            ("nothing is selected", None, Box::new(|_| {})),
            ("it came along with the playhead", None, Box::new(|r| for k in [70, 10] {
                r.s.playback().seek(R.from_frame(k), false);
                r.ready();
            })),
            ("the node is the subject", None, Box::new(move |r| r.s.set_sub(Obj::Node(ids[0], node)))),
            ("chosen in the timeline", Some(Page::Color), Box::new(move |r| r.s.click(Obj::Clip(others[1]), None))),
            ("the clip behind it chosen in the timeline", Some(Page::Color), Box::new(move |r| r.s.click(Obj::Clip(ids[0]), None))),
        ];
        for page in [Page::Edit, Page::Color] {
            r.s.page = page;
            for (what, _, set) in states.iter_mut().filter(|x| x.1.is_none_or(|p| p == page)) {
                r.s.sel.clear();
                r.s.sub.clear();
                r.s.held = false;
                r.s.playback().seek(R.from_frame(10), false);
                r.ready();
                set(&mut r);
                // beside the picture, on its line, in its middle
                let b = r.rect("viewer/program");
                let on = |x: f32, y: f32| (b.x + b.w * (0.5 + x / 1920.0), b.y + b.h * (0.5 + y / 1080.0));
                let left = on(-300.0 - 0.3 * 1920.0, 160.0);
                for (x, y) in [(2.0, 655.0), left, on(-300.0, 160.0)] {
                    r.h.mouse_move(x, y);
                    r.s.overlays.controls = false;
                    r.ready();
                    let without = side(&mut r);
                    r.s.overlays.controls = true;
                    r.ready();
                    let n = side(&mut r).chunks_exact(4).zip(without.chunks_exact(4)).filter(|(a, b)| a != b).count();
                    assert_eq!(n, 0, "{page:?} at {scale}, {what}, pointer at {x} {y}: pixels differ\n{}", r.h.dump());
                    assert!(!what.contains("node") || r.s.sub.contains(&Obj::Node(ids[0], node)), "{page:?}: {:?}", r.s.sub.to_vec());
                    assert!(!r.h.dump().contains("outline."), "{page:?}, {what}: {}", r.h.dump());
                }
            }
        }
        // nor for one that is chosen and is not in the picture
        r.s.page = Page::Edit;
        r.s.click(Obj::Clip(ids[1]), None);
        r.s.held = true;
        r.s.playback().seek(R.from_frame(10), false);
        r.ready();
        assert_eq!((r.s.ids(pn_views::objects::Kind::Clip), r.at()), (vec![ids[1]], 10));
        assert!(!r.h.dump().contains("outline.") && !r.has("transform/body"), "{}", r.h.dump());
        // and there is something to see once one of them is chosen
        r.s.held = false;
        r.s.click(Obj::Clip(ids[0]), None);
        r.h.mouse_move(2.0, 655.0);
        r.ready();
        assert!(others.iter().all(|id| r.has(&format!("outline.{id}/body"))), "{}", r.h.dump());
    }
}
// ------------------------------------------------------------------ the lines of windows
/// A window alone in the first node of the first clip, as the subject: the hand pulls at it, the model says what that did.
struct Hand {
    r: Rig,
    clip: Id,
    node: Id,
    win: Id,
    shape: &'static str,
    pic: Rect,
}
#[derive(Clone, Debug, PartialEq)]
struct Shape {
    center: Vec2,
    half: Vec2,
    angle: f32,
    soft: [f32; 4],
    points: Vec<Vec2>,
}
/// A line of the window as it is drawn, in window points, and what a pull of it changes.
struct Drawn {
    does: String,
    hint: &'static str,
    pts: Vec<Vec2>,
}
fn turned(v: Vec2, deg: f32) -> Vec2 {
    let (s, c) = deg.to_radians().sin_cos();
    vec2(v.x * c - v.y * s, v.x * s + v.y * c)
}
/// Distance to a line and the direction across it.
fn to_line(pts: &[Vec2], m: Vec2) -> (f32, Vec2) {
    let one = |a: Vec2, b: Vec2| {
        let (e, w) = (b - a, m - a);
        let l = (e.x * e.x + e.y * e.y).max(1e-6);
        let k = ((w.x * e.x + w.y * e.y) / l).clamp(0.0, 1.0);
        ((w - e * k).len(), vec2(-e.y, e.x) * (1.0 / l.sqrt()))
    };
    pts.windows(2).map(|p| one(p[0], p[1])).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap()
}
fn within(p: &[Vec2], m: Vec2) -> bool {
    p.windows(2).filter(|e| (e[0].y > m.y) != (e[1].y > m.y) && m.x < (e[1].x - e[0].x) * (m.y - e[0].y) / (e[1].y - e[0].y) + e[0].x).count() % 2 == 1
}
impl Hand {
    fn new(shape: &'static str, scale: f32, values: serde_json::Value, points: Option<serde_json::Value>) -> Hand {
        let (p, ids) = project();
        let app = App::new(Engine::with(Document::new(p)));
        let mut a = json!({"op": "window_add", "clip": format!("clip:{}", ids[0]), "shape": shape, "values": values});
        if let Some(x) = points {
            a["points"] = x;
        }
        app.call(&Ctx::none(), "grade_node", a).unwrap();
        let p = (*app.engine.doc.snapshot()).clone();
        let g = p.active().unwrap().clip(ids[0]).unwrap().grade.clone().unwrap();
        let (node, win) = g.nodes.iter().find_map(|n| n.windows.first().map(|w| (n.id, w.id))).unwrap();
        let mut r = Rig::new(p, 1000.0, 660.0, scale);
        r.s.page = Page::Color;
        r.ready();
        r.s.toggles.snap = false;
        r.s.click(Obj::Clip(ids[0]), None);
        let pic = r.rect("viewer/program");
        let mut h = Hand { r, clip: ids[0], node, win, shape, pic };
        h.choose();
        h
    }
    fn choose(&mut self) {
        self.r.s.set_sub(Obj::Window(self.clip, self.node, self.win));
        self.r.h.mouse_move(2.0, 655.0);
        self.r.step();
        self.r.step();
    }
    fn model(&self) -> Shape {
        let (c, s) = (self.r.clip(self.clip), schemas::window());
        let w = c.grade.as_ref().unwrap().node(self.node).unwrap().windows[0].clone();
        let f = |id: &str| w.params.get(s, s.find(id).unwrap(), Time::ZERO);
        let (c, h) = (f("center"), f("size"));
        Shape { center: vec2(c[0], c[1]), half: vec2(h[0], h[1]), angle: f("rotation")[0], soft: f("softness"), points: w.points.iter().map(|p| vec2(p[0], p[1])).collect() }
    }
    /// What changed, in words.
    fn change(a: &Shape, b: &Shape) -> String {
        let mut v = vec![];
        let far = |x: Vec2, y: Vec2| (x - y).len() > 1e-5;
        if far(a.center, b.center) {
            v.push("center".to_string());
        }
        for (k, x, y) in [("size.x", a.half.x, b.half.x), ("size.y", a.half.y, b.half.y), ("rotation", a.angle, b.angle)] {
            if (x - y).abs() > 1e-5 {
                v.push(k.into());
            }
        }
        for i in 0..4 {
            if (a.soft[i] - b.soft[i]).abs() > 1e-5 {
                v.push(format!("soft.{i}"));
            }
        }
        if a.points.len() != b.points.len() {
            v.push(format!("{} points instead of {}", b.points.len(), a.points.len()));
        } else {
            let moved: Vec<String> = (0..a.points.len()).filter(|i| far(a.points[*i], b.points[*i])).map(|i| i.to_string()).collect();
            if !moved.is_empty() {
                v.push(format!("points {}", moved.join(" ")));
            }
        }
        v.join(", ")
    }
    fn at(&self, p: Vec2) -> Vec2 {
        vec2(self.pic.x + p.x * self.pic.w, self.pic.y + p.y * self.pic.h)
    }
    /// The lines that are drawn, and the outline of what moves with a pull of its inside.
    fn lines(&self) -> (Vec<Drawn>, Vec<Vec2>) {
        let m = self.model();
        let (c, h) = (self.at(m.center), vec2(m.half.x * self.pic.w, m.half.y * self.pic.h));
        let on = |p: Vec2| c + turned(p, m.angle);
        let ring = |k: f32| (0..=720).map(|i| { let (s, o) = (i as f32 * 0.5).to_radians().sin_cos(); on(vec2(h.x * k * o, h.y * k * s)) }).collect::<Vec<_>>();
        let line = |does: &str, hint, pts| Drawn { does: does.into(), hint, pts };
        match self.shape {
            "circle" => {
                let mut v = vec![line("size.x, size.y", "Size", ring(1.0))];
                if m.soft[0] > 0.002 {
                    v.push(line("soft.0", "Softness inside", ring((1.0 - m.soft[0]).max(0.0))));
                }
                if m.soft[1] > 0.002 {
                    v.push(line("soft.1", "Softness outside", ring(1.0 + m.soft[1])));
                }
                (v, ring(1.0))
            }
            "linear" => {
                let q = |l: f32, t: f32, r: f32, b: f32| [vec2(l, t), vec2(r, t), vec2(r, b), vec2(l, b), vec2(l, t)].map(on).to_vec();
                let own = q(-h.x, -h.y, h.x, h.y);
                let mut v: Vec<Drawn> = (0..4).map(|i| line(["size.y", "size.x", "size.y", "size.x"][i], "Size", own[i..i + 2].to_vec())).collect();
                let s = m.soft;
                let out = q(-h.x * (1.0 + s[0]), -h.y * (1.0 + s[2]), h.x * (1.0 + s[1]), h.y * (1.0 + s[3]));
                for (k, i) in [(0, 3), (1, 1), (2, 0), (3, 2)] {
                    if s[k] > 0.002 {
                        v.push(line(["soft.0", "soft.1", "soft.2", "soft.3"][k], "Softness", out[i..i + 2].to_vec()));
                    }
                }
                (v, own)
            }
            "gradient" => {
                let total = (m.soft[0] + m.soft[1]) * self.pic.h;
                let l = |y: f32| vec![on(vec2(-2000.0, y)), on(vec2(2000.0, y))];
                (vec![line("center", "Position", l(0.0)), line("soft.0, soft.1", "Softness", l(-total)), line("soft.0, soft.1", "Softness", l(total))], vec![])
            }
            "polygon" => {
                let n = m.points.len();
                let p: Vec<Vec2> = (0..=n).map(|i| self.at(m.points[i % n])).collect();
                let does = |i: usize| { let (a, b) = (i.min((i + 1) % n), i.max((i + 1) % n)); format!("points {a} {b}") };
                let mut v: Vec<Drawn> = (0..n).map(|i| Drawn { does: does(i), hint: "Edge", pts: p[i..i + 2].to_vec() }).collect();
                v.extend(self.soft_of(&p[..n], &m));
                (v, p)
            }
            _ => {
                let n = m.points.len() / 3;
                let seg = |i: usize| {
                    let j = (i + 1) % n;
                    let c = [m.points[i * 3 + 1], m.points[i * 3 + 2], m.points[j * 3], m.points[j * 3 + 1]].map(|p| self.at(p));
                    (0..=64).map(|k| pn_ui::render::bezier_at(c, k as f32 / 64.0)).collect::<Vec<_>>()
                };
                let does = |i: usize| {
                    let mut k: Vec<usize> = [i, (i + 1) % n].into_iter().flat_map(|v| [v * 3, v * 3 + 1, v * 3 + 2]).collect();
                    k.sort();
                    format!("points {}", k.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" "))
                };
                let all: Vec<Vec2> = (0..n).flat_map(seg).collect();
                let mut v: Vec<Drawn> = (0..n).map(|i| Drawn { does: does(i), hint: "Edge", pts: seg(i) }).collect();
                v.extend(self.soft_of(&all, &m));
                (v, all)
            }
        }
    }
    /// The dashed lines of a polygon or a curve: as far from its outline as its softness says, in heights of the picture.
    fn soft_of(&self, outline: &[Vec2], m: &Shape) -> Vec<Drawn> {
        let mut v = vec![];
        for (k, d, hint) in [(0, -m.soft[0], "Softness inside"), (1, m.soft[1], "Softness outside")] {
            for pts in pn_ui::prelude::lines_at(outline, d * self.pic.h, 3.0) {
                v.push(Drawn { does: format!("soft.{k}"), hint, pts });
            }
        }
        v
    }
    /// Where the handles are: they take what is pressed on them.
    fn handles(&self) -> Vec<Rect> {
        let key = format!("window.{}/", self.win);
        self.r.h.tree().nodes.iter().filter(|n| n.path.contains(&key) && !n.path.ends_with("/body") && n.role != pn_ui::core::Role::List).map(|n| n.rect).collect()
    }
    /// Pointer there, press, pull in four steps, release: what it changed, and the hint and the cursor before the press.
    fn pull(&mut self, at: Vec2, by: Vec2, alt: bool) -> (Shape, String, pn_ui::core::Cursor) {
        let m = if alt { "mods alt" } else { "mods" };
        self.r.run(m);
        self.r.h.mouse_move(at.x - 3.0, at.y + 3.0);
        self.r.step();
        self.r.h.mouse_move(at.x, at.y);
        self.r.step();
        self.r.step();
        let (hint, cursor) = (self.r.h.ui.hint().to_string(), self.r.h.ui.out.cursor);
        self.r.h.mouse_down(at.x, at.y);
        self.r.step();
        for k in 1..=4 {
            let p = at + by * (k as f32 / 4.0);
            self.r.h.mouse_move(p.x, p.y);
            self.r.step();
        }
        let e = at + by;
        self.r.h.mouse_up(e.x, e.y);
        self.r.step();
        self.r.step();
        self.r.run("mods");
        (self.model(), hint, cursor)
    }
    fn subject(&self) -> Option<Obj> {
        self.r.s.sub.lead.clone().or_else(|| self.r.s.sub.iter().last().cloned()).map(|o| self.r.s.settle(o))
    }
    /// The hand of somebody who knows nothing but what he sees: on every line, beside it, between two, inside and outside.
    fn everywhere(&mut self, what: &str) {
        let before = self.model();
        let (lines, inside) = self.lines();
        let doc = self.r.s.app.engine.doc.clone();
        let mid = self.at(match self.shape {
            "polygon" | "bezier" => before.points.iter().fold(vec2(0.0, 0.0), |a, p| a + *p) * (1.0 / before.points.len() as f32),
            _ => before.center,
        });
        let mut at: Vec<Vec2> = vec![];
        let view = self.pic.inset(14.0);
        for l in &lines {
            let n = l.pts.len() - 1;
            for k in 0..7 {
                // not the same places on every line
                let f = (k as f32 + 0.35) / 7.0 * n as f32;
                let i = (f as usize).min(n - 1);
                // a line that goes on for ever: what is seen of it
                let p = if self.shape == "gradient" { l.pts[0] + (l.pts[1] - l.pts[0]) * (0.42 + 0.025 * k as f32) } else { l.pts[i] + (l.pts[i + 1] - l.pts[i]) * f.fract() };
                let (_, across) = to_line(&l.pts, p);
                at.extend([-4.0, 0.0, 2.5].map(|d| p + across * d));
            }
        }
        for k in 0..24 {
            let a = k as f32 * 2.399963;
            let l = 8.0 + 13.0 * k as f32;
            at.push(mid + vec2(a.cos() * l, a.sin() * l));
        }
        let handles = self.handles();
        assert!(handles.len() >= 3, "{what}: {}", self.r.h.dump());
        let (mut pulled, mut done) = (std::collections::BTreeMap::<String, usize>::new(), 0);
        for p in at.into_iter().filter(|p| view.contains(*p) && !handles.iter().any(|h| h.inset(-1.0).contains(*p))) {
            // what should happen: the nearest line in reach, else the inside, else nothing
            let mut d: Vec<(f32, usize)> = lines.iter().enumerate().map(|(i, l)| (to_line(&l.pts, p).0, i)).collect();
            d.sort_by(|a, b| a.0.total_cmp(&b.0));
            let in_it = inside.len() > 2 && within(&inside, p);
            let size = inside.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |r, p| [r[0].min(p.x), r[1].min(p.y), r[2].max(p.x), r[3].max(p.y)]);
            let small = match self.shape {
                "polygon" | "bezier" => (size[2] - size[0]).min(size[3] - size[1]) * 0.125,
                "gradient" => 6.0,
                _ => (before.half.x * self.pic.w).min(before.half.y * self.pic.h) * 0.25,
            };
            let reach = if in_it { small.min(6.0) } else { 6.0 };
            // too near to call: between two lines, at the end of the reach, on the edge of the inside
            let own = to_line(if inside.len() > 2 { &inside } else { &lines[0].pts }, p).0;
            if d.len() > 1 && (d[1].0 - d[0].0).abs() < 0.4 && lines[d[0].1].does != lines[d[1].1].does || (d[0].0 - reach).abs() < 0.4 || own < 0.3 && d[0].0 > 0.4 {
                continue;
            }
            let line = (d[0].0 < reach).then(|| &lines[d[0].1]);
            let all = (0..before.points.len()).map(|i| i.to_string()).collect::<Vec<_>>().join(" ");
            let want = match line {
                Some(l) => l.does.clone(),
                None if in_it && before.points.len() > 2 && matches!(self.shape, "polygon" | "bezier") => format!("points {all}"),
                None if in_it => "center".into(),
                None => String::new(),
            };
            // across a straight line, away from the middle of a round one
            let by = match (self.shape, line) {
                (_, None) => vec2(9.0, 6.0),
                ("circle", _) => { let o = p - mid; o * (9.0 / o.len().max(1.0)) }
                ("polygon" | "bezier", Some(l)) if l.does.starts_with("soft") => to_line(&l.pts, p).1 * if done % 2 == 0 { 6.0 } else { -6.0 },
                ("polygon" | "bezier", _) => vec2(7.0, -5.0),
                (_, Some(l)) => to_line(&l.pts, p).1 * 9.0,
            };
            let steps = doc.position().0;
            let (after, hint, cursor) = self.pull(p, by, false);
            let say = || format!("{what}: pulled at {p:?} ({d:?}) by {by:?}, inside {in_it}, hint {hint:?}");
            assert_eq!(Self::change(&before, &after), want, "{}", say());
            assert_eq!(doc.position().0 - steps, !want.is_empty() as usize, "one step: {}", say());
            if let Some(l) = line {
                assert_eq!(hint, l.hint, "{}", say());
                assert!(matches!(cursor, pn_ui::core::Cursor::ResizeH | pn_ui::core::Cursor::ResizeV | pn_ui::core::Cursor::ResizeNwse | pn_ui::core::Cursor::ResizeNesw | pn_ui::core::Cursor::Grab), "{cursor:?} {}", say());
                assert_eq!(self.subject(), Some(Obj::Window(self.clip, self.node, self.win)), "{}", say());
                // and the line is where the hand left it (a softness that has come to its end stays there)
                let i = d[0].1;
                let now = self.lines().0;
                let end = self.shape == "gradient" && after.soft[0] + after.soft[1] < 1e-3;
                let soft = matches!(self.shape, "polygon" | "bezier") && l.does.starts_with("soft");
                if soft {
                    // what is as near to the hand as the line was to where it was pressed, on the same side of it (inside a corner a line has an end)
                    let near = now.iter().filter(|x| x.does == l.does).map(|x| to_line(&x.pts, p + by).0).fold(f32::MAX, f32::min);
                    assert!((near - d[0].0).abs() < 1.2, "the line is {near} away from the hand, it was {}: {}", d[0].0, say());
                } else if now.len() == lines.len() && !end {
                    let off = to_line(&now[i].pts, p + by).0 - d[0].0;
                    assert!(off.abs() < 1.2, "the line is {off} away from the hand: {}", say());
                }
            }
            *pulled.entry(want.clone()).or_default() += 1;
            done += 1;
            if !want.is_empty() {
                assert!(doc.undo());
            }
            self.choose();
            assert_eq!(self.model(), before, "{}", say());
        }
        // every line was pulled, the inside too
        for l in &lines {
            assert!(pulled.get(&l.does).is_some_and(|n| *n >= 2), "{what}: {} was not tried: {pulled:?}", l.does);
        }
        assert!(done > 40 && (inside.is_empty() || pulled.len() > lines.iter().map(|l| &l.does).collect::<std::collections::BTreeSet<_>>().len()), "{what}: {done} {pulled:?}");
    }
}
fn window_values(large: bool) -> serde_json::Value {
    if large {
        json!({"center": [0.46, 0.52], "size": [0.24, 0.3], "rotation": 20, "softness": [0.2, 0.16, 0.12, 0.1]})
    } else {
        // the softness is 4 to 5 points away from the outline
        json!({"center": [0.4, 0.45], "size": [0.05, 0.09], "rotation": 0, "softness": [0.1, 0.1, 0.1, 0.1]})
    }
}
#[test]
fn the_lines_of_a_circle_are_pulled() {
    for (scale, large) in [(1.0, true), (2.0, true), (1.0, false), (2.0, false)] {
        Hand::new("circle", scale, window_values(large), None).everywhere(&format!("circle {large} {scale}"));
    }
}
#[test]
fn the_lines_of_a_rectangle_are_pulled() {
    for (scale, large) in [(1.0, true), (2.0, true), (1.0, false), (2.0, false)] {
        Hand::new("linear", scale, window_values(large), None).everywhere(&format!("rectangle {large} {scale}"));
    }
}
#[test]
fn the_lines_of_a_gradient_are_pulled() {
    for (scale, large) in [(1.0, true), (2.0, true), (1.0, false), (2.0, false)] {
        let v = if large { json!({"center": [0.5, 0.45], "rotation": 12, "softness": [0.1, 0.15, 0.0, 0.0]}) } else { json!({"center": [0.5, 0.5], "rotation": 0, "softness": [0.004, 0.005, 0.0, 0.0]}) };
        Hand::new("gradient", scale, v, None).everywhere(&format!("gradient {large} {scale}"));
    }
}
fn soft_values(large: bool) -> serde_json::Value {
    if large { json!({"softness": [0.06, 0.08, 0.1, 0.1]}) } else { json!({"softness": [0.012, 0.016, 0.1, 0.1]}) }
}
fn corners(large: bool) -> serde_json::Value {
    let k = if large { 1.0 } else { 0.22 };
    let p = [[-0.22, -0.2], [0.05, -0.3], [0.25, -0.05], [0.18, 0.25], [-0.2, 0.18]];
    json!(p.map(|p: [f32; 2]| [0.48 + p[0] * k, 0.5 + p[1] * k]))
}
/// Vertices with arms.
fn bent(large: bool) -> serde_json::Value {
    let k = if large { 1.0 } else { 0.3 };
    let p = [[-0.2, 0.1], [-0.22, -0.02], [-0.18, -0.14], [-0.05, -0.27], [0.05, -0.28], [0.16, -0.26], [0.24, -0.1], [0.25, 0.05], [0.24, 0.16], [0.1, 0.27], [0.0, 0.28], [-0.1, 0.27]];
    json!(p.map(|p: [f32; 2]| [0.48 + p[0] * k, 0.5 + p[1] * k]))
}
#[test]
fn the_edges_of_a_polygon_are_pulled() {
    for (scale, large) in [(1.0, true), (2.0, true), (1.0, false), (2.0, false)] {
        Hand::new("polygon", scale, soft_values(large), Some(corners(large))).everywhere(&format!("polygon {large} {scale}"));
    }
}
#[test]
fn the_edges_of_a_curve_are_pulled() {
    for (scale, large) in [(1.0, true), (2.0, true), (1.0, false), (2.0, false)] {
        Hand::new("bezier", scale, soft_values(large), Some(bent(large))).everywhere(&format!("curve {large} {scale}"));
    }
}
/// ⌥ on an edge makes a point where it is pressed, and a pull carries it; inside it makes a copy of the window.
#[test]
fn alt_on_an_edge_makes_a_point_and_carries_it() {
    for (shape, points) in [("polygon", corners(true)), ("bezier", bent(true))] {
        for scale in [1.0, 2.0] {
            let mut h = Hand::new(shape, scale, json!({}), Some(points.clone()));
            let doc = h.r.s.app.engine.doc.clone();
            let before = h.model();
            let per = if shape == "bezier" { 3 } else { 1 };
            let n = before.points.len() / per;
            for seg in 0..n {
                let l = h.lines().0.swap_remove(seg).pts;
                let p = if per == 3 { l[30] } else { l[0] + (l[1] - l[0]) * 0.4 };
                // pulled, let go at once, and taken back
                for (by, esc) in [(vec2(22.0, -16.0), false), (vec2(0.0, 0.0), false), (vec2(22.0, -16.0), true)] {
                    let steps = doc.position().0;
                    if esc {
                        h.r.run(&format!("mods alt\nmouse {x} {y}\ndown {x} {y}", x = p.x, y = p.y));
                        h.r.run(&format!("mouse {} {}\nmouse {} {}\nkey escape", p.x + 9.0, p.y, p.x + by.x, p.y + by.y));
                        h.r.run(&format!("up {} {}\nmods", p.x + by.x, p.y + by.y));
                        assert_eq!((h.model(), doc.position().0), (before.clone(), steps), "{shape} {seg}: taken back");
                        assert_eq!(h.subject(), Some(Obj::Window(h.clip, h.node, h.win)), "{shape} {seg}: no other point in its place");
                        h.choose();
                        continue;
                    }
                    let (after, hint, cursor) = h.pull(p, by, true);
                    let say = format!("{shape} {scale} edge {seg} by {by:?}: {hint:?} {cursor:?}");
                    assert_eq!((hint.as_str(), cursor), ("Add a point", pn_ui::core::Cursor::Copy), "{say}");
                    assert_eq!((after.points.len(), doc.position().0), ((n + 1) * per, steps + 1), "{say}");
                    // it is under the hand, the others are where they were
                    let new = h.at(after.points[(seg + 1) * per + per / 2]);
                    assert!((new - (p + by)).len() < 1.5, "{say}: {new:?} instead of {:?}", p + by);
                    let ends: Vec<Vec2> = (0..=n).filter(|i| *i != seg + 1).map(|i| after.points[i * per + per / 2]).collect();
                    let old: Vec<Vec2> = (0..n).map(|i| before.points[i * per + per / 2]).collect();
                    assert!(ends.iter().zip(&old).all(|(a, b)| (*a - *b).len() < 1e-4), "{say}");
                    assert!(matches!(h.subject(), Some(Obj::Point(_, i)) if i as usize == seg + 1), "{say}: {:?}", h.subject());
                    assert!(doc.undo());
                    h.choose();
                    assert_eq!(h.model(), before);
                }
            }
            // inside: a copy, the window itself stays
            let mid = h.at(vec2(0.44, 0.44));
            h.pull(mid, vec2(40.0, 30.0), true);
            let c = h.r.clip(h.clip);
            let all = &c.grade.as_ref().unwrap().node(h.node).unwrap().windows;
            assert_eq!(all.len(), 2, "{shape}: a copy");
            assert_eq!(h.model(), before, "{shape}: the original stays");
        }
    }
}
/// A window that lies inside the one with the handles: its line can be pressed, the rest of the inside moves the subject (G-65).
#[test]
fn the_line_of_a_sibling_is_pressed_inside_the_subject() {
    for (shape, values, points) in [("circle", window_values(true), None), ("linear", window_values(true), None), ("polygon", json!({}), Some(corners(true))), ("bezier", json!({}), Some(bent(true)))] {
        for (other, v, pts) in [("circle", window_values(false), None), ("polygon", json!({}), Some(corners(false)))] {
            let mut h = Hand::new(shape, 1.0, values.clone(), points.clone());
            let mut a = json!({"op": "window_add", "node": format!("node:{}/{}", h.clip, h.node), "shape": other, "values": v});
            if let Some(p) = pts {
                a["points"] = p;
            }
            h.r.s.app.call(&Ctx::none(), "grade_node", a).unwrap();
            let all = h.r.clip(h.clip).grade.as_ref().unwrap().node(h.node).unwrap().windows.clone();
            let small = all.iter().find(|w| w.id != h.win).unwrap().id;
            h.choose();
            // on its line at the right, and in its middle
            let (line, mid) = if other == "circle" {
                let b = h.r.rect(&format!("viewer/window.{small}/body"));
                (vec2(b.r(), b.cy()), b.center())
            } else {
                let q = |i: usize| { let m = corners(false); h.at(vec2(m[i][0].as_f64().unwrap() as f32, m[i][1].as_f64().unwrap() as f32)) };
                (q(2) + (q(3) - q(2)) * 0.5, h.at(vec2(0.48, 0.5)))
            };
            let (x, y) = (line.x, line.y);
            let before = h.model();
            h.r.run(&format!("mouse {x} {y}\nmouse {} {y}\ndown {x} {y}\nup {x} {y}", x - 0.5));
            h.r.step();
            assert_eq!(h.subject(), Some(Obj::Window(h.clip, h.node, small)), "{other} in {shape}");
            assert_eq!(h.model(), before);
            // in the middle of the small one it is the large one that moves
            h.choose();
            let (after, ..) = h.pull(mid + vec2(3.0, -12.0), vec2(9.0, 6.0), false);
            assert_ne!(after, before, "{other} in {shape}: the inside");
            assert!(matches!(Hand::change(&before, &after).as_str(), "center" | "points 0 1 2 3 4" | "points 0 1 2 3 4 5 6 7 8 9 10 11"), "{other} in {shape}: {}", Hand::change(&before, &after));
            assert_eq!(h.subject(), Some(Obj::Window(h.clip, h.node, h.win)));
        }
    }
}
/// Beside a window lies the picture: a click there is a click on the picture, whatever the window's shape and whether points of it are chosen; a
/// pull that finds nothing changes nothing (G-17). In the surround a click clears.
#[test]
fn beside_a_window_lies_the_picture() {
    for (shape, values, points) in [("circle", window_values(true), None), ("linear", window_values(true), None), ("polygon", json!({}), Some(corners(true))), ("bezier", json!({}), Some(bent(true)))] {
        for with_point in [false, true] {
            if with_point && points.is_none() {
                continue;
            }
            let mut h = Hand::new(shape, 1.0, values.clone(), points.clone());
            let model = h.model();
            let win = Obj::Window(h.clip, h.node, h.win);
            let choose = |h: &mut Hand| {
                h.choose();
                if with_point {
                    let p = h.at(model.points[if shape == "bezier" { 4 } else { 1 }]);
                    h.r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}", x = p.x, y = p.y));
                    h.r.step();
                }
                h.subject()
            };
            let was = choose(&mut h);
            assert_eq!(matches!(was, Some(Obj::Point(..))), with_point, "{shape}: {was:?}");
            let steps = h.r.s.app.engine.doc.position().0;
            let (pic, b) = (h.pic, vec2(h.pic.r() - 30.0, h.pic.y + 30.0));
            let out = vec2(pic.cx() + 60.0, pic.y - 12.0);
            // pulls: in the picture and in its surround
            for at in [b, out] {
                h.pull(at, vec2(-9.0, 7.0), false);
                assert_eq!(h.subject(), was, "{shape}: pulled at {at:?}");
                assert_eq!(h.r.s.ids(pn_views::objects::Kind::Clip), vec![h.clip]);
            }
            // a click
            h.r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}", x = b.x, y = b.y));
            h.r.step();
            assert_eq!((h.r.s.ids(pn_views::objects::Kind::Clip), h.r.s.pressed_in_picture(h.clip)), (vec![h.clip], true), "{shape}");
            assert!(h.r.has("transform/topLeft") && !h.r.h.dump().contains(&format!("window.{}", h.win)), "{shape} {with_point}: {:?}\n{}", h.r.s.sub.to_vec(), h.r.h.dump());
            // with a modifier the hand is at the points
            if with_point {
                choose(&mut h);
                h.r.run(&format!("mods shift\nmouse {x} {y}\ndown {x} {y}\nup {x} {y}\nmods", x = b.x, y = b.y));
                assert_eq!(h.subject(), was, "{shape}: with a key");
            }
            // the menu of the picture
            choose(&mut h);
            let menu = |h: &Hand| h.r.h.dump().lines().filter(|l| l.contains("popup/still.grab")).count();
            assert_eq!(menu(&h), 0, "{}", h.r.h.dump());
            for e in [pn_ui::core::Event::MouseMove { pos: b, delta: vec2(1.0, 0.0) }, pn_ui::core::Event::MouseDown { pos: b, button: pn_ui::core::MouseButton::Right, clicks: 1 }, pn_ui::core::Event::MouseUp { pos: b, button: pn_ui::core::MouseButton::Right }] {
                h.r.h.event(e);
                h.r.step();
            }
            h.r.run("wait 0.3");
            assert!(menu(&h) > 0, "{shape}: the menu of the picture\n{}", h.r.h.dump());
            h.r.run("key escape\nwait 0.3");
            assert_eq!(h.subject(), was, "{shape}: it changes nothing");
            // in the surround
            choose(&mut h);
            h.r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}", x = out.x, y = out.y));
            h.r.step();
            assert!(h.r.s.sel.is_empty() && h.r.s.sub.is_empty(), "{shape}: {:?} {:?}", h.r.s.sel.to_vec(), h.r.s.sub.to_vec());
            assert_eq!((h.model(), h.r.s.app.engine.doc.position().0), (model.clone(), steps), "{shape}: no step");
            // a rubber band over the points takes them
            if with_point {
                h.r.s.click(Obj::Clip(h.clip), None);
                h.choose();
                let (a, e) = (vec2(pic.x + 20.0, pic.y + 20.0), vec2(pic.r() - 20.0, pic.b() - 20.0));
                h.pull(a, e - a, false);
                let n = h.r.s.sub.iter().filter(|o| matches!(o, Obj::Point(..))).count();
                assert_eq!(n, model.points.len() / if shape == "bezier" { 3 } else { 1 }, "{shape}: {:?}", h.r.s.sub.to_vec());
                // and gives them back when the next one catches nothing
                h.pull(b, vec2(-9.0, 7.0), false);
                assert_eq!(h.r.s.sub.iter().filter(|o| matches!(o, Obj::Point(..))).count(), n);
            }
            let _ = &win;
        }
    }
}
/// The sides of a crop are what is drawn: a pull of one moves it; a pull inside moves the picture.
#[test]
fn the_sides_of_a_crop_are_pulled() {
    for scale in [1.0, 2.0] {
        let (p, ids) = project();
        let mut r = Rig::new(p, 1000.0, 660.0, scale);
        r.s.page = Page::Edit;
        r.ready();
        r.s.toggles.snap = false;
        r.s.app.call(&Ctx::none(), "param_set", json!({"targets": [format!("clip:{}", ids[0])], "values": {"crop": [300, 240, 160, 120]}})).unwrap();
        r.s.click(Obj::Clip(ids[0]), None);
        r.s.choose(&format!("clip:{}.crop", ids[0]));
        r.ready();
        let b = r.rect("viewer/crop/body");
        let k = 1920.0 / r.rect("viewer/program").w;
        let before = r.video(ids[0], "crop");
        assert_eq!(before, [300.0, 240.0, 160.0, 120.0], "left, right, top, bottom");
        let doc = r.s.app.engine.doc.clone();
        for (at, by, side, sign) in [
            (vec2(b.x, b.y + b.h * 0.3), vec2(20.0, 0.0), 0, 1.0),
            (vec2(b.r(), b.y + b.h * 0.7), vec2(20.0, 0.0), 1, -1.0),
            (vec2(b.x + b.w * 0.3, b.y), vec2(0.0, 20.0), 2, 1.0),
            (vec2(b.x + b.w * 0.7, b.b()), vec2(0.0, 20.0), 3, -1.0),
        ] {
            // the bar in its middle and the line beside it do the same
            let bar = r.rect(["viewer/crop/left", "viewer/crop/right", "viewer/crop/top", "viewer/crop/bottom"][side]).center();
            for at in [bar, at] {
            let e = at + by;
            r.run(&format!("mouse {x} {y}\ndown {x} {y}\nmouse {} {}\nmouse {} {}\nup {} {}", (at.x + e.x) * 0.5, (at.y + e.y) * 0.5, e.x, e.y, e.x, e.y, x = at.x, y = at.y));
            let now = r.video(ids[0], "crop");
            for i in 0..4 {
                let want = before[i] + if i == side { 20.0 * k * sign } else { 0.0 };
                assert!((now[i] - want).abs() < 1.5, "side {side} at {scale}: {now:?} instead of {want} in {i}");
            }
            assert_eq!(r.video(ids[0], "position")[..2], [0.0, 0.0], "side {side}");
            assert!(doc.undo());
            r.s.choose(&format!("clip:{}.crop", ids[0]));
            r.step();
            r.step();
            }
        }
        // the inside moves the picture under the crop, which stays where it is
        r.run(&format!("mouse {x} {y}\ndown {x} {y}\nmouse {} {y}\nmouse {} {y}\nup {} {y}", b.cx() + 50.0, b.cx() + 60.0, b.cx() + 60.0, x = b.cx() + 40.0, y = b.cy() + 30.0));
        let (pos, now) = (r.video(ids[0], "position"), r.video(ids[0], "crop"));
        assert!((pos[0] - 20.0 * k).abs() < 1.5 && pos[1].abs() < 1.5, "{pos:?}");
        for (i, want) in [300.0 - 20.0 * k, 240.0 + 20.0 * k, 160.0, 120.0].into_iter().enumerate() {
            assert!((now[i] - want).abs() < 1.5, "{now:?}");
        }
    }
}

// ------------------------------------------------------------------ the bypass
impl Rig {
    /// Turns the bypass and waits for its picture.
    #[track_caller]
    fn bypass(&mut self, on: bool) -> Vec<u8> {
        let pb = self.s.playback().clone();
        let before = pb.current().unwrap().serial;
        self.s.toggles.bypass = on;
        let t0 = Instant::now();
        while pb.current().unwrap().serial == before {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
            assert!(t0.elapsed() < Duration::from_secs(60), "no picture of the bypass");
        }
        self.ready();
        self.h.pixels().unwrap()
    }
}
/// What the bypass draws: for every pixel of the area 0 = nothing, 1 = the line, 2 = the black beside it. In device pixels: `pic` is what is
/// seen of the picture, `area` the side, `w` one point.
fn line_of_the_bypass(x: i32, y: i32, pic: [i32; 4], area: [i32; 4], w: i32) -> u8 {
    let room = [pic[0] - area[0], pic[1] - area[1], area[2] - pic[2], area[3] - pic[3]];
    // how far outside on each side; 0 is the last pixel of the picture
    let out = [pic[0] - x, pic[1] - y, x + 1 - pic[2], y + 1 - pic[3]];
    if room == [0; 4] {
        return match -out.into_iter().max().unwrap() {
            d if d < w => 1,
            d if d < 2 * w => 2,
            _ => 0,
        };
    }
    // ring on this side: black, line, black; where there is too little room the line has it, then the black at the picture
    let ring = |side: usize| match (out[side], room[side]) {
        (d, _) if d <= 0 => 0,
        (d, r) if d <= (r - w).clamp(0, w) => 1,
        (d, r) if d <= r.min(2 * w) => 2,
        (d, _) if d <= 3 * w => 3,
        _ => 4,
    };
    match (0..4).map(ring).max().unwrap() {
        1 | 3 => 2,
        2 => 1,
        _ => 0,
    }
}
/// The line that says that the grades are off lies in the surround, with black on both sides, and covers no pixel of the picture; only a picture
/// that fills the whole area has it inside. Seen beside any picture, also one of its own colour.
#[test]
fn the_line_of_the_bypass_is_outside_the_picture() {
    let pictures: [(&str, fn(u32, u32) -> [u8; 3]); 4] =
        [("amber", |_, _| [0xF0, 0xA1, 0x3C]), ("white", |_, _| [255; 3]), ("black", |_, _| [0; 3]), ("fine", |x, y| [(x * 7) as u8, (y * 5) as u8, (x * 3 + y * 11) as u8])];
    // window in points, cinema, scale, page, what is done to the zoom, and the room on the four sides in device pixels where it matters
    type Case = (f32, f32, bool, f32, Page, &'static str, Option<[i32; 4]>);
    let cases: [Case; 13] = [
        (640.0, 480.0, false, 1.0, Page::Edit, "", None),
        (640.0, 480.0, false, 2.0, Page::Edit, "", None),
        (640.0, 480.0, false, 1.0, Page::Color, "", None),
        (640.0, 480.0, false, 2.0, Page::Color, "", None),
        // 400 %: 1280 x 720 device pixels, larger than the area
        (640.0, 480.0, false, 1.0, Page::Color, "click viewer/zoom\nwait 0.3\nclick 400", Some([0; 4])),
        (640.0, 480.0, false, 2.0, Page::Edit, "click viewer/zoom\nwait 0.3\nclick 400", None),
        // moved until one side is free
        (640.0, 480.0, false, 1.0, Page::Edit, "click viewer/zoom\nwait 0.3\nclick 400\nscroll viewer/program 900 0", None),
        // cinema: bars above and below, left and right, none, one and two device pixels
        (640.0, 400.0, true, 1.0, Page::Color, "", Some([0, 20, 0, 20])),
        (700.0, 360.0, true, 2.0, Page::Color, "", Some([60, 0, 60, 0])),
        (640.0, 360.0, true, 1.0, Page::Color, "", Some([0; 4])),
        (640.0, 360.0, true, 2.0, Page::Color, "", Some([0; 4])),
        (640.0, 361.0, true, 2.0, Page::Color, "", Some([0, 1, 0, 1])),
        (640.0, 364.0, true, 1.0, Page::Color, "", Some([0, 2, 0, 2])),
    ];
    for (k, (w, h, cinema, scale, page, zoom, want)) in cases.into_iter().enumerate() {
        for (name, f) in &pictures {
            let p = still(&format!("bypass-{name}"), 320, 180, f, "srgb", "srgb", 100.0);
            let mut r = Rig::new(p, w, h, scale);
            (r.cinema, r.s.page) = (cinema, page);
            r.ready();
            if !zoom.is_empty() {
                r.run(zoom);
                r.run("wait 0.3");
            }
            r.h.mouse_move(-5.0, -5.0);
            r.ready();
            let without = r.h.pixels().unwrap();
            let with = r.bypass(true);
            save(&mut r.h, &format!("bypass-{k}-{name}"));
            let px = |a: Rect| [a.x, a.y, a.r(), a.b()].map(|v| (v * scale).round() as i32);
            let area = px(if cinema { rect(0.0, 0.0, w, h) } else { rect(0.0, 28.0, w, h - 28.0 - 36.0) });
            let pic = px(r.rect("viewer/program"));
            let room = [pic[0] - area[0], pic[1] - area[1], area[2] - pic[2], area[3] - pic[3]];
            if let Some(want) = want {
                assert_eq!(room, want, "{k} {name}");
            }
            if zoom.contains("scroll") {
                assert!(room[0] >= 3 && room[1..] == [0; 3], "{k} {name}: one side is free: {room:?}");
            }
            let t = r.h.ui.theme;
            let pw = r.h.pixel_size().0;
            let (warn, black) = ([0xF0, 0xA1, 0x3C], [0; 3]);
            assert_eq!(t.warn.to_hex(), "F0A13C");
            let mut line = 0;
            for y in area[1]..area[3] {
                for x in area[0]..area[2] {
                    let (a, b) = (at(&with, pw, x as u32, y as u32), at(&without, pw, x as u32, y as u32));
                    let want = match line_of_the_bypass(x, y, pic, area, scale as i32) {
                        1 => warn,
                        2 => black,
                        _ => b,
                    };
                    assert_eq!(a, want, "{k} {name}: pixel {x} {y}, the picture is {pic:?} in {area:?}");
                    line += (a == warn && want == warn) as i32;
                }
            }
            assert!(line > 0, "{k} {name}");
            // not one pixel of a picture that leaves room
            if room != [0; 4] {
                for y in pic[1]..pic[3] {
                    for x in pic[0]..pic[2] {
                        assert_eq!(at(&with, pw, x as u32, y as u32), at(&without, pw, x as u32, y as u32), "{k} {name}: {x} {y}");
                    }
                }
            }
        }
    }
}
/// Undone, a clip that followed the playhead follows it again.
#[test]
fn an_undone_step_does_not_choose_the_clip() {
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    for k in [70, 10] {
        r.s.playback().seek(R.from_frame(k), false);
        r.ready();
        r.step();
    }
    assert!(r.s.clip_follows());
    let a = format!("clip:{}", ids[0]);
    r.s.app.call(&Ctx::none(), "param_set", json!({"targets": [a], "values": {"opacity": 40}})).unwrap();
    r.step();
    r.s.click(Obj::Clip(ids[0]), None);
    r.step();
    assert!(!r.s.clip_follows() && r.has("transform/topLeft"));
    let serial = r.s.app.engine.doc.position().1;
    r.s.select_as(serial, false);
    r.step();
    assert!(r.s.clip_follows() && !r.has("transform/topLeft"), "{}", r.h.dump());
    // and one that was chosen is chosen
    r.s.click(Obj::Clip(ids[0]), None);
    r.step();
    r.s.app.call(&Ctx::none(), "param_set", json!({"targets": [a], "values": {"opacity": 60}})).unwrap();
    r.step();
    let serial = r.s.app.engine.doc.position().1;
    r.s.select_as(serial, false);
    r.step();
    assert!(!r.s.clip_follows() && r.has("transform/topLeft"));
}
#[test]
fn a_double_click_on_a_handle_puts_back_the_parameters_behind_it() {
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    let def = |id: &str| schemas::clip_video().defs[schemas::clip_video().find(id).unwrap()].def;
    r.s.app.call(&Ctx::none(), "param_set", json!({"target": format!("clip:{}", ids[0]), "values": {"zoom": [0.5, 0.5], "rotation": 30}})).unwrap();
    r.s.click(Obj::Clip(ids[0]), None);
    r.ready();
    // a corner: the zoom, and nothing else, in one step; nothing opens for typing
    let doc = r.s.app.engine.doc.clone();
    let steps = doc.position().0;
    r.run("dblclick transform/topLeft");
    for _ in 0..4 {
        r.step();
    }
    assert!(!r.h.ui.editing_text() && !r.h.dump().contains("popup"), "{}", r.h.dump());
    save(&mut r.h, "handle-back");
    assert_eq!(r.video(ids[0], "zoom"), def("zoom"));
    assert_eq!(r.video(ids[0], "rotation")[0], 30.0, "the rotation stays");
    assert_eq!(doc.position().0, steps + 1, "one step");
    assert!(doc.undo());
    r.step();
    assert!((r.video(ids[0], "zoom")[0] - 0.5).abs() < 1e-3);
    // the handle of the rotation: the rotation
    r.run("dblclick transform/rotate");
    for _ in 0..4 {
        r.step();
    }
    assert_eq!(r.video(ids[0], "rotation"), def("rotation"));
    assert!((r.video(ids[0], "zoom")[0] - 0.5).abs() < 1e-3, "the zoom stays");
    // at its default, nothing more is done, and the hint says why
    let steps = doc.position().0;
    r.run("dblclick transform/rotate");
    for _ in 0..4 {
        r.step();
    }
    assert_eq!(doc.position().0, steps);
    assert!(r.h.ui.hint().contains("default"), "{}", r.h.ui.hint());
}
#[test]
fn the_plate_of_a_drag_says_what_the_inspector_shows() {
    use pn_ui::prelude::ParamSource;
    use pn_views::params::{Params, Table};
    let (p, ids, title) = titled("Night 01");
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    // handle, object, table, parameter, and a word that only that parameter has
    let cases: [(&str, Id, Table, &str); 6] = [
        ("transform/bottomRight", ids[0], Table::Main, "zoom"),
        ("transform/right", ids[0], Table::Main, "zoom"),
        ("transform/rotate", ids[0], Table::Main, "rotation"),
        ("transform/anchor", ids[0], Table::Main, "anchor"),
        ("title/right", title, Table::Content, "max_width"),
        ("title/bottom", title, Table::Content, "size"),
    ];
    for (handle, clip, table, id) in cases {
        r.s.click(Obj::Clip(clip), None);
        r.s.sub.clear();
        r.ready();
        let c = r.rect(handle).center();
        // up and to the left: not at a place that snaps
        r.run(&format!("down {} {}\nmouse {} {}\nmouse {} {}\nwait 0.02", c.x, c.y, c.x - 9.0, c.y - 5.0, c.x - 47.0, c.y - 21.0));
        let words = r.h.tree().nodes.iter().find(|n| n.path.ends_with("plate")).map(|n| n.label.clone()).unwrap_or_else(|| panic!("{handle}:\n{}", r.h.dump()));
        let v = Params::table(&r.s, &[Obj::Clip(clip)], table, |d| d.id == id).expect("a table");
        let d = v.desc(0);
        let want = format!("{}  {}", d.name, d.text_of(&v.value(0)));
        assert_eq!(words, want, "{handle}");
        assert!(v.value(0).v != d.def, "{handle} changed something: {words}");
        r.run(&format!("up {} {}", c.x - 47.0, c.y - 21.0));
        assert!(!r.h.dump().contains("plate"), "gone with the drag");
        while r.s.app.engine.doc.undo() {}
        r.step();
    }
}
#[test]
fn what_is_dragged_from_the_browser_finds_the_program_and_its_plates() {
    use pn_ui::prelude::Sense;
    use pn_views::ObjDrag;
    let p = still("dragged", 640, 360, |_, _| [90, 90, 90], "srgb", "rec709", 100.0);
    let (media, clip) = (*p.media.keys().next().unwrap(), p.active().unwrap().video[0].clips[0].id);
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    // a press on a card shows it: the viewer is on the source
    r.s.click(Obj::Media(media), None);
    for _ in 0..4 {
        r.step();
    }
    assert_eq!(r.s.viewer_axis(), Axis::Source);
    let Rig { s, v, h, .. } = &mut r;
    let mut f = |ui: &mut Ui| {
        frame(s, v, ui);
        let id = ui.make_id("dragged");
        let o = ui.interact(rect(4.0, 2.0, 60.0, 22.0), id, Sense::CLICK | Sense::DRAG);
        ui.drag_source(&o, || ObjDrag(vec![Obj::Media(media)]), |_, _| {});
    };
    h.step(0.02, &mut f);
    h.run("down 20 12\nmouse 60 30\nmouse 400 300\nwait 0.1", &mut f).unwrap();
    for way in ["place.insert", "place.overwrite", "place.replace", "place.append"] {
        assert!(h.tree().find(way).is_some(), "{way} is within reach:\n{}", h.dump());
    }
    save(h, "drop-from-source");
    let n = h.tree().find("place.append").unwrap().rect;
    h.run(&format!("mouse {} {}\nwait 0.1\nup {} {}\nwait 0.1", n.cx(), n.cy(), n.cx(), n.cy()), &mut f).unwrap();
    let q = r.seq();
    let placed: Vec<Id> = q.video[0].clips.iter().map(|c| c.id).filter(|c| *c != clip).collect();
    assert_eq!(placed.len(), 1);
    assert_eq!(r.s.ids(pn_views::objects::Kind::Clip), placed, "what was placed is the selection");
    assert_eq!(r.s.viewer_axis(), Axis::Timeline);
    // without a timeline the drop makes one
    let e = Project { media: r.s.app.engine.doc.snapshot().media.clone(), next_id: media + 100, ..Default::default() };
    let mut r = Rig::new(e, 1000.0, 660.0, 1.0);
    let Rig { s, v, h, .. } = &mut r;
    let mut f = |ui: &mut Ui| {
        frame(s, v, ui);
        let id = ui.make_id("dragged");
        let o = ui.interact(rect(4.0, 2.0, 60.0, 22.0), id, Sense::CLICK | Sense::DRAG);
        ui.drag_source(&o, || ObjDrag(vec![Obj::Media(media)]), |_, _| {});
    };
    h.step(0.02, &mut f);
    h.run("down 20 12\nmouse 60 30\nmouse 400 300\nwait 0.1\nup 400 300\nwait 0.1", &mut f).unwrap();
    assert!(r.s.app.engine.doc.snapshot().active().is_some_and(|q| q.video.iter().any(|t| t.clips.len() == 1)), "{}", r.h.dump());
}
#[test]
fn nothing_in_the_transport_overlaps() {
    for lang in [pn_ui::i18n::Lang::En, pn_ui::i18n::Lang::Zh] {
        let (p, _) = project();
        let mut r = Rig::new(p, 800.0, 400.0, 1.0);
        pn_ui::i18n::set_thread_lang(Some(lang));
        let mut counts = vec![];
        let mut w = 240.0;
        while w <= 2560.0 {
            r.h.resize(w, 400.0, 1.0);
            r.step();
            let mut v: Vec<(String, Rect)> = vec![];
            for l in ["timecode", "speed", "go.start", "selection.prev", "step.back", "play.reverse", "play.toggle", "step.forward", "selection.next", "go.end", "play.loop", "mark.in", "mark.out", "duration"] {
                if let Some(n) = r.h.tree().find(&format!("viewer/transport/{l}")) {
                    v.push((l.into(), n.rect));
                }
            }
            for (i, a) in v.iter().enumerate() {
                assert!(a.1.x >= 0.0 && a.1.r() <= w, "{w}: {a:?}");
                for b in &v[i + 1..] {
                    assert!(a.1.r() <= b.1.x + 0.5 || b.1.r() <= a.1.x + 0.5, "{w}: {a:?} {b:?}");
                }
            }
            assert!(v.iter().any(|x| x.0 == "play.toggle"), "{w}");
            counts.push(v.len());
            w += if w < 900.0 { 7.0 } else { 83.0 };
        }
        assert!(*counts.last().unwrap() >= 13, "all of them when there is room: {counts:?}");
    }
}
#[test]
fn the_output_page_shows_the_shape_of_the_selected_job() {
    let (mut p, _) = project();
    for (id, size, fit) in [(901u64, [1080.0, 1920.0], "fit"), (902, [1080.0, 1920.0], "fill")] {
        let mut j = pn_model::RenderJob { id, ..Default::default() };
        j.params.set(schemas::job(), "size", [size[0], size[1], 0.0, 0.0], None).unwrap();
        j.params.set_json(schemas::job(), "fit", &json!(fit), None).unwrap();
        p.queue.push(j);
    }
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.s.page = Page::Deliver;
    r.ready();
    let own = r.rect("viewer/program");
    assert!((own.w / own.h - 16.0 / 9.0).abs() < 0.02, "nothing selected: the timeline {own:?}");
    for (id, bars) in [(901u64, true), (902, false)] {
        r.s.click(Obj::Job(id), None);
        r.ready();
        let n = r.rect("viewer/program");
        assert!((n.w / n.h - 9.0 / 16.0).abs() < 0.02, "{n:?}\n{}", r.h.dump());
        // both jobs have the size of the other: `ready` cannot tell the picture of this one from that of the one before, which stays
        // until this one is made (7 ms, 57 ms for the first of its kind)
        let t0 = Instant::now();
        let (top, mid) = loop {
            let px = r.h.pixels().unwrap();
            let w = r.h.pixel_size().0;
            let v = (at(&px, w, n.cx() as u32, n.y as u32 + 20), at(&px, w, n.cx() as u32, n.cy() as u32));
            if (v.0[0] < 40) == bars || t0.elapsed() > Duration::from_secs(5) {
                break v;
            }
            std::thread::sleep(Duration::from_millis(3));
            r.step();
        };
        save(&mut r.h, &format!("deliver-{id}"));
        assert!(mid[0] > 60, "{mid:?}");
        assert_eq!(top[0] < 40, bars, "{id}: {top:?}");
    }
}
#[test]
fn no_timeline_is_one_quiet_line() {
    let mut r = Rig::new(Project::default(), 800.0, 500.0, 1.0);
    for _ in 0..4 {
        r.step();
    }
    let d = r.h.dump();
    assert!(d.contains("No timeline"), "{d}");
    assert!(!d.contains("timeline.new"), "the button is in the timeline:\n{d}");
}
#[test]
fn a_picture_that_cannot_be_made_is_said_once_and_quietly() {
    let (p, _) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    let pb = r.s.app.engine.playback.clone();
    // nothing can be drawn into this, however often and however large the viewer asks (a fault that passes is over with the next picture,
    // and after a jump the viewer asks for several: a draft, then the whole)
    let good = pb.view().fmt;
    pb.set_view(ViewSettings { fmt: pn_gpu::Fmt::RGBA8Uint, ..pb.view() });
    pb.seek(R.from_frame(12), false);
    let t0 = Instant::now();
    while pb.error().is_none() {
        assert!(t0.elapsed() < Duration::from_secs(20));
        r.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    r.step();
    let b = r.rect("banner");
    assert_eq!(b.h, 28.0);
    let colour = |r: &mut Rig| {
        let px = r.h.pixels().unwrap();
        let c = at(&px, r.h.pixel_size().0, b.r() as u32 - 8, b.y as u32 + 4);
        c[0].abs_diff(c[2])
    };
    assert!(colour(&mut r) > 8, "it is seen when it comes");
    let Rig { s, v, h, .. } = &mut r;
    for _ in 0..30 {
        h.step(0.1, &mut |ui| frame(s, v, ui));
    }
    assert_eq!(colour(&mut r), 0, "and then it is quiet");
    pb.set_view(ViewSettings { fmt: good, ..pb.view() });
    pb.seek(R.from_frame(20), false);
    r.ready();
    assert!(!r.has("banner"));
}
/// Two timelines; the job renders the one that is not open.
#[test]
fn a_job_of_another_timeline_says_so() {
    let (mut p, _) = project();
    let other = p.add_sequence(Sequence { name: "EP02".into(), rate: R, width: 1080, height: 1920, ..Default::default() });
    p.active_sequence = p.sequences.values().find(|q| q.name == "EP01").unwrap().id;
    p.queue.push(RenderJob { id: 901, sequence: other, ..Default::default() });
    p.queue.push(RenderJob { id: 902, sequence: p.active_sequence, ..Default::default() });
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.s.page = Page::Deliver;
    r.s.click(Obj::Job(901), None);
    r.ready();
    assert!(r.h.tree().find("elsewhere").is_some_and(|n| n.label.contains("EP02")), "{}", r.h.dump());
    let n = r.rect("viewer/program");
    assert!((n.w / n.h - 16.0 / 9.0).abs() < 0.02, "the open timeline as it is: {n:?}");
    r.s.click(Obj::Job(902), None);
    r.ready();
    assert!(!r.has("elsewhere"));
}
#[test]
fn what_cannot_be_read_is_said_beside_the_handles() {
    let p = still("unreadable", 640, 360, |_, _| [90, 90, 90], "srgb", "rec709", 100.0);
    let (clip, path) = (p.active().unwrap().video[0].clips[0].id, p.media.values().next().unwrap().path.clone());
    // not missing, but no picture any more
    std::fs::write(&path, b"this is no picture").unwrap();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.s.click(Obj::Clip(clip), None);
    let t = Instant::now();
    while !r.has("damaged") {
        assert!(t.elapsed() < Duration::from_secs(60), "{}", r.h.dump());
        r.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    r.step();
    let n = r.h.tree().find("damaged").unwrap();
    assert!(n.label.contains("Cannot be read here") && n.label.contains("unreadable"), "{}", n.label);
    save(&mut r.h, "unreadable");
    let plate = r.rect("damaged");
    for h in ["topLeft", "top", "topRight", "rotate", "left", "right", "anchor"] {
        let k = r.rect(&format!("transform/{h}"));
        assert!(!plate.overlaps(&k), "{h}: {k:?} {plate:?}");
    }
}
/// (mean difference in codes, pixels that differ by more than 24 codes)
fn golden_distance(px: &[u8], want: &pn_media::Image) -> (f64, usize) {
    let n = want.px.len();
    let d = px.chunks_exact(4).zip(&want.px).map(|(a, b)| (0..3).map(|i| (a[i] as f32 - b[i] * 255.0).abs()).fold(0.0, f32::max));
    d.fold((0.0, 0), |(s, far), d| (s + d as f64 / n as f64, far + (d > 24.0) as usize))
}
/// A letter's edge may move by a shade, nothing may come, go or move.
fn golden_same((mean, far): (f64, usize), n: usize) -> bool {
    mean < 0.35 && far * 2000 < n
}
/// The store of golden pictures with a fault in the picture: a mark that came, the whole moved by one pixel, a shade of grey everywhere.
#[test]
fn a_golden_picture_notices_a_change() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for name in ["viewer-fit", "viewer-actual", "viewer-actual2x"] {
        let want = pn_media::load_image(&dir.join(format!("{name}.png"))).unwrap();
        let (w, h) = (want.w as usize, want.h as usize);
        let px: Vec<u8> = want.px.iter().flat_map(|c| [0, 1, 2, 3].map(|i| (c[i] * 255.0).round().clamp(0.0, 255.0) as u8)).collect();
        let seen = |px: &[u8]| !golden_same(golden_distance(px, &want), w * h);
        assert!(!seen(&px), "{name}: the same picture");
        let mut mark = px.clone();
        let side = ((w * h) as f64 / 2000.0).sqrt() as usize + 2;
        for y in 0..side {
            for x in 0..side {
                let o = (y + h / 2) * w * 4 + (x + w / 2) * 4;
                (0..3).for_each(|i| mark[o + i] = mark[o + i].wrapping_add(128));
            }
        }
        assert!(seen(&mark), "{name}: a mark of {side} x {side}");
        let moved: Vec<u8> = (0..h).flat_map(|y| (0..w).map(move |x| (y, x.saturating_sub(1)))).flat_map(|(y, x)| px[(y * w + x) * 4..][..4].to_vec()).collect();
        assert!(seen(&moved), "{name}: moved by a pixel");
        let shade: Vec<u8> = px.iter().enumerate().map(|(i, v)| if i % 4 < 3 { v.saturating_add(1) } else { *v }).collect();
        assert!(seen(&shade), "{name}: a shade lighter");
    }
}
/// Golden pictures of the viewer: what it shows and how it says it (header, resolution and zoom, picture, bars, transport), fitted and at
/// 100 %. The picture is unlike itself mirrored, turned or shifted. Made on the reference machine; `POUNCE_BLESS=1` makes them again, and
/// then somebody looks at them.
#[test]
fn the_viewer_looks_as_it_did() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    std::fs::create_dir_all(&dir).unwrap();
    let bless = std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1");
    // a corner of each colour, lines of one pixel, a ramp, a diagonal
    let card = |x: u32, y: u32| -> [u8; 3] {
        let corner = |c: [u8; 3]| Some(c);
        let c = match (x < 40, x >= 280, y < 40, y >= 140) {
            (true, _, true, _) => corner([220, 30, 30]),
            (_, true, true, _) => corner([30, 200, 30]),
            (true, _, _, true) => corner([40, 60, 230]),
            (_, true, _, true) => corner([240, 240, 240]),
            _ => None,
        };
        if let Some(c) = c {
            return c;
        }
        if x == 160 || y == 90 || x * 9 == y * 16 + 360 {
            return [250, 250, 60];
        }
        let v = (x * 200 / 319 + 20) as u8;
        [v, v, v]
    };
    let mut all: Vec<Vec<u8>> = vec![];
    for (name, scale) in [("fit", 1.0f32), ("actual", 1.0), ("actual2x", 2.0)] {
        let p = still("golden", 320, 180, card, "srgb", "srgb", 100.0);
        let mut r = Rig::new(p, 640.0, 420.0, scale);
        r.ready();
        if name != "fit" {
            r.run("mouse 320 200\nkey alt+z");
            r.ready();
            let b = r.rect("viewer/program");
            assert_eq!((b.w * scale, b.h * scale), (320.0, 180.0), "{name}: {b:?}");
        }
        r.h.event(pn_ui::prelude::Event::MouseLeave);
        for _ in 0..30 {
            r.step();
        }
        // the first picture of a renderer may be drawn while its pipelines are still made (322 ms and 5566 pixels once): it is not the one
        // at rest
        let _ = r.h.pixels().unwrap();
        let mut px = r.h.pixels().unwrap();
        let (w, h) = r.h.pixel_size();
        let file = dir.join(format!("viewer-{name}.png"));
        if bless {
            let i = pn_media::Image { w, h, px: px.chunks_exact(4).map(|c| [c[0], c[1], c[2], 255].map(|v| v as f32 / 255.0)).collect(), color_space: "srgb".into() };
            pn_media::save_image(&file, &i, pn_media::ImageFormat::Png8, 1.0).unwrap();
        }
        let want = pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display()));
        assert_eq!((want.w, want.h), (w, h), "{name}");
        let n = (w * h) as usize;
        let off = |px: &[u8]| golden_distance(px, &want);
        let same = |d: (f64, usize)| golden_same(d, n);
        let t0 = Instant::now();
        while !same(off(&px)) && t0.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
            r.step();
            px = r.h.pixels().unwrap();
        }
        save(&mut r.h, &format!("golden-{name}"));
        let (mean, far) = off(&px);
        assert!(same((mean, far)), "{name}: {far} of {n} pixels differ, {mean:.3} on average");
        all.push(px);
    }
    assert!(all[0] != all[1], "fitted and at 100 % are two pictures");
}
// ------------------------------------------------------------------ rich text in the picture
fn red() -> TextRun {
    TextRun { color: Some([1.0, 0.0, 0.0, 1.0]), ..TextRun::default() }
}
fn opened(text: &str, runs: Vec<TextRun>, vertical: bool) -> (Rig, Id) {
    let (mut p, _, id) = titled(text);
    let q = p.active_sequence;
    let c = p.clip_mut(q, id).unwrap();
    c.runs = runs;
    if vertical {
        c.gen_params.set(schemas::title(), "direction", [1.0, 0.0, 0.0, 0.0], None).unwrap();
    }
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.s.click(Obj::Clip(id), None);
    r.ready();
    r.run("command object.open");
    r.step();
    r.step();
    (r, id)
}
fn event(r: &mut Rig, e: pn_ui::core::Event) {
    let Rig { s, v, h, .. } = r;
    h.event(e);
    h.step(1.0 / 60.0, &mut |ui| frame(s, v, ui));
    r.step();
}
fn look(r: &Rig, id: Id, at: u32) -> Option<[f32; 4]> {
    rich::look_at(&r.clip(id).runs, at).color
}
/// A title is written with an input method: what is composed is in the picture, Escape ends the composition only, a word chosen replaces it, all of it
/// is one step of the history.
#[test]
fn chinese_is_typed_with_an_input_method() {
    use pn_ui::core::{Event, ImeEvent};
    let (mut r, id) = opened("光", vec![], false);
    let marked = |t: &str| Event::Ime(ImeEvent::Marked { text: t.into(), sel: t.len()..t.len(), replace: None });
    for t in ["s", "sh", "shi", "shi jian"] {
        event(&mut r, marked(t));
    }
    assert_eq!(text_of(&r, id), "光shi jian", "what is composed is seen");
    event(&mut r, Event::Ime(ImeEvent::Commit { text: "时间".into(), replace: None }));
    assert_eq!(text_of(&r, id), "光时间");
    event(&mut r, marked("de"));
    r.run("key escape");
    assert_eq!(text_of(&r, id), "光时间", "Escape takes the composition back");
    assert!(r.h.ui.editing_text(), "and stays in the text");
    event(&mut r, marked("bi"));
    event(&mut r, Event::Ime(ImeEvent::Commit { text: "笔".into(), replace: None }));
    r.run("key escape");
    r.step();
    assert_eq!(text_of(&r, id), "光时间笔");
    assert!(!r.h.ui.editing_text());
    assert!(r.s.app.engine.doc.undo());
    r.step();
    assert_eq!(text_of(&r, id), "光", "one step");
}
/// Typing at two ends of a text in one go leaves the looks in between with their characters.
#[test]
fn looks_stay_with_their_characters_while_typing() {
    let (mut r, id) = opened("abcdef", vec![TextRun { from: 2, to: 4, ..red() }], false);
    r.run("key cmd+down");
    keyed(&mut r, "X");
    r.run("key cmd+up");
    keyed(&mut r, "YZ");
    assert_eq!(text_of(&r, id), "YZabcdefX");
    let shown: Vec<bool> = (0..9).map(|i| look(&r, id, i).is_some()).collect();
    assert_eq!(shown, [false, false, false, false, true, true, false, false, false], "{:?}", r.clip(id).runs);
    r.run("key escape");
    r.step();
    assert!(r.s.app.engine.doc.undo());
    r.step();
    assert_eq!((text_of(&r, id).as_str(), r.clip(id).runs.len(), look(&r, id, 2).is_some()), ("abcdef", 1, true));
}
/// The last character that has a look of its own is deleted by hand: the text has none then, in the same step.
#[test]
fn the_last_look_goes_with_its_character() {
    let (mut r, id) = opened("abc", vec![TextRun { from: 2, to: 3, ..red() }], false);
    r.run("key cmd+down\nkey backspace");
    r.step();
    assert_eq!((text_of(&r, id).as_str(), r.clip(id).runs.len()), ("ab", 0), "{:?}", r.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>());
    r.run("key escape");
    r.step();
    assert!(r.s.app.engine.doc.undo());
    r.step();
    assert_eq!((text_of(&r, id).as_str(), r.clip(id).runs.len(), look(&r, id, 2).is_some()), ("abc", 1, true), "one step");
}
/// Copied characters bring their looks; text from elsewhere is plain.
#[test]
fn styled_text_is_pasted() {
    let (mut r, id) = opened("红字 plain", vec![TextRun { from: 0, to: 2, ..red() }], false);
    r.run("key cmd+a\nkey cmd+c\nkey cmd+down\nkey enter\nkey cmd+v");
    r.step();
    assert_eq!(text_of(&r, id), "红字 plain\n红字 plain");
    assert!(look(&r, id, 0).is_some() && look(&r, id, 9).is_some() && look(&r, id, 10).is_some() && look(&r, id, 11).is_none(), "{:?}", r.clip(id).runs);
    // cut and put somewhere else
    r.run("key cmd+up\nkey shift+right\nkey shift+right\nkey cmd+x\nkey cmd+down\nkey cmd+v");
    r.step();
    assert_eq!(text_of(&r, id), " plain\n红字 plain红字");
    let n = text_of(&r, id).chars().count() as u32;
    assert!(look(&r, id, n - 1).is_some() && look(&r, id, n - 2).is_some() && look(&r, id, n - 3).is_none() && look(&r, id, 0).is_none(), "{:?}", r.clip(id).runs);
    r.run("key escape");
    r.step();
    assert!(r.s.app.engine.doc.undo());
    r.step();
    assert_eq!((text_of(&r, id).as_str(), r.clip(id).runs.len()), ("红字 plain", 1));
}
/// In columns the arrow keys go where they point: down is the next character, left the next line.
#[test]
fn columns_are_typed_like_they_are_read() {
    let (mut r, id) = opened("春江\n花月", vec![], true);
    r.run("key cmd+up");
    keyed(&mut r, "1");
    r.run("key down");
    keyed(&mut r, "2");
    assert_eq!(text_of(&r, id), "1春2江\n花月");
    r.run("key left");
    keyed(&mut r, "3");
    let t = text_of(&r, id);
    assert!(t.starts_with("1春2江\n") && t.contains('3'), "left is the next line: {t}");
    // the caret lies across the column
    let b = pn_render::titles::measure(&r.seq(), &r.clip(id), Time::ZERO, 1920, 1080);
    let (p, q) = b.lines[0].caret(b.lines[0].start, b.vertical);
    assert!(b.vertical && (p.y - q.y).abs() < 1e-3 && q.x - p.x > 10.0);
    r.run("key escape");
}
/// What is selected in the picture is what the Inspector's characters section styles, also after the text is left.
#[test]
fn selected_characters_are_remembered() {
    let (mut r, id) = opened("光是时间", vec![], false);
    r.run("key cmd+up\nkey right\nkey shift+right\nkey shift+right");
    r.step();
    let k = pn_views::viewer::text::Chars::of(&r.s, id).unwrap();
    assert_eq!((k.from, k.to), (1, 3));
    r.run("key escape");
    r.step();
    assert_eq!(pn_views::viewer::text::Chars::of(&r.s, id), Some(k));
    r.s.app.call(&Ctx::none(), "title", json!({"op": "style", "clips": [format!("clip:{id}")], "chars": [k.from, k.to], "values": {"color": "#ff0000"}})).unwrap();
    r.step();
    assert!(look(&r, id, 1).is_some() && look(&r, id, 2).is_some() && look(&r, id, 0).is_none() && look(&r, id, 3).is_none());
    // a shorter text has no such part
    r.s.app.call(&Ctx::none(), "title", json!({"op": "set", "clips": [format!("clip:{id}")], "text": "光"})).unwrap();
    r.step();
    assert_eq!(pn_views::viewer::text::Chars::of(&r.s, id), None);
}
/// Safe areas are drawn on the picture where they belong, whatever its place and size (play-safe-guides), and belong to one viewer: with source and
/// timeline side by side each has its own, and the key is for the one that is driven.
#[test]
fn safe_areas_lie_on_the_picture_of_their_viewer() {
    for (w, ht, scale) in [(1000.0, 600.0, 2.0), (500.0, 620.0, 2.0)] {
        let (p, _) = project();
        let mut r = Rig::new(p, w, ht, scale);
        r.ready();
        r.h.mouse_move(-5.0, -5.0);
        r.ready();
        let before = r.h.pixels().unwrap();
        r.s.overlays.safe = true;
        for _ in 0..4 {
            r.step();
        }
        let after = r.h.pixels().unwrap();
        let (pw, ph) = r.h.pixel_size();
        let pic = r.rect("viewer/program");
        let [x0, y0, x1, y1] = [pic.x, pic.y, pic.r(), pic.b()].map(|v| (v * scale).round() as i64);
        let changed = |x: i64, y: i64| {
            let i = ((y * pw as i64 + x) * 4) as usize;
            (0..3).any(|c| before[i + c].abs_diff(after[i + c]) > 12)
        };
        // a column is drawn where a line goes down through it: most of its pixels inside of the frame of the area
        let down = |x: i64, a: i64, b: i64| (a + 4..b - 4).filter(|y| changed(x, *y)).count() as f64 / (b - a - 8) as f64;
        let across = |y: i64, a: i64, b: i64| (a + 4..b - 4).filter(|x| changed(*x, y)).count() as f64 / (b - a - 8) as f64;
        for k in [0.93f64, 0.90] {
            let m = (1.0 - k) / 2.0;
            let (l, t) = (x0 as f64 + m * (x1 - x0) as f64, y0 as f64 + m * (y1 - y0) as f64);
            let (rr, b) = (x1 as f64 - m * (x1 - x0) as f64, y1 as f64 - m * (y1 - y0) as f64);
            let (li, ti, ri, bi) = (l.round() as i64, t.round() as i64, rr.round() as i64, b.round() as i64);
            let best = |f: &dyn Fn(i64) -> f64, at: i64| (at - 2..=at + 2).map(f).fold(0.0, f64::max);
            for (what, got) in [("left", best(&|x| down(x, ti, bi), li)), ("right", best(&|x| down(x, ti, bi), ri)), ("top", best(&|y| across(y, li, ri), ti)), ("bottom", best(&|y| across(y, li, ri), bi))] {
                assert!(got > 0.9, "{w}x{ht}: the {what} line of {:.0} % is not where it belongs ({got:.2})", k * 100.0);
            }
        }
        // nothing outside of the picture but the badge in the header
        let outside = (y1 + 2..ph as i64).flat_map(|y| (0..pw as i64).map(move |x| (x, y))).filter(|(x, y)| changed(*x, *y)).count();
        assert_eq!(outside, 0, "{w}x{ht}: drawn below the picture");
    }
    // side by side
    let mut p = still("guides", 320, 180, |_, _| [120, 120, 120], "srgb", "srgb", 100.0);
    let m = p.media.values().next().unwrap().id;
    let clip = p.active().unwrap().video[0].clips[0].id;
    p.uuid = "guides".into();
    let mut r = Rig::new(p, 1400.0, 600.0, 1.0);
    r.ready();
    r.s.show_source(m);
    r.s.click(Obj::Media(m), None);
    r.s.toggles.beside = true;
    for _ in 0..40 {
        r.step();
        std::thread::sleep(Duration::from_millis(4));
    }
    let drawn = |r: &mut Rig| {
        let on = r.h.pixels().unwrap();
        let kept = r.s.overlays.clone();
        for o in [pn_views::Axis::Timeline, pn_views::Axis::Source] {
            *r.s.overlays.safe_of(o) = false;
            *r.s.overlays.guides_of(o) = false;
        }
        for _ in 0..3 {
            r.step();
        }
        let off = r.h.pixels().unwrap();
        r.s.overlays = kept;
        for _ in 0..3 {
            r.step();
        }
        let (pw, _) = r.h.pixel_size();
        ["viewer/source", "viewer/program"].map(|n| {
            let a = r.rect(n);
            let n = (a.y as i64 + 2..a.b() as i64 - 2).flat_map(|y| (a.x as i64 + 2..a.r() as i64 - 2).map(move |x| (x, y))).filter(|(x, y)| {
                let i = ((y * pw as i64 + x) * 4) as usize;
                (0..3).any(|c| on[i + c].abs_diff(off[i + c]) > 12)
            });
            n.count() > 200
        })
    };
    assert_eq!(drawn(&mut r), [false, false]);
    assert_eq!(r.s.axis(), pn_views::Axis::Source);
    r.run("key alt+1");
    assert_eq!(drawn(&mut r), [true, false], "the source is driven");
    assert!(r.has("viewer/safe"));
    r.s.click(Obj::Clip(clip), None);
    r.step();
    r.step();
    assert!(!r.has("viewer/safe"), "the badge is of the viewer that is driven");
    r.run("key alt+2");
    r.s.viewer.guides.thirds = true;
    for _ in 0..3 {
        r.step();
    }
    assert!(r.s.overlays.guides && !r.s.overlays.source_guides && r.s.overlays.source_safe && !r.s.overlays.safe);
    assert_eq!(drawn(&mut r), [true, true], "guides on the one, safe areas on the other");
    r.run("key alt+2");
    assert_eq!(drawn(&mut r), [true, false]);
    r.s.click(Obj::Media(m), None);
    r.step();
    r.run("key alt+1");
    assert_eq!(drawn(&mut r), [false, false]);
}
/// The bypass is held or tapped (play-bypass): while its key is down the picture is the one without grades, effects and compositions, and the one
/// before comes back with the key; a tap leaves it on until the next.
#[test]
fn the_bypass_is_held_or_tapped() {
    let (mut p, ids) = project();
    let s = p.active_sequence;
    pn_model::edit::mutate_grade(&mut p, s, ids[0], |g| g.nodes.iter_mut().find(|n| n.kind == NodeType::Corrector).unwrap().params.set_f(schemas::node(), "exposure", -2.0)).unwrap();
    let mut r = Rig::new(p, 800.0, 500.0, 1.0);
    r.ready();
    r.h.mouse_move(-5.0, -5.0);
    r.ready();
    // the middle of the picture as it is seen
    let seen = |r: &mut Rig| {
        r.ready();
        let (pw, _) = r.h.pixel_size();
        let (px, a) = (r.h.pixels().unwrap(), r.rect("viewer/program"));
        let i = (a.cy() as usize * pw as usize + a.cx() as usize) * 4;
        [px[i], px[i + 1], px[i + 2]]
    };
    let until = |r: &mut Rig, on: bool| {
        let t = Instant::now();
        while r.s.app.engine.playback.view().bypass != on {
            r.step();
            std::thread::sleep(Duration::from_millis(3));
            assert!(t.elapsed() < Duration::from_secs(30), "the view did not follow");
        }
        std::thread::sleep(Duration::from_millis(60));
        seen(r)
    };
    let graded = seen(&mut r);
    // held
    r.run("keydown p");
    for _ in 0..30 {
        r.step();
        std::thread::sleep(Duration::from_millis(16));
    }
    let bare = until(&mut r, true);
    assert!(bare[0] > graded[0] + 30, "{bare:?} without, {graded:?} with the grade");
    r.run("keyup p");
    assert_eq!(until(&mut r, false), graded, "with the key it comes back");
    // tapped
    r.run("key p");
    assert_eq!(until(&mut r, true), bare);
    for _ in 0..40 {
        r.step();
    }
    assert!(r.s.toggles.bypass, "a tap stays");
    r.run("key p");
    assert_eq!(until(&mut r, false), graded);
    // held while it is on: it is off as long as the key is down
    r.run("key p");
    until(&mut r, true);
    r.run("keydown p");
    for _ in 0..30 {
        r.step();
        std::thread::sleep(Duration::from_millis(16));
    }
    assert_eq!(until(&mut r, false), graded);
    r.run("keyup p");
    assert_eq!(until(&mut r, true), bare);
}

// ------------------------------------------------------------------ exact amounts (play-osc)
impl Rig {
    /// A handle pulled by so many points, in three moves; `mods` are held.
    #[track_caller]
    fn pull(&mut self, path: &str, by: Vec2, mods: &str) {
        let a = self.rect(path).center();
        self.pull_from(a, by, mods)
    }
    fn pull_from(&mut self, a: Vec2, by: Vec2, mods: &str) {
        let e = a + by;
        self.run(&format!("mods {mods}\nmouse {x} {y}\ndown {x} {y}\nmouse {} {}\nmouse {} {}\nmouse {ex} {ey}\nup {ex} {ey}\nmods", a.x + by.x * 0.4, a.y + by.y * 0.4, a.x + by.x * 0.8, a.y + by.y * 0.8, x = a.x, y = a.y, ex = e.x, ey = e.y));
        self.step();
        self.step();
    }
    fn set(&mut self, target: &str, v: serde_json::Value) {
        self.s.app.call(&Ctx::none(), "param_set", json!({"target": target, "values": v})).unwrap();
        self.ready();
    }
    /// Frame pixels of a point of the screen.
    fn k(&self) -> f32 {
        1920.0 / self.rect("viewer/program").w
    }
}
fn around(v: Vec2, deg: f32) -> Vec2 {
    let (s, c) = deg.to_radians().sin_cos();
    vec2(v.x * c - v.y * s, v.x * s + v.y * c)
}
#[track_caller]
fn same(got: &[f32], want: &[f32], tol: f32, what: &str) {
    assert!(got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() <= tol), "{what}: {got:?} instead of {want:?}");
}
/// Crop, counted in pixels of the clip before its transform: each side by itself, a corner all four about the middle; whatever size and angle the clip has.
#[test]
fn a_crop_is_pulled_by_exact_amounts() {
    for (scale, zoom, angle) in [(1.0, [1.0f32, 1.0], 0.0f32), (2.0, [0.5, 0.8], 0.0), (1.0, [0.6, 0.6], 90.0), (1.0, [0.7, 0.5], 30.0), (1.0, [-0.6, 0.6], 0.0)] {
        let (p, ids) = project();
        let mut r = Rig::new(p, 1000.0, 660.0, scale);
        r.ready();
        r.s.toggles.snap = false;
        let addr = format!("clip:{}", ids[0]);
        let was = [300.0f32, 240.0, 160.0, 120.0];
        r.set(&addr, json!({"crop": was, "zoom": zoom, "rotation": angle}));
        r.s.click(Obj::Clip(ids[0]), None);
        let choose = |r: &mut Rig| {
            r.s.choose(&format!("{addr}.crop"));
            r.ready();
        };
        choose(&mut r);
        let (k, doc) = (r.k(), r.s.app.engine.doc.clone());
        // left, right, top, bottom: pulled outwards and inwards along what is outwards on the screen
        for (i, (side, out)) in [("left", vec2(-1.0, 0.0)), ("right", vec2(1.0, 0.0)), ("top", vec2(0.0, -1.0)), ("bottom", vec2(0.0, 1.0))].into_iter().enumerate() {
            for d in [14.0f32, -11.0] {
                let what = format!("{side} by {d} at {scale}, {zoom:?}, {angle}°");
                r.pull(&format!("viewer/crop/{side}"), around(out, angle) * d, "");
                let mut want = was;
                // (the left of what is seen is the right of a clip that is mirrored)
                let i = if i < 2 && zoom[0] < 0.0 { 1 - i } else { i };
                want[i] -= d * k / if i < 2 { zoom[0].abs() } else { zoom[1].abs() };
                same(&r.video(ids[0], "crop"), &want, 0.6, &what);
                same(&r.video(ids[0], "position")[..2], &[0.0, 0.0], 0.0, &what);
                assert!(doc.undo());
                choose(&mut r);
            }
        }
        // a corner: the part that is left keeps its shape about its middle
        for c in ["topLeft", "topRight", "bottomRight", "bottomLeft"] {
            let (at, mid) = (r.rect(&format!("viewer/crop/{c}")).center(), r.rect("viewer/crop/body").center());
            let arm = at - mid;
            let by = vec2(arm.x.signum() * -13.0, arm.y.signum() * -6.0);
            let f = 1.0 + (by.x * arm.x + by.y * arm.y) / (arm.x * arm.x + arm.y * arm.y);
            r.pull(&format!("viewer/crop/{c}"), by, "");
            let (w, h) = (1920.0 - was[0] - was[1], 1080.0 - was[2] - was[3]);
            let (gx, gy) = (w * (1.0 - f) * 0.5, h * (1.0 - f) * 0.5);
            same(&r.video(ids[0], "crop"), &[was[0] + gx, was[1] + gx, was[2] + gy, was[3] + gy], 1.5, &format!("{c} at {scale}, {zoom:?}, {angle}°"));
            assert!(doc.undo());
            choose(&mut r);
        }
    }
}
/// A title's box: its place by the travel of the hand in parts of the frame, its size by how much further out the corner is, its width by the side, its
/// angle about its place.
#[test]
fn a_title_is_pulled_by_exact_amounts() {
    for scale in [1.0, 2.0] {
        let (p, _) = project();
        let app = App::new(Engine::with(Document::new(p)));
        let t = app.call(&Ctx::none(), "title", json!({"op": "add", "text": "Hello there", "at": "0", "dur": "2s", "values": {"size": 120}})).unwrap().json;
        let id: Id = t["clip"].as_str().and_then(|c| c[5..].parse().ok()).unwrap_or_else(|| panic!("{t}"));
        let mut r = Rig::new((*app.engine.doc.snapshot()).clone(), 1000.0, 660.0, scale);
        r.ready();
        r.s.toggles.snap = false;
        r.s.click(Obj::Clip(id), None);
        r.s.choose(&format!("title:{id}"));
        r.ready();
        let get = |r: &Rig, p: &str| {
            let (c, s) = (r.clip(id), schemas::title());
            c.gen_params.get(s, s.find(p).unwrap(), Time::ZERO)
        };
        let (k, doc) = (r.k(), r.s.app.engine.doc.clone());
        let again = |r: &mut Rig| {
            assert!(doc.undo());
            r.s.choose(&format!("title:{id}"));
            r.ready();
        };
        let (pos, size) = (get(&r, "position"), get(&r, "size")[0]);
        // not on the words themselves, which take the caret: the rim of the box is its body too
        let b = r.rect("viewer/title/body");
        // (careful: a tenth, along the line that the hand takes)
        for (by, mods, goes) in [(vec2(31.0, -17.0), "", vec2(31.0, -17.0)), (vec2(-25.0, 40.0), "shift", vec2(0.0, 4.0))] {
            r.pull_from(vec2(b.x + b.w * 0.25, b.cy()), by, mods);
            let now = get(&r, "position");
            same(&now[..2], &[pos[0] + goes.x * k / 1920.0, pos[1] + goes.y * k / 1080.0], 4e-4, &format!("moved {by:?} {mods}"));
            assert_eq!(get(&r, "size")[0], size);
            again(&mut r);
        }
        let mid = r.rect("viewer/title/anchor").center();
        for c in ["topLeft", "topRight", "bottomRight", "bottomLeft"] {
            let arm = r.rect(&format!("viewer/title/{c}")).center() - mid;
            let by = vec2(arm.x.signum() * 18.0, arm.y.signum() * 5.0);
            let f = 1.0 + (by.x * arm.x + by.y * arm.y) / (arm.x * arm.x + arm.y * arm.y);
            r.pull(&format!("viewer/title/{c}"), by, "");
            same(&[get(&r, "size")[0]], &[size * f], size * 0.004, c);
            same(&get(&r, "position")[..2], &pos[..2], 0.0, c);
            again(&mut r);
        }
        for (c, out) in [("right", 1.0f32), ("left", -1.0)] {
            let (at, l, rr) = (r.rect(&format!("viewer/title/{c}")).center(), r.rect("viewer/title/left").center().x, r.rect("viewer/title/right").center().x);
            let d = 22.0 * out;
            let f = 1.0 + d / (at.x - mid.x);
            r.pull(&format!("viewer/title/{c}"), vec2(d, 0.0), "");
            same(&[get(&r, "max_width")[0]], &[(rr - l) * f * k / 1920.0], 3e-3, c);
            assert_eq!(get(&r, "size")[0], size, "{c}");
            again(&mut r);
        }
        let hand = r.rect("viewer/title/rotate").center();
        let by = vec2(60.0, 35.0);
        let angle = |v: Vec2| v.y.atan2(v.x).to_degrees();
        r.pull("viewer/title/rotate", by, "");
        same(&[r.video(id, "rotation")[0]], &[angle(hand + by - mid) - angle(hand - mid)], 0.6, "turned");
        let now = r.rect("viewer/title/anchor").center();
        assert!((now - mid).len() < 0.8, "about its own place: {now:?} {mid:?}");
        again(&mut r);
    }
}
/// Effects: every point of every effect is pulled by itself and by as much as the hand; a pin's corners, a shape's middle, side and angle.
#[test]
fn the_points_of_effects_are_pulled_by_exact_amounts() {
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    r.s.toggles.snap = false;
    let (addr, doc) = (format!("clip:{}", ids[0]), r.s.app.engine.doc.clone());
    let (mut points, mut pins, mut shapes) = (0, 0, 0);
    let by = [vec2(24.0, -13.0), vec2(-19.0, 22.0)];
    for sc in schemas::VIDEO_FX {
        let place = |d: &ParamDef| d.ty == ParamType::Vec2 && d.unit.is_empty() && d.smin >= -0.01 && d.smax <= 1.01 && (0.0..=1.0).contains(&d.def[0]) && (0.0..=1.0).contains(&d.def[1]) && !["size", "scale", "amount"].contains(&d.id);
        let shaped = ["size", "center"].iter().all(|i| sc.def(i).is_some_and(|d| d.ty == ParamType::Vec2)) && sc.def("shape").is_some();
        if sc.id != "corner_pin" && !shaped && !sc.defs.iter().any(place) {
            continue;
        }
        let o = r.s.app.call(&Ctx::none(), "fx", json!({"op": "add", "target": addr, "type": sc.id})).unwrap().json;
        let fx: Id = r.clip(ids[0]).fx[0].id;
        let _ = o;
        let choose = |r: &mut Rig| {
            r.s.click(Obj::Clip(ids[0]), None);
            r.s.choose(&format!("fx:{fx}"));
            r.ready();
        };
        // a pin lies on where it is put until it is moved, and what is pulled then is where it is put: apart from each other both are pulled by themselves
        if sc.id == "pin_warp" {
            choose(&mut r);
            r.pull("viewer/to1", vec2(30.0, 0.0), "");
            let v = |id: &str| r.clip(ids[0]).fx[0].params.value(sc, id, Time::ZERO);
            assert!(v("to1")[0] > 0.26 && v("from1")[0] == 0.25, "{:?} {:?}", v("to1"), v("from1"));
            let apart: serde_json::Map<String, serde_json::Value> = sc.defs.iter().filter(|d| d.id.starts_with("to")).map(|d| (d.id.to_string(), json!([d.def[0] + 0.07, d.def[1] + 0.06]))).collect();
            r.s.app.call(&Ctx::none(), "param_set", json!({"target": format!("fx:{fx}"), "values": apart})).unwrap();
        }
        // lights that are off have no points
        if sc.id == "relight" {
            choose(&mut r);
            assert!(r.has("viewer/at1") && !r.has("viewer/at2") && !r.has("viewer/at3"));
            r.s.app.call(&Ctx::none(), "param_set", json!({"target": format!("fx:{fx}"), "values": {"type2": "spot", "type3": "point"}})).unwrap();
        }
        choose(&mut r);
        let all = |r: &Rig| -> Vec<(&'static str, [f32; 4])> {
            let c = r.clip(ids[0]);
            sc.defs.iter().enumerate().filter(|(_, d)| d.ty.comps() > 0).map(|(i, d)| (d.id, c.fx[0].params.get(sc, i, Time::ZERO))).collect()
        };
        let before = all(&r);
        let of = |v: &[(&'static str, [f32; 4])], id: &str| v.iter().find(|x| x.0 == id).unwrap().1;
        let (k, pic) = (r.k(), r.rect("viewer/program"));
        let part = |v: Vec2| vec2(v.x / pic.w, v.y / pic.h);
        let _ = k;
        // what was pulled changed as it should and nothing else did
        let mut check = |r: &mut Rig, id: &str, want: [f32; 2], tol: f32, what: &str| {
            let now = all(r);
            for (x, y) in before.iter().zip(&now) {
                if x.0 == id {
                    same(&y.1[..2], &want, tol, &format!("{} {id} {what}", sc.id))
                } else {
                    assert_eq!(x, y, "{} {what}: only {id}", sc.id);
                }
            }
            assert!(doc.undo());
            choose(r);
        };
        if sc.id == "corner_pin" {
            for (id, h) in [("top_left", "topLeft"), ("top_right", "topRight"), ("bottom_right", "bottomRight"), ("bottom_left", "bottomLeft")] {
                for d in [vec2(30.0, 18.0), vec2(-12.0, -9.0)] {
                    // into the picture, where there is room for the hand
                    let v = of(&before, id);
                    let d = vec2(if v[0] > 0.5 { -d.x } else { d.x }, if v[1] > 0.5 { -d.y } else { d.y });
                    r.pull(&format!("viewer/pin/{h}"), d, "");
                    let m = part(d);
                    check(&mut r, id, [v[0] + m.x, v[1] + m.y], 1.5e-3, "pulled");
                    pins += 1;
                }
            }
        } else if shaped {
            let (c, z) = (of(&before, "center"), of(&before, "size"));
            let mid = r.rect("viewer/shape/anchor").center();
            for d in by {
                r.pull_from(mid + vec2(pic.w * z[0] * 0.5, pic.h * z[1] * 0.4), d, "");
                let m = part(d);
                check(&mut r, "center", [c[0] + m.x, c[1] + m.y], 1.5e-3, "inside");
            }
            r.pull("viewer/shape/right", vec2(26.0, 0.0), "");
            check(&mut r, "size", [z[0] + 26.0 / pic.w, z[1]], 2e-3, "right side");
            r.pull("viewer/shape/top", vec2(0.0, 15.0), "");
            check(&mut r, "size", [z[0], z[1] - 15.0 / pic.h], 2e-3, "top side");
            if sc.def("rotation").is_some() {
                let hand = r.rect("viewer/shape/rotate").center();
                let angle = |v: Vec2| v.y.atan2(v.x).to_degrees();
                r.pull("viewer/shape/rotate", vec2(50.0, 30.0), "");
                let want = angle(hand + vec2(50.0, 30.0) - mid) - angle(hand - mid);
                check(&mut r, "rotation", [want, 0.0], 0.6, "turned");
            }
            shapes += 1;
        } else {
            for d in sc.defs.iter().filter(|d| place(d)) {
                let v = of(&before, d.id);
                let path = format!("viewer/{}", d.id);
                if !r.has(&path) {
                    panic!("{} has no point {}: {}", sc.id, d.id, r.h.dump())
                }
                for (by, mods, f) in [(by[0], "", 1.0), (by[1], "", 1.0), (by[1], "shift", 0.1)] {
                    // into the picture
                    let by = vec2(if v[0] > 0.7 { -by.x.abs() } else if v[0] < 0.3 { by.x.abs() } else { by.x }, if v[1] > 0.7 { -by.y.abs() } else if v[1] < 0.3 { by.y.abs() } else { by.y });
                    r.pull(&path, by, mods);
                    let m = part(by) * f;
                    check(&mut r, d.id, [v[0] + m.x, v[1] + m.y], 1.5e-3, &format!("by {by:?} {mods}"));
                }
                points += 1;
            }
        }
        r.s.app.call(&Ctx::none(), "fx", json!({"op": "remove", "fx": format!("fx:{fx}")})).unwrap();
        r.ready();
    }
    assert!(points >= 6 && pins == 8 && shapes >= 1, "{points} points, {pins} pulls of a pin, {shapes} shapes");
}
/// A window that tracking has tilted (color-tracking): its handles stand where its mask is, and each goes with the hand.
#[test]
fn a_tilted_window_is_held_where_it_is_seen() {
    for (shape, values) in [
        ("linear", json!({"center": [0.5, 0.5], "size": [0.13, 0.17], "softness": [0, 0, 0, 0]})),
        ("circle", json!({"center": [0.5, 0.5], "size": [0.13, 0.17], "softness": [0, 0, 0, 0]})),
        ("polygon", json!({"softness": [0, 0, 0, 0]})),
    ] {
        let (p, ids) = project();
        let app = App::new(Engine::with(Document::new(p)));
        let mut a = json!({"op": "window_add", "clip": format!("clip:{}", ids[0]), "shape": shape, "values": values});
        if shape == "polygon" {
            a["points"] = json!([[0.38, 0.36], [0.62, 0.32], [0.6, 0.66], [0.4, 0.64]])
        }
        let w = app.call(&Ctx::none(), "grade_node", a).unwrap().json["window"].as_str().unwrap().to_string();
        app.call(&Ctx::none(), "param_set", json!({"target": w, "values": {"track_pos": [0.04, -0.02], "track_scale": 1.1, "track_rotation": 14, "track_shear": [0.15, -0.1], "track_persp": [0.8, -0.5]}})).unwrap();
        let mut r = Rig::new((*app.engine.doc.snapshot()).clone(), 1000.0, 660.0, 1.0);
        r.ready();
        r.s.toggles.snap = true;
        let g = r.clip(ids[0]).grade.clone().unwrap();
        let (n, id) = g.nodes.iter().find_map(|n| n.windows.first().map(|w| (n.id, w.id))).unwrap();
        let choose = |r: &mut Rig| {
            r.s.click(Obj::Clip(ids[0]), None);
            r.s.set_sub(Obj::Window(ids[0], n, id));
            r.ready();
        };
        choose(&mut r);
        let pic = r.rect("viewer/program");
        let mask = |r: &Rig, at: Vec2| {
            let q = r.s.app.engine.doc.snapshot().active().unwrap().clone();
            let o = pn_render::RenderOpts { key: Some((ids[0], n)), ..pn_render::RenderOpts::new(960, 540) };
            let img = pn_gpu::autorelease(|| r.s.app.engine.render_frame(&q, Time::ZERO, &o)).unwrap();
            let (x, y) = ((at.x - pic.x) / pic.w * 960.0, (at.y - pic.y) / pic.h * 540.0);
            img.px[(y.clamp(0.0, 539.0) as usize) * 960 + x.clamp(0.0, 959.0) as usize][0]
        };
        let key = format!("viewer/window.{id}");
        let handles: Vec<String> = match shape {
            "linear" => ["topLeft", "topRight", "bottomRight", "bottomLeft"].map(String::from).to_vec(),
            "circle" => ["top", "right", "bottom", "left"].map(String::from).to_vec(),
            _ => (0..4).map(|i| format!("point.{i}")).collect(),
        };
        let at = |r: &Rig, h: &str| r.rect(&format!("{key}/{h}")).center();
        let mid = handles.iter().fold(vec2(0.0, 0.0), |a, h| a + at(&r, h) * 0.25);
        // the mask begins at every one of them
        for h in &handles {
            let (p, out) = (at(&r, h), at(&r, h) - mid);
            let out = out * (5.0 / out.len());
            assert!(mask(&r, p - out) > 0.9 && mask(&r, p + out) < 0.1, "{shape} {h}: {p:?} {} {}", mask(&r, p - out), mask(&r, p + out));
        }
        let doc = r.s.app.engine.doc.clone();
        // and goes with the hand, out from the middle
        for h in &handles {
            let p = at(&r, h);
            let by = (p - mid) * (18.0 / (p - mid).len());
            let anchored = shape != "polygon";
            let c = if anchored { at(&r, "anchor") } else { mid };
            let by = if anchored { (p - c) * (18.0 / (p - c).len()) } else { by };
            r.pull(&format!("{key}/{h}"), by, "");
            let now = at(&r, h);
            // (an outline turns about the middle of its points, which goes along a little)
            let tol = if anchored { 0.8 } else { 3.0 };
            assert!((now - p - by).len() < tol, "{shape} {h}: {p:?} by {by:?} is at {now:?}");
            assert!(doc.undo());
            choose(&mut r);
        }
        // the whole of it
        if shape != "polygon" {
            let (p, by) = (at(&r, "anchor"), vec2(37.0, -21.0));
            let before: Vec<Vec2> = handles.iter().map(|h| at(&r, h)).collect();
            r.pull(&format!("{key}/anchor"), by, "");
            assert!((at(&r, "anchor") - p - by).len() < 0.8, "{shape}: {:?}", at(&r, "anchor") - p);
            for (h, b) in handles.iter().zip(before) {
                assert!((at(&r, h) - b - by).len() < 0.8, "{shape} {h}")
            }
            assert!(doc.undo());
            choose(&mut r);
            // turned on its plane: the hand stays on the handle's way
            let p = at(&r, "rotate");
            let by = vec2(14.0, 9.0);
            r.pull(&format!("{key}/rotate"), by, "");
            let now = at(&r, "rotate");
            let angle = |v: Vec2| { let c = at(&r, "anchor"); (v - c).y.atan2((v - c).x).to_degrees() };
            assert!((now - p).len() > 4.0 && (angle(now) - angle(p + by)).abs() < 1.0, "{shape}: {} {}", angle(now), angle(p + by));
        }
    }
}
/// With snapping on, what is pulled near the middle or the edge of the frame lands on it exactly; a point of an effect does with the key that steps.
#[test]
fn what_is_pulled_snaps_exactly() {
    let (p, ids) = project();
    let app = App::new(Engine::with(Document::new(p)));
    // (beside the moments of the first part: its box is something to snap to)
    let t = app.call(&Ctx::none(), "title", json!({"op": "add", "text": "Hello", "at": "60f", "dur": "1s", "values": {"size": 100}})).unwrap().json;
    let title: Id = t["clip"].as_str().and_then(|c| c[5..].parse().ok()).unwrap();
    let mut r = Rig::new((*app.engine.doc.snapshot()).clone(), 1000.0, 660.0, 1.0);
    r.ready();
    let addr = format!("clip:{}", ids[0]);
    r.set(&addr, json!({"zoom": [0.5, 0.5], "position": [200, 130]}));
    let (k, doc) = (r.k(), r.s.app.engine.doc.clone());
    for on in [true, false] {
        r.s.toggles.snap = on;
        r.s.sel.clear();
        r.s.click(Obj::Clip(ids[0]), None);
        r.s.choose(&addr);
        r.ready();
        // two points short of the middle
        let b = r.rect("viewer/transform/body");
        r.pull_from(vec2(b.x + b.w * 0.3, b.y + b.h * 0.3), vec2(-200.0 / k + 2.0, -130.0 / k + 2.0), "");
        let v = r.video(ids[0], "position");
        if on { same(&v[..2], &[0.0, 0.0], 0.0, "the middle of the frame") } else { same(&v[..2], &[2.0 * k, 2.0 * k], 1.0, "where it was let go") }
        assert!(doc.undo());
        // its left side to the left edge of the frame
        r.ready();
        r.s.choose(&addr);
        r.ready();
        let to = -(960.0 - 480.0) - 200.0;
        r.pull_from(vec2(b.x + b.w * 0.3, b.y + b.h * 0.3), vec2(to / k + 2.0, 30.0), "");
        let v = r.video(ids[0], "position");
        if on { same(&v[..1], &[-480.0], 0.05, "the left edge") } else { same(&v[..1], &[-480.0 + 2.0 * k], 1.0, "beside the left edge") }
        assert!(doc.undo());
        r.ready();
        // a title's place
        r.s.app.engine.playback.seek(R.from_frame(64), false);
        r.ready();
        let get = |r: &Rig| { let (c, s) = (r.clip(title), schemas::title()); c.gen_params.get(s, s.find("position").unwrap(), Time::ZERO) };
        let was = get(&r);
        r.s.app.call(&Ctx::none(), "param_set", json!({"target": format!("title:{title}"), "values": {"position": [0.3, 0.4]}})).unwrap();
        r.s.click(Obj::Clip(title), None);
        r.s.choose(&format!("title:{title}"));
        r.ready();
        let b = r.rect("viewer/title/body");
        let mid = r.rect("viewer/program").center();
        let by = mid - b.center() + vec2(2.0, 0.0);
        r.pull_from(vec2(b.x + b.w * 0.2, b.cy()), vec2(by.x, 11.0), "");
        let now = r.rect("viewer/title/body");
        assert_eq!((now.center().x - mid.x).abs() < 0.3, on, "its middle on that of the frame: {} {}", now.center().x, mid.x);
        assert!(doc.undo() && doc.undo());
        r.s.app.engine.playback.seek(Time::ZERO, false);
        r.ready();
        assert_eq!(get(&r), was);
    }
    // the point of an effect, with the key that steps; without it where it was let go
    r.s.app.call(&Ctx::none(), "fx", json!({"op": "add", "target": addr, "type": "radial_blur", "values": {"center": [0.3, 0.42]}})).unwrap();
    let fx = r.clip(ids[0]).fx[0].id;
    for (mods, steps) in [("cmd", true), ("", false)] {
        r.s.click(Obj::Clip(ids[0]), None);
        r.s.choose(&format!("fx:{fx}"));
        r.ready();
        let pic = r.rect("viewer/program");
        r.pull("viewer/center", vec2(0.2 * pic.w - 7.0, 0.08 * pic.h + 5.0), mods);
        let v = r.clip(ids[0]).fx[0].params.value(schemas::video_fx("radial_blur").unwrap(), "center", Time::ZERO);
        if steps { same(&v[..2], &[0.5, 0.5], 0.0, "on the middle") } else { same(&v[..2], &[0.5 - 7.0 / pic.w, 0.5 + 5.0 / pic.h], 1.5e-3, "where it was let go") }
        assert!(doc.undo());
        r.ready();
    }
}
/// Compared with the picture without the subject's node: what that node does is the difference, and nothing else.
#[test]
fn a_node_is_compared_with_the_picture_without_it() {
    let differs = |exposure: f32| {
        let (mut p, _) = project();
        let id = p.active_sequence;
        let c = p.seq(id).unwrap().video[0].clips[0].id;
        p.clip_mut(id, c).unwrap().gen_params.set(schemas::generator("solid").unwrap(), "color", [0.3, 0.25, 0.2, 1.0], None).unwrap();
        // the node before it changes the picture as well: it is on both sides
        let (first, last) = (p.new_id(), p.new_id());
        let node = |id: Id, input: Id, e: f32| {
            let mut n = Node { id, inputs: vec![input], ..Default::default() };
            n.params.set_f(schemas::node(), "exposure", e).unwrap();
            n
        };
        p.clip_mut(id, c).unwrap().grade = Some(Arc::new(Grade { nodes: vec![node(first, 0, 0.5), node(last, first, exposure)], output: last, ..Default::default() }));
        let mut r = Rig::new(p, 800.0, 560.0, 1.0);
        r.ready();
        r.s.viewer.reference = Reference::Node;
        r.s.viewer.set_wipe(Wipe::Difference);
        r.s.toggles.compare = true;
        r.s.overlays.controls = false;
        for _ in 0..60 {
            r.step();
            std::thread::sleep(Duration::from_millis(4));
        }
        let b = r.rect("viewer/program");
        let px = r.h.pixels().unwrap();
        let v = at(&px, 800, b.cx() as u32, (b.cy() + 60.0) as u32);
        v.iter().take(3).copied().max().unwrap()
    };
    let (none, some) = (differs(0.0), differs(0.7));
    assert!(none <= 2 && some > 15, "{none} {some}");
}
/// While it plays the viewer says how many frames were dropped since playing began, in another colour while they are being dropped: the number of the
/// player itself, none when all is well, those of a GPU that stood still, and none again when it begins anew.
#[test]
fn dropped_frames_are_shown() {
    let (mut p, _) = project();
    let id = p.active_sequence;
    let c = p.seq(id).unwrap().video[0].clips[0].id;
    let second = p.seq(id).unwrap().video[0].clips[1].id;
    edit::remove_clips(&mut p, id, &[second], false, false).unwrap();
    p.clip_mut(id, c).unwrap().dur = R.from_frame(2000);
    let mut r = Rig::new(p, 800.0, 560.0, 1.0);
    r.ready();
    assert!(!r.has("viewer/dropped"), "nothing is said of a picture that stands");
    let pb = r.s.app.engine.playback.clone();
    let play = |r: &mut Rig, secs: f64| {
        let t = Instant::now();
        while t.elapsed().as_secs_f64() < secs {
            r.step();
            std::thread::sleep(Duration::from_millis(4));
        }
    };
    let said = |r: &Rig| {
        let n = r.h.tree().find("viewer/dropped").unwrap_or_else(|| panic!("no indicator\n{}", r.h.dump()));
        (n.value.parse::<u64>().unwrap(), n.label.clone(), n.rect)
    };
    let colour = |r: &mut Rig| {
        let c = said(r).2;
        let px = r.h.pixels().unwrap();
        at(&px, 800, c.cx() as u32, c.cy() as u32)
    };
    let before = pb.stats().dropped;
    pb.play(1.0);
    play(&mut r, 0.6);
    let begun = said(&r).0;
    let now = pb.stats().dropped - before;
    assert!(begun <= now && now - begun <= 2, "the number of the player: {begun} of {now}");
    play(&mut r, 2.2);
    // (on a Mac that is busy with other things frames are dropped all the time)
    let calm = said(&r).0 == begun;
    let quiet = (said(&r).0, colour(&mut r));
    // the GPU stands still for a while: no picture comes out
    let hold = gpu().main.hold().unwrap();
    play(&mut r, 1.2);
    drop(hold);
    play(&mut r, 0.3);
    let (n, label, _) = said(&r);
    let late = colour(&mut r);
    assert!(n >= quiet.0 + 8, "{n} after {}", quiet.0);
    assert!(n <= pb.stats().dropped - before && label.contains(&format!("{n}")) && label.contains("Dropped"), "{n} {label} {}", pb.stats().dropped - before);
    assert!(!calm || late != quiet.1, "in another colour while they are dropped");
    // it comes to rest, and what was dropped stays said
    play(&mut r, 2.4);
    if calm && said(&r).0 == n {
        assert_eq!((said(&r).0, colour(&mut r)), (n, quiet.1));
    }
    pb.pause();
    play(&mut r, 0.1);
    assert!(!r.has("viewer/dropped"));
    pb.play(1.0);
    play(&mut r, 0.1);
    assert!(said(&r).0 < n, "counted from where it began: {}", said(&r).0);
    pb.pause();
}

/// play-speeds by hand: half speed and back, the ladder of speeds without stopping, a fast review whose speed is that of the clip it is in; what is shown of it.
#[test]
fn speeds_by_hand() {
    let (mut p, _) = project();
    let id = p.active_sequence;
    let c = p.seq(id).unwrap().video[0].clips[0].id;
    let second = p.seq(id).unwrap().video[0].clips[1].id;
    edit::remove_clips(&mut p, id, &[second], false, false).unwrap();
    p.clip_mut(id, c).unwrap().dur = R.from_frame(60 * 24);
    let seq = p.seq(id).unwrap().clone();
    let mut r = Rig::new(p, 1100.0, 620.0, 1.0);
    r.ready();
    let pb = r.s.app.engine.playback.clone();
    let reason = |r: &Rig, id: &str| r.h.ui.cmds.reason(id).unwrap_or_default().to_string();
    let shown = |r: &Rig| r.h.tree().find("viewer/transport/speed").map(|n| n.label.clone());
    assert!(reason(&r, "play.slower") == "Nothing plays" && reason(&r, "play.faster") == "Nothing plays");
    r.run("key shift+l");
    assert!(pb.state().playing && pb.state().speed == 0.5 && shown(&r).as_deref() == Some("0.5×"), "{:?}", shown(&r));
    r.run("key shift+l");
    assert!(!pb.state().playing);
    // forwards at another speed it goes on at half of it
    r.run("key l\nkey shift+l");
    assert!(pb.state().playing && pb.state().speed == 0.5);
    // the ladder, up and down, to its ends
    for v in [0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0] {
        assert_eq!(reason(&r, "play.faster"), "");
        r.run("command play.faster");
        assert!(pb.state().playing && pb.state().speed == v, "{v}: {}", pb.state().speed);
    }
    assert_eq!(reason(&r, "play.faster"), "There is no further speed");
    for v in [3.0, 2.0, 1.5, 1.25, 1.0, 0.75, 0.5, 0.25] {
        r.run("command play.slower");
        assert_eq!(pb.state().speed, v);
    }
    assert_eq!(reason(&r, "play.slower"), "There is no further speed");
    // shuttled at twice the speed it is at, the direction stays with it
    r.run("key l");
    assert_eq!(pb.state().speed, 0.5);
    r.run("key j\ncommand play.faster");
    assert_eq!(pb.state().speed, -1.25);
    r.run("key k");
    // fast review
    let want = pn_engine::review::stretches(&seq)[0].speed;
    assert!(want > 2.0);
    r.run("key ctrl+l");
    assert!(pb.state().review && pb.state().speed == want);
    let v = shown(&r).unwrap();
    assert!(v.starts_with("» ") && v.ends_with('×') && v == format!("» {want:.2}×"), "{v} of {want}");
    assert!(r.h.ui.cmds.is_on("play.review") && !r.h.ui.cmds.is_on("play.half"));
    r.run("key ctrl+l");
    assert!(!pb.state().playing && !pb.state().review);
}
// ------------------------------------------------------------------ tiles
/// Until every tile has its picture, and what stands in their middle on the screen, by the name of each.
fn tiles(r: &mut Rig) -> Vec<(String, [u8; 3], Rect)> {
    for _ in 0..40 {
        r.step();
        std::thread::sleep(Duration::from_millis(8));
    }
    let w = r.h.pixel_size().0;
    let px = r.h.pixels().unwrap();
    let v: Vec<(String, Rect)> = r.h.tree().nodes.iter().filter(|n| n.path.starts_with("viewer/tile.")).map(|n| (n.label.clone(), n.rect)).collect();
    v.into_iter().map(|(n, b)| (n, at(&px, w, b.cx() as u32, b.cy() as u32), b)).collect()
}
#[track_caller]
fn looks(a: [u8; 3], b: [u8; 3], what: &str) {
    assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3), "{what}: {a:?}, not {b:?}");
}
/// color-split-compare in the viewer: the target beside its versions, stills, the chosen clips, its neighbours and the reference, as a grid or as parts of one
/// picture; each tile is the frame of what it stands for, on the screen; what is in use is the live picture.
#[test]
fn tiles_stand_beside_each_other() {
    let (p, ids) = project();
    let (mut p, still) = with_still(p);
    let sq = p.active_sequence;
    // a third clip, and a second version of the first one that is much darker
    let c = solid(&mut p, 100, 40, [0.7, 0.2, 0.2, 1.0]);
    let third = c.id;
    let q = p.seq_mut(sq).unwrap();
    Arc::make_mut(&mut q.video[0]).clips.push(Arc::new(c));
    let mut r = Rig::new(p, 900.0, 640.0, 1.0);
    r.s.overlays.controls = false;
    r.s.click(Obj::Clip(ids[0]), None);
    r.ready();
    let middle = |r: &mut Rig| {
        let b = r.rect("viewer/program");
        let px = r.h.pixels().unwrap();
        at(&px, 900, b.cx() as u32, b.cy() as u32 - 40)
    };
    let one = middle(&mut r);
    let call = |r: &mut Rig, t: &str, a: serde_json::Value| drop(r.s.app.call(&Ctx::none(), t, a).unwrap());
    call(&mut r, "grade_version", json!({"op": "add", "clips": [format!("clip:{}", ids[0])], "name": "dark"}));
    call(&mut r, "param_set", json!({"target": format!("node:{}/1", ids[0]), "values": {"gain": [1.0, 1.0, 1.0, 0.4]}}));
    r.ready();
    let dark = middle(&mut r);
    assert!(dark[0] + 40 < one[0], "{one:?} {dark:?}");
    assert!(!r.has("viewer/tiles"));
    r.run("command viewer.tiles");
    let v = tiles(&mut r);
    assert_eq!(v.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["Version 1", "dark"], "{}", r.h.dump());
    looks(v[0].1, one, "the first version");
    looks(v[1].1, dark, "the one in use");
    assert!(v[0].2.w > 300.0 && v[0].2.r() < v[1].2.x, "beside each other");
    // the live picture follows what is changed, without a step of the others
    call(&mut r, "param_set", json!({"target": format!("node:{}/1", ids[0]), "values": {"gain": [1.0, 1.0, 1.0, 0.7]}}));
    let v = tiles(&mut r);
    looks(v[0].1, one, "the first version stays");
    assert!(v[1].1[0] > dark[0] + 15, "{:?} {dark:?}", v[1].1);
    // parts of one picture: each is its part of it
    let menu = |r: &mut Rig, item: &str| {
        r.run(&format!("rclick viewer/tiles\nclick {item}"));
    };
    menu(&mut r, "layout.parts");
    let v = tiles(&mut r);
    assert!((v[0].2.r() - v[1].2.x).abs() < 1.0 && (v[0].2.h - v[1].2.h).abs() < 0.5 && v[0].2.h > 350.0, "{v:?}");
    looks(v[0].1, one, "the left part");
    menu(&mut r, "layout.grid");
    // a double click puts a version in use, as one step
    let steps = r.s.app.engine.doc.position().0;
    r.run("dblclick viewer/tile.0");
    r.ready();
    assert!(r.clip(ids[0]).grade.as_ref().unwrap().name != "dark" && r.s.app.engine.doc.position().0 == steps + 1);
    let v = tiles(&mut r);
    looks(v[0].1, one, "in use now");
    assert!(r.h.tree().find("viewer/tile.0").unwrap().flags.has(pn_ui::prelude::Flags::CHECKED) && !r.h.tree().find("viewer/tile.1").unwrap().flags.has(pn_ui::prelude::Flags::CHECKED));
    // stills
    menu(&mut r, "with.stills");
    let v = tiles(&mut r);
    assert_eq!(v.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["clip 0", "grabbed"]);
    looks(v[0].1, one, "itself");
    looks(v[1].1, one, "the still of it");
    // the clips before and behind
    let colour = |r: &mut Rig, id: Id, t: i64| {
        let q = r.seq();
        let _ = id;
        let img = r.s.app.engine.render_frame(&q, R.from_frame(t), &pn_render::RenderOpts::new(64, 36)).unwrap();
        let c = img.px[18 * 64 + 32];
        [c[0], c[1], c[2]].map(|v| (v * 255.0).round() as u8)
    };
    r.s.click(Obj::Clip(ids[1]), None);
    menu(&mut r, "with.neighbours");
    let v = tiles(&mut r);
    assert_eq!(v.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["clip 0", "clip 60", "clip 100"]);
    save(&mut r.h, "tiles");
    let want = [colour(&mut r, ids[0], 30), colour(&mut r, ids[1], 80), colour(&mut r, third, 120)];
    let plain: Vec<[u8; 3]> = v.iter().map(|x| x.1).collect();
    // (the screen's own profile lies between: the three differ as the frames do)
    for (a, b) in [(0, 1), (1, 2), (0, 2)] {
        let d = |v: &[[u8; 3]]| v[a].iter().zip(v[b]).map(|(x, y)| *x as i32 - y as i32).map(i32::signum).collect::<Vec<_>>();
        assert_eq!(d(&plain), d(&want), "{plain:?} {want:?}");
    }
    // chosen ones; the one at the playhead is live
    r.s.sel = pn_ui::prelude::Selection::of([Obj::Clip(ids[0]), Obj::Clip(third)]);
    menu(&mut r, "with.clips");
    let v = tiles(&mut r);
    assert!(v.len() == 2 && v.iter().any(|x| x.0 == "clip 0") && v.iter().any(|x| x.0 == "clip 100"), "{v:?}");
    let of = |v: &[(String, [u8; 3], Rect)], n: &str| v.iter().find(|x| x.0 == n).unwrap().1;
    looks(of(&v, "clip 0"), plain[0], "chosen");
    looks(of(&v, "clip 100"), plain[2], "chosen too");
    r.s.sel = pn_ui::prelude::Selection::of([Obj::Clip(ids[0])]);
    r.step();
    r.step();
    assert!(r.h.tree().nodes.iter().any(|n| n.label == "Choose more clips to compare"), "{}", r.h.dump());
    // the reference is the one of the comparison
    menu(&mut r, "with.reference");
    call(&mut r, "grade_version", json!({"op": "select", "clips": [format!("clip:{}", ids[0])], "index": 1}));
    r.ready();
    let v = tiles(&mut r);
    assert_eq!(v[1].0, "Ungraded");
    looks(v[1].1, one, "without its grade");
    assert!(v[0].1[0] + 15 < one[0]);
    r.s.viewer.reference = Reference::Still(still);
    let v = tiles(&mut r);
    assert_eq!(v[1].0, "Still grabbed");
    looks(v[1].1, one, "the still");
    // a double click on a clip goes there
    menu(&mut r, "with.neighbours");
    r.run("dblclick viewer/tile.1");
    assert!(r.at() == 60 && r.s.sel.contains(&Obj::Clip(ids[1])), "{}", r.at());
    // compare and tiles: one of them
    r.run("key c");
    assert!(r.s.toggles.compare && !r.has("viewer/tile.0"));
    r.run("command viewer.tiles");
    assert!(!r.s.toggles.compare && r.has("viewer/tile.0"));
    r.run("command viewer.tiles");
    assert!(!r.has("viewer/tile.0") && r.has("viewer/program"));
    // agents
    let app = r.s.app.clone();
    assert!(app.call(&Ctx::none(), "ui_control", json!({"op": "split", "mode": "versions"})).err().unwrap().to_string().contains("window"));
}
/// color-lightbox in the viewer: a picture of every clip that the filter of Shots keeps, at the first, middle or last frame, over several pages.
#[test]
fn the_lightbox_shows_what_the_filter_keeps() {
    use pn_commands::strip::Filter;
    let mut p = Project::default();
    let n = 30;
    let clips: Vec<Arc<Clip>> = (0..n).map(|i| Arc::new(solid(&mut p, i * 20, 20, [0.02 * i as f32 + 0.1, 0.3, 0.3, 1.0]))).collect();
    let ids: Vec<Id> = clips.iter().map(|c| c.id).collect();
    let t = Track { id: p.new_id(), target: true, clips, ..Default::default() };
    p.add_sequence(Sequence { name: "EP01".into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
    let mut r = Rig::new(p, 900.0, 640.0, 1.0);
    r.s.overlays.controls = false;
    r.ready();
    for i in [3, 5] {
        r.s.app.call(&Ctx::none(), "param_set", json!({"target": format!("node:{}/1", ids[i]), "values": {"gain": [1.0, 1.0, 1.0, 0.5]}})).unwrap();
    }
    r.run("command viewer.lightbox");
    let v = tiles(&mut r);
    assert_eq!(v.len(), 25, "a page");
    save(&mut r.h, "lightbox");
    assert!(v[0].0.starts_with("1  ") && v[24].0.starts_with("25  "));
    assert!(v[8].1[0] > v[6].1[0] && v[6].1[0] > v[4].1[0], "each its own: {v:?}");
    assert!(v[5].1[1] + 20 < v[4].1[1], "with its grade");
    r.run("click viewer/tiles.next");
    let v = tiles(&mut r);
    assert!(v.len() == 5 && v[0].0.starts_with("26  "), "{v:?}");
    r.s.strip = Filter::Graded;
    let v = tiles(&mut r);
    assert_eq!(v.iter().map(|x| x.0.split(' ').next().unwrap()).collect::<Vec<_>>(), ["4", "6"]);
    r.run("click viewer/tile.1");
    assert!(r.s.sel.contains(&Obj::Clip(ids[5])));
    r.run("dblclick viewer/tile.1");
    assert_eq!(r.at(), 100);
    r.s.strip = Filter::Windows;
    r.step();
    r.step();
    assert!(!r.has("viewer/tile.0") && r.h.tree().nodes.iter().any(|n| n.path.ends_with("tiles.none") && n.label.contains("filter")), "{}", r.h.dump());
    // the frame: of a clip that is keyframed from black to white
    r.s.strip = Filter::Graded;
    let a = |t: i64, v: f32| json!({"op": "add", "target": format!("clip:{}", ids[3]), "param": "opacity", "at": format!("{t}f"), "value": v});
    r.s.app.call(&Ctx::none(), "keyframe", a(60, 0.0)).unwrap();
    r.s.app.call(&Ctx::none(), "keyframe", a(79, 100.0)).unwrap();
    let mut seen = vec![];
    for i in 0..3 {
        r.run(&format!("rclick viewer/tiles\nclick at.{i}"));
        seen.push(tiles(&mut r)[0].1[1]);
    }
    assert!(seen[0] < 8 && seen[1] > seen[0] + 10 && seen[2] > seen[1] + 10, "{seen:?}");
    r.run("command viewer.lightbox");
    assert!(!r.has("viewer/tile.0"));
}
/// A source of 100 frames on the source side, and the program of `project`.
fn with_source(p: &mut Project) -> Id {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join(format!("viewer-source-{}-{:?}.png", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
    std::fs::write(&path, png::encode_rgba(160, 90, &[40, 200, 90, 255].repeat(160 * 90))).unwrap();
    let app = App::new(Engine::new());
    let m = app.call(&Ctx::none(), "media_import", json!({"paths": [path]})).unwrap().json["imported"][0]["id"].as_str().unwrap().to_string();
    let id: Id = m.trim_start_matches("media:").parse().unwrap();
    let mut item = (*app.engine.doc.snapshot().media[&id].clone()).clone();
    item.id = p.new_id();
    let id = item.id;
    p.media.insert(id, Arc::new(item));
    id
}
/// play-marks: X marks what is chosen: one clip; several, from the start of the first to the end of the last, whatever lies between them; in the source viewer the
/// whole source. One step each.
#[test]
fn marks_around_what_is_chosen() {
    let (mut p, ids) = project();
    let far = solid(&mut p, 150, 30, [0.2, 0.2, 0.9, 1.0]);
    let far_id = far.id;
    let id = p.active_sequence;
    Arc::make_mut(&mut p.seq_mut(id).unwrap().video[0]).clips.push(Arc::new(far));
    let m = with_source(&mut p);
    let mut r = Rig::new(p, 1000.0, 600.0, 1.0);
    r.ready();
    let of = |r: &Rig| marks(&r.s, Axis::Timeline);
    let span = |a: i64, b: i64| (Some(R.from_frame(a)), Some(R.from_frame(b)));
    let steps = |r: &Rig| r.s.app.engine.doc.position().0;
    // the playhead is in the first clip all the time: what is chosen counts
    for (chosen, want) in [(vec![ids[1]], span(60, 100)), (vec![far_id], span(150, 180)), (vec![ids[1], far_id], span(60, 180)), (vec![far_id, ids[0]], span(0, 180)), (vec![ids[0], ids[1]], span(0, 100))] {
        r.s.click(Obj::Clip(chosen[0]), None);
        for c in &chosen[1..] {
            r.s.sel.add(Obj::Clip(*c));
            r.s.held = true;
        }
        r.step();
        let n = steps(&r);
        r.run("key x");
        assert_eq!((of(&r), steps(&r)), (want, n + 1), "{chosen:?}");
        let there = serde_json::to_string(&*r.s.app.engine.doc.snapshot()).unwrap();
        assert!(r.s.app.engine.doc.undo());
        // as the command
        let q = |t: Option<Time>| format!("{}f", R.to_frame(t.unwrap()));
        r.s.app.call(&Ctx::none(), "timeline", json!({"op": "set_range", "in": q(want.0), "out": q(want.1)})).unwrap();
        assert_eq!(serde_json::to_string(&*r.s.app.engine.doc.snapshot()).unwrap(), there, "{chosen:?}: as the command");
        assert!(r.s.app.engine.doc.undo());
        r.step();
        assert_eq!(of(&r), (None, None));
    }
    // the source: all of it
    r.s.show_source(m);
    r.s.click(Obj::Media(m), None);
    for _ in 0..4 {
        r.step();
    }
    assert_eq!(r.s.axis(), Axis::Source);
    let all = r.s.app.engine.source.sequence().unwrap().duration();
    r.run("key x");
    assert_eq!((marks(&r.s, Axis::Source), of(&r)), ((Some(Time::ZERO), Some(all)), (None, None)), "the source is marked, not the timeline");
    let i = r.s.app.engine.doc.snapshot().media[&m].clone();
    assert_eq!((i.mark_in, i.mark_out), (Some(Time::ZERO), Some(all)), "in the project");
}
/// Every text drawn in a rectangle.
fn texts(r: &mut Rig, path: &str) -> Vec<String> {
    let a = r.rect(path);
    let Rig { s, v, h, cinema, .. } = r;
    let cinema = *cinema;
    let t = h.texts_drawn(&mut |ui| frame_of(s, v, ui, cinema));
    t.into_iter().filter(|d| a.contains(d.rect.center()) && d.visible.w > 1.0).map(|d| d.text).collect()
}
/// play-timecode: the transport says the timecode of the playhead from where the timeline starts, in drop frame with its separators and without the numbers that it
/// leaves out; as frames, feet and frames, seconds or on the clock when that is chosen in its menu.
#[test]
fn the_transport_says_the_timecode() {
    let ntsc = FrameRate::new(30000, 1001);
    let shown = |r: &mut Rig, t: Time| {
        r.s.app.engine.playback.seek(t, false);
        r.step();
        r.step();
        let v = r.h.tree().find("viewer/transport/timecode").unwrap().value.clone();
        assert_eq!(texts(r, "viewer/transport/timecode"), [v.clone()], "what is drawn is what is said");
        v
    };
    for (rate, drop, start, frames) in [
        (R, false, 0, vec![(0, "00:00:00:00"), (99, "00:00:03:24")]),
        (R, false, 90_000, vec![(0, "01:00:00:00"), (37, "01:00:01:12")]),
        (FrameRate::new(24, 1), false, 24 * 3600 * 10, vec![(25, "10:00:01:01")]),
        (ntsc, true, 0, vec![(0, "00:00:00;00"), (1799, "00:00:59;29"), (1800, "00:01:00;02"), (17_981, "00:09:59;29"), (17_982, "00:10:00;00")]),
        (ntsc, true, 107_892, vec![(0, "01:00:00;00"), (1800, "01:01:00;02")]),
        (ntsc, false, 0, vec![(1800, "00:01:00:00")]),
    ] {
        let (mut p, _) = project();
        let id = p.active_sequence;
        let q = p.seq_mut(id).unwrap();
        (q.rate, q.drop_frame, q.start_tc) = (rate, drop, rate.from_frame(start));
        let mut long = (*q.video[0].clips[0]).clone();
        (long.start, long.dur) = (Time::ZERO, rate.from_frame(20_000));
        Arc::make_mut(&mut q.video[0]).clips = vec![Arc::new(long)];
        let mut r = Rig::new(p, 1000.0, 600.0, 1.0);
        for _ in 0..6 {
            r.step();
        }
        for (f, want) in frames {
            assert_eq!(shown(&mut r, rate.from_frame(f)), want, "frame {f} at {rate:?}, drop {drop}, from {start}");
        }
    }
    // the other ways to say it, chosen in its menu; the value that a reader of the window hears stays the timecode
    let (p, _) = project();
    let mut r = Rig::new(p, 1000.0, 600.0, 1.0);
    r.ready();
    r.s.app.engine.playback.seek(R.from_frame(87), false);
    r.step();
    for (name, want) in [("Frames", "87"), ("Feet+frames", "5+07"), ("Seconds", "3.480"), ("Timecode", "00:00:03:12")] {
        r.run("rclick viewer/transport/timecode\nwait 0.3");
        r.run(&format!("click {name}\nwait 0.3"));
        r.run("mouse 5 5");
        assert_eq!(texts(&mut r, "viewer/transport/timecode"), [want], "{name}");
        // and typed in it
        if name == "Frames" {
            r.run("key =\ntype 41\nkey enter");
            assert_eq!((r.at(), texts(&mut r, "viewer/transport/timecode")), (41, vec!["41".to_string()]));
            r.s.app.engine.playback.seek(R.from_frame(87), false);
            r.step();
        }
    }
}
/// media-marks: the transport says how long the marked range of what it drives is: of the source with one mark, with both, with none; of the timeline likewise.
#[test]
fn the_length_of_the_marked_range_is_said() {
    let (mut p, _) = project();
    let m = with_source(&mut p);
    let mut r = Rig::new(p, 1000.0, 600.0, 1.0);
    r.ready();
    let said = |r: &mut Rig| {
        for _ in 0..3 {
            r.step();
        }
        let v = r.h.tree().find("viewer/transport/duration").unwrap().value.clone();
        assert_eq!(texts(r, "viewer/transport/duration"), [v.clone()], "what is drawn is what is said");
        v
    };
    assert_eq!(said(&mut r), "00:00:04:00", "the timeline");
    r.s.show_source(m);
    r.s.click(Obj::Media(m), None);
    let whole = said(&mut r);
    let q = r.s.app.engine.source.sequence().unwrap();
    assert_eq!(whole, q.rate.timecode(q.rate.to_frame_round(q.duration()), false));
    let n = q.rate.to_frame_round(q.duration());
    let tc = |f: i64| q.rate.timecode(f, false);
    for (i, o, want) in [(Some(20), None, n - 20), (None, Some(70), 70), (Some(20), Some(70), 50), (Some(20), Some(21), 1), (None, None, n)] {
        let v = |x: Option<i64>| x.map_or(json!(""), |f| json!(q.rate.from_frame(f).secs()));
        r.s.app.call(&Ctx::none(), "media_set", json!({"op": "mark", "ids": [format!("media:{m}")], "in": v(i), "out": v(o)})).unwrap();
        assert_eq!(said(&mut r), tc(want), "{i:?} to {o:?}");
    }
    // the timeline has its own
    r.s.app.call(&Ctx::none(), "media_set", json!({"op": "mark", "ids": [format!("media:{m}")], "in": 0.4, "out": 0.8})).unwrap();
    r.s.app.call(&Ctx::none(), "timeline", json!({"op": "set_range", "in": "30f", "out": "41f"})).unwrap();
    assert_eq!(said(&mut r), tc(10));
    let c = r.seq().video[0].clips[0].id;
    r.s.click(Obj::Clip(c), None);
    assert_eq!(said(&mut r), "00:00:00:11");
}
/// The project of `project`, ten minutes long.
fn long() -> Project {
    let (mut p, ids) = project();
    let id = p.active_sequence;
    edit::remove_clips(&mut p, id, &[ids[1]], false, false).unwrap();
    p.clip_mut(id, ids[0]).unwrap().dur = R.from_frame(25 * 600);
    p
}
/// play-transport: L plays and doubles up to 32 times, J backwards the same; the other one turns it round at its own speed; K stops. With K held a press of J or L is
/// one frame; one that stays down plays at a quarter until it is let go, and when K is let go first it goes on and doubles from there.
#[test]
fn shuttle_by_keys() {
    use pn_ui::prelude::{Event, Key, Mods};
    let mut r = Rig::new(long(), 1000.0, 600.0, 1.0);
    r.ready();
    let pb = r.s.app.engine.playback.clone();
    let middle = R.from_frame(25 * 300);
    let hold = |r: &mut Rig, c: char, down: bool| {
        let key = Key::Char(c);
        r.h.event(if down { Event::Key { key, mods: Mods::NONE, repeat: false } } else { Event::KeyUp { key, mods: Mods::NONE } });
        r.step();
    };
    let pass = |r: &mut Rig, secs: f64| for _ in 0..(secs * 60.0) as usize { r.step() };
    for (key, dir) in [("l", 1.0), ("j", -1.0)] {
        pb.seek(middle, false);
        for v in [1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 32.0, 32.0] {
            pb.seek(middle, false);
            r.run(&format!("key {key}"));
            assert_eq!((pb.is_playing(), pb.state().speed), (true, v * dir), "{key}");
        }
        // the other way: at its own speed
        pb.seek(middle, false);
        r.run(if dir > 0.0 { "key j" } else { "key l" });
        assert_eq!((pb.is_playing(), pb.state().speed), (true, -dir));
        r.run("key k");
        assert!(!pb.is_playing());
    }
    for (c, dir) in [('l', 1i64), ('j', -1)] {
        pb.seek(middle, false);
        r.step();
        hold(&mut r, 'k', true);
        // single frames
        for n in 1..=3 {
            hold(&mut r, c, true);
            hold(&mut r, c, false);
            assert_eq!((r.at(), pb.is_playing()), (25 * 300 + n * dir, false), "{c}, {n}");
        }
        // it stays down
        hold(&mut r, c, true);
        pass(&mut r, 0.3);
        assert_eq!((r.at(), pb.is_playing()), (25 * 300 + 4 * dir, false), "{c}: one frame at first");
        pass(&mut r, 0.3);
        assert_eq!((pb.is_playing(), pb.state().speed), (true, 0.25 * dir as f64), "{c} stays down");
        assert!(r.has("viewer/transport/speed"));
        hold(&mut r, c, false);
        assert!(!pb.is_playing(), "let go it stops");
        // K goes first
        hold(&mut r, c, true);
        pass(&mut r, 0.6);
        assert!(pb.is_playing());
        hold(&mut r, 'k', false);
        assert_eq!((pb.is_playing(), pb.state().speed), (true, 0.25 * dir as f64), "it goes on");
        hold(&mut r, c, false);
        assert!(pb.is_playing());
        for v in [0.5, 1.0, 2.0] {
            hold(&mut r, c, true);
            hold(&mut r, c, false);
            assert_eq!((pb.is_playing(), pb.state().speed), (true, v * dir as f64));
        }
        r.run("key k");
        assert!(!pb.is_playing());
    }
    // both keys together, or typed into a field: nothing
    hold(&mut r, 'k', true);
    hold(&mut r, 'l', true);
    hold(&mut r, 'j', true);
    pass(&mut r, 0.8);
    assert!(!pb.is_playing());
    for c in ['j', 'l', 'k'] {
        hold(&mut r, c, false);
    }
    assert!(!pb.is_playing());
    r.run("dblclick viewer/transport/timecode");
    hold(&mut r, 'k', true);
    hold(&mut r, 'l', true);
    pass(&mut r, 0.8);
    assert!(!pb.is_playing());
    hold(&mut r, 'l', false);
    hold(&mut r, 'k', false);
    r.run("key escape");
}
/// play-transport: ⌘ with the arrows is one second, whatever the rate, and ends at the first and the last frame.
#[test]
fn steps_of_a_second() {
    for (rate, second) in [(R, 25), (FrameRate::new(24_000, 1001), 24), (FrameRate::new(60, 1), 60)] {
        let mut p = long();
        let id = p.active_sequence;
        let q = p.seq_mut(id).unwrap();
        q.rate = rate;
        Arc::make_mut(&mut Arc::make_mut(&mut q.video[0]).clips[0]).dur = rate.from_frame(10 * second + 7);
        let mut r = Rig::new(p, 1000.0, 600.0, 1.0);
        for _ in 0..6 {
            r.step();
        }
        let pb = r.s.app.engine.playback.clone();
        let at = |r: &Rig| rate.to_frame(r.s.app.engine.playback.position());
        pb.seek(rate.from_frame(3), false);
        r.step();
        for (id, by_key, want) in [
            ("step.forwardStepped", "cmd+right", vec![second + 3, 2 * second + 3]),
            ("step.backStepped", "cmd+left", vec![second + 3, 3, 0, 0]),
        ] {
            for w in want {
                r.run(&format!("key {by_key}"));
                assert_eq!((at(&r), pb.is_playing()), (w, false), "{id} at {rate:?}");
            }
        }
        pb.seek(rate.from_frame(9 * second + 20), false);
        r.step();
        for w in [10 * second + 6, 10 * second + 6] {
            r.run("command step.forwardStepped");
            assert_eq!(at(&r), w, "the last frame");
        }
    }
}
/// play-transport: stopped with its return the playhead is where the playing began; played again it begins there, as it did then. Off while nothing was played.
#[test]
fn play_again_and_stop_and_return() {
    let mut r = Rig::new(long(), 1000.0, 600.0, 1.0);
    r.ready();
    let pb = r.s.app.engine.playback.clone();
    let reason = |r: &Rig, id: &str| r.h.ui.cmds.reason(id).unwrap_or_default().to_string();
    assert_eq!((reason(&r, "play.again"), reason(&r, "play.return")), ("Nothing was played yet".to_string(), "Nothing was played yet".to_string()));
    pb.seek(R.from_frame(200), false);
    r.step();
    let played = |r: &mut Rig| {
        let t0 = Instant::now();
        while r.at() < 204 {
            r.step();
            std::thread::sleep(Duration::from_millis(3));
            assert!(t0.elapsed() < Duration::from_secs(30));
        }
    };
    r.run("key space");
    played(&mut r);
    r.run("key shift+k");
    assert_eq!((r.at(), pb.is_playing()), (200, false), "stopped, and back");
    r.run("key ctrl+j");
    assert!(pb.is_playing() && pb.state().speed == 1.0);
    played(&mut r);
    r.run("key k");
    let here = r.at();
    assert!(here >= 204 && !pb.is_playing(), "K stays where it is");
    pb.seek(R.from_frame(3000), false);
    r.step();
    r.run("command play.again");
    assert!(pb.is_playing() && (200..260).contains(&r.at()), "{}", r.at());
    r.run("command play.return");
    assert_eq!((r.at(), pb.is_playing(), reason(&r, "play.again")), (200, false, String::new()));
}
/// Some frames, and until the viewers that are seen have the pictures of their places (beside a hundred other tests that takes longer).
#[track_caller]
fn settle(r: &mut Rig) {
    let t0 = Instant::now();
    let mut steps = 0;
    loop {
        r.step();
        std::thread::sleep(Duration::from_millis(5));
        steps += 1;
        let e = r.s.app.engine.clone();
        let behind: Vec<_> = [("viewer/source", &e.source), ("viewer/program", &e.playback)]
            .into_iter()
            .filter(|(path, _)| r.has(path))
            .map(|(path, pb)| (path, pb.sequence().map(|q| q.rate.to_frame(pb.position())), pb.current().map(|c| c.frame)))
            .filter(|(_, at, shown)| at != shown)
            .collect();
        if steps >= 40 && behind.is_empty() {
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(60), "pictures that never came: {behind:?}");
    }
    for _ in 0..3 {
        r.step();
    }
}
/// play-viewers: side by side the left one shows the source and the right one the program, each with its name and its timecode; each has its own playhead. In single
/// mode there is the one that is driven.
#[test]
fn two_viewers_stand_beside_each_other() {
    let (mut p, ids) = project();
    let m = with_source(&mut p);
    let mut r = Rig::new(p, 1400.0, 600.0, 1.0);
    r.s.overlays.controls = false;
    r.ready();
    r.s.show_source(m);
    r.s.click(Obj::Media(m), None);
    r.s.toggles.beside = true;
    r.s.app.engine.playback.seek(R.from_frame(70), false);
    let src = r.s.app.engine.source.clone();
    settle(&mut r);
    src.seek(src.sequence().unwrap().rate.from_frame(9), false);
    settle(&mut r);
    let colour = |r: &mut Rig, path: &str| {
        let b = r.rect(path);
        let px = r.h.pixels().unwrap();
        at(&px, r.h.pixel_size().0, b.cx() as u32, b.cy() as u32)
    };
    let (left, right) = (r.rect("viewer/source"), r.rect("viewer/program"));
    assert!(left.r() < right.x && left.r() < 700.0 && right.x > 700.0, "{left:?} {right:?}");
    let (a, b) = (colour(&mut r, "viewer/source"), colour(&mut r, "viewer/program"));
    assert!(a.iter().zip([40u8, 200, 90]).all(|(x, y)| x.abs_diff(y) <= 2), "the source: {a:?}");
    assert!(b[2] > b[0] + 30 && b[2] > b[1], "the second clip of the program: {b:?}");
    let caption = |r: &Rig, n: &str| r.h.tree().find(&format!("viewer/caption.{n}")).map(|x| (x.label.clone(), x.value.clone())).unwrap();
    let name = r.s.f.p.media[&m].name.clone();
    let tc = |f: i64| src.sequence().unwrap().rate.timecode(f, false);
    assert_eq!((caption(&r, "source"), caption(&r, "program")), ((name.clone(), tc(9)), ("EP01".to_string(), "00:00:02:20".to_string())));
    // each moves by itself
    src.seek(src.sequence().unwrap().rate.from_frame(33), false);
    settle(&mut r);
    assert_eq!((caption(&r, "source").1, caption(&r, "program").1), (tc(33), "00:00:02:20".to_string()));
    r.s.app.engine.playback.seek(R.from_frame(5), false);
    settle(&mut r);
    assert_eq!((caption(&r, "source").1, caption(&r, "program").1), (tc(33), "00:00:00:05".to_string()));
    assert!(colour(&mut r, "viewer/program") != b, "the first clip of the program");
    assert_eq!(colour(&mut r, "viewer/source"), a);
    // single mode
    r.run("command viewer.beside");
    settle(&mut r);
    assert!(r.has("viewer/source") && !r.has("viewer/program") && !r.has("viewer/caption.source"), "{}", r.h.dump());
    assert_eq!(colour(&mut r, "viewer/source"), a);
    r.s.click(Obj::Clip(ids[0]), None);
    settle(&mut r);
    assert!(r.has("viewer/program") && !r.has("viewer/source"));
}
/// play-viewers: what is driven is the viewer that was pressed: its caption is the bright one, its are the transport, the marks and the keys; the other one stays.
#[test]
fn the_pressed_viewer_is_driven() {
    let (mut p, ids) = project();
    let m = with_source(&mut p);
    let mut r = Rig::new(p, 1400.0, 600.0, 1.0);
    r.s.overlays.controls = false;
    r.ready();
    r.s.show_source(m);
    r.s.click(Obj::Clip(ids[0]), None);
    r.s.toggles.beside = true;
    settle(&mut r);
    let (pb, src) = (r.s.app.engine.playback.clone(), r.s.app.engine.source.clone());
    let rate = src.sequence().unwrap().rate;
    let driven = |r: &Rig| {
        let on = |n: &str| r.h.tree().find(&format!("viewer/caption.{n}")).is_some_and(|x| x.flags.has(pn_ui::prelude::Flags::SELECTED));
        (on("source"), on("program"))
    };
    let at = || (rate.to_frame(src.position()), R.to_frame(pb.position()));
    let press = |r: &mut Rig, path: &str| {
        let b = r.rect(path);
        r.run(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}\nwait 0.1", b.cx(), b.cy()));
        settle(r);
    };
    assert_eq!((r.s.axis(), driven(&r)), (Axis::Timeline, (false, true)));
    for _ in 0..2 {
        press(&mut r, "viewer/source");
        assert_eq!((r.s.axis(), driven(&r)), (Axis::Source, (true, false)), "the source was pressed");
        let before = at();
        r.run("key right\nkey right\nkey right\nkey left");
        assert_eq!(at(), (before.0 + 2, before.1), "the keys move the source");
        r.run("key i");
        assert_eq!((marks(&r.s, Axis::Source).0, marks(&r.s, Axis::Timeline).0), (Some(rate.from_frame(before.0 + 2)), None), "and mark it");
        assert_eq!(r.h.tree().find("viewer/transport/timecode").unwrap().value, rate.timecode(before.0 + 2, false), "the transport is the source's");
        r.run("key space");
        assert!(src.is_playing() && !pb.is_playing());
        r.run("key k");
        src.seek(rate.from_frame(before.0 + 2), false);
        press(&mut r, "viewer/program");
        assert_eq!((r.s.axis(), driven(&r)), (Axis::Timeline, (false, true)), "the program was pressed");
        let before = at();
        r.run("key right");
        assert_eq!(at(), (before.0, before.1 + 1), "the keys move the program");
        assert_eq!(r.h.tree().find("viewer/transport/timecode").unwrap().value, R.timecode(before.1 + 1, false));
        r.run("key space");
        assert!(pb.is_playing() && !src.is_playing());
        r.run("key k");
        pb.seek(R.from_frame(before.1 + 1), false);
    }
}
/// play-viewers: a picture that is larger than its room is moved by as much as the hand moves it: by scrolling, and by dragging with Space held.
#[test]
fn the_picture_is_moved_by_what_the_hand_moves() {
    use pn_ui::prelude::{Event, Key, Mods};
    for scale in [1.0f32, 2.0] {
        // every pixel says where it is
        let p = still("pan", 250, 140, |x, y| [x as u8, y as u8, 90], "srgb", "srgb", 100.0);
        let mut r = Rig::new(p, 640.0, 480.0, scale);
        r.s.overlays.controls = false;
        r.ready();
        let fit = r.rect("viewer/program");
        r.run("scroll viewer/program 30 -20");
        assert_eq!(r.rect("viewer/program"), fit, "fitted it stays");
        r.run("click viewer/zoom\nwait 0.3");
        r.run("click 800");
        r.ready();
        // the pixel of the picture in the middle of the room
        let middle = |r: &mut Rig| {
            r.h.mouse_move(-5.0, -5.0);
            for _ in 0..3 {
                r.step();
            }
            let px = r.h.pixels().unwrap();
            let w = r.h.pixel_size().0;
            let v = at(&px, w, (320.0 * scale) as u32 + 4, (236.0 * scale) as u32 + 4);
            assert!(v[2].abs_diff(90) <= 1, "the picture: {v:?}");
            (v[0] as i32, v[1] as i32)
        };
        let by = |d: f32| (d * scale / 8.0) as i32;
        for (dx, dy) in [(32.0f32, -24.0f32), (-56.0, 0.0), (0.0, 40.0), (-16.0, 32.0)] {
            let a = middle(&mut r);
            r.run(&format!("scroll viewer/program {dx} {dy}"));
            assert_eq!(middle(&mut r), (a.0 - by(dx), a.1 - by(dy)), "scrolled by {dx} {dy} at {scale}, from {a:?}");
        }
        let space = |r: &mut Rig, down: bool| {
            r.h.event(if down { Event::Key { key: Key::Space, mods: Mods::NONE, repeat: false } } else { Event::KeyUp { key: Key::Space, mods: Mods::NONE } });
            r.step();
        };
        for (dx, dy) in [(40.0f32, 24.0f32), (-72.0, -16.0)] {
            let a = middle(&mut r);
            r.run("mouse 320 220");
            space(&mut r, true);
            r.run(&format!("down 320 220\nmouse {} {}\nmouse {} {}\nup {} {}", 320.0 + dx * 0.5, 220.0 + dy * 0.5, 320.0 + dx, 220.0 + dy, 320.0 + dx, 220.0 + dy));
            space(&mut r, false);
            assert_eq!(middle(&mut r), (a.0 - by(dx), a.1 - by(dy)), "dragged by {dx} {dy} at {scale}, from {a:?}");
            assert!(!r.s.app.engine.playback.is_playing(), "it was a pan");
        }
    }
}
/// play-viewers: the header says the size of what is shown and its frame rate, and how many pictures a second come of it while it plays; of the viewer that is driven,
/// and of the output on Deliver.
#[test]
fn the_header_says_size_and_frame_rate() {
    let said = |r: &Rig| r.h.tree().find("viewer/format").map(|n| n.value.clone());
    for (rate, drop, size, want) in [
        (R, false, (1920, 1080), "1920×1080 25 fps"),
        (FrameRate::new(24_000, 1001), false, (3840, 2160), "3840×2160 23.976 fps"),
        (FrameRate::new(30_000, 1001), true, (1080, 1920), "1080×1920 29.97 DF fps"),
        (FrameRate::new(60, 1), false, (64, 64), "64×64 60 fps"),
    ] {
        let (mut p, _) = project();
        let id = p.active_sequence;
        let q = p.seq_mut(id).unwrap();
        (q.rate, q.drop_frame, q.width, q.height) = (rate, drop, size.0, size.1);
        let mut r = Rig::new(p, 1000.0, 600.0, 1.0);
        for _ in 0..6 {
            r.step();
        }
        assert_eq!(said(&r).as_deref(), Some(want));
        let (a, b) = want.split_once(' ').unwrap();
        assert_eq!(texts(&mut r, "viewer/format"), [a, b], "what is said is drawn");
    }
    // the name comes first: not where there is no room for both
    let (mut p, _) = project();
    let m = with_source(&mut p);
    let mut r = Rig::new(p, 420.0, 400.0, 1.0);
    r.ready();
    assert_eq!(said(&r), None, "{}", r.h.dump());
    r.h.resize(1000.0, 600.0, 1.0);
    r.ready();
    assert_eq!(said(&r).as_deref(), Some("1920×1080 25 fps"));
    // while it plays: how many come
    let pb = r.s.app.engine.playback.clone();
    pb.set_loop(true);
    r.run("key space");
    let t0 = Instant::now();
    let n = loop {
        r.step();
        std::thread::sleep(Duration::from_millis(5));
        let v = said(&r).unwrap();
        if let Some(n) = v.strip_prefix("1920×1080 ").and_then(|v| v.strip_suffix(" / 25 fps")).and_then(|n| n.parse::<f32>().ok()) {
            if n >= 2.0 {
                break n;
            }
        }
        assert!(t0.elapsed() < Duration::from_secs(60), "{v}");
    };
    assert!(n <= 27.0, "{n}");
    // and that is how many: as many as came in the second before, counted here
    let mut came: Vec<(Instant, u64)> = vec![];
    let t0 = Instant::now();
    loop {
        r.step();
        came.push((Instant::now(), pb.stats().shown));
        std::thread::sleep(Duration::from_millis(5));
        let (now, last) = *came.last().unwrap();
        let before = came.iter().rfind(|c| now - c.0 >= Duration::from_secs(1)).map(|c| c.1);
        let v = said(&r).unwrap();
        let n = v.strip_prefix("1920×1080 ").and_then(|v| v.strip_suffix(" / 25 fps")).and_then(|n| n.parse::<f32>().ok());
        if let (Some(n), Some(before)) = (n, before) {
            // (a machine that is busy with other things shows few: there is nothing to be told apart then)
            if last - before >= 12 {
                assert!((n - (last - before) as f32).abs() <= 4.0, "{n}, and {} came", last - before);
                break;
            }
        }
        assert!(t0.elapsed() < Duration::from_secs(60), "{v}");
    }
    r.run("key k");
    assert_eq!(said(&r).as_deref(), Some("1920×1080 25 fps"));
    // the source's while that is driven
    r.s.show_source(m);
    r.s.click(Obj::Media(m), None);
    settle(&mut r);
    let q = r.s.app.engine.source.sequence().unwrap();
    assert_eq!(said(&r).unwrap(), format!("160×90 {} fps", pn_views::bars::rate_text(&q)));
}
/// A pull of the point on the screen by exact steps.
fn pull(r: &mut Rig, a: Vec2, way: &[Vec2]) {
    r.run(&format!("mouse {0} {1}\ndown {0} {1}", a.x, a.y));
    for p in way {
        r.run(&format!("mouse {} {}", p.x, p.y));
    }
    let e = way.last().copied().unwrap_or(a);
    r.run(&format!("up {} {}\nmouse 4 4", e.x, e.y));
}
/// In steps along a line.
fn pulled(r: &mut Rig, a: Vec2, d: Vec2) {
    let way: Vec<Vec2> = (1..=8).map(|i| a + d * (i as f32 / 8.0)).collect();
    pull(r, a, &way)
}
/// play-osc: a clip is scaled by its corners (its shape stays) and its sides (one way) and turned by its handle by exactly what the hand does, about its anchor; one
/// step each, and what the command with these values makes.
#[test]
fn a_clip_is_scaled_and_turned_by_exact_amounts() {
    for scale in [1.0f32, 2.0] {
        let (p, ids) = project();
        let mut r = Rig::new(p, 1000.0, 660.0, scale);
        r.ready();
        r.s.toggles.snap = false;
        let c = format!("clip:{}", ids[0]);
        let doc = r.s.app.engine.doc.clone();
        let json_of = |r: &Rig| serde_json::to_string(&*r.s.app.engine.doc.snapshot()).unwrap();
        for start in [json!({}), json!({"zoom": [0.6, 0.5], "position": [120, -60], "anchor": [30, 20]}), json!({"zoom": [0.5, 0.5], "rotation": 30, "position": [-80, 40]})] {
            if start != json!({}) {
                r.s.app.call(&Ctx::none(), "param_set", json!({"target": c, "values": start})).unwrap();
            }
            r.s.click(Obj::Clip(ids[0]), None);
            for _ in 0..4 {
                r.step();
            }
            let pic = r.rect("viewer/program");
            let k = 1920.0 / pic.w;
            let v = |r: &Rig, p: &str| r.video(ids[0], p);
            let (z0, a0, p0, r0) = (v(&r, "zoom"), v(&r, "anchor"), v(&r, "position"), v(&r, "rotation")[0]);
            let (zoom, turned) = (vec2(z0[0], z0[1]), |q: Vec2, d: f32| { let (s, o) = d.to_radians().sin_cos(); vec2(q.x * o - q.y * s, q.x * s + q.y * o) });
            // the pivot, and a corner from it, in pixels of the picture
            let pivot = vec2(960.0 + p0[0], 540.0 + p0[1]);
            let from = |q: Vec2| turned(vec2((q.x * 960.0 - a0[0]) * zoom.x, (q.y * 540.0 - a0[1]) * zoom.y), r0);
            let steps = doc.position().0;
            let before = json_of(&r);
            let mut check = |r: &mut Rig, path: &str, d: Vec2, want: serde_json::Value, what: &str| {
                let a = r.rect(path).center();
                pulled(r, a, d);
                for (p, x) in want.as_object().unwrap() {
                    let got = v(r, p);
                    let x: Vec<f32> = x.as_array().map_or_else(|| vec![x.as_f64().unwrap() as f32], |x| x.iter().map(|x| x.as_f64().unwrap() as f32).collect());
                    assert!(x.iter().zip(got).all(|(a, b)| (a - b).abs() < if p == "rotation" { 0.2 } else { 2e-3 }), "{what} at {scale}, from {start}: {p} {got:?}, not {x:?}");
                }
                assert_eq!(doc.position().0, steps + 1, "{what}: one step");
                // as the command
                let there = json_of(r);
                let values: serde_json::Map<String, serde_json::Value> = want.as_object().unwrap().keys().map(|p| (p.clone(), if p == "rotation" { json!(v(r, p)[0]) } else { json!(v(r, p)[..2].to_vec()) })).collect();
                assert!(doc.undo());
                r.s.app.call(&Ctx::none(), "param_set", json!({"target": c, "values": values})).unwrap();
                assert_eq!(json_of(r), there, "{what}: as the command");
                assert!(doc.undo());
                r.step();
                assert_eq!(json_of(r), before);
            };
            // a corner: along its arm, and beside it (only the part along it counts)
            for (path, corner) in [("transform/bottomRight", vec2(1.0, 1.0)), ("transform/topLeft", vec2(-1.0, -1.0))] {
                let arm = from(corner);
                for (part, side) in [(-0.3f32, 0.0f32), (0.2, 0.0), (-0.2, 0.1)] {
                    let d = (arm * part + vec2(-arm.y, arm.x) * side) * (1.0 / k);
                    check(&mut r, path, d, json!({"zoom": [z0[0] * (1.0 + part), z0[1] * (1.0 + part)]}), path);
                }
            }
            // a side: one way only
            for (path, side) in [("transform/right", vec2(1.0, 0.0)), ("transform/left", vec2(-1.0, 0.0)), ("transform/bottom", vec2(0.0, 1.0)), ("transform/top", vec2(0.0, -1.0))] {
                let local = vec2((side.x * 960.0 - if side.x != 0.0 { a0[0] } else { 0.0 }) * zoom.x, (side.y * 540.0 - if side.y != 0.0 { a0[1] } else { 0.0 }) * zoom.y);
                let d = turned(local * -0.25, r0) * (1.0 / k);
                check(&mut r, path, d, json!({"zoom": [z0[0] * if side.x != 0.0 { 0.75 } else { 1.0 }, z0[1] * if side.y != 0.0 { 0.75 } else { 1.0 }]}), path);
            }
            // the handle of the turn, round the pivot
            for by in [24.0f32, -40.0, 135.0] {
                let h = r.rect("transform/rotate").center();
                let o = vec2(pic.x + pivot.x / k, pic.y + pivot.y / k);
                let way: Vec<Vec2> = (1..=24).map(|i| o + turned(h - o, by * i as f32 / 24.0)).collect();
                pull(&mut r, h, &way);
                let got = v(&r, "rotation")[0];
                assert!((got - (r0 + by)).abs() < 0.2, "turned by {by} at {scale}, from {start}: {got}");
                assert!(v(&r, "zoom") == z0 && v(&r, "position") == p0, "nothing else");
                assert!(doc.undo() && doc.position().0 == steps);
                r.step();
            }
            assert!(start == json!({}) || doc.undo());
        }
    }
}
/// play-osc: the sides and the corners of a crop land on the lines of the frame and of other pictures, with snapping on; off, or with ⇧, they are where the hand is.
#[test]
fn the_crop_lands_on_lines() {
    let (mut p, ids) = project();
    let id = p.active_sequence;
    // a smaller picture over it, whose sides are lines too: 1440 x 810 in the middle
    let mut small = solid(&mut p, 0, 60, [0.8, 0.2, 0.2, 1.0]);
    small.video.set_json(schemas::clip_video(), "zoom", &json!([0.75, 0.75]), None).unwrap();
    let t = Track { id: p.new_id(), clips: vec![Arc::new(small)], ..Default::default() };
    p.seq_mut(id).unwrap().video.push(Arc::new(t));
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    let doc = r.s.app.engine.doc.clone();
    let crop = |r: &Rig| r.video(ids[0], "crop");
    let choose = |r: &mut Rig| {
        r.s.click(Obj::Clip(ids[0]), None);
        r.s.set_sub(Obj::Param(format!("clip:{}.crop", ids[0]).as_str().into()));
        for _ in 0..3 {
            r.step();
        }
    };
    choose(&mut r);
    let pic = r.rect("viewer/program");
    let k = 1920.0 / pic.w;
    // (handle, which number, where the hand lets go in pixels of the frame, the line near it)
    let cases = [
        ("crop/left", 0, vec2(1.0, 0.0), 240.0f32, "the left side of the other one"),
        ("crop/right", 1, vec2(-1.0, 0.0), 240.0, "its right side"),
        ("crop/top", 2, vec2(0.0, 1.0), 135.0, "its top"),
        ("crop/bottom", 3, vec2(0.0, -1.0), 135.0, "its bottom"),
    ];
    for (path, i, dir, line, what) in cases {
        for (snap, mods) in [(true, ""), (false, ""), (true, "shift")] {
            for off in [5.0f32, -6.0] {
                r.s.toggles.snap = snap;
                choose(&mut r);
                let a = r.rect(path).center();
                let far = line / k + off;
                if mods.is_empty() {
                    pulled(&mut r, a, dir * far);
                } else {
                    // careful from the press on: ten times as far for the same
                    r.run(&format!("mouse {0} {1}\ndown {0} {1}\nmods shift", a.x, a.y));
                    let b = a + dir * (far * 0.5);
                    r.run(&format!("mouse {} {}\nmouse {} {}\nup {} {}\nmods\nmouse 4 4", (a.x + b.x) * 0.5, (a.y + b.y) * 0.5, b.x, b.y, b.x, b.y));
                }
                let c = crop(&r);
                let hand = if mods.is_empty() { far * k } else { far * 0.05 * k };
                let lands = snap && mods.is_empty();
                assert!((c[i] - if lands { line } else { hand }).abs() < if lands { 0.11 } else { 0.8 }, "{path} by {far}, snapping {snap} {mods}: {c:?}, {what} is at {line}, the hand at {hand}");
                assert!((0..4).all(|j| j == i || c[j] == 0.0), "the others stay: {c:?}");
                assert!(doc.undo());
                r.step();
            }
        }
    }
    // a corner goes with the opposite one and keeps its shape: what is nearer of its two sides
    r.s.toggles.snap = true;
    choose(&mut r);
    let a = r.rect("crop/topLeft").center();
    pulled(&mut r, a, vec2(240.0 / k + 4.0, 135.0 / k + 2.25));
    let c = crop(&r);
    assert!((c[0] - 240.0).abs() < 0.11 && (c[1] - 240.0).abs() < 0.11 && (c[2] - 135.0).abs() < 0.11 && (c[3] - 135.0).abs() < 0.11, "{c:?}");
}
/// play-osc: windows land on the lines of the frame with their middle and their sides, the points and the sides of a polygon too; off, they are where the hand is.
#[test]
fn windows_and_their_points_land_on_lines() {
    for snap in [true, false] {
        // the body of a circle of 0.2 x 0.3: its middle on the middle of the frame, its side on the side of the frame
        for (to, lands) in [(vec2(0.5, 0.5), vec2(0.5, 0.5)), (vec2(0.2, 0.45), vec2(0.2, 0.45)), (vec2(0.8, 0.7), vec2(0.8, 0.7))] {
            let mut h = Hand::new("circle", 1.0, json!({"center": [0.33, 0.37], "size": [0.2, 0.3]}), None);
            h.r.s.toggles.snap = snap;
            let m = h.model();
            let (from, off) = (h.at(m.center) + vec2(14.0, 9.0), vec2(5.0, -4.0));
            let d = h.at(to) - h.at(m.center) + off;
            pulled(&mut h.r, from, d);
            let c = h.model().center;
            let hand = to + vec2(off.x / h.pic.w, off.y / h.pic.h);
            let want = if snap { vec2(lands.x, if to.y == 0.45 { hand.y } else { lands.y }) } else { hand };
            assert!((c.x - want.x).abs() < 1e-4 + if snap { 0.0 } else { 1e-3 } && (c.y - want.y).abs() < 2e-3, "snapping {snap}: {c:?}, not {want:?}");
            assert_eq!(h.model().half, m.half, "its size stays");
        }
        // a point of a polygon
        let pts = json!([[0.3, 0.3], [0.7, 0.35], [0.6, 0.7]]);
        let mut h = Hand::new("polygon", 1.0, json!({}), Some(pts));
        h.r.s.toggles.snap = snap;
        let m = h.model();
        let off = vec2(6.0, 5.0);
        let (from, to) = (h.at(m.points[0]), vec2(0.5, 0.5));
        let d = h.at(to) - from + off;
        pulled(&mut h.r, from, d);
        let n = h.model();
        let hand = to + vec2(off.x / h.pic.w, off.y / h.pic.h);
        let want = if snap { to } else { hand };
        assert!((n.points[0] - want).len() < 2e-3 && (!snap || (n.points[0] - want).len() < 1e-4), "a point, snapping {snap}: {:?}", n.points[0]);
        assert!(n.points[1] == m.points[1] && n.points[2] == m.points[2], "the others stay");
        // a side of a polygon: one of its ends on a side of the frame
        h.choose();
        let m = h.model();
        let from = (h.at(m.points[1]) + h.at(m.points[2])) * 0.5;
        let d = vec2((1.0 - m.points[1].x) * h.pic.w - 5.0, 3.0);
        pulled(&mut h.r, from, d);
        let n = h.model();
        let hand = 1.0 - 5.0 / h.pic.w;
        assert!((n.points[1].x - if snap { 1.0 } else { hand }).abs() < if snap { 1e-4 } else { 2e-3 }, "a side, snapping {snap}: {:?}", n.points);
        assert!(((n.points[2].x - m.points[2].x) - (n.points[1].x - m.points[1].x)).abs() < 1e-4 && n.points[0] == m.points[0], "both its ends, and no other: {:?}", n.points);
        // the body of a polygon: one of its sides on a side of the frame
        h.choose();
        let m = h.model();
        let mid = m.points.iter().fold(vec2(0.0, 0.0), |a, b| a + *b) * (1.0 / 3.0);
        let left = m.points.iter().map(|p| p.x).fold(f32::MAX, f32::min);
        // (beside the cross, which is in the middle)
        let from = h.at(mid) + vec2(24.0, 7.0);
        let d = vec2(-left * h.pic.w + 5.0, 0.0);
        pulled(&mut h.r, from, d);
        let n = h.model();
        let now = n.points.iter().map(|p| p.x).fold(f32::MAX, f32::min);
        assert!((now - if snap { 0.0 } else { 5.0 / h.pic.w }).abs() < if snap { 1e-4 } else { 2e-3 }, "the body, snapping {snap}: {now}");
    }
}
/// play-osc: the handles of the nodes of a composition: boxes of masks and shapes, the points of an outline, the corners of a corner pin; each changes what it stands for
/// by what the hand does, in one step, as the command does.
#[test]
fn nodes_of_compositions_have_handles() {
    let (p, ids) = project();
    let app = App::new(Engine::with(Document::new(p)));
    let call = |t: &str, a: serde_json::Value| app.call(&Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
    let clip = call("comp", json!({"op": "create", "name": "Card", "clips": [format!("clip:{}", ids[0])]}));
    let comp = clip["comp"].as_str().unwrap().to_string();
    let add = |kind: &str, v: serde_json::Value| call("comp", json!({"op": "add", "comp": comp, "kind": kind, "values": v}))["node"].as_str().unwrap().to_string();
    let ellipse = add("mask.ellipse", json!({"center": [0.5, 0.5], "size": [0.2, 0.3]}));
    let shape = add("shape", json!({"center": [0.4, 0.45], "size": [400, 300]}));
    let pin = add("corner_pin", json!({}));
    let mask = add("mask.path", json!({}));
    let outline = call("comp", json!({"op": "shape_add", "comp": comp, "node": mask, "shape": "path", "points": [[0.3, 0.3], [0.7, 0.35], [0.5, 0.7]]}));
    println!("{clip} {outline}");
    let p = (*app.engine.doc.snapshot()).clone();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    for _ in 0..8 {
        r.step();
    }
    r.s.toggles.snap = false;
    let of = |n: &str| -> (Id, Id) { let (c, n) = n.split_once('/').unwrap(); (c[5..].parse().unwrap(), n.parse().unwrap()) };
    let choose = |r: &mut Rig, n: &str| {
        let (c, n) = of(n);
        r.s.set_sub(Obj::CompNode(c, n));
        for _ in 0..4 {
            r.step();
        }
    };
    let value = |r: &Rig, n: &str, p: &str| {
        let (c, n) = of(n);
        let d = r.s.app.engine.doc.snapshot();
        let n = d.comps[&c].nodes.iter().find(|x| x.id == n).unwrap().clone();
        let s = n.schema().unwrap();
        n.params.get(s, s.find(p).unwrap(), Time::ZERO)
    };
    let doc = r.s.app.engine.doc.clone();
    let near = |a: [f32; 4], b: [f32; 2], e: f32| (a[0] - b[0]).abs() < e && (a[1] - b[1]).abs() < e;
    for (n, body, side) in [(&ellipse, [0.5f32, 0.5], [0.2f32, 0.3]), (&shape, [0.4, 0.45], [400.0, 300.0])] {
        choose(&mut r, n);
        let pic = r.rect("viewer/program");
        let k = 1920.0 / pic.w;
        let b = r.rect("node/body");
        let steps = doc.position().0;
        pulled(&mut r, b.center() + vec2(12.0, 8.0), vec2(60.0, -35.0));
        assert!(near(value(&r, n, "center"), [body[0] + 60.0 / pic.w, body[1] - 35.0 / pic.h], 1e-3), "{n}: {:?}", value(&r, n, "center"));
        assert_eq!(doc.position().0, steps + 1);
        assert!(doc.undo());
        choose(&mut r, n);
        let h = r.rect("node/right");
        pulled(&mut r, h.center(), vec2(40.0, 0.0));
        let want = if side[0] < 1.0 { [side[0] + 40.0 / pic.w, side[1]] } else { [side[0] + 80.0 * k, side[1]] };
        assert!(near(value(&r, n, "size"), want, if side[0] < 1.0 { 1e-3 } else { 1.0 }), "{n}: {:?}, not {want:?}", value(&r, n, "size"));
        assert!(near(value(&r, n, "center"), body, 1e-4), "its middle stays");
        let v = value(&r, n, "size");
        let there = serde_json::to_string(&*doc.snapshot()).unwrap();
        assert!(doc.undo());
        r.s.app.call(&Ctx::none(), "param_set", json!({"target": n, "values": {"size": [v[0], v[1]]}})).unwrap();
        assert_eq!(serde_json::to_string(&*doc.snapshot()).unwrap(), there, "as the command");
        assert!(doc.undo());
    }
    // the corners of the pin
    choose(&mut r, &pin);
    let pic = r.rect("viewer/program");
    for (path, p, at) in [("pin/topLeft", "top_left", [0.0f32, 0.0]), ("pin/bottomRight", "bottom_right", [1.0, 1.0])] {
        choose(&mut r, &pin);
        let d = if at[0] < 0.5 { vec2(50.0, 30.0) } else { vec2(-45.0, -25.0) };
        let a = r.h.tree().find(path).unwrap_or_else(|| panic!("{}", r.h.dump())).rect.center();
        pulled(&mut r, a, d);
        assert!(near(value(&r, &pin, p), [at[0] + d.x / pic.w, at[1] + d.y / pic.h], 4e-3), "{p}: {:?}", value(&r, &pin, p));
        assert!(doc.undo());
    }
    // the points of an outline
    choose(&mut r, &mask);
    let (c, n) = of(&mask);
    let points = |r: &Rig| -> Vec<[f32; 2]> { let d = r.s.app.engine.doc.snapshot(); d.comps[&c].nodes.iter().find(|x| x.id == n).unwrap().shapes[0].at(Time::ZERO).iter().map(|p| p.p).collect() };
    let was = points(&r);
    let pic = r.rect("viewer/program");
    let at = |p: [f32; 2]| vec2(pic.x + p[0] * pic.w, pic.y + p[1] * pic.h);
    pulled(&mut r, at(was[1]), vec2(-30.0, 22.0));
    let now = points(&r);
    assert!((now[1][0] - (was[1][0] - 30.0 / pic.w)).abs() < 1e-3 && (now[1][1] - (was[1][1] + 22.0 / pic.h)).abs() < 1e-3, "{was:?} {now:?}");
    assert!((0..3).all(|i| i == 1 || (0..2).all(|k| (now[i][k] - was[i][k]).abs() < 1e-4)), "the others stay: {now:?}");
    assert!(doc.undo());
    r.step();
    assert_eq!(points(&r), was);
}
/// fx-masking: the outline of an effect is drawn on the picture of its clip, wherever that lies, and is moved, enlarged and turned by handles, one step a pull;
/// where it moves the pull is a key at the playhead. Its menu makes it, puts it on a face, lets it follow, turns it round and takes it away, or says why not.
#[test]
fn outlines_of_effects_have_handles() {
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    r.s.toggles.snap = false;
    let c = format!("clip:{}", ids[0]);
    let call = |r: &Rig, t: &str, a: serde_json::Value| r.s.app.call(&Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
    let f: Id = call(&r, "fx", json!({"op": "add", "target": c, "type": "invert"}))["fx"][0].as_str().unwrap()[3..].parse().unwrap();
    call(&r, "param_set", json!({"target": c, "values": {"zoom": [0.5, 0.5], "position": [100, 40]}}));
    let doc = r.s.app.engine.doc.clone();
    let place = |r: &Rig, id: &str| {
        let q = r.s.app.engine.doc.snapshot().active().unwrap().clone();
        let e = q.video.iter().flat_map(|t| &t.clips).find(|c| c.id == ids[0]).unwrap().fx.iter().find(|e| e.id == f).unwrap().clone();
        let v = e.mask_params.value(pn_model::schemas::window(), id, r.s.f.t);
        (e.masks.clone(), [v[0], v[1]], e.mask_params.animated(id))
    };
    r.s.click(Obj::Clip(ids[0]), None);
    r.s.set_sub(Obj::Fx(ids[0], f));
    r.step();
    // nothing to follow, to turn round or to take away
    let reason = |r: &mut Rig, id: &str| {
        let mut why = None;
        let Rig { s, v, h, .. } = r;
        h.step(1.0 / 60.0, &mut |ui| {
            frame(s, v, ui);
            pn_views::verbs::update(s, ui);
            why = ui.cmds.reason(id).map(str::to_string)
        });
        why
    };
    for id in ["outline.follow", "outline.invert", "outline.remove"] {
        assert!(reason(&mut r, id).is_some(), "{id} has nothing to do");
    }
    let verb = |r: &mut Rig, id: &str| {
        let Rig { s, v, h, .. } = r;
        h.step(1.0 / 60.0, &mut |ui| {
            frame(s, v, ui);
            assert!(pn_views::verbs::run(s, ui, id, pn_ui::prelude::CmdPhase::Press), "{id}");
        });
        r.step();
        r.step();
    };
    let n = doc.position().0;
    verb(&mut r, "outline.ellipse");
    assert!(doc.position().0 == n + 1 && place(&r, "track_pos").0.len() == 1 && reason(&mut r, "outline.remove").is_none());
    r.s.click(Obj::Clip(ids[0]), None);
    r.s.set_sub(Obj::Fx(ids[0], f));
    r.ready();
    // its box lies about the middle of the small picture: 0.4 of it wide and high, half as large and moved
    let name = format!("fx.outline.{f}");
    let pic = r.rect("viewer/program");
    let q = doc.snapshot().active().unwrap().clone();
    let k = pic.w / q.width as f32;
    let body = r.rect(&format!("{name}/body"));
    let want = vec2(pic.x + (q.width as f32 * 0.5 + 100.0) * k, pic.y + (q.height as f32 * 0.5 + 40.0) * k);
    assert!((body.center() - want).len() < 1.5, "{body:?}, not about {want:?}");
    assert!((body.w - 0.4 * 0.5 * pic.w).abs() < 3.0 && (body.h - 0.4 * 0.5 * pic.h).abs() < 3.0, "{body:?}");
    // moved: by what the hand does, in the picture of the clip
    let n = doc.position().0;
    pulled(&mut r, body.center() + vec2(6.0, 4.0), vec2(40.0, -25.0));
    let (_, at, _) = place(&r, "track_pos");
    assert!((at[0] - 40.0 / (0.5 * pic.w)).abs() < 2e-3 && (at[1] + 25.0 / (0.5 * pic.h)).abs() < 3e-3 && doc.position().0 == n + 1, "{at:?}");
    assert!(doc.undo());
    // larger, about its middle
    r.s.click(Obj::Clip(ids[0]), None);
    r.s.set_sub(Obj::Fx(ids[0], f));
    r.step();
    let h = r.rect(&format!("{name}/bottomRight"));
    pulled(&mut r, h.center(), vec2(0.1 * pic.w, 0.0));
    let (_, size, _) = place(&r, "track_scale");
    assert!(size[0] > 1.3 && place(&r, "track_pos").1 == [0.0, 0.0], "{size:?}");
    assert!(doc.undo());
    // keyed where it moves
    call(&r, "mask", json!({"op": "place", "target": format!("fx:{f}"), "values": {"track_pos": [0.0, 0.0]}, "key": true, "at": "00:00:00:00"}));
    r.s.click(Obj::Clip(ids[0]), None);
    r.s.set_sub(Obj::Fx(ids[0], f));
    r.step();
    let b = r.rect(&format!("{name}/body"));
    pulled(&mut r, b.center() + vec2(6.0, 4.0), vec2(30.0, 0.0));
    let (_, at, moves) = place(&r, "track_pos");
    assert!(moves && (at[0] - 30.0 / (0.5 * pic.w)).abs() < 2e-3, "{at:?}");
    // turned round and taken away
    verb(&mut r, "outline.invert");
    assert!(place(&r, "track_pos").0[0].invert);
    verb(&mut r, "outline.remove");
    assert!(place(&r, "track_pos").0.is_empty() && reason(&mut r, "outline.face").is_none());
}
/// A diamond of one axis: where it is pulled to it goes, with both axes, and each axis is what it was everywhere else; pulled along one axis alone the other one
/// gets no keyframe. One step, and undo takes it back.
#[test]
fn the_diamond_of_one_axis_goes_where_it_is_pulled() {
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    r.s.toggles.snap = false;
    let c = format!("clip:{}", ids[0]);
    let call = |r: &Rig, t: &str, a: serde_json::Value| r.s.app.call(&Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}"));
    call(&r, "param_set", json!({"target": c, "values": {"zoom": [0.3, 0.3]}}));
    // (x is 10.2153 at 20f: no number that a hand would send)
    for (f, v) in [(0, [-600.3712f32, -200.0f32]), (40, [620.8018, -150.0])] {
        call(&r, "keyframe", json!({"op": "add", "target": c, "param": "position", "at": format!("{f}f"), "value": v, "interp": "linear"}));
    }
    call(&r, "keyframe", json!({"op": "separate", "target": c, "param": "position"}));
    call(&r, "keyframe", json!({"op": "add", "target": c, "param": "position_y", "at": "20f", "value": 260}));
    let doc = r.s.app.engine.doc.clone();
    let before = serde_json::to_string(&*doc.snapshot()).unwrap();
    let axes = |r: &Rig| -> Vec<Vec<(i64, f32)>> { r.clip(ids[0]).video.axes("position").unwrap().iter().map(|l| l.iter().map(|k| (R.to_frame(k.t), k.v[0])).collect()).collect() };
    let was = axes(&r);
    assert_eq!((was[0].len(), was[1].len()), (2, 3));
    for d in [vec2(50.0, -33.0), vec2(0.0, -40.0), vec2(-60.0, 0.0)] {
        r.s.app.engine.playback.seek(R.from_frame(8), false);
        r.s.click(Obj::Clip(ids[0]), None);
        r.ready();
        let k = 1920.0 / r.rect("viewer/program").w;
        let steps = doc.position().0;
        let h = r.rect("motion.key.1").center();
        pulled(&mut r, h, d);
        let now = axes(&r);
        let here = r.clip(ids[0]).video.value(schemas::clip_video(), "position", R.from_frame(20));
        assert!((here[0] - (10.2153 + d.x * k)).abs() < 0.7 && (here[1] - (260.0 + d.y * k)).abs() < 0.7, "{d:?}: {here:?}");
        assert_eq!(now[0].len(), if d.x == 0.0 { 2 } else { 3 }, "{d:?}: {now:?}");
        assert!([0, 1].iter().all(|a| was[*a].iter().filter(|x| x.0 != 20).all(|x| now[*a].contains(x))), "{d:?}: {now:?}");
        assert_eq!(doc.position().0, steps + 1, "one step");
        assert!(doc.undo());
        assert_eq!(serde_json::to_string(&*doc.snapshot()).unwrap(), before);
        r.step();
    }
}
/// play-osc: the way of a clip whose position is keyed is drawn, with its keys as handles: a pull of one changes that key by what the hand does, in one step, and no other
/// one; the arms at the playhead bend the way. With snapping it lands on the lines of the frame. A press on a key goes to it.
#[test]
fn the_way_of_a_clip_has_handles() {
    let (p, ids) = project();
    let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
    r.ready();
    r.s.toggles.snap = false;
    let c = format!("clip:{}", ids[0]);
    let call = |r: &Rig, t: &str, a: serde_json::Value| r.s.app.call(&Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}"));
    call(&r, "param_set", json!({"target": c, "values": {"zoom": [0.3, 0.3]}}));
    r.s.click(Obj::Clip(ids[0]), None);
    r.step();
    assert!(!r.has("motion"), "it does not move");
    let set = [(0, [-600.0f32, -200.0f32]), (20, [0.0, 260.0]), (40, [620.0, -150.0])];
    for (f, v) in set {
        call(&r, "keyframe", json!({"op": "add", "target": c, "param": "position", "at": format!("{f}f"), "value": v, "interp": "linear"}));
    }
    let doc = r.s.app.engine.doc.clone();
    let keys = |r: &Rig| -> Vec<(i64, [f32; 2])> { r.clip(ids[0]).video.keys("position").unwrap().iter().map(|k| (R.to_frame(k.t), [k.v[0], k.v[1]])).collect() };
    let show = |r: &mut Rig, f: i64| {
        r.s.app.engine.playback.seek(R.from_frame(f), false);
        r.s.click(Obj::Clip(ids[0]), None);
        r.ready();
    };
    show(&mut r, 10);
    let pic = r.rect("viewer/program");
    let k = 1920.0 / pic.w;
    let on = |v: [f32; 2]| vec2(pic.x + (960.0 + v[0]) / k, pic.y + (540.0 + v[1]) / k);
    assert_eq!(r.h.tree().find("motion").unwrap().value, "3");
    for (i, (_, v)) in set.iter().enumerate() {
        let h = r.rect(&format!("motion.key.{i}")).center();
        assert!((h - on(*v)).len() < 1.0, "key {i} is where the clip is then: {h:?} {:?}", on(*v));
    }
    // the line: something is drawn between the keys that is not there without it
    let with = r.h.pixels().unwrap();
    let before = serde_json::to_string(&*doc.snapshot()).unwrap();
    r.s.overlays.controls = false;
    for _ in 0..3 {
        r.step();
    }
    assert!(!r.has("motion"));
    let without = r.h.pixels().unwrap();
    r.s.overlays.controls = true;
    for _ in 0..3 {
        r.step();
    }
    let w = r.h.pixel_size().0;
    let drawn = |p: Vec2| (-2..=2i32).any(|dx| (-2..=2i32).any(|dy| { let (x, y) = ((p.x as i32 + dx) as u32, (p.y as i32 + dy) as u32); at(&with, w, x, y) != at(&without, w, x, y) }));
    for j in [5.0f32, 14.0, 25.0, 33.0] {
        let (a, b, t) = if j < 20.0 { (set[0].1, set[1].1, j / 20.0) } else { (set[1].1, set[2].1, (j - 20.0) / 20.0) };
        let p = on([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        assert!(drawn(p), "the way at frame {j}, {p:?}");
        assert!(!drawn(p + vec2(0.0, 60.0)) || !drawn(p + vec2(0.0, -60.0)), "it is a line");
    }
    // pulled
    for (i, d) in [(0usize, vec2(50.0, 33.0)), (1, vec2(-41.0, -60.0)), (2, vec2(-70.0, 20.0))] {
        show(&mut r, 10);
        let steps = doc.position().0;
        let h = r.rect(&format!("motion.key.{i}")).center();
        pulled(&mut r, h, d);
        let now = keys(&r);
        let want = [set[i].1[0] + d.x * k, set[i].1[1] + d.y * k];
        assert!((now[i].1[0] - want[0]).abs() < 0.6 && (now[i].1[1] - want[1]).abs() < 0.6, "key {i}: {:?}, not {want:?}", now[i]);
        assert!((0..3).all(|j| now[j].0 == set[j].0 && (j == i || now[j].1 == set[j].1)), "the others stay: {now:?}");
        assert_eq!(doc.position().0, steps + 1, "one step");
        let there = serde_json::to_string(&*doc.snapshot()).unwrap();
        assert!(doc.undo());
        assert_eq!(serde_json::to_string(&*doc.snapshot()).unwrap(), before);
        call(&r, "keyframe", json!({"op": "edit", "edits": [{"target": c, "param": "position", "at": format!("{}f", set[i].0), "v": now[i].1}]}));
        assert_eq!(serde_json::to_string(&*doc.snapshot()).unwrap(), there, "as the command");
        assert!(doc.undo());
        r.step();
    }
    // Esc takes it back
    show(&mut r, 10);
    let h = r.rect("motion.key.1").center();
    r.run(&format!("mouse {0} {1}\ndown {0} {1}\nmouse {2} {1}\nmouse {3} {1}\nkey escape\nup {3} {1}\nmouse 4 4", h.x, h.y, h.x + 20.0, h.x + 60.0));
    assert_eq!(serde_json::to_string(&*doc.snapshot()).unwrap(), before, "Esc");
    // on a line of the frame
    r.s.toggles.snap = true;
    show(&mut r, 10);
    let h = r.rect("motion.key.1").center();
    let d = on([0.0, 0.0]) - h + vec2(5.0, -4.0);
    pulled(&mut r, h, d);
    assert_eq!(keys(&r)[1].1, [0.0, 0.0], "the middle of the frame");
    assert!(doc.undo());
    r.s.toggles.snap = false;
    // a key at the place where the clip is now leaves the press to the clip
    call(&r, "keyframe", json!({"op": "add", "target": c, "param": "position", "at": "25f", "value": [0, 260], "interp": "linear"}));
    show(&mut r, 22);
    assert!(!r.has("motion.key.1") && !r.has("motion.key.2") && r.has("motion.key.0"), "{}", r.h.dump());
    assert!(doc.undo());
    // a press on a key goes there; the key that the playhead is on has the handles of the clip
    show(&mut r, 10);
    let h = r.rect("motion.key.2").center();
    r.run(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}", h.x, h.y));
    r.ready();
    assert!(r.at() == 40 && !r.has("motion.key.2") && r.has("motion.key.1"), "{}", r.at());
    // a curve: its arms are at the key under the playhead
    call(&r, "keyframe", json!({"op": "smooth", "target": c, "param": "position", "path": true}));
    show(&mut r, 20);
    let (a, b) = (r.rect("motion.out").center(), r.rect("motion.in").center());
    let h0 = r.clip(ids[0]).video.keys("position").unwrap().iter().map(|k| k.h).collect::<Vec<_>>();
    assert!((a - on([set[1].1[0] + h0[1][0][0], set[1].1[1] + h0[1][0][1]])).len() < 1.0 && (b - on([set[1].1[0] + h0[0][1][0], set[1].1[1] + h0[0][1][1]])).len() < 1.0, "{a:?} {b:?} {h0:?}");
    // its line is drawn where the clip goes, not straight from key to key
    {
        show(&mut r, 2);
        let with = r.h.pixels().unwrap();
        r.s.overlays.controls = false;
        (0..3).for_each(|_| r.step());
        let without = r.h.pixels().unwrap();
        r.s.overlays.controls = true;
        (0..3).for_each(|_| r.step());
        let drawn = |p: Vec2| (-2..=2i32).any(|dx| (-2..=2i32).any(|dy| { let (x, y) = ((p.x as i32 + dx) as u32, (p.y as i32 + dy) as u32); at(&with, w, x, y) != at(&without, w, x, y) }));
        let mut bent = 0;
        for j in [9i64, 12, 15, 24, 28, 31, 36] {
            let v = r.clip(ids[0]).video.value(schemas::clip_video(), "position", R.from_frame(j));
            let (a, b, t) = if j < 20 { (set[0].1, set[1].1, j as f32 / 20.0) } else { (set[1].1, set[2].1, (j - 20) as f32 / 20.0) };
            let (p, straight) = (on([v[0], v[1]]), on([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]));
            bent += ((p - straight).len() > 12.0) as u32;
            assert!(drawn(p), "the way at frame {j}, {p:?} (straight {straight:?})");
        }
        assert!(bent >= 3, "a curve: {bent}");
        show(&mut r, 20);
    }
    for (path, d, key, side) in [("motion.out", vec2(30.0, -24.0), 1usize, 0usize), ("motion.in", vec2(-26.0, 31.0), 0, 1)] {
        show(&mut r, 20);
        let steps = doc.position().0;
        let h = r.rect(path).center();
        pulled(&mut r, h, d);
        let now = r.clip(ids[0]).video.keys("position").unwrap().iter().map(|k| k.h).collect::<Vec<_>>();
        assert!((now[key][side][0] - (h0[key][side][0] + d.x * k)).abs() < 0.6 && (now[key][side][1] - (h0[key][side][1] + d.y * k)).abs() < 0.6, "{path}: {now:?} {h0:?}");
        assert!((0..3).all(|i| (0..2).all(|s| (i, s) == (key, side) || now[i][s] == h0[i][s])), "{path}: the other arms stay");
        assert_eq!((doc.position().0, keys(&r)), (steps + 1, set.iter().map(|x| (x.0, x.1)).collect::<Vec<_>>()));
        assert!(doc.undo());
        r.step();
    }
    // a locked track has none
    call(&r, "track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
    show(&mut r, 10);
    assert!(!r.has("motion"));
}
/// play-osc: the point of an effect lands on the lines of the frame with snapping on, and is where the hand is without.
#[test]
fn points_of_effects_land_on_lines() {
    for snap in [true, false] {
        let (p, ids) = project();
        let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
        r.ready();
        r.s.toggles.snap = snap;
        let o = r.s.app.call(&Ctx::none(), "fx", json!({"op": "add", "clips": [format!("clip:{}", ids[0])], "type": "radial_blur", "values": {"center": [0.3, 0.35]}})).unwrap().json;
        let fx = r.clip(ids[0]).fx[0].id;
        r.s.click(Obj::Clip(ids[0]), None);
        r.s.set_sub(Obj::Fx(ids[0], fx));
        for _ in 0..4 {
            r.step();
        }
        let pic = r.rect("viewer/program");
        let h = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/center") && pic.contains(n.rect.center())).unwrap_or_else(|| panic!("{o}\n{}", r.h.dump())).rect.center();
        let d = vec2(pic.x + pic.w * 0.5 + 5.0, pic.y + pic.h * 0.5 - 4.0) - h;
        pulled(&mut r, h, d);
        let s = schemas::video_fx("radial_blur").unwrap();
        let v = r.clip(ids[0]).fx[0].params.get(s, s.find("center").unwrap(), Time::ZERO);
        let want = if snap { [0.5, 0.5] } else { [0.5 + 5.0 / pic.w, 0.5 - 4.0 / pic.h] };
        assert!((v[0] - want[0]).abs() < 2e-3 && (v[1] - want[1]).abs() < 2e-3 && (!snap || v[..2] == [0.5, 0.5]), "snapping {snap}: {v:?}");
    }
}
/// play-channel-view: the channel that is chosen is what every viewer shows, the source and the program, as grey of that channel of what each of them shows.
#[test]
fn a_channel_is_shown_in_every_viewer() {
    use pn_render::viewer::Channel;
    let (mut p, _) = project();
    let m = with_source(&mut p);
    let mut r = Rig::new(p, 1400.0, 600.0, 1.0);
    r.s.overlays.controls = false;
    r.ready();
    r.s.show_source(m);
    r.s.click(Obj::Media(m), None);
    r.s.toggles.beside = true;
    r.s.app.engine.playback.seek(R.from_frame(70), false);
    settle(&mut r);
    let src = r.s.app.engine.source.clone();
    src.seek(src.sequence().unwrap().rate.from_frame(9), false);
    settle(&mut r);
    let colour = |r: &mut Rig, path: &str| {
        let b = r.rect(path);
        let px = r.h.pixels().unwrap();
        at(&px, r.h.pixel_size().0, b.cx() as u32, b.cy() as u32)
    };
    let plain = ["viewer/source", "viewer/program"].map(|v| colour(&mut r, v));
    for (k, (id, c)) in [("red", Channel::Red), ("green", Channel::Green), ("blue", Channel::Blue)].into_iter().enumerate() {
        r.run(&format!("command channel.{id}"));
        assert_eq!(r.s.viewer.channel, c);
        settle(&mut r);
        for (v, was) in ["viewer/source", "viewer/program"].into_iter().zip(plain) {
            let now = colour(&mut r, v);
            assert!(now.iter().all(|x| x.abs_diff(was[k]) <= 2), "{v}, {id}: {now:?} of {was:?}");
        }
    }
    r.run("command channel.rgb");
    settle(&mut r);
    assert_eq!(["viewer/source", "viewer/program"].map(|v| colour(&mut r, v)), plain);
}
/// clip-mask by hand: the points of an outline of a clip lie on its picture, also where that is smaller, moved and turned; one that is pulled goes where the
/// hand goes, in one step, as the command does.
#[test]
fn outlines_of_clips_have_handles_on_the_picture() {
    // the last one: outlines that tracking has made smaller and turned about the middle of their points
    for (zoom, position, rotation, tracked) in
        [([1.0f32, 1.0], [0.0f32, 0.0], 0.0f32, (1.0f32, 0.0f32)), ([0.5, 0.5], [240.0, -110.0], 30.0, (1.0, 0.0)), ([0.8, 0.8], [-90.0, 40.0], -15.0, (0.4, 35.0))]
    {
        let (p, ids) = project();
        let mut r = Rig::new(p, 1000.0, 660.0, 1.0);
        r.ready();
        r.s.toggles.snap = false;
        let addr = format!("clip:{}", ids[0]);
        let call = |r: &Rig, t: &str, a: serde_json::Value| r.s.app.call(&Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
        call(&r, "param_set", json!({"target": addr, "values": {"zoom": zoom, "position": position, "rotation": rotation}}));
        call(&r, "mask", json!({"op": "add", "target": addr, "shape": "path", "points": [[0.3, 0.3], [0.7, 0.35], [0.5, 0.7]]}));
        let fx = r.clip(ids[0]).fx[0].clone();
        assert_eq!(fx.kind, "mask");
        r.s.click(Obj::Clip(ids[0]), None);
        r.s.set_sub(Obj::Fx(ids[0], fx.id));
        r.ready();
        let pic = r.rect("viewer/program");
        call(&r, "mask", json!({"op": "place", "target": format!("fx:{}", fx.id), "values": {"track_scale": tracked.0, "track_rotation": tracked.1}}));
        r.ready();
        // where a place of the picture is on the screen: about the middle of the points, smaller and turned; about the middle of the frame, smaller, turned
        // and moved
        // (about the middle that was kept when one of them was changed)
        let middle = |r: &Rig| r.clip(ids[0]).fx[0].outlines_middle(Time::ZERO).unwrap();
        let among = |q: [f32; 2], mid: &[f32; 2]| {
            let (x, y) = ((q[0] - mid[0]) * 1920.0 * tracked.0, (q[1] - mid[1]) * 1080.0 * tracked.0);
            let (s, c) = tracked.1.to_radians().sin_cos();
            let q = [mid[0] + (x * c - y * s) / 1920.0, mid[1] + (x * s + y * c) / 1080.0];
            let (x, y) = ((q[0] - 0.5) * 1920.0 * zoom[0], (q[1] - 0.5) * 1080.0 * zoom[1]);
            let (s, c) = rotation.to_radians().sin_cos();
            let (x, y) = (x * c - y * s + position[0] + 960.0, x * s + y * c + position[1] + 540.0);
            vec2(pic.x + x / 1920.0 * pic.w, pic.y + y / 1080.0 * pic.h)
        };
        let points = |r: &Rig| r.clip(ids[0]).fx[0].masks[0].at(Time::ZERO).iter().map(|p| p.p).collect::<Vec<_>>();
        let nodes: Vec<Rect> = r.h.tree().nodes.iter().filter(|n| n.path.contains("outline.") && n.visible.w > 0.0).map(|n| n.rect).collect();
        for q in points(&r) {
            let at = among(q, &middle(&r));
            assert!(nodes.iter().any(|n| (n.center() - at).len() < 1.5), "{zoom:?}: no handle at {at:?} for {q:?}: {nodes:?}");
        }
        let doc = r.s.app.engine.doc.clone();
        let steps = doc.position().0;
        let (was, mid0) = (points(&r), middle(&r));
        pulled(&mut r, among(was[1], &mid0), vec2(-26.0, 17.0));
        let (now, mid1) = (points(&r), middle(&r));
        assert_eq!(doc.position().0, steps + 1);
        let want = among(was[1], &mid0) + vec2(-26.0, 17.0);
        assert!((among(now[1], &mid1) - want).len() < 0.6, "{zoom:?}: {:?}, the hand was at {want:?}", among(now[1], &mid1));
        for i in [0, 2] {
            assert!((among(now[i], &mid1) - among(was[i], &mid0)).len() < 0.3, "the others stay: {was:?} {now:?}");
        }
        assert!(tracked.0 != 1.0 || now[0] == [0.3, 0.3] && now[2] == [0.5, 0.7], "{now:?}");
        // as the command does
        let there = r.clip(ids[0]).fx.clone();
        assert!(doc.undo());
        r.ready();
        call(&r, "mask", json!({"op": "set", "target": addr, "shape": fx.masks[0].id.to_string(), "points": now}));
        assert_eq!(r.clip(ids[0]).fx, there);
        assert!(doc.undo());
        r.ready();
        // its inside takes all of it along, and turns and enlarges nothing
        r.s.click(Obj::Clip(ids[0]), None);
        r.s.set_sub(Obj::Fx(ids[0], fx.id));
        r.ready();
        let (steps, mid) = (doc.position().0, was.iter().fold(vec2(0.0, 0.0), |a, p| a + among(*p, &mid0)) * (1.0 / 3.0));
        pulled(&mut r, mid + vec2(3.0, 2.0), vec2(21.0, -12.0));
        let e = r.clip(ids[0]).fx[0].clone();
        assert!(doc.position().0 == steps + 1 && points(&r) == was, "{:?}", points(&r));
        let by = e.mask_params.value(schemas::window(), "track_pos", Time::ZERO);
        let (s, c) = rotation.to_radians().sin_cos();
        let (x, y) = (by[0] * 1920.0 * zoom[0], by[1] * 1080.0 * zoom[1]);
        let seen = vec2((x * c - y * s) / 1920.0 * pic.w, (x * s + y * c) / 1080.0 * pic.h);
        assert!((seen - vec2(21.0, -12.0)).len() < 0.6, "{zoom:?}: {seen:?}");
    }
}
