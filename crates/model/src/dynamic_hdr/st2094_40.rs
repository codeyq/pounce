//! The metadata of SMPTE ST 2094-40 (application 4) of one picture, as a payload of ITU-T T.35, and the JSON file in which tools exchange it.
//!
//! SMPTE ST 2094-40 itself was not at hand (it is sold). The syntax of its payload is that which hdr10plus_tool (MIT, quietvoid; read, not copied)
//! reads and writes, which names ST 2094-40 and CTA-861 Annex S as its sources: after the header of T.35 and application_identifier, application_version
//! u(8), num_windows u(2); of every window beyond the first its ellipse (corners u(16) four times, center u(16) twice, rotation u(8), axes u(16) three
//! times, overlap u(1)); targeted_system_display_maximum_luminance u(27), its actual peak luminance flag u(1) (rows u(5), columns u(5), values u(4));
//! of every window maxscl u(17) three times, average_maxrgb u(17), num_distribution_maxrgb_percentiles u(4) (percentage u(7), percentile u(17)),
//! fraction_bright_pixels u(10); mastering_display_actual_peak_luminance_flag u(1) (as above); of every window tone_mapping_flag u(1) (knee_point_x
//! u(12), knee_point_y u(12), num_bezier_curve_anchors u(4), anchors u(10)); color_saturation_mapping_flag u(1) (weight u(6)); zeros to the byte.
//! Light is in units of 0.1 cd/m² (100000: 10000 cd/m²). The JSON file has the names of the same tool and of the files that others write with it.
use super::{Bits, Put, fits};
use pn_base::{Context, Result, anyhow, ensure};
use serde_json::{Value, json};

