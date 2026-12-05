//! What the tests of operations that were read one by one have together: calls as an agent, everything that is wrong at once, and a small film.
#![allow(dead_code)]
use pn_base::*;
pub use pn_commands::{App, Ctx};
use pn_engine::Engine;
pub use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub fn run_as(app: &App, actor: &'static str, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json)
}
pub fn run(app: &App, tool: &str, a: Value) -> Result<Value> {
    run_as(app, "agent:alice", tool, a)
}
pub fn ok(app: &App, tool: &str, a: Value) -> Value {
    run(app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// Everything that is wrong at once, so that one run shows all of it.
#[derive(Default)]
pub struct Wrong(pub Vec<String>);
impl Wrong {
    /// Refused with these words, and nothing changed.
    pub fn no(&mut self, app: &App, tool: &str, a: Value, words: &[&str]) {
        let (rev, p) = (app.engine.doc.revision(), app.project());
        match run(app, tool, a.clone()) {
            Ok(o) => {
                self.0.push(format!("{tool} {a} was done: {}", o.to_string().chars().take(220).collect::<String>()));
                // what was done wrongly is not in the way of the next
                if app.project() != p {
                    app.engine.doc.undo();
                }
            }
            Err(e) => {
                let e = format!("{e:#}");
                self.0.extend(words.iter().filter(|w| !e.contains(**w)).map(|w| format!("{tool} {a}: no '{w}' in: {e}")));
                if app.engine.doc.revision() != rev {
                    self.0.push(format!("{tool} {a}: refused, and something changed"))
                }
            }
        }
    }
    /// Done, and the answer has these words.
    pub fn says(&mut self, app: &App, tool: &str, a: Value, words: &[&str]) -> Value {
        match run(app, tool, a.clone()) {
            Ok(o) => {
                let t = o.to_string();
                self.0.extend(words.iter().filter(|w| !t.contains(**w)).map(|w| format!("{tool} {a}: no '{w}' in {}", t.chars().take(300).collect::<String>())));
                o
            }
            Err(e) => {
                self.0.push(format!("{tool} {a}: {e:#}"));
                Value::Null
            }
        }
    }
    /// A rehearsal says what is done, and does nothing.
    pub fn rehearsed(&mut self, app: &App, tool: &str, a: Value) -> Value {
        let (rev, p) = (app.engine.doc.revision(), app.project());
        let mut dry = a.clone();
        dry["dry_run"] = json!(true);
        let d = run(app, tool, dry);
        if app.engine.doc.revision() != rev || app.project() != p {
            self.0.push(format!("{tool} {a}: the rehearsal did something"))
        }
        let r = run(app, tool, a.clone());
        match (&d, &r) {
            (Ok(d), Ok(r)) if d["diff"] == r["diff"] => {}
            (Ok(d), Ok(r)) => self.0.push(format!("{tool} {a}: rehearsed {} and done {}", d["diff"], r["diff"])),
            (Err(d), Err(_)) => self.0.push(format!("{tool} {a}: {d:#}")),
            (d, r) => self.0.push(format!("{tool} {a}: rehearsed {:?} and done {:?}", d.as_ref().map(|_| ()), r.as_ref().map(|_| ()))),
        }
        r.unwrap_or(Value::Null)
    }
    pub fn check(&mut self, what: bool, text: String) {
        if !what {
            self.0.push(text)
        }
    }
    pub fn end(self) {
        assert!(self.0.is_empty(), "{}: {:#?}", self.0.len(), self.0)
    }
}
pub fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-reads-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
pub fn put(d: &Path, n: &str, s: &[u8]) -> PathBuf {
    let f = d.join(n);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, s).unwrap();
    f
}
pub fn wav(d: &Path, n: &str, secs: usize) -> PathBuf {
    let pcm: Vec<u8> = (0..48000 * secs).flat_map(|i| { let x = ((i as f32 * 0.05).sin() * 9000.0) as i16; [x, x] }).flat_map(i16::to_le_bytes).collect();
    let mut b = b"RIFF".to_vec();
    b.extend((36 + pcm.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    b.extend(48000u32.to_le_bytes());
    b.extend((48000u32 * 4).to_le_bytes());
    b.extend(b"\x04\0\x10\0data");
    b.extend((pcm.len() as u32).to_le_bytes());
    b.extend(pcm);
    put(d, n, &b)
}
pub fn png(d: &Path, n: &str) -> PathBuf {
    let mut i = pn_media::Image { w: 64, h: 36, px: vec![[0.2, 0.4, 0.6, 1.0]; 64 * 36], color_space: "srgb".into() };
    (0..36).for_each(|y| (0..32).for_each(|x| i.px[y * 64 + x] = [0.8, 0.3, 0.1, 1.0]));
    put(d, n, &pn_media::encode_image(&i, pn_media::ImageFormat::Png8, 1.0).unwrap())
}
/// A still and its length on V1, a tone on A1, a title on V2, a generator on V3, a subtitle; what is linked is the still and the tone.
pub struct Film {
    pub app: Arc<App>,
    pub dir: PathBuf,
    pub v: String,
    pub s: String,
    pub title: String,
    pub solid: String,
    pub sub: String,
    _home: Home,
}
impl Drop for Film {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
pub fn film(n: &str) -> Film {
    let _home = Home::new();
    let dir = dir(n);
    let (tone, still) = (wav(&dir, "in/tone.wav", 4), png(&dir, "in/still.png"));
    let app = App::new(Engine::new());
    // (what is asked here is not whether the person lets an agent record: b_listen)
    app.allow("record").unwrap();
    ok(&app, "project", json!({"op": "new", "name": "film", "rate": "25", "discard": true}));
    ok(&app, "timeline", json!({"op": "create", "name": "one", "rate": "25", "size": [128, 72], "video_tracks": 3, "audio_tracks": 2}));
    let m = ok(&app, "media_import", json!({"paths": [tone, still]}));
    let of = |x: &str| m["imported"].as_array().unwrap().iter().find(|i| i["name"].as_str().unwrap().contains(x)).unwrap()["id"].as_str().unwrap().to_string();
    let v = ok(&app, "place", json!({"source": {"media": of("still"), "duration": 4}, "mode": "overwrite", "at": 0, "track": "V1"}))["video"][0].as_str().unwrap().to_string();
    let s = ok(&app, "place", json!({"source": {"media": of("tone")}, "mode": "overwrite", "at": 0, "audio_track": "A1"}))["audio"][0].as_str().unwrap().to_string();
    let title = ok(&app, "title", json!({"op": "add", "text": "t", "at": 1, "dur": 2, "track": "V2"}))["clip"].as_str().unwrap().to_string();
    let solid = ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 2}, "mode": "overwrite", "at": 1, "track": "V3"}))["video"][0].as_str().unwrap().to_string();
    let sub = ok(&app, "subtitle", json!({"op": "add", "text": "one", "at": 0, "dur": 2}))["clip"].as_str().unwrap_or("").to_string();
    Film { app, dir, v, s, title, solid, sub, _home }
}
