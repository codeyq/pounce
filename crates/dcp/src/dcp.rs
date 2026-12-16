//! The D-Cinema Package: track files of every reel, the composition playlist, the packing list, the asset map and the volume index, of SMPTE
//! (ST 429-2:2023, ST 429-7:2006, ST 429-8:2007, ST 429-9:2014, ST 429-16:2014) or of Interop (the PROTO-ASDCP documents of 2004). A
//! supplemental package (a version file) holds its own sound and subtitles and refers to the pictures of the package that it supplements.
use crate::subtitle::{self, Cue};
use crate::track::{self, Asset, Flavour, Kind};
use crate::crypt::{ContentKey, Sealer};
use crate::xml::{self, Writer};
use crate::{Id, Ids, base64, check, date};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standard {
    Smpte,
    Interop,
}
/// The composition metadata's profile (ST 429-16 ExtensionMetadata, as ISDCF names the constraints of SMPTE RDD 52 Bv2.1).
const PROFILE: &str = "SMPTE-RDD-52:2020-Bv2.1";
/// ST 429-7 8.3.1.1: the first and the last frame of the composition, of its title, of an intermission, of the ratings band, of the end credits, of those
/// that move.
pub const MARKERS: [&str; 12] = ["FFOC", "LFOC", "FFTC", "LFTC", "FFOI", "LFOI", "FFOB", "LFOB", "FFEC", "LFEC", "FFMC", "LFMC"];
#[derive(Clone, Debug)]
pub struct Settings {
    pub standard: Standard,
    /// ContentTitleText, and the name of what is in it.
    pub title: String,
    /// ContentKind (ST 429-7 Table 2): feature, trailer, short, teaser, test, advertisement …
    pub kind: String,
    /// A whole number of frames a second: 24, 25, 30, 48, 50, 60 (ST 429-2 8.2).
    pub rate: u32,
    /// The container (ST 429-2 Table 1): 2048 × 858, 1998 × 1080, 2048 × 1080, 4096 × 1716, 3996 × 2160, 4096 × 2160.
    pub size: (u32, u32),
    /// Channels of sound: 0 none (a supplemental package refers to the sound of its base), 6 (5.1) or 12 (7.1: `SEVEN_ONE_CINEMA`).
    pub channels: u32,
    /// 48000 or 96000.
    pub sample_rate: u32,
    /// Of the sound and the subtitles (RFC 5646).
    pub language: String,
    /// Frames of every reel; their sum is the composition.
    pub reels: Vec<i64>,
    /// Subtitles, in frames from the beginning of the composition, and the font they are drawn with (a file of OpenType or TrueType).
    pub subtitles: Vec<Cue>,
    pub font: Option<Vec<u8>>,
    /// Markers of the composition by their labels (`MARKERS`), in frames from its beginning.
    pub markers: Vec<(String, i64)>,
    /// A supplemental package: the folder of the package whose pictures this one refers to (and whose reels it keeps).
    pub base: Option<PathBuf>,
    pub seed: [u8; 16],
    pub issued: (u16, u8, u8, u8, u8, u8),
}
impl Settings {
    pub fn four_k(&self) -> bool {
        self.size.0 > 2048
    }
    /// What a package of these settings cannot be, in words; None when it can.
    pub fn problem(&self) -> Option<String> {
        let sizes = [(2048, 858), (1998, 1080), (2048, 1080), (4096, 1716), (3996, 2160), (4096, 2160)];
        match () {
            _ if !sizes.contains(&self.size) => Some(format!(
                "a DCP picture is 2048 × 858, 1998 × 1080, 2048 × 1080 (2K) or 4096 × 1716, 3996 × 2160, 4096 × 2160 (4K), not {} × {}",
                self.size.0, self.size.1
            )),
            _ if ![24, 25, 30, 48, 50, 60].contains(&self.rate) => {
                Some(format!("a DCP plays 24, 25, 30, 48, 50 or 60 frames a second, not {}", self.rate))
            }
            _ if self.four_k() && self.rate > 30 => Some("4K plays 24, 25 or 30 frames a second; choose 2K for a higher rate".into()),
            _ if self.standard == Standard::Interop && ![24, 25, 30, 48].contains(&self.rate) => {
                Some("Interop plays 24, 25, 30 or 48 frames a second".into())
            }
            _ if self.channels != 0 && track::Field::of_cinema(self.channels).is_none() => {
                Some(format!("sound of a DCP is 5.1 or 7.1 (6 or 12 channels in its file), not {}", self.channels))
            }
            _ if self.channels == 0 && self.base.is_none() => Some("a DCP has sound in every reel (ST 429-2 9.1)".into()),
            _ if ![48000, 96000].contains(&self.sample_rate) => {
                Some(format!("sound of a DCP is of 48 or 96 kHz, not {}", self.sample_rate))
            }
            _ if self.reels.is_empty() || self.reels.iter().any(|r| *r < 1) => Some("every reel has at least one frame".into()),
            _ if !self.subtitles.is_empty() && self.font.is_none() => {
                Some("subtitles of a DCP carry their font: choose a font file (OpenType or TrueType)".into())
            }
            _ if self.title.trim().is_empty() => Some("a DCP has a title (ContentTitleText)".into()),
            _ => None,
        }
    }
    /// What keeps a package of these settings from playing the pictures of its base, in words: they are of its standard, as fast and as large as they are. (How
    /// long they are is asked of `read`.)
    pub fn of_base(&self) -> io::Result<Option<String>> {
        let Some(dir) = &self.base else { return Ok(None) };
        let (standard, rate, size, ratio) = made_as(dir)?;
        let name = |s: Standard| if s == Standard::Smpte { "SMPTE" } else { "Interop" };
        let mine = self.size.0 as f64 / self.size.1.max(1) as f64;
        Ok(Some(match () {
            _ if rate.0 as u64 != self.rate as u64 * rate.1 as u64 => format!(
                "the base (the package to supplement) plays {} frames a second, this one {}: a supplemental package plays the pictures of its base; choose its frame rate",
                rate.0 as f64 / rate.1 as f64,
                self.rate
            ),
            _ if standard != self.standard => {
                format!("the base (the package to supplement) is of {}, this one of {}: choose the standard of the base", name(standard), name(self.standard))
            }
            _ if size.map_or(ratio.is_some_and(|r| (r - mine).abs() > 0.02), |s| s != self.size) => {
                let is = size.map_or_else(|| format!("{:.2} to 1", ratio.unwrap_or_default()), |s| format!("{} × {}", s.0, s.1));
                format!("the base (the package to supplement) has pictures of {is}, this one of {} × {}: choose the container of the base", self.size.0, self.size.1)
            }
            _ => return Ok(None),
        }))
    }
    /// What the package will not keep to, in words: reels without subtitles where others have them (RDD 52, Bv2.1).
    pub fn notes(&self) -> Vec<String> {
        let mut v = vec![];
        let gone: Vec<&str> = ["FFEC", "FFMC"].into_iter().filter(|m| !self.markers.iter().any(|x| x.0 == *m)).collect();
        if self.kind == "feature" && self.standard == Standard::Smpte && !gone.is_empty() {
            v.push(format!(
                "a feature says where its end credits begin, and where they begin to move (RDD 52, Bv2.1): markers of the timeline named {} do",
                gone.join(" and ")
            ));
        }
        if let Some(n) = self.reels.iter().find(|n| **n < self.rate as i64).filter(|_| self.base.is_none()) {
            v.push(format!("a reel of {n} frames lasts less than a second, which ST 429-7 (9.2) asks for at least: a player may refuse it"));
        }
        if self.font.is_none() || subtitle::shown(&self.subtitles).is_empty() {
            return v;
        }
        let mut at = 0;
        for (k, d) in self.reels.iter().enumerate() {
            let cues: Vec<Cue> = self.subtitles.iter().filter(|c| c.to > at && c.from < at + d).cloned().collect();
            if subtitle::shown(&cues).is_empty() {
                v.push(format!(
                    "reel {} has no subtitles: the package keeps to ST 429-2; RDD 52 (Bv2.1) asks for subtitles in every reel once one has them",
                    k + 1
                ));
            }
            at += d;
        }
        v
    }
    fn mxf_type(&self, k: Kind) -> &'static str {
        match (self.standard, k) {
            (Standard::Smpte, _) => "application/mxf",
            (Standard::Interop, Kind::Picture) => "application/x-smpte-mxf;asdcpKind=Picture",
            (Standard::Interop, _) => "application/x-smpte-mxf;asdcpKind=Sound",
        }
    }
}
/// What a reel holds when it is done.
#[derive(Clone, Debug, Default)]
struct Reel {
    id: Id,
    picture: Option<Asset>,
    sound: Option<Asset>,
    subtitle: Option<Asset>,
    /// Interop: the font beside the subtitle.
    font: Option<Asset>,
    duration: i64,
    /// Of a supplemental package: the assets of the base, by reference (id, intrinsic duration, entry point, hash).
    base_picture: Option<(Id, i64, i64, String)>,
    base_sound: Option<(Id, i64, i64, String)>,
}
/// What a package is when it is written.
#[derive(Clone, Debug)]
pub struct Written {
    pub files: Vec<Asset>,
    pub notes: Vec<String>,
    /// Of an encrypted package: the id of its playlist, and its keys (of a supplement also those of the pictures and sound of its base that it plays).
    pub keys: Option<(Id, Vec<ContentKey>)>,
}
/// A package being written: pictures and sound come in order; reels close as they are full.
pub struct Package {
    dir: PathBuf,
    s: Settings,
    ids: Ids,
    reels: Vec<Reel>,
    /// The pictures of the reel that is being written, and frames written of the composition.
    pictures: Option<track::Pictures>,
    frames: i64,
    /// Sound: the file of the reel that it is in, the frames of sound written, what waits for a whole frame.
    sounds: Option<(usize, track::Sounds)>,
    sound_frames: i64,
    pcm: Vec<u8>,
    /// Pictures, sound and subtitles open with keys alone, and the playlist and the packing list are signed by this one.
    signer: Option<crate::sign::Signer>,
    /// By the id of their track file.
    keys: Vec<(Id, ContentKey)>,
    /// Of a supplement: track files of its base that open with keys alone (their ids, the ids of their keys), and the playlist of the base.
    locked: Vec<(Id, Id)>,
    base_cpl: Option<Id>,
    /// The keys of the base that were given (`open_base`).
    base_keys: Vec<ContentKey>,
    /// What the package does not keep to, in words (RDD 52 beside the standards).
    notes: Vec<String>,
    /// Files that this package has made, and folders, by their names in its own: what `abandon` takes away, and nothing else.
    made: Vec<String>,
    folders: Vec<String>,
    /// The folder of the package was not there before.
    own_folder: bool,
}
fn reel_of(reels: &[i64], frame: i64) -> Option<(usize, i64)> {
    let mut at = 0;
    for (k, r) in reels.iter().enumerate() {
        if frame < at + r {
            return Some((k, frame - at));
        }
        at += r;
    }
    None
}
impl Package {
    /// A package in `dir` (made where it is not there; nothing of another package may be in it).
    pub fn create(dir: &Path, mut s: Settings) -> io::Result<Package> {
        let (mut reels, mut locked, mut base_cpl) = (vec![], vec![], None);
        if let Some(b) = &s.base {
            if let Some(p) = s.of_base()? {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, p));
            }
            let base = read(b)?;
            s.reels = base.iter().map(|r| r.duration).collect();
            for r in base {
                locked.extend([r.picture_key.map(|k| (r.picture.0, k)), r.sound.as_ref().zip(r.sound_key).map(|(a, k)| (a.0, k))].into_iter().flatten());
                reels.push(Reel { base_picture: Some(r.picture), base_sound: r.sound, duration: r.duration, ..Default::default() });
            }
            base_cpl = Some(Id::parse(&playlist(b)?.text_of("Id")).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "the playlist of the base has no id"))?);
        }
        if let Some(p) = s.problem() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, p));
        }
        let own_folder = crate::place::begin(dir)?;
        let mut ids = Ids::new(s.seed);
        if reels.is_empty() {
            reels = s.reels.iter().map(|d| Reel { duration: *d, ..Default::default() }).collect();
        }
        for r in reels.iter_mut() {
            r.id = ids.fresh();
        }
        Ok(Package {
            dir: dir.to_path_buf(),
            s,
            ids,
            reels,
            pictures: None,
            frames: 0,
            sounds: None,
            sound_frames: 0,
            pcm: vec![],
            signer: None,
            keys: vec![],
            locked,
            base_cpl,
            base_keys: vec![],
            notes: vec![],
            made: vec![],
            folders: vec![],
            own_folder,
        })
    }
    /// The essence opens with keys alone (ST 429-6), which `finish` gives; said before the first frame comes.
    pub fn encrypt(&mut self, by: crate::sign::Signer) {
        self.signer = Some(by)
    }
    pub fn settings(&self) -> &Settings {
        &self.s
    }
    /// Of a supplement whose base has pictures or sound that open with keys alone: the playlist of the base, whose keys `open_base` is given.
    pub fn base_locked(&self) -> Option<Id> {
        self.base_cpl.filter(|_| !self.locked.is_empty())
    }
    /// The keys of the base (those of its message, or of the keychain of the Mac that made it): its playlist names them for the pictures and sound of
    /// the base that it plays, and its keys are theirs too (ST 429-7: an encrypted track file has its KeyId in every playlist that plays it).
    pub fn open_base(&mut self, keys: &[ContentKey]) -> io::Result<()> {
        if let Some((_, id)) = self.locked.iter().find(|(_, id)| !keys.iter().any(|k| k.id == *id)) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("the key {} of the package to supplement is not among its keys", id.urn())));
        }
        self.base_keys = keys.to_vec();
        Ok(())
    }
    /// The keys of what it plays of its base, beside its own; why it cannot play the base otherwise, in words: what it plays of the base opens with keys
    /// alone, and their keys were not given.
    fn keys_of_base(&mut self) -> io::Result<()> {
        let plays: Vec<Id> = self.reels.iter().flat_map(|r| [r.base_picture.as_ref().filter(|_| r.picture.is_none()), r.base_sound.as_ref().filter(|_| r.sound.is_none())]).flatten().map(|a| a.0).collect();
        let base = || self.s.base.as_ref().map_or(String::new(), |b| b.display().to_string());
        for (file, id) in self.locked.iter().filter(|(f, _)| plays.contains(f)) {
            let why = if self.signer.is_none() {
                format!("the package to supplement {} is encrypted: so is its supplement, whose playlist names the keys of what it plays of it and is signed; switch Encrypt on", base())
            } else {
                format!("the package to supplement {} is encrypted and its keys were not given: a supplement of it is made on the Mac whose keychain has them", base())
            };
            let k = self.base_keys.iter().find(|k| k.id == *id).filter(|_| self.signer.is_some()).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, why))?;
            if !self.keys.iter().any(|x| x.0 == *file) {
                self.keys.push((*file, k.clone()))
            }
        }
        Ok(())
    }
    /// Frames of the composition.
    pub fn total(&self) -> i64 {
        self.s.reels.iter().sum()
    }
    /// Pictures are made (else they are those of the base).
    pub fn wants_pictures(&self) -> bool {
        self.s.base.is_none()
    }
    /// A key of its own for a track file, where the package has some (ST 429-2 10.2: one for each).
    fn sealer(&mut self, kind: &'static str, file: Id) -> Option<Sealer> {
        self.signer.as_ref()?;
        let k = ContentKey::fresh(kind);
        self.keys.push((file, k.clone()));
        Some(Sealer::new(k, file, self.s.standard == Standard::Interop))
    }
    fn flavour(&self) -> Flavour {
        if self.s.standard == Standard::Smpte { Flavour::Smpte } else { Flavour::Interop }
    }
    /// The codestream of the next frame (2K or 4K digital cinema, X'Y'Z' of 12 bits).
    pub fn picture(&mut self, cs: &[u8]) -> io::Result<()> {
        if !self.wants_pictures() {
            return Ok(());
        }
        let (reel, at) = reel_of(&self.s.reels, self.frames)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "more frames than the reels have"))?;
        if at == 0 {
            let id = self.ids.fresh();
            let what = pn_mxf::j2k::Pictures {
                width: self.s.size.0,
                height: self.s.size.1,
                rate: (self.s.rate, 1),
                rgb: true,
                chroma: 444,
                bits: 12,
                xyz: true,
                timecode: None,
            };
            let name = format!("j2c_{id}.mxf");
            self.made.push(name.clone());
            let mut p = track::Pictures::new(&self.dir, &name, id, self.ids.fresh().0, what, self.flavour());
            p.sealer = self.sealer("MDIK", id);
            self.pictures = Some(p);
        }
        let p = self.pictures.as_mut().ok_or_else(|| io::Error::other("no reel is open"))?;
        p.push(cs)?;
        self.frames += 1;
        if at + 1 == self.s.reels[reel] {
            let p = self.pictures.take().ok_or_else(|| io::Error::other("no reel is open"))?;
            let mime = self.s.mxf_type(Kind::Picture);
            self.reels[reel].picture = Some(p.finish(mime)?);
        }
        Ok(())
    }
    /// Sound: 24-bit samples, little-endian, interleaved, of `channels`; written a frame at a time.
    pub fn sound(&mut self, pcm: &[u8]) -> io::Result<()> {
        if self.s.channels == 0 {
            return Ok(());
        }
        self.pcm.extend_from_slice(pcm);
        self.drain(false)
    }
    fn frame_bytes(&self) -> usize {
        (self.s.sample_rate / self.s.rate) as usize * self.s.channels as usize * 3
    }
    fn drain(&mut self, end: bool) -> io::Result<()> {
        let n = self.frame_bytes();
        let total = self.total();
        while self.sound_frames < total && (self.pcm.len() >= n || end) {
            let mut frame: Vec<u8> = self.pcm.drain(..n.min(self.pcm.len())).collect();
            frame.resize(n, 0);
            let (reel, at) = reel_of(&self.s.reels, self.sound_frames).ok_or_else(|| io::Error::other("sound beyond the reels"))?;
            if at == 0 {
                let id = self.ids.fresh();
                let sound = pn_mxf::Sound { channels: self.s.channels, bits: 24, rate: self.s.sample_rate };
                let name = format!("pcm_{id}.mxf");
                self.made.push(name.clone());
                let sealer = self.sealer("MDAK", id);
                let w = track::Sounds::new(
                    &self.dir,
                    &name,
                    id,
                    self.ids.fresh().0,
                    (self.s.rate, 1),
                    sound,
                    self.flavour(),
                    &self.s.language,
                    sealer,
                )?;
                self.sounds = Some((reel, w));
            }
            let (_, w) = self.sounds.as_mut().ok_or_else(|| io::Error::other("no reel of sound is open"))?;
            w.push(&frame)?;
            self.sound_frames += 1;
            if at + 1 == self.s.reels[reel] {
                let (k, w) = self.sounds.take().ok_or_else(|| io::Error::other("no reel of sound is open"))?;
                let mut a = w.finish()?;
                a.mime = self.s.mxf_type(Kind::Sound).into();
                self.reels[k].sound = Some(a);
            }
        }
        Ok(())
    }
    /// The reels are closed (sound that is missing is silence), subtitles written, then the playlist, packing list, asset map and volume
    /// index. Returns every file of the package, and what it does not keep to. Where it fails, `abandon` takes away what was made.
    pub fn finish(&mut self) -> io::Result<Written> {
        if self.wants_pictures() && self.frames != self.total() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{} frames of {} came", self.frames, self.total())));
        }
        self.drain(true)?;
        self.keys_of_base()?;
        self.notes = self.s.notes();
        self.subtitles()?;
        let cpl = self.cpl()?;
        let mut assets: Vec<Asset> = vec![cpl];
        for r in &self.reels {
            assets.extend([&r.picture, &r.sound, &r.subtitle, &r.font].into_iter().flatten().cloned());
        }
        let keys = self.signer.is_some().then(|| (assets[0].id, std::mem::take(&mut self.keys).into_iter().map(|k| k.1).collect()));
        let pkl = self.pkl(&assets)?;
        self.asset_map(&pkl, &assets)?;
        crate::place::end(&self.dir);
        let mut all = vec![pkl];
        all.extend(assets);
        Ok(Written { files: all, notes: std::mem::take(&mut self.notes), keys })
    }
    /// Takes away what this package has written, file by file by the names it gave them, then its folders where nothing else is in them. What
    /// somebody else put there stays.
    pub fn abandon(mut self) {
        // (the files are closed first)
        self.pictures.take();
        self.sounds.take();
        for f in &self.made {
            let _ = std::fs::remove_file(self.dir.join(f));
        }
        for f in &self.folders {
            let _ = std::fs::remove_dir(self.dir.join(f));
        }
        crate::place::end(&self.dir);
        if self.own_folder {
            let _ = std::fs::remove_dir(&self.dir);
        }
    }
    /// The subtitles of every reel, where any reel has some (ST 429-2 9.8: a track once it is there).
    fn subtitles(&mut self) -> io::Result<()> {
        let Some(font) = self.s.font.clone() else { return Ok(()) };
        if self.s.subtitles.is_empty() {
            return Ok(());
        }
        let issued = date(self.s.issued);
        let mut at = 0i64;
        for k in 0..self.reels.len() {
            let d = self.reels[k].duration;
            let cues: Vec<Cue> = self
                .s
                .subtitles
                .iter()
                .filter(|c| c.to > at && c.from < at + d)
                .map(|c| c.within(at, d))
                .collect();
            // (ST 429-2 9.8: a reel without subtitles has no asset of them, the track goes on; RDD 52 asks for one in every reel)
            if subtitle::shown(&cues).is_empty() {
                at += d;
                continue;
            }
            let doc = self.ids.fresh();
            let r = subtitle::Reel {
                id: doc,
                title: &self.s.title,
                number: k as u32 + 1,
                language: &self.s.language,
                rate: (self.s.rate, 1),
                issued: &issued,
                cues: &cues,
                duration: d,
            };
            match self.s.standard {
                Standard::Smpte => {
                    let font_id = self.ids.fresh();
                    let xml = subtitle::smpte(&r, font_id);
                    let id = self.ids.fresh();
                    let seed = self.ids.fresh().0;
                    let name = format!("sub_{id}.mxf");
                    self.made.push(name.clone());
                    let sealer = self.sealer("MDSK", id);
                    let a = track::timed_text(&self.dir, &name, id, seed, (self.s.rate, 1), d, &xml, font_id, &font, &self.s.language, sealer)?;
                    self.reels[k].subtitle = Some(a);
                }
                Standard::Interop => {
                    // (in a folder named by the subtitle's id, its font beside it: as Interop packages have them)
                    let font_id = self.ids.fresh();
                    let font_file = format!("font_{font_id}.ttf");
                    self.folders.push(doc.to_string());
                    std::fs::create_dir_all(self.dir.join(doc.to_string()))?;
                    let font_name = format!("{doc}/{font_file}");
                    let name = format!("{doc}/sub_{doc}.xml");
                    self.made.extend([font_name.clone(), name.clone()]);
                    std::fs::write(self.dir.join(&font_name), &font)?;
                    let xml = subtitle::interop(&r, &font_file);
                    std::fs::write(self.dir.join(&name), xml)?;
                    self.reels[k].subtitle = Some(Asset::of(&self.dir, &name, doc, Kind::Subtitle, d, "text/xml;asdcpKind=Subtitle")?);
                    self.reels[k].font = Some(Asset::of(&self.dir, &font_name, font_id, Kind::Other, 0, "application/ttf")?);
                }
            }
            at += d;
        }
        Ok(())
    }
    /// A document of an encrypted package says who signs it, and is signed (ST 429-7 6.12 and 6.13; ST 429-8 5.9 and 5.10).
    fn signed(&self, mut w: Writer) -> io::Result<String> {
        let Some(by) = &self.signer else { return Ok(w.finish()) };
        let who = crate::sign::issuer_serial(&by.chain[0], "dsig:", "");
        w.line("Signer", &[("xmlns:dsig", crate::sign::DSIG)], &format!("<dsig:X509Data><dsig:X509IssuerSerial>{who}</dsig:X509IssuerSerial></dsig:X509Data>"));
        crate::sign::sign(&w.finish(), by, &[crate::sign::Part { uri: "", is: &|_| true, sha256: false, enveloped: true }], false)
    }
    fn cpl(&mut self) -> io::Result<Asset> {
        let s = &self.s;
        let smpte = s.standard == Standard::Smpte;
        let id = self.ids.fresh();
        let version = self.ids.fresh();
        let meta_id = self.ids.fresh();
        let ns = if smpte { "http://www.smpte-ra.org/schemas/429-7/2006/CPL" } else { "http://www.digicine.com/PROTO-ASDCP-CPL-20040511#" };
        let rate = format!("{} 1", s.rate);
        let aspect = if smpte { format!("{} {}", s.size.0, s.size.1) } else { format!("{:.2}", s.size.0 as f64 / s.size.1 as f64) };
        let mut w = Writer::default();
        w.open("CompositionPlaylist", &[("xmlns", ns)]);
        w.leaf("Id", &id.urn());
        w.leaf("AnnotationText", &s.title);
        w.leaf("IssueDate", &date(s.issued));
        w.leaf("Issuer", "Pounce");
        w.leaf("Creator", &format!("Pounce {}", env!("CARGO_PKG_VERSION")));
        w.leaf("ContentTitleText", &s.title);
        w.leaf("ContentKind", &s.kind);
        w.open("ContentVersion", &[]);
        w.leaf("Id", &version.urn());
        w.leaf("LabelText", &format!("{}_{}", s.title, date(s.issued)));
        w.close();
        w.leaf("RatingList", "");
        w.open("ReelList", &[]);
        let total: i64 = self.reels.iter().map(|r| r.duration).sum();
        let marker_ids: Vec<Id> = self.reels.iter().map(|_| self.ids.fresh()).collect();
        let mut begins = 0i64;
        for (k, r) in self.reels.iter().enumerate() {
            w.open("Reel", &[]);
            w.leaf("Id", &r.id.urn());
            w.open("AssetList", &[]);
            let asset =
                |w: &mut Writer, tag: &str, id: Id, intrinsic: i64, entry: i64, duration: i64, hash: &str, extra: &[(&str, String)]| {
                    w.open(tag, &[]);
                    w.leaf("Id", &id.urn());
                    w.leaf("EditRate", &rate);
                    w.leaf("IntrinsicDuration", &intrinsic.to_string());
                    w.leaf("EntryPoint", &entry.to_string());
                    w.leaf("Duration", &duration.to_string());
                    if let Some(k) = self.keys.iter().find(|k| k.0 == id) {
                        w.leaf("KeyId", &k.1.id.urn());
                    }
                    if !hash.is_empty() {
                        w.leaf("Hash", hash);
                    }
                    for (k, v) in extra {
                        w.leaf(k, v);
                    }
                    w.close();
                };
            // the first and last frame of the content (FFOC, LFOC) are always said, where nobody says others; each marker in its reel
            let last = k + 1 == self.reels.len();
            let own = |m: &str| s.markers.iter().any(|x| x.0 == m);
            let mut marks: Vec<(&str, i64)> =
                s.markers.iter().map(|m| (m.0.as_str(), m.1 - begins)).filter(|m| (0..r.duration).contains(&m.1) && MARKERS.contains(&m.0)).collect();
            marks.extend((k == 0 && !own("FFOC")).then_some(("FFOC", 1)));
            marks.extend((last && !own("LFOC")).then_some(("LFOC", r.duration - 1)));
            marks.sort_by_key(|m| m.1);
            begins += r.duration;
            if smpte && !marks.is_empty() {
                w.open("MainMarkers", &[]);
                w.leaf("Id", &marker_ids[k].urn());
                w.leaf("EditRate", &rate);
                w.leaf("IntrinsicDuration", &r.duration.to_string());
                w.open("MarkerList", &[]);
                for (label, offset) in marks {
                    w.open("Marker", &[]);
                    w.leaf("Label", label);
                    w.leaf("Offset", &offset.to_string());
                    w.close();
                }
                w.close();
                w.close();
            }
            let picture_extra = [("FrameRate", rate.clone()), ("ScreenAspectRatio", aspect.clone())];
            match (&r.picture, &r.base_picture) {
                (Some(a), _) => asset(&mut w, "MainPicture", a.id, a.duration, 0, r.duration, &base64(&a.hash), &picture_extra),
                (None, Some((id, intrinsic, entry, hash))) => {
                    asset(&mut w, "MainPicture", *id, *intrinsic, *entry, r.duration, hash, &picture_extra)
                }
                _ => return Err(io::Error::other(format!("reel {} has no pictures", k + 1))),
            }
            let language = [("Language", s.language.clone())];
            match (&r.sound, &r.base_sound) {
                (Some(a), _) => {
                    asset(&mut w, "MainSound", a.id, a.duration, 0, r.duration, &base64(&a.hash), if smpte { &language } else { &[] })
                }
                (None, Some((id, intrinsic, entry, hash))) => asset(&mut w, "MainSound", *id, *intrinsic, *entry, r.duration, hash, &[]),
                _ => {}
            }
            if let Some(a) = &r.subtitle {
                asset(&mut w, "MainSubtitle", a.id, a.duration, 0, r.duration, &base64(&a.hash), &language);
            }
            if smpte && k == 0 {
                self.metadata(&mut w, meta_id, total);
            }
            w.close();
            w.close();
        }
        w.close();
        let doc = self.signed(w)?;
        let name = format!("cpl_{id}.xml");
        self.made.push(name.clone());
        std::fs::write(self.dir.join(&name), doc)?;
        Asset::of(&self.dir, &name, id, Kind::Other, 0, if smpte { "text/xml" } else { "text/xml;asdcpKind=CPL" })
    }
    /// ST 429-16 (its schema SMPTE-429-16-2014-CPL-Metadata): what the composition is, in the first reel.
    fn metadata(&self, w: &mut Writer, id: Id, total: i64) {
        let s = &self.s;
        let m = "http://www.smpte-ra.org/schemas/429-16/2014/CPL-Metadata";
        w.open("meta:CompositionMetadataAsset", &[("xmlns:meta", m)]);
        w.leaf("Id", &id.urn());
        w.leaf("EditRate", &format!("{} 1", s.rate));
        w.leaf("IntrinsicDuration", &total.to_string());
        w.leaf_with("meta:FullContentTitleText", &[("language", &s.language)], &s.title);
        w.leaf_with("meta:VersionNumber", &[("status", "final")], "1");
        let field = track::Field::of_cinema(s.channels).unwrap_or(&track::FIVE_ONE);
        w.leaf("meta:MainSoundConfiguration", &field.configuration());
        w.leaf("meta:MainSoundSampleRate", &format!("{} 1", s.sample_rate));
        w.open("meta:MainPictureStoredArea", &[]);
        w.leaf("meta:Width", &s.size.0.to_string());
        w.leaf("meta:Height", &s.size.1.to_string());
        w.close();
        w.open("meta:MainPictureActiveArea", &[]);
        w.leaf("meta:Width", &s.size.0.to_string());
        w.leaf("meta:Height", &s.size.1.to_string());
        w.close();
        if !s.subtitles.is_empty() && s.font.is_some() {
            w.leaf("meta:MainSubtitleLanguageList", &s.language);
        }
        w.open("meta:ExtensionMetadataList", &[]);
        w.open("meta:ExtensionMetadata", &[("scope", "http://isdcf.com/ns/cplmd/app")]);
        w.leaf("meta:Name", "Application");
        w.open("meta:PropertyList", &[]);
        w.open("meta:Property", &[]);
        w.leaf("meta:Name", "DCP Constraints Profile");
        w.leaf("meta:Value", PROFILE);
        w.close();
        w.close();
        w.close();
        w.close();
        w.close();
    }
    fn pkl(&mut self, assets: &[Asset]) -> io::Result<Asset> {
        let s = &self.s;
        let smpte = s.standard == Standard::Smpte;
        let id = self.ids.fresh();
        let ns = if smpte { "http://www.smpte-ra.org/schemas/429-8/2007/PKL" } else { "http://www.digicine.com/PROTO-ASDCP-PKL-20040311#" };
        let mut w = Writer::default();
        w.open("PackingList", &[("xmlns", ns)]);
        w.leaf("Id", &id.urn());
        w.leaf("AnnotationText", &s.title);
        w.leaf("IssueDate", &date(s.issued));
        w.leaf("Issuer", "Pounce");
        w.leaf("Creator", &format!("Pounce {}", env!("CARGO_PKG_VERSION")));
        if smpte && s.base.is_some() {
            // ST 429-2 7.5.2: a package of an incomplete composition
            w.leaf("GroupId", &self.ids.fresh().urn());
        }
        w.open("AssetList", &[]);
        for a in assets {
            w.open("Asset", &[]);
            w.leaf("Id", &a.id.urn());
            w.leaf("AnnotationText", &a.name);
            w.leaf("Hash", &base64(&a.hash));
            w.leaf("Size", &a.size.to_string());
            w.leaf("Type", &a.mime);
            w.leaf("OriginalFileName", &a.name);
            w.close();
        }
        w.close();
        let doc = self.signed(w)?;
        let name = format!("pkl_{id}.xml");
        self.made.push(name.clone());
        std::fs::write(self.dir.join(&name), doc)?;
        Asset::of(&self.dir, &name, id, Kind::Other, 0, if smpte { "text/xml" } else { "text/xml;asdcpKind=PKL" })
    }
    fn asset_map(&mut self, pkl: &Asset, assets: &[Asset]) -> io::Result<()> {
        let smpte = self.s.standard == Standard::Smpte;
        self.made.extend(map_names(smpte).map(str::to_string));
        asset_map(&self.dir, smpte, self.ids.fresh(), &self.s.title, self.s.issued, std::iter::once(pkl).chain(assets))
    }
}
/// Names of the asset map and the volume index.
pub(crate) fn map_names(smpte: bool) -> [&'static str; 2] {
    if smpte { ["ASSETMAP.xml", "VOLINDEX.xml"] } else { ["ASSETMAP", "VOLINDEX"] }
}
/// The asset map of a package and its volume index (ST 429-9; the packing list is the first of the files).
pub(crate) fn asset_map<'a>(
    dir: &Path,
    smpte: bool,
    id: Id,
    title: &str,
    issued: (u16, u8, u8, u8, u8, u8),
    files: impl Iterator<Item = &'a Asset>,
) -> io::Result<()> {
    let ns = if smpte { "http://www.smpte-ra.org/schemas/429-9/2007/AM" } else { "http://www.digicine.com/PROTO-ASDCP-AM-20040311#" };
    let mut w = Writer::default();
    w.open("AssetMap", &[("xmlns", ns)]);
    w.leaf("Id", &id.urn());
    w.leaf("AnnotationText", title);
    let creator = format!("Pounce {}", env!("CARGO_PKG_VERSION"));
    if smpte {
        w.leaf("Creator", &creator);
    }
    w.leaf("VolumeCount", "1");
    w.leaf("IssueDate", &date(issued));
    w.leaf("Issuer", "Pounce");
    if !smpte {
        w.leaf("Creator", &creator);
    }
    w.open("AssetList", &[]);
    for (k, a) in files.enumerate() {
        w.open("Asset", &[]);
        w.leaf("Id", &a.id.urn());
        if k == 0 {
            w.leaf("PackingList", "true");
        }
        w.open("ChunkList", &[]);
        w.open("Chunk", &[]);
        w.leaf("Path", &a.name);
        w.leaf("VolumeIndex", "1");
        w.leaf("Offset", "0");
        w.leaf("Length", &a.size.to_string());
        w.close();
        w.close();
        w.close();
    }
    w.close();
    let [map, index] = map_names(smpte);
    std::fs::write(dir.join(map), w.finish())?;
    let mut v = Writer::default();
    v.open("VolumeIndex", &[("xmlns", ns)]);
    v.leaf("Index", "1");
    std::fs::write(dir.join(index), v.finish())
}

