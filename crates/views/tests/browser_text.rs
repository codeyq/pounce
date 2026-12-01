//! What the browser writes, as it is drawn in the real window: nothing on top of something else, what matters whole, and where a name had to be
//! shortened the whole of it in a tooltip. 1280, 1728 and 2560 points wide, 1x and 2x, Chinese and English.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::audit::Drawn;
use pn_ui::prelude::{Headless, Lang, Role, Ui};
use pn_views::browser::{ShowTab, catalog::smart, pool::OpenBin};
use pn_views::session::Page;
use pn_views::shell::Shell;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const WINDOWS: [(f32, f32); 3] = [(1280.0, 800.0), (1728.0, 1117.0), (2560.0, 1440.0)];
struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn wav(tail: u8) -> Vec<u8> {
    let data = [tail; 9600];
    let mut w = b"RIFF".to_vec();
    w.extend((36 + data.len() as u32).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    for x in [1u16, 1] {
        w.extend(x.to_le_bytes());
    }
    for x in [48000u32, 96000] {
        w.extend(x.to_le_bytes());
    }
    for x in [2u16, 16] {
        w.extend(x.to_le_bytes());
    }
    w.extend(b"data");
    w.extend((data.len() as u32).to_le_bytes());
    w.extend(data);
    w
}
/// (name, what a search finds: words in English and Chinese; "" = nothing)
const OFFLINE: [(&str, &str, &str); 6] = [
    ("OFFLINE_A001_C007_1103AB.wav", "Same content", "内容相同"),
    ("offline-riser.wav", "Same content", "内容相同"),
    ("interview_take_12_final_final_v3_camera_B_sync.wav", "Same name, another recording", "同名但内容不同"),
    ("沙丘日出_第三机位_备份_二零二六年九月.wav", "Same name and size", "名称与大小相同"),
    ("wind.wav", "Only the name agrees", "仅名称相同"),
    ("IMG_4101.wav", "", ""),
];
struct T {
    sh: Shell,
    hl: Headless,
    _dir: Dir,
    /// Last: it goes after everything that writes into it.
    _home: Home,
}
impl T {
    fn new(name: &str) -> T {
        let home = Home::new();
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let d = Dir(std::env::temp_dir().join(format!("pounce-texts-{name}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&d.0);
        let (old, new) = (d.0.join("Volumes/Field Recorder 2/2026-09-03 Iceland"), d.0.join("Project/Sound/Iceland second week"));
        std::fs::create_dir_all(&new).unwrap();
        let mut p = Project::default();
        let sound = |name: &str, path: PathBuf| {
            let mut m = MediaItem { name: name.into(), path: path.to_string_lossy().into_owned(), ..Default::default() };
            m.info.duration = Time::SECOND;
            m.info.audio.push(AudioStream { channels: 2, sample_rate: 48000, ..Default::default() });
            m
        };
        for (i, (n, why, _)) in OFFLINE.iter().enumerate() {
            let mut m = sound(n, old.join(n));
            let at = new.join(n);
            match *why {
                "Same content" => {
                    std::fs::write(&at, wav(i as u8)).unwrap();
                    m.info.file_size = std::fs::metadata(&at).unwrap().len();
                    m.info.fingerprint = pn_media::fingerprint(&at).unwrap();
                }
                "Same name, another recording" => {
                    std::fs::write(&at, wav(i as u8)).unwrap();
                    m.info.fingerprint = 12345;
                }
                "Same name and size" => {
                    std::fs::write(&at, wav(i as u8)).unwrap();
                    m.info.file_size = std::fs::metadata(&at).unwrap().len();
                }
                "Only the name agrees" => {
                    std::fs::write(&at, wav(i as u8)).unwrap();
                    m.info.file_size = 1;
                }
                _ => {}
            }
            p.add_media(m);
        }
        // something that is there, so that it is clear where to look
        let here = new.join("here.wav");
        std::fs::write(&here, wav(99)).unwrap();
        p.add_media(sound("here.wav", here));
        for (n, cam, space) in [("DSC_0001", "NIKON Z f", "nlog"), ("C0001_a_rather_long_name_of_a_clip", "ILCE-7RM5", "slog3-sgamut3cine"), ("DJI_0002", "Osmo Pocket 4", "dlog-dgamut")] {
            let f = d.0.join(format!("Project/{n}.mov"));
            std::fs::write(&f, b"").unwrap();
            let mut m = MediaItem { name: n.into(), path: f.to_string_lossy().into_owned(), ..Default::default() };
            m.info.duration = Time::SECOND * 5;
            m.info.video.push(VideoStream { width: 3840, height: 2160, rate: FrameRate::new(30000, 1001), frames: 150, codec: "prores_422_hq".into(), ..Default::default() });
            m.info.color_space = space.into();
            m.info.color_confidence = 0.5;
            m.info.color_reason = "guessed from the name of the camera".into();
            m.info.meta.insert("camera.model".into(), cam.into());
            p.add_media(m);
        }
        let (a, b) = (p.new_id(), p.new_id());
        p.bins.push(Bin { id: a, name: "A bin with a name that does not fit".into(), ..Default::default() });
        p.bins.push(Bin { id: b, name: "大量素材的第二个文件夹名称很长".into(), parent: a, ..Default::default() });
        let media = *p.media.keys().next_back().unwrap();
        let t = Track { id: p.new_id(), clips: vec![Arc::new(Clip { id: p.new_id(), media, dur: Time::SECOND * 2, name: "a clip with a long name on the timeline".into(), ..Default::default() })], target: true, ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(t)], ..Default::default() });
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Edit;
        let mut hl = Headless::new(1728.0, 1117.0, 1.0);
        hl.platform().inset = 72.0;
        let mut t = T { sh, hl, _dir: d, _home: home };
        t.frames(6);
        t
    }
    fn frames(&mut self, n: usize) {
        let T { sh, hl, .. } = self;
        for _ in 0..n {
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    fn until(&mut self, what: &str, f: impl Fn(&T) -> bool) {
        for _ in 0..800 {
            if f(self) {
                return;
            }
            self.frames(1);
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{what} did not happen\n{}", self.hl.dump());
    }
    fn set(&mut self, page: Page, (w, h): (f32, f32), scale: f32, lang: Lang) {
        self.sh.s.page = page;
        self.hl.resize(w, h, scale);
        pn_ui::i18n::set_thread_lang(Some(lang));
        self.frames(5);
    }
    /// Nodes whose path ends with this.
    fn nodes(&self, end: &str) -> Vec<(String, Rect, String)> {
        self.hl.tree().nodes.iter().filter(|n| n.path.ends_with(end) && !n.visible.is_empty()).map(|n| (n.path.clone(), n.rect, n.label.clone())).collect()
    }
    /// The panels of the browser on this page.
    fn panels(&self) -> Vec<Rect> {
        let v: Vec<Rect> = ["browser/panel", "pool/panel", "files/panel", "locations/panel"].iter().flat_map(|e| self.nodes(e)).map(|n| n.1).collect();
        assert!(!v.is_empty(), "{}", self.hl.dump());
        v
    }
    fn texts(&mut self) -> Vec<Drawn> {
        let T { sh, hl, .. } = self;
        hl.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui))
    }
    /// What is drawn inside these panels.
    fn inside(&mut self) -> Vec<Drawn> {
        let p = self.panels();
        self.texts().into_iter().filter(|d| d.visible.w > 1.0 && d.visible.h > 1.0 && !d.text.trim().is_empty() && p.iter().any(|p| p.contains(d.visible.center()))).collect()
    }
    /// Findings of the audit about texts in these panels: one on another, or cut off (1.1.9).
    fn audit(&mut self) -> Vec<String> {
        let p = self.panels();
        let T { sh, hl, .. } = self;
        let v = hl.consistency_audit(&mut |ui: &mut Ui| sh.ui(ui));
        v.iter()
            .filter(|v| v.rule == "1.1.9")
            .filter(|v| {
                let at = v.text.rsplit(" at ").next().and_then(|t| t.split_once(',')).and_then(|(x, y)| Some(vec2(x.parse().ok()?, y.parse().ok()?)));
                at.is_some_and(|at| p.iter().any(|p| p.contains(at)))
            })
            .map(|v| v.to_string())
            .collect()
    }
    /// What the tooltip over a place says, as it is drawn (its lines begin 8 points from its edge), without spaces and line ends.
    /// Presses everything visible whose path ends with one of these.
    fn press(&mut self, ends: &[&str]) {
        let at: Vec<Vec2> = ends.iter().flat_map(|e| self.nodes(e)).map(|n| n.1.center()).collect();
        for b in at {
            self.hl.mouse_move(b.x, b.y);
            self.frames(1);
            self.hl.mouse_down(b.x, b.y);
            self.frames(1);
            self.hl.mouse_up(b.x, b.y);
            self.frames(2);
        }
        self.hl.mouse_move(2.0, 2.0);
        self.frames(2);
    }
    /// Findings in the panels as they are, in both languages. `least`: so many texts are there, else nothing was looked at.
    fn look(&mut self, at: &str, least: usize, bad: &mut Vec<String>) {
        for _ in 0..4 {
            self.frames(3);
            std::thread::sleep(Duration::from_millis(5));
        }
        bad.extend(self.audit().into_iter().map(|x| format!("{at}: {x}")));
        for lang in [Lang::En, Lang::Zh] {
            pn_ui::i18n::set_thread_lang(Some(lang));
            self.frames(3);
            let v = self.inside();
            assert!(v.len() >= least, "{at} {lang:?}: only {} texts: {:?}", v.len(), v.iter().map(|d| &d.text).collect::<Vec<_>>());
            bad.extend(overlaps(&v).into_iter().map(|x| format!("{at} {lang:?}: {x}")));
        }
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
    }
    fn tooltip(&mut self, at: Vec2) -> String {
        let under = self.texts();
        self.hl.mouse_move(at.x, at.y);
        self.frames(60);
        let r = self.hl.tree().nodes.iter().find(|n| n.role == Role::Tooltip).map(|n| n.rect);
        let mut v: Vec<Drawn> = self.texts().into_iter().filter(|d| r.is_some_and(|r| r.contains(d.rect.center()) && (d.rect.x - r.x - 8.0).abs() < 1.0) && !under.iter().any(|u| u.text == d.text && (u.rect.y - d.rect.y).abs() < 0.5)).collect();
        v.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y));
        self.hl.mouse_move(2.0, 2.0);
        self.frames(4);
        bare(&v.iter().map(|d| d.text.as_str()).collect::<String>())
    }
}
fn bare(s: &str) -> String {
    s.split_whitespace().collect()
}
/// Pairs that lie on each other.
fn overlaps(v: &[Drawn]) -> Vec<String> {
    let mut out = vec![];
    for (i, a) in v.iter().enumerate() {
        for b in &v[i + 1..] {
            let x = a.visible.intersect(&b.visible);
            if x.w > 1.0 && x.h > 2.0 && a.text != b.text {
                out.push(format!("'{}' and '{}' at {:.0},{:.0} ({:.0} x {:.0})", a.text, b.text, x.x, x.y, x.w, x.h));
            }
        }
    }
    out
}
fn short(d: &Drawn) -> bool {
    d.text.contains('…')
}
/// The list of what is offline, wherever the pool stands: name, what speaks for a file, the file, and the button beside each other or below each
/// other, never on each other.
#[test]
fn the_relink_list_is_readable() {
    let mut t = T::new("relink");
    t.hl.ui.post(ShowTab("pool"));
    t.hl.ui.post(OpenBin(smart::OFFLINE));
    t.until("suggestions", |t| t.nodes("/use").len() == 5);
    let mut bad: Vec<String> = vec![];
    for page in [Page::Edit, Page::Media] {
        for win in WINDOWS {
            for scale in [1.0, 2.0] {
                for lang in [Lang::En, Lang::Zh] {
                    t.set(page, win, scale, lang);
                    t.hl.ui.post(OpenBin(smart::OFFLINE));
                    t.frames(3);
                    let at = format!("{page:?} {} {scale}x {lang:?}", win.0);
                    if let (Some(d), true) = (std::env::var_os("POUNCE_SHOTS"), scale == 2.0) {
                        t.hl.save_png(PathBuf::from(d).join(format!("relink-{page:?}-{}-{lang:?}.png", win.0))).unwrap();
                    }
                    let v = t.inside();
                    bad.extend(overlaps(&v).into_iter().map(|x| format!("{at}: {x}")));
                    // the rows that are in view as a whole
                    let panel = t.panels().into_iter().find(|p| t.nodes("/use").iter().any(|u| p.contains(u.1.center()))).unwrap_or_else(|| panic!("{at}: {}", t.hl.dump()));
                    let rows: Vec<(usize, Rect)> = t.hl.tree().nodes.iter().filter(|n| n.role == Role::Row && n.path.contains("offline/rows/") && n.visible.h >= n.rect.h - 0.5).filter_map(|n| Some((OFFLINE.iter().position(|o| o.0 == n.label)?, n.rect))).collect();
                    assert!(rows.len() >= 2, "{at}: {rows:?}\n{}", t.hl.dump());
                    for (k, row) in &rows {
                        let (name, en, zh) = OFFLINE[*k];
                        let here: Vec<&Drawn> = v.iter().filter(|d| row.contains(d.visible.center())).collect();
                        let use_at: Option<Rect> = t.nodes("/use").into_iter().map(|u| u.1).find(|u| row.contains(u.center()));
                        assert_eq!(use_at.is_some(), !en.is_empty(), "{at} {name}");
                        // the name: whole, or its beginning and its end
                        let (head, tail) = (name.chars().take(4).collect::<String>(), ".wav");
                        let of_name = here.iter().find(|d| d.text == name || (short(d) && d.text.starts_with(&head) && d.text.ends_with(tail) && d.rect.cy() < row.cy()));
                        let Some(n) = of_name else {
                            bad.push(format!("{at}: the name {name} is not there: {:?}", here.iter().map(|d| &d.text).collect::<Vec<_>>()));
                            continue;
                        };
                        if n.text.chars().count() < 9.min(name.chars().count()) {
                            bad.push(format!("{at}: '{}' is too little of {name}", n.text));
                        }
                        if !en.is_empty() {
                            // the evidence is one to be read: whole
                            let want = if lang == Lang::Zh { zh } else { en };
                            let evidence = here.iter().find(|d| d.text == want);
                            match evidence {
                                Some(e) if e.visible.w < e.rect.w - 0.5 => bad.push(format!("{at}: '{want}' is cut off")),
                                Some(_) => {}
                                None => bad.push(format!("{at}: {name}: no '{want}': {:?}", here.iter().map(|d| &d.text).collect::<Vec<_>>())),
                            }
                            // the file that is offered, below what speaks for it: enough of it to know the folder
                            let (x, y) = evidence.map_or((row.x, row.cy()), |e| (e.rect.x - 24.0, e.rect.cy() + 4.0));
                            let file = here.iter().filter(|d| d.rect.cy() > y && d.rect.x >= x).map(|d| d.text.chars().count()).max().unwrap_or(0);
                            if file < 18 {
                                bad.push(format!("{at}: {name}: {file} letters of the file: {:?}", here.iter().map(|d| &d.text).collect::<Vec<_>>()));
                            }
                        }
                        for d in &here {
                            if d.visible.w < d.rect.w - 0.5 {
                                bad.push(format!("{at}: '{}' is cut without dots", d.text));
                            }
                            if use_at.is_some_and(|u| d.rect.r() > u.x + 0.5 && d.rect.x < u.x && d.rect.b() > u.y + 1.0 && d.rect.y < u.b() - 1.0) {
                                bad.push(format!("{at}: '{}' runs under the button", d.text));
                            }
                        }
                    }
                    // how many are offline stands there whole
                    let n = if lang == Lang::Zh { "6 个素材离线" } else { "6 clips offline" };
                    if !v.iter().any(|d| panel.contains(d.visible.center()) && d.text == n && d.visible.w >= d.rect.w - 0.5) {
                        bad.push(format!("{at}: '{n}' is not whole"));
                    }
                    // what is shortened is told in full
                    if scale == 1.0 {
                        for (k, row) in &rows {
                            let name = OFFLINE[*k].0;
                            let cut: Vec<Drawn> = v.iter().filter(|d| row.contains(d.visible.center()) && short(d)).cloned().collect();
                            if cut.is_empty() {
                                continue;
                            }
                            let tip = t.tooltip(cut[0].visible.center());
                            let mut all = vec![name.to_string(), format!("Iceland/{name}")];
                            if !OFFLINE[*k].1.is_empty() {
                                all.push(format!("second week/{name}"));
                            }
                            for what in all {
                                if !tip.contains(&bare(&what)) {
                                    bad.push(format!("{at}: {name} is shortened ({:?}), the tooltip has no {what}: {tip:?}", cut.iter().map(|d| &d.text).collect::<Vec<_>>()));
                                    break;
                                }
                            }
                        }
                    }
                }
                // (both languages by itself)
                let at = format!("{page:?} {} {scale}x", win.0);
                bad.extend(t.audit().into_iter().map(|x| format!("{at}: audit: {x}")));
            }
        }
    }
    assert!(bad.is_empty(), "{} findings:\n{}", bad.len(), bad.join("\n"));
}
/// The other panels of the browser, by the same audit: every tab and bin of the Edit page, every view of the Media page.
#[test]
fn no_text_of_the_browser_lies_on_another() {
    let mut t = T::new("panels");
    let mut bad: Vec<String> = vec![];
    for win in WINDOWS {
        for scale in [1.0, 2.0] {
            t.set(Page::Edit, win, scale, Lang::En);
            for tab in ["pool", "effects", "transitions", "titles", "generators", "looks", "index"] {
                t.hl.ui.post(ShowTab(tab));
                t.frames(4);
                let at = format!("Edit {} {scale}x {tab}", win.0);
                if tab != "pool" {
                    t.look(&at, if tab == "index" { 2 } else { 12 }, &mut bad);
                    if tab == "looks" {
                        t.press(&["view/gallery"]);
                        t.look(&format!("{at} gallery"), 2, &mut bad);
                        t.press(&["view/luts"]);
                    }
                    continue;
                }
                for table in [false, true] {
                    t.press(&[if table { "pool/browser.table" } else { "pool/browser.grid" }]);
                    for bin in [0, smart::ALL, smart::UNSURE, smart::CAMERAS, smart::OFFLINE] {
                        t.hl.ui.post(OpenBin(bin));
                        t.look(&format!("{at} {} table {table}", if bin == 0 { "main".into() } else { smart::word(bin) }), 8, &mut bad);
                    }
                }
                t.press(&["pool/browser.grid"]);
            }
            t.set(Page::Media, win, scale, Lang::En);
            t.sh.s.media.folder = t._dir.0.join("Project/Sound/Iceland second week");
            for view in ["browser.grid", "browser.strip", "browser.table"] {
                let (f, p) = (format!("files/tools/{view}"), format!("pool/tools/{view}"));
                t.press(&[&f, &p]);
                for bin in [0, smart::ALL, smart::CAMERAS, smart::OFFLINE] {
                    t.hl.ui.post(OpenBin(bin));
                    t.look(&format!("Media {} {scale}x {view} {}", win.0, if bin == 0 { "main".into() } else { smart::word(bin) }), 20, &mut bad);
                }
            }
        }
    }
    bad.sort();
    bad.dedup();
    assert!(bad.is_empty(), "{} findings:\n{}", bad.len(), bad.join("\n"));
}
