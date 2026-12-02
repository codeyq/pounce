//! Pictures of nodes that are kept on disk (`CompNode::keep`). A name says everything a picture is made of: the value (operations, numbers, inputs), the
//! region, the files of its loaders as they are now, how large their frames were decoded, and the version of the formulas. Another one is another name;
//! nothing is ever wrong, what is old is cleared by use.
use super::CompPlan;
use super::ir::{Op, Vid};
use crate::*;
use pn_base::cache;
use pn_media::FrameRef;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

/// Changes when a formula of the graph does: pictures of before are not asked for any more.
const FORMULAS: u64 = 1;
const MAGIC: [u8; 8] = *b"PNNODE01";
/// Bytes on disk at most; pictures being written at once.
const MAX: u64 = 8 << 30;
const WRITING: u32 = 4;
static BUSY: AtomicU32 = AtomicU32::new(0);

const PART: &str = "nodes";
fn dir() -> PathBuf {
    cache_dir().join(PART)
}
fn own(name: u64) -> String {
    format!("{name:016x}.pnnode")
}
fn file(name: u64) -> PathBuf {
    dir().join(own(name))
}
/// The name of a picture; None: a file it is made of cannot be named.
pub(super) fn name(key: u64, frames: &[FrameRef], plan: &CompPlan, v: Vid) -> Option<u64> {
    let mut h = key.to_le_bytes().to_vec();
    h.extend(FORMULAS.to_le_bytes());
    h.extend(env!("CARGO_PKG_VERSION").as_bytes());
    for f in frames {
        // (a proxy, a draft, a concealed frame are other pictures)
        h.extend(format!("{} {} {} {:?}", f.index, f.pb.width(), f.pb.height(), f.concealed).as_bytes())
    }
    let (mut seen, mut todo) = (HashSet::new(), vec![v]);
    let mut files: Vec<Arc<MediaItem>> = vec![];
    while let Some(v) = todo.pop() {
        if !seen.insert(v) {
            continue;
        }
        let x = &plan.ir.vals[v];
        if let Op::Layer(i) = x.op {
            let l = &plan.ir.layers[i].layer;
            if let Some(m) = &l.media {
                files.push(m.clone())
            }
        }
        todo.extend(&x.ins)
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files.dedup_by(|a, b| a.path == b.path);
    let shown: BTreeSet<usize> = frames.iter().map(|x| x.index.max(0) as usize).collect();
    for m in files {
        h.extend(m.path.as_bytes());
        // a sequence is no file: those of the pictures that it is made of are (written again, they are other pictures)
        let all = super::crypto::pictures(&m);
        for f in shown.iter().filter_map(|k| all.get((*k).min(all.len().checked_sub(1)?))).collect::<BTreeSet<_>>() {
            h.extend(f.to_string_lossy().as_bytes());
            h.extend(super::crypto::written(&f.to_string_lossy()).to_le_bytes())
        }
    }
    Some(hash64(&h, 0x6469_736b))
}
pub(super) fn get(name: u64, rect: [i32; 4], q: &Queue) -> Option<Tex> {
    let path = file(name);
    let d = std::fs::read(&path).ok()?;
    let head = d.get(..40)?;
    let num = |i: usize| head.get(8 + i * 4..12 + i * 4).and_then(|b| b.first_chunk::<4>().copied()).map(i32::from_le_bytes);
    let is = [num(0)?, num(1)?, num(2)?, num(3)?];
    let mono = num(4)? == 1;
    let f = if mono { fmt::R16F } else { fmt::RGBA16F };
    let bytes = rect[2].max(0) as usize * rect[3].max(0) as usize * pn_gpu::bytes_per_pixel(f);
    let body = d.get(40..)?;
    // what is damaged is made again
    let sum = head.get(32..40).and_then(|b| b.first_chunk::<8>().copied()).map(u64::from_le_bytes)?;
    if head[..8] != MAGIC || is != rect || body.len() != bytes || hash64(body, FORMULAS) != sum {
        let n = own(name);
        cache::sweep(PART, &|f| f == n);
        return None;
    }
    // it was used: the last to go
    if let Ok(x) = std::fs::File::options().write(true).open(&path) {
        let _ = x.set_modified(std::time::SystemTime::now());
    }
    Some(q.texture_from(rect[2] as u32, rect[3] as u32, f, body))
}
/// Written when the GPU has made it, beside everything else; where too much is being written it is made again another time.
pub(super) fn put(cmd: &mut Cmd, name: u64, t: &Tex, rect: [i32; 4], q: &Queue) {
    if t.format() != fmt::RGBA16F && t.format() != fmt::R16F || BUSY.fetch_add(1, Ordering::SeqCst) >= WRITING {
        if t.format() == fmt::RGBA16F || t.format() == fmt::R16F {
            BUSY.fetch_sub(1, Ordering::SeqCst);
        }
        return;
    }
    let n = t.width() as usize * t.height() as usize * pn_gpu::bytes_per_pixel(t.format());
    let mono = t.format() == fmt::R16F;
    let b = q.buffer(n);
    cmd.copy_to_buffer(t, &b);
    cmd.on_done(move |t| {
        if !t.ok {
            BUSY.fetch_sub(1, Ordering::SeqCst);
            return;
        }
        sys::spawn("pounce.comp.disk", sys::Qos::Utility, move || {
            let body = b.read::<u8>(0, n);
            let mut d = MAGIC.to_vec();
            rect.iter().for_each(|v| d.extend(v.to_le_bytes()));
            d.extend((mono as i32).to_le_bytes());
            d.extend(0i32.to_le_bytes());
            d.extend(hash64(&body, FORMULAS).to_le_bytes());
            d.extend(body);
            let done = std::fs::create_dir_all(dir()).map_err(AnyError::from).and_then(|_| write_atomic(&file(name), &d));
            if let Err(e) = done {
                logw!("render", "a picture of a node is not kept: {e:#}")
            }
            trim();
            BUSY.fetch_sub(1, Ordering::SeqCst);
        });
    });
}
fn trim() {
    cache::trim(PART, MAX, &|f| vec![f.to_string()])
}
/// (pictures, bytes) on disk.
pub fn size() -> (usize, u64) {
    let mut v = (0, 0);
    for f in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
        if f.file_name().to_str().is_some_and(|n| cache::made(PART, n) && n.ends_with(".pnnode"))
            && let Ok(m) = f.metadata()
        {
            v = (v.0 + 1, v.1 + m.len())
        }
    }
    v
}
/// Everything that is kept on disk goes.
pub fn clear() -> usize {
    cache::sweep(PART, &|_| true)
}
/// Waits until what is being written is there (tests).
pub fn finish() {
    for _ in 0..2000 {
        if BUSY.load(Ordering::SeqCst) == 0 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5))
    }
}
