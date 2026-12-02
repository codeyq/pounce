//! Container metadata: QuickTime keys/ilst, user data, 3GPP/iTunes tags and file-level boxes, normalized to one key set.
use crate::bytes::*;
use crate::isobmff::{Boxes, child, meta_children};
use crate::*;

pub type Meta = BTreeMap<String, String>;

/// Days since 1970-01-01 -> (year, month, day).
fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m as u32, (doy - (153 * mp + 2) / 5 + 1) as u32)
}
/// "2026-11-24T22:31:00Z"
pub fn iso_utc(unix: i64) -> String {
    let (y, m, d) = civil(unix.div_euclid(86400));
    let s = unix.rem_euclid(86400);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}
/// First value wins; empty and binary values are ignored.
pub fn put(m: &mut Meta, k: &str, v: impl Into<String>) {
    let v: String = v.into();
    let v = v.trim().trim_end_matches('\0').trim();
    let printable = |c: char| !c.is_control() || matches!(c, '\n' | '\r' | '\t');
    if !v.is_empty() && v.len() <= 4096 && m.len() < 512 && v.chars().all(printable) {
        m.entry(k.to_string()).or_insert_with(|| v.to_string());
    }
}
/// Stores a QuickTime mdta key under its own name and its normalized alias.
pub fn put_key(m: &mut Meta, key: &str, v: &str) {
    put(m, key, v);
    let alias = match key {
        "com.apple.quicktime.make" | "com.apple.proapps.manufacturer" => "camera.make",
        "com.apple.quicktime.model" | "com.apple.proapps.modelname" => "camera.model",
        "com.apple.quicktime.software" => "software",
        "com.apple.quicktime.creationdate" | "com.apple.proapps.shootingdate" => "date",
        "com.apple.quicktime.location.ISO6709" => "gps",
        "com.apple.quicktime.camera.lens_model" => "lens",
        "com.apple.quicktime.title" | "com.apple.quicktime.displayname" => "title",
        "com.apple.quicktime.comment" | "com.apple.quicktime.description" => "comment",
        "com.apple.quicktime.artist" | "com.apple.quicktime.author" => "artist",
        "com.apple.quicktime.copyright" => "copyright",
        "com.apple.proapps.serialno" => "camera.serial",
        "com.apple.proapps.reel" => "reel",
        "com.apple.proapps.scene" => "scene",
        "com.apple.proapps.shot" | "com.apple.proapps.take" => "take",
        "com.apple.proapps.cameraID" | "com.apple.proapps.cameraName" => "camera.name",
        "encoder" | "com.apple.quicktime.encoder" => "encoder",
        _ => return,
    };
    put(m, alias, v);
}
/// Value of an ilst `data` atom as text.
pub fn data_text(d: &[u8]) -> Option<String> {
    let (ty, v) = (be32(d, 0) & 0xff_ffff, d.get(8..)?);
    Some(match ty {
        1 | 4 => text(&v[..v.len().min(4096)]),
        2 | 5 => utf16be(&v[..v.len().min(4096)]),
        21 | 65 | 66 | 67 | 74 => match v.len() {
            1 => (v[0] as i8).to_string(),
            2 => (be16(v, 0) as i16).to_string(),
            3 => (((be32(v, 0) >> 8) as i32) << 8 >> 8).to_string(),
            4 => (be32(v, 0) as i32).to_string(),
            8 => (be64(v, 0) as i64).to_string(),
            _ => return None,
        },
        22 | 75..=78 => match v.len() {
            1 => v[0].to_string(),
            2 => be16(v, 0).to_string(),
            4 => be32(v, 0).to_string(),
            8 => be64(v, 0).to_string(),
            _ => return None,
        },
        23 if v.len() >= 4 => f32::from_bits(be32(v, 0)).to_string(),
        24 if v.len() >= 8 => f64::from_bits(be64(v, 0)).to_string(),
        70 | 71 if v.len() >= 8 => format!("{} {}", f32::from_bits(be32(v, 0)), f32::from_bits(be32(v, 4))),
        72 if v.len() >= 16 => [0, 4, 8, 12].map(|o| f32::from_bits(be32(v, o)).to_string()).join(" "),
        0 if v.len() <= 256 && !v.is_empty() && v.iter().all(|c| (32..127).contains(c)) => text(v),
        _ => return None,
    })
}
/// `meta` box content (children).
pub fn meta_box(d: &[u8], c: &mut Container) {
    let ch = meta_children(d);
    let mut keys: Vec<String> = vec![];
    if let Some(k) = child(ch, b"keys") {
        let mut k = Cur::new(k);
        k.skip(4);
        for _ in 0..k.u32().min(4096) {
            let n = k.u32() as usize;
            k.skip(4);
            if n < 8 {
                break;
            }
            keys.push(text(k.take(n - 8)));
            if !k.ok {
                break;
            }
        }
    }
    let Some(il) = child(ch, b"ilst") else { return };
    for it in Boxes(il).take(4096) {
        let idx = u32::from_be_bytes(it.t);
        if let Some(k) = (idx as usize).checked_sub(1).and_then(|i| keys.get(i)) {
            let Some(d) = child(it.d, b"data") else { continue };
            if k.ends_with(".xml") {
                let x = d.get(8..).unwrap_or(&[]);
                c.blobs.push((if k.contains("panasonic") { "panasonic.xml" } else { "xml" }.into(), x[..x.len().min(1 << 20)].to_vec()));
            } else if let Some(v) = data_text(d) {
                put_key(&mut c.meta, k, &v);
            }
        } else if &it.t == b"----" {
            let name = child(it.d, b"name").and_then(|n| n.get(4..)).map(text).unwrap_or_default();
            if let (false, Some(v)) = (name.is_empty(), child(it.d, b"data").and_then(data_text)) {
                put(&mut c.meta, &name, v);
            }
        } else if let Some(v) = child(it.d, b"data").and_then(data_text) {
            user_text(&it.t, &v, &mut c.meta);
        }
    }
}
fn user_text(t: &[u8; 4], v: &str, m: &mut Meta) {
    let k = match t {
        b"\xa9mak" | b"@mak" => "camera.make",
        b"\xa9mod" | b"@mod" => "camera.model",
        b"\xa9swr" | b"@swr" => "software",
        b"\xa9too" | b"\xa9enc" => "encoder",
        b"\xa9day" | b"@day" => "date",
        b"\xa9xyz" | b"@xyz" => "gps",
        b"\xa9nam" | b"titl" => "title",
        b"\xa9cmt" | b"\xa9des" | b"desc" | b"dscp" | b"\xa9inf" => "comment",
        b"\xa9ART" | b"\xa9aut" | b"auth" | b"perf" => "artist",
        b"\xa9cpy" | b"cprt" => "copyright",
        b"\xa9dji" => "dji",
        b"\xa9fmt" => "format",
        b"\xa9gen" | b"gnre" => "genre",
        b"\xa9alb" | b"albm" => "album",
        _ if t[0] == 0xa9 && t[1..].iter().all(u8::is_ascii_alphanumeric) => return put(m, &format!("udta.{}", String::from_utf8_lossy(&t[1..])), v),
        _ => return,
    };
    put(m, k, v);
}
/// User-data list: international text, iTunes `meta`, 3GPP strings and vendor blobs.
pub fn user_data(d: &[u8], c: &mut Container) {
    for b in Boxes(d).take(1024) {
        if b.t == *b"chpl" {
            c.blobs.push(("chpl".into(), b.d[..b.d.len().min(1 << 18)].to_vec()));
            continue;
        }
        match &b.t {
            b"meta" => meta_box(b.d, c),
            [0xa9 | b'@', ..] => {
                // QuickTime international text: u16 size, u16 language; or an iTunes data atom
                let v = match child(b.d, b"data").and_then(data_text) {
                    Some(v) => v,
                    None => { let n = be16(b.d, 0) as usize; b.d.get(4..4 + n).map(text).unwrap_or_else(|| text(&b.d[..b.d.len().min(512)])) }
                };
                user_text(&b.t, &v, &mut c.meta);
            }
            b"titl" | b"dscp" | b"cprt" | b"auth" | b"perf" | b"gnre" | b"albm" => {
                let v = b.d.get(6..).unwrap_or(&[]);
                user_text(&b.t, &if v.starts_with(&[0xfe, 0xff]) { utf16be(&v[2..v.len().min(1024)]) } else { text(&v[..v.len().min(1024)]) }, &mut c.meta);
            }
            b"loci" => loci(b.d, &mut c.meta),
            _ => crate::vendor::user_box(&b.t, b.d, c),
        }
    }
}
fn loci(d: &[u8], m: &mut Meta) {
    let mut c = Cur::new(d);
    c.skip(6);
    while c.ok && c.u8() != 0 {}
    c.skip(1);
    let f = |v: i32| v as f64 / 65536.0;
    let (lon, lat) = (f(c.i32()), f(c.i32()));
    if c.ok && lon.abs() <= 180. && lat.abs() <= 90. && (lon, lat) != (0., 0.) {
        put(m, "gps", format!("{lat:+.5}{lon:+.5}/"));
    }
}
pub fn movie_metadata(moov: &[u8], c: &mut Container) {
    // movie-level keys first: they win over per-track copies
    for b in Boxes(moov) {
        match &b.t {
            b"meta" => meta_box(b.d, c),
            b"udta" => user_data(b.d, c),
            b"uuid" => crate::vendor::uuid_box(b.d, c),
            _ => {}
        }
    }
    for t in Boxes(moov).filter(|b| b.t == *b"trak").take(64) {
        for b in Boxes(t.d) {
            match &b.t {
                b"meta" => meta_box(b.d, c),
                b"udta" => user_data(b.d, c),
                b"uuid" => crate::vendor::uuid_box(b.d, c),
                _ => {}
            }
        }
    }
}
pub fn file_level_box(t: &[u8; 4], d: &[u8], c: &mut Container) {
    match t {
        b"udta" => user_data(d, c),
        b"uuid" => crate::vendor::uuid_box(d, c),
        b"meta" => {
            let ch = meta_children(d);
            if let Some(x) = child(ch, b"xml ") {
                let x = x.get(4..).unwrap_or(&[]);
                if find(&x[..x.len().min(4096)], b"NonRealTimeMeta").is_some() {
                    c.blobs.push(("nrtm.xml".into(), x.to_vec()));
                } else {
                    c.blobs.push(("xml".into(), x[..x.len().min(1 << 20)].to_vec()));
                }
            }
            meta_box(d, c);
        }
        _ => {}
    }
}
