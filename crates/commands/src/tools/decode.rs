//! How the file of a media item is read, as parameters of the item (`pn_model::Decode`): alpha, pixel aspect, image sequences, parts of a file,
//! development of camera RAW, what a recording of sound is. The same table serves media_set, param_set and the inspector.
use super::*;
use pn_model::around::Around;
use pn_model::decode::{Deinterlace, Demosaic, Develop, FieldOrder};
use pn_model::params::{num, parse_value};
use pn_model::schemas::{ch, f, int, on, txt};

const ALPHAS: &[&str] = &["auto", "ignore", "straight", "premultiplied"];
/// "auto": the gamut of the space.
const GAMUTS: &[&str] = &["auto", "davinci_wide", "rec2020", "p3_d65", "sgamut3cine", "ap1", "ap0"];
const SPACES: &[&str] = &["intermediate", "nlog", "slog3", "acescct", "linear"];
const LENS: &[&str] = &["auto", "on", "off"];
const SIZES: &[&str] = &["full", "half", "quarter"];
const DEMOSAICS: &[&str] = &["auto", "fast", "fine"];
/// Who develops a movie of a sensor: Pounce, by the settings raw_*, or the RAW processor of macOS for its format, by settings of its own.
const PROCESSORS: &[&str] = &["pounce", "system"];
const TURNS: &[&str] = &["0", "90", "180", "270"];
const METHODS: &[&str] = &["adaptive", "linear", "blend", "off"];
const ORDERS: &[&str] = &["auto", "progressive", "top", "bottom"];
/// 2:3 and 2:3:3:2, by the frame that begins.
const PULLS: &[&str] = &["off", "2:3 +0", "2:3 +1", "2:3 +2", "2:3 +3", "2:3 +4", "2:3:3:2 +0", "2:3:3:2 +1", "2:3:3:2 +2", "2:3:3:2 +3", "2:3:3:2 +4"];

