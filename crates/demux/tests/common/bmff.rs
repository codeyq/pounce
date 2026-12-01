//! Hand-built ISO-BMFF files for layouts ffmpeg cannot write.
#![allow(dead_code)]
pub fn cat(parts: &[&[u8]]) -> Vec<u8> { parts.concat() }
pub fn bx(t: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    let n: usize = parts.iter().map(|p| p.len()).sum();
    let mut o = Vec::with_capacity(n + 8);
    o.extend_from_slice(&(n as u32 + 8).to_be_bytes());
    o.extend_from_slice(t);
    parts.iter().for_each(|p| o.extend_from_slice(p));
    o
}
pub fn fbx(t: &[u8; 4], ver: u8, flags: u32, parts: &[&[u8]]) -> Vec<u8> {
    let vf = ((ver as u32) << 24 | flags).to_be_bytes();
    let mut p: Vec<&[u8]> = vec![&vf];
    p.extend_from_slice(parts);
    bx(t, &p)
}
pub fn u16s(v: &[u16]) -> Vec<u8> { v.iter().flat_map(|x| x.to_be_bytes()).collect() }
pub fn u32s(v: &[u32]) -> Vec<u8> { v.iter().flat_map(|x| x.to_be_bytes()).collect() }
pub fn i32s(v: &[i32]) -> Vec<u8> { v.iter().flat_map(|x| x.to_be_bytes()).collect() }
pub fn ftyp(brand: &[u8; 4]) -> Vec<u8> { bx(b"ftyp", &[brand, &[0; 4], brand, b"isom"]) }
pub fn mvhd(ts: u32, dur: u32, created: u32) -> Vec<u8> { fbx(b"mvhd", 0, 0, &[&u32s(&[created, created, ts, dur, 0x10000]), &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], &u32s(&[0, 0, 0x10000, 0, 0, 0, 0x4000_0000]), &[0; 24], &u32s(&[99])]) }
pub const IDENTITY: [i32; 9] = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000];
pub fn tkhd(id: u32, dur: u32, w: u32, h: u32, m: [i32; 9]) -> Vec<u8> { fbx(b"tkhd", 0, 7, &[&u32s(&[0, 0, id, 0, dur, 0, 0, 0, 0]), &i32s(&m), &u32s(&[w << 16, h << 16])]) }
pub fn mdhd(ts: u32, dur: u32) -> Vec<u8> { fbx(b"mdhd", 0, 0, &[&u32s(&[0, 0, ts, dur]), &u16s(&[0x55c4, 0])]) }
pub fn hdlr(t: &[u8; 4]) -> Vec<u8> { fbx(b"hdlr", 0, 0, &[&[0; 4], t, &[0; 12], b"x\0"]) }
pub fn runs(v: &[(u32, u32)]) -> Vec<u8> { cat(&[&u32s(&[v.len() as u32]), &v.iter().flat_map(|x| u32s(&[x.0, x.1])).collect::<Vec<u8>>()]) }
/// Visual sample entry with extension boxes.
pub fn visual(t: &[u8; 4], w: u16, h: u16, ext: &[&[u8]]) -> Vec<u8> { bx(t, &[&[0, 0, 0, 0, 0, 0, 0, 1], &[0; 16], &u16s(&[w, h]), &u32s(&[0x48_0000, 0x48_0000, 0]), &u16s(&[1]), &[0; 32], &u16s(&[24, 0xffff]), &ext.concat()]) }
pub fn sound(t: &[u8; 4], ch: u16, bits: u16, rate: u32, ext: &[&[u8]]) -> Vec<u8> { bx(t, &[&[0, 0, 0, 0, 0, 0, 0, 1], &[0; 8], &u16s(&[ch, bits, 0, 0]), &u32s(&[rate << 16]), &ext.concat()]) }
pub fn plain_entry(t: &[u8; 4], ext: &[u8]) -> Vec<u8> { bx(t, &[&[0, 0, 0, 0, 0, 0, 0, 1], ext]) }
#[derive(Clone, Default)]
pub struct T {
    pub id: u32,
    pub handler: [u8; 4],
    pub ts: u32,
    pub dur: u32,
    pub entry: Vec<u8>,
    pub stts: Vec<(u32, u32)>,
    pub ctts: Vec<(u32, u32)>,
    pub sizes: Vec<u32>,
    pub uniform: u32,
    pub count: u32,
    pub stsc: Vec<[u32; 3]>,
    pub chunks: Vec<u64>,
    pub stss: Option<Vec<u32>>,
    pub elst: Vec<(u32, i32)>,
    pub w: u32,
    pub h: u32,
    pub matrix: Option<[i32; 9]>,
    /// Extra children of the trak box.
    pub extra: Vec<u8>,
    pub tref: Vec<u8>,
}
impl T {
    pub fn trak(&self) -> Vec<u8> {
        let mut stbl = vec![fbx(b"stsd", 0, 0, &[&u32s(&[1]), &self.entry]), fbx(b"stts", 0, 0, &[&runs(&self.stts)])];
        if !self.ctts.is_empty() {
            stbl.push(fbx(b"ctts", 0, 0, &[&runs(&self.ctts)]));
        }
        stbl.push(fbx(b"stsc", 0, 0, &[&u32s(&[self.stsc.len() as u32]), &self.stsc.iter().flat_map(|e| u32s(e)).collect::<Vec<u8>>()]));
        if self.uniform > 0 {
            stbl.push(fbx(b"stsz", 0, 0, &[&u32s(&[self.uniform, self.count])]));
        } else {
            stbl.push(fbx(b"stsz", 0, 0, &[&u32s(&[0, self.sizes.len() as u32]), &u32s(&self.sizes)]));
        }
        if self.chunks.iter().any(|c| *c > u32::MAX as u64) {
            stbl.push(fbx(b"co64", 0, 0, &[&u32s(&[self.chunks.len() as u32]), &self.chunks.iter().flat_map(|c| c.to_be_bytes()).collect::<Vec<u8>>()]));
        } else {
            stbl.push(fbx(b"stco", 0, 0, &[&u32s(&[self.chunks.len() as u32]), &self.chunks.iter().flat_map(|c| (*c as u32).to_be_bytes()).collect::<Vec<u8>>()]));
        }
        if let Some(s) = &self.stss {
            stbl.push(fbx(b"stss", 0, 0, &[&u32s(&[s.len() as u32]), &u32s(s)]));
        }
        let stbl = bx(b"stbl", &[&stbl.concat()]);
        let minf = bx(b"minf", &[&stbl]);
        let mdia = bx(b"mdia", &[&mdhd(self.ts, self.dur), &hdlr(&self.handler), &minf]);
        let edts = if self.elst.is_empty() { vec![] } else { bx(b"edts", &[&fbx(b"elst", 0, 0, &[&u32s(&[self.elst.len() as u32]), &self.elst.iter().flat_map(|e| cat(&[&u32s(&[e.0]), &i32s(&[e.1, 0x10000])])).collect::<Vec<u8>>()])]) };
        bx(b"trak", &[&tkhd(self.id, self.dur, self.w, self.h, self.matrix.unwrap_or(IDENTITY)), &edts, &self.tref, &mdia, &self.extra])
    }
}
/// moov with the given tracks and extra children.
pub fn moov(ts: u32, dur: u32, tracks: &[T], extra: &[&[u8]]) -> Vec<u8> { bx(b"moov", &[&mvhd(ts, dur, 3_800_000_000), &tracks.iter().map(|t| t.trak()).collect::<Vec<_>>().concat(), &extra.concat()]) }

