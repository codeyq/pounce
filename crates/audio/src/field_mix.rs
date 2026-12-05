//! The sound fields of a timeline mixed into one (aud-ambisonics): AmbiX of order 1 to 3 (ACN, SN3D, as Nachbar, Zotter, Deleflie & Sontacchi 2011
//! define it), written into a CAF file whose channel layout says so (Apple, Core Audio Format Specification 1.0: `desc`, `chan`, `data`;
//! kAudioChannelLayoutTag_HOA_ACN_SN3D, 190 << 16 | channels), or decoded for loudspeakers with height (5.1.4, 7.1.4) into a WAV.
//!
//! Fields are decoded where they are read (`sound_field`), and the mixer has pairs of channels, not 16 of a field: a field mix is made by the same
//! mixer once for every pair of AmbiX channels (`RenderOpts::field`), each recording of a field giving that pair as it is, turned as its clip says,
//! with the volume, fades and effects of its clip, track, buses and main output. Its tracks and buses are of two channels for it, without pan or
//! width (they have no meaning on a field), and without the gate, compressor and limiter of their strips, which would treat the pairs unlike each
//! other. Clips that are put into the field (`placed`) are in it where they are; they are one sound up to there, which is made as it is everywhere else
//! (a timeline inside that is put into the field keeps its pans and its dynamics). Other sound is not in it; `left_out` says how much.
use crate::offline::OfflineMix;
use crate::{Assets, RenderOpts, field, field_bus, plan};
use pn_base::{Context, Id, Result, Taken, Time, bail, ensure};
use pn_model::schemas::{self, ta};
use pn_model::{ChannelFormat, ClipKind, Project, Sequence};
use std::io::{Seek, SeekFrom, Write};
use std::sync::Arc;

