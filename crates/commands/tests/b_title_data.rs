//! Titles from tables and from what is known of the footage (title-data), through commands.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

struct Rig {
    app: Arc<App>,
    dir: PathBuf,
}
impl Rig {
    /// 60 s at 25; three shots on V1 with scene and take.
    fn new(name: &str) -> Rig {
        let dir = std::env::temp_dir().join(format!("pn-title-data-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        let mut clips = vec![];
        for (i, (scene, take)) in [("12", "3"), ("12", "4"), ("7A", "1")].iter().enumerate() {
            let id = 60 + i as Id;
            let fields = [("scene".to_string(), scene.to_string()), ("take".to_string(), take.to_string())].into();
            let info = MediaInfo { duration: Time::SECOND * 20, video: vec![VideoStream { width: 640, height: 360, rate: FrameRate::new(25, 1), ..Default::default() }], ..Default::default() };
            p.media.insert(id, Arc::new(MediaItem { id, name: format!("A00{i}.mov"), path: format!("/nowhere/A00{i}.mov"), fields, info, offline: true, ..Default::default() }));
            clips.push(Arc::new(Clip { id: 50 + i as Id, name: format!("shot {i}"), media: id, start: Time::SECOND * 10 * i as i64, dur: Time::SECOND * 10, ..Default::default() }))
        }
        p.active_sequence = p.add_sequence(Sequence { id: 40, name: "T".into(), width: 640, height: 360, rate: FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 5, clips, ..Default::default() })], ..Default::default() });
        Rig { app: App::new(Engine::with(Document::new(p))), dir }
    }
    fn file(&self, name: &str, text: &str) -> String {
        let f = self.dir.join(name);
        std::fs::write(&f, text).unwrap();
        f.to_string_lossy().into_owned()
    }
    fn call(&self, tool: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx::none(), tool, a).map(|o| o.json)
    }
    #[track_caller]
    fn ok(&self, a: Value) -> Value {
        self.call("title", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"))
    }
    #[track_caller]
    fn no(&self, a: Value) -> String {
        match self.call("title", a.clone()) {
            Ok(o) => panic!("{a} should fail: {o}"),
            Err(e) => format!("{e:#}"),
        }
    }
    fn p(&self) -> ProjectRef {
        self.app.engine.doc.snapshot()
    }
    fn titles(&self) -> Vec<ClipRef> {
        let s = self.p().active().unwrap().clone();
        let mut v: Vec<ClipRef> = s.video.iter().flat_map(|t| &t.clips).filter(|c| c.kind != ClipKind::Media).cloned().collect();
        v.sort_by_key(|c| (c.start, c.id));
        v
    }
    fn texts(&self) -> Vec<String> {
        self.titles().iter().map(|c| c.gen_params.text("text").to_string()).collect()
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// N rows are N clips with their words, where they belong, one undo step; quotes, line breaks and other alphabets are as they stand.
#[test]
fn rows_become_titles() {
    let r = Rig::new("rows");
    let f = r.file("people.csv", "\u{feff}Name,Role,Line,Size\n\"Lee, Ann\",Director,\"He said \"\"go\"\"\",64\n李 雷,导演,\"第一行\n第二行\",\n,,,\nÅsa,Editor,x,80\n");
    let before = r.p();
    let o = r.ok(json!({"op": "from_csv", "path": f, "mapping": {"text": "{Name}\n{Role|upper}", "size": "Size", "name": "Name"}, "preset": "lower_third", "at": 2, "dur": 4, "gap": 0.4}));
    assert_eq!((&o["count"], &o["columns"]), (&json!(3), &json!(["Name", "Role", "Line", "Size"])), "{o}");
    assert_eq!(o["clips"].as_array().unwrap().iter().map(|c| c["row"].as_u64().unwrap()).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(r.texts(), ["Lee, Ann\nDIRECTOR", "李 雷\n导演", "Åsa\nEDITOR"]);
    let t = r.titles();
    assert_eq!(t.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Lee, Ann", "李 雷", "Åsa"]);
    assert_eq!(t.iter().map(|c| (c.start.secs(), c.dur.secs())).collect::<Vec<_>>(), [(2.0, 4.0), (6.4, 4.0), (10.8, 4.0)]);
    let size = |c: &ClipRef| c.gen_params.float(schemas::title(), "size", Time::ZERO);
    let usual = pn_render::titles::preset_for("lower_third", 640, 360).unwrap().float(schemas::title(), "size", Time::ZERO);
    assert_eq!(t.iter().map(size).collect::<Vec<_>>(), [64.0, usual, 80.0], "an empty cell leaves what the preset has");
    let tracks: Vec<usize> = r.p().active().unwrap().video.iter().enumerate().filter(|x| x.1.clips.iter().any(|c| c.kind == ClipKind::Title)).map(|x| x.0).collect();
    assert_eq!(tracks, [1], "on one track");
    r.call("history", json!({"op": "undo"})).unwrap();
    assert!(*r.p() == *before, "one step");
    // a cell of two lines
    r.ok(json!({"op": "from_csv", "path": f, "mapping": {"text": "{Line}"}, "at": 2, "dur": 4}));
    assert_eq!(r.texts(), ["He said \"go\"", "第一行\n第二行", "x"]);
    r.call("history", json!({"op": "undo"})).unwrap();
    // times of the table
    let g = r.file("at.tsv", "text\twhen\tlong\nOne\t00:00:05:00\t2\nTwo\t00:00:30:00\t1.4s\n");
    let o = r.ok(json!({"op": "from_csv", "path": g, "mapping": {"text": "TEXT", "at": "when", "dur": "long"}}));
    assert_eq!(o["count"], 2);
    let t = r.titles();
    assert_eq!(t.iter().map(|c| (c.start.secs(), c.dur.secs())).collect::<Vec<_>>(), [(5.0, 2.0), (30.0, 1.4)]);
    r.call("history", json!({"op": "undo"})).unwrap();
    // values for all of them, on a track that is named
    while r.p().active().unwrap().video.len() < 3 {
        r.call("track", json!({"op": "add", "kind": "video"})).unwrap();
    }
    r.ok(json!({"op": "from_csv", "path": f, "mapping": {"text": "Name"}, "values": {"size": 41}, "track": "V3", "at": 2, "dur": 1}));
    assert!(r.titles().iter().all(|c| size(c) == 41.0) && r.p().active().unwrap().video[2].clips.len() == 3);
    r.call("history", json!({"op": "undo"})).unwrap();
    // rows that are chosen; many of them
    let many: String = "n,t\n".to_string() + &(1..=300).map(|i| format!("{i},Name {i}\n")).collect::<String>();
    let m = r.file("many.csv", &many);
    let o = r.ok(json!({"op": "from_csv", "path": m, "mapping": {"text": "t"}, "rows": [300, 7], "dur": 1}));
    assert_eq!((r.texts(), &o["count"]), (vec!["Name 300".to_string(), "Name 7".into()], &json!(2)));
    r.call("history", json!({"op": "undo"})).unwrap();
    let o = r.ok(json!({"op": "from_csv", "path": m, "mapping": {"text": "{n}: {t} of {count}"}, "dur": "5f", "at": 0}));
    let t = r.texts();
    assert_eq!((t.len(), t[0].as_str(), t[299].as_str(), &o["count"]), (300, "1: Name 1 of 300", "300: Name 300 of 300", &json!(300)));
    assert_eq!(validate::validate(&r.p()), Vec::<String>::new());
}
/// What is wrong is said with its row and its field, before anything is made.
#[test]
fn wrong_tables_are_refused() {
    let r = Rig::new("wrong");
    let f = r.file("t.csv", "Name,Size,Key\nA,12,x\nB,huge,x\n");
    let before = r.p();
    let m = |v: Value| {
        let mut a = json!({"op": "from_csv", "path": f, "mapping": {"text": "Name"}});
        v.as_object().unwrap().iter().for_each(|(k, x)| a[k] = x.clone());
        a
    };
    for (v, says) in [
        (json!({"mapping": {"text": "{Nme}"}}), "columns: Name, Size, Key"),
        (json!({"mapping": {"text": "Name", "sizzle": "Size"}}), "row 1: 'sizzle' is no field"),
        (json!({"mapping": {"text": "Name", "size": "Size"}}), "row 2: size"),
        (json!({"mapping": {}}), "mapping is empty"),
        (json!({"mapping": {"at": "Size"}}), "no field of a title"),
        (json!({"key": "Nope"}), "there is no column 'Nope'"),
        (json!({"key": "Key"}), "several rows have 'x'"),
        (json!({"rows": [3]}), "rows: 1 to 2"),
        (json!({"preset": "no such"}), "no such"),
        (json!({"template": "no such"}), "no such"),
        (json!({"path": "/nowhere/x.csv"}), "cannot read"),
        (json!({"path": r.file("e.csv", "")}), "empty"),
        (json!({"path": r.file("h.csv", "a,b\n")}), "no rows"),
        (json!({"path": r.file("d.csv", "a,A\n1,2\n")}), "two columns"),
    ] {
        let e = r.no(m(v.clone()));
        assert!(e.contains(says), "{v}: {e}");
        assert!(*r.p() == *before, "{v}")
    }
}
/// A package for others does not say where on this Mac the table lies: its name alone. Where it lies now is said when it is read again.
#[test]
fn a_package_does_not_say_where_the_table_lies() {
    let r = Rig::new("package");
    let f = r.file("people.csv", "Name\nOne\nTwo\n");
    r.ok(json!({"op": "from_csv", "path": f, "mapping": {"text": "Name"}, "dur": 2, "at": 0}));
    let q = pn_engine::carry::package::prepare(&r.p(), &pn_engine::carry::package::Options::new(pn_engine::carry::package::With::None), &|_, _| None).unwrap().project;
    let text = pn_engine::carry::package::project_text(&q, false).unwrap();
    assert!(text.contains("people.csv") && !text.contains(&*r.dir.to_string_lossy()), "{text}");
    r.app.engine.doc.edit("as in the package", "", |p| Ok(*p = q.clone())).unwrap();
    let e = format!("{:#}", r.call("title", json!({"op": "data_update"})).unwrap_err());
    assert!(e.contains("people.csv"), "{e}");
    r.file("people.csv", "Name\nEins\nTwo\n");
    let u = r.ok(json!({"op": "data_update", "path": f}));
    assert_eq!(u["updated"].as_array().unwrap().len(), 2, "both know where it lies now: {u}");
    let words: Vec<String> = r.p().active().unwrap().video.iter().flat_map(|t| &t.clips).filter(|c| c.data.is_some()).map(|c| c.gen_params.text("text").to_string()).collect();
    assert_eq!(words, ["Eins", "Two"]);
}
/// The table is read again: titles say what stands in it now, found by their keys; what is gone is said and stays; a title that was let go is left alone.
#[test]
fn a_table_is_read_again() {
    let r = Rig::new("again");
    let f = r.file("t.csv", "id,Name,Colour\nk1,One,#ff0000\nk2,Two,#00ff00\nk3,Three,#0000ff\n");
    let o = r.ok(json!({"op": "from_csv", "path": f, "mapping": {"text": "Name", "color": "Colour"}, "key": "id", "dur": 2, "at": 0}));
    let ids: Vec<String> = o["clips"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().into()).collect();
    let d = r.ok(json!({"op": "data"}));
    assert_eq!((d["titles"].as_array().unwrap().len(), &d["titles"][1]["row"], &d["titles"][1]["key"], &d["titles"][1]["fields"]["text"]), (3, &json!("k2"), &json!("id"), &json!("{Name}")), "{d}");
    // moved by hand, and its look changed: that stays
    r.call("edit", json!({"op": "move", "clips": [ids[1]], "dt": "20s"})).unwrap();
    r.ok(json!({"op": "set", "clips": [ids[1]], "values": {"size": 33}}));
    let u = r.ok(json!({"op": "data_update"}));
    assert_eq!((&u["updated"], &u["same"]), (&json!([]), &json!(3)), "{u}");
    // rows in another order, one other, one gone
    r.file("t.csv", "id,Name,Colour\nk9,Nine,#123456\nk2,Zwei,#ffff00\nk1,One,#ff0000\n");
    let before = r.p();
    let u = r.ok(json!({"op": "data_update"}));
    assert_eq!((&u["updated"], &u["same"], u["left"].as_array().unwrap().len()), (&json!([ids[1]]), &json!(1), 1), "{u}");
    assert!(u["left"][0]["why"].as_str().unwrap().contains("no row has 'k3'"), "{u}");
    let q = r.p().active().unwrap().clone();
    let id = |s: &str| s[5..].parse::<Id>().unwrap();
    let two = q.clip(id(&ids[1])).unwrap();
    let s = schemas::title();
    assert_eq!((two.gen_params.text("text"), two.start.secs(), two.gen_params.float(s, "size", Time::ZERO), two.name.as_str()), ("Zwei", 22.0, 33.0, "Zwei"));
    assert_eq!(two.gen_params.value(s, "color", Time::ZERO)[..3], [1.0, 1.0, 0.0]);
    assert_eq!(q.clip(id(&ids[2])).unwrap().gen_params.text("text"), "Three");
    r.call("history", json!({"op": "undo"})).unwrap();
    assert!(*r.p() == *before);
    // a name that a person gave stays when the text is another
    r.app.engine.doc.edit("name", "", |p| Ok(p.clip_mut(40, id(&ids[0]))?.name = "Mine".into())).unwrap();
    // where the table lies now
    let g = r.file("moved.csv", "id,Name,Colour\nk1,Uno,#ff0000\nk2,Due,#00ff00\nk3,Tre,#0000ff\n");
    std::fs::remove_file(&f).unwrap();
    let e = r.no(json!({"op": "data_update"}));
    assert!(e.contains("cannot read"), "{e}");
    r.ok(json!({"op": "data_update", "path": g}));
    assert_eq!(r.texts(), ["Uno", "Tre", "Due"]);
    assert_eq!(r.titles().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Mine", "Tre", "Due"]);
    assert!(r.titles().iter().all(|c| c.data.as_ref().unwrap().path == g));
    r.ok(json!({"op": "data_release", "clips": [ids[0]]}));
    r.file("moved.csv", "id,Name,Colour\nk1,A,#ff0000\nk2,B,#00ff00\nk3,C,#0000ff\n");
    r.ok(json!({"op": "data_update"}));
    assert_eq!(r.texts(), ["Uno", "C", "B"]);
    let e = r.no(json!({"op": "data_update", "clips": [ids[0]]}));
    assert!(e.contains("none of these titles"), "{e}");
    // cut, copied, saved and opened: it knows its row
    let p: Project = serde_json::from_str(&serde_json::to_string(&*r.p()).unwrap()).unwrap();
    assert_eq!(p.active().unwrap().clip(id(&ids[2])).unwrap().data, r.p().active().unwrap().clip(id(&ids[2])).unwrap().data);
}
/// Without a key a row is its number.
#[test]
fn rows_by_their_numbers() {
    let r = Rig::new("numbers");
    let f = r.file("t.csv", "Name\nA\nB\n");
    r.ok(json!({"op": "from_csv", "path": f, "mapping": {"text": "Name"}, "dur": 1}));
    r.file("t.csv", "Name\nX\n");
    let u = r.ok(json!({"op": "data_update"}));
    assert_eq!(r.texts(), ["X", "B"]);
    assert!(u["left"][0]["why"].as_str().unwrap().contains("has 1 rows, not 2"), "{u}");
}
/// A title over each shot, with what is known of the footage, and again when that is another; over what it lies decides.
#[test]
fn titles_over_clips_say_what_is_known() {
    let r = Rig::new("clips");
    let o = r.ok(json!({"op": "from_clips", "clips": ["clip:50", "clip:51", "clip:52"], "mapping": {"text": "{scene}-{take} {clip|upper} {index:2}/{count}"}, "dur": 3}));
    assert_eq!((r.texts(), &o["clips"][2]["over"]), (vec!["12-3 SHOT 0 01/3".to_string(), "12-4 SHOT 1 02/3".into(), "7A-1 SHOT 2 03/3".into()], &json!("clip:52")));
    assert_eq!(r.titles().iter().map(|c| (c.start.secs(), c.dur.secs())).collect::<Vec<_>>(), [(0.0, 3.0), (10.0, 3.0), (20.0, 3.0)]);
    r.call("variables", json!({"op": "fields", "ids": ["media:61"], "values": {"take": "9"}})).unwrap();
    let u = r.ok(json!({"op": "data_update"}));
    assert_eq!((r.texts()[1].as_str(), u["updated"].as_array().unwrap().len(), &u["same"]), ("12-9 SHOT 1 02/3", 1, &json!(2)));
    // moved over another shot
    let first = format!("clip:{}", r.titles()[0].id);
    r.call("edit", json!({"op": "move", "clips": [first], "dt": "25s"})).unwrap();
    r.ok(json!({"op": "data_update", "clips": [first]}));
    assert_eq!(r.texts()[2], "7A-1 SHOT 2 01/3", "still the first of three");
    // as long as their shots, on a track that is named, with a look and values
    while r.p().active().unwrap().video.len() < 3 {
        r.call("track", json!({"op": "add", "kind": "video"})).unwrap();
    }
    let o = r.ok(json!({"op": "from_clips", "clips": ["clip:51"], "mapping": {"text": "{take}", "name": "T {scene}"}, "preset": "lower_third", "values": {"size": 41}, "track": "V3"}));
    let q = r.p().active().unwrap().clone();
    let c = q.video[2].clips[0].clone();
    assert_eq!((c.name.as_str(), c.start.secs(), c.dur.secs(), c.gen_params.text("text"), c.gen_params.float(schemas::title(), "size", Time::ZERO)), ("T 12", 10.0, 10.0, "9", 41.0), "{o}");
    let usual = pn_render::titles::preset_for("lower_third", 640, 360).unwrap();
    assert_eq!(c.gen_params.value(schemas::title(), "position", Time::ZERO), usual.value(schemas::title(), "position", Time::ZERO));
    let e = r.no(json!({"op": "from_clips", "clips": ["clip:50"], "mapping": {"text": "{nope}"}}));
    assert!(e.contains("there is no word '{nope}'"), "{e}");
    let e = r.no(json!({"op": "from_clips", "clips": ["clip:50"], "mapping": {"text": "x", "at": "1"}}));
    assert!(e.contains("lie over their clips"), "{e}");
}
/// A template of the library, its published parameters by their names.
#[test]
fn rows_fill_templates() {
    let r = Rig::new("templates");
    let home = std::env::var("POUNCE_HOME").unwrap_or_default();
    assert!(!home.is_empty(), "never the real library");
    // a bar with a counter, published
    let o = r.call("generator", json!({"op": "add", "type": "callout.counter", "at": 40, "dur": 2})).unwrap();
    let clip = o["clip"].as_str().unwrap().to_string();
    let name = format!("data-template-{}", std::process::id());
    let t = r.ok(json!({"op": "template_save", "clip": clip, "name": name}));
    r.call("edit", json!({"op": "delete", "clips": [clip]})).unwrap();
    let g = r.p().comps.values().next().unwrap().clone();
    let pid = g.published.iter().find(|x| x.id == "to").map(|x| x.id.clone()).unwrap_or_else(|| panic!("{:?}", g.published.iter().map(|x| x.id.clone()).collect::<Vec<_>>()));
    let f = r.file("t.csv", "goal,when\n10,1\n250,5\n");
    let o = r.ok(json!({"op": "from_csv", "path": f, "template": name, "mapping": {pid.as_str(): "goal", "at": "when"}, "dur": 2}));
    std::fs::remove_file(t["path"].as_str().unwrap()).unwrap();
    assert_eq!(o["count"], 2, "{o}");
    let p = r.p();
    let v: Vec<f32> = r.titles().iter().filter(|c| c.kind == ClipKind::Comp).map(|c| c.gen_params.float(p.comp(c.comp).unwrap().published_schema(), &pid, Time::ZERO)).collect();
    assert_eq!(v, [10.0, 250.0]);
    r.file("t.csv", "goal,when\n10,1\n99,5\n");
    r.ok(json!({"op": "data_update"}));
    let p = r.p();
    let v: Vec<f32> = r.titles().iter().filter(|c| c.kind == ClipKind::Comp).map(|c| c.gen_params.float(p.comp(c.comp).unwrap().published_schema(), &pid, Time::ZERO)).collect();
    assert_eq!(v, [10.0, 99.0]);
}
/// A field is found by its name, however somebody spells colour.
#[test]
fn colour_is_color() {
    let r = Rig::new("tints");
    let f = r.file("tints.csv", "Name,Tint\nA,#ff0000\n");
    for k in ["Background Color", "Background Colour"] {
        r.ok(json!({"op": "from_csv", "path": f, "mapping": {"text": "Name", k: "Tint"}, "dur": 1}));
    }
    let s = schemas::title();
    let red = |c: &ClipRef| c.gen_params.get(s, s.find("box_color").unwrap(), Time::ZERO)[0] > 0.9;
    assert_eq!(r.titles().iter().filter(|c| red(c)).count(), 2);
}
/// What encoding a table is in can be said, where it is found wrong or not at all; its titles keep it and are filled again by it, and `auto` lets it be found again.
#[test]
fn the_encoding_of_a_table_is_said_and_kept() {
    let r = Rig::new("encoding");
    let f = r.dir.join("t.csv");
    let write = |b: &[u8]| std::fs::write(&f, b).unwrap();
    // two rare kanji in Shift JIS (蛛諱): a text of no language, by how frequent they are
    write(b"Text\n\xe5\x81\xe6\x81\n");
    let make = |e: Option<&str>| {
        let mut a = json!({"op": "from_csv", "path": f, "mapping": {"text": "Text"}});
        if let Some(e) = e {
            a["encoding"] = json!(e)
        }
        a
    };
    for e in [None, Some("auto")] {
        assert!(r.no(make(e)).contains("state its encoding"), "{e:?}")
    }
    assert!(r.no(make(Some("latin9"))).contains("auto, utf8"), "{}", r.no(make(Some("latin9"))));
    // (another one that its bytes are nothing in)
    assert!(r.no(make(Some("euc_kr"))).contains("not valid EUC-KR"));
    assert!(r.titles().is_empty());
    let o = r.ok(json!({"op": "data", "path": f, "encoding": "shift_jis"}));
    assert_eq!((&o["rows"], &o["first"][0][0], &o["encoding"]), (&json!(1), &json!("蛛諱"), &Value::Null), "{o}");
    r.ok(make(Some("shift_jis")));
    assert_eq!(r.texts(), ["蛛諱"]);
    assert_eq!(serde_json::to_value(&*r.titles()[0]).unwrap()["data"]["encoding"], "shift_jis", "the project keeps it");
    assert_eq!(r.ok(json!({"op": "data"}))["titles"][0]["encoding"], "shift_jis");
    // filled again by it, without a word
    write(b"Text\n\xe5\x8d\xe6\x8d\n");
    r.ok(json!({"op": "data_update"}));
    assert_eq!((r.texts(), &*r.titles()[0].data.as_ref().unwrap().encoding), (vec!["蜊謐".to_string()], "shift_jis"));
    // somebody saved it in another one
    write("Text\n導演\n".as_bytes());
    assert!(r.no(json!({"op": "data_update"})).contains("not valid Shift JIS") || r.texts() != ["導演"]);
    r.ok(json!({"op": "data_update", "encoding": "utf8"}));
    assert_eq!((r.texts(), &*r.titles()[0].data.as_ref().unwrap().encoding), (vec!["導演".to_string()], "utf8"));
    r.ok(json!({"op": "data_update", "encoding": "auto"}));
    assert_eq!((r.texts(), &*r.titles()[0].data.as_ref().unwrap().encoding), (vec!["導演".to_string()], ""));
    assert!(serde_json::to_value(&*r.titles()[0]).unwrap()["data"]["encoding"].is_null());
    // a guess says what it can be besides
    write(b"Text\n\xc4\xe3\xba\xc3\n");
    let o = r.ok(json!({"op": "data", "path": f}));
    assert!(o["encoding"].as_str().unwrap().starts_with("GB18030, ") && o["encodings"].as_array().unwrap().contains(&json!("euc_kr")), "{o}");
}
