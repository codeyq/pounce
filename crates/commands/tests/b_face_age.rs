//! fx-face-age: "Model-based apparent-age slider with tracking and consent notice" — "off-face pixels unchanged; temporal stability bound". Rendered people whose
//! heads are where they are put, and a network whose work is known: it adds a quarter of the amount to red and takes half of blue away (as a display shows
//! them), so that inside a face the result is known and outside of it nothing may change.
#[path = "../../vision/tests/common/people.rs"]
#[allow(dead_code)]
mod people;
use people::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_vision::forms::{Form, halves};
use pn_vision::nets::{self, For, Manifest, Package, Words};
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;

const W: u32 = 960;
const H: u32 = 540;
type Px = Vec<[f32; 4]>;
/// What each face is shown in where the masks are shown (`pn_render` face_age: linear, in the colour of each face).
const SHOWN: [[f32; 3]; 2] = [[0.9, 0.25, 0.2], [0.2, 0.75, 0.3]];

struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    clip: String,
    _home: Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        // (the folder that it made, by its name)
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// A network whose work is known (sRGB as a display shows it, `pn_vision::forms::Form`): red + amount / 4, blue - blue / 2, green as it was. `mark` makes its
/// numbers those of one test alone (what is added to the channel that is not used).
fn package(id: &str, mark: f32) -> Package {
    package_of(id, mark, 64, 8)
}
/// The same work, seen in a square of `side` pixels, through steps of `wide` channels.
fn package_of(id: &str, mark: f32, side: u32, wide: usize) -> Package {
    // (only the middle of each 3 x 3: nothing of the places beside)
    let step = |i: usize, o: usize, taps: &[(usize, usize, f32)], bias: &[(usize, f32)]| {
        let mut w = vec![0f32; o * i * 9];
        for (a, b, x) in taps {
            w[(a * i + b) * 9 + 4] = *x
        }
        let mut c = vec![0f32; o];
        for (k, x) in bias {
            c[*k] = *x
        }
        w.extend(c);
        w
    };
    let mut v = vec![];
    // the amount both ways and blue, as nothing below 0 is kept between steps
    v.extend(step(4, wide, &[(0, 3, 1.0), (1, 3, -1.0), (2, 2, 1.0)], &[]));
    v.extend(step(wide, wide, &[(0, 0, 1.0), (1, 1, 1.0), (2, 2, 1.0)], &[]));
    v.extend(step(wide, 4, &[(0, 0, 0.25), (0, 1, -0.25), (2, 2, -0.5)], &[(3, mark)]));
    let numbers = halves(&v);
    let licence = "Anybody may use it for anything.".to_string();
    let manifest = Manifest {
        pounce_network: 1,
        id: id.into(),
        name: Words { en: format!("Ages of {id}"), zh: String::new() },
        version: "1".into(),
        is_for: For::FaceAge.id().into(),
        by: "Somebody".into(),
        made_of: "nothing: its numbers are written by hand".into(),
        licence: "Free".into(),
        licence_sha256: nets::sha256(licence.as_bytes()),
        bytes: numbers.len() as u64,
        sha256: nets::sha256(&numbers),
        needs: Default::default(),
        form: Form { side, steps: vec![[4, wide as u32], [wide as u32, wide as u32], [wide as u32, 4]], ..Default::default() },
    };
    Package { manifest, is_for: For::FaceAge, numbers, licence }
}
fn at(id: usize, head: [f32; 2], size: f32) -> Place {
    Place { who: Person::cast(id), head, size }
}
impl Rig {
    /// A movie of `n` frames of these people at 25 a second (a software encoder), and a clip of all of it; the project works and gives its pictures in Rec. 709
    /// gamma 2.4, so that the pictures of a frame are those that the effect works on (`shown` gives them as the network sees them).
    fn movie(name: &str, n: usize, s: impl Fn(usize) -> Vec<Place>) -> Option<Rig> {
        static CACHE: std::sync::Once = std::sync::Once::new();
        let scratch = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b_face_age");
        CACHE.call_once(|| set_cache_dir(Some(scratch.join(format!("cache-{}", std::process::id())))));
        let dir = scratch.join(format!("{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("p.mp4");
        let Ok(mut child) = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "bgra", "-s", &format!("{W}x{H}"), "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "4", "-preset", "fast", "-qp", "6", "-pix_fmt", "yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"])
            .arg(&file)
            .stdin(Stdio::piped())
            .spawn()
        else {
            pn_base::skips::missing("ffmpeg");
            let _ = std::fs::remove_dir(&dir);
            return None;
        };
        let mut pipe = child.stdin.take().unwrap();
        for i in 0..n {
            pipe.write_all(&portrait(W, H, &s(i), 1.0).bgra).unwrap()
        }
        drop(pipe);
        assert!(child.wait().unwrap().success());
        let _home = Home::new();
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
        p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: W, height: H, rate: FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 5, ..Default::default() })], ..Default::default() });
        let mut r = Rig { app: App::new(Engine::with(Document::new(p))), dir, clip: String::new(), _home };
        let m = r.ok("media_import", json!({"paths": [file]}))["imported"][0]["id"].clone();
        r.clip = r.ok("place", json!({"source": {"media": m, "duration": format!("{n}f")}, "mode": "overwrite", "at": "0", "track": "V1"}))["video"][0].as_str().unwrap().to_string();
        Some(r)
    }
    fn call(&self, tool: &str, a: Value) -> Result<Value, String> {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a)).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }
    #[track_caller]
    fn no(&self, tool: &str, a: Value) -> String {
        match self.call(tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} was done: {o}"),
            Err(e) => e,
        }
    }
    /// A package of this id, in the library of this Mac.
    fn install(&self, id: &str, mark: f32) -> Package {
        self.put(package(id, mark))
    }
    fn put(&self, p: Package) -> Package {
        let id = p.manifest.id.clone();
        let f = self.dir.join(format!("{id}.{}", nets::ENDING));
        std::fs::write(&f, p.write().unwrap()).unwrap();
        self.ok("model", json!({"op": "install", "path": f}));
        p
    }
    fn seq(&self) -> SequenceRef {
        self.app.engine.doc.snapshot().active().unwrap().clone()
    }
    /// Frame `i` of the timeline, and what was said of it.
    fn frame(&self, i: i64) -> (Px, Vec<String>) {
        let o = pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(W, H) };
        let (f, info) = pn_gpu::autorelease(|| self.app.engine.render_frame_info(&self.seq(), FrameRate::new(25, 1).from_frame(i), &o)).unwrap();
        (f.px, info.warnings)
    }
    fn picture(&self, i: i64) -> Px {
        self.frame(i).0
    }
    fn fx(&self, v: Value) -> (String, Value) {
        let o = self.ok("fx", json!({"op": "add", "target": self.clip, "type": "face_age", "values": v}));
        (o["fx"][0].as_str().unwrap().to_string(), o)
    }
    fn set(&self, f: &str, v: Value) {
        self.ok("param_set", json!({"target": f, "values": v}));
    }
    /// How much each face's mask takes at every pixel of frame `i`, by the colours in which the effect shows them.
    fn masks(&self, f: &str, i: i64) -> Vec<[f32; 2]> {
        self.set(f, json!({"show_mask": true}));
        let p = self.picture(i);
        self.set(f, json!({"show_mask": false}));
        p.iter().map(|c| if c[0] >= c[1] { [c[0] / SHOWN[0][0], 0.0] } else { [0.0, c[1] / SHOWN[1][1]] }).collect()
    }
    fn steps(&self) -> usize {
        self.app.engine.doc.history().len()
    }
    /// The points of face `k` (its place in the list) in frame `i`, px of the frame, as the effect is given them: those that `mask op=make` kept.
    fn points(&self, i: i64, k: usize) -> Vec<[f32; 2]> {
        use pn_vision::mask::{MaskTrack, faces, file, piece};
        let fp = self.app.project().media.values().next().expect("the movie").pictured();
        let t = MaskTrack::load(&file(fp, 0, &piece(&faces(), i)), fp).unwrap();
        pn_vision::landmarks::of(&t.get(i).expect("that frame"))[k].as_ref().expect("that face").p.iter().map(|q| [q[0] * W as f32, q[1] * H as f32]).collect()
    }
}
/// What the network of these tests gives to blue at each pixel of a frame (as a display shows it), where the effect gives it the face whose points are `pts`
/// (render fx/face_age.rs): the frame `bare` seen through the square of that face (`Square::of`: four eye distances wide, the eyes level, their middle at (1/2,
/// 15/32) of it), at `side` places a side (`forms::Form::side`), each place the mean of n x n points of the frame between its pixels (`fa_seen`), as a display
/// shows it, kept in half floats; half of blue taken away (the network); and put back at each pixel between the four places nearest to it (`fa_made`).
fn round_trip<'a>(bare: &'a Px, pts: &[[f32; 2]], side: usize) -> impl Fn(usize) -> f32 + 'a {
    use pn_vision::landmarks::{LEFT_EYE, LIPS, Part, RIGHT_EYE};
    let mean = |q: &Part| [0, 1].map(|k| pts[q.0..q.0 + q.1].iter().map(|x| x[k]).sum::<f32>() / q.1 as f32);
    let (mut a, mut b, m) = (mean(&LEFT_EYE), mean(&RIGHT_EYE), mean(&LIPS));
    let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    if (b[0] - a[0]) * (m[1] - mid[1]) - (b[1] - a[1]) * (m[0] - mid[0]) < 0.0 {
        std::mem::swap(&mut a, &mut b)
    }
    let x = [(b[0] - a[0]) * 4.0, (b[1] - a[1]) * 4.0];
    let y = [-x[1], x[0]];
    let o = [mid[0] - x[0] * 0.5 - y[0] * 15.0 / 32.0, mid[1] - x[1] * 0.5 - y[1] * 15.0 / 32.0];
    let k = x[0].hypot(x[1]);
    let n = ((k / side as f32).ceil() as usize).clamp(1, 4);
    // blue of the frame at a place, px (the middles of its pixels at +0.5), between the four nearest pixels; its edge goes on
    let at = |p: [f32; 2]| {
        let f = [p[0] - 0.5, p[1] - 0.5];
        let i = [f[0].floor(), f[1].floor()];
        let w = [f[0] - i[0], f[1] - i[1]];
        let px = |u: f32, v: f32| bare[(v.clamp(0.0, H as f32 - 1.0) as usize) * W as usize + u.clamp(0.0, W as f32 - 1.0) as usize][2];
        (px(i[0], i[1]) * (1.0 - w[0]) + px(i[0] + 1.0, i[1]) * w[0]) * (1.0 - w[1]) + (px(i[0], i[1] + 1.0) * (1.0 - w[0]) + px(i[0] + 1.0, i[1] + 1.0) * w[0]) * w[1]
    };
    let made: Vec<f32> = (0..side * side)
        .map(|g| {
            let mut c = 0.0;
            for j in 0..n {
                for i in 0..n {
                    let s = [((g % side) as f32 + (i as f32 + 0.5) / n as f32) / side as f32, ((g / side) as f32 + (j as f32 + 0.5) / n as f32) / side as f32];
                    c += at([o[0] + x[0] * s[0] + y[0] * s[1], o[1] + x[1] * s[0] + y[1] * s[1]])
                }
            }
            let seen = half::f16::from_f32(shown(c / (n * n) as f32).clamp(0.0, 1.0)).to_f32();
            -0.5 * seen
        })
        .collect();
    move |q: usize| {
        let p = [(q % W as usize) as f32 + 0.5, (q / W as usize) as f32 + 0.5];
        let d = [p[0] - o[0], p[1] - o[1]];
        let k2 = x[0] * x[0] + x[1] * x[1];
        let s = [(d[0] * x[0] + d[1] * x[1]) / k2, (d[0] * y[0] + d[1] * y[1]) / k2];
        let f = [s[0] * side as f32 - 0.5, s[1] * side as f32 - 0.5];
        let i = [f[0].floor(), f[1].floor()];
        let w = [f[0] - i[0], f[1] - i[1]];
        let g = |u: f32, v: f32| made[(v.clamp(0.0, side as f32 - 1.0) as usize) * side + u.clamp(0.0, side as f32 - 1.0) as usize];
        (g(i[0], i[1]) * (1.0 - w[0]) + g(i[0] + 1.0, i[1]) * w[0]) * (1.0 - w[1]) + (g(i[0], i[1] + 1.0) * (1.0 - w[0]) + g(i[0] + 1.0, i[1] + 1.0) * w[0]) * w[1]
    }
}
/// A value of a picture of Rec. 709 gamma 2.4 as the network sees it: its light encoded as sRGB (IEC 61966-2-1, 5.2).
fn shown(v: f32) -> f32 {
    let l = v.max(0.0).powf(2.4);
    if l <= 0.0031308 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 }
}
fn same(a: [f32; 4], b: [f32; 4]) -> bool {
    a.map(f32::to_bits) == b.map(f32::to_bits)
}
fn two(i: usize) -> Vec<Place> {
    vec![at(1, [0.3 + 0.002 * i as f32, 0.45], 0.32), at(2, [0.74, 0.47], 0.22)]
}

