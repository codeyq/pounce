//! Track files of a package (`pn_mxf`): pictures of JPEG 2000 (ST 429-4), sound of PCM (ST 429-3 and ST 382 with the labels of channels of
//! ST 429-2 Annex A.3 and ST 377-4), and the timed text of a reel with its font (ST 429-5).
//! Each is one essence track; its id is the material number of its file package (ST 429-3 9.3); its metadata is in the header alone.
use crate::crypt::Sealer;
use crate::{Id, Ids};
use pn_mxf::labels::Ul;
use pn_mxf::{Data, Description, Pattern, Rate, Sound, Sub, Timecode, Track, Wrapping, Writer};
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// What a track file is, for the documents that list it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Sound,
    Subtitle,
    /// A document (playlist, packing list, subtitle of Interop) or a font.
    Other,
}
/// A file of the package, as the documents name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub id: Id,
    /// The name of the file in the package's folder.
    pub name: String,
    pub size: u64,
    pub hash: [u8; 20],
    pub kind: Kind,
    /// Edit units of a track file.
    pub duration: i64,
    /// Its type in the packing list.
    pub mime: String,
}
impl Asset {
    /// Size and digest of a file that is there.
    pub fn of(dir: &Path, name: &str, id: Id, kind: Kind, duration: i64, mime: &str) -> io::Result<Asset> {
        let p = dir.join(name);
        let size = std::fs::metadata(&p)?.len();
        Ok(Asset { id, name: name.into(), size, hash: crate::sha1::of_file(&p)?, kind, duration, mime: mime.into() })
    }
}
/// How the labels of a file are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavour {
    /// SMPTE D-Cinema (ST 429-3): OP-Atom, frame wrapped.
    Smpte,
    /// Interop D-Cinema: the same with the labels of MXF Interop.
    Interop,
}
/// The description that every track file has: one track, the time code from 01:00:00:00 (ST 429-3 9.2.1, its note).
fn base(track: Track, rate: (u32, u32), id: Id, seed: [u8; 16], flavour: Flavour, clip: bool, name: &str) -> Description {
    let fps = (rate.0 as f64 / rate.1.max(1) as f64).round().max(1.0) as u16;
    let when = crate::now();
    Description {
        pattern: Pattern::Atom,
        rate: Rate { num: rate.0, den: rate.1 },
        tracks: vec![track],
        timecode: Some(Timecode { start: 3600 * fps as i64, base: fps, drop: false }),
        name: name.into(),
        company: "Pounce".into(),
        product: "Pounce".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        product_uid: *b"Pounce\0MXF\0\0\0\0\0\x01",
        when,
        seed,
        as11: None,
        wrapping: if clip { Wrapping::Clip } else { Wrapping::Frame },
        package_id: Some(id.0),
        header_only: true,
        extra: vec![],
        subs: vec![],
        interop: flavour == Flavour::Interop,
        layout: pn_mxf::Layout::Plain,
    }
}
pub(crate) fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_be_bytes).collect()
}
/// An element of the register (Elements) by its last eight bytes and version.
pub(crate) fn element(version: u8, tail: [u8; 8]) -> Ul {
    let mut u = [0x06, 0x0e, 0x2b, 0x34, 0x01, 0x01, 0x01, version, 0, 0, 0, 0, 0, 0, 0, 0];
    u[8..].copy_from_slice(&tail);
    u
}
/// A set of the register (Groups) as a local set (byte 6 53h).
pub(crate) fn group(b15: u8) -> Ul {
    [0x06, 0x0e, 0x2b, 0x34, 0x02, 0x53, 0x01, 0x01, 0x0d, 0x01, 0x01, 0x01, 0x01, 0x01, b15, 0x00]
}

