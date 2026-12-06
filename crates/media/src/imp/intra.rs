//! Movies that Pounce decodes itself: DNxHD and DNxHR, where the system has no decoder for them, interlaced H.264 of 10 bits or 4:2:2 (AVC-Intra, XAVC,
//! AVC-LongG), which it refuses, AV1 and VP9 that it does not decode, FFV1 and QuickTime Animation (`soft`), and uncompressed ones. Pictures that stand alone are decoded several at a time, and each by several threads, as `stills`
//! does with photographs; those that need others one after the other.
use super::{dnx_alpha, format::Bits, image, jpegs, plain, soft};
use super::lines::{self, Counted, Line};
use super::nal::{AnnexB, Prefixed};
use super::stills::Pictures;
use super::track::VTrack;
use super::decoders;
use crate::*;
use std::sync::OnceLock;

/// Is a track for this decoder? An installed decoder goes first: it may use the hardware.
pub fn handles(t: &VTrack) -> bool {
    static SYSTEM: OnceLock<bool> = OnceLock::new();
    t.own || t.paired || t.plain_kind.is_some() || halves(t) || t.runs.iter().all(|r| r.codec == "dnxhd") && (t.desc.alpha || !*SYSTEM.get_or_init(decoders::system_has_dnx))
}
/// CineForm and JPEG 2000, which Pounce decodes, at full or at half size.
pub fn halves(t: &VTrack) -> bool {
    t.runs.iter().all(|r| r.codec == "cineform") || j2k(t)
}
fn j2k(t: &VTrack) -> bool {
    t.runs.iter().all(|r| r.codec == "jpeg2000")
}
/// The units of a picture as they lie in a file.
fn units<'a>(b: &Bits, d: &'a [u8]) -> Vec<&'a [u8]> {
    match b.framing {
        pn_demux::Framing::LengthPrefixed => Prefixed::new(d, b.nal_len).collect(),
        _ => AnnexB::new(d).collect(),
    }
}
fn sets(b: &Bits, nals: &[&[u8]]) -> std::result::Result<pn_avc::Sets, pn_avc::Error> {
    let mut s = pn_avc::Sets::default();
    let known: Vec<&[u8]> = b.sets.iter().map(|x| &x[..]).collect();
    s.take(&known)?;
    s.take(nals)?;
    Ok(s)
}
/// Is an H.264 picture one that Pounce decodes?
pub fn takes(b: &Bits, d: &[u8]) -> bool {
    let nals = units(b, d);
    sets(b, &nals).and_then(|s| s.info(&nals)).is_ok()
}
/// Samples behind a picture that are decoded at most so that it comes.
const BEHIND: u32 = 64;
pub struct Intra {
    t: VTrack,
    threads: usize,
    lines: Counted,
    /// Pictures at half size (CineForm).
    half: bool,
    /// The size that the first picture says it has (`sized`).
    first: OnceLock<Option<(u32, u32)>>,
    /// The second picture of the CineForm group decoded last, and the sample of that group.
    second: parking_lot::Mutex<Option<(u32, pn_cineform::Picture)>>,
}
impl Intra {
    pub fn new(t: VTrack, half: bool) -> Intra {
        let n = std::thread::available_parallelism().map_or(4, |n| n.get());
        // four pictures at a time
        Intra { t, threads: (n / 3).clamp(1, 8), lines: Counted::new(), half, first: OnceLock::new(), second: Default::default() }
    }
    /// The size that a sample of a coding whose pictures say theirs says.
    fn says(&self, d: &[u8]) -> Option<(u32, u32)> {
        match self.t.runs.first()?.codec.as_str() {
            "jpeg2000" => super::j2c::size(d),
            "cineform" => pn_demux::cineform_header(d).filter(|c| c.width > 0).map(|c| (c.width as u32, c.height as u32)),
            _ => pn_dnx::info(d).ok().map(|x| (x.width, x.height)),
        }
    }
    /// A picture is as large as its track, or as the first one (containers say other sizes: fields, lines that are not shown) where that takes no more memory
    /// than a picture of 8K. Another size is damage, and never taken from memory.
    fn sized(&self, i: i64, sample: u32, d: &[u8]) -> Result<()> {
        let coded = self.t.runs[self.t.run_of(sample)].proto.coded;
        let Some(is) = self.says(d).filter(|s| *s != coded || s.0 as u64 * s.1 as u64 > 1 << 28) else { return Ok(()) };
        let of = |s: (u32, u32)| s.0 as u64 * s.1 as u64;
        let first = *self.first.get_or_init(|| {
            let d = self.t.read(self.t.samples.first()?).ok()?;
            self.says(d.bytes())
        });
        if first == Some(is) && of(is) <= of(coded).clamp(soft::ROOM, 1 << 28) {
            return Ok(());
        }
        let why = format!("frame {i} of {} says that it has {} × {}, its track has {} × {}", self.t.path.display(), is.0, is.1, coded.0, coded.1);
        bail!(MediaError::new(Fault::Damaged, why))
    }
    /// A picture in RGB (green where luma would be, blue and red where the colours would): what the file calls black and white is 0 and 1. Codes are exact;
    /// those of a file that leaves room beyond black and white keep it, as half floats.
    fn rgb<T>(&self, x: &pn_dnx::Info, alpha: bool, decode: impl FnOnce(&mut pn_dnx::Planes, Option<&mut pn_dnx::Alpha>) -> Result<T>) -> Result<(NewPixelBuffer, T)> {
        let (w, h) = (x.width as usize, x.height as usize);
        let (mut g, mut br, mut a) = (vec![0u8; w * h * 2], vec![0u8; w * h * 4], vec![0u8; if alpha { w * h * 2 } else { 0 }]);
        let mut to = pn_dnx::Alpha { data: &mut a, stride: w * 2 };
        let r = decode(&mut pn_dnx::Planes { luma_stride: w * 2, chroma_stride: w * 4, luma: &mut g, chroma: &mut br }, alpha.then_some(&mut to))?;
        let (full, max, shift) = (self.t.desc.tags.full_range, (1u32 << x.bits) - 1, 16 - x.bits as u32);
        let step = (1u32 << (x.bits - 8)) as f32;
        let table: Vec<u16> = (0..=max)
            .map(|c| if full { ((c * 65535 + max / 2) / max) as u16 } else { half::f16::from_f32((c as f32 - 16.0 * step) / (219.0 * step)).to_bits() })
            .collect();
        let one = if full { u16::MAX } else { half::f16::ONE.to_bits() };
        let mut pb = PixelBuffer::new(x.width, x.height, pn_gpu::fourcc(if full { b"l64r" } else { b"RGhA" }))?;
        let rows = h.div_ceil(self.threads.max(1));
        let (g, br, a, table) = (&g, &br, &a, &table);
        pb.map_write(0, |p, row| {
            std::thread::scope(|s| {
                for (k, part) in p[..].chunks_mut(rows * row).enumerate() {
                    s.spawn(move || {
                        for (i, line) in part.chunks_mut(row).enumerate().take_while(|(i, l)| k * rows + i < h && l.len() >= w * 8) {
                            let y = k * rows + i;
                            let (g, br) = (&g[y * w * 2..][..w * 2], &br[y * w * 4..][..w * 4]);
                            let at = |v: &[u8], i: usize| table[(u16::from_le_bytes([v[i], v[i + 1]]) >> shift) as usize].to_le_bytes();
                            for (n, px) in line[..w * 8].as_chunks_mut::<8>().0.iter_mut().enumerate() {
                                px[..2].copy_from_slice(&at(br, n * 4 + 2));
                                px[2..4].copy_from_slice(&at(g, n * 2));
                                px[4..6].copy_from_slice(&at(br, n * 4));
                                let of = a.get((y * w + n) * 2..(y * w + n) * 2 + 2).map_or(one, |v| dnx_alpha::kept(u16::from_le_bytes([v[0], v[1]]), full));
                                px[6..].copy_from_slice(&of.to_le_bytes());
                            }
                        }
                    });
                }
            })
        })?;
        Ok((pb, r))
    }
}
impl Intra {
    /// A picture of H.264, as the system would give it.
    fn avc(&self, i: i64, sample: u32, d: &[u8]) -> Result<(VideoFrame, Option<Fault>)> {
        let wrong = |e: pn_avc::Error| {
            let fault = if matches!(e, pn_avc::Error::NotIntra | pn_avc::Error::Unsupported(_)) { Fault::Decoder } else { Fault::Damaged };
            anyhow!(MediaError::new(fault, format!("frame {i} of {}: {e}", self.t.path.display())))
        };
        let run = &self.t.runs[self.t.run_of(sample)];
        let nals = units(&run.bits, d);
        let sets = sets(&run.bits, &nals).map_err(wrong)?;
        let x = sets.info(&nals).map_err(wrong)?;
        let mut report = pn_avc::Report::default();
        self.shown(i, sample, &x, |out| {
            report = sets.decode(&nals, out, self.threads).map_err(wrong)?;
            let bad = !report.exact();
            if bad {
                logw!("media", "frame {i} of {}: {report:?}", self.t.path.display());
            }
            Ok(bad)
        })
    }
    /// A picture as the renderer takes it. `write` says whether it is damaged.
    fn shown(&self, i: i64, sample: u32, x: &pn_avc::Info, write: impl FnOnce(&mut pn_avc::Planes) -> Result<bool>) -> Result<(VideoFrame, Option<Fault>)> {
        let run = &self.t.runs[self.t.run_of(sample)];
        let code: &[u8; 4] = match (x.bits, x.chroma) {
            (8, 420) => b"420v",
            (8, _) => b"422v",
            (_, 420) => b"x420",
            _ => b"x422",
        };
        // (as large as the container says: it is what was shown to be there when the file was opened)
        let (w, h) = run.proto.coded;
        let mut pb = PixelBuffer::new(w, h, pn_gpu::fourcc(code))?;
        let bad = pb.map_write_all(|planes| {
            let [luma, chroma] = planes else { bail!("the buffer has other planes") };
            write(&mut pn_avc::Planes { width: w, height: h, luma_stride: luma.1, chroma_stride: chroma.1, luma: &mut *luma.0, chroma: &mut *chroma.0 })
        })??;
        let mut f = run.proto.frame(pb.freeze(), i, self.t.pts(i), self.t.dur(i))?;
        f.color.full_range = self.t.desc.tags.full_range;
        f.concealed = bad;
        Ok((f, bad.then_some(Fault::Damaged)))
    }
    /// A picture of H.264 that may need others: what lies between is decoded, from the nearest one that stands alone or from where a line is.
    fn moving(&self, i: i64) -> Result<(VideoFrame, Option<Fault>)> {
        // (pictures that nothing can be decoded for repeat the first one that can)
        let from = i.max(self.t.first_decodable()).min(self.t.frames() - 1);
        let sample = self.t.sample_of(from);
        // in an open group some are shown before the one that it begins with, and need the group before (`start_for` begins there)
        let leads = |n: u32, sync: u32| n > sync && self.t.samples[n as usize].pts < self.t.samples[sync as usize].pts;
        let start = self.t.start_for(sample);
        let mut g = self.lines.lock();
        let mut line = g.take(start, sample, || {
            let run = &self.t.runs[self.t.run_of(start)];
            let sets = sets(&run.bits, &[]).map_err(|e| anyhow!(MediaError::new(Fault::Damaged, format!("{}: {e}", self.t.path.display()))))?;
            Ok(Line::new(lines::Stream::Avc(pn_avc::Stream::new(sets)), start))
        })?;
        let mut failed = None;
        while line.next <= sample {
            let n = line.next;
            line.next += 1;
            let run = &self.t.runs[self.t.run_of(n)];
            let s = &self.t.samples[n as usize];
            if s.sync {
                (line.sync, line.before, line.bad) = (n, line.bad, false);
            }
            // (what needs a group that this line did not see is not kept: whoever asks for it begins earlier)
            let lead = leads(n, line.sync);
            let unseen = lead && line.sync == line.from && line.from > 0;
            let lines::Stream::Avc(stream) = &mut line.stream else { bail!("a line of another codec") };
            let done = self.t.read(s).and_then(|d| {
                let nals = units(&run.bits, d.bytes());
                stream.decode(&nals, run.proto.coded, self.threads).map_err(|e| anyhow!(MediaError::new(Fault::Damaged, format!("frame {i} of {}: {e}", self.t.path.display()))))
            });
            match done {
                Ok(_) if unseen => {}
                Err(_) if unseen => {}
                Ok(p) => {
                    if !p.report.exact() {
                        logw!("media", "sample {n} of {}: {:?}", self.t.path.display(), p.report);
                        line.bad = true;
                    }
                    let bad = line.bad || lead && line.before;
                    line.keep(n, lines::Picture::Avc(p), bad);
                }
                Err(e) => {
                    line.bad = true;
                    if n == sample {
                        failed = Some(e);
                    }
                }
            }
        }
        let shown = match line.kept.iter().find(|k| k.0 == sample) {
            Some((_, lines::Picture::Avc(p), bad)) => self.shown(i, sample, &p.info(), |out| p.write(out).map(|()| *bad).map_err(|e| anyhow!(MediaError::new(Fault::Damaged, format!("frame {i} of {}: {e}", self.t.path.display()))))),
            _ => Err(failed.unwrap_or_else(|| anyhow!(MediaError::new(Fault::Damaged, format!("frame {i} of {} is not there", self.t.path.display()))))),
        };
        g.put(line);
        self.lines.count(&mut g);
        shown
    }
    /// A picture of AV1 or VP9 that Pounce decodes. Pictures are shown in the order of their samples.
    fn coded(&self, i: i64) -> Result<(VideoFrame, Option<Fault>)> {
        let from = i.max(self.t.first_decodable()).min(self.t.frames() - 1);
        let sample = self.t.sample_of(from);
        let run = &self.t.runs[self.t.run_of(sample)];
        let start = self.t.start_for(sample);
        let end = self.t.samples.len() as u32;
        let picture = {
            let mut g = self.lines.lock();
            let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
            let mut line = g.take(start, sample, || Ok(Line::new(lines::Stream::Soft(soft::Stream::new(&run.codec, run.proto.coded, threads, run.bits.sets.first().map(Vec::as_slice))?), start)))?;
            let Line { stream: lines::Stream::Soft(stream), next, kept, from: began, .. } = &mut line else { bail!("a line of another codec") };
            // one that is gone on from is being played: what comes next is under way while this one is finished
            let ahead = if *next == *began && stream.drains() { 0 } else { stream.ahead() };
            while !kept.iter().any(|k| k.0 == sample) {
                // (a decoder that is not to be drained gives a picture when enough others are under way; damage may keep them from being it)
                let more = match stream.drains() {
                    true => *next < end.min(sample + ahead),
                    false => *next < end.min(sample + BEHIND) && stream.has_under_way(sample),
                };
                if *next <= sample || more {
                    let n = *next;
                    *next += 1;
                    // (QuickTime Animation of several sample descriptions: the colours of each)
                    if self.t.runs.len() > 1 {
                        if let Err(e) = stream.describe(self.t.runs[self.t.run_of(n)].bits.sets.first().map(Vec::as_slice)) {
                            logw!("media", "sample {n} of {}: {e:#}", self.t.path.display());
                        }
                    }
                    match self.t.read(&self.t.samples[n as usize]) {
                        Ok(d) => {
                            if let Err(e) = stream.feed(n, d.bytes()) {
                                logw!("media", "sample {n} of {}: {e:#}", self.t.path.display());
                            }
                        }
                        Err(e) => {
                            logw!("media", "sample {n} of {}: {e:#}", self.t.path.display());
                            stream.lost = stream.lost.max(Some(n));
                        }
                    }
                } else if !stream.drains() && *next < end || !stream.drain() {
                    break;
                }
                let lost = stream.lost;
                for (n, p) in stream.came_out() {
                    // a picture is whole again from the next one on that stands alone
                    let bad = lost.is_some_and(|l| l < n && l >= self.t.sync_at(n));
                    if kept.len() >= lines::KEPT {
                        kept.pop_front();
                    }
                    kept.push_back((n, lines::Picture::Soft(p), bad));
                }
            }
            let picture = line.kept.iter().find(|k| k.0 == sample).and_then(|k| Some((k.1.soft()?, k.2)));
            g.put(line);
            self.lines.count(&mut g);
            picture
        };
        let Some((mut p, bad)) = picture else {
            bail!(MediaError::new(Fault::Damaged, format!("frame {i} of {} is not there", self.t.path.display())))
        };
        // (luma and colours have the range that the container says)
        p.full = if p.rgb { p.full } else { self.t.desc.tags.full_range };
        let mut f = run.proto.frame(p.write(self.threads)?, i, self.t.pts(i), self.t.dur(i))?;
        // (an odd size lies in an even one)
        let (w, h) = (p.width as f32, p.height as f32);
        f.crop[2] = f.crop[2].min(w - f.crop[0]);
        f.crop[3] = f.crop[3].min(h - f.crop[1]);
        if p.rgb {
            f.color.matrix = 0;
        }
        f.color.full_range = if p.rgb { true } else { self.t.desc.tags.full_range };
        f.color.siting = p.siting;
        // (the file says whether colours are multiplied with it: QuickTime's graphics modes)
        f.color.premultiplied = p.alpha && self.t.desc.premultiplied;
        f.concealed = bad;
        Ok((f, bad.then_some(Fault::Damaged)))
    }
    /// Motion JPEG: both fields, line by line.
    fn paired(&self, i: i64, sample: u32, d: &[u8]) -> Result<(VideoFrame, Option<Fault>)> {
        let wrong = |e: &str| anyhow!(MediaError::new(Fault::Damaged, format!("frame {i} of {}: {e}", self.t.path.display())));
        let x = jpegs::fields(d).ok_or_else(|| wrong("there are no two fields"))?;
        let run = &self.t.runs[self.t.run_of(sample)];
        let (w, h) = run.proto.coded;
        if x.size.0 != w || x.size.1 as u64 * 2 < h as u64 {
            return Err(wrong("its fields have another size"));
        }
        let [a, b] = x.parts.map(|r| &d[r]);
        let (a, b) = std::thread::scope(|s| {
            let a = s.spawn(|| image::jpeg(a));
            let b = image::jpeg(b);
            (a.join().unwrap_or_else(|_| Err(anyhow!("there are no two fields"))), b)
        });
        let (a, b) = (a.map_err(|e| wrong(&format!("{e:#}")))?, b.map_err(|e| wrong(&format!("{e:#}")))?);
        // (what is stored first comes first)
        let lower = x.lower.unwrap_or(!self.t.desc.top_field_first);
        let (upper, under) = if lower { (b, a) } else { (a, b) };
        if [&upper, &under].iter().any(|p| (p.width(), p.height()) != x.size || p.format() != pn_gpu::fourcc(b"BGRA")) {
            return Err(wrong("its fields have another size"));
        }
        let mut pb = PixelBuffer::new(w, h, pn_gpu::fourcc(b"BGRA"))?;
        pb.map_write(0, |p, row| -> Result<()> {
            for (from, first) in [(&upper, 0), (&under, 1)] {
                from.map_read(0, |s, r| {
                    for (to, line) in p.chunks_mut(row).take(h as usize).skip(first).step_by(2).zip(s.chunks(r)) {
                        to[..w as usize * 4].copy_from_slice(&line[..w as usize * 4]);
                    }
                })?;
            }
            Ok(())
        })??;
        Ok((run.proto.frame(pb.freeze(), i, self.t.pts(i), self.t.dur(i))?, None))
    }
    /// A picture of CineForm.
    fn cineform(&self, i: i64, sample: u32, d: &[u8]) -> Result<(VideoFrame, Option<Fault>)> {
        let fault = |e: &pn_cineform::Error| if matches!(e, pn_cineform::Error::Unsupported(_)) { Fault::Decoder } else { Fault::Damaged };
        let wrong = |e: pn_cineform::Error| anyhow!(MediaError::new(fault(&e), format!("frame {i} of {}: {e}", self.t.path.display())));
        // a group holds two pictures; its second sample only stands for the second one
        let group = if pn_cineform::is_second(d) { sample.checked_sub(1) } else { Some(sample) };
        let kept = self.second.lock().take_if(|(g, _)| pn_cineform::is_second(d) && Some(*g) == group);
        let p = match kept {
            Some((_, p)) => p,
            None => {
                let at = group.context("the second picture of a group is the first sample")?;
                let g = if at == sample { None } else { Some(self.t.read(&self.t.samples[at as usize])?) };
                let mut both = pn_cineform::decode_group(g.as_ref().map_or(d, |g| g.bytes()), self.half, self.threads).map_err(wrong)?;
                let second = (both.len() == 2).then(|| both.pop()).flatten();
                match (at == sample, second) {
                    (true, s) => {
                        if let Some(s) = s {
                            *self.second.lock() = Some((at, s));
                        }
                        both.swap_remove(0)
                    }
                    (false, Some(s)) => s,
                    (false, None) => return Err(wrong(pn_cineform::Error::Damaged("the sample before the second picture of a group is no group"))),
                }
            }
        };
        let pb = super::cineform::buffer(&p, self.threads)?;
        let run = &self.t.runs[self.t.run_of(sample)];
        let mut f = run.proto.frame(pb.freeze(), i, self.t.pts(i), self.t.dur(i))?;
        if p.kind == pn_cineform::Kind::Yuv422 {
            f.color.full_range = self.t.desc.tags.full_range;
        }
        Ok((f, None))
    }
    /// An uncompressed picture.
    fn plain(&self, kind: &plain::Kind, i: i64, sample: u32, d: &[u8]) -> Result<(VideoFrame, Option<Fault>)> {
        let run = &self.t.runs[self.t.run_of(sample)];
        let (w, h) = run.proto.coded;
        let pb = kind.picture(d, w, h, self.t.desc.tags.full_range).map_err(|e| anyhow!(MediaError::new(Fault::Damaged, format!("frame {i} of {}: {e:#}", self.t.path.display()))))?;
        let mut f = run.proto.frame(pb.freeze(), i, self.t.pts(i), self.t.dur(i))?;
        if kind.format() != b"BGRA" {
            f.color.full_range = self.t.desc.tags.full_range;
        }
        Ok((f, None))
    }
}
impl Pictures for Intra {
    fn info(&self) -> &VideoStream {
        &self.t.info
    }
    fn count(&self) -> i64 {
        self.t.frames()
    }
    fn at(&self, t: Time) -> i64 {
        self.t.index.at(t).map_or(0, |i| i as i64)
    }
    fn pts(&self, i: i64) -> Time {
        self.t.pts(i)
    }
    fn unchanged(&self) -> Result<()> {
        self.t.file.unchanged()
    }
    fn decode(&self, i: i64) -> Result<(VideoFrame, Option<Fault>)> {
        let sample = self.t.sample_of(i);
        if self.t.own && self.t.soft {
            return self.coded(i);
        }
        if self.t.own && !self.t.intra() {
            return self.moving(i);
        }
        let d = self.t.read(&self.t.samples[sample as usize])?;
        if self.t.own {
            return self.avc(i, sample, d.bytes());
        }
        if let Some(kind) = &self.t.plain_kind {
            return self.plain(kind, i, sample, d.bytes());
        }
        if self.t.paired {
            return self.paired(i, sample, d.bytes());
        }
        if !pn_cineform::is_second(d.bytes()) {
            self.sized(i, sample, d.bytes())?;
        }
        if j2k(&self.t) {
            return super::j2c::frame(&self.t, i, sample, d.bytes(), self.half as u8);
        }
        if halves(&self.t) {
            return self.cineform(i, sample, d.bytes());
        }
        // (what is not read is whole all the same)
        let fault = |e: &pn_dnx::Error| if matches!(e, pn_dnx::Error::Unsupported(_) | pn_dnx::Error::UnknownCid(_)) { Fault::Decoder } else { Fault::Damaged };
        let wrong = |e: pn_dnx::Error| anyhow!(MediaError::new(fault(&e), format!("frame {i} of {}: {e}", self.t.path.display())));
        let x = pn_dnx::info(d.bytes()).map_err(wrong)?;
        let code: &[u8; 4] = match (x.chroma, x.bits) {
            (pn_dnx::Chroma::C420, 8) => b"420v",
            (pn_dnx::Chroma::C420, _) => b"x420",
            (pn_dnx::Chroma::C422, 8) => b"422v",
            (pn_dnx::Chroma::C422, _) => b"sv22",
            (_, 8) => b"444v",
            _ => b"sv44",
        };
        let (rgb, alpha) = (x.chroma == pn_dnx::Chroma::Rgb444, self.t.desc.alpha);
        let (pb, report) = if rgb {
            self.rgb(&x, alpha, |out, alpha| match alpha {
                Some(a) => pn_dnx::decode_with_alpha(d.bytes(), out, a, self.threads).map_err(wrong),
                None => pn_dnx::decode(d.bytes(), out, self.threads).map_err(wrong),
            })?
        } else if alpha {
            dnx_alpha::picture(d.bytes(), &x, self.t.desc.tags.full_range, self.threads, wrong)?
        } else {
            let mut pb = PixelBuffer::new(x.width, x.height, pn_gpu::fourcc(code))?;
            let report = pb.map_write_all(|planes| {
                let [luma, chroma] = planes else { bail!("the buffer has other planes") };
                let mut out = pn_dnx::Planes { luma_stride: luma.1, chroma_stride: chroma.1, luma: &mut *luma.0, chroma: &mut *chroma.0 };
                pn_dnx::decode(d.bytes(), &mut out, self.threads).map_err(wrong)
            })??;
            (pb, report)
        };
        let bad = !report.rows.is_empty();
        if bad {
            logw!("media", "frame {i} of {}: {} rows are damaged", self.t.path.display(), report.rows.len());
        }
        let run = &self.t.runs[self.t.run_of(sample)];
        let mut f = run.proto.frame(pb.freeze(), i, self.t.pts(i), self.t.dur(i))?;
        f.color.full_range = rgb || self.t.desc.tags.full_range;
        if rgb {
            f.color.matrix = 0
        }
        if alpha {
            f.color.premultiplied = x.premultiplied || self.t.desc.premultiplied;
        }
        f.concealed = bad;
        Ok((f, bad.then_some(Fault::Damaged)))
    }
}