/// Every pixel where the masks of all faces are 0 (Show Mask is black) is what it was without the effect, to the bit; the faces themselves changed.
#[test]
fn what_is_not_of_a_face_is_as_it_was() {
    let Some(r) = Rig::movie("off", 10, two) else { return };
    r.install("somebody.ages", 0.001);
    let none: Vec<Px> = [2i64, 7].map(|i| r.picture(i)).to_vec();
    let (f, _) = r.fx(json!({}));
    r.ok("mask", json!({"op": "make", "clip": r.clip}));
    let bare: Vec<Px> = [2i64, 7].map(|i| r.picture(i)).to_vec();
    // (the effect that does nothing gives the picture as it was without it)
    assert!((0..2).all(|k| none[k].iter().zip(&bare[k]).all(|(a, b)| same(*a, *b))));
    r.set(&f, json!({"face_1": 40, "face_2": -60}));
    for (k, i) in [2i64, 7].into_iter().enumerate() {
        let (with, said) = r.frame(i);
        assert!(said.is_empty(), "{said:?}");
        let m = r.masks(&f, i);
        let (mut off, mut kept, mut changed, mut outside) = (0, 0, 0, 0);
        for q in 0..with.len() {
            let none = m[q] == [0.0; 2];
            let differs = !same(with[q], bare[k][q]);
            off += none as usize;
            kept += (none && !differs) as usize;
            changed += differs as usize;
            outside += (differs && none) as usize;
        }
        println!("frame {i}: {off} pixels without a face, {kept} of them as they were; {changed} changed");
        assert!(off > (W * H) as usize / 2 && changed > 6000, "{off} {changed}");
        assert_eq!(outside, 0, "pixels without a face that changed");
    }
}
/// Where a face's mask is whole the network's work is seen as it is: red gains a quarter of the amount, green stays, and blue loses half of what the network
/// saw there: the frame through the square of that face at the network's side and back (`round_trip`). Pixels of red within 0.15 of the ends are left out
/// (the picture keeps 0 to 1 at its output).
#[test]
fn inside_a_face_the_network_does_its_work() {
    let Some(r) = Rig::movie("inside", 8, two) else { return };
    r.install("somebody.inside", 0.002);
    let (f, _) = r.fx(json!({}));
    r.ok("mask", json!({"op": "make", "clip": r.clip}));
    let bare = r.picture(4);
    r.set(&f, json!({"face_1": 40}));
    let with = r.picture(4);
    let m = r.masks(&f, 4);
    let made = round_trip(&bare, &r.points(4, 0), 64);
    let (mut n, mut worst, mut green, mut blue, mut far, mut off, mut beyond) = (0usize, 0f32, 0f32, 0f64, 0usize, 0f32, 0usize);
    let inner = |q: usize| m[q][0] >= 0.999 && (0.15..0.85).contains(&shown(bare[q][0]));
    for q in (0..with.len()).filter(|q| inner(*q)) {
        let d = [0, 1, 2].map(|c| shown(with[q][c]) - shown(bare[q][c]));
        n += 1;
        worst = worst.max((d[0] - 0.1).abs());
        green = green.max(d[1].abs());
        // (against the pixel's own blue: the network sees the face less sharp than the frame is)
        let e = d[2] + 0.5 * shown(bare[q][2]);
        blue += e as f64;
        far += (e.abs() > 0.03) as usize;
        // against what the network saw there (where it takes more blue than the pixel has, the effect goes on below 0 as it does above: so does this)
        let o = shown(with[q][2].abs()).copysign(with[q][2]) - shown(bare[q][2]) - made(q) * m[q][0].min(1.0);
        off = off.max(o.abs());
        beyond += (o.abs() > 0.002) as usize;
    }
    let blue = blue / n as f64;
    println!("{n} pixels where the mask is whole: red off by {worst:.4} at most, green by {green:.4}; blue against its own by {blue:.4} on the mean, {far} by more than 0.03; against the network's round trip by {off:.4} at most, {beyond} by more than 0.002");
    // (numbers of the network and of the pictures between are half floats, a frame has 10 bits: what is left is their rounding, within two steps of 10 bits.
    // Measured on 2026-12-06: 23,631 pixels; red within 0.0006, green 0.0005; blue against the round trip within 0.0005, against its own -0.0046 on the mean.
    // Planted, taken back: what the network made put back half a place beside where it saw it (3 px of the frame): 0.11 at most, 19,877 pixels by more than
    // 0.002; two places: 0.30, 22,567)
    assert!(off < 0.002, "blue against the network's round trip: off by {off} at most, {beyond} of {n} pixels by more than 0.002");
    assert!(n > 3000 && worst < 0.003 && green < 0.003 && blue.abs() < 0.006, "{n} {worst} {green} {blue}");
    // half of it, by the mix
    r.set(&f, json!({"mix": 50}));
    let half = r.picture(4);
    let d: Vec<f32> = (0..with.len()).filter(|q| inner(*q)).map(|q| shown(half[q][0]) - shown(bare[q][0])).collect();
    assert!(d.len() == n && d.iter().all(|x| (x - 0.05).abs() < 0.004), "{:?}", d.iter().fold((9f32, -9f32), |a, x| (a.0.min(*x), a.1.max(*x))));
}
/// The network sees the whole face, as aligned crops of faces are commonly made (FFHQ): the eyes a quarter of its square apart, the chin and the forehead
/// inside. Near the chin, and above the brows, the mask of the face takes what the network made (in a square of half the size both were outside). Face 1
/// (the smaller one: commands judge44b_face).
#[test]
fn the_chin_and_the_forehead_are_seen() {
    use pn_vision::landmarks::{self, CONTOUR, LEFT_EYE, LIPS, Part, RIGHT_EYE};
    let Some(r) = Rig::movie("whole", 4, two) else { return };
    r.install("somebody.whole", 0.003);
    let (f, _) = r.fx(json!({"face_1": 40}));
    r.ok("mask", json!({"op": "make", "clip": r.clip}));
    let m = r.masks(&f, 2);
    // the points of the face in that frame, as they are found in the picture that was encoded (0..1 of it), in pixels
    let found = landmarks::of(&landmarks::maps(&[portrait(W, H, &two(2), 1.0)]).unwrap()[0]);
    {
        let p: Vec<[f32; 2]> = found[0].as_ref().expect("a face").p.iter().map(|q| [q[0] * W as f32, q[1] * H as f32]).collect();
        let mean = |q: &Part| [0, 1].map(|k| p[q.0..q.0 + q.1].iter().map(|x| x[k]).sum::<f32>() / q.1 as f32);
        let (a, b, mouth) = (mean(&LEFT_EYE), mean(&RIGHT_EYE), mean(&LIPS));
        let eyes = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
        let d = (b[0] - a[0]).hypot(b[1] - a[1]);
        let up = [eyes[0] - mouth[0], eyes[1] - mouth[1]];
        let up = [up[0] / up[0].hypot(up[1]), up[1] / up[0].hypot(up[1])];
        let chin = p[CONTOUR.0 + CONTOUR.1 / 2];
        // a tenth of the way from the chin to the eyes, and 0.8 eye distances above them
        let below = [chin[0] + (eyes[0] - chin[0]) * 0.1, chin[1] + (eyes[1] - chin[1]) * 0.1];
        let above = [eyes[0] + up[0] * 0.8 * d, eyes[1] + up[1] * 0.8 * d];
        let at = |q: [f32; 2]| m[q[1] as usize * W as usize + q[0] as usize][0];
        let under = ((chin[0] - eyes[0]) * -up[0] + (chin[1] - eyes[1]) * -up[1]) / d;
        println!("eyes {d:.1} px apart, the chin {under:.2} of that below them; the mask near the chin {:.3}, above the brows {:.3}", at(below), at(above));
        // (measured on 2026-12-06: eyes 108.6 px apart, the chin 1.76 of that below them; the mask 0.976 and 1.000)
        assert!(under > 1.3 && at(below) > 0.5 && at(above) > 0.5, "{under} {} {}", at(below), at(above));
    }
}
/// Each face has its own amount: one older, the other untouched (to the bit), and the other way round.
#[test]
fn each_face_has_its_own_amount() {
    let Some(r) = Rig::movie("each", 8, two) else { return };
    r.install("somebody.each", 0.003);
    let (f, _) = r.fx(json!({}));
    r.ok("mask", json!({"op": "make", "clip": r.clip}));
    let bare = r.picture(4);
    r.set(&f, json!({"face_1": 60}));
    let m = r.masks(&f, 4);
    // what changed in the face of each, and how much its red went up on the mean where its mask is whole
    let seen = |p: &Px| {
        let mut v = [(0usize, 0f64, 0usize); 2];
        for q in 0..p.len() {
            for k in 0..2 {
                if m[q][k] > 0.0 {
                    v[k].0 += !same(p[q], bare[q]) as usize;
                }
                if m[q][k] >= 0.999 && (0.2..0.8).contains(&shown(bare[q][0])) {
                    v[k].1 += (shown(p[q][0]) - shown(bare[q][0])) as f64;
                    v[k].2 += 1
                }
            }
        }
        v.map(|(n, s, k)| (n, s / k.max(1) as f64))
    };
    let first = seen(&r.picture(4));
    r.set(&f, json!({"face_1": 0, "face_2": -60}));
    let second = seen(&r.picture(4));
    println!("face 1 older: {first:?}; face 2 younger: {second:?}");
    assert!(first[0].0 > 3000 && (first[0].1 - 0.15).abs() < 0.004 && first[1].0 == 0, "{first:?}");
    assert!(second[1].0 > 1500 && (second[1].1 + 0.15).abs() < 0.004 && second[0].0 == 0, "{second:?}");
}
/// A face that walks slowly: the mean change that the effect makes inside the face (per pixel of its mask) varies from frame to frame by no more than the
/// bound, the mask (as much of it as there is head) does too, and the change follows the head; a face that comes in grows into it over the three frames that
/// it takes to come (`pn_vision::landmarks`): a third, two thirds, all.
#[test]
fn the_change_is_steady_while_a_face_walks() {
    // nobody until frame 6; then a head that goes to the right and comes a little nearer
    let head = |i: usize| ([0.36 + 0.004 * i as f32, 0.46], 0.26 + 0.001 * i as f32);
    let Some(r) = Rig::movie("walk", 30, |i| if i < 6 { vec![] } else { vec![at(3, head(i).0, head(i).1)] }) else { return };
    r.install("somebody.walk", 0.004);
    let (f, _) = r.fx(json!({}));
    r.ok("mask", json!({"op": "make", "clip": r.clip}));
    let bare: Vec<Px> = (6..30).map(|i| r.picture(i)).collect();
    r.set(&f, json!({"face_1": 60}));
    // of every frame: how much the face counts (its mask at its strongest; Show Mask shows it so much), the mean gain of red inside it (per pixel of the mask as
    // it is when the face counts whole), its mask per square pixel of the head, and how far the middle of the change lies beside the head
    let mut v: Vec<[f64; 4]> = vec![];
    for (k, i) in (6..30).enumerate() {
        let m = r.masks(&f, i);
        let p = r.picture(i);
        let (mut gain, mut area, mut x) = (0f64, 0f64, 0f64);
        for q in 0..p.len() {
            let d = (shown(p[q][0]) - shown(bare[k][q][0])).max(0.0) as f64;
            gain += d;
            area += m[q][0] as f64;
            x += d * ((q % W as usize) as f64 + 0.5)
        }
        let counts = m.iter().map(|m| m[0]).fold(0.0, f32::max) as f64;
        let size = (head(i as usize).1 * H as f32) as f64;
        let area = area / counts.max(1e-6);
        v.push([counts, gain / area.max(1.0), area / (size * size), x / gain.max(1e-9) - (head(i as usize).0[0] * W as f32) as f64]);
    }
    let full = &v[3..];
    let mean = |k: usize| full.iter().map(|x| x[k]).sum::<f64>() / full.len() as f64;
    let (gain, area) = (mean(1), mean(2));
    let ramp: Vec<f64> = v[..3].iter().map(|x| x[1] / gain).collect();
    let steps = |k: usize, of: f64| full.windows(2).map(|w| (w[1][k] - w[0][k]).abs() / of).fold(0.0, f64::max);
    let (step, grows) = (steps(1, gain), steps(2, area));
    let beside = full.iter().map(|x| x[3]).fold((f64::MAX, f64::MIN), |a, x| (a.0.min(x), a.1.max(x)));
    let wobble = full.windows(3).map(|w| (w[2][3] - 2.0 * w[1][3] + w[0][3]).abs()).fold(0.0, f64::max);
    println!("counts {:.3?}", v.iter().map(|x| x[0]).collect::<Vec<_>>());
    println!("mean gain inside {gain:.4}; coming in {ramp:.3?}; largest step from frame to frame {:.2} % of the gain, {:.2} % of the mask; the middle of the change beside the head {beside:.1?} px, wobbles by {wobble:.2} px", step * 100.0, grows * 100.0);
    // (measured on 2026-12-06: the counts 1/3, 2/3, 1 and the gain with them; steps of the gain from frame to frame of less than 0.01 %, of the mask 3.3 %; the
    // middle of the change within 0.8 px of the head, a wobble of 0.22 px)
    assert!(v[..3].iter().zip([1.0 / 3.0, 2.0 / 3.0, 1.0]).all(|(x, c)| (x[0] - c).abs() < 0.01), "{v:?}");
    assert!(ramp.iter().zip([1.0 / 3.0, 2.0 / 3.0, 1.0]).all(|(a, b)| (a - b).abs() < 0.03), "{ramp:?}");
    assert!(step < 0.01 && grows < 0.05 && wobble < 1.5 && beside.1 - beside.0 < 4.0, "{step} {grows} {wobble} {beside:?}");
}
/// Without a network for it on this Mac the effect is refused with what helps; with one the project takes it in the same step, and says so; of several the
/// first by id. Where the project's network is gone, the picture is as it was and the picture says why.
#[test]
fn the_network_is_asked_for_and_taken() {
    let Some(r) = Rig::movie("asked", 6, two) else { return };
    let n = r.steps();
    let e = r.no("fx", json!({"op": "add", "target": r.clip, "type": "face_age"}));
    assert!(e.contains("no network for the age of faces") && e.contains("none of its own and downloads none") && e.contains("model(op=install") && e.contains("nothing was added"), "{e}");
    assert!(r.steps() == n && r.seq().video[0].clips[0].fx.is_empty() && r.app.project().networks.is_empty());
    r.install("somebody.b", 0.005);
    r.install("somebody.a", 0.006);
    let (f, o) = r.fx(json!({}));
    assert!(o["network"]["uses"] == "somebody.a" && o["network"]["others"] == json!(["somebody.b"]) && o["network"]["note"].as_str().unwrap().contains("same undo step"), "{o}");
    assert_eq!(r.app.project().networks["face_age"].sha256, package("somebody.a", 0.006).manifest.sha256);
    assert_eq!(r.steps(), n + 1);
    r.ok("mask", json!({"op": "make", "clip": r.clip}));
    let bare = r.picture(3);
    r.set(&f, json!({"face_1": 60, "face_2": 60}));
    let (with, said) = r.frame(3);
    assert!(said.is_empty() && with != bare, "{said:?}");
    // the same frame of another network is another one
    let key = |r: &Rig| pn_render::Plan::build(&r.app.project(), &r.seq(), FrameRate::new(25, 1).from_frame(3), &pn_render::RenderOpts::new(W, H)).identity().unwrap().key;
    let k = key(&r);
    r.ok("model", json!({"op": "use", "id": "somebody.b"}));
    assert!(key(&r) != k && r.picture(3) == with, "another network of the same work: the same picture, another identity");
    r.ok("model", json!({"op": "use", "id": "somebody.a"}));
    assert_eq!(key(&r), k);
    // gone from this Mac: faces keep their age, and that is said with the picture and of the project
    r.ok("model", json!({"op": "remove", "id": "somebody.a"}));
    let (gone, said) = r.frame(3);
    assert!(gone.iter().zip(&bare).all(|(a, b)| same(*a, *b)), "the picture is as it was");
    let w = said.join(" ");
    assert!(w.contains("Ages of somebody.a") && w.contains("cannot be used") && w.contains("faces keep their age") && w.contains("model(op=install"), "{said:?}");
    let v = r.ok("project", json!({"op": "validate"})).to_string();
    assert!(v.contains("Ages of somebody.a") && v.contains("faces keep their age"), "{v}");
    assert!(key(&r) != k);
    // another one that is there is still taken by the project's word only
    r.ok("fx", json!({"op": "remove", "fx": f}));
    let (_, o) = r.fx(json!({}));
    assert!(o["network"].is_null() && o["warnings"].to_string().contains("not on this Mac"), "{o}");
}
/// The notice is said where the effect is new to a clip, and only there; undo takes the effect and the network back in one step, to the byte.
#[test]
fn the_notice_once_a_clip_and_one_undo() {
    let Some(r) = Rig::movie("notice", 6, two) else { return };
    r.install("somebody.notice", 0.007);
    let before = pn_model::serialize::project_value(&r.app.project()).unwrap();
    let (f, o) = r.fx(json!({"face_1": 30}));
    assert_eq!(o["notice"], pn_commands::tools::FACE_AGE_NOTICE, "{o}");
    assert!(o["notice"].as_str().unwrap().contains("consent"));
    let (_, again) = r.fx(json!({"face_2": 30}));
    assert!(again["notice"].is_null() && again["network"].is_null(), "{again}");
    r.ok("history", json!({"op": "undo"}));
    r.ok("history", json!({"op": "undo"}));
    assert_eq!(pn_model::serialize::project_value(&r.app.project()).unwrap(), before, "taken back to the byte");
    assert!(r.app.project().networks.is_empty());
    r.ok("history", json!({"op": "redo"}));
    assert!(r.app.project().networks.contains_key("face_age") && r.seq().video[0].clips[0].fx[0].id.to_string() == f[3..]);
    // a clip of its own hears it again
    r.ok("edit", json!({"op": "split", "clips": [r.clip], "at": "3f"}));
    let second = format!("clip:{}", r.seq().video[0].clips[1].id);
    r.ok("fx", json!({"op": "remove", "fx": format!("fx:{}", r.seq().video[0].clips[1].fx[0].id)}));
    let o = r.ok("fx", json!({"op": "add", "target": second, "type": "face_age"}));
    assert_eq!(o["notice"], pn_commands::tools::FACE_AGE_NOTICE);
}
/// The content credentials of the film name the network that changed apparent ages, and that it did.
#[test]
fn the_credentials_say_it() {
    let Some(r) = Rig::movie("credentials", 6, two) else { return };
    r.install("somebody.credited", 0.008);
    r.fx(json!({"face_1": 30}));
    let film = r.ok("deliver", json!({"op": "credentials"}))["film"].clone();
    let x = film.as_array().unwrap().iter().find(|x| x["what"] == "age").unwrap_or_else(|| panic!("{film}"));
    assert_eq!(x["by"], "Ages of somebody.credited (network of face age)", "{film}");
    assert!(x["seconds"].to_string().contains("0.0"), "{film}");
}
/// What it costs, measured (it fails at nothing): a frame of 960 x 540 with two faces without the effect and with it, by the network of these tests (64 px, 8
/// channels) and by one of 256 px and 32 channels, one after the other in turns; the median of each.
#[test]
#[ignore]
fn what_it_costs() {
    let Some(r) = Rig::movie("cost", 6, two) else { return };
    r.install("somebody.small", 0.009);
    r.put(package_of("somebody.large", 0.010, 256, 32));
    let (f, _) = r.fx(json!({"face_1": 40, "face_2": 40}));
    r.ok("mask", json!({"op": "make", "clip": r.clip}));
    let time = |r: &Rig| {
        let t = std::time::Instant::now();
        r.picture(3);
        t.elapsed().as_secs_f64() * 1000.0
    };
    let mut v: [Vec<f64>; 3] = Default::default();
    for _ in 0..12 {
        for (k, how) in [(0, None), (1, Some("somebody.small")), (2, Some("somebody.large"))] {
            match how {
                None => _ = r.ok("fx", json!({"op": "disable", "fx": f})),
                Some(id) => {
                    r.ok("fx", json!({"op": "enable", "fx": f}));
                    r.ok("model", json!({"op": "use", "id": id}));
                }
            }
            r.picture(3);
            v[k].push(time(&r))
        }
    }
    let median = |v: &mut Vec<f64>| { v.sort_by(f64::total_cmp); v[v.len() / 2] };
    let [a, b, c] = v.map(|mut x| median(&mut x));
    let load = std::fs::read_to_string("/proc/loadavg").unwrap_or_else(|_| String::from_utf8_lossy(&Command::new("sysctl").args(["-n", "vm.loadavg"]).output().map(|o| o.stdout).unwrap_or_default()).into_owned());
    println!("a frame: {a:.1} ms without, {b:.1} ms with the network of 64 px, {c:.1} ms with one of 256 px and 32 channels (load {})", load.trim());
}
