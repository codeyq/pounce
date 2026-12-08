//! What a frame of the window costs with everything selected, and with captions: it grows with the film, not with its square . Counted by the instructions of the
//! thread that builds it, not timed.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use std::sync::Arc;

/// Instructions that the calling thread has carried out (the counters of the processor, which do not move when another process takes the core).
fn instructions() -> u64 {
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Level {
        instructions: u64,
        rest: [u64; 4],
    }
    unsafe extern "C" {
        fn thread_selfcounts(kind: u32, buf: *mut std::ffi::c_void, size: usize) -> std::ffi::c_int;
    }
    let mut l = [Level::default(); 2];
    // SAFETY: two records of the layout of `thsc_time_energy_cpi` (kind 6), as the kernel fills them; it checks the size.
    let r = unsafe { thread_selfcounts(6, l.as_mut_ptr().cast(), size_of_val(&l)) };
    if r == 0 { l.iter().map(|x| x.instructions).sum() } else { 0 }
}
const R: FrameRate = FrameRate::new(25, 1);
struct Window {
    sh: Shell,
    hl: Headless,
    _home: pn_base::Home,
}
impl Window {
    /// A film of so many clips on four tracks of pictures with their sound, and so many captions that hang on no clip (a link of their own, as captions have whose clip went).
    fn new(clips: usize, captions: usize) -> Window {
        let _home = pn_base::Home::new();
        let mut p = Project { uuid: new_uuid(), next_id: 100, ..Default::default() };
        let media: Vec<Id> = (0..40)
            .map(|i| {
                let v = VideoStream { codec: "hevc".into(), width: 1920, height: 1080, rate: R, frames: 1500, par: 1.0, duration: Time::SECOND * 60, ..Default::default() };
                let a = AudioStream { codec: "pcm".into(), sample_rate: 48000, channels: 2, duration: Time::SECOND * 60, ..Default::default() };
                let info = MediaInfo { container: "mov".into(), video: vec![v], audio: vec![a], duration: Time::SECOND * 60, ..Default::default() };
                p.add_media(MediaItem { name: format!("C{i}"), path: format!("/nowhere/C{i}.mov"), info, offline: true, ..Default::default() })
            })
            .collect();
        let (mut video, mut audio) = (vec![], vec![]);
        for t in 0..4 {
            let (mut v, mut a) = (vec![], vec![]);
            for i in 0..clips / 8 {
                let link = p.new_id();
                let c = Clip { id: p.new_id(), link, media: media[(i * 7 + t) % 40], name: format!("Clip {i}"), start: R.from_frame(i as i64 * 50), dur: R.from_frame(50), ..Default::default() };
                a.push(Arc::new(Clip { id: p.new_id(), ..c.clone() }));
                v.push(Arc::new(c))
            }
            video.push(Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips: v, ..Default::default() }));
            audio.push(Arc::new(Track { id: p.new_id(), kind: TrackKind::Audio, clips: a, ..Default::default() }))
        }
        let mut subs = vec![];
        if captions > 0 {
            let said = (0..captions)
                .map(|i| {
                    let mut c = Clip { id: p.new_id(), link: p.new_id(), kind: ClipKind::Title, name: format!("said {i}"), start: R.from_frame(i as i64 * 50), dur: R.from_frame(40), ..Default::default() };
                    c.gen_params.set_text("text", &format!("said {i}"));
                    Arc::new(c)
                })
                .collect();
            subs.push(Arc::new(Track { id: p.new_id(), kind: TrackKind::Subtitle, clips: said, ..Default::default() }))
        }
        p.active_sequence = p.add_sequence(Sequence { name: "Film".into(), rate: R, width: 1920, height: 1080, video, audio, subs, ..Default::default() });
        Window::of(p, Page::Edit, _home)
    }
    /// An album of so many photos, every second one developed.
    fn photos(n: usize) -> Window {
        let _home = pn_base::Home::new();
        let mut p = Project { uuid: new_uuid(), next_id: 100, ..Default::default() };
        let clips = (0..n)
            .map(|i| {
                let info = MediaInfo { container: "image".into(), video: vec![VideoStream { codec: "image".into(), width: 600, height: 400, frames: 1, par: 1.0, ..Default::default() }], ..Default::default() };
                let m = p.add_media(MediaItem { name: format!("P{i}"), path: format!("/nowhere/{i}.jpg"), info, offline: true, ..Default::default() });
                let node = Node { id: p.new_id(), inputs: vec![0], ..Default::default() };
                let grade = (i % 2 == 0).then(|| Arc::new(Grade { output: node.id, nodes: vec![node], ..Default::default() }));
                Arc::new(Clip { id: p.new_id(), media: m, name: format!("P{i}"), start: Time::SECOND * i as i64, dur: Time::SECOND, grade, ..Default::default() })
            })
            .collect();
        let t = Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips, ..Default::default() });
        p.active_sequence = p.add_sequence(Sequence { name: "Album".into(), width: 3240, height: 2160, album: true, video: vec![t], ..Default::default() });
        Window::of(p, Page::Photo, _home)
    }
    fn of(p: Project, page: Page, _home: pn_base::Home) -> Window {
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let mut sh = Shell::new(App::new(e));
        sh.s.page = page;
        let mut w = Window { sh, hl: Headless::new(1728.0, 1117.0, 2.0), _home };
        w.hl.platform().inset = 84.0;
        w.frames(6);
        // (as many clips in sight whatever the length of the film)
        (w.sh.s.tl.scale, w.sh.s.tl.origin) = (20.0, Time::ZERO);
        w.frames(6);
        w
    }
    /// The fewest instructions of some frames.
    fn frames(&mut self, n: usize) -> u64 {
        let Window { sh, hl, .. } = self;
        (0..n)
            .map(|_| {
                let t = instructions();
                hl.step(1.0 / 60.0, &mut |ui: &mut Ui| {
                    ui.set_recording(false);
                    sh.ui(ui)
                });
                instructions() - t
            })
            .min()
            .unwrap_or(0)
    }
    fn all_selected(&mut self) -> u64 {
        let q = self.sh.s.seq().unwrap().clone();
        q.tracks().flat_map(|t| t.clips.iter()).for_each(|c| self.sh.s.sel.add(Obj::Clip(c.id)));
        self.sh.s.hold();
        self.frames(4);
        assert!(self.sh.s.target_clips().len() > 500, "they are selected");
        self.frames(12)
    }
}
#[test]
fn everything_selected_costs_what_it_is_not_its_square() {
    let of = |n: usize| {
        let mut w = Window::new(n, 0);
        let rest = w.frames(12);
        w.all_selected() - rest
    };
    let (a, b) = (of(1_000), of(4_000));
    println!("more for all selected: {a} instructions of 1,000 clips, {b} of 4,000: {:.2} times", b as f64 / a as f64);
    // (of four times as many: four times; by their square it would be sixteen)
    assert!(b < a * 5, "{a} {b}");
}
#[test]
fn all_photos_selected_cost_what_they_are_not_their_square() {
    let of = |n: usize| {
        let mut w = Window::photos(n);
        let rest = w.frames(12);
        w.all_selected() - rest
    };
    let (a, b) = (of(600), of(2_400));
    println!("more for all selected: {a} instructions of 600 photos, {b} of 2,400: {:.2} times", b as f64 / a as f64);
    assert!(b < a * 5, "{a} {b}");
}
#[test]
fn captions_are_not_looked_for_one_by_one() {
    let (a, b) = (Window::new(2_000, 0).frames(12), Window::new(2_000, 1_000).frames(12));
    println!("a frame: {a} instructions without captions, {b} with 1,000: {:.2} times", b as f64 / a as f64);
    assert!(b < a * 2, "{a} {b}");
}