/// The pictures of a reel: codestreams, frame by frame; the file begins with the first, which describes them all.
pub struct Pictures {
    path: PathBuf,
    name: String,
    pub id: Id,
    seed: [u8; 16],
    rate: (u32, u32),
    flavour: Flavour,
    /// The descriptor's sizes, depth, sampling and whether it is X'Y'Z'.
    pub what: pn_mxf::j2k::Pictures,
    w: Option<Writer<File>>,
    frames: i64,
    pub sealer: Option<Sealer>,
}
impl Pictures {
    pub fn new(dir: &Path, name: &str, id: Id, seed: [u8; 16], what: pn_mxf::j2k::Pictures, flavour: Flavour) -> Pictures {
        Pictures { path: dir.join(name), name: name.into(), id, seed, rate: what.rate, flavour, what, w: None, frames: 0, sealer: None }
    }
    pub fn push(&mut self, cs: &[u8]) -> io::Result<()> {
        if self.w.is_none() {
            let picture = self.what.picture(cs);
            let sub = pn_mxf::j2k::sub_descriptor(cs, None)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "not a codestream of JPEG 2000"))?;
            let mut d = base(Track::Picture(picture), self.rate, self.id, self.seed, self.flavour, false, &self.name);
            d.subs = vec![(0, sub)];
            self.w = Some(Writer::sealed(File::create(&self.path)?, d, self.sealer.as_ref().map(Sealer::how))?);
        }
        frame(self.w.as_mut().ok_or_else(|| io::Error::other("closed"))?, &mut self.sealer, cs)?;
        self.frames += 1;
        Ok(())
    }
    pub fn frames(&self) -> i64 {
        self.frames
    }
    pub fn finish(self, mime: &str) -> io::Result<Asset> {
        let w = self.w.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "a track file of pictures without a picture"))?;
        w.finish()?;
        Asset::of(self.path.parent().unwrap_or(Path::new(".")), &self.name, self.id, Kind::Picture, self.frames, mime)
    }
}

/// A frame, sealed where the file is.
fn frame(w: &mut Writer<File>, sealer: &mut Option<Sealer>, b: &[u8]) -> io::Result<()> {
    match sealer {
        None => w.frame(&[b]),
        Some(s) => {
            let v = s.seal(&w.source_key(0), b)?;
            w.frame(&[&v])
        }
    }
}
/// Channels of ST 428-12 Table 1 (byte 12 of their label; Table 2): name, symbol.
pub const CHANNELS: [(u8, &str, &str); 10] = [
    (0x01, "Left", "L"),
    (0x02, "Right", "R"),
    (0x03, "Center", "C"),
    (0x04, "LFE", "LFE"),
    (0x05, "Left Surround", "Ls"),
    (0x06, "Right Surround", "Rs"),
    (0x07, "Left Side Surround", "Lss"),
    (0x08, "Right Side Surround", "Rss"),
    (0x09, "Left Rear Surround", "Lrs"),
    (0x0a, "Right Rear Surround", "Rrs"),
];
/// What the channels of a track of sound are together.
#[derive(Debug)]
pub struct Field {
    /// Bytes 12 to 14 of its label (ST 428-12 Table 4, ST 2067-8 Table 4), its name and symbol.
    pub label: [u8; 3],
    pub name: &'static str,
    pub symbol: &'static str,
    /// What each channel of the file is (`CHANNELS`); None: silence, which has no label (ST 429-2 A.3.3).
    pub order: &'static [Option<usize>],
}
/// ST 2067-8 Table 3.
pub static STEREO: Field = Field { label: [0x20, 0x01, 0x00], name: "Standard Stereo", symbol: "ST", order: &[Some(0), Some(1)] };
/// ST 428-12 Table 3, in the order of Channel Configuration 1 (ST 429-2 Table A.3).
pub static FIVE_ONE: Field =
    Field { label: [0x01, 0x00, 0x00], name: "5.1", symbol: "51", order: &[Some(0), Some(1), Some(2), Some(3), Some(4), Some(5)] };
