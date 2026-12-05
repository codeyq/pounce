//! The dynamic metadata of CUVA HDR Vivid of one picture: T/UWA 005.1-2022 7.3 (Table 10, syntax) and 7.4 (semantics), carried after the codes of
//! T.35 of T/UWA 005.2-1-2022 6.2 (country 0x26, terminal_provide_code 0x0004, terminal_provide_oriented_code 0x0005 for version 1.0) and Table 17 of
//! T/UWA 005.1-2022. Of system_start_code 0x01 every field is read; one window (num_windows = 1).
use super::{Bits, Put, fits};
use pn_base::{Result, ensure};
use serde_json::{Value, json};

pub const HEADER: [u8; 3] = [0x26, 0x00, 0x04];
/// terminal_provide_oriented_code of version 1.0 (T/UWA 005.2-1-2022 Table 5).
pub const VERSION_1: u16 = 0x0005;

/// Of the base curve (7.4.10 to 7.4.19), the fields as they are coded.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Base {
    pub m_p: u16,
    pub m_m: u8,
    pub m_a: u16,
    pub m_b: u16,
    pub m_n: u8,
    pub k1: u8,
    pub k2: u8,
    pub k3: u8,
    pub delta_mode: u8,
    pub delta: u8,
}
/// One interval of the cubic spline (7.4.22 to 7.4.27).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Spline {
    pub th_mode: u8,
    /// 3Spline_TH_enable_MB: only of modes 0 and 2.
    pub th_mb: Option<u8>,
    pub th: u16,
    pub th_delta1: u16,
    pub th_delta2: u16,
    pub strength: u8,
}
/// A set of tone mapping parameters for one target display (7.4.8).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Tone {
    pub target_max_pq: u16,
    pub base: Option<Base>,
    /// One or two intervals.
    pub splines: Option<Vec<Spline>>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Metadata {
    /// terminal_provide_oriented_code: 0x0005 is version 1.0.
    pub oriented: u16,
    pub system_start_code: u8,
    pub minimum_maxrgb_pq: u16,
    pub average_maxrgb_pq: u16,
    pub variance_maxrgb_pq: u16,
    pub maximum_maxrgb_pq: u16,
    /// tone_mapping_enable_mode_flag; one or two sets.
    pub tone: Option<Vec<Tone>>,
    /// color_saturation_mapping_enable_flag; 0 to 7 gains.
    pub saturation: Option<Vec<u8>>,
}

