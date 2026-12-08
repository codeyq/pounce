//! What is mended after judge twelve : files that never end or are none, named by a call and by a project; turnovers at rates whose frames are no
//! whole samples; formulas that go on behind a cut and in a compound clip.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::RenderOpts;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

// ------------------------------------------------------------------ files
fn pipe(p: &Path) {
    assert!(std::process::Command::new("mkfifo").arg(p).status().unwrap().success());
}
/// A project whose media, LUTs, cover, pictures of titles and animations are pipes, devices, or files of a terabyte without a byte in them; what stands in a document.
fn strange(d: &Path) {
    let f = |n: &str| d.join(n);
    for n in ["a.mov", "b.wav", "c.cube", "d.png", "e.json", "f.srt", "g.fcpxml", "h.aaf", "i.csv", "j.cdl", "k.exr", "l.dng", "m.psd", "n.pounce", "o.mhl", "p.otio", "q.opus", "r.mid", "s.lottie", "t.pdf", "u.m3u8", "v.ocio", "w.obj"] {
        pipe(&f(n))
    }
    for n in ["big.mov", "big.cube", "big.json", "big.srt", "big.fcpxml", "big.csv", "big.cdl", "big.exr", "big.pounce", "big.mhl", "big.otio", "big.mid", "big.lottie", "big.dpx", "big.ocio", "big.png", "big.obj"] {
        std::fs::File::create(f(n)).unwrap().set_len(1 << 40).unwrap()
    }
    // (a header, and a terabyte of nothing)
    let mut h = vec![0u8; 2048];
    h[..4].copy_from_slice(b"SDPX");
    std::os::unix::fs::FileExt::write_all_at(&std::fs::OpenOptions::new().write(true).open(f("big.dpx")).unwrap(), &h, 0).unwrap();
    std::os::unix::fs::FileExt::write_all_at(&std::fs::OpenOptions::new().write(true).open(f("big.exr")).unwrap(), &[0x76, 0x2f, 0x31, 0x01, 2, 0, 0, 0], 0).unwrap();
}
/// What each call does, and what each way of naming such a file in a project does.
fn cases(d: &Path) -> Vec<(String, Box<dyn Fn(&Kit)>)> {
    let mut v: Vec<(String, Box<dyn Fn(&Kit)>)> = vec![];
    let mut call = |tool: &'static str, a: Value| {
        v.push((format!("{tool} {a}"), Box::new(move |k: &Kit| println!("CALL {}", k.run(tool, a.clone()).map_or_else(|e| format!("refused: {e:#}"), |o| o.to_string().chars().take(200).collect())))))
    };
    let f = |n: &str| d.join(n);
    let mut names: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect();
    names.sort();
    names.push("/dev/zero".into());
    for p in names {
        call("media_import", json!({"paths": [p]}));
    }
    call("media_import", json!({"paths": [d]}));
    for (tool, op, arg, ext) in [
        ("subtitle", "import", "path", "srt"),
        ("subtitle", "import_srt", "path", "srt"),
        ("interchange", "import", "path", "fcpxml"),
        ("interchange", "import", "path", "otio"),
        ("title", "data", "path", "csv"),
        ("media_table", "import", "path", "csv"),
        ("grade", "cdl_import", "path", "cdl"),
        ("project", "open", "path", "pounce"),
        ("project", "versions", "path", "pounce"),
        ("project_check", "report", "path", "pounce"),
        ("project_manager", "info", "path", "pounce"),
        ("media_manage", "verify", "path", "mhl"),
        ("macro", "import", "path", "json"),
        ("recipe", "import", "path", "json"),
        ("review", "import", "path", "json"),
        ("library", "import", "path", "json"),
        ("prefs", "keymap_import", "path", "json"),
        ("qc", "verify", "path", "mov"),
        ("color_manage", "ocio", "config", "ocio"),
        ("transcript", "import", "path", "srt"),
        ("comp", "import_3d", "path", "obj"),
    ] {
        // (a pipe by admission, a giant by its reader)
        let mut mine: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == ext)).collect();
        mine.sort();
        for p in mine {
            // (a terabyte of checksums takes as long as it takes)
            if !(tool == "qc" && p.file_stem().is_some_and(|n| n == "big")) {
                call(tool, json!({"op": op, arg: p}))
            }
        }
    }
    for n in ["n.pounce", "big.pounce"] {
        call("project", json!({"op": "merge", "base": f(n), "b": f(n)}))
    }
    // the same names, standing in a project
    let mut film = |what: &str, p: PathBuf, set: fn(&mut Project, String)| {
        v.push((format!("a project with {what} {}", p.display()), Box::new(move |k: &Kit| {
            let mut q = Project::clone(&k.p());
            set(&mut q, p.to_string_lossy().into_owned());
            k.app.engine.doc.reset(q);
            let s = k.p().active().unwrap().clone();
            let r = pn_gpu::autorelease(|| k.app.engine.render_frame(&s, s.rate.from_frame(3), &RenderOpts::new(64, 64))).map(|_| ());
            let mut x = vec![0f32; 9600];
            let h = pn_audio::OfflineMix::new(&k.p(), &s, 48_000, k.app.engine.sound.assets.clone()).render(0, &mut x).map(|_| ());
            println!("CALL {:?} {:?}", r.map_err(|e| format!("{e:#}").chars().take(150).collect::<String>()), h.map_err(|e| format!("{e:#}").chars().take(150).collect::<String>()));
            let file = k.dir.join("film.pounce");
            k.ok("project", json!({"op": "save_as", "path": file, "overwrite": true}));
            for (tool, a) in [("project", json!({"op": "validate"})), ("project", json!({"op": "open", "path": file})), ("media_get", json!({})), ("render", json!({"op": "check", "job": "job:901"}))] {
                let _ = k.run(tool, a);
            }
        })))
    };
    for n in ["a.mov", "big.mov", "big.dpx", "k.exr", "big.exr", "l.dng", "m.psd", "t.pdf", "big.json", "s.lottie", "big.lottie", "d.png", "b.wav", "q.opus"] {
        film("a medium", f(n), |q, p| {
            let m = q.media.values().next().unwrap().id;
            Arc::make_mut(q.media.get_mut(&m).unwrap()).path = p
        })
    }
    for n in ["c.cube", "big.cube", "v.ocio"] {
        film("a LUT", f(n), |q, p| {
            let s = q.active_sequence;
            let s = Arc::make_mut(q.sequences.get_mut(&s).unwrap());
            let c = Arc::make_mut(&mut Arc::make_mut(&mut s.video[0]).clips[0]);
            let mut g = Grade::default();
            g.nodes = vec![Node { id: 900, lut: p, ..Default::default() }];
            g.output = 900;
            c.grade = Some(Arc::new(g))
        })
    }
    film("a cover", f("d.png"), |q, p| {
        let s = q.active_sequence;
        let mut j = RenderJob { id: 901, sequence: s, ..Default::default() };
        j.params.set_text("cover", &p);
        q.queue.push(j)
    });
    v
}
/// Nothing waits for what is no file, and nothing eats the memory with what is too large: calls, and projects that name it. (Each in a process of its own, which is
/// looked at.)
#[test]
fn files_that_never_end() {
    if let Ok(n) = std::env::var("B12_CASE") {
        let d = PathBuf::from(std::env::var("B12_DIR").unwrap());
        let k = empty("b12-case");
        k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [64, 64]}));
        let mov = std::env::var_os("B12_MOVIE").map(PathBuf::from).unwrap();
        let m = k.ok("media_import", json!({"paths": [mov]}))["imported"][0]["id"].clone();
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 64]}));
        k.ok("place", json!({"source": {"media": m}, "mode": "append"}));
        let at = Instant::now();
        let all = cases(&d);
        for i in n.split(',') {
            let (what, f) = &all[i.parse::<usize>().unwrap()];
            println!("CASE {i}");
            f(&k);
            assert!(at.elapsed() < Duration::from_secs(600), "{what}");
        }
        println!("DONE");
        return;
    }
    let Some(mov) = movie() else { return };
    let d = scratch("b12-strange");
    strange(&d);
    let mut bad = vec![];
    let all = cases(&d);
    // (ten in a process)
    for part in (0..all.len()).collect::<Vec<_>>().chunks(10) {
        let of = part.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        // (not in the folder: what lies there is counted)
        let out = d.with_extension("out");
        let o = std::fs::File::create(&out).unwrap();
        let mut c = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "files_that_never_end", "--nocapture"]).env("B12_CASE", &of).env("B12_DIR", &d).env("B12_MOVIE", &mov).stdout(o).stderr(std::process::Stdio::null()).spawn().unwrap();
        let t = Instant::now();
        let said = || std::fs::read_to_string(&out).unwrap_or_default();
        let last = || said().lines().filter_map(|l| l.strip_prefix("CASE ").and_then(|i| i.parse::<usize>().ok())).last().unwrap_or(part[0]);
        let (mut most, mut now, mut since) = (0, 0, Instant::now());
        let end = loop {
            if let Some(s) = c.try_wait().unwrap() {
                break if s.success() && said().contains("DONE") { String::new() } else { format!("{}: ended with {s}", all[last()].0) };
            }
            let o = std::process::Command::new("ps").args(["-o", "rss=", "-p", &c.id().to_string()]).output().unwrap();
            let mb = String::from_utf8_lossy(&o.stdout).trim().parse::<u64>().unwrap_or(0) >> 10;
            most = most.max(mb);
            if last() != now {
                (now, since) = (last(), Instant::now())
            }
            if mb > 3000 {
                break format!("{}: {mb} MB", all[last()].0);
            }
            if since.elapsed() > Duration::from_secs(120) {
                break format!("{}: is not back after two minutes", all[last()].0);
            }
            std::thread::sleep(Duration::from_millis(50))
        };
        println!("{of}: {:.1?}, {most} MB {end}", t.elapsed());
        if !end.is_empty() {
            let _ = std::process::Command::new("kill").args(["-TERM", &c.id().to_string()]).status();
            bad.push(end)
        }
        let _ = c.wait();
    }
    assert!(bad.is_empty() && all.len() > 80, "{} {bad:#?}", all.len());
}
/// Who reads whole files without the reader that is bounded, and why that is right: files of Pounce's own places, under names that nobody else gives. Everything else
/// goes through `pn_base::bounded`.
#[test]
fn who_reads_without_a_bound() {
    const OWN: &str = "a file of Pounce's own library, cache or settings, under a name that it made";
    const MADE: &str = "what was written by itself a moment ago";
    let known: &[(&str, usize, &str)] = &[
        ("audio/src/au/mod.rs", 1, OWN),
        ("audio/src/device/unit.rs", 1, "nothing: /dev/null in place of standard input"),
        ("audio/src/vst3/mod.rs", 1, OWN),
        ("commands/src/assistants.rs", 1, "the settings of assistants, in their own places"),
        ("commands/src/audit.rs", 1, OWN),
        ("commands/src/cloud.rs", 1, "one byte of what lies in the cloud, so that the system fetches it"),
        ("commands/src/control/map.rs", 1, OWN),
        ("commands/src/diagnostics.rs", 1, "reports of the system, which are looked at before (a file, 16 MB)"),
        ("commands/src/chat/kept.rs", 1, OWN),
        ("commands/src/foreign_facts.rs", 1, OWN),
        ("commands/src/hooks.rs", 1, OWN),
        ("commands/src/makers.rs", 1, OWN),
        // (where each project of this Mac lies; and the folder of that list, opened to mark that it changed: nothing of it is read)
        ("commands/src/others.rs", 2, OWN),
        ("commands/src/panels.rs", 1, OWN),
        ("commands/src/permit.rs", 1, "nothing: it is opened to see whether macOS lets Pounce"),
        ("commands/src/recent.rs", 3, OWN),
        // (the scripts of the library, by names that it made, and which of them were reviewed)
        ("commands/src/scripts/mod.rs", 2, OWN),
        ("commands/src/steps.rs", 1, OWN),
        ("commands/src/tools/comp_more.rs", 2, OWN),
        ("commands/src/tools/daw.rs", 1, MADE),
        ("commands/src/tools/macros.rs", 4, OWN),
        ("commands/src/tools/manager.rs", 4, OWN),
        ("commands/src/tools/node_presets.rs", 1, OWN),
        ("commands/src/tools/packages.rs", 1, OWN),
        ("commands/src/tools/settings_files.rs", 1, OWN),
        ("commands/src/tools/sizing.rs", 1, OWN),
        ("commands/src/tools/snapshots.rs", 1, OWN),
        ("commands/src/tools/spelling.rs", 1, OWN),
        ("commands/src/tools/story/eval.rs", 1, OWN),
        ("commands/src/tools/story/preview.rs", 2, MADE),
        ("commands/src/tools/story/recipe.rs", 2, OWN),
        ("commands/src/tools/story/reviews.rs", 1, OWN),
        ("commands/src/tools/templates.rs", 2, OWN),
        ("commands/src/tools/usage.rs", 2, OWN),
        ("commands/src/updates.rs", 3, OWN),
        ("commands/src/versions.rs", 6, OWN),
        ("engine/src/cache/owners.rs", 3, OWN),
        ("engine/src/cache/settings.rs", 2, OWN),
        ("engine/src/cache/store.rs", 1, OWN),
        ("engine/src/carry/package.rs", 1, MADE),
        ("engine/src/chosen.rs", 1, OWN),
        ("engine/src/code.rs", 2, OWN),
        ("engine/src/export.rs", 1, OWN),
        ("engine/src/farm.rs", 1, "the film that it rendered, copied in pieces to the folder that all Macs see"),
        ("engine/src/ingest.rs", 3, MADE),
        ("engine/src/ingest_presets.rs", 1, OWN),
        ("engine/src/job_log.rs", 1, OWN),
        ("engine/src/library.rs", 1, OWN),
        ("engine/src/plug.rs", 4, OWN),
        ("engine/src/render_presets.rs", 3, OWN),
        ("engine/src/sounds.rs", 1, OWN),
        ("engine/src/speakers.rs", 1, OWN),
        ("media/src/allowed.rs", 1, OWN),
        ("media/src/imp/audio/store.rs", 4, OWN),
        ("media/src/imp/source.rs", 1, OWN),
        ("media/src/ofx/book.rs", 1, OWN),
        ("media/src/ofx/host.rs", 1, "nothing: /dev/null in place of standard input"),
        // (which of the library's graphics are whole)
        ("media/src/web/ograf.rs", 2, OWN),
        ("model/src/backups.rs", 1, MADE),
        ("model/src/fence.rs", 1, OWN),
        ("model/src/past.rs", 1, OWN),
        ("model/src/places.rs", 1, OWN),
        ("model/src/saves.rs", 6, OWN),
        ("model/src/unsaved.rs", 5, OWN),
        ("model/src/voice_words.rs", 1, OWN),
        // (what its own process has just said)
        ("speech/src/apple/voices.rs", 1, OWN),
        ("speech/src/store.rs", 1, OWN),
        ("story/src/facts.rs", 1, OWN),
        // (a package of the library under its id, which is kept aside before another one takes its place)
        ("vision/src/nets.rs", 1, OWN),
    ];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut seen: Vec<(String, usize)> = vec![];
    for c in ["commands", "engine", "interchange", "image", "color", "media", "demux", "model", "vision", "speech", "story", "audio", "three"] {
        let mut files = vec![root.join(c).join("src")];
        while let Some(f) = files.pop() {
            if f.is_dir() {
                files.extend(std::fs::read_dir(&f).unwrap().flatten().map(|e| e.path()));
                continue;
            }
            let name = f.strip_prefix(&root).unwrap().to_string_lossy().into_owned();
            if name.contains("/tests") || !name.ends_with(".rs") {
                continue;
            }
            let s = std::fs::read_to_string(&f).unwrap();
            let code = s.split("#[cfg(test)]\nmod ").next().unwrap_or("");
            let count = |l: &str| ["fs::read(", "fs::read_to_string(", "fs::File::open(", " File::open(&p", "(File::open(", " File::open(&self"].iter().map(|c| l.matches(c).count()).sum::<usize>();
            let n: usize = code.lines().filter(|l| !l.trim_start().starts_with("//")).map(count).sum();
            if n > 0 {
                seen.push((name, n))
            }
        }
    }
    seen.sort();
    let mut want: Vec<(String, usize)> = known.iter().map(|k| (k.0.to_string(), k.1)).collect();
    want.sort();
    assert_eq!(seen, want, "a file is read whole: whoever names it, pn_base::bounded");
}