// ------------------------------------------------------------------ parameter sets
#[derive(Default)]
pub struct W { pub b: Vec<u8>, n: u32 }
impl W {
    pub fn u(&mut self, n: u32, v: u64) -> &mut Self {
        for i in (0..n).rev() {
            if self.n.is_multiple_of(8) {
                self.b.push(0);
            }
            *self.b.last_mut().unwrap() |= ((v >> i & 1) as u8) << (7 - self.n % 8);
            self.n += 1;
        }
        self
    }
    pub fn ue(&mut self, v: u32) -> &mut Self {
        let x = v as u64 + 1;
        let l = 64 - x.leading_zeros();
        self.u(l - 1, 0).u(l, x)
    }
    pub fn se(&mut self, v: i32) -> &mut Self { self.ue(if v > 0 { v as u32 * 2 - 1 } else { (-v) as u32 * 2 }) }
    /// rbsp_trailing_bits and emulation prevention.
    pub fn nal(&mut self) -> Vec<u8> {
        self.u(1, 1);
        let mut o = vec![];
        let mut z = 0;
        for &c in &self.b {
            if z >= 2 && c <= 3 {
                o.push(3);
                z = 0;
            }
            z = if c == 0 { z + 1 } else { 0 };
            o.push(c);
        }
        o
    }
}
/// (full range, primaries, transfer, matrix)
pub type Vui = Option<(bool, u8, u8, u8)>;
fn vui(w: &mut W, v: Vui) {
    match v {
        None => drop(w.u(1, 0)),
        Some((full, p, t, m)) => {
            // aspect, overscan, signal type
            w.u(1, 1).u(1, 0).u(1, 0).u(1, 1).u(3, 5).u(1, full as u64).u(1, 1).u(8, p as u64).u(8, t as u64).u(8, m as u64);
        }
    }
}
pub fn hevc_sps(bits: u32, chroma: u32, w: u32, h: u32, v: Vui) -> Vec<u8> {
    let mut b = W::default();
    let prof = if chroma == 1 && bits == 8 { 1 } else if chroma == 1 { 2 } else { 4 };
    b.u(16, 0x4201).u(4, 0).u(3, 0).u(1, 1).u(2, 0).u(1, 1).u(5, prof).u(32, 1 << (31 - prof)).u(4, 9);
    // range extension constraint flags: max 12 bit, max 10 bit, (8 bit), max 4:2:2
    let c = (1 << 8) | ((bits <= 10) as u64 * (1 << 7)) | ((chroma <= 2) as u64 * (1 << 5));
    b.u(9, if prof == 4 { c } else { 0 }).u(34, 0).u(1, 0).u(8, 150);
    b.ue(0).ue(chroma);
    if chroma == 3 {
        b.u(1, 0);
    }
    b.ue(w).ue(h).u(1, 0).ue(bits - 8).ue(bits - 8).ue(4).u(1, 1).ue(1).ue(0).ue(0);
    for _ in 0..6 {
        b.ue(0);
    }
    // scaling, amp, sao, pcm, st_rps, long term, tmvp, strong intra
    b.u(1, 0).u(1, 0).u(1, 0).u(1, 0).ue(0).u(1, 0).u(1, 0).u(1, 0);
    vui(&mut b, v);
    if v.is_some() {
        b.u(1, 0).u(1, 0).u(1, 0).u(1, 0).u(1, 0).u(1, 0).u(1, 0);
    }
    b.u(1, 0).nal()
}
pub fn avc_sps(profile: u8, bits: u32, chroma: u32, mbw: u32, mbh: u32, v: Vui) -> Vec<u8> {
    let mut b = W::default();
    b.u(8, 0x67).u(8, profile as u64).u(8, 0).u(8, 51).ue(0);
    if profile >= 100 {
        b.ue(chroma).ue(bits - 8).ue(bits - 8).u(1, 0).u(1, 0);
    }
    b.ue(0).ue(0).ue(0).ue(2).u(1, 0).ue(mbw - 1).ue(mbh - 1).u(1, 1).u(1, 1).u(1, 0);
    vui(&mut b, v);
    if v.is_some() {
        b.u(1, 0).u(1, 0).u(1, 0).u(1, 0).u(1, 0).u(1, 0);
    }
    b.nal()
}
pub fn hvcc(sps: &[u8], bits: u8, chroma: u8) -> Vec<u8> {
    let mut o = vec![1, if chroma == 1 { 2 } else { 4 }, 0x20, 0, 0, 0, 0x90, 0, 0, 0, 0, 0, 150, 0xf0, 0, 0xfc, 0xfc | chroma, 0xf8 | (bits - 8), 0xf8 | (bits - 8), 0, 0, 0x0f, 1, 33, 0, 1];
    o.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    o.extend_from_slice(sps);
    bx(b"hvcC", &[&o])
}
pub fn avcc(sps: &[u8]) -> Vec<u8> {
    let mut o = vec![1, sps[1], sps[2], sps[3], 0xff, 0xe1];
    o.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    o.extend_from_slice(sps);
    o.extend_from_slice(&[1, 0, 4, 0x68, 0xee, 0x3c, 0x80]);
    bx(b"avcC", &[&o])
}
pub fn colr_nclx(p: u16, t: u16, m: u16, full: bool) -> Vec<u8> { bx(b"colr", &[b"nclx", &u16s(&[p, t, m]), &[(full as u8) << 7]]) }
pub fn colr_nclc(p: u16, t: u16, m: u16) -> Vec<u8> { bx(b"colr", &[b"nclc", &u16s(&[p, t, m])]) }
/// Video track whose samples live at `at`, 100 bytes each.
pub fn video(entry: Vec<u8>, ts: u32, delta: u32, n: u32, at: u64, w: u32, h: u32) -> T { T { id: 1, handler: *b"vide", ts, dur: n * delta, entry, stts: vec![(n, delta)], sizes: vec![100; n as usize], stsc: vec![[1, n, 1]], chunks: vec![at], w, h, ..Default::default() } }
pub fn hevc_entry(bits: u32, chroma: u32, w: u32, h: u32, v: Vui, ext: &[&[u8]]) -> Vec<u8> {
    let cfg = hvcc(&hevc_sps(bits, chroma, w, h, v), bits as u8, chroma as u8);
    let mut e: Vec<&[u8]> = vec![&cfg];
    e.extend_from_slice(ext);
    visual(b"hvc1", w as u16, h as u16, &e)
}
/// One-sample metadata track.
pub fn meta_track(id: u32, entry: &[u8; 4], size: u32, at: u64) -> T { T { id, handler: *b"meta", ts: 30000, dur: 1001, entry: plain_entry(entry, &[]), stts: vec![(1, 1001)], sizes: vec![size], stsc: vec![[1, 1, 1]], chunks: vec![at], ..Default::default() } }
/// QuickTime metadata: keys + ilst, all UTF-8.
pub fn qt_keys(kv: &[(&str, &str)]) -> Vec<u8> {
    let keys = fbx(b"keys", 0, 0, &[&u32s(&[kv.len() as u32]), &kv.iter().flat_map(|k| cat(&[&u32s(&[k.0.len() as u32 + 8]), b"mdta", k.0.as_bytes()])).collect::<Vec<u8>>()]);
    let il = bx(b"ilst", &[&kv.iter().enumerate().flat_map(|(i, k)| bx(&(i as u32 + 1).to_be_bytes(), &[&bx(b"data", &[&u32s(&[1, 0]), k.1.as_bytes()])])).collect::<Vec<u8>>()]);
    bx(b"meta", &[&hdlr(b"mdta"), &keys, &il])
}
pub fn ilst_text(items: &[(&[u8; 4], &str)]) -> Vec<u8> {
    let il = bx(b"ilst", &[&items.iter().flat_map(|k| bx(k.0, &[&bx(b"data", &[&u32s(&[1, 0]), k.1.as_bytes()])])).collect::<Vec<u8>>()]);
    fbx(b"meta", 0, 0, &[&hdlr(b"mdir"), &il])
}
/// Media payload size reserved at the front of `file`: samples start at 64.
pub const DATA: usize = 8192;
/// ftyp + mdat(`data` at offset 64) + moov + trailing boxes.
pub fn file(brand: &[u8; 4], data: &[u8], moov: &[u8], tail: &[&[u8]]) -> Vec<u8> {
    let f = ftyp(brand);
    let mut body = vec![0u8; 64 - f.len() - 8];
    body.extend_from_slice(data);
    body.resize(DATA - f.len() - 8, 0);
    cat(&[&f, &bx(b"mdat", &[&body]), moov, &tail.concat()])
}
// ------------------------------------------------------------------ protobuf
pub fn pvar(mut v: u64) -> Vec<u8> {
    let mut o = vec![];
    loop {
        let b = (v & 127) as u8;
        v >>= 7;
        if v == 0 {
            o.push(b);
            return o;
        }
        o.push(b | 128);
    }
}
pub fn pint(f: u32, v: u64) -> Vec<u8> { cat(&[&pvar((f as u64) << 3), &pvar(v)]) }
pub fn pmsg(f: u32, parts: &[&[u8]]) -> Vec<u8> { let b = parts.concat(); cat(&[&pvar((f as u64) << 3 | 2), &pvar(b.len() as u64), &b]) }
pub fn pf32(f: u32, v: f32) -> Vec<u8> { cat(&[&pvar((f as u64) << 3 | 5), &v.to_le_bytes()]) }
pub fn pf64(f: u32, v: f64) -> Vec<u8> { cat(&[&pvar((f as u64) << 3 | 1), &v.to_le_bytes()]) }
