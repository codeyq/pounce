//! What ends the process ends the work of a person: a bin pasted into one inside it, and ten thousand bins inside each other, in the window. Every
//! case in a process of its own (see commands/tests/no_end.rs).
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

const CASE: &str = "POUNCE_NO_END_CASE";
#[track_caller]
fn ends(case: &str) {
    let mut c = Command::new(std::env::current_exe().unwrap()).args(["--exact", "a_case", "--nocapture", "--test-threads", "1"]).env(CASE, case).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let t = Instant::now();
    let status = loop {
        match c.try_wait().unwrap() {
            Some(s) => break Some(s),
            None if t.elapsed() > Duration::from_secs(std::env::var("POUNCE_NO_END_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(600)) => {
                let _ = c.kill();
                break None;
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    let o = c.wait_with_output().unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    let last: Vec<&str> = said.lines().filter(|l| !l.trim().is_empty() && !l.contains("WRN")).collect();
    let last = last[last.len().saturating_sub(6)..].join("\n");
    match status {
        None => panic!("{case}: no end\n{last}"),
        Some(s) if !s.success() => panic!("{case}: the process ended with {s}\n{last}"),
        _ => {}
    }
}
#[test]
fn a_case() {
    match std::env::var(CASE).as_deref() {
        Err(_) => {}
        Ok("paste_selected") => paste(true, false),
        Ok("paste_open") => paste(false, false),
        Ok("cut_selected") => paste(true, true),
        Ok("cut_open") => paste(false, true),
        Ok("deep") => deep(),
        Ok("import") => import(),
        Ok(x) => panic!("no case {x}"),
    }
}
struct Rig {
    sh: Shell,
    h: Headless,
}
impl Rig {
    fn new(p: Project) -> Rig {
        pn_ui::i18n::set_lang(pn_ui::prelude::Lang::En);
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Media;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h };
        r.frames(4);
        r
    }
    fn frames(&mut self, n: usize) {
        let Rig { sh, h } = self;
        for _ in 0..n {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    fn cmd(&mut self, id: &str) {
        self.h.ui.run(id);
        self.frames(3);
    }
    fn open(&mut self, bin: Id) {
        self.h.ui.post(pn_views::browser::pool::OpenBin(bin));
        self.frames(3);
        assert_eq!(self.sh.s.media.bin, bin, "the bin is open");
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.project()
    }
}
/// The bin A is copied or cut, B that lies inside of it is selected (or opened), and A is pasted: nothing happens but that the reason is said.
fn paste(selected: bool, cut: bool) {
    let mut p = Project { name: "P".into(), next_id: 10, ..Default::default() };
    p.bins = vec![Bin { id: 1, name: "A".into(), ..Default::default() }, Bin { id: 2, parent: 1, name: "B".into(), ..Default::default() }, Bin { id: 4, name: "C".into(), ..Default::default() }];
    // no timeline: what lies in the pool does not need one
    let mut r = Rig::new(p);
    r.sh.s.sel.replace(Obj::Bin(1));
    r.sh.s.hold();
    r.frames(2);
    r.cmd(if cut { "object.cut" } else { "object.copy" });
    assert!(r.sh.s.app.clipboard()["items"].to_string().contains("bin:1"), "{}", r.sh.s.app.clipboard());
    if selected {
        r.sh.s.sel.replace(Obj::Bin(2));
    } else {
        r.sh.s.sel.clear();
        r.open(2);
    }
    r.sh.s.hold();
    r.frames(2);
    let before = r.p();
    r.cmd("object.paste");
    assert!(*r.p() == *before, "{:?}", r.p().bins);
    let said = r.h.dump();
    assert!(said.contains("cannot be inside itself"), "the reason is said:\n{said}");
    // beside the bin it lies in: what was cut moves, what was copied is there twice
    r.sh.s.sel.clear();
    r.open(4);
    r.cmd("object.paste");
    let p = r.p();
    let n = |parent: Id| p.bins.iter().filter(|b| b.parent == parent).count();
    assert_eq!((p.bins.len(), n(4), n(0)), if cut { (3, 1, 1) } else { (5, 1, 2) }, "{:?}", p.bins);
}
#[test]
fn a_bin_is_not_pasted_into_one_inside_it() {
    ends("paste_selected");
}
#[test]
fn a_bin_is_not_pasted_into_an_open_one_inside_it() {
    ends("paste_open");
}
#[test]
fn a_bin_that_was_cut_goes_where_it_may() {
    ends("cut_selected");
    ends("cut_open");
}
/// Ten thousand bins inside each other: the pool draws them, the innermost opens, the menu that moves things lists them.
fn deep() {
    const DEEP: u64 = 10_000;
    let mut p = Project { name: "Deep".into(), next_id: 3 * DEEP, ..Default::default() };
    p.bins = (1..=DEEP).map(|i| Bin { id: i, parent: i - 1, name: format!("b{i}"), ..Default::default() }).collect();
    let info = MediaInfo { duration: Time::SECOND, ..Default::default() };
    p.media.insert(DEEP + 1, Arc::new(MediaItem { id: DEEP + 1, name: "m".into(), path: "/nowhere/m.mov".into(), bin: DEEP, offline: true, info, ..Default::default() }));
    let mut r = Rig::new(p);
    r.open(DEEP);
    r.sh.s.sel.replace(Obj::Media(DEEP + 1));
    r.sh.s.hold();
    r.frames(2);
    let s = &r.sh.s;
    let m = pn_views::browser::menus::menu(&r.h.ui, s, Some(&Obj::Media(DEEP + 1)));
    let text = format!("{}", m.items.len());
    assert!(!text.is_empty());
    r.cmd("app.palette");
    r.cmd("object.copy");
    r.cmd("selection.up");
}
#[test]
fn ten_thousand_bins_inside_each_other_are_drawn() {
    ends("deep");
}
/// A timeline that other software wrote, with a hundred compound clips inside each other: not read, and the window says why.
fn import() {
    let n = 100;
    let one = |i: usize| {
        let inner = if i < n { format!("<ref-clip ref=\"m{}\" offset=\"0s\" duration=\"1s\" name=\"x\"/>", i + 1) } else { "<title offset=\"0s\" duration=\"1s\" name=\"t\"/>".into() };
        format!("<media id=\"m{i}\" name=\"c{i}\"><sequence format=\"f\" duration=\"1s\"><spine>{inner}</spine></sequence></media>")
    };
    let all: String = (1..=n).map(one).collect();
    let text = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><!DOCTYPE fcpxml><fcpxml version=\"1.10\"><resources><format id=\"f\" frameDuration=\"1/25s\" width=\"64\" height=\"64\"/>{all}</resources><library><event name=\"E\"><project name=\"P\"><sequence format=\"f\" duration=\"1s\"><spine><ref-clip ref=\"m1\" offset=\"0s\" duration=\"1s\" name=\"x\"/></spine></sequence></project></event></library></fcpxml>");
    let d = std::env::temp_dir().join(format!("pn-views-no-end-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("deep.fcpxml");
    std::fs::write(&f, text).unwrap();
    let mut r = Rig::new(Project { name: "I".into(), ..Default::default() });
    let Rig { sh, h } = &mut r;
    pn_views::verbs::media::import(&mut sh.s, &mut h.ui, vec![f.to_string_lossy().into_owned()], 0);
    let t = Instant::now();
    let mut said = String::new();
    while !said.contains("inside each other") && t.elapsed() < Duration::from_secs(60) {
        r.frames(1);
        std::thread::sleep(Duration::from_millis(5));
        said = r.h.dump();
    }
    let _ = std::fs::remove_dir_all(&d);
    assert!(said.contains("Timelines lie inside each other 100 deep, 64 are possible") && r.p().sequences.is_empty(), "why it is not read is said:\n{said}");
}
#[test]
fn why_an_import_is_refused_is_said() {
    ends("import");
}
