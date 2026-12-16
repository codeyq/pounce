//! Usual wishes, done as an assistant does them (calls of a client of the MCP server, on the footage of media/kit), and the lesson that comes of each, walked through from its first card to
//! its last: how many of its steps are taught by hand, how many show only what came of them, how many are told and no more.
//!
//! `POUNCE_WISH=name` takes one of them, `POUNCE_WISH_PICTURES=folder` saves a picture of every card, `POUNCE_WISH_LANG=de` another language.
use crate::mcp::server;
use pn_commands::{App, Ctx};
use pn_mcp::TestClient;
use pn_mcp::testing::Setup;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::replay::lesson::Act;
use pn_views::replay::{self, Phase, Replay};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Rig {
    app: Arc<App>,
    sh: Shell,
    h: Headless,
    c: TestClient,
    /// Calls that the wish got wrong.
    wrong: std::cell::RefCell<Vec<String>>,
}
fn kit() -> Option<PathBuf> {
    let d = std::env::var_os("POUNCE_KIT").map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/kit"), PathBuf::from);
    d.join("manifest.json").exists().then_some(d)
}
/// The pictures that people are looked for in (drawn by `pn-testgen`: nobody's face).
fn portrait() -> Option<PathBuf> {
    let f = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/replay2/src/portrait.mp4");
    f.exists().then_some(f)
}
impl Rig {
    /// A film of five shots with their sound, and some footage beside it.
    fn film(kit: &Path, lang: Lang) -> Rig {
        set_thread_lang(Some(lang));
        let app = App::new(pn_engine::Engine::new());
        let person = |tool: &str, a: Value| app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        person("project", json!({"op": "new", "name": if lang == Lang::Zh { "旅行短片" } else { "Travel film" }, "rate": "25", "size": [1920, 1080], "discard": true}));
        person("timeline", json!({"op": "create", "name": if lang == Lang::Zh { "成片" } else { "Final cut" }, "rate": "25", "size": [1920, 1080]}));
        let files = ["HD/CLIP0001.MP4", "NIKON Z f/DSC_2103.MOV", "DJI Mini 4 Pro/DJI_20260903070301_0004_D.MP4", "HD/CLIP0002.MP4", "SONY ILCE-7RM5/C0013.MP4", "NIKON Z f/DSC_2102.MOV", "iPhone 17 Pro/IMG_4103.MOV", "Audio/narration-zh.wav", "Audio/music-calm-72bpm.wav"];
        let mut paths: Vec<PathBuf> = files.iter().map(|f| kit.join(f)).collect();
        paths.extend(portrait());
        person("media_import", json!({"paths": paths}));
        let mut r = Rig { c: TestClient::with(&server(&app), Setup::modern().name("claude")), sh: Shell::new(app.clone()), h: Headless::new(1440.0, 900.0, 1.0), app, wrong: Default::default() };
        r.h.platform().inset = 84.0;
        for (i, f) in ["CLIP0001", "DSC_2103", "DJI_2026", "CLIP0002", "C0013"].iter().enumerate() {
            let m = r.media(f);
            r.person("place", json!({"source": {"media": m, "in": 0.6, "duration": 2.4 + (i % 3) as f32 * 0.4}, "mode": "append"}));
        }
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn person(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn media(&self, name: &str) -> String {
        self.app.project().media.iter().find(|m| m.1.name.starts_with(name)).map(|m| format!("media:{}", m.0)).unwrap_or_else(|| panic!("no {name}"))
    }
    fn clip(&self, i: usize) -> u64 {
        self.app.project().active().unwrap().video[0].clips[i].id
    }
    fn at(&self, i: usize) -> String {
        format!("clip:{}", self.clip(i))
    }
    /// A call of the assistant.
    #[track_caller]
    fn did(&self, tool: &str, a: Value) -> Value {
        self.tried(tool, a.clone()).unwrap_or_else(|e| {
            self.wrong.borrow_mut().push(format!("{tool} {a}: {}", e.chars().take(400).collect::<String>()));
            Value::Null
        })
    }
    fn tried(&self, tool: &str, a: Value) -> Result<Value, String> {
        let r = if tool == "batch" { self.c.call(tool, a) } else { self.c.call("command_run", json!({"id": tool, "args": a})) }.map_err(|e| e.message)?;
        if r.raw["isError"] == true { Err(r.raw.to_string()) } else { Ok(r.structured.unwrap_or_default()) }
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        (0..8).for_each(|_| self.step());
    }
    /// Real time goes by: pictures are decoded and drawn beside the window.
    fn pause(&mut self, secs: f32) {
        let t = Instant::now();
        while t.elapsed().as_secs_f32() < secs {
            let Rig { sh, h, .. } = self;
            h.step(0.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while !f(self) {
            let at = self.sh.replay.as_ref().map(|r| (r.m, r.phase, r.now().map(|m| m.act.clone())));
            assert!(t.elapsed() < Duration::from_secs(90), "{what} did not come ({at:?})");
            self.step();
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn re(&self) -> &Replay {
        self.sh.replay.as_ref().expect("a replay is open")
    }
}
/// What became of the steps of a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Count {
    /// Every card of it was done on the copy, and came to what the assistant left.
    taught: usize,
    /// Where it is done is shown; it can come out a little different.
    placed: usize,
    shown: usize,
    skipped: usize,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Taught,
    Placed,
    Shown,
    Skipped,
}
fn kind(r: &Replay, i: usize) -> Kind {
    let s = &r.steps[i];
    if s.states.is_err() || !matches!(s.fate, pn_commands::replay::Fate::Done | pn_commands::replay::Fate::Undone) {
        return Kind::Skipped;
    }
    if s.more > 0 {
        // (the rest of those that were taught before it)
        return (0..i).rev().find(|k| r.steps[*k].more == 0).map_or(Kind::Shown, |k| kind(r, k));
    }
    let m: Vec<_> = r.moves.iter().filter(|m| m.step == i).collect();
    if m.iter().any(|m| m.told || m.act == Act::Whole) || m.is_empty() { Kind::Shown } else if m.iter().any(|m| m.rough) { Kind::Placed } else { Kind::Taught }
}
type Wish = (&'static str, &'static str, fn(&mut Rig));
/// What people ask for, by its name, in their words, and as the assistant does it.
const WISHES: &[Wish] = &[
    ("pauses", "把旁白里的停顿剪掉", |r| {
        narrated(r);
        r.did("audio_measure", json!({"op": "silence", "target": "track:A2"}));
        r.did("audio_process", json!({"op": "remove_silence", "clips": ["track:A2"], "min_silence": 0.5, "pad": 0.1, "action": "delete"}));
    }),
    ("pauses_words", "把说话中间的停顿去掉", |r| {
        narrated(r);
        heard(r);
        r.did("transcript", json!({"op": "get"}));
        r.did("transcript", json!({"op": "pauses", "action": "delete"}));
    }),
    ("pauses_batch", "停顿太长了，剪一剪", |r| {
        narrated(r);
        let o = r.did("audio_measure", json!({"op": "silence", "target": "track:A2"}));
        let _ = o;
        // (from the last to the first, so that the times stay what they are)
        let ops: Vec<Value> = [(20.5, 21.6), (14.8, 15.9), (10.4, 11.5), (3.6, 4.7)].iter().map(|(a, b)| json!({"tool": "edit", "args": {"op": "extract", "from": a, "to": b}})).collect();
        r.did("batch", json!({"ops": ops, "label": "Cut the pauses"}));
    }),
    ("words", "把“我们开了一整夜的车”这句删掉", |r| {
        narrated(r);
        heard(r);
        r.did("transcript", json!({"op": "search", "query": "一整夜"}));
        r.did("transcript", json!({"op": "delete", "text": "我们开了一整夜的车"}));
    }),
    ("title", "开头加个标题“北行四日”", |r| {
        r.did("timeline_get", json!({}));
        let o = r.did("title", json!({"op": "add", "text": "北行四日", "at": 0.4, "dur": 3}));
        let t = o["clip"].as_str().or(o["clips"][0].as_str()).unwrap_or("clip:0").to_string();
        r.did("param_set", json!({"target": format!("title:{}", &t[5..]), "values": {"size": 130, "color": [1.0, 0.85, 0.4, 1.0]}}));
        r.did("fade", json!({"op": "set", "clips": [t], "in": "12f", "out": "12f"}));
    }),
    ("title_text", "把标题改成“南行五日”，字大一点", |r| {
        let o = r.person("title", json!({"op": "add", "text": "北行四日", "at": 0.4, "dur": 3}));
        let t = o["clip"].as_str().or(o["clips"][0].as_str()).unwrap_or("clip:0").to_string();
        r.did("title", json!({"op": "set", "clips": [t], "text": "南行五日", "values": {"size": 150}}));
    }),
    ("subtitles", "加上字幕", |r| {
        let items: Vec<Value> = [(0.2, 1.8, "日出之前"), (2.0, 4.2, "山谷里一片寂静"), (4.6, 7.0, "第一缕光落在山顶"), (7.4, 9.5, "一切都变成了金色")].iter().map(|(a, b, t)| json!({"text": t, "start": a, "end": b})).collect();
        r.did("subtitle", json!({"op": "add_many", "items": items}));
        r.did("subtitle", json!({"op": "style", "values": {"size": 64}}));
    }),
    ("subtitle_fix", "第二条字幕写错了，改一下", |r| {
        for (a, b, t) in [(0.2, 1.8, "日出之前"), (2.0, 4.2, "山谷里一片寂净")] {
            r.person("subtitle", json!({"op": "add", "text": t, "at": a, "dur": b - a}));
        }
        let c = r.app.project().active().unwrap().subs[0].clips[1].id;
        r.did("subtitle", json!({"op": "set", "clips": [format!("clip:{c}")], "text": "山谷里一片寂静"}));
    }),
    ("warm", "第二个镜头调暖一点", |r| {
        let c = r.clip(1);
        r.did("param_get", json!({"target": format!("node:{c}/1")}));
        r.did("param_set", json!({"target": format!("node:{c}/1"), "values": {"temp": 900, "saturation": 58}}));
    }),
    ("look", "所有镜头统一成电影感", |r| {
        let c: Vec<String> = (0..5).map(|i| r.at(i)).collect();
        r.did("lut", json!({"op": "list"}));
        r.did("lut", json!({"op": "apply", "clips": c, "lut": "builtin:clean_cinema", "mix": 0.8}));
    }),
    ("same_grade", "把第一个镜头的调色用到后面几个", |r| {
        let c = r.clip(0);
        r.person("param_set", json!({"target": format!("node:{c}/1"), "values": {"exposure": 0.3, "contrast": 1.15}}));
        r.did("grade", json!({"op": "apply", "from": r.at(0), "clips": [r.at(1), r.at(2)]}));
    }),
    ("grade", "第一个镜头：对比强一点，暗部偏蓝，高光压一压", |r| {
        let c = r.clip(0);
        r.did("grade_node", json!({"op": "add", "clip": r.at(0), "kind": "corrector", "label": "Contrast"}));
        let n = r.app.project().active().unwrap().clip(c).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
        r.did("grade", json!({"op": "set_curve", "clip": r.at(0), "node": n, "curve": "y", "points": [[0, 0], [0.25, 0.2], [0.75, 0.8], [1, 1]]}));
        r.did("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"lift": [-0.01, 0.0, 0.02, 0.0], "highlights": -20}}));
    }),
    ("sky", "天空再蓝一点", |r| {
        let c = r.clip(1);
        r.did("grade_node", json!({"op": "add", "clip": r.at(1), "kind": "corrector", "label": "Sky"}));
        let n = r.app.project().active().unwrap().clip(c).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
        waited(r, "mask", json!({"op": "object", "clip": r.at(1), "subject": "sky", "target": format!("node:{c}/{n}")}));
        r.did("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"gain": [0.94, 1.0, 1.12, 1.0], "saturation": 62}}));
    }),
    ("sky_new", "天空再蓝一点（没有分析过的素材）", |r| {
        let m = r.media("DSC_2102");
        // (a part that nobody has looked at yet)
        let from = 0.2 + (std::process::id() % 40) as f64 * 0.04;
        r.person("place", json!({"source": {"media": m, "in": from, "duration": 1.0}, "mode": "append"}));
        let (k, c) = (r.at(5), r.clip(5));
        r.did("grade_node", json!({"op": "add", "clip": k, "kind": "corrector", "label": "Sky"}));
        let n = r.app.project().active().unwrap().clip(c).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
        let o = waited(r, "mask", json!({"op": "object", "clip": k, "subject": "sky", "target": format!("node:{c}/{n}")}));
        println!("   {}", o.to_string().chars().take(600).collect::<String>());
        r.did("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"gain": [0.94, 1.0, 1.12, 1.0], "saturation": 62}}));
    }),
    ("colour_only", "只把红色调鲜艳", |r| {
        let c = r.clip(0);
        r.did("grade_node", json!({"op": "add", "clip": r.at(0), "kind": "corrector", "label": "Red"}));
        let n = r.app.project().active().unwrap().clip(c).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
        r.did("grade", json!({"op": "pick", "node": format!("node:{c}/{n}"), "xy": [0.4, 0.4]}));
        r.did("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"saturation": 75}}));
    }),
    ("face", "把脸打上马赛克", |r| {
        let Some(m) = portrait().map(|_| r.media("portrait")) else { return };
        r.person("place", json!({"source": {"media": m, "in": 0, "duration": 3}, "mode": "append"}));
        let k = r.at(5);
        let id = r.clip(5);
        let o = waited(r, "privacy", json!({"op": "find", "clips": [k], "kinds": ["faces"]}));
        match o["review"].as_str().filter(|_| o["found"].as_u64() != Some(0) && o["entries"].as_array().is_none_or(|v| !v.is_empty())) {
            Some(v) if waited_try(r, "privacy", json!({"op": "apply", "review": v, "style": "mosaic"})).is_ok() => {}
            // (no face was found by the system: as somebody does it who sees it)
            _ => {
                println!("   no face found: {o}");
                r.did("grade_node", json!({"op": "add", "clip": k, "kind": "corrector", "label": "Face"}));
                let n = r.app.project().active().unwrap().clip(id).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
                r.did("grade_node", json!({"op": "window_add", "clip": k, "node": n, "shape": "circle", "values": {"center": [0.5, 0.4], "size": [0.1, 0.2]}}));
                r.did("param_set", json!({"target": format!("node:{id}/{n}"), "values": {"blur": 60}}));
            }
        }
    }),
    ("vertical", "做成竖屏", |r| {
        r.did("timeline", json!({"op": "settings", "values": {"size": [1080, 1920], "scaling": "fill"}}));
        let c: Vec<String> = (0..2).map(|i| r.at(i)).collect();
        waited(r, "stabilize", json!({"op": "reframe", "clips": c, "subject": "salient"}));
    }),
    ("zoom_fill", "画面放大一点，裁成宽银幕", |r| {
        let c: Vec<String> = (0..5).map(|i| r.at(i)).collect();
        r.did("param_set", json!({"targets": c, "values": {"zoom": [1.1, 1.1]}}));
        r.did("crop", json!({"op": "aspect", "clips": c, "ratio": "2.39:1"}));
    }),
    ("music", "加上背景音乐，小声一点，结尾淡出", |r| {
        let m = r.media("music");
        let o = r.did("place", json!({"source": {"media": m, "in": 0, "duration": 14}, "mode": "overwrite", "at": 0, "audio_track": "A2"}));
        let a = o["audio"][0].as_str().unwrap_or("clip:0").to_string();
        r.did("param_set", json!({"target": a, "values": {"volume": -14}}));
        r.did("fade", json!({"op": "set", "clips": [a], "out": "2s"}));
    }),
    ("levels", "原声小一点，第一段静音", |r| {
        r.did("param_set", json!({"target": "track:A1", "values": {"volume": -9}}));
        let a = r.app.project().active().unwrap().audio[0].clips[0].id;
        r.did("edit", json!({"op": "disable", "clips": [format!("clip:{a}")], "linked": false}));
    }),
    ("dissolves", "每个镜头之间加叠化", |r| {
        r.did("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": "12f"}));
    }),
    ("dissolve", "第一和第二个镜头之间加个叠化", |r| {
        r.did("transition", json!({"op": "set", "edits": [format!("{}.head", r.at(1))], "type": "cross_dissolve", "dur": "16f"}));
    }),
    ("slow", "第三段慢放一半", |r| {
        r.did("speed", json!({"op": "set", "clips": [r.at(2)], "speed": 0.5}));
    }),
    ("rough", "用这些素材剪一条粗剪", |r| {
        r.person("timeline", json!({"op": "create", "name": "粗剪", "rate": "25", "size": [1920, 1080]}));
        let s: Vec<Value> = [("CLIP0001", 1.0, 3.0), ("DSC_2103", 0.5, 3.5), ("CLIP0002", 1.0, 2.5), ("C0013", 0.0, 4.0)].iter().map(|(n, a, b)| json!({"media": r.media(n), "in": a, "out": b})).collect();
        r.did("place", json!({"sources": s, "mode": "append"}));
        r.did("trim", json!({"op": "ripple", "clip": r.at(1), "edge": "tail", "delta": "-12f"}));
        r.did("edit", json!({"op": "swap", "clips": [r.at(2), r.at(3)]}));
    }),
    ("broll", "在第 4 秒盖一段空镜", |r| {
        r.did("media_get", json!({}));
        r.did("place", json!({"source": {"media": r.media("DSC_2102"), "in": 1, "out": 3, "audio": false}, "mode": "on_top", "at": 4}));
    }),
    ("insert", "第二个镜头前面插一段", |r| {
        let m = r.media("IMG_4103");
        r.did("place", json!({"source": {"media": m, "in": 1, "out": 3}, "mode": "insert", "at": format!("{}.start", r.at(1))}));
    }),
    ("append", "把整段素材接在最后", |r| {
        let m = r.media("DSC_2102");
        r.did("place", json!({"source": m, "mode": "append"}));
    }),
    ("cut_range", "把 2 秒到 6 秒剪掉", |r| {
        r.did("edit", json!({"op": "extract", "from": 2, "to": 6}));
    }),
    ("cut_part", "第三段中间那一秒不要", |r| {
        let c = r.app.project().active().unwrap().clip(r.clip(2)).unwrap().clone();
        let t = c.start.secs();
        r.did("edit", json!({"op": "ripple_delete", "from": t + 1.0, "to": t + 2.0}));
    }),
    ("drop", "第二段和第四段都不要", |r| {
        r.did("edit", json!({"op": "ripple_delete", "clips": [r.at(1), r.at(3)]}));
    }),
    ("order", "把最后一段挪到最前面", |r| {
        r.did("edit", json!({"op": "move", "clips": [r.at(4)], "to": 0, "mode": "insert"}));
        r.did("edit", json!({"op": "close_all_gaps"}));
    }),
    ("tighten", "节奏再紧一点", |r| {
        r.did("trim", json!({"op": "ripple", "clip": r.at(0), "edge": "tail", "delta": "-10f"}));
        r.did("trim", json!({"op": "roll", "clip": r.at(2), "edge": "head", "delta": "-6f"}));
        r.did("trim", json!({"op": "slip", "clip": r.at(3), "delta": "8f"}));
        r.did("trim", json!({"op": "slide", "clip": r.at(1), "delta": "5f"}));
        r.did("trim", json!({"op": "resize", "clip": r.at(4), "edge": "tail", "delta": "-12f"}));
    }),
    ("attributes", "第一段的效果也用到第三段", |r| {
        r.person("param_set", json!({"target": r.at(0), "values": {"zoom": [1.2, 1.2], "opacity": 80}}));
        r.did("edit", json!({"op": "copy", "clips": [r.at(0)]}));
        r.did("edit", json!({"op": "paste_attributes", "clips": [r.at(2)], "what": ["video"]}));
    }),
    ("repeat", "把第一段复制到最后", |r| {
        r.did("edit", json!({"op": "copy", "clips": [r.at(0)]}));
        r.did("edit", json!({"op": "paste", "at": "end"}));
    }),
    ("push_in", "第一个镜头慢慢推近", |r| {
        let c = r.at(0);
        r.did("pan_zoom", json!({"op": "set", "clips": [c], "preset": "zoom_in", "amount": 1.15}));
    }),
    ("keys", "第二个镜头从黑里慢慢亮起来", |r| {
        let c = r.app.project().active().unwrap().clip(r.clip(1)).unwrap().clone();
        for (t, v) in [(0.0, 0), (1.0, 100)] {
            r.did("keyframe", json!({"op": "add", "target": r.at(1), "param": "opacity", "at": c.start.secs() + t, "value": v}));
        }
    }),
    ("effect", "给第四段加点模糊和暗角", |r| {
        r.did("fx", json!({"op": "list", "text": "blur"}));
        r.did("fx", json!({"op": "add", "target": r.at(3), "type": "gaussian_blur"}));
        r.did("fx", json!({"op": "add", "target": r.at(3), "type": "vignette"}));
        let f = r.app.project().active().unwrap().clip(r.clip(3)).unwrap().fx.last().unwrap().id;
        r.did("param_set", json!({"target": format!("fx:{f}"), "values": {"amount": -40}}));
    }),
    ("split", "在第 3 秒切一刀，后半段静音", |r| {
        r.did("edit", json!({"op": "split", "at": 3}));
        let a = r.app.project().active().unwrap().audio[0].clips.iter().find(|c| c.start.secs() >= 2.9).map(|c| c.id).unwrap();
        r.did("param_set", json!({"target": format!("clip:{a}"), "values": {"volume": -60}}));
    }),
    ("fades", "开头淡入，结尾淡出", |r| {
        r.did("fade", json!({"op": "set", "clips": [r.at(0)], "in": "1s"}));
        r.did("fade", json!({"op": "set", "clips": [r.at(4)], "out": "1s"}));
    }),
];
/// What else people ask for: less often, or of another kind.
const MORE: &[Wish] = &[
    ("ramp", "第二段先慢后快", |r| {
        r.did("speed", json!({"op": "ramp", "clip": r.at(1), "preset": "slow_in"}));
    }),
    ("freeze", "第四段定格在开头", |r| {
        let c = r.app.project().active().unwrap().clip(r.clip(3)).unwrap().clone();
        r.did("speed", json!({"op": "freeze", "clips": [r.at(3)], "at": c.start.secs()}));
    }),
    ("loudness", "把旁白调到标准音量", |r| {
        narrated(r);
        waited(r, "audio_process", json!({"op": "normalize", "clips": ["track:A2"], "mode": "lufs", "level": -16}));
    }),
    ("shaky", "第二个镜头太抖，稳一下", |r| {
        waited(r, "stabilize", json!({"op": "analyze", "clips": [r.at(1)]}));
    }),
    ("wipe", "第二个转场换成划像，长一点", |r| {
        r.person("transition", json!({"op": "set", "edits": [format!("{}.head", r.at(2))], "type": "cross_dissolve", "dur": "12f"}));
        r.did("transition", json!({"op": "set", "edits": [format!("{}.head", r.at(2))], "type": "wipe", "dur": "20f"}));
    }),
    ("markers", "每个镜头开头做个记号", |r| {
        for i in 0..5 {
            let t = r.app.project().active().unwrap().clip(r.clip(i)).unwrap().start.secs();
            r.did("marker", json!({"op": "add", "at": t, "name": format!("{}", i + 1)}));
        }
    }),
    ("mixed", "剪掉第四段，开头淡入，再加个结尾标题", |r| {
        r.did("batch", json!({"ops": [
            {"tool": "edit", "args": {"op": "ripple_delete", "clips": [r.at(3)]}},
            {"tool": "fade", "args": {"op": "set", "clips": [r.at(0)], "in": "15f"}},
            {"tool": "title", "args": {"op": "add", "text": "完", "at": 8, "dur": 2}},
        ], "label": "Ending"}));
    }),
    ("two", "第一段和第二段都调暗一点", |r| {
        let (a, b) = (r.clip(0), r.clip(1));
        r.did("batch", json!({"ops": [
            {"tool": "param_set", "args": {"target": format!("node:{a}/1"), "values": {"exposure": -0.3}}},
            {"tool": "param_set", "args": {"target": format!("node:{b}/1"), "values": {"exposure": -0.3}}},
        ]}));
    }),
    ("pip", "把最后一段做成画中画", |r| {
        r.did("edit", json!({"op": "move", "clips": [r.at(4)], "to": 1, "dtrack": 1}));
        let c = r.app.project().active().unwrap().video[1].clips[0].id;
        r.did("fx", json!({"op": "pip", "clips": [format!("clip:{c}")], "values": {"anchor": "bottom_right"}}));
    }),
    ("replace_shot", "第二个镜头换成海边那段", |r| {
        r.did("replace", json!({"op": "clip", "clip": r.at(1), "source": r.media("DSC_2102")}));
    }),
    ("qualify", "只把偏红的地方压暗", |r| {
        let c = r.clip(0);
        r.did("grade_node", json!({"op": "add", "clip": r.at(0), "kind": "corrector", "label": "Red"}));
        let n = r.app.project().active().unwrap().clip(c).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
        r.did("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"qual_on": true, "qual_hue": [0.0, 0.12, 0.05]}}));
        r.did("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"exposure": -0.5}}));
    }),
    ("people", "只把人提亮，背景不动", |r| {
        let Some((k, c)) = with_person(r) else { return };
        r.did("grade_node", json!({"op": "add", "clip": k, "kind": "corrector", "label": "Person"}));
        let n = r.app.project().active().unwrap().clip(c).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
        let o = waited(r, "mask", json!({"op": "object", "clip": k, "subject": "people", "target": format!("node:{c}/{n}")}));
        println!("   {}", o.to_string().chars().take(300).collect::<String>());
        r.did("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"exposure": 0.6}}));
    }),
    ("thing", "把帽子圈出来换个颜色", |r| {
        let Some((k, c)) = with_person(r) else { return };
        r.did("grade_node", json!({"op": "add", "clip": k, "kind": "corrector", "label": "Hat"}));
        let n = r.app.project().active().unwrap().clip(c).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
        let o = waited_try(r, "mask", json!({"op": "object", "clip": k, "point": [0.46, 0.15], "target": format!("node:{c}/{n}")}));
        println!("   {}", format!("{o:?}").chars().take(300).collect::<String>());
        r.did("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"hue": 40}}));
    }),
    ("follow", "圈住脸，跟着走，边缘柔一点", |r| {
        let Some((k, c)) = with_person(r) else { return };
        r.did("grade_node", json!({"op": "add", "clip": k, "kind": "corrector", "label": "Face"}));
        let n = r.app.project().active().unwrap().clip(c).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
        r.did("grade_node", json!({"op": "window_add", "clip": k, "node": n, "shape": "circle", "values": {"center": [0.52, 0.42], "size": [0.12, 0.24], "softness": [0.4, 0.4, 0.4, 0.4]}}));
        let w = r.app.project().active().unwrap().clip(c).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().windows[0].id;
        waited(r, "motion_track", json!({"op": "run", "target": format!("window:{w}"), "direction": "forward", "at": format!("{k}.start")}));
        r.did("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"exposure": 0.4}}));
    }),
    ("gap", "第二段去掉，后面先别动；算了，接上吧", |r| {
        r.did("edit", json!({"op": "delete", "clips": [r.at(1)]}));
        r.did("edit", json!({"op": "close_all_gaps", "track": "V1"}));
    }),
    ("spoken", "按说的话生成字幕", |r| {
        narrated(r);
        heard(r);
        r.did("subtitle", json!({"op": "from_speech"}));
    }),
    ("black", "开头加两秒黑场", |r| {
        r.did("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 2}, "mode": "insert", "at": 0}));
    }),
    ("card", "第二个镜头前插一张三秒的字卡", |r| {
        r.did("place", json!({"source": {"kind": "title", "text": "第二天", "duration": 3}, "mode": "insert", "at": format!("{}.start", r.at(1))}));
    }),
    ("adjust", "加个调整图层，整体压暗一点", |r| {
        let o = r.did("place", json!({"source": {"kind": "adjustment", "duration": 10}, "mode": "on_top", "at": 0}));
        let c = o["video"][0].as_str().unwrap_or("clip:0").to_string();
        r.did("param_set", json!({"target": format!("node:{}/1", &c[5..]), "values": {"exposure": -0.2}}));
    }),
    ("flip", "第三段左右翻转", |r| {
        r.did("param_set", json!({"target": r.at(2), "values": {"flip_h": true}}));
    }),
    ("rename", "第一段改名叫“开场”", |r| {
        r.did("edit", json!({"op": "rename", "clips": [r.at(0)], "name": "开场"}));
    }),
    ("duck", "第三秒到第五秒音乐压低", |r| {
        let m = r.media("music");
        let o = r.person("place", json!({"source": {"media": m, "in": 0, "duration": 12}, "mode": "on_top", "at": 0}));
        let a = o["audio"][0].as_str().unwrap().to_string();
        r.did("param_set", json!({"target": a, "values": {"volume": {"keys": [{"t": 2.5, "v": 0}, {"t": 3.0, "v": -12}, {"t": 5.0, "v": -12}, {"t": 5.5, "v": 0}]}}}));
    }),
    ("several_parts", "把 1 到 2 秒、4 到 5 秒、8 到 9 秒都剪掉", |r| {
        for (a, b) in [(8, 9), (4, 5), (1, 2)] {
            r.did("edit", json!({"op": "ripple_delete", "from": a, "to": b}));
        }
    }),
    ("look_one", "第一个镜头套个电影风格", |r| {
        r.did("lut", json!({"op": "look", "clips": [r.at(0)], "lut": "builtin:clean_cinema"}));
    }),
    ("onto_track", "从第 6 秒起把旁白换成音乐", |r| {
        narrated(r);
        r.did("place", json!({"source": {"media": r.media("music"), "in": 0, "duration": 8}, "mode": "overwrite", "at": 6, "audio_track": "A2"}));
    }),
    ("range_marked", "把 2 秒到 6 秒剪掉（入出点已经有了）", |r| {
        r.person("timeline", json!({"op": "set_range", "in": 8, "out": 9}));
        r.did("edit", json!({"op": "extract", "from": 2, "to": 6}));
    }),
    ("new_version", "另存一条竖屏版本", |r| {
        r.did("timeline", json!({"op": "create", "name": "竖屏", "rate": "25", "size": [1080, 1920]}));
    }),
];
/// The shot with somebody in it, at the end.
fn with_person(r: &mut Rig) -> Option<(String, u64)> {
    portrait()?;
    let m = r.media("portrait");
    r.person("place", json!({"source": {"media": m, "in": 0, "duration": 2}, "mode": "append"}));
    Some((r.at(5), r.clip(5)))
}
/// Somebody speaks below the pictures.
fn narrated(r: &mut Rig) {
    let m = r.media("narration");
    r.person("timeline", json!({"op": "create", "name": "旁白", "rate": "25", "size": [1920, 1080], "audio_tracks": 2}));
    for n in ["CLIP0001", "DSC_2103", "CLIP0002", "C0013", "DSC_2102"] {
        r.person("place", json!({"source": {"media": r.media(n), "in": 0, "duration": 4.9}, "mode": "append"}));
    }
    r.person("place", json!({"source": m, "mode": "overwrite", "at": 0, "audio_track": "A2"}));
}
/// What they say is known.
fn heard(r: &mut Rig) {
    let lines = [(0.5, 3.455, "日出之前，山谷里一片寂静。"), (4.855, 10.213, "第一缕光落在山顶，短短几分钟，一切都变成了金色。"), (11.613, 14.623, "为了这一刻，我们开了一整夜的车。"), (16.023, 20.359, "在开阔的海面上，风从来不会真正停下来。"), (21.759, 25.838, "在沙漠与城市之间，我们渐渐忘记了日期。")];
    let items: Vec<Value> = lines.iter().map(|(a, b, t)| json!({"text": t, "start": a, "end": b})).collect();
    r.person("transcript", json!({"op": "import", "id": r.media("narration"), "items": items, "language": "zh"}));
}
/// A call that takes long: until it is over.
fn waited(r: &Rig, tool: &str, a: Value) -> Value {
    waited_try(r, tool, a.clone()).unwrap_or_else(|e| {
        r.wrong.borrow_mut().push(format!("{tool} {a}: {}", e.chars().take(400).collect::<String>()));
        Value::Null
    })
}
fn waited_try(r: &Rig, tool: &str, a: Value) -> Result<Value, String> {
    let o = r.tried(tool, a)?;
    let Some(j) = o["job_id"].as_str().or(o["job"].as_str()).map(str::to_string) else { return Ok(o) };
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(240) {
        let w = r.tried("job", json!({"op": "wait", "job": j, "timeout": 20}))?;
        match w["state"].as_str().or(w["status"].as_str()).unwrap_or("") {
            "done" => return Ok(if w["result"].is_object() { w["result"].clone() } else { w }),
            "failed" | "cancelled" => return Err(w.to_string()),
            _ => {}
        }
    }
    Err("it takes too long".into())
}
/// The lesson of the run that was just made is gone through, card by card.
fn walk(r: &mut Rig, name: &str, asked: &str, pictures: Option<&Path>) -> (Count, Vec<String>) {
    let call = r.app.activity.log().iter().find(|o| o.changed()).map(|o| o.id);
    if call.is_none() {
        return (Count::default(), vec![]);
    }
    if std::env::var_os("POUNCE_WISH_LOG").is_some() {
        for o in r.app.activity.log() {
            println!("   op {} {} {} changed={} at={} took={:?} {:?}", o.id, o.tool, o.op, o.changed(), o.at, o.took, o.error)
        }
        let p = r.app.project();
        for v in pn_commands::audit::read(&p) {
            println!("   log {}", v.to_string().chars().take(300).collect::<String>())
        }
        for h in r.app.engine.doc.history() {
            println!("   history {} {} {} {}", h.serial, h.actor, h.at, h.label)
        }
    }
    replay::show(&r.sh.s, "", None);
    r.until("the replay", |r| r.sh.replay.as_ref().is_some_and(|x| x.inner.is_some()) && r.h.ui.in_world());
    r.sh.replay.as_mut().unwrap().asked = asked.into();
    let (mut n, mut said) = (Count::default(), vec![]);
    for i in 0..r.re().steps.len() {
        let k = kind(r.re(), i);
        match k {
            Kind::Taught => n.taught += 1,
            Kind::Placed => n.placed += 1,
            Kind::Shown => n.shown += 1,
            Kind::Skipped => n.skipped += 1,
        }
        let s = &r.re().steps[i];
        let acts: Vec<String> = r.re().moves.iter().filter(|m| m.step == i).map(|m| format!("{:?}{}", m.act, if m.rough { " (rough)" } else { "" }).chars().take(70).collect()).collect();
        said.push(format!("  {k:?} {} {}{} {acts:?}", s.tool, s.op, if s.more > 0 { format!(" (+{})", s.more) } else { String::new() }));
    }
    let all = r.re().moves.len();
    for m in 0..all {
        r.sh.replay.as_mut().unwrap().turn(m);
        r.until(&format!("{name}: card {}", m + 1), |r| r.re().m == m && r.re().phase == Phase::Stand);
        (0..3).for_each(|_| r.step());
        let c = r.re().card.clone().unwrap_or_default();
        let x = r.re().now().unwrap();
        said.push(format!("    {:>2} {}{}{}{}", m + 1, c.order, if c.how.is_empty() { String::new() } else { format!(" · {}", c.how) }, if c.why.is_empty() { String::new() } else { format!(" · {}", c.why) }, if !x.to.is_empty() && !r.re().placed() { "   [not found on the screen]" } else { "" }));
        assert!(!c.order.contains('{') && !c.order.is_empty(), "{name}: card {}: {c:?}", m + 1);
        // (what is taught is nothing that only a command does)
        assert!(kind(r.re(), x.step) == Kind::Shown || !c.why.contains(pn_ui::i18n::tr("replay.only_none").text), "{name}: card {}: {c:?}", m + 1);
        if std::env::var_os("POUNCE_WISH_TREE").is_some() {
            let l: Vec<String> = r.h.tree().nodes.iter().map(|n| format!("{}\t{:?}\t{}\t{}\t{}\t{:?}", n.path, n.role, n.label, n.addr, n.command, (n.visible, n.rect))).collect();
            std::fs::write(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/tree-{name}-{:02}.tsv", m + 1)), l.join("\n")).unwrap();
        }
        if let Some(d) = pictures {
            r.pause(0.9);
            r.h.save_png(d.join(format!("{name}-{:02}.png", m + 1))).unwrap();
        }
    }
    // and each step, played, leaves what the assistant left
    for i in 0..r.re().steps.len() {
        r.sh.replay.as_mut().unwrap().jump(i);
        r.until(&format!("{name}: step {}", i + 1), |r| r.re().at == i && r.re().phase == Phase::Rest && r.re().now().is_some_and(|m| m.last));
        r.settle();
        if let Some(d) = pictures {
            r.pause(0.9);
            r.h.save_png(d.join(format!("{name}-end{}.png", i + 1))).unwrap();
        }
        if let Ok((_, after)) = &r.re().steps[i].states {
            assert!(*r.re().copy().unwrap().engine.doc.snapshot() == **after, "{name}: step {} shows another state than the assistant left", i + 1);
        }
    }
    r.h.key("escape");
    r.until("the person's window", |r| r.sh.replay.is_none() && !r.h.ui.in_world());
    (n, said)
}
/// The lesson is done by somebody who does what its cards say, with the mouse and the keyboard, one after the other: each is taken for right. What nobody can do exactly (a mask that is found)
/// is skipped. Gives how many were done, how many values it could not set, how many were skipped, and where they stood and it was not right.
fn by_hand(r: &mut Rig, name: &str) -> (usize, usize, usize, Vec<String>) {
    replay::show(&r.sh.s, "", None);
    r.until("the replay", |r| r.sh.replay.as_ref().is_some_and(|x| x.inner.is_some()) && r.h.ui.in_world());
    {
        let x = r.sh.replay.as_mut().unwrap();
        x.follow = true;
        x.turn(0)
    }
    let (mut done, mut gave, mut skipped, mut stuck) = (0, 0, 0, vec![]);
    let all = r.re().moves.len();
    for _ in 0..6 * all + 10 {
        r.until(&format!("{name}: their turn"), |r| matches!(r.re().phase, Phase::Wait | Phase::End | Phase::Stand));
        (0..4).for_each(|_| r.settle());
        match r.re().phase {
            Phase::End => break,
            // (what is only shown)
            Phase::Stand => {
                r.sh.replay.as_mut().unwrap().next();
                r.settle();
                continue;
            }
            Phase::Wait => {}
            _ => continue,
        }
        let (m, at) = (r.re().now().unwrap().clone(), r.re().m);
        let does = !m.rough && act(r, &m);
        // (what was done is looked at in the frames that follow)
        let t = Instant::now();
        while does && r.re().m == at && r.re().phase == Phase::Wait && t.elapsed() < Duration::from_secs(4) {
            r.step();
            std::thread::sleep(Duration::from_millis(2));
        }
        // (a value that this hand cannot set at its control is left out: the lesson goes on behind it)
        let value = matches!(m.act, Act::Set(_) | Act::Drag(_) | Act::Type(..) | Act::Key(_));
        if r.re().m == at && r.re().phase == Phase::Wait {
            if m.rough {
                skipped += 1
            } else if value {
                gave += 1;
                println!("  not done: card {} {}", at + 1, r.re().card.clone().unwrap_or_default().order);
                if r.h.ui.editing_text() {
                    r.h.key("escape");
                    r.settle()
                }
            } else {
                let now = r.re().copy().unwrap().engine.doc.snapshot();
                let want = m.states.clone().unwrap().1;
                let l = replay::changes::between(&now, &want);
                if let Some(d) = std::env::var_os("POUNCE_WISH_PICTURES") {
                    r.h.save_png(Path::new(&d).join(format!("stuck-{name}-{:02}.png", at + 1))).unwrap();
                }
                let s = &r.re().inner.as_ref().unwrap().s;
                let x = format!("{:?}, the source at {:?}, writing {}", r.re().pointer().1, s.app.engine.source.position(), r.h.ui.editing_text());
                stuck.push(format!("card {} {:?} ({x}): {:?}", at + 1, m.act, l.iter().take(4).map(|c| (&c.obj, &c.what)).collect::<Vec<_>>()))
            }
            let Rig { sh, h, .. } = r;
            h.run("click replay/replay.skip", &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
            r.settle();
        } else {
            done += 1
        }
    }
    r.until("the end", |r| r.re().phase == Phase::End);
    assert!(*r.re().copy().unwrap().engine.doc.snapshot() == *r.app.project(), "{name}: it ends where the assistant ended");
    r.sh.replay.as_mut().unwrap().follow = false;
    r.settle();
    r.h.key("escape");
    r.until("the person's window", |r| r.sh.replay.is_none() && !r.h.ui.in_world());
    (done, gave, skipped, stuck)
}
/// What a card says, with the mouse and the keyboard. False: there is nothing to take hold of.
fn act(r: &mut Rig, m: &replay::lesson::Move) -> bool {
    use pn_ui::prelude::{Event, Mods};
    fn run(r: &mut Rig, script: &str) -> bool {
        let Rig { sh, h, .. } = r;
        script.lines().all(|l| h.run(l, &mut |ui: &mut Ui| sh.ui(ui)).is_ok())
    }
    let aim = r.re().pointer().1;
    let click = |r: &mut Rig, x: f32, y: f32| run(r, &format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
    let middle = aim.map(|a| (a.cx(), a.cy()));
    let place = |r: &Rig, i: &u64| r.h.tree().nodes.iter().find(|n| n.addr == format!("clip:{i}") && n.path.contains("/timeline/tracks/")).map(|n| (n.visible.cx(), n.visible.y + 6.0));
    let drag = |r: &mut Rig, hold: &str| {
        let way = r.re().way(&r.h.ui);
        let (Some(a), Some(b)) = (way.first().copied(), way.last().copied()) else { return false };
        let mut l = vec![format!("mouse {} {}", a.x, a.y), "wait 0.05".to_string()];
        if !hold.is_empty() {
            l.push(format!("keydown {hold}"));
            l.push("wait 0.4".into())
        }
        l.push(format!("down {} {}", a.x, a.y));
        for i in 1..=12 {
            let p = a + (b - a) * (i as f32 / 12.0);
            l.push(format!("mouse {} {}", p.x, p.y))
        }
        l.push(format!("up {} {}", b.x, b.y));
        if !hold.is_empty() {
            l.push(format!("keyup {hold}"))
        }
        l.push("wait 0.1".into());
        run(r, &l.join("\n"))
    };
    match &m.act {
        Act::Choose(pn_views::Obj::Clip(i)) if r.re().inner.as_ref().unwrap().s.page == Page::Edit => place(r, i).is_some_and(|(x, y)| click(r, x, y)),
        Act::Also(v) => {
            let l: Vec<u64> = v.iter().filter_map(|o| if let pn_views::Obj::Clip(i) = o { Some(*i) } else { None }).collect();
            run(r, "mods cmd") && l.iter().all(|i| place(r, i).is_some_and(|(x, y)| click(r, x, y))) && run(r, "mods")
        }
        Act::Press(Some(id)) => {
            match r.h.ui.cmds.shortcut(id) {
                Some(k) => {
                    r.h.event(Event::Key { key: k.key, mods: k.mods, repeat: false });
                    r.step();
                    r.h.event(Event::KeyUp { key: k.key, mods: Mods::NONE });
                    r.h.event(Event::Mods(Mods::NONE));
                }
                None => {
                    r.h.event(Event::Command(id.to_string()));
                }
            }
            r.settle();
            true
        }
        Act::Onto(_) => {
            r.h.event(Event::Command("object.pasteOnto".into()));
            (0..4).for_each(|_| r.settle());
            let done = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/done")).map(|n| n.path.clone());
            done.is_some_and(|d| run(r, &format!("click {d}")))
        }
        Act::Take(..) | Act::Look(_) => middle.is_some_and(|(x, y)| {
            run(r, &format!("mouse {x} {y}"));
            let Rig { sh, h, .. } = r;
            let at = pn_base::vec2(x, y);
            for clicks in 1..=2 {
                h.event(Event::MouseDown { pos: at, button: pn_ui::prelude::MouseButton::Left, clicks });
                h.step(1.0 / 120.0, &mut |ui: &mut Ui| sh.ui(ui));
                h.event(Event::MouseUp { pos: at, button: pn_ui::prelude::MouseButton::Left });
                h.step(1.0 / 120.0, &mut |ui: &mut Ui| sh.ui(ui));
            }
            true
        }),
        Act::Carry(_) | Act::Edge(_) | Act::Ripple(_) | Act::Roll(_) | Act::Insert(_) | Act::Drop(..) | Act::Drag(_) => drag(r, ""),
        Act::Slip(_) => drag(r, "y"),
        Act::Slide(_) => drag(r, "u"),
        Act::Range(_) => drag(r, "shift+x"),
        // (where a field is open already it is written into)
        Act::Type(_, text, _) if r.h.ui.editing_text() => {
            r.h.event(Event::Edit(pn_ui::text::edit::EditCmd::SelectAll));
            r.h.text(text);
            r.settle();
            // (a title is written in the picture until Esc; a line is over with Return)
            let title = r.re().card.as_ref().is_some_and(|c| [&c.how, &c.or].iter().any(|t| t.contains("Esc")));
            r.h.key(if title { "escape" } else { "enter" });
            r.settle();
            true
        }
        // (a number is clicked and typed, as its card says: a double-click puts it back; a switch is clicked)
        Act::Set(_) | Act::Type(..) => {
            let card = r.re().card.clone().unwrap_or_default();
            let text = match &m.act {
                Act::Type(_, t, _) => Some(t.clone()),
                _ if card.numbers.matches('→').count() == 1 => card.numbers.rsplit('→').next().map(|n| n.trim().replace('−', "-").chars().filter(|c| c.is_ascii_digit() || "+-.:".contains(*c)).collect()),
                _ => None,
            };
            // (what is lit is the line: in it, the number or the switch)
            let Some(aim) = aim else { return false };
            use pn_ui::prelude::Role;
            let own = r.h.tree().nodes.iter().find(|n| matches!(n.role, Role::Number | Role::Switch | Role::Toggle | Role::Field | Role::TextArea) && n.visible.w > 0.0 && aim.contains(pn_base::vec2(n.visible.cx(), n.visible.cy()))).map_or(aim, |n| n.visible);
            // (a slider is dragged or the number beside it is typed, as its card says)
            let says = ["replay.how_slider_number", "replay.how_fader_number"].iter().any(|k| card.how == pn_ui::i18n::tr(k).text);
            let tree = r.h.tree();
            let beside = tree.nodes.iter().filter(|n| says && aim.contains(n.visible.center())).find_map(|n| replay::plan::number_beside(tree, n)).map(|n| n.visible);
            let own = beside.unwrap_or(own);
            let (x, y) = (own.cx(), own.cy());
            let Some(text) = text.filter(|t: &String| t.chars().any(|c| c.is_alphanumeric())) else { return card.numbers.is_empty() && card.how.is_empty() && click(r, x, y) };
            click(r, x, y);
            (0..2).for_each(|_| r.settle());
            if !r.h.ui.editing_text() {
                return false;
            }
            r.h.event(Event::Edit(pn_ui::text::edit::EditCmd::SelectAll));
            r.h.text(&text);
            r.settle();
            // (in a field of several lines Return is a line)
            r.h.key(if matches!(m.act, Act::Type(..)) { "tab" } else { "enter" });
            r.settle();
            true
        }
        // (a wheel)
        Act::Drag(_) => false,
        _ => middle.is_some_and(|(x, y)| click(r, x, y)),
    }
}
/// What becomes of the steps of every wish: taught, by their place, shown only, told only. Less is a step back. And how many values the hand that follows cannot set itself: more is one, too
/// (a control that is not where the card points).
const MEASURE: &str = include_str!("replay_wishes.tsv");
fn expected(name: &str) -> Option<(Count, usize)> {
    let l = MEASURE.lines().find(|l| l.split('\t').next() == Some(name))?;
    let n: Vec<usize> = l.split('\t').skip(1).filter_map(|x| x.parse().ok()).collect();
    (n.len() == 5).then(|| (Count { taught: n[0], placed: n[1], shown: n[2], skipped: n[3] }, n[4]))
}
fn wishes(which: impl Fn(&str) -> bool) {
    let Some(kit) = kit() else { return println!("no media/kit: nothing to try it on") };
    let pictures = std::env::var_os("POUNCE_WISH_PICTURES").map(PathBuf::from);
    if let Some(d) = &pictures {
        std::fs::create_dir_all(d).unwrap();
    }
    let lang = std::env::var("POUNCE_WISH_LANG").ok().and_then(|l| Lang::parse(&l)).unwrap_or(Lang::Zh);
    let mut sum = Count::default();
    let (mut table, mut bad, mut hands, mut given) = (vec![], vec![], 0, 0);
    for (name, asked, wish) in WISHES.iter().chain(MORE).filter(|w| which(w.0)) {
        if matches!(*name, "face" | "people" | "thing" | "follow") && portrait().is_none() {
            println!("{name}: there is nobody to try it on");
            continue;
        }
        let t = Instant::now();
        let mut r = Rig::film(&kit, lang);
        wish(&mut r);
        bad.extend(r.wrong.borrow().iter().map(|w| format!("{name}: a call that is none: {w}")));
        let (n, said) = walk(&mut r, name, asked, pictures.as_deref());
        println!("{name} ({asked}): {} taught, {} by their place, {} shown only, {} skipped   [{:.1} s]\n{}", n.taught, n.placed, n.shown, n.skipped, t.elapsed().as_secs_f32(), said.join("\n"));
        let mut gave = 0;
        if std::env::var_os("POUNCE_WISH_WATCH").is_none() && !said.is_empty() {
            let (d, g, k, stuck) = by_hand(&mut r, name);
            println!("  by hand: {d} cards done, {g} values not, {k} skipped");
            hands += d;
            given += g;
            gave = g;
            bad.extend(stuck.into_iter().map(|l| format!("{name}: who follows it is stuck: {l}")))
        }
        match expected(name) {
            Some((e, _)) if e != n => bad.push(format!("{name}: {n:?}, not {e:?}")),
            Some((_, g)) if gave > g => bad.push(format!("{name}: {gave} values that the hand cannot set, not {g}")),
            Some(_) => {}
            None => bad.push(format!("{name}: no line in replay_wishes.tsv")),
        }
        table.push(format!("{name}\t{}\t{}\t{}\t{}\t{gave}", n.taught, n.placed, n.shown, n.skipped));
        sum = Count { taught: sum.taught + n.taught, placed: sum.placed + n.placed, shown: sum.shown + n.shown, skipped: sum.skipped + n.skipped };
    }
    println!("{}\nall\t{}\t{}\t{}\t{}\n{hands} cards done by hand, {given} values not", table.join("\n"), sum.taught, sum.placed, sum.shown, sum.skipped);
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn usual_wishes_are_taught() {
    const FEW: [&str; 14] = ["pauses_words", "pauses_batch", "title", "subtitle_fix", "warm", "same_grade", "music", "dissolve", "insert", "cut_range", "drop", "tighten", "keys", "effect"];
    wishes(|n| FEW.contains(&n))
}
#[test]
#[ignore = "all of them: some four minutes (POUNCE_WISH=a,b takes some)"]
fn every_wish_is_measured() {
    let only = std::env::var("POUNCE_WISH").ok();
    wishes(|n| only.as_ref().is_none_or(|o| o.split(',').any(|o| o == n)))
}