/// ST 428-12 Table 3, in the order of Channel Configuration 5 (ST 429-2 Table A.7): masters.
pub static SEVEN_ONE: Field = Field {
    label: [0x02, 0x00, 0x00],
    name: "7.1DS",
    symbol: "71",
    order: &[Some(0), Some(1), Some(2), Some(3), Some(6), Some(7), Some(8), Some(9)],
};
/// The same for cinemas, whose players often map channels one to one: the rear surrounds are channels 11 and 12 (ISDCF Doc 4 of 2017, its
/// table), for packages of SMPTE, which say it by labels too, and of Interop, which have none.
pub static SEVEN_ONE_CINEMA: Field = Field {
    label: [0x02, 0x00, 0x00],
    name: "7.1DS",
    symbol: "71",
    order: &[Some(0), Some(1), Some(2), Some(3), Some(6), Some(7), None, None, None, None, Some(8), Some(9)],
};
impl Field {
    /// The field of a cinema's track file of so many channels: 6 or 12.
    pub fn of_cinema(channels: u32) -> Option<&'static Field> {
        match channels {
            6 => Some(&FIVE_ONE),
            12 => Some(&SEVEN_ONE_CINEMA),
            _ => None,
        }
    }
    /// The field of a master's track file of so many channels: 2, 6 or 8.
    pub fn of_master(channels: u32) -> Option<&'static Field> {
        match channels {
            2 => Some(&STEREO),
            6 => Some(&FIVE_ONE),
            8 => Some(&SEVEN_ONE),
            _ => None,
        }
    }
    /// The MainSoundConfiguration of ST 429-16 5.4.2.10: "51/L,R,C,LFE,Ls,Rs".
    pub fn configuration(&self) -> String {
        let c: Vec<&str> = self.order.iter().map(|c| c.map_or("-", |c| CHANNELS[c].2)).collect();
        format!("{}/{}", self.symbol, c.join(","))
    }
}
/// ST 429-2 A.3.2 Table A.8: the D-Cinema application of the multichannel audio framework (register:
/// SMPTE4292DCinemaApplicationOfTheMultichannelAudioFramework).
pub const MCA_ASSIGNMENT: Ul = [0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x0d, 0x04, 0x02, 0x02, 0x10, 0x03, 0x02, 0x00, 0x00];
/// The labels of channels and soundfield groups of a cinema's track of sound (ST 377-4; ST 429-2 A.3.3 and A.3.6): its group (ST 428-12
/// Table 3) and a label for each channel that has something in it, every one with its language.
pub fn labels_of_channels(field: &Field, language: &str, ids: &mut Ids) -> Vec<Sub> {
    let spoken = element(0x0d, [0x03, 0x01, 0x01, 0x02, 0x03, 0x15, 0, 0]);
    let mut v = labels(field, ids);
    for s in v.iter_mut() {
        s.props.push((spoken, language.as_bytes().to_vec()));
    }
    v
}
/// The group of a soundfield, then its channels, each with its number from 1 (MCA Channel ID) and the link to the group: what ST 429-2 A.3 and
/// ST 2067-2 Table 7 both ask for, the same mapping of names and symbols (A.3.4, A.3.7; Table 8).
pub(crate) fn labels(field: &Field, ids: &mut Ids) -> Vec<Sub> {
    let mca = |n: u8| element(0x0e, [0x01, 0x03, 0x07, 0x01, n, 0, 0, 0]);
    let dictionary = |b: [u8; 4]| -> Vec<u8> { [&[0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x0d, 0x03, 0x02][..], &b, &[0, 0]].concat() };
    let [a, b, c] = field.label;
    let group_id = ids.fresh();
    let mut v = vec![Sub {
        key: group(0x6c),
        props: vec![
            (mca(0x01), dictionary([0x02, a, b, c])),
            (mca(0x05), group_id.0.to_vec()),
            (mca(0x02), utf16(&format!("sg{}", field.symbol))),
            (mca(0x03), utf16(field.name)),
        ],
    }];
    for (k, c) in field.order.iter().enumerate() {
        let Some((b, name, symbol)) = c.map(|c| CHANNELS[c]) else { continue };
        v.push(Sub {
            key: group(0x6b),
            props: vec![
                (mca(0x01), dictionary([0x01, b, 0x00, 0x00])),
                (mca(0x05), ids.fresh().0.to_vec()),
                (mca(0x02), utf16(&format!("ch{symbol}"))),
                (mca(0x03), utf16(name)),
                (element(0x0e, [0x01, 0x03, 0x04, 0x0a, 0, 0, 0, 0]), (k as u32 + 1).to_be_bytes().to_vec()),
                (mca(0x06), group_id.0.to_vec()),
            ],
        });
    }
    v
}
/// The sound of a reel: 24-bit PCM of `channels`, a frame's samples at a time (frame wrapped: ST 429-2 10.4.3).
pub struct Sounds {
    path: PathBuf,
    name: String,
    pub id: Id,
    w: Writer<File>,
    frames: i64,
    sealer: Option<Sealer>,
}
impl Sounds {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        dir: &Path,
        name: &str,
        id: Id,
        seed: [u8; 16],
        rate: (u32, u32),
        sound: Sound,
        flavour: Flavour,
        language: &str,
        sealer: Option<Sealer>,
    ) -> io::Result<Sounds> {
        let mut d = base(Track::Sound(sound), rate, id, seed, flavour, false, name);
        if flavour == Flavour::Smpte {
            // ChannelAssignment (register: 3D32): the multichannel audio framework (ST 429-2 A.3.2), and its labels
            d.extra.push((0, element(0x07, [0x04, 0x02, 0x01, 0x01, 0x05, 0, 0, 0]), MCA_ASSIGNMENT.to_vec()));
            let mut ids = Ids::new(seed);
            let field = Field::of_cinema(sound.channels).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no soundfield"))?;
            d.subs = labels_of_channels(field, language, &mut ids).into_iter().map(|s| (0, s)).collect();
        }
        let w = Writer::sealed(File::create(dir.join(name))?, d, sealer.as_ref().map(Sealer::how))?;
        Ok(Sounds { path: dir.join(name), name: name.into(), id, w, frames: 0, sealer })
    }
    /// The samples of one frame.
    pub fn push(&mut self, pcm: &[u8]) -> io::Result<()> {
        frame(&mut self.w, &mut self.sealer, pcm)?;
        self.frames += 1;
        Ok(())
    }
    pub fn finish(self) -> io::Result<Asset> {
        self.w.finish()?;
        Asset::of(self.path.parent().unwrap_or(Path::new(".")), &self.name, self.id, Kind::Sound, self.frames, "application/mxf")
    }
}

