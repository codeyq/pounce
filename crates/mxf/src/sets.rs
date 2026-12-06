//! Header metadata (ST 377-1 Annex A, B, E, F; ST 390 7.3.1 for OP-Atom): one material package, one top-level file package, a time code track
//! in both, a static track with AS-11 core metadata where it is asked for.
use crate::labels::{self, Ul, kind};
use crate::{As11, Description, Pattern, Tags, Track, Wrapping, Writer, batch, rational};

/// Dynamic local tags (ST 377-1 9.2.2), from FFFFh down, one for every label, announced in the primer. A label that a static tag of the
/// primer has already (EssenceStreamID of ST 429-5 is BodySID, 3F07h) keeps that tag: a primer names every label once, and readers look a
/// label up by its first tag.
#[derive(Default)]
struct Dynamic(Vec<(u16, Ul)>);
impl Dynamic {
    fn tag(&mut self, ul: Ul) -> u16 {
        if let Some(t) = labels::TAGS.iter().chain(self.0.iter()).find(|x| x.1 == ul) {
            return t.0;
        }
        let t = 0xffff - self.0.len() as u16;
        self.0.push((t, ul));
        t
    }
}

/// Ids that stay the same from the open header to the closed one.
pub(crate) struct Ids {
    seed: [u8; 16],
}
impl Ids {
    pub(crate) fn new(d: &Description) -> Ids {
        Ids { seed: d.seed }
    }
    /// A UUID (ISO/IEC 11578, version 4 and variant bits) from the seed and a number.
    pub(crate) fn uid(&self, n: u64) -> [u8; 16] {
        let mut s = u64::from_le_bytes(self.seed[..8].try_into().unwrap_or_default()) ^ n.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut t = u64::from_le_bytes(self.seed[8..].try_into().unwrap_or_default()) ^ n.rotate_left(29);
        let mix = |x: &mut u64| {
            *x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = *x;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        };
        let (a, b) = (mix(&mut s), mix(&mut t));
        let mut o = [0u8; 16];
        o[..8].copy_from_slice(&a.to_be_bytes());
        o[8..].copy_from_slice(&b.to_be_bytes());
        o[6] = o[6] & 0x0f | 0x40;
        o[8] = o[8] & 0x3f | 0x80;
        o
    }
    /// A basic UMID (ST 330: label, length 13h, instance 0, material number; byte 11 0fh "unidentified", byte 12 20h a UUID as the material
    /// number: ST 429-3 9.3.2).
    fn umid(&self, n: u64) -> [u8; 32] {
        let mut o = [0u8; 32];
        o[..16].copy_from_slice(&[0x06, 0x0a, 0x2b, 0x34, 0x01, 0x01, 0x01, 0x05, 0x01, 0x01, 0x0f, 0x20, 0x13, 0x00, 0x00, 0x00]);
        o[16..].copy_from_slice(&self.uid(n));
        o
    }
    /// The UMID of the top-level file package: of the id that the package gives, else of the seed.
    fn file_package(&self, d: &Description) -> [u8; 32] {
        let mut o = self.umid(n::FP);
        if let Some(id) = d.package_id {
            o[16..].copy_from_slice(&id);
        }
        o
    }
}
/// Numbers of the ids.
mod n {
    pub const PREFACE: u64 = 1;
    pub const IDENT: u64 = 2;
    pub const STORAGE: u64 = 3;
    pub const ECD: u64 = 4;
    pub const MP: u64 = 5;
    pub const FP: u64 = 6;
    pub const GENERATION: u64 = 7;
    pub const DESCRIPTOR: u64 = 8;
    pub const AS11: u64 = 9;
    /// And the next.
    pub const CRYPT: u64 = 10;
    /// Of a track: its set, sequence and component, in packages 0 (material) and 1 (file).
    pub fn track(pkg: u64, k: u64, part: u64) -> u64 {
        1000 + pkg * 300 + k * 3 + part
    }
    pub fn sub(k: u64) -> u64 {
        100 + k
    }
    pub fn subdescriptor(k: u64) -> u64 {
        500 + k
    }
}

