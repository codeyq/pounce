//! Covers from the window: the timeline that is made is shown, and its words are chosen. And what somebody said, finished.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::ClipKind;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn made(id: &str, lang: Lang, at: f64) -> (Shell, Headless, pn_base::Home) {
    pn_views::strings::register();
    pn_ui::i18n::set_thread_lang(Some(lang));
    let home = pn_base::Home::new();
    let app = App::new(Engine::new());
    app.engine.sound.set_silent();
    let call = |tool: &str, a: Value| app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    call("project", json!({"op": "new", "name": "T", "rate": "25", "size": [640, 360], "discard": true}));
    call("timeline", json!({"op": "create", "name": "Hills", "rate": "25", "size": [640, 360]}));
    for g in ["smpte_bars", "gradient", "checkerboard"] {
        call("place", json!({"source": {"kind": "generator", "generator": g, "duration": "2"}, "mode": "append"}));
    }
    let film = app.project().active_sequence;
    let mut h = Headless::new(1728.0, 1117.0, 1.0);
    h.platform().inset = 84.0;
    let mut sh = Shell::new(app.clone());
    sh.s.page = Page::Edit;
    let mut step = |sh: &mut Shell, h: &mut Headless| h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    (0..6).for_each(|_| step(&mut sh, &mut h));
    sh.s.place_playhead(pn_base::Time::from_secs(at), false);
    (0..4).for_each(|_| step(&mut sh, &mut h));
    assert_eq!(h.ui.cmds.reason(id), None);
    h.ui.run(id);
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        step(&mut sh, &mut h);
        if app.project().active_sequence != film && sh.s.sel.iter().any(|o| matches!(o, Obj::Clip(c) if app.project().active().is_some_and(|q| q.clip(*c).is_some_and(|c| c.kind == ClipKind::Title)))) {
            (0..8).for_each(|_| step(&mut sh, &mut h));
            return (sh, h, home);
        }
        assert!(Instant::now() < end, "no cover was made");
        std::thread::sleep(Duration::from_millis(10))
    }
}
/// What is shown and chosen then.
fn seen(sh: &Shell) -> (String, (u32, u32), String, bool) {
    let p = sh.s.app.project();
    let q = p.active().unwrap().clone();
    let t = q.video.iter().flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Title).unwrap_or_else(|| panic!("{} has no words", q.name)).clone();
    (q.name.clone(), (q.width, q.height), t.gen_params.text("text").to_string(), sh.s.sel.iter().eq([&Obj::Clip(t.id)]))
}
#[test]
fn a_cover_is_made_and_its_words_are_chosen() {
    let (sh, ..) = made("cover.here", Lang::En, 3.0);
    assert_eq!(seen(&sh), ("Hills cover".into(), (1920, 1080), "Title".into(), true));
    let (sh, ..) = made("cover.upright", Lang::Zh, 0.0);
    assert_eq!(seen(&sh), ("Hills 封面 3:4".into(), (1080, 1440), "标题".into(), true));
    let (sh, ..) = made("cover.best", Lang::Zh, 0.0);
    assert_eq!(seen(&sh), ("Hills 封面".into(), (1920, 1080), "标题".into(), true));
}
/// Finish talking head: what was transcribed becomes a film, in one step.
#[test]
fn what_somebody_said_is_finished() {
    pn_views::strings::register();
    pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
    let _home = pn_base::Home::new();
    let dir = std::env::temp_dir().join(format!("pn-talk-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let app = App::new(Engine::new());
    app.engine.sound.set_silent();
    let call = |tool: &str, a: Value| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    call("project", json!({"op": "new", "name": "T", "rate": "25", "size": [320, 180], "discard": true}));
    call("timeline", json!({"op": "create", "name": "Talk", "rate": "25", "size": [320, 180]}));
    let pic = dir.join("face.png");
    pn_media::save_image(&pic, &pn_media::Image { w: 320, h: 180, px: (0..320 * 180).map(|i| [(i % 320) as f32 / 320.0, 0.5, 0.3, 1.0]).collect(), color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let said = [(0.5, 3.0, "Today we look at light."), (6.5, 9.5, "It falls from above."), (13.0, 16.0, "And then it is over.")];
    let wav = dir.join("voice.wav");
    let x: Vec<f32> = (0..48_000 * 17).map(|i| { let t = i as f64 / 48_000.0; if said.iter().any(|s| t >= s.0 && t < s.1) { (0.1 * (t * 1200.0).sin()) as f32 } else { 0.0 } }).collect();
    drop(pn_audio::offline::write_wav(&wav, 48_000, 1, 16, &x).unwrap());
    let o = call("media_import", json!({"paths": [pic, wav]}));
    let id = |n: &str| o["imported"].as_array().unwrap().iter().find(|m| m["name"].as_str().unwrap().starts_with(n)).unwrap()["id"].clone();
    call("place", json!({"source": id("face"), "mode": "overwrite", "at": 0, "duration": "17s"}));
    call("place", json!({"source": id("voice"), "mode": "overwrite", "at": 0, "audio_track": "A1"}));
    let q = app.project().active().unwrap().clone();
    call("edit", json!({"op": "link", "clips": [format!("clip:{}", q.video[0].clips[0].id), format!("clip:{}", q.audio[0].clips[0].id)]}));
    let items: Vec<Value> = said.iter().map(|s| json!({"text": s.2, "start": s.0, "end": s.1})).collect();
    call("transcript", json!({"op": "import", "id": id("voice"), "language": "en", "items": items}));
    let was = app.project().active().unwrap().duration();
    let mut h = Headless::new(1728.0, 1117.0, 1.0);
    h.platform().inset = 84.0;
    let mut sh = Shell::new(app.clone());
    sh.s.page = Page::Edit;
    let step = |sh: &mut Shell, h: &mut Headless| h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    (0..6).for_each(|_| step(&mut sh, &mut h));
    assert_eq!(h.ui.cmds.reason("talk.finish"), None);
    h.ui.run("talk.finish");
    let end = Instant::now() + Duration::from_secs(60);
    while app.project().active().unwrap().subs.iter().all(|t| t.clips.is_empty()) {
        step(&mut sh, &mut h);
        assert!(Instant::now() < end, "nothing was finished: {:?}", h.ui.said());
        std::thread::sleep(Duration::from_millis(10))
    }
    (0..8).for_each(|_| step(&mut sh, &mut h));
    assert!(app.project().active().unwrap().duration() < was);
    h.ui.run("edit.undo");
    (0..8).for_each(|_| step(&mut sh, &mut h));
    assert_eq!(app.project().active().unwrap().duration(), was, "one step");
    drop((sh, h));
    let _ = std::fs::remove_dir_all(&dir);
}
/// Music from the menu: it lies under the film; chosen again it is another piece.
#[test]
fn music_is_made_from_the_menu() {
    pn_views::strings::register();
    pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
    let _home = pn_base::Home::new();
    let app = App::new(Engine::new());
    app.engine.sound.set_silent();
    let call = |tool: &str, a: Value| app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    call("project", json!({"op": "new", "name": "T", "rate": "25", "size": [640, 360], "discard": true}));
    call("timeline", json!({"op": "create", "name": "Hills", "rate": "25", "size": [640, 360]}));
    call("place", json!({"source": {"kind": "generator", "generator": "gradient", "duration": "12"}, "mode": "append"}));
    let mut h = Headless::new(1728.0, 1117.0, 1.0);
    let mut sh = Shell::new(app.clone());
    sh.s.page = Page::Edit;
    let music = || app.project().active().map(|q| q.audio.iter().filter(|t| t.name == "Music").flat_map(|t| t.clips.iter().map(|c| (c.media, c.end().secs()))).collect::<Vec<_>>()).unwrap_or_default();
    let mut before = vec![];
    for _ in 0..2 {
        (0..6).for_each(|_| h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui)));
        assert_eq!(h.ui.cmds.reason("music.travel"), None);
        h.ui.run("music.travel");
        let end = Instant::now() + Duration::from_secs(60);
        while music().len() != 1 || music() == before {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            assert!(Instant::now() < end, "no music was made: {:?}", music());
            std::thread::sleep(Duration::from_millis(10))
        }
        // (the task that made it ends)
        while sh.s.tasks.list().iter().any(|t| t.state() == pn_views::tasks::TaskState::Running) {
            std::thread::sleep(Duration::from_millis(10))
        }
        before = music();
        assert_eq!(before[0].1, 12.0);
    }
    (0..6).for_each(|_| h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui)));
    assert!(h.dump().contains("已配上旅行配乐，再选一次换一首"), "{}", h.dump());
}
/// Freeze and introduce: the name is chosen then, to be changed.
#[test]
fn somebody_is_introduced_and_their_name_is_chosen() {
    pn_views::strings::register();
    pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
    let _home = pn_base::Home::new();
    let app = App::new(Engine::new());
    app.engine.sound.set_silent();
    let call = |tool: &str, a: Value| app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    call("project", json!({"op": "new", "name": "T", "rate": "25", "size": [640, 360], "discard": true}));
    call("timeline", json!({"op": "create", "name": "Two", "rate": "25", "size": [640, 360]}));
    let m = call("media_import", json!({"paths": [std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../vision/tests/people/cupola_two.jpg")]}))["imported"][0]["id"].clone();
    let c: pn_base::Id = call("place", json!({"source": {"media": m, "in": "0s", "out": "6s"}, "mode": "append"}))["video"][0].as_str().unwrap()[5..].parse().unwrap();
    let mut h = Headless::new(1728.0, 1117.0, 1.0);
    h.platform().inset = 84.0;
    let mut sh = Shell::new(app.clone());
    sh.s.page = Page::Edit;
    let mut step = |sh: &mut Shell, h: &mut Headless| h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    (0..6).for_each(|_| step(&mut sh, &mut h));
    sh.s.place_playhead(pn_base::Time::from_secs(2.0), false);
    sh.s.click(Obj::Clip(c), None);
    sh.s.place_playhead(pn_base::Time::from_secs(2.0), false);
    (0..4).for_each(|_| step(&mut sh, &mut h));
    assert_eq!(h.ui.cmds.reason("clip.introduce"), None);
    h.ui.run("clip.introduce");
    let end = Instant::now() + Duration::from_secs(60);
    let name = |sh: &Shell| {
        let p = app.project();
        let t = p.active()?.video.iter().flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Title)?.clone();
        sh.s.sel.iter().eq([&Obj::Clip(t.id)]).then(|| t.gen_params.text("text").to_string())
    };
    while name(&sh).is_none() {
        step(&mut sh, &mut h);
        assert!(Instant::now() < end, "nobody was introduced");
        std::thread::sleep(Duration::from_millis(10))
    }
    assert_eq!(name(&sh).unwrap(), "名字\n一句话介绍");
    let p = app.project();
    assert_eq!(p.active().unwrap().video[0].clips.iter().map(|c| (c.start.secs(), c.dur.secs())).collect::<Vec<_>>(), [(0.0, 2.0), (2.0, 2.52), (4.52, 1.48)]);
    call("history", json!({"op": "undo"}));
    assert_eq!(app.project().active().unwrap().video[0].clips.len(), 1);
}