/// A reel of a package that is there, as its playlist says.
#[derive(Clone, Debug)]
pub struct ReadReel {
    pub duration: i64,
    /// (id, intrinsic duration, entry point, hash) of its pictures and sound.
    pub picture: (Id, i64, i64, String),
    pub sound: Option<(Id, i64, i64, String)>,
    /// Of pictures and sound that open with keys alone: the ids of their keys.
    pub picture_key: Option<Id>,
    pub sound_key: Option<Id>,
}
/// The (first) composition playlist of the package in `dir`, as its asset map has them.
fn playlist(dir: &Path) -> io::Result<xml::Element> {
    let bad = |m: String| io::Error::new(io::ErrorKind::InvalidData, m);
    let name = ["ASSETMAP.xml", "ASSETMAP"]
        .into_iter()
        .find(|n| dir.join(n).is_file())
        .ok_or_else(|| bad(format!("{} has no asset map: it is not a DCP", dir.display())))?;
    let am = check::document(dir, name).and_then(|t| xml::parse(&t)).map_err(bad)?;
    am.child("AssetList")
        .map(|l| l.all("Asset").collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .map(|a| a.child("ChunkList").and_then(|c| c.child("Chunk")).map(|c| c.text_of("Path")).unwrap_or_default())
        .filter(|p| p.ends_with(".xml"))
        .filter_map(|p| check::document(dir, &p).and_then(|t| xml::parse(&t)).ok())
        .find(|e| e.name == "CompositionPlaylist")
        .ok_or_else(|| bad(format!("{} has no composition playlist", dir.display())))
}
/// The standard, the frames a second and the size of the pictures of the package in `dir`: of their file, or where that is elsewhere as the playlist has it, which
/// in Interop is their shape alone.
type MadeAs = (Standard, (u32, u32), Option<(u32, u32)>, Option<f64>);
fn made_as(dir: &Path) -> io::Result<MadeAs> {
    let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_string());
    let cpl = playlist(dir)?;
    let mut all = vec![];
    cpl.walk(&mut all);
    let p = all.iter().find(|e| e.name == "MainPicture").ok_or_else(|| bad("a composition without pictures"))?;
    // (PROTO-ASDCP-CPL-20040511 is Interop's)
    let standard = if cpl.attrs.iter().any(|a| a.1.contains("PROTO-ASDCP-CPL")) { Standard::Interop } else { Standard::Smpte };
    let two = |t: &str| t.trim().split_once(' ').and_then(|(a, b)| Some((a.parse::<u32>().ok()?, b.trim().parse::<u32>().ok()?))).filter(|r| r.0 > 0 && r.1 > 0);
    let rate = two(&p.text_of("EditRate")).ok_or_else(|| bad("pictures without an edit rate"))?;
    let said = p.text_of("ScreenAspectRatio");
    let file = Id::parse(&p.text_of("Id")).zip(check::asset_map(dir).ok()).and_then(|(id, (_, paths))| check::inside(dir, paths.get(&id)?).ok());
    let d = file.and_then(|f| crate::regxml::Descriptor::of(&f).ok());
    let size = d.and_then(|d| d.number("StoredWidth").zip(d.number("StoredHeight"))).map(|(w, h)| (w as u32, h as u32));
    // (a ratio: "1998 1080", "185 100" or "1.85")
    let ratio = two(&said).map(|s| s.0 as f64 / s.1 as f64).or_else(|| said.trim().parse().ok());
    Ok((standard, rate, size.or_else(|| two(&said).filter(|s| s.0 >= 1998)), ratio))
}
/// The reels of the (first) composition of the package in `dir`.
pub fn read(dir: &Path) -> io::Result<Vec<ReadReel>> {
    let bad = |m: String| io::Error::new(io::ErrorKind::InvalidData, m);
    let cpl = playlist(dir)?;
    let of = |e: &xml::Element| -> Option<(Id, i64, i64, String)> {
        Some((
            Id::parse(&e.text_of("Id"))?,
            e.text_of("IntrinsicDuration").parse().ok()?,
            e.text_of("EntryPoint").parse().unwrap_or(0),
            e.text_of("Hash"),
        ))
    };
    let mut v = vec![];
    for r in cpl.child("ReelList").map(|l| l.all("Reel").collect::<Vec<_>>()).unwrap_or_default() {
        let list = r.child("AssetList").ok_or_else(|| bad("a reel without assets".into()))?;
        let p = list.child("MainPicture").ok_or_else(|| bad("a reel without pictures".into()))?;
        let picture = of(p).ok_or_else(|| bad("pictures without an id or a duration".into()))?;
        let duration: i64 = p.text_of("Duration").parse().unwrap_or(picture.1.saturating_sub(picture.2));
        // (ten days; a package that says what cannot be has nothing to play)
        if !(1..=120 * 86_400 * 10).contains(&duration) {
            return Err(bad(format!("a reel of {duration} frames")));
        }
        let key = |e: Option<&xml::Element>| e.and_then(|e| Id::parse(&e.text_of("KeyId")));
        v.push(ReadReel { duration, picture, sound: list.child("MainSound").and_then(of), picture_key: key(Some(p)), sound_key: key(list.child("MainSound")) });
    }
    if v.is_empty() {
        return Err(bad("a composition without reels".into()));
    }
    Ok(v)
}