pub const ALPHA: ParamDef = ch("alpha", "Alpha", "Alpha 通道", ALPHAS, 0, "decode");
/// 0 = what the file says.
pub const ASPECT: ParamDef = f("pixel_aspect", "Pixel aspect", "像素宽高比", 0., [0., 4.], [0., 2.], "×", "decode");
/// Degrees clockwise, on top of how the file is turned.
pub const TURN: ParamDef = ch("rotation", "Rotation", "旋转", TURNS, 0, "decode");
/// Empty = what the file says.
pub const START: ParamDef = txt("start_timecode", "Start timecode", "起始时间码", "decode");
pub const RATE: ParamDef = txt("sequence_rate", "Frame rate of the sequence", "序列帧率", "decode");
/// Empty = as it was recorded.
pub const CONFORM: ParamDef = txt("conform_rate", "Plays at", "播放帧率", "decode");
pub const PART: ParamDef = int("part", "Layer or page", "图层或页", 0., [0., 9999.], "decode");
pub const LONG_SIDE: ParamDef = int("long_side", "Vector resolution", "矢量分辨率", 0., [0., 16384.], "decode");
pub const SPACE: ParamDef = ch("raw_space", "RAW develops into", "RAW 输出空间", SPACES, 0, "raw");
pub const GAMUT: ParamDef = ch("raw_gamut", "RAW gamut", "RAW 色域", GAMUTS, 0, "raw");
pub const EXPOSURE: ParamDef = f("raw_exposure", "RAW exposure", "RAW 曝光", 0., [-5., 5.], [-3., 3.], "stops", "raw");
/// 0 = as shot.
pub const ISO: ParamDef = int("raw_iso", "RAW ISO", "RAW ISO", 0., [0., 819_200.], "raw");
pub const KELVIN: ParamDef = f("raw_temperature", "RAW temperature", "RAW 色温", 0., [0., 50_000.], [2000., 12_000.], "K", "raw");
pub const TINT: ParamDef = f("raw_tint", "RAW tint", "RAW 色调", 0., [-150., 150.], [-50., 50.], "", "raw");
pub const HIGHLIGHTS: ParamDef = on("raw_highlights", "Recover highlights", "恢复高光", true, "raw");
/// -1 = as the camera's profile asks for.
pub const NOISE: ParamDef = f("raw_noise", "RAW noise reduction", "RAW 降噪", -1., [-1., 100.], [-1., 100.], "%", "raw");
pub const SHARPNESS: ParamDef = f("raw_sharpness", "RAW sharpening", "RAW 锐化", -1., [-1., 100.], [-1., 100.], "%", "raw");
pub const LENS_FIX: ParamDef = ch("raw_lens", "Lens corrections", "镜头校正", LENS, 0, "raw");
pub const SIZE: ParamDef = ch("raw_size", "RAW decode size", "RAW 解码尺寸", SIZES, 0, "raw");
/// Of movies of a sensor.
pub const DEMOSAIC: ParamDef = ch("raw_demosaic", "RAW demosaic", "RAW 去马赛克", DEMOSAICS, 0, "raw");
/// Of a medium alone: what the decoder gives is another picture.
pub const PROCESSOR: ParamDef = ch("raw_processor", "RAW developed by", "RAW 显影方式", PROCESSORS, 0, "raw");
pub const METHOD: ParamDef = ch("deinterlace", "Deinterlace", "去隔行", METHODS, 0, "decode");
pub const ORDER: ParamDef = ch("field_order", "Field order", "场序", ORDERS, 0, "decode");
/// Film in the fields of 29.97, taken out again; "detect" looks for it.
pub const PULL: ParamDef = ch("pulldown", "3:2 pulldown", "3:2 下拉", PULLS, 0, "decode");
/// What the picture shows of everything around.
pub const PROJECTION: ParamDef = ch("projection", "Projection", "投影方式", pn_model::around::Around::NAMES, 0, "decode");
/// Of a fisheye: degrees that its circle sees across.
pub const FISHEYE_FOV: ParamDef = f("fisheye_fov", "Fisheye field of view", "鱼眼视角", 180., [60., 360.], [150., 220.], "°", "decode");
/// What its sound is, where the file does not say it: a sound field of AmbiX, FuMa or N3D. (Shown with its sound: the section Decode is of
/// pictures, and a file of sound alone has none.)
pub const FIELD: ParamDef = ch("sound_field", "Sound field", "声场", pn_model::SoundField::NAMES, 0, "audio");
static ALL: [ParamDef; 27] = [ALPHA, ASPECT, TURN, START, RATE, CONFORM, METHOD, ORDER, PULL, PART, LONG_SIDE, PROJECTION, FISHEYE_FOV, FIELD, PROCESSOR, SPACE, GAMUT, EXPOSURE, ISO, KELVIN, TINT, HIGHLIGHTS, NOISE, SHARPNESS, LENS_FIX, SIZE, DEMOSAIC];

