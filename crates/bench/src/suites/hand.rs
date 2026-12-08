//! What a hand does in the window, frame by frame, headless, with a working project of 6,000 clips: what the thread of the window takes for each of them, by counts.
use crate::harness::*;
use crate::scene;
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Event, Headless, Phase, Ui, vec2};
use pn_views::{Obj, Page, Shell};

struct Window {
    sh: Shell,
    hl: Headless,
}
impl Window {
    fn new(page: Page, clips: usize) -> Window {
        Window::of(page, scene::project(clips))
    }
    fn of(page: Page, p: Project) -> Window {
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = page;
        let mut hl = Headless::new(1728.0, 1117.0, 2.0);
        hl.platform().inset = 72.0;
        let mut w = Window { sh, hl };
        for _ in 0..4 {
            w.step(false)
        }
        // clips of 15 to 130 points, some 250 of them in sight
        (w.sh.s.tl.scale, w.sh.s.tl.origin) = (30.0, Time::SECOND * 30);
        for _ in 0..8 {
            w.step(false)
        }
        w
    }
    /// A frame as a person's window builds it: without the automation tree.
    fn step(&mut self, recording: bool) {
        let Window { sh, hl } = self;
        hl.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            ui.set_recording(recording);
            sh.ui(ui)
        });
    }
    fn node(&mut self, what: impl Fn(&str, Rect) -> bool) -> Result<(String, Rect)> {
        self.step(true);
        let n = self.hl.tree().nodes.iter().find(|n| !n.visible.is_empty() && what(&n.path, n.rect)).map(|n| (n.path.clone(), n.rect));
        self.step(false);
        n.context("what the hand takes hold of is not in the window")
    }
    /// A clip of some width in the middle of the tracks for pictures.
    fn clip(&mut self) -> Result<(Id, Rect)> {
        let (path, r) = self.node(|p, r| p.contains("timeline/tracks/clip.") && r.w > 60.0 && r.h > 20.0 && r.y > 700.0 && r.x > 700.0 && r.r() < 1400.0)?;
        let id = path.rsplit("clip.").next().and_then(|s| s.parse().ok()).context("the id of the clip")?;
        Ok((id, r))
    }
    fn press(&mut self, x: f32, y: f32) {
        self.hl.mouse_move(x, y);
        self.step(false);
        self.hl.mouse_down(x, y);
        self.step(false)
    }
    /// The pointer goes along `at` (a frame each), and is let go.
    fn drag(&mut self, c: &mut Cx, n: usize, from: (f32, f32), at: impl Fn(usize) -> (f32, f32)) -> Result<()> {
        let was = self.sh.s.app.project();
        self.press(from.0, from.1);
        for k in 0..8 {
            let (x, y) = at(k);
            self.hl.mouse_move(x, y);
            self.step(false)
        }
        c.events("", n, |k| {
            let (x, y) = at(k + 8);
            self.hl.mouse_move(x, y);
            self.step(false);
            Ok(())
        })?;
        // (counted: an even frame of it is somewhere else than it began)
        let (x, y) = at(21);
        self.hl.mouse_move(x, y);
        self.step(false);
        self.hl.mouse_up(x, y);
        for _ in 0..3 {
            self.step(false)
        }
        ensure!(*self.sh.s.app.project() != *was, "the drag changed nothing");
        Ok(())
    }
}
/// To and fro by `d` points.
fn swing(k: usize, d: f32) -> f32 {
    let p = (k % 48) as f32 / 48.0;
    d * if p < 0.5 { 2.0 * p } else { 2.0 - 2.0 * p }
}
/// The same film with captions, as many as are said in it: a second and a half each.
fn captioned(clips: usize, n: usize) -> Result<Project> {
    let mut p = scene::project(clips);
    let mut subs = vec![];
    for i in 0..n {
        let mut t = Clip { id: p.new_id(), kind: ClipKind::Title, name: format!("said {i}"), start: scene::R60.from_frame(i as i64 * 100), dur: scene::R60.from_frame(90), ..Default::default() };
        t.gen_params.set_text("text", &format!("What is said {i}"));
        subs.push(std::sync::Arc::new(t))
    }
    let track = Track { id: p.new_id(), kind: TrackKind::Subtitle, clips: subs, ..Default::default() };
    let seq = p.active_sequence;
    p.seq_mut(seq)?.subs.push(std::sync::Arc::new(track));
    Ok(p)
}
/// A film of 10,000 clips in 100 timelines with 5,000 recordings in 50 bins; the one that is open has 1,000 markers and compounds of twenty others.
fn large() -> Result<Project> {
    let mut p = Project { name: "Large".into(), uuid: "0123456789abcdef0123456789abcded".into(), ..Default::default() };
    let r = scene::R60;
    let media: Vec<Id> = (0..5_000).map(|i| scene::media(&mut p, &format!("/Volumes/Shoot/Card {}/C{i:04}.MOV", i / 100), 3840, 2160, "slog3-sgamut3cine")).collect();
    let bins: Vec<Id> = (0..50)
        .map(|i| {
            let id = p.new_id();
            p.bins.push(Bin { id, name: format!("Day {i}"), ..Default::default() });
            id
        })
        .collect();
    for (i, m) in media.iter().enumerate() {
        let m = p.media_mut(*m)?;
        m.bin = bins[i % 50];
        m.info.audio.push(AudioStream { track: 2, codec: "pcm".into(), sample_rate: 48000, channels: 2, duration: Time::SECOND * 10, ..Default::default() });
    }
    let mut all = vec![];
    for t in 0..100usize {
        let (mut video, mut audio) = (vec![], vec![]);
        for i in 0..50usize {
            let link = p.new_id();
            let mut v = Clip { id: p.new_id(), link, media: media[(t * 37 + i) % 5_000], name: format!("C{i:04}"), start: r.from_frame(i as i64 * 120), dur: r.from_frame(120), ..Default::default() };
            audio.push(std::sync::Arc::new(Clip { id: p.new_id(), ..v.clone() }));
            if t == 99 && i % 2 == 1 && i < 40 {
                (v.kind, v.sequence, v.media) = (ClipKind::Compound, all[i], 0)
            }
            video.push(std::sync::Arc::new(v))
        }
        let video = vec![std::sync::Arc::new(Track { id: p.new_id(), clips: video, ..Default::default() })];
        let audio = vec![std::sync::Arc::new(Track { id: p.new_id(), kind: TrackKind::Audio, clips: audio, ..Default::default() })];
        let markers = if t == 99 { (0..1_000).map(|i| Marker { id: p.new_id(), t: r.from_frame(i * 6), name: format!("Note {i}"), ..Default::default() }).collect() } else { vec![] };
        all.push(p.add_sequence(Sequence { name: format!("Reel {t}"), rate: r, video, audio, markers, ..Default::default() }))
    }
    p.active_sequence = all[99];
    Ok(p)
}
/// An album of so many photos of three cameras, in sets of four, half of them developed.
fn album(n: usize) -> Result<Project> {
    let mut p = Project { name: "Photos".into(), uuid: "0123456789abcdef0123456789abcdee".into(), ..Default::default() };
    let mut clips = vec![];
    for i in 0..n {
        let mut info = MediaInfo { container: "image".into(), video: vec![VideoStream { codec: "image".into(), width: 6048, height: 4032, frames: 1, par: 1.0, ..Default::default() }], ..Default::default() };
        for (k, v) in [("camera.make", "NIKON"), ("camera.model", ["NIKON Z f", "ILCE-7RM5", "X-T5"][i % 3]), ("lens", ["24-70mm F2.8", "35mm F1.4", "85mm F1.8"][i % 5 % 3]), ("date", "2026-11-24T10:11:12+08:00")] {
            info.meta.insert(k.into(), v.into());
        }
        let m = p.add_media(MediaItem { name: format!("DSC_{i:04}.NEF"), path: format!("/Volumes/Photos/DSC_{i:04}.NEF"), info, rating: (i % 6) as i8, offline: true, ..Default::default() });
        let mut c = Clip { id: p.new_id(), media: m, name: format!("DSC_{i:04}"), start: Time::SECOND * i as i64, dur: Time::SECOND, ..Default::default() };
        if i % 2 == 0 {
            c.grade = Some(std::sync::Arc::new(scene::grade(&mut p, 1, scene::Nodes::Light, "")))
        }
        clips.push(std::sync::Arc::new(c))
    }
    let track = Track { id: p.new_id(), clips, ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { name: "Album".into(), album: true, width: 3240, height: 2160, video: vec![std::sync::Arc::new(track)], ..Default::default() });
    Ok(p)
}
pub fn add(s: &mut Suite) {
    for (id, page) in [("media", Page::Media), ("edit", Page::Edit), ("color", Page::Color), ("audio", Page::Audio), ("deliver", Page::Deliver)] {
        s.add(Weight::Cpu, format!("hand.large.{id}"), format!("{id} page of a film of 10,000 clips, 100 timelines and 5,000 recordings: the pointer goes over the page; and a clip is changed, per frame"), move |c| {
            let mut w = Window::of(page, large()?);
            let over = |w: &mut Window, k: usize| {
                w.hl.mouse_move(500.0 + swing(k, 400.0), 500.0 + swing(k * 3, 60.0));
                w.step(false)
            };
            c.events("", c.scaled(96), |k| {
                over(&mut w, k);
                Ok(())
            })?;
            let (seq, clip) = scene::middle(&w.sh.s.app.project());
            c.events("edit", c.scaled(48), |k| {
                w.sh.s.app.engine.doc.edit("x", "", |p| p.clip_mut(seq, clip)?.video.set_f(schemas::clip_video(), "opacity", (k % 90) as f32 + 1.0))?;
                over(&mut w, k);
                Ok(())
            })
        });
    }
    for (id, page) in [("media", Page::Media), ("color", Page::Color), ("audio", Page::Audio), ("deliver", Page::Deliver), ("photo", Page::Photo)] {
        s.add(Weight::Cpu, format!("hand.first.{id}"), format!("2,000 clips: the {id} page is gone to for the first time in a window, its first frame"), move |c| {
            let mut all: Vec<Window> = (0..c.scaled(12)).map(|_| Window::new(Page::Edit, 2_000)).collect();
            let n = all.len();
            c.events("", n, |k| {
                let w = &mut all[k];
                w.hl.ui.run(&format!("page.{id}"));
                w.step(false);
                w.step(false);
                Ok(())
            })
        });
    }
    s.add(Weight::Cpu, "hand.photos.all", "Photo page, all 2,000 photos of an album selected: the pointer goes over the page, per frame", |c| {
        let mut w = Window::of(Page::Photo, album(2_000)?);
        let q = w.sh.s.seq().context("album")?.clone();
        q.video[0].clips.iter().for_each(|k| w.sh.s.sel.add(Obj::Clip(k.id)));
        w.sh.s.hold();
        for _ in 0..6 {
            w.step(false)
        }
        ensure!(w.sh.s.sel.len() == 2_000, "they are not selected");
        c.events("", c.scaled(48), |k| {
            w.hl.mouse_move(500.0 + swing(k, 400.0), 500.0 + swing(k * 3, 60.0));
            w.step(false);
            Ok(())
        })
    });
    s.key();
    for n in [20usize, 200, 2_000] {
        s.add(Weight::Cpu, format!("hand.photos.{n}.drag"), format!("Photo page, {n} photos of an album of 2,000 selected: a slider of all of them is dragged, per frame"), move |c| {
            let mut w = Window::of(Page::Photo, album(2_000)?);
            let q = w.sh.s.seq().context("album")?.clone();
            q.video[0].clips.iter().take(n).for_each(|k| w.sh.s.sel.add(Obj::Clip(k.id)));
            w.sh.s.hold();
            for _ in 0..6 {
                w.step(false)
            }
            let (_, r) = w.node(|p, _| p.ends_with("photo/highlights/slider"))?;
            w.drag(c, c.scaled(24), (r.cx(), r.cy()), |k| (r.cx() + 4.0 + swing(k, 40.0), r.cy()))
        });
    }
    for n in [20usize, 600, 6_000] {
        s.add(Weight::Cpu, format!("hand.clips.{n}.drag"), format!("Edit page, {n} clips of 6,000 selected: the pitch of all of them is dragged, per frame"), move |c| {
            let mut w = Window::new(Page::Edit, 6_000);
            let q = w.sh.s.seq().context("timeline")?.clone();
            q.tracks().flat_map(|t| t.clips.iter()).take(n).for_each(|k| w.sh.s.sel.add(Obj::Clip(k.id)));
            w.sh.s.hold();
            for _ in 0..6 {
                w.step(false)
            }
            let (_, r) = w.node(|p, _| p.ends_with("pitch/slider"))?;
            w.drag(c, c.scaled(16), (r.cx(), r.cy()), |k| (r.cx() + 4.0 + swing(k, 10.0), r.cy()))
        });
    }
    s.add(Weight::Cpu, "hand.pool.all", "Media page, all 5,000 recordings of a film selected: the pointer goes over the page, per frame", |c| {
        let mut w = Window::of(Page::Media, large()?);
        let all: Vec<Id> = w.sh.s.app.project().media.keys().copied().collect();
        all.iter().for_each(|m| w.sh.s.sel.add(Obj::Media(*m)));
        for _ in 0..6 {
            w.step(false)
        }
        ensure!(w.sh.s.sel.len() == 5_000, "they are not selected");
        c.events("", c.scaled(48), |k| {
            w.hl.mouse_move(500.0 + swing(k, 400.0), 500.0 + swing(k * 3, 60.0));
            w.step(false);
            Ok(())
        })
    });
    s.add(Weight::Cpu, "hand.photos", "Photo page, an album of 2,000: the pointer goes over the page, per frame", |c| {
        let mut w = Window::of(Page::Photo, album(2_000)?);
        w.node(|p, _| p.starts_with("photo/"))?;
        c.events("", c.scaled(96), |k| {
            w.hl.mouse_move(500.0 + swing(k, 400.0), 500.0 + swing(k * 3, 60.0));
            w.step(false);
            Ok(())
        })
    });
    s.add(Weight::Cpu, "hand.photos.drag", "Photo page, an album of 2,000: the exposure of a photo is dragged, per frame", |c| {
        let mut w = Window::of(Page::Photo, album(2_000)?);
        let q = w.sh.s.seq().context("album")?.clone();
        let clip = q.video[0].clips[1000].id;
        w.sh.s.sel.set(vec![Obj::Clip(clip)]);
        for _ in 0..6 {
            w.step(false)
        }
        w.sh.s.app.engine.doc.gesture_begin("Exposure");
        let r = c.events("", c.scaled(96), |k| {
            w.sh.s.app.engine.doc.gesture(|p| edit::mutate_grade(p, q.id, clip, |g| g.nodes.first_mut().context("node")?.params.set_f(schemas::node(), "exposure", (k % 100) as f32 * 0.01 + 0.01)))?;
            w.step(false);
            Ok(())
        });
        w.sh.s.app.engine.doc.gesture_cancel();
        r
    });
    s.add(Weight::Cpu, "hand.captions", "Edit page, 6,000 clips and 1,500 captions: the pointer goes over the clips, per frame", |c| {
        let mut w = Window::of(Page::Edit, captioned(6_000, 1_500)?);
        let (_, r) = w.clip()?;
        c.events("", c.scaled(96), |k| {
            w.hl.mouse_move(r.x + swing(k, 400.0), r.cy() + swing(k * 3, 60.0));
            w.step(false);
            Ok(())
        })
    });
    s.key();
    s.add(Weight::Cpu, "hand.hover", "Edit page, 6,000 clips: the pointer goes over the clips, per frame", |c| {
        let mut w = Window::new(Page::Edit, 6_000);
        let (_, r) = w.clip()?;
        c.events("", c.scaled(96), |k| {
            w.hl.mouse_move(r.x + swing(k, 400.0), r.cy() + swing(k * 3, 60.0));
            w.step(false);
            Ok(())
        })
    });
    s.add(Weight::Cpu, "hand.move", "Edit page, 6,000 clips: a clip with its sound is dragged along its track, per frame", |c| {
        let mut w = Window::new(Page::Edit, 6_000);
        let (_, r) = w.clip()?;
        w.drag(c, c.scaled(96), (r.cx(), r.cy()), |k| (r.cx() + 12.0 + swing(k, 160.0), r.cy()))
    });
    s.key();
    s.add(Weight::Cpu, "hand.move.tracks", "Edit page, 6,000 clips: a clip with its sound is dragged over the tracks, per frame", |c| {
        let mut w = Window::new(Page::Edit, 6_000);
        let (_, r) = w.clip()?;
        w.drag(c, c.scaled(96), (r.cx(), r.cy()), |k| (r.cx() + 12.0 + swing(k, 90.0), r.cy() + swing(k * 2, 70.0)))
    });
    s.add(Weight::Cpu, "hand.move.edge", "Edit page, 6,000 clips: a clip is held at the right edge, the view goes on, per frame", |c| {
        let mut w = Window::new(Page::Edit, 6_000);
        let (_, r) = w.clip()?;
        let (_, all) = w.node(|p, _| p.ends_with("timeline/ruler"))?;
        w.drag(c, c.scaled(96), (r.cx(), r.cy()), |_| (all.r() - 8.0, r.cy()))
    });
    s.add(Weight::Cpu, "hand.trim", "Edit page, 6,000 clips: the end of a clip is dragged, per frame", |c| {
        let mut w = Window::new(Page::Edit, 6_000);
        let (_, r) = w.clip()?;
        let y = r.y + r.h * 0.7;
        w.drag(c, c.scaled(96), (r.r() - 4.0, y), |k| (r.r() - 10.0 - swing(k, 40.0), y))
    });
    s.add(Weight::Cpu, "hand.scroll", "Edit page, 6,000 clips: the timeline is scrolled, per frame", |c| {
        let mut w = Window::new(Page::Edit, 6_000);
        let (_, r) = w.clip()?;
        w.hl.mouse_move(r.cx(), r.cy());
        w.step(false);
        let from = w.sh.s.tl.origin;
        let mut moved = 0;
        c.events("", c.scaled(96), |k| {
            let delta = vec2(if k % 48 < 24 { -60.0 } else { 60.0 }, 0.0);
            w.hl.event(Event::Scroll { pos: vec2(r.cx(), r.cy()), delta, precise: true, phase: Phase::Changed });
            w.step(false);
            moved += (w.sh.s.tl.origin != from) as usize;
            Ok(())
        })?;
        ensure!(moved > 4, "the view stood still");
        Ok(())
    });
    s.add(Weight::Cpu, "hand.zoom", "Edit page, 6,000 clips: the timeline is zoomed, per frame", |c| {
        let mut w = Window::new(Page::Edit, 6_000);
        let (_, r) = w.clip()?;
        w.hl.mouse_move(r.cx(), r.cy());
        w.step(false);
        let from = w.sh.s.tl.scale;
        let mut moved = 0;
        c.events("", c.scaled(96), |k| {
            w.hl.ui.run(if k % 16 < 8 { "view.zoomOut" } else { "view.zoomIn" });
            w.step(false);
            moved += (w.sh.s.tl.scale != from) as usize;
            Ok(())
        })?;
        ensure!(moved > 4, "the view stood still");
        Ok(())
    });
    s.add(Weight::Cpu, "hand.scrub", "Edit page, 6,000 clips: the playhead is dragged along the ruler, per frame", |c| {
        let mut w = Window::new(Page::Edit, 6_000);
        let (_, r) = w.node(|p, _| p.ends_with("timeline/ruler"))?;
        w.press(r.x + 350.0, r.cy());
        let from = w.sh.s.f.t;
        let mut moved = 0;
        c.events("", c.scaled(96), |k| {
            w.hl.mouse_move(r.x + 350.0 + swing(k, 400.0), r.cy());
            w.step(false);
            moved += (w.sh.s.f.t != from) as usize;
            Ok(())
        })?;
        ensure!(moved > 4, "the playhead stood still");
        Ok(())
    });
    s.add(Weight::Cpu, "hand.wheel", "Color page, 6,000 clips: the gain wheel of a clip is dragged, per frame", |c| {
        let mut w = Window::new(Page::Color, 6_000);
        let (_, clip) = scene::middle(&w.sh.s.app.project());
        w.sh.s.sel.set(vec![Obj::Clip(clip)]);
        w.sh.s.hold();
        for _ in 0..6 {
            w.step(false)
        }
        let (_, r) = w.node(|p, _| p.ends_with("inspector/gain/puck"))?;
        w.drag(c, c.scaled(96), (r.cx(), r.cy()), |k| (r.cx() + 4.0 + swing(k, 24.0), r.cy() - swing(k * 2, 16.0)))
    });
}
