//! Sound fields as they are heard (aud-ambisonics): a recording of an ambisonic sound field (AmbiX, N3D or FuMa, order 1 to 3, as its file says) is
//! turned as its clip says (Turn, Tilt, Roll, keyed like every parameter) and decoded for the loudspeakers of its track: stereo, 5.1 or 7.1 pair by
//! pair. Fields of several recordings and orders are mixed where they are decoded, which is the same as mixing them first: both are linear. While the
//! listener asks for it, a field that comes to two channels is heard binaurally instead, turned against the head (`device::head`, or a turn that the
//! person sets); renders never are. `field` is the mathematics.
use crate::device::head;
use crate::field::{self, Binaural, Format, Layout, Turner};
use crate::source::ChannelMap;
use parking_lot::Mutex;
use pn_model::ChannelFormat;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};

/// The order and format of the channels of a stream as its file names them ("ambisonic 3", "ambisonic 2 n3d", "ambisonic 1 b-format").
pub fn of(layout: &str, channels: usize) -> Option<(usize, Format)> {
    let mut w = layout.strip_prefix("ambisonic")?.split_whitespace();
    let order: usize = w.next()?.parse().ok()?;
    let format = match w.next() {
        None => Format::AmbiX,
        Some("n3d") => Format::N3D,
        Some("b-format") => Format::FuMa,
        _ => return None,
    };
    ((1..=field::MAX_ORDER).contains(&order) && channels >= field::channels(order)).then_some((order, format))
}
/// The same of a stream of a medium, as it is heard: what its file says, or what was chosen in its Decode (`MediaItem::sound_layout`).
pub fn field_of(m: &pn_model::MediaItem, stream: u32) -> Option<(usize, Format)> {
    let a = m.info.audio.get(stream as usize)?;
    of(&m.sound_layout(stream), a.channels as usize)
}
/// Decoders are made once for an order and loudspeakers (they are refined numerically).
fn decoder(order: usize, f: ChannelFormat) -> Arc<Vec<f64>> {
    static MADE: Mutex<Option<HashMap<(usize, u8), Arc<Vec<f64>>>>> = Mutex::new(None);
    let k = match f {
        ChannelFormat::Surround51 => 1,
        ChannelFormat::Surround71 => 2,
        _ => 0,
    };
    let mut m = MADE.lock();
    m.get_or_insert_default()
        .entry((order, k))
        .or_insert_with(|| {
            let l = match k {
                1 => Layout::surround_5_1(),
                2 => Layout::surround_7_1(),
                _ => Layout::stereo(),
            };
            Arc::new(field::decoder(order, &l))
        })
        .clone()
}

/// The loudspeakers of a track for a field of an order (as `decoder`; a mono track has the mean of two, twice), and the first of a pair of it (0: what it
/// is folded to).
pub(crate) fn speakers(order: usize, f: ChannelFormat, pair: usize) -> (Arc<Vec<f64>>, usize) {
    let c = field::channels(order);
    match (f, pair) {
        (ChannelFormat::Surround51 | ChannelFormat::Surround71, k) if k > 0 => (decoder(order, f), 2 * (k - 1)),
        (ChannelFormat::Mono, _) => {
            let d = decoder(order, ChannelFormat::Stereo);
            let m: Vec<f64> = (0..2 * c).map(|k| 0.5 * (d[k % c] + d[c + k % c])).collect();
            (Arc::new(m), 0)
        }
        _ => (decoder(order, ChannelFormat::Stereo), 0),
    }
}

// ------------------------------------------------------------------ the listener
static BINAURAL: AtomicBool = AtomicBool::new(false);
static FOLLOW: AtomicBool = AtomicBool::new(false);
static TURN: [AtomicU64; 3] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
/// How sound fields are heard on headphones.
#[derive(Copy, Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Monitor {
    pub binaural: bool,
    /// The head is followed where headphones say where it is.
    pub follow: bool,
    /// Yaw, pitch, roll in degrees that the person set: where the head points when it is not followed.
    pub turn: [f64; 3],
    pub tracking: head::Tracking,
}
pub fn monitor() -> Monitor {
    Monitor {
        binaural: BINAURAL.load(Acquire),
        follow: FOLLOW.load(Acquire),
        turn: [0, 1, 2].map(|i| f64::from_bits(TURN[i].load(Acquire)).to_degrees()),
        tracking: head::state(),
    }
}
/// Changes it; following the head is asked of the system here.
pub fn set_monitor(binaural: bool, follow: bool, turn: [f64; 3]) -> Monitor {
    BINAURAL.store(binaural, Release);
    FOLLOW.store(follow, Release);
    for (k, v) in turn.into_iter().enumerate() {
        TURN[k].store(v.to_radians().to_bits(), Release)
    }
    head::follow(follow && binaural);
    monitor()
}
/// Sound fields are heard binaurally now.
pub(crate) fn on_headphones() -> bool {
    BINAURAL.load(Relaxed)
}
/// Where the head points, in radians.
pub(crate) fn head_now() -> [f64; 3] {
    let set = [0, 1, 2].map(|i| f64::from_bits(TURN[i].load(Acquire)));
    if FOLLOW.load(Acquire) { head::turn().unwrap_or(set) } else { set }
}

