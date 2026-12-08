//! The report of a display calibration (hw-probe): what the display should be, what it was and what it is with its LUT, and every colour, in English or Chinese.
use super::{Table, col, num};

/// What readings say of a display.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Figures {
    pub colours: usize,
    /// CIEDE2000.
    pub mean: f64,
    pub max: f64,
    pub worst: String,
    /// cd/m².
    pub white: f64,
    pub black: f64,
    pub white_xy: (f64, f64),
    pub kelvin: f64,
    pub gamma: Option<f64>,
}
/// A colour: what was wanted and what was read (Y in cd/m², x, y), and how far they are apart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub name: String,
    pub rgb: [f64; 3],
    pub want: (f64, (f64, f64)),
    pub read: (f64, (f64, f64)),
    pub de: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub name: String,
    pub begun: String,
    /// The space that it should be, its curve and its white.
    pub target: String,
    pub curve: String,
    pub white: (f64, f64),
    pub before: Figures,
    pub after: Option<Figures>,
    /// Colours that are read with the LUT when all are.
    pub of: usize,
    pub lut: String,
    pub points: u32,
    pub rows: Vec<Row>,
}
/// A colour by its name, in Chinese.
pub fn zh_name(n: &str) -> String {
    const WORDS: [(&str, &str); 10] = [("Black", "黑"), ("White", "白"), ("Grey", "灰"), ("Red", "红"), ("Green", "绿"), ("Blue", "蓝"), ("Cyan", "青"), ("Magenta", "品红"), ("Yellow", "黄"), ("Chart", "色卡")];
    WORDS.iter().find_map(|(en, zh)| n.strip_prefix(en).map(|r| format!("{zh}{r}"))).unwrap_or_else(|| n.into())
}
/// The report; the rows are those of the check where there was one, else of the first readings.
pub fn table(f: &Facts, zh: bool) -> Table {
    let w = |en: &str, cn: &str| if zh { cn.to_string() } else { en.to_string() };
    let name = |n: &str| if zh { zh_name(n) } else { n.to_string() };
    let line = |what: String, s: &Figures| {
        let g = s.gamma.map_or("–".into(), |g| format!("{g:.2}"));
        let worst = name(&s.worst);
        if zh {
            format!("{what}：ΔE2000 平均 {:.2}，最大 {:.2}（{worst}）；白 {:.1} cd/m²，x {:.4} y {:.4}，{:.0} K；黑 {:.3} cd/m²；伽马 {g}；{} 个色块", s.mean, s.max, s.white, s.white_xy.0, s.white_xy.1, s.kelvin, s.black, s.colours)
        } else {
            format!("{what}: ΔE2000 mean {:.2}, most {:.2} ({worst}); white {:.1} cd/m², x {:.4} y {:.4}, {:.0} K; black {:.3} cd/m²; gamma {g}; {} colours", s.mean, s.max, s.white, s.white_xy.0, s.white_xy.1, s.kelvin, s.black, s.colours)
        }
    };
    let mut t = Table { title: format!("{} · {}", w("Display calibration", "显示器校准"), f.name), ..Default::default() };
    t.about.push(if zh { format!("{} · 目标：{}，曲线 {}，白点 x {:.4} y {:.4}", f.begun, f.target, f.curve, f.white.0, f.white.1) } else { format!("{} · Target: {}, curve {}, white x {:.4} y {:.4}", f.begun, f.target, f.curve, f.white.0, f.white.1) });
    t.about.push(line(w("Before", "校准前"), &f.before));
    match &f.after {
        Some(s) => {
            t.about.push(line(w("With the LUT", "使用 LUT 后"), s));
            let (n, of) = (f.rows.iter().filter(|r| r.de > 1.0).count(), f.rows.len());
            // (what was not read is not said to be near)
            if of < f.of {
                t.about.push(if zh { format!("未全部验证：{} 个色块中只读取了 {of} 个，其中 {n} 个的 ΔE2000 超过 1。", f.of) } else { format!("Not verified in full: {of} of {} colours were read with the LUT, {n} of which are farther than ΔE2000 1.", f.of) })
            } else {
                t.about.push(match (n, zh) {
                (0, false) => "Every colour is within ΔE2000 1.".into(),
                (0, true) => "所有色块的 ΔE2000 均不超过 1。".into(),
                (n, false) => format!("{n} of {of} colours are farther than ΔE2000 1."),
                (n, true) => format!("{of} 个色块中有 {n} 个的 ΔE2000 超过 1。"),
                })
            }
            t.about.push(format!("LUT: {} ({}³)", f.lut, f.points))
        }
        None => t.about.push(w("Not verified: no colour was read with the LUT.", "未验证：尚未在使用 LUT 的情况下读取色块。")),
    }
    t.about.push(w("ΔE2000: ISO/CIE 11664-6. CIE 1931 observer, 2 degrees.", "ΔE2000：ISO/CIE 11664-6。CIE 1931 2° 观察者。"));
    t.columns = vec![num("n", "#", "编号", 4), col("colour", "Colour", "色块", 15), num("rgb", "RGB %", "RGB %", 14), num("want_y", "Y wanted", "目标 Y", 9), num("want_xy", "x, y wanted", "目标 x, y", 14), num("y", "Y read", "实测 Y", 9), num("xy", "x, y read", "实测 x, y", 14), num("de", "ΔE2000", "ΔE2000", 8)];
    let y = |y: f64| if y < 1.0 { format!("{y:.4}") } else { format!("{y:.2}") };
    let two = |c: (f64, f64)| format!("{:.4}, {:.4}", c.0, c.1);
    for (i, r) in f.rows.iter().enumerate() {
        t.rows.push(vec![(i + 1).to_string(), name(&r.name), r.rgb.map(|v| format!("{:.1}", v * 100.0)).join(" "), y(r.want.0), two(r.want.1), y(r.read.0), two(r.read.1), format!("{:.2}", r.de)])
    }
    t
}
#[cfg(test)]
mod tests {
    use super::*;
    /// What was checked is said as it is: all near, some far, or not looked at.
    #[test]
    fn what_is_far_is_said() {
        let row = |de: f64| Row { name: "Grey 50 %".into(), de, ..Default::default() };
        let f = |rows: Vec<Row>, after: bool| Facts { name: "Desk".into(), rows, after: after.then(Figures::default), ..Default::default() };
        for (x, zh, says) in [
            (f(vec![row(0.2), row(1.0)], true), false, "Every colour is within ΔE2000 1."),
            (f(vec![row(0.2), row(1.01), row(3.0)], true), false, "2 of 3 colours are farther than ΔE2000 1."),
            (f(vec![row(0.2), row(1.01), row(3.0)], true), true, "3 个色块中有 2 个的 ΔE2000 超过 1。"),
            (f(vec![row(0.2)], false), false, "Not verified: no colour was read with the LUT."),
            (Facts { of: 47, ..f(vec![row(0.2)], true) }, false, "Not verified in full: 1 of 47 colours were read with the LUT, 0 of which are farther than ΔE2000 1."),
            (Facts { of: 47, ..f(vec![row(0.2), row(2.0)], true) }, true, "未全部验证：47 个色块中只读取了 2 个，其中 1 个的 ΔE2000 超过 1。"),
            (Facts { of: 2, ..f(vec![row(0.2), row(1.0)], true) }, false, "Every colour is within ΔE2000 1."),
        ] {
            let t = table(&x, zh);
            assert!(t.about.iter().any(|l| l == says) && t.about.iter().filter(|l| l.contains("within") || l.contains("farther") || l.contains("超过")).count() <= 1, "{:?}", t.about);
            assert_eq!((t.rows.len(), &*t.rows[0][1]), (x.rows.len(), if zh { "灰 50 %" } else { "Grey 50 %" }));
        }
    }
}
