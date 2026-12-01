//! Camera-original metadata: Sony NRTM/rtmd, Nikon NCDT, DJI djmd/SRT/mdta, Apple mdta + log box.
use crate::mp4::*;
use crate::profile::*;
use pn_base::*;
use std::path::{Path, PathBuf};

/// Everything the metadata writers need to know about a finished clip.
#[derive(Clone, Debug)]
pub struct ClipFacts { pub w: u32, pub h: u32, pub rate: FrameRate, /* sensor rate when the file is conformed slow motion */ pub capture: FrameRate, pub frames: i64, pub unix: u64, pub tc: i64, pub focal: f32, pub fstop: f32, pub shutter: f32, pub iso: u32, pub cct: u32, pub lat: f64, pub lon: f64, pub alt: f64, pub serial: u32, pub cover: Option<Vec<u8>> }

/// Local civil time string pieces from unix seconds (UTC based; offset added by the caller).
pub fn civil(unix: u64) -> (i64, u32, u32, u32, u32, u32) {
    let z = (unix / 86400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let s = (unix % 86400) as u32;
    (yoe + era * 400 + (m <= 2) as i64, m as u32, (doy - (153 * mp + 2) / 5 + 1) as u32, s / 3600, s / 60 % 60, s % 60)
}
fn iso(unix: u64) -> String { let (y, mo, d, h, m, s) = civil(unix + 8 * 3600); format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}+08:00") }
pub fn stamp(unix: u64) -> String { let (y, mo, d, h, m, s) = civil(unix + 8 * 3600); format!("{y:04}{mo:02}{d:02}{h:02}{m:02}{s:02}") }

// ---------------------------------------------------------------- Sony
/// LTC BCD value: frame, second, minute, hour. 50p/60p count half-rate frames.
fn ltc(f: i64, rate: FrameRate) -> String {
    let half = rate.nominal() > 30;
    let n = if half { rate.nominal() / 2 } else { rate.nominal() };
    let f = if half { f / 2 } else { f };
    let bcd = |v: i64| format!("{}{}", v / 10 % 10, v % 10);
    format!("{}{}{}{}", bcd(f % n), bcd(f / n % 60), bcd(f / n / 60 % 60), bcd(f / n / 3600 % 24))
}
pub fn nrtm_xml(p: &Profile, c: &ClipFacts) -> String {
    let fps = |r: FrameRate| { let s = format!("{:.2}", r.fps()); format!("{}p", s.trim_end_matches('0').trim_end_matches('.')) };
    let codec = match p.codec { Codec::H264Intra422 => format!("AVC_{}_{}_H422IP@L52", c.w, c.h), _ => format!("HEVC_{}_{}_M42210P@L51", c.w, c.h) };
    let half = c.rate.nominal() > 30;
    let (gamma, prim) = match p.space { "slog3-sgamut3cine" => ("s-log3-cine", "s-gamut3-cine"), "slog3-sgamut3" => ("s-log3", "s-gamut3"), _ => ("rec709", "rec709") };
    format!(r#"<?xml version="1.0" encoding="UTF-8"?>
<NonRealTimeMeta xmlns="urn:schemas-professionalDisc:nonRealTimeMeta:ver.2.20" xmlns:lib="urn:schemas-professionalDisc:lib:ver.2.1" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" lastUpdate="{date}">
	<TargetMaterial umidRef="060A2B340101010501010D43130000000A0C8B5A1EF3{serial:08X}D8BBC1FFFE3A7B21"/>
	<Duration value="{frames}"/>
	<LtcChangeTable tcFps="{tcfps}" halfStep="{half}">
		<LtcChange frameCount="0" value="{t0}" status="increment"/>
		<LtcChange frameCount="{last}" value="{t1}" status="end"/>
	</LtcChangeTable>
	<CreationDate value="{date}"/>
	<VideoFormat>
		<VideoRecPort port="DIRECT"/>
		<VideoFrame videoCodec="{codec}" captureFps="{cap}" formatFps="{fmt}"/>
		<VideoLayout pixel="{w}" numOfVerticalLine="{h}" aspectRatio="16:9"/>
	</VideoFormat>
	<AudioFormat numOfChannel="2">
		<AudioRecPort port="DIRECT" audioCodec="LPCM16" trackDst="CH1"/>
		<AudioRecPort port="DIRECT" audioCodec="LPCM16" trackDst="CH2"/>
	</AudioFormat>
	<Device manufacturer="Sony" modelName="{model}" serialNo="{serial:08}"/>
	<RecordingMode type="normal" cacheRec="false"/>
	<Lens modelName="FE 24-70mm F2.8 GM II"/>
	<AcquisitionRecord>
		<Group name="CameraUnitMetadataSet">
			<Item name="CaptureGammaEquation" value="{gamma}"/>
			<Item name="CaptureColorPrimaries" value="{prim}"/>
			<Item name="CodingEquations" value="rec709"/>
		</Group>
		<ChangeTable name="ImagerControlInformation">
			<Event frameCount="0" status="start"/>
		</ChangeTable>
	</AcquisitionRecord>
</NonRealTimeMeta>
"#, date = iso(c.unix), serial = c.serial, frames = c.frames, tcfps = if half { c.rate.nominal() / 2 } else { c.rate.nominal() }, t0 = ltc(c.tc, c.rate), last = c.frames - 1, t1 = ltc(c.tc + c.frames - 1, c.rate), cap = fps(c.capture), fmt = fps(c.rate), w = c.w, h = c.h, model = p.model)
}
fn rtmd_sample(p: &Profile, c: &ClipFacts, n: i64) -> Vec<u8> {
    let ul = |tail: [u8; 8]| { let mut v = vec![0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x06]; v.extend(tail); v };
    let (gamma, prim) = match p.space { "slog3-sgamut3cine" => ([0x0e, 6, 4, 1, 1, 1, 6, 5], [0x0e, 6, 4, 1, 1, 3, 1, 5]), _ => ([4, 1, 1, 1, 1, 2, 0, 0], [4, 1, 1, 1, 3, 3, 0, 0]) };
    let tag = |t: u16, d: &[u8]| { let mut v = t.to_be_bytes().to_vec(); v.extend((d.len() as u16).to_be_bytes()); v.extend_from_slice(d); v };
    let set = |id: u8, body: Vec<u8>| { let mut v = vec![0x06, 0x0e, 0x2b, 0x34, 0x02, 0x53, 0x01, 0x01, 0x0c, 0x02, 0x01, 0x01, id, 0x01, 0x00, 0x00, 0x83, 0]; v.extend((body.len() as u16).to_be_bytes()); v.extend(body); v };
    let lens = [tag(0x8000, &(((1.0 - c.fstop.log2() / 8.0) * 65535.0) as u16).to_be_bytes()), tag(0x8004, &((c.focal * 10.0) as u16).to_be_bytes())].concat();
    let cam = [tag(0x3210, &ul(gamma)), tag(0x3219, &ul(prim)), tag(0x321a, &ul([4, 1, 1, 1, 2, 2, 0, 0])), tag(0x8109, &[(1u32).to_be_bytes(), ((1.0 / c.shutter).round() as u32).to_be_bytes()].concat()), tag(0x810b, &(c.iso as u16).to_be_bytes()), tag(0x8115, &(c.iso as u16).to_be_bytes()), tag(0x8120, &[2]), tag(0x810e, &(c.cct as u16).to_be_bytes())].concat();
    let (y, mo, d, h, m, s) = civil(c.unix + 8 * 3600);
    let bcd = |v: u32| (((v / 10 % 10) << 4) | (v % 10)) as u8;
    let user = tag(0xe304, &[bcd(y as u32 / 100), bcd(y as u32 % 100), bcd(mo), bcd(d), bcd(h), bcd(m), bcd(s)]);
    let body = [set(1, lens), set(2, cam), set(0x7f, user)].concat();
    let t = ltc(c.tc + n, c.rate);
    let b = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).unwrap_or(0);
    let mut v = vec![0u8; 28];
    v[0..2].copy_from_slice(&0x1cu16.to_be_bytes());
    v[2] = 1;
    v[4..6].copy_from_slice(&(body.len() as u16).to_be_bytes());
    (v[12], v[13], v[14], v[15], v[17]) = (0x20, b(6), b(4), b(2), b(0));
    v[18..20].copy_from_slice(&((if c.rate.nominal() > 30 { c.rate.nominal() / 2 } else { c.rate.nominal() }) as u16).to_be_bytes());
    v.extend(body);
    v.resize(1024, 0);
    v
}
fn sony(m: &mut Movie, p: &Profile, c: &ClipFacts, path: &Path) -> Result<()> {
    m.set_brand(b"XAVC", 0x0100_1fff, &[b"XAVC", b"mp42", b"iso2"])?;
    let e = m.visual_entry()?;
    for t in [b"colr", b"pasp", b"fiel", b"btrt", b"gama"] { e.remove(t) }
    e.tail.clear();
    let (ts, dur) = (c.rate.num as u32, c.rate.den as u32);
    let samples: Vec<Vec<u8>> = (0..c.frames).map(|n| rtmd_sample(p, c, n)).collect();
    m.add_meta_track(b"meta", "Timed Metadata Media Handler", b"rtmd", ts, dur, &samples);
    m.moov.remove(b"udta");
    m.moov.remove(b"meta");
    let xml = nrtm_xml(p, c);
    let mut d = vec![0u8; 4];
    let hd = { let mut h = vec![0u8; 8]; h.extend(b"nrtm"); h.extend([0; 13]); Node::leaf(b"hdlr", h) };
    d.extend(hd.bytes());
    d.extend(Node::full(b"xml ", 0, 0, xml.as_bytes()).bytes());
    m.trailer.push(Node::leaf(b"meta", d));
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    std::fs::write(path.with_file_name(format!("{stem}M01.XML")), xml)?;
    Ok(())
}
// ---------------------------------------------------------------- Nikon
fn nikon(m: &mut Movie, p: &Profile, c: &ClipFacts) -> Result<()> {
    let rec = |t: u32, ty: u16, n: u16, d: &[u8]| { let mut v = t.to_be_bytes().to_vec(); v.extend(ty.to_be_bytes()); v.extend(n.to_be_bytes()); v.extend_from_slice(d); v };
    let text = |t: u32, s: &str| { let mut d = s.as_bytes().to_vec(); d.push(0); rec(t, 2, d.len() as u16, &d) };
    let (y, mo, d, h, mi, s) = civil(c.unix + 8 * 3600);
    let date = format!("{y:04}:{mo:02}:{d:02} {h:02}:{mi:02}:{s:02}");
    let rat = |a: u32, b: u32| [a.to_be_bytes(), b.to_be_bytes()].concat();
    let mut pc = vec![0u8; 92];
    pc[..4].copy_from_slice(b"0400");
    let nm: &[u8] = if p.space == "hlg" { b"STANDARD" } else { b"FLAT" };
    pc[8..8 + nm.len()].copy_from_slice(nm);
    pc[28..28 + nm.len()].copy_from_slice(nm);
    let tags = [
        text(0x1, p.make), text(0x2, p.model), text(0x3, "Ver.03.00"), text(0x11, &date), text(0x12, &date), rec(0x13, 4, 1, &(c.frames as u32).to_be_bytes()),
        rec(0x16, 5, 1, &rat(c.rate.num as u32, c.rate.den as u32)), text(0x19, "+08:00"), rec(0x22, 4, 1, &c.w.to_be_bytes()), rec(0x23, 4, 1, &c.h.to_be_bytes()),
        rec(0x32, 3, 1, &2u16.to_be_bytes()), rec(0x33, 3, 1, &24u16.to_be_bytes()), rec(0x34, 4, 1, &48000u32.to_be_bytes()),
        rec(0x0110_829a, 5, 1, &rat(10, (10.0 / c.shutter).round() as u32)), rec(0x0110_829d, 5, 1, &rat((c.fstop * 10.0) as u32, 10)), rec(0x0110_8827, 3, 1, &(c.iso as u16).to_be_bytes()), rec(0x0110_920a, 5, 1, &rat((c.focal * 10.0) as u32, 10)), text(0x0110_a434, "NIKKOR Z 24-70mm f/2.8 S"),
        rec(0x0200_001e, 3, 1, &(if p.space == "hlg" { 4u16 } else { 1 }).to_be_bytes()), rec(0x0200_0023, 7, pc.len() as u16, &pc),
    ].concat();
    let ncdt = Node::group(b"NCDT", vec![Node::leaf(b"NCHD", vec![0, 0, 0, 1, 0, 0, 0, 0]), Node::leaf(b"NCTG", tags)]);
    let u = m.moov.ensure(b"udta");
    u.kids = Some(vec![ncdt]);
    m.moov.remove(b"meta");
    if p.ext.eq_ignore_ascii_case("mov") { m.set_brand(b"qt  ", 0x2007_0900, &[b"qt  ", b"niko", b"    "])? }
    Ok(())
}
// ---------------------------------------------------------------- DJI
fn djmd_samples(p: &Profile, c: &ClipFacts, handheld: bool) -> Vec<Vec<u8>> {
    let (proto, product) = if handheld { ("dvtm_osmo_pocket_4.proto", "Osmo Pocket 4") } else { ("dvtm_Mini4_Pro.proto", "Mini 4 Pro") };
    let mode = match p.space { "dlog-dgamut" => 22, "dlogm" => 19, "hlg" => 9, _ => 0 };
    (0..c.frames).map(|n| {
        let head = Pb::default().msg(1, Pb::default().str(1, proto).str(2, "02.00.01").str(5, &format!("1581F{:010}", c.serial)).str(6, "01.03.14.04").str(10, product));
        let stream = Pb::default().int(1, c.w as u64).int(2, c.h as u64).f32(3, c.capture.fps() as f32).f32(4, c.rate.fps() as f32).int(5, p.codec.bits() as u64).int(6, 4).int(8, 1);
        let clip = if handheld { Pb::default().msg(2, Pb::default().msg(3, Pb::default().int(1, mode))).msg(3, stream) } else { Pb::default().msg(2, Pb::default().msg(4, Pb::default().int(1, mode))).msg(3, stream) };
        let t = n as f64 / c.rate.fps();
        let frame = Pb::default().msg(1, Pb::default().int(1, n as u64).int(2, (t * 1e6) as u64)).msg(2, Pb::default().msg(1, Pb::default().f32(1, 1.0 / c.shutter)).msg(2, Pb::default().f32(1, c.iso as f32)).msg(3, Pb::default().f32(1, c.fstop)).msg(4, Pb::default().f32(1, c.cct as f32)));
        let mut b = Pb::default();
        if n == 0 { b = b.msg(1, head).msg(2, clip) }
        b.msg(3, frame).0
    }).collect()
}
fn xtra(text: &str) -> Vec<u8> {
    let name = b"WM/Category";
    let mut val: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    val.extend([0, 0]);
    let mut e = (name.len() as u32).to_be_bytes().to_vec();
    e.extend(name);
    e.extend(1u32.to_be_bytes());
    e.extend((val.len() as u32 + 6).to_be_bytes());
    e.extend(8u16.to_be_bytes());
    e.extend(val);
    let mut o = (e.len() as u32 + 4).to_be_bytes().to_vec();
    o.extend(e);
    o
}
fn dji(m: &mut Movie, p: &Profile, c: &ClipFacts, handheld: bool) -> Result<()> {
    let (ts, dur) = (c.rate.num as u32, c.rate.den as u32);
    let s = djmd_samples(p, c, handheld);
    m.add_meta_track(b"meta", "CAM meta", b"djmd", ts, dur, &s);
    let dbg: Vec<Vec<u8>> = (0..c.frames).map(|n| { let mut v = vec![0u8; 64]; v[..8].copy_from_slice(&hash64(&n.to_le_bytes(), 3).to_le_bytes()); v }).collect();
    m.add_meta_track(b"meta", "CAM dbgi", b"dbgi", ts, dur, &dbg);
    m.set_brand(b"isom", 0x200, &[b"isom", b"iso2", b"mp41"])?;
    let tool = if handheld { "DJI OsmoPocket4" } else { "DJI Mini4 Pro" };
    if handheld {
        let gamma = match p.space { "dlog-dgamut" => "D-Log", "hlg" => "Rec.2100 HLG", _ => "Rec.709" };
        m.set_mdta(&[("com.dji.camera.CameraModel".into(), p.model.into()), ("com.dji.camera.ColorGammaSxS".into(), gamma.into()), ("com.dji.camera.ExposureIndexAsa".into(), c.iso.to_string()), ("com.dji.camera.WhiteBalanceKelvin".into(), c.cct.to_string()), ("com.dji.camera.ShutterSpeed".into(), format!("1/{}", (1.0 / c.shutter).round() as u32))]);
        m.set_ilst(&[(b"\xa9too", tool.into())], c.cover.as_deref());
        m.moov.ensure(b"udta").push(Node::leaf(b"dbcm", (if p.space == "dlog-dgamut" { 5u32 } else { 0 }).to_be_bytes()));
    } else {
        m.set_ilst(&[(b"\xa9too", tool.into()), (b"\xa9cmt", "EIS:OFF;FOV:Linear;".into())], c.cover.as_deref());
        let u = m.moov.ensure(b"udta");
        u.push(Node::leaf(b"Xtra", xtra("pb_file:dvtm_Mini4_Pro.proto;model_name:FC8482;pb_version:2.0.6;pb_lib_version:02.01.02;")));
        u.push(Node::leaf(b"btec", (p.bitrate(c.w, c.h, c.rate.fps()) as u32).to_be_bytes()));
    }
    Ok(())
}
/// One cue per frame, as written when "Video captions" is on.
pub fn dji_srt(p: &Profile, c: &ClipFacts, path: impl Fn(f64) -> (f64, f64, f64)) -> String {
    let md = match p.space { "dlogm" => "dlog_m", "dlog-dgamut" => "d_log", "hlg" => "hlg", _ => "default" };
    let mut o = String::new();
    let clock = |t: f64| { let ms = (t * 1000.0).round() as u64; format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000) };
    for n in 0..c.frames {
        let (a, b) = (n as f64 / c.rate.fps(), (n + 1) as f64 / c.rate.fps());
        let (dn, de, alt) = path(n as f64 / c.capture.fps());
        let (lat, lon) = (c.lat + dn / 111_320.0, c.lon + de / (111_320.0 * c.lat.to_radians().cos()));
        let (y, mo, d, h, mi, s) = civil(c.unix + 8 * 3600 + a as u64);
        o.push_str(&format!("{}\n{} --> {}\n<font size=\"28\">FrameCnt: {}, DiffTime: {}ms\n{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}.{:03}\n[iso: {}] [shutter: 1/{:.1}] [fnum: {:.1}] [ev: 0] [color_md: {md}] [focal_len: {:.2}] [latitude: {lat:.6}] [longitude: {lon:.6}] [rel_alt: {alt:.3} abs_alt: {:.3}] [ct: {}] </font>\n\n", n + 1, clock(a), clock(b), n + 1, (1000.0 / c.rate.fps()).round() as u32, (a.fract() * 1000.0) as u32, c.iso, 1.0 / c.shutter, c.fstop, c.focal, c.alt + alt, c.cct));
    }
    o
}
// ---------------------------------------------------------------- Apple
fn apple(m: &mut Movie, p: &Profile, c: &ClipFacts) -> Result<()> {
    let e = m.visual_entry()?;
    for t in [b"colr", b"gama"] { e.remove(t) }
    let nclc = |a: u16, b: u16, d: u16| { let mut v = b"nclc".to_vec(); for x in [a, b, d] { v.extend(x.to_be_bytes()) } v };
    e.push(Node::leaf(b"colr", nclc(p.primaries, p.transfer, p.matrix_tag)));
    if p.space == "applelog" { e.push(Node::leaf(b"logs", b"com.apple.rec2020.apple-log".to_vec())) }
    e.tail = vec![0; 4];
    let gps = format!("{:+08.4}{:+09.4}{:+08.3}/", c.lat, c.lon, c.alt);
    m.set_mdta(&[("com.apple.quicktime.location.ISO6709".into(), gps), ("com.apple.quicktime.make".into(), p.make.into()), ("com.apple.quicktime.model".into(), p.model.into()), ("com.apple.quicktime.software".into(), "26.1".into()), ("com.apple.quicktime.creationdate".into(), iso(c.unix).replace("+08:00", "+0800")), ("com.apple.quicktime.camera.lens_model".into(), "iPhone 17 Pro back triple camera 6.765mm f/1.78".into()), ("com.apple.quicktime.camera.focal_length.35mm_equivalent".into(), "24".into())]);
    m.moov.remove(b"udta");
    m.set_brand(b"qt  ", 0, &[b"qt  "])
}
/// Turn a plain movie into a camera original. Returns sidecar paths that were written.
pub fn finish(path: &Path, p: &Profile, c: &ClipFacts) -> Result<Vec<PathBuf>> {
    let mut m = Movie::open(path)?;
    m.set_creation(c.unix);
    match p.vendor {
        Vendor::Sony => sony(&mut m, p, c, path)?,
        Vendor::Nikon => nikon(&mut m, p, c)?,
        Vendor::DjiHandheld => dji(&mut m, p, c, true)?,
        Vendor::DjiDrone => dji(&mut m, p, c, false)?,
        Vendor::Apple => apple(&mut m, p, c)?,
        Vendor::Generic => {}
    }
    m.save()?;
    let mut side = vec![];
    if p.vendor == Vendor::Sony { side.push(path.with_file_name(format!("{}M01.XML", path.file_stem().unwrap_or_default().to_string_lossy()))) }
    Ok(side)
}
