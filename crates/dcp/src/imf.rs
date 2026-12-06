//! The Interoperable Master Package: track files of one kind each (SMPTE ST 2067-5:2020, ST 2067-2:2020), pictures of JPEG 2000
//! (Application #2E, ST 2067-21:2026) or ProRes (RDD 45:2022), sound of one soundfield group (ST 377-4, ST 2067-8), subtitles of IMSC 1.1;
//! a composition playlist that carries every descriptor (ST 2067-3:2020), an output profile list (ST 2067-100:2014), packing list, asset map
//! and volume index. A supplemental package has a playlist of its own that plays the pictures of the package it supplements.
use crate::dcp::{Written, asset_map, map_names};
use crate::regxml::{Descriptor, NAMESPACES};
use crate::subtitle::Cue;
use crate::track::{self, Asset, Field, Kind, element, group, utf16};
use crate::xml::{self, Element, Writer};
use crate::{Id, Ids, base64, date};
use pn_mxf::labels::{self, Ul};
use pn_mxf::{Data, Description, Layout, Pattern, Picture, Rate, Rgba, Sound, Sub, Timecode, Track, Wrapping};
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// The colour systems of ST 2067-21 Table 3 that Pounce writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colour {
    /// COLOR.3.
    Bt709,
    /// COLOR.5.
    Bt2020,
    /// COLOR.6: P3 D65 with the curve of ST 2084.
    P3Pq,
    /// COLOR.7.
    Bt2100Pq,
    /// COLOR.8.
    Bt2100Hlg,
}
impl Colour {
    fn labels(self) -> (Ul, Ul, Ul) {
        match self {
            Colour::Bt709 => (labels::TRANSFER_709, labels::PRIMARIES_709, labels::EQUATIONS_709),
            Colour::Bt2020 => (labels::TRANSFER_2020, labels::PRIMARIES_2020, labels::EQUATIONS_2020),
            // (RDD 44 Table 9)
            Colour::P3Pq => (labels::TRANSFER_PQ, labels::PRIMARIES_P3D65, labels::EQUATIONS_709),
            Colour::Bt2100Pq => (labels::TRANSFER_PQ, labels::PRIMARIES_2020, labels::EQUATIONS_2020),
            Colour::Bt2100Hlg => (labels::TRANSFER_HLG, labels::PRIMARIES_2020, labels::EQUATIONS_2020),
        }
    }
    fn pq(self) -> bool {
        matches!(self, Colour::P3Pq | Colour::Bt2100Pq)
    }
}
/// How the pictures are coded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coding {
    /// R'G'B' 4:4:4 of 12 bits, full range (QE.2), in a codestream a frame.
    Jpeg2000,
    /// A frame of ProRes as a movie has it, by the profile's four characters.
    ProRes([u8; 4]),
}
#[derive(Clone, Debug)]
pub struct Settings {
    pub coding: Coding,
    pub colour: Colour,
    pub title: String,
    /// Kind of content (ST 2067-3 6.1.7): feature, episode, trailer, teaser, test …
    pub kind: String,
    pub rate: (u32, u32),
    pub size: (u32, u32),
    /// Frames of the composition.
    pub frames: i64,
    pub sample_rate: u32,
    /// Channels of sound: 2 (stereo), 6 (5.1) or 8 (7.1), in the order of their field (`track::Field::of_master`).
    pub channels: u32,
    /// RFC 5646.
    pub language: String,
    pub subtitles: Vec<Cue>,
    /// A supplemental package: the folder of the package whose pictures its playlist plays.
    pub base: Option<PathBuf>,
    pub timecode: i64,
    pub seed: [u8; 16],
    pub issued: (u16, u8, u8, u8, u8, u8),
}
/// ST 2067-21 Table 2 and RDD 45 Table 1: frames a second of progressive pictures.
pub const RATES: [(u32, u32); 9] = [(24, 1), (24000, 1001), (25, 1), (30, 1), (30000, 1001), (50, 1), (60, 1), (60000, 1001), (120, 1)];
/// ST 2067-3 6.1.7.1 (scope content-kind).
pub const KINDS: [&str; 12] =
    ["feature", "episode", "short", "trailer", "teaser", "advertisement", "promo", "test", "transitional", "rating", "policy", "psa"];
