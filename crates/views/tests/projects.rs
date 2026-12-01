//! Projects of a library in the start panel: added, searched, renamed, removed and put back with the pointer; opened with a double click.
use pn_commands::App;
use pn_engine::Engine;
use pn_model::{Project, serialize};
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::Shell;
use std::path::PathBuf;
use std::time::Duration;

/// The list is of all libraries of the process.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
}
impl Rig {
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        self.step();
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        for _ in 0..600 {
            self.step();
            if f(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{what} did not come:\n{}", self.h.dump());
    }
    fn has(&self, name: &str) -> bool {
        self.h.dump().contains(name)
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        let name = self.dir.file_name().unwrap().to_string_lossy().into_owned();
        let _ = self.sh.s.app.call(&pn_commands::Ctx::none(), "project_manager", serde_json::json!({"op": "library_remove", "name": name}));
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
#[test]
fn a_library_in_the_start_panel() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if std::env::var_os("POUNCE_HOME").is_none() {
        return;
    }
    set_thread_lang(Some(Lang::En));
    let tag = format!("zq{}", std::process::id());
    let dir = std::env::temp_dir().join(format!("lib-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    for n in ["Alpha", "Beta"] {
        let name = format!("{n} {tag}");
        serialize::save_project(&Project { name: name.clone(), uuid: pn_model::new_uuid(), ..Default::default() }, &dir.join(format!("{name}.pounce"))).unwrap();
    }
    let mut r = Rig { sh: Shell::new(App::new(Engine::new())), h: Headless::new(1280.0, 800.0, 1.0), dir: dir.clone() };
    r.step();
    r.h.ui.run("project.close");
    r.until("the start panel", |r| !r.sh.s.open && r.has("projects"));
    r.run("click start/projects");
    r.h.platform().open_answers.push_back(vec![dir.clone()]);
    r.run("click projects/add");
    r.until("the projects", |r| r.has(&format!("Alpha {tag}")) && r.has(&format!("Beta {tag}")));
    // only what is searched for
    r.run("set projects/search Beta");
    r.until("one project", |r| !r.has(&format!("Alpha {tag}")) && r.has(&format!("Beta {tag}")));
    r.run("rclick project.0\nclick popup/rename");
    // the name is selected: what is typed takes its place
    r.run(&format!("type Beta two {tag}\nkey enter"));
    r.until("the new name", |r| r.has(&format!("Beta two {tag}")) || dir.join(format!("Beta two {tag}.pounce")).is_file());
    r.run("set projects/search two");
    r.until("it in the list", |r| r.has(&format!("Beta two {tag}")));
    // removed and put back
    r.run("rclick project.0\nclick popup/trash");
    r.until("it to go", |_| !dir.join(format!("Beta two {tag}.pounce")).exists());
    r.run("click projects/removed");
    r.until("it among the removed", |r| r.h.tree().find("project.0").is_some() && r.has("Beta two"));
    r.run("rclick project.0\nclick popup/restore");
    r.until("it to be back", |_| dir.join(format!("Beta two {tag}.pounce")).is_file());
    r.run("click projects/removed");
    r.until("it in the list again", |r| r.has(&format!("Beta two {tag}")));
    r.run("dblclick project.0");
    r.until("it to open", |r| r.sh.s.open && r.sh.s.f.p.path.contains("Beta two"));
}
/// As thumbnails: what each project looks like, its name, what it is; the same clicks and menu as in the list.
#[test]
fn projects_as_thumbnails() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if std::env::var_os("POUNCE_HOME").is_none() {
        return;
    }
    set_thread_lang(Some(Lang::En));
    let tag = format!("zt{}", std::process::id());
    let dir = std::env::temp_dir().join(format!("lib-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    let r25 = pn_base::FrameRate::new(25, 1);
    for (n, c) in [("Alpha", [1.0, 0.0, 0.0, 1.0f32]), ("Beta", [0.0, 0.0, 1.0, 1.0]), ("Gamma", [0.0; 4]), ("Delta", [0.0, 1.0, 0.0, 1.0])] {
        let mut p = Project { name: format!("{n} {tag}"), uuid: pn_model::new_uuid(), ..Default::default() };
        let s = pn_model::edit::new_sequence(&mut p, "Cut", r25, 320, 180, 1, 0).unwrap();
        p.active_sequence = s;
        // (the third has nothing on its timeline)
        if n != "Gamma" {
            let spec = pn_model::edit::SourceSpec { kind: pn_model::ClipKind::Generator, generator: "solid".into(), src_out: Some(r25.from_frame(50)), want_audio: false, ..Default::default() };
            let made = pn_model::edit::place(&mut p, s, &spec, pn_model::edit::PlaceMode::Append, pn_base::Time::ZERO, None, None, None).unwrap();
            p.clip_mut(s, made.video[0]).unwrap().gen_params.set(pn_model::schemas::generator("solid").unwrap(), "color", c, None).unwrap();
        }
        serialize::save_project(&p, &dir.join(format!("{n}.pounce"))).unwrap();
    }
    std::fs::write(dir.join("Epsilon.pounce"), "{\"format\": \"pounce\", ").unwrap();
    let mut r = Rig { sh: Shell::new(App::new(Engine::new())), h: Headless::new(1280.0, 800.0, 1.0), dir: dir.clone() };
    r.step();
    r.h.ui.run("project.close");
    r.until("the start panel", |r| !r.sh.s.open && r.has("projects"));
    r.run("click start/projects");
    r.h.platform().open_answers.push_back(vec![dir.clone()]);
    r.run("click projects/add");
    r.until("the projects", |r| r.has(&format!("Alpha {tag}")) && r.has("Epsilon"));
    r.run("set projects/search lib-zt");
    r.run("click projects/sort/name");
    let nodes = |r: &Rig, of: &str| -> Vec<(String, pn_base::Rect, String)> {
        let mut v: Vec<_> = r.h.tree().nodes.iter().filter(|n| n.path.contains(of)).map(|n| (n.label.clone(), n.rect, n.value.clone())).collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    };
    r.until("only these", |r| nodes(r, "projects/rows/project.").len() == 5 || nodes(r, "project.").len() == 5);
    assert!(nodes(&r, "picture.").is_empty(), "a list has none");
    r.run("click projects/view/thumbnails");
    r.until("the pictures", |r| nodes(r, "picture.").len() == 3);
    let cards = nodes(&r, "project.");
    assert_eq!(cards.iter().map(|c| c.0.split(' ').next().unwrap()).collect::<Vec<_>>(), ["Alpha", "Beta", "Delta", "Epsilon", "Gamma"]);
    // three beside each other, and the names of two rows
    assert!(cards[0].1.y == cards[1].1.y && cards[1].1.y == cards[2].1.y && cards[3].1.y > cards[0].1.y + cards[0].1.h - 1.0 && cards[4].1.y == cards[3].1.y, "{cards:?}");
    assert!(cards[0].2.contains("1 timelines") && cards[0].2.contains("0:00:02") && cards[0].2.contains("B"), "{}", cards[0].2);
    let pics = nodes(&r, "picture.");
    assert_eq!(pics.iter().map(|c| c.0.split(' ').next().unwrap()).collect::<Vec<_>>(), ["Alpha", "Beta", "Delta"], "nothing to see of the others");
    r.run("wait 0.5");
    let px = r.h.pixels().unwrap();
    let w = r.h.pixel_size().0 as usize;
    for (p, want) in pics.iter().zip([0usize, 2, 1]) {
        assert!((p.1.w / p.1.h - 16.0 / 9.0).abs() < 0.02, "{:?}", p.1);
        let c = p.1.center();
        let at = (c.y as usize * w + c.x as usize) * 4;
        let rgb = &px[at..at + 3];
        assert!((0..3).all(|k| (rgb[k] > 120) == (k == want)), "{}: {rgb:?}", p.0);
    }
    // renamed in place, removed, opened
    r.run("rclick project.0\nclick popup/rename");
    r.run(&format!("type Omega {tag}\nkey enter"));
    r.until("the new name", |r| dir.join(format!("Omega {tag}.pounce")).is_file() && nodes(r, "project.").iter().any(|n| n.0.starts_with("Omega")));
    r.run("set projects/search Omega");
    r.until("it alone", |r| nodes(r, "project.").len() == 1 && nodes(r, "picture.").len() == 1);
    r.run("dblclick project.0");
    r.until("it to open", |r| r.sh.s.open && r.sh.s.f.p.path.contains("Omega"));
}
