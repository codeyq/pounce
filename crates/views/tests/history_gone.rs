//! core-undo in the window: what the history cannot give is said once, and stays to be read below the oldest step.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::UndoLimits;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Page, Shell};
use serde_json::json;

const AWAY: UndoLimits = UndoLimits { window: 0, packed: 0, most: 128 << 20, block: 1024, free: 0 };
struct Rig {
    sh: Shell,
    h: Headless,
}
impl Rig {
    fn new(lang: Lang, limits: UndoLimits) -> Rig {
        set_thread_lang(Some(lang));
        let app = App::new(Engine::new());
        app.engine.doc.set_undo_limits(limits);
        app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [640, 360]})).unwrap();
        let mut h = Headless::new(1728.0, 1117.0, 2.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h };
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..8 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    fn note(&self, i: usize) {
        let mut x = 0x2545_f491_4f6c_dd1du64 ^ i as u64;
        let text: String = (0..6000)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                char::from(b'a' + (x >> 30) as u8 % 26)
            })
            .collect();
        self.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "project_settings", json!({"op": "set", "values": {"notes": text}})).unwrap();
    }
    /// Every text on the screen that contains one of these.
    fn says(&self, what: &str) -> Vec<String> {
        self.h.tree().nodes.iter().flat_map(|n| [n.label.clone(), n.value.clone()]).filter(|t| t.contains(what)).collect()
    }
}
#[test]
fn a_full_disk_and_what_went() {
    for (lang, told, row) in [(Lang::En, "Older steps cannot be put on the disk (Only", "older steps are gone: Only"), (Lang::Zh, "较早的步骤无法写入磁盘（磁盘只剩", "个较早的步骤已不在：磁盘只剩")] {
        let mut r = Rig::new(lang, UndoLimits { free: u64::MAX / 4, most: 20 << 10, ..AWAY });
        r.h.ui.run("panel.history");
        r.settle();
        assert!(r.says(told).is_empty() && r.says(row).is_empty());
        (0..30).for_each(|i| r.note(i));
        r.settle();
        assert!(!r.says(told).is_empty(), "the toast");
        let gone = r.sh.s.app.engine.doc.undo_trouble().gone;
        let said = r.says(row);
        assert!(gone > 5 && said.iter().any(|t| t.contains(&gone.to_string())), "{gone} {said:?}");
        // once
        assert!(r.sh.s.app.engine.doc.undo_news().is_none());
    }
}
#[test]
fn a_step_that_cannot_be_read_back() {
    for (lang, told, row) in [(Lang::En, "cannot be read back and is no longer in the history", "steps could not be read back: it is not there"), (Lang::Zh, "之后的状态无法读回，已不在历史记录中", "个步骤无法读回：文件或文件夹不存在")] {
        let mut r = Rig::new(lang, AWAY);
        r.h.ui.run("panel.history");
        (0..16).for_each(|i| r.note(i));
        r.settle();
        let doc = r.sh.s.app.engine.doc.clone();
        doc.undo_files()[4..8].iter().for_each(|p| std::fs::remove_file(p).unwrap());
        for _ in 0..20 {
            r.h.ui.run("edit.undo");
            r.settle();
        }
        let lost = doc.undo_trouble().lost;
        assert!(lost > 0 && doc.position().0 == 0, "{lost} {:?}", doc.position());
        assert!(!r.says(told).is_empty(), "the toast");
        let said = r.says(row);
        assert!(said.iter().any(|t| t.contains(&lost.to_string())), "{said:?}");
    }
}
