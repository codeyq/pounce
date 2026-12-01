//! What the tests of operations that were read for what they use (uses.rs) have in common.
#![allow(dead_code)]
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub fn run(app: &App, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:alice", ..Ctx::none() }, tool, a)).map(|o| o.json)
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
        let before = app.project();
        match run(app, tool, a.clone()) {
            Ok(o) => self.0.push(format!("{tool} {a} was done: {}", o.to_string().chars().take(200).collect::<String>())),
            Err(e) => {
                let e = format!("{e:#}");
                self.0.extend(words.iter().filter(|w| !e.contains(**w)).map(|w| format!("{tool} {a}: no '{w}' in: {e}")))
            }
        }
        if *app.project() != *before {
            while app.project() != before && app.engine.doc.undo() {}
            if !self.0.last().is_some_and(|l| l.contains("was done")) {
                self.0.push(format!("{tool} {a}: refused, and something changed"))
            }
        }
    }
    pub fn is(&mut self, what: &str, got: impl std::fmt::Debug + PartialEq, want: impl std::fmt::Debug, same: bool) {
        if !same {
            self.0.push(format!("{what}: {got:?}, not {want:?}"))
        }
    }
    pub fn end(self) {
        assert!(self.0.is_empty(), "{}: {:#?}", self.0.len(), self.0)
    }
}
#[macro_export]
macro_rules! is {
    ($w:expr, $what:expr, $got:expr, $want:expr) => {{
        let (g, w) = ($got, $want);
        let same = g == w;
        $w.is(&$what, g, w, same)
    }};
}
pub fn put(d: &Path, n: &str, s: &[u8]) -> PathBuf {
    let f = d.join(n);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, s).unwrap();
    f
}
/// 48 kHz stereo, a tone.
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
    // each name another picture
    let mut i = pn_media::Image { w: 64, h: 36, px: vec![[0.2, 0.4, n.bytes().map(|b| b as u32).sum::<u32>() as f32 % 97.0 / 97.0, 1.0]; 64 * 36], color_space: "srgb".into() };
    (0..36).for_each(|y| (0..32).for_each(|x| i.px[y * 64 + x] = [0.8, 0.3, 0.1, 1.0]));
    put(d, n, &pn_media::encode_image(&i, pn_media::ImageFormat::Png8, 1.0).unwrap())
}
/// A still (0 to 4 s) and another (6 to 8 s) on V1, a tone on A1, a title on V2.
pub struct Film {
    pub app: Arc<App>,
    pub dir: PathBuf,
    pub v: String,
    pub w: String,
    pub s: String,
    pub still: String,
    pub other: String,
    pub tone: String,
    _home: Home,
}
impl Drop for Film {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
pub fn film(n: &str) -> Film {
    let _home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-reads-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let (tone, still, other) = (wav(&dir, "in/tone.wav", 8), png(&dir, "in/still.png"), png(&dir, "in/other.png"));
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "new", "name": "film", "rate": "25", "discard": true}));
    ok(&app, "timeline", json!({"op": "create", "name": "one", "rate": "25", "size": [128, 72], "video_tracks": 3, "audio_tracks": 2}));
    let m = ok(&app, "media_import", json!({"paths": [tone, still, other]}));
    let of = |x: &str| m["imported"].as_array().unwrap().iter().find(|i| i["name"].as_str().unwrap().contains(x)).unwrap()["id"].as_str().unwrap().to_string();
    let pic = |m: String, at: i64, d: i64| ok(&app, "place", json!({"source": {"media": m, "duration": d}, "mode": "overwrite", "at": at, "track": "V1"}))["video"][0].as_str().unwrap().to_string();
    let (v, w) = (pic(of("still"), 0, 4), pic(of("other"), 6, 2));
    let s = ok(&app, "place", json!({"source": {"media": of("tone"), "in": 1, "out": 4}, "mode": "overwrite", "at": 0, "audio_track": "A1"}))["audio"][0].as_str().unwrap().to_string();
    ok(&app, "title", json!({"op": "add", "text": "t", "at": 1, "dur": 2, "track": "V2"}));
    Film { v, w, s, still: of("still"), other: of("other"), tone: of("tone"), app, dir, _home }
}
