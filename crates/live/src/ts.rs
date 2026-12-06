//! An MPEG transport stream of one programme (Rec. ITU-T H.222.0 | ISO/IEC 13818-1): H.264 and AAC, with their times.

/// Times of the pictures are this far behind the clock of the stream (90 kHz): who decodes has as long for it.
pub const LATER: u64 = 9000;
const PMT: u16 = 0x1000;
const VIDEO: u16 = 0x100;
const AUDIO: u16 = 0x101;

/// CRC of tables (H.222.0, Annex A).
fn crc(b: &[u8]) -> u32 {
    b.iter().fold(u32::MAX, |c, x| (0..8).fold(c ^ (*x as u32) << 24, |c, _| c << 1 ^ if c >> 31 == 1 { 0x04c1_1db7 } else { 0 }))
}
#[derive(Default)]
pub struct Mux {
    /// Continuity counters: of 0, the table of the programme, pictures, sound, the name.
    cc: [u8; 5],
    tables: Option<u64>,
    /// What programs show of it (ETSI EN 300 468, 6.2.33).
    pub name: String,
}
const SDT: u16 = 0x11;
impl Mux {
    /// A packet's first four bytes; `more`: an adaptation field follows, and bytes behind it unless `empty`.
    fn head(&mut self, pid: u16, begins: bool, field: bool, empty: bool) -> [u8; 4] {
        let c = &mut self.cc[match pid {
            0 => 0,
            PMT => 1,
            VIDEO => 2,
            SDT => 4,
            _ => 3,
        }];
        // (one without bytes does not count: 2.4.3.3)
        let n = if empty { c.wrapping_sub(1) & 15 } else { std::mem::replace(c, (*c + 1) & 15) };
        [0x47, (begins as u8) << 6 | (pid >> 8) as u8, pid as u8, (field as u8) << 5 | (!empty as u8) << 4 | n]
    }
    fn table(&mut self, pid: u16, section: &[u8], out: &mut Vec<u8>) {
        let at = out.len();
        let h = self.head(pid, true, false, false);
        out.extend(h);
        out.push(0);
        out.extend(section);
        out.extend(crc(section).to_be_bytes());
        out.resize(at + 188, 0xff)
    }
    /// What is in the stream (2.4.4), ten times a second.
    fn tables(&mut self, t: u64, out: &mut Vec<u8>) {
        if self.tables.is_some_and(|b| t < b + 9000 && t >= b) {
            return;
        }
        self.tables = Some(t);
        self.table(0, &[0, 0xb0, 13, 0, 1, 0xc1, 0, 0, 0, 1, 0xe0 | (PMT >> 8) as u8, PMT as u8], out);
        let of = |kind: u8, pid: u16| [kind, 0xe0 | (pid >> 8) as u8, pid as u8, 0xf0, 0];
        let mut s = vec![2, 0xb0, 23, 0, 1, 0xc1, 0, 0, 0xe0 | (VIDEO >> 8) as u8, VIDEO as u8, 0xf0, 0];
        // H.264, AAC with ADTS
        s.extend(of(0x1b, VIDEO));
        s.extend(of(0x0f, AUDIO));
        self.table(PMT, &s, out);
        // (EN 300 468, 5.2.3 and Annex A: UTF-8 is said by 0x15 in front)
        let name: Vec<u8> = if self.name.is_ascii() { self.name.bytes().take(100).collect() } else { [&[0x15][..], &self.name.as_bytes()[..self.name.floor_char_boundary(99)]].concat() };
        let mut d = vec![0x48, 0, 1, 6];
        d.extend(b"Pounce");
        d.push(name.len() as u8);
        d.extend(&name);
        d[1] = (d.len() - 2) as u8;
        let mut s = vec![0x42, 0xf0, 0, 0, 1, 0xc1, 0, 0, 0xff, 0x01, 0xff, 0, 1, 0xfc, 0x80 | (d.len() >> 8) as u8, d.len() as u8];
        s.extend(d);
        s[2] = (s.len() + 4 - 3) as u8;
        self.table(SDT, &s, out)
    }
    /// The clock of the stream (90 kHz) alone, while there is no picture.
    pub fn clock(&mut self, t: u64, out: &mut Vec<u8>) {
        self.tables(t, out);
        let at = out.len();
        let h = self.head(VIDEO, false, true, true);
        out.extend(h);
        out.extend([183, 0x10]);
        out.extend(pcr(t));
        out.resize(at + 188, 0xff)
    }
    fn pes(&mut self, pid: u16, t: u64, key: bool, data: &[u8], out: &mut Vec<u8>) {
        let pts = t + LATER;
        let p = |shift: u32| (pts >> shift) as u8;
        // (2.4.3.7: marker bits between the parts of the time)
        let time = [0x21 | p(29) & 0x0e, p(22), p(14) | 1, p(7), (pts << 1) as u8 | 1];
        // (the length of a picture may be left open)
        let len = if pid == VIDEO { 0 } else { (data.len() + 8).min(65535) as u16 };
        let mut head = vec![0, 0, 1, if pid == VIDEO { 0xe0 } else { 0xc0 }];
        head.extend(len.to_be_bytes());
        head.extend([0x84, 0x80, 5]);
        head.extend(time);
        let all = [&head[..], data].concat();
        let mut rest = &all[..];
        let mut first = true;
        while !rest.is_empty() {
            // the clock and the place where it can be begun stand in front of a picture
            let mut field = vec![];
            if first && pid == VIDEO {
                field.push(if key { 0x50 } else { 0x10 });
                field.extend(pcr(t))
            }
            let room = 184 - if field.is_empty() { 0 } else { field.len() + 1 };
            let n = rest.len().min(room);
            // what is left is filled in the field
            let fill = room - n;
            let has = !field.is_empty() || fill > 0;
            let h = self.head(pid, first, has, false);
            out.extend(h);
            if has {
                let len = if field.is_empty() { fill - 1 } else { field.len() + fill };
                out.push(len as u8);
                if field.is_empty() && len > 0 {
                    field.push(0)
                }
                field.resize(len, 0xff);
                out.extend(field)
            }
            out.extend(&rest[..n]);
            rest = &rest[n..];
            first = false
        }
    }
    /// An access unit (Annex B) of the time `t` (90 kHz).
    pub fn picture(&mut self, t: u64, key: bool, data: &[u8], out: &mut Vec<u8>) {
        self.tables(t, out);
        self.pes(VIDEO, t, key, data, out)
    }
    /// Packets of sound, each with its header, from `t` on.
    pub fn sound(&mut self, t: u64, data: &[u8], out: &mut Vec<u8>) {
        self.pes(AUDIO, t, false, data, out)
    }
}
/// 33 bits of 90 kHz, six that are set, nine of 27 MHz (2.4.3.5).
fn pcr(t: u64) -> [u8; 6] {
    let t = t & ((1 << 33) - 1);
    [(t >> 25) as u8, (t >> 17) as u8, (t >> 9) as u8, (t >> 1) as u8, (t << 7) as u8 | 0x7e, 0]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packets_are_whole() {
        // (the table of Annex A is 0 over itself with its CRC)
        let s = [0u8, 0xb0, 13, 0, 1, 0xc1, 0, 0, 0, 1, 0xf0, 0];
        assert_eq!(crc(&[&s[..], &crc(&s).to_be_bytes()].concat()), 0);
        let mut m = Mux::default();
        for n in (1..800).chain([65000]) {
            let mut o = vec![];
            let data: Vec<u8> = (0..n).map(|i| i as u8).collect();
            m.picture(1 << 20, n == 1, &data, &mut o);
            m.sound(1 << 20, &data, &mut o);
            m.clock(1 << 20, &mut o);
            assert!(o.len().is_multiple_of(188) && o.chunks(188).all(|p| p[0] == 0x47), "{n}");
            for pid in [VIDEO, AUDIO] {
                let mut got: Vec<u8> = vec![];
                for p in o.chunks(188).filter(|p| (p[1] as u16 & 31) << 8 | p[2] as u16 == pid && p[3] & 16 != 0) {
                    got.extend(&p[4 + if p[3] & 32 != 0 { p[4] as usize + 1 } else { 0 }..])
                }
                assert_eq!(&got[14..], data, "{n} {pid:x}")
            }
        }
    }
}