pub fn ids() -> Vec<&'static str> {
    ALL.iter().map(|d| d.id).collect()
}
/// "raw": {"temperature": ..} and "attributes": {"par": ..} say the same as the flat names.
pub fn long_name<'a>(group: &str, k: &'a str) -> std::borrow::Cow<'a, str> {
    match (group, k) {
        (_, "par") => "pixel_aspect".into(),
        (_, "start_tc") => "start_timecode".into(),
        ("raw", k) if !k.starts_with("raw_") => format!("raw_{k}").into(),
        _ => k.into(),
    }
}
/// Development of camera RAW: what a project, a medium and a clip can have.
pub const RAW: [ParamDef; 12] = [SPACE, GAMUT, EXPOSURE, ISO, KELVIN, TINT, HIGHLIGHTS, NOISE, SHARPNESS, LENS_FIX, SIZE, DEMOSAIC];
/// A setting of Pounce's development, which a project, a medium and a clip can have (`raw_processor` is of a medium alone).
pub fn is_raw(id: &str) -> bool {
    id.starts_with("raw_") && id != PROCESSOR.id
}
pub fn is(id: &str) -> bool {
    id == "par" || ALL.iter().any(|d| d.id == id)
}
/// A speed that clips can have.
fn edit_speed(s: f64) -> bool {
    (pn_model::edit::SPEED_MIN..=pn_model::edit::SPEED_MAX).contains(&s)
}
fn raw(m: &MediaItem) -> bool {
    m.is_raw_photo()
}
fn kind(m: &MediaItem) -> &str {
    m.info.video.first().map_or("", |v| v.fourcc.as_str())
}
/// The choice of `ALPHA` with this number.
pub fn alpha(n: f32) -> AlphaMode {
    [AlphaMode::Auto, AlphaMode::Ignore, AlphaMode::Straight, AlphaMode::Premultiplied][(n as usize).min(3)]
}
/// What a property needs to apply, in words; None when it applies.
fn lacks(m: &MediaItem, id: &str) -> Option<&'static str> {
    let v = m.info.video.first();
    if is_raw(id) && m.decode.raw.processor == pn_model::decode::RawProcessor::System {
        return Some("the RAW processor of macOS develops it, by settings of its own (raw_processor)");
    }
    let (ok, words) = match id {
        // whether HEVC carries one is known when it is decoded
        "alpha" => (v.is_some_and(|v| v.alpha || v.codec == "hevc" || v.codec.starts_with("prores_4444")), "its pictures have no alpha channel"),
        "pixel_aspect" | "rotation" | "projection" | "fisheye_fov" => (v.is_some(), "it has no picture"),
        "sound_field" => (m.info.audio.iter().any(|a| matches!(a.channels, 4 | 9 | 16)), "it has no sound of 4, 9 or 16 channels, which a sound field of order 1, 2 or 3 has"),
        "start_timecode" => (m.tc_rate().is_some(), "nothing says how many frames its seconds have"),
        "sequence_rate" => (m.info.container == "image_sequence", "it is no image sequence"),
        "conform_rate" => (v.is_some_and(|v| v.rate.num > 0) && !m.info.is_still() && m.info.container != "image_sequence", "it has no rate of its own"),
        // (a choice that was made before stays to be taken back)
        "pulldown" if m.decode.pulldown == 0 && v.is_some_and(|v| v.rate.num > 0 && !(29.9..30.1).contains(&v.rate.fps())) => {
            (false, "film was spread over the fields of 29.97 frames a second, and it has another rate")
        }
        "deinterlace" | "field_order" | "pulldown" => (v.is_some_and(|v| v.rate.num > 0 && !v.raw) && !m.info.is_still() && m.info.container != "image_sequence", "its pictures are no fields"),
        "part" => (matches!(kind(m), "PSD" | "PDF" | "OpenEXR") || m.info.meta.contains_key("layers"), "it has no layers or pages"),
        "long_side" => (matches!(kind(m), "PDF" | "SVG"), "it is no vector graphic"),
        "raw_lens" if raw(m) => (m.info.meta.get("raw.lens").is_none_or(|l| l != "no"), "this version of macOS has no lens corrections for the file that could be switched"),
        "raw_demosaic" => (m.is_raw_movie(), "it is no movie of a sensor (ProRes RAW, CinemaDNG)"),
        "raw_processor" => (v.is_some_and(|v| v.raw && v.codec.starts_with("prores_raw")), "it is no movie of a sensor that macOS decodes (ProRes RAW)"),
        "raw_space" | "raw_gamut" | "raw_exposure" | "raw_iso" | "raw_temperature" | "raw_tint" | "raw_highlights" => (m.is_raw(), "it is no camera RAW"),
        _ => (raw(m), "it is no camera RAW photograph"),
    };
    (!ok).then_some(words)
}
fn timecode(m: &MediaItem) -> String {
    m.info.start_tc.map_or(String::new(), |t| m.tc_rate().unwrap_or_default().timecode(t, m.info.drop_frame))
}
/// The first timecode that the file says, whatever was chosen; "" = none.
pub fn file_timecode(m: &MediaItem) -> String {
    let mut n = m.clone();
    if n.decode.start_tc.is_some() {
        n.set_start_tc(None)
    }
    timecode(&n)
}
/// None: the property does not exist, or does not apply to this item.
pub fn get(m: &MediaItem, id: &str) -> Option<Value> {
    let d = ALL.iter().find(|d| d.id == id)?;
    if lacks(m, id).is_some() {
        return None;
    }
    if is_raw(id) {
        return developed(&m.decode.raw, id);
    }
    let c = &m.decode;
    let pick = |i: usize| d.choices.get(i).map(|c| json!(c));
    Some(match id {
        "alpha" => pick(c.alpha as usize)?,
        "pixel_aspect" => num(c.par as f32 / 1e4),
        "rotation" => pick((c.turn / 90 % 4) as usize)?,
        "start_timecode" => json!(timecode(m)),
        "sequence_rate" => json!(c.rate.map_or(String::new(), |r| r.to_string())),
        "conform_rate" => json!(c.conform.map_or(String::new(), |r| r.to_string())),
        "deinterlace" => pick(c.deinterlace as usize)?,
        "field_order" => pick(c.field_order as usize)?,
        "pulldown" => pick(c.pulldown as usize)?,
        "part" => num(c.part as f32),
        "long_side" => num(c.long_side as f32),
        "projection" => pick(c.around as usize)?,
        "fisheye_fov" => num(if c.fisheye_fov == 0 { 180.0 } else { c.fisheye_fov as f32 / 10.0 }),
        "sound_field" => pick(c.field as usize)?,
        "raw_processor" => pick(c.raw.processor as usize)?,
        _ => return None,
    })
}
/// A setting of development.
pub fn developed(r: &Develop, id: &str) -> Option<Value> {
    let d = RAW.iter().find(|d| d.id == id)?;
    let pick = |i: usize| d.choices.get(i).map(|c| json!(c));
    let auto = |v: Option<u8>| num(v.map_or(-1.0, |v| v as f32));
    Some(match id {
        "raw_space" => pick(r.space as usize)?,
        "raw_gamut" => pick(r.gamut as usize)?,
        "raw_exposure" => num(r.exposure as f32 / 100.0),
        "raw_iso" => num(r.iso as f32),
        "raw_temperature" => num(r.kelvin as f32),
        "raw_tint" => num(r.tint as f32 / 10.0),
        "raw_highlights" => json!(!r.clip_highlights),
        "raw_noise" => auto(r.noise),
        "raw_sharpness" => auto(r.sharpness),
        "raw_lens" => pick(match r.lens {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        })?,
        "raw_demosaic" => pick(r.demosaic as usize)?,
        _ => pick((r.reduce.max(1).trailing_zeros() as usize).min(2))?,
    })
}
/// Sets a property from its value as the schema reads it.
pub fn set(m: &mut MediaItem, id: &str, x: [f32; 4], text: &str) -> Result<()> {
    if let Some(why) = lacks(m, id) {
        bail!("'{}' has no {id}: {why}", m.name)
    }
    let n = x[0];
    if is_raw(id) {
        let shot = |k: &str| m.info.meta.get(k).and_then(|t| t.parse::<f32>().ok());
        ensure!(id != "raw_iso" || n == 0.0 || shot("iso").is_some_and(|i| i >= 1.0), "'{}' does not say what ISO it was shot with; raw_exposure is in stops", m.name);
        let mut r = m.decode.raw;
        develop(&mut r, id, n, shot("raw.kelvin"), shot("raw.tint"))?;
        m.decode.raw = r;
        // (one that is known for longer may be read in another space than this says)
        if matches!(id, "raw_space" | "raw_gamut") || m.is_raw_photo() {
            m.set_raw_space();
        }
        return Ok(());
    }
    match id {
        "alpha" => m.decode.alpha = alpha(n),
        "pixel_aspect" => {
            ensure!(n == 0.0 || (0.1..=4.0).contains(&n), "pixel_aspect must be 0 (as the file says) or from 0.1 to 4, not {n}");
            // 4/3 and the like are meant exactly
            let exact = [(4.0 / 3.0, 13_333), (5.0 / 3.0, 16_667), (16.0 / 9.0, 17_778)].iter().find(|(v, _)| (v - n as f64).abs() < 4e-3 && (n as f64 * 100.0).round() == (v * 100.0f64).round());
            let par = exact.map_or((n as f64 * 1e4).round() as u32, |e| e.1);
            let own = match m.info.video.first().filter(|_| m.decode.par == 0).map(|v| v.par) {
                Some(p) => {
                    m.info.meta.insert("pixel_aspect".into(), format!("{p}"));
                    p
                }
                None => m.info.meta.get("pixel_aspect").and_then(|p| p.parse().ok()).unwrap_or(1.0),
            };
            m.decode.par = par;
            m.set_aspect(own);
        }
        "rotation" => m.set_turn(n as u16 * 90),
        "start_timecode" => {
            let (t, rate) = (text.trim(), m.tc_rate().unwrap_or_default());
            if t.is_empty() || t == file_timecode(m) {
                m.set_start_tc(None)
            } else {
                let f = crate::args::label(t, rate).filter(|f| *f >= 0 && t.split([':', ';']).count() == 4);
                let f = f.with_context(|| format!("there is no timecode {t} at {rate}; start_timecode is hh:mm:ss:ff, or \"\" for what the file says"))?;
                m.set_start_tc(Some((f, t.contains(';'))))
            }
        }
        "sequence_rate" => {
            let rate = if text.trim().is_empty() {
                None
            } else {
                let r = FrameRate::parse(text).filter(|r| (0.1..=1000.0).contains(&r.fps()));
                Some(r.with_context(|| format!("'{text}' is not a frame rate; use 24, 23.976 or 60000/1001"))?)
            };
            m.decode.rate = rate;
            // what the files say, when they can be asked
            let own = || pn_engine::import::facts_as(m, std::path::Path::new(&m.path), m.pictures().at_rate(None)).ok()?.video.first().map(|v| v.rate);
            let rate = rate.or_else(own).unwrap_or(FrameRate::new(24, 1));
            m.set_run_rate(rate);
        }
        "conform_rate" => {
            let rate = match text.trim() {
                "" | "native" => None,
                t => Some(FrameRate::parse(t).filter(|r| (1.0..=1000.0).contains(&r.fps())).with_context(|| format!("'{text}' is not a frame rate; use 24, 23.976, 60000/1001, or native"))?),
            };
            let was = std::mem::replace(&mut m.decode.conform, rate);
            if !(edit_speed(m.pace())) {
                m.decode.conform = was;
                bail!("'{}' cannot be played at {text}: that is more than 100 times slower or faster than it was recorded", m.name)
            }
        }
        "deinterlace" => m.decode.deinterlace = [Deinterlace::Adaptive, Deinterlace::Linear, Deinterlace::Blend, Deinterlace::Off][n as usize],
        "field_order" => m.decode.field_order = [FieldOrder::Auto, FieldOrder::Progressive, FieldOrder::Top, FieldOrder::Bottom][n as usize],
        "pulldown" => {
            let r = m.info.video.first().map_or(0.0, |v| v.rate.fps());
            ensure!(n == 0.0 || (29.9..30.1).contains(&r), "'{}' has {r:.2} frames a second: film was spread over the fields of 29.97", m.name);
            m.decode.pulldown = n as u8
        }
        "part" | "long_side" => {
            if id == "part" { m.decode.part = n as u16 } else { m.decode.long_side = n as u16 }
            if id == "part" {
                // layers are as large as the picture, pages need not be
                m.info = pn_engine::import::facts(m, std::path::Path::new(&m.path))?;
            }
        }
        "projection" => m.decode.around = [Around::Auto, Around::Flat, Around::Equirect, Around::HalfEquirect, Around::Fisheye][(n as usize).min(4)],
        "fisheye_fov" => m.decode.fisheye_fov = if (n - 180.0).abs() < 0.05 { 0 } else { (n * 10.0).round() as u16 },
        "sound_field" => m.decode.field = pn_model::SoundField::ALL[(n as usize).min(3)],
        "raw_processor" => processor(m, n >= 0.5)?,
        _ => bail!("'{id}' cannot be set"),
    }
    Ok(())
}
/// Develops a movie of a sensor by the RAW processor of macOS for its format, or by Pounce again. Its colour space is the one that the processor says.
fn processor(m: &mut MediaItem, system: bool) -> Result<()> {
    use pn_model::decode::RawProcessor;
    if !system {
        m.decode.raw.processor = RawProcessor::Pounce;
        m.set_raw_space();
        return Ok(());
    }
    let fourcc = m.info.video.first().map_or(String::new(), |v| v.fourcc.clone());
    match pn_media::processor_of_codec(&fourcc).0 {
        "off" => bail!("the RAW processor of a media extension for '{}' is switched off: switch it on in System Settings, General, Login Items & Extensions, and open Pounce again", m.name),
        "none" => bail!("'{}' has no RAW processor on this Mac: the media extension of its camera's maker brings one, installed with the maker's application; until then Pounce develops it", m.name),
        _ => {}
    }
    let p = pn_media::processing(std::path::Path::new(&m.path)).with_context(|| format!("'{}' is not developed by the RAW processor of macOS", m.name))?;
    m.decode.raw.processor = RawProcessor::System;
    (m.info.color_space, m.info.color_reason) = (p.space, p.space_reason);
    Ok(())
}
/// Sets a setting of development; `kelvin`, `tint`: as it was shot, where that is known.
pub fn develop(r: &mut Develop, id: &str, n: f32, kelvin: Option<f32>, tint: Option<f32>) -> Result<()> {
    let percent = |n: f32| (n >= 0.0).then_some(n.round() as u8);
    match id {
        "raw_space" => r.space = [RawSpace::Intermediate, RawSpace::Nlog, RawSpace::Slog3, RawSpace::Acescct, RawSpace::Linear][n as usize],
        "raw_gamut" => r.gamut = pn_model::decode::RawGamut::ALL[n as usize],
        "raw_exposure" => r.exposure = (n * 100.0).round() as i16,
        "raw_iso" => r.iso = n.round() as u32,
        "raw_temperature" => {
            ensure!(n == 0.0 || (2000.0..=50_000.0).contains(&n), "raw_temperature must be 0 (as shot) or from 2000 to 50000 K, not {n}");
            // the tint of the camera stays until another one is chosen
            if r.kelvin == 0 && n > 0.0 && r.tint == 0 {
                r.tint = tint.map_or(0, |t| (t * 10.0).round().clamp(-1500.0, 1500.0) as i16);
            }
            if n == 0.0 {
                r.tint = 0
            }
            r.kelvin = n.round() as u16
        }
        "raw_tint" => {
            if r.kelvin == 0 && n == 0.0 {
                // as it was shot
                r.tint = 0;
                return Ok(());
            }
            if r.kelvin == 0 {
                r.kelvin = kelvin.filter(|k| (2000.0..=50_000.0).contains(k)).unwrap_or(5500.0) as u16;
            }
            r.tint = (n * 10.0).round() as i16
        }
        "raw_highlights" => r.clip_highlights = n < 0.5,
        "raw_noise" => r.noise = percent(n),
        "raw_sharpness" => r.sharpness = percent(n),
        "raw_lens" => r.lens = [None, Some(true), Some(false)][n as usize],
        "raw_size" => r.reduce = [0, 2, 4][n as usize],
        "raw_demosaic" => r.demosaic = [Demosaic::Auto, Demosaic::Fast, Demosaic::Fine][n as usize],
        _ => bail!("'{id}' cannot be set"),
    }
    // whole per cents and kelvins, hundredths of stops, tenths of tint
    if let Some(is) = developed(r, id).and_then(|v| v.as_f64()).filter(|v| (v - n as f64).abs() > 1e-4 && !matches!(id, "raw_highlights")) {
        crate::value::warn(format!("{id}: {n} is kept as {is}"))
    }
    Ok(())
}
/// How a project develops what has nothing of its own; what was as the project says goes along.
pub fn set_of_project(p: &mut Project, id: &str, n: f32) -> Result<()> {
    let was = p.raw;
    develop(&mut p.raw, id, n, None, None)?;
    let now = p.raw;
    // (a DNG of 0.4 that keeps how it was developed then goes along too, and keeps that)
    let follow: Vec<Id> = p.media.values().filter(|m| m.is_raw() && Develop { curve_out: false, ..m.decode.raw } == was).map(|m| m.id).collect();
    for i in follow {
        let m = p.media_mut(i)?;
        m.decode.raw = Develop { curve_out: m.decode.raw.curve_out, ..now };
        if was.space_id() != now.space_id() || m.is_raw_photo() {
            m.set_raw_space();
        }
    }
    Ok(())
}
/// Where "detect" stands for a pulldown: what each recording has, found before anything is changed.
pub fn pulldowns(p: &Project, a: &crate::args::Args, ids: &[Id]) -> Result<std::collections::HashMap<Id, String>> {
    let mut out = std::collections::HashMap::new();
    let v = a.get("values");
    let asks = |x: Option<&Value>| x.and_then(|x| x.get("pulldown")).and_then(Value::as_str) == Some("detect");
    if !asks(v) && !asks(v.and_then(|v| v.get("attributes"))) {
        return Ok(out);
    }
    for m in ids.iter().filter_map(|i| p.media.get(i)) {
        if let Some(why) = lacks(m, "pulldown") {
            bail!("'{}' has no pulldown: {why}", m.name)
        }
        let s = m.info.video.first().context("no picture")?;
        let top = match m.decode.field_order {
            FieldOrder::Bottom => false,
            FieldOrder::Top => true,
            _ => !s.interlaced || s.top_field_first,
        };
        let found = pn_media::find_pulldown(std::path::Path::new(&m.path), 0, top, m.source())?;
        let found = found.with_context(|| format!("no 3:2 pulldown was found in '{}': no fields repeat every five frames, it changes, or too little moves; pulldown can be set as {}", m.name, PULLS[1..].join(", ")))?;
        out.insert(m.id, PULLS[found.number() as usize].to_string());
    }
    Ok(out)
}
/// Values with what was found in place of "detect".
pub fn with_pulldown(v: &serde_json::Map<String, Value>, found: &str) -> serde_json::Map<String, Value> {
    let mut v = v.clone();
    let mut put = |o: &mut serde_json::Map<String, Value>| {
        if let Some(x) = o.get_mut("pulldown").filter(|x| x.as_str() == Some("detect")) {
            *x = json!(found)
        }
    };
    put(&mut v);
    if let Some(Value::Object(o)) = v.get_mut("attributes") {
        put(o)
    }
    v
}
/// A rotation is written as the degrees it is, not as the place in the list of choices.
pub fn degrees(id: &str, v: &Value) -> Value {
    if id == "rotation" && v.as_i64().is_some_and(|n| TURNS.contains(&n.to_string().as_str())) { json!(v.to_string()) } else { v.clone() }
}
/// Sets a property from JSON; null = its default.
pub fn set_json(m: &mut MediaItem, id: &str, v: &Value) -> Result<()> {
    let id = if id == "par" { "pixel_aspect" } else { id };
    let d = ALL.iter().find(|d| d.id == id).with_context(|| format!("unknown property '{id}'. Valid: {}", ids().join(", ")))?;
    if matches!(d.id, "sequence_rate" | "start_timecode" | "conform_rate") {
        let t = match v {
            Value::Null => String::new(),
            Value::String(t) => t.clone(),
            Value::Number(n) if d.id != "start_timecode" => n.to_string(),
            v => bail!("{id} is a text, not {v}"),
        };
        return set(m, id, [0.0; 4], &t);
    }
    let x = if v.is_null() { d.def } else { parse_value(d, &degrees(id, v))? };
    ensure!(x[0] >= d.min && x[0] <= d.max, "{id} must be from {} to {}, not {v}", d.min, d.max);
    set(m, id, x, "")
}
