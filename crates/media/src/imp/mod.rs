//! Implementation behind the contract in lib.rs.
mod adapted;
mod animated;
mod as_light;
mod audio;
mod avf;
mod avi;
mod avif;
mod cache;
mod cadence;
mod cdng;
mod cf;
mod cineform;
mod cineon;
mod convert;
mod dav1d;
mod decoders;
mod dnx_alpha;
mod dnxuc;
mod dpx;
mod exec;
mod exr;
mod crypto;
mod exr_read;
mod format;
mod gain;
mod icc;
mod inks;
pub mod ident;
pub mod immersive;
mod image;
mod intra;
mod j2c;
mod j2c_enc;
mod j2c_gpu;
mod lines;
mod lottie;
mod jpegs;
mod light;
pub(crate) mod layers;
mod movie;
mod mpeg2;
mod nal;
mod pages;
pub use pages::Pages;
pub use avi::UNREAD;
mod plain;
pub(crate) mod processors;
mod quick;
pub mod power;
mod raw;
mod runs;
mod soft;
mod source;
mod stamp;
mod stills;
pub mod still_camera;
mod tga;
mod thumb;
mod track;
mod vector;
mod vt;
mod wait;
mod ways;
mod write;
pub mod live {
    pub use super::write::live::{Aac, Avc, OnUnit, annex_b};
    pub use super::format::frame_of;
    pub use super::write::soft_enc::Live as Vp9;
}
pub mod eye;

use crate::*;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::{OnceLock, Weak};
use track::FileId;

