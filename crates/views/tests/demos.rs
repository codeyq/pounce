//! ui-help: tooltips with a demonstration (each shows what its command does, to the frame), the first steps (a list that the project marks), the demo project.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::core::{Demo, DemoKind};
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Role, Ui};
use pn_views::{Obj, Page, Shell, demos};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const R: FrameRate = FrameRate::new(25, 1);
struct Rig {
    sh: Shell,
    h: Headless,
    app: Arc<App>,
    _home: Home,
}
impl Rig {
    fn new(p: Option<Project>) -> Rig {
        set_thread_lang(Some(Lang::En));
        let _home = Home::new();
        let app = App::new(p.map_or_else(Engine::new, |p| Engine::with(Document::new(p))));
        app.engine.sound.set_silent();
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app.clone()), h, app, _home };
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn step(&mut self, dt: f32) {
        let Rig { sh, h, .. } = self;
        h.step(dt, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..8 {
            self.step(1.0 / 60.0);
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", h.dump())
        }
        self.settle();
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
}
fn movie() -> Option<PathBuf> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let f = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("demos.mov");
    if !f.exists() {
        let t = f.with_extension(format!("{}.mov", std::process::id()));
        let ok = std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=64x36:rate=25,trim=end_frame=300", "-c:v", "prores_ks", "-profile:v", "0", "-threads", "2"]).arg(&t).status().is_ok_and(|s| s.success());
        if !ok {
            pn_base::skips::missing("ffmpeg");
            return None;
        }
        std::fs::rename(&t, &f).unwrap();
    }
    Some(f)
}
/// The clips that a demonstration begins with, each from the middle of a recording of 300 frames.
fn before(d: &Demo, media: &MediaItem, frame: &Project) -> Project {
    let mut p = frame.clone();
    let mut m = media.clone();
    let mid = p.new_id();
    m.id = mid;
    p.media.insert(mid, Arc::new(m));
    let rows = d.rows as usize;
    let mut tracks: Vec<Track> = (0..rows).map(|_| Track { id: p.new_id(), target: false, ..Default::default() }).collect();
    tracks[0].target = true;
    // pieces that follow each other under one name are one clip until it is cut
    let mut boxes: Vec<(&str, usize, [f32; 2])> = vec![];
    for b in d.boxes.iter().filter(|b| b.kind == DemoKind::Clip && b.before[1] > b.before[0]) {
        match boxes.last_mut() {
            Some(l) if l.0 == b.name && l.2[1] == b.before[0] => l.2[1] = b.before[1],
            _ => boxes.push((b.name, rows - 1 - b.row as usize, b.before)),
        }
    }
    for (name, row, at) in boxes {
        let c = Clip {
            id: p.new_id(),
            kind: ClipKind::Media,
            media: mid,
            name: name.into(),
            start: R.from_frame(at[0] as i64),
            dur: R.from_frame((at[1] - at[0]) as i64),
            src_in: R.from_frame(100 + at[0] as i64),
            ..Default::default()
        };
        tracks[row].clips.push(Arc::new(c));
    }
    let q = Sequence { name: "Demo".into(), rate: R, width: 1920, height: 1080, video: tracks.into_iter().map(Arc::new).collect(), ..Default::default() };
    p.active_sequence = p.add_sequence(q);
    p
}
/// Every demonstration is what its command does: the command is run on its first picture, and what comes out is its second one, to the frame.
#[test]
fn every_demonstration_is_what_its_command_does() {
    let Some(f) = movie() else { return };
    let imported = Rig::new(None);
    let m = imported.call("media_import", json!({"paths": [f]}));
    let id: Id = m["imported"][0]["id"].as_str().and_then(|s| s.trim_start_matches("media:").parse().ok()).unwrap_or_else(|| panic!("{m}"));
    let media = (**imported.app.engine.doc.snapshot().media.get(&id).unwrap()).clone();
    drop(imported);
    assert!(demos::ALL.len() >= 38, "{}", demos::ALL.len());
    for (cmd, d) in demos::ALL {
        // of a picture: it lies in its frame as the clip says then
        let plain = &demos::ALL.iter().find(|x| x.0 == "transition.add").unwrap().1;
        let mut r = Rig::new(Some(before(if d.picture.is_some() { plain } else { d }, &media, &Project::default())));
        assert!(r.h.ui.cmds.get(cmd).is_some(), "{cmd} is a command");
        let head = d.head.unwrap_or(45.0) as i64;
        r.app.engine.playback.seek(R.from_frame(head), false);
        r.settle();
        let q = r.app.engine.doc.snapshot().active().cloned().unwrap();
        let of = |name: &str| q.video[0].clips.iter().find(|c| &*c.name == name).map(|c| format!("clip:{}", c.id)).unwrap();
        let mid = r.app.engine.doc.snapshot().media.keys().next().copied().unwrap();
        let mode = |m: &str| json!({"source": {"media": format!("media:{mid}"), "in": "0f", "duration": "24f", "audio": false}, "mode": m, "at": format!("{head}f")});
        match *cmd {
            "trim.ripple" => _ = r.call("trim", json!({"op": "ripple", "clip": of("B"), "edge": "tail", "to": format!("{head}f")})),
            "trim.slip" => _ = r.call("trim", json!({"op": "slip", "clip": of("B"), "delta": "12f"})),
            "trim.slide" => _ = r.call("trim", json!({"op": "slide", "clip": of("B"), "delta": "12f"})),
            "place.insert" => _ = r.call("place", mode("insert")),
            "place.overwrite" => _ = r.call("place", mode("overwrite")),
            "place.append" => {
                let mut a = mode("append");
                a.as_object_mut().unwrap().remove("at");
                r.call("place", a);
            }
            "place.onTop" => _ = r.call("place", mode("on_top")),
            "place.nearest" => _ = r.call("place", mode("nearest_insert")),
            "place.replace" => _ = r.call("place", mode("replace")),
            "place.rippleOverwrite" => _ = r.call("place", mode("ripple_overwrite")),
            "object.remove" | "object.removeClose" => {
                let b = of("B").trim_start_matches("clip:").parse().unwrap();
                r.sh.s.click(Obj::Clip(b), None);
                r.settle();
                r.run(&format!("command {cmd}"))
            }
            "range.remove" | "range.removeClose" => {
                let m = d.range.unwrap();
                for (at, c) in [(m[0], "mark.in"), (m[1] - 1.0, "mark.out")] {
                    r.app.engine.playback.seek(R.from_frame(at as i64), false);
                    r.settle();
                    r.run(&format!("command {c}"))
                }
                r.run(&format!("command {cmd}"))
            }
            c => r.run(&format!("command {c}")),
        }
        let after = r.app.engine.doc.snapshot().active().cloned().unwrap();
        if let Some([a, b]) = d.picture {
            let c = after.video[0].clips.iter().find(|c| &*c.name == "B").unwrap();
            let is = |k: &str| c.video.float(schemas::clip_video(), k, Time::ZERO) > 0.5;
            assert_eq!((a, b.size), (pn_ui::core::DemoPicture::WHOLE, [if is("flip_h") { -1.0 } else { 1.0 }, if is("flip_v") { -1.0 } else { 1.0 }]), "{cmd}");
            assert!(is("flip_h") != is("flip_v"), "{cmd}");
            continue;
        }
        let rows = d.rows as usize;
        let mut got: Vec<(String, usize, [i64; 2])> = vec![];
        for (i, t) in after.video.iter().enumerate() {
            for c in &t.clips {
                let new = d.boxes.iter().find(|b| b.kind == DemoKind::Source).map_or("?", |b| b.name);
                let name = if ["A", "B", "C"].contains(&&*c.name) { c.name.to_string() } else { new.into() };
                got.push((name, rows.saturating_sub(1 + i), [R.to_frame_round(c.start), R.to_frame_round(c.end())]));
            }
        }
        let mut want: Vec<(String, usize, [i64; 2])> =
            d.boxes.iter().filter(|b| matches!(b.kind, DemoKind::Clip | DemoKind::Source) && b.after[1] > b.after[0]).map(|b| (b.name.to_string(), b.row as usize, b.after.map(|x| x as i64))).collect();
        got.sort();
        want.sort();
        assert_eq!(got, want, "{cmd}");
        // what it shows moves under its edges as it does in the film
        for b in d.boxes.iter().filter(|b| b.shows.is_some()) {
            let s = b.shows.unwrap();
            let c = |q: &Sequence| q.video[0].clips.iter().find(|c| &*c.name == b.name).map(|c| R.to_frame_round(c.src_in)).unwrap();
            assert_eq!(c(&q) - c(&after), (s[1] - s[0]) as i64, "{cmd}: the content goes the same way");
        }
        // a transition lies on the cut that it is drawn on, as long as it is
        for b in d.boxes.iter().filter(|b| b.kind == DemoKind::Transition) {
            let mid = (b.after[0] + b.after[1]) as i64 / 2;
            let c = after.video[0].clips.iter().find(|c| R.to_frame_round(c.start) == mid).unwrap_or_else(|| panic!("{cmd}: no cut at {mid}"));
            let t = c.head.as_ref().unwrap_or_else(|| panic!("{cmd}: no transition"));
            assert_eq!(R.to_frame_round(t.dur), (b.after[1] - b.after[0]) as i64, "{cmd}: how long");
        }
        // a fade is as long as it is drawn, at that end of its clip
        for b in d.boxes.iter().filter(|b| b.kind == DemoKind::Fade) {
            let c = after.video[0].clips.iter().find(|c| &*c.name == "B").unwrap();
            let [a, e] = b.after.map(|x| x as i64);
            let (head, tail) = (R.to_frame_round(c.fade_in), R.to_frame_round(c.fade_out));
            assert_eq!((head, tail), if a == R.to_frame_round(c.start) { (e - a, 0) } else { (0, e - a) }, "{cmd}");
        }
        // and the first picture is not the second one
        assert!(d.boxes.iter().any(|b| b.before != b.after || b.shows.is_some()) || cmd.starts_with("cut.split"), "{cmd}");
    }
}
/// The pointer rests on a button: its tooltip shows the demonstration, it moves and comes again; where no motion is wanted the two pictures stand above each other and
/// nothing is drawn again; a command without one has the tooltip as ever.
#[test]
fn a_tooltip_shows_it() {
    let Some(f) = movie() else { return };
    let one = Rig::new(None);
    let m = one.call("media_import", json!({"paths": [f]}));
    let id: Id = m["imported"][0]["id"].as_str().and_then(|s| s.trim_start_matches("media:").parse().ok()).unwrap();
    let media = (**one.app.engine.doc.snapshot().media.get(&id).unwrap()).clone();
    let d = &demos::ALL.iter().find(|x| x.0 == "cut.split").unwrap().1;
    for still in [false, true] {
        let mut r = Rig::new(Some(before(d, &media, &Project::default())));
        r.h.ui.opts.reduced_motion = Some(still);
        let button = r.h.tree().nodes.iter().find(|n| demos::of(&n.command).is_some() && !n.visible.is_empty() && n.role == Role::Button).cloned().unwrap_or_else(|| panic!("no button with a demonstration\n{}", r.h.dump()));
        let c = button.rect.center();
        r.run(&format!("mouse {} {}", c.x - 1.0, c.y));
        r.run(&format!("mouse {} {}", c.x, c.y));
        let mut seen = vec![];
        for _ in 0..200 {
            r.step(1.0 / 60.0);
            if let Some(n) = r.h.tree().nodes.iter().find(|n| n.path.ends_with("demo") && n.role == Role::Image) {
                seen.push((n.value.parse::<f32>().unwrap(), n.rect));
            }
        }
        assert!(seen.len() > 50, "{}: {}\n{}", button.command, seen.len(), r.h.dump());
        let tip = r.h.tree().nodes.iter().find(|n| n.role == Role::Tooltip).map(|n| n.rect).unwrap();
        assert!(tip.contains(seen[0].1.center()) && seen[0].1.h >= 24.0, "{tip:?} {:?}", seen[0]);
        let (lo, hi) = seen.iter().fold((1.0f32, 0.0f32), |(a, b), x| (a.min(x.0), b.max(x.0)));
        if still {
            assert_eq!((lo, hi), (0.0, 0.0));
            assert!(tip.h > seen[0].1.h * 2.0 + 18.0, "both of them: {tip:?}");
        } else {
            assert!(lo == 0.0 && hi == 1.0, "from its beginning to its end: {lo} {hi}");
            assert!(seen.windows(2).any(|w| w[1].0 < w[0].0), "and again");
        }
    }
    assert!(demos::of("app.settings").is_none() && demos::of("").is_none());
}
/// The list of first steps: marked when the project shows that a step was done, by whoever; its buttons run the commands; the demo project opens with it.
#[test]
fn first_steps_are_marked_by_the_project() {
    let mut r = Rig::new(None);
    let done = |r: &Rig| pn_views::guide::done(&r.app.engine.doc.snapshot()).into_iter().filter(|x| x.1).map(|x| x.0).collect::<Vec<_>>();
    assert!(done(&r).is_empty());
    r.run("command app.guide");
    let rows = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.path.contains("guide") && n.role == Role::Text).map(|n| (n.label.clone(), n.value.clone())).collect::<Vec<_>>();
    assert_eq!(rows(&r).len(), 10, "{}", r.h.dump());
    assert!(rows(&r).iter().all(|x| x.1.is_empty() && !x.0.is_empty()));
    assert_eq!(r.sh.s.sub.len() + r.sh.s.sel.len(), 1, "the application is what the Inspector shows: {:?}", r.sh.s.sel.to_vec());
    let Some(f) = movie() else { return };
    let m = r.call("media_import", json!({"paths": [f]}));
    let id = m["imported"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(done(&r), ["import"]);
    let p = r.call("place", json!({"source": {"media": id, "in": "0f", "duration": "100f", "video": true, "audio": false}}));
    let clip = format!("clip:{}", p["video"][0].as_str().unwrap().trim_start_matches("clip:"));
    assert_eq!(done(&r), ["import", "place"]);
    r.call("trim", json!({"op": "resize", "clip": clip, "edge": "head", "delta": "10f"}));
    assert_eq!(done(&r), ["import", "place", "trim"]);
    r.call("param_set", json!({"target": format!("node:{}/1", clip.trim_start_matches("clip:")), "values": {"exposure": 0.5}}));
    r.call("title", json!({"op": "add", "text": "Hello", "at": "0", "dur": "1s"}));
    assert!(done(&r).contains(&"title_step") && done(&r).contains(&"grade"), "{:?}", done(&r));
    r.call("render", json!({"op": "add", "path": std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("demos-{}/f.png", std::process::id())), "settings": {"kind": "image_sequence", "image_format": "png8"}, "start": false}));
    assert!(done(&r).contains(&"deliver"), "{:?}", done(&r));
    r.settle();
    r.run("command app.guide");
    assert_eq!(rows(&r).iter().filter(|x| x.1 == "Done").count(), done(&r).len(), "{:?}", rows(&r));
    // a button of it is the command
    let b = r.h.tree().nodes.iter().find(|n| n.path.contains("guide") && n.command == "page.deliver" || n.command == "page.deliver" && n.role == Role::Button).map(|n| n.path.clone()).unwrap();
    // (the list is longer than the Inspector is high)
    for _ in 0..40 {
        let n = r.h.tree().nodes.iter().find(|n| n.path == b).cloned().unwrap();
        if n.visible.h > n.rect.h - 1.0 {
            break;
        }
        r.run("scroll edit/inspector/body/scroll 0 -120");
    }
    r.run(&format!("click {b}"));
    assert_eq!(r.sh.s.page, Page::Deliver);
    // the demo project
    let mut r = Rig::new(None);
    pn_views::start::demo(&mut r.sh.s).unwrap();
    r.settle();
    let p = r.app.engine.doc.snapshot();
    let q = p.active().unwrap();
    assert!(q.video.iter().map(|t| t.clips.len()).sum::<usize>() >= 5 && !q.markers.is_empty(), "something on every page to try");
    assert!(p.media.values().all(|m| m.path.is_empty()), "no file is needed");
    assert_eq!(r.app.engine.doc.history().len(), 1, "what was built is where the history begins");
    let _ = Obj::App;
}
