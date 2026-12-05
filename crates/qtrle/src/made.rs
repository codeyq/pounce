//! Samples of QuickTime Animation coded here, as the decoder reads them, for tests of what no program at hand writes (1, 2, 4 and 8 bits, tables in
//! the sample description, skips and runs at every place, lines that change and lines that do not). A picture is given line after line, `w` pixels
//! a line: a number a byte (1 to 8 bits) or the bytes of a pixel as they are stored (16, 24, 32 bits).

/// How a sample is coded.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// Header 0x0008 with the lines that change (else every line, unchanged ones too).
    pub ranged: bool,
    /// A skip byte of 0 (1 bit: a pair 0x80, 0) after the last line.
    pub end: bool,
    /// Units of a literal and of a repeat at most (127 and 128 at most).
    pub literal: usize,
    pub run: usize,
}
pub const PLAIN: Style = Style { ranged: true, end: true, literal: 127, run: 128 };

fn shape(bits: u32) -> (usize, usize) {
    match bits {
        1 => (16, 2),
        2 => (16, 4),
        4 => (8, 4),
        8 => (4, 4),
        b => (1, b as usize / 8),
    }
}
/// A sample of `now` against `before` (None: every pixel, a key frame).
pub fn sample(bits: u32, w: usize, h: usize, now: &[u8], before: Option<&[u8]>, s: Style) -> Vec<u8> {
    let (group, unit) = shape(bits);
    let bpp = if bits <= 8 { 1 } else { unit };
    let units = w.div_ceil(group);
    // the bytes of unit u of line y (numbers beyond the width are 0)
    let coded = |pic: &[u8], y: usize, u: usize| -> Vec<u8> {
        if bits >= 16 {
            return pic[(y * w + u) * bpp..][..bpp].to_vec();
        }
        let mut v = 0u64;
        for i in 0..group {
            let x = u * group + i;
            v = v << bits | if x < w { pic[y * w + x] as u64 & ((1 << bits) - 1) } else { 0 };
        }
        v.to_be_bytes()[8 - unit..].to_vec()
    };
    let same = |y: usize, u: usize| before.is_some_and(|b| coded(b, y, u) == coded(now, y, u));
    let changed: Vec<usize> = (0..h).filter(|y| (0..units).any(|u| !same(*y, u))).collect();
    let (start, end) = match (s.ranged, changed.first(), changed.last()) {
        (false, ..) => (0, h),
        (true, Some(a), Some(b)) => (*a, b + 1),
        _ => (0, 0),
    };
    let mut o = vec![0; 4];
    if s.ranged {
        o.extend([0, 8]);
        for v in [start, 0, end - start, 0] {
            o.extend((v as u16).to_be_bytes());
        }
    } else {
        o.extend([0, 0]);
    }
    for y in start..end {
        if bits == 1 {
            mono_line(&mut o, units, |u| same(y, u), |u| coded(now, y, u), s);
        } else {
            line(&mut o, units, |u| same(y, u), |u| coded(now, y, u), s);
        }
    }
    if s.end {
        o.extend(if bits == 1 { &[0x80, 0][..] } else { &[0][..] });
    }
    let n = o.len() as u32;
    o[..4].copy_from_slice(&n.to_be_bytes());
    o
}
/// How many units from `u` on are one repeated, and how many differ from the next before a repeat begins.
fn runs(units: usize, u: usize, same: &impl Fn(usize) -> bool, coded: &impl Fn(usize) -> Vec<u8>, s: Style) -> (usize, usize) {
    let mut k = 1;
    while u + k < units && k < s.run && !same(u + k) && coded(u + k) == coded(u) {
        k += 1;
    }
    let mut l = 1;
    while u + l < units && l < s.literal && !same(u + l) && !(u + l + 1 < units && !same(u + l + 1) && coded(u + l) == coded(u + l + 1)) {
        l += 1;
    }
    (k, l)
}
fn line(o: &mut Vec<u8>, units: usize, same: impl Fn(usize) -> bool, coded: impl Fn(usize) -> Vec<u8>, s: Style) {
    let (mut u, mut skip, mut first) = (0, 0usize, true);
    while u < units {
        if same(u) {
            skip += 1;
            u += 1;
            continue;
        }
        if first {
            let k = skip.min(254);
            o.push(k as u8 + 1);
            skip -= k;
            first = false;
        }
        while skip > 0 {
            let k = skip.min(254);
            o.extend([0, k as u8 + 1]);
            skip -= k;
        }
        let (k, l) = runs(units, u, &same, &coded, s);
        if k >= 2 {
            o.push((k as i32).wrapping_neg() as u8);
            o.extend(coded(u));
            u += k;
        } else {
            o.push(l as u8);
            (u..u + l).for_each(|v| o.extend(coded(v)));
            u += l;
        }
    }
    if first {
        o.push(1);
    }
    o.push(0xff);
}
fn mono_line(o: &mut Vec<u8>, units: usize, same: impl Fn(usize) -> bool, coded: impl Fn(usize) -> Vec<u8>, s: Style) {
    let (mut u, mut skip, mut first) = (0, 0usize, true);
    while u < units {
        if same(u) {
            skip += 1;
            u += 1;
            continue;
        }
        // (a skip of more than 127 units is several pairs that say nothing)
        let mut k = if first { 0x80 } else { 0 };
        first = false;
        while skip > 127 {
            o.extend([k | 127, 0]);
            (k, skip) = (0, skip - 127);
        }
        let (r, l) = runs(units, u, &same, &coded, s);
        if r >= 2 {
            o.extend([k | skip as u8, (r as i32).wrapping_neg() as u8]);
            o.extend(coded(u));
            u += r;
        } else {
            o.extend([k | skip as u8, l as u8]);
            (u..u + l).for_each(|v| o.extend(coded(v)));
            u += l;
        }
        skip = 0;
    }
    if first {
        o.extend([0x80, 0]);
    }
}
/// A table as a sample description carries it after a colour table ID of 0: flags 0x8000 (in its order) or 0 (each says its number).
pub fn table(colours: &[[u16; 3]], ordered: bool) -> Vec<u8> {
    let mut o = vec![0, 0, 0, 0];
    o.extend(if ordered { [0x80, 0] } else { [0, 0] });
    o.extend((colours.len() as u16 - 1).to_be_bytes());
    for (i, c) in colours.iter().enumerate() {
        o.extend((if ordered { 0 } else { i as u16 }).to_be_bytes());
        c.iter().for_each(|v| o.extend(v.to_be_bytes()));
    }
    o
}
