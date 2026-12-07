//! A decoded picture lies in a surface that the decoder fills again as soon as nobody holds it. Whoever hands it to the GPU may let go of it at once: the commands hold it until they
//! have run, however late that is. Decoded are films whose frames are told apart by their pixels, by several readers with hardly any memory for decoded frames; the GPU is
//! held back while they go on, and what it then draws and copies has to be the frames that it was given. Nothing here needs the hardware encoder.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::{Buf, Fence, Fmt, autorelease, bytes_per_pixel, fmt, gpu};
use pn_media::{Ask, Priority, VideoSource, need, open_video};
use pn_model::*;
use pn_render::*;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, mpsc};
use std::time::Duration;

const W: u32 = 640;
const H: u32 = 360;
const R: FrameRate = FrameRate::new(25, 1);
const FRAMES: i64 = 500;
/// Of each reader in each round: pictures that the GPU gets and that are let go of, and those that are decoded while it has not begun with them.
const GIVEN: i64 = 5;
const MORE: i64 = 40;
/// Rounds in which the GPU was late, and how often that is tried.
const ROUNDS: usize = 16;
/// The GPU is held back no longer than this: what holds it for seconds is taken for a fault, and everybody's commands are thrown away with it.
const LATE: Duration = Duration::from_millis(1500);
const TRIES: usize = 60;
const BITS: usize = 16;

