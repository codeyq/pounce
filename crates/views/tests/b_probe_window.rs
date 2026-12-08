//! hw-probe in the window: the colours of a calibration are seen exactly, where they are asked for and nowhere else; the person goes the whole way in Settings › Display calibration.
//! The display is a simulated one (`Simulated`): what it gives for a code is typed as the reading. No device of this Mac is opened.
use pn_base::*;
use pn_color::calibrate::{Simulated, checks, patches};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::core::Display;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Node, Ui};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
fn display(id: u32, main: bool, w: f32, h: f32) -> Display {
    Display { id, name: format!("Display {id}"), size: vec2(w, h), scale: 1.0, main, hz: 60.0, headroom: 1.0, now: 1.0, reference: 0.0 }
}
struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl Rig {
    fn new(lang: Lang) -> Rig {
        set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let mut p = Project::default();
        p.color.output = "rec709-g24".into();
        let mut c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: R.from_frame(1000), ..Default::default() };
        c.gen_params.set(schemas::generator("solid").unwrap(), "color", [0.25, 0.25, 0.25, 1.0], None).unwrap();
        let t = Track { id: p.new_id(), target: true, clips: vec![Arc::new(c)], ..Default::default() };
        p.add_sequence(Sequence { name: "EP01".into(), rate: R, width: 1280, height: 720, video: vec![Arc::new(t)], ..Default::default() });
        let sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.app.engine.sound.set_silent();
        let mut h = Headless::new(1728.0, 1400.0, 1.0);
        h.platform().inset = 84.0;
        h.platform().displays = vec![display(1, true, 1728.0, 1117.0), display(2, false, 1280.0, 720.0)];
        let mut r = Rig { sh, h, _home };
        r.sh.s.page = Page::Edit;
        r.settle();
        let pb = r.sh.s.app.engine.playback.clone();
        r.until("the picture", |_| pb.current().is_some());
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        self.settle();
    }
    #[track_caller]
    fn until(&mut self, what: &str, mut f: impl FnMut(&mut Rig) -> bool) {
        let t = Instant::now();
        loop {
            self.step();
            if f(self) {
                return;
            }
            assert!(t.elapsed() < Duration::from_secs(40), "never happened: {what}: {}", self.h.dump());
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    fn cal(&mut self, mut a: Value) -> Value {
        a["op"] = json!("calibrate");
        let o = self.sh.s.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "device", a).unwrap().json;
        self.settle();
        o
    }
    fn at(&self, end: &str) -> Option<Node> {
        let all = || self.h.tree().nodes.iter().filter(|n| n.path.ends_with(end));
        all().find(|n| !n.visible.is_empty()).or_else(|| all().next()).cloned()
    }
    /// Scrolls the Inspector until it is seen whole.
    fn reveal(&mut self, end: &str) -> String {
        for _ in 0..200 {
            let n = self.at(end).unwrap_or_else(|| panic!("no {end}: {}", self.h.dump()));
            if n.visible.h > n.rect.h - 1.0 {
                break;
            }
            let dy = if n.rect.y > 700.0 { -120.0 } else { 120.0 };
            let scroll = self.at("inspector/body/scroll").map(|x| x.path).unwrap();
            self.run(&format!("scroll {scroll} 0 {dy}"));
        }
        self.at(end).unwrap().path
    }
    fn press(&mut self, end: &str) {
        let p = self.reveal(end);
        self.run(&format!("click {p}"))
    }
    fn type_in(&mut self, end: &str, text: &str) {
        let p = self.reveal(end);
        self.run(&format!("click {p}\ntype {text}\nkey return"))
    }
    fn label(&self, end: &str) -> String {
        self.at(end).map(|n| n.label).unwrap_or_default()
    }
    /// The middle of the viewer and a place beside it.
    fn viewer(&mut self) -> [[u8; 3]; 2] {
        self.settle();
        let at = self.h.tree().nodes.iter().find(|n| n.path.ends_with("viewer/patch") || n.path.ends_with("viewer/program")).expect("a picture").rect;
        let (w, px) = (self.h.pixel_size().0 as usize, self.h.pixels().unwrap());
        let of = |x: f32, y: f32| { let i = (y as usize * w + x as usize) * 4; [px[i], px[i + 1], px[i + 2]] };
        [of(at.cx(), at.cy()), of(at.x - 6.0, at.y - 6.0)]
    }
    fn feed(&mut self) -> [[u8; 3]; 2] {
        self.settle();
        let (w, h, px) = self.h.window_pixels("feed2").unwrap();
        let of = |x: u32, y: u32| { let i = ((y * w + x) * 4) as usize; [px[i], px[i + 1], px[i + 2]] };
        [of(w / 2, h / 2), of(8, 8)]
    }
    fn patch(&self) -> Option<Node> {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with("/patch")).cloned()
    }
}
/// What the window is sent for a grey code of Rec.709 with a gamma of 2.4 (its own codes are those of sRGB).
fn grey(code: f64) -> u8 {
    (pn_color::Transfer::Srgb.encode(code.powf(2.4)) * 255.0).round() as u8
}
fn close(a: [u8; 3], v: u8) -> bool {
    a.iter().all(|x| x.abs_diff(v) <= 1)
}
#[test]
fn colours_are_exact_and_only_where_they_are_asked_for() {
    let mut r = Rig::new(Lang::En);
    r.run("command viewer.feed");
    r.until("the picture on the other display", |r| r.h.window_pixels("feed2").is_ok());
    let was = (r.viewer()[0], r.feed()[0]);
    // a LUT of the viewer, which a measured display must not have
    let f = pn_base::support_dir().join("turned.cube");
    let mut l = pn_color::Lut::identity(2);
    l.table.iter_mut().for_each(|v| *v = v.map(|v| 1.0 - v));
    std::fs::write(&f, l.to_cube()).unwrap();
    r.sh.s.app.engine.doc.edit("lut", "", |p| { p.color.viewer_lut = f.to_string_lossy().into(); p.color.feed_lut = p.color.viewer_lut.clone(); Ok(()) }).unwrap();
    r.until("the LUT", |r| r.viewer()[0] != was.0);
    let turned = (r.viewer()[0], r.feed()[0]);
    r.cal(json!({"action": "start", "name": "Desk", "set": "quick"}));
    let all = patches("quick");
    for i in [0, 1, 2, 6, 10] {
        r.cal(json!({"action": "show", "patch": i + 1}));
        let [mid, beside] = r.viewer();
        assert!(all[i].name == "Black" || all[i].code[0] == all[i].code[2], "a grey");
        assert!(close(mid, grey(all[i].code[0])) && close(beside, 0), "{}: {mid:?} {beside:?}, {} is right", all[i].name, grey(all[i].code[0]));
        assert_eq!(r.feed()[0], turned.1, "the other display shows the picture");
    }
    // pure colours are pure, and a mixture has the codes of the mixture
    let red = all.iter().position(|p| p.name == "Red 100 %").unwrap();
    r.cal(json!({"action": "show", "patch": red + 1}));
    let m = r.viewer()[0];
    assert!(m[0] > 225 && m[1] < 60 && m[2] < 60, "{m:?}");
    // 18 hundredths of the picture, or as much as is asked for
    let small = r.patch().unwrap().rect;
    r.cal(json!({"action": "stop"}));
    r.cal(json!({"action": "start", "name": "Desk", "area": 100}));
    let whole = r.patch().unwrap().rect;
    let k = small.w * small.h / (whole.w * whole.h);
    assert!((k - 0.18).abs() < 0.01 && (small.cx() - whole.cx()).abs() < 1.5 && (small.cy() - whole.cy()).abs() < 1.5, "{small:?} of {whole:?}");
    // on the other display
    r.cal(json!({"action": "stop"}));
    assert_eq!((r.viewer()[0], r.feed()[0]), turned, "the pictures are back");
    r.cal(json!({"action": "start", "name": "Desk", "surface": "feed", "area": 100}));
    r.cal(json!({"action": "show", "patch": 4}));
    assert!(r.feed().iter().all(|p| close(*p, grey(all[3].code[0]))), "{:?}", r.feed());
    assert_eq!(r.viewer()[0], turned.0);
    // Esc ends what is in the viewer, and that alone
    r.cal(json!({"action": "start", "name": "Desk"}));
    assert!(r.patch().is_some());
    r.run("key escape");
    assert!(r.patch().is_none() && r.sh.s.app.calibration.now().is_none());
}
/// The LUT that is looked at is in what is seen: a grey is what the LUT makes of it.
#[test]
fn a_check_is_seen_with_the_lut() {
    let mut r = Rig::new(Lang::En);
    // (a display whose greys are right but for their gamma: the LUT keeps them grey)
    r.sh.s.app.calibration.stand_in(Box::new(Simulated { gamma: [2.0; 3], ..Default::default() }));
    r.cal(json!({"action": "start", "name": "Desk", "set": "quick"}));
    r.cal(json!({"action": "measure"}));
    let o = r.cal(json!({"action": "build"}));
    let l = pn_color::Lut::load(std::path::Path::new(o["lut"].as_str().unwrap())).unwrap();
    let all = checks(pn_color::space("rec709"));
    for i in [0, 4, 7] {
        r.cal(json!({"action": "show", "patch": i + 1}));
        r.until("the LUT is read", |r| r.patch().is_some());
        let sent = l.sample(all[i].code.map(|v| v as f32));
        let mid = r.viewer()[0];
        assert!(close(mid, grey(sent[1] as f64)), "{}: {mid:?}, {} is right", all[i].name, grey(sent[1] as f64));
        assert!(i == 0 || grey(sent[1] as f64).abs_diff(grey(all[i].code[0])) > 8, "the LUT does something");
    }
}
/// The whole way by hand, in both languages: colours, readings that are typed, the LUT, its check, the viewer with it, the report, the printer.
#[test]
fn the_person_calibrates_a_display_in_the_settings() {
    for (lang, title, first, after) in [(Lang::En, "Display calibration", "Measure 1 of 53: White", "With the LUT"), (Lang::Zh, "显示器校准", "测量 1/53：白", "使用 LUT 后")] {
        let mut r = Rig::new(lang);
        let d = Simulated { gamma: [2.2; 3], white: (0.300, 0.315), primaries: [(0.680, 0.320), (0.265, 0.690), (0.150, 0.060)], ..Default::default() };
        r.run("command display.calibrate");
        assert!(r.h.tree().nodes.iter().any(|n| n.label == title), "{}", r.h.dump());
        // the other display shows no picture yet: it says so
        r.press("calib.where/feed");
        assert!(!r.at("calib.begin").unwrap().reason.is_empty());
        r.press("calib.where/viewer");
        r.press("calib.begin");
        assert_eq!(r.label("calibrate/now"), first);
        assert_eq!(r.label("calibrate/name"), "Display 1");
        assert!(r.patch().is_some());
        assert!(!r.at("calib.build").unwrap().reason.is_empty(), "nothing is read yet");
        // what is no reading stays in the field
        r.type_in("calibrate/reading", "95 100");
        assert_eq!(r.sh.s.app.calibration.now().unwrap().kept.readings.len(), 0);
        let p = r.reveal("calibrate/reading");
        r.run(&format!("click {p}\nkey cmd+a\nkey delete"));
        for p in patches("quick") {
            let l = d.light(p.code);
            r.run(&format!("type {:.5} {:.5} {:.5}\nkey return", l[0], l[1], l[2]));
        }
        let n = r.sh.s.app.calibration.now().unwrap();
        assert_eq!(n.kept.readings.len(), 53, "{}", r.h.dump());
        assert!(n.kept.readings.iter().all(|x| (0..3).all(|i| (x.light[i] - d.light(x.code)[i]).abs() < 1e-4)));
        r.run("key escape");
        r.press("calib.build");
        let n = r.sh.s.app.calibration.now().unwrap();
        assert!(n.check && !n.kept.lut.is_empty());
        // its check comes as a file of a measuring program
        let l = pn_color::Lut::load(std::path::Path::new(&n.kept.lut)).unwrap();
        let rows: String = n.patches.iter().map(|p| { let x = d.light(l.sample(p.code.map(|v| v as f32)).map(f64::from)); format!("{},{},{},{},{},{}\n", p.code[0], p.code[1], p.code[2], x[0], x[1], x[2]) }).collect();
        let f = pn_base::support_dir().join("after.csv");
        std::fs::write(&f, format!("R,G,B,X,Y,Z\n{rows}")).unwrap();
        r.h.platform().open_answers.push_back(vec![f]);
        r.press("calib.file");
        r.until("the file is read", |r| r.label("calib.after").starts_with(after));
        assert!(r.sh.s.app.calibration.now().unwrap().kept.after().unwrap().max <= 1.0);
        r.press("calib.use_viewer");
        assert_eq!(r.sh.s.app.project().color.viewer_lut, n.kept.lut);
        // the report
        let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-probe-window-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join(format!("report-{first}.pdf").replace(['/', ':'], "-"));
        r.h.platform().save_answers.push_back(Some(f.clone()));
        r.press("calib.report");
        r.until("the report", |_| f.is_file());
        // (its title is in the language of the window)
        let hex: String = title.encode_utf16().map(|u| format!("{u:04X}")).collect();
        let b = std::fs::read(&f).unwrap();
        assert!(b.starts_with(b"%PDF") && b.windows(hex.len()).any(|w| w == hex.as_bytes()));
        assert!(!r.h.platform().log.iter().any(|l| l.starts_with("print ")));
        r.press("calib.print");
        r.until("the printer is asked", |r| r.h.platform().log.iter().any(|l| l == "print calibration.pdf"));
        r.press("calib.end");
        assert!(r.patch().is_none() && r.at("calib.begin").is_some());
        // it is in the list, and goes on
        assert!(r.label("Display 1/kept").contains(after), "{}", r.h.dump());
        r.press("Display 1/goOn");
        assert!(r.sh.s.app.calibration.now().is_some_and(|n| n.check && n.kept.checked.len() == 47));
    }
}
