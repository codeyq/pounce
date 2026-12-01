//! Main outputs of more than two channels. What is summed is a bed: one to four pairs of channels,
//!
//!   L R   C LFE   Ls Rs   Lrs Rrs       (5.1 has the first three; 7.1 has Lss Rss in the place of Ls Rs)
//!
//! A track is two channels up to its fader. Behind it, where its way ends in a bed, `matrix` says how much of each of the two goes to every channel. The
//! law: what both sides have in common (M) moves as one point between neighbouring loudspeakers with constant power, left to right and front to back; what
//! they differ in (S) stays left against right. With full divergence the middle is made by L and R alone, as in stereo: a track that nobody has placed is L
//! and R exactly. Without any divergence the centre alone makes the middle, and the stereo that is made of the bed is what stereo would have been; between the
//! two the same sound comes from three loudspeakers, whose powers add in a room and whose amplitudes add in that stereo: it is up to 3 dB louder there.
use crate::dsp::math::fader;
use crate::dsp::{Block, Q};
use crate::strip::pan_gains;
use pn_model::{BedChannels, ChannelFormat};

/// Pairs that a bed has at most.
pub const PAIRS: usize = 4;
pub const CHANNELS: usize = 2 * PAIRS;
pub type Bed = [Block; PAIRS];
pub const SILENT: Bed = [Block::ZERO; PAIRS];
/// What of the left and of the right of a track goes to each channel.
pub type Matrix = [[f32; 2]; CHANNELS];
pub const NOTHING: Matrix = [[0.0; 2]; CHANNELS];

