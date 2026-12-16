//! A movie written as a D-Cinema Package (`pn_dcp`), into a folder `.dcp`: the renderer gives X'Y'Z' (the colour space "dcdm") as 16-bit
//! 4:4:4 Y'CbCr of full range by the matrix of BT.709 (`sv44`), which is turned back here into X'Y'Z' of 12 bits and coded with the cinema
//! profile of the picture's size (T.800 Amd. 1: 2K or 4K); the sound of one or two channels goes into L and R of a 5.1 track of 24 bits.
use crate::*;
use crate::imp::j2c_enc::{self, Form};
use pn_dcp::dcp::{Package, Settings, Standard, Written};
use std::io;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// What a DCP of these settings cannot be, in words (the size, rate and what it holds; ST 429-2).
pub fn problem(s: &WriterSettings) -> Option<String> {
    let d = s.dcp.as_ref()?;
    if s.rate.den != 1 {
        let near = FrameRate::new((s.rate.fps().round()) as i32, 1);
        return Some(format!(
            "a DCP plays 24, 25, 30, 48, 50 or 60 frames a second, not {:.3}: choose one of them as the frame rate; at {near} rate_change=frames shows every frame once, with the sound 0.1 % faster",
            s.rate.fps()
        ));
    }
    if let Some(b) = &d.base {
        match settings(s, d, None).of_base() {
            Err(e) => return Some(format!("the package to supplement: {e}")),
            Ok(Some(p)) => return Some(p),
            Ok(None) => {}
        }
        match pn_dcp::dcp::read(b) {
            Err(e) => return Some(format!("the package to supplement: {e}")),
            Ok(reels) => {
                let n: i64 = reels.iter().map(|r| r.duration).sum();
                if d.frames > 0 && n != d.frames {
                    return Some(format!(
                        "the package to supplement has {n} frames, the timeline {}: a supplemental package is as long as its base",
                        d.frames
                    ));
                }
            }
        }
    }
    settings(s, d, None).problem()
}
/// What a DCP of these settings will not keep to (RDD 52 beside the standards), what a master adds, what an MXF does not say: in words.
pub fn notes(s: &WriterSettings) -> Vec<String> {
    let mut v = s.dcp.as_ref().map(|d| settings(s, d, Some(vec![])).notes()).unwrap_or_default();
    v.extend(s.imf.as_ref().and_then(|m| super::imf::settings(s, m)).map(|m| m.notes()).unwrap_or_default());
    if s.dcp.is_none() && s.imf.is_none() && (s.codec.is_vc3() || s.codec.is_j2k()) {
        v.extend(super::mxf::notes(s));
    }
    v
}
/// The subtitles of a package: with their look, or those of a movie, plain.
pub fn cues(s: &WriterSettings, styled: &[pn_dcp::subtitle::Cue]) -> Vec<pn_dcp::subtitle::Cue> {
    if !styled.is_empty() {
        return styled.to_vec();
    }
    let at = |t: Time| (t.secs() * s.rate.fps()).round() as i64;
    s.subtitles.first().map(|t| t.cues.iter().map(|c| pn_dcp::subtitle::Cue::plain(at(c.0), at(c.1), &c.2)).collect()).unwrap_or_default()
}
fn settings(s: &WriterSettings, d: &DcpPackage, font: Option<Vec<u8>>) -> Settings {
    let rate = s.rate.num as u32;
    let subtitles = cues(s, &d.cues);
    Settings {
        standard: if d.interop { Standard::Interop } else { Standard::Smpte },
        // (the name of the folder, which the job knows when it writes; before, the title is not asked about)
        title: if d.title.is_empty() { "Untitled".into() } else { d.title.clone() },
        kind: d.kind.clone(),
        rate,
        size: (s.width, s.height),
        // (the rear surrounds of 7.1 are further on: `Dcp::places`)
        channels: if s.audio_channels == 8 { 12 } else { 6 },
        sample_rate: 48000,
        language: [d.language.as_str(), s.subtitles.first().map_or("", |t| t.language.as_str()), "en"]
            .into_iter()
            .find(|l| !l.is_empty())
            .unwrap_or("en")
            .into(),
        reels: d.reels(),
        // (a font named and not given: refused by `problem` as subtitles without a font, unless there are none)
        font: font.or_else(|| d.font.as_ref().and_then(|p| pn_base::bounded::read(p, pn_base::bounded::DOCUMENT).ok())).or_else(|| d.font_data.as_ref().map(|f| f.to_vec())),
        subtitles,
        markers: d.markers.clone(),
        base: d.base.clone(),
        seed: pn_dcp::Ids::seed_of(&d.title),
        issued: pn_dcp::now(),
    }
}
pub fn create(path: &Path, s: &WriterSettings) -> Result<Box<dyn MovieWriter>> {
    let d = s.dcp.as_ref().context("a .dcp is written as a package for cinemas: the job names no package")?;
    if let Some(p) = problem(s) {
        bail!("{p}");
    }
    if let Some(f) = &d.font {
        ensure!(f.is_file(), "no subtitle font at {}", f.display());
    }
    let set = settings(s, d, None);
    let profile = if set.four_k() { pn_j2k::profile::Profile::Cinema4k } else { pn_j2k::profile::Profile::Cinema2k };
    let coding = profile.settings(s.width, s.height, s.rate.fps(), None).map_err(|e| anyhow!("{e}"))?;
    let pictures = j2c_enc::Pictures::new(s.width, s.height, Form::Rgb12(BT709.0, BT709.1), &coding)?;
    // (who signs is looked at before anything is made: a certificate that is over spoils the package at its end)
    if let Some(why) = d.vault.as_ref().and_then(|v| v.signer.problem(pn_dcp::unix_now())) {
        bail!("{why}");
    }
    let mut package = Package::create(path, set).map_err(|e| anyhow!("{e}"))?;
    if let Some(v) = &d.vault {
        package.encrypt(v.signer.clone())
    }
    // (a supplement of an encrypted package names the keys of what it plays of it, and they are its own: they open nothing else)
    if let Some(base) = package.base_locked() {
        let opened = match &d.vault {
            None => Err(anyhow!("the package to supplement {} is encrypted: so is its supplement, whose playlist names the keys of what it plays of it and is signed; switch Encrypt on", d.base.as_ref().map_or(String::new(), |b| b.display().to_string()))),
            Some(v) => (v.keys_of)(base).and_then(|k| package.open_base(&k).map_err(|e| anyhow!("{e}"))),
        };
        if let Err(e) = opened {
            package.abandon();
            return Err(e);
        }
    }
    Ok(Box::new(Dcp::new(path, s, Pack::Dcp(package), Some(pictures), None)))
}
/// An interoperable master (`imf.rs`): of JPEG 2000 coded here, or of ProRes: the pictures go into a movie in the folder first, whose frames are
/// then the track file's.
pub fn create_imf(path: &Path, s: &WriterSettings) -> Result<Box<dyn MovieWriter>> {
    let m = s.imf.as_ref().context("a .imf is written as an interoperable master: the job names no package")?;
    if let Some(p) = super::imf::problem(s, true) {
        bail!("{p}");
    }
    let set = super::imf::settings(s, m).context("no coding of an interoperable master")?;
    let prores = set.coding != pn_dcp::imf::Coding::Jpeg2000;
    let fps = s.rate.fps();
    let rate = (s.bitrate > 0).then_some(s.bitrate as f64);
    let coding = pn_j2k::profile::imf((s.width, s.height), fps, rate).settings(s.width, s.height, fps, rate).map_err(|e| anyhow!("{e}"))?;
    let (kr, kb) = super::imf::matrix(s);
    let pictures = if prores { None } else { Some(j2c_enc::Pictures::new(s.width, s.height, Form::Rgb12(kr, kb), &coding)?) };
    let mut package = pn_dcp::imf::Package::create(path, set).map_err(|e| anyhow!("{e}"))?;
    package.drop_frame(s.drop_frame);
    let movie = if prores && package.wants_pictures() {
        let file = path.join("pictures.mov");
        let ws = WriterSettings { imf: None, audio: AudioCodec::None, subtitles: vec![], chapters: vec![], cover: vec![], ..s.clone() };
        match super::writer::create(&file, &ws) {
            Ok(w) => Some((file, w)),
            Err(e) => {
                package.abandon();
                return Err(e);
            }
        }
    } else {
        None
    };
    Ok(Box::new(Dcp::new(path, s, Pack::Imf(package), pictures, movie)))
}
/// The package that a movie becomes.
enum Pack {
    Dcp(Package),
    Imf(pn_dcp::imf::Package),
}
impl Pack {
    fn wants_pictures(&self) -> bool {
        match self {
            Pack::Dcp(p) => p.wants_pictures(),
            Pack::Imf(p) => p.wants_pictures(),
        }
    }
    fn picture(&mut self, coded: &[u8]) -> io::Result<()> {
        match self {
            Pack::Dcp(p) => p.picture(coded),
            // (the pictures are its base's)
            Pack::Imf(p) if !p.wants_pictures() => Ok(()),
            Pack::Imf(p) => p.picture(coded),
        }
    }
    fn sound(&mut self, pcm: &[u8]) -> io::Result<()> {
        match self {
            Pack::Dcp(p) => p.sound(pcm),
            Pack::Imf(p) => p.sound(pcm),
        }
    }
    /// Where each channel of the mix goes in the track of sound, and how many that has. A DCP has 5.1 at least: a mix of two channels is L and R
    /// of it, the rear surrounds of 7.1 are channels 11 and 12 (`pn_dcp::track::SEVEN_ONE_CINEMA`); a master has the mix as it is, one channel twice.
    fn places(&self, channels: usize) -> (&'static [usize], usize) {
        const AS_IT_IS: [usize; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
        const CINEMA: [usize; 8] = [0, 1, 2, 3, 4, 5, 10, 11];
        let n = channels.clamp(2, 8);
        match self {
            Pack::Dcp(_) if n == 8 => (&CINEMA, 12),
            Pack::Dcp(_) => (&AS_IT_IS[..n], 6),
            Pack::Imf(_) => (&AS_IT_IS[..n], n),
        }
    }
    fn finish(&mut self) -> io::Result<Written> {
        match self {
            Pack::Dcp(p) => p.finish(),
            Pack::Imf(p) => p.finish(),
        }
    }
    fn abandon(self) {
        match self {
            Pack::Dcp(p) => p.abandon(),
            Pack::Imf(p) => p.abandon(),
        }
    }
}
/// Factors of red and blue of BT.709.
const BT709: (f64, f64) = (0.2126, 0.0722);
struct Dcp {
    package: Option<Pack>,
    path: PathBuf,
    /// Pictures of JPEG 2000 being coded.
    pictures: Option<j2c_enc::Pictures>,
    /// Pictures of ProRes: the movie that they go into first.
    movie: Option<(PathBuf, Box<dyn MovieWriter>)>,
    size: (u32, u32),
    next: i64,
    early: BTreeMap<i64, Vec<u8>>,
    channels: usize,
    /// Of an encrypted package: its title, and where its keys go.
    vault: Option<(String, std::sync::Arc<crate::Vault>)>,
}
impl Dcp {
    fn new(
        path: &Path,
        s: &WriterSettings,
        package: Pack,
        pictures: Option<j2c_enc::Pictures>,
        movie: Option<(PathBuf, Box<dyn MovieWriter>)>,
    ) -> Dcp {
        Dcp {
            vault: s.dcp.as_ref().and_then(|d| Some((d.title.clone(), d.vault.clone()?))),
            package: Some(package),
            path: path.to_path_buf(),
            pictures,
            movie,
            size: (s.width, s.height),
            next: 0,
            early: BTreeMap::new(),
            channels: s.audio_channels.clamp(1, 8) as usize,
        }
    }
    fn p(&mut self) -> Result<&mut Pack> {
        self.package.as_mut().context("the package is closed")
    }
    /// Frames that are coded go into the package in their order.
    fn coded(&mut self, ready: Vec<(i64, Vec<u8>)>) -> Result<()> {
        self.early.extend(ready);
        while let Some(cs) = self.early.remove(&self.next) {
            self.next += 1;
            self.package.as_mut().context("the package is closed")?.picture(&cs).map_err(|e| anyhow!("{e}"))?;
        }
        Ok(())
    }
}
impl MovieWriter for Dcp {
    fn pixel_buffer(&self) -> Result<NewPixelBuffer> {
        if let Some((_, m)) = &self.movie {
            return m.pixel_buffer();
        }
        PixelBuffer::new(self.size.0, self.size.1, pn_gpu::fourcc(b"sv44"))
    }
    fn append_video(&mut self, n: i64, pb: PixelBuffer) -> Result<()> {
        if let Some((_, m)) = &mut self.movie {
            return m.append_video(n, pb);
        }
        ensure!(n >= self.next && !self.early.contains_key(&n), "frame {n} came twice");
        ensure!((pb.width(), pb.height()) == self.size && pb.format() == pn_gpu::fourcc(b"sv44"), "a picture of another size or form");
        // (a supplemental package refers to the pictures of its base: nothing is coded)
        if !self.p()?.wants_pictures() {
            return self.coded(vec![(n, vec![])]);
        }
        let ready = self.pictures.as_mut().context("pictures of JPEG 2000 without a coder")?.put(n, pb)?;
        self.coded(ready)
    }
    fn append_stream(&mut self, stream: usize, samples: &[f32]) -> Result<()> {
        ensure!(stream == 0, "a package has one track of sound");
        let ch = self.channels;
        ensure!(samples.len().is_multiple_of(ch), "audio must be whole frames of {ch} channels");
        let (places, of) = self.p()?.places(ch);
        let mut pcm = vec![0u8; samples.len() / ch * of * 3];
        for (f, to) in samples.chunks_exact(ch).zip(pcm.chunks_exact_mut(of * 3)) {
            for (k, at) in places.iter().enumerate() {
                // (one channel: both L and R)
                let v = f.get(k).unwrap_or(&f[0]);
                to[at * 3..][..3].copy_from_slice(&((v.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32).to_le_bytes()[..3]);
            }
        }
        self.p()?.sound(&pcm).map_err(|e| anyhow!("{e}"))
    }
    fn set_light(&mut self, max_cll: f32, max_fall: f32) -> Result<()> {
        if let Some(Pack::Imf(p)) = &mut self.package {
            p.light(max_cll.round().clamp(0.0, 65535.0) as u16, max_fall.round().clamp(0.0, 65535.0) as u16);
        }
        Ok(())
    }
    fn finish_named(self: Box<Self>) -> Result<(u64, PathBuf)> {
        self.finish_told().map(|m| (m.0, m.1))
    }
    fn finish_told(mut self: Box<Self>) -> Result<(u64, PathBuf, Vec<String>)> {
        if let Some(p) = &mut self.pictures {
            let ready = p.until(0)?;
            self.coded(ready)?;
        }
        self.take_movie()?;
        ensure!(self.early.is_empty(), "frame {} never came", self.next);
        let written = self.p()?.finish().map_err(|e| anyhow!("{e}"))?;
        if let Some(Pack::Imf(p)) = &self.package {
            // (its playlist against the track files: headers alone are read)
            let base: Vec<PathBuf> = p.settings().base.iter().cloned().collect();
            let found = pn_dcp::imf_check::compositions(&self.path, &base);
            ensure!(found.is_empty(), "the master does not hold what its playlist says: {}", found.join("; "));
        }
        // (a package that nobody can open is none)
        if let (Some((cpl, keys)), Some((title, v))) = (&written.keys, &self.vault) {
            (v.keep)(*cpl, title, keys).context("the keys of the package could not be kept, so it was not made")?
        }
        // (whole: nothing of it is taken away any more)
        self.package = None;
        Ok((written.files.iter().map(|a| a.size).sum(), self.path.clone(), written.notes))
    }
    fn cancel(self: Box<Self>) {
        // (`Drop`)
    }
}
impl Dcp {
    /// The movie of ProRes is complete: its frames go into the package as they are, and it goes.
    fn take_movie(&mut self) -> Result<()> {
        let Some((file, m)) = self.movie.take() else { return Ok(()) };
        let done = m.finish_named().and_then(|_| {
            let m = pn_demux::open(&file)?;
            let t = m.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).context("no pictures were written")?;
            for s in t.samples.iter() {
                let frame = m.read_sample(t, s)?;
                self.p()?.picture(&frame).map_err(|e| anyhow!("{e}"))?;
            }
            Ok(())
        });
        let _ = std::fs::remove_file(&file);
        done
    }
}
/// A package that was not finished (cancelled, or a frame that could not be coded) leaves nothing behind: the frames being coded end first,
/// then the files that it made go, by their names.
impl Drop for Dcp {
    fn drop(&mut self) {
        self.pictures = None;
        if let Some((file, m)) = self.movie.take() {
            m.cancel();
            let _ = std::fs::remove_file(&file);
        }
        if let Some(p) = self.package.take() {
            p.abandon();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Reels of the minutes asked for, the last one what is left; one reel where none is asked for.
    #[test]
    fn reels_are_of_their_length() {
        let d = |frames, reel_frames| DcpPackage { frames, reel_frames, ..Default::default() }.reels();
        assert_eq!(d(3000, 1440), vec![1440, 1440, 120]);
        assert_eq!(d(2880, 1440), vec![1440, 1440]);
        assert_eq!(d(100, 0), vec![100]);
        assert_eq!(d(100, 1440), vec![100]);
    }
    /// The inverse of the renderer's matrix gives back the codes of X'Y'Z' (Y'CbCr of BT.709, full range, 16 bits).
    #[test]
    fn xyz_comes_back_from_the_renderers_codes() {
        let (w, h) = (4usize, 2usize);
        let want = [
            [0.0f64, 0.0, 0.0],
            [1.0, 1.0, 1.0],
            [0.5, 0.25, 0.75],
            [0.9, 0.1, 0.3],
            [0.2, 0.8, 0.6],
            [0.333, 0.666, 0.999],
            [0.01, 0.02, 0.03],
            [0.7, 0.7, 0.2],
        ];
        let (kr, kb) = (0.2126, 0.0722);
        let mut pb = PixelBuffer::new(w as u32, h as u32, pn_gpu::fourcc(b"sv44")).unwrap();
        pb.map_write_all(|planes| {
            let [y, c] = planes else { panic!("two planes") };
            for (i, [r, g, b]) in want.iter().enumerate() {
                let l = kr * r + (1.0 - kr - kb) * g + kb * b;
                let (cb, cr) = ((b - l) / (2.0 * (1.0 - kb)), (r - l) / (2.0 * (1.0 - kr)));
                let (row, x) = (i / w, i % w);
                let code = |v: f64| (v * 65535.0).round().clamp(0.0, 65535.0) as u16;
                y.0[row * y.1 + x * 2..][..2].copy_from_slice(&code(l).to_le_bytes());
                c.0[row * c.1 + x * 4..][..2].copy_from_slice(&code(cb + 32768.0 / 65535.0).to_le_bytes());
                c.0[row * c.1 + x * 4 + 2..][..2].copy_from_slice(&code(cr + 32768.0 / 65535.0).to_le_bytes());
            }
        })
        .unwrap();
        let [x, y, z] = j2c_enc::samples(&pb.freeze(), Form::Rgb12(BT709.0, BT709.1)).unwrap();
        for (i, rgb) in want.iter().enumerate() {
            let got = [x[i], y[i], z[i]];
            for c in 0..3 {
                assert!((got[c] - (rgb[c] * 4095.0).round() as i32).abs() <= 1, "{i}: {got:?} for {rgb:?}");
            }
        }
    }
}
