//! `core-scale`, "lazy timeline loading", in the window: what a person starts that looks through all timelines (a search in the palette, the list of
//! timelines, albums of the Photo page, the guide) reads none that it does not need: those that are not read are seen at a glance, or of their text.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::session::Page;
use pn_views::Shell;
use serde_json::json;
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
/// The open timeline (two clips), thirty reels of two clips, reel 7 with a title, two albums of photos: the reels and the albums in bins of their own (a
/// card of a timeline in the pool shows its picture, and reads it).
fn film(dir: &std::path::Path) -> (std::path::PathBuf, Vec<Id>) {
    let mut p = Project { name: "Window".into(), ..Default::default() };
    let media: Vec<Id> = (0..40)
        .map(|i| {
            let still = i >= 36;
            let info = MediaInfo { container: if still { "jpg" } else { "mov" }.into(), duration: if still { Time::ZERO } else { Time::SECOND * 60 }, fingerprint: i as u64 + 1, video: vec![VideoStream { width: 1920, height: 1080, rate: R, frames: if still { 1 } else { 1500 }, ..Default::default() }], ..Default::default() };
            p.add_media(MediaItem { name: format!("C{i:04}"), path: format!("/no/such/disk/C{i:04}"), info, offline: true, ..Default::default() })
        })
        .collect();
    let (reels, photos) = (p.new_id(), p.new_id());
    p.bins.push(Bin { id: reels, name: "Reels".into(), ..Default::default() });
    p.bins.push(Bin { id: photos, name: "Photos".into(), ..Default::default() });
    let mut all = vec![];
    for t in 0..33usize {
        let album = t >= 31;
        let mut clips: Vec<Clip> = (0..2).map(|i| Clip { id: p.new_id(), media: media[if album { 36 + i } else { (t + i) % 36 }], name: format!("c{t}.{i}"), start: R.from_frame(50 * i as i64), dur: R.from_frame(50), ..Default::default() }).collect();
        if t == 7 {
            clips.push(Clip { id: p.new_id(), kind: ClipKind::Title, name: "title".into(), start: R.from_frame(100), dur: R.from_frame(20), ..Default::default() });
        }
        let track = Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() });
        let name = match t {
            0 => "Open".to_string(),
            _ if album => format!("Album {t}"),
            _ => format!("Reel {t}"),
        };
        let bin = match t {
            0 => 0,
            _ if album => photos,
            _ => reels,
        };
        all.push(p.add_sequence(Sequence { name, rate: R, width: 1920, height: 1080, album, bin, video: vec![track], ..Default::default() }));
    }
    p.active_sequence = all[0];
    let f = dir.join("window.pounce");
    Document::new(p).save(Some(&f)).unwrap();
    (f, all)
}

#[test]
fn what_a_person_starts_reads_only_what_it_needs() {
    let _home = pn_base::Home::new();
    pn_ui::i18n::set_thread_lang(Some(Lang::En));
    struct Gone(std::path::PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = std::env::temp_dir().join(format!("pounce-read-later-more-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let _gone = Gone(dir.clone());
    let (f, all) = film(&dir);
    let mut sh = Shell::new(App::new(Engine::new()));
    let mut hl = Headless::new(1728.0, 1117.0, 1.0);
    hl.platform().inset = 84.0;
    let frames = |sh: &mut Shell, hl: &mut Headless, n: usize| (0..n).for_each(|_| hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui)));
    let run = |sh: &mut Shell, hl: &mut Headless, script: &str| hl.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
    frames(&mut sh, &mut hl, 4);
    sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "project", json!({"op": "open", "path": f, "discard": true})).unwrap();
    sh.s.page = Page::Edit;
    frames(&mut sh, &mut hl, 10);
    let n = sh_unread(&sh);
    assert_eq!(n, 32, "read later");
    // a search in the palette, of commands and timelines by their names
    run(&mut sh, &mut hl, "command app.palette");
    frames(&mut sh, &mut hl, 3);
    run(&mut sh, &mut hl, "type Reel 1");
    frames(&mut sh, &mut hl, 3);
    assert_eq!(sh_unread(&sh), n, "a search in the palette");
    sh.s.win.palette = None;
    frames(&mut sh, &mut hl, 2);
    // the list of timelines, and what is typed into it
    run(&mut sh, &mut hl, "command timeline.open");
    frames(&mut sh, &mut hl, 3);
    run(&mut sh, &mut hl, "type Reel 2");
    frames(&mut sh, &mut hl, 3);
    assert_eq!(sh_unread(&sh), n, "the list of timelines");
    sh.s.win.pop = None;
    frames(&mut sh, &mut hl, 2);
    // the guide: what is done is found in the open timeline (clips placed, trimmed: two in a track), the title only in reel 7, which alone is read for
    // it; nothing is graded or heard anywhere, which the text of every reel says without reading it
    let done = pn_views::guide::done(&sh.s.app.project());
    let step = |id: &str| done.iter().find(|x| x.0 == id).unwrap().1;
    assert!(step("place") && step("trim") && step("title_step") && !step("grade") && !step("sound"), "{done:?}");
    // (whether a photo was developed is asked of the albums, which are read for it)
    let reels = all[1..31].iter().filter(|i| !sh.s.app.project().sequences.is_read(i)).count();
    assert_eq!(reels, 29, "the guide reads reel 7 alone of the reels");
    assert!(sh.s.app.project().sequences.is_read(&all[7]));
    // the Photo page: albums are read, the reels are not
    sh.s.page = Page::Photo;
    frames(&mut sh, &mut hl, 30);
    let reels = all[1..31].iter().filter(|i| !sh.s.app.project().sequences.is_read(i)).count();
    assert_eq!(reels, 29, "the Photo page reads albums, no reel");
}
fn sh_unread(sh: &Shell) -> usize {
    sh.s.app.project().sequences.unread()
}
