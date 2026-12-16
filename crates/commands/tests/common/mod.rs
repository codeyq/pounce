//! A small real project for tests of everything that moves projects around: two movies, a LUT, a still, a title, grades. Fixtures are made once
//! with software encoders.
#![allow(dead_code)]
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_render::RenderOpts;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
pub mod waits;

pub fn scratch(name: &str) -> PathBuf {
    let of_all = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/exchange");
    static SWEPT: std::sync::Once = std::sync::Once::new();
    SWEPT.call_once(|| swept(&of_all));
    let d = of_all.join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
/// Folders of processes that ended more than an hour ago go away: some suites left gigabytes.
fn swept(of_all: &Path) {
    for e in std::fs::read_dir(of_all).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let pid = name.rsplit_once('-').and_then(|x| x.1.parse::<i32>().ok());
        let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|t| t.as_secs() > 3600));
        if old && pid.is_some_and(|p| !sys::process_alive(p)) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}
pub fn fixture(name: &str, args: &[&str]) -> Option<PathBuf> {
    static L: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _once = L.lock().unwrap_or_else(|e| e.into_inner());
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/exchange/fixtures");
    std::fs::create_dir_all(&d).unwrap();
    let p = d.canonicalize().unwrap().join(name);
    if !p.exists() {
        let tmp = p.with_file_name(format!("tmp-{}-{name}", std::process::id()));
        let ok = Command::new("ffmpeg")
            .args(["-v", "error", "-y"])
            .args(args)
            .args(["-threads", "4"])
            .arg(&tmp)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            skips::missing("ffmpeg");
        }
        ok.then(|| std::fs::rename(&tmp, &p).ok())??;
    }
    Some(p)
}
pub fn movie() -> Option<PathBuf> {
    fixture(
        "a.mov",
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=25,trim=end_frame=250",
            "-f",
            "lavfi",
            "-i",
            "sine=440:d=10:r=48000",
            "-c:v",
            "prores_ks",
            "-profile:v",
            "1",
            "-c:a",
            "pcm_s16le",
            "-timecode",
            "01:00:00:00",
            "-shortest",
        ],
    )
}
pub fn movie2() -> Option<PathBuf> {
    fixture(
        "b.mp4",
        &[
            "-f",
            "lavfi",
            "-i",
            "mandelbrot=size=320x180:rate=25,trim=end_frame=200,format=yuv420p",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-g",
            "25",
            "-bf",
            "2",
            "-metadata",
            "location=+39.9042+116.4074/",
            "-metadata",
            "artist=Somebody",
        ],
    )
}
pub struct Kit {
    pub app: Arc<App>,
    pub dir: PathBuf,
}
impl Kit {
    pub fn run(&self, tool: &str, a: Value) -> Result<Value> {
        self.run_as(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)
    }
    pub fn run_as(&self, c: &Ctx, tool: &str, a: Value) -> Result<Value> {
        pn_gpu::autorelease(|| self.app.call(c, tool, a)).map(|o| o.json)
    }
    pub fn ok(&self, tool: &str, a: Value) -> Value {
        self.run(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    pub fn no(&self, tool: &str, a: Value) -> String {
        match self.run(tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} was accepted: {o}"),
            Err(e) => format!("{e:#}"),
        }
    }
    pub fn p(&self) -> ProjectRef {
        self.app.project()
    }
    /// The pictures of the active timeline at these frames.
    pub fn pictures(&self, frames: &[i64]) -> Vec<Vec<u8>> {
        let p = self.p();
        let s = p.active().unwrap().clone();
        let one = |f: &i64| {
            pn_gpu::autorelease(|| {
                let i = self.app.engine.render_frame(&s, s.rate.from_frame(*f), &RenderOpts::new(s.width, s.height)).unwrap();
                i.px.iter().flatten().flat_map(|x| x.to_bits().to_ne_bytes()).collect()
            })
        };
        frames.iter().map(one).collect()
    }
}
/// The cells of a list in comma separated text (RFC 4180), read by itself.
#[allow(dead_code)]
pub fn csv(text: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut quoted) = (vec![], vec![], String::new(), false);
    let mut it = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = it.next() {
        match (c, quoted) {
            ('"', true) if it.peek() == Some(&'"') => {
                it.next();
                cell.push('"')
            }
            ('"', _) => quoted = !quoted,
            (',', false) => row.push(std::mem::take(&mut cell)),
            ('\r', false) => {}
            ('\n', false) => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row))
            }
            (c, _) => cell.push(c),
        }
    }
    rows
}
pub fn empty(name: &str) -> Kit {
    Kit { app: App::new(Engine::new()), dir: scratch(name) }
}
/// The project "Film" in its own folder: media, LUT and still beside it. None without ffmpeg.
pub fn film(name: &str) -> Option<Kit> {
    film_of(name, &movie()?, &movie2()?)
}
/// The same steps with other recordings.
pub fn film_of(name: &str, first: &Path, second: &Path) -> Option<Kit> {
    let k = empty(name);
    let src = k.dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    let (a, b) = (src.join("A001.mov"), src.join("B001.mp4"));
    std::fs::copy(first, &a).unwrap();
    std::fs::copy(second, &b).unwrap();
    std::fs::write(src.join("A001.xml"), "<sidecar/>").unwrap();
    let lut = src.join("warm.cube");
    std::fs::write(&lut, "LUT_3D_SIZE 2\n0.1 0 0\n1 0.1 0\n0.1 0.9 0\n1 0.9 0\n0 0 0.8\n1 0 0.8\n0 0.9 0.8\n1 1 0.8\n").unwrap();
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180]}));
    let r = k.ok("media_import", json!({"paths": [a, b]}));
    let ids: Vec<String> = r["imported"].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(ids.len(), 2, "{r}");
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
    k.ok("place", json!({"source": {"media": ids[0], "in": "100f", "duration": "50f"}, "mode": "append"}));
    k.ok("place", json!({"source": {"media": ids[1], "in": "60f", "duration": "50f"}, "mode": "append"}));
    k.ok("transition", json!({"op": "set", "clips": ["track:V1 and from:2.0"], "edge": "head", "type": "cross_dissolve", "dur": "10f"}));
    k.ok("title", json!({"op": "add", "text": "Film", "at": "10f", "dur": "20f", "values": {"font": "Menlo"}}));
    let first = k.p().active().unwrap().video[0].clips[0].id;
    k.ok("grade", json!({"op": "look", "clips": [format!("clip:{first}")], "lut": lut}));
    k.ok("lut", json!({"op": "apply", "clips": [format!("clip:{first}")], "lut": lut}));
    k.ok("still", json!({"op": "grab", "clip": format!("clip:{first}"), "name": "one"}));
    k.ok("project", json!({"op": "save_as", "path": k.dir.join("Film.pounce")}));
    Some(k)
}
pub const FRAMES: [i64; 6] = [0, 15, 30, 47, 55, 99];