impl Metadata {
    /// From a payload of T.35, beginning with its country code.
    pub fn parse(p: &[u8]) -> Result<Metadata> {
        ensure!(p.starts_with(&HEADER) && p.len() >= 6, "not of HDR Vivid (country 0x26, terminal_provide_code 0x0004)");
        let oriented = u16::from_be_bytes([p[3], p[4]]);
        let mut b = Bits::new(&p[5..]);
        let mut m = Metadata { oriented, system_start_code: b.u(8)? as u8, ..Default::default() };
        ensure!(m.system_start_code == 1, "system_start_code {}: T/UWA 005.1-2022 has the fields of 0x01", m.system_start_code);
        m.minimum_maxrgb_pq = b.u(12)? as u16;
        m.average_maxrgb_pq = b.u(12)? as u16;
        m.variance_maxrgb_pq = b.u(12)? as u16;
        m.maximum_maxrgb_pq = b.u(12)? as u16;
        if b.flag()? {
            let sets = b.u(1)? + 1;
            let mut v = vec![];
            for _ in 0..sets {
                let mut t = Tone { target_max_pq: b.u(12)? as u16, ..Default::default() };
                if b.flag()? {
                    t.base = Some(Base {
                        m_p: b.u(14)? as u16,
                        m_m: b.u(6)? as u8,
                        m_a: b.u(10)? as u16,
                        m_b: b.u(10)? as u16,
                        m_n: b.u(6)? as u8,
                        k1: b.u(2)? as u8,
                        k2: b.u(2)? as u8,
                        k3: b.u(4)? as u8,
                        delta_mode: b.u(3)? as u8,
                        delta: b.u(7)? as u8,
                    })
                }
                if b.flag()? {
                    let n = b.u(1)? + 1;
                    let mut s = vec![];
                    for _ in 0..n {
                        let th_mode = b.u(2)? as u8;
                        let th_mb = if matches!(th_mode, 0 | 2) { Some(b.u(8)? as u8) } else { None };
                        s.push(Spline { th_mode, th_mb, th: b.u(12)? as u16, th_delta1: b.u(10)? as u16, th_delta2: b.u(10)? as u16, strength: b.u(8)? as u8 })
                    }
                    t.splines = Some(s)
                }
                v.push(t)
            }
            m.tone = Some(v)
        }
        if b.flag()? {
            let n = b.u(3)?;
            m.saturation = Some((0..n).map(|_| b.u(8).map(|g| g as u8)).collect::<Result<_>>()?)
        }
        Ok(m)
    }
    /// As a payload of T.35, beginning with its country code.
    pub fn write(&self) -> Result<Vec<u8>> {
        ensure!(self.system_start_code == 1, "system_start_code {}: the fields of 0x01 are written", self.system_start_code);
        ensure!((0x0005..=0x0008).contains(&self.oriented), "terminal_provide_oriented_code {:#06x}: 0x0005 to 0x0008", self.oriented);
        let mut p = Put::default();
        p.u(1, 8);
        for (name, v) in [("minimum_maxrgb_pq", self.minimum_maxrgb_pq), ("average_maxrgb_pq", self.average_maxrgb_pq), ("variance_maxrgb_pq", self.variance_maxrgb_pq), ("maximum_maxrgb_pq", self.maximum_maxrgb_pq)] {
            fits(name, v as u32, 12)?;
            p.u(v as u32, 12)
        }
        p.flag(self.tone.is_some());
        if let Some(sets) = &self.tone {
            ensure!((1..=2).contains(&sets.len()), "{} sets of tone mapping: one or two", sets.len());
            p.u(sets.len() as u32 - 1, 1);
            for t in sets {
                fits("targeted_system_display_maximum_luminance_pq", t.target_max_pq as u32, 12)?;
                p.u(t.target_max_pq as u32, 12);
                p.flag(t.base.is_some());
                if let Some(b) = &t.base {
                    for (name, v, bits) in [
                        ("base_param_m_p", b.m_p as u32, 14),
                        ("base_param_m_m", b.m_m as u32, 6),
                        ("base_param_m_a", b.m_a as u32, 10),
                        ("base_param_m_b", b.m_b as u32, 10),
                        ("base_param_m_n", b.m_n as u32, 6),
                        ("base_param_K1", b.k1 as u32, 2),
                        ("base_param_K2", b.k2 as u32, 2),
                        ("base_param_K3", b.k3 as u32, 4),
                        ("base_param_Delta_enable_mode", b.delta_mode as u32, 3),
                        ("base_param_enable_Delta", b.delta as u32, 7),
                    ] {
                        fits(name, v, bits)?;
                        p.u(v, bits)
                    }
                }
                p.flag(t.splines.is_some());
                if let Some(s) = &t.splines {
                    ensure!((1..=2).contains(&s.len()), "{} intervals of the cubic spline: one or two", s.len());
                    p.u(s.len() as u32 - 1, 1);
                    for x in s {
                        fits("3Spline_TH_enable_mode", x.th_mode as u32, 2)?;
                        p.u(x.th_mode as u32, 2);
                        ensure!(x.th_mb.is_some() == matches!(x.th_mode, 0 | 2), "3Spline_TH_enable_MB is there in modes 0 and 2 alone");
                        if let Some(mb) = x.th_mb {
                            p.u(mb as u32, 8)
                        }
                        for (name, v, bits) in [("3Spline_TH_enable", x.th as u32, 12), ("3Spline_TH_enable_Delta1", x.th_delta1 as u32, 10), ("3Spline_TH_enable_Delta2", x.th_delta2 as u32, 10), ("3Spline_enable_Strength", x.strength as u32, 8)] {
                            fits(name, v, bits)?;
                            p.u(v, bits)
                        }
                    }
                }
            }
        }
        p.flag(self.saturation.is_some());
        if let Some(g) = &self.saturation {
            ensure!(g.len() < 8, "{} gains of colour saturation: at most 7", g.len());
            p.u(g.len() as u32, 3);
            for x in g {
                p.u(*x as u32, 8)
            }
        }
        Ok([&HEADER[..], &self.oriented.to_be_bytes(), &p.bytes()].concat())
    }
    /// What a person reads of it: PQ codes as cd/m² (ST 2084).
    pub fn summary(&self) -> Value {
        let nits = |v: u16| (pq_nits(v as f64 / 4095.0) * 10.0).round() / 10.0;
        json!({"format": "vivid", "version": self.oriented.saturating_sub(4), "max_nits": nits(self.maximum_maxrgb_pq), "average_nits": nits(self.average_maxrgb_pq),
            "min_nits": nits(self.minimum_maxrgb_pq), "targets_nits": self.tone.iter().flatten().map(|t| nits(t.target_max_pq)).collect::<Vec<_>>()})
    }
}
/// Light of a code of PQ (SMPTE ST 2084, ITU-R BT.2100 Table 4).
pub fn pq_nits(e: f64) -> f64 {
    let (m1, m2, c1, c2, c3) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0, 3424.0 / 4096.0, 2413.0 / 4096.0 * 32.0, 2392.0 / 4096.0 * 32.0);
    let p = e.clamp(0.0, 1.0).powf(1.0 / m2);
    10000.0 * ((p - c1).max(0.0) / (c2 - c3 * p)).powf(1.0 / m1)
}
