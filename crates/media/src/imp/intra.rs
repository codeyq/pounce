//! Movies whose pictures stand alone and that Pounce decodes itself: DNxHD and DNxHR, where the system has no decoder for them. Pictures are decoded
//! several at a time, and each by several threads, as `stills` does with photographs.
use super::stills::Pictures;
use super::track::VTrack;
use super::decoders;
use crate::*;
use std::sync::OnceLock;

/// Is a track for this decoder? An installed decoder goes first: it may use the hardware.
pub fn handles(t: &VTrack) -> bool {
    static SYSTEM: OnceLock<bool> = OnceLock::new();
    t.runs.iter().all(|r| r.codec == "dnxhd") && !*SYSTEM.get_or_init(decoders::system_has_dnx)
}
pub struct Intra {
    t: VTrack,
    threads: usize,
}
impl Intra {
    pub fn new(t: VTrack) -> Intra {
        let n = std::thread::available_parallelism().map_or(4, |n| n.get());
        // four pictures at a time
        Intra { t, threads: (n / 3).clamp(1, 8) }
    }
    /// A picture in RGB (green where luma would be, blue and red where the colours would): what the file calls black and white is 0 and 1. Codes are exact;
    /// those of a file that leaves room beyond black and white keep it, as half floats.
    fn rgb<T>(&self, x: &pn_dnx::Info, decode: impl FnOnce(&mut pn_dnx::Planes) -> Result<T>) -> Result<(NewPixelBuffer, T)> {
        let (w, h) = (x.width as usize, x.height as usize);
        let (mut g, mut br) = (vec![0u8; w * h * 2], vec![0u8; w * h * 4]);
        let r = decode(&mut pn_dnx::Planes { luma_stride: w * 2, chroma_stride: w * 4, luma: &mut g, chroma: &mut br })?;
        let (full, max, shift) = (self.t.desc.tags.full_range, (1u32 << x.bits) - 1, 16 - x.bits as u32);
        let step = (1u32 << (x.bits - 8)) as f32;
        let table: Vec<u16> = (0..=max)
            .map(|c| if full { ((c * 65535 + max / 2) / max) as u16 } else { half::f16::from_f32((c as f32 - 16.0 * step) / (219.0 * step)).to_bits() })
            .collect();
        let one = if full { u16::MAX } else { half::f16::ONE.to_bits() };
        let mut pb = PixelBuffer::new(x.width, x.height, pn_gpu::fourcc(if full { b"l64r" } else { b"RGhA" }))?;
        let rows = h.div_ceil(self.threads.max(1));
        let (g, br, table) = (&g, &br, &table);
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
                                px[6..].copy_from_slice(&one.to_le_bytes());
                            }
                        }
                    });
                }
            })
        })?;
        Ok((pb, r))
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
        let d = self.t.read(&self.t.samples[sample as usize])?;
        let wrong = |e: pn_dnx::Error| anyhow!(MediaError::new(Fault::Damaged, format!("frame {i} of {}: {e}", self.t.path.display())));
        let x = pn_dnx::info(d.bytes()).map_err(wrong)?;
        let code: &[u8; 4] = match (x.chroma, x.bits) {
            (pn_dnx::Chroma::C422, 8) => b"422v",
            (pn_dnx::Chroma::C422, _) => b"sv22",
            (_, 8) => b"444v",
            _ => b"sv44",
        };
        let rgb = x.chroma == pn_dnx::Chroma::Rgb444;
        let (pb, report) = if rgb {
            self.rgb(&x, |out| pn_dnx::decode(d.bytes(), out, self.threads).map_err(wrong))?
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
        f.concealed = bad;
        Ok((f, bad.then_some(Fault::Damaged)))
    }
}
