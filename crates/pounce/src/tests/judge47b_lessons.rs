//! Judge 47b: replay as a lesson. Wishes of this judge's own (none of replay_wishes.rs), done as an assistant does them; each lesson is walked by somebody who does what its cards say, with
//! wheels, lists, colours, curves and shapes too, and by somebody who has read the cards and does it in their own film, with what they had chosen there. 
//! The film and the hand are those of replay_wishes.rs, made longer.
//!
//! `J47=name,name` takes some, `J47_PICTURES=folder` saves pictures.
#![allow(dead_code)]
use crate::mcp::server;
use pn_commands::{App, Ctx};
use pn_mcp::TestClient;
use pn_mcp::testing::Setup;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::replay::lesson::{self, Act};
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
type Wish = (&'static str, &'static str, fn(&mut Rig));
fn seq(r: &Rig) -> pn_model::SequenceRef {
    r.app.project().active().unwrap().clone()
}
fn start(r: &Rig, i: usize) -> f64 {
    seq(r).video[0].clips[i].start.secs()
}
fn new_node(r: &Rig, i: usize, label: &str) -> String {
    r.did("grade_node", json!({"op": "add", "clip": r.at(i), "kind": "corrector", "label": label}));
    let n = seq(r).clip(r.clip(i)).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
    format!("node:{}/{n}", r.clip(i))
}
fn music(r: &mut Rig) -> String {
    let m = r.media("music");
    let o = r.person("place", json!({"source": {"media": m, "in": 0, "duration": 20}, "mode": "on_top", "at": 0}));
    o["audio"][0].as_str().unwrap().to_string()
}
const WISHES: &[Wish] = &[
    // ---------------------------------------------------------------- cutting
    ("each_two_seconds", "每段都剪成两秒", |r| {
        let ops: Vec<Value> = (0..5).rev().map(|i| {
            let d = seq(r).video[0].clips[i].dur.secs() - 2.0;
            json!({"tool": "trim", "args": {"op": "ripple", "clip": r.at(i), "edge": "tail", "delta": -d}})
        }).collect();
        r.did("batch", json!({"ops": ops, "label": "Two seconds each"}));
    }),
    ("head_to_playhead", "第二段前面一秒不要", |r| {
        let t = start(r, 1) + 1.0;
        r.did("trim", json!({"op": "to_playhead", "clips": [r.at(1)], "edge": "head", "at": t, "ripple": true}));
    }),
    ("tail_to_playhead", "第三段后半秒不要，先别接上", |r| {
        let c = seq(r).video[0].clips[2].clone();
        r.did("trim", json!({"op": "to_playhead", "clips": [r.at(2)], "edge": "tail", "at": c.end().secs() - 0.52}));
    }),
    ("no_sound", "把原声全删掉", |r| {
        let a: Vec<String> = seq(r).audio[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect();
        r.did("edit", json!({"op": "delete", "clips": a, "linked": false}));
    }),
    ("no_sound_one", "第二段不要原声", |r| {
        let c = seq(r).video[0].clips[1].clone();
        let a = seq(r).audio[0].clips.iter().find(|a| a.link == c.link && c.link != 0 || a.start == c.start).map(|a| a.id);
        let Some(a) = a else { return };
        r.did("edit", json!({"op": "delete", "clips": [format!("clip:{a}")], "linked": false}));
    }),
    ("j_cut", "第三段的声音提前半秒进来", |r| {
        let s = seq(r);
        let Some(a) = s.audio[0].clips.iter().find(|a| a.start == s.video[0].clips[2].start || a.start == s.video[0].clips[4].start).map(|a| a.id) else { return };
        r.did("trim", json!({"op": "roll", "clip": format!("clip:{a}"), "edge": "head", "delta": -0.48, "linked": false}));
    }),
    ("reverse", "第一段倒着放", |r| {
        r.did("speed", json!({"op": "set", "clips": [r.at(0)], "reverse": true}));
    }),
    ("faster_all", "整体快一点，1.5 倍", |r| {
        let c: Vec<String> = (0..5).map(|i| r.at(i)).collect();
        r.did("speed", json!({"op": "set", "clips": c, "speed": 1.5, "ripple": true}));
    }),
    ("hold_frame", "第三段开头定格两秒", |r| {
        let t = start(r, 2) + 0.4;
        r.did("edit", json!({"op": "freeze", "clips": [r.at(2)], "at": t, "dur": 2}));
    }),
    ("gap_here", "第三段前面空两秒出来", |r| {
        r.did("edit", json!({"op": "insert_gap", "at": start(r, 2), "dur": 2}));
    }),
    ("swap_two", "第二段和第三段换一下", |r| {
        r.did("edit", json!({"op": "swap", "clips": [r.at(1), r.at(2)]}));
    }),
    ("second_first", "第三段放到第一段前面", |r| {
        r.did("edit", json!({"op": "move", "clips": [r.at(2)], "to": 0, "mode": "insert"}));
    }),
    ("lift_picture", "2 到 4 秒的画面去掉，声音留着", |r| {
        r.did("edit", json!({"op": "lift", "from": 2, "to": 4, "tracks": ["V1"]}));
    }),
    ("only_one_track", "只把 V1 的 3 到 4 秒剪掉接上", |r| {
        r.did("edit", json!({"op": "ripple_delete", "from": 3, "to": 4, "tracks": ["V1"]}));
    }),
    ("keep_middle", "只留 3 秒到 9 秒", |r| {
        let d = seq(r).duration().secs();
        r.did("edit", json!({"op": "extract", "from": 9, "to": d}));
        r.did("edit", json!({"op": "extract", "from": 0, "to": 3}));
    }),
    ("copy_above", "把第二段复制一份叠在上面，半透明", |r| {
        let o = r.did("edit", json!({"op": "duplicate", "clips": [r.at(1)], "dt": 0, "dtrack": 1, "linked": false}));
        let _ = o;
        let Some(c) = seq(r).video.get(1).and_then(|t| t.clips.first().map(|c| c.id)) else { return };
        r.did("param_set", json!({"target": format!("clip:{c}"), "values": {"opacity": 50}}));
    }),
    ("nudge", "第二段到最后都往后挪一秒", |r| {
        let c: Vec<String> = (1..5).map(|i| r.at(i)).collect();
        r.did("edit", json!({"op": "nudge", "clips": c, "dt": 1.0}));
    }),
    ("compound", "把第二、三段合成一个复合片段", |r| {
        r.did("compound", json!({"op": "create", "clips": [r.at(1), r.at(2)], "name": "高潮"}));
    }),
    ("unlink", "把第一段声画分开，声音往后挪 10 帧", |r| {
        r.did("edit", json!({"op": "unlink", "clips": [r.at(0)]}));
        let a = seq(r).audio[0].clips[0].id;
        r.did("edit", json!({"op": "move", "clips": [format!("clip:{a}")], "dt": "10f", "linked": false}));
    }),
    ("off", "第四段先关掉不要删", |r| {
        r.did("edit", json!({"op": "disable", "clips": [r.at(3)]}));
    }),
    ("track_gone", "把上面那条轨道删了", |r| {
        let m = r.media("DSC_2102");
        r.person("place", json!({"source": {"media": m, "in": 1, "out": 3}, "mode": "on_top", "at": 1}));
        r.did("track", json!({"op": "remove", "track": "V2"}));
    }),
    ("track_muted", "把 A1 静音", |r| {
        r.did("track", json!({"op": "set", "track": "A1", "values": {"muted": true}}));
    }),
    ("unused", "没用到的素材清掉", |r| {
        r.did("media_usage", json!({"op": "remove", "what": "unused"}));
    }),
    ("bin", "建个“音乐”文件夹，把音乐放进去", |r| {
        r.did("media_set", json!({"op": "bin_create", "name": "音乐"}));
        let b = r.app.project().bins.last().map(|b| b.id).unwrap_or(0);
        r.did("media_set", json!({"op": "bin_move", "ids": [r.media("music")], "bin": format!("bin:{b}")}));
    }),
    ("rename_media", "把素材 CLIP0001 改名叫湖边", |r| {
        r.did("media_set", json!({"op": "set", "ids": [r.media("CLIP0001")], "values": {"name": "湖边"}}));
    }),
    // ---------------------------------------------------------------- transitions, titles, subtitles
    ("no_transitions", "转场都去掉", |r| {
        r.person("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": "12f"}));
        let e: Vec<String> = (1..5).map(|i| format!("{}.head", r.at(i))).collect();
        r.did("transition", json!({"op": "remove", "edits": e}));
    }),
    ("one_transition", "只去掉第二个转场", |r| {
        r.person("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": "12f"}));
        r.did("transition", json!({"op": "remove", "edits": [format!("{}.head", r.at(2))]}));
    }),
    ("longer_transition", "第一个转场加长到一秒", |r| {
        r.person("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": "8f"}));
        r.did("transition", json!({"op": "set", "edits": [format!("{}.head", r.at(1))], "dur": "20f"}));
    }),
    ("title_gone", "把片头标题删了", |r| {
        r.person("title", json!({"op": "add", "text": "北行四日", "at": 0.4, "dur": 3}));
        let c = seq(r).video.last().unwrap().clips[0].id;
        r.did("edit", json!({"op": "delete", "clips": [format!("clip:{c}")]}));
    }),
    ("title_left", "标题放到左下角，红色", |r| {
        let o = r.person("title", json!({"op": "add", "text": "第一天", "at": 1, "dur": 3}));
        let t = o["clip"].as_str().or(o["clips"][0].as_str()).unwrap_or("clip:0").to_string();
        r.did("param_set", json!({"target": t, "values": {"position": [-0.3, 0.35]}}));
        r.did("param_set", json!({"target": format!("title:{}", &t[5..]), "values": {"color": [0.9, 0.1, 0.1, 1.0]}}));
    }),
    ("title_quotes", "开头写一句引用，两行", |r| {
        r.did("title", json!({"op": "add", "text": "“人生就像一盒\n巧克力”——阿甘", "at": 0, "dur": 2}));
    }),
    ("long_subtitle", "加一条长字幕", |r| {
        r.did("subtitle", json!({"op": "add", "text": "When we finally reached the top of the mountain, the sun had already set behind the sea.", "at": 1, "dur": 4}));
    }),
    ("sub_later", "字幕整体晚半秒", |r| {
        for (a, b, t) in [(0.2, 1.8, "日出之前"), (2.0, 4.2, "山谷里一片寂静"), (5.0, 7.0, "风停了")] {
            r.person("subtitle", json!({"op": "add", "text": t, "at": a, "dur": b - a}));
        }
        r.did("subtitle", json!({"op": "shift", "track": "S1", "by": 0.48}));
    }),
    ("sub_gone", "第二条字幕删掉", |r| {
        for (a, b, t) in [(0.2, 1.8, "日出之前"), (2.0, 4.2, "山谷里一片寂静"), (5.0, 7.0, "风停了")] {
            r.person("subtitle", json!({"op": "add", "text": t, "at": a, "dur": b - a}));
        }
        let c = seq(r).subs[0].clips[1].id;
        r.did("edit", json!({"op": "delete", "clips": [format!("clip:{c}")]}));
    }),
    ("sub_split", "第二条字幕拆成两条", |r| {
        for (a, b, t) in [(0.2, 1.8, "日出之前"), (2.0, 4.2, "山谷里一片寂静，风停了")] {
            r.person("subtitle", json!({"op": "add", "text": t, "at": a, "dur": b - a}));
        }
        let c = seq(r).subs[0].clips[1].id;
        r.did("subtitle", json!({"op": "split", "clip": format!("clip:{c}"), "at": 3.0}));
    }),
    ("watermark", "右上角加个水印文字", |r| {
        r.did("title", json!({"op": "watermark", "text": "样片"}));
    }),
    // ---------------------------------------------------------------- the picture
    ("turned", "第二段转正，逆时针 3 度，放大遮住边", |r| {
        r.did("param_set", json!({"target": r.at(1), "values": {"rotation": -3, "zoom": [1.08, 1.08]}}));
    }),
    ("squeezed", "第三段压扁一点，往右挪", |r| {
        r.did("param_set", json!({"target": r.at(2), "values": {"zoom": [1.2, 0.9], "position": [0.1, -0.05]}}));
    }),
    ("bars", "第一段上下裁掉一点", |r| {
        r.did("crop", json!({"op": "set", "clips": [r.at(0)], "top": 8, "bottom": 8}));
    }),
    ("blend", "把上面那段用滤色叠上去", |r| {
        let m = r.media("DSC_2102");
        r.person("place", json!({"source": {"media": m, "in": 1, "out": 3}, "mode": "on_top", "at": 1}));
        let c = seq(r).video[1].clips[0].id;
        r.did("param_set", json!({"target": format!("clip:{c}"), "values": {"blend": "screen", "opacity": 70}}));
    }),
    ("slide_in", "标题从左边滑进来", |r| {
        let o = r.person("title", json!({"op": "add", "text": "第一天", "at": 1, "dur": 3}));
        let t = o["clip"].as_str().or(o["clips"][0].as_str()).unwrap_or("clip:0").to_string();
        for (at, v) in [(1.0, json!([-0.5, 0.0])), (2.0, json!([0.0, 0.0]))] {
            r.did("keyframe", json!({"op": "add", "target": t, "param": "position", "at": at, "value": v}));
        }
    }),
    ("keys_gone", "第二段的关键帧都去掉", |r| {
        let t = start(r, 1);
        for (d, v) in [(0.0, 0), (1.0, 100)] {
            r.person("keyframe", json!({"op": "add", "target": r.at(1), "param": "opacity", "at": t + d, "value": v}));
        }
        r.did("keyframe", json!({"op": "clear", "target": r.at(1), "param": "opacity"}));
    }),
    ("effect_gone", "第四段的模糊不要了", |r| {
        r.person("fx", json!({"op": "add", "target": r.at(3), "type": "gaussian_blur"}));
        r.person("fx", json!({"op": "add", "target": r.at(3), "type": "vignette"}));
        let f = seq(r).clip(r.clip(3)).unwrap().fx[0].id;
        r.did("fx", json!({"op": "remove", "fx": format!("fx:{f}")}));
    }),
    ("film_grain", "第一段加胶片颗粒", |r| {
        r.did("fx", json!({"op": "add", "target": r.at(0), "type": "film_grain", "values": {"amount": 30}}));
    }),
    ("plain_again", "第一段恢复原样", |r| {
        r.person("param_set", json!({"target": r.at(0), "values": {"zoom": [1.3, 1.3], "opacity": 60}}));
        r.did("edit", json!({"op": "remove_attributes", "clips": [r.at(0)], "what": ["video"]}));
    }),
    // ---------------------------------------------------------------- colour
    ("black_white", "第三段变黑白", |r| {
        r.did("param_set", json!({"target": format!("node:{}/1", r.clip(2)), "values": {"saturation": -100}}));
    }),
    ("bw_second", "第二段变黑白", |r| {
        r.did("param_set", json!({"target": format!("node:{}/1", r.clip(1)), "values": {"saturation": -100}}));
    }),
    ("sat_third", "第三段淡一点", |r| {
        r.did("param_set", json!({"target": format!("node:{}/1", r.clip(2)), "values": {"saturation": 30}}));
    }),
    ("exp_third", "第三段亮一点", |r| {
        r.did("param_set", json!({"target": format!("node:{}/1", r.clip(2)), "values": {"exposure": 0.5}}));
    }),
    ("cover", "第二段往前挪半秒，盖住前面", |r| {
        r.did("edit", json!({"op": "move", "clips": [r.at(1)], "dt": -0.52, "mode": "overwrite"}));
    }),
    ("cover_later", "第二段往后挪一点，盖住后面", |r| {
        r.did("edit", json!({"op": "move", "clips": [r.at(1)], "dt": 0.6}));
    }),
    ("d_ripple_head", "第三段开头剪掉 10 帧，接上", |r| {
        r.did("trim", json!({"op": "ripple", "clip": r.at(2), "edge": "head", "delta": "10f"}));
    }),
    ("d_edge_head", "第三段开头剪掉 10 帧，留空", |r| {
        r.did("trim", json!({"op": "resize", "clip": r.at(2), "edge": "head", "delta": "10f"}));
    }),
    ("d_edge_over", "第二段拉长半秒，盖住后面", |r| {
        r.did("trim", json!({"op": "resize", "clip": r.at(1), "edge": "tail", "delta": "12f", "overwrite": true}));
    }),
    ("d_dissolve_ripple", "有叠化：第二段尾巴剪掉 10 帧", |r| {
        r.person("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": "12f"}));
        r.did("trim", json!({"op": "ripple", "clip": r.at(1), "edge": "tail", "delta": "-10f"}));
    }),
    ("d_dissolve_roll", "有叠化：剪辑点往后 8 帧", |r| {
        r.person("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": "12f"}));
        r.did("trim", json!({"op": "roll", "clip": r.at(2), "edge": "head", "delta": "8f"}));
    }),
    ("d_dissolve_edge", "有叠化：最后一段尾巴剪短", |r| {
        r.person("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": "12f"}));
        r.did("trim", json!({"op": "resize", "clip": r.at(4), "edge": "tail", "delta": "-15f"}));
    }),
    ("d_two_over", "第二三段一起往前挪，盖住第一段尾巴", |r| {
        r.did("edit", json!({"op": "move", "clips": [r.at(1), r.at(2)], "dt": -0.6}));
    }),
    ("d_title_over", "第一个标题往后挪，盖住第二个的开头", |r| {
        r.person("title", json!({"op": "add", "text": "一", "at": 1, "dur": 2}));
        r.person("title", json!({"op": "add", "text": "二", "at": 4, "dur": 2, "track": "V2"}));
        let c = seq(r).video[1].clips[0].id;
        r.did("edit", json!({"op": "move", "clips": [format!("clip:{c}")], "dt": 1.6}));
    }),
    ("d_music_ripple", "有音乐：第二段尾巴剪掉半秒", |r| {
        music(r);
        r.did("trim", json!({"op": "ripple", "clip": r.at(1), "edge": "tail", "delta": "-12f"}));
    }),
    ("d_music_delete", "有音乐：第二段不要了", |r| {
        music(r);
        r.did("edit", json!({"op": "ripple_delete", "clips": [r.at(1)]}));
    }),
    ("d_slip_slow", "慢放的那段往后取一点", |r| {
        r.person("speed", json!({"op": "set", "clips": [r.at(1)], "speed": 0.5}));
        r.did("trim", json!({"op": "slip", "clip": r.at(1), "delta": "6f"}));
    }),
    ("d_into_middle", "第四段插到第一段中间", |r| {
        r.did("edit", json!({"op": "move", "clips": [r.at(3)], "to": 1.2, "mode": "insert"}));
    }),
    ("d_up", "第三段抬到上一条轨道", |r| {
        r.did("edit", json!({"op": "move", "clips": [r.at(2)], "dt": 0, "dtrack": 1}));
    }),
    ("d_up_over", "第二段抬到上面，盖住上面的标题", |r| {
        r.person("title", json!({"op": "add", "text": "一", "at": 3, "dur": 2}));
        r.did("edit", json!({"op": "move", "clips": [r.at(1)], "dt": 0.4, "dtrack": 1}));
    }),
    ("d_pool_over", "第 5 秒起盖一段海", |r| {
        r.did("place", json!({"source": {"media": r.media("DSC_2102"), "in": 0.4, "out": 2.0}, "mode": "overwrite", "at": 5}));
    }),
    ("d_pool_insert", "第 5 秒插一段海", |r| {
        r.did("place", json!({"source": {"media": r.media("DSC_2102"), "in": 0.4, "out": 2.0}, "mode": "insert", "at": 5}));
    }),
    ("d_pool_sound", "只要海的声音，放 A2", |r| {
        r.did("place", json!({"source": {"media": r.media("DSC_2102"), "in": 0.4, "out": 2.0, "video": false}, "mode": "overwrite", "at": 1, "audio_track": "A2"}));
    }),
    ("d_small", "第三段往后挪 2 帧", |r| {
        r.person("edit", json!({"op": "delete", "clips": [r.at(3)]}));
        r.did("edit", json!({"op": "move", "clips": [r.at(2)], "dt": "2f"}));
    }),
    ("teal_orange", "暗部偏青，亮部偏橙", |r| {
        r.did("param_set", json!({"target": format!("node:{}/1", r.clip(0)), "values": {"lift": [-0.02, 0.005, 0.03, 0.0], "gain": [1.12, 1.0, 0.86, 1.0]}}));
    }),
    ("s_curve", "红色曲线压一点", |r| {
        r.did("grade", json!({"op": "set_curve", "clip": r.at(1), "curve": "r", "points": [[0, 0], [0.5, 0.42], [1, 1]]}));
    }),
    ("hue_hue", "绿色往黄里偏一点", |r| {
        r.did("grade", json!({"op": "set_curve", "clip": r.at(1), "curve": "hue_hue", "points": [[0.2, 0.5], [0.33, 0.45], [0.45, 0.5]]}));
    }),
    ("gradient_sky", "用渐变把天空压暗", |r| {
        let n = new_node(r, 1, "天空");
        r.did("grade_node", json!({"op": "window_add", "clip": r.at(1), "node": n.rsplit('/').next().unwrap().parse::<u64>().unwrap(), "shape": "gradient", "values": {"center": [0.5, 0.35]}}));
        r.did("param_set", json!({"target": n, "values": {"exposure": -0.7}}));
    }),
    ("box_mask", "方框圈住山，提亮，边缘柔", |r| {
        let n = new_node(r, 1, "山");
        r.did("grade_node", json!({"op": "window_add", "clip": r.at(1), "node": n.rsplit('/').next().unwrap().parse::<u64>().unwrap(), "shape": "linear", "values": {"center": [0.4, 0.45], "size": [0.2, 0.15], "rotation": 12}}));
        r.did("param_set", json!({"target": n, "values": {"exposure": 0.5}}));
    }),
    ("circle_mask", "圈住灯笼，提亮", |r| {
        let n = new_node(r, 0, "灯笼");
        r.did("grade_node", json!({"op": "window_add", "clip": r.at(0), "node": n.rsplit('/').next().unwrap().parse::<u64>().unwrap(), "shape": "circle", "values": {"center": [0.57, 0.3], "size": [0.09, 0.2], "softness": [0.3, 0.3, 0.3, 0.3]}}));
        r.did("param_set", json!({"target": n, "values": {"exposure": 0.6}}));
    }),
    ("circle_small", "圈住小灯", |r| {
        let n = new_node(r, 0, "灯");
        r.did("grade_node", json!({"op": "window_add", "clip": r.at(0), "node": n.rsplit('/').next().unwrap().parse::<u64>().unwrap(), "shape": "circle", "values": {"center": [0.3, 0.6], "size": [0.05, 0.05]}}));
    }),
    ("gain_all", "亮部整体提一点", |r| {
        r.did("param_set", json!({"target": format!("node:{}/1", r.clip(0)), "values": {"gain": [1.1, 1.1, 1.1, 1.0]}}));
    }),
    ("lift_all", "黑位压一点", |r| {
        r.did("param_set", json!({"target": format!("node:{}/1", r.clip(0)), "values": {"lift": [-0.02, -0.02, -0.02, 0.0]}}));
    }),
    ("gamma_y", "中间调亮一点", |r| {
        r.did("param_set", json!({"target": format!("node:{}/1", r.clip(0)), "values": {"gamma": [1.0, 1.0, 1.0, 1.1]}}));
    }),
    ("curve_after", "已经调过的片段再拉曲线", |r| {
        r.person("param_set", json!({"target": format!("node:{}/1", r.clip(1)), "values": {"exposure": 0.1}}));
        r.did("grade", json!({"op": "set_curve", "clip": r.at(1), "curve": "y", "points": [[0, 0], [0.25, 0.18], [0.75, 0.82], [1, 1]]}));
    }),
    ("curve_first", "还没调过的片段拉曲线", |r| {
        r.did("grade", json!({"op": "set_curve", "clip": r.at(1), "curve": "y", "points": [[0, 0], [0.25, 0.18], [0.75, 0.82], [1, 1]]}));
    }),
    ("title_big", "标题大一点", |r| {
        let o = r.person("title", json!({"op": "add", "text": "第一天", "at": 1, "dur": 3}));
        let t = o["clip"].as_str().or(o["clips"][0].as_str()).unwrap_or("clip:0").to_string();
        r.did("param_set", json!({"target": format!("title:{}", &t[5..]), "values": {"size": 120}}));
    }),
    ("poly_mask", "用多边形圈出屋顶压暗", |r| {
        let n = new_node(r, 0, "屋顶");
        r.did("grade_node", json!({"op": "window_add", "clip": r.at(0), "node": n.rsplit('/').next().unwrap().parse::<u64>().unwrap(), "shape": "polygon", "points": [[0.2, 0.3], [0.6, 0.25], [0.65, 0.5], [0.25, 0.55]]}));
        r.did("param_set", json!({"target": n, "values": {"exposure": -0.5}}));
    }),
    ("mask_other_side", "蒙版反过来，圈外面压暗", |r| {
        let n = new_node(r, 0, "圈");
        let k = n.rsplit('/').next().unwrap().parse::<u64>().unwrap();
        r.did("grade_node", json!({"op": "window_add", "clip": r.at(0), "node": k, "shape": "circle", "values": {"center": [0.5, 0.5], "size": [0.2, 0.3]}}));
        let w = seq(r).clip(r.clip(0)).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().windows[0].id;
        r.did("param_set", json!({"target": format!("window:{w}"), "values": {"invert": true}}));
        r.did("param_set", json!({"target": n, "values": {"exposure": -0.8}}));
    }),
    ("node_gone", "刚才那个节点不要了", |r| {
        r.person("grade_node", json!({"op": "add", "clip": r.at(0), "kind": "corrector", "label": "一"}));
        r.person("grade_node", json!({"op": "add", "clip": r.at(0), "kind": "corrector", "label": "二"}));
        let n = seq(r).clip(r.clip(0)).unwrap().grade.as_ref().unwrap().nodes[1].id;
        r.did("grade_node", json!({"op": "remove", "node": format!("node:{}/{n}", r.clip(0))}));
    }),
    ("grade_reset", "第一段调色清掉重来", |r| {
        r.person("param_set", json!({"target": format!("node:{}/1", r.clip(0)), "values": {"exposure": 1.0, "saturation": 80}}));
        r.did("grade", json!({"op": "reset", "clips": [r.at(0)]}));
    }),
    ("white_here", "这块是白的，校一下白平衡", |r| {
        r.did("grade", json!({"op": "pick_white", "clip": r.at(0), "xy": [0.5, 0.5]}));
    }),
    ("match_first", "后面几段跟第一段颜色配一下", |r| {
        let c: Vec<String> = (1..4).map(|i| r.at(i)).collect();
        waited_try(r, "grade", json!({"op": "match", "clips": c, "reference": r.at(0)})).map(|_| ()).unwrap_or_else(|e| r.wrong.borrow_mut().push(e));
    }),
    ("auto_all", "每段自动调一下色", |r| {
        let c: Vec<String> = (0..5).map(|i| r.at(i)).collect();
        waited_try(r, "grade", json!({"op": "auto", "clips": c})).map(|_| ()).unwrap_or_else(|e| r.wrong.borrow_mut().push(e));
    }),
    ("look_half", "第二段加个风格，淡一半", |r| {
        r.did("lut", json!({"op": "apply", "clips": [r.at(1)], "lut": "builtin:clean_cinema", "mix": 0.5}));
    }),
    ("flag", "第三段打个红旗，第四段标成绿色", |r| {
        r.did("flag", json!({"op": "add", "clips": [r.at(2)], "colors": ["orange"]}));
        r.did("edit", json!({"op": "label", "clips": [r.at(3)], "value": "green"}));
    }),
    ("marker_gone", "第一个标记删掉", |r| {
        for t in [1.0, 3.0] {
            r.person("marker", json!({"op": "add", "at": t, "name": "记"}));
        }
        let m = seq(r).markers[0].id;
        r.did("marker", json!({"op": "remove", "id": format!("marker:{m}")}));
    }),
    // ---------------------------------------------------------------- sound
    ("music_short", "音乐剪到和画面一样长，结尾两秒淡出", |r| {
        let a = music(r);
        let d = seq(r).video[0].end().secs();
        r.did("trim", json!({"op": "resize", "clip": a, "edge": "tail", "to": d}));
        r.did("fade", json!({"op": "set", "clips": [a], "out": "2s"}));
    }),
    ("levels_each", "把每段声音调到一样响", |r| {
        let a: Vec<String> = seq(r).audio[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect();
        waited_try(r, "audio_process", json!({"op": "normalize", "clips": a, "mode": "lufs", "level": -20})).map(|_| ()).unwrap_or_else(|e| r.wrong.borrow_mut().push(e));
    }),
    ("pan_left", "音乐偏左一点", |r| {
        let a = music(r);
        r.did("param_set", json!({"target": a, "values": {"pan": -40}}));
    }),
    ("eq", "给旁白去掉低频", |r| {
        narrated(r);
        let a = seq(r).audio[1].clips[0].id;
        r.did("fx", json!({"op": "add", "target": format!("clip:{a}"), "type": "eq"}));
    }),
    ("track_comp", "给 A1 轨道加压缩", |r| {
        r.did("fx", json!({"op": "add", "target": "track:A1", "type": "compressor"}));
    }),
    ("crossfades", "声音之间都加交叉淡化", |r| {
        let a: Vec<String> = seq(r).audio[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect();
        r.did("fade", json!({"op": "batch", "clips": a, "in": "6f", "out": "6f", "crossfade": "6f"}));
    }),
    ("master", "总音量降 3 dB", |r| {
        r.did("param_set", json!({"target": "master", "values": {"volume": -3}}));
    }),
    ("duck_auto", "旁白说话时音乐自动变小", |r| {
        narrated(r);
        let m = r.media("music");
        r.person("place", json!({"source": {"media": m, "in": 0, "duration": 24}, "mode": "on_top", "at": 0}));
        r.did("fx", json!({"op": "add", "target": "track:A3", "type": "compressor"}));
    }),
    // ---------------------------------------------------------------- as agents work
    ("thrice", "第一段亮一点（试了三次）", |r| {
        for v in [0.8, 0.3, 0.45] {
            r.did("param_set", json!({"target": format!("node:{}/1", r.clip(0)), "values": {"exposure": v}}));
            r.did("frame_get", json!({"op": "frame"}));
        }
    }),
    ("undone", "先慢放，又撤销，改成倒放", |r| {
        r.did("speed", json!({"op": "set", "clips": [r.at(2)], "speed": 0.5}));
        r.did("history", json!({"op": "undo"}));
        r.did("speed", json!({"op": "set", "clips": [r.at(2)], "reverse": true}));
    }),
    ("refused", "试错了再做对", |r| {
        let _ = r.tried("param_set", json!({"target": r.at(0), "values": {"opacityy": 50}}));
        let _ = r.tried("edit", json!({"op": "split", "at": 999}));
        r.did("param_set", json!({"target": r.at(0), "values": {"opacity": 50}}));
    }),
    ("each_other", "每段单独调：第一段亮，第二段暗，第三段暖，第四段淡", |r| {
        let n = |i: usize| format!("node:{}/1", r.clip(i));
        let mut ops = vec![];
        for (i, v) in [(0, json!({"exposure": 0.6})), (1, json!({"exposure": -0.6})), (2, json!({"temp": 900})), (3, json!({"saturation": 30}))] {
            ops.push(json!({"tool": "param_set", "args": {"target": n(i), "values": v}}));
        }
        for (i, v) in [(0, json!({"contrast": 1.2})), (1, json!({"shadows": 30})), (2, json!({"highlights": -20})), (3, json!({"tint": 12})), (4, json!({"exposure": 0.2})), (0, json!({"tint": -5})), (1, json!({"temp": -300})), (2, json!({"contrast": 0.9})), (4, json!({"saturation": 60})), (3, json!({"shadows": 10}))] {
            ops.push(json!({"tool": "param_set", "args": {"target": n(i), "values": v}}));
        }
        r.did("batch", json!({"ops": ops, "label": "Grade each shot"}));
    }),
    ("each_other_one", "几段一次调好，各不相同", |r| {
        let n = |i: usize| format!("node:{}/1", r.clip(i));
        let ops: Vec<Value> = [(0, 0.6), (1, -0.6), (2, 0.2), (3, -0.4)].iter().map(|(i, v)| json!({"tool": "param_set", "args": {"target": n(*i), "values": {"exposure": v}}})).collect();
        r.did("batch", json!({"ops": ops, "label": "Balance"}));
    }),
    ("other_timeline", "改另一条时间线", |r| {
        let first = seq(r).id;
        let c = r.at(1);
        r.person("timeline", json!({"op": "create", "name": "花絮", "rate": "25", "size": [1920, 1080]}));
        r.person("place", json!({"source": {"media": r.media("CLIP0002"), "in": 0, "duration": 3}, "mode": "append"}));
        r.did("edit", json!({"op": "ripple_delete", "clips": [c], "timeline": format!("timeline:{first}")}));
    }),
    ("queue", "导出一个 H.264", |r| {
        r.did("render", json!({"op": "add", "start": false, "settings": {"codec": "h264"}}));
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
/// One card as somebody sees it.
#[derive(Clone, Debug)]
struct Seen {
    act: Act,
    step: usize,
    leads: bool,
    told: bool,
    rough: bool,
    order: String,
    text: String,
    placed: bool,
    lit: Option<pn_base::Rect>,
    /// What lies in the middle of what is lit.
    at: String,
    scene: lesson::Scene,
    states: Option<(pn_model::ProjectRef, pn_model::ProjectRef)>,
}
fn open_replay(r: &mut Rig) {
    replay::show(&r.sh.s, "", None);
    r.until("the replay", |r| r.sh.replay.as_ref().is_some_and(|x| x.inner.is_some()) && r.h.ui.in_world());
}
fn leave(r: &mut Rig) {
    r.sh.replay.as_mut().unwrap().follow = false;
    r.settle();
    r.h.key("escape");
    r.until("the person's window", |r| r.sh.replay.is_none() && !r.h.ui.in_world());
}
/// The lesson is gone through, card by card.
fn walk(r: &mut Rig, name: &str, asked: &str, pictures: Option<&Path>) -> Vec<Seen> {
    open_replay(r);
    r.sh.replay.as_mut().unwrap().asked = asked.into();
    let mut out = vec![];
    for m in 0..r.re().moves.len() {
        r.sh.replay.as_mut().unwrap().turn(m);
        r.until(&format!("{name}: card {}", m + 1), |r| r.re().m == m && r.re().phase == Phase::Stand);
        (0..3).for_each(|_| r.step());
        let c = r.re().card.clone().unwrap_or_default();
        let x = r.re().now().unwrap().clone();
        let lit = r.re().pointer().1;
        let at = lit.and_then(|l| r.h.tree().nodes.iter().rev().find(|n| n.visible.w > 0.0 && n.visible.contains(pn_base::vec2(l.cx(), l.cy())) && n.role != pn_ui::prelude::Role::Panel && !n.path.starts_with("replay/"))).map(|n| format!("{:?} {} [{}]", n.role, n.path, n.label)).unwrap_or_default();
        let text = [&c.how, &c.or, &c.why, &c.numbers].iter().filter(|s| !s.is_empty()).map(|s| s.as_str()).collect::<Vec<_>>().join(" · ");
        out.push(Seen { placed: r.re().placed(), act: x.act.clone(), step: x.step, leads: x.leads, told: x.told, rough: x.rough, order: c.order.clone(), text: format!("{text}{}", c.key.map(|k| format!(" ⌨{}", k.label())).unwrap_or_default()), lit, at, scene: x.scene.clone(), states: x.states.clone() });
        if let Some(d) = pictures {
            r.pause(0.5);
            r.h.save_png(d.join(format!("{name}-{:02}.png", m + 1))).unwrap();
        }
    }
    // the last page
    r.sh.replay.as_mut().unwrap().next();
    leave(r);
    out
}
fn say(v: &[Seen], kind: &dyn Fn(usize) -> String) {
    let mut step = usize::MAX;
    for (i, s) in v.iter().enumerate() {
        if s.step != step {
            step = s.step;
            println!("  -- step {} {}", step + 1, kind(step));
        }
        let mark = format!("{}{}{}", if s.told { " [only shown]" } else { "" }, if s.rough { " [may differ]" } else { "" }, if !s.placed && s.lit.is_none() { " [nothing lit]" } else if !s.placed { " [lit elsewhere]" } else { "" });
        println!("    {:>2} {}   {}{mark}\n         lit: {} {:?}", i + 1, s.order, s.text, s.at, s.lit.map(|l| [l.x as i32, l.y as i32, l.w as i32, l.h as i32]));
    }
}
/// The lesson is done by somebody who does what its cards say. Gives (done, rough ones, what did not come right).
fn by_hand(r: &mut Rig, name: &str) -> (usize, usize, Vec<String>) {
    open_replay(r);
    {
        let x = r.sh.replay.as_mut().unwrap();
        x.follow = true;
        x.turn(0)
    }
    let (mut done, mut rough, mut stuck) = (0, 0, vec![]);
    let all = r.re().moves.len();
    for _ in 0..6 * all + 10 {
        r.until(&format!("{name}: their turn"), |r| matches!(r.re().phase, Phase::Wait | Phase::End | Phase::Stand));
        (0..4).for_each(|_| r.settle());
        match r.re().phase {
            Phase::End => break,
            Phase::Stand => {
                r.sh.replay.as_mut().unwrap().next();
                r.settle();
                continue;
            }
            Phase::Wait => {}
            _ => continue,
        }
        let (m, at) = (r.re().now().unwrap().clone(), r.re().m);
        let card = r.re().card.clone().unwrap_or_default();
        let way = if m.rough { String::new() } else { hand(r, &m) };
        let t = Instant::now();
        while r.re().m == at && r.re().phase == Phase::Wait && t.elapsed() < Duration::from_secs(3) {
            r.step();
            std::thread::sleep(Duration::from_millis(2));
        }
        if r.re().m == at && r.re().phase == Phase::Wait {
            if m.rough {
                rough += 1
            } else {
                let now = r.re().copy().unwrap().engine.doc.snapshot();
                let want = m.states.clone().unwrap().1;
                let l = replay::changes::between(&now, &want);
                if let Some(d) = std::env::var_os("J47_PICTURES") {
                    r.h.save_png(Path::new(&d).join(format!("stuck-{name}-{:02}.png", at + 1))).unwrap();
                }
                stuck.push(format!("card {} “{}” ({:?}, by: {way}): {:?}", at + 1, card.order, short(&m.act), l.iter().take(4).map(|c| (&c.obj, &c.what)).collect::<Vec<_>>()));
                if r.h.ui.editing_text() || r.h.ui.any_popup() {
                    r.h.key("escape");
                    r.settle()
                }
            }
            let Rig { sh, h, .. } = r;
            h.run("click replay/replay.skip", &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
            r.settle();
        } else {
            done += 1
        }
    }
    let end = r.re().phase == Phase::End;
    if !end || *r.re().copy().unwrap().engine.doc.snapshot() != *r.app.project() {
        stuck.push(format!("it does not end where the assistant ended (end {end})"))
    }
    leave(r);
    (done, rough, stuck)
}
fn short(a: &Act) -> String {
    format!("{a:?}").chars().take(160).collect()
}
/// What a card says, with the mouse and the keyboard: also wheels, values with several numbers, lists, colours, curves, shapes. Says how.
fn hand(r: &mut Rig, m: &lesson::Move) -> String {
    use pn_ui::prelude::{Event, MouseButton, Role};
    let card = r.re().card.clone().unwrap_or_default();
    let aim = r.re().pointer().1;
    match &m.act {
        // (what is lit is pressed, where the card says so; keys are for those that it names)
        Act::Press(Some(_)) if card.order.starts_with("点“") && aim.is_some() => {
            let a = aim.unwrap();
            let what = r.h.tree().nodes.iter().rev().find(|n| n.visible.w > 0.0 && n.visible.contains(pn_base::vec2(a.cx(), a.cy())) && !n.path.starts_with("replay/") && n.command != "").map(|n| n.path.clone()).unwrap_or_default();
            click(r, a.cx(), a.cy());
            r.settle();
            format!("clicked {what}")
        }
        Act::Drag(_) | Act::Stroke(_) | Act::Draw(_) => {
            let way = r.re().way(&r.h.ui);
            if way.len() < 2 {
                return "no way is drawn".into();
            }
            let mut l = vec![format!("mouse {} {}", way[0].x, way[0].y), "wait 0.1".to_string(), format!("down {} {}", way[0].x, way[0].y)];
            for w in way.windows(2) {
                for i in 1..=12 {
                    let p = w[0] + (w[1] - w[0]) * (i as f32 / 12.0);
                    l.push(format!("mouse {} {}", p.x, p.y))
                }
            }
            let e = way.last().unwrap();
            l.push(format!("up {} {}", e.x, e.y));
            let Rig { sh, h, .. } = r;
            h.run(&l.join("\n"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
            r.settle();
            "dragged".into()
        }
        Act::Set(c) if card.numbers.contains('→') => {
            let Some(aim) = aim else { return "nothing lit".into() };
            let parts: Vec<(String, String)> = card.numbers.split(['，', '、']).flat_map(|p| p.split(", ")).filter_map(|p| p.rsplit_once('→').map(|(a, b)| (a.trim().to_string(), b.trim().to_string()))).map(|(a, b)| (a.rsplit_once(' ').map_or(String::new(), |x| x.0.trim().to_string()), b)).collect();
            let tree = r.h.tree().nodes.clone();
            let inside = |n: &pn_ui::prelude::Node| n.visible.w > 0.0 && aim.contains(pn_base::vec2(n.visible.cx(), n.visible.cy()));
            // a list
            if let Some(d) = tree.iter().find(|n| n.role == Role::Dropdown && inside(n)) {
                let want = parts.first().map(|p| p.1.clone()).unwrap_or_default();
                click(r, d.visible.cx(), d.visible.cy());
                (0..3).for_each(|_| r.settle());
                let item = r.h.tree().nodes.iter().find(|n| matches!(n.role, Role::MenuItem | Role::Row) && n.label == want && n.visible.w > 0.0).map(|n| n.visible);
                let Some(i) = item else { return format!("the list has no “{want}”") };
                click(r, i.cx(), i.cy());
                r.settle();
                return format!("list: {want}");
            }
            // a colour
            if let Some(d) = tree.iter().find(|n| n.role == Role::Color && inside(n)) {
                let want = parts.first().map(|p| p.1.clone()).unwrap_or_default();
                click(r, d.visible.cx(), d.visible.cy());
                (0..4).for_each(|_| r.settle());
                let f = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/hex") && n.visible.w > 0.0).map(|n| n.visible);
                let Some(f) = f else { return format!("no field for “{want}”") };
                click(r, f.cx(), f.cy());
                (0..2).for_each(|_| r.settle());
                if !r.h.ui.editing_text() {
                    dbl(r, f.cx(), f.cy());
                }
                r.h.event(Event::Edit(pn_ui::text::edit::EditCmd::SelectAll));
                r.h.text(&want);
                r.settle();
                r.h.key("enter");
                (0..3).for_each(|_| r.settle());
                return format!("colour typed: {want}");
            }
            // numbers: those in what is lit, or (a wheel) those below it
            let addr = c.addr(m.states.as_ref().unwrap().1.active().map(|q| &**q));
            let wheel = tree.iter().any(|n| n.role == Role::Wheel && inside(n));
            let digits = |s: &str| s.replace('−', "-").chars().filter(|c| c.is_ascii_digit() || "+-.:".contains(*c)).collect::<String>();
            let mut nums: Vec<&pn_ui::prelude::Node> = tree.iter().filter(|n| n.role == Role::Number && n.visible.w > 0.0 && (inside(n) || n.addr.starts_with(&addr) && (n.visible.cy() - aim.cy()).abs() < 160.0 && (n.visible.cx() - aim.cx()).abs() < 200.0)).collect();
            nums.sort_by_key(|n| (n.visible.y as i32 / 6, n.visible.x as i32));
            if wheel || parts.len() > 1 || nums.len() > 1 {
                let names: Vec<String> = nums.iter().map(|n| format!("{}={}[{}]", n.path.rsplit('/').next().unwrap_or(""), n.label, n.addr)).collect();
                let mut did = vec![];
                for (what, to) in &parts {
                    let k = match what.as_str() {
                        "" => None,
                        w => Some(match w {
                            "红" | "X" | "宽" | "左" => 0,
                            "绿" | "Y" | "高" | "右" => 1,
                            "蓝" | "上" => 2,
                            "整体" | "下" => 3,
                            _ => 9,
                        }),
                    };
                    let comp = |n: &&pn_ui::prelude::Node| k.is_none_or(|k| n.addr.ends_with(&format!("[{k}]")) || n.addr.ends_with(&format!(".{k}")) || n.addr.ends_with(["_r", "_g", "_b", "_a"][k.min(3)]) || n.label.ends_with(what.as_str()));
                    let n = nums.iter().find(|n| comp(n)).or(k.and_then(|k| nums.get(k)));
                    let Some(n) = n.map(|n| n.visible) else {
                        did.push(format!("{what}: no number"));
                        continue;
                    };
                    number(r, n, &digits(to));
                    did.push(format!("{what}→{to}"))
                }
                return format!("{} {did:?} of {names:?}", if wheel { "wheel" } else { "numbers" });
            }
            format!("typed {}", act(r, m))
        }
        Act::Set(c) if matches!(&c.what, replay::changes::What::Value(id) if id.starts_with("curves.")) => {
            // points as the card names them: click on the line there, drag up or down
            let Some(a) = aim else { return "nothing lit".into() };
            let pts: Vec<(f32, f32)> = card.how.split(['：', ':']).next_back().unwrap_or("").split('，').filter_map(|p| p.split_once('→')).filter_map(|(x, y)| Some((x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?))).collect();
            let area = r.h.tree().nodes.iter().find(|n| n.role == Role::Curve && n.visible.w > 0.0 && (a.contains(pn_base::vec2(n.visible.cx(), n.visible.cy())) || n.visible.contains(pn_base::vec2(a.cx(), a.cy())))).map(|n| n.visible);
            let Some(area) = area else { return "no curve there".into() };
            for (x, y) in &pts {
                let px = area.x + x / 100.0 * area.w;
                let (from, to) = (area.b() - x / 100.0 * area.h, area.b() - y / 100.0 * area.h);
                let Rig { sh, h, .. } = r;
                let mut l = vec![format!("mouse {px} {from}"), "wait 0.1".into(), format!("down {px} {from}")];
                (1..=10).for_each(|i| l.push(format!("mouse {px} {}", from + (to - from) * i as f32 / 10.0)));
                l.push(format!("up {px} {to}"));
                h.run(&l.join("\n"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
                r.settle();
            }
            format!("curve {pts:?} in {area:?}")
        }
        _ => {
            let x = act(r, m);
            let _ = MouseButton::Left;
            format!("as the builders' hand: {x}")
        }
    }
}
fn click(r: &mut Rig, x: f32, y: f32) {
    let Rig { sh, h, .. } = r;
    h.run(&format!("mouse {x} {y}\nwait 0.05\ndown {x} {y}\nup {x} {y}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
}
fn dbl(r: &mut Rig, x: f32, y: f32) {
    use pn_ui::prelude::{Event, MouseButton};
    let at = pn_base::vec2(x, y);
    let Rig { sh, h, .. } = r;
    h.run(&format!("mouse {x} {y}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
    for clicks in 1..=2 {
        r.h.event(Event::MouseDown { pos: at, button: MouseButton::Left, clicks });
        r.step();
        r.h.event(Event::MouseUp { pos: at, button: MouseButton::Left });
        r.step();
    }
    (0..2).for_each(|_| r.settle());
}
/// A number is double-clicked and typed.
fn number(r: &mut Rig, n: pn_base::Rect, text: &str) {
    use pn_ui::prelude::Event;
    dbl(r, n.cx(), n.cy());
    if !r.h.ui.editing_text() {
        return;
    }
    r.h.event(Event::Edit(pn_ui::text::edit::EditCmd::SelectAll));
    r.h.text(text);
    r.settle();
    r.h.key("enter");
    r.settle();
}
// ------------------------------------------------------------------ in their own film
/// What was there before and after the assistant's step, and is gone now or lies where neither has it.
fn spoilt(before: &pn_model::Project, want: &pn_model::Project, now: &pn_model::Project) -> Vec<String> {
    let mut out = vec![];
    for (id, w) in &want.sequences {
        let (Some(b), Some(n)) = (before.sequences.get(id), now.sequences.get(id)) else { continue };
        for c in w.tracks().flat_map(|t| &t.clips) {
            let place = |c: &pn_model::Clip| (c.start, c.dur, c.src_in);
            match (b.clip(c.id), n.clip(c.id)) {
                (Some(_), None) => out.push(format!("gone: {}", c.name)),
                (Some(b), Some(n)) if place(n) != place(c) && place(n) != place(b) => out.push(format!("elsewhere: {}", c.name)),
                _ => {}
            }
        }
        out.extend(w.tracks().filter(|t| b.track(t.id).is_some() && n.track(t.id).is_none()).map(|t| format!("gone: the track {}", w.track_label(t.id))));
    }
    out.extend(want.media.keys().filter(|m| before.media.contains_key(m) && !now.media.contains_key(m)).map(|m| format!("gone: media {m}")));
    out
}
/// Their own film is this.
fn put(r: &mut Rig, p: &pn_model::ProjectRef) {
    let v: Vec<pn_views::Obj> = r.sh.s.sel.iter().cloned().collect();
    let t = r.app.engine.playback.position();
    r.app.engine.doc.reset((**p).clone());
    r.settle();
    pn_views::host::select(&mut r.sh.s, v);
    r.sh.s.place_playhead(t, false);
    r.settle()
}
/// Who has seen the lesson does the same in their own film: pages, clips that are clicked, keys and menus, with what they had chosen there before (`had`); what else the cards say is put
/// there. Gives where it comes to something else, and what is spoilt.
fn own_film(r: &mut Rig, cards: &[Seen], had: &dyn Fn(&Rig) -> Vec<pn_views::Obj>) -> Vec<String> {
    use pn_ui::prelude::{Event, Mods};
    let mut out = vec![];
    let Some(first) = cards.iter().find_map(|c| c.states.as_ref()).map(|s| s.0.clone()) else { return out };
    put(r, &first);
    r.sh.s.page = Page::Edit;
    r.settle();
    let v = had(r);
    pn_views::host::select(&mut r.sh.s, v);
    r.settle();
    let mut before = first;
    for (i, c) in cards.iter().enumerate() {
        if c.told || c.rough {
            if let Some((_, b)) = &c.states {
                put(r, b);
                before = b.clone();
                r.settle()
            }
            continue;
        }
        match &c.act {
            Act::Page(p) => {
                r.h.event(Event::Command(format!("page.{}", p.id())));
                r.settle()
            }
            Act::Choose(o) => {
                // (a click)
                pn_views::host::select(&mut r.sh.s, vec![o.clone()]);
                r.settle()
            }
            Act::Also(l) => {
                let mut v: Vec<pn_views::Obj> = r.sh.s.sel.iter().cloned().collect();
                v.extend(l.iter().cloned());
                pn_views::host::select(&mut r.sh.s, v);
                r.settle()
            }
            Act::Playhead(t) => {
                r.sh.s.place_playhead(*t, false);
                r.settle()
            }
            Act::Press(Some(id)) if c.leads || ["cut.", "object.", "range.", "mark.", "trim.", "transition.", "marker.", "fade.", "gap.", "clip.", "crop.", "pan.", "ramp.", "track."].iter().any(|p| id.starts_with(p)) => {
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
                (0..3).for_each(|_| r.settle());
                let now = r.app.engine.doc.snapshot();
                if let Some((_, want)) = &c.states {
                    if !lesson::alike(&now, want) {
                        let l = replay::changes::between(&now, want);
                        out.push(format!("card {} “{}” with {:?} chosen: {:?}; spoilt: {:?}", i + 1, c.order, r.sh.s.sel.iter().take(3).collect::<Vec<_>>(), l.iter().take(4).map(|c| (&c.obj, &c.what)).collect::<Vec<_>>(), spoilt(&before, want, &now)));
                        put(r, want);
                        r.settle()
                    }
                    before = want.clone()
                }
            }
            _ => {
                if let Some((_, b)) = &c.states {
                    put(r, b);
                    before = b.clone();
                    r.settle()
                }
            }
        }
    }
    out
}
fn wishes(which: impl Fn(&str) -> bool) -> (usize, Vec<String>) {
    let Some(kit) = kit() else {
        println!("no media/kit: nothing to try it on");
        return (0, vec![]);
    };
    let pictures = std::env::var_os("J47_PICTURES").map(PathBuf::from);
    if let Some(d) = &pictures {
        std::fs::create_dir_all(d).unwrap();
    }
    let (mut n, mut bad) = (0, vec![]);
    // (steps that are taught and come right by hand, taught and do not, by their place, shown only)
    let mut sum = [0usize; 4];
    for (name, asked, wish) in WISHES.iter().filter(|w| which(w.0)) {
        let t = Instant::now();
        let mut r = Rig::film(&kit, Lang::Zh);
        wish(&mut r);
        for w in r.wrong.borrow().iter() {
            println!("!! {name}: a call that is none: {w}")
        }
        if !r.app.activity.log().iter().any(|o| o.changed()) {
            println!("== {name} ({asked}): nothing was changed");
            continue;
        }
        n += 1;
        let cards = walk(&mut r, name, asked, pictures.as_deref());
        println!("== {name} ({asked})   [{:.1} s]", t.elapsed().as_secs_f32());
        say(&cards, &|_| String::new());
        let (done, rough, stuck) = by_hand(&mut r, name);
        println!("  by hand: {done} done, {rough} may differ, {} stuck", stuck.len());
        for s in &stuck {
            println!("  !! stuck: {s}");
            bad.push(format!("{name}: {s}"))
        }
        let mut steps: Vec<usize> = cards.iter().map(|c| c.step).collect();
        steps.dedup();
        for k in steps {
            let l: Vec<&Seen> = cards.iter().filter(|c| c.step == k).collect();
            if l.iter().any(|c| c.order.starts_with("未完成") || c.text.contains("无法演示")) {
                continue;
            }
            let first = cards.iter().position(|c| c.step == k).unwrap();
            let hit = |s: &String| s.strip_prefix("card ").and_then(|s| s.split(' ').next()).and_then(|s| s.parse::<usize>().ok()).is_some_and(|i| (first + 1..=first + l.len()).contains(&i));
            sum[if l.iter().any(|c| c.told || c.act == Act::Whole) { 3 } else if l.iter().any(|c| c.rough) { 2 } else if stuck.iter().any(hit) { 1 } else { 0 }] += 1;
        }
        let end = r.app.engine.doc.snapshot();
        let own = own_film(&mut r, &cards, &|r| r.app.project().active().and_then(|q| q.video[0].clips.last().map(|c| vec![pn_views::Obj::Clip(c.id)])).unwrap_or_default());
        for s in &own {
            println!("  !! own film: {s}");
            bad.push(format!("{name}: own film: {s}"))
        }
        let _ = &end;
    }
    println!("steps: {} taught and come right by hand, {} taught and do not, {} by their place, {} shown only", sum[0], sum[1], sum[2], sum[3]);
    (n, bad)
}
#[test]
#[ignore = "a tool: everything that is tried, to be read"]
fn all_of_them() {
    let only = std::env::var("J47").ok();
    let (n, bad) = wishes(|n| only.as_ref().is_none_or(|o| o.split(',').any(|o| o == n)));
    println!("{n} wishes\n{}", bad.join("\n"));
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
        Act::Carry(_) | Act::Edge(_) | Act::Ripple(_) | Act::Roll(_) | Act::Insert(_) | Act::Drop(..) => drag(r, ""),
        Act::Slip(_) => drag(r, "y"),
        Act::Slide(_) => drag(r, "u"),
        Act::Range(_) => drag(r, "shift+x"),
        // (where a field is open already it is written into)
        Act::Type(_, text, _) if r.h.ui.editing_text() => {
            r.h.event(Event::Edit(pn_ui::text::edit::EditCmd::SelectAll));
            r.h.text(text);
            r.settle();
            // (a title is written in the picture until Esc; a line is over with Return)
            let title = r.re().card.as_ref().is_some_and(|c| !c.how.is_empty());
            r.h.key(if title { "escape" } else { "enter" });
            r.settle();
            true
        }
        // (a number is double-clicked and typed; a switch is clicked)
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
            let (x, y) = (own.cx(), own.cy());
            let at = pn_base::vec2(x, y);
            let Some(text) = text.filter(|t: &String| t.chars().any(|c| c.is_alphanumeric())) else { return card.numbers.is_empty() && card.how.is_empty() && click(r, x, y) };
            for clicks in 1..=2 {
                run(r, &format!("mouse {x} {y}"));
                r.h.event(Event::MouseDown { pos: at, button: pn_ui::prelude::MouseButton::Left, clicks });
                r.step();
                r.h.event(Event::MouseUp { pos: at, button: pn_ui::prelude::MouseButton::Left });
                r.step();
            }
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
#[test]
#[ignore = "a tool"]
fn look_closer() {
    let Some(kit) = kit() else { return };
    // effects, in the person's own window: the fourth clip is chosen, the playhead is in the first
    for (what, key) in [("高斯模糊", "fx:gaussian_blur"), ("均衡器", "afx:eq")] {
        let mut r = Rig::film(&kit, Lang::Zh);
        narrated(&mut r);
        (0..4).for_each(|_| r.settle());
        let s = seq(&r);
        let n = if key.starts_with("afx") { s.audio[1].clips[0].id } else { s.video[0].clips[3].id };
        r.sh.s.place_playhead(pn_base::Time::from_secs(1.0), false);
        r.settle();
        let at = r.h.tree().nodes.iter().find(|x| x.addr == format!("clip:{n}") && x.path.contains("/timeline/tracks/")).map(|x| x.visible).unwrap();
        click(&mut r, at.x + 100.0, at.y + 6.0);
        r.settle();
        let tab = r.h.tree().nodes.iter().find(|x| x.path.ends_with("browser/tabs/effects")).map(|x| x.visible).unwrap();
        click(&mut r, tab.cx(), tab.cy());
        (0..4).for_each(|_| r.settle());
        let f = r.h.tree().nodes.iter().find(|x| x.path.contains("/browser/effects") && x.path.ends_with("search")).map(|x| x.visible).unwrap();
        click(&mut r, f.cx(), f.cy());
        r.h.text(what);
        (0..6).for_each(|_| r.settle());
        println!("{what}: chosen {:?}", r.sh.s.sel.iter().collect::<Vec<_>>());
        let Some(e) = r.h.tree().nodes.iter().find(|x| x.addr == key && x.visible.w > 0.0).map(|x| x.visible) else { continue };
        dbl(&mut r, e.x + 60.0, e.cy());
        (0..6).for_each(|_| r.settle());
        println!("  then chosen {:?}", r.sh.s.sel.iter().collect::<Vec<_>>());
        let s = seq(&r);
        for t in s.video.iter().chain(&s.audio) {
            t.clips.iter().filter(|c| !c.afx.is_empty() || !c.fx.is_empty()).for_each(|c| println!("  wanted on {n}; it is on {} {} {}", s.track_label(t.id), c.id, c.name));
        }
    }
}
#[test]
#[ignore = "a tool"]
fn wheel_numbers() {
    let Some(kit) = kit() else { return };
    let mut r = Rig::film(&kit, Lang::Zh);
    r.did("param_set", json!({"target": format!("node:{}/1", r.clip(0)), "values": {"lift": [-0.02, 0.005, 0.03, 0.0], "gain": [1.12, 1.0, 0.86, 1.0]}}));
    walk(&mut r, "w", "", None);
    open_replay(&mut r);
    r.sh.replay.as_mut().unwrap().follow = true;
    r.sh.replay.as_mut().unwrap().turn(2);
    r.until("wait", |r| r.re().phase == Phase::Wait);
    (0..4).for_each(|_| r.settle());
    let a = r.re().pointer().1.unwrap();
    for x in r.h.tree().nodes.iter().filter(|x| x.visible.w > 0.0 && (x.visible.cx() - a.cx()).abs() < 100.0 && (x.visible.cy() - a.cy()).abs() < 130.0) {
        println!("  {} {:?} [{}] {} {:?}", x.path, x.role, x.label, x.addr, x.visible);
    }
    println!("{a:?} {:?}", r.re().card);
    // dragged as it says: the dot, towards red
    let Rig { sh, h, .. } = &mut r;
    h.run(&format!("mouse {x} {y}\nwait 0.1\ndown {x} {y}\nmouse {x2} {y2}\nmouse {x3} {y3}\nup {x3} {y3}\nwait 0.3", x = a.cx(), y = a.cy(), x2 = a.cx() - 5.0, y2 = a.cy() - 5.0, x3 = a.cx() - 10.0, y3 = a.cy() - 4.0), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
    (0..4).for_each(|_| r.settle());
    println!("{:?} {:?}", r.re().card, r.re().phase);
    r.h.save_png("../../target/scratch/judge47b/pics/wheel-wait.png").unwrap();
}
/// An album of three photos.
fn album() -> Option<Rig> {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/photos");
    let files: Vec<PathBuf> = ["7823.dng", "6886.nef", "4264.dng"].iter().map(|f| d.join(f)).collect();
    if !files.iter().all(|f| f.exists()) {
        return None;
    }
    set_thread_lang(Some(Lang::Zh));
    let app = App::new(pn_engine::Engine::new());
    let mut r = Rig { c: TestClient::with(&server(&app), Setup::modern().name("claude")), sh: Shell::new(app.clone()), h: Headless::new(1440.0, 900.0, 1.0), app, wrong: Default::default() };
    r.h.platform().inset = 84.0;
    r.person("project", json!({"op": "new", "name": "照片", "discard": true}));
    let o = r.person("media_import", json!({"paths": files}));
    let ids: Vec<String> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap().to_string()).collect();
    r.person("photo", json!({"op": "album", "name": "旅行", "ids": ids, "plain": true}));
    r.sh.s.page = Page::Photo;
    r.settle();
    Some(r)
}
const PHOTOS: &[Wish] = &[
    ("ph_light", "第一张亮一点，高光压一压", |r| {
        r.did("photo", json!({"op": "edit", "ids": [r.at(0)], "values": {"exposure": 0.5, "highlights": -40, "shadows": 25}}));
    }),
    ("ph_colour", "第二张暖一点，鲜艳一点", |r| {
        r.did("photo", json!({"op": "edit", "ids": [r.at(1)], "values": {"temp": 30, "saturation": 20}}));
    }),
    ("ph_crop", "裁成 1:1，转正 2 度", |r| {
        r.did("photo", json!({"op": "edit", "ids": [r.at(0)], "values": {"straighten": 2.0}}));
        r.did("photo", json!({"op": "edit", "ids": [r.at(0)], "values": {"aspect": "1:1"}}));
    }),
    ("ph_bw", "第三张变黑白", |r| {
        r.did("photo", json!({"op": "edit", "ids": [r.at(2)], "values": {"black_and_white": 100}}));
    }),
    ("ph_detail", "清晰一点，加点暗角", |r| {
        r.did("photo", json!({"op": "edit", "ids": [r.at(0)], "values": {"clarity": 30, "vignette": -30, "sharpening": 50}}));
    }),
    ("ph_radial", "把中间圈出来提亮", |r| {
        r.did("photo", json!({"op": "mask", "ids": [r.at(0)], "part": "radial", "points": [[0.5, 0.5], [0.7, 0.75]], "values": {"exposure": 0.7}}));
    }),
    ("ph_linear", "上面压暗", |r| {
        r.did("photo", json!({"op": "mask", "ids": [r.at(0)], "part": "linear", "points": [[0.5, 0.05], [0.5, 0.5]], "values": {"exposure": -0.8}}));
    }),
    ("ph_brush", "这一条涂亮", |r| {
        r.did("photo", json!({"op": "mask", "ids": [r.at(0)], "part": "brush", "points": [[0.3, 0.6], [0.5, 0.65], [0.7, 0.6]], "radius": 0.05, "values": {"exposure": 0.6}}));
    }),
    ("ph_heal", "这个脏点去掉", |r| {
        r.did("photo", json!({"op": "repair", "ids": [r.at(0)], "how": "heal", "points": [[0.4, 0.4]], "radius": 0.02}));
    }),
    ("ph_same", "第一张的调整用到后面两张", |r| {
        r.person("photo", json!({"op": "edit", "ids": [r.at(0)], "values": {"exposure": 0.5, "temp": 30}}));
        r.did("photo", json!({"op": "paste", "from": r.at(0), "ids": [r.at(1), r.at(2)]}));
    }),
    ("ph_stars", "第一张五星", |r| {
        r.did("photo", json!({"op": "tag", "ids": [r.at(0)], "rating": 5}));
    }),
    ("ph_out", "第二张不要了", |r| {
        r.did("photo", json!({"op": "album", "album": "旅行", "take_out": true, "ids": [r.at(1)]}));
    }),
    ("ph_reset", "第一张恢复原样", |r| {
        r.person("photo", json!({"op": "edit", "ids": [r.at(0)], "values": {"exposure": 0.5, "temp": 30}}));
        r.did("photo", json!({"op": "reset", "ids": [r.at(0)]}));
    }),
    ("ph_two", "三张都亮一点", |r| {
        r.did("photo", json!({"op": "edit", "ids": [r.at(0), r.at(1), r.at(2)], "values": {"exposure": 0.3}}));
    }),
    ("ph_hsl", "红色再鲜艳一点", |r| {
        r.did("photo", json!({"op": "edit", "ids": [r.at(0)], "values": {"red_saturation": 40, "blue_luminance": -20}}));
    }),
];
#[test]
#[ignore = "a tool: photos"]
fn all_photos() {
    let only = std::env::var("J47").ok();
    let pictures = std::env::var_os("J47_PICTURES").map(PathBuf::from);
    for (name, asked, wish) in PHOTOS.iter().filter(|w| only.as_ref().is_none_or(|o| o.split(',').any(|o| o == w.0))) {
        let Some(mut r) = album() else { return println!("no media/photos") };
        wish(&mut r);
        for w in r.wrong.borrow().iter() {
            println!("!! {name}: a call that is none: {w}")
        }
        if !r.app.activity.log().iter().any(|o| o.changed()) {
            println!("== {name} ({asked}): nothing was changed");
            continue;
        }
        let cards = walk(&mut r, name, asked, pictures.as_deref());
        println!("== {name} ({asked})");
        say(&cards, &|_| String::new());
        let (done, rough, stuck) = by_hand(&mut r, name);
        println!("  by hand: {done} done, {rough} may differ, {} stuck", stuck.len());
        stuck.iter().for_each(|s| println!("  !! stuck: {s}"));
    }
}
/// A day's work: forty calls of many kinds in a film of a hundred and twenty shots.
#[test]
#[ignore = "a tool"]
fn a_long_run() {
    let Some(kit) = kit() else { return };
    for shots in [0usize, 60, 120, 400] {
        let mut r = Rig::film(&kit, Lang::Zh);
        for i in 0..shots {
            let m = r.media(["CLIP0001", "DSC_2103", "CLIP0002", "C0013"][i % 4]);
            r.person("place", json!({"source": {"media": m, "in": 0.2 + (i % 7) as f64 * 0.12, "duration": 1.6}, "mode": "append"}));
        }
        if shots == 0 {
            for i in 0..20 {
                let m = r.media(["CLIP0001", "DSC_2103", "CLIP0002", "C0013"][i % 4]);
                r.person("place", json!({"source": {"media": m, "in": 0.2 + (i % 7) as f64 * 0.12, "duration": 1.6}, "mode": "append"}));
            }
        }
        for k in 0..3usize {
            let b = 2 + k * 5;
            r.did("edit", json!({"op": "ripple_delete", "clips": [r.at(b)]}));
            r.did("trim", json!({"op": "ripple", "clip": r.at(b + 1), "edge": "tail", "delta": "-10f"}));
            r.did("param_set", json!({"target": r.at(b), "values": {"opacity": 60 + k}}));
            r.did("edit", json!({"op": "split", "at": start(&r, b + 2) + 0.8}));
            r.did("title", json!({"op": "add", "text": format!("第{k}天"), "at": start(&r, b), "dur": 1.2}));
            r.did("transition", json!({"op": "set", "edits": [format!("{}.head", r.at(b + 1))], "type": "cross_dissolve", "dur": "8f"}));
            r.did("edit", json!({"op": "move", "clips": [r.at(b + 2)], "to": start(&r, b), "mode": "insert"}));
            r.did("fade", json!({"op": "set", "clips": [r.at(b)], "in": "6f"}));
            r.did("edit", json!({"op": "extract", "from": start(&r, b) + 0.4, "to": start(&r, b + 2) + 0.4}));
            r.did("param_set", json!({"target": format!("node:{}/1", r.clip(b)), "values": {"exposure": 0.2}}));
            r.did("speed", json!({"op": "set", "clips": [r.at(b + 3)], "speed": 0.5}));
            r.did("fx", json!({"op": "add", "target": r.at(b), "type": "gaussian_blur"}));
            r.did("marker", json!({"op": "add", "at": start(&r, b), "name": format!("{k}")}));
        }
        let wrong = r.wrong.borrow().len();
        replay::show(&r.sh.s, "", None);
        // the longest that the window stands still
        let (t, mut most) = (Instant::now(), 0f32);
        while !(r.sh.replay.as_ref().is_some_and(|x| x.inner.is_some()) && r.h.ui.in_world()) {
            let f = Instant::now();
            r.step();
            most = most.max(f.elapsed().as_secs_f32());
            std::thread::sleep(Duration::from_millis(1));
            assert!(t.elapsed() < Duration::from_secs(120))
        }
        let x = r.re();
        let of = |i: usize| {
            let m: Vec<_> = x.moves.iter().filter(|m| m.step == i).collect();
            if m.iter().any(|m| m.told || m.act == Act::Whole) || m.is_empty() { "shown" } else if m.iter().any(|m| m.rough) { "rough" } else { "taught" }
        };
        let l: Vec<&str> = (0..x.steps.len()).map(of).collect();
        let count = |w: &str| l.iter().filter(|x| **x == w).count();
        println!("{shots} more shots ({wrong} calls wrong): {} steps: {} taught, {} by their place, {} shown only; it opened after {:.2} s, the window stood still for {most:.2} s", l.len(), count("taught"), count("rough"), count("shown"), t.elapsed().as_secs_f32());
        println!("   {:?}", (0..x.steps.len()).filter(|i| of(*i) != "taught").map(|i| format!("{} {} {}", i + 1, x.steps[i].tool, x.steps[i].op)).collect::<Vec<_>>());
        leave(&mut r);
    }
}
