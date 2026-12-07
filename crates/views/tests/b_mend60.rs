//! b-mend60 in the window: what goes out of the programme while the viewer shows the source side (play-ndi); the text encoding of a table of titles, said by hand where what is
//! found is wrong or nothing is found (title-data).
use looked::*;
use pn_base::*;
use pn_engine::playback::ViewSettings;
use pn_model::*;
use pn_ui::core::Node;
use pn_views::Obj;
use std::sync::Arc;

mod looked;

fn p(t: &T) -> ProjectRef {
    t.sh.s.app.engine.doc.snapshot()
}
#[track_caller]
fn seen(t: &T, end: &str) -> Node {
    t.hl.tree().nodes.iter().find(|n| n.path.ends_with(end)).cloned().unwrap_or_else(|| panic!("no {end}\n{}", t.hl.dump()))
}
fn there(t: &T, end: &str) -> bool {
    t.hl.tree().nodes.iter().any(|n| n.path.ends_with(end))
}
/// A row of the menu that a control opens.
#[track_caller]
fn choose(t: &mut T, end: &str, row: &str) {
    let n = seen(t, end);
    t.reveal(&n.path);
    t.go(&format!("click {}", n.path));
    t.frames(4);
    let all = t.rows();
    let r = all.iter().find(|n| n.label == row).unwrap_or_else(|| panic!("no {row} in {:?}", all.iter().map(|n| n.label.clone()).collect::<Vec<_>>()));
    t.go(&format!("click {}", r.path));
    t.frames(8);
}
/// The timeline is known to be in no window while the viewer shows the source side alone; a window that shows it again has it as large as it shows it, whatever was drawn
/// for others meanwhile.
#[test]
fn the_window_says_whether_it_shows_the_timeline() {
    let mut other = 0;
    let mut t = T::with(1117.0, |p, _| {
        let c = solid(p, [0.5, 0.5, 0.5], 0, 4);
        let k = Track { id: p.new_id(), clips: vec![c], ..Default::default() };
        other = p.add_sequence(Sequence { name: "Other".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(k)], ..Default::default() });
    });
    let pb = t.sh.s.app.engine.playback.clone();
    t.frames(40);
    let size = |pb: &pn_engine::playback::Playback| (pb.view().w, pb.view().h);
    let was = size(&pb);
    assert!(pb.in_window() && was.0 > 400, "{was:?}");
    assert!(t.sh.s.show_timeline(other));
    t.select(Obj::Timeline(other));
    t.frames(6);
    assert_eq!(t.sh.s.viewer_axis(), pn_views::session::Axis::Source, "the viewer shows the source side");
    assert!(!pb.in_window(), "nobody is told that the timeline is out of sight");
    // beside each other both are shown
    t.sh.s.toggles.beside = true;
    t.frames(6);
    assert!(pb.in_window());
    t.sh.s.toggles.beside = false;
    t.frames(6);
    assert!(!pb.in_window());
    // (as a stream has it drawn)
    pb.set_view(ViewSettings { w: 640, h: 360, ..pb.view() });
    pb.left_window();
    t.sh.s.sel.clear();
    t.frames(40);
    assert!(pb.in_window());
    assert_eq!(size(&pb), was, "as large as the window shows it");
}
/// A table whose letters nothing tells, and one that is taken for another: the person says what they are, the titles keep it.
#[test]
fn the_text_encoding_of_a_table_is_said_by_hand() {
    let mut t = T::with(1700.0, |_, _| {});
    let dir = support_dir().join("tables60");
    std::fs::create_dir_all(&dir).unwrap();
    let load = |t: &mut T, path: &str| {
        let T { sh, hl, .. } = t;
        let mut once = true;
        hl.step(1.0 / 60.0, &mut |ui| {
            if std::mem::take(&mut once) {
                pn_views::writing::load(&mut sh.s, ui, path)
            }
            sh.ui(ui)
        });
        t.frames(8)
    };
    let titles = |t: &T| p(t).active().unwrap().video.iter().flat_map(|k| k.clips.clone()).filter(|c| c.kind == ClipKind::Title).collect::<Vec<_>>();
    // two kanji that are rare: no text of any language by how frequent they are (Shift JIS: 蛛諱)
    let f = dir.join("rare.csv");
    std::fs::write(&f, b"\xe5\x81\xe6\x81\n\xe5\x81\xe6\x81\n").unwrap();
    load(&mut t, &f.to_string_lossy());
    assert!(there(&t, "popup/unknown") && !there(&t, "popup/columns"), "{}", t.hl.dump());
    choose(&mut t, "popup/encoding", "Shift JIS");
    assert!(!there(&t, "popup/unknown") && seen(&t, "popup/columns").label.contains("蛛諱"), "{}", t.hl.dump());
    t.go(&format!("click {}", seen(&t, "popup/make").path));
    t.frames(8);
    let made = titles(&t);
    assert_eq!(made.iter().map(|c| (c.gen_params.text("text"), c.data.as_ref().unwrap().encoding.as_str())).collect::<Vec<_>>(), [("蛛諱", "shift_jis")]);
    // in the Inspector: what it is said to be, and another one for all titles of that table
    t.select(Obj::Clip(made[0].id));
    assert_eq!(seen(&t, "data/encoding").value, "Shift JIS", "{}", t.hl.dump());
    std::fs::write(&f, "蛛諱\n導演\n".as_bytes()).unwrap();
    choose(&mut t, "data/encoding", "UTF-8");
    let c = titles(&t)[0].clone();
    assert_eq!((c.gen_params.text("text"), c.data.as_ref().unwrap().encoding.as_str()), ("導演", "utf8"));
    choose(&mut t, "data/encoding", "Automatic");
    assert_eq!(titles(&t)[0].data.as_ref().unwrap().encoding, "");
    // one that is guessed says what was found
    let f = dir.join("guessed.csv");
    std::fs::write(&f, b"Text\n\xc4\xe3\xba\xc3\n").unwrap();
    load(&mut t, &f.to_string_lossy());
    assert!(seen(&t, "popup/encoding").value.starts_with("Automatic (GB18030, "), "{:?}", seen(&t, "popup/encoding"));
}
