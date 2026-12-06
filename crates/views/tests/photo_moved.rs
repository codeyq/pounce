//! From Lightroom, in the window: a catalogue that is chosen comes in by itself, what could not come is said, and photos that are elsewhere are asked for.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Page, Shell};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
}
impl Rig {
    fn new(l: Lang) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(l));
        let mut sh = Shell::new(App::new(Engine::with(Document::new(Project { name: "T".into(), ..Default::default() }))));
        sh.s.page = Page::Photo;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h };
        r.step(6);
        r
    }
    fn step(&mut self, n: usize) {
        let Rig { sh, h } = self;
        (0..n).for_each(|_| drop(h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui))))
    }
    fn says(&mut self, t: &str) -> bool {
        let end = Instant::now() + Duration::from_secs(60);
        while Instant::now() < end {
            self.step(2);
            if self.h.dump().contains(t) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20))
        }
        false
    }
}
/// A catalogue with one photo in the folder `lies`, of which it says that it is in `said`.
fn catalogue(name: &str) -> (PathBuf, PathBuf) {
    let d = std::env::temp_dir().join(format!("pn-moved-{name}-{}", std::process::id()));
    std::fs::create_dir_all(d.join("there")).unwrap();
    let px = vec![[0.4, 0.4, 0.4, 1.0]; 60 * 40];
    pn_media::save_image(&d.join("there/a.jpg"), &pn_media::Image { w: 60, h: 40, px, color_space: "srgb".into() }, pn_media::ImageFormat::Jpeg, 0.9).unwrap();
    let f = d.join("Mine.lrcat");
    let sql = format!("CREATE TABLE AgLibraryRootFolder(id_local, absolutePath, name); CREATE TABLE AgLibraryFolder(id_local, pathFromRoot, rootFolder); CREATE TABLE AgLibraryFile(id_local, baseName, extension, folder); CREATE TABLE Adobe_images(id_local, rootFile, rating);
CREATE TABLE AgLibraryCollection(id_local, name, parent, creationId); INSERT INTO AgLibraryCollection VALUES(9,'Best',NULL,'com.adobe.ag.library.smart_collection');
CREATE TABLE Adobe_imageDevelopSettings(image, text); INSERT INTO Adobe_imageDevelopSettings VALUES(1, 's = {{ Exposure2012 = 1, PerspectiveVertical = 12 }}');
INSERT INTO AgLibraryRootFolder VALUES(4,'{}/','there'); INSERT INTO AgLibraryFolder VALUES(3,'',4); INSERT INTO AgLibraryFile VALUES(2,'a','jpg',3); INSERT INTO Adobe_images VALUES(1,2,4);", d.join("there").display());
    let o = std::process::Command::new("/usr/bin/sqlite3").arg(&f).arg(sql).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    (d, f)
}
fn gone(d: &Path, files: &[&str]) {
    files.iter().for_each(|f| drop(std::fs::remove_file(d.join(f))));
    ["there", "disk"].iter().for_each(|f| drop(std::fs::remove_dir(d.join(f))));
    std::fs::remove_dir(d).unwrap()
}
#[test]
fn a_catalogue_that_is_chosen_comes_in() {
    let (d, f) = catalogue("in");
    let mut r = Rig::new(Lang::En);
    assert!(r.h.dump().contains("Import from Lightroom"), "where there is no photo yet it is offered");
    pn_views::photo_moved::chosen(&mut r.sh.s, &mut r.h.ui, None, &f.to_string_lossy());
    assert!(r.says("Photos from Lightroom: 1, with edits: 1"), "{}", r.h.dump());
    assert!(r.says("Not taken over: perspective (1)") && r.says("without their rules: Best"), "{}", r.h.dump());
    let p = r.sh.s.app.engine.doc.snapshot();
    assert_eq!(p.sequences.values().filter(|s| s.album).map(|s| s.name.as_str()).collect::<Vec<_>>(), ["there"]);
    gone(&d, &["there/a.jpg", "Mine.lrcat"])
}
#[test]
fn photos_that_are_elsewhere_are_asked_for() {
    let (d, f) = catalogue("away");
    std::fs::rename(d.join("there"), d.join("disk")).unwrap();
    let mut r = Rig::new(Lang::Zh);
    pn_views::photo_moved::chosen(&mut r.sh.s, &mut r.h.ui, None, &f.to_string_lossy());
    assert!(r.says("不在目录记录位置的照片：1 张") && r.says("选择所在文件夹"), "{}", r.h.dump());
    assert!(r.sh.s.app.engine.doc.snapshot().media.is_empty() && r.h.ui.cmds.reason("photo.lightroomFolder").is_none());
    pn_views::photo_moved::chosen(&mut r.sh.s, &mut r.h.ui, Some(f), &d.join("disk").to_string_lossy());
    assert!(r.says("已从 Lightroom 导入照片：1 张"), "{}", r.h.dump());
    gone(&d, &["disk/a.jpg", "Mine.lrcat"])
}