/// Where a track is, and how loud.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Place {
    /// Factor of the fader.
    pub volume: f32,
    /// -100 left to 100 right.
    pub pan: f32,
    /// 0 mono, 1 as it is.
    pub width: f32,
    /// -100 front to 100 back.
    pub depth: f32,
    /// 0: the middle comes from the centre alone, 1: from L and R.
    pub divergence: f32,
    /// Factor of what goes to the LFE.
    pub lfe: f32,
}
impl Default for Place {
    fn default() -> Self {
        Place { volume: 1.0, pan: 0.0, width: 1.0, depth: -100.0, divergence: 1.0, lfe: 0.0 }
    }
}
/// Level of the fader of the LFE as a factor.
pub fn lfe(db: f32) -> f32 {
    fader(db)
}
/// Shares of front, side and back: their squares are 1.
fn rows(f: ChannelFormat, depth: f32) -> [f32; 3] {
    let u = ((depth.clamp(-100.0, 100.0) + 100.0) / 200.0) as f64;
    let cross = |x: f64| -> [f32; 2] {
        let t = x.clamp(0.0, 1.0) * std::f64::consts::FRAC_PI_2;
        if x <= 0.0 {
            [1.0, 0.0]
        } else if x >= 1.0 {
            [0.0, 1.0]
        } else {
            [t.cos() as f32, t.sin() as f32]
        }
    };
    match f {
        ChannelFormat::Surround71 if u <= 0.5 => {
            let [a, b] = cross(2.0 * u);
            [a, b, 0.0]
        }
        ChannelFormat::Surround71 => {
            let [a, b] = cross(2.0 * u - 1.0);
            [0.0, a, b]
        }
        ChannelFormat::Surround51 => {
            let [a, b] = cross(u);
            [a, b, 0.0]
        }
        _ => [1.0, 0.0, 0.0],
    }
}
/// How much of the two channels of a track goes to the channels of a bed.
pub fn matrix(f: ChannelFormat, p: &Place) -> Matrix {
    let mut m = NOTHING;
    let [gl, gr] = pan_gains(p.pan);
    let w = p.width.clamp(0.0, 2.0);
    let (a, b) = (0.5 * (1.0 + w), 0.5 * (1.0 - w));
    let v = p.volume;
    // as in stereo
    let pair = [[v * gl * a, v * gl * b], [v * gr * b, v * gr * a]];
    if f.pairs() == 1 {
        (m[0], m[1]) = (pair[0], pair[1]);
        return m;
    }
    let [front, side, back] = rows(f, p.depth);
    let d = p.divergence.clamp(0.0, 1.0);
    if d >= 1.0 {
        (m[0], m[1]) = (pair[0], pair[1]);
    } else {
        // M between L and C, or C and R; S as before
        let x = (p.pan.clamp(-100.0, 100.0) / 100.0) as f64;
        let t = x.abs() * std::f64::consts::FRAC_PI_2;
        let two = std::f64::consts::SQRT_2;
        let (near, centre) = ((two * t.sin()) as f32, (two * t.cos()) as f32);
        let (tl, tr) = if x < 0.0 { (near, 0.0) } else { (0.0, near) };
        let mix = |g: f32, t: f32| (d * g * g + (1.0 - d) * t * t).sqrt();
        let (ml, mr, mc) = (mix(gl, tl), mix(gr, tr), (1.0 - d).sqrt() * centre);
        m[0] = [v * 0.5 * (ml + gl * w), v * 0.5 * (ml - gl * w)];
        m[1] = [v * 0.5 * (mr - gr * w), v * 0.5 * (mr + gr * w)];
        m[2] = [v * 0.5 * mc; 2];
    }
    if front != 1.0 {
        m[..3].iter_mut().flatten().for_each(|x| *x *= front);
    }
    m[3] = [v * 0.5 * p.lfe; 2];
    for (k, share) in [(4, side), (6, back)] {
        if share != 0.0 && k + 1 < f.channels() {
            m[k] = pair[0].map(|x| x * share);
            m[k + 1] = pair[1].map(|x| x * share);
        }
    }
    m
}
/// The same for a strip that goes to certain channels of it, not through its panner (the level of its LFE is for the panner alone). What is one channel is
/// the mean of its two.
pub fn routed(f: ChannelFormat, to: BedChannels, p: &Place) -> Matrix {
    let [l, r] = [0, 1].map(|k| matrix(ChannelFormat::Stereo, p)[k]);
    let mut m = NOTHING;
    let k = match to {
        BedChannels::Panned => return matrix(f, p),
        _ if f.pairs() == 1 => 0,
        BedChannels::Front => 0,
        BedChannels::Surround => 4,
        BedChannels::Rear => if f.pairs() == 4 { 6 } else { 4 },
        BedChannels::Center | BedChannels::Lfe => {
            // (where it stands between left and right has no meaning)
            let one = [0.5 * p.volume; 2];
            m[if to == BedChannels::Center { 2 } else { 3 }] = one;
            return m;
        }
    };
    (m[k], m[k + 1]) = (l, r);
    m
}
/// A pair of a bed on its way into another one, or into stereo: what goes to which pair of that. The surrounds of 5.1 are those at the sides of 7.1; in 5.1
/// the two pairs of 7.1 are one, each 3 dB down; stereo is made as `lo_ro` makes it.
pub fn deliver(src: ChannelFormat, dst: ChannelFormat, pair: usize, b: &Block, add: &mut dyn FnMut(usize, &Block)) {
    const H: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let down = |b: &Block| {
        let mut x = *b;
        x.scale(H);
        x
    };
    match (src.pairs(), dst.pairs()) {
        (a, d) if a <= d || pair == 0 => add(pair, b),
        (_, d) if d > 1 && pair == 1 => add(1, b),
        (_, d) if d > 1 => add(2, &down(b)),
        (_, _) if pair == 1 => {
            let mut x = down(b);
            x.ch[1] = x.ch[0];
            add(0, &x)
        }
        _ => add(0, &down(b)),
    }
}
/// The two rows of a pair as a matrix of a block.
pub fn of_pair(m: &Matrix, k: usize) -> [f32; 4] {
    [m[2 * k][0], m[2 * k][1], m[2 * k + 1][0], m[2 * k + 1][1]]
}
/// Lo/Ro, the stereo that is made of a bed (ITU-R BS.775): centre and surrounds 3 dB down, LFE left out.
pub fn lo_ro(bed: &[Block]) -> Block {
    const H: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let mut out = bed[0];
    if let Some(c) = bed.get(1) {
        for i in 0..Q {
            let x = H * c.ch[0][i];
            out.ch[0][i] += x;
            out.ch[1][i] += x;
        }
    }
    for s in bed.iter().skip(2) {
        for (o, x) in out.ch.iter_mut().zip(&s.ch) {
            o.iter_mut().zip(x).for_each(|(o, x)| *o += H * x);
        }
    }
    out
}
/// Makes both channels their mean, by and by; `at` is how far it is (0 to 1).
pub fn fold(b: &mut Block, at: &mut f32, mono: bool) {
    if !mono && *at <= 0.0 {
        return;
    }
    let to = if mono { (*at + 0.2).min(1.0) } else { (*at - 0.2).max(0.0) };
    let from = std::mem::replace(at, to);
    let d = (to - from) / Q as f32;
    let [x, y] = &mut b.ch;
    for (i, (x, y)) in x.iter_mut().zip(y).enumerate() {
        let (m, t) = (0.5 * (*x + *y), from + d * i as f32);
        (*x, *y) = if t == 1.0 { (m, m) } else { (*x + (m - *x) * t, *y + (m - *y) * t) };
    }
}
/// Levels of a bed, frame by frame: of the loudest of its channels, the LFE left out. What one gain for all of them goes by.
pub fn levels(bed: &[Block]) -> [f32; Q] {
    let mut out = [0.0f32; Q];
    for (k, b) in bed.iter().enumerate() {
        for (_, x) in b.ch.iter().enumerate().filter(|(c, _)| 2 * k + c != 3) {
            out.iter_mut().zip(x).for_each(|(o, x)| *o = o.max(x.abs()));
        }
    }
    out
}
/// Names of the channels of a main output.
pub fn names(f: ChannelFormat) -> &'static [&'static str] {
    match f {
        ChannelFormat::Mono => &["M"],
        ChannelFormat::Surround51 => &["L", "R", "C", "LFE", "Ls", "Rs"],
        ChannelFormat::Surround71 => &["L", "R", "C", "LFE", "Lss", "Rss", "Lrs", "Rrs"],
        _ => &["L", "R"],
    }
}
/// Channels of a file in the order in which a WAV has them (by the bits of its mask): of a bed, the place in it; and the mask.
pub fn wav_order(f: ChannelFormat) -> (&'static [usize], u32) {
    match f {
        ChannelFormat::Mono => (&[0], 0x4),
        // FL FR FC LFE SL SR
        ChannelFormat::Surround51 => (&[0, 1, 2, 3, 4, 5], 0x60f),
        // FL FR FC LFE BL BR SL SR: the rear ones first
        ChannelFormat::Surround71 => (&[0, 1, 2, 3, 6, 7, 4, 5], 0x63f),
        _ => (&[0, 1], 0x3),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use ChannelFormat::*;
    /// Power of what both sides have in common, over all channels but the LFE.
    fn power(m: &Matrix) -> f64 {
        m.iter().enumerate().filter(|(k, _)| *k != 3).map(|(_, r)| ((r[0] + r[1]) as f64).powi(2)).sum()
    }
    #[test]
    fn a_source_has_the_same_power_wherever_it_is() {
        for f in [Surround51, Surround71] {
            for pan in [-100.0, -73.0, -50.0, -1.0, 0.0, 20.0, 66.0, 100.0] {
                for depth in [-100.0, -60.0, -50.0, 0.0, 33.0, 100.0] {
                    for divergence in [0.0, 0.2, 0.5, 1.0] {
                        let m = matrix(f, &Place { pan, depth, divergence, ..Default::default() });
                        assert!((power(&m) - 2.0).abs() < 1e-5, "{f:?} {pan} {depth} {divergence}: {}", power(&m));
                        // no loudspeaker but the neighbours
                        if f == Surround71 && depth < 0.0 {
                            assert_eq!((m[6], m[7]), ([0.0; 2], [0.0; 2]));
                        }
                        if f == Surround71 && depth > 0.0 {
                            assert_eq!(m[..3], [[0.0; 2]; 3]);
                        }
                        if divergence == 0.0 && depth == -100.0 && pan > 0.0 {
                            assert!((m[0][0] + m[0][1]).abs() < 1e-6, "right of the centre L is silent: {m:?}");
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn the_corners_are_one_loudspeaker() {
        let g = |f, pan: f32, depth: f32, divergence: f32| matrix(f, &Place { pan, depth, divergence, width: 0.0, ..Default::default() }).map(|r| r[0] + r[1]);
        let only = |v: [f32; 8], k: usize| v.iter().enumerate().all(|(i, x)| (x - if i == k { std::f32::consts::SQRT_2 } else { 0.0 }).abs() < 1e-6);
        assert!(only(g(Surround51, -100.0, -100.0, 1.0), 0) && only(g(Surround51, 100.0, -100.0, 0.0), 1) && only(g(Surround51, 0.0, -100.0, 0.0), 2));
        assert!(only(g(Surround51, -100.0, 100.0, 0.3), 4) && only(g(Surround51, 100.0, 100.0, 1.0), 5));
        assert!(only(g(Surround71, -100.0, 0.0, 1.0), 4) && only(g(Surround71, 100.0, 100.0, 1.0), 7) && only(g(Surround71, -100.0, 100.0, 0.0), 6));
        // halfway between two is 3 dB less of each
        let v = g(Surround51, -50.0, -100.0, 0.0);
        assert!((v[0] - 1.0).abs() < 1e-6 && (v[2] - 1.0).abs() < 1e-6, "{v:?}");
        let v = g(Surround71, -100.0, 50.0, 1.0);
        assert!((v[4] - 1.0).abs() < 1e-6 && (v[6] - 1.0).abs() < 1e-6, "{v:?}");
    }
    #[test]
    fn what_nobody_has_placed_is_left_and_right() {
        for f in [Stereo, Surround51, Surround71] {
            let m = matrix(f, &Place::default());
            assert_eq!(m[..2], [[1.0, 0.0], [0.0, 1.0]]);
            assert_eq!(m[2..], [[0.0; 2]; 6]);
        }
        // and the stereo of it is the same with any divergence, where the pan is in the middle
        for d in [0.0, 0.4, 0.9] {
            let m = matrix(Surround51, &Place { divergence: d, width: 0.7, ..Default::default() });
            let s = matrix(Stereo, &Place { width: 0.7, ..Default::default() });
            for (lr, s) in [0, 1].iter().zip(&s) {
                for k in 0..2 {
                    let lo = m[*lr][k] + std::f32::consts::FRAC_1_SQRT_2 * (m[2][k] + m[4 + lr][k]);
                    let more = (d.sqrt() + (1.0 - d).sqrt() - 1.0) * 0.5;
                    assert!((lo - s[k] - more).abs() < 1e-6, "{d}: {lo} and {}", s[k]);
                }
            }
        }
    }
    #[test]
    fn the_lfe_has_a_level_of_its_own() {
        let m = matrix(Surround51, &Place { pan: 60.0, depth: 20.0, lfe: lfe(-6.0), volume: 0.5, ..Default::default() });
        let want = 0.25 * crate::dsp::math::lin(-6.0);
        assert!(m[3].iter().all(|x| (x - want).abs() < 1e-6), "{:?}", m[3]);
        assert_eq!(matrix(Surround51, &Place { lfe: lfe(-100.0), ..Default::default() })[3], [0.0; 2]);
    }
    #[test]
    fn a_strip_may_go_to_certain_channels() {
        let p = Place { volume: 0.5, pan: 40.0, depth: 100.0, divergence: 0.0, lfe: 1.0, ..Default::default() };
        let stereo = matrix(Stereo, &p);
        for (to, k51, k71) in [(BedChannels::Front, 0, 0), (BedChannels::Surround, 4, 4), (BedChannels::Rear, 4, 6)] {
            for (f, k) in [(Surround51, k51), (Surround71, k71)] {
                let m = routed(f, to, &p);
                assert_eq!((m[k], m[k + 1]), (stereo[0], stereo[1]), "{to:?}");
                assert!((0..8).filter(|i| *i != k && *i != k + 1).all(|i| m[i] == [0.0; 2]), "{to:?}");
            }
        }
        for (to, k) in [(BedChannels::Center, 2), (BedChannels::Lfe, 3)] {
            let m = routed(Surround51, to, &p);
            assert!(m[k] == [0.25; 2] && (0..8).filter(|i| *i != k).all(|i| m[i] == [0.0; 2]), "{to:?}");
        }
        assert_eq!(routed(Surround71, BedChannels::Panned, &p), matrix(Surround71, &p));
        assert_eq!(routed(Stereo, BedChannels::Lfe, &p)[..2], stereo[..2], "stereo has nothing else");
    }
    #[test]
    fn beds_go_into_each_other() {
        let mut bed = SILENT;
        bed.iter_mut().enumerate().for_each(|(k, b)| b.ch.iter_mut().enumerate().for_each(|(c, x)| x[0] = (1 << (2 * k + c)) as f32));
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let into = |src: ChannelFormat, dst: ChannelFormat| -> Vec<f32> {
            let mut out = SILENT;
            for k in 0..src.pairs() {
                deliver(src, dst, k, &bed[k], &mut |p, b| out[p].add(b));
            }
            out.iter().flat_map(|b| [b.ch[0][0], b.ch[1][0]]).collect()
        };
        assert_eq!(into(Surround51, Surround71), [1., 2., 4., 8., 16., 32., 0., 0.]);
        assert_eq!(into(Surround51, Surround51), [1., 2., 4., 8., 16., 32., 0., 0.]);
        let v = into(Surround71, Surround51);
        assert!(v[..4] == [1., 2., 4., 8.] && (v[4] - h * 80.0).abs() < 1e-3 && (v[5] - h * 160.0).abs() < 1e-3 && v[6] == 0.0, "{v:?}");
        for f in [Surround51, Surround71] {
            let v = into(f, Stereo);
            let s = lo_ro(&bed[..f.pairs()]);
            assert!((v[0] - s.ch[0][0]).abs() < 1e-3 && (v[1] - s.ch[1][0]).abs() < 1e-3 && v[2..].iter().all(|x| *x == 0.0), "{v:?}");
        }
        assert_eq!(into(Stereo, Surround71)[..3], [1., 2., 0.]);
    }
    #[test]
    fn the_lfe_turns_nobody() {
        let mut bed = SILENT;
        (bed[1].ch[1][3], bed[1].ch[0][4], bed[3].ch[1][5], bed[0].ch[0][5]) = (0.9, -0.2, 0.4, -0.5);
        let l = levels(&bed);
        assert_eq!((l[3], l[4], l[5], l[6]), (0.0, 0.2, 0.5, 0.0));
    }
    #[test]
    fn the_stereo_of_a_bed_is_by_the_book() {
        let mut bed = SILENT;
        bed.iter_mut().enumerate().for_each(|(k, b)| b.ch.iter_mut().enumerate().for_each(|(c, x)| x[0] = (1 << (2 * k + c)) as f32));
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let s = lo_ro(&bed);
        assert!((s.ch[0][0] - (1.0 + h * (4.0 + 16.0 + 64.0))).abs() < 1e-4 && (s.ch[1][0] - (2.0 + h * (4.0 + 32.0 + 128.0))).abs() < 1e-4);
        let s = lo_ro(&bed[..3]);
        assert!((s.ch[0][0] - (1.0 + h * 20.0)).abs() < 1e-4);
        let one = lo_ro(&bed[..1]);
        assert_eq!((one.ch[0][0], one.ch[1][0]), (1.0, 2.0));
    }
}