/// What a field mix is delivered as.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Out {
    /// AmbiX of an order 1 to 3.
    Ambix(usize),
    /// Decoded for 5.1.4 (L R C LFE Ls Rs Ltf Rtf Ltr Rtr) of this order.
    Surround514(usize),
    /// Decoded for 7.1.4 (L R C LFE Lss Rss Lrs Rrs Ltf Rtf Ltr Rtr).
    Surround714(usize),
}
impl Out {
    pub fn order(self) -> usize {
        match self {
            Out::Ambix(n) | Out::Surround514(n) | Out::Surround714(n) => n,
        }
    }
    pub fn channels(self) -> usize {
        match self {
            Out::Ambix(n) => field::channels(n),
            Out::Surround514(_) => 10,
            Out::Surround714(_) => 12,
        }
    }
    fn layout(self) -> Option<field::Layout> {
        match self {
            Out::Ambix(_) => None,
            Out::Surround514(_) => Some(field::Layout::surround_5_1_4()),
            Out::Surround714(_) => Some(field::Layout::surround_7_1_4()),
        }
    }
}
/// A timeline as a field mix hears it: tracks and buses of two channels without pan, width and dynamics, and a main output of two. What goes into a bus
/// that is a field is in it, ahead where it says nothing else.
pub fn as_heard(p: &Project, s: &Sequence) -> Sequence {
    let mut q = s.clone();
    q.main_format = ChannelFormat::Stereo;
    let plain = |p: &mut pn_model::ParamSet| {
        let sch = schemas::track_audio();
        for (i, v) in [(ta::PAN, 0.0), (ta::WIDTH, 100.0)] {
            let id = sch.defs[i].id;
            p.clear_keys(sch, id, Time::ZERO);
            let _ = p.set(sch, id, [v, 0.0, 0.0, 0.0], None);
        }
        for id in ["gate_on", "comp_on", "lim_on"] {
            p.clear_keys(sch, id, Time::ZERO);
            let _ = p.set(sch, id, [0.0; 4], None);
        }
    };
    for t in &mut q.audio {
        let t = Arc::make_mut(t);
        if field_bus::into_field(s, t.id) {
            t.clips.iter_mut().for_each(|c| field_bus::ahead(p, c));
        }
        // (a mono track makes one channel of a clip, wherever that is put)
        if t.feed.format != ChannelFormat::Mono {
            t.feed.format = ChannelFormat::Stereo
        }
        plain(&mut t.audio);
        for c in &mut t.clips {
            let c = Arc::make_mut(c);
            let sch = schemas::clip_audio();
            c.audio.clear_keys(sch, "pan", Time::ZERO);
            let _ = c.audio.set(sch, "pan", [0.0; 4], None);
        }
    }
    for b in &mut q.buses {
        let b = Arc::make_mut(b);
        b.feed.format = ChannelFormat::Stereo;
        plain(&mut b.audio);
    }
    plain(&mut q.master);
    q
}
/// Clips of sound of a timeline that are in its field mix, and those that are not: recordings of fields and what is put into the field are, also those of
/// the timelines inside.
pub fn heard(p: &Project, s: &Sequence) -> (usize, usize) {
    fn of(p: &Project, s: &Sequence, angle: Option<u32>, depth: u8) -> (usize, usize) {
        let tracks = s.audio.iter().enumerate().filter(|(i, t)| angle.map_or(!t.muted, |a| a as usize == *i));
        let clips = tracks.flat_map(|(_, t)| t.clips.iter().map(move |c| (field_bus::into_field(s, t.id), c))).filter(|c| c.1.enabled);
        clips.fold((0, 0), |(a, b), (field, c)| {
            let inside = match c.kind {
                _ if field || plan::put_into_field(p, c) || plan::recorded_field(p, c) => (1, 0),
                ClipKind::Compound | ClipKind::Multicam if depth < crate::engine::MAX_DEPTH => {
                    let angle = (c.kind == ClipKind::Multicam).then_some(c.angle);
                    p.seq(c.sequence).map(|q| of(p, q, angle, depth + 1)).filter(|x| x.0 > 0).unwrap_or((0, 1))
                }
                _ => (0, 1),
            };
            (a + inside.0, b + inside.1)
        })
    }
    of(p, s, None, 0)
}
/// Clips of sound of a timeline that are not in its field mix.
pub fn left_out(p: &Project, s: &Sequence) -> usize {
    heard(p, s).1
}
/// The timelines of a project as a field mix hears them. What lies in a timeline that is put into the field as a whole is heard as it is everywhere else:
/// that clip plays another copy of it, which is not changed.
fn all_as_heard(p: &Project, s: &Sequence) -> (Arc<Project>, Arc<Sequence>) {
    let nested = |c: &pn_model::Clip| matches!(c.kind, ClipKind::Compound | ClipKind::Multicam);
    let whole = |c: &pn_model::Clip| nested(c) && plan::put_into_field(p, c);
    let mut heard: Vec<Sequence> = p.sequences.values().filter(|q| q.id != s.id).map(|q| as_heard(p, q)).chain([as_heard(p, s)]).collect();
    let mut out = p.clone();
    if heard.iter().any(|q| q.audio.iter().flat_map(|t| &t.clips).any(|c| whole(c))) {
        let copies: Vec<(Id, Id)> = p.sequences.keys().map(|id| (*id, out.new_id())).collect();
        let goes = |q: &mut Sequence, which: &dyn Fn(&pn_model::Clip) -> bool| {
            for t in q.audio.iter_mut().filter(|t| t.clips.iter().any(|c| which(c))) {
                for c in Arc::make_mut(t).clips.iter_mut().filter(|c| which(c)) {
                    let to = copies.iter().find(|x| x.0 == c.sequence).map_or(c.sequence, |x| x.1);
                    Arc::make_mut(c).sequence = to
                }
            }
        };
        for (id, copy) in &copies {
            let mut q = Sequence { id: *copy, ..(*p.sequences[id]).clone() };
            goes(&mut q, &nested);
            out.sequences.insert(*copy, Arc::new(q));
        }
        heard.iter_mut().for_each(|q| goes(q, &whole));
    }
    heard.into_iter().for_each(|q| drop(out.sequences.insert(q.id, Arc::new(q))));
    let q = out.sequences[&s.id].clone();
    (Arc::new(out), q)
}
/// The decoder of a layout with height, made once (it is refined numerically, which takes a moment).
fn decoder(out: Out) -> Arc<Vec<f64>> {
    static MADE: parking_lot::Mutex<Vec<(Out, Arc<Vec<f64>>)>> = parking_lot::Mutex::new(Vec::new());
    let mut m = MADE.lock();
    if let Some(d) = m.iter().find(|x| x.0 == out) {
        return d.1.clone();
    }
    let d = Arc::new(out.layout().map_or(vec![], |l| field::decoder(out.order(), &l)));
    m.push((out, d.clone()));
    d
}
/// A field mix being made: one render of the mixer for each pair of AmbiX channels.
pub struct FieldMix {
    out: Out,
    renders: Vec<OfflineMix>,
    decoder: Option<(Arc<Vec<f64>>, usize)>,
    pair: Vec<f32>,
    field: Vec<f32>,
}
impl FieldMix {
    pub fn new(p: &Arc<Project>, s: &Arc<Sequence>, rate: u32, out: Out, assets: Arc<dyn Assets>) -> Result<FieldMix> {
        let order = out.order();
        ensure!((1..=field::MAX_ORDER).contains(&order), "a field mix is of order 1, 2 or 3, not {order}");
        let (proj, q) = all_as_heard(p, s);
        let renders = (0..field::channels(order).div_ceil(2))
            .map(|k| {
                OfflineMix::new(&proj, &q, rate, assets.clone())
                    .with_opts(RenderOpts { field: Some((order as u8, k as u8)), ..RenderOpts::offline() })
            })
            .collect();
        let decoder = out.layout().map(|l| (decoder(out), l.len()));
        Ok(FieldMix { out, renders, decoder, pair: vec![], field: vec![] })
    }
    pub fn channels(&self) -> usize {
        self.out.channels()
    }
    /// Once this is true, `render` does not wait for media any more and fails.
    pub fn stop_with(&mut self, stop: Arc<std::sync::atomic::AtomicBool>) {
        self.renders.iter_mut().for_each(|r| r.stop_with(stop.clone()))
    }
    /// Interleaved frames of all its channels from sample `start` of the timeline.
    pub fn render(&mut self, start: i64, out: &mut [f32]) -> Result<()> {
        let n = out.len() / self.channels();
        let c = field::channels(self.out.order());
        self.pair.resize(2 * n, 0.0);
        self.field.resize(c * n, 0.0);
        for (k, r) in self.renders.iter_mut().enumerate() {
            r.render(start, &mut self.pair)?;
            for i in 0..n {
                for o in 0..2 {
                    if 2 * k + o < c {
                        self.field[i * c + 2 * k + o] = self.pair[2 * i + o];
                    }
                }
            }
        }
        match &self.decoder {
            None => out.copy_from_slice(&self.field[..c * n]),
            Some((d, speakers)) => {
                for i in 0..n {
                    let x = &self.field[i * c..(i + 1) * c];
                    for s in 0..*speakers {
                        out[i * speakers + s] = d[s * c..(s + 1) * c].iter().zip(x).map(|(g, v)| g * *v as f64).sum::<f64>() as f32;
                    }
                }
            }
        }
        Ok(())
    }
}
/// The layout tag of Core Audio for AmbiX of so many channels (CoreAudioBaseTypes.h, kAudioChannelLayoutTag_HOA_ACN_SN3D).
pub fn ambix_tag(channels: usize) -> u32 {
    190 << 16 | channels as u32
}
/// A CAF file of linear PCM, little-endian (Core Audio Format Specification 1.0: the file header, then `desc`, `chan` and `data`, whose size is
/// written when it is finished).
pub struct CafWriter {
    f: std::io::BufWriter<pn_base::Output>,
    path: std::path::PathBuf,
    bits: u32,
    channels: u32,
    data_at: u64,
    bytes: u64,
}
impl CafWriter {
    /// `bits`: 16 or 24 (integers) or 32 (float); `tag`: the channel layout (0: none is written).
    /// The file appears when it is finished, as `taken` says; one that is dropped before leaves nothing.
    pub fn create(path: &std::path::Path, rate: u32, channels: u32, bits: u32, tag: u32, taken: Taken) -> Result<CafWriter> {
        ensure!(matches!(bits, 16 | 24 | 32), "a CAF file is written with 16, 24 or 32 bits, not {bits}");
        let mut f = std::io::BufWriter::new(pn_base::Output::create(path, taken)?);
        let mut h = Vec::with_capacity(128);
        h.extend_from_slice(b"caff");
        h.extend_from_slice(&1u16.to_be_bytes());
        h.extend_from_slice(&0u16.to_be_bytes());
        let chunk = |h: &mut Vec<u8>, t: &[u8; 4], n: i64| {
            h.extend_from_slice(t);
            h.extend_from_slice(&n.to_be_bytes());
        };
        chunk(&mut h, b"desc", 32);
        h.extend_from_slice(&(rate as f64).to_be_bytes());
        h.extend_from_slice(b"lpcm");
        // kCAFLinearPCMFormatFlagIsFloat = 1, kCAFLinearPCMFormatFlagIsLittleEndian = 2
        h.extend_from_slice(&(if bits == 32 { 3u32 } else { 2 }).to_be_bytes());
        h.extend_from_slice(&(channels * bits / 8).to_be_bytes());
        h.extend_from_slice(&1u32.to_be_bytes());
        h.extend_from_slice(&channels.to_be_bytes());
        h.extend_from_slice(&bits.to_be_bytes());
        if tag != 0 {
            chunk(&mut h, b"chan", 12);
            h.extend_from_slice(&tag.to_be_bytes());
            h.extend_from_slice(&0u32.to_be_bytes());
            h.extend_from_slice(&0u32.to_be_bytes());
        }
        // -1 until it is finished: up to the end of the file
        chunk(&mut h, b"data", -1);
        let data_at = h.len() as u64 - 8;
        // the edit count
        h.extend_from_slice(&0u32.to_be_bytes());
        f.write_all(&h)?;
        Ok(CafWriter { f, path: path.to_path_buf(), bits, channels, data_at, bytes: 0 })
    }
    /// Interleaved frames.
    pub fn write(&mut self, x: &[f32]) -> Result<()> {
        ensure!(x.len().is_multiple_of(self.channels as usize), "{} channels need whole frames", self.channels);
        let mut b = Vec::with_capacity(x.len() * self.bits as usize / 8);
        for v in x {
            match self.bits {
                32 => b.extend_from_slice(&v.to_le_bytes()),
                24 => b.extend_from_slice(&((v.clamp(-1.0, 1.0) as f64 * 8_388_607.0).round() as i32).to_le_bytes()[..3]),
                _ => b.extend_from_slice(&((v.clamp(-1.0, 1.0) as f64 * 32_767.0).round() as i16).to_le_bytes()),
            }
        }
        self.bytes += b.len() as u64;
        self.f.write_all(&b)?;
        Ok(())
    }
    pub fn finish(mut self) -> Result<std::path::PathBuf> {
        self.f.flush()?;
        let mut f = self.f.into_inner().map_err(|e| e.into_error())?;
        f.seek(SeekFrom::Start(self.data_at))?;
        f.write_all(&((self.bytes + 4) as i64).to_be_bytes())?;
        f.commit().with_context(|| format!("cannot write {}", self.path.display()))
    }
}
/// Speaker positions of WAVE_FORMAT_EXTENSIBLE (Microsoft, KSAUDIO_CHANNEL_CONFIG: FL FR FC LFE BL BR FLC FRC BC SL SR TC TFL TFC TFR TBL TBC TBR
/// from bit 0) of the layouts with height, and the order of the mixer's channels in the file: L R C LFE Ls Rs and the four above for 5.1.4 (Ls Rs
/// as SL SR, as 5.1 is written); 7.1.4 with the rear ones before the sides.
pub fn wav_order(out: Out) -> (&'static [usize], u32) {
    match out {
        Out::Surround514(_) => (&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9], 0x60f | 0x1000 | 0x4000 | 0x8000 | 0x20000),
        Out::Surround714(_) => (&[0, 1, 2, 3, 6, 7, 4, 5, 8, 9, 10, 11], 0x63f | 0x1000 | 0x4000 | 0x8000 | 0x20000),
        Out::Ambix(n) => (&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15][..field::channels(n)], 0),
    }
}
/// Writes the field mix of a range of a timeline (samples of `rate`) into a file: AmbiX as CAF, a layout with height as WAV, whole or not at all
/// (`taken`: what becomes of a file that is there). `told`: how far it has come, false stops it.
pub fn write(
    path: &std::path::Path,
    p: &Arc<Project>,
    s: &Arc<Sequence>,
    rate: u32,
    range: (i64, i64),
    out: Out,
    assets: Arc<dyn Assets>,
    taken: Taken,
    told: &mut dyn FnMut(f64) -> bool,
) -> Result<std::path::PathBuf> {
    let mut m = FieldMix::new(p, s, rate, out, assets)?;
    let c = m.channels();
    let (order, mask) = wav_order(out);
    enum W {
        Caf(CafWriter),
        Wav(crate::offline::WavWriter),
    }
    let mut w = match out {
        Out::Ambix(_) => W::Caf(CafWriter::create(path, rate, c as u32, 32, ambix_tag(c), taken)?),
        _ => W::Wav(crate::offline::WavWriter::masked(path, rate, c as u32, 32, taken, mask, order)?),
    };
    let mut at = range.0;
    let mut buf = vec![];
    while at < range.1 {
        let n = (range.1 - at).min(rate as i64 / 4) as usize;
        buf.resize(n * c, 0.0);
        m.render(at, &mut buf)?;
        match &mut w {
            W::Caf(f) => f.write(&buf)?,
            W::Wav(f) => f.write(&buf)?,
        }
        at += n as i64;
        if !told((at - range.0) as f64 / (range.1 - range.0).max(1) as f64) {
            bail!("cancelled");
        }
    }
    match w {
        W::Caf(f) => f.finish(),
        W::Wav(f) => Ok(f.finish()?.1),
    }
}