// ------------------------------------------------------------------ turnovers
const RATE: u32 = 48_000;
fn wave(path: &Path, rate: u32, channels: u32, secs: u32, seed: u32) {
    let mut x = seed | 1;
    let v: Vec<f32> = (0..rate * secs * channels)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            // (what is played faster overshoots: it stays inside of 24 bits)
            ((x >> 8) as f32 / 16_777_216.0 * 2.0 - 1.0) * 0.2
        })
        .collect();
    pn_audio::offline::write_wav(path, rate, channels, 24, &v).unwrap();
}
fn mix(k: &Kit, p: &ProjectRef, seq: Id, track: usize, secs: f64) -> Vec<f32> {
    let mut p = Project::clone(p);
    let mut s = Sequence::clone(p.seq(seq).unwrap());
    s.audio = vec![s.audio[track].clone()];
    p.sequences.insert(seq, Arc::new(s.clone()));
    let (p, s) = (Arc::new(p), Arc::new(s));
    let mut m = pn_audio::OfflineMix::new(&p, &s, RATE, k.app.engine.sound.assets.clone());
    let mut out = vec![0f32; (secs * RATE as f64) as usize * 2];
    for (i, b) in out.chunks_mut(8192 * 2).enumerate() {
        m.render(i as i64 * 8192, b).unwrap();
    }
    out
}
/// White noise is nowhere like itself: a clip that lies a sample off is other by more than it is loud. At every rate, wherever clips lie and wherever they begin in
/// their recordings, what comes back is every sample of what was turned over.
#[test]
fn turnovers_are_to_the_sample() {
    let k = empty("b12-daw");
    let src = k.dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    let ids: Vec<Id> = [(1u32, 1u32), (2, 2)]
        .iter()
        .map(|(ch, seed)| {
            let p = src.join(format!("{ch}.wav"));
            wave(&p, RATE, *ch, 20, *seed);
            k.ok("media_import", json!({"paths": [p]}))["imported"][0]["id"].as_str().and_then(|s| s.split(':').nth(1)).and_then(|s| s.parse().ok()).unwrap()
        })
        .collect();
    let blank = Project::clone(&k.p());
    let mut bad = vec![];
    for rate in [FrameRate::new(30000, 1001), FrameRate::new(60000, 1001), FrameRate::new(24000, 1001), FrameRate::new(25, 1), FrameRate::new(120000, 1001)] {
        for embed in [true, false] {
            let mut p = blank.clone();
            let f = |n: i64| rate.from_frame(n);
            let mut tracks: Vec<TrackRef> = vec![];
            // every fraction of a sample that a frame can begin at, of the clip and of its recording
            for i in 0..24i64 {
                let mut clips = vec![Clip { media: ids[(i % 2) as usize], start: f(1 + i * 3), dur: f(40 + i), src_in: f(200 + i * 7 % 31), ..Default::default() }];
                if i % 4 == 1 {
                    // one that touches it, and one that plays faster
                    let a = clips[0].end();
                    clips.push(Clip { media: ids[0], start: a, dur: f(130 + i * 3) - a, src_in: f(300 + i), speed: if i % 8 == 1 { 1.0 } else { 1.5 }, ..Default::default() })
                }
                if i % 6 == 2 {
                    // between frames
                    let by = Time::from_scale(333 + i, RATE as i64);
                    (clips[0].start, clips[0].src_in) = (clips[0].start + by, clips[0].src_in + by)
                }
                for c in &mut clips {
                    c.id = p.new_id();
                    c.name = format!("c{}", c.id)
                }
                tracks.push(Arc::new(Track { id: p.new_id(), name: format!("T{i}"), kind: TrackKind::Audio, clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() }))
            }
            let n = tracks.len();
            let seq = p.add_sequence(Sequence { name: "Reel".into(), rate, width: 320, height: 180, sample_rate: RATE, audio: tracks, ..Default::default() });
            p.active_sequence = seq;
            k.app.engine.doc.reset(p);
            let path = k.dir.join(format!("r{}-{}-{embed}.aaf", rate.num, rate.den));
            k.ok("interchange", json!({"op": "export", "format": "daw", "path": path, "handles": "1s", "embed": embed}));
            let b = empty(&format!("b12-daw-back-{}-{embed}", rate.num));
            let o = b.ok("interchange", json!({"op": "import", "path": path, "extract": b.dir.join("x")}));
            let id = o["timelines"][0].as_str().unwrap().split(':').nth(1).unwrap().parse::<Id>().unwrap();
            let (p, q) = (k.p(), b.p());
            assert_eq!(q.seq(id).unwrap().audio.len(), n);
            for t in 0..n {
                let clips = p.seq(seq).unwrap().audio[t].clips.clone();
                let end = clips.iter().map(|c| c.end()).max().unwrap().secs() + 0.1;
                let (want, got) = (mix(&k, &p, seq, t, end), mix(&b, &q, id, t, end));
                // (24 bits and the rounding of a centre of 3 dB)
                let off: Vec<usize> = want.iter().zip(&got).enumerate().filter(|(_, (a, b))| (*a - *b).abs() > 2e-4).map(|x| x.0 / 2).collect();
                if off.len() > 4 {
                    bad.push(format!("{}/{} embed {embed} track {t}: {} samples are others, the first one at {} of a clip that begins at {:.2}", rate.num, rate.den, off.len(), off[0], clips[0].start.secs() * RATE as f64))
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} {bad:#?}", bad.len());
}

// ------------------------------------------------------------------ formulas
fn px(k: &Kit, f: i64) -> Vec<[u8; 3]> {
    let s = k.p().active().unwrap().clone();
    let i = pn_gpu::autorelease(|| k.app.engine.render_frame(&s, s.rate.from_frame(f), &RenderOpts::new(160, 90))).unwrap();
    i.px.iter().map(|p| [0, 1, 2].map(|c| (p[c] * 255.0).round().clamp(0.0, 255.0) as u8)).collect()
}
fn other(a: &[Vec<[u8; 3]>], b: &[Vec<[u8; 3]>]) -> usize {
    a.iter().zip(b).filter(|(x, y)| x.iter().zip(y.iter()).any(|(p, q)| (0..3).any(|c| p[c].abs_diff(q[c]) > 2))).count()
}
fn stage(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [160, 90]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [160, 90], "video_tracks": 3, "audio_tracks": 2}));
    k
}
fn square(k: &Kit, track: &str, at: &str) -> String {
    let c = k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 4}, "mode": "overwrite", "at": at, "track": track}))["video"][0].as_str().unwrap().to_string();
    k.ok("param_set", json!({"target": c, "values": {"zoom": [0.2, 0.2]}}));
    c
}
const FRAMES: [i64; 12] = [2, 10, 21, 37, 48, 49, 50, 51, 55, 64, 77, 90];
/// A clip that follows another one goes on doing so when it goes into a compound clip, into one inside of that, when that is moved, cut, played faster; also by what is
/// heard of a track outside.
#[test]
fn what_is_followed_is_followed_out_of_a_compound_clip() {
    let k = stage("b12-follow");
    let src = square(&k, "V2", "0f");
    k.ok("param_set", json!({"target": src, "values": {"position": [60, 30]}}));
    for (at, z) in [(0.0, 0.2), (2.0, 0.8), (4.0, 0.3)] {
        k.ok("keyframe", json!({"op": "add", "target": src, "param": "zoom", "at": at, "value": [z, z]}));
    }
    // (it does not begin with the timeline)
    let c = square(&k, "V1", "12f");
    k.ok("keyframe", json!({"op": "expression", "target": c, "param": "zoom", "expr": format!("value | follow(@{src}.zoom, delay: 0.2)")}));
    let all = || FRAMES.iter().map(|f| px(&k, *f)).collect::<Vec<_>>();
    let was = all();
    assert!(other(&was, &vec![was[4].clone(); was.len()]) > 6);
    k.ok("compound", json!({"op": "create", "clips": [c], "name": "N"}));
    assert_eq!(other(&was, &all()), 0);
    let outer = format!("clip:{}", k.p().active().unwrap().video[0].clips[0].id);
    // in two pieces, and those in one that is in another one
    k.ok("edit", json!({"op": "split", "at": "45f", "clips": [outer]}));
    assert_eq!(other(&was, &all()), 0);
    let both: Vec<String> = k.p().active().unwrap().video[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect();
    assert_eq!(both.len(), 2);
    // (the pieces show the moments of the compound clip at other times of this timeline: each is of the piece that shows it)
    k.ok("edit", json!({"op": "move", "clips": [both[1]], "dt": "10f"}));
    assert_eq!(FRAMES[9..].iter().zip(&was[9..]).filter(|(f, x)| px(&k, **f) != **x).count(), 0);
    k.ok("history", json!({"op": "undo"}));
    k.ok("compound", json!({"op": "create", "clips": both, "name": "M"}));
    assert_eq!(other(&was, &all()), 0);
    // it is of the place where it lies: later, it follows what is there then
    let m = format!("clip:{}", k.p().active().unwrap().video[0].clips[0].id);
    let before = k.p();
    k.ok("edit", json!({"op": "move", "clips": [m], "dt": "10f"}));
    k.ok("keyframe", json!({"op": "expression", "target": src, "param": "opacity", "expr": "value"}));
    let moved = px(&k, 60);
    k.ok("history", json!({"op": "undo"}));
    k.ok("history", json!({"op": "undo"}));
    assert!(*k.p() == *before);
    assert!(moved != px(&k, 50), "at another time it follows another value");
    // what is gone is said, and its own value is used
    k.ok("edit", json!({"op": "delete", "clips": [src]}));
    let s = k.p().active().unwrap().clone();
    let (_, i) = pn_gpu::autorelease(|| k.app.engine.render_frame_info(&s, s.rate.from_frame(50), &RenderOpts::new(160, 90))).unwrap();
    assert!(i.warnings.iter().any(|w| w.contains("not there (any more)")), "{:?}", i.warnings);
}
/// A cut through a sound changes nothing of what follows it, of its level and of its beats; pieces that do not go on are others.
#[test]
fn a_cut_sound_is_heard_as_one() {
    let k = stage("b12-sound");
    let wav = k.dir.join("s.wav");
    // clicks, half a second apart, over a tone that grows
    let x: Vec<f32> = (0..RATE as usize * 6).map(|i| { let t = i as f32 / RATE as f32; let c = (t * 2.0).fract() * 0.5; (if c < 0.01 { 0.8 } else { 0.05 * (1.0 + t.floor()) }) * (t * 880.0 * std::f32::consts::TAU).sin() }).collect();
    pn_audio::offline::write_wav(&wav, RATE, 1, 24, &x).unwrap();
    let m = k.ok("media_import", json!({"paths": [wav]}))["imported"][0]["id"].clone();
    let a = k.ok("place", json!({"source": {"media": m, "duration": "100f"}, "mode": "overwrite", "at": "0f", "track": "A1"}))["audio"][0].as_str().unwrap().to_string();
    let c = square(&k, "V1", "0f");
    let all = || FRAMES.iter().map(|f| px(&k, *f)).collect::<Vec<_>>();
    for f in [format!("value | audio(@{a}, 1.0)"), format!("value + @{a}.level"), format!("value + min(@{a}.beat, 2) * 0.2"), format!("value | beat(@{a}, amount: 0.4, release: 0.3)")] {
        k.ok("keyframe", json!({"op": "expression", "target": c, "param": "zoom", "expr": f}));
        let was = all();
        let before = k.p();
        for at in [50, 23, 77] {
            let t = FrameRate::new(25, 1).from_frame(at);
            let piece = k.p().active().unwrap().audio[0].clips.iter().find(|c| c.start < t && t < c.end()).unwrap().id;
            k.ok("edit", json!({"op": "split", "at": format!("{at}f"), "clips": [format!("clip:{piece}")]}));
        }
        assert_eq!(k.p().active().unwrap().audio[0].clips.len(), 4);
        assert_eq!(other(&was, &all()), 0, "{f}");
        // the last piece is moved away: it is none of it any more
        let last = k.p().active().unwrap().audio[0].clips.last().unwrap().clone();
        k.ok("edit", json!({"op": "move", "clips": [format!("clip:{}", last.id)], "dt": "40f"}));
        let now = all();
        assert!(now[FRAMES.len() - 1] != was[FRAMES.len() - 1], "{f}");
        k.ok("history", json!({"op": "undo"}));
        // it stays, and the one before it goes; it stays and plays something else: as nothing were there either way
        if f.contains(".level") {
            let alone = |what: &str| assert!(px(&k, 90) == px(&k, 64), "{what}");
            let third = k.p().active().unwrap().audio[0].clips[2].id;
            k.ok("edit", json!({"op": "delete", "clips": [format!("clip:{third}")]}));
            alone("behind a gap");
            k.ok("history", json!({"op": "undo"}));
            assert!(px(&k, 90) == was[FRAMES.len() - 1]);
            k.ok("edit", json!({"op": "delete", "clips": [format!("clip:{third}")]}));
            let first = k.p().active().unwrap().audio[0].clips[0].id;
            k.ok("edit", json!({"op": "delete", "clips": [format!("clip:{first}")]}));
            let (second, last) = (k.p().active().unwrap().audio[0].clips[0].id, k.p().active().unwrap().audio[0].clips[1].id);
            k.ok("keyframe", json!({"op": "expression", "target": c, "param": "zoom", "expr": format!("value + @clip:{second}.level")}));
            k.ok("edit", json!({"op": "move", "clips": [format!("clip:{last}")], "dt": "-27f"}));
            assert_eq!(k.p().active().unwrap().audio[0].clips[1].start, k.p().active().unwrap().audio[0].clips[0].end());
            assert!(px(&k, 64) == px(&k, 90), "it touches, and plays what is not next");
        }
        while *k.p() != *before {
            k.ok("history", json!({"op": "undo"}));
        }
    }
}

// ------------------------------------------------------------------ pictures that are kept
/// What is kept of a timeline that is seen for a target is of that target: the trims of its clips are in what is drawn on kept parts, and no whole picture of before a
/// trim is found after it.
#[test]
fn what_is_kept_is_of_its_target() {
    use pn_engine::playback::ViewSettings;
    use pn_render::{Plan, Quality};
    let (Some(a), Some(b)) = (movie(), movie2()) else { return };
    let _home = pn_base::Home::new();
    let k = empty("b12-kept");
    std::fs::create_dir_all(k.dir.join("cache")).unwrap();
    k.app.engine.cache.pretend(|s| {
        s.mode = pn_engine::cache::Mode::Manual;
        s.scale = pn_engine::cache::Scale::Full;
        s.folder = k.dir.join("cache").to_string_lossy().into_owned();
    });
    let (w, h) = (160u32, 90u32);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [w, h]}));
    let m: Vec<Value> = [a, b].iter().map(|f| k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone()).collect();
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [w, h], "video_tracks": 2}));
    for (i, t) in ["V1", "V2"].iter().enumerate() {
        k.ok("place", json!({"source": {"media": m[i], "in": 0.2, "out": 1.4}, "at": "0", "mode": "overwrite", "track": t}));
    }
    let c: Vec<String> = k.p().active().unwrap().video.iter().map(|t| format!("clip:{}", t.clips[0].id)).collect();
    k.ok("param_set", json!({"target": c[1], "values": {"zoom": [0.6, 0.6], "opacity": 80}}));
    k.ok("fx", json!({"op": "add", "target": c[0], "type": "gaussian_blur"}));
    k.ok("color_manage", json!({"op": "trim", "target": "SDR", "values": {"output": "rec709", "peak_nits": 100}}));
    k.ok("color_manage", json!({"op": "trim", "target": "SDR", "show": true}));
    // (files have to rest before pictures of them are kept)
    std::thread::sleep(Duration::from_millis(2500));
    let keep = || {
        k.ok("cache", json!({"op": "mark", "from": "0f", "to": "12f"}));
        k.ok("cache", json!({"op": "render", "from": "0f", "to": "12f", "timeout": 60}))["rendered"].as_i64().unwrap_or(0) + k.ok("cache", json!({"op": "keep", "of": [c[0]], "timeout": 60}))["rendered"].as_i64().unwrap_or(0)
    };
    assert!(keep() >= 12);
    let (mut parts, mut whole) = (0, 0);
    let mut look = |what: &str| {
        for f in [1i64, 4, 9] {
            let (p, s) = (k.p(), k.p().active().unwrap().clone());
            let pl = Plan::build(&p, &s, s.rate.from_frame(f), &RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(w, h) });
            let live = pn_gpu::autorelease(|| k.app.engine.picture(&pl).unwrap().image);
            let off = |i: &pn_media::Image| live.px.iter().zip(&i.px).flat_map(|(x, y)| (0..3).map(|c| (x[c].clamp(0.0, 1.0) - y[c].clamp(0.0, 1.0)).abs()).collect::<Vec<_>>()).fold(0f32, f32::max) * 255.0;
            let view = ViewSettings { w, h, quality: Quality::High, ..Default::default() };
            if let Some(q) = k.app.engine.cache.with_parts(&pl, &view) {
                let i = pn_gpu::autorelease(|| k.app.engine.picture(&q).unwrap().image);
                assert!(off(&i) < 1.5, "{what}, frame {f}: a part is {:.1} steps from what is drawn", off(&i));
                parts += 1
            }
            k.app.engine.cache.ram.clear();
            let queue = &pn_gpu::gpu().background;
            if let Some((t, cmd)) = k.app.engine.cache.find(&pl, &view, queue) {
                cmd.commit().wait().unwrap();
                let i = pn_render::read_image(queue, &t.tex, &p.color_of(&s).output).unwrap();
                assert!(off(&i) < 1.5, "{what}, frame {f}: a whole picture is {:.1} steps from what is drawn", off(&i));
                whole += 1
            }
        }
    };
    look("as it was kept");
    // the part is of a clip that stays as it is
    k.ok("color_manage", json!({"op": "trim", "target": "SDR", "clips": [c[1]], "values": {"exposure": -0.7}}));
    look("trimmed");
    assert!(keep() >= 10);
    look("trimmed and kept");
    k.ok("color_manage", json!({"op": "trim", "target": "SDR", "clips": [c[1]], "values": {"exposure": 0.5}}));
    look("trimmed otherwise");
    k.ok("color_manage", json!({"op": "trim", "target": "SDR", "show": false}));
    look("seen without a target");
    k.ok("color_manage", json!({"op": "trim", "target": "SDR", "show": true}));
    k.ok("history", json!({"op": "undo"}));
    look("shown again");
    assert!(parts >= 6 && whole >= 6, "{parts} {whole}");
    k.app.engine.shutdown(false);
}

