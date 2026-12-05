//! fast-switcher-project: the folder of a live switcher (as ATEM ISO models lay it out: the program, "Video ISO Files", "Audio Source Files") with a
//! list of the program's cuts (CMX 3600, as Ross and RØDECaster switchers write them) becomes a multicam timeline of its inputs in their order,
//! the files linked, and a timeline whose multicam clip switches where the program did. The recordings are made here by ffmpeg (software ProRes),
//! each input a colour of its own, so that the pictures say which input is seen. The inputs are 1, 2 and 10: their order is that of their numbers,
//! not of their names.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::serialize::project_bytes;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// ffmpeg, stopped (TERM) and red after a minute; None when there is no ffmpeg.
fn ffmpeg(args: &[&str]) -> Option<()> {
    let mut c = match Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).stdin(Stdio::null()).spawn() {
        Ok(c) => c,
        Err(_) => {
            pn_base::skips::missing("ffmpeg");
            return None;
        }
    };
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(s) = c.try_wait().unwrap() {
            assert!(s.success(), "ffmpeg {args:?}: {s}");
            return Some(());
        }
        if Instant::now() > until {
            let _ = Command::new("kill").args(["-TERM", &c.id().to_string()]).status();
            let _ = c.wait();
            panic!("ffmpeg {args:?} took more than a minute");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
/// An input: a colour for 4 s with a tone, timecode 10:00:00:00; a white box in a corner of its own (`at`, quarters of the picture), as a camera
/// has its own view.
fn movie(path: &Path, colour: &str, at: (u32, u32)) -> Option<()> {
    let p = path.to_string_lossy();
    ffmpeg(&[
        "-f", "lavfi", "-i", &format!("color=c={colour}:s=64x36:r=25:d=4,drawbox=x={}:y={}:w=16:h=9:color=white:t=fill", at.0 * 16, at.1 * 9), "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=4",
        "-c:v", "prores_ks", "-profile:v", "0", "-c:a", "pcm_s16le", "-timecode", "10:00:00:00", "-threads", "4", &p,
    ])
}
/// What a camera recorded itself: the view of its input, darker (`colour` at three quarters), larger, as H.264 in a MOV, from `tc` for `secs`.
fn original(path: &Path, colour: &str, at: (u32, u32), (w, h): (u32, u32), tc: &str, secs: f64) -> Option<()> {
    let p = path.to_string_lossy();
    ffmpeg(&[
        "-f", "lavfi", "-i", &format!("color=c={colour}:s={w}x{h}:r=25:d={secs},drawbox=x={}:y={}:w={}:h={}:color=white:t=fill", at.0 * w / 4, at.1 * h / 4, w / 4, h / 4),
        "-c:v", "libx264", "-pix_fmt", "yuv420p", "-preset", "ultrafast", "-timecode", tc, "-an", "-threads", "4", &p,
    ])
}
struct Folder {
    dir: PathBuf,
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// Where the box of an input is: CAM 1 top left, CAM 2 top right, CAM 10 bottom left.
fn corner(n: u32) -> (u32, u32) {
    match n {
        1 => (0, 0),
        2 => (3, 0),
        _ => (0, 3),
    }
}
const COLOURS: [(&str, [f32; 3]); 4] = [("red", [1.0, 0.0, 0.0]), ("lime", [0.0, 1.0, 0.0]), ("blue", [0.0, 0.0, 1.0]), ("white", [1.0, 1.0, 1.0])];
/// The folder that the switcher wrote: three cameras, a microphone, the program, and the list when `list`.
fn show(name: &str, list: bool) -> Option<Folder> {
    let dir = std::env::temp_dir().join(format!("pn-switcher-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let f = Folder { dir: dir.clone() };
    std::fs::create_dir_all(dir.join("Video ISO Files")).unwrap();
    std::fs::create_dir_all(dir.join("Audio Source Files")).unwrap();
    // (written in another order than the inputs, as a folder may list them)
    for (n, c) in [(10, "blue"), (1, "red"), (2, "lime")] {
        movie(&dir.join("Video ISO Files").join(format!("Show CAM {n} 01.mov")), c, corner(n))?;
    }
    movie(&dir.join("Show.mov"), "white", (1, 1))?;
    let wav = dir.join("Audio Source Files").join("Show MIC 1 01.wav");
    ffmpeg(&["-f", "lavfi", "-i", "sine=frequency=660:sample_rate=48000:duration=4", "-c:a", "pcm_s24le", "-write_bext", "1", "-metadata", "time_reference=1728000000", &wav.to_string_lossy()])?;
    if list {
        // the cuts of the program, by reel and clip name
        let edl = "TITLE: SHOW PROGRAM\nFCM: NON-DROP FRAME\n\n\
001  CAM1     V     C        10:00:00:00 10:00:01:00 10:00:00:00 10:00:01:00\n* FROM CLIP NAME: Show CAM 1 01.mov\n\n\
002  CAM10    V     C        10:00:01:00 10:00:02:05 10:00:01:00 10:00:02:05\n* FROM CLIP NAME: Show CAM 10 01.mov\n\n\
003  CAM2     V     C        10:00:02:05 10:00:03:00 10:00:02:05 10:00:03:00\n* FROM CLIP NAME: Show CAM 2 01.mov\n\n\
004  CAM1     V     C        10:00:03:00 10:00:04:00 10:00:03:00 10:00:04:00\n* FROM CLIP NAME: Show CAM 1 01.mov\n";
        std::fs::write(dir.join("Show.edl"), edl).unwrap();
    }
    Some(f)
}
fn call(app: &App, tool: &str, v: Value) -> Value {
    pn_gpu::autorelease(|| app.call(&Ctx::none(), tool, v.clone())).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
}
#[test]
fn a_switcher_recording_is_a_multicam_edit() {
    let _home = Home::new();
    let Some(f) = show("cuts", true) else { return };
    let app = App::new(Engine::new());
    let before = project_bytes(&app.project(), None).unwrap();
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.dir}));
    // the inputs in their order, the sound, the program
    let names: Vec<&str> = o["angles"].as_array().unwrap().iter().map(|a| a["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["CAM 1", "CAM 2", "CAM 10", "MIC 1", "Program"], "{o}");
    assert_eq!(o["sync"], "timecode", "{o}");
    // the files themselves are the media
    let p = app.project();
    let mc = p.seq(pn_commands::id_of(&o["multicam"]).unwrap()).unwrap();
    assert!(mc.multicam);
    for (k, n) in [(0, 1), (1, 2), (2, 10)] {
        let c = &mc.video[k].clips[0];
        let m = p.media_item(c.media).unwrap();
        assert_eq!(m.path, f.dir.join("Video ISO Files").join(format!("Show CAM {n} 01.mov")).to_string_lossy(), "angle {k}");
        assert!(!m.offline);
    }
    assert!(mc.video[3].clips.is_empty() && !mc.audio[3].clips.is_empty(), "the microphone is sound");
    assert_eq!(mc.sound_angle, 3, "the sound sources are heard");
    // the cut list, where the program cut
    let cuts: Vec<(f64, u64)> = o["cuts"].as_array().unwrap().iter().map(|c| ((c["at_s"].as_f64().unwrap() * 25.0).round(), c["angle"].as_u64().unwrap())).collect();
    assert_eq!(cuts, [(0.0, 0), (25.0, 2), (55.0, 1), (75.0, 0)], "{o}");
    let tl = p.seq(pn_commands::id_of(&o["timeline"]).unwrap()).unwrap();
    let shown: Vec<(i64, u32)> = tl.video[0].clips.iter().map(|c| (tl.rate.to_frame_round(c.start), c.angle)).collect();
    assert_eq!(shown, [(0, 0), (25, 2), (55, 1), (75, 0)]);
    // and the pictures say which input is seen
    for (frame, k) in [(12, 0), (40, 2), (60, 1), (90, 0)] {
        let s = app.project().seq(tl.id).cloned().unwrap();
        let px = pn_gpu::autorelease(|| app.engine.render_frame(&s, s.rate.from_frame(frame), &pn_render::RenderOpts { raw: true, ..pn_render::RenderOpts::new(64, 36) }).unwrap().px);
        let mid = px[18 * 64 + 32];
        // the channel of the input's colour stands out
        let ch = [0, 1, 2][k];
        assert!((0..3).filter(|i| *i != ch).all(|i| mid[ch] - mid[i] > 0.4), "frame {frame}: {mid:?} is not {}", COLOURS[ch].0);
    }
    // one step of undo takes all of it back
    app.engine.doc.undo();
    assert!(project_bytes(&app.project(), None).unwrap() == before, "undo is not one step");
}
#[test]
fn without_a_list_the_inputs_are_there_and_it_is_said() {
    let _home = Home::new();
    let Some(f) = show("plain", false) else { return };
    let app = App::new(Engine::new());
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.dir}));
    assert!(o["warnings"].to_string().contains("no list of the program's cuts"), "{o}");
    assert_eq!(o["cuts"], json!([]));
    assert_eq!(o["angles"].as_array().unwrap().len(), 5);
    let e = format!("{:#}", app.call(&Ctx::none(), "interchange", json!({"op": "import", "kind": "switcher", "path": f.dir.join("Audio Source Files")})).err().expect("it should be refused"));
    assert!(e.contains("no recordings of the inputs"), "{e}");
}
/// A list that counts on a clock of its own (the time of day of another machine): its first event is the beginning, what lies behind the end of the recordings is told.
#[test]
fn a_list_on_a_clock_of_its_own() {
    let _home = Home::new();
    let Some(f) = show("clock", false) else { return };
    let ev = |n: u32, cam: u32, a: &str, b: &str| format!("{n:03}  CAM{cam}     V     C        {a} {b} {a} {b}\n* FROM CLIP NAME: Show CAM {cam} 01.mov\n\n");
    let edl = format!("TITLE: SHOW\nFCM: NON-DROP FRAME\n\n{}{}{}", ev(1, 1, "14:23:10:00", "14:23:12:00"), ev(2, 2, "14:23:12:00", "14:23:20:00"), ev(3, 10, "14:23:20:00", "14:23:21:00"));
    std::fs::write(f.dir.join("Show.edl"), edl).unwrap();
    let app = App::new(Engine::new());
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.dir}));
    let cuts: Vec<(f64, u64)> = o["cuts"].as_array().unwrap().iter().map(|c| ((c["at_s"].as_f64().unwrap() * 25.0).round(), c["angle"].as_u64().unwrap())).collect();
    assert_eq!((cuts, &o["clock"]), (vec![(0.0, 0), (50.0, 1)], &json!("from the beginning")), "{o}");
    assert!(o["warnings"].to_string().contains("1 cut(s) of the list lie behind the end"), "{o}");
}
/// A list by the clock of the recordings whose first event comes a second after they began: its cuts lie by that clock.
#[test]
fn a_list_that_begins_later() {
    let _home = Home::new();
    let Some(f) = show("later", false) else { return };
    let ev = |n: u32, cam: u32, a: &str, b: &str| format!("{n:03}  CAM{cam}     V     C        {a} {b} {a} {b}\n* FROM CLIP NAME: Show CAM {cam} 01.mov\n\n");
    std::fs::write(f.dir.join("Show.edl"), format!("TITLE: SHOW\nFCM: NON-DROP FRAME\n\n{}{}", ev(1, 2, "10:00:01:00", "10:00:02:00"), ev(2, 10, "10:00:02:00", "10:00:03:00"))).unwrap();
    let app = App::new(Engine::new());
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.dir}));
    let cuts: Vec<(f64, u64)> = o["cuts"].as_array().unwrap().iter().map(|c| ((c["at_s"].as_f64().unwrap() * 25.0).round(), c["angle"].as_u64().unwrap())).collect();
    assert_eq!((cuts, &o["clock"]), (vec![(25.0, 1), (50.0, 2)], &json!("timecode")), "{o}");
}
/// The cards of the cameras (in a folder of their own, as they are copied): an original of each input, of another codec and size, darker than the
/// switcher's picture: CAM 1 began 1 s before the switcher and ran on; CAM 2 began 0.6 s after it; CAM 10 began 1 s before it and stopped 1.4 s
/// into it. Beside them a recording of the afternoon (another timecode), one that began when the switcher had 0.4 s left (less than a second
/// together), and one of a camera that was no input (another view).
fn cards(dir: &Path) -> Option<PathBuf> {
    let cards = dir.with_file_name(format!("{}-cards", dir.file_name().unwrap().to_string_lossy()));
    let _ = std::fs::remove_dir_all(&cards);
    for d in ["ZF/DCIM/100NZ_F", "A7RV/PRIVATE/M4ROOT/CLIP", "POCKET/DCIM/DJI_001"] {
        std::fs::create_dir_all(cards.join(d)).unwrap();
    }
    original(&cards.join("ZF/DCIM/100NZ_F/DSC_0101.MOV"), "0xC00000", corner(1), (128, 72), "09:59:59:00", 6.0)?;
    original(&cards.join("A7RV/PRIVATE/M4ROOT/CLIP/C0002.MOV"), "0x00C000", corner(2), (96, 54), "10:00:00:15", 5.0)?;
    original(&cards.join("POCKET/DCIM/DJI_001/DJI_0007.MOV"), "0x0000C0", corner(10), (160, 90), "09:59:59:00", 2.4)?;
    original(&cards.join("ZF/DCIM/100NZ_F/DSC_0102.MOV"), "0xC00000", corner(1), (128, 72), "15:00:00:00", 3.0)?;
    original(&cards.join("ZF/DCIM/100NZ_F/DSC_0103.MOV"), "0xC00000", corner(1), (128, 72), "10:00:03:15", 2.0)?;
    original(&cards.join("POCKET/DCIM/DJI_001/DJI_0008.MOV"), "yellow", (3, 3), (160, 90), "10:00:00:00", 4.0)?;
    Some(cards)
}
/// fast-switcher-project, "with camera originals linked": the cameras' own recordings are found by timecode and picture, each is a take of its
/// angle where it covers it (the clip of the angle cut where it begins or ends inside), and the program shows them, or the switcher's again.
#[test]
fn camera_originals_are_linked_to_their_angles() {
    let _home = Home::new();
    let Some(f) = show("originals", true) else { return };
    let Some(cards) = cards(&f.dir) else { return };
    let _gone = Folder { dir: cards.clone() };
    let app = App::new(Engine::new());
    let before = project_bytes(&app.project(), None).unwrap();
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.dir, "originals": [cards]}));
    let l = &o["originals"];
    let rows = l["originals"].as_array().unwrap_or_else(|| panic!("{o}"));
    let got: Vec<(u64, String)> = rows.iter().map(|r| (r["angle"].as_u64().unwrap(), file_name_of(&r["file"]))).collect();
    assert_eq!(got, [(0, "DSC_0101.MOV".to_string()), (1, "C0002.MOV".into()), (2, "DJI_0007.MOV".into())], "{l}");
    for r in rows {
        assert!(r["likeness"].as_f64().unwrap() > 0.8, "{r}");
    }
    // where they begin against the switcher's recordings
    let offsets: Vec<f64> = rows.iter().map(|r| (r["offset_s"].as_f64().unwrap() * 25.0).round()).collect();
    assert_eq!(offsets, [-25.0, 15.0, -25.0], "{l}");
    // the other three are not linked, and why is said
    let not: Vec<(String, String)> = l["not_linked"].as_array().unwrap().iter().map(|x| (file_name_of(&x["file"]), x["why"].as_str().unwrap().to_string())).collect();
    assert_eq!(not.len(), 3, "{not:?}");
    assert!(not.iter().any(|(n, w)| n == "DSC_0102.MOV" && w.contains("no recording")), "{not:?}");
    assert!(not.iter().any(|(n, w)| n == "DSC_0103.MOV" && w.contains("no recording")), "{not:?}");
    assert!(not.iter().any(|(n, w)| n == "DJI_0008.MOV" && w.contains("like none")), "{not:?}");
    // the angles: a take where the original covers, the clip cut where it begins (CAM 2) or ends (CAM 10) inside
    let p = app.project();
    let mc = p.seq(pn_commands::id_of(&o["multicam"]).unwrap()).unwrap().clone();
    let parts = |k: usize| mc.video[k].clips.iter().map(|c| (mc.rate.to_frame_round(c.start), mc.rate.to_frame_round(c.end()), c.takes.len())).collect::<Vec<_>>();
    assert_eq!(parts(0), [(0, 100, 2)]);
    assert_eq!(parts(1), [(0, 15, 0), (15, 100, 2)]);
    assert_eq!(parts(2), [(0, 35, 2), (35, 100, 0)]);
    for k in 0..3 {
        for c in mc.video[k].clips.iter().filter(|c| !c.takes.is_empty()) {
            let t = &c.takes[1];
            assert_eq!((t.note.as_str(), c.take), ("camera original", 0), "angle {k}");
            // the original's own time at the head of the piece: CAM 1 and CAM 10 began 1 s before the switcher, CAM 2 0.6 s after
            let want = mc.rate.to_frame_round(c.start) + [25, -15, 25][k];
            assert_eq!(mc.rate.to_frame_round(t.src_in), want, "angle {k}");
        }
    }
    // the program shows the originals (darker), and where CAM 10's has ended the switcher's recording; then the switcher's again
    let tl = pn_commands::id_of(&o["timeline"]).unwrap();
    let level = |app: &App, frame: i64, ch: usize| {
        let s = app.project().seq(tl).cloned().unwrap();
        let px = pn_gpu::autorelease(|| app.engine.render_frame(&s, s.rate.from_frame(frame), &pn_render::RenderOpts { raw: true, ..pn_render::RenderOpts::new(64, 36) }).unwrap().px);
        px[18 * 64 + 32][ch]
    };
    let shown = |app: &App| [(12, 0), (30, 2), (45, 2), (60, 1), (90, 0)].map(|(f, ch)| (level(app, f, ch) * 4.0).round() / 4.0);
    assert_eq!(shown(&app), [1.0; 5], "the switcher's recordings at first");
    let on = call(&app, "multicam", json!({"op": "use_originals", "timeline": o["multicam"]}));
    assert_eq!((on["clips"].as_u64(), on["switched"].as_u64()), (Some(3), Some(3)), "{on}");
    assert_eq!(shown(&app), [0.75, 0.75, 1.0, 0.75, 0.75], "the originals, and CAM 10's switcher recording after its original ended");
    // one step back, and the switcher's recordings by asking
    app.engine.doc.undo();
    assert_eq!(shown(&app), [1.0; 5]);
    app.engine.doc.redo();
    call(&app, "multicam", json!({"op": "use_originals", "timeline": o["multicam"], "on": false}));
    assert_eq!(shown(&app), [1.0; 5]);
    // import and linking are one step of undo
    app.engine.doc.undo();
    app.engine.doc.undo();
    app.engine.doc.undo();
    assert!(project_bytes(&app.project(), None).unwrap() == before, "undo is not one step");
}
fn file_name_of(v: &Value) -> String {
    Path::new(v.as_str().unwrap_or("")).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}
