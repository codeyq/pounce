//! Several photos are chosen, and no group: every control of the column does to all of them what it does to one, in one step. What differs between them keeps its
//! difference while a slider is dragged and is one value when it is typed (G-50). Masks go with the same mask of the others.
use pn_base::*;
use pn_commands::{App, Ctx, id_of};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Role, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;

type Id = pn_base::Id;
const W: u32 = 900;
const H: u32 = 600;
struct Rig {
    sh: Shell,
    h: Headless,
    c: Vec<Id>,
    dir: PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        for i in 0..self.c.len() {
            let _ = std::fs::remove_file(self.dir.join(format!("{i}.png")));
        }
        let _ = std::fs::remove_dir(&self.dir);
    }
}
impl Rig {
    /// An album of four photos; the first three are chosen. `raw`: they are taken for camera RAW.
    fn new(name: &str, raw: bool) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
        let dir = std::env::temp_dir().join(format!("pn-photo-several-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files: Vec<PathBuf> = (0..4).map(|i| {
            let f = dir.join(format!("{i}.png"));
            // (bars that lean: there is something to straighten)
            let px = (0..W * H).map(|k| { let (x, y) = ((k % W) as f32, (k / W) as f32); let v = if ((x + 0.05 * y) / 90.0) as u32 % 2 == ((y - 0.05 * x + 60.0) / 90.0) as u32 % 2 { 0.25 } else { 0.6 } + 0.02 * i as f32; [v, v * 0.95, v * 0.85, 1.0] }).collect();
            pn_media::save_image(&f, &pn_media::Image { w: W, h: H, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
            f
        }).collect();
        let mut sh = Shell::new(App::new(Engine::with(Document::new(Project { name: "T".into(), ..Default::default() }))));
        sh.s.page = Page::Photo;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, c: vec![], dir };
        r.settle();
        let ids: Vec<Value> = r.call("media_import", json!({"paths": files}))["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
        let o = r.call("photo", json!({"op": "album", "name": "Real", "ids": ids}));
        r.c = o["added"].as_array().unwrap().iter().map(|c| id_of(&c["clip"]).unwrap()).collect();
        if raw {
            r.sh.s.app.engine.doc.edit("raw", "", |p| {
                let all: Vec<Id> = p.media.keys().copied().collect();
                for m in all {
                    p.media_mut(m)?.info.video[0].raw = true
                }
                Ok(())
            }).unwrap();
        }
        r.call("timeline", json!({"op": "activate", "timeline": o["album"]}));
        for c in r.c.clone().iter().filter(|_| raw) {
            // (as import leaves camera RAW)
            let c = format!("clip:{c}");
            r.call("photo", json!({"op": "edit", "ids": [c], "values": {"exposure": 0.0}}));
            let n = r.call("grade_node", json!({"op": "add", "clip": c, "kind": "corrector"}))["node"].clone();
            r.call("grade_node", json!({"op": "set", "node": format!("node:{}/{n}", &c[5..]), "values": {"label": "As the camera showed it"}}));
        }
        r.settle();
        r.choose(3);
        r
    }
    /// The first photos are chosen, the first of them is looked at.
    fn choose(&mut self, n: usize) {
        self.sh.s.reach(self.c[0]);
        for i in 1..n {
            let c = self.c[i];
            self.sh.s.sel.add(Obj::Clip(c));
        }
        self.sh.s.sel.lead = Some(Obj::Clip(self.c[0]));
        self.settle();
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.settle();
    }
    /// All that is known of each photo.
    fn all(&self) -> Vec<String> {
        let p = self.sh.s.app.engine.doc.snapshot();
        let q = p.sequences.values().find(|q| q.album).unwrap().clone();
        self.c.iter().map(|c| { let c = q.clip(*c).unwrap(); format!("{} {}", serde_json::to_string(&**c).unwrap(), serde_json::to_string(&**p.media.get(&c.media).unwrap()).unwrap()) }).collect()
    }
    /// What is done in the background is done.
    fn rest(&mut self) {
        for _ in 0..200 {
            self.settle();
            if self.sh.s.tasks.running() == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        self.settle();
    }
}
/// What has nothing to do with the settings of photos: it opens, chooses what the next thing is for, or is of something else.
const QUIET: [&str; 30] = [
    // (lines of the history: they are of one photo, and the newest is what is there)
    "info/past.",
    // (the hue of a colour of which there is none yet: it is kept for when there is)
    "grading_hue/",
    "/open", "parts/", "scope/", "merge/", "photo.tabs", "channels/", "curves/list", "photo.grading/", "photo.grading~2/", "repair.how/", "repair.brush", "repair.size/", "repair.soft/", "look.spots", "photo.denoise", "photo.enlarge",
    // the next press in the photo is for it: tested below
    "pick.grey", "point_pick", "guides.draw", "crop.tool", "photo.red", "photo.orange", "photo.yellow", "photo.green", "photo.aqua", "photo.blue", "photo.purple", "photo.magenta",
];
/// What there is nothing to find for in these pictures: `what_is_found_is_looked_for_in_all`.
const FINDS: [&str; 5] = ["repair.find_dust", "repair.find_eyes", "repair.people", "photo.as_camera", "photo/compose"];
/// Every control of every tab changes the three photos that are chosen and no other, in one step.
#[test]
fn every_control_of_the_column() {
    let (mut table, mut wrong): (Vec<String>, Vec<String>) = Default::default();
    let mut seen = std::collections::BTreeSet::new();
    for raw in [false, true] {
        let mut r = Rig::new(if raw { "raw" } else { "plain" }, raw);
        for tab in ["light", "colour", "detail", "frame", "repair", "info"] {
            // (what is only there while something is on, is)
            let on = json!({"sharpening": 30, "look": "clean_cinema"});
            if matches!(tab, "colour" | "detail") {
                r.call("photo", json!({"op": "edit", "ids": r.c.iter().map(|c| format!("clip:{c}")).collect::<Vec<_>>(), "values": on}));
            }
            r.run(&format!("click photo.tabs/photo.{tab}"));
            let all: Vec<(String, Role, String)> = r.h.tree().nodes.iter().filter(|n| n.path.contains("inspector/")).map(|n| (n.path.clone(), n.role, n.label.clone())).collect();
            for (path, role, name) in all {
                let quiet = QUIET.iter().chain(&FINDS).any(|q| path.contains(q)) || path.ends_with("/modified");
                let acts = match role {
                    Role::Slider => format!("drag {path} 24 0 4"),
                    Role::Wheel => format!("drag {path} 12 6 4"),
                    Role::Number => format!("dblclick {path}\nkey cmd+a\ntype {}\nkey enter", if path.contains("raw_temperature") { "4000" } else if path.contains("log_") { "0.1" } else { "7" }),
                    Role::Dropdown => format!("click {path}\nkey down\n{}key enter", if path.contains("/profile/") { "" } else { "key down\n" }),
                    Role::Field | Role::TextArea => format!("click {path}\nkey cmd+a\ntype word\nkey tab"),
                    Role::Key => format!("drag {path} 0 {} 4", if path.ends_with("y.1") { 12 } else { -12 }),
                    Role::Button | Role::Toggle | Role::Radio | Role::Switch | Role::Checkbox => format!("click {path}"),
                    _ => continue,
                };
                if quiet || !seen.insert((raw, path.clone())) {
                    continue;
                }
                let (was, step) = (r.all(), r.sh.s.app.engine.doc.position().0);
                r.run(&acts);
                r.rest();
                let now = r.all();
                let steps = r.sh.s.app.engine.doc.position().0 as i64 - step as i64;
                let changed: Vec<usize> = (0..4).filter(|i| was[*i] != now[*i]).collect();
                let short = path.rsplit("inspector/").next().unwrap_or_default().to_string();
                let line = format!("{tab} | {name} | {short} | {changed:?} | {steps}");
                // (what is as it was asked for already changes nothing: "Off" of what is off)
                let still = steps == 0 && changed.is_empty() && (["/off", "/on", "original", "3:2", "/as_shot"].iter().any(|k| short.ends_with(k)));
                if !still && (changed != [0, 1, 2] || steps != 1) {
                    wrong.push(line.clone())
                }
                table.push(line);
                for _ in 0..steps.max(0) {
                    r.sh.s.app.engine.doc.undo();
                }
                r.settle();
                r.choose(3);
                if r.all() != was {
                    wrong.push(format!("{short}: undo does not bring it back"))
                }
            }
        }
        r.sh.s.app.engine.playback.shutdown();
    }
    println!("{}", table.join("\n"));
    assert!(wrong.is_empty(), "{} of {}:\n{}", wrong.len(), table.len(), wrong.join("\n"));
    assert!(table.len() > 120, "{}", table.len());
}
impl Rig {
    fn viewer(&self) -> Rect {
        self.h.tree().find("viewer/program").unwrap_or_else(|| panic!("{}", self.h.dump())).rect
    }
    /// A drag over the photo, in shares of the place where it is.
    fn over(&mut self, a: [f32; 2], b: [f32; 2]) {
        let v = self.viewer();
        let to = |p: [f32; 2]| format!("{} {}", v.x + p[0] * v.w, v.y + p[1] * v.h);
        let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
        self.run(&format!("down {}\nmouse {}\nmouse {}\nup {}", to(a), to(mid), to(b), to(b)));
        self.rest();
    }
    /// What was done changed these photos, in one step; it is taken back.
    fn changes(&mut self, what: &str, want: &[usize], act: impl FnOnce(&mut Rig)) {
        let (was, step) = (self.all(), self.sh.s.app.engine.doc.position().0);
        act(self);
        self.rest();
        let now = self.all();
        let changed: Vec<usize> = (0..4).filter(|i| was[*i] != now[*i]).collect();
        assert_eq!((&changed[..], self.sh.s.app.engine.doc.position().0), (want, step + 1), "{what}\n{}", self.h.dump());
        self.sh.s.app.engine.doc.undo();
        self.settle();
        assert_eq!(self.all(), was, "{what}: taken back");
        self.run("key escape");
        self.choose(3);
    }
    fn masks(&self, i: usize) -> Vec<Node> {
        let c = self.sh.s.clip_ref(self.c[i]).unwrap().clone();
        c.grade.iter().flat_map(|g| &g.nodes).filter(|n| pn_commands::tools::photo_parts::is_mask(n)).cloned().collect()
    }
    fn exposures(&self, k: usize) -> Vec<f32> {
        (0..3).map(|i| self.masks(i)[k].params.f(schemas::node(), schemas::np::EXPOSURE, Time::ZERO)).collect()
    }
}
/// What is pressed or drawn in the photo is for all that are chosen: a place that is grey, a colour, a crop, lines, a repair, a mask.
#[test]
fn what_is_done_in_the_photo_is_done_to_all() {
    let mut r = Rig::new("pressed", false);
    r.run("click photo.tabs/photo.colour");
    r.changes("a grey place", &[0, 1, 2], |r| { r.run("click inspector/photo/pick.grey"); r.over([0.4, 0.5], [0.4, 0.5]) });
    r.changes("a point colour", &[0, 1, 2], |r| { r.run("click inspector/photo/photo.point_pick"); r.over([0.4, 0.5], [0.4, 0.5]) });
    r.run("click photo.tabs/photo.frame");
    r.changes("lines", &[0, 1, 2], |r| { r.run("click inspector/photo/guides.draw"); r.over([0.4, 0.3], [0.42, 0.7]) });
    r.changes("a crop by hand", &[0, 1, 2], |r| {
        r.run("click inspector/photo/photo.crop");
        r.run("drag viewer/crop/topLeft 60 40 4")
    });
    r.changes("turned by hand", &[0, 1, 2], |r| r.run("click inspector/photo/photo.crop\ndrag viewer/crop/rotate 80 10 4"));
    r.run("click photo.tabs/photo.repair");
    r.changes("a repair", &[0, 1, 2], |r| { r.run("click repair.how/repair.heal\nclick repair.brush"); r.over([0.6, 0.6], [0.6, 0.6]) });
    r.changes("a gradient", &[0, 1, 2], |r| { r.run("click parts/part.new\nclick parts/popup/linear"); r.over([0.5, 0.3], [0.5, 0.6]) });
    r.changes("a stroke is of the photo under it", &[0], |r| { r.run("click parts/part.new\nclick parts/popup/brush"); r.over([0.3, 0.3], [0.4, 0.3]) });
    r.sh.s.app.engine.playback.shutdown();
}
/// A mask that is a copy changes with its copies: what it does, how much of it there is, its edge, where it lies; ⌫, D and R mean all of them. Another one stays as it is.
#[test]
fn a_mask_goes_with_the_same_mask_of_the_others() {
    let mut r = Rig::new("masks", false);
    r.run("click parts/part.new\nclick parts/popup/linear");
    r.over([0.5, 0.3], [0.5, 0.6]);
    // one that only the second photo has
    r.call("photo", json!({"op": "mask", "ids": [format!("clip:{}", r.c[1])], "part": "radial", "points": [[0.2, 0.2], [0.3, 0.3]]}));
    let m = r.masks(0)[0].id;
    r.choose(3);
    r.run(&format!("click parts/part.{m}\nclick photo.tabs/photo.light"));
    r.run("dblclick inspector/photo/exposure/value\nkey cmd+a\ntype -1\nkey enter");
    assert_eq!(r.exposures(0), [-1.0; 3]);
    assert_eq!(r.masks(1)[1].params.f(schemas::node(), schemas::np::EXPOSURE, Time::ZERO), 0.0);
    // what differs keeps its difference while it is pulled
    let (c, n) = (r.c[1], r.masks(1)[0].id);
    r.call("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"exposure": -2, "mix": 0.5}}));
    r.settle();
    r.run("drag inspector/photo/exposure/slider 30 0 5");
    let v = r.exposures(0);
    assert!(v[0] > -0.9 && (v[0] - v[1] - 1.0).abs() < 1e-3 && v[0] == v[2], "{v:?}");
    r.run("drag parts/amount/slider -20 0 5");
    let mix: Vec<f32> = (0..3).map(|i| r.masks(i)[0].params.f(schemas::node(), schemas::np::MIX, Time::ZERO)).collect();
    assert!(mix[0] < 0.99 && (mix[0] - mix[1] - 0.5).abs() < 0.011 && mix[0] == mix[2], "{mix:?}");
    let soft = |r: &Rig| (0..3).map(|i| r.masks(i)[0].windows[0].params.get(schemas::window(), schemas::window().find("softness").unwrap(), Time::ZERO)[0]).collect::<Vec<_>>();
    let was = soft(&r);
    r.run("drag parts/edge/slider 20 0 5");
    assert!(soft(&r)[0] != was[0] && soft(&r).iter().all(|s| *s == soft(&r)[0]), "{:?}", soft(&r));
    // off and gone: in all of them, each time one step; R is the crop tool of the photo, and takes back nothing of a mask
    let on = |r: &Rig| (0..3).map(|i| r.masks(i)[0].enabled).collect::<Vec<_>>();
    r.run(&format!("click parts/part.{m}"));
    r.run("key d");
    assert_eq!(on(&r), [false; 3]);
    r.run("key d");
    let (was, step) = (r.exposures(0), r.sh.s.app.engine.doc.position().0);
    r.run("key r");
    assert!(pn_views::photo_crop::editing(&r.sh.s).is_some() && r.exposures(0) == was && was[0] != 0.0);
    r.run("key r");
    r.run(&format!("click parts/part.{m}"));
    // (the menu of masks does)
    r.run("click parts/part.new\nclick parts/popup/reset");
    assert_eq!((r.exposures(0), r.sh.s.app.engine.doc.position().0), (vec![0.0; 3], step + 1));
    let step = step + 1;
    r.run("key backspace");
    assert_eq!((0..3).map(|i| r.masks(i).len()).collect::<Vec<_>>(), [0, 1, 0]);
    assert_eq!(r.sh.s.app.engine.doc.position().0, step + 1);
    r.sh.s.app.engine.playback.shutdown();
}
/// Numbers of effects, of the lens and of the frame are as those of light: what differs is told, a pull keeps it, what is typed is for all, and the dot takes all back.
#[test]
fn what_differs_keeps_its_difference() {
    let mut r = Rig::new("differ", true);
    for (tab, k, path) in [("detail", "clarity", "clarity"), ("detail", "grain", "grain"), ("colour", "red_hue", "slice_red.2"), ("colour", "raw_temperature", "raw_temperature"), ("colour", "grading_balance", "grading_balance"), ("frame", "straighten", "straighten"), ("frame", "purple_fringe", "purple_fringe"), ("light", "shadows", "shadows")] {
        let (low, by) = match k { "raw_temperature" => (4000.0, 500.0), "straighten" => (1.0, 2.0), _ => (10.0, 20.0) };
        for i in 0..3 {
            r.call("photo", json!({"op": "edit", "ids": [format!("clip:{}", r.c[i])], "values": {k: low + by * i as f64}}));
        }
        r.choose(3);
        r.run(&format!("click photo.tabs/photo.{tab}"));
        let now = |r: &Rig| -> Vec<f64> {
            let p = r.sh.s.app.engine.doc.snapshot();
            let q = p.sequences.values().find(|q| q.album).unwrap().clone();
            (0..3).map(|i| {
                let c = q.clip(r.c[i]).unwrap();
                match k {
                    "raw_temperature" => pn_commands::tools::photo_white::now(&p.media[&c.media])[0],
                    "straighten" => c.video.f(schemas::clip_video(), schemas::cv::ROTATION, Time::ZERO) as f64,
                    k if pn_commands::tools::photo_effects::ALL.iter().any(|e| e.0 == k) => pn_commands::tools::photo_effects::value(&c.fx, k) as f64,
                    k => pn_commands::tools::photo_values::now(c.grade.as_ref().unwrap().nodes.iter().find(|n| n.label.is_empty()).unwrap(), k).unwrap(),
                }
            }).collect()
        };
        let row = format!("inspector/photo/{path}");
        let told = r.h.tree().nodes.iter().find(|n| n.path.ends_with(&row)).map(|n| n.flags.has(pn_ui::prelude::Flags::MIXED));
        assert_eq!(told, Some(true), "{k} says that they differ");
        r.run(&format!("drag {row}/slider 12 0 4"));
        let v = now(&r);
        assert!(v[0] != low && (0..2).all(|i| (v[i + 1] - v[i] - by).abs() < by * 0.02), "{k}: {v:?}");
        let typed = if k == "raw_temperature" { 6000.0 } else { 5.0 };
        r.run(&format!("dblclick {row}/value\nkey cmd+a\ntype {typed}\nkey enter"));
        assert!(now(&r).iter().all(|x| (x - typed).abs() < 0.01), "{k}: {:?}", now(&r));
    }
    r.sh.s.app.engine.playback.shutdown();
}
/// A set got one white balance when it was made: nobody chose it, so no row says that it was changed. (Tenths of the tint are not shown.)
#[test]
fn what_import_evened_was_changed_by_nobody() {
    let mut r = Rig::new("evened", true);
    r.call("grade_group", json!({"op": "add", "clips": r.c[..2].iter().map(|c| format!("clip:{c}")).collect::<Vec<_>>(), "name": "G"}));
    r.sh.s.app.engine.doc.edit("even", "", |p| {
        p.groups.iter_mut().for_each(|g| g.white = Some([5650.0, 5.4]));
        let all: Vec<Id> = p.media.keys().copied().collect();
        for m in all {
            let raw = &mut p.media_mut(m)?.decode.raw;
            (raw.kelvin, raw.tint) = (5650, 54)
        }
        Ok(())
    }).unwrap();
    r.choose(1);
    r.run("click photo.tabs/photo.colour");
    let d = r.h.dump();
    assert!(d.contains("photo/raw_tint/value") && !d.contains("raw_tint/modified") && !d.contains("raw_temperature/modified"), "{d}");
    r.sh.s.app.engine.playback.shutdown();
}
/// While a mask is chosen, also one that is a range alone, nothing is offered that would change the whole photo.
#[test]
fn a_mask_has_what_a_part_can_have() {
    let mut r = Rig::new("part", true);
    r.call("photo", json!({"op": "mask", "ids": [format!("clip:{}", r.c[0])], "part": "light", "tones": [0.2, 0.5]}));
    r.choose(1);
    let rows = |r: &mut Rig, tab: &str| { r.run(&format!("click photo.tabs/photo.{tab}")); r.h.dump() };
    let d = rows(&mut r, "detail");
    assert!(d.contains("photo/clarity/slider") && !d.contains("photo/sharpen/slider"));
    let m = r.masks(0)[0].id;
    r.run(&format!("click parts/part.{m}"));
    let d = rows(&mut r, "detail");
    assert!(!d.contains("photo/vignette") && !d.contains("photo.denoise") && !d.contains("photo.enlarge") && d.contains("photo/sharpen/slider"), "{d}");
    // each row of it is of the mask, and changes nothing of the whole photo
    for k in ["sharpen", "sharpen_radius", "blur", "nr_luma", "nr_chroma", "texture", "clarity", "dehaze", "grain"] {
        let now = |r: &Rig| r.masks(0)[0].params.float(schemas::node(), k, Time::ZERO);
        let was = now(&r);
        r.run(&format!("drag inspector/photo/{k}/slider 30 0 4"));
        assert!(now(&r) > was, "{k}: {was} {}", now(&r));
        let p = r.sh.s.f.p.clone();
        let fx = p.sequences.values().flat_map(|s| &s.video).flat_map(|t| &t.clips).flat_map(|c| &c.fx).chain(p.groups.iter().flat_map(|g| &g.fx)).map(|e| e.kind.clone()).collect::<Vec<_>>();
        assert!(fx.is_empty(), "{k} changed the whole photo: {fx:?}")
    }
    let d = rows(&mut r, "colour");
    assert!(!d.contains("photo/look/value") && !d.contains("photo/black_and_white") && !d.contains("photo/raw_temperature") && d.contains("photo/temp/slider"), "{d}");
    r.sh.s.app.engine.playback.shutdown();
}
/// What cameras wrote of several photos is what all of them say: where they differ there is a dash, and no path of one of them.
#[test]
fn what_the_cameras_wrote_of_several() {
    let mut r = Rig::new("wrote", false);
    r.sh.s.app.engine.doc.edit("meta", "", |p| {
        let all: Vec<Id> = p.media.keys().copied().collect();
        for (i, m) in all.into_iter().enumerate() {
            let meta = &mut p.media_mut(m)?.info.meta;
            meta.insert("iso".into(), format!("{}", 100 * (i + 1)));
            meta.insert("lens".into(), "40 mm f/2".into());
        }
        Ok(())
    }).unwrap();
    r.run("click photo.tabs/photo.info");
    let says = |r: &Rig, k: &str| r.h.tree().nodes.iter().find(|n| n.role == Role::Text && n.path.contains(k)).map(|n| n.value.clone());
    assert_eq!((says(&r, "info/info.iso").as_deref(), says(&r, "info/info.lens").as_deref(), says(&r, "info/info.file")), (Some("—"), Some("40 mm f/2"), None));
    r.choose(1);
    assert_eq!((says(&r, "info/info.iso").as_deref(), says(&r, "info/info.file").is_some()), (Some("100"), true));
    r.sh.s.app.engine.playback.shutdown();
}
