//! Providers are held back in this version: the window has no section for them, no command and no word in the settings. Nothing here opens what is held back.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

pn_gpu::shader_host!();

fn call(app: &Arc<App>, tool: &str, a: Value) -> Value {
    app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
#[test]
fn the_window_has_nothing_of_them() {
    pn_ui::i18n::set_thread_lang(Some(Lang::En));
    let _home = pn_base::Home::new();
    assert!(pn_commands::doors::held(pn_commands::doors::Door::Providers));
    let app = App::new(Engine::new());
    call(&app, "project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180]}));
    call(&app, "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180]}));
    let mut h = Headless::new(3600.0, 3000.0, 1.0);
    h.platform().inset = 84.0;
    let mut sh = Shell::new(app);
    *sh.s.app.ui.write() = Some(sh.host.clone());
    pn_views::prefs::install(&sh.s.app);
    sh.s.page = Page::Edit;
    let settle = |h: &mut Headless, sh: &mut Shell| {
        for _ in 0..6 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(4));
        }
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    };
    settle(&mut h, &mut sh);
    // the settings
    h.ui.run("app.settings");
    settle(&mut h, &mut sh);
    h.ui.persist.set_bool("section/app/privacy", true);
    h.ui.persist.set_bool("section/app/providers", true);
    settle(&mut h, &mut sh);
    let tree = h.tree().nodes.clone();
    let said: String = tree.iter().filter(|n| n.path.contains("app/")).map(|n| format!("{} {} {}\n", n.path, n.label, n.value)).collect();
    assert!(said.contains("app/privacy"), "{said}");
    assert!(!said.to_lowercase().contains("provider"), "{}", said.lines().filter(|l| l.to_lowercase().contains("provider")).collect::<Vec<_>>().join("\n"));
    // the command
    assert!(!pn_views::extensions::offered_cmd("media.generate"));
    let mut ids = vec![];
    pn_views::menus::bar(&[]).iter().for_each(|m| pn_views::menus::commands(m, &mut ids));
    assert!(ids.iter().any(|i| i == "media.look") && !ids.iter().any(|i| i == "media.generate"), "{ids:?}");
    h.ui.run("media.generate");
    settle(&mut h, &mut sh);
    assert!(!h.tree().nodes.iter().any(|n| n.path.contains("app/providers")));
}
