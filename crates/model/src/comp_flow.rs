//! Nodes of optical flow (comp-flow): motion between frames as vectors, and what is made along it: frames between, frames repaired, motion
//! smoothed, a picture that follows the motion of another, noise taken out along the motion. As `comp_kinds`: ids, parameters and choices are part
//! of the file format, append only.
use crate::comp_kinds::*;
use crate::params::{ParamDef, ParamSchema};
use crate::schemas::{ch, f, int, txt};
use pn_base::*;

/// How far a thing may move from frame to frame, how finely motion is estimated: as `FlowRange` and `FlowQuality` of clips.
const RANGE: ParamDef = ch("range", "Motion Range", "运动范围", &["small", "medium", "large"], 1, "flow");
const QUALITY: ParamDef = ch("quality", "Flow Quality", "光流品质", &["faster", "better", "best"], 1, "flow");
static IMAGE: [PortDef; 1] = [need("image", "Image", "图像")];
static TWEEN_P: [PortDef; 2] = [need("a", "From", "起始帧"), img("b", "To", "结束帧")];
static FOLLOW_P: [PortDef; 3] = [need("image", "Image", "图像"), need("plate", "Motion of", "运动来源"), MASK];
static VECTORS: [ParamDef; 4] = [
    ch("to", "Motion to", "运动方向", &["next", "previous"], 0, "flow"),
    ch("unit", "Vectors in", "矢量单位", &["px", "frame"], 0, "vectors"),
    RANGE,
    QUALITY,
];
static TWEEN: [ParamDef; 3] = [f("at", "Position", "位置", 0.5, [0., 1.], [0., 1.], "", "flow"), RANGE, QUALITY];
static REPAIR: [ParamDef; 3] = [txt("frames", "Frames to repair", "要修复的帧", "flow"), RANGE, QUALITY];
static SMOOTH: [ParamDef; 4] = [
    int("frames", "Frames on each side", "每侧帧数", 1., [1., 4.], "flow"),
    ch("channels", "Channels", "通道", &["all", "color", "alpha"], 0, "flow"),
    RANGE,
    QUALITY,
];
static FOLLOW: [ParamDef; 3] = [f("frame", "Reference Frame", "参考帧", 0., [-1e6, 1e6], [0., 250.], "fr", "flow"), RANGE, QUALITY];
static DENOISE: [ParamDef; 4] = [
    int("frames", "Frames on each side", "每侧帧数", 2., [1., 4.], "flow"),
    f("noise", "Noise Level", "噪点强度", 3., [0., 50.], [0., 15.], "%", "flow"),
    RANGE,
    QUALITY,
];

macro_rules! kinds { ($($id:literal, $en:literal, $zh:literal, $cat:literal, $out:ident, $ports:ident, $defs:ident, $flags:expr;)*) => {
    pub(crate) static KINDS: &[Kind] = &[$({
        static S: ParamSchema = ParamSchema { id: concat!("comp.", $id), en: $en, zh: $zh, category: $cat, defs: &$defs, flags: 0 };
        Kind { id: $id, en: $en, zh: $zh, category: $cat, out: PortType::$out, ports: &$ports, schema: &S, flags: $flags }
    }),*];
} }
kinds! {
    "flow.vectors", "Optical Flow", "光流", "flow", Image, IMAGE, VECTORS, flags::TIME;
    "flow.tween", "Tween", "补间帧", "flow", Image, TWEEN_P, TWEEN, flags::TIME;
    "flow.repair", "Frame Repair", "坏帧修复", "flow", Image, IMAGE, REPAIR, flags::TIME;
    "flow.smooth", "Smooth Motion", "平滑运动", "flow", Image, ONE, SMOOTH, flags::TIME;
    "flow.warp", "Vector Warp", "矢量跟随变形", "flow", Image, FOLLOW_P, FOLLOW, flags::TIME;
    "flow.denoise", "Denoise Along Motion", "沿运动降噪", "flow", Image, ONE, DENOISE, flags::TIME;
}

/// Frames as a person writes them: "12, 30-32"; numbers of frames of the composition, from 0. Runs, sorted, joined.
pub fn frame_list(text: &str) -> Result<Vec<(i64, i64)>> {
    let mut v = vec![];
    for part in text.split([',', ';', ' ', '\n', '\t']).map(str::trim).filter(|s| !s.is_empty()) {
        let num = |s: &str| -> Result<i64> {
            let n = s.trim().parse::<i64>().map_err(|_| anyhow!("frames: '{s}' is no frame number; write 12, 30-32"))?;
            ensure!((0..=10_000_000).contains(&n), "frames: {n} is no frame of a composition (0 or more)");
            Ok(n)
        };
        // (a run is two numbers with a dash between them; a number has no sign)
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => (num(a)?, num(b)?),
            None => (num(part)?, num(part)?),
        };
        ensure!(a <= b, "frames: {a}-{b} runs backwards");
        v.push((a, b))
    }
    ensure!(v.len() <= 1000, "frames: at most 1000 runs");
    v.sort();
    let mut out: Vec<(i64, i64)> = vec![];
    for (a, b) in v {
        match out.last_mut() {
            Some(l) if a <= l.1 + 1 => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frames_are_read_as_written() {
        assert_eq!(frame_list("12, 30-32 31 7").unwrap(), vec![(7, 7), (12, 12), (30, 32)]);
        assert_eq!(frame_list("4-5,6").unwrap(), vec![(4, 6)]);
        assert!(frame_list("").unwrap().is_empty());
        for bad in ["x", "5-3", "-2", "3-", "1.5"] {
            assert!(frame_list(bad).is_err(), "{bad}");
        }
    }
}
