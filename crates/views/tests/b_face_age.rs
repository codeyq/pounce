//! fx-face-age in the window: the notice that a real person's apparent age is changed, where the effect is first added to a clip, in the window's language and
//! once a clip; the effect has its sliders and the button that finds the faces.
use looked::*;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_views::Obj;
use pn_vision::forms::{Form, halves};
use pn_vision::nets::{self, For, Manifest, Package, Words};
use serde_json::{Value, json};

mod looked;

fn call(t: &T, tool: &str, a: Value) -> Value {
    t.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
/// A network for the age of faces in the library of this test (its numbers are nothing: it changes nothing).
fn installed(t: &T) {
    let numbers = halves(&vec![0.0; 4 * 4 * 9 + 4]);
    let licence = "Anybody may use it for anything.".to_string();
    let manifest = Manifest {
        pounce_network: 1,
        id: "somebody.window".into(),
        name: Words { en: "Somebody's".into(), zh: String::new() },
        version: "1".into(),
        is_for: For::FaceAge.id().into(),
        by: "Somebody".into(),
        made_of: String::new(),
        licence: "Free".into(),
        licence_sha256: nets::sha256(licence.as_bytes()),
        bytes: numbers.len() as u64,
        sha256: nets::sha256(&numbers),
        needs: Default::default(),
        form: Form { side: 16, steps: vec![[4, 4]], ..Default::default() },
    };
    let p = Package { manifest, is_for: For::FaceAge, numbers, licence };
    let dir = std::env::temp_dir().join(format!("pn-views-age-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(format!("window.{}", nets::ENDING));
    std::fs::write(&f, p.write().unwrap()).unwrap();
    call(t, "model", json!({"op": "install", "path": f}));
    let _ = std::fs::remove_file(&f);
    let _ = std::fs::remove_dir(&dir);
}
#[test]
fn the_notice_is_said_once_a_clip_in_the_language_of_the_window() {
    let mut t = T::new();
    installed(&t);
    let clips: Vec<Id> = t.sh.s.app.engine.doc.snapshot().active().unwrap().video[0].clips.iter().map(|c| c.id).collect();
    let add = |t: &mut T, c: Id| {
        let T { sh, hl, .. } = t;
        sh.s.run(&mut hl.ui, "fx", json!({"op": "add", "target": format!("clip:{c}"), "type": "face_age"})).unwrap_or_else(|| panic!("refused"))
    };
    let notices = |t: &T| t.sh.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>();
    set_thread_lang(Some(Lang::Zh));
    let n = notices(&t).len();
    add(&mut t, clips[0]);
    let said = notices(&t);
    assert!(said.len() == n + 1 && said[n].contains("同意") && said[n].contains("年龄"), "{said:?}");
    // the same clip again: nothing more
    add(&mut t, clips[0]);
    assert_eq!(notices(&t).len(), n + 1);
    // another clip, in English
    set_thread_lang(Some(Lang::En));
    add(&mut t, clips[1]);
    let said = notices(&t);
    assert!(said.len() == n + 2 && said[n + 1] == pn_commands::tools::FACE_AGE_NOTICE, "{said:?}");
    // the effect, its sliders and what finds the faces
    t.select(Obj::Clip(clips[1]));
    t.frames(3);
    for k in pn_views::inspector::grid::known(&mut t.hl.ui) {
        t.hl.ui.persist.set_bool(&format!("section/{k}"), true)
    }
    t.frames(3);
    let labels: Vec<String> = t.hl.tree().nodes.iter().map(|n| n.label.clone()).collect();
    for w in ["Face Age", "Face 1", "Face 2", "Face 3", "Face 4", "Show mask", "Find the faces"] {
        assert!(labels.iter().any(|l| l.starts_with(w)), "{w}: {:?}", labels.iter().filter(|l| l.contains("Face") || l.contains("face") || l.contains("mask")).collect::<Vec<_>>());
    }
}
