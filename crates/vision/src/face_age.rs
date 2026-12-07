//! fx-face-age: the network of a package that changes the apparent age of a face (`forms::Form`: steps of 3 x 3, all at the size of the face), run where the
//! picture is: on the GPU, as a part of the commands that draw it. Pounce has no such network of its own; a person gives one (`nets::install`).
use crate::nets::{self, For, Package};
use half::f16;
use parking_lot::Mutex;
use pn_base::*;
use pn_gpu::{Buf, Cmd, ComputePso, Queue, gpu};
use std::collections::HashMap;
use std::sync::Arc;

pub struct Net {
    side: usize,
    steps: Vec<(usize, usize)>,
    conv: ComputePso,
    k: Vec<(Buf, Buf)>,
    /// Pictures that were made with other numbers are others.
    pub version: u64,
}
/// As `net.metal` has it.
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct U {
    w: u32,
    h: u32,
    i: u32,
    o: u32,
    bend: u32,
}
impl Net {
    pub fn new(p: &Package) -> Result<Net> {
        ensure!(p.is_for == For::FaceAge, "{} is a network for {}, not for the age of faces", p.manifest.id, p.is_for.id());
        let f = &p.manifest.form;
        ensure!(f.bytes(For::FaceAge)? == p.numbers.len(), "the numbers of the network for the age of faces are not whole");
        let steps: Vec<(usize, usize)> = f.steps.iter().map(|s| (s[0] as usize, s[1] as usize)).collect();
        let lib = gpu().compile("vision.net", include_str!("net.metal"))?;
        let v: Vec<f16> = p.numbers.as_chunks::<2>().0.iter().map(|b| f16::from_le_bytes(*b)).collect();
        let (mut at, mut k) = (0, vec![]);
        for &(i, o) in &steps {
            let (w, off) = (&v[at..at + i * o * 9], &v[at + i * o * 9..at + i * o * 9 + o]);
            at += i * o * 9 + o;
            // as the kernel has them: columns of [out / 4][3 x 3][in / 4]
            let mut m = vec![f16::ZERO; i * o * 9];
            for a in 0..o {
                for b in 0..i {
                    for t in 0..9 {
                        m[((a / 4 * 9 + t) * (i / 4) + b / 4) * 16 + b % 4 * 4 + a % 4] = w[(a * i + b) * 9 + t]
                    }
                }
            }
            k.push((gpu().main.buffer_with(&m), gpu().main.buffer_with(off)))
        }
        Ok(Net { side: f.side as usize, steps, conv: gpu().compute_pipeline(&lib, "conv", &[])?, k, version: hash64(p.manifest.sha256.to_lowercase().as_bytes(), 0xface) })
    }
    /// Pixels of the side of the square in which it sees a face.
    pub fn side(&self) -> u32 {
        self.side as u32
    }
    /// Room for what it is given: four channels of `side` x `side` places, as half floats (red, green, blue, amount).
    pub fn room(&self, q: &Queue) -> Buf {
        q.buffer(self.side * self.side * 4 * 2)
    }
    /// What it makes of `a` (`room`): four channels of every place, the first three of which are added to red, green and blue. The kernels run one after
    /// the other.
    pub fn run(&self, cmd: &mut Cmd, q: &Queue, a: &Buf) -> Buf {
        let (s, n) = (self.side, self.steps.len());
        let widest = self.steps.iter().map(|x| x.1).max().unwrap_or(4);
        let room = [0; 2].map(|_| q.buffer(s * s * widest * 2));
        let mut from = a;
        for (k, &(i, o)) in self.steps.iter().enumerate() {
            let to = &room[k % 2];
            cmd.compute("face_age.conv", |e| {
                e.pipeline(&self.conv);
                e.buf(0, from);
                e.buf(1, to);
                e.buf(2, &self.k[k].0);
                e.buf(4, &self.k[k].1);
                // (between steps nothing below 0 is kept; after the last everything is)
                e.data(3, &[U { w: s as u32, h: s as u32, i: (i / 4) as u32, o: (o / 4) as u32, bend: (k + 1 < n) as u32 }]);
                e.dispatch(s, s * (o / 4));
            });
            // (a command is not longer than this: everybody else has a turn in between)
            cmd.did((i * o * 9) as f64 * (s * s) as f64, 4e10);
            from = to
        }
        room[(n - 1) % 2].clone()
    }
}
type Made = Result<Arc<Net>, String>;
/// By the SHA-256 of their numbers: what was made of them, or why nothing could be.
static NETS: Mutex<Option<HashMap<String, Made>>> = Mutex::new(None);
/// The network of the package with these numbers (SHA-256), as it is on this Mac; why not, with what helps. Read once, until packages change (`forget`).
pub fn of(sha256: &str) -> Made {
    let key = sha256.trim().to_lowercase();
    let mut m = NETS.lock();
    let m = m.get_or_insert_default();
    if let Some(x) = m.get(&key) {
        return x.clone();
    }
    let r = nets::given_for(For::FaceAge, &key).and_then(|p| Net::new(&p)).map(Arc::new).map_err(|e| format!("{e:#}"));
    m.insert(key, r.clone());
    r
}
/// Packages are read again when they are asked for.
pub fn forget() {
    *NETS.lock() = None
}
