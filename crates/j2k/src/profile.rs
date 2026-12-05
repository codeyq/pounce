//! Profiles of the encoder for cinema (T.800 Annex A, Amd. 1: 2K and 4K digital cinema), IMF (Amd. 8, as SMPTE ST 2067-21 names them) and
//! broadcast (Amd. 3), and the check of a codestream against what they limit.
use crate::encode::{Settings, TileParts};
use crate::header::{self, Poc};
use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Profile {
    /// 2K digital cinema: 2048 × 1080 at most, 12 bit XYZ, 9/7, 5 levels at most, CPRL, a tile-part per component, 250 Mbit/s at 24 frames.
    Cinema2k,
    /// 4K digital cinema: 4096 × 2160 at most, 1 to 6 levels, the highest resolution in tile-parts of its own (POC).
    Cinema4k,
    /// IMF single-tile profiles: 2K, 4K or 8K (`size` 2, 4, 8), lossy (9/7) or reversible (5/3), with their main and sub level.
    Imf { size: u8, reversible: bool, main: u8, sub: u8 },
    /// Broadcast single tile (Amd. 3), with its level.
    Broadcast { main: u8 },
}
/// Code-stream bytes of a frame of DCI at 24 frames a second (250 Mbit/s), and of one component (200 Mbit/s): 15444-1 Table A.48.
pub const CINEMA_FRAME_24: usize = 1_302_083;
pub const CINEMA_COMPONENT_24: usize = 1_041_666;

