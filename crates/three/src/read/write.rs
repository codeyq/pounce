//! Cameras as files that other programs read: USD (text) and glTF. Every frame has its own transform, so that what moves by links or by a solve is as it was.
use super::*;

/// A camera at a moment of the file.
#[derive(Copy, Clone, Debug)]
pub struct Shot {
    /// Seconds.
    pub t: f64,
    pub cam: crate::Camera,
}
fn f(v: f64) -> String {
    let s = format!("{v:.9}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() { "0".into() } else { s.into() }
}
/// Where a camera stands in a world with y up, in units of `unit` px.
fn upright(c: &crate::Camera, unit: f64) -> M34 {
    let mut m = Y_UP.mul(&c.place).mul(&Y_UP);
    for r in &mut m.0 {
        r[3] /= unit
    }
    m
}
/// The height of what its picture falls on, mm: that of a Super 35 picture as wide as USD has it, 20.955 mm, by the shape of the frame.
fn film(aspect: f64) -> [f64; 2] {
    [20.955, 20.955 / aspect]
}
pub fn usda(name: &str, shots: &[Shot], rate: f64, aspect: f64, unit: f64) -> String {
    let word: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    let word = if word.is_empty() || word.starts_with(|c: char| c.is_ascii_digit()) { format!("Camera{word}") } else { word };
    let [w, h] = film(aspect);
    let end = shots.last().map_or(0.0, |s| s.t * rate);
    let mut o = format!("#usda 1.0\n(\n    defaultPrim = \"{word}\"\n    endTimeCode = {}\n    framesPerSecond = {}\n    metersPerUnit = 0.01\n    startTimeCode = {}\n    timeCodesPerSecond = {}\n    upAxis = \"Y\"\n)\n\n", f(end), f(rate), f(shots.first().map_or(0.0, |s| s.t * rate)), f(rate));
    o += &format!("def Camera \"{word}\"\n{{\n    float horizontalAperture = {}\n    float verticalAperture = {}\n", f(w), f(h));
    let flat = shots.first().and_then(|s| s.cam.flat);
    o += &format!("    token projection = \"{}\"\n", if flat.is_some() { "orthographic" } else { "perspective" });
    let row = |list: Vec<String>| list.iter().zip(shots).map(|(v, s)| format!("        {}: {v},\n", f(s.t * rate))).collect::<String>();
    let focal = |c: &crate::Camera| h * 0.5 / c.half();
    if let Some(v) = flat {
        // apertures are tenths of a unit
        o = o.replace(&format!("verticalAperture = {}", f(h)), &format!("verticalAperture = {}", f(v / unit * 10.0))).replace(&format!("horizontalAperture = {}", f(w)), &format!("horizontalAperture = {}", f(v / unit * 10.0 * aspect)))
    } else {
        o += &format!("    float focalLength.timeSamples = {{\n{}    }}\n", row(shots.iter().map(|s| f(focal(&s.cam))).collect()))
    }
    if let Some(s) = shots.first() {
        o += &format!("    float horizontalApertureOffset = {}\n    float verticalApertureOffset = {}\n", f(s.cam.shift[0] * h), f(-s.cam.shift[1] * h));
        let far = if s.cam.far < 1e8 { s.cam.far } else { 1e7 };
        o += &format!("    float2 clippingRange = ({}, {})\n", f(s.cam.near / unit), f(far / unit))
    }
    if shots.iter().any(|s| s.cam.lens > 0.0) {
        o += &format!("    float focusDistance.timeSamples = {{\n{}    }}\n", row(shots.iter().map(|s| f(s.cam.focus / unit)).collect()));
        o += &format!("    float fStop.timeSamples = {{\n{}    }}\n", row(shots.iter().map(|s| f(if s.cam.lens > 0.0 { focal(&s.cam) * 0.1 / (s.cam.lens / unit) } else { 0.0 })).collect()))
    }
    let m = |c: &crate::Camera| {
        let m = upright(c, unit).0;
        let col = |j: usize, w: &str| format!("({}, {}, {}, {w})", f(m[0][j]), f(m[1][j]), f(m[2][j]));
        format!("( {}, {}, {}, {} )", col(0, "0"), col(1, "0"), col(2, "0"), col(3, "1"))
    };
    o += &format!("    matrix4d xformOp:transform.timeSamples = {{\n{}    }}\n", row(shots.iter().map(|s| m(&s.cam)).collect()));
    o += "    uniform token[] xformOpOrder = [\"xformOp:transform\"]\n}\n";
    o
}
/// A turn as a quaternion x, y, z, w.
pub fn quat(m: &M34) -> [f64; 4] {
    let r = &m.0;
    let t = r[0][0] + r[1][1] + r[2][2];
    let q = if t > 0.0 {
        let s = (t + 1.0).sqrt() * 2.0;
        [(r[2][1] - r[1][2]) / s, (r[0][2] - r[2][0]) / s, (r[1][0] - r[0][1]) / s, 0.25 * s]
    } else if r[0][0] > r[1][1] && r[0][0] > r[2][2] {
        let s = (1.0 + r[0][0] - r[1][1] - r[2][2]).sqrt() * 2.0;
        [0.25 * s, (r[0][1] + r[1][0]) / s, (r[0][2] + r[2][0]) / s, (r[2][1] - r[1][2]) / s]
    } else if r[1][1] > r[2][2] {
        let s = (1.0 + r[1][1] - r[0][0] - r[2][2]).sqrt() * 2.0;
        [(r[0][1] + r[1][0]) / s, 0.25 * s, (r[1][2] + r[2][1]) / s, (r[0][2] - r[2][0]) / s]
    } else {
        let s = (1.0 + r[2][2] - r[0][0] - r[1][1]).sqrt() * 2.0;
        [(r[0][2] + r[2][0]) / s, (r[1][2] + r[2][1]) / s, 0.25 * s, (r[1][0] - r[0][1]) / s]
    };
    let n = q.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-12);
    q.map(|v| v / n)
}
fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in b.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            s.push(if k > c.len() { '=' } else { T[(v >> (18 - 6 * k) & 63) as usize] as char })
        }
    }
    s
}
/// One file, with its numbers in it. The lens is that of the first moment (glTF has no keys for it).
pub fn gltf(name: &str, shots: &[Shot], aspect: f64, unit: f64) -> Result<String> {
    use serde_json::json;
    let first = shots.first().context("a camera without a moment")?.cam;
    let mut q: Vec<[f64; 4]> = vec![];
    let mut at = vec![];
    for s in shots {
        let m = upright(&s.cam, unit);
        let mut x = quat(&m);
        // the shorter way from the one before
        if q.last().is_some_and(|p| (0..4).map(|i| p[i] * x[i]).sum::<f64>() < 0.0) {
            x = x.map(|v| -v)
        }
        q.push(x);
        at.push(m.col(3))
    }
    let n = shots.len();
    let mut b: Vec<u8> = vec![];
    let put = |b: &mut Vec<u8>, v: &[f64]| v.iter().for_each(|x| b.extend((*x as f32).to_le_bytes()));
    put(&mut b, &shots.iter().map(|s| s.t).collect::<Vec<_>>());
    put(&mut b, at.as_flattened());
    put(&mut b, q.as_flattened());
    let far = if first.far < 1e8 { json!(first.far / unit) } else { json!(null) };
    let mut lens = match first.flat {
        Some(h) => json!({"type": "orthographic", "orthographic": {"xmag": h / unit * 0.5 * aspect, "ymag": h / unit * 0.5, "znear": first.near / unit, "zfar": if first.far < 1e8 { first.far / unit } else { 1e5 }}}),
        None => json!({"type": "perspective", "perspective": {"yfov": first.fov.to_radians(), "aspectRatio": aspect, "znear": first.near / unit}}),
    };
    if first.flat.is_none() && !far.is_null() {
        lens["perspective"]["zfar"] = far
    }
    lens["name"] = json!(name);
    let mut j = json!({
        "asset": {"version": "2.0", "generator": "Pounce"},
        "scene": 0, "scenes": [{"nodes": [0]}],
        "nodes": [{"name": name, "camera": 0, "translation": at[0], "rotation": q[0]}],
        "cameras": [lens],
        "buffers": [{"byteLength": b.len(), "uri": format!("data:application/octet-stream;base64,{}", base64(&b))}],
        "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": n * 4}, {"buffer": 0, "byteOffset": n * 4, "byteLength": n * 12}, {"buffer": 0, "byteOffset": n * 16, "byteLength": n * 16}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": n, "type": "SCALAR", "min": [shots[0].t as f32], "max": [shots[n - 1].t as f32]},
            {"bufferView": 1, "componentType": 5126, "count": n, "type": "VEC3"},
            {"bufferView": 2, "componentType": 5126, "count": n, "type": "VEC4"},
        ],
    });
    if n > 1 {
        j["animations"] = json!([{"samplers": [{"input": 0, "output": 1, "interpolation": "LINEAR"}, {"input": 0, "output": 2, "interpolation": "LINEAR"}], "channels": [{"sampler": 0, "target": {"node": 0, "path": "translation"}}, {"sampler": 1, "target": {"node": 0, "path": "rotation"}}]}])
    }
    Ok(serde_json::to_string_pretty(&j)?)
}