/// ST 429-5 Table A.1 (register: MXFGCDCinemaTimedTextStream) and Table A.2: the timed text's container and element.
pub const TIMED_TEXT_CONTAINER: Ul = [0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x0a, 0x0d, 0x01, 0x03, 0x01, 0x02, 0x13, 0x01, 0x01];
pub const TIMED_TEXT_ELEMENT: Ul = [0x06, 0x0e, 0x2b, 0x34, 0x01, 0x02, 0x01, 0x01, 0x0d, 0x01, 0x03, 0x01, 0x17, 0x01, 0x0b, 0x01];
/// The timed text of a reel (ST 429-5): the XML clip wrapped in the body, the font in a generic stream partition of its own (body SID 3).
#[allow(clippy::too_many_arguments)]
pub fn timed_text(
    dir: &Path,
    name: &str,
    id: Id,
    seed: [u8; 16],
    rate: (u32, u32),
    duration: i64,
    xml: &str,
    resource: Id,
    font: &[u8],
    language: &str,
    mut sealer: Option<Sealer>,
) -> io::Result<Asset> {
    let data = Data { descriptor: group(0x64), container: TIMED_TEXT_CONTAINER, element: TIMED_TEXT_ELEMENT };
    let mut d = base(Track::Data(data), rate, id, seed, Flavour::Smpte, true, name);
    // Table A.3: ResourceID, UCSEncoding, NamespaceURI; ST 429-2 Annex B: RFC5646LanguageTagList
    d.extra = vec![
        (
            0,
            element(0x0c, [0x01, 0x01, 0x15, 0x12, 0, 0, 0, 0]),
            crate::Id::parse(&xml_id(xml).unwrap_or_default()).unwrap_or(id).0.to_vec(),
        ),
        (0, element(0x0c, [0x04, 0x09, 0x05, 0x00, 0, 0, 0, 0]), utf16("UTF-8")),
        (0, element(0x08, [0x01, 0x02, 0x01, 0x05, 0x01, 0, 0, 0]), utf16(crate::subtitle::NAMESPACE)),
        (0, element(0x0e, [0x03, 0x01, 0x01, 0x02, 0x02, 0x16, 0, 0]), utf16(language)),
    ];
    // Table A.6: the font's id, its type, the body SID of its partition
    d.subs = vec![(
        0,
        Sub {
            key: group(0x65),
            props: vec![
                (element(0x0c, [0x01, 0x01, 0x15, 0x13, 0, 0, 0, 0]), resource.0.to_vec()),
                (element(0x07, [0x04, 0x09, 0x02, 0x01, 0, 0, 0, 0]), utf16("application/x-font-opentype")),
                (element(0x04, [0x01, 0x03, 0x04, 0x04, 0, 0, 0, 0]), 3u32.to_be_bytes().to_vec()),
            ],
        },
    )];
    let mut w = Writer::sealed(File::create(dir.join(name))?, d, sealer.as_ref().map(Sealer::how))?;
    match &mut sealer {
        None => {
            w.append(xml.as_bytes(), duration as u64)?;
            w.resource(3, font)?
        }
        // (the font is as much a part of what is shown)
        Some(s) => {
            let v = s.seal(&TIMED_TEXT_ELEMENT, xml.as_bytes())?;
            w.append(&v, duration as u64)?;
            w.resource(3, &s.seal(&pn_mxf::labels::GENERIC_STREAM_DATA, font)?)?
        }
    }
    w.finish()?;
    Asset::of(dir, name, id, Kind::Subtitle, duration, "application/mxf")
}
/// The document of a timed text track file (ST 429-5: clip wrapped under its element's key).
pub fn text_of(path: &Path) -> io::Result<String> {
    let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, format!("{}: {m}", path.display()));
    // (a font beside the text has 10 MB, ST 429-2 8.5.2, pictures of subtitles more)
    let b = pn_base::bounded::read(path, pn_base::bounded::DOCUMENT)?;
    let at = b.windows(16).position(|w| w == TIMED_TEXT_ELEMENT).ok_or_else(|| bad("no timed text"))? + 16;
    // (a length of BER: one byte, or so many behind it)
    let first = *b.get(at).ok_or_else(|| bad("it ends too soon"))? as usize;
    let more = first.saturating_sub(128);
    let len = match more {
        0 => first,
        n if n <= 8 => b.get(at + 1..at + 1 + n).ok_or_else(|| bad("it ends too soon"))?.iter().fold(0usize, |a, x| a << 8 | *x as usize),
        _ => return Err(bad("a length of no kind")),
    };
    let from = at + 1 + more;
    let d = b.get(from..from.saturating_add(len)).ok_or_else(|| bad("it ends too soon"))?;
    String::from_utf8(d.to_vec()).map_err(|_| bad("its text is no UTF-8"))
}
/// The Id of a document, as it begins.
fn xml_id(xml: &str) -> Option<String> {
    let a = xml.find("<Id>")? + 4;
    Some(xml[a..a + xml[a..].find("</Id>")?].to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    /// ST 429-2 A.3.3 and A.3.6, ST 428-12: one group (sg51, "5.1"; sg71, "7.1DS"), and every channel its label, its symbol with "ch", its
    /// number in the file from 1, its language, the link to the group; silent channels have none. ST 2067-8: Standard Stereo.
    #[test]
    fn channels_have_their_labels() {
        let text = |v: Vec<u8>| String::from_utf16(&v.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap();
        let prop = |s: &Sub, b: u8| s.props.iter().find(|p| p.0[12] == b && p.0[8] == 0x01 && p.0[11] == 0x01).map(|p| p.1.clone());
        let cases: [(&Field, &str, &str, [u8; 4], &[(u32, u8, &str)]); 4] = [
            (
                &FIVE_ONE,
                "sg51",
                "5.1",
                [0x02, 0x01, 0, 0],
                &[(1, 1, "chL"), (2, 2, "chR"), (3, 3, "chC"), (4, 4, "chLFE"), (5, 5, "chLs"), (6, 6, "chRs")],
            ),
            (
                &SEVEN_ONE_CINEMA,
                "sg71",
                "7.1DS",
                [0x02, 0x02, 0, 0],
                &[(1, 1, "chL"), (2, 2, "chR"), (3, 3, "chC"), (4, 4, "chLFE"), (5, 7, "chLss"), (6, 8, "chRss"), (11, 9, "chLrs"), (12, 10, "chRrs")],
            ),
            (
                &SEVEN_ONE,
                "sg71",
                "7.1DS",
                [0x02, 0x02, 0, 0],
                &[(1, 1, "chL"), (2, 2, "chR"), (3, 3, "chC"), (4, 4, "chLFE"), (5, 7, "chLss"), (6, 8, "chRss"), (7, 9, "chLrs"), (8, 10, "chRrs")],
            ),
            (&STEREO, "sgST", "Standard Stereo", [0x02, 0x20, 0x01, 0], &[(1, 1, "chL"), (2, 2, "chR")]),
        ];
        for (field, symbol, name, label, channels) in cases {
            let subs = labels_of_channels(field, "fr", &mut Ids::new([1; 16]));
            assert_eq!(subs.len(), 1 + channels.len(), "{name}");
            assert_eq!(subs[0].key[14], 0x6c);
            assert_eq!(prop(&subs[0], 0x01).unwrap()[10..14], label, "{name}");
            assert_eq!((text(prop(&subs[0], 0x02).unwrap()).as_str(), text(prop(&subs[0], 0x03).unwrap()).as_str()), (symbol, name));
            let group = prop(&subs[0], 0x05).unwrap();
            for (s, (number, b, symbol)) in subs[1..].iter().zip(channels) {
                assert_eq!(s.key[14], 0x6b);
                assert_eq!(prop(s, 0x01).unwrap()[10..14], [0x01, *b, 0, 0], "the label of {symbol}");
                assert_eq!(text(prop(s, 0x02).unwrap()), *symbol);
                let id = s.props.iter().find(|p| p.0[10] == 0x04 && p.0[11] == 0x0a).unwrap().1.clone();
                assert_eq!(u32::from_be_bytes(id.try_into().unwrap()), *number, "{symbol} is channel {number}");
                assert_eq!(s.props.iter().find(|p| p.0[12] == 0x06 && p.0[11] == 0x01).unwrap().1, group, "{symbol} links to the group");
            }
            assert!(subs.iter().all(|s| s.props.iter().any(|p| p.1 == b"fr")), "{name} speaks French");
        }
        assert_eq!(SEVEN_ONE_CINEMA.configuration(), "71/L,R,C,LFE,Lss,Rss,-,-,-,-,Lrs,Rrs");
        assert_eq!(FIVE_ONE.configuration(), "51/L,R,C,LFE,Ls,Rs");
    }
}
