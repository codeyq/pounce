//! Render in place (`#[cfg(test)] mod tests` of it). What the encoder would write is written by a software encoder here, from the very pictures that the job has to render; the tests of the
//! encoder itself are ignored (tools/qa/encoder.py).
use super::*;
use pn_engine::Engine;
use pn_engine::export::{Exporter, JobStatus};
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

/// What is being rendered is one list of the process.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn one() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}
struct Kit {
    a: Arc<App>,
    dir: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        self.a.engine.shutdown(false);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Kit {
    fn new(name: &str) -> Kit {
        let dir = std::env::temp_dir().join(format!("pn-place-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Kit { a: App::new(Engine::with(Document::new(Project { uuid: new_uuid(), ..Default::default() }))), dir: dir.canonicalize().unwrap() }
    }
    /// A timeline of 320 x 180 with a recording of 100 frames, each another picture. None: no ffmpeg.
    fn film(name: &str) -> Option<(Kit, String)> {
        let k = Kit::new(name);
        let f = k.dir.join("A.mov");
        let src = "testsrc2=size=320x180:rate=25,trim=end_frame=100,format=gbrp10le,scale=out_color_matrix=bt709:out_range=tv,format=yuv422p10le,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709";
        let made = Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", src, "-f", "lavfi", "-i", "sine=440:r=48000:d=4", "-c:a", "pcm_s16le", "-c:v", "prores_ks", "-profile:v", "3", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-shortest", "-threads", "4"]).arg(&f).status();
        if !made.is_ok_and(|s| s.success()) {
            pn_base::skips::missing("ffmpeg");
            return None;
        }
        let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
        Some((k, m))
    }
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.a.call(&Ctx::none(), tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    fn no(&self, v: Value) -> String {
        self.a.call(&Ctx::none(), "render_in_place", v.clone()).err().map_or_else(|| panic!("{v} was accepted"), |e| format!("{e:#}"))
    }
    /// A clip of the recording, frames [a, b) of it, at the end.
    fn clip(&self, m: &str, a: i64, b: i64) -> Id {
        id(&self.ok("place", json!({"source": {"media": m, "in": a as f64 / 25.0, "out": b as f64 / 25.0}, "mode": "append"}))["video"][0])
    }
    fn title(&self, text: &str) -> Id {
        self.ok("title", json!({"op": "add", "text": text, "at": 0.4, "duration": 1.2}));
        self.seq().video.iter().flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Title).unwrap().id
    }
    fn seq(&self) -> SequenceRef {
        self.a.project().active().unwrap().clone()
    }
    fn get(&self, c: Id) -> ClipRef {
        self.seq().clip(c).unwrap().clone()
    }
    fn picture(&self, f: i64) -> pn_media::Image {
        let s = self.seq();
        let o = RenderOpts { exact: true, quality: Quality::High, ..RenderOpts::new(s.width, s.height) };
        pn_gpu::autorelease(|| self.a.engine.render_frame(&s, s.rate.from_frame(f), &o).unwrap())
    }
    fn pictures(&self, frames: std::ops::Range<i64>) -> Vec<pn_media::Image> {
        frames.map(|f| self.picture(f)).collect()
    }
    /// What makes the project what it is: everything of its file but what is counted.
    fn whole(&self) -> Value {
        let mut v = serde_json::to_value(&*self.a.project()).unwrap();
        for k in ["next_id", "origins", "minor", "ui"] {
            v.as_object_mut().unwrap().remove(k);
        }
        v
    }
    fn waiting(&self) -> usize {
        let p = self.a.project().uuid.clone();
        pending().iter().filter(|x| x.project == p).count()
    }
    fn steps(&self) -> usize {
        self.a.engine.doc.position().0
    }
    fn start(&self, c: Id, more: Value) -> Value {
        let mut v = json!({"op": "start", "clips": [cid(c)], "to": self.dir.join("out").to_string_lossy()});
        more.as_object().unwrap().iter().for_each(|(k, x)| v[k] = x.clone());
        self.ok("render_in_place", v)
    }
    /// The movie that the job would write, by a software encoder, where it would write it.
    fn soft(&self, c: Id, handles: i64, o: &Value) -> PathBuf {
        let p = self.a.project();
        let (q, s, range, _) = alone(&p, &self.seq(), c, handles).unwrap();
        let (q, path) = (Arc::new(q), PathBuf::from(o["jobs"][0]["path"].as_str().unwrap()));
        let x = pending().iter().find(|x| x.path == path).cloned().unwrap();
        let ro = RenderOpts { exact: true, quality: Quality::High, ..Exporter::opts(&q, &s, &settings(pn_media::VideoCodec::Prores422Hq, x.alpha)) };
        assert!(ro.transparent == x.alpha && ro.hide_subtitles && (ro.w, ro.h) == (s.width, s.height));
        let pictures: Vec<pn_media::Image> = (range.0..range.1).map(|f| pn_gpu::autorelease(|| self.a.engine.picture(&pn_render::Plan::build(&q, &s, s.rate.from_frame(f), &ro)).unwrap().image)).collect();
        write(&path, &pictures, x.alpha, s.width, s.height);
        path
    }
    fn done(&self) -> Value {
        self.done_as(&|s| s)
    }
    fn done_as(&self, f: &dyn Fn(JobStatus) -> JobStatus) -> Value {
        let a = Args::new(json!({"op": "status"})).unwrap();
        let p = self.a.project();
        status(&self.a, &a, &p, &|j| Some(f(JobStatus { id: j, state: JobState::Done, ..Default::default() }))).unwrap().json
    }
    /// Rendered and in its place.
    fn bake(&self, c: Id, more: Value) -> Value {
        let o = self.start(c, more.clone());
        self.soft(c, more["handles"].as_i64().unwrap_or(24), &o);
        let r = self.done();
        assert!(r["done"][0]["clip"] == json!(cid(c)) && r["failed"].as_array().unwrap().is_empty(), "{r}");
        o
    }
}
fn id(v: &Value) -> Id {
    v.as_str().unwrap().rsplit(':').next().unwrap().parse().unwrap()
}
/// Pictures as a ProRes movie of 25 frames a second, with the transparency that they have or without: code values as the encoder is given them (Rec. 709, video
/// range and what lies a little beyond it).
fn write(path: &Path, pictures: &[pn_media::Image], alpha: bool, w: u32, h: u32) {
    let (pix, profile) = if alpha { ("yuva444p10le", "4444") } else { ("yuv422p10le", "hq") };
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let part = path.with_extension(format!("{}-{:?}.part.mov", std::process::id(), std::thread::current().id()));
    let mut c = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", pix, "-s", &format!("{w}x{h}"), "-r", "25", "-i", "-", "-vf", "setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709"])
        .args(["-c:v", "prores_ks", "-profile:v", profile, "-qscale:v", "1", "-pix_fmt", pix, "-threads", "4"])
        .arg(&part)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = c.stdin.take().unwrap();
    let (w, h) = (w as usize, h as usize);
    let code = |v: f32| (v.round().clamp(4.0, 1019.0) as u16).to_le_bytes();
    for i in pictures {
        let yuv: Vec<[f32; 3]> = i
            .px
            .iter()
            .map(|p| {
                let y = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
                [y, (p[2] - y) / 1.8556, (p[0] - y) / 1.5748]
            })
            .collect();
        let mut b: Vec<u8> = yuv.iter().flat_map(|v| code(64.0 + 876.0 * v[0])).collect();
        for k in [1, 2] {
            for y in 0..h {
                // (colours of every second point lie on it)
                let at = |x: isize| yuv[y * w + x.clamp(0, w as isize - 1) as usize][k];
                let step = if alpha { 1 } else { 2 };
                b.extend((0..w).step_by(step).flat_map(|x| {
                    let x = x as isize;
                    let v = if alpha { at(x) } else { (at(x - 1) + 2.0 * at(x) + at(x + 1)) / 4.0 };
                    code(512.0 + 896.0 * v)
                }));
            }
        }
        if alpha {
            b.extend(i.px.iter().flat_map(|p| ((p[3].clamp(0.0, 1.0) * 1023.0).round() as u16).to_le_bytes()));
        }
        out.write_all(&b).unwrap();
    }
    drop(out);
    assert!(c.wait().unwrap().success());
    std::fs::rename(&part, path).unwrap();
}
fn near(a: &[pn_media::Image], b: &[pn_media::Image], what: &str) {
    assert_eq!(a.len(), b.len());
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        let d = off(x, y);
        assert!(d.0 < 0.003 && d.1 < 0.02, "{what}: picture {i} is {d:?} off");
    }
}
/// Everything a clip can be: rendered in place it looks as it did in every frame, with all that lies around it; brought back the project is what it was,
/// in one step, also when it was saved and opened meanwhile.
/// Two applications in one process with copies of one project (the same uuid and ids): the status of the one leaves what the other started alone.
#[test]
fn a_render_in_place_is_of_the_application_that_started_it() {
    let _home = pn_base::Home::new();
    let p = Project { uuid: new_uuid(), ..Default::default() };
    let (one, other) = (App::new(Engine::with(Document::new(p.clone()))), App::new(Engine::with(Document::new(p))));
    let path = PathBuf::from(format!("/no/such/{}-{}.mov", one.session, std::process::id()));
    let clip = Arc::new(Clip { id: 5, ..Default::default() });
    pending().push(Pending { app: one.session, project: one.project().uuid.clone(), seq: 1, job: 6, path: path.clone(), head: Time::ZERO, alpha: false, clip, of: 0, checked: Arc::new(Ok(Pictures { before: 0, of: vec![] }).into()), want: 0 });
    let status = |a: &App| a.call(&Ctx::none(), "render_in_place", json!({"op": "status"})).map(|o| o.json).unwrap();
    let there = || pending().iter().any(|x| x.path == path);
    let said = status(&other);
    assert!(said["failed"].as_array().unwrap().is_empty() && there(), "the other application took it: {said}");
    let said = status(&one);
    assert!(said["failed"].to_string().contains("clip:5") && !there(), "{said}");
}
#[test]
fn what_is_rendered_looks_as_it_did_and_comes_back() {
    let _one = one();
    type Make = fn(&Kit, &str) -> Id;
    let cases: [(&str, Make, Value); 14] = [
        ("a graded clip", |k, m| {
            let c = k.clip(m, 30, 60);
            let n = k.ok("grade_node", json!({"op": "add", "clip": cid(c)}))["node"].as_u64().unwrap();
            k.ok("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"exposure": -0.4, "saturation": -50}}));
            k.ok("fx", json!({"op": "add", "target": cid(c), "type": "vignette"}));
            c
        }, json!({})),
        ("a clip that moves", |k, m| {
            let c = k.clip(m, 30, 60);
            for (at, z) in [(0.0, 1.0), (1.0, 1.6)] {
                k.ok("keyframe", json!({"op": "add", "target": cid(c), "param": "zoom", "at": at, "value": [z, z]}));
            }
            c
        }, json!({"codec": "prores422"})),
        ("a clip at double speed", |k, m| {
            let c = k.clip(m, 10, 70);
            k.ok("speed", json!({"op": "set", "clips": [cid(c)], "percent": 200}));
            c
        }, json!({})),
        ("a clip backwards", |k, m| {
            let c = k.clip(m, 30, 60);
            k.ok("speed", json!({"op": "set", "clips": [cid(c)], "reverse": true}));
            c
        }, json!({})),
        ("a frozen clip", |k, m| {
            let c = k.clip(m, 30, 60);
            k.ok("speed", json!({"op": "freeze", "clips": [cid(c)], "at": 0.8}));
            c
        }, json!({})),
        ("a clip of a ramp", |k, m| {
            let c = k.clip(m, 10, 70);
            k.ok("speed", json!({"op": "ramp", "clip": cid(c), "segments": [{"part": 0.5, "percent": 50}, {"part": 0.5, "percent": 180}]}));
            c
        }, json!({})),
        ("a clip that is half of the frame", |k, m| {
            // above another one
            k.clip(m, 60, 90);
            k.ok("track", json!({"op": "add", "kind": "video"}));
            let c = id(&k.ok("place", json!({"source": {"media": m, "in": 1.2, "out": 2.0}, "at": 0.48, "mode": "overwrite", "track": "V2"}))["video"][0]);
            k.ok("param_set", json!({"target": cid(c), "values": {"zoom": [0.5, 0.5], "rotation": 20}}));
            c
        }, json!({"codec": "prores4444"})),
        ("a title", |k, m| {
            k.clip(m, 0, 60);
            k.title("Words 12")
        }, json!({"codec": "prores4444"})),
        ("a generator that shows the time", |k, m| {
            k.clip(m, 0, 10);
            id(&k.ok("place", json!({"source": {"kind": "generator", "generator": "countdown", "duration": "1.2"}, "mode": "append"}))["video"][0])
        }, json!({})),
        ("a compound clip", |k, m| {
            let a = k.clip(m, 10, 30);
            let b = k.clip(m, 50, 70);
            id(&k.ok("compound", json!({"op": "create", "clips": [cid(a), cid(b)], "name": "C", "force": true}))["clip"])
        }, json!({})),
        ("a clip that others decide", |k, m| {
            let c = k.clip(m, 30, 60);
            let t = k.title("x");
            k.ok("param_set", json!({"target": cid(t), "values": {"rotation": 24}}));
            k.ok("param_set", json!({"target": cid(c), "values": {"rotation": {"link": format!("@clip:{t}.rotation * 0.5")}}}));
            k.ok("param_set", json!({"target": cid(c), "values": {"zoom": [2.0, 2.0]}}));
            // (what was linked keeps the value that it had: it is another one now)
            k.ok("param_set", json!({"target": cid(t), "values": {"rotation": 70}}));
            c
        }, json!({})),
        ("the second half of a title", |k, m| {
            k.clip(m, 0, 60);
            let t = k.title("Words");
            k.ok("edit", json!({"op": "split", "clips": [cid(t)], "at": 1.0}));
            let h = k.seq().video.iter().flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Title && c.id != t).unwrap().clone();
            assert!(h.life != Beyond::default(), "a part of a title");
            h.id
        }, json!({"codec": "prores4444"})),
        ("a composition", |k, m| {
            let c = k.clip(m, 30, 60);
            k.ok("comp", json!({"op": "create", "clips": [cid(c)], "name": "Inside"}));
            let x = k.seq().video.iter().flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Comp).unwrap().clone();
            assert_ne!(x.comp, 0);
            x.id
        }, json!({})),
        ("a clip of a group", |k, m| {
            let c = k.clip(m, 30, 60);
            k.ok("grade_group", json!({"op": "add", "name": "G", "clips": [cid(c)]}));
            let of_all = |p: &mut Project| {
                let mut g = ed::default_grade(p);
                g.nodes[0].params.set_f(schemas::node(), "saturation", 0.2)?;
                p.groups[0].post = Some(Arc::new(g));
                Ok(())
            };
            k.a.engine.doc.edit("group", "", of_all).unwrap();
            c
        }, json!({})),
    ];
    for (n, (what, make, set)) in cases.into_iter().enumerate() {
        let Some((k, m)) = Kit::film(&format!("kinds{n}")) else { return };
        // a neighbour, so that the clip is not at the beginning
        k.clip(&m, 0, 12);
        let c = make(&k, &m);
        // what lies around it: the timeline's own effects, sizing and grade, a track's, fades, opacity, a transition
        k.ok("param_set", json!({"target": cid(c), "values": {"opacity": 80}}));
        k.ok("fade", json!({"op": "set", "clips": [cid(c)], "in": 0.2, "out": 0.12}));
        if n % 2 == 0 {
            let mut p = k.a.project().as_ref().clone();
            let q = p.active().unwrap().id;
            let fx = p.new_id();
            // (what finished pictures end with: their white)
            p.color.white = "d60".into();
            let s = p.seq_mut(q).unwrap();
            s.fx.push(Effect::new(fx, "vignette"));
            s.sizing.set_json(schemas::output_sizing(), "zoom", &json!([1.2, 1.2]), None).unwrap();
            k.a.engine.doc.edit("around it", "", |x| {
                *x = p;
                Ok(())
            })
            .unwrap();
        }
        let (was, range) = (k.whole(), {
            let x = k.get(c);
            0..(R.to_frame(x.end()) + 4).min(k.seq().frame_count())
        });
        let before = k.pictures(range.clone());
        // (there is something to see)
        let light: Vec<f32> = before.iter().map(|i| i.px.iter().map(|p| p[1].clamp(0.0, 1.0)).sum::<f32>() / i.px.len() as f32).collect();
        assert!(light.iter().all(|l| *l > 0.01) && light.iter().filter(|l| **l > 0.1).count() * 4 > light.len() * 3, "{what}: {light:.2?}");
        let steps = k.steps();
        k.bake(c, set.clone());
        assert_eq!(k.steps(), steps + 1, "{what}: one step");
        let b = k.get(c);
        assert!(b.kind == ClipKind::Media && b.fx.is_empty() && b.grade.is_none() && b.comp == 0 && b.sequence == 0 && b.shared.is_empty() && b.life == Beyond::default(), "{what}");
        assert_eq!(pn_model::validate::validate(&k.a.project()), Vec::<String>::new(), "{what}");
        near(&before, &k.pictures(range.clone()), what);
        // what is transparent in it counts
        if set["codec"] == "prores4444" {
            let m = b.media;
            k.a.engine.doc.edit("opaque", "", |p| Ok(p.media_mut(m)?.decode.alpha = AlphaMode::Ignore)).unwrap();
            let o = k.picture(28);
            assert!(off(&before[28], &o).0 > 0.02, "{what}: transparent or not, it looks alike");
            k.a.engine.doc.undo();
        }
        // undone it is what it was; brought back it is what it was, in one step; saved and opened as well
        let baked = k.whole();
        k.a.engine.doc.undo();
        assert_eq!(k.whole(), was, "{what}: undone");
        k.a.engine.doc.redo();
        assert_eq!(k.whole(), baked);
        let f = k.dir.join("P.pounce");
        k.ok("project", json!({"op": "save_as", "path": f}));
        k.ok("project", json!({"op": "new", "name": "Other", "discard": true}));
        k.ok("project", json!({"op": "open", "path": f}));
        let steps = k.steps();
        let r = k.ok("render_in_place", json!({"op": "revert", "clips": [cid(c)]}));
        assert_eq!(k.steps(), steps + 1, "{what}: {r}");
        assert_eq!(r["left_the_pool"].as_array().unwrap().len(), 1, "{what}: {r}");
        let mut now = k.whole();
        // (the name of the project is that of its file now)
        for x in ["name", "uuid", "path", "version"] {
            now[x] = was[x].clone();
        }
        assert_eq!(differences(&was, &now, ""), Vec::<String>::new(), "{what}: brought back");
        near(&before, &k.pictures(range), what);
        // the movie is still where it was written
        assert!(Path::new(r["left_the_pool"][0]["file"].as_str().unwrap()).exists());
    }
}
const R: FrameRate = FrameRate::new(25, 1);
/// Where two documents differ.
fn differences(a: &Value, b: &Value, at: &str) -> Vec<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let keys: std::collections::BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            keys.into_iter().flat_map(|k| differences(x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null), &format!("{at}.{k}"))).collect()
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().flat_map(|(i, (x, y))| differences(x, y, &format!("{at}[{i}]"))).collect(),
        _ if a == b => vec![],
        _ => vec![format!("{at}: {a} / {b}")],
    }
}
/// A bake that fails changes nothing: the clip, the project and whatever lies in the folder are what they were, byte for byte, and no half of a movie is
/// left. (Here it fails because the encoder is sealed, or the disk is full, or it is cancelled.)
#[test]
fn a_bake_that_fails_changes_nothing() {
    let _one = one();
    let Some((k, m)) = Kit::film("fails") else { return };
    let c = k.clip(&m, 20, 60);
    k.ok("edit", json!({"op": "rename", "clips": [cid(c)], "name": "Shot 1"}));
    let dir = k.dir.join("out");
    std::fs::create_dir_all(&dir).unwrap();
    // files of the owner that are called what the movie would be called
    let theirs = [format!("Shot 1 {c}.mov"), format!("Shot 1 {c} 2.mov"), "notes.txt".into()].map(|n| dir.join(n));
    theirs.iter().for_each(|f| std::fs::write(f, format!("of the owner: {}", f.display())).unwrap());
    let listed = || {
        let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap())).collect();
        v.sort();
        v
    };
    let (was, steps, files) = (k.whole(), k.steps(), listed());
    let ended = |o: &Value| {
        let j = id(&o["jobs"][0]["job"]);
        let st = k.a.engine.exporter.wait(j, Duration::from_secs(60)).unwrap();
        assert!(!st.live() && st.state != JobState::Done, "{st:?}");
        let r = k.ok("render_in_place", json!({"op": "status"}));
        assert!(r["failed"][0]["clip"] == json!(cid(c)) && r["done"].as_array().unwrap().is_empty(), "{r}");
        // it is told once
        assert!(k.ok("render_in_place", json!({"op": "status"}))["failed"].as_array().unwrap().is_empty());
        assert_eq!((k.whole(), k.steps()), (was.clone(), steps));
        assert_eq!(listed(), files);
        r["failed"][0]["error"].as_str().unwrap().to_string()
    };
    // cancelled before it has begun
    let o = k.start(c, json!({}));
    assert!(!theirs.contains(&PathBuf::from(o["jobs"][0]["path"].as_str().unwrap())), "{o}");
    k.a.engine.exporter.cancel(id(&o["jobs"][0]["job"]));
    ended(&o);
    // the disk is full
    pn_base::output::simulate_full(&dir, Some(1000));
    let o = k.start(c, json!({}));
    ended(&o);
    pn_base::output::simulate_full(&dir, None);
    // its recording is gone
    let f = k.dir.join("A.mov");
    std::fs::rename(&f, k.dir.join("B.mov")).unwrap();
    let e = k.a.call(&Ctx::none(), "render_in_place", json!({"op": "start", "clips": [cid(c)], "to": dir})).map(|o| o.json);
    if let Ok(o) = e {
        ended(&o);
    }
    std::fs::rename(k.dir.join("B.mov"), &f).unwrap();
    assert_eq!((k.whole(), k.steps()), (was, steps));
    assert_eq!(listed(), files);
}
/// "render_in_place op=start does not answer for 120 s and blocks job/status calls meanwhile" (a person who edited a time-lapse of photos over MCP, 0.18.0):
/// start looks at the ends and the middle of the clip and answers; whether it fills the frame in every picture is found while it renders, and said by status.
/// Here it leaves the frame between its ends and its middle.
#[test]
fn start_answers_before_all_pictures_are_looked_at() {
    let _one = one();
    let k = Kit::new("at-once");
    // a time-lapse: photos of 1920 x 1080, each decoded to be looked at
    let d = k.dir.join("tl");
    std::fs::create_dir_all(&d).unwrap();
    let made = Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=25", "-frames:v", "300", "-start_number", "1", "-threads", "2"]).arg(d.join("tl_%04d.jpg")).status();
    if !made.is_ok_and(|s| s.success()) {
        pn_base::skips::missing("ffmpeg");
        return;
    }
    let m = k.ok("media_import", json!({"paths": [d.join("tl_0001.jpg")], "as_sequence": true}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let frames = k.a.project().media.values().find(|x| mid(x.id) == m).unwrap().info.video[0].frames;
    let c = k.clip(&m, 0, frames);
    for (at, x) in [(0.0, 0.0), (3.0, 0.0), (3.4, 2000.0), (4.6, 2000.0), (5.0, 0.0)] {
        k.ok("keyframe", json!({"op": "add", "target": cid(c), "param": "position", "at": at, "value": [x, 0.0]}));
    }
    let t = std::time::Instant::now();
    let o = k.start(c, json!({}));
    let started = t.elapsed();
    let path = PathBuf::from(o["jobs"][0]["path"].as_str().unwrap());
    let x = pending().iter().find(|x| x.path == path).cloned().unwrap();
    while x.checked.get().is_none() && t.elapsed() < Duration::from_secs(180) {
        std::thread::sleep(Duration::from_millis(10))
    }
    let looked = t.elapsed();
    assert!(matches!(x.checked.get(), Some(Err(w)) if w.contains("does not fill the frame")), "{:?}", x.checked.get());
    // (start looked at three of its pictures, the look beside the render at all of them)
    assert!(started * 4 < looked, "start took {started:?}, the look at all of it {looked:?}");
    let r = k.ok("render_in_place", json!({"op": "status"}));
    assert!(r["failed"].to_string().contains("does not fill the frame") && r["done"] == json!([]), "{r}");
}
/// What was rendered is put in the place of the clip only as long as it is that; nothing that is refused or rehearsed is lost.
#[test]
fn it_is_put_in_place_only_where_it_belongs() {
    let _one = one();
    let Some((k, m)) = Kit::film("belongs") else { return };
    let c = k.clip(&m, 20, 50);
    let other = k.clip(&m, 60, 90);
    let n = k.ok("grade_node", json!({"op": "add", "clip": cid(c)}))["node"].as_u64().unwrap();
    let grade = |v: f64| k.ok("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"exposure": v}}));
    grade(-0.5);
    // a rehearsal puts nothing there, and the movie waits
    let o = k.start(c, json!({}));
    k.soft(c, 24, &o);
    let was = k.whole();
    let a = Args::new(json!({"op": "status", "dry_run": true})).unwrap();
    let done = |j: Id| Some(JobStatus { id: j, state: JobState::Done, ..Default::default() });
    let r = status(&k.a, &a, &k.a.project(), &done).unwrap().json;
    assert!(r["done"][0]["clip"] == json!(cid(c)) && k.whole() == was && k.waiting() == 1, "{r}");
    // an edit that is refused (somebody was faster) leaves it waiting, too
    let a = Args::new(json!({"op": "status", "expect_rev": 1})).unwrap();
    assert!(status(&k.a, &a, &k.a.project(), &done).is_err() && k.whole() == was && k.waiting() == 1);
    // moved and trimmed meanwhile it is the same clip; what it shows is what was rendered
    k.ok("edit", json!({"op": "move", "clips": [cid(other)], "dt": "40f"}));
    k.ok("edit", json!({"op": "move", "clips": [cid(c)], "dt": "7f"}));
    let before = k.pictures(7..37);
    let r = k.done();
    assert_eq!(r["done"][0]["clip"], json!(cid(c)), "{r}");
    near(&before, &k.pictures(7..37), "moved");
    k.ok("render_in_place", json!({"op": "revert", "clips": [cid(c)]}));
    near(&before, &k.pictures(7..37), "back");
    // changed meanwhile: it stays what it is, and the movie is named
    let o = k.start(c, json!({}));
    let f = k.soft(c, 24, &o);
    grade(-0.2);
    let was = k.whole();
    let r = k.done();
    assert!(r["failed"][0]["error"].as_str().unwrap().contains("was changed meanwhile") && r["failed"][0]["error"].as_str().unwrap().contains(f.to_str().unwrap()), "{r}");
    assert!(k.whole() == was && f.exists() && k.waiting() == 0);
    // a movie of something else: it is seen
    let o = k.start(c, json!({}));
    let f = PathBuf::from(o["jobs"][0]["path"].as_str().unwrap());
    k.soft(c, 24, &o);
    let i = k.picture(60);
    let dark: Vec<pn_media::Image> = (0..78).map(|_| pn_media::Image { px: i.px.iter().map(|p| [p[0] * 0.9, p[1] * 0.9, p[2] * 0.9, 1.0]).collect(), ..i.clone() }).collect();
    write(&f, &dark, false, 320, 180);
    let was = k.whole();
    let r = k.done();
    assert!(r["failed"][0]["error"].as_str().unwrap().contains("does not look as the clip does"), "{r}");
    assert!(k.whole() == was && f.exists());
    // what cannot be rendered, and why
    let t = k.title("T");
    assert!(k.no(json!({"op": "start", "clips": [cid(t)], "to": k.dir})).contains("prores4444"));
    assert!(k.no(json!({"op": "start", "clips": [cid(c)]})).contains("no place yet"));
    assert!(k.no(json!({"op": "revert", "clips": [cid(c)]})).contains("not rendered in place"));
    let sound = k.seq().audio[0].clips[0].id;
    assert!(k.no(json!({"op": "start", "clips": [cid(sound)], "to": k.dir})).contains("no picture"));
}
/// Handles: as many frames as were asked for where there is material, at each end for itself, and never less than a transition shows. With them the
/// clip is trimmed, slipped and divided, and brought back as the part of the original that it is then; what was rendered twice comes back in two steps.
#[test]
fn handles_and_the_way_back() {
    let _one = one();
    let Some((k, m)) = Kit::film("handles") else { return };
    // frames 5 to 40 of 100: five before, sixty after
    let c = k.clip(&m, 5, 40);
    let d = k.clip(&m, 50, 80);
    k.ok("fx", json!({"op": "add", "target": cid(c), "type": "vignette"}));
    for (at, z) in [(0.0, 1.0), (1.0, 1.6)] {
        k.ok("keyframe", json!({"op": "add", "target": cid(c), "param": "zoom", "at": at, "value": [z, z]}));
    }
    for (want, is) in [(0, (0, 0)), (3, (3, 3)), (24, (5, 24)), (500, (5, 60))] {
        let o = k.start(c, json!({"handles": want}));
        assert_eq!((o["jobs"][0]["handles"][0].as_i64(), o["jobs"][0]["handles"][1].as_i64()), (Some(is.0), Some(is.1)), "{want}: {o}");
        k.a.engine.exporter.wait(id(&o["jobs"][0]["job"]), Duration::from_secs(60));
        k.ok("render_in_place", json!({"op": "status"}));
    }
    // a transition of ten frames in the middle of the cut: five of each side are shown beyond it
    k.ok("transition", json!({"op": "set", "clips": [cid(d)], "edge": "head", "type": "cross_dissolve", "dur": "10f"}));
    let o = k.start(c, json!({"handles": 0}));
    assert_eq!((o["jobs"][0]["handles"][0].as_i64(), o["jobs"][0]["handles"][1].as_i64()), (Some(0), Some(5)), "{o}");
    k.soft(c, 0, &o);
    let before = k.pictures(0..50);
    k.done();
    near(&before, &k.pictures(0..50), "with a transition");
    k.ok("render_in_place", json!({"op": "revert", "clips": [cid(c)]}));
    k.ok("transition", json!({"op": "remove", "clips": [cid(d)], "edge": "head"}));
    k.bake(c, json!({"handles": 500}));
    // the head three frames earlier, the tail ten later, then slipped by two: the original is that
    let start = k.get(c).start;
    k.ok("edit", json!({"op": "move", "clips": [cid(d)], "dt": "100f"}));
    k.ok("edit", json!({"op": "move", "clips": [cid(c)], "dt": "30f"}));
    let len = k.get(c).dur;
    k.ok("trim", json!({"op": "resize", "clip": cid(c), "edge": "head", "delta": "-3f"}));
    k.ok("trim", json!({"op": "resize", "clip": cid(c), "edge": "tail", "delta": "10f"}));
    k.ok("trim", json!({"op": "slip", "clip": cid(c), "delta": "2f"}));
    let b = k.get(c);
    assert_eq!((b.start, b.dur), (start + R.from_frame(27), len + R.from_frame(13)));
    let at = R.to_frame(b.start);
    let before = k.pictures(at..at + 48);
    k.ok("render_in_place", json!({"op": "revert", "clips": [cid(c)]}));
    let x = k.get(c);
    assert_eq!((x.start, x.dur, x.fx.len()), (b.start, b.dur, 1));
    near(&before, &k.pictures(at..at + 48), "trimmed and slipped");
    // divided: each half is a half of the original
    k.a.engine.doc.undo();
    let cut = R.from_frame(at + 20);
    k.ok("edit", json!({"op": "split", "clips": [cid(c)], "at": cut.secs()}));
    let parts: Vec<Id> = k.seq().video[0].clips.iter().filter(|x| x.start >= b.start && x.start < b.end()).map(|x| x.id).collect();
    assert_eq!(parts.len(), 2);
    let r = k.ok("render_in_place", json!({"op": "revert", "clips": [cid(parts[0])]}));
    assert!(r["left_the_pool"].as_array().unwrap().is_empty(), "the other half still uses it: {r}");
    let r = k.ok("render_in_place", json!({"op": "revert", "clips": [cid(parts[1])]}));
    assert_eq!(r["left_the_pool"].as_array().unwrap().len(), 1, "{r}");
    near(&before, &k.pictures(at..at + 48), "halves");
    assert_eq!(pn_model::validate::validate(&k.a.project()), Vec::<String>::new());
    // rendered twice, back in two steps
    let c = k.clip(&m, 10, 40);
    k.ok("fx", json!({"op": "add", "target": cid(c), "type": "vignette"}));
    let first = k.whole();
    k.bake(c, json!({}));
    k.ok("fx", json!({"op": "add", "target": cid(c), "type": "gaussian_blur"}));
    let between = k.whole();
    k.bake(c, json!({}));
    k.ok("render_in_place", json!({"op": "revert", "clips": [cid(c)]}));
    assert_eq!(differences(&between, &k.whole(), ""), Vec::<String>::new());
    k.ok("fx", json!({"op": "clear", "target": cid(c)}));
    k.ok("render_in_place", json!({"op": "revert", "clips": [cid(c)]}));
    assert_eq!(differences(&first, &k.whole(), ""), Vec::<String>::new());
    // an item that somebody has written on stays
    k.bake(c, json!({}));
    let item = k.get(c).media;
    k.ok("media_set", json!({"op": "set", "ids": [mid(item)], "values": {"notes": "keep this"}}));
    let r = k.ok("render_in_place", json!({"op": "revert", "clips": [cid(c)]}));
    assert!(r["left_the_pool"].as_array().unwrap().is_empty() && k.a.project().media.contains_key(&item), "{r}");
}
// ---------------------------------------------------------------- with the encoder
/// The encoder's own movie looks as the clip did in every frame, in every codec, and it comes back.
#[test]
#[ignore = "uses the hardware encoder"]
fn the_movie_of_the_encoder_is_the_clip() {
    let _one = one();
    for (codec, space) in [("prores422_lt", "rec709"), ("prores422", "rec709"), ("prores422_hq", "rec709"), ("prores4444", "rec709"), ("prores4444_xq", "rec709"), ("prores422_hq", "pq"), ("prores4444", "hlg"), ("prores422_hq", "display-p3")] {
        let Some((k, m)) = Kit::film(&format!("encoder-{codec}-{space}")) else { return };
        k.clip(&m, 0, 12);
        let c = k.clip(&m, 20, 60);
        k.ok("color_manage", json!({"op": "set", "values": {"output": space}}));
        let n = k.ok("grade_node", json!({"op": "add", "clip": cid(c)}))["node"].as_u64().unwrap();
        k.ok("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"exposure": -0.4, "saturation": -30}}));
        if codec.starts_with("prores4444") {
            k.ok("param_set", json!({"target": cid(c), "values": {"zoom": [0.6, 0.6], "opacity": 70}}));
        }
        k.ok("fade", json!({"op": "set", "clips": [cid(c)], "in": 0.2, "out": 0.12}));
        let (was, before) = (k.whole(), k.pictures(0..52));
        let o = k.start(c, json!({"codec": codec}));
        let st = k.a.engine.exporter.wait(id(&o["jobs"][0]["job"]), Duration::from_secs(120)).unwrap();
        assert_eq!(st.state, JobState::Done, "{codec} {space}: {}", st.error);
        let r = k.ok("render_in_place", json!({"op": "status"}));
        assert_eq!(r["done"][0]["clip"], json!(cid(c)), "{codec} {space}: {r}");
        let now = k.pictures(0..52);
        let worst = before.iter().zip(&now).map(|(a, b)| off(a, b)).fold((0f32, 0f32), |w, x| (w.0.max(x.0), w.1.max(x.1)));
        println!("{codec} {space}: mean {:.4}, 99 of 100 within {:.4}", worst.0, worst.1);
        assert!(worst.0 < 0.003 && worst.1 < 0.02, "{codec} {space}: {worst:?}");
        k.ok("render_in_place", json!({"op": "revert", "clips": [cid(c)]}));
        assert_eq!(differences(&was, &k.whole(), ""), Vec::<String>::new(), "{codec} {space}");
    }
}
/// Cancelled in the middle, and a disk that becomes full in the middle: nothing is changed, nothing is left, nothing of the owner is touched.
#[test]
#[ignore = "uses the hardware encoder"]
fn a_bake_that_ends_in_the_middle_leaves_nothing() {
    let _one = one();
    let Some((k, m)) = Kit::film("middle") else { return };
    let c = k.clip(&m, 0, 100);
    k.ok("speed", json!({"op": "set", "clips": [cid(c)], "percent": 10}));
    let dir = k.dir.join("out");
    std::fs::create_dir_all(&dir).unwrap();
    let name = k.get(c).name.clone();
    let theirs = dir.join(format!("{} {c}.mov", name));
    std::fs::write(&theirs, "of the owner").unwrap();
    let was = k.whole();
    let listed = || std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>();
    for how in ["cancelled", "full"] {
        if how == "full" {
            pn_base::output::simulate_full(&dir, Some(400_000));
        }
        let o = k.start(c, json!({"codec": "prores4444_xq"}));
        let j = id(&o["jobs"][0]["job"]);
        if how == "cancelled" {
            while k.a.engine.exporter.status(j).is_some_and(|s| s.live() && s.frames_done < 60) {
                std::thread::sleep(Duration::from_millis(5));
            }
            k.a.engine.exporter.cancel(j);
        }
        let st = k.a.engine.exporter.wait(j, Duration::from_secs(120)).unwrap();
        pn_base::output::simulate_full(&dir, None);
        assert!(!st.live() && st.state != JobState::Done && st.frames_done < st.frames_total, "{how}: {st:?}");
        let r = k.ok("render_in_place", json!({"op": "status"}));
        assert_eq!(r["failed"].as_array().unwrap().len(), 1, "{how}: {r}");
        assert_eq!(k.whole(), was, "{how}");
        assert_eq!(listed(), [theirs.file_name().unwrap().to_string_lossy()], "{how}");
        assert_eq!(std::fs::read(&theirs).unwrap(), b"of the owner", "{how}");
    }
}

/// The file of a covered clip, in which nothing covers anybody any more, goes beyond its ends as far as somebody looked at it, and no further.
#[test]
fn a_covered_clip_has_handles_as_far_as_somebody_looked() {
    let Some((k, m)) = Kit::film("covered") else { return };
    let c = k.clip(&m, 40, 60);
    let handles = |c: Id| {
        let (_, s, (a, b), head) = alone(&k.a.project(), &k.seq(), c, 12).unwrap();
        let head = s.rate.to_frame(head);
        (head, b - a - head - s.rate.to_frame(k.seq().clip(c).unwrap().dur))
    };
    assert_eq!(handles(c), (12, 12));
    k.a.engine.doc.edit("cover", "", |p| {
        let s = p.active_sequence;
        let n = ed::add_node(p, s, c, NodeType::Fx, 0, false, false)?;
        ed::mutate_graph(p, s, c, n, |g| {
            let n = g.node_mut(n).unwrap();
            (n.label, n.hides, n.fx) = (format!("{}person:1", ed::COVER), "person:1".into(), "mosaic".into());
            Ok(())
        })?;
        let now = pn_model::looked::Looked::now(p, p.seq(s).unwrap(), c);
        p.clip_mut(s, c)?.looked = now.map(Arc::new);
        Ok(())
    }).unwrap();
    assert_eq!(handles(c), (0, 0));
    k.ok("trim", json!({"op": "ripple", "clip": format!("clip:{c}"), "edge": "head", "delta": 0.2}));
    assert_eq!(handles(c), (5, 0), "as long as it was when it was covered");
}