impl Profile {
    pub fn rsiz(&self) -> u16 {
        match *self {
            Profile::Cinema2k => 3,
            Profile::Cinema4k => 4,
            Profile::Imf { size, reversible, main, sub } => {
                let k = match (size, reversible) {
                    (2, false) => 0x0400,
                    (4, false) => 0x0500,
                    (8, false) => 0x0600,
                    (2, true) => 0x0700,
                    (4, true) => 0x0800,
                    _ => 0x0900,
                };
                k | (sub as u16 & 0xf) << 4 | main as u16 & 0xf
            }
            Profile::Broadcast { main } => 0x0100 | main as u16 & 0xf,
        }
    }
    /// The most samples across and down.
    fn largest(&self) -> (u32, u32) {
        match *self {
            Profile::Cinema2k => (2048, 1080),
            Profile::Cinema4k => (4096, 2160),
            Profile::Imf { size: 2, .. } => (2048, 1556),
            Profile::Imf { size: 4, .. } => (4096, 3112),
            Profile::Imf { .. } => (8192, 6224),
            Profile::Broadcast { .. } => (u32::MAX, u32::MAX),
        }
    }
    /// The most decomposition levels (IMF: by the size of the tile).
    fn levels(&self, width: u32) -> (u8, u8) {
        match *self {
            Profile::Cinema2k => (1, 5),
            Profile::Cinema4k => (1, 6),
            Profile::Imf { size, reversible, .. } => {
                let most = match size {
                    2 => 5,
                    4 => 6,
                    _ => 7,
                };
                if !reversible {
                    (1, most)
                } else {
                    let by = if width >= 8192 {
                        7
                    } else if width >= 4096 {
                        6
                    } else if width >= 2048 {
                        5
                    } else {
                        4
                    };
                    (1, by.min(most))
                }
            }
            Profile::Broadcast { .. } => (1, 5),
        }
    }
    /// The settings that make a codestream of this profile from a picture of this size, for `rate` bits a second at `fps` frames.
    pub fn settings(&self, width: u32, height: u32, fps: f64, rate: Option<f64>) -> Result<Settings> {
        let (lw, lh) = self.largest();
        if width > lw || height > lh {
            return Err(Error::Unsupported(format!("{width} × {height} is larger than the profile allows ({lw} × {lh})")));
        }
        let (_, most) = self.levels(width);
        // as many levels as the profile allows while the lowest resolution keeps a few samples
        let mut levels = most;
        while levels > 1 && (width >> levels < 8 || height >> levels < 8) {
            levels -= 1;
        }
        let mut s = Settings {
            levels,
            block: (5, 5),
            precincts: vec![(7, 7), (8, 8)],
            order: 4,
            mct: true,
            tile_parts: TileParts::ByComponent,
            rsiz: self.rsiz(),
            tlm: true,
            ..Settings::default()
        };
        match *self {
            Profile::Cinema2k | Profile::Cinema4k => {
                s.reversible = false;
                // 15444-1 Table A.46, and OpenJPEG's opj_j2k_set_cinema_parameters (BSD-2, 2.5.4): 1 guard bit for 2K
                s.guard = if *self == Profile::Cinema2k { 1 } else { 2 };
                let frame = (CINEMA_FRAME_24 as f64 * 24.0 / fps).floor() as usize;
                let comp = (CINEMA_COMPONENT_24 as f64 * 24.0 / fps).floor() as usize;
                let asked = rate.map(|r| (r / 8.0 / fps).floor() as usize).unwrap_or(frame);
                s.budget = Some(asked.min(frame));
                s.component_budget = Some(comp);
                s.step = 2.0;
                if *self == Profile::Cinema4k {
                    s.poc = vec![
                        Poc { rs: 0, cs: 0, lye: 1, re: levels, ce: 3, order: 4 },
                        Poc { rs: levels, cs: 0, lye: 1, re: levels + 1, ce: 3, order: 4 },
                    ];
                }
            }
            Profile::Imf { reversible, sub, .. } => {
                s.reversible = reversible;
                s.step = 2.0;
                if let Some(r) = rate.or(imf_rate(sub)) {
                    if !reversible {
                        s.budget = Some((r / 8.0 / fps).floor() as usize);
                    }
                }
            }
            Profile::Broadcast { .. } => {
                s.reversible = false;
                s.step = 2.0;
                if let Some(r) = rate {
                    s.budget = Some((r / 8.0 / fps).floor() as usize);
                }
            }
        }
        Ok(s)
    }
}
/// The IMF profile of T.800 that a frame of this size and rate is coded with: the smallest main level that takes its samples, five percent more
/// allowed for (ST 2067-21 Annex E, Tables E.2 and E.3); without loss (sub-level 0), or within `rate` bits a second.
pub fn imf(size: (u32, u32), fps: f64, rate: Option<f64>) -> Profile {
    const MOST: [f64; 11] = [65.0, 130.0, 195.0, 260.0, 520.0, 1200.0, 2400.0, 4800.0, 9600.0, 19200.0, 38400.0];
    let samples = size.0 as f64 * size.1 as f64 * 3.0 * fps * 1.05 / 1e6;
    let mut main = MOST.iter().position(|m| samples <= *m).unwrap_or(10) as u8 + 1;
    let sub = match rate {
        None => 0,
        Some(r) => (1..=9u8).find(|s| imf_rate(*s).is_some_and(|m| r <= m)).unwrap_or(9),
    };
    // (a main level has sub-levels up to its own: 1 of the first three, 2 of the fourth …)
    while main < 11 && sub > main.saturating_sub(2).max(1) {
        main += 1;
    }
    let size = if size.0 > 4096 || size.1 > 3112 {
        8
    } else if size.0 > 2048 || size.1 > 1556 {
        4
    } else {
        2
    };
    Profile::Imf { size, reversible: rate.is_none(), main, sub }
}

/// The most Mbit/s of an IMF sub-level (15444-1 Table A.53; as OpenJPEG 2.5.4 lists them): 200 × 2^(sub − 1).
pub fn imf_rate(sub: u8) -> Option<f64> {
    (1..=9).contains(&sub).then(|| 200e6 * (1u64 << (sub - 1)) as f64)
}