/// Frame n is n + `first` in sixteen bits along the top, each a block above its opposite.
fn film(name: &str, first: i64, codec: &[&str]) -> Option<PathBuf> {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/media/fixtures");
    std::fs::create_dir_all(&d).unwrap();
    let to = d.join(name);
    if to.exists() {
        return Some(to);
    }
    let mut s = format!("testsrc2=size={W}x{H}:rate=25,trim=end_frame={FRAMES},drawbox=x=0:y=0:w=iw:h={}:color=black:t=fill", H / 4);
    let (bw, bh) = (W as usize / (BITS + 2), H / 8);
    for k in 0..BITS {
        let (x, e) = (bw + k * bw, format!("gt(mod(floor((n+{first})/{})\\,2)\\,0)", 1 << k));
        s += &format!(",drawbox=x={x}:y=0:w={bw}:h={bh}:color=white:t=fill:enable='{e}',drawbox=x={x}:y={bh}:w={bw}:h={bh}:color=white:t=fill:enable='not({e})'")
    }
    let part = d.join(format!("tmp{}-{name}", std::process::id()));
    let made = Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", &s]).args(codec).args(["-threads", "4", "-timelimit", "600"]).arg(&part).status();
    if !made.is_ok_and(|s| s.success()) {
        pn_base::skips::missing(&format!("{name} (ffmpeg)"));
        return None;
    }
    std::fs::rename(part, &to).unwrap();
    Some(to)
}
fn number(at: impl Fn(usize, usize) -> f64) -> Option<i64> {
    let (bw, bh) = (W as usize / (BITS + 2), H as usize / 8);
    let mut n = 0;
    for k in 0..BITS {
        let x = bw * k + bw * 3 / 2;
        let (a, b) = (at(x, bh / 2), at(x, bh * 3 / 2));
        if (a - b).abs() < 0.35 {
            return None;
        }
        n |= ((a > b) as i64) << k
    }
    Some(n)
}
/// What the GPU was told to make of a picture.
struct Made {
    want: i64,
    drawn: bool,
    row: usize,
    format: Fmt,
    buf: Buf,
    fence: Fence,
}
impl Made {
    fn number(&self) -> Option<i64> {
        let n = bytes_per_pixel(self.format);
        let d = self.buf.read::<u8>(0, self.row * n * (H as usize / 4));
        number(|x, y| {
            let i = (y * self.row + x) * n;
            match self.format {
                Fmt::R8Unorm => d[i] as f64 / 255.0,
                // (green)
                Fmt::RGBA16Float => half::f16::from_le_bytes([d[i + 2], d[i + 3]]).to_f64(),
                _ => u16::from_le_bytes([d[i], d[i + 1]]) as f64 / 65535.0,
            }
        })
    }
}
struct Reader {
    src: Arc<dyn VideoSource>,
    p: ProjectRef,
    seq: Id,
    stream: u64,
    first: i64,
    at: i64,
}
impl Reader {
    fn new(path: &Path, first: i64, stream: u64, at: i64) -> Reader {
        let mut p = Project::default();
        let v = VideoStream { width: W, height: H, coded_w: W, coded_h: H, par: 1.0, rate: R, frames: FRAMES, duration: R.from_frame(FRAMES), bit_depth: 8, chroma: 420, ..Default::default() };
        let info = MediaInfo { video: vec![v], duration: R.from_frame(FRAMES), color_space: "rec709".into(), range_hint: -1, ..Default::default() };
        let media = p.add_media(MediaItem { name: "film".into(), path: path.to_string_lossy().into(), info, ..Default::default() });
        let c = Clip { id: p.new_id(), media, dur: R.from_frame(FRAMES), ..Default::default() };
        let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
        let seq = p.add_sequence(Sequence { width: W, height: H, rate: R, video: vec![Arc::new(t)], ..Default::default() });
        Reader { src: open_video(path, 0, Default::default()).unwrap(), p: Arc::new(p), seq, stream, first, at }
    }
    /// The next one, as a render reads it: what it has passed does not stay.
    fn next(&mut self) -> (i64, pn_media::FrameRef) {
        let i = self.at;
        self.at = (i + 1) % FRAMES;
        self.src.hint_once(self.stream, i, 1, 8, 1);
        let f = need(&[(self.src.clone(), i)], &Ask { prio: Priority::Background, ..Default::default() }).pop().unwrap().unwrap();
        (i, f)
    }
    /// One is given to the GPU, drawn or copied, and let go of.
    fn give(&mut self, drawn: bool) -> Made {
        let q = &gpu().background;
        let (i, f) = self.next();
        let mut cmd = q.cmd("late");
        let tex = if drawn {
            let plan = Plan::build(&self.p, self.p.seq(self.seq).unwrap(), R.from_frame(i), &opts(W, H));
            let t = q.texture(W, H, fmt::RGBA16F);
            let g = f.clone();
            Renderer::global().render(&mut cmd, &plan, &move |_: &Need| Some(g.clone()), &t, q).unwrap();
            t
        } else {
            f.planes[0].clone()
        };
        drop(f);
        let (row, format) = (tex.width() as usize, tex.format());
        let buf = q.buffer(row * bytes_per_pixel(format) * (H as usize / 4));
        cmd.copy_part_to_buffer(&tex, [0, 0, tex.width(), H / 4], &buf);
        drop(tex);
        Made { want: self.first + i, drawn, row, format, buf, fence: cmd.commit() }
    }
}
#[test]
fn what_the_gpu_has_not_read_yet_is_not_decoded_over() {
    let films = [
        film("late-h264.mp4", 1000, &["-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-g", "25", "-bf", "2"]),
        film("late-hevc10.mov", 3000, &["-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "log-level=error:pools=4", "-pix_fmt", "yuv420p10le", "-tag:v", "hvc1", "-g", "25"]),
        film("late-prores.mov", 5000, &["-c:v", "prores_ks", "-profile:v", "1", "-pix_fmt", "yuv422p10le"]),
    ];
    let films: Vec<(PathBuf, i64)> = films.into_iter().zip([1000, 3000, 5000]).filter_map(|(f, n)| Some((f?, n))).collect();
    if films.is_empty() {
        return;
    }
    pn_media::pressure::pretend(Some(0));
    pn_media::cache::set_budget(32 << 20);
    let mut readers: Vec<Reader> = films.iter().enumerate().flat_map(|(k, (f, n))| [(0, 0), (1, FRAMES / 2)].map(|(j, at)| Reader::new(f, *n, (k * 2 + j) as u64 + 1, at))).collect();
    let q = &gpu().background;
    // (the shaders)
    for m in readers.iter_mut().flat_map(|r| [true, false].map(|drawn| r.give(drawn))) {
        m.fence.wait().unwrap();
        assert_eq!(m.number(), Some(m.want), "drawn {}, with nothing to wait for", m.drawn)
    }
    let (mut late, mut seen, mut decoded) = (0, 0, 0);
    for round in 0..TRIES {
        let hold = q.hold().unwrap();
        let held = q.cmd("held").commit();
        let (over, wait) = mpsc::channel::<()>();
        let holder = std::thread::spawn(move || {
            let in_time = wait.recv_timeout(LATE).is_ok();
            drop(hold);
            in_time
        });
        let made: Vec<Made> = std::thread::scope(|s| {
            let all: Vec<_> = readers
                .iter_mut()
                .map(|r| {
                    s.spawn(move || {
                        let v: Vec<Made> = (0..GIVEN).map(|k| autorelease(|| r.give((k + round as i64) % 2 == 0))).collect();
                        (0..MORE).for_each(|_| autorelease(|| drop(r.next())));
                        v
                    })
                })
                .collect();
            all.into_iter().flat_map(|t| t.join().unwrap()).collect()
        });
        decoded += readers.len() as i64 * (GIVEN + MORE);
        // (a round that took longer says nothing)
        let in_time = !held.is_done();
        let _ = over.send(());
        let in_time = holder.join().unwrap() && in_time;
        let _ = held.wait();
        let mut lost = 0;
        for m in &made {
            if !m.fence.wait().is_ok_and(|t| t.ok) {
                lost += 1;
                continue;
            }
            let n = m.number();
            assert_eq!(n, Some(m.want), "round {round}: {} frame {} of the film that begins with {}", if m.drawn { "drawn" } else { "copied" }, m.want % 1000, m.want / 1000 * 1000);
            seen += in_time as usize
        }
        late += (in_time && lost == 0) as usize;
        if late == ROUNDS {
            break;
        }
    }
    println!("{late} rounds, {seen} pictures that the GPU had later than {decoded} were decoded");
    pn_media::cache::set_budget(0);
    pn_media::pressure::pretend(None);
    assert!(late == ROUNDS, "the GPU was late in {late} of {TRIES} rounds only");
}