/// A multicam timeline whose angles have no timecode cannot have originals found by it; a folder without movies, or of no camera of it, is said.
#[test]
fn originals_that_cannot_be_found_are_said() {
    let _home = Home::new();
    let Some(f) = show("unfound", false) else { return };
    let Some(cards) = cards(&f.dir) else { return };
    let _gone = Folder { dir: cards.clone() };
    let app = App::new(Engine::new());
    let o = call(&app, "interchange", json!({"op": "import", "kind": "switcher", "path": f.dir}));
    let no = |a: Value| format!("{:#}", app.call(&Ctx::none(), "multicam", a).err().expect("it should be refused"));
    let e = no(json!({"op": "use_originals", "timeline": o["multicam"]}));
    assert!(e.contains("no camera originals are linked"), "{e}");
    let e = no(json!({"op": "originals", "timeline": o["multicam"], "paths": [f.dir.join("Audio Source Files")]}));
    assert!(e.contains("no movies"), "{e}");
    let e = no(json!({"op": "originals", "timeline": o["multicam"], "paths": [cards.join("ZF/DCIM/100NZ_F/DSC_0102.MOV")]}));
    assert!(e.contains("none of 1 movies") && e.contains("no recording"), "{e}");
    let e = no(json!({"op": "originals", "timeline": o["multicam"]}));
    assert!(e.contains("paths is required"), "{e}");
}
