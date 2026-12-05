//! The descriptor of a track file as XML (SMPTE ST 2001-1:2015 "RegXML", as ST 2067-2:2020 6.8 asks a composition playlist to carry it): read
//! from the header metadata of the MXF itself, so that the playlist says what the file says. Names, types and values of enumerations are those
//! of the SMPTE metadata registry (Elements, Groups and Types, 2025).
use crate::xml::Writer;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// The namespaces of the registry: sets (ST 395), elements (ST 335) and types (ST 2003).
pub const NAMESPACES: [(&str, &str); 3] = [
    ("xmlns:r0", "http://www.smpte-ra.org/reg/395/2014/13/1/aaf"),
    ("xmlns:r1", "http://www.smpte-ra.org/reg/335/2012"),
    ("xmlns:r2", "http://www.smpte-ra.org/reg/2003/2012"),
];

/// How a value is written.
#[derive(Clone, Copy)]
enum Kind {
    Unsigned,
    Signed,
    Rational,
    Label,
    Uuid,
    Utf16,
    Text,
    Hex,
    /// An enumeration: value and name.
    Enum(&'static [(u8, &'static str)]),
    /// A batch of 32-bit numbers (VideoLineMap).
    Ints,
    /// Pairs of component code and depth (PixelLayout, J2CLayout).
    Layout,
    /// Chromaticities: one, or three of them, each two 16-bit numbers (MasteringDisplay…).
    Chromaticity,
    Primaries,
    /// Ssiz, XRsiz, YRsiz of every component.
    Sizing,
    /// Pcap and the Ccap of every part.
    Capabilities,
    /// Sets that the value names.
    Sets,
}
use Kind::*;
const LAYOUTS: Kind = Enum(&[(0, "FullFrame"), (1, "SeparateFields"), (2, "OneField"), (3, "MixedFields"), (4, "SegmentedFrame")]);
const SITING: Kind = Enum(&[
    (0, "CoSiting"),
    (1, "HorizontalMidpoint"),
    (2, "ThreeTap"),
    (3, "Quincunx"),
    (4, "Rec601"),
    (5, "LineAlternating"),
    (6, "VerticalMidpoint"),
    (255, "UnknownSiting"),
]);
const SCANNING: Kind = Enum(&[
    (0, "ScanningDirection_LeftToRightTopToBottom"),
    (1, "ScanningDirection_RightToLeftTopToBottom"),
    (2, "ScanningDirection_LeftToRightBottomToTop"),
    (3, "ScanningDirection_RightToLeftBottomToTop"),
    (4, "ScanningDirection_TopToBottomLeftToRight"),
    (5, "ScanningDirection_TopToBottomRightToLeft"),
    (6, "ScanningDirection_BottomToTopLeftToRight"),
    (7, "ScanningDirection_BottomToTopRightToLeft"),
]);
const SIGNAL: Kind = Enum(&[
    (0, "SignalStandard_None"),
    (1, "SignalStandard_ITU601"),
    (2, "SignalStandard_ITU1358"),
    (3, "SignalStandard_SMPTE347M"),
    (4, "SignalStandard_SMPTE274M"),
    (5, "SignalStandard_SMPTE296M"),
    (6, "SignalStandard_SMPTE349M"),
    (7, "SignalStandard_SMPTE428_1"),
]);
const BOOLEAN: Kind = Enum(&[(0, "False"), (1, "True")]);
/// RGBAComponentKind of the registry.
const COMPONENTS: [(u8, &str); 14] = [
    (0x00, "CompNull"),
    (b'A', "CompAlpha"),
    (b'B', "CompBlue"),
    (b'F', "CompFill"),
    (b'G', "CompGreen"),
    (b'P', "CompPalette"),
    (b'R', "CompRed"),
    (b'U', "CompColorDifferenceU"),
    (b'V', "CompColorDifferenceV"),
    (b'Y', "CompLuma"),
    (0xd8, "CompColorX"),
    (0xd9, "CompColorY"),
    (0xda, "CompColorZ"),
    (b'0', "CompNone"),
];
/// The last eight bytes of an element's label, its symbol and its type (the version byte of a label does not tell elements apart).
const ELEMENTS: &[(u64, &str, Kind)] = &[
    (0x0101_1502_0000_0000, "InstanceID", Uuid),
    (0x0520_0701_0800_0000, "LinkedGenerationID", Uuid),
    (0x0601_0104_0610_0000, "SubDescriptors", Sets),
    (0x0601_0103_0500_0000, "LinkedTrackID", Unsigned),
    (0x0406_0101_0000_0000, "SampleRate", Rational),
    (0x0406_0102_0000_0000, "EssenceLength", Signed),
    (0x0601_0104_0102_0000, "ContainerFormat", Label),
    // pictures (ST 377-1 F.4, G)
    (0x0405_0113_0000_0000, "SignalStandard", SIGNAL),
    (0x0401_0301_0400_0000, "FrameLayout", LAYOUTS),
    (0x0401_0502_0200_0000, "StoredWidth", Unsigned),
    (0x0401_0502_0100_0000, "StoredHeight", Unsigned),
    (0x0401_0501_0800_0000, "SampledWidth", Unsigned),
    (0x0401_0501_0700_0000, "SampledHeight", Unsigned),
    (0x0401_0501_0900_0000, "SampledXOffset", Signed),
    (0x0401_0501_0a00_0000, "SampledYOffset", Signed),
    (0x0401_0501_0c00_0000, "DisplayWidth", Unsigned),
    (0x0401_0501_0b00_0000, "DisplayHeight", Unsigned),
    (0x0401_0501_0d00_0000, "DisplayXOffset", Signed),
    (0x0401_0501_0e00_0000, "DisplayYOffset", Signed),
    (0x0401_0101_0100_0000, "ImageAspectRatio", Rational),
    (0x0401_0302_0500_0000, "VideoLineMap", Ints),
    (0x0401_0201_0101_0200, "TransferCharacteristic", Label),
    (0x0401_0601_0000_0000, "PictureCompression", Label),
    (0x0401_0201_0103_0100, "CodingEquations", Label),
    (0x0401_0201_0106_0100, "ColorPrimaries", Label),
    (0x0401_0503_0a00_0000, "ComponentDepth", Unsigned),
    (0x0401_0501_0500_0000, "HorizontalSubsampling", Unsigned),
    (0x0401_0501_1000_0000, "VerticalSubsampling", Unsigned),
    (0x0401_0501_0600_0000, "ColorSiting", SITING),
    (0x0401_0503_0300_0000, "BlackRefLevel", Unsigned),
    (0x0401_0503_0400_0000, "WhiteRefLevel", Unsigned),
    (0x0401_0503_0500_0000, "ColorRange", Unsigned),
    (0x0401_0503_0b00_0000, "ComponentMaxRef", Unsigned),
    (0x0401_0503_0c00_0000, "ComponentMinRef", Unsigned),
    (0x0401_0404_0100_0000, "ScanningDirection", SCANNING),
    (0x0401_0503_0600_0000, "PixelLayout", Layout),
    (0x0401_0302_0700_0000, "DisplayF2Offset", Signed),
    (0x0401_0301_0600_0000, "FieldDominance", Unsigned),
    (0x0401_0501_1300_0000, "ActiveHeight", Unsigned),
    (0x0401_0501_1400_0000, "ActiveWidth", Unsigned),
    (0x0401_0501_1500_0000, "ActiveXOffset", Unsigned),
    (0x0401_0501_1600_0000, "ActiveYOffset", Unsigned),
    (0x0420_0401_0101_0000, "MasteringDisplayPrimaries", Primaries),
    (0x0420_0401_0102_0000, "MasteringDisplayWhitePointChromaticity", Chromaticity),
    (0x0420_0401_0103_0000, "MasteringDisplayMaximumLuminance", Unsigned),
    (0x0420_0401_0104_0000, "MasteringDisplayMinimumLuminance", Unsigned),
    // sound (ST 377-1 F.5, ST 382, ST 2067-2 Annex E)
    (0x0402_0301_0101_0000, "AudioSampleRate", Rational),
    (0x0402_0301_0400_0000, "Locked", BOOLEAN),
    (0x0402_0101_0400_0000, "ChannelCount", Unsigned),
    (0x0402_0303_0400_0000, "QuantizationBits", Unsigned),
    (0x0402_0302_0100_0000, "BlockAlign", Unsigned),
    (0x0402_0303_0500_0000, "AverageBytesPerSecond", Unsigned),
    (0x0402_0101_0500_0000, "ChannelAssignment", Label),
    (0x0402_0101_0600_0000, "ReferenceImageEditRate", Rational),
    (0x0402_0101_0700_0000, "ReferenceAudioAlignmentLevel", Signed),
    // JPEG 2000 (ST 422)
    (0x0401_0603_0100_0000, "Rsiz", Unsigned),
    (0x0401_0603_0200_0000, "Xsiz", Unsigned),
    (0x0401_0603_0300_0000, "Ysiz", Unsigned),
    (0x0401_0603_0400_0000, "XOsiz", Unsigned),
    (0x0401_0603_0500_0000, "YOsiz", Unsigned),
    (0x0401_0603_0600_0000, "XTsiz", Unsigned),
    (0x0401_0603_0700_0000, "YTsiz", Unsigned),
    (0x0401_0603_0800_0000, "XTOsiz", Unsigned),
    (0x0401_0603_0900_0000, "YTOsiz", Unsigned),
    (0x0401_0603_0a00_0000, "Csiz", Unsigned),
    (0x0401_0603_0b00_0000, "PictureComponentSizing", Sizing),
    (0x0401_0603_0c00_0000, "CodingStyleDefault", Hex),
    (0x0401_0603_0d00_0000, "QuantizationDefault", Hex),
    (0x0401_0603_0e00_0000, "J2CLayout", Layout),
    (0x0401_0603_0f00_0000, "J2KExtendedCapabilities", Capabilities),
    // labels of channels (ST 377-4)
    (0x0103_0701_0100_0000, "MCALabelDictionaryID", Label),
    (0x0103_0701_0200_0000, "MCATagSymbol", Utf16),
    (0x0103_0701_0300_0000, "MCATagName", Utf16),
    (0x0103_0701_0500_0000, "MCALinkID", Uuid),
    (0x0103_0701_0600_0000, "SoundfieldGroupLinkID", Uuid),
    (0x0103_040a_0000_0000, "MCAChannelID", Unsigned),
    (0x0301_0102_0315_0000, "RFC5646SpokenLanguage", Text),
    (0x0105_1000_0000_0000, "MCATitle", Utf16),
    (0x0105_1100_0000_0000, "MCATitleVersion", Utf16),
    (0x0302_0102_2000_0000, "MCAAudioContentKind", Utf16),
    (0x0302_0102_2100_0000, "MCAAudioElementKind", Utf16),
    // timed text (ST 429-5)
    (0x0101_1512_0000_0000, "ResourceID", Uuid),
    (0x0409_0500_0000_0000, "UCSEncoding", Utf16),
    (0x0102_0105_0100_0000, "NamespaceURI", Utf16),
    (0x0103_0404_0000_0000, "EssenceStreamID", Unsigned),
    (0x0301_0102_0216_0000, "RFC5646LanguageTagList", Utf16),
];
/// Byte 15 of a set's key and its symbol.
const SETS: &[(u8, &str)] = &[
    (0x28, "CDCIDescriptor"),
    (0x29, "RGBADescriptor"),
    (0x48, "WAVEPCMDescriptor"),
    (0x5a, "JPEG2000SubDescriptor"),
    (0x64, "DCTimedTextDescriptor"),
    (0x65, "DCTimedTextResourceSubDescriptor"),
    (0x67, "ContainerConstraintsSubDescriptor"),
    (0x6b, "AudioChannelLabelSubDescriptor"),
    (0x6c, "SoundfieldGroupLabelSubDescriptor"),
];
/// A set of the header metadata: its key and what it says, by the last eight bytes of each label.
#[derive(Clone, Debug)]
struct Set {
    key: [u8; 16],
    props: Vec<(u64, Vec<u8>)>,
}
impl Set {
    fn get(&self, label: u64) -> Option<&[u8]> {
        self.props.iter().find(|p| p.0 == label).map(|p| p.1.as_slice())
    }
    fn number(&self, label: u64) -> Option<u64> {
        self.get(label).map(number)
    }
}
/// What the top-level file package of a track file says of it.
#[derive(Clone, Debug)]
pub struct Descriptor {
    sets: Vec<Set>,
    top: usize,
    /// The material number of the file package: the id by which packages name the file.
    pub id: crate::Id,
    /// Operational pattern, edit rate and length in edit units.
    pub pattern: [u8; 16],
    pub rate: (u32, u32),
    pub length: i64,
}
fn bad(s: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, s)
}
fn number(v: &[u8]) -> u64 {
    v.iter().take(8).fold(0, |n, b| n << 8 | *b as u64)
}
fn signed(v: &[u8]) -> i64 {
    let n = number(v);
    let bits = 8 * v.len().clamp(1, 8) as u32;
    ((n << (64 - bits)) as i64) >> (64 - bits)
}
fn tail(l: &[u8]) -> u64 {
    number(&l[8..16])
}
fn rational(v: &[u8]) -> (u32, u32) {
    if v.len() < 8 { (0, 1) } else { (number(&v[..4]) as u32, number(&v[4..8]) as u32) }
}
fn hex(v: &[u8]) -> String {
    v.iter().map(|b| format!("{b:02x}")).collect()
}
fn label(v: &[u8]) -> String {
    let h = hex(v);
    format!("urn:smpte:ul:{}", h.as_bytes().chunks(8).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("."))
}
fn uuid(v: &[u8]) -> String {
    v.try_into().map(|b| crate::Id(b).urn()).unwrap_or_default()
}
/// Header metadata has some kilobytes, with a hundred labels some hundred; sets that a descriptor names, each with those that it names.
const METADATA: u64 = 64 << 20;
const NAMED: usize = 4096;
/// The value of a KLV that begins at the start of `b`: where it begins and how long it is.
fn klv(b: &[u8]) -> Option<(usize, usize)> {
    let l = *b.get(16)? as usize;
    if l < 0x80 {
        return Some((17, l));
    }
    let n = l & 0x7f;
    let len = number(b.get(17..17 + n.min(8))?);
    (len <= METADATA).then_some((17 + n, len as usize))
}
/// Items of a batch or array: count, size, the items.
fn items(v: &[u8]) -> Vec<&[u8]> {
    if v.len() < 8 {
        return vec![];
    }
    let size = number(&v[4..8]) as usize;
    if size == 0 { vec![] } else { v[8..].chunks(size).take(number(&v[..4]) as usize).collect() }
}
impl Descriptor {
    /// Reads the header metadata of an MXF file.
    pub fn of(path: &Path) -> io::Result<Descriptor> {
        let (mut f, length) = pn_base::bounded::open(path)?;
        let mut head = vec![];
        (&mut f).take(4096).read_to_end(&mut head)?;
        if !head.starts_with(&[0x06, 0x0e, 0x2b, 0x34, 0x02, 0x05, 0x01, 0x01, 0x0d, 0x01, 0x02, 0x01, 0x01, 0x02]) {
            return Err(bad("not an MXF file"));
        }
        let (at, len) = klv(&head).ok_or_else(|| bad("a header without an end"))?;
        let pack = head.get(at..at + len).filter(|p| p.len() >= 80).ok_or_else(|| bad("a short partition pack"))?.to_vec();
        let count = number(&pack[32..40]);
        if count == 0 || count > METADATA.min(length) {
            return Err(bad("no metadata in the header"));
        }
        f.seek(SeekFrom::Start((at + len) as u64))?;
        let mut meta = vec![0u8; count as usize];
        f.read_exact(&mut meta)?;
        let (mut tags, mut sets) = (std::collections::HashMap::new(), vec![]);
        let mut i = 0;
        while i + 17 <= meta.len() {
            let (at, len) = klv(&meta[i..]).ok_or_else(|| bad("metadata cut short"))?;
            let v = meta.get(i + at..i + at + len).ok_or_else(|| bad("metadata cut short"))?;
            let key: [u8; 16] = meta[i..i + 16].try_into().unwrap_or_default();
            if key[4] == 0x02 && key[5] == 0x05 && key[13] == 0x05 {
                for t in items(v) {
                    if t.len() == 18 {
                        tags.insert(number(&t[..2]) as u16, tail(&t[2..]));
                    }
                }
            } else if key[4] == 0x02 && key[5] == 0x53 {
                let (mut props, mut k) = (vec![], 0);
                while k + 4 <= v.len() {
                    let (tag, n) = (number(&v[k..k + 2]) as u16, number(&v[k + 2..k + 4]) as usize);
                    let x = v.get(k + 4..k + 4 + n).ok_or_else(|| bad("a set cut short"))?;
                    if let Some(l) = tags.get(&tag) {
                        props.push((*l, x.to_vec()));
                    }
                    k += 4 + n;
                }
                sets.push(Set { key, props });
            }
            i += at + len;
        }
        // ST 377-1: the file package that has a descriptor (PackageID 4401h, EssenceDescription 4701h)
        let package = sets
            .iter()
            .find(|s| s.key[14] == 0x37 && s.get(0x0601_0104_0203_0000).is_some())
            .ok_or_else(|| bad("no file package with a descriptor"))?;
        let umid = package.get(0x0101_1510_0000_0000).filter(|u| u.len() == 32).ok_or_else(|| bad("a file package without an id"))?;
        let want = package.get(0x0601_0104_0203_0000).unwrap_or_default();
        let id = crate::Id(umid[16..].try_into().unwrap_or_default());
        let top = sets.iter().position(|s| s.get(0x0101_1502_0000_0000) == Some(want)).ok_or_else(|| bad("the descriptor is missing"))?;
        let rate = sets[top].get(0x0406_0101_0000_0000).map(rational).unwrap_or((0, 1));
        let length = sets[top].get(0x0406_0102_0000_0000).map(signed).unwrap_or(-1);
        Ok(Descriptor { top, id, pattern: pack[64..80].try_into().unwrap_or_default(), rate, length, sets })
    }
    fn top(&self) -> &Set {
        &self.sets[self.top]
    }
    /// The symbol of the descriptor's set (RGBADescriptor, CDCIDescriptor, WAVEPCMDescriptor …).
    pub fn kind(&self) -> &'static str {
        name(&self.top().key).unwrap_or("?")
    }
    /// An element of the descriptor that is a number, by its symbol.
    pub fn number(&self, symbol: &str) -> Option<u64> {
        ELEMENTS.iter().find(|e| e.1 == symbol).and_then(|e| self.top().number(e.0))
    }
    /// An element of the descriptor as XML has it, by its symbol.
    pub fn text(&self, symbol: &str) -> Option<String> {
        let e = ELEMENTS.iter().find(|e| e.1 == symbol)?;
        self.top().get(e.0).and_then(|v| plain(e.2, v))
    }
    /// Symbols of the sub-descriptors.
    pub fn subs(&self) -> Vec<&'static str> {
        self.top()
            .get(0x0601_0104_0610_0000)
            .map(|v| items(v).iter().filter_map(|id| self.by_id(id)).filter_map(|s| name(&s.key)).collect())
            .unwrap_or_default()
    }
    fn by_id(&self, id: &[u8]) -> Option<&Set> {
        self.sets.iter().find(|s| s.get(0x0101_1502_0000_0000) == Some(id))
    }
    /// The descriptor and everything that it refers to, as one fragment. Elements that this table does not know are left out and named.
    pub fn write(&self, w: &mut Writer) -> Vec<String> {
        let mut unknown = vec![];
        self.set(self.top(), w, &mut unknown, 0, &mut NAMED.clone());
        unknown.sort();
        unknown.dedup();
        unknown
    }
    fn set(&self, s: &Set, w: &mut Writer, unknown: &mut Vec<String>, depth: usize, left: &mut usize) {
        let Some(n) = name(&s.key) else {
            unknown.push(label(&s.key));
            return;
        };
        w.open(&format!("r0:{n}"), &[]);
        for (l, v) in &s.props {
            let Some((_, symbol, kind)) = ELEMENTS.iter().find(|e| e.0 == *l) else {
                unknown.push(format!("{l:016x}"));
                continue;
            };
            let el = format!("r1:{symbol}");
            match kind {
                Sets => {
                    w.open(&el, &[]);
                    // (a set that refers to one above it would never end, and one that names another a thousand times, which names ..., not either)
                    for x in items(v).iter().filter(|_| depth < 4) {
                        if *left == 0 {
                            break;
                        }
                        *left -= 1;
                        if let Some(x) = self.by_id(x) {
                            self.set(x, w, unknown, depth + 1, left);
                        }
                    }
                    w.close();
                }
                Ints => {
                    w.open(&el, &[]);
                    for x in items(v) {
                        w.leaf("r2:Int32", &signed(x).to_string());
                    }
                    w.close();
                }
                Layout => {
                    w.open(&el, &[]);
                    for c in v.as_chunks::<2>().0 {
                        w.open("r2:RGBAComponent", &[]);
                        w.leaf("r2:Code", COMPONENTS.iter().find(|x| x.0 == c[0]).map_or("CompNull", |x| x.1));
                        w.leaf("r2:ComponentSize", &c[1].to_string());
                        w.close();
                    }
                    w.close();
                }
                Chromaticity | Primaries => {
                    w.open(&el, &[]);
                    let three = matches!(kind, Primaries);
                    for c in v.as_chunks::<4>().0 {
                        if three {
                            w.open("r2:ColorPrimary", &[]);
                        }
                        w.leaf("r2:X", &number(&c[..2]).to_string());
                        w.leaf("r2:Y", &number(&c[2..]).to_string());
                        if three {
                            w.close();
                        }
                    }
                    w.close();
                }
                Sizing => {
                    w.open(&el, &[]);
                    for c in items(v).iter().filter(|c| c.len() == 3) {
                        w.open("r2:J2KComponentSizing", &[]);
                        for (k, n) in ["r2:Ssiz", "r2:XRSiz", "r2:YRSiz"].iter().enumerate() {
                            w.leaf(n, &c[k].to_string());
                        }
                        w.close();
                    }
                    w.close();
                }
                Capabilities => {
                    w.open(&el, &[]);
                    w.leaf("r2:Pcap", &number(v.get(..4).unwrap_or_default()).to_string());
                    w.open("r2:Ccapi", &[]);
                    for c in items(v.get(4..).unwrap_or_default()) {
                        w.leaf("r2:UInt16", &number(c).to_string());
                    }
                    w.close();
                    w.close();
                }
                k => match plain(*k, v) {
                    Some(t) => {
                        w.leaf(&el, &t);
                    }
                    None => unknown.push(format!("{symbol} {}", hex(v))),
                },
            }
        }
        w.close();
    }
}
fn name(key: &[u8; 16]) -> Option<&'static str> {
    SETS.iter().find(|s| s.0 == key[14] && key[8..14] == [0x0d, 0x01, 0x01, 0x01, 0x01, 0x01]).map(|s| s.1)
}
/// A value that is one text.
fn plain(k: Kind, v: &[u8]) -> Option<String> {
    Some(match k {
        Unsigned => number(v).to_string(),
        Signed => signed(v).to_string(),
        Rational => {
            let (n, d) = rational(v);
            format!("{n}/{d}")
        }
        Label => label(v),
        Uuid => uuid(v),
        Utf16 => {
            let u: Vec<u16> = v.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).take_while(|c| *c != 0).collect();
            String::from_utf16_lossy(&u)
        }
        Text => String::from_utf8_lossy(v).trim_end_matches('\0').to_string(),
        Hex => hex(v),
        Enum(names) => names.iter().find(|n| Some(&n.0) == v.first()).map(|n| n.1.to_string())?,
        Ints | Layout | Chromaticity | Primaries | Sizing | Capabilities | Sets => return None,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Every element and set of the table is there once.
    #[test]
    fn names_are_there_once() {
        for (i, e) in ELEMENTS.iter().enumerate() {
            assert!(ELEMENTS[i + 1..].iter().all(|x| x.0 != e.0 && x.1 != e.1), "{}", e.1);
        }
        for (i, e) in SETS.iter().enumerate() {
            assert!(SETS[i + 1..].iter().all(|x| x.0 != e.0 && x.1 != e.1), "{}", e.1);
        }
    }
    /// A set that names itself twenty times is not written out twenty times twenty times twenty.
    #[test]
    fn sets_are_not_multiplied() {
        let id = [9u8; 16];
        let batch = [&[0, 0, 0, 20, 0, 0, 0, 16][..], &id.repeat(20)].concat();
        let key = [6, 14, 43, 52, 2, 0x53, 1, 1, 13, 1, 1, 1, 1, 1, 0x48, 0];
        let set = Set { key, props: vec![(0x0101_1502_0000_0000, id.to_vec()), (0x0601_0104_0610_0000, batch)] };
        let d = Descriptor { sets: vec![set], top: 0, id: crate::Id(id), pattern: [0; 16], rate: (25, 1), length: 1 };
        let mut w = Writer::default();
        d.write(&mut w);
        let n = w.finish().matches("<r0:").count();
        assert!((21..=NAMED + 1).contains(&n), "{n} sets");
    }
    #[test]
    fn values_are_written_as_the_types_say() {
        assert_eq!(plain(Rational, &[0, 0, 0x5d, 0xc0, 0, 0, 3, 0xe9]).as_deref(), Some("24000/1001"));
        assert_eq!(plain(Signed, &[0xff, 0xff, 0xff, 0xfe]).as_deref(), Some("-2"));
        assert_eq!(plain(Signed, &[0xec]).as_deref(), Some("-20"));
        assert_eq!(plain(LAYOUTS, &[1]).as_deref(), Some("SeparateFields"));
        assert_eq!(plain(Utf16, &[0, 0x35, 0, 0x2e, 0, 0x31]).as_deref(), Some("5.1"));
        assert_eq!(
            plain(Label, &[6, 14, 43, 52, 4, 1, 1, 13, 4, 2, 2, 16, 4, 1, 0, 0]).as_deref(),
            Some("urn:smpte:ul:060e2b34.0401010d.04020210.04010000")
        );
    }
}
