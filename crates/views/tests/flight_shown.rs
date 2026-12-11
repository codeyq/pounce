//! Flight data from the window: of recordings of a drone, in the words of the window.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Obj, Page, Shell};
use std::sync::Arc;

#[test]
fn the_flight_of_a_drone_is_shown_over_its_picture() {
    pn_views::strings::register();
    pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
    let _home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-flown-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cues: String = (0..100).map(|i| format!("{}\n00:00:{:02},{:03} --> 00:00:{:02},{:03}\n[latitude: {:.6}] [longitude: 10.000000] [rel_alt: {:.3} abs_alt: 9.0]\n\n", i + 1, i / 10, i % 10 * 100, i / 10, i % 10 * 100 + 99, 40.0 + i as f64 * 1e-5, i)).collect();
    std::fs::write(dir.join("DJI_0001.SRT"), cues).unwrap();
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    let rate = FrameRate::new(25, 1);
    let mut clips = vec![];
    for (i, make) in ["DJI", "Sony"].iter().enumerate() {
        let meta = [("camera.make".to_string(), make.to_string()), ("gps".to_string(), "+40.0+010.0/".to_string())].into();
        let info = MediaInfo { duration: Time::SECOND * 10, video: vec![VideoStream { width: 640, height: 360, rate, ..Default::default() }], meta, ..Default::default() };
        let path = dir.join(format!("{make}_0001.MP4")).to_string_lossy().into_owned();
        p.media.insert(60 + i as Id, Arc::new(MediaItem { id: 60 + i as Id, name: format!("{make}_0001.MP4"), path, info, offline: true, ..Default::default() }));
        clips.push(Arc::new(Clip { id: 50 + i as Id, media: 60 + i as Id, start: Time::SECOND * 4 * i as i64, dur: Time::SECOND * 4, ..Default::default() }))
    }
    p.active_sequence = p.add_sequence(Sequence { id: 40, name: "T".into(), width: 640, height: 360, rate, video: vec![Arc::new(Track { id: 5, clips, ..Default::default() })], ..Default::default() });
    let app = App::new(Engine::with(Document::new(p)));
    app.engine.sound.set_silent();
    let mut h = Headless::new(1728.0, 1117.0, 1.0);
    h.platform().inset = 84.0;
    let mut sh = Shell::new(app.clone());
    sh.s.page = Page::Edit;
    let steps = |sh: &mut Shell, h: &mut Headless| (0..6).for_each(|_| h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui)));
    steps(&mut sh, &mut h);
    sh.s.click(Obj::Clip(51), None);
    steps(&mut sh, &mut h);
    assert_eq!(h.ui.cmds.reason("clip.flight"), Some("先选中无人机拍的片段"));
    sh.s.click(Obj::Clip(50), None);
    steps(&mut sh, &mut h);
    assert_eq!(h.ui.cmds.reason("clip.flight"), None);
    h.ui.run("clip.flight");
    (0..5).for_each(|_| steps(&mut sh, &mut h));
    let p = app.project();
    let q = p.active().unwrap();
    let made: Vec<_> = q.video.iter().flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Comp).collect();
    assert_eq!(made.iter().map(|c| (c.name.as_str(), c.start, c.dur)).collect::<Vec<_>>(), [("Flight data", Time::ZERO, Time::SECOND * 4)]);
    let words: Vec<String> = p.comp(made[0].comp).unwrap().nodes.iter().filter(|n| n.kind == "text").map(|n| n.params.text("text").to_string()).filter(|t| !t.is_empty()).collect();
    assert_eq!(words, ["高度", "速度", "距离"]);
    let _ = std::fs::remove_dir_all(dir);
}