impl Settings {
    /// What a package of these settings cannot be, in words.
    pub fn problem(&self) -> Option<String> {
        let (w, h) = self.size;
        let (mw, mh) = if self.coding == Coding::Jpeg2000 { (8192, 6224) } else { (4096, 3112) };
        match () {
            _ if !RATES.contains(&self.rate) => Some(format!(
                "an IMF master plays 23.976, 24, 25, 29.97, 30, 50, 59.94, 60 or 120 frames a second, not {:.3}",
                self.rate.0 as f64 / self.rate.1.max(1) as f64
            )),
            _ if w < 16 || h < 16 || w > mw || h > mh => Some(format!("an IMF master of this coding is up to {mw} × {mh}, not {w} × {h}")),
            _ if self.frames < 1 => Some("a package without a frame".into()),
            _ if !matches!(self.sample_rate, 48000 | 96000) => {
                Some(format!("the sound of an IMF master has 48 or 96 kHz, not {} Hz", self.sample_rate))
            }
            _ if Field::of_master(self.channels).is_none() => {
                Some(format!("the sound of an IMF master is stereo, 5.1 or 7.1, not of {} channels", self.channels))
            }
            _ if self.title.trim().is_empty() => Some("a package has a title".into()),
            _ if !KINDS.contains(&self.kind.as_str()) => Some(format!("no kind of content '{}': {}", self.kind, KINDS.join(", "))),
            _ => match self.coding {
                // RDD 45 Table 5
                Coding::ProRes(p) if !matches!(&p, b"apcs" | b"apcn" | b"apch" | b"ap4h" | b"ap4x") => {
                    Some("an IMF master of ProRes is 422 LT, 422, 422 HQ, 4444 or 4444 XQ".into())
                }
                _ => None,
            },
        }
    }
    /// What keeps a package of these settings from playing the pictures of its base, in words: they are as long, as fast, as large and coded as they are.
    pub fn of_base(&self) -> io::Result<Option<String>> {
        Ok(match &self.base {
            Some(b) => self.unlike(&read(b)?),
            None => None,
        })
    }
    fn unlike(&self, b: &Base) -> Option<String> {
        let (n, fps) = (duration(&b.resources), |r: (u32, u32)| pn_base::FrameRate::new(r.0 as i32, r.1.max(1) as i32));
        let coded = |prores: bool| if prores { "ProRes" } else { "JPEG 2000" };
        let prores = self.coding != Coding::Jpeg2000;
        Some(match () {
            _ if b.rate.0 as u64 * self.rate.1 as u64 != self.rate.0 as u64 * b.rate.1 as u64 => {
                format!("the base (the package to supplement) plays {} frames a second, this one {}: a supplemental package plays the pictures of its base; choose its frame rate", fps(b.rate), fps(self.rate))
            }
            _ if n != self.length() => {
                format!("the package to supplement has {n} frames, the timeline {}: a supplemental package is as long as its base", self.frames)
            }
            _ if b.prores != prores => {
                format!("the base (the package to supplement) has pictures of {}, this one would say {}: choose the codec of the base", coded(b.prores), coded(prores))
            }
            _ if b.size.is_some_and(|s| s != self.size) => {
                let (w, h) = b.size.unwrap_or_default();
                format!("the base (the package to supplement) has pictures of {w} × {h}, this one {} × {}: choose the size of the base", self.size.0, self.size.1)
            }
            _ => return None,
        })
    }
    fn fps(&self) -> f64 {
        self.rate.0 as f64 / self.rate.1.max(1) as f64
    }
    /// Frames that the composition lasts: where a frame has no whole number of samples, a multiple of five of them (ST 2067-21 8.3.2).
    pub fn length(&self) -> i64 {
        if (self.sample_rate as u64 * self.rate.1 as u64).is_multiple_of(self.rate.0.max(1) as u64) {
            self.frames
        } else {
            (self.frames + 4) / 5 * 5
        }
    }
    /// What a package of these settings adds, in words.
    pub fn notes(&self) -> Vec<String> {
        let more = self.length() - self.frames;
        let said = || format!("the last frame is shown {more} {} more: at this rate a composition lasts a multiple of five frames (ST 2067-21 8.3.2)", if more == 1 { "time" } else { "times" });
        (more > 0 && self.base.is_none()).then(said).into_iter().collect()
    }
    /// Samples of `frames` frames (a whole number for the frames of `length`).
    fn samples(&self, frames: i64) -> i64 {
        (frames as i128 * self.sample_rate as i128 * self.rate.1 as i128 / self.rate.0.max(1) as i128) as i64
    }
}
/// A package being written into a folder of its own.
pub struct Package {
    dir: PathBuf,
    s: Settings,
    ids: Ids,
    pictures: Option<(Id, String, pn_mxf::Writer<File>)>,
    frames: i64,
    sound: Option<(Id, String, pn_mxf::Writer<File>)>,
    samples: i64,
    pcm: Vec<u8>,
    base: Option<Base>,
    light: Option<(u16, u16)>,
    drop: bool,
    made: Vec<String>,
    own_folder: bool,
}
/// What a supplemental package plays of the package that it supplements.
struct Base {
    /// Resources of the pictures, as the playlist of the base has them, and the track files that they name, by their ids.
    resources: Vec<Element>,
    files: Vec<(Id, PathBuf)>,
    /// What its playlist says of their light.
    light: Option<(u16, u16)>,
    rate: (u32, u32),
    /// Its application is ProRes (RDD 45).
    prores: bool,
    /// Of the first track file.
    size: Option<(u32, u32)>,
}
impl Package {
    pub fn create(dir: &Path, s: Settings) -> io::Result<Package> {
        let invalid = |m: String| io::Error::new(io::ErrorKind::InvalidInput, m);
        if let Some(p) = s.problem() {
            return Err(invalid(p));
        }
        let base = s.base.as_deref().map(read).transpose()?;
        if let (Some(b), Some(folder)) = (&base, &s.base) {
            let n = duration(&b.resources);
            if n != s.length() {
                return Err(invalid(format!("{} has {n} frames, this composition {}", folder.display(), s.length())));
            }
            if let Some(p) = s.unlike(b) {
                return Err(invalid(p));
            }
        }
        let own_folder = crate::place::begin(dir)?;
        let light = base.as_ref().and_then(|b| b.light);
        Ok(Package {
            dir: dir.to_path_buf(),
            ids: Ids::new(s.seed),
            s,
            pictures: None,
            frames: 0,
            sound: None,
            samples: 0,
            pcm: vec![],
            base,
            light,
            drop: false,
            made: vec![],
            own_folder,
        })
    }
    pub fn settings(&self) -> &Settings {
        &self.s
    }
    /// The brightest sample and the brightest average of a frame, in cd/m² (CTA 861-G; ST 2067-21 8.3.3: of pictures of PQ).
    pub fn light(&mut self, max_cll: u16, max_fall: u16) {
        self.light = Some((max_cll, max_fall));
    }
    /// The time code of the composition and of its track files counts in drop frame (SMPTE ST 12-1), where its rate has one.
    pub fn drop_frame(&mut self, yes: bool) {
        self.drop = yes && self.s.rate.1 == 1001 && self.s.fps().round() as i64 % 30 == 0;
    }
    /// A supplemental package takes no pictures: it plays those of its base.
    pub fn wants_pictures(&self) -> bool {
        self.base.is_none()
    }
    fn description(&mut self, id: Id, name: &str, track: Track, layout: Layout) -> Description {
        let base = self.s.fps().round().max(1.0) as u16;
        Description {
            pattern: Pattern::Op1a,
            rate: Rate { num: self.s.rate.0, den: self.s.rate.1 },
            wrapping: if matches!(track, Track::Picture(_)) { Wrapping::Frame } else { Wrapping::Clip },
            tracks: vec![track],
            timecode: Some(Timecode { start: self.s.timecode, base, drop: self.drop }),
            name: name.into(),
            company: "Pounce".into(),
            product: "Pounce".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            product_uid: *b"Pounce\0MXF\0\0\0\0\0\x01",
            when: self.s.issued,
            seed: self.ids.fresh().0,
            as11: None,
            package_id: Some(id.0),
            header_only: false,
            extra: vec![],
            subs: vec![],
            interop: false,
            layout,
        }
    }
    /// The next frame, coded.
    pub fn picture(&mut self, frame: &[u8]) -> io::Result<()> {
        if self.frames >= self.s.frames {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("more than {} frames came", self.s.frames)));
        }
        if self.pictures.is_none() {
            let id = self.ids.fresh();
            let name = format!("video_{id}.mxf");
            let (picture, sub, layout) = self.describe(frame)?;
            let mut d = self.description(id, &name, Track::Picture(picture), layout);
            d.subs = vec![(0, sub)];
            self.made.push(name.clone());
            let w = pn_mxf::Writer::new(File::create(self.dir.join(&name))?, d)?;
            self.pictures = Some((id, name, w));
        }
        let (_, _, w) = self.pictures.as_mut().ok_or_else(|| io::Error::other("no file of pictures is open"))?;
        w.frame(&[frame])?;
        self.frames += 1;
        Ok(())
    }
    /// The descriptor of the pictures: ST 2067-21 7.2 to 7.5, RDD 45 6.5.
    fn describe(&self, first: &[u8]) -> io::Result<(Picture, Sub, Layout)> {
        let s = &self.s;
        let (transfer, primaries, equations) = s.colour.labels();
        let p = pn_mxf::j2k::Pictures {
            width: s.size.0,
            height: s.size.1,
            rate: s.rate,
            rgb: true,
            chroma: 444,
            bits: 12,
            xyz: false,
            timecode: None,
        };
        let mut t = p.picture(first);
        t.transfer = Some(transfer);
        t.primaries = Some(primaries);
        Ok(match s.coding {
            Coding::Jpeg2000 => {
                t.container = (pn_mxf::j2k::CONTAINER_P1, pn_mxf::j2k::CONTAINER_CLIP);
                let sub = pn_mxf::j2k::sub_descriptor(first, Some(&p.layout()))
                    .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "not a codestream of JPEG 2000"))?;
                // (ST 2067-2 5.1.3: 60 seconds)
                (t, sub, Layout::Imf { spacing: (60.0 * s.fps()).round() as u64 })
            }
            Coding::ProRes(f) => {
                if first.get(4..8) != Some(b"icpf".as_slice()) {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "not a frame of ProRes"));
                }
                t.coding = pn_mxf::prores::coding(&f).ok_or_else(|| io::Error::other("no profile of ProRes"))?;
                t.container = (pn_mxf::prores::CONTAINER, pn_mxf::prores::CONTAINER);
                t.element = (pn_mxf::prores::FRAME, pn_mxf::prores::FRAME);
                t.equations = Some(equations);
                if f.starts_with(b"ap4") {
                    // R'G'B' of 12 bits in video range (QE.1)
                    t.rgba = Some(Rgba { min: 256, max: 3760, layout: p.layout() });
                } else {
                    t.rgba = None;
                    t.depth = 10;
                    t.subsampling = (2, 1);
                    t.levels = (64, 940, 897);
                }
                (t, pn_mxf::prores::constraints(), Layout::ProRes { spacing: pn_mxf::prores::spacing(s.fps()) })
            }
        })
    }
    /// Sound of 24 bits (little endian) in the channels of the settings, as it comes.
    pub fn sound(&mut self, pcm: &[u8]) -> io::Result<()> {
        self.pcm.extend(pcm);
        self.drain()
    }
    fn drain(&mut self) -> io::Result<()> {
        let frame = 3 * self.s.channels.max(1) as usize;
        let whole = self.pcm.len() / frame * frame;
        let left = (self.s.samples(self.s.length()) - self.samples).max(0) as usize;
        let n = (whole / frame).min(left);
        if n > 0 {
            if self.sound.is_none() {
                self.begin_sound()?;
            }
            let (_, _, w) = self.sound.as_mut().ok_or_else(|| io::Error::other("no file of sound is open"))?;
            w.append(&self.pcm[..frame * n], n as u64)?;
            self.samples += n as i64;
        }
        self.pcm.drain(..whole);
        Ok(())
    }
    /// ST 2067-2 5.3: wave sound, clip wrapped, one soundfield group with its labels and those of its channels.
    fn begin_sound(&mut self) -> io::Result<()> {
        let id = self.ids.fresh();
        let name = format!("audio_{id}.mxf");
        let sound = Sound { channels: self.s.channels, bits: 24, rate: self.s.sample_rate };
        let mut d = self.description(id, &name, Track::Sound(sound), Layout::Imf { spacing: u64::MAX });
        let rational = |r: (u32, u32)| [r.0.to_be_bytes(), r.1.to_be_bytes()].concat();
        d.extra = vec![
            // Table 5; Annex E: the pictures that the sound goes with, and -20 dBFS as its alignment level
            (0, element(0x07, [0x04, 0x02, 0x01, 0x01, 0x05, 0, 0, 0]), CHANNEL_ASSIGNMENT.to_vec()),
            (0, element(0x0e, [0x04, 0x02, 0x01, 0x01, 0x06, 0, 0, 0]), rational(self.s.rate)),
            (0, element(0x0e, [0x04, 0x02, 0x01, 0x01, 0x07, 0, 0, 0]), vec![(-20i8) as u8]),
        ];
        let field = Field::of_master(self.s.channels).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no soundfield"))?;
        d.subs = labelled(field, &self.s.title, &self.s.language, &mut self.ids).into_iter().map(|x| (0, x)).collect();
        self.made.push(name.clone());
        self.sound = Some((id, name.clone(), pn_mxf::Writer::new(File::create(self.dir.join(&name))?, d)?));
        Ok(())
    }
    /// The rest of the package: silence to the end, the subtitles, the playlists and lists.
    pub fn finish(&mut self) -> io::Result<Written> {
        if self.wants_pictures() && self.frames != self.s.frames {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{} frames of {} came", self.frames, self.s.frames)));
        }
        let mut notes = vec![];
        self.drain()?;
        let total = self.s.samples(self.s.length());
        if self.sound.is_some() {
            while self.samples < total {
                self.pcm = vec![0; 3 * self.s.channels as usize * (total - self.samples).min(48000) as usize];
                self.drain()?;
            }
        }
        notes.extend(self.s.notes());
        let mut tracks: Vec<(&str, Asset)> = vec![];
        if let Some((id, name, w)) = self.pictures.take() {
            w.finish()?;
            tracks.push(("MainImageSequence", Asset::of(&self.dir, &name, id, Kind::Picture, self.frames, "application/mxf")?));
        }
        if let Some((id, name, w)) = self.sound.take() {
            w.finish()?;
            tracks.push(("MainAudioSequence", Asset::of(&self.dir, &name, id, Kind::Sound, self.samples, "application/mxf")?));
        }
        if let Some(a) = self.subtitles()? {
            tracks.push(("SubtitlesSequence", a));
        }
        let cpl = self.cpl(&tracks, &mut notes)?;
        let opl = self.opl(cpl.id)?;
        let mut assets = vec![cpl, opl];
        assets.extend(tracks.into_iter().map(|t| t.1));
        let pkl = self.pkl(&assets)?;
        self.made.extend(map_names(true).map(str::to_string));
        asset_map(&self.dir, true, self.ids.fresh(), &self.s.title, self.s.issued, std::iter::once(&pkl).chain(&assets))?;
        crate::place::end(&self.dir);
        let mut files = vec![pkl];
        files.extend(assets);
        Ok(Written { files, notes, keys: None })
    }
    /// Takes away what this package has written, by the names it gave; its folder where it made that and nothing else is in it.
    pub fn abandon(mut self) {
        self.pictures.take();
        self.sound.take();
        for f in &self.made {
            let _ = std::fs::remove_file(self.dir.join(f));
        }
        crate::place::end(&self.dir);
        if self.own_folder {
            let _ = std::fs::remove_dir(&self.dir);
        }
    }
    /// ST 2067-2 5.4: IMSC 1.1 text in a timed text track file, in a generic font family, which needs no font.
    fn subtitles(&mut self) -> io::Result<Option<Asset>> {
        let cues = crate::subtitle::shown(&self.s.subtitles);
        if cues.is_empty() {
            return Ok(None);
        }
        let (id, doc) = (self.ids.fresh(), self.ids.fresh());
        let name = format!("text_{id}.mxf");
        let xml = crate::subtitle::imsc(&cues, self.s.rate, &self.s.language, &self.s.title);
        let data =
            Data { descriptor: group(0x64), container: crate::track::TIMED_TEXT_CONTAINER, element: crate::track::TIMED_TEXT_ELEMENT };
        let mut d = self.description(id, &name, Track::Data(data), Layout::Imf { spacing: u64::MAX });
        d.extra = vec![
            (0, element(0x0c, [0x01, 0x01, 0x15, 0x12, 0, 0, 0, 0]), doc.0.to_vec()),
            (0, element(0x0c, [0x04, 0x09, 0x05, 0x00, 0, 0, 0, 0]), utf16("UTF-8")),
            (0, element(0x08, [0x01, 0x02, 0x01, 0x05, 0x01, 0, 0, 0]), utf16(crate::subtitle::IMSC)),
            (0, element(0x0e, [0x03, 0x01, 0x01, 0x02, 0x02, 0x16, 0, 0]), utf16(&self.s.language)),
        ];
        self.made.push(name.clone());
        let mut w = pn_mxf::Writer::new(File::create(self.dir.join(&name))?, d)?;
        let n = self.s.length();
        w.append(xml.as_bytes(), n as u64)?;
        w.finish()?;
        Ok(Some(Asset::of(&self.dir, &name, id, Kind::Subtitle, n, "application/mxf")?))
    }
    /// ST 2067-3 with the sequences of ST 2067-2 6.3: one segment, one sequence for each kind of track.
    fn cpl(&mut self, tracks: &[(&str, Asset)], notes: &mut Vec<String>) -> io::Result<Asset> {
        let (id, version) = (self.ids.fresh(), self.ids.fresh());
        let s = self.s.clone();
        let mut w = Writer::default();
        w.open(
            "CompositionPlaylist",
            &[
                ("xmlns", "http://www.smpte-ra.org/schemas/2067-3/2016"),
                ("xmlns:cc", CORE),
                ("xmlns:ds", "http://www.w3.org/2000/09/xmldsig#"),
                ("xmlns:xsi", "http://www.w3.org/2001/XMLSchema-instance"),
            ],
        );
        w.leaf("Id", &id.urn());
        w.leaf("Annotation", &s.title);
        w.leaf("IssueDate", &date(s.issued));
        w.leaf("Issuer", "Pounce");
        w.leaf("Creator", &format!("Pounce {}", env!("CARGO_PKG_VERSION")));
        w.leaf("ContentTitle", &s.title);
        w.leaf("ContentKind", &s.kind);
        w.open("ContentVersionList", &[]);
        w.open("ContentVersion", &[]);
        w.leaf("Id", &version.urn());
        w.leaf("LabelText", &s.title);
        w.close();
        w.close();
        // the descriptor of every track file that the playlist plays (ST 2067-2 6.8)
        let mut encodings: Vec<(Id, Id)> = vec![];
        let mut files: Vec<(Id, PathBuf)> = self.base.iter().flat_map(|b| b.files.clone()).collect();
        files.extend(tracks.iter().map(|(_, a)| (a.id, self.dir.join(&a.name))));
        w.open("EssenceDescriptorList", &[]);
        for (file, path) in &files {
            let d = Descriptor::of(path)?;
            let e = self.ids.fresh();
            w.open("EssenceDescriptor", &NAMESPACES);
            w.leaf("Id", &e.urn());
            let unknown = d.write(&mut w);
            if !unknown.is_empty() {
                notes.push(format!("{}: the playlist's descriptor leaves out {}", path.display(), unknown.join(", ")));
            }
            w.close();
            encodings.push((*file, e));
        }
        w.close();
        w.open("CompositionTimecode", &[]);
        w.leaf("TimecodeDropFrame", if self.drop { "1" } else { "0" });
        let fps = s.fps().round().max(1.0) as i64;
        w.leaf("TimecodeRate", &fps.to_string());
        let t = s.timecode.max(0);
        let plain = || format!("{:02}:{:02}:{:02}:{:02}", t / fps / 3600 % 24, t / fps / 60 % 60, t / fps % 60, t % fps);
        w.leaf("TimecodeStartAddress", &if self.drop { pn_base::FrameRate::new(s.rate.0 as i32, s.rate.1 as i32).timecode(t, true) } else { plain() });
        w.close();
        let rate = format!("{} {}", s.rate.0, s.rate.1);
        w.leaf("EditRate", &rate);
        let secs = s.length() * s.rate.1 as i64 / s.rate.0.max(1) as i64;
        w.leaf("TotalRunningTime", &format!("{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60));
        w.open("LocaleList", &[]);
        w.open("Locale", &[]);
        w.open("LanguageList", &[]);
        w.leaf("Language", &s.language);
        w.close();
        w.close();
        w.close();
        w.open("ExtensionProperties", &[]);
        w.leaf("cc:ApplicationIdentification", application(s.coding));
        // (the pictures of a supplemental package are its base's, and so is what is said of their light)
        if let (true, Some((cll, fall))) = (s.colour.pq() || self.base.is_some(), self.light) {
            let app = [("xmlns:app", "http://www.smpte-ra.org/schemas/2067-21/2016")];
            w.leaf_with("app:MaxCLL", &app, &cll.to_string());
            w.leaf_with("app:MaxFALL", &app, &fall.to_string());
        }
        w.close();
        w.open("SegmentList", &[]);
        w.open("Segment", &[]);
        w.leaf("Id", &self.ids.fresh().urn());
        w.open("SequenceList", &[]);
        let encoding = |f: Id| encodings.iter().find(|e| e.0 == f).map(|e| e.1.urn()).unwrap_or_default();
        if let Some(b) = &self.base {
            w.open("cc:MainImageSequence", &[]);
            w.leaf("Id", &self.ids.fresh().urn());
            w.leaf("TrackId", &self.ids.fresh().urn());
            w.open("ResourceList", &[]);
            for r in &b.resources {
                w.open("Resource", &[("xsi:type", "TrackFileResourceType")]);
                w.leaf("Id", &self.ids.fresh().urn());
                w.leaf("EditRate", &rate);
                for k in ["IntrinsicDuration", "EntryPoint", "SourceDuration", "RepeatCount"] {
                    if r.child(k).is_some() {
                        w.leaf(k, &r.text_of(k));
                    }
                }
                let file = Id::parse(&r.text_of("TrackFileId")).unwrap_or_default();
                w.leaf("SourceEncoding", &encoding(file));
                w.leaf("TrackFileId", &file.urn());
                if r.child("Hash").is_some() {
                    w.leaf("Hash", &r.text_of("Hash"));
                    w.leaf_with("HashAlgorithm", &[("Algorithm", SHA1)], "");
                }
                w.close();
            }
            w.close();
            w.close();
        }
        for (kind, a) in tracks {
            w.open(&format!("cc:{kind}"), &[]);
            w.leaf("Id", &self.ids.fresh().urn());
            w.leaf("TrackId", &self.ids.fresh().urn());
            w.open("ResourceList", &[]);
            // what plays: the whole file, and of pictures that are too few for whole samples the last one again
            let more = if a.kind == Kind::Picture { s.length() - s.frames } else { 0 };
            let sound = format!("{} 1", s.sample_rate);
            for (entry, n, times) in [(0, a.duration, 1), (a.duration - 1, 1, more)] {
                if times < 1 {
                    continue;
                }
                w.open("Resource", &[("xsi:type", "TrackFileResourceType")]);
                w.leaf("Id", &self.ids.fresh().urn());
                w.leaf("EditRate", if a.kind == Kind::Sound { &sound } else { &rate });
                w.leaf("IntrinsicDuration", &a.duration.to_string());
                w.leaf("EntryPoint", &entry.to_string());
                w.leaf("SourceDuration", &n.to_string());
                w.leaf("RepeatCount", &times.to_string());
                w.leaf("SourceEncoding", &encoding(a.id));
                w.leaf("TrackFileId", &a.id.urn());
                w.leaf("Hash", &base64(&a.hash));
                w.leaf_with("HashAlgorithm", &[("Algorithm", SHA1)], "");
                w.close();
            }
            w.close();
            w.close();
        }
        self.write("CPL", id, w)
    }
    /// ST 2067-100 Annex B: a simple output profile list: the composition as it is.
    fn opl(&mut self, cpl: Id) -> io::Result<Asset> {
        let id = self.ids.fresh();
        let mut w = Writer::default();
        w.open(
            "OutputProfileList",
            &[("xmlns", "http://www.smpte-ra.org/schemas/2067-100/2014"), ("xmlns:xsi", "http://www.w3.org/2001/XMLSchema-instance")],
        );
        w.leaf("Id", &id.urn());
        w.leaf("Annotation", &self.s.title);
        w.leaf("IssueDate", &date(self.s.issued));
        w.leaf("Issuer", "Pounce");
        w.leaf("Creator", &format!("Pounce {}", env!("CARGO_PKG_VERSION")));
        w.leaf("CompositionPlaylistId", &cpl.urn());
        w.leaf("AliasList", "");
        w.open("MacroList", &[]);
        w.open("Macro", &[("xsi:type", "PresetMacroType")]);
        w.leaf("Name", "preset");
        w.leaf("Annotation", "The composition as it is");
        w.leaf("Preset", "playback_cpl");
        w.close();
        w.close();
        self.write("OPL", id, w)
    }
    /// ST 2067-2 7.3 and Annex J.
    fn pkl(&mut self, assets: &[Asset]) -> io::Result<Asset> {
        let id = self.ids.fresh();
        let mut w = Writer::default();
        w.open("PackingList", &[("xmlns", "http://www.smpte-ra.org/schemas/2067-2/2016/PKL")]);
        w.leaf("Id", &id.urn());
        w.leaf("AnnotationText", &self.s.title);
        w.leaf("IssueDate", &date(self.s.issued));
        w.leaf("Issuer", "Pounce");
        w.leaf("Creator", &format!("Pounce {}", env!("CARGO_PKG_VERSION")));
        w.open("AssetList", &[]);
        for a in assets {
            w.open("Asset", &[]);
            w.leaf("Id", &a.id.urn());
            w.leaf("AnnotationText", &a.name);
            w.leaf("Hash", &base64(&a.hash));
            w.leaf("Size", &a.size.to_string());
            w.leaf("Type", &a.mime);
            w.leaf("OriginalFileName", &a.name);
            w.leaf_with("HashAlgorithm", &[("Algorithm", SHA1)], "");
            w.close();
        }
        w.close();
        self.write("PKL", id, w)
    }
    fn write(&mut self, what: &str, id: Id, w: Writer) -> io::Result<Asset> {
        let name = format!("{what}_{id}.xml");
        self.made.push(name.clone());
        std::fs::write(self.dir.join(&name), w.finish())?;
        Asset::of(&self.dir, &name, id, Kind::Other, 0, "text/xml")
    }
}
pub(crate) const CORE: &str = "http://www.smpte-ra.org/ns/2067-2/2020";
const SHA1: &str = "http://www.w3.org/2000/09/xmldsig#sha1";
/// ST 2067-2 Table 5 (register: SMPTEST20672ApplicationOfTheMXFMultichannelAudioFramework).
const CHANNEL_ASSIGNMENT: Ul = [0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x0d, 0x04, 0x02, 0x02, 0x10, 0x04, 0x01, 0x00, 0x00];
/// ST 2067-21 8.1 and RDD 45 Table 6.
pub fn application(c: Coding) -> &'static str {
    match c {
        Coding::Jpeg2000 => "http://www.smpte-ra.org/ns/2067-21/5ED",
        Coding::ProRes(_) => "tag:apple.com,2017:imf:rdd45:2022",
    }
}
/// The labels of a soundfield and its channels (`track::labels`) with the items of ST 2067-2 Table 7.
fn labelled(field: &Field, title: &str, language: &str, ids: &mut Ids) -> Vec<Sub> {
    let mut v = track::labels(field, ids);
    if let Some(g) = v.first_mut() {
        g.props.extend([
            (element(0x0d, [0x03, 0x01, 0x01, 0x02, 0x03, 0x15, 0, 0]), language.as_bytes().to_vec()),
            (element(0x0e, [0x01, 0x05, 0x10, 0, 0, 0, 0, 0]), utf16(title)),
            (element(0x0e, [0x01, 0x05, 0x11, 0, 0, 0, 0, 0]), utf16("1")),
            (element(0x0e, [0x03, 0x02, 0x01, 0x02, 0x20, 0, 0, 0]), utf16("PRM")),
            (element(0x0e, [0x03, 0x02, 0x01, 0x02, 0x21, 0, 0, 0]), utf16("FCMP")),
        ]);
    }
    v
}
/// Frames that resources play.
pub(crate) fn duration(resources: &[Element]) -> i64 {
    let n = |r: &Element, k: &str, other: i64| r.text_of(k).parse::<i64>().unwrap_or(other);
    resources.iter().fold(0, |sum: i64, r| {
        let (whole, entry) = (n(r, "IntrinsicDuration", 0), n(r, "EntryPoint", 0));
        sum.saturating_add(n(r, "SourceDuration", whole.saturating_sub(entry)).saturating_mul(n(r, "RepeatCount", 1)))
    })
}
/// Frames that a composition may play: ten days at 120 a second. (A resource may say that it is repeated for ever.)
const FRAMES: i64 = 120 * 86_400 * 10;
/// "24000 1001", as rates stand in a playlist.
fn rate_of(t: &str) -> Option<(u32, u32)> {
    let (a, b) = t.trim().split_once(' ')?;
    Some((a.parse().ok()?, b.trim().parse().ok()?)).filter(|r| (1..=1 << 30).contains(&r.0) && (1..=1 << 30).contains(&r.1))
}
/// Whether the package in `dir` has a playlist of IMF.
pub fn is_one(dir: &Path) -> bool {
    let paths = crate::check::asset_map(dir).map(|x| x.1).unwrap_or_default();
    paths.values().filter(|p| p.ends_with(".xml")).any(|p| crate::check::document(dir, p).is_ok_and(|t| t.contains("<SegmentList")))
}
/// Frames of the (first) composition of a package.
pub fn frames(dir: &Path) -> io::Result<i64> {
    read(dir).map(|b| duration(&b.resources))
}
/// What the (first) composition of a master plays, for whoever makes something else of it.
#[derive(Clone, Debug, Default)]
pub struct Contents {
    pub title: String,
    pub language: String,
    pub rate: (u32, u32),
    /// Frames of the composition time code's beginning, and whether it counts in drop frame.
    pub timecode: i64,
    pub drop_frame: bool,
    /// The coding of its application is ProRes (RDD 45).
    pub prores: bool,
    /// Track files of pictures: the file, the first frame, how many, how often.
    pub pictures: Vec<(PathBuf, i64, i64, i64)>,
    pub sound: Vec<PathBuf>,
    pub text: Vec<PathBuf>,
}
/// Reads the composition of a package whose track files are all in it.
pub fn contents(dir: &Path) -> io::Result<Contents> {
    let bad = |m: String| io::Error::new(io::ErrorKind::InvalidData, m);
    let (_, paths) = crate::check::asset_map(dir).map_err(|e| bad(format!("{}: {e}", dir.display())))?;
    let cpl = playlist(dir, &paths)?;
    let mut c = Contents { title: cpl.text_of("ContentTitle"), ..Default::default() };
    let mut all = vec![];
    cpl.walk(&mut all);
    let said = |n: &str| all.iter().find(|e| e.name == n).map(|e| e.text.trim().to_string()).unwrap_or_default();
    c.language = said("Language");
    c.prores = said("ApplicationIdentification").contains("rdd45");
    c.rate = rate_of(&cpl.text_of("EditRate")).ok_or_else(|| bad("a composition without an edit rate".into()))?;
    // (ST 2067-3 6.2.1.3: what stands between the numbers says nothing, the element beside them says how they count)
    let tc: Vec<String> = said("TimecodeStartAddress").split(|x: char| !x.is_ascii_digit()).map(str::to_string).collect();
    if let [h, m, s, f] = &tc[..] {
        let sign = if matches!(said("TimecodeDropFrame").as_str(), "1" | "true") { ';' } else { ':' };
        let at = pn_base::FrameRate::new(c.rate.0 as i32, c.rate.1 as i32).parse_timecode(&format!("{h}:{m}:{s}{sign}{f}"));
        (c.timecode, c.drop_frame) = at.unwrap_or_default();
    }
    let mut all_frames = 0i64;
    for s in all.iter().filter(|e| ["MainImageSequence", "MainAudioSequence", "SubtitlesSequence"].contains(&e.name.as_str())) {
        for r in s.child("ResourceList").into_iter().flat_map(|l| l.all("Resource")) {
            let id = Id::parse(&r.text_of("TrackFileId")).ok_or_else(|| bad("a resource without a track file".into()))?;
            let path = paths.get(&id).ok_or_else(|| bad(format!("{} plays {id}, which is in the package that it supplements", dir.display())))?;
            let file = crate::check::inside(dir, path).map_err(bad)?;
            let n = |k: &str, other: i64| r.text_of(k).parse::<i64>().unwrap_or(other);
            let (whole, entry) = (n("IntrinsicDuration", 0), n("EntryPoint", 0));
            match s.name.as_str() {
                "MainImageSequence" => {
                    let (play, times) = (n("SourceDuration", whole.saturating_sub(entry)), n("RepeatCount", 1));
                    all_frames = all_frames.saturating_add(play.saturating_mul(times));
                    if entry < 0 || play < 1 || times < 1 || entry.saturating_add(play) > whole || all_frames > FRAMES {
                        return Err(bad(format!("{path} plays {play} frames from {entry} of {whole}, {times} times")));
                    }
                    c.pictures.push((file, entry, play, times))
                }
                "MainAudioSequence" => c.sound.push(file),
                _ => c.text.push(file),
            }
        }
    }
    if c.pictures.is_empty() {
        return Err(bad("a composition without pictures".into()));
    }
    Ok(c)
}
/// The (first) composition playlist of a package.
fn playlist(dir: &Path, paths: &std::collections::HashMap<Id, String>) -> io::Result<Element> {
    let mut names: Vec<_> = paths.iter().filter(|p| p.1.ends_with(".xml")).collect();
    names.sort();
    names
        .into_iter()
        .filter_map(|(_, p)| crate::check::document(dir, p).ok())
        .filter_map(|t| xml::parse(&t).ok())
        .find(|e| e.name == "CompositionPlaylist" && e.child("SegmentList").is_some())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, format!("{} has no composition of IMF", dir.display())))
}
/// The pictures of the (first) composition of a package.
fn read(dir: &Path) -> io::Result<Base> {
    let bad = |m: String| io::Error::new(io::ErrorKind::InvalidData, m);
    let (_, paths) = crate::check::asset_map(dir).map_err(|e| bad(format!("{}: {e}", dir.display())))?;
    let cpl = playlist(dir, &paths)?;
    let mut all = vec![];
    cpl.walk(&mut all);
    let resources: Vec<Element> = all
        .iter()
        .filter(|e| e.name == "MainImageSequence")
        .flat_map(|e| e.child("ResourceList").map(|l| l.all("Resource").cloned().collect::<Vec<_>>()).unwrap_or_default())
        .collect();
    let mut files: Vec<(Id, PathBuf)> = vec![];
    for r in &resources {
        let id = Id::parse(&r.text_of("TrackFileId")).ok_or_else(|| bad("pictures without a track file".into()))?;
        let path = paths.get(&id).ok_or_else(|| bad(format!("{} plays {id}, which is not in it", dir.display())))?;
        if !files.iter().any(|f| f.0 == id) {
            files.push((id, crate::check::inside(dir, path).map_err(bad)?));
        }
    }
    if files.is_empty() {
        return Err(bad("a composition without pictures".into()));
    }
    let text = |n: &str| all.iter().find(|e| e.name == n).map(|e| e.text.trim().to_string()).unwrap_or_default();
    let said = |n: &str| text(n).parse::<u16>().ok();
    let rate = rate_of(&cpl.text_of("EditRate")).ok_or_else(|| bad("a composition without an edit rate".into()))?;
    let of = |d: &Descriptor, n: &str| d.number(n).map(|v| v as u32);
    let size = Descriptor::of(&files[0].1).ok().and_then(|d| of(&d, "StoredWidth").zip(of(&d, "StoredHeight")));
    Ok(Base { resources, files, light: said("MaxCLL").zip(said("MaxFALL")), rate, prores: text("ApplicationIdentification").contains("rdd45"), size })
}