/// Track ids: 1 the time code, then the tracks from 2; the static track of AS-11 after them.
fn track_id(k: usize) -> u32 {
    k as u32 + 2
}
fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_be_bytes).collect()
}
fn stamp(w: (u16, u8, u8, u8, u8, u8)) -> [u8; 8] {
    let y = w.0.to_be_bytes();
    [y[0], y[1], w.1, w.2, w.3, w.4, w.5, 0]
}
pub(crate) fn build<W: std::io::Write + std::io::Seek>(w: &Writer<W>, done: bool) -> Vec<u8> {
    let d = &w.d;
    let ids = &w.meta;
    let atom = d.pattern == Pattern::Atom;
    let clip = d.wrapping == Wrapping::Clip;
    let fp = ids.file_package(d);
    let unknown = -1i64;
    // what lasts how long, in edit units of each track
    let length = |_: usize| -> i64 { if done { w.units as i64 } else { unknown } };
    let rate_of = |t: &Track| match (t, clip) {
        (Track::Sound(s), true) => crate::Rate { num: s.rate, den: 1 },
        _ => d.rate,
    };
    let mut sets: Vec<Vec<u8>> = vec![];
    let mut dynamic = Dynamic::default();
    let when = stamp(d.when);
    let generation = ids.uid(n::GENERATION);
    // what a set begins with: its id, and in track files of IMF the generation that wrote it (ST 2067-5 5.3.1)
    let imf = d.layout != crate::Layout::Plain;
    let begin = |id: &[u8; 16]| {
        let mut t = Tags::default();
        t.put(0x3c0a, id);
        if imf {
            t.put(0x0102, &generation);
        }
        t
    };
    // Preface (A.2)
    {
        let mut t = begin(&ids.uid(n::PREFACE));
        t.put(0x3b02, &when);
        t.put(0x3b05, &0x0103u16.to_be_bytes());
        t.put(0x3b07, &1u32.to_be_bytes());
        t.put(0x3b06, &batch(&[ids.uid(n::IDENT)]));
        t.put(0x3b03, &ids.uid(n::STORAGE));
        t.put(0x3b09, &w.op());
        t.put(0x3b0a, &batch(&w.containers()));
        let schemes: Vec<Ul> = d.as11.iter().map(|_| labels::AS11_SCHEME).chain(w.crypt.iter().map(|_| labels::CRYPT_SCHEME)).collect();
        t.put(0x3b0b, &batch(&schemes));
        if atom || imf {
            // ST 390 7.2, ST 2067-5 5.1.1: the primary package is the top-level file package
            t.put(0x3b08, &fp);
        }
        sets.push(t.set(labels::set(kind::PREFACE)));
    }
    // Identification (A.3)
    {
        let mut t = Tags::default();
        t.put(0x3c0a, &ids.uid(n::IDENT));
        t.put(0x3c09, &generation);
        t.put(0x3c01, &utf16(&d.company));
        t.put(0x3c02, &utf16(&d.product));
        t.put(0x3c04, &utf16(&d.version));
        t.put(0x3c05, &d.product_uid);
        t.put(0x3c06, &when);
        sets.push(t.set(labels::set(kind::IDENTIFICATION)));
    }
    // Content storage and the essence container data (A.4, A.5)
    {
        let mut t = begin(&ids.uid(n::STORAGE));
        t.put(0x1901, &batch(&[ids.uid(n::MP), ids.uid(n::FP)]));
        t.put(0x1902, &batch(&[ids.uid(n::ECD)]));
        sets.push(t.set(labels::set(kind::CONTENT_STORAGE)));
        let mut t = begin(&ids.uid(n::ECD));
        t.put(0x2701, &fp);
        t.put(0x3f06, &2u32.to_be_bytes());
        t.put(0x3f07, &1u32.to_be_bytes());
        sets.push(t.set(labels::set(kind::ESSENCE_CONTAINER_DATA)));
    }
    // a track with one sequence of one component
    let track = |sets: &mut Vec<Vec<u8>>,
                 pkg: u64,
                 k: u64,
                 id: u32,
                 number: u32,
                 rate: crate::Rate,
                 def: Ul,
                 comp: Vec<(u16, Vec<u8>)>,
                 comp_kind: u8,
                 dur: i64| {
        let (tid, sid, cid) = (ids.uid(n::track(pkg, k, 0)), ids.uid(n::track(pkg, k, 1)), ids.uid(n::track(pkg, k, 2)));
        let mut t = begin(&tid);
        t.put(0x4801, &id.to_be_bytes());
        t.put(0x4804, &number.to_be_bytes());
        t.put(0x4b01, &rational(rate));
        t.put(0x4b02, &0i64.to_be_bytes());
        t.put(0x4803, &sid);
        sets.push(t.set(labels::set(kind::TIMELINE_TRACK)));
        let mut t = begin(&sid);
        t.put(0x0201, &def);
        t.put(0x0202, &dur.to_be_bytes());
        t.put(0x1001, &batch(&[cid]));
        sets.push(t.set(labels::set(kind::SEQUENCE)));
        let mut t = begin(&cid);
        t.put(0x0201, &def);
        t.put(0x0202, &dur.to_be_bytes());
        for (tag, v) in comp {
            t.put(tag, &v);
        }
        sets.push(t.set(labels::set(comp_kind)));
        tid
    };
    let timecode = d.timecode.unwrap_or(crate::Timecode {
        start: 0,
        base: (d.rate.num as f64 / d.rate.den as f64).round().max(1.0) as u16,
        drop: false,
    });
    // (the time code counts frames, also in a file of sound alone)
    let (tc_rate, tc_start) = (d.rate, timecode.start);
    let tc_dur = if !done {
        unknown
    } else if let (true, Track::Sound(a)) = (clip, &d.tracks[0]) {
        (w.units as u128 * d.rate.num as u128).div_ceil(a.rate as u128 * d.rate.den as u128) as i64
    } else {
        w.units as i64
    };
    let tc = |sets: &mut Vec<Vec<u8>>, pkg: u64| {
        let comp = vec![
            (0x1502, timecode.base.to_be_bytes().to_vec()),
            (0x1501, tc_start.to_be_bytes().to_vec()),
            (0x1503, vec![timecode.drop as u8]),
        ];
        track(sets, pkg, 99, 1, 0, tc_rate, labels::TIMECODE_DEF, comp, kind::TIMECODE, tc_dur)
    };
    // Material package (E.1): what plays, from the file package
    let def_of = |t: &Track| match t {
        Track::Picture(_) => labels::PICTURE_DEF,
        Track::Sound(_) => labels::SOUND_DEF,
        Track::Data(_) => labels::DATA_DEF,
    };
    let mut mp_tracks = vec![tc(&mut sets, 0)];
    for (k, t) in d.tracks.iter().enumerate() {
        let def = def_of(t);
        let comp = vec![(0x1201, 0i64.to_be_bytes().to_vec()), (0x1101, fp.to_vec()), (0x1102, track_id(k).to_be_bytes().to_vec())];
        mp_tracks.push(track(&mut sets, 0, k as u64, track_id(k), 0, rate_of(t), def, comp, kind::SOURCE_CLIP, length(k)));
    }
    if let Some(a) = &d.as11 {
        mp_tracks.push(as11(&mut sets, &mut dynamic, ids, a, track_id(d.tracks.len())));
    }
    {
        let mut t = begin(&ids.uid(n::MP));
        t.put(0x4401, &ids.umid(n::MP));
        t.put(0x4402, &utf16(&d.name));
        t.put(0x4405, &when);
        t.put(0x4404, &when);
        t.put(0x4403, &batch(&mp_tracks));
        sets.push(t.set(labels::set(kind::MATERIAL_PACKAGE)));
    }
    // File package (E.2): the essence, as the descriptor says
    let mut fp_tracks = vec![tc(&mut sets, 1)];
    for (k, t) in d.tracks.iter().enumerate() {
        let def = def_of(t);
        let comp = vec![(0x1201, 0i64.to_be_bytes().to_vec()), (0x1101, [0u8; 32].to_vec()), (0x1102, 0u32.to_be_bytes().to_vec())];
        let number = u32::from_be_bytes(w.element_key(k)[12..].try_into().unwrap_or_default());
        fp_tracks.push(track(&mut sets, 1, k as u64, track_id(k), number, rate_of(t), def, comp, kind::SOURCE_CLIP, length(k)));
    }
    if let Some(c) = &w.crypt {
        fp_tracks.push(crypt(&mut sets, &mut dynamic, ids, c, w.container(&d.tracks[0]), track_id(d.tracks.len())));
    }
    // the sub-descriptors of every track, with their ids; the properties that other mappings add to a descriptor
    let sub_ids: Vec<(usize, [u8; 16])> = d.subs.iter().enumerate().map(|(i, (k, _))| (*k, ids.uid(n::subdescriptor(i as u64)))).collect();
    let more = |s: &mut Tags, dynamic: &mut Dynamic, k: usize| {
        for (_, ul, v) in d.extra.iter().filter(|x| x.0 == k) {
            s.put(dynamic.tag(*ul), v);
        }
        let mine: Vec<[u8; 16]> = sub_ids.iter().filter(|x| x.0 == k).map(|x| x.1).collect();
        if !mine.is_empty() {
            s.put(dynamic.tag(if d.interop { labels::SUB_DESCRIPTORS_INTEROP } else { labels::SUB_DESCRIPTORS }), &batch(&mine));
        }
    };
    let many = d.tracks.len() > 1;
    let mut subs = vec![];
    for (k, t) in d.tracks.iter().enumerate() {
        let id = if many { ids.uid(n::sub(k as u64)) } else { ids.uid(n::DESCRIPTOR) };
        subs.push(id);
        let mut s = begin(&id);
        if many {
            s.put(0x3006, &track_id(k).to_be_bytes());
        }
        s.put(0x3001, &rational(rate_of(t)));
        s.put(0x3002, &length(k).to_be_bytes());
        s.put(0x3004, &w.container(t));
        match t {
            Track::Picture(p) => {
                s.put(0x3201, &p.coding);
                // F.4, G.2: the layout, sizes, aspect, line map and colour of the picture
                s.put(0x320c, &[0]);
                s.put(0x3203, &p.stored.0.to_be_bytes());
                s.put(0x3202, &p.stored.1.to_be_bytes());
                s.put(0x3205, &p.width.to_be_bytes());
                s.put(0x3204, &p.height.to_be_bytes());
                s.put(0x3206, &0i32.to_be_bytes());
                s.put(0x3207, &0i32.to_be_bytes());
                s.put(0x3209, &p.width.to_be_bytes());
                s.put(0x3208, &p.height.to_be_bytes());
                s.put(0x320a, &0i32.to_be_bytes());
                s.put(0x320b, &0i32.to_be_bytes());
                s.put(0x320e, &rational(crate::Rate { num: p.aspect.0, den: p.aspect.1 }));
                let mut map = vec![0, 0, 0, 2, 0, 0, 0, 4];
                map.extend(p.line_map.0.to_be_bytes());
                map.extend(p.line_map.1.to_be_bytes());
                s.put(0x320d, &map);
                if let Some(u) = &p.transfer {
                    s.put(0x3210, u);
                }
                if let Some(u) = &p.primaries {
                    s.put(0x3219, u);
                }
                if let Some(u) = &p.equations {
                    s.put(0x321a, u);
                }
                s.put(0x3215, &[p.signal_standard]);
                match &p.rgba {
                    None => {
                        s.put(0x3301, &p.depth.to_be_bytes());
                        s.put(0x3302, &p.subsampling.0.to_be_bytes());
                        s.put(0x3308, &p.subsampling.1.to_be_bytes());
                        s.put(0x3303, &[0]);
                        s.put(0x3304, &p.levels.0.to_be_bytes());
                        s.put(0x3305, &p.levels.1.to_be_bytes());
                        s.put(0x3306, &p.levels.2.to_be_bytes());
                    }
                    Some(r) => {
                        // G.4: the maximum and minimum code, the components in order (an array of eight pairs, the rest zero)
                        if imf {
                            // (ST 2067-21 Table 9: from left to right, from top to bottom)
                            s.put(0x3405, &[0]);
                        }
                        s.put(0x3406, &r.max.to_be_bytes());
                        s.put(0x3407, &r.min.to_be_bytes());
                        let mut layout = [0u8; 16];
                        for (i, (c, b)) in r.layout.iter().take(8).enumerate() {
                            layout[2 * i] = *c;
                            layout[2 * i + 1] = *b;
                        }
                        s.put(0x3401, &layout);
                    }
                }
                more(&mut s, &mut dynamic, k);
                sets.push(s.set(labels::set(if p.rgba.is_some() { kind::RGBA } else { kind::CDCI })));
            }
            Track::Data(x) => {
                more(&mut s, &mut dynamic, k);
                sets.push(s.set(x.descriptor));
            }
            Track::Sound(a) => {
                // ST 382 9 and ST 377-1 F.5: wave PCM
                let align = (a.channels * a.bits.div_ceil(8)) as u16;
                s.put(0x3d03, &rational(crate::Rate { num: a.rate, den: 1 }));
                s.put(0x3d02, &[1]);
                s.put(0x3d07, &a.channels.to_be_bytes());
                s.put(0x3d01, &a.bits.to_be_bytes());
                s.put(0x3d0a, &align.to_be_bytes());
                s.put(0x3d09, &(a.rate * align as u32).to_be_bytes());
                more(&mut s, &mut dynamic, k);
                sets.push(s.set(labels::set(kind::WAVE)));
            }
        }
    }
    for (i, (_, sub)) in d.subs.iter().enumerate() {
        let mut s = begin(&sub_ids[i].1);
        for (ul, v) in &sub.props {
            s.put(dynamic.tag(*ul), v);
        }
        sets.push(s.set(sub.key));
    }
    if many {
        let mut s = begin(&ids.uid(n::DESCRIPTOR));
        s.put(0x3001, &rational(d.rate));
        s.put(0x3002, &length(0).to_be_bytes());
        // register, Labels: MXFGCGenericEssenceMultipleMappings
        s.put(0x3004, &[0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x03, 0x0d, 0x01, 0x03, 0x01, 0x02, 0x7f, 0x01, 0x00]);
        s.put(0x3f01, &batch(&subs));
        sets.push(s.set(labels::set(kind::MULTIPLE)));
    }
    {
        let mut t = begin(&ids.uid(n::FP));
        t.put(0x4401, &fp);
        t.put(0x4405, &when);
        t.put(0x4404, &when);
        t.put(0x4403, &batch(&fp_tracks));
        t.put(0x4701, &ids.uid(n::DESCRIPTOR));
        sets.push(t.set(labels::set(kind::SOURCE_PACKAGE)));
    }
    // the primer: every static tag that is used, and the dynamic ones
    let mut used: Vec<(u16, Ul)> = labels::TAGS.to_vec();
    used.extend(dynamic.0);
    let mut primer = vec![];
    primer.extend((used.len() as u32).to_be_bytes());
    primer.extend(18u32.to_be_bytes());
    for (tag, ul) in &used {
        primer.extend(tag.to_be_bytes());
        primer.extend(ul);
    }
    let mut o = labels::PRIMER.to_vec();
    o.extend(crate::ber4(primer.len()));
    o.extend(primer);
    for s in sets {
        o.extend(s);
    }
    o
}
/// A static track of the file package with a segment that says how its essence is sealed (ST 429-6: the cryptographic framework and its context).
fn crypt(sets: &mut Vec<Vec<u8>>, dynamic: &mut Dynamic, ids: &Ids, c: &crate::Crypt, source: Ul, id: u32) -> [u8; 16] {
    let uid = |part: u64| ids.uid(n::track(2, 1, part));
    let (framework, context) = (ids.uid(n::CRYPT), ids.uid(n::CRYPT + 1));
    let mut t = Tags::default();
    t.put(0x3c0a, &uid(0));
    t.put(0x4801, &id.to_be_bytes());
    t.put(0x4804, &0u32.to_be_bytes());
    t.put(0x4803, &uid(1));
    sets.push(t.set(labels::set(kind::STATIC_TRACK)));
    let mut t = Tags::default();
    t.put(0x3c0a, &uid(1));
    t.put(0x0201, &labels::DM_DEF);
    t.put(0x1001, &batch(&[uid(2)]));
    sets.push(t.set(labels::set(kind::SEQUENCE)));
    let mut t = Tags::default();
    t.put(0x3c0a, &uid(2));
    t.put(0x0201, &labels::DM_DEF);
    t.put(0x6101, &framework);
    sets.push(t.set(labels::set(kind::DM_SEGMENT)));
    let mut t = Tags::default();
    t.put(0x3c0a, &framework);
    t.put(dynamic.tag(labels::CRYPT_CONTEXT_REF), &context);
    sets.push(t.set(labels::CRYPT_FRAMEWORK));
    let mut t = Tags::default();
    t.put(0x3c0a, &context);
    for (ul, v) in [
        (labels::CRYPT_CONTEXT_ID, c.context),
        (labels::CRYPT_SOURCE, source),
        (labels::CRYPT_CIPHER, labels::AES_128_CBC),
        (labels::CRYPT_MIC, labels::HMAC_SHA1),
        (labels::CRYPT_KEY_ID, c.key_id),
    ] {
        t.put(dynamic.tag(ul), &v);
    }
    sets.push(t.set(labels::CRYPT_CONTEXT));
    uid(0)
}
/// A static track of the material package with a segment that holds the AS-11 core framework (ST 377-1 B.27.3, B.32; the register).
fn as11(sets: &mut Vec<Vec<u8>>, dynamic: &mut Dynamic, ids: &Ids, a: &As11, id: u32) -> [u8; 16] {
    let (tid, sid, seg, fw) = (ids.uid(n::track(2, 0, 0)), ids.uid(n::track(2, 0, 1)), ids.uid(n::track(2, 0, 2)), ids.uid(n::AS11));
    let mut t = Tags::default();
    t.put(0x3c0a, &tid);
    t.put(0x4801, &id.to_be_bytes());
    t.put(0x4804, &0u32.to_be_bytes());
    t.put(0x4803, &sid);
    sets.push(t.set(labels::set(kind::STATIC_TRACK)));
    let mut t = Tags::default();
    t.put(0x3c0a, &sid);
    t.put(0x0201, &labels::DM_DEF);
    t.put(0x1001, &batch(&[seg]));
    sets.push(t.set(labels::set(kind::SEQUENCE)));
    let mut t = Tags::default();
    t.put(0x3c0a, &seg);
    t.put(0x0201, &labels::DM_DEF);
    t.put(0x6101, &fw);
    sets.push(t.set(labels::set(kind::DM_SEGMENT)));
    let props: [(Ul, Vec<u8>); 8] = [
        (labels::AS11_SERIES_TITLE, utf16(&a.series_title)),
        (labels::AS11_PROGRAMME_TITLE, utf16(&a.programme_title)),
        (labels::AS11_EPISODE_TITLE_NUMBER, utf16(&a.episode_title_number)),
        (labels::AS11_SHIM_NAME, utf16(&a.shim_name)),
        (labels::AS11_SHIM_VERSION, vec![a.shim_version.0, a.shim_version.1]),
        (labels::AS11_AUDIO_TRACK_LAYOUT, vec![a.audio_track_layout]),
        (labels::AS11_PRIMARY_AUDIO_LANGUAGE, utf16(&a.primary_audio_language)),
        (labels::AS11_CLOSED_CAPTIONS_PRESENT, vec![a.closed_captions_present as u8]),
    ];
    let mut t = Tags::default();
    t.put(0x3c0a, &fw);
    for (ul, v) in props.iter() {
        t.put(dynamic.tag(*ul), v);
    }
    sets.push(t.set(labels::AS11_CORE));
    tid
}
