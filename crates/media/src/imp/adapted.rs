//! Recordings of cameras that a decoder in a slot reads (`crate::adapters`): the mosaic of each frame, which the renderer develops.
use super::stills::Pictures;
use super::format;
use super::track::FileId;
use crate::adapters::{Adapter, Sensor};
use crate::*;

/// `MediaInfo::meta`: whose decoder it is.
pub const BY: &str = pn_model::decode::ADAPTER;
fn facts(a: &dyn Adapter, path: &Path) -> Result<Sensor> {
    let failed = |e: AnyError| anyhow!(MediaError::new(MediaError::of(&e).unwrap_or(Fault::Damaged), format!("{}: {}: {e:#}", path.display(), a.name())));
    let s = a.sensor(path).map_err(failed)?;
    s.check().map_err(failed)?;
    Ok(s)
}
fn stream(a: &dyn Adapter, s: &Sensor) -> VideoStream {
    VideoStream {
        codec: a.slot().id.into(),
        profile: a.slot().name.into(),
        width: s.width,
        height: s.height,
        coded_w: s.width,
        coded_h: s.height,
        par: 1.0,
        rate: s.rate,
        frames: s.frames,
        duration: s.rate.from_frame(s.frames),
        bit_depth: 16,
        chroma: 0,
        raw: true,
        intra_only: true,
        ..Default::default()
    }
}
pub fn probe(a: &dyn Adapter, path: &Path) -> Result<MediaInfo> {
    let s = facts(a, path)?;
    let id = FileId::of(path)?;
    let mut i = MediaInfo { container: "camera_raw".into(), duration: s.rate.from_frame(s.frames), file_size: id.size, mtime_ns: id.mtime_ns, fingerprint: pn_demux::fingerprint(&pn_demux::Reader::open(path)?), start_tc: s.start_tc, tc_rate: Some(s.rate), reel: s.reel.clone(), range_hint: 1, ..Default::default() };
    i.video.push(stream(a, &s));
    i.meta.insert(BY.into(), a.name().into());
    if s.iso > 0 {
        i.meta.insert("iso".into(), s.iso.to_string());
    }
    if !s.camera.is_empty() {
        i.meta.insert("model".into(), s.camera.clone());
    }
    Ok(i)
}
pub struct Adapted {
    by: Arc<dyn Adapter>,
    path: std::path::PathBuf,
    sensor: Sensor,
    info: VideoStream,
    file: FileId,
}
impl Adapted {
    pub fn open(by: Arc<dyn Adapter>, path: &Path, file: FileId) -> Result<Adapted> {
        let sensor = facts(&*by, path)?;
        let info = stream(&*by, &sensor);
        Ok(Adapted { by, path: path.into(), sensor, info, file })
    }
}
impl Pictures for Adapted {
    fn info(&self) -> &VideoStream {
        &self.info
    }
    fn count(&self) -> i64 {
        self.sensor.frames
    }
    fn at(&self, t: Time) -> i64 {
        self.sensor.rate.to_frame(t).clamp(0, self.sensor.frames - 1)
    }
    fn pts(&self, i: i64) -> Time {
        self.sensor.rate.from_frame(i)
    }
    fn decode(&self, i: i64) -> Result<(VideoFrame, Option<Fault>)> {
        let s = &self.sensor;
        let (w, h) = (s.width as usize, s.height as usize);
        let mut px = vec![0u16; w * h];
        let failed = |e: AnyError| anyhow!(MediaError::new(MediaError::of(&e).unwrap_or(Fault::Damaged), format!("frame {i} of {}: {}: {e:#}", self.path.display(), self.by.name())));
        self.by.frame(&self.path, i, &mut px).map_err(failed)?;
        self.unchanged()?;
        let mut pb = PixelBuffer::new(s.width, s.height, u32::from_be_bytes(*b"bp16"))?;
        pb.map_write(0, |to, row| {
            for (line, from) in to.chunks_mut(row).zip(px.chunks(w)) {
                for (d, v) in line.as_chunks_mut::<2>().0.iter_mut().zip(from) {
                    *d = v.to_le_bytes()
                }
            }
        })?;
        let pb = pb.freeze();
        let planes = format::planes(&pb)?;
        let level = |v: u16| v as f32 / 65535.0;
        let color = FrameColor { matrix: 0, full_range: true, siting: 1, raw_gain: s.gain, raw_matrix: s.matrix, raw_levels: s.levels.map(level), raw_kelvin: s.kelvin, ..Default::default() };
        let (pts, dur) = (self.pts(i), s.rate.frame_dur());
        Ok((VideoFrame { index: i, pts, dur, crop: [0.0, 0.0, s.width as f32, s.height as f32], layout: Layout::Bayer { pattern: s.pattern }, color, planes, pb, concealed: false }, None))
    }
    fn unchanged(&self) -> Result<()> {
        ensure!(FileId::of(&self.path)? == self.file, MediaError::new(Fault::Unreadable, format!("{} was exchanged or changed since it was opened", self.path.display())));
        Ok(())
    }
}
