//! The whole window without a window: pages, bars, panels, commands, keys, Esc, files, idling.
use pn_base::{Rect, Time};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Flags, Headless, Node, Role, Ui};
use pn_views::layout::{self, PanelId};
use pn_views::verbs::view::{CLUSTER, OVERLAYS};
use pn_views::{Kind, Obj, PAGES, Page, Shell, registry};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::time::Duration;

const SIZES: [(f32, f32); 3] = [(1280.0, 800.0), (1728.0, 1117.0), (2560.0, 1440.0)];
struct Rig {
    sh: Shell,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
}
/// Three generated clips of 2 s on a 25 fps timeline.
fn project(app: &App) {
    call(app, "timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
    for _ in 0..3 {
        call(
            app,
            "place",
            json!({"source": {"kind": "generator", "generator": pn_model::schemas::GENERATORS[0].id, "duration": "2"}, "mode": "append"}),
        );
    }
}
impl Rig {
    fn empty(w: f32, h: f32) -> Rig {
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let sh = Shell::new(App::new(Engine::new()));
        let mut h = Headless::new(w, h, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, _home };
        r.sh.s.page = Page::Edit;
        r.step();
        r
    }
    fn new(w: f32, h: f32) -> Rig {
        let mut r = Rig::empty(w, h);
        project(&r.sh.s.app);
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            self.step();
            std::thread::sleep(Duration::from_millis(4));
        }
        let Rig { sh, h, .. } = self;
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    /// What the file thread does is done when it says so.
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t0 = std::time::Instant::now();
        while !f(self) {
            assert!(t0.elapsed() < Duration::from_secs(60), "{what}");
            self.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        self.settle();
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        self.step();
    }
    /// Run a command of the registry, as a menu would.
    #[track_caller]
    fn cmd(&mut self, id: &str) {
        assert!(self.h.ui.cmds.get(id).is_some(), "no command {id}");
        assert_eq!(self.h.ui.cmds.reason(id), None, "{id}");
        self.h.ui.run(id);
        self.step();
        self.step();
    }
    fn page(&mut self, p: Page) {
        self.cmd(&format!("page.{}", p.id()));
        assert_eq!(self.sh.s.page, p);
        self.settle();
    }
    fn find(&self, path: &str) -> Option<&Node> {
        self.h.tree().find(path)
    }
    /// What must be the same on every page (G-13).
    fn state(&self) -> Value {
        let s = &self.sh.s;
        json!({
            "sel": s.sel.iter().map(|o| s.addr(o)).collect::<Vec<_>>(),
            "sub": s.sub.iter().map(|o| s.addr(o)).collect::<Vec<_>>(),
            "t": s.f.t.0, "rev": s.f.rev, "held": s.held, "tl": s.tl, "viewer": s.viewer, "toggles": s.toggles, "overlays": s.overlays,
            "playing": s.f.playing, "source": s.source.media,
        })
    }
    /// Everything in the bars as it can be seen: path, label, rectangle, state. Not which page is chosen.
    fn bars(&self) -> BTreeSet<String> {
        let nodes = &self.h.tree().nodes;
        let (w, h) = (self.h.ui.size().x, self.h.ui.size().y);
        let _ = w;
        nodes
            .iter()
            .filter(|n| n.visible.b() <= 40.0 || n.visible.y >= h - 30.5)
            .filter(|n| !n.visible.is_empty() && !n.path.contains("page."))
            .map(|n| {
                // numbers of the machine come and go while this runs; what they may not do is move their neighbours, so the places count
                let live = ["disk", "dropped", "gpu", "cache"].contains(&n.path.rsplit('/').next().unwrap_or(""));
                format!(
                    "{} {} {} {:?} {}",
                    n.path,
                    n.label,
                    if live { "" } else { &n.value },
                    (n.rect.x.round(), n.rect.y.round(), n.rect.w.round(), n.rect.h.round()),
                    n.reason
                )
            })
            .collect()
    }
}
fn clip(r: &Rig, i: usize) -> pn_base::Id {
    r.sh.s.seq().unwrap().video[0].clips[i].id
}

#[test]
fn pages_never_change_state() {
    let mut r = Rig::new(1728.0, 1117.0);
    let c = clip(&r, 1);
    r.sh.s.place_playhead(Time::from_secs(2.4), false);
    r.sh.s.click(Obj::Clip(c), None);
    r.cmd("toggle.snap");
    r.cmd("viewer.zebra");
    r.sh.s.tl.scale = 700.0;
    r.settle();
    let before = r.state();
    for p in PAGES.iter().chain(PAGES.iter().rev()) {
        r.page(*p);
        let mut now = r.state();
        // what a timeline shows depends on its width; what the person set does not
        now["tl"] = before["tl"].clone();
        // the Photo page shows no film: nothing of it is chosen there, and all of it is again on the next page
        if *p == Page::Photo {
            assert!(r.sh.s.seq().is_none() && r.sh.s.sel.is_empty());
            now["sel"] = before["sel"].clone();
        }
        assert_eq!(now, before, "on {}", p.id());
        assert_eq!(r.sh.s.tl.scale, 700.0);
    }
    r.page(Page::Color);
    r.page(Page::Edit);
    r.cmd("page.last");
    assert_eq!(r.sh.s.page, Page::Color);
}
#[test]
fn a_page_shows_one_overview() {
    for (w, h) in SIZES {
        let mut r = Rig::new(w, h);
        for p in PAGES {
            r.page(p);
            let shown = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.role == Role::Ruler && n.path.ends_with("overview")).map(|n| n.path.clone()).collect::<Vec<_>>();
            let v = shown(&r);
            assert!(v.len() <= 1, "{p:?} at {w}: {v:?}");
            if p == Page::Deliver {
                assert!(v.len() == 1 && layout::shown(&r.h.ui, p, PanelId::Timeline), "{v:?}");
                // without the timeline it stands under the picture
                r.h.ui.run("panel.timeline");
                r.settle();
                assert!(!layout::shown(&r.h.ui, p, PanelId::Timeline));
                assert_eq!(shown(&r).len(), 1, "at {w}");
                r.h.ui.run("panel.timeline");
                r.settle();
            }
        }
    }
}
#[test]
fn bars_are_identical_on_all_pages() {
    for (w, h) in SIZES {
        let mut r = Rig::new(w, h);
        // (all of them in the bar)
        r.page(Page::Cut);
        r.page(Page::Compose);
        r.page(Page::Media);
        let first = r.bars();
        assert!(first.len() > 25, "{} things in the bars", first.len());
        for p in PAGES {
            r.page(p);
            let now = r.bars();
            let mut d: Vec<_> = now.symmetric_difference(&first).collect();
            // photos have ways of their own to look at them, and nothing of film; what is there on both is at one place
            if p == Page::Photo {
                let both = ["viewer.compare", "viewer.bypass", "viewer.key"];
                // (what of film is not there leaves its place free)
                d.retain(|x| !["bottom/dropped ", "top/pipeline ", "top/resolution ", "top/rate ", "top/timeline "].iter().any(|k| x.starts_with(k)) || now.contains(*x));
                // (which album is open, and what is chosen of it)
                d.retain(|x| !["top/timelines ", "top/unsaved ", "bottom/hint "].iter().any(|k| x.starts_with(k)));
                d.retain(|x| !["toggle.", "play.", "object.", "viewer."].iter().any(|k| x.starts_with(&format!("bottom/{k}"))));
                let place = |v: &BTreeSet<String>, k: &str| v.iter().find(|x| x.starts_with(&format!("bottom/{k} "))).map(|x| x[x.find('(').unwrap()..=x.find(')').unwrap()].to_string());
                both.iter().for_each(|k| assert!(place(&now, k).is_some() && place(&now, k) == place(&first, k), "{k}"));
            }
            assert!(d.is_empty(), "{w}x{h} {}: {d:#?}", p.id());
        }
    }
}
#[test]
fn bars_fit_and_do_not_overlap() {
    for lang in Lang::ALL {
        for (w, h) in [(1180.0, 720.0), SIZES[0], SIZES[1], SIZES[2], (1180.0, 1900.0)] {
            let mut r = Rig::new(w, h);
            set_thread_lang(Some(lang));
            r.settle();
            let act = |n: &&Node| matches!(n.role, Role::Button | Role::Toggle | Role::Tab | Role::Header) && !n.visible.is_empty();
            let v: Vec<&Node> = r.h.tree().nodes.iter().filter(|n| n.rect.b() <= 40.0 || n.rect.y >= h - 30.5).filter(act).collect();
            assert!(v.len() > 12, "{lang:?} {w}x{h}: {}", v.len());
            for (i, a) in v.iter().enumerate() {
                assert!(a.rect.x >= 0.0 && a.rect.r() <= w + 0.5 && a.rect.b() <= h + 0.5, "{lang:?} {w}x{h}: {} {:?}", a.path, a.rect);
                for b in &v[i + 1..] {
                    let o = a.rect.inset(0.6).intersect(&b.rect.inset(0.6));
                    assert!(o.is_empty(), "{lang:?} {w}x{h}: {} {:?} and {} {:?}", a.path, a.rect, b.path, b.rect);
                }
            }
        }
    }
    set_thread_lang(Some(Lang::En));
}
#[test]
fn every_command_explains_itself() {
    let mut r = Rig::empty(1728.0, 1117.0);
    for full in [false, true] {
        if full {
            project(&r.sh.s.app);
            r.settle();
        }
        for p in PAGES {
            r.page(p);
            for d in registry::CMDS {
                let st = r.h.ui.cmds.state(d.id);
                if let Some(why) = &st.reason {
                    assert!(!why.trim().is_empty(), "{} on {}", d.id, p.id());
                }
                assert!(!r.h.ui.cmds.label(d.id).is_empty());
            }
        }
    }
    // ids are unique, both languages have names
    let mut seen = BTreeSet::new();
    for d in registry::CMDS {
        assert!(seen.insert(d.id), "{} twice", d.id);
        assert!(!d.en.is_empty() && !d.zh.is_empty(), "{}", d.id);
    }
}
/// Commands that start a render. They are run by `lists`, with a queue that is stopped, and those that can be done in a format
/// without an encoder by `what_the_window_renders_without_an_encoder`. No test that runs whatever commands there are runs them.
const RENDERS: [&str; 5] = ["job.quick", "job.render", "job.renderAll", "media.proxies", "media.transcode"];
/// What opens something on this Mac, or leaves it.
const OUTSIDE: [&str; 3] = ["window.fullscreen", "app.log", "media.eject"];
/// A window whose queue begins nothing: what a command queues waits there, and is seen. No encoder is reached, whatever is run.
fn stopped() -> Rig {
    let r = Rig::new(1728.0, 1117.0);
    r.sh.s.app.engine.exporter.close();
    r
}
impl Rig {
    /// What a command has started, also what goes on in the background until it is in the queue.
    fn queued(&mut self) -> Vec<String> {
        let t0 = std::time::Instant::now();
        while self.sh.s.tasks.running() > 0 && self.sh.s.app.engine.exporter.list().is_empty() && t0.elapsed() < Duration::from_secs(20) {
            self.step();
            std::thread::sleep(Duration::from_millis(2));
        }
        self.sh.s.app.engine.exporter.list().into_iter().map(|j| j.path).collect()
    }
}
/// A command either runs, or is unavailable and says why (G-73); none is accepted and ignored.
#[test]
fn no_command_does_nothing() {
    let (mut out, mut renders) = (vec![], vec![]);
    for d in registry::CMDS.iter().filter(|d| !OUTSIDE.contains(&d.id) && !RENDERS.contains(&d.id)) {
        let mut r = stopped();
        let c = clip(&r, 0);
        r.sh.s.click(Obj::Clip(c), None);
        r.settle();
        if r.h.ui.cmds.reason(d.id).is_some() {
            continue;
        }
        r.h.ui.run(d.id);
        r.step();
        if r.h.ui.hint().contains(pn_ui::prelude::tr("reason.not_built").text) {
            out.push(d.id);
        }
        if !r.queued().is_empty() {
            renders.push(d.id)
        }
    }
    assert!(out.is_empty(), "{out:?}");
    assert!(renders.is_empty(), "these start a render and are not in RENDERS: {renders:?}");
}
/// Everything that a command can change or say: the project, what is chosen and shown, what is remembered, what was asked of the system, the words.
fn seen(r: &mut Rig) -> Vec<(&'static str, String)> {
    let dump = r.h.dump();
    let hint = r.h.ui.hint().to_string();
    let persist = r.h.ui.persist.save();
    let pending = r.h.ui.commands_pending();
    let plat = r.h.platform();
    let asked = format!("{:?} {:?} {:?}", plat.log, plat.text, plat.windows.len());
    let s = &r.sh.s;
    vec![
        ("project", format!("{:?} {} {}", s.app.engine.doc.position(), s.app.engine.doc.revision(), s.app.engine.doc.opened())),
        ("state", r.state().to_string()),
        ("playing", format!("{:?} {:?}", s.playback().position(), s.app.engine.playback.is_playing())),
        ("window", dump),
        ("words", format!("{hint} {}", s.notices.len())),
        ("remembered", persist),
        ("settings", String::from_utf8_lossy(&s.prefs.bytes()).into_owned()),
        ("clipboard", s.app.clipboard().to_string()),
        ("asked", asked),
        ("tasks", format!("{} {pending}", s.tasks.list().len())),
        ("shown", format!("{:?} {} {} {:?}", s.page, s.open, s.win.panels.len(), s.pick.armed)),
        ("kept", format!("{:?}", s.app.engine.cache.settings())),
    ]
}
/// The rule of `enable` is true (mcp-registry): a command that can be run does something or says something, it never does nothing in silence; one that
/// cannot be run says why.
#[test]
fn what_can_be_run_does_something() {
    // as it is already, and that is seen: nothing to do is the answer
    const SO: &[&str] = &["play.stop", "page.edit", "page.color", "page.audio", "channel.rgb"];
    type Sit = (&'static str, Page, fn(&mut Rig));
    let sits: [Sit; 4] = [
        ("a clip on Edit", Page::Edit, |r| {
            let c = clip(r, 1);
            r.sh.s.click(Obj::Clip(c), None)
        }),
        ("nothing on Edit", Page::Edit, |r| {
            r.sh.s.sel.clear();
            r.sh.s.sub.clear()
        }),
        ("a clip on Color", Page::Color, |r| {
            let c = clip(r, 1);
            r.sh.s.click(Obj::Clip(c), None)
        }),
        ("a track on Audio", Page::Audio, |r| {
            let t = r.sh.s.seq().unwrap().video[0].id;
            r.sh.s.click(Obj::Track(t), None)
        }),
    ];
    let only = std::env::var("CMD").unwrap_or_default();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out = std::sync::Mutex::new((0usize, vec![]));
    let all: Vec<(usize, &str)> = (0..sits.len()).flat_map(|k| registry::CMDS.iter().map(move |d| (k, d.id))).filter(|x| !OUTSIDE.contains(&x.1) && !RENDERS.contains(&x.1) && x.1.contains(&only)).collect();
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| {
                while let Some((k, id)) = all.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let (name, page, act) = sits[*k];
                    let mut r = stopped();
                    r.page(page);
                    r.sh.s.place_playhead(Time::from_secs(2.6), false);
                    act(&mut r);
                    r.settle();
                    if r.h.ui.cmds.reason(id).is_some() {
                        continue;
                    }
                    // (nothing goes on by itself, once what was begun has come: pictures on a busy machine)
                    let t = std::time::Instant::now();
                    let mut before = seen(&mut r);
                    let still = loop {
                        r.settle();
                        let still = seen(&mut r);
                        if before == still || t.elapsed().as_secs() > 20 {
                            break still;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(50));
                        before = still;
                    };
                    let moved: Vec<&str> = before.iter().zip(&still).filter(|(a, b)| a != b).map(|(a, _)| a.0).collect();
                    r.h.ui.run(id);
                    r.step();
                    r.step();
                    let mut now = seen(&mut r);
                    let same = |now: &[(&str, String)]| still.iter().zip(now).filter(|(a, _)| !moved.contains(&a.0)).all(|(a, b)| a.1 == b.1);
                    if same(&now) {
                        r.settle();
                        now = seen(&mut r);
                    }
                    let mut o = out.lock().unwrap();
                    o.0 += 1;
                    if !only.is_empty() {
                        println!("{id} ({name}): {:?} {:?} {}", r.h.ui.said(), r.sh.s.subjects(), r.h.ui.hint());
                    }
                    if same(&now) && !SO.contains(id) {
                        o.1.push(format!("{id} ({name})"))
                    }
                    if moved.len() > 1 {
                        o.1.push(format!("{id} ({name}): {moved:?} move by themselves"))
                    }
                }
            });
        }
    });
    let (n, mut bad) = out.into_inner().unwrap();
    bad.sort();
    assert!(!only.is_empty() || n > 600, "{n}");
    assert!(bad.is_empty(), "{} of {n} do nothing and say nothing:\n{}", bad.len(), bad.join("\n"));
}
/// Every command that can be run there, each in a window of its own: those that put something into the queue, and what. Nothing begins.
fn starts(select: fn(&mut Rig)) -> std::collections::BTreeMap<&'static str, Vec<String>> {
    let mut first = stopped();
    select(&mut first);
    first.settle();
    let there: Vec<&str> = registry::CMDS.iter().map(|d| d.id).filter(|id| !OUTSIDE.contains(id) && first.h.ui.cmds.reason(id).is_none()).collect();
    assert!(there.len() > 60, "{} commands", there.len());
    let mut found = std::collections::BTreeMap::new();
    for id in there {
        let mut r = stopped();
        select(&mut r);
        (0..3).for_each(|_| r.step());
        assert_eq!(r.h.ui.cmds.reason(id), None, "{id}");
        r.h.ui.run(id);
        r.step();
        r.step();
        let q = r.queued();
        if !q.is_empty() {
            found.insert(id, q);
        }
        assert!(r.sh.s.app.engine.exporter.current().is_none(), "{id}: the queue is stopped");
    }
    found
}
/// The list is the commands that put something into the queue, whatever is selected, and no others: one that is new makes this red before it can
/// encode anything, and so does one on the list that starts nothing any more.
fn lists(select: fn(&mut Rig), want: &[&str]) -> std::collections::BTreeMap<&'static str, Vec<String>> {
    let found = starts(select);
    assert!(found.keys().eq(want.iter()), "{found:#?}, and not {want:?}");
    assert!(want.iter().all(|id| RENDERS.contains(id)), "{want:?}");
    found
}
// what starts a render in each of these; together they are RENDERS
const OF_A_CLIP: [&str; 1] = ["job.quick"];
const OF_MEDIA: [&str; 3] = ["job.quick", "media.proxies", "media.transcode"];
const OF_A_JOB: [&str; 3] = ["job.quick", "job.render", "job.renderAll"];
const OF_THE_DRAFT: [&str; 2] = ["job.quick", "job.render"];
#[test]
fn what_starts_a_render_is_on_the_list() {
    let all: BTreeSet<&str> = OF_A_CLIP.into_iter().chain(OF_MEDIA).chain(OF_A_JOB).chain(OF_THE_DRAFT).collect();
    assert_eq!(all, BTreeSet::from(RENDERS));
    assert!(RENDERS.iter().chain(&OUTSIDE).all(|id| registry::CMDS.iter().any(|d| d.id == *id)));
    let select = |r: &mut Rig| {
        let c = clip(r, 0);
        r.sh.s.click(Obj::Clip(c), None)
    };
    lists(select, &OF_A_CLIP);
}
#[test]
fn what_starts_a_render_of_media_is_on_the_list() {
    /// Ten pictures, outside of what Pounce keeps for itself.
    fn shot() -> std::path::PathBuf {
        static DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
        let dir = DIR.get_or_init(|| {
            let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("renders-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            for i in 0..10 {
                let px = vec![[0.1 * i as f32, 0.5, 0.3, 1.0]; 64 * 36];
                let p = pn_media::Image { w: 64, h: 36, px, color_space: "srgb".into() };
                pn_media::save_image(&dir.join(format!("shot_{i:04}.png")), &p, pn_media::ImageFormat::Png8, 1.0).unwrap();
            }
            dir
        });
        dir.join("shot_0000.png")
    }
    let select = |r: &mut Rig| {
        let o = call(&r.sh.s.app, "media_import", json!({"paths": [shot()], "as_sequence": true, "rate": "25"}));
        let id = o["imported"][0]["id"].as_str().unwrap_or_else(|| panic!("{o}"))[6..].parse().unwrap();
        r.sh.s.page = Page::Media;
        r.step();
        r.sh.s.sel.replace(Obj::Media(id))
    };
    let found = lists(select, &OF_MEDIA);
    // what they queue is what they say
    let of = |id: &str, word: &str| found[id].len() == 1 && found[id][0].contains(word);
    assert!(of("media.proxies", "/proxies/") && of("media.transcode", "/Transcoded/shot_0000"), "{found:#?}");
    std::fs::remove_dir_all(shot().parent().unwrap()).unwrap();
}
#[test]
fn what_starts_a_render_of_a_job_is_on_the_list() {
    let select = |r: &mut Rig| {
        let o = call(&r.sh.s.app, "render", json!({"op": "add", "start": false}));
        let id = o["job"].as_str().unwrap_or_else(|| panic!("{o}"))[4..].parse().unwrap();
        r.sh.s.page = Page::Deliver;
        r.step();
        r.sh.s.sel.replace(Obj::Job(id))
    };
    lists(select, &OF_A_JOB);
}
#[test]
fn what_starts_a_render_of_the_draft_is_on_the_list() {
    let select = |r: &mut Rig| {
        r.sh.s.page = Page::Deliver;
        r.step();
        r.sh.s.sel.replace(Obj::Job(0))
    };
    lists(select, &OF_THE_DRAFT);
}
/// What `stopped` is for, with a job that no encoder has anything to do with: it is queued, and stays so.
#[test]
fn a_stopped_queue_begins_nothing() {
    let mut r = stopped();
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("stopped-{}", std::process::id()));
    call(&r.sh.s.app, "render", json!({"op": "set", "job": "job:0", "values": {"kind": "audio_only", "audio": "pcm16", "location": dir, "file_name": "it"}}));
    r.settle();
    assert!(without_an_encoder(&pn_engine::job::draft(&r.sh.s.app.project())));
    r.cmd("job.quick");
    assert_eq!(r.queued(), [dir.join("it.wav").to_string_lossy().into_owned()]);
    for _ in 0..40 {
        r.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    let all = r.sh.s.app.engine.exporter.list();
    assert!(all.len() == 1 && all[0].state == pn_model::JobState::Queued && !dir.join("it.wav").exists(), "{:?}", all[0].state);
    let _ = std::fs::remove_dir_all(dir);
}
fn without_an_encoder(j: &pn_model::RenderJob) -> bool {
    use pn_engine::export::{ExportSettings, Kind};
    let s = ExportSettings::from_params(&j.params).unwrap();
    s.kind == Kind::AudioOnly || s.kind == Kind::ImageSequence && s.image_format == pn_media::ImageFormat::Png8
}
/// The commands of the queue, with jobs that no encoder has anything to do with: a sound, and pictures. (Proxies and transcodes are movies in one codec:
/// what they queue is in `what_starts_a_render_of_media_is_on_the_list`.)
#[test]
fn what_the_window_renders_without_an_encoder() {
    for id in ["job.quick", "job.render", "job.renderAll"] {
        for (kind, values) in [("sound", json!({"kind": "audio_only", "audio": "pcm16"})), ("pictures", json!({"kind": "image_sequence", "image_format": "png8", "size": [64, 36]}))] {
            let mut r = Rig::new(1728.0, 1117.0);
            let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("rendered-{}-{id}-{kind}", std::process::id()));
            let mut v = values;
            (v["location"], v["file_name"]) = (json!(dir), json!("it"));
            let app = r.sh.s.app.clone();
            call(&app, "render", json!({"op": "set", "job": "job:0", "values": v}));
            if id != "job.quick" {
                let o = app.call(&Ctx { actor: "person", ..Ctx::none() }, "render", json!({"op": "add", "start": false})).unwrap().json;
                let job = o["job"].as_str().unwrap()[4..].parse().unwrap();
                r.sh.s.page = Page::Deliver;
                r.settle();
                r.sh.s.sel.replace(Obj::Job(job));
            }
            r.settle();
            // before anything begins
            let p = app.project();
            assert!(without_an_encoder(&pn_engine::job::draft(&p)) && p.queue.iter().all(without_an_encoder), "{id} {kind}: a job that would be encoded");
            r.cmd(id);
            assert!(!app.engine.exporter.list().is_empty(), "{id} {kind}: {:?}", r.sh.s.notices.iter().map(|n| &n.text).collect::<Vec<_>>());
            r.until(&format!("{id} {kind}"), |r| r.sh.s.app.engine.exporter.list().iter().any(|j| !j.live()));
            let all = app.engine.exporter.list();
            assert!(all.len() == 1 && all[0].state == pn_model::JobState::Done, "{id} {kind}: {:?} {}", all[0].state, all[0].error);
            let files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).collect();
            let n = |x: &str| files.iter().filter(|f| f.extension().is_some_and(|e| e == x)).count();
            assert!(if kind == "sound" { n("wav") == 1 } else { n("png") == 150 }, "{id} {kind}: {files:?}");
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}
#[test]
fn no_key_conflicts() {
    let r = Rig::new(1280.0, 800.0);
    let c = r.h.ui.cmds.conflicts();
    assert!(c.is_empty(), "{c:?}");
}
#[test]
fn escape_ladder() {
    let mut r = Rig::new(1728.0, 1117.0);
    let c = clip(&r, 0);
    r.sh.s.click(Obj::Clip(c), None);
    r.settle();
    r.sh.s.win.max = Some(PanelId::Timeline);
    r.settle();
    r.cmd("app.palette");
    r.settle();
    assert!(r.h.ui.any_popup(), "palette");
    r.run("key escape");
    r.settle();
    assert!(!r.h.ui.any_popup(), "popover first");
    assert!(!r.sh.s.sel.is_empty() && r.sh.s.win.max.is_some());
    r.run("key escape");
    assert!(r.sh.s.sel.is_empty(), "selection next");
    assert!(r.sh.s.win.max.is_some());
    r.run("key escape");
    assert_eq!(r.sh.s.win.max, None, "then the maximised panel");
    r.run("key escape");
    let rev = r.sh.s.f.rev;
    r.run("key escape");
    assert_eq!(r.sh.s.f.rev, rev, "Esc never edits");
}
#[test]
fn idle_is_still() {
    for p in PAGES {
        let mut r = Rig::new(1728.0, 1117.0);
        r.page(p);
        for _ in 0..40 {
            r.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut moved = 0;
        for _ in 0..60 {
            r.step();
            moved += r.h.ui.out.repaint as usize;
        }
        assert_eq!(moved, 0, "{} asks for frames while nothing happens", p.id());
    }
}
#[test]
fn toggles_are_one_truth() {
    let mut r = Rig::new(1728.0, 1117.0);
    // (a soft proof is of photos alone)
    for id in CLUSTER.iter().chain(&OVERLAYS).filter(|i| !matches!(**i, "object.solo" | "viewer.proof")) {
        let on = r.h.ui.cmds.is_on(id);
        let rev = r.sh.s.f.rev;
        r.cmd(id);
        r.settle();
        assert_ne!(r.h.ui.cmds.is_on(id), on, "{id}");
        assert_eq!(r.sh.s.f.rev, rev, "{id} is no edit");
        r.cmd(id);
        r.settle();
        assert_eq!(r.h.ui.cmds.is_on(id), on, "{id}");
    }
}
#[test]
fn panels_open_anywhere() {
    for p in PAGES {
        let mut r = Rig::new(1728.0, 1117.0);
        r.page(p);
        for id in layout::COMMANDS {
            let c = id.command();
            if r.h.ui.cmds.reason(c).is_some() {
                continue;
            }
            let on = layout::shown(&r.h.ui, p, id);
            r.cmd(c);
            r.settle();
            assert_ne!(layout::shown(&r.h.ui, p, id), on, "{c} on {}", p.id());
            r.cmd(c);
            r.settle();
            assert_eq!(layout::shown(&r.h.ui, p, id), on, "{c} on {}", p.id());
        }
        r.cmd("layout.reset");
        r.settle();
    }
}
#[test]
fn titles_drag_panels_between_docks() {
    let mut r = Rig::new(1728.0, 1117.0);
    r.page(Page::Color);
    let (from, to) = (r.sh.s.win.rect_of(PanelId::Scopes).unwrap(), r.sh.s.win.rect_of(PanelId::Nodes).unwrap());
    let drag = |r: &mut Rig, from: Rect, to: Rect| {
        let a = pn_base::vec2(from.x + 20.0, from.y + 14.0);
        r.h.mouse_move(a.x, a.y);
        r.step();
        r.h.mouse_down(a.x, a.y);
        r.step();
        for i in 1..=8 {
            let p = a + (to.center() - a) * (i as f32 / 8.0);
            r.h.mouse_move(p.x, p.y);
            r.step();
        }
        let c = to.center();
        r.h.mouse_up(c.x, c.y);
        r.settle();
    };
    drag(&mut r, from, to);
    assert_eq!(layout::tabs(&r.h.ui, Page::Color, "CO3"), [PanelId::Nodes, PanelId::Scopes]);
    assert!(layout::shown(&r.h.ui, Page::Color, PanelId::Scopes));
    let big = r.sh.s.win.rect_of(PanelId::Scopes).unwrap();
    assert!(big.h > from.h + to.h - 60.0, "it has the space of both: {big:?}");
    // not across sides
    let (s, v) = (r.sh.s.win.rect_of(PanelId::Scopes).unwrap(), r.sh.s.win.rect_of(PanelId::Viewer).unwrap());
    drag(&mut r, s, v);
    assert_eq!(layout::dock_of(&r.h.ui, Page::Color, PanelId::Scopes), Some("CO3"));
    r.cmd("layout.reset");
    r.settle();
    assert_eq!(r.sh.s.win.rect_of(PanelId::Scopes), Some(from));
}
#[test]
fn maximise_and_back() {
    let mut r = Rig::new(1728.0, 1117.0);
    let full = r.sh.s.win.rect_of(PanelId::Timeline).unwrap();
    let c = full.center();
    r.h.mouse_move(c.x, c.y);
    r.step();
    r.run("key `");
    r.settle();
    assert_eq!(r.sh.s.win.max, Some(PanelId::Timeline));
    let big = r.sh.s.win.rect_of(PanelId::Timeline).unwrap();
    assert!(big.w >= 1727.0 && big.h > 1000.0, "{big:?}");
    r.run("key `");
    r.settle();
    assert_eq!(r.sh.s.win.rect_of(PanelId::Timeline), Some(full));
}
#[test]
fn undo_brings_the_selection_back() {
    let mut r = Rig::new(1728.0, 1117.0);
    let (a, b) = (clip(&r, 0), clip(&r, 2));
    r.sh.s.click(Obj::Clip(b), None);
    r.settle();
    r.cmd("object.remove");
    assert_eq!(r.sh.s.seq().unwrap().video[0].clips.len(), 2);
    r.sh.s.click(Obj::Clip(a), None);
    r.settle();
    r.cmd("edit.undo");
    r.settle();
    assert_eq!(r.sh.s.ids(Kind::Clip), vec![b], "the selection before the step");
    assert_eq!(r.sh.s.seq().unwrap().video[0].clips.len(), 3);
    r.cmd("edit.redo");
    r.settle();
    assert_eq!(r.sh.s.seq().unwrap().video[0].clips.len(), 2);
    assert!(r.sh.s.sel.is_empty() || !r.sh.s.ids(Kind::Clip).contains(&b));
}
#[test]
fn undo_out_of_sight_offers_to_go_there() {
    let mut r = Rig::new(1728.0, 1117.0);
    let b = clip(&r, 2);
    r.sh.s.click(Obj::Clip(b), None);
    r.settle();
    r.cmd("object.remove");
    r.sh.s.place_playhead(Time::ZERO, false);
    r.sh.s.tl.scale = 4000.0;
    r.sh.s.tl.origin = Time::ZERO;
    r.settle();
    r.cmd("edit.undo");
    r.settle();
    assert_eq!(r.sh.s.f.t, Time::ZERO, "the playhead stays (G-10)");
    let t = r.sh.s.win.change.expect("offered");
    assert_eq!(t, Time::from_secs(4.0));
    r.h.ui.run("undo.goToIt");
    r.step();
    r.settle();
    assert_eq!(r.sh.s.f.t, t);
}
#[test]
fn file_commands() {
    let dir = std::env::temp_dir().join(format!("pounce-shell-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("A.pounce");
    let mut r = Rig::new(1728.0, 1117.0);
    r.h.platform().save_answers.push_back(Some(path.clone()));
    r.cmd("project.save");
    r.until("saved", |r| path.exists() && !r.sh.s.f.p.path.is_empty());
    assert_eq!(std::path::Path::new(&r.sh.s.f.p.path).file_name().unwrap(), "A.pounce");
    r.cmd("project.new");
    r.until("a new one", |r| r.sh.s.f.p.sequences.is_empty() && r.sh.s.f.p.path.is_empty());
    assert!(r.sh.s.sel.is_empty());
    r.h.platform().open_answers.push_back(vec![path.clone()]);
    r.cmd("project.open");
    r.until("opened", |r| !r.sh.s.f.p.sequences.is_empty());
    assert_eq!(r.sh.s.f.p.sequences.len(), 1);
    assert_eq!(r.sh.s.seq().unwrap().video[0].clips.len(), 3);
    r.cmd("project.close");
    r.until("start panel", |r| !r.sh.s.open);
    assert!(r.h.ui.cmds.reason("page.color").is_some(), "explains that nothing is open");
    let _ = std::fs::remove_dir_all(dir);
}
#[test]
fn the_shell_obeys_the_specification() {
    let mine = |p: &str| {
        ["top/", "bottom/", "start", "palette", "keyboard", "history", "pop."].iter().any(|k| p.starts_with(k))
            || registry::CMDS.iter().any(|d| d.id == p)
    };
    for (w, h) in SIZES {
        let mut r = Rig::new(w, h);
        let Rig { sh, h, .. } = &mut r;
        let v: Vec<String> = h.consistency_audit(&mut |ui| sh.ui(ui)).iter().filter(|v| mine(&v.path)).map(|v| v.to_string()).collect();
        assert!(v.is_empty(), "{w}: {v:#?}");
    }
}
#[test]
fn every_page_at_every_size() {
    for lang in [Lang::Zh, Lang::En] {
        for (w, h) in SIZES {
            let mut r = Rig::new(w, h);
            set_thread_lang(Some(lang));
            for p in PAGES {
                r.page(p);
                let shown: Vec<(PanelId, Rect)> = r.sh.s.win.rects.clone();
                assert!(shown.len() >= if p == Page::Cut { 3 } else { 4 }, "{} panels on {}", shown.len(), p.id());
                for (id, a) in &shown {
                    assert!(
                        a.w >= 40.0 && a.h >= 20.0 && a.x >= -0.5 && a.r() <= w + 0.5 && a.y >= 37.5 && a.b() <= h - 29.5,
                        "{lang:?} {w}x{h} {}: {id:?} {a:?}",
                        p.id()
                    );
                }
                for (i, (ia, a)) in shown.iter().enumerate() {
                    for (ib, b) in &shown[i + 1..] {
                        assert!(a.inset(1.0).intersect(&b.inset(1.0)).is_empty(), "{w}x{h} {}: {ia:?} {a:?} over {ib:?} {b:?}", p.id());
                    }
                }
                let n =
                    r.h.tree()
                        .nodes
                        .iter()
                        .filter(|n| n.flags.has(Flags::UNAVAILABLE) && n.reason.is_empty() && !n.visible.is_empty())
                        .map(|n| n.path.clone())
                        .collect::<Vec<_>>();
                assert!(n.is_empty(), "unavailable without a reason: {n:?}");
            }
        }
    }
    set_thread_lang(Some(Lang::En));
}

/// Requests of agents come on their own threads and are answered by frames of the interface (I-11, G-16).
#[test]
fn agents_drive_the_interface() {
    let mut r = Rig::new(1440.0, 900.0);
    let app = r.sh.s.app.clone();
    *app.ui.write() = Some(r.sh.host.clone());
    let mut paint = pn_ui::render::Renderer::new().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let id = clip(&r, 0);
    let agent = std::thread::spawn(move || {
        let ctx = Ctx { actor: "agent:test", ..Ctx::none() };
        let ok = |tool: &str, a: Value| app.call(&ctx, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
        assert_eq!(ok("ui_control", json!({"op": "state"})).json["page"], "edit");
        ok("ui_control", json!({"op": "page", "name": "color"}));
        assert_eq!(ok("ui_control", json!({"op": "state"})).json["page"], "color");
        // an element by its path, as a person would
        ok("ui_control", json!({"op": "act", "path": "bottom/page.edit"}));
        assert_eq!(ok("ui_control", json!({"op": "state"})).json["page"], "edit");
        ok("ui_control", json!({"op": "select", "objects": [format!("clip:{id}")]}));
        assert_eq!(ok("ui_control", json!({"op": "state"})).json["selection"][0]["address"], format!("clip:{id}"));
        ok("ui_control", json!({"op": "seek", "at": "1"}));
        ok("command_run", json!({"id": "cut.split"}));
        assert_eq!(app.engine.doc.snapshot().active().unwrap().video[0].clips.len(), 4);
        ok("command_run", json!({"id": "marker.add", "value": "green \"fix flare\""}));
        let m = app.engine.doc.snapshot().active().unwrap().markers.clone();
        assert!(m.iter().any(|m| m.name == "fix flare"), "{m:?}");
        ok("ui_control", json!({"op": "set_view", "values": {"toggle.snap": false, "panel.scopes": true}}));
        // tiles of the viewer (color-split-compare)
        assert_eq!(ok("ui_control", json!({"op": "split"})).json, json!({"mode": "off", "value": "grid"}));
        for m in ["versions", "stills", "clips", "neighbours", "reference", "lightbox"] {
            assert_eq!(ok("ui_control", json!({"op": "split", "mode": m, "value": "parts"})).json, json!({"mode": m, "value": "parts"}));
            assert_eq!(ok("ui_control", json!({"op": "split"})).json["mode"], m, "it stays");
        }
        assert_eq!(ok("ui_control", json!({"op": "split", "mode": "off", "value": "grid"})).json, json!({"mode": "off", "value": "grid"}));
        let st = ok("ui_control", json!({"op": "state"})).json;
        assert_eq!(st["toggles"]["toggle.snap"], false);
        assert!(st["panels"].as_array().unwrap().iter().any(|p| p == "scopes"));
        ok("ui_control", json!({"op": "script", "value": "command app.palette\nwait 0.1\ntype split\nkey escape"}));
        let t = ok("command_run", json!({"id": "ui_snapshot", "args": {"kind": "tree"}})).json.to_string();
        assert!(t.contains("bottom/page.edit") && t.contains("top/agent"), "{}", &t[..400.min(t.len())]);
        let o = ok("command_run", json!({"id": "ui_snapshot", "args": {"kind": "image", "panel": "viewer"}}));
        assert!(o.images[0].bytes.starts_with(b"\x89PNG"));
        // wrong requests say what is right
        for (t, a, want) in [
            ("ui_control", json!({"op": "page", "name": "fusion"}), "deliver"),
            ("command_run", json!({"id": "cut.splt"}), "cut.split"),
            ("ui_control", json!({"op": "act", "path": "no/such/thing"}), "no widget"),
            ("ui_control", json!({"op": "set_view", "values": {"toggle.nope": true}}), "toggle.nope"),
            ("ui_control", json!({"op": "split", "mode": "all"}), "neighbours"),
            ("ui_control", json!({"op": "split", "mode": "clips", "value": "wide"}), "grid or parts"),
        ] {
            let e = format!("{:#}", app.call(&ctx, t, a.clone()).err().expect("refused"));
            assert!(e.contains(want), "{a}: {e}");
        }
        let _ = tx.send(());
    });
    let t0 = std::time::Instant::now();
    while rx.try_recv().is_err() && !agent.is_finished() {
        assert!(t0.elapsed().as_secs() < 120, "no answer");
        let host = r.sh.host.clone();
        for e in host.replay(&mut r.h.ui) {
            r.h.event(e);
        }
        r.step();
        host.after(&mut r.h.ui, &mut paint);
        std::thread::sleep(Duration::from_millis(2));
    }
    if let Err(e) = agent.join() {
        std::panic::resume_unwind(e);
    }
    *r.sh.s.app.ui.write() = None;
}

/// Words of the interface are whole in both languages at every interface size; names of clips and files may be shortened.
#[test]
fn words_of_the_interface_are_never_cut() {
    let words: BTreeSet<String> = pn_views::strings::tables().into_iter().flatten().flat_map(|e| [e.1.to_string(), e.2.to_string()]).collect();
    let mut bad = BTreeSet::new();
    for lang in [Lang::Zh, Lang::En] {
        for (w, h, scale, density) in [(1440.0, 900.0, 1.0, 0), (1728.0, 1117.0, 1.0, 0), (2560.0, 1440.0, 1.5, 0), (1440.0, 900.0, 1.0, 1), (1728.0, 1117.0, 1.0, 1)] {
            let mut r = Rig::new(w, h);
            let mut p = r.sh.s.prefs.clone();
            (p.ui_scale, p.density, p.language) = (scale, density, if lang == Lang::Zh { 1 } else { 2 });
            r.sh.s.set_prefs(p);
            set_thread_lang(Some(lang));
            let c = clip(&r, 0);
            r.sh.s.click(Obj::Clip(c), None);
            r.settle();
            for page in PAGES {
                r.page(page);
                r.h.ui.draw.text.cut = Some(vec![]);
                r.step();
                r.step();
                for s in r.h.ui.draw.text.cut.take().unwrap_or_default() {
                    // (and what is made of digits)
                    let number = s.chars().any(|c| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_digit() || " .:;%°+-−×/∞dBLUFSTP".contains(c));
                    if words.contains(&s) || number {
                        bad.insert(format!("{lang:?} {w}x{h} at {:.0} % density {density} {}: {s}", scale * 100.0, page.id()));
                    }
                }
            }
        }
    }
    set_thread_lang(Some(Lang::En));
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Where the panels stand on every page at two sizes of a window. After a deliberate change: POUNCE_BLESS=1, and look at the pictures.
#[test]
fn layouts_are_the_golden_ones() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/layouts.txt");
    let mut now = String::new();
    for (w, h) in [(1440.0, 900.0), (1728.0, 1117.0)] {
        let mut r = Rig::new(w, h);
        for page in PAGES {
            r.page(page);
            let mut l: Vec<String> = r.sh.s.win.rects.iter().map(|(id, a)| format!("{w}x{h} {} {} {:.0} {:.0} {:.0} {:.0}", page.id(), id.id(), a.x, a.y, a.w, a.h)).collect();
            l.sort();
            now += &l.join("\n");
            now.push('\n')
        }
    }
    if std::env::var_os("POUNCE_BLESS").is_some() {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, &now).unwrap();
    }
    let want = std::fs::read_to_string(&file).unwrap_or_default();
    let (a, b): (BTreeSet<&str>, BTreeSet<&str>) = (now.lines().collect(), want.lines().collect());
    assert!(a == b, "new {:#?}\ngone {:#?}", a.difference(&b).collect::<Vec<_>>(), b.difference(&a).collect::<Vec<_>>());
}
/// An agent that may press every button still cannot give itself rights: its gestures do not change what only the person decides about,
/// and do not answer its own requests. The same buttons work for a person.
#[test]
fn gestures_of_agents_do_not_change_the_persons_settings() {
    let mut r = Rig::new(1728.0, 1117.0);
    let app = r.sh.s.app.clone();
    *app.ui.write() = Some(r.sh.host.clone());
    pn_views::prefs::install(&app);
    r.cmd("app.settings");
    r.settle();
    let button = |r: &Rig, end: &str| -> String {
        r.h.tree().nodes.iter().find(|n| n.path.ends_with(end)).unwrap_or_else(|| panic!("no {end}")).path.clone()
    };
    let (allow, refuse, size) = (button(&r, "agent_rights/value/allow"), button(&r, "agent_rights/value/refuse"), button(&r, "contrast/value/on"));
    // how far above the end of the Inspector these buttons are: in the middle of what is seen
    let back = {
        let of = |p: &str| r.h.tree().nodes.iter().find(|n| n.path == p).map(|n| n.rect).unwrap();
        let end = r.h.tree().nodes.iter().filter(|n| n.path.starts_with("edit/inspector/body/scroll/")).map(|n| n.rect.y + n.rect.h).fold(0.0, f32::max);
        (end - of(&allow).y - of("edit/inspector/body/scroll").h * 0.5).max(0.0).round()
    };
    let mut paint = pn_ui::render::Renderer::new().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let (a, pressed) = (app.clone(), [allow.clone(), refuse.clone()]);
    let agent = std::thread::spawn(move || {
        let ctx = Ctx { actor: "agent:test", ..Ctx::none() };
        let value = |id: &str| a.call(&ctx, "prefs", json!({"op": "get", "keys": [id]})).unwrap().json["settings"][0]["value"].clone();
        let press = |p: &str| a.call(&ctx, "ui_control", json!({"op": "act", "path": p})).unwrap_or_else(|e| panic!("{p}: {e:#}"));
        // a setting that is not the person's alone: the gesture works
        assert_eq!(value("contrast"), "system");
        press(&size);
        assert_eq!(value("contrast"), "on", "the gestures of this test change nothing at all");
        a.call(&ctx, "ui_control", json!({"op": "script", "value": "scroll edit/inspector/body/scroll 0 -9000\nwait 0.3\n".to_string() + &format!("scroll edit/inspector/body/scroll 0 {back}\nwait 0.3")})).unwrap();
        // the person's own: the gesture is answered by what it did not do (V-6)
        let told = |v: Value| format!("{:#}", a.call(&ctx, "ui_control", v).err().expect("an answer like a success"));
        // (down the list to it)
        let mut far = 0;
        while told(json!({"op": "act", "path": pressed[0]})).contains("out of view") {
            far += 1;
            assert!(far < 60, "it is not in the list");
            a.call(&ctx, "ui_control", json!({"op": "script", "value": "scroll edit/inspector/body/scroll 0 60\nwait 0.3"})).unwrap();
        }
        for p in &pressed {
            let e = told(json!({"op": "act", "path": p}));
            assert!(e.contains("did nothing") && e.contains("the person at this Mac decides"), "{e}");
            assert_eq!(value("agent_rights"), "ask", "{p}");
            let e = told(json!({"op": "script", "value": format!("wait 0.1\nclick {p}\nwait 0.1\nkey return")}));
            assert!(e.contains("step 2 of 4") && e.contains("the person at this Mac decides"), "{e}");
            assert_eq!(value("agent_rights"), "ask", "{p}");
        }
        let _ = tx.send(());
    });
    let t0 = std::time::Instant::now();
    while rx.try_recv().is_err() && !agent.is_finished() {
        assert!(t0.elapsed().as_secs() < 120, "no answer");
        let host = r.sh.host.clone();
        for e in host.replay(&mut r.h.ui) {
            r.h.event(e);
        }
        r.step();
        host.after(&mut r.h.ui, &mut paint);
        std::thread::sleep(Duration::from_millis(2));
    }
    if let Err(e) = agent.join() {
        std::panic::resume_unwind(e);
    }
    // the person presses the same button a moment later
    std::thread::sleep(Duration::from_millis(450));
    r.step();
    r.run(&format!("click {allow}"));
    assert_eq!(r.sh.s.prefs.agent_rights, 1, "the button works");
    *r.sh.s.app.ui.write() = None;
}
/// The monitoring offset of the output device: a command, a row of the settings, and the player has it.
#[test]
fn the_offset_of_the_output_device_is_a_setting() {
    let mut r = Rig::new(1728.0, 1117.0);
    let app = r.sh.s.app.clone();
    app.engine.sound.set_silent();
    let p = app.engine.sound.player().unwrap().clone();
    *app.ui.write() = Some(r.sh.host.clone());
    pn_views::prefs::install(&app);
    r.sh.s.prefs.sounding = String::new();
    r.cmd("app.settings");
    r.settle();
    let row = r.h.tree().nodes.iter().find(|n| n.path.ends_with("audio_offset/value")).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    r.run(&format!("set {row} 120"));
    assert_eq!(p.offset(), 120.0);
    // into sight, wherever it lies among the settings: a hand presses what it sees
    let group = row.split("/group.").next().unwrap().to_string() + "/playback";
    let page = row.split("/group.").next().unwrap().rsplit_once('/').unwrap().0.to_string();
    for _ in 0..8 {
        let seen = |p: &str| r.h.tree().find(p).is_some_and(|n| n.visible.h >= 10.0);
        if seen(&row) {
            break;
        }
        let over = if seen(&group) { group.clone() } else { r.h.tree().nodes.iter().find(|n| n.path.starts_with(&page) && n.visible.h >= 10.0).map(|n| n.path.to_string()).unwrap() };
        r.run(&format!("scroll {over} 0 -160"));
        r.settle();
    }
    assert!(!r.h.dump().lines().any(|l| l.starts_with(&row) && l.contains("offscreen")), "{}", r.h.dump());
    // while the hand is down only the number moves; the sound starts again once
    // (a part of it that is seen)
    let at = r.h.tree().find(&row).unwrap().visible.center();
    let n = |r: &Rig| r.sh.s.prefs.offset("");
    r.run(&format!("mouse {0} {1}\ndown {0} {1}\nmouse {2} {1}\nmouse {3} {1}", at.x, at.y, at.x + 8.0, at.x + 30.0));
    assert!(n(&r) != 120.0 && p.offset() == 120.0, "{} {}", n(&r), p.offset());
    r.run(&format!("up {} {}", at.x + 30.0, at.y));
    assert!(p.offset() == n(&r) && p.offset() != 120.0, "{} {}", n(&r), p.offset());
    // Esc takes it back
    let was = p.offset();
    r.run(&format!("mouse {0} {1}\ndown {0} {1}\nmouse {2} {1}\nmouse {3} {1}\nkey escape\nup {3} {1}", at.x, at.y, at.x + 8.0, at.x + 30.0));
    assert_eq!((n(&r), p.offset()), (was, was));
    // the command, from an agent too: it is nobody's right
    let (tx, rx) = std::sync::mpsc::channel();
    let a = app.clone();
    std::thread::spawn(move || {
        let ctx = Ctx { actor: "agent:test", ..Ctx::none() };
        let set = a.call(&ctx, "prefs", json!({"op": "set", "values": {"audio_offset": -75}})).map(|o| o.json);
        let get = a.call(&ctx, "prefs", json!({"op": "get", "keys": ["audio_offset"]})).map(|o| o.json);
        let stats = a.call(&ctx, "perf_stats", json!({})).map(|o| o.json);
        let _ = tx.send((set, get, stats));
    });
    let t0 = std::time::Instant::now();
    let (set, get, stats) = loop {
        if let Ok(x) = rx.try_recv() {
            break x;
        }
        assert!(t0.elapsed().as_secs() < 60, "no answer");
        let host = r.sh.host.clone();
        for e in host.replay(&mut r.h.ui) {
            r.h.event(e);
        }
        r.step();
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(set.unwrap()["changed"]["audio_offset"]["to"], -75);
    assert_eq!(get.unwrap()["settings"][0]["value"], -75);
    assert_eq!(stats.unwrap()["av_sync"]["monitoring_offset_ms"], -75.0);
    assert_eq!(p.offset(), -75.0);
    r.run("wait 0.1");
    let shown = r.h.tree().find(&row).unwrap().value.clone();
    assert!(shown.contains("75"), "{shown}");
    *r.sh.s.app.ui.write() = None;
}
/// A right that an agent does not have is not reached by operating the interface either: the palette, keys, buttons.
#[test]
fn the_interface_lends_agents_no_rights() {
    use pn_engine::files::{Volume, VolumeKind};
    let mut r = Rig::new(1728.0, 1117.0);
    let app = r.sh.s.app.clone();
    *app.ui.write() = Some(r.sh.host.clone());
    let desk = r.sh.s.agent.clone();
    pn_views::agent::install(&app, &desk);
    let opened = app.engine.doc.opened();
    let mut paint = pn_ui::render::Renderer::new().unwrap();
    // the person lets this agent operate the interface, for the session
    let say_yes = |desk: &pn_views::agent::Desk| {
        for q in desk.waiting() {
            assert_eq!(q.class, pn_views::agent::Class::Interface, "{}", q.what);
            desk.answer(q.id, true, true)
        }
    };
    let a = app.clone();
    let agent = std::thread::spawn(move || {
        let ctx = Ctx { actor: "agent:test", ..Ctx::none() };
        for script in ["key cmd+k\nwait 0.1\ntype new project\nwait 0.1\nkey return\nwait 0.2", "key cmd+n\nwait 0.2", "key shift+cmd+w\nwait 0.2"] {
            let e = format!("{:#}", a.call(&ctx, "ui_control", json!({"op": "script", "value": script})).err().expect("an answer like a success"));
            assert!(e.contains("did nothing") && e.contains("by operating the interface"), "{script}: {e}");
        }
    });
    let t0 = std::time::Instant::now();
    let mut tried = false;
    while !agent.is_finished() {
        assert!(t0.elapsed().as_secs() < 60, "no answer");
        let host = r.sh.host.clone();
        for e in host.replay(&mut r.h.ui) {
            r.h.event(e);
        }
        say_yes(&desk);
        r.step();
        host.after(&mut r.h.ui, &mut paint);
        // while it operates: a disk, and a file that this session did not make
        if r.sh.s.driven && !tried {
            tried = true;
            let v = Volume { path: "/Volumes/pn-none".into(), name: "none".into(), kind: VolumeKind::External, total: 0, free: 0, read_only: true, fs: "exfat".into(), card: None };
            // (not a gesture of the script)
            let s = &mut r.sh.s;
            r.h.ui.doing(9999, |ui| pn_views::verbs::eject::eject(s, ui, &v));
            assert!(r.h.ui.take_held_back(9999).is_some_and(|w| w.contains("by operating the interface")));
            assert!(r.sh.s.media.ejecting.is_empty());
            let e = app.call(&Ctx { actor: "person", ..Ctx::none() }, "media_release", json!({"volume": "/Volumes/pn-none", "eject": true})).err().unwrap();
            assert!(format!("{e:#}").contains("by operating the interface"), "{e:#}");
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    if let Err(e) = agent.join() {
        std::panic::resume_unwind(e);
    }
    assert!(tried, "the test did nothing");
    assert_eq!((app.engine.doc.opened(), r.sh.s.open), (opened, true), "the project is the one that was open");
    assert!(r.sh.s.notices.iter().any(|n| n.text.contains("by operating the interface")), "it is said");
    // the person does the same a moment later
    std::thread::sleep(Duration::from_millis(450));
    r.step();
    r.run("key cmd+n");
    r.settle();
    assert!(!r.sh.s.driven && (app.engine.doc.opened() > opened || !r.sh.s.win.ask.is_empty() || r.sh.s.files.busy()), "the person may");
    *r.sh.s.app.ui.write() = None;
}
/// A request of an agent is answered by the person: pressed by the agent's own gestures, "Allow once" does nothing.
#[test]
fn agents_do_not_answer_their_own_requests() {
    let mut r = Rig::new(1728.0, 1117.0);
    let app = r.sh.s.app.clone();
    *app.ui.write() = Some(r.sh.host.clone());
    pn_views::prefs::install(&app);
    // the person lets agents operate the interface
    let mut p = r.sh.s.prefs.clone();
    p.agent_rights = 1;
    r.sh.s.set_prefs(p);
    let desk = r.sh.s.agent.clone();
    desk.set_rights(1);
    pn_views::agent::install(&app, &desk);
    let mut paint = pn_ui::render::Renderer::new().unwrap();
    let a = app.clone();
    let asking = std::thread::spawn(move || a.call(&Ctx { actor: "agent:test", ..Ctx::none() }, "prefs", json!({"op": "set", "values": {"agent_rights": "refuse"}})).map(|o| o.json));
    let mut pressing: Option<std::thread::JoinHandle<()>> = None;
    let (t0, mut path, mut opened) = (std::time::Instant::now(), String::new(), false);
    loop {
        assert!(t0.elapsed().as_secs() < 20, "no button to press: opened {opened}, waiting {:?}", desk.waiting());
        let host = r.sh.host.clone();
        for e in host.replay(&mut r.h.ui) {
            r.h.event(e);
        }
        r.step();
        host.after(&mut r.h.ui, &mut paint);
        std::thread::sleep(Duration::from_millis(2));
        if desk.waiting().is_empty() {
            assert!(pressing.is_none(), "answered by the agent");
            continue;
        }
        if !opened {
            opened = true;
            r.h.ui.run("agent.panel");
            continue;
        }
        if pressing.is_none() {
            if let Some(n) = r.h.tree().nodes.iter().find(|n| n.label == "Allow once" && !n.visible.is_empty()) {
                path = n.path.clone();
                let (a, p) = (app.clone(), path.clone());
                pressing = Some(std::thread::spawn(move || {
                    let ctx = Ctx { actor: "agent:other", ..Ctx::none() };
                    for _ in 0..3 {
                        let e = format!("{:#}", a.call(&ctx, "ui_control", json!({"op": "act", "path": p})).err().expect("an answer like a success"));
                        assert!(e.contains("did nothing") && e.contains("answers requests of agents"), "{e}");
                        let _ = a.call(&ctx, "ui_control", json!({"op": "script", "value": format!("focus {p}\nkey return\nkey space")}));
                    }
                }));
            }
        } else if pressing.as_ref().is_some_and(|h| h.is_finished()) {
            break;
        }
    }
    pressing.unwrap().join().unwrap();
    for _ in 0..5 {
        r.step();
    }
    assert!(!asking.is_finished() && desk.waiting().len() == 1, "the request is still the person's: {:?}", desk.waiting());
    // the person presses the same button
    std::thread::sleep(Duration::from_millis(450));
    r.step();
    let path = r.h.tree().nodes.iter().find(|n| n.label == "Allow once" && !n.visible.is_empty()).map_or(path, |n| n.path.clone());
    r.run(&format!("click {path}"));
    let t0 = std::time::Instant::now();
    while !asking.is_finished() {
        assert!(t0.elapsed().as_secs() < 20, "the person's answer does not arrive");
        let host = r.sh.host.clone();
        r.step();
        host.after(&mut r.h.ui, &mut paint);
        std::thread::sleep(Duration::from_millis(2));
    }
    let o = asking.join().unwrap().unwrap();
    assert_eq!((o["changed"]["agent_rights"]["to"].as_str(), r.sh.s.prefs.agent_rights), (Some("refuse"), 2));
    *r.sh.s.app.ui.write() = None;
}
/// Sockets of the internet family of this process, as the system sees them.
fn sockets() -> Vec<String> {
    let o = std::process::Command::new("/usr/sbin/lsof").args(["-nP", "-a", "-i", "-p", &std::process::id().to_string()]).output().unwrap();
    String::from_utf8_lossy(&o.stdout).lines().skip(1).map(str::to_string).collect()
}
/// At defaults the window talks to nobody: every page, the settings, the agents' panel, the palette, an import and a saved project.
#[test]
fn the_window_opens_no_sockets() {
    let mut r = Rig::new(1728.0, 1117.0);
    assert_eq!(sockets(), Vec::<String>::new(), "a window with a project");
    for p in PAGES {
        r.page(p);
        assert_eq!(sockets(), Vec::<String>::new(), "page {}", p.id());
    }
    for c in ["app.settings", "agent.panel"] {
        r.h.ui.run(c);
        r.settle();
        assert_eq!(sockets(), Vec::<String>::new(), "{c}");
    }
    let dir = std::env::temp_dir().join(format!("pounce-sockets-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    call(&r.sh.s.app, "project", json!({"op": "save_as", "path": dir.join("a.pounce")}));
    let _ = r.sh.s.app.call(&Ctx::none(), "media_import", json!({"paths": [dir.join("nothing.mov")]}));
    r.settle();
    assert_eq!(sockets(), Vec::<String>::new(), "saved and imported");
    std::fs::remove_dir_all(&dir).unwrap();
    // it would be seen: a listener on the loopback interface is
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    assert!(sockets().iter().any(|s| s.contains(&format!(":{port}"))), "lsof sees this process: {:?}", sockets());
}
