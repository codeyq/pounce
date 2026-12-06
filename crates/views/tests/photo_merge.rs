//! Merging on the Photo page: a set of exposures says what it is meant for, several chosen photos have the button.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use std::sync::Arc;

type Id = pn_base::Id;
struct Rig {
    sh: Shell,
    h: Headless,
    c: Vec<Id>,
}
impl Rig {
    /// Sets of camera RAW by how long each photo was exposed; the files are not there.
    fn new(sets: &[&[&str]]) -> Rig {
        pn_ui::i18n::set_lang(pn_ui::prelude::Lang::En);
        let mut p = Project { name: "T".into(), ..Default::default() };
        let (mut c, mut clips) = (vec![], vec![]);
        for set in sets {
            let group = p.new_id();
            p.groups.push(GradeGroup { id: group, name: format!("G{group}"), ..Default::default() });
            for shutter in *set {
                let meta = [("shutter", *shutter), ("aperture", "f/8"), ("iso", "200"), ("camera.model", "NIKON Z f")].map(|(k, v)| (k.to_string(), v.to_string()));
                let info = MediaInfo { container: "image".into(), meta: meta.into_iter().collect(), video: vec![VideoStream { codec: "image".into(), raw: true, width: 600, height: 400, frames: 1, par: 1.0, ..Default::default() }], ..Default::default() };
                let i = c.len();
                let m = p.add_media(MediaItem { name: format!("DSC_{i:04}.nef"), path: format!("/nowhere/{i}.nef"), info, offline: true, ..Default::default() });
                c.push(p.new_id());
                clips.push(Arc::new(Clip { id: c[i], media: m, name: format!("DSC_{i:04}"), group, start: Time::SECOND * i as i64, dur: Time::SECOND, ..Default::default() }))
            }
        }
        let t = Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips, ..Default::default() });
        p.active_sequence = p.add_sequence(Sequence { name: "A".into(), width: 600, height: 400, album: true, video: vec![t], ..Default::default() });
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Photo;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, c };
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn select(&mut self, v: &[Id]) {
        self.sh.s.sel.set(v.iter().map(|c| Obj::Clip(*c)));
        self.sh.s.sub.clear();
        self.sh.s.hold();
        self.settle();
    }
}
#[test]
fn exposures_say_what_they_are_meant_for() {
    // a bracket, a burst, exposures of which two are alike
    let mut r = Rig::new(&[&["1/250", "1/1000", "1/60"], &["1/250", "1/250", "1/200"], &["1/250", "1/60", "1/250"]]);
    r.select(&[r.c[0]]);
    let said: Vec<String> = r.h.dump().lines().filter(|l| l.contains("exposures of one picture")).map(str::to_string).collect();
    assert_eq!(said.len(), 1, "{said:?}\n{}", r.h.dump());
    assert!(said[0].contains("3 exposures of one picture"), "{}", said[0]);
}
#[test]
fn several_photos_have_the_button() {
    let mut r = Rig::new(&[&["1/250", "1/1000", "1/60"], &["1/250", "1/250"]]);
    let button = |r: &Rig| r.h.dump().lines().any(|l| l.contains("Merge photos"));
    r.select(&[r.c[0]]);
    assert!(!button(&r), "one photo");
    r.select(&[r.c[0], r.c[3]]);
    assert!(button(&r), "{}", r.h.dump());
    // commands of other pages know that there is no album
    r.sh.s.page = Page::Color;
}
/// Whatever of photos can be pressed is taken by somebody. (`no_command_does_nothing` of shell.rs looks at film.)
#[test]
fn every_command_of_photos_does_something() {
    let all: Vec<&str> = pn_views::registry::CMDS.iter().map(|d| d.id).filter(|i| i.starts_with("photo.")).collect();
    let mut ran = vec![];
    for id in &all {
        let mut r = Rig::new(&[&["1/250", "1/1000", "1/60"], &["1/250", "1/250"]]);
        r.select(&r.c[..3].to_vec());
        if r.h.ui.cmds.reason(id).is_some() {
            continue;
        }
        r.h.ui.run(id);
        let Rig { sh, h, .. } = &mut r;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        assert!(!r.h.ui.hint().contains(pn_ui::prelude::tr("reason.not_built").text), "{id}: {}", r.h.ui.hint());
        ran.push(*id)
    }
    assert!(["photo.denoise", "photo.enlarge", "photo.merge", "photo.mergeHdr", "photo.auto"].iter().all(|i| ran.contains(i)), "{ran:?} of {all:?}");
}
