//! Movies in MXF (`pn_mxf`), OP1a or OP-Atom, with PCM sound: pictures of VC-3 (`pn_vc3`, SMPTE ST 2019-1, ST 2019-4) or of JPEG 2000 and
//! HTJ2K (`pn_j2k`, ST 422: Y'CbCr 4:2:2 of 8, 10, 12 or 16 bits as the renderer makes it, without loss when no bit rate is asked for, within the bytes
//! of the bit rate when one is). Nothing in them names a maker's codec: the labels are SMPTE's, the product is Pounce.
use crate::imp::j2c_enc;
use crate::*;
use pn_base::{Output, Taken};
use pn_mxf::{As11, Description, Pattern, Rate, Sound, Track, Wrapping, labels};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;

/// What MXF, VC-3 and JPEG 2000 do not take, in words.
pub fn problem(ext: &str, s: &WriterSettings) -> Option<String> {
    let mxf = ext == "mxf";
    let ours = s.codec.is_vc3() || s.codec.is_j2k();
    match () {
        _ if s.codec.is_vc3() && !mxf => Some("VC-3 is written into .mxf files".into()),
        _ if s.codec.is_j2k() && !mxf => Some("JPEG 2000 and HTJ2K are written into .mxf files".into()),
        _ if mxf && !ours => Some(
            "MXF files hold VC-3 or JPEG 2000: choose dnxhr_lb, dnxhr_sq, dnxhr_hq, dnxhr_hqx, dnxhr_444, jpeg2000 or htj2k".into(),
        ),
        _ if !mxf => None,
        _ if !matches!(s.audio, AudioCodec::None | AudioCodec::Pcm16 | AudioCodec::Pcm24) => {
            Some("MXF holds sound as PCM of 16 or 24 bits: choose pcm16, pcm24 or audio none".into())
        }
        _ if s.codec.is_j2k() && (!(2..=16384).contains(&s.width) || !(2..=16384).contains(&s.height)) => {
            Some(format!("frame size {}x{} cannot be written", s.width, s.height))
        }
        _ if s.codec.is_j2k() && (s.alpha.is_some() || !s.subtitles.is_empty()) => {
            Some("an MXF of JPEG 2000 holds pictures and sound, without alpha and subtitles".into())
        }
        _ if s.codec.is_j2k() => {
            if !matches!(s.j2k_bits, 0 | 8 | 10 | 12 | 16) {
                Some(format!("JPEG 2000 is written in 8, 10, 12 or 16 bits, not {}", s.j2k_bits))
            } else if s.drop_frame && !(s.rate.den == 1001 && s.rate.nominal() % 30 == 0) {
                Some("drop-frame timecode only exists at 29.97, 59.94 and 119.88 fps".into())
            } else {
                None
            }
        }
        _ if s.full_range => Some("VC-3 has video range; switch full range off".into()),
        _ if s.alpha.is_some() => Some("movies with an alpha channel need a .mov file".into()),
        _ if !s.subtitles.is_empty() => Some("MXF files get their subtitles beside them (sidecar)".into()),
        _ if !(1..=16384).contains(&s.width) || !(1..=16384).contains(&s.height) => {
            Some(format!("VC-3 takes 1 to 16384 samples a line and lines, not {} × {}", s.width, s.height))
        }
        // (4:4:4 is told in macroblocks of Y'CbCr, which a colour volume out of band does not allow: ST 2019-1 7.3.1.1)
        _ if s.codec == VideoCodec::Dnxhr444 && !matches!(s.matrix, 1 | 2 | 9 | 10) => {
            Some("VC-3 444 is of BT.709 or BT.2020; choose such an output".into())
        }
        _ if (s.width, s.height) == (1920, 1080) && s.codec != VideoCodec::Dnxhr444 && !matches!(s.matrix, 1 | 2) => {
            Some("VC-3 of 1920 × 1080 is BT.709; choose an output of BT.709 or another size".into())
        }
        _ if s.drop_frame && !(s.rate.den == 1001 && s.rate.nominal() % 30 == 0) => {
            Some("drop-frame timecode only exists at 29.97, 59.94 and 119.88 fps".into())
        }
        _ => None,
    }
}
fn class(c: VideoCodec) -> pn_vc3::Class {
    match c {
        VideoCodec::DnxhrLb => pn_vc3::Class::Lb,
        VideoCodec::DnxhrSq => pn_vc3::Class::Sq,
        VideoCodec::DnxhrHq => pn_vc3::Class::Hq,
        VideoCodec::Dnxhr444 => pn_vc3::Class::Ycc444,
        _ => pn_vc3::Class::Hqx,
    }
}
/// Bytes of a frame of VC-3, which all have as many. None: another codec.
pub fn frame_bytes(c: VideoCodec, w: u32, h: u32) -> Option<usize> {
    c.is_vc3().then(|| pn_vc3::frame_bytes(class(c), w, h))
}
pub fn create(path: &Path, s: &WriterSettings) -> Result<Box<dyn MovieWriter>> {
    if let Some(p) = problem("mxf", s).or_else(|| s.captions.as_ref().and_then(|_| super::closed::problem("mxf", s))) {
        bail!("{p}");
    }
    if s.codec.is_j2k() {
        return create_j2k(path, s);
    }
    let class = class(s.codec);
    // (a volume is primaries and matrix together, ST 2019-1 7.2.5: other primaries are said by the file alone, where the profile lets a frame leave that open)
    let open = s.codec != VideoCodec::Dnxhr444 && (s.width, s.height) != (1920, 1080);
    let volume = match s.matrix {
        1 | 2 if matches!(s.primaries, 1 | 2) || !open => pn_vc3::Volume::Bt709,
        9 | 10 if matches!(s.primaries, 2 | 9) || !open => pn_vc3::Volume::Bt2020,
        _ => pn_vc3::Volume::OutOfBand,
    };
    let enc = pn_vc3::Encoder::new(class, s.width, s.height, volume).map_err(|e| anyhow!("{e}"))?;
    let rate = Rate { num: s.rate.num as u32, den: s.rate.den as u32 };
    let picture = Track::Picture(picture(&enc, s));
    let sound = (s.audio != AudioCodec::None).then(|| Sound {
        channels: s.audio_channels.max(1),
        bits: if s.audio == AudioCodec::Pcm16 { 16 } else { 24 },
        rate: s.audio_rate,
    });
    let streams = if sound.is_some() { s.streams.len().max(1) } else { 0 };
    let base = description(s, path, rate);
    let files = files(path, s, base, picture, sound, streams, true)?;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let format = VideoCodec::pixel_format(s.codec);
    Ok(Box::new(Mxf { captions: s.captions.clone(), ..Mxf::new(Coder::Vc3(enc), files, rate, sound, streams, (s.width, s.height), format, threads, s.op_atom) }))
}
/// JPEG 2000 or HTJ2K of 4:2:2: the descriptor is made of the first codestream, so the file of pictures begins with it.
fn create_j2k(path: &Path, s: &WriterSettings) -> Result<Box<dyn MovieWriter>> {
    let rate = Rate { num: s.rate.num as u32, den: s.rate.den as u32 };
    let sound = (s.audio != AudioCodec::None).then(|| Sound {
        channels: s.audio_channels.max(1),
        bits: if s.audio == AudioCodec::Pcm16 { 16 } else { 24 },
        rate: s.audio_rate,
    });
    let streams = if sound.is_some() { s.streams.len().max(1) } else { 0 };
    let base = description(s, path, rate);
    let bits = if s.j2k_bits == 0 { 10 } else { s.j2k_bits };
    let pictures = pn_mxf::j2k::Pictures {
        width: s.width,
        height: s.height,
        rate: (rate.num, rate.den),
        rgb: false,
        chroma: 422,
        bits,
        xyz: false,
        timecode: None,
    };
    // (the track of pictures is described again by its first codestream; what is said here of colours, levels and shape stays)
    let mut picture = pictures.picture(&[]);
    colours(&mut picture, s);
    if s.full_range {
        picture.levels = (0, (1 << bits) - 1, (1 << bits) - 1);
    }
    let picture = Track::Picture(picture);
    let files = files(path, s, base, picture, sound, streams, false)?;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let form = j2c_enc::Form::Ycc422(bits);
    let coder = Coder::J2k(j2c_enc::Pictures::new(s.width, s.height, form, &settings(s))?, pictures);
    Ok(Box::new(Mxf { captions: s.captions.clone(), ..Mxf::new(coder, files, rate, sound, streams, (s.width, s.height), form.format(), threads, s.op_atom) }))
}
/// What every frame of JPEG 2000 is coded with.
pub fn settings(s: &WriterSettings) -> pn_j2k::Settings {
    let ht = s.codec == VideoCodec::Htj2k;
    let mut levels = 5u8;
    while levels > 1 && ((s.width / 2) >> levels < 4 || s.height >> levels < 4) {
        levels -= 1;
    }
    let fps = s.rate.fps();
    pn_j2k::Settings {
        reversible: s.bitrate == 0,
        levels,
        block: (5, 5),
        mct: false,
        ht,
        rsiz: if ht { 0x4000 } else { 0 },
        order: 4,
        tile_parts: pn_j2k::TileParts::ByComponent,
        tlm: true,
        step: 2.0,
        budget: (s.bitrate > 0).then(|| (s.bitrate as f64 / 8.0 / fps).floor() as usize),
        ..Default::default()
    }
}
/// The files of a movie: one of OP1a, or of OP-Atom the pictures and one for every stream of sound. The file of pictures is opened now when
/// its descriptor is known (`now`), else with its first picture.
fn files(
    path: &Path,
    s: &WriterSettings,
    base: Description,
    picture: Track,
    sound: Option<Sound>,
    streams: usize,
    now: bool,
) -> Result<Vec<File>> {
    let taken = super::writer::taken(s);
    // (the sound that lies beside pictures which may be replaced is theirs: it is replaced with them, as it was then)
    let beside = |p: &Path| match taken {
        Taken::Only(_) => Taken::Only(s.beside.get(p).copied()),
        t => t,
    };
    Ok(if s.op_atom {
        let mut v = vec![File::new(
            path,
            taken,
            Description { pattern: Pattern::Atom, wrapping: Wrapping::Clip, tracks: vec![picture], ..base.clone() },
            now,
        )?];
        for k in 0..streams {
            let sound_path = atom(path, k + 1);
            let seed = {
                let mut x = base.seed;
                x[15] ^= k as u8 + 1;
                x
            };
            let d = Description {
                pattern: Pattern::Atom,
                wrapping: Wrapping::Clip,
                tracks: vec![Track::Sound(sound.unwrap_or(Sound { channels: 2, bits: 24, rate: 48000 }))],
                seed,
                ..base.clone()
            };
            v.push(File::new(&sound_path, beside(&sound_path), d, true)?);
        }
        v
    } else {
        let mut tracks = vec![picture];
        tracks.extend((0..streams).filter_map(|_| sound.map(Track::Sound)));
        tracks.extend(s.captions.iter().map(|_| Track::Data(pn_mxf::ancillary())));
        vec![File::new(path, taken, Description { pattern: Pattern::Op1a, wrapping: Wrapping::Frame, tracks, ..base }, now)?]
    })
}
/// The file of stream `n` (from 1) of the sound that belongs to the pictures of OP-Atom in `path`.
pub fn atom(path: &Path, n: usize) -> PathBuf {
    path.with_file_name(format!("{}_A{n}.mxf", path.file_stem().map_or_else(String::new, |x| x.to_string_lossy().into_owned())))
}
/// Colours and the shape of pixels as labels of the register.
fn colours(p: &mut pn_mxf::Picture, s: &WriterSettings) {
    let g = gcd(s.width as u64 * s.par.0 as u64, s.height as u64 * s.par.1 as u64).max(1);
    p.aspect = ((s.width as u64 * s.par.0 as u64 / g) as u32, (s.height as u64 * s.par.1 as u64 / g) as u32);
    (p.transfer, p.primaries, p.equations) = (labels::transfer(s.transfer), labels::primaries(s.primaries), labels::equations(s.matrix));
}
/// What an MXF file does not say of the colours that it has, in words.
pub fn notes(s: &WriterSettings) -> Vec<String> {
    let of = |code: u16, l: Option<labels::Ul>, what: &str| (code != 2 && l.is_none()).then(|| what.to_string());
    let gone: Vec<String> =
        [of(s.primaries, labels::primaries(s.primaries), "primaries"), of(s.transfer, labels::transfer(s.transfer), "transfer function"), of(s.matrix, labels::equations(s.matrix), "matrix")]
            .into_iter()
            .flatten()
            .collect();
    let said = format!("the file does not say its {}: the register of MXF has no label for it, and programs that read it take it for Rec.709 unless they are told", gone.join(" and "));
    (!gone.is_empty()).then_some(said).into_iter().collect()
}
/// The descriptor of the pictures (ST 2019-4 Tables 5 and 6; the colour of H.273 codes as labels of the register).
fn picture(e: &pn_vc3::Encoder, s: &WriterSettings) -> pn_mxf::Picture {
    let (w, h) = (s.width, s.height);
    // (the raster of SMPTE ST 274; an id of the HD profile, which 4:4:4 is not at any size, stores the lines that it shows)
    let raster = (w, h) == (1920, 1080);
    let hd = raster && !e.is_444();
    let shift = e.bits() as u32 - 8;
    let mut p = pn_mxf::Picture {
        coding: labels::vc3_coding(e.cid()).unwrap_or_default(),
        container: (labels::VC3_CONTAINER_FRAME, labels::VC3_CONTAINER_CLIP),
        element: (labels::VC3_FRAME, labels::VC3_CLIP),
        width: w,
        height: h,
        stored: if hd { (w, h) } else { (w.div_ceil(16) * 16, h.div_ceil(16) * 16) },
        aspect: (w, h),
        line_map: if raster { (42, 0) } else { (0, 0) },
        depth: e.bits() as u32,
        subsampling: if e.is_444() { (1, 1) } else { (2, 1) },
        levels: (16 << shift, 235 << shift, (224 << shift) + 1),
        transfer: None,
        primaries: None,
        equations: None,
        signal_standard: if raster { 4 } else { 0 },
        constant: Some(e.frame_bytes() as u32),
        rgba: None,
    };
    colours(&mut p, s);
    p
}
fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}
fn description(s: &WriterSettings, path: &Path, rate: Rate) -> Description {
    let meta = |k: &str| s.metadata.iter().find(|m| m.0 == k).map(|m| m.1.clone());
    let title = meta("title").unwrap_or_else(|| path.file_stem().map_or_else(String::new, |x| x.to_string_lossy().into_owned()));
    // AMWA AS-11 core: written when the job names its shim (metadata "as11.shim=…")
    let as11 = meta("as11.shim").map(|shim| {
        let version = meta("as11.shim_version").unwrap_or_default();
        let mut v = version.split('.').map(|x| x.trim().parse::<u8>().unwrap_or(0));
        As11 {
            series_title: meta("as11.series").unwrap_or_default(),
            programme_title: meta("as11.programme").unwrap_or_else(|| title.clone()),
            episode_title_number: meta("as11.episode").unwrap_or_default(),
            shim_name: shim,
            shim_version: (v.next().unwrap_or(1), v.next().unwrap_or(0)),
            audio_track_layout: meta("as11.audio_layout").and_then(|x| x.parse().ok()).unwrap_or(0),
            primary_audio_language: meta("as11.language")
                .unwrap_or_else(|| s.streams.first().map(|x| x.language.clone()).unwrap_or_default()),
            closed_captions_present: s.captions.is_some() || meta("as11.captions").is_some_and(|x| matches!(x.as_str(), "1" | "true" | "yes")),
        }
    });
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let when = utc(now.as_secs() as i64);
    // the ids are of this file and this moment
    let mut seed = [0u8; 16];
    let h = {
        use std::hash::{Hash, Hasher};
        let mut x = std::collections::hash_map::DefaultHasher::new();
        (path, now.as_nanos(), std::process::id()).hash(&mut x);
        x.finish()
    };
    seed[..8].copy_from_slice(&h.to_le_bytes());
    seed[8..].copy_from_slice(&h.rotate_left(32).wrapping_mul(0x9e37_79b9_7f4a_7c15).to_le_bytes());
    Description {
        pattern: Pattern::Op1a,
        rate,
        tracks: vec![],
        timecode: s.start_timecode.map(|start| pn_mxf::Timecode {
            start,
            base: s.rate.nominal().clamp(1, u16::MAX as i64) as u16,
            drop: s.drop_frame,
        }),
        name: title,
        company: "Pounce".into(),
        product: "Pounce".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        product_uid: *b"Pounce\0MXF\0\0\0\0\0\x01",
        when,
        seed,
        as11,
        wrapping: Wrapping::Frame,
        package_id: None,
        header_only: false,
        extra: vec![],
        subs: vec![],
        interop: false,
        layout: pn_mxf::Layout::Plain,
    }
}
/// Year, month, day, hour, minute, second of seconds since 1970 (UTC).
fn utc(t: i64) -> (u16, u8, u8, u8, u8, u8) {
    let (days, secs) = (t.div_euclid(86400), t.rem_euclid(86400));
    // the civil calendar from days (H. Hinnant's algorithm, public domain)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    (y as u16, m as u8, d as u8, (secs / 3600) as u8, (secs / 60 % 60) as u8, (secs % 60) as u8)
}
/// A file that takes its name when it is complete; its writer begins with the first picture where that describes the track.
struct File {
    w: Option<pn_mxf::Writer<Output>>,
    waiting: Option<(Output, Description, PathBuf)>,
}
impl File {
    fn new(path: &Path, taken: pn_base::Taken, d: Description, now: bool) -> Result<File> {
        let out = Output::create(path, taken)?;
        if !now {
            return Ok(File { w: None, waiting: Some((out, d, path.to_path_buf())) });
        }
        Ok(File { w: Some(pn_mxf::Writer::new(out, d).with_context(|| format!("cannot write {}", path.display()))?), waiting: None })
    }
    /// The writer of a file whose descriptor waits for the first codestream of JPEG 2000.
    fn begin(&mut self, first: &[u8], p: &pn_mxf::j2k::Pictures) -> Result<()> {
        if let Some((out, mut d, path)) = self.waiting.take() {
            if let Some(Track::Picture(t)) = d.tracks.first_mut() {
                // (the codestream says how it is coded)
                *t = pn_mxf::Picture { coding: p.picture(first).coding, ..t.clone() };
            }
            if let Some(sub) = pn_mxf::j2k::sub_descriptor(first, None) {
                d.subs = vec![(0, sub)];
            }
            self.w = Some(pn_mxf::Writer::new(out, d).with_context(|| format!("cannot write {}", path.display()))?);
        }
        Ok(())
    }
    fn w(&mut self) -> Result<&mut pn_mxf::Writer<Output>> {
        self.w.as_mut().context("writer is closed")
    }
}
enum Coder {
    Vc3(pn_vc3::Encoder),
    /// With what its track says of the pictures.
    J2k(j2c_enc::Pictures, pn_mxf::j2k::Pictures),
}
struct Mxf {
    coder: Coder,
    /// Pictures that came before the one that is next.
    early: BTreeMap<i64, Vec<u8>>,
    /// OP1a: one; OP-Atom: the pictures, then one for every stream of sound.
    files: Vec<File>,
    rate: Rate,
    sound: Option<Sound>,
    streams: usize,
    /// Coded pictures that wait for their sound (OP1a).
    pictures: VecDeque<Vec<u8>>,
    /// Samples of every stream that are not written yet, as bytes.
    pending: Vec<VecDeque<u8>>,
    /// The next picture that is expected, and the pictures written.
    next: i64,
    written: u64,
    size: (u32, u32),
    format: u32,
    threads: usize,
    atom: bool,
    /// Closed captions, as ancillary data of every frame.
    captions: Option<std::sync::Arc<pn_cea::stream::Stream>>,
}
impl Mxf {
    #[allow(clippy::too_many_arguments)]
    fn new(
        coder: Coder,
        files: Vec<File>,
        rate: Rate,
        sound: Option<Sound>,
        streams: usize,
        size: (u32, u32),
        format: u32,
        threads: usize,
        atom: bool,
    ) -> Mxf {
        let pending = vec![VecDeque::new(); streams];
        Mxf {
            coder,
            early: BTreeMap::new(),
            files,
            rate,
            sound,
            streams,
            pictures: VecDeque::new(),
            pending,
            next: 0,
            written: 0,
            size,
            format,
            threads,
            atom,
            captions: None,
        }
    }
    /// A coded picture in its place: the next one is written (or waits for its sound), a later one waits for those before it.
    fn coded(&mut self, n: i64, coded: Vec<u8>) -> Result<()> {
        self.early.insert(n, coded);
        while let Some(coded) = self.early.remove(&self.next) {
            if let Coder::J2k(_, p) = &self.coder {
                let p = p.clone();
                self.files[0].begin(&coded, &p)?;
            }
            self.next += 1;
            if self.atom {
                self.files[0].w()?.append(&coded, 1)?;
                self.written += 1;
            } else {
                self.pictures.push_back(coded);
            }
        }
        self.drain(false)
    }
    fn frame_bytes(&self, n: u64) -> usize {
        self.sound.map_or(0, |a| pn_mxf::samples(self.rate, a.rate, n) as usize * (a.channels * a.bits / 8) as usize)
    }
    /// Content packages of every picture whose sound is there (OP1a), or the sound as it comes (OP-Atom).
    fn drain(&mut self, end: bool) -> Result<()> {
        if self.atom {
            // the sound of the pictures that are there, not beyond them
            let align = self.sound.map_or(1, |a| (a.channels * a.bits / 8) as u64);
            let until: u64 = (0..self.written).map(|n| self.frame_bytes(n) as u64).sum();
            for k in 0..self.streams {
                let have = self.files[k + 1].w()?.units() * align;
                let n = (until.saturating_sub(have) as usize).min(self.pending[k].len());
                let bytes: Vec<u8> = self.pending[k].drain(..n).collect();
                if !bytes.is_empty() {
                    self.files[k + 1].w()?.append(&bytes, bytes.len() as u64 / align)?;
                }
            }
            return Ok(());
        }
        while !self.pictures.is_empty() {
            let need = self.frame_bytes(self.written);
            if !end && self.pending.iter().any(|p| p.len() < need) {
                break;
            }
            let pic = self.pictures.pop_front().unwrap_or_default();
            let mut sounds: Vec<Vec<u8>> = vec![];
            for p in self.pending.iter_mut() {
                let mut v: Vec<u8> = p.drain(..need.min(p.len())).collect();
                // the last pictures get silence where the sound ended before them
                v.resize(need, 0);
                sounds.push(v);
            }
            let said = self.captions.as_ref().map(|c| super::closed::ancillary(c, self.rate.den == 1001, self.written));
            let mut all: Vec<&[u8]> = vec![&pic];
            all.extend(sounds.iter().chain(&said).map(Vec::as_slice));
            self.files[0].w()?.frame(&all)?;
            self.written += 1;
        }
        Ok(())
    }
}
impl MovieWriter for Mxf {
    fn pixel_buffer(&self) -> Result<NewPixelBuffer> {
        PixelBuffer::new(self.size.0, self.size.1, self.format)
    }
    fn append_video(&mut self, n: i64, pb: PixelBuffer) -> Result<()> {
        ensure!(n >= self.next && !self.early.contains_key(&n), "frame {n} came twice");
        ensure!((pb.width(), pb.height()) == self.size && pb.format() == self.format, "a picture of another size or form");
        let coded = match &mut self.coder {
            Coder::Vc3(enc) => {
                let words = self.format != pn_gpu::fourcc(b"422v");
                let coded = pb.map_read(0, |y, ys| {
                    pb.map_read(1, |c, cs| {
                        enc.encode(&pn_vc3::Picture { luma: y, luma_stride: ys, chroma: c, chroma_stride: cs, words }, self.threads)
                    })
                })??;
                coded.map_err(|e| anyhow!("{e}"))?
            }
            Coder::J2k(p, _) => {
                let ready = p.put(n, pb)?;
                return ready.into_iter().try_for_each(|(n, coded)| self.coded(n, coded));
            }
        };
        self.coded(n, coded)
    }
    fn append_stream(&mut self, stream: usize, samples: &[f32]) -> Result<()> {
        let Some(a) = self.sound else { return Ok(()) };
        ensure!(stream < self.streams, "this movie has {} audio streams", self.streams);
        ensure!(samples.len().is_multiple_of(a.channels as usize), "audio must be whole frames of {} channels", a.channels);
        let p = &mut self.pending[stream];
        for x in samples {
            let v = x.clamp(-1.0, 1.0);
            if a.bits == 16 {
                p.extend(((v * 32767.0).round() as i16).to_le_bytes());
            } else {
                p.extend(&((v * 8_388_607.0).round() as i32).to_le_bytes()[..3]);
            }
        }
        self.drain(false)
    }
    fn set_light(&mut self, _max_cll: f32, _max_fall: f32) -> Result<()> {
        Ok(())
    }
    fn finish_named(self: Box<Self>) -> Result<(u64, PathBuf)> {
        self.finish_told().map(|m| (m.0, m.1))
    }
    fn finish_told(mut self: Box<Self>) -> Result<(u64, PathBuf, Vec<String>)> {
        if let Coder::J2k(p, _) = &mut self.coder {
            let ready = p.until(0)?;
            ready.into_iter().try_for_each(|(n, coded)| self.coded(n, coded))?;
        }
        ensure!(self.early.is_empty(), "frame {} never came", self.next);
        ensure!(self.files[0].w.is_some(), "no picture was written");
        self.drain(true)?;
        if self.atom {
            // every file of sound as long as the pictures, to the sample
            let samples: u64 = (0..self.written).map(|n| self.frame_bytes(n) as u64).sum();
            for k in 0..self.streams {
                let have = self.files[k + 1].w()?.units() * self.sound.map_or(1, |a| (a.channels * a.bits / 8) as u64);
                if have < samples {
                    let align = self.sound.map_or(1, |a| (a.channels * a.bits / 8) as u64);
                    let pad = vec![0u8; (samples - have) as usize];
                    self.files[k + 1].w()?.append(&pad, (samples - have) / align)?;
                }
            }
        }
        // (all of them together are the movie; a file of sound that could not have its name is not found beside the pictures, which is said)
        let (mut all, mut first, mut notes) = (0, None, vec![]);
        for (k, f) in self.files.iter_mut().enumerate() {
            let (size, out) = f.w.take().context("writer is closed")?.finish()?;
            let (asked, name) = (out.path().to_path_buf(), out.commit()?);
            all += size;
            let pictures = first.get_or_insert_with(|| name.clone());
            let belongs = if k == 0 { name.clone() } else { atom(pictures, k) };
            if belongs != name {
                let is = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let taken = if asked == belongs { format!(": {} was taken by another file, which stays", is(&belongs)) } else { String::new() };
                notes.push(format!("the sound of {} is in {}{taken}", is(pictures), is(&name)));
            }
        }
        Ok((all, first.context("no file was written")?, notes))
    }
    fn cancel(self: Box<Self>) {
        // dropping the files removes what was written
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates_are_civil() {
        assert_eq!(utc(0), (1970, 1, 1, 0, 0, 0));
        // (2026-12-03 00:00:00 UTC is 1 796 256 000 seconds after 1970)
        assert_eq!(utc(1_796_256_000 + 3661), (2026, 12, 3, 1, 1, 1));
        assert_eq!(utc(1_796_342_400 + 3661), (2026, 12, 4, 1, 1, 1));
        assert_eq!(utc(951_782_400), (2000, 2, 29, 0, 0, 0));
    }
}