pub fn probe_as(p: &Path, d: &Decode) -> Result<MediaInfo> {
    let mut m = probed(p, d)?;
    mpeg2::told(p, &mut m);
    Ok(m)
}
fn probed(p: &Path, d: &Decode) -> Result<MediaInfo> {
    // from now on it is known when the file is touched
    let _ = ident::stamp(p);
    if let Some(a) = crate::adapters::of(p) {
        return adapted::probe(&*a, p);
    }
    if stills::is_image(p) {
        return stills::probe(p, d).with_context(|| format!("importing {}", p.display()));
    }
    if !source::foreign(&pn_demux::Reader::open(p)?, p) {
        if let Ok(mut m) = pn_demux::probe(p) {
            audio::scenes(p, &mut m);
            return Ok(m);
        }
    }
    let empty = |e| match crate::adapters::slot_of(p) {
        // (it is there, and nothing here knows it)
        Some(s) if p.is_file() => anyhow!(MediaError::new(Fault::Decoder, s.missing(file_name(&p.to_string_lossy())))),
        _ => e,
    };
    source::info(p).or_else(|e| audio::probe(p).map_err(|_| e)).map_err(empty)
}
pub fn pictures_of(p: &Path, d: &Decode) -> Result<Vec<std::path::PathBuf>> {
    if !stills::is_image(p) {
        return Ok(vec![p.to_path_buf()]);
    }
    Ok(stills::files(p, d)?.list)
}
pub fn files_of(p: &Path, d: &Decode) -> Result<Vec<std::path::PathBuf>> {
    if !stills::is_image(p) {
        return Ok(vec![p.to_path_buf()]);
    }
    let mut v = stills::files(p, d)?.list;
    v.dedup();
    Ok(v)
}
#[derive(Clone, PartialEq, Eq, Hash)]
struct VideoKey {
    file: FileId,
    stream: u32,
    opts: OpenOptions,
}
type Slots<T> = HashMap<VideoKey, Arc<Mutex<Weak<T>>>>;
#[derive(Default)]
struct Registry {
    movies: Slots<movie::Movie>,
    stills: Slots<stills::Stills>,
    /// Movies that are decoded picture by picture, without the system.
    intra: Slots<stills::Stills>,
    /// The same by a decoder that somebody added.
    adapted: Slots<stills::Stills>,
    /// Stable cache ids: a source reopened while its file is unchanged finds its frames again.
    ids: HashMap<VideoKey, u32>,
}
fn registry() -> &'static Mutex<Registry> {
    static R: OnceLock<Mutex<Registry>> = OnceLock::new();
    R.get_or_init(Default::default)
}
/// The live source for a key, or a new one. The lock of the slot is held while opening, so that concurrent opens of one file parse it once.
fn shared<T>(slots: impl Fn(&mut Registry) -> &mut Slots<T>, key: VideoKey, open: impl FnOnce(u32) -> Result<T>) -> Result<Arc<T>> {
    let (slot, id) = {
        let mut r = registry().lock();
        let s = slots(&mut r);
        s.retain(|_, v| Arc::strong_count(v) > 1 || v.try_lock().is_none_or(|w| w.strong_count() > 0));
        let slot = s.entry(key.clone()).or_default().clone();
        let n = r.ids.len() as u32 + 1;
        (slot, *r.ids.entry(key).or_insert(n))
    };
    let mut g = slot.lock();
    if let Some(m) = g.upgrade() {
        return Ok(m);
    }
    let _p = perf::scope("media.open_video");
    let m = Arc::new(open(id)?);
    *g = Arc::downgrade(&m);
    Ok(m)
}
fn open_movie(path: &Path, stream: u32, o: OpenOptions) -> Result<Arc<movie::Movie>> {
    let mut tries = 0;
    loop {
        // (who develops what a sensor saw makes another source: the system's RAW processor gives pictures)
        let raw = pn_model::Develop { processor: o.decode.raw.processor, ..Default::default() };
        let key = VideoKey { file: FileId::of(path)?, stream, opts: OpenOptions { decode: Decode { eye: o.decode.eye, raw, ..Decode::default() }, view: View::default(), ..o } };
        let m = shared(|r| &mut r.movies, key.clone(), |id| {
            let t = track::VTrack::open(path, stream)?;
            let p = processors::of_runs(&t, raw.processor).map_err(|e| MediaError::new(Fault::Decoder, format!("{}: {e:#}", path.display())))?;
            Ok(movie::Movie::processed(id, t, o, p))
        })?;
        tries += 1;
        // what was opened is what it is called (not where somebody writes all the time)
        if tries == 3 || FileId::of(path).is_ok_and(|f| f == key.file) {
            return Ok(m);
        }
    }
}
pub fn open_video(path: &Path, stream: u32, o: OpenOptions) -> Result<Arc<dyn VideoSource>> {
    if let Some(a) = crate::adapters::of(path) {
        ensure!(stream == 0, "{} has no video stream {stream}", path.display());
        let file = FileId::of(path)?;
        let key = VideoKey { file: file.clone(), stream, opts: OpenOptions::default() };
        return Ok(shared(|r| &mut r.adapted, key, |id| Ok(stills::Stills::of(id, Box::new(adapted::Adapted::open(a, path, file)?))))?);
    }
    if stills::is_image(path) {
        return open_stills(path, stream, o);
    }
    let m = open_movie(path, stream, o)?;
    if intra::handles(m.track()) {
        // (CineForm and JPEG 2000 are decoded at half size where that is asked for: the last level of their wavelets is left out)
        return Ok(open_intra(path, stream, intra::halves(m.track()) && o.downscale >= 2)?);
    }
    Ok(m)
}
/// The source of a movie that Pounce decodes itself (`intra::handles`).
fn open_intra(path: &Path, stream: u32, half: bool) -> Result<Arc<stills::Stills>> {
    let opts = OpenOptions { downscale: if half { 2 } else { 0 }, ..OpenOptions::default() };
    let key = VideoKey { file: FileId::of(path)?, stream, opts };
    shared(|r| &mut r.intra, key, |id| Ok(stills::Stills::of(id, Box::new(intra::Intra::new(track::VTrack::open(path, stream)?, half)))))
}
fn open_stills(path: &Path, stream: u32, o: OpenOptions) -> Result<Arc<dyn VideoSource>> {
    ensure!(stream == 0, "{} has no video stream {stream}", path.display());
    let decode = o.decode.source();
    let how = stills::meant(path, &decode)?;
    // (a picture of a sequence has the shape of the sequence)
    let view = if matches!(how, Pictures::Run { .. }) || !(vector::is_vector(path) || lottie::is_lottie(path)) { View::default() } else { o.view };
    let opts = OpenOptions { downscale: 0, decode: Decode { pictures: how, ..decode }, view };
    // a run of which one picture went, came or was made again is a different source; its identity is taken before its files are looked for
    let file = match how {
        Pictures::Run { first, frames, .. } => FileId::with(path, ident::stamp_run(path, first, frames)?),
        _ => FileId::of(path)?,
    };
    let f = stills::files_of(path, how)?;
    let key = VideoKey { file, stream, opts };
    Ok(shared(|r| &mut r.stills, key, |id| stills::Stills::open(id, path, how, f, &opts))?)
}
pub use audio::{conforming, forget as forget_audio};
pub use image::focal;
pub use jpegs::{cut as jpeg_cut, cut_file as jpeg_file_cut, cut_photo as photo_cut};
pub use light::{Dng, Light, MERGED, at_a_glance, dng, dng_to, light};
pub use lottie::{is_lottie, pictures as pictures_beside};
pub use vector::is_vector;
pub use crypto::{CryptoLayer, Cryptomatte, cryptomatte};
pub use exr_read::deep;
pub fn encode_deep(d: &pn_image::exr::Deep, packed: bool) -> Vec<u8> {
    pn_image::exr::write_deep(d, packed, &exr::zlib_always)
}
pub fn exr_zlib(v: &[u8]) -> Vec<u8> {
    exr::zlib_always(v)
}
/// The first picture of the image sequence that a path stands for, when it is none by itself.
pub fn first_of_run(path: &Path, how: Pictures) -> Option<std::path::PathBuf> {
    if !stills::is_image(path) {
        return None;
    }
    let how = Decode { pictures: how, ..Default::default() };
    stills::files(path, &how).ok()?.list.into_iter().next().filter(|p| p != path)
}
pub use stills::{is_film, is_image, new_beside, other_shapes};
pub fn picture_size(path: &Path) -> Option<(u32, u32)> {
    if let Some(s) = cdng::size(path) {
        return Some(s);
    }
    pn_gpu::autorelease(|| image::facts(path).ok().map(|x| (x.w, x.h)))
}
pub use movie::Work;
pub use wait::{Ticket, need};
pub use write::animation::{Animation, animation_size};
pub use write::dcp::{notes as dcp_notes, problem as dcp_problem};
pub use j2c::write as encode_j2c;
pub use write::mxf::{atom as atom_sound, frame_bytes as vc3_frame_bytes};
pub use write::closed::problem as captions_problem;
pub use write::imf::{findings as package_findings, problem as imf_problem};
pub use write::package::{Whole as WholeHls, problem as container_problem};
pub use write::sound as write_sound;
pub use write::encoder::level_problem;
pub use write::parallel::{Split, engines};
pub use write::text::same_language;
pub use write::held::{AHEAD, Held, held};
pub use write::patch;
pub use write::through::{Copyable, Packet};
pub use write::twice::{TwoPasses, simulate_two_passes, two_passes};
/// See `pn_media::release`.
pub fn release(under: &Path) -> Vec<std::path::PathBuf> {
    thumb::forget(under);
    let movies: Vec<Arc<movie::Movie>> = {
        let r = registry().lock();
        r.movies
            .iter()
            .filter(|(k, _)| k.file.path.starts_with(under))
            .filter_map(|(_, s)| s.try_lock().and_then(|w| w.upgrade()))
            .collect()
    };
    let mut busy: Vec<std::path::PathBuf> = movies.iter().filter(|m| m.release()).map(|m| m.path().to_path_buf()).collect();
    busy.extend(audio::release(under));
    busy.sort();
    busy.dedup();
    busy
}
pub fn warm_up() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        pn_base::sys::spawn("pn.media.warm", pn_base::sys::Qos::UserInitiated, || {
            pn_gpu::autorelease(vt::warm_up);
            if let Err(e) = convert::warm_up() {
                loge!("media", "{e:#}")
            }
        });
    });
}
pub fn open_audio(p: &Path, stream: u32, rate: u32) -> Result<Arc<dyn AudioAsset>> {
    audio::open(p, stream, rate)
}
pub fn thumbnail(path: &Path, stream: u32, t: Time, max_w: u32, max_h: u32, exact: bool, d: &Decode) -> Result<(u32, u32, Vec<u8>)> {
    thumb::thumbnail(path, stream, t, max_w, max_h, exact, d)
}
pub fn key_frame_off(path: &Path, stream: u32, t: Time) -> Result<Time> {
    thumb::key_frame_off(path, stream, t)
}
pub use decoders::{decoder_extension, list as decoders};
pub use processors::processing;
pub use layers::list as layers;
pub use layers::kept as layers_kept;
pub fn develops(model: &str) -> bool {
    raw::supports(model)
}
pub use runs::{run_of, runs};
pub fn poster(path: &Path, stream: u32, t: Time, exact: bool) -> Result<FrameRef> {
    thumb::poster(path, stream, t, exact)
}
pub fn stored_image(data: &[u8], most: usize) -> Result<Image> {
    image::stored(data, most)
}
pub fn load_image(p: &Path) -> Result<Image> {
    image::load(p)
}
pub fn save_image(p: &Path, img: &Image, f: ImageFormat, quality: f32) -> Result<()> {
    image::save(p, img, f, quality)
}
pub fn encode_said(img: Image, f: ImageFormat, quality: f32, said: Option<&Said>, gain: Option<&Gain>) -> Result<Vec<u8>> {
    image::encode_said(img, f, quality, said, gain)
}
pub use avif::encode as encode_avif;
pub use gain::Gain;
pub use inks::{darkest, from_profile, paler, to_profile};
pub use image::{Bytes, Rows};
pub fn forget_engines() {
    raw::forget_all()
}
pub use raw::sparing;
pub fn preview(path: &Path, max: u32) -> Result<Image> {
    image::preview(path, max)
}
pub fn taken(path: &Path) -> Option<String> {
    image::taken(path)
}
pub fn is_raw_photo(path: &Path) -> bool {
    raw::is_raw(path)
}
pub fn small_preview(path: &Path, max: u32) -> Result<Image> {
    image::small_preview(path, max)
}
pub fn xmp(path: &Path) -> Result<Vec<u8>> {
    image::xmp(path)
}
pub fn orientation(path: &Path) -> Result<u8> {
    Ok(image::Source::open(path)?.orientation() as u8)
}
pub fn says(path: &Path) -> Result<std::collections::BTreeMap<String, String>> {
    image::says(path)
}
pub fn encode_image(img: &Image, f: ImageFormat, quality: f32) -> Result<Vec<u8>> {
    image::encode(img, f, quality)
}
pub use cadence::find as find_pulldown;
pub fn stamp_timecode(d: &mut Vec<u8>, f: ImageFormat, frame: i64, rate: FrameRate, drop: bool) {
    stamp::write(d, f, frame, rate, drop)
}
pub fn encode_image_with_alpha(img: &Image, f: ImageFormat, quality: f32) -> Result<Vec<u8>> {
    image::encode_as(img, f, quality, true)
}
pub fn encode_exr(img: &Image, alpha: bool, how: Exr) -> Result<Vec<u8>> {
    let _p = perf::scope("media.encode_image");
    exr::write(img, alpha || img.px.iter().any(|p| p[3] < 1.0), how)
}
pub fn icc_profile(id: &str) -> Option<Vec<u8>> {
    icc::profile(id)
}
pub fn zlib(d: &[u8]) -> Vec<u8> {
    exr::zlib_always(d)
}
pub fn create_writer(p: &Path, s: &WriterSettings) -> Result<Box<dyn MovieWriter>> {
    write::writer::create(p, s).with_context(|| format!("cannot create {}", p.display()))
}
pub fn write_wav(p: &Path, rate: u32, channels: u32, bits: u32, samples: &[f32]) -> Result<()> {
    write::wav::write(p, rate, channels, bits, samples)
}
pub fn cache_budget(bytes: u64) {
    cache::cache().set_budget(bytes)
}
/// The system has less memory left, or more.
pub fn cache_pressure(level: u8) {
    cache::cache().set_pressure(level)
}
pub fn cache_clear() {
    cache::cache().clear();
    raw::forget_all()
}
pub fn cache_stats() -> crate::cache::Stats {
    cache::cache().stats()
}