pub const HEADER: [u8; 5] = [0xB5, 0x00, 0x3C, 0x00, 0x01];
/// Of version 1 the percentages are these (9 or 10 of them).
pub const PERCENTAGES: [&[u8]; 2] = [&[1, 5, 10, 25, 50, 75, 90, 95, 99], &[1, 5, 10, 25, 50, 75, 90, 95, 98, 99]];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ellipse {
    pub corners: [u16; 4],
    pub center: [u16; 2],
    pub rotation: u8,
    pub axes: [u16; 3],
    pub overlap: bool,
}
/// Peak luminance of a display, place by place (rows × columns of 4 bits).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grid {
    pub rows: u8,
    pub cols: u8,
    pub values: Vec<u8>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Light {
    pub maxscl: [u32; 3],
    pub average_maxrgb: u32,
    /// (percentage, percentile)
    pub distribution: Vec<(u8, u32)>,
    pub fraction_bright_pixels: u16,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bezier {
    pub knee: [u16; 2],
    pub anchors: Vec<u16>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Metadata {
    pub version: u8,
    /// Every window but the first, which is the picture.
    pub ellipses: Vec<Ellipse>,
    pub target_max: u32,
    pub target_actual: Option<Grid>,
    /// One for every window.
    pub light: Vec<Light>,
    pub mastering_actual: Option<Grid>,
    /// One for every window.
    pub tone: Vec<Option<Bezier>>,
    pub saturation: Option<u8>,
}

fn grid(b: &mut Bits) -> Result<Grid> {
    let (rows, cols) = (b.u(5)? as u8, b.u(5)? as u8);
    let values = (0..rows as usize * cols as usize).map(|_| b.u(4).map(|v| v as u8)).collect::<Result<_>>()?;
    Ok(Grid { rows, cols, values })
}
fn put_grid(p: &mut Put, g: &Grid) -> Result<()> {
    ensure!(g.values.len() == g.rows as usize * g.cols as usize, "a grid of {} × {} has {} values", g.rows, g.cols, g.values.len());
    fits("rows", g.rows as u32, 5)?;
    fits("columns", g.cols as u32, 5)?;
    p.u(g.rows as u32, 5);
    p.u(g.cols as u32, 5);
    for v in &g.values {
        fits("a peak of a grid", *v as u32, 4)?;
        p.u(*v as u32, 4)
    }
    Ok(())
}

impl Metadata {
    /// From a payload of T.35, beginning with its country code.
    pub fn parse(p: &[u8]) -> Result<Metadata> {
        ensure!(p.starts_with(&HEADER) && p.get(5) == Some(&4), "not of SMPTE ST 2094-40 (country 0xB5, provider 0x003C, 0x0001, application 4)");
        let mut b = Bits::new(&p[6..]);
        let version = b.u(8)? as u8;
        let windows = b.u(2)? as usize;
        ensure!(windows >= 1, "num_windows is 0");
        let mut m = Metadata { version, ..Default::default() };
        for _ in 1..windows {
            let mut e = Ellipse::default();
            for c in e.corners.iter_mut().chain(e.center.iter_mut()) {
                *c = b.u(16)? as u16
            }
            e.rotation = b.u(8)? as u8;
            for a in e.axes.iter_mut() {
                *a = b.u(16)? as u16
            }
            e.overlap = b.flag()?;
            m.ellipses.push(e)
        }
        m.target_max = b.u(27)?;
        if b.flag()? {
            m.target_actual = Some(grid(&mut b)?)
        }
        for _ in 0..windows {
            let mut l = Light::default();
            for v in l.maxscl.iter_mut() {
                *v = b.u(17)?
            }
            l.average_maxrgb = b.u(17)?;
            for _ in 0..b.u(4)? {
                l.distribution.push((b.u(7)? as u8, b.u(17)?))
            }
            l.fraction_bright_pixels = b.u(10)? as u16;
            m.light.push(l)
        }
        if b.flag()? {
            m.mastering_actual = Some(grid(&mut b)?)
        }
        for _ in 0..windows {
            m.tone.push(if b.flag()? {
                let knee = [b.u(12)? as u16, b.u(12)? as u16];
                let anchors = (0..b.u(4)?).map(|_| b.u(10).map(|v| v as u16)).collect::<Result<_>>()?;
                Some(Bezier { knee, anchors })
            } else {
                None
            })
        }
        if b.flag()? {
            m.saturation = Some(b.u(6)? as u8)
        }
        Ok(m)
    }
    /// As a payload of T.35, beginning with its country code.
    pub fn write(&self) -> Result<Vec<u8>> {
        let windows = self.light.len();
        ensure!((1..=3).contains(&windows), "{windows} windows: 1 to 3");
        ensure!(self.ellipses.len() + 1 == windows && self.tone.len() == windows, "every window but the first has an ellipse, and every one light and a tone");
        let mut p = Put::default();
        p.u(self.version as u32, 8);
        p.u(windows as u32, 2);
        for e in &self.ellipses {
            for c in e.corners.iter().chain(&e.center) {
                p.u(*c as u32, 16)
            }
            p.u(e.rotation as u32, 8);
            for a in &e.axes {
                p.u(*a as u32, 16)
            }
            p.flag(e.overlap)
        }
        fits("targeted_system_display_maximum_luminance", self.target_max, 27)?;
        p.u(self.target_max, 27);
        p.flag(self.target_actual.is_some());
        if let Some(g) = &self.target_actual {
            put_grid(&mut p, g)?
        }
        for l in &self.light {
            for v in l.maxscl.iter().chain([&l.average_maxrgb]) {
                fits("maxscl and average_maxrgb", *v, 17)?;
                p.u(*v, 17)
            }
            ensure!(l.distribution.len() < 16, "{} percentiles: at most 15", l.distribution.len());
            p.u(l.distribution.len() as u32, 4);
            for (pc, v) in &l.distribution {
                fits("a percentage", *pc as u32, 7)?;
                fits("a percentile", *v, 17)?;
                p.u(*pc as u32, 7);
                p.u(*v, 17)
            }
            fits("fraction_bright_pixels", l.fraction_bright_pixels as u32, 10)?;
            p.u(l.fraction_bright_pixels as u32, 10)
        }
        p.flag(self.mastering_actual.is_some());
        if let Some(g) = &self.mastering_actual {
            put_grid(&mut p, g)?
        }
        for t in &self.tone {
            p.flag(t.is_some());
            if let Some(t) = t {
                fits("knee_point_x", t.knee[0] as u32, 12)?;
                fits("knee_point_y", t.knee[1] as u32, 12)?;
                ensure!(t.anchors.len() < 16, "{} anchors: at most 15", t.anchors.len());
                p.u(t.knee[0] as u32, 12);
                p.u(t.knee[1] as u32, 12);
                p.u(t.anchors.len() as u32, 4);
                for a in &t.anchors {
                    fits("an anchor", *a as u32, 10)?;
                    p.u(*a as u32, 10)
                }
            }
        }
        p.flag(self.saturation.is_some());
        if let Some(s) = self.saturation {
            fits("color_saturation_weight", s as u32, 6)?;
            p.u(s as u32, 6)
        }
        Ok([&HEADER[..], &[4], &p.bytes()].concat())
    }
    /// "A" without curves and target, "B" with a curve for a target, else nothing that has a name.
    pub fn profile(&self) -> &'static str {
        match (self.target_max, self.tone.first()) {
            (0, Some(None)) => "A",
            (t, Some(Some(b))) if t > 0 && !b.anchors.is_empty() => "B",
            _ => "",
        }
    }
    /// What a person reads of it: light in cd/m².
    pub fn summary(&self) -> Value {
        let l = self.light.first().cloned().unwrap_or_default();
        let nits = |v: u32| (v as f64 / 10.0 * 10.0).round() / 10.0;
        json!({"format": "st2094_40", "version": self.version, "profile": self.profile(), "windows": self.light.len(),
            "max_nits": nits(*l.maxscl.iter().max().unwrap_or(&0)), "average_nits": nits(l.average_maxrgb),
            "target_nits": self.target_max, "curve": self.tone.first().cloned().flatten().map(|b| json!({"knee": b.knee, "anchors": b.anchors}))})
    }
}

// ---------------------------------------------------------------- the JSON file
/// One frame as the JSON file has it (`SceneInfo`).
fn frame_json(m: &Metadata) -> Result<Value> {
    ensure!(m.light.len() == 1, "the JSON file holds one window, this frame has {}", m.light.len());
    let l = &m.light[0];
    let mut o = json!({
        "LuminanceParameters": {
            "AverageRGB": l.average_maxrgb,
            "LuminanceDistributions": {"DistributionIndex": l.distribution.iter().map(|d| d.0).collect::<Vec<_>>(), "DistributionValues": l.distribution.iter().map(|d| d.1).collect::<Vec<_>>()},
            "MaxScl": l.maxscl,
        },
        "NumberOfWindows": 1,
        "TargetedSystemDisplayMaximumLuminance": m.target_max,
    });
    if let Some(Some(b)) = m.tone.first() {
        o["BezierCurveData"] = json!({"Anchors": b.anchors, "KneePointX": b.knee[0], "KneePointY": b.knee[1]});
    }
    Ok(o)
}
fn frame_of(v: &Value, n: usize) -> Result<Metadata> {
    let at = |what: &str| format!("SceneInfo[{n}]: {what}");
    let int = |v: &Value, what: &str| v.as_u64().filter(|x| *x <= u32::MAX as u64).map(|x| x as u32).with_context(|| at(&format!("{what} is not a whole number")));
    let lp = &v["LuminanceParameters"];
    let windows = int(&v["NumberOfWindows"], "NumberOfWindows")?;
    ensure!(windows == 1, at(&format!("{windows} windows; the JSON file has no places of windows, so it holds one")));
    let max: Vec<u32> = lp["MaxScl"].as_array().with_context(|| at("MaxScl"))?.iter().map(|x| int(x, "MaxScl")).collect::<Result<_>>()?;
    ensure!(max.len() == 3, at("MaxScl has three values"));
    let d = &lp["LuminanceDistributions"];
    let idx: Vec<u32> = d["DistributionIndex"].as_array().with_context(|| at("DistributionIndex"))?.iter().map(|x| int(x, "DistributionIndex")).collect::<Result<_>>()?;
    let val: Vec<u32> = d["DistributionValues"].as_array().with_context(|| at("DistributionValues"))?.iter().map(|x| int(x, "DistributionValues")).collect::<Result<_>>()?;
    ensure!(idx.len() == val.len(), at("DistributionIndex and DistributionValues are not as many"));
    ensure!(idx.iter().all(|i| *i < 128), at("a percentage above 127"));
    let tone = match v.get("BezierCurveData") {
        None | Some(Value::Null) => None,
        Some(b) => {
            let anchors: Vec<u16> = b["Anchors"].as_array().with_context(|| at("Anchors"))?.iter().map(|x| int(x, "Anchors").map(|a| a as u16)).collect::<Result<_>>()?;
            Some(Bezier { knee: [int(&b["KneePointX"], "KneePointX")? as u16, int(&b["KneePointY"], "KneePointY")? as u16], anchors })
        }
    };
    let m = Metadata {
        version: 1,
        target_max: int(&v["TargetedSystemDisplayMaximumLuminance"], "TargetedSystemDisplayMaximumLuminance")?,
        light: vec![Light { maxscl: [max[0], max[1], max[2]], average_maxrgb: int(&lp["AverageRGB"], "AverageRGB")?, distribution: idx.iter().zip(&val).map(|(i, v)| (*i as u8, *v)).collect(), fraction_bright_pixels: 0 }],
        tone: vec![tone],
        ..Default::default()
    };
    // what cannot be written is said now, with the frame
    m.write().map_err(|e| anyhow!(at(&e.to_string())))?;
    Ok(m)
}
/// The payloads of every frame of a JSON file, from its first frame on (`SequenceFrameIndex`).
pub fn from_json(text: &str) -> Result<Vec<Vec<u8>>> {
    let v: Value = serde_json::from_str(text).context("not JSON")?;
    let scenes = v["SceneInfo"].as_array().context("no SceneInfo: not a file of ST 2094-40 metadata")?;
    let mut frames: Vec<Option<Vec<u8>>> = vec![None; scenes.len()];
    for (n, s) in scenes.iter().enumerate() {
        let at = s.get("SequenceFrameIndex").and_then(Value::as_u64).map_or(n, |x| x as usize);
        ensure!(at < frames.len(), "SceneInfo[{n}]: frame {at} of {}", frames.len());
        ensure!(frames[at].is_none(), "SceneInfo[{n}]: frame {at} comes twice");
        frames[at] = Some(frame_of(s, n)?.write()?);
    }
    Ok(frames.into_iter().map(Option::unwrap_or_default).collect())
}
/// The JSON file of every frame; scenes begin where something changes.
pub fn to_json(frames: &[Vec<u8>], tool: &str, version: &str) -> Result<Value> {
    let ms: Vec<Metadata> = frames.iter().enumerate().map(|(n, p)| Metadata::parse(p).with_context(|| format!("frame {n}"))).collect::<Result<_>>()?;
    let profiles: Vec<&str> = ms.iter().map(Metadata::profile).collect();
    let profile = if profiles.iter().all(|p| *p == "A") {
        "A"
    } else if profiles.iter().all(|p| *p == "B") {
        "B"
    } else {
        "N/A"
    };
    let mut scene_info = vec![];
    let (mut first, mut lengths) = (vec![], vec![]);
    let (mut scene, mut in_scene) = (0usize, 0usize);
    let mut before: Option<Value> = None;
    for (n, m) in ms.iter().enumerate() {
        let mut f = frame_json(m).with_context(|| format!("frame {n}"))?;
        if before.as_ref().is_some_and(|b| *b != f) {
            scene += 1;
            in_scene = 0;
        }
        before = Some(f.clone());
        if in_scene == 0 {
            first.push(n);
            lengths.push(0usize);
        }
        *lengths.last_mut().unwrap() += 1;
        f["SceneFrameIndex"] = json!(in_scene);
        f["SceneId"] = json!(scene);
        f["SequenceFrameIndex"] = json!(n);
        scene_info.push(f);
        in_scene += 1;
    }
    let own = ms.first().map_or(1, |m| m.version);
    ensure!(!tool.is_empty(), "a tool has a name");
    Ok(json!({
        "JSONInfo": {"HDR10plusProfile": profile, "Version": format!("{own}.0")},
        "SceneInfo": scene_info,
        "SceneInfoSummary": {"SceneFirstFrameIndex": first, "SceneFrameNumbers": lengths},
        "ToolInfo": {"Tool": tool, "Version": version},
    }))
}
