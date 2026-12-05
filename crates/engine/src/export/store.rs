//! Packages that stores take films in, made of an interoperable master of ProRes: its pictures as they are coded, its sound sample by sample (and the stereo
//! that is made of more channels), its subtitles as iTunes Timed Text. Nothing of the timeline is rendered: every store gets the same master.
//! The documents are `pn_media::store`'s, with the names of what they are written by.
use super::*;
use crate::hash::{Sum, Verify};
use pn_media::store::{File, Film, Role};
use std::io::Read;
use std::path::Path;

/// What a film of ITU-R BS.775 makes of more than two channels (L R C LFE Ls Rs, of 7.1 the rear ones behind them): the centre and the surrounds 3 dB down, the
/// LFE left out (as `pn_audio::bed::lo_ro`).
fn lo_ro(f: &[f32]) -> [f32; 2] {
    const H: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let at = |i: usize| f.get(i).copied().unwrap_or(0.0);
    [0, 1].map(|s| at(s) + H * (at(2) + at(4 + s) + at(6 + s)))
}
/// 5.1 of 7.1: the two pairs of surrounds are one, each 3 dB down (as `pn_audio::bed::deliver`).
fn five_one(f: &[f32]) -> [f32; 6] {
    const H: f32 = std::f32::consts::FRAC_1_SQRT_2;
    [f[0], f[1], f[2], f[3], H * (f[4] + f[6]), H * (f[5] + f[7])]
}
impl ExportSettings {
    /// What the documents say of the film.
    fn film(&self, rate: (u32, u32)) -> Film {
        Film { provider: self.dcp.store_provider.trim().into(), title_id: self.dcp.store_title.trim().into(), textless: self.dcp.store_textless, rate }
    }
    /// What a store package of this job cannot be, in words.
    pub(crate) fn store_problems(&self) -> Vec<String> {
        let d = &self.dcp;
        if d.master_package.is_empty() {
            return vec!["a store package is made of an IMF master of ProRes: render one (package imf, codec prores422_hq) and choose its folder (master_package)".into()];
        }
        let m = match pn_media::master(&abs_path(&d.master_package)) {
            Ok(m) => m,
            Err(e) => return vec![format!("the master: {e}")],
        };
        let mut out = vec![];
        if !m.prores {
            out.push("a store package takes the pictures of its master as they are, ProRes: this master is JPEG 2000; render one of ProRes".into());
        }
        if self.mode == Mode::Individual {
            out.push("a store package is of one film: choose one file".into());
        }
        out.extend(self.film(m.rate).problem(d.package == PackageKind::Film5));
        out
    }
}
/// What a package that is not finished leaves behind: nothing that it made.
struct Made<'a> {
    dir: &'a Path,
    own: bool,
    files: Vec<String>,
    done: bool,
}
impl Drop for Made<'_> {
    fn drop(&mut self) {
        if !self.done {
            for f in &self.files {
                pn_base::output::unmake(&self.dir.join(f));
            }
            if self.own {
                let _ = std::fs::remove_dir(self.dir);
            }
        }
    }
}
impl Exporter {
    pub(super) fn store(&self, s: &ExportSettings, path: &Path, ctl: &Ctl, rep: &Report) -> Result<(u64, PathBuf)> {
        let d = &s.dcp;
        if let Some(e) = s.store_problems().into_iter().next() {
            bail!("{e}")
        }
        let m = pn_media::master(&abs_path(&d.master_package)).map_err(|e| anyhow!("the master: {e}"))?;
        let film = s.film(m.rate);
        let film5 = d.package == PackageKind::Film5;
        let own = !path.exists();
        pn_base::ground::folder(path)?;
        ensure!(std::fs::read_dir(path)?.next().is_none(), "{} is not empty: a package is written into a folder of its own", path.display());
        let mut made = Made { dir: path, own, files: vec![], done: false };
        // (names without folders: an EIDR has a slash)
        let stem = film.title_id.replace('/', "-");
        let language = if m.language.is_empty() { "en".into() } else { m.language.clone() };
        let name = format!("{stem}-source.mov");
        made.files.push(name.clone());
        self.film_of(&m, &path.join(&name), &language, film5, ctl, rep)?;
        let mut files = vec![(Role::Movie, name)];
        for (k, f) in m.text.iter().enumerate() {
            let xml = pn_media::timed_text(f)?;
            let (text, notes) = timed(&xml, m.rate)?;
            let name = format!("{stem}-{language}{}.itt", if k > 0 { format!("-{}", k + 1) } else { String::new() });
            made.files.push(name.clone());
            write_output(&path.join(&name), text.as_ref(), Taken::Fail)?;
            rep.warn(&notes);
            files.push((Role::Subtitles, name));
        }
        let mut all = vec![];
        for (role, name) in files {
            ctl.check()?;
            let f = path.join(&name);
            all.push(File { role, size: std::fs::metadata(&f)?.len(), md5: md5(&f, ctl)?, name, language: language.clone() });
        }
        let (doc, name) = if film5 { (pn_media::store::film5(&film, &all), "metadata.xml".to_string()) } else { (pn_media::store::manifest(&film, &all), format!("{stem}-MMC.xml")) };
        made.files.push(name.clone());
        write_output(&path.join(&name), doc.as_ref(), Taken::Fail)?;
        made.done = true;
        Ok((all.iter().map(|f| f.size).sum::<u64>() + doc.len() as u64, path.into()))
    }
    /// The film of a master: a movie of its ProRes frames, in stereo and, where it has more, in 5.1; every channel says which one it is.
    fn film_of(&self, m: &pn_media::Master, to: &Path, language: &str, film5: bool, ctl: &Ctl, rep: &Report) -> Result<()> {
        use pn_media::VideoCodec as V;
        let mut parts = vec![];
        for (f, entry, n, times) in &m.pictures {
            parts.push((Arc::new(pn_media::Copyable::open(f, 0)?), *entry as usize, *n as usize, *times));
        }
        let first = parts.first().context("a master without pictures")?.0.clone();
        let (tags, size) = (first.tags.clone(), (first.width, first.height));
        let of = |c: V, all: &[V]| all.contains(&c);
        // (the Asset Guide: "Film HD Source Profile", "Film 4K Source Profile")
        if film5 {
            ensure!(of(first.codec, &[V::Prores422Hq, V::Prores4444, V::Prores4444Xq]), "a film package takes ProRes 422 HQ, 4444 and 4444 XQ, not {}: render such a master", crate::job::codec_name(first.codec));
            ensure!(tags.transfer == 1 && tags.primaries == 1, "a film package takes pictures of BT.709 first (its HDR goes beside them): render such a master");
            ensure!([(1920, 1080), (3840, 2160), (4096, 2160)].contains(&size), "a film package takes 1920 × 1080, 3840 × 2160 and 4096 × 2160, not {} × {}: render such a master", size.0, size.1);
            let p = &parts[parts.len() - 1];
            let (a, b) = (&parts[0], (p.1 + p.2).saturating_sub(1));
            if !black(&m.pictures[0].0, a.1) || !black(&m.pictures[m.pictures.len() - 1].0, b) {
                rep.warn(&["a film package begins and ends with a black frame, and this master does not: it will be refused".into()]);
            }
        }
        let total: i64 = parts.iter().map(|p| p.2 as i64 * p.3).sum();
        rep.total(total);
        rep.stage(Stage::Rendering, 0.0);
        let sound = m.sound.first().map(|f| Sound::open(f)).transpose()?;
        let (rate, channels) = sound.as_ref().map_or((48000, 0), |s| (s.rate, s.channels));
        // (what stereo makes of more channels may be louder than full scale: then all of it is quieter)
        let mut gain = 1.0f32;
        if channels > 2 {
            let mut peak = 0.0f32;
            sound.as_ref().context("no sound")?.all(&|| ctl.check(), &mut |x| {
                x.chunks_exact(channels).for_each(|f| peak = lo_ro(f).iter().fold(peak, |a, v| a.max(v.abs())));
                Ok(())
            })?;
            if peak > 1.0 {
                gain = 1.0 / peak;
                rep.warn(&[format!("the stereo of the master's {channels} channels is {:.1} dB down: it would be above full scale", -20.0 * gain.log10())]);
            }
            if channels == 8 {
                rep.warn(&["the film of a store package has stereo and 5.1: the master's 7.1 is in it as 5.1".into()]);
            }
        }
        let label = |name: &str, channels: u32| StreamLabel { name: name.into(), language: pn_model_language(language), channels, layout: 0 };
        let mut streams = vec![label("Stereo", 2)];
        if channels > 2 {
            streams.push(label("5.1", 6));
        }
        let fr = FrameRate::new(m.rate.0 as i32, m.rate.1 as i32);
        let ws = through::settings(WriterSettings {
            codec: first.codec,
            width: size.0,
            height: size.1,
            rate: fr,
            par: first.par,
            primaries: tags.primaries,
            transfer: tags.transfer,
            matrix: tags.matrix,
            audio: if sound.is_some() { AudioCodec::Pcm24 } else { AudioCodec::None },
            audio_rate: rate,
            audio_channels: 2,
            streams: if sound.is_some() { streams } else { vec![] },
            start_timecode: Some(m.timecode),
            drop_frame: m.drop_frame,
            faststart: true,
            ..Default::default()
        });
        let mut w = create_writer(to, &ws)?;
        let r = (|| -> Result<()> {
            if let Some(s) = &sound {
                let most = fr.from_frame(total).to_scale(rate as i64) as usize;
                let mut had = 0;
                s.all(&|| ctl.check(), &mut |x| {
                    let n = (x.len() / channels).min(most - had);
                    had += n;
                    let x = &x[..n * channels];
                    if channels <= 2 {
                        let two: Vec<f32> = x.chunks_exact(channels).flat_map(|f| [f[0], *f.last().unwrap_or(&f[0])]).collect();
                        return w.append_stream(0, &two);
                    }
                    w.append_stream(0, &x.chunks_exact(channels).flat_map(|f| lo_ro(f).map(|v| v * gain)).collect::<Vec<_>>())?;
                    let six: Vec<f32> = if channels == 8 { x.chunks_exact(8).flat_map(five_one).collect() } else { x.to_vec() };
                    w.append_stream(1, &six)
                })?;
            }
            let mut at = 0i64;
            for (c, from, n, times) in &parts {
                for _ in 0..*times {
                    let end = from + n;
                    for a in (*from..end).step_by(24) {
                        ctl.check()?;
                        let b = (a + 24).min(end);
                        for p in c.packets(a, b, at)? {
                            w.append_packet(p)?;
                        }
                        at += (b - a) as i64;
                        rep.frames(at);
                    }
                }
            }
            Ok(())
        })();
        match r {
            Ok(()) => {
                let at = w.finish_named()?.1;
                // (what is in the package is what its document names)
                if at != to {
                    pn_base::output::unmake(&at);
                    bail!("{} is not empty: a package is written into a folder of its own", to.parent().unwrap_or(to).display())
                }
                Ok(())
            }
            Err(e) => {
                w.cancel();
                Err(e)
            }
        }
    }
}
/// ISO 639-2 of a language tag, as movies have it.
fn pn_model_language(tag: &str) -> String {
    tag.split('-').next().unwrap_or("").into()
}
/// Nothing but black in a frame of a recording (codes of 8 bits; 16 is black).
fn black(f: &Path, frame: usize) -> bool {
    let codes = || -> Result<bool> {
        let v = open_video(f, 0, Default::default())?;
        let i = v.info();
        let p = v.get(frame as i64)?;
        Ok(through::Codes::of_frame(&p, i.width, i.height)?.is_some_and(|c| c.y.iter().all(|y| *y < 20.0)))
    };
    codes().unwrap_or(false)
}
/// The sound of a master, as it is stored (24 bits).
struct Sound {
    c: pn_demux::Container,
    track: usize,
    rate: u32,
    channels: usize,
}
impl Sound {
    fn open(f: &Path) -> Result<Sound> {
        let c = pn_demux::open(f)?;
        let track = c.tracks.iter().position(|t| t.kind == pn_demux::Kind::Audio).context("no sound")?;
        let a = c.tracks[track].audio.clone().context("no sound")?;
        ensure!(matches!(a.channels, 1 | 2 | 6 | 8) && a.bits == 24, "{}: sound of {} channels and {} bits", f.display(), a.channels, a.bits);
        Ok(Sound { track, rate: a.sample_rate as u32, channels: a.channels as usize, c })
    }
    /// All of it, a piece at a time.
    fn all(&self, go_on: &dyn Fn() -> Result<()>, f: &mut dyn FnMut(&[f32]) -> Result<()>) -> Result<()> {
        let t = &self.c.tracks[self.track];
        let mut left: Vec<u8> = vec![];
        for s in t.samples.iter() {
            go_on()?;
            left.extend(self.c.read_sample(t, s)?);
            let n = left.len() / (3 * self.channels) * 3 * self.channels;
            let x: Vec<f32> = left[..n].as_chunks::<3>().0.iter().map(|b| (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0).collect();
            left.drain(..n);
            f(&x)?;
        }
        Ok(())
    }
}
/// The master's subtitles (IMSC 1.1) as iTunes Timed Text; what of their look that has no words for.
fn timed(xml: &str, rate: (u32, u32)) -> Result<(Vec<u8>, Vec<String>)> {
    use pn_interchange::{ExportOptions, Format, ImportOptions, subtitle};
    let o = ImportOptions { rate: Some(FrameRate::new(rate.0 as i32, rate.1 as i32)), ..Default::default() };
    let (list, _) = subtitle::parse(xml.as_bytes(), Format::Ttml, &o)?;
    let (b, notes) = subtitle::write(&list, Format::Itt, &ExportOptions { language: list.language.clone(), ..Default::default() })?;
    // ("Timecode format": 23.976 and 29.97 are said with the multiplier 999 1000)
    let text = String::from_utf8(b).context("the subtitles are no text")?.replace("ttp:frameRateMultiplier=\"1000 1001\"", "ttp:frameRateMultiplier=\"999 1000\"");
    let said = (!notes.is_empty()).then(|| format!("subtitles of a store package have place, slant, weight and colour alone: {} things of their look are left out", notes.len()));
    Ok((text.into_bytes(), said.into_iter().collect()))
}
fn md5(f: &Path, ctl: &Ctl) -> Result<String> {
    let mut sum = Sum::new(Verify::Md5);
    let mut r = pn_base::bounded::open(f)?.0;
    let mut b = vec![0u8; 1 << 20];
    loop {
        ctl.check()?;
        match r.read(&mut b)? {
            0 => return Ok(sum.hex()),
            n => sum.update(&b[..n]),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_media::captions;
    /// A master's subtitles become iTunes Timed Text at its rate, with the multiplier that the specification has for 23.976 ("Timecode format"), in its language.
    #[test]
    fn subtitles_are_timed_as_the_store_asks() {
        let cue = captions::Cue { lines: vec![captions::Line { spans: vec![captions::Span { italic: true, ..captions::Span::plain("Un") }], ..captions::Cue::plain(0, 1, "x").lines[0].clone() }], ..captions::Cue::plain(24, 60, "x") };
        let xml = captions::imsc(&[cue], (24000, 1001), "fr-FR", "T");
        let (b, _) = timed(&xml, (24000, 1001)).unwrap();
        let t = String::from_utf8(b).unwrap();
        for want in ["xml:lang=\"fr-FR\"", "ttp:timeBase=\"smpte\"", "ttp:frameRate=\"24\"", "ttp:frameRateMultiplier=\"999 1000\"", "ttp:dropMode=\"nonDrop\"", "begin=\"00:00:01:00\" end=\"00:00:02:12\"", "tts:fontStyle=\"italic\"", ">Un<"] {
            assert!(t.contains(want), "{want}: {t}");
        }
    }
    /// The stereo and the 5.1 that a film gets of more channels: each channel where BS.775 has it.
    #[test]
    fn channels_are_folded_as_they_are_everywhere() {
        const H: f32 = std::f32::consts::FRAC_1_SQRT_2;
        let one = |c: usize, n: usize| -> Vec<f32> { (0..n).map(|k| if k == c { 1.0 } else { 0.0 }).collect() };
        for (c, want) in [[1.0, 0.0], [0.0, 1.0], [H, H], [0.0, 0.0], [H, 0.0], [0.0, H], [H, 0.0], [0.0, H]].into_iter().enumerate() {
            assert_eq!(lo_ro(&one(c, 8)), want, "channel {c} of 7.1");
            if c < 6 {
                assert_eq!(lo_ro(&one(c, 6)), want, "channel {c} of 5.1");
            }
        }
        assert_eq!(five_one(&one(3, 8)), [0.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        assert_eq!((five_one(&one(4, 8))[4], five_one(&one(6, 8))[4], five_one(&one(7, 8))[5]), (H, H, H));
    }
}