/// What a codestream does that its profile does not allow; empty when it keeps to it. `fps` is what the rate is measured at.
pub fn check(data: &[u8], p: &Profile, fps: f64) -> Vec<String> {
    let mut v = vec![];
    let h = match header::read(data) {
        Ok(h) => h,
        Err(e) => return vec![e.to_string()],
    };
    let siz = &h.siz;
    if siz.rsiz & !0x4000 != p.rsiz() {
        v.push(format!("Rsiz is {:#06x}, the profile's is {:#06x}", siz.rsiz, p.rsiz()));
    }
    let (w, hh) = (siz.x1 - siz.x0, siz.y1 - siz.y0);
    let (lw, lh) = p.largest();
    if w > lw || hh > lh {
        v.push(format!("{w} × {hh} is larger than {lw} × {lh}"));
    }
    if siz.x0 != 0 || siz.y0 != 0 || siz.tx0 != 0 || siz.ty0 != 0 {
        v.push("an image or tile offset".into());
    }
    let one_tile = siz.tw >= siz.x1 && siz.th >= siz.y1;
    if !one_tile {
        v.push("more than one tile".into());
    }
    let cinema = matches!(p, Profile::Cinema2k | Profile::Cinema4k);
    if cinema && (siz.comps.len() != 3 || siz.comps.iter().any(|c| c.bits != 12 || c.signed || c.dx != 1 || c.dy != 1)) {
        v.push("cinema needs three components of 12 bits, unsigned, not subsampled".into());
    }
    if let Profile::Imf { .. } = p {
        if siz.comps.len() > 3 || siz.comps.iter().any(|c| !(8..=16).contains(&c.bits) || c.signed || c.dy != 1) {
            v.push("IMF needs at most three components of 8 to 16 bits, unsigned, not subsampled vertically".into());
        }
    }
    let g = h.main.global.expect("read");
    let cod = h.main.cod.clone().expect("read");
    if g.layers != 1 {
        v.push(format!("{} quality layers (one)", g.layers));
    }
    if g.order != 4 {
        v.push(format!("progression {} (CPRL)", ["LRCP", "RLCP", "RPCL", "PCRL", "CPRL"][g.order as usize]));
    }
    if cod.xcb != 5 || cod.ycb != 5 {
        v.push(format!("code-blocks of {} × {} (32 × 32)", 1 << cod.xcb, 1 << cod.ycb));
    }
    if cod.style & !header::HT != 0 {
        v.push(format!("code-block style {:#04x} (none)", cod.style));
    }
    let reversible_ok = match p {
        Profile::Imf { reversible, .. } => cod.reversible == *reversible,
        _ => !cod.reversible,
    };
    if !reversible_ok {
        v.push(format!("the {} wavelet", if cod.reversible { "5/3" } else { "9/7" }));
    }
    let (lo, hi) = p.levels(siz.tw.min(siz.x1));
    if cod.levels < lo || cod.levels > hi {
        v.push(format!("{} decomposition levels ({lo} to {hi})", cod.levels));
    }
    let want: Vec<(u8, u8)> = (0..=cod.levels).map(|r| if r == 0 { (7, 7) } else { (8, 8) }).collect();
    if cod.precincts != want {
        v.push(format!("precincts {:?} (128 at the lowest resolution, 256 above)", cod.precincts));
    }
    if !h.main.coc.is_empty() || !h.main.rgn.is_empty() {
        v.push("COC or RGN in the main header".into());
    }
    if cinema {
        if g.mct != 1 {
            v.push("no component transform".into());
        }
        let n = siz.comps.len();
        let want_parts = if *p == Profile::Cinema4k { 2 * n } else { n };
        if h.parts.len() != want_parts {
            v.push(format!("{} tile-parts ({want_parts})", h.parts.len()));
        }
        if *p == Profile::Cinema4k {
            let want = [
                Poc { rs: 0, cs: 0, lye: 1, re: cod.levels, ce: 3, order: 4 },
                Poc { rs: cod.levels, cs: 0, lye: 1, re: cod.levels + 1, ce: 3, order: 4 },
            ];
            if h.main.poc != want {
                v.push(format!("POC {:?} ({want:?})", h.main.poc));
            }
        }
        let frame = (CINEMA_FRAME_24 as f64 * 24.0 / fps).floor() as usize;
        if data.len() > frame {
            v.push(format!("{} bytes in a frame ({frame} at {fps} frames a second)", data.len()));
        }
        let comp = (CINEMA_COMPONENT_24 as f64 * 24.0 / fps).floor() as usize;
        for c in 0..n {
            // a tile-part is of one component: it holds its packets, and its SOT and SOD count (as libdcp's verifier counts the limit)
            let from = |i: usize| if i == 0 { h.start } else { h.parts[i - 1].body.end };
            let bytes: usize = h.parts.iter().enumerate().filter(|(i, _)| i % n == c).map(|(i, t)| t.body.end - from(i)).sum();
            if bytes > comp {
                v.push(format!("component {c} has {bytes} bytes ({comp})"));
            }
        }
        let guard = h.main.qcd.as_ref().map_or(0, |q| q.guard);
        if *p == Profile::Cinema2k && guard != 1 {
            v.push(format!("{guard} guard bits (1)"));
        }
    }
    if let Profile::Imf { sub, .. } = p {
        if let Some(r) = imf_rate(*sub) {
            let bytes = (r / 8.0 / fps).floor() as usize;
            if data.len() > bytes {
                v.push(format!("{} bytes in a frame ({bytes} at sub-level {sub})", data.len()));
            }
        }
        if h.parts.len() != siz.comps.len() {
            v.push(format!("{} tile-parts (one per component)", h.parts.len()));
        }
    }
    // (TLM is not asked for by these profiles; where there is one, it says the lengths of the tile-parts)
    if let Some(bad) = tlm_wrong(data, &h) {
        v.push(bad);
    }
    // T.814 A.3: bit 5 of Ccap15 says that the wavelet is irreversible
    if let Some(cc) = h.cap.as_ref().and_then(|c| c.1.first()) {
        if (cc & 0x20 != 0) == cod.reversible {
            v.push("CAP says the other wavelet".into());
        }
    }
    let ht = cod.style & header::HT != 0;
    if ht != (siz.rsiz & 0x4000 != 0) || ht != h.cap.is_some() {
        v.push("HT code-blocks, Rsiz bit 14 and CAP do not agree".into());
    }
    v
}