// ------------------------------------------------------------------ one voice
/// What a voice of a sound field keeps: the channels of the file into AmbiX, the turn of its clip, the two rows of the decoder of its pair, and for
/// what is folded to two channels while it plays, a binaural renderer. What turns while it plays goes from one block to the next without a step: the
/// matrices are those of the last frame that was read (`turned`, `matrix`) and of the last one that is read next (`to`, `goal`).
pub(crate) struct Heard {
    order: usize,
    nch: usize,
    /// Channels of the file into AmbiX: field channels × file channels.
    conv: Vec<f64>,
    /// Two loudspeakers of the decoder: 2 × field channels.
    rows: [Vec<f64>; 2],
    turner: Turner,
    turn: [f64; 3],
    rot: Vec<f64>,
    /// Turned and converted: field channels × file channels.
    turned: Vec<f64>,
    to: Vec<f64>,
    /// What goes to the two outputs from each channel of the file.
    matrix: Vec<[f32; 2]>,
    goal: Vec<[f32; 2]>,
    moving: bool,
    /// Nothing was read yet: there is nothing to come from.
    fresh: bool,
    binaural: Option<Box<Binaural>>,
    head: [f64; 3],
    split: Vec<Vec<f32>>,
}
impl Heard {
    /// `pair`: 0 folded to two channels, k the k-th pair of a track that keeps them; `live`: what is played, not rendered.
    pub fn new(order: usize, format: Format, nch: usize, f: ChannelFormat, pair: usize, live: bool, rate: u32) -> Heard {
        let c = field::channels(order);
        let mut conv = vec![0.0; c * nch];
        let (mut e, mut o) = (vec![0f32; c], vec![0f32; c]);
        for j in 0..c.min(nch) {
            e.fill(0.0);
            e[j] = 1.0;
            field::to_ambix(format, order, &e, &mut o);
            for (i, v) in o.iter().enumerate() {
                conv[i * nch + j] = *v as f64
            }
        }
        let (dec, first) = speakers(order, f, pair);
        let rows = [first, first + 1].map(|s| dec.get(s * c..(s + 1) * c).map_or_else(|| vec![0.0; c], <[f64]>::to_vec));
        let binaural = (live && pair == 0 && f != ChannelFormat::Mono).then(|| Box::new(binaural(order, rate)));
        let mut h = Heard {
            order,
            nch,
            conv,
            rows,
            turner: Turner::new(order),
            turn: [f64::NAN; 3],
            rot: vec![0.0; c * c],
            turned: vec![0.0; c * nch],
            to: vec![0.0; c * nch],
            matrix: vec![[0.0; 2]; nch],
            goal: vec![[0.0; 2]; nch],
            moving: false,
            fresh: true,
            binaural,
            head: [f64::NAN; 3],
            split: (0..c).map(|_| vec![0.0; 512]).collect(),
        };
        h.aim([0.0; 3]);
        h.arrive();
        h
    }
    /// For a field mix of AmbiX of order `to`: its channels 2k and 2k + 1 (from 0) of this field, turned as the clip says. Channels that one of a
    /// lower order lacks are silent, and those above `to` are left out.
    pub fn ambix(order: usize, format: Format, nch: usize, to: usize, k: usize) -> Heard {
        let mut h = Heard::new(order, format, nch, ChannelFormat::Stereo, 0, false, 48_000);
        let c = field::channels(order);
        h.rows = [2 * k, 2 * k + 1].map(|n| (0..c).map(|i| if i == n && n < field::channels(to) { 1.0 } else { 0.0 }).collect());
        h.turn = [f64::NAN; 3];
        h.aim([0.0; 3]);
        h.arrive();
        h
    }
    /// The turn of its clip where the next frames begin and where they end, in degrees; nothing is made again while it stays.
    pub fn set_turn(&mut self, from: [f64; 3], to: [f64; 3]) {
        if self.fresh {
            self.aim(from);
            self.arrive();
        }
        self.aim(to);
    }
    fn aim(&mut self, deg: [f64; 3]) {
        if deg == self.turn {
            return;
        }
        self.turn = deg;
        let c = field::channels(self.order);
        let [y, p, r] = deg.map(f64::to_radians);
        self.turner.matrix(y, p, r, &mut self.rot);
        for i in 0..c {
            for j in 0..self.nch {
                self.to[i * self.nch + j] = (0..c).map(|k| self.rot[i * c + k] * self.conv[k * self.nch + j]).sum();
            }
        }
        for j in 0..self.nch {
            let g = |o: usize| (0..c).map(|i| self.rows[o][i] * self.to[i * self.nch + j]).sum::<f64>() as f32;
            self.goal[j] = [g(0), g(1)];
        }
        self.moving = true;
    }
    /// It is turned as it was to be.
    fn arrive(&mut self) {
        if std::mem::take(&mut self.moving) {
            self.turned.copy_from_slice(&self.to);
            self.matrix.copy_from_slice(&self.goal);
        }
    }
    /// Frames of the file (interleaved) as they are heard, frame `at` and those behind it of `of` that are read at once; `back`: they are played backwards.
    pub fn hear(&mut self, x: &[f32], l: &mut [f32], r: &mut [f32], at: usize, of: usize, back: bool) {
        self.fresh = false;
        // how far it is turned at frame i of these
        let t = |i: usize| (if back { of - 1 - (at + i) } else { at + i }) as f64 / of as f64;
        if self.binaural.is_some() && BINAURAL.load(Relaxed) {
            self.ears(x, l, r, &t);
        } else if self.moving {
            for (i, (f, (l, r))) in x.chunks_exact(self.nch).zip(l.iter_mut().zip(r.iter_mut())).enumerate() {
                let (t, mut y) = (t(i) as f32, [0.0f32; 2]);
                for (v, (a, z)) in f.iter().zip(self.matrix.iter().zip(&self.goal)) {
                    y[0] += v * (a[0] + t * (z[0] - a[0]));
                    y[1] += v * (a[1] + t * (z[1] - a[1]));
                }
                (*l, *r) = (y[0], y[1]);
            }
        } else {
            ChannelMap::apply_matrix(&self.matrix, x, self.nch, l, r);
        }
        if at + l.len() >= of {
            self.arrive();
        }
    }
    /// The two ears.
    fn ears(&mut self, x: &[f32], l: &mut [f32], r: &mut [f32], t: &dyn Fn(usize) -> f64) {
        let Some(b) = self.binaural.as_deref_mut() else { return };
        let head = head_now();
        if head != self.head {
            self.head = head;
            b.set_head(head[0], head[1], head[2]);
        }
        let (c, nch) = (field::channels(self.order), self.nch);
        for (at, (l, r)) in l.chunks_mut(512).zip(r.chunks_mut(512)).enumerate() {
            let n = l.len();
            for (i, ch) in self.split.iter_mut().enumerate().take(c) {
                let (row, to) = (&self.turned[i * nch..(i + 1) * nch], &self.to[i * nch..(i + 1) * nch]);
                for (k, v) in ch[..n].iter_mut().enumerate() {
                    let f = &x[(at * 512 + k) * nch..(at * 512 + k + 1) * nch];
                    let was = f.iter().zip(row).map(|(a, g)| *a as f64 * g).sum::<f64>();
                    *v = if self.moving {
                        let next = f.iter().zip(to).map(|(a, g)| *a as f64 * g).sum::<f64>();
                        was + t(at * 512 + k) * (next - was)
                    } else {
                        was
                    } as f32;
                }
            }
            let refs: [&[f32]; 16] = std::array::from_fn(|i| if i < c { &self.split[i][..n] } else { &[][..] });
            b.process(&refs[..c], l, r);
        }
    }
}
/// Makes the decoders and the binaural renderer of an order ahead, on a thread of its own, once: the first block that plays a field does not wait for
/// them (the decoders of 5.1 and 7.1 are refined numerically, which takes tens of milliseconds).
pub fn prepare(order: usize, rate: u32) {
    static ASKED: Mutex<Vec<(usize, u32)>> = Mutex::new(Vec::new());
    {
        let mut asked = ASKED.lock();
        if asked.contains(&(order, rate)) {
            return;
        }
        asked.push((order, rate));
    }
    let _ = std::thread::Builder::new().name("sound-field".into()).spawn(move || {
        for f in [ChannelFormat::Stereo, ChannelFormat::Surround51, ChannelFormat::Surround71] {
            decoder(order, f);
        }
        binaural(order, rate);
    });
}
/// A renderer for an order and a rate, made once and copied for every voice.
pub(crate) fn binaural(order: usize, rate: u32) -> Binaural {
    static MADE: Mutex<Option<HashMap<(usize, u32), Binaural>>> = Mutex::new(None);
    let mut m = MADE.lock();
    m.get_or_insert_default().entry((order, rate)).or_insert_with(|| Binaural::new(order, rate as f64)).clone()
}