// ------------------------------------------------------------------ what is not here
/// An OpenColorIO configuration that is not there (any more) is told by the check of the project and of a render: for the rendering of the project and for each place
/// that has an effect of it; nothing is told while it is there.
#[test]
fn a_configuration_that_is_not_here_is_told() {
    let k = stage("b12-ocio");
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../color/tests/ocio");
    let c = k.dir.join("cfg");
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().flatten() {
            if e.path().is_dir() { copy(&e.path(), &to.join(e.file_name())) } else { std::fs::copy(e.path(), to.join(e.file_name())).map(drop).unwrap() }
        }
    }
    copy(&from, &c);
    let clip = square(&k, "V1", "0f");
    k.ok("color_manage", json!({"op": "ocio", "config": c, "display": "sRGB - Display", "view": "ACES 1.0 warm"}));
    let told = |k: &Kit| -> Vec<(String, i64)> {
        let v = k.ok("project", json!({"op": "validate"}));
        v["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == "ocio").map(|f| (f["message"].as_str().unwrap().to_string(), f["count"].as_i64().unwrap())).collect()
    };
    assert_eq!(told(&k), []);
    let away = k.dir.join("elsewhere");
    std::fs::rename(&c, &away).unwrap();
    let t = told(&k);
    assert!(t.len() == 1 && t[0].1 == 1 && t[0].0.contains("not found") && t[0].0.contains("rendered by Pounce") && t[0].0.contains("ACES 1.0 warm"), "{t:?}");
    // effects: of a clip, a track, the timeline, a node of a grade
    std::fs::rename(&away, &c).unwrap();
    k.ok("color_manage", json!({"op": "set", "values": {"drt": "pounce"}}));
    let track = format!("track:{}", k.p().active().unwrap().video[0].id);
    let mut fx = vec![];
    for t in [clip.clone(), track, "timeline".into()] {
        fx.push(k.ok("fx", json!({"op": "add", "target": t, "type": "ocio"}))["fx"][0].as_str().unwrap().to_string())
    }
    k.ok("grade_node", json!({"op": "add", "clip": clip, "kind": "fx", "fx": "ocio"}));
    assert_eq!(told(&k), []);
    std::fs::rename(&c, &away).unwrap();
    let t = told(&k);
    assert!(t.len() == 1 && t[0].1 == 4 && t[0].0.contains("shown without it"), "{t:?}");
    k.ok("fx", json!({"op": "disable", "fx": fx[0]}));
    assert_eq!(told(&k)[0].1, 3);
    // of a render too
    let j = k.ok("render", json!({"op": "add", "path": k.dir.join("a.png"), "settings": {"kind": "still", "image_format": "png16"}, "start": false}))["job"].clone();
    assert!(k.ok("render", json!({"op": "check", "job": j})).to_string().contains("OpenColorIO"));
    std::fs::rename(&away, &c).unwrap();
    assert_eq!(told(&k), []);
}
/// A table whose file does not say in which letters it is written: how it was read is said, and it is read as it was written.
#[test]
fn a_table_of_other_letters_says_how_it_was_read() {
    let k = stage("b12-letters");
    for (name, b, text, said) in [("latin", &b"Text\n\xc4rger\nGr\xf6\xdfe\n"[..], ["Ärger", "Größe"], Some("Windows-1252")), ("gbk", &b"Text\n\xc4\xe3\xba\xc3\n\xca\xc0\xbd\xe7\n"[..], ["你好", "世界"], Some("GB18030")), ("plain", "Text\nÄrger\nGröße\n".as_bytes(), ["Ärger", "Größe"], None)] {
        let p = k.dir.join(format!("{name}.csv"));
        std::fs::write(&p, b).unwrap();
        let o = k.ok("title", json!({"op": "from_csv", "path": p, "mapping": {"text": "{Text}"}, "at": 0, "dur": 1}));
        let told = k.ok("title", json!({"op": "data", "path": p}));
        for x in [&o, &told] {
            assert_eq!(x["encoding"].as_str().map(|e| e.split(',').next().unwrap().to_string()).as_deref(), said, "{name}: {x}");
        }
        let first: Vec<String> = told["first"].as_array().unwrap().iter().map(|r| r[0].as_str().unwrap().to_string()).collect();
        assert_eq!(first, text, "{name}");
        k.ok("history", json!({"op": "undo"}));
    }
}
