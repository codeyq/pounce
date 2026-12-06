//! Closed captions in the window: those of a recording go onto the timeline, where the recording lies; a recording without any says so; and what a job can do
//! with subtitles is chosen on the Deliver page.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("b-text-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let e = Engine::new();
        e.sound.set_silent();
        let mut sh = Shell::new(App::new(e));
        sh.s.page = Page::Edit;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0), dir, _home };
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let o = self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        self.settle();
        o
    }
    fn choose(&mut self, o: Obj) {
        self.sh.s.sel.clear();
        self.sh.s.sel.add(o);
        self.sh.s.hold();
        self.settle();
    }
    fn texts(&self) -> Vec<(i64, i64, String)> {
        let p = self.sh.s.app.engine.doc.snapshot();
        let q = p.active().unwrap();
        q.subs.iter().flat_map(|t| &t.clips).map(|c| (q.rate.to_frame_round(c.start), q.rate.to_frame_round(c.end()), c.gen_params.text("text").to_string())).collect()
    }
}
#[test]
fn captions_of_a_recording_come_onto_the_timeline() {
    let mut r = Rig::new();
    let scc = r.dir.join("a.scc");
    // (pairs of a caption, each at its frame, as a recorder has them)
    let pairs = ["94ae", "94ae", "9420", "9420", "9470", "9470", "c8e5", "ecec", "ef80", "942f", "942f"];
    let line = |n: usize, w: &str| format!("00:00:{:02}:{:02}\t{w}\n\n", n / 30, n % 30);
    let mut text = "Scenarist_SCC V1.0\n\n".to_string();
    pairs.iter().enumerate().for_each(|(i, w)| text.push_str(&line(20 + i, w)));
    text.push_str(&line(60, "942c"));
    std::fs::write(&scc, text).unwrap();
    let (with, without) = (r.dir.join("with.mov"), r.dir.join("without.mov"));
    let ffmpeg = |more: &[&std::ffi::OsStr], out: &PathBuf| Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30000/1001:d=3"]).args(more).args(["-c:v", "prores_ks", "-threads", "4"]).arg(out).status().is_ok_and(|s| s.success());
    let o = std::ffi::OsStr::new;
    if !ffmpeg(&[], &without) || !ffmpeg(&[o("-i"), scc.as_os_str(), o("-map"), o("0:v"), o("-map"), o("1:s"), o("-c:s"), o("copy")], &with) {
        return pn_base::skips::missing("ffmpeg");
    }
    r.call("timeline", json!({"op": "create", "name": "T", "rate": "29.97", "size": [320, 180]}));
    let media = |r: &mut Rig, f: &PathBuf| r.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let (a, b) = (media(&mut r, &without), media(&mut r, &with));
    let place = |r: &mut Rig, m: &str| r.call("place", json!({"source": {"media": m}, "mode": "append"}))["video"][0].as_str().unwrap().trim_start_matches("clip:").parse::<Id>().unwrap();
    let (a, b) = (place(&mut r, &a), place(&mut r, &b));
    r.choose(Obj::Clip(a));
    assert_eq!(r.h.ui.cmds.reason("subtitle.ofFile").map(|s| s.to_string()).as_deref(), Some("The recording holds no subtitles"));
    r.choose(Obj::Clip(b));
    assert!(r.h.ui.cmds.reason("subtitle.ofFile").is_none());
    r.h.ui.run("subtitle.ofFile");
    let end = Instant::now() + Duration::from_secs(60);
    while r.texts().is_empty() {
        assert!(Instant::now() < end, "{:?}", r.sh.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>());
        r.settle();
        std::thread::sleep(Duration::from_millis(8));
    }
    // it lies behind a clip of 90 frames
    let got = r.texts();
    assert!(got.len() == 1 && got[0].2 == "Hello" && (90 + 28..=90 + 32).contains(&got[0].0), "{got:?}");
    // one step back and nothing of it is there
    r.h.ui.run("edit.undo");
    r.settle();
    assert!(r.texts().is_empty());
    std::fs::remove_dir_all(&r.dir).unwrap();
}