/// Whether the TLM segments say the lengths that the tile-parts have.
fn tlm_wrong(data: &[u8], h: &header::Header) -> Option<String> {
    if !h.tlm {
        return None;
    }
    let mut said = vec![];
    let mut at = 2usize;
    while at + 4 <= data.len() {
        let (m, l) = (u16::from_be_bytes([data[at], data[at + 1]]), u16::from_be_bytes([data[at + 2], data[at + 3]]) as usize);
        if m == 0xff90 {
            break;
        }
        if m == 0xff55 && at + 2 + l <= data.len() && l >= 4 {
            let st = data[at + 5];
            let (t, p) = (((st >> 4) & 3) as usize, if st & 0x40 != 0 { 4 } else { 2 });
            let mut k = at + 6;
            while k + t + p <= at + 2 + l {
                let v = &data[k + t..k + t + p];
                said.push(if p == 4 { u32::from_be_bytes([v[0], v[1], v[2], v[3]]) } else { u16::from_be_bytes([v[0], v[1]]) as u32 });
                k += t + p;
            }
        }
        at += 2 + l;
    }
    // a tile-part is SOT (12 bytes), its markers, SOD and its packets; it ends where its body ends
    let real: Vec<u32> = h
        .parts
        .iter()
        .map(|tp| tp.body.end as u32)
        .zip(std::iter::once(h.start as u32).chain(h.parts.iter().map(|tp| tp.body.end as u32)))
        .map(|(end, start)| end - start)
        .collect();
    (said != real).then(|| format!("TLM says lengths {said:?}, the tile-parts have {real:?}"))
}
